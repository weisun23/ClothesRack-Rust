//! 屏幕录制与裁剪。只有用户确认范围并按下开始后，才允许工作线程采集指定画面。
use super::*;
#[cfg_attr(target_os = "macos", path = "macos/media.rs")]
pub(super) mod media;
pub(super) mod trim;
const ABORT: u8 = 3;
fn fail(s: &str) -> io::Error {
    io::Error::other(s)
}
fn is_gif(path: &Path) -> bool {
    path.extension().is_some_and(|s| s.eq_ignore_ascii_case("gif"))
}

pub(super) fn verify(root: &Path) -> io::Result<()> {
    let root = root.to_owned();
    std::thread::Builder::new()
        .name("verify-media".into())
        .spawn(move || media::verify(&root))?
        .join()
        .map_err(|_| fail("媒体专项异常中断"))?
}

use media::SECOND;
use std::sync::{
    atomic::{AtomicU64, AtomicU8, Ordering},
    Arc,
};
const RUN: u8 = 0;
const PAUSED: u8 = 1;
const SAVE: u8 = 2;
const HEARTBEAT: usize = 51;
const CHOICES: [&str; 3] = ["区域", "窗口", "当前屏幕"];

#[derive(Clone, Copy, Default)]
struct Options {
    kind: usize,
    gif: bool,
    clicks: bool,
    keys: bool,
    mic: bool,
    system: bool,
    hang: bool,
    rate: usize,
}
impl Options {
    fn fps(&self) -> u32 {
        if self.gif {
            [10, 6, 15][self.rate]
        } else {
            [20, 12, 30][self.rate]
        }
    }
    fn size(&self, r: Area) -> (i32, i32) {
        let max = if self.gif { 1280.0 } else { 3840.0 };
        let f = (max / r.w.max(r.h) as f64)
            .min(((if self.gif { 1_440_000. } else { 8_294_400. }) / (r.w as f64 * r.h as f64)).sqrt())
            .min(1.);
        ((r.w as f64 * f) as i32 & !1, (r.h as f64 * f) as i32 & !1)
    }
}

/// 窗口录制时绑定窗口句柄与进程，禁止退化为对整块桌面的截图。
#[derive(Clone, Copy)]
struct Target {
    bounds: Area,
    window: Option<(usize, u32)>,
    display: Area,
}
impl Target {
    fn current(&self) -> io::Result<Area> {
        let mut r = self.bounds;
        if let Some((key, pid)) = self.window {
            let h = key as HWND;
            let mut active = 0;
            unsafe {
                if IsWindowVisible(h) == 0
                    || IsIconic(h) != 0
                    || GetWindowThreadProcessId(h, &mut active) == 0
                    || pid != active
                    || IsHungAppWindow(h) != 0
                {
                    return Err(fail("录制窗口不可用"));
                }
            }
            let live = pos(h);
            if (live.w, live.h) != (r.w, r.h) {
                return Err(fail("目标窗口尺寸变化"));
            }
            r = live
        } else if screen(r.x + r.w / 2, r.y + r.h / 2, false).0 != self.display {
            return Err(fail("录制屏幕已改变"));
        }
        Ok(r)
    }
    #[cfg(windows)]
    fn capture(&self, area: Area) -> io::Result<Canvas> {
        let Some((key, _)) = self.window else { return Canvas::capture(area) };
        let mut canvas = Canvas::new(area.w, area.h)?;
        unsafe {
            if windows_sys::Win32::Storage::Xps::PrintWindow(key as HWND, canvas.screen_dc(), PW_RENDERFULLCONTENT) == 0
            {
                return Err(fail("此应用不支持窗口录制，可改选区域录制"));
            }
            GdiFlush();
        }
        for p in canvas.data() {
            *p |= 0xff000000
        }
        Ok(canvas)
    }
    #[cfg(target_os = "macos")]
    fn capture(&self, area: Area) -> io::Result<Canvas> {
        crate::macos::record_frame(self.window.map(|v| v.0).unwrap_or(0), area)
    }
}
/// 输出使用同目录新建的工作文件，只有所有媒体流关闭后才原子交付。
struct OutputFile {
    temp: PathBuf,
    path: PathBuf,
    previous: Option<(u64, std::time::SystemTime)>,
}
impl OutputFile {
    fn new(path: &Path, ext: &str) -> io::Result<Self> {
        if !path.is_absolute() || !path.extension().is_some_and(|v| v.eq_ignore_ascii_case(ext)) {
            return Err(fail("保存的扩展名需要与录制格式一致"));
        }
        let temp = path.with_file_name(format!(".rack-record-{}-{}.{ext}", std::process::id(), now()));
        let previous = if path.try_exists()? {
            let info = crate::files::ordinary(path)?;
            if !info.is_file() {
                return Err(fail("请指定普通文件名"));
            }
            Some((info.len(), info.modified()?))
        } else {
            None
        };
        fs::File::create_new(&temp)?;
        Ok(Self { temp, path: path.into(), previous })
    }
    fn commit(self) -> io::Result<PathBuf> {
        #[cfg(windows)]
        use windows_sys::Win32::Storage::FileSystem::*;
        #[cfg(windows)]
        let mut flags = MOVEFILE_WRITE_THROUGH;
        // 用户确认覆盖与录制完成可能相隔数小时，期间被其他程序更换的文件不允许覆盖。
        let mut destination = self.path.clone();
        let unchanged = self.previous.is_some_and(|(size, time)| {
            crate::files::ordinary(&self.path)
                .is_ok_and(|v| v.is_file() && v.len() == size && v.modified().ok() == Some(time))
        });
        if !unchanged && self.path.try_exists()? {
            // 目标在导出期间被占用时，封面副本也必须保留正确的 PNG 扩展名。
            destination.set_file_name(format!("录制副本-{}", now()));
            destination.set_extension(self.path.extension().unwrap_or_default());
        }
        #[cfg(windows)]
        {
            if unchanged {
                flags |= MOVEFILE_REPLACE_EXISTING;
            }
            if unsafe {
                MoveFileExW(
                    wide(&self.temp.to_string_lossy()).as_ptr(),
                    wide(&destination.to_string_lossy()).as_ptr(),
                    flags,
                )
            } == 0
            {
                return Err(io::Error::last_os_error());
            }
        }
        #[cfg(target_os = "macos")]
        if unchanged {
            fs::rename(&self.temp, &destination)?;
        } else {
            crate::macos::move_new(&self.temp, &destination)?;
        }
        Ok(destination)
    }
}
impl Drop for OutputFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.temp);
    }
}
#[derive(Default)]
struct Progress {
    control: AtomicU8,
    millis: AtomicU64,
    frames: AtomicU64,
    level: AtomicU8,
    black: AtomicU8,
    space_mib: AtomicU64,
}
struct Complete {
    path: PathBuf,
    status: &'static str,
}
struct Task {
    state: Arc<Progress>,
    worker: Option<std::thread::JoinHandle<io::Result<Option<Complete>>>>,
    cutting: bool,
}
impl Drop for Task {
    fn drop(&mut self) {
        if let Some(job) = self.worker.take() {
            self.state.control.store(ABORT, Ordering::Release);
            let _ = job.join();
        }
    }
}
/// 只在用户明确开启提示的录像期间检查有限的常用组合。绝不读取普通文本或把按键写入日志。
fn shortcut_hint(down: impl Fn(i32) -> bool) -> String {
    for key in 112..=123 {
        if down(key) {
            return format!("F{}", key - 111);
        }
    }
    if down(27) {
        return "Esc".into();
    }
    let ctrl = down(17);
    let alt = down(18);
    let shift = down(16);
    if !ctrl && !alt {
        return String::new();
    }
    if ctrl && alt {
        return String::new();
    }
    let mut key = String::new();
    if ctrl {
        key.push_str("Ctrl+")
    } else {
        key.push_str("Alt+")
    }
    if shift {
        key.push_str("Shift+")
    }
    for (k, label) in [(9, "Tab"), (13, "Enter"), (37, "←"), (38, "↑"), (39, "→"), (40, "↓"), (46, "Del")] {
        if down(k) {
            key.push_str(label);
            return key;
        }
    }
    if ctrl {
        for c in b"ACVXZYSFPNOTWKLBR" {
            if down(*c as i32) {
                key.push(*c as char);
                return key;
            }
        }
    }
    String::new()
}

#[derive(Default)]
struct Marks {
    click: Option<(i32, i32, Instant)>,
    key: Option<(String, Instant)>,
    held: bool,
}
impl Marks {
    fn render(&mut self, src: &mut Canvas, r: Area, opts: Options) {
        let (x, y) = cursor();
        if r.hit(x, y) {
            #[cfg(windows)]
            if let Some((b, pointer)) = src.pointer(r) {
                src.overlay(&pointer, b.x, b.y)
            }
            if opts.clicks {
                let held = pressed(1) || pressed(2);
                if held && !self.held {
                    self.click = Some((x - r.x, y - r.y, Instant::now()))
                }
                self.held = held;
            }
        } else {
            self.held = false
        }
        if let Some((x, y, start)) = self.click {
            let elapsed = start.elapsed().as_millis() as i32;
            if elapsed < 410 {
                let size = 12 + elapsed / 13;
                src.outline(
                    rect(x - size, y - size, size * 2, size * 2),
                    true,
                    3.,
                    ((244 - elapsed / 2) as u32) << 24 | 0x00f9930a,
                )
            } else {
                self.click = None
            }
        }
        // 仅在鼠标处于录制范围、绑定窗口仍在前台时显示快捷键。
        if opts.keys && r.w > 100 && r.h > 85 && r.hit(x, y) {
            let hint = shortcut_hint(pressed);
            #[cfg(target_os = "macos")]
            let hint = hint.replace("Ctrl+", "Cmd+").replace("Alt+", "Option+");
            if !hint.is_empty() {
                self.key = Some((hint, Instant::now()))
            }
        }
        if let Some((hint, start)) = &self.key {
            if start.elapsed().as_millis() < 850 {
                let b = rect(20, src.h - 69, ((hint.chars().count() as i32) * 15 + 32).min(src.w - 35), 44);
                src.rounded(b, 11, 0xd516283f);
                src.literal(hint, b, 21, WHITE, true, true)
            } else {
                self.key = None
            }
        }
    }
}
fn dark_pixel(p: u32) -> bool {
    (p & 255) < 18 && ((p >> 8) & 255) < 18 && ((p >> 16) & 255) < 18
}
/// 抽样检测连续黑屏，仅提醒用户，不擅自将窗口录制切换为桌面录制。
fn dark_frame(frame: &Canvas) -> bool {
    let mut bright = 0;
    for row in 0..16 {
        for col in 0..24 {
            let j = (row * 2 + 1) * frame.h / 32;
            let i = (col * 2 + 1) * frame.w / 48;
            if !dark_pixel(frame.pixels()[(j * frame.w + i) as usize]) {
                bright += 1;
                if bright > 3 {
                    return false;
                }
            }
        }
    }
    true
}

#[cfg(windows)]
fn disk_free(file: &Path) -> Option<u64> {
    let folder = wide(&file.parent()?.to_string_lossy());
    let mut available = 0;
    (unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
            folder.as_ptr(),
            &mut available,
            null_mut(),
            null_mut(),
        )
    } != 0)
        .then_some(available)
}
#[cfg(target_os = "macos")]
fn disk_free(file: &Path) -> Option<u64> {
    crate::macos::space(file.parent()?).ok()
}

fn record_file(
    file: OutputFile,
    opts: Options,
    target: Target,
    state: Arc<Progress>,
    indicator: usize,
) -> io::Result<Option<Complete>> {
    let (w, h) = opts.size(target.bounds);
    let mut next_check = Duration::ZERO;
    #[cfg(target_os = "macos")]
    let mut capture = None;
    let mut blank_since = None;
    let _rt = (!opts.gif).then(media::Runtime::start).transpose()?;
    let fps = opts.fps();
    let mut out = media::Writer::create(&file.temp, w, h, fps, opts.mic || opts.system)?;
    let mut audio = media::Mixer::default();
    let mut marks = Marks::default();
    let mut status = "录制已保存";
    let mut elapsed = Duration::ZERO;
    let mut clock = Instant::now();
    let mut next = Duration::ZERO;
    let interval = Duration::from_secs_f64(1. / f64::from(fps));
    let mut paused = true;
    let mut last: Option<(Canvas, i64)> = None;
    loop {
        let hbar = indicator as HWND;
        let control = state.control.load(Ordering::Acquire);
        if control == ABORT {
            return Ok(None);
        }
        if control == SAVE {
            break;
        }
        if unsafe { IsWindowVisible(hbar) == 0 || IsIconic(hbar) != 0 } {
            status = "控制条不可见，已停止录制";
            break;
        }
        if control == PAUSED {
            if !paused {
                audio.pause();
                // 暂停时连同麦克风一起释放采集流，不保留暂停期间的数据。
                #[cfg(target_os = "macos")]
                drop(capture.take());
                state.level.store(0, Ordering::Relaxed);
                state.black.store(0, Ordering::Relaxed);
                blank_since = None;
                marks = Marks::default();
                paused = true;
            }
            std::thread::sleep(Duration::from_millis(25));
            continue;
        }
        if paused {
            #[cfg(target_os = "macos")]
            {
                let key = target.window.map(|v| v.0).unwrap_or(0);
                let open = target
                    .current()
                    .and_then(|area| crate::macos::Recording::begin(area, key, fps, opts.system, opts.mic));
                match open {
                    Ok(stream) => capture = Some(stream),
                    Err(e) if last.is_none() => return Err(e),
                    Err(_) => {
                        status = "无法重新连接录制目标，已保存此前内容";
                        break;
                    }
                }
                // 创建流期间用户仍可点击暂停或停止，复核后再提交新帧。
                if state.control.load(Ordering::Acquire) != RUN {
                    drop(capture.take());
                    continue;
                }
            }
            if let Err(e) = audio.start(opts.mic, opts.system) {
                if last.is_none() {
                    return Err(e);
                }
                status = "恢复音频失败，已保存此前内容";
                break;
            }
            clock = Instant::now();
            paused = false
        }
        elapsed += clock.elapsed();
        clock = Instant::now();
        state.millis.store(elapsed.as_millis() as u64, Ordering::Relaxed);
        if elapsed < next {
            std::thread::sleep((next - elapsed).min(Duration::from_millis(12)));
            continue;
        }
        if opts.gif && state.frames.load(Ordering::Relaxed) >= 8000 || elapsed.as_secs() >= 7200 {
            status = "已达到录制上限，已保存";
            break;
        }
        if elapsed >= next_check {
            next_check = elapsed + Duration::from_secs(2);
            if let Some(free) = disk_free(&file.temp) {
                state.space_mib.store((free / 1048576).max(1), Ordering::Relaxed);
                if free < 96 * 1048576 {
                    if last.is_none() {
                        return Err(fail("保存位置剩余空间少于 96 MiB，请更换目录"));
                    }
                    status = "磁盘空间不足，已提前保存";
                    break;
                }
            }
        }
        let area = match target.current() {
            Ok(r) => r,
            Err(_) => {
                status = "录制范围已变化，已保存此前内容";
                break;
            }
        };
        let at = (elapsed.as_nanos() / 100) as i64;
        let mut img = match target.capture(area) {
            Ok(img) => img,
            Err(e) if last.is_none() => return Err(e),
            Err(_) => {
                status = "无法继续采集，已保存此前内容";
                break;
            }
        };
        if state.control.load(Ordering::Acquire) != RUN {
            continue;
        }
        if dark_frame(&img) {
            let since = blank_since.get_or_insert(elapsed);
            if elapsed.saturating_sub(*since) >= Duration::from_secs(2) {
                state.black.store(1, Ordering::Relaxed)
            }
        } else {
            blank_since = None;
            state.black.store(0, Ordering::Relaxed)
        }
        let active = target.window.is_none_or(|(hwnd, _)| unsafe { GetForegroundWindow() as usize == hwnd });
        if active {
            marks.render(&mut img, area, opts)
        }
        let frame = if (w, h) == (img.w, img.h) {
            img
        } else {
            let mut small = Canvas::new(w, h)?;
            small.blit(&img, small.area());
            small
        };
        if let Some((prev, time)) = last.take() {
            out.frame(&prev, time, (at - time).max(1))?;
            if audio.pump(&out, at, &state.level).is_err() {
                status = "音频设备断开，已保存此前内容";
                break;
            }
        }
        last = Some((frame, at));
        state.frames.fetch_add(1, Ordering::Relaxed);
        next = (next + interval).max(elapsed);
    }
    if let Some((frame, at)) = last {
        let end = (elapsed.as_nanos() / 100) as i64;
        let dur = (end - at).max(SECOND / fps as i64);
        out.frame(&frame, at, dur)?;
        if audio.pump(&out, at + dur, &state.level).is_err() {
            status = "音频提前结束，已保存录像"
        }
    }
    audio.pause();
    #[cfg(target_os = "macos")]
    drop(capture.take());
    if state.frames.load(Ordering::Relaxed) == 0 {
        return Err(fail("未能取得画面，未保存空文件"));
    }
    out.finish()?;
    if state.control.load(Ordering::Acquire) == ABORT {
        return Ok(None);
    }
    Ok(Some(Complete { path: file.commit()?, status }))
}

fn time_range(s: &str) -> io::Result<(i64, i64)> {
    let mut parts = s.split_whitespace();
    let to_time = |s: &str| {
        s.parse::<f64>()
            .ok()
            .filter(|n| n.is_finite() && (0.0..=86400.).contains(n))
            .map(|v| (v * SECOND as f64).round() as i64)
    };
    let start = parts.next().and_then(to_time);
    let end = parts.next().map_or(Some(86400 * SECOND), to_time);
    match (start, end) {
        (Some(a), Some(b)) if a < b && parts.next().is_none() => Ok((a, b)),
        _ => Err(fail("请输入起止秒数，如 2.5 15；结束时间可省略")),
    }
}

fn crop_area(s: &str) -> io::Result<Option<Area>> {
    if s.trim().is_empty() {
        return Ok(None);
    }
    let ns = s.split_whitespace().map(str::parse::<i32>).collect::<Result<Vec<_>, _>>().unwrap_or_default();
    if let [x, y, w, h] = ns.as_slice() {
        if *x >= 0 && *y >= 0 && *w >= 32 && *h >= 32 && (*w | *h) & 1 == 0 {
            return Ok(Some(rect(*x, *y, *w, *h)));
        }
    }
    Err(fail("请输入左上角 X Y 宽 高，宽高需为至少 32 的偶数"))
}

/// 录制前是参数面板和取景器，录制时同一个可见窗口缩成控制条。没有隐藏录制入口。
pub(super) struct Panel {
    hwnd: HWND,
    screen: Area,
    k: f32,
    opts: Options,
    target: Option<Target>,
    view: Option<Canvas>,
    view_frame: Option<Canvas>,
    saving_cover: bool,
    dark: bool,
    accent: u32,
    trim: Option<trim::Edit>,
    windows: Vec<(HWND, Area)>,
    focus: (i32, i32),
    down: Option<(i32, i32)>,
    drag: Option<(i32, i32)>,
    buttons: Vec<(Area, u8)>,
    hot: u8,
    task: Option<Task>,
    started: Instant,
    keys: [bool; 2],
    finished: Option<PathBuf>,
    info: String,
}
impl Drop for Panel {
    fn drop(&mut self) {
        self.task = None;
        unsafe {
            for (i, on) in self.keys.iter().enumerate() {
                if *on {
                    UnregisterHotKey(self.hwnd, 70 + i as i32);
                }
            }
            DestroyWindow(self.hwnd);
        }
    }
}
impl Panel {
    fn new() -> io::Result<Self> {
        let (screen, k) = monitor(false);
        let hwnd = window("晾衣架 · 屏幕录制", 0)?;
        Ok(Self {
            hwnd,
            screen,
            k,
            opts: Options::default(),
            target: None,
            view: None,
            view_frame: None,
            saving_cover: false,
            dark: false,
            accent: 0,
            trim: None,
            windows: vec![],
            focus: (0, 0),
            down: None,
            drag: None,
            buttons: vec![],
            hot: 0,
            task: None,
            started: Instant::now(),
            keys: [false; 2],
            finished: None,
            info: String::new(),
        })
    }
    fn point(&self) -> Area {
        if self.opts.kind == 1 {
            return self
                .windows
                .iter()
                .find(|(_, a)| a.hit(self.focus.0, self.focus.1))
                .map_or(Area::default(), |v| v.1);
        }
        self.down.map_or(Area::default(), |p| Area::between(p, self.focus))
    }
    fn select(&mut self) -> io::Result<()> {
        (self.screen, self.k) = monitor(false);
        if self.opts.kind == 2 {
            self.target = Some(Target { bounds: self.screen, display: self.screen, window: None });
            return self.draw(None);
        }
        hide(self.hwnd);
        unsafe {
            GdiFlush();
        }
        std::thread::sleep(Duration::from_millis(65));
        self.windows = candidates(self.screen);
        let (x, y) = cursor();
        self.focus = (x - self.screen.x, y - self.screen.y);
        self.view = Some(Canvas::capture(self.screen)?);
        self.draw(None)?;
        show(self.hwnd, true);
        Ok(())
    }
    fn picked(&mut self) -> io::Result<()> {
        let mut area = self.point().shifted(self.screen.x, self.screen.y);
        if self.opts.kind == 0 {
            area.w &= !1;
            area.h &= !1;
        }
        let mut hwnd = None;
        if self.opts.kind == 1 {
            let Some((h, _)) = self.windows.iter().find(|(_, a)| a.hit(self.focus.0, self.focus.1)) else {
                self.down = None;
                release_mouse();
                return Ok(());
            };
            let mut pid = 0;
            unsafe {
                GetWindowThreadProcessId(*h, &mut pid);
            }
            hwnd = Some((*h as usize, pid));
            area = pos(*h)
        }
        self.down = None;
        release_mouse();
        if area.w < 32 || area.h < 32 || i64::from(area.w) * i64::from(area.h) > 24_000_000 {
            self.info = "请选择 32 × 32 以上、2400 万像素以内的画面".into();
            self.target = None
        } else {
            self.target = Some(Target { bounds: area, display: self.screen, window: hwnd });
            self.info.clear()
        }
        self.view = None;
        self.view_frame = None;
        self.windows.clear();
        self.draw(None)
    }
    fn button(&mut self, c: &mut Canvas, r: Area, key: u8, label: &str, on: bool) {
        c.button(r, label, on, key == self.hot);
        self.buttons.push((r, key))
    }
    fn draw(&mut self, sample: Option<&Path>) -> io::Result<()> {
        self.buttons.clear();
        let screen = self.screen;
        if let Some(view) = &self.view {
            let r = self.point();
            if !self.view_frame.as_ref().is_some_and(|c| c.w == view.w && c.h == view.h) {
                self.view_frame = Some(Canvas::new(view.w, view.h)?);
            }
            let c = self.view_frame.as_mut().unwrap();
            c.data().copy_from_slice(view.pixels());
            c.fill(c.area(), 0x72091a2e);
            if r.w > 0 && r.h > 0 {
                c.clipped(view, view.area(), r);
                c.outline(r.inset(1), false, 3., 0xff42cbcd);
                let info = rect(r.x.clamp(0, (screen.w - 185).max(0)), (r.y - 42).max(5), 179, 34);
                c.rounded(info, 8, 0xee18263c);
                c.literal(&format!("{} × {}", r.w, r.h), info, 15, WHITE, true, true)
            }
            let box_ = rect(screen.w / 2 - 210, 26, 420, 42);
            c.rounded(box_, 12, 0xf018263c);
            c.text(
                if self.opts.kind == 1 {
                    "单击窗口以选取 · Esc 返回"
                } else {
                    "按住左键框选录制范围 · Esc 返回"
                },
                box_,
                17,
                WHITE,
                true,
                true,
            );
            return c.present(self.hwnd, screen.x, screen.y, 255);
        }
        let busy = self.task.is_some();

        let (w, h) = if busy {
            (508, 65)
        } else if self.trim.is_some() {
            (800, 642)
        } else if self.finished.is_some() {
            (566, 222)
        } else {
            (578, 417)
        };
        let k = self.k.min((screen.w - 15) as f32 / w as f32).min((screen.h - 16) as f32 / h as f32).max(0.4);
        let mut c = Canvas::new((w as f32 * k).round() as i32, (h as f32 * k).round() as i32)?;
        c.clear(0);
        c.scale(k);
        c.dark = self.dark;
        c.style(self.accent, 100);
        c.card(rect(5, 5, w - 10, h - 10));
        let mut area = rect(screen.x + (screen.w - c.w) / 2, screen.y + (screen.h - c.h) / 2, c.w, c.h);
        let last = pos(self.hwnd);
        if last.w == area.w && last.h == area.h {
            area.x = last.x;
            area.y = last.y
        }
        if let Some(task) = &self.task {
            let cutting = task.cutting;
            let state = task.state.control.load(Ordering::Acquire);
            let elapsed = task.state.millis.load(Ordering::Relaxed) / 1000;
            let frames = task.state.frames.load(Ordering::Relaxed);
            let status = if self.saving_cover {
                "导出封面"
            } else if cutting {
                "裁剪中"
            } else if state == PAUSED {
                "已暂停"
            } else if state >= SAVE {
                "保存中"
            } else if frames == 0 {
                "准备中"
            } else {
                "录制中"
            };
            let sound = match (self.opts.mic, self.opts.system) {
                (true, true) => "麦克风＋系统",
                (true, false) => "麦克风",
                (false, true) => "系统声音",
                _ => "静音",
            };
            let level = task.state.level.swap(0, Ordering::Relaxed);
            let space = task.state.space_mib.load(Ordering::Relaxed);
            let black = task.state.black.load(Ordering::Relaxed) != 0;
            let warning = if !cutting && space > 0 && space < 512 {
                Some(format!("空间不足 · 仅余 {space} MiB"))
            } else if !cutting && black && state == RUN {
                Some("画面持续偏黑 · 请检查".into())
            } else {
                None
            };
            let hint = warning.as_deref().unwrap_or(if cutting { "保留源文件" } else { sound });
            let info = format!("{status}   {:02}:{:02}:{:02}", elapsed / 3600, elapsed / 60 % 60, elapsed % 60);
            c.rounded(rect(17, 25, 13, 13), 7, if state == PAUSED { 0xffe79528 } else { 0xffea514d });
            c.text(&info, rect(39, 10, 195, 25), 15, INK, true, false);
            c.text(
                hint,
                rect(39, 33, 162, 21),
                12,
                if warning.is_some() { paint::RED } else { paint::MUTED },
                false,
                false,
            );
            if warning.is_none() && !cutting && (self.opts.mic || self.opts.system) {
                for n in 0..9 {
                    let height = 4 + n;
                    let color = if i32::from(level) * 9 <= n * 100 || state != RUN {
                        paint::HAIR
                    } else if n >= 7 {
                        0xffea8e27
                    } else {
                        0xff13a386
                    };
                    c.rounded(rect(129 + n * 7, 50 - height, 5, height), 2, color)
                }
            }
            if !cutting && state < SAVE {
                let (pause, save) = if state == PAUSED { ("继续", "完成") } else { ("暂停", "完成") };
                self.button(
                    &mut c,
                    rect(204, 15, 107, 35),
                    20,
                    &format!("{pause}{}", if self.keys[0] { "  F7" } else { "" }),
                    false,
                );
                self.button(
                    &mut c,
                    rect(319, 15, 98, 35),
                    21,
                    &format!("{save}{}", if self.keys[1] { "  F8" } else { "" }),
                    true,
                )
            }
            if state < SAVE {
                self.button(&mut c, rect(425, 15, 65, 35), 22, "取消", false)
            }
            let last = pos(self.hwnd);
            area.y = screen.y + 18;
            if let Some(target) = self.target {
                let r = target.bounds;
                if r.y + r.h + c.h + 16 < screen.y + screen.h {
                    area.y = r.y + r.h + 8
                } else if r.y - c.h - 16 > screen.y {
                    area.y = r.y - c.h - 8
                }
            }
            if last.w == area.w && last.h == area.h {
                area.x = last.x;
                area.y = last.y
            }
        } else if self.trim.is_some() {
            self.draw_trim(&mut c)
        } else if let Some(path) = self.finished.clone() {
            c.text("处理完成", rect(28, 17, 420, 41), 21, INK, true, false);
            self.button(&mut c, rect(508, 19, 36, 33), 99, "×", false);
            c.literal(&self.info, rect(29, 63, 505, 27), 14, paint::MUTED, false, false);
            c.literal(
                &path.file_name().unwrap_or_default().to_string_lossy(),
                rect(29, 91, 505, 34),
                15,
                INK,
                true,
                false,
            );
            for (i, label) in ["打开文件", "打开位置", "挂到架上", "继续裁剪"].iter().enumerate() {
                self.button(&mut c, rect(27 + i as i32 * 130, 148, 120, 40), 30 + i as u8, label, i == 0)
            }
        } else {
            c.text("屏幕录制", rect(28, 16, 225, 44), 22, INK, true, false);
            self.button(&mut c, rect(518, 20, 36, 32), 99, "×", false);
            c.text("录制范围", rect(28, 75, 87, 38), 14, paint::MUTED, false, false);
            for (i, label) in CHOICES.iter().enumerate() {
                self.button(&mut c, rect(120 + 145 * i as i32, 75, 137, 37), 1 + i as u8, label, self.opts.kind == i);
            }
            let target = self.target.map(|v| v.bounds).or((self.opts.kind == 2).then_some(self.screen));
            let description = if let Some(r) = target {
                let (w, h) = self.opts.size(r);
                format!("原始 {} × {}  ·  导出 {w} × {h}", r.w, r.h)
            } else if self.opts.kind == 1 {
                "选择一个窗口，只采集该窗口。最小化后结束。".into()
            } else {
                "先框选需要录制的区域，再开始录制。".into()
            };
            c.text(&description, rect(120, 116, 429, 30), 13, paint::MUTED, false, false);
            c.text("输出格式", rect(28, 156, 87, 38), 14, paint::MUTED, false, false);
            for (i, t) in ["MP4", "GIF"].iter().enumerate() {
                self.button(
                    &mut c,
                    rect(120 + 116 * i as i32, 156, 108, 37),
                    4 + i as u8,
                    t,
                    self.opts.gif == (i == 1),
                );
            }
            self.button(&mut c, rect(352, 156, 195, 37), 6, &format!("{} 帧 / 秒     ▾", self.opts.fps()), false);
            c.text("演示辅助", rect(28, 211, 87, 38), 14, paint::MUTED, false, false);
            for (i, (name, on)) in
                [("点击高亮", self.opts.clicks), ("快捷键提示", self.opts.keys), ("完成后挂载", self.opts.hang)]
                    .into_iter()
                    .enumerate()
            {
                self.button(
                    &mut c,
                    rect(120 + i as i32 * 145, 211, 137, 37),
                    7 + i as u8,
                    &format!("{}  {name}", if on { "✓" } else { "○" }),
                    on,
                )
            }
            c.text("声音", rect(28, 266, 87, 38), 14, paint::MUTED, false, false);
            if self.opts.gif {
                c.text("GIF 为无声动图", rect(120, 266, 288, 37), 14, paint::MUTED, false, false)
            } else {
                for (i, (name, on)) in
                    [("麦克风", self.opts.mic), ("系统声音", self.opts.system)].into_iter().enumerate()
                {
                    self.button(
                        &mut c,
                        rect(120 + i as i32 * 145, 266, 137, 37),
                        10 + i as u8,
                        &format!("{}  {name}", if on { "✓" } else { "○" }),
                        on,
                    )
                }
            }
            c.text(
                if self.info.is_empty() {
                    "仅提示常用组合和功能键。停止后可裁剪，录制时保持控制条可见。"
                } else {
                    &self.info
                },
                rect(29, 309, 525, 31),
                13,
                if self.info.is_empty() { paint::MUTED } else { paint::RED },
                false,
                false,
            );
            self.button(&mut c, rect(28, 350, 137, 40), 14, "裁剪已有录像", false);
            if self.target.is_some() && self.opts.kind != 2 {
                self.button(&mut c, rect(220, 350, 131, 40), 12, "重新选择", false)
            }
            let title = if target.is_some() {
                "开始录制"
            } else if self.opts.kind == 1 {
                "选择窗口"
            } else {
                "框选区域"
            };
            self.button(&mut c, rect(365, 350, 182, 40), 13, title, true)
        }
        if let Some(path) = sample {
            c.save(path)?
        }
        c.present(self.hwnd, area.x, area.y, 255)
    }
    fn start(&mut self) -> io::Result<()> {
        if self.opts.kind == 2 {
            self.target = Some(Target { bounds: self.screen, window: None, display: self.screen })
        }
        let Some(target) = self.target else { return self.select() };
        let ext = if self.opts.gif { "gif" } else { "mp4" };
        let (w, h) = self.opts.size(target.bounds);
        if w < 32 || h < 32 {
            return Err(fail("选区过窄，请扩大选区"));
        }
        let Some(path) = choose(true, ext) else { return Ok(()) };
        target.current()?;
        #[cfg(target_os = "macos")]
        media::access(self.opts.mic, self.opts.keys)?;
        let file = OutputFile::new(Path::new(&path), ext)?;
        let opts = self.opts;
        let state = Arc::new(Progress::default());
        let progress = state.clone();
        let indicator = self.hwnd as usize;
        self.task = Some(Task { worker: None, state, cutting: false });
        unsafe {
            for (i, k) in self.keys.iter_mut().enumerate() {
                *k = RegisterHotKey(self.hwnd, 70 + i as i32, MOD_NOREPEAT, 118 + i as u32) != 0;
            }
            // 排除控制条自身，仅针对本应用这个 HWND，不会修改其他程序的捕获策略。
            SetWindowDisplayAffinity(self.hwnd, WDA_EXCLUDEFROMCAPTURE);
        }
        self.draw(None)?;
        show(self.hwnd, false);
        if unsafe { SetTimer(self.hwnd, HEARTBEAT, 160, None) } == 0 {
            return Err(fail("无法启动录制控制条"));
        }
        let job = std::thread::Builder::new()
            .name("screen-record".into())
            .spawn(move || record_file(file, opts, target, progress, indicator))?;
        self.task.as_mut().unwrap().worker = Some(job);
        self.started = Instant::now();
        Ok(())
    }
    fn cut(&mut self, input_path: Option<PathBuf>) -> io::Result<bool> {
        let src = match input_path {
            Some(v) => v,
            None => {
                let Some(s) = choose(false, "video") else { return Ok(false) };
                PathBuf::from(s)
            }
        };
        if !src.is_file()
            || !src.extension().is_some_and(|v| v.eq_ignore_ascii_case("mp4") || v.eq_ignore_ascii_case("gif"))
        {
            return Err(fail("请选择 MP4 或 GIF 文件"));
        }
        self.trim = Some(trim::Edit::open(src)?);
        if unsafe { SetTimer(self.hwnd, trim::LOADING, 45, None) } == 0 {
            self.trim = None;
            return Err(fail("无法启动裁剪预览"));
        }
        self.info.clear();
        self.draw(None)?;
        show(self.hwnd, true);
        Ok(true)
    }
    fn save_cut(&mut self) -> io::Result<()> {
        let editor = self.trim.as_ref().ok_or_else(|| fail("请先打开录像"))?;
        editor.check_source()?;
        let src = editor.path.clone();
        let plan = editor.plan()?;
        let ext = if is_gif(&src) { "gif" } else { "mp4" };
        let Some(path) = choose(true, ext) else { return Ok(()) };
        let stamp = editor.check_source()?;
        let dest = Path::new(&path);
        if dest.is_file() && dest.canonicalize()? == src.canonicalize()? {
            return Err(fail("请另存新文件，保留原录像"));
        }
        let out = OutputFile::new(dest, ext)?;
        let state = Arc::new(Progress::default());
        let progress = state.clone();
        if unsafe { SetTimer(self.hwnd, HEARTBEAT, 160, None) } == 0 {
            return Err(fail("无法启动裁剪控制条"));
        }
        let job = std::thread::Builder::new()
            .name("cut-movie".into())
            .spawn(move || {
                let result = media::trim(&src, &out.temp, &plan, &progress.control);
                if progress.control.load(Ordering::Acquire) == ABORT {
                    return Ok(None);
                }
                result?;
                trim::check_stamp(&src, stamp)?;
                Ok(Some(Complete { path: out.commit()?, status: "已另存裁剪结果，原文件保留" }))
            })
            .inspect_err(|_| unsafe {
                KillTimer(self.hwnd, HEARTBEAT);
            })?;
        self.opts.hang = false;
        self.task = Some(Task { worker: Some(job), state, cutting: true });
        self.started = Instant::now();
        self.draw(None)?;
        show(self.hwnd, true);
        Ok(())
    }
    fn action(&mut self, key: u8) -> io::Result<bool> {
        if let Some(t) = self.task.as_ref() {
            let flag = &t.state.control;
            let status = flag.load(Ordering::Acquire);
            if status >= SAVE {
                return Ok(false);
            }
            match key {
                20 if !t.cutting => flag.store(if status == RUN { PAUSED } else { RUN }, Ordering::Release),
                21 if !t.cutting => flag.store(SAVE, Ordering::Release),
                22 | 99 => {
                    flag.store(PAUSED, Ordering::Release);
                    if t.cutting || confirm("取消并丢弃本次录制？原有文件不会被覆盖。") {
                        flag.store(ABORT, Ordering::Release)
                    } else {
                        flag.store(status, Ordering::Release)
                    }
                }
                _ => {}
            }
            self.draw(None)?;
            return Ok(false);
        }
        if self.trim.is_some() {
            return self.trim_action(key);
        }
        if self.finished.is_none() {
            self.info.clear()
        }
        match key {
            1..=3 => {
                self.opts.kind = key as usize - 1;
                self.target = None
            }
            4 | 5 => {
                self.opts.gif = key == 5;
                if self.opts.gif {
                    self.opts.mic = false;
                    self.opts.system = false
                }
            }
            6 => {
                let rates = if self.opts.gif { ["10 fps", "6 fps", "15 fps"] } else { ["20 fps", "12 fps", "30 fps"] };
                let choices =
                    rates.iter().enumerate().map(|(i, &s)| (i as u32 + 1, s, i == self.opts.rate)).collect::<Vec<_>>();
                if let Some(n) = popup(self.hwnd, &choices).checked_sub(1) {
                    self.opts.rate = n as usize
                }
            }
            7 => self.opts.clicks = !self.opts.clicks,
            8 => self.opts.keys = !self.opts.keys,
            9 => self.opts.hang = !self.opts.hang,
            10 if !self.opts.gif => self.opts.mic = !self.opts.mic,
            11 if !self.opts.gif => self.opts.system = !self.opts.system,
            12 => {
                self.select()?;
                return Ok(false);
            }
            13 => {
                self.start()?;
                return Ok(false);
            }
            14 => {
                self.cut(None)?;
            }
            30 | 31 => {
                if let Some(path) = &self.finished {
                    if key == 30 {
                        if !shell(&path.to_string_lossy(), None) {
                            return Err(fail("无法打开录像"));
                        }
                    } else {
                        shell("explorer.exe", Some(&format!("/select,\"{}\"", path.display())));
                    }
                }
            }
            33 => {
                self.cut(self.finished.clone())?;
            }
            99 => return Ok(true),
            _ => {}
        }
        self.draw(None)?;
        Ok(false)
    }
}

impl Panel {
    pub(super) fn owns(&self, h: HWND) -> bool {
        self.hwnd == h
    }
    pub(super) fn active(&self) -> bool {
        self.busy() || self.view.is_some()
    }
    pub(super) fn has_work(&self) -> bool {
        self.active() || self.trim.is_some()
    }
    pub(super) fn busy(&self) -> bool {
        self.task.is_some()
    }
    fn finish(&mut self) -> io::Result<bool> {
        if !self.task.as_ref().is_some_and(|t| t.worker.as_ref().is_none_or(|w| w.is_finished())) {
            if let Some(t) = self.task.as_ref().filter(|t| t.cutting) {
                t.state.millis.store(self.started.elapsed().as_millis() as u64, Ordering::Relaxed)
            }
            self.draw(None)?;
            return Ok(false);
        }
        let mut t = self.task.take().unwrap();
        unsafe {
            KillTimer(self.hwnd, HEARTBEAT);
            for (i, on) in self.keys.iter_mut().enumerate() {
                if *on {
                    UnregisterHotKey(self.hwnd, 70 + i as i32);
                    *on = false
                }
            }
            SetWindowDisplayAffinity(self.hwnd, WDA_NONE);
        }
        if t.cutting {
            unsafe {
                KillTimer(self.hwnd, trim::LOADING);
            }
        }
        let Some(worker) = t.worker.take() else { return Err(fail("录制任务未能启动")) };
        let result = worker.join().map_err(|_| fail("录制工作线程异常退出"))?;
        let cover = std::mem::take(&mut self.saving_cover);
        match result {
            Ok(Some(output)) if cover => {
                let name = output.path.file_name().unwrap_or_default().to_string_lossy();
                self.info = format!("{} · {name} · 可继续编辑", output.status);
            }
            Ok(Some(output)) => {
                self.trim = None;
                self.finished = Some(output.path);
                self.info = output.status.to_owned()
            }
            Ok(None) => self.info = "已取消，原文件未改动".into(),
            Err(e) => self.info = e.to_string(),
        }
        let saved = !self.info.is_empty() && self.finished.is_some() && self.opts.hang && !t.cutting;
        self.opts = Options::default();
        self.target = None;
        self.draw(None)?;
        show(self.hwnd, true);
        Ok(saved)
    }
    fn event(&mut self, m: &MSG) -> io::Result<u8> {
        let (x, y) = signed(m.lParam);
        if m.message == CHANGE && m.wParam == WM_DISPLAYCHANGE as usize {
            // 屏幕拔插后，控制条必须留在有效屏幕，旧的取景范围必须重新确认。
            if let Some(t) = self.task.as_ref().filter(|t| !t.cutting) {
                let _ = t
                    .state
                    .control
                    .try_update(Ordering::AcqRel, Ordering::Acquire, |state| (state < SAVE).then_some(SAVE));
            }
            self.down = None;
            self.drag = None;
            self.view = None;
            self.view_frame = None;
            self.target = None;
            self.windows.clear();
            if unsafe { GetCapture() } == self.hwnd {
                release_mouse()
            }
            (self.screen, self.k) = monitor(false);
            move_to(self.hwnd, self.screen.x + 16, self.screen.y + 16);
            self.draw(None)?;
            return Ok(0);
        }
        if self.view.is_some() {
            if m.message == SHUT || m.message == WM_RBUTTONUP || m.message == WM_KEYDOWN && m.wParam == 27 {
                self.view = None;
                self.view_frame = None;
                self.down = None;
                release_mouse();
                self.draw(None)?;
                return Ok(0);
            }
            if matches!(m.message, WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP) {
                self.focus = (x.clamp(0, self.screen.w - 1), y.clamp(0, self.screen.h - 1));
                if m.message == WM_LBUTTONDOWN {
                    self.down = Some(self.focus);
                    unsafe {
                        SetCapture(self.hwnd);
                    }
                }
                if m.message == WM_LBUTTONUP && self.down.is_some() {
                    self.picked()?
                } else {
                    self.draw(None)?
                }
            }
            return Ok(0);
        }
        let b = pos(self.hwnd);
        let (w, h) = if self.task.is_some() {
            (508, 65)
        } else if self.trim.is_some() {
            (800, 642)
        } else if self.finished.is_some() {
            (566, 222)
        } else {
            (578, 417)
        };
        if self.trim_event(m, x * w / b.w.max(1), y * h / b.h.max(1))? {
            return Ok(0);
        }
        let at = self.buttons.iter().find(|(r, _)| r.hit(x * w / b.w.max(1), y * h / b.h.max(1))).map_or(0, |p| p.1);
        match m.message {
            WM_HOTKEY if m.wParam == 70 => Ok(20),
            WM_HOTKEY if m.wParam == 71 => Ok(21),
            SHUT => Ok(99),
            WM_KEYDOWN if m.wParam == 27 => Ok(99),
            WM_LBUTTONDOWN => {
                if at == 0 && y < h.min(60) * b.h / h {
                    self.drag = Some((x, y))
                } else {
                    self.down = Some((at as i32, 0))
                }
                unsafe {
                    SetCapture(self.hwnd);
                }
                Ok(0)
            }
            WM_MOUSEMOVE => {
                if let Some((dx, dy)) = self.drag {
                    let (mx, my) = cursor();
                    let work = screen(mx, my, true).0;
                    move_to(
                        self.hwnd,
                        (mx - dx).clamp(work.x, (work.x + work.w - b.w).max(work.x)),
                        (my - dy).clamp(work.y, (work.y + work.h - b.h).max(work.y)),
                    );
                } else if self.hot != at {
                    self.hot = at;
                    self.draw(None)?
                }
                Ok(0)
            }
            CANCEL_DRAG => {
                self.drag = None;
                self.down = None;
                Ok(0)
            }
            WM_LBUTTONUP => {
                if self.drag.take().is_some() && self.task.is_none() {
                    let b = pos(self.hwnd);
                    let (display, k) = screen(b.x + b.w / 2, b.y + b.h / 2, false);
                    if display != self.screen {
                        self.screen = display;
                        self.k = k;
                        self.target = None;
                        self.draw(None)?
                    }
                }
                release_mouse();
                Ok(if self.down.take() == Some((at as i32, 0)) { at } else { 0 })
            }
            _ => Ok(0),
        }
    }
}
impl App {
    pub(super) fn open_recorder(&mut self, cut: bool) -> io::Result<()> {
        if self.captured || self.file_job.is_some() || self.s.presenting || self.overlay.is_some() {
            return Err(fail("请先完成当前截图、演示或文件任务"));
        }
        if let Some(p) = self.recorder.as_mut() {
            if p.busy() {
                if !cut {
                    p.action(20)?;
                } else {
                    self.flash("请先结束当前录制或裁剪")
                }
                return Ok(());
            }
            if p.trim.is_some() || p.view.is_some() {
                show(p.hwnd, true);
                return Ok(());
            }
            if cut {
                p.cut(None)?;
            } else if p.finished.is_some() {
                p.finished = None;
                p.info.clear();
                p.draw(None)?
            }
            show(p.hwnd, true);
            return Ok(());
        }
        self.close();
        self.dismiss_shot();
        let mut p = Panel::new()?;
        p.dark = dark_mode(self.s.appearance);
        p.accent = self.s.accent;
        if cut && !p.cut(None)? {
            return Ok(());
        }
        p.draw(None)?;
        show(p.hwnd, true);
        self.recorder = Some(p);
        records::log(&self.root, &format!("打开录制面板 裁剪={cut}"));
        Ok(())
    }
    pub(super) fn recorder_event(&mut self, m: &MSG) -> io::Result<bool> {
        let Some(p) = self.recorder.as_mut() else { return Ok(false) };
        let mut hang = false;
        let key = if m.message == WM_TIMER && m.wParam == HEARTBEAT {
            let busy = p.busy();
            if busy {
                hang = p.finish()?
            }
            if busy && !p.busy() {
                records::log(&self.root, &format!("录制或裁剪结束 生成文件={}", p.finished.is_some()))
            }
            0
        } else {
            p.event(m)?
        };
        if key == 32 || hang {
            if let Some(path) = p.finished.as_ref() {
                if !path.is_file() {
                    p.info = "文件已移动，请检查保存位置".into();
                    p.draw(None)?;
                    return Ok(true);
                }
                let item = Item::from_file(path.to_string_lossy().into());
                let row = self.s.rack().default;
                if self.s.rack().locate(&item).is_some() {
                    p.info = "已经挂在架上".into()
                } else if self.s.rack_mut().place(item, row, usize::MAX) {
                    records::save(&self.root, &self.s)?;
                    p.info = "已挂到默认杆，取下后保留原文件".into()
                } else {
                    p.info = "默认杆已满，文件保留在保存位置".into()
                }
                p.draw(None)?
            }
        } else if key != 0 {
            records::log(&self.root, &format!("录制面板操作 编号={key}"));
            match p.action(key) {
                Ok(true) => self.recorder = None,
                Ok(false) => {}
                Err(err) => {
                    if p.task.as_ref().is_some_and(|t| t.worker.is_none()) {
                        let _ = p.finish();
                    }
                    p.info = err.to_string();
                    p.draw(None)?;
                    show(p.hwnd, true)
                }
            }
        }
        Ok(true)
    }
}

/// 创建本进程合成窗口作为唯一输入；工作线程不接触用户桌面、剪贴板、设备或全局快捷键。
pub(super) fn verify_panel(app: &mut App, root: &Path) -> io::Result<()> {
    use crate::verify::assert_ok;
    #[cfg(windows)]
    use crate::verify::pump;
    let mut p = Panel::new()?;
    // 框选仅使用本地合成帧，检查负坐标屏的原点映射和取消操作。
    let initial = p.screen;
    p.screen = rect(-800, 0, 800, 600);
    p.view = Some(Canvas::new(800, 600)?);
    for (msg, x, y) in [(WM_LBUTTONDOWN, 32, 52), (WM_MOUSEMOVE, 620, 430), (WM_LBUTTONUP, 620, 430)] {
        p.event(&MSG { hwnd: p.hwnd, message: msg, lParam: (x | (y << 16)) as isize, ..unsafe { zeroed() } })?;
    }
    assert_ok(p.target.is_some_and(|t| t.bounds == rect(-768, 52, 588, 378)), "跨屏框选位置错误")?;
    p.target = None;
    p.screen = initial;
    trim::verify(root, &mut p)?;
    p.draw(Some(&root.join("录屏设置.png")))?;
    p.dark = true;
    p.draw(Some(&root.join("深色录屏设置.png")))?;
    p.dark = false;
    show(p.hwnd, true);
    #[cfg(windows)]
    let h = p.hwnd;
    for key in [10, 11, 8, 5] {
        p.action(key)?;
    }
    assert_ok(!p.opts.mic && !p.opts.system && p.opts.gif, "GIF 未关闭音频")?;
    #[cfg(target_os = "macos")]
    {
        // 在无人桌面上不请求录制权限。剪辑与控制条使用相同合成画面，真实权限由设备验收。
        assert_ok(unsafe { IsWindowVisible(p.hwnd) } != 0, "录制面板不可见")?;
        app.recorder = Some(p);
        let h = app.recorder.as_ref().unwrap().hwnd;
        app.recorder_event(&MSG { hwnd: h, message: SHUT, ..unsafe { zeroed() } })?;
        assert_ok(app.recorder.is_none(), "录制面板未释放")?;
        let path = root.join("合成画面.mp4");
        let before = fs::metadata(&path)?.len();
        let temp = OutputFile::new(&path, "mp4")?;
        let pending = temp.temp.clone();
        drop(temp);
        assert_ok(!pending.exists() && fs::metadata(&path)?.len() == before, "取消后临时文件未清理")?;
    }
    #[cfg(windows)]
    {
        p.opts = Options::default();
        let screen = p.screen;
        let host = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!("Sample  ·  ClothesRack  2026"),
                WS_POPUP | WS_VISIBLE | 1u32,
                screen.x + 90,
                screen.y + 140,
                320,
                192,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            )
        };
        assert_ok(!host.is_null(), "合成测试窗口创建失败")?;
        let scope = Target { bounds: pos(host), display: screen, window: Some((host as usize, std::process::id())) };
        let path = root.join("独立窗口录制.mp4");
        let state = Arc::new(Progress::default());
        let progress = state.clone();
        p.target = Some(scope);
        p.opts.hang = true;
        let opts = p.opts;
        let indicator = h as usize;
        let desk =
            unsafe { windows_sys::Win32::System::StationsAndDesktops::GetThreadDesktop(GetCurrentThreadId()) } as usize;
        let file = OutputFile::new(&path, "mp4")?;
        let job = std::thread::spawn(move || {
            if unsafe { windows_sys::Win32::System::StationsAndDesktops::SetThreadDesktop(desk as _) } == 0 {
                return Err(io::Error::last_os_error());
            }
            record_file(file, opts, scope, progress, indicator)
        });
        p.task = Some(Task { state: state.clone(), worker: Some(job), cutting: false });
        p.draw(Some(&root.join("录制中.png")))?;
        app.recorder = Some(p);
        let until = Instant::now() + Duration::from_secs(12);
        while state.frames.load(Ordering::Relaxed) < 4 && Instant::now() < until {
            pump(app, 24)?
        }
        assert_ok(state.frames.load(Ordering::Relaxed) >= 4, "录制窗口未产生画面")?;
        let click = |app: &mut App, key: u8| -> io::Result<()> {
            let panel = app.recorder.as_ref().unwrap();
            let r = panel.buttons.iter().find(|(_, v)| *v == key).ok_or_else(|| fail("控制条缺少按钮"))?.0;
            let win = pos(h);
            let (w, b) = if panel.task.is_some() { (508, 65) } else { (566, 222) };
            let (x, y) = ((r.x + r.w / 2) * win.w / w, (r.y + r.h / 2) * win.h / b);
            for msg in [WM_LBUTTONDOWN, WM_LBUTTONUP] {
                app.event(&MSG { hwnd: h, message: msg, lParam: (x | (y << 16)) as isize, ..unsafe { zeroed() } })?;
            }
            Ok(())
        };
        click(app, 20)?;
        pump(app, 110)?;
        let before = state.frames.load(Ordering::Relaxed);
        pump(app, 230)?;
        assert_ok(
            before == state.frames.load(Ordering::Relaxed) && state.control.load(Ordering::Acquire) == PAUSED,
            "暂停时仍采集",
        )?;
        app.recorder.as_mut().unwrap().draw(Some(&root.join("录屏暂停.png")))?;
        click(app, 20)?;
        pump(app, 270)?;
        assert_ok(state.frames.load(Ordering::Relaxed) > before, "未恢复录制")?;
        click(app, 21)?;
        let start = Instant::now();
        while app.recorder.as_ref().is_some_and(Panel::busy) && start.elapsed() < Duration::from_secs(20) {
            pump(app, 25)?;
            app.recorder_event(&MSG { hwnd: h, message: WM_TIMER, wParam: HEARTBEAT, ..unsafe { zeroed() } })?;
        }
        unsafe {
            DestroyWindow(host);
        }
        let p = app.recorder.as_mut().unwrap();
        p.draw(Some(&root.join("录制完成.png")))?;
        assert_ok(p.finished.as_ref() == Some(&path) && path.is_file(), &format!("录制保存失败 {}", p.info))?;
        assert_ok(app.s.rack().locate(&Item::File(path.to_string_lossy().into())).is_some(), "完成后未挂载录像")?;
        click(app, 99)?;
        assert_ok(app.recorder.is_none(), "关闭后控制条未释放")?;
        let before = fs::metadata(&path)?.len();
        let temp = OutputFile::new(&path, "mp4")?;
        let pending = temp.temp.clone();
        drop(temp);
        assert_ok(!pending.exists() && fs::metadata(&path)?.len() == before, "取消后目标被修改或临时录屏未清理")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn changed_destination_keeps_both_files() {
        let folder = std::env::temp_dir().join(format!("rack-out-{}-{}", std::process::id(), now()));
        fs::create_dir(&folder).unwrap();
        let path = folder.join("成品.mp4");
        fs::write(&path, b"old").unwrap();
        let file = OutputFile::new(&path, "mp4").unwrap();
        fs::write(&file.temp, b"recording").unwrap();
        fs::write(&path, b"new content").unwrap();
        let saved = file.commit().unwrap();
        assert_ne!(path, saved);
        assert_eq!(fs::read(&path).unwrap(), b"new content");
        assert_eq!(fs::read(&saved).unwrap(), b"recording");
        fs::remove_file(&path).unwrap();
        fs::remove_file(&saved).unwrap();
        fs::remove_dir(folder).unwrap()
    }
    #[test]
    fn poster_conflict_keeps_png_extension() {
        let folder = std::env::temp_dir().join(format!("rack-poster-{}-{}", std::process::id(), now()));
        fs::create_dir(&folder).unwrap();
        let path = folder.join("封面.png");
        let file = OutputFile::new(&path, "png").unwrap();
        fs::write(&file.temp, b"png").unwrap();
        fs::write(&path, b"another poster").unwrap();
        let saved = file.commit().unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"another poster");
        assert_eq!(fs::read(&saved).unwrap(), b"png");
        fs::remove_file(&path).unwrap();
        fs::remove_file(&saved).unwrap();
        fs::remove_dir(folder).unwrap();
        assert_eq!(saved.extension().unwrap(), "png");
    }
    #[test]
    fn recording_indicators_measure_dark_frames_volume_and_free_space() {
        let _rt = paint::Runtime::start().unwrap();
        let mut pic = Canvas::new(480, 270).unwrap();
        pic.clear(0xff000000);
        assert!(dark_frame(&pic));
        pic.fill(rect(20, 55, 120, 170), WHITE);
        assert!(!dark_frame(&pic));
        assert_eq!(media::peak_percent(&[0, 0]), 0);
        assert_eq!(media::peak_percent(&[i16::MIN, 0, 1]), 100);
        assert_eq!(media::peak_percent(&[0, 16384, -25]), 50);
        assert!(disk_free(&std::env::temp_dir().join("样例.mp4")).is_some());
    }
    #[test]
    fn recording_is_quiet_and_shortcuts_only() {
        let p = Options::default();
        assert!(!p.keys && !p.mic && !p.system);
        assert!(shortcut_hint(|k| k == 65 || k == 16).is_empty());
        assert!(shortcut_hint(|k| k == 17 || k == 18 || k == 65).is_empty());
        assert_eq!(shortcut_hint(|k| k == 17 || k == 67), "Ctrl+C");
        assert_eq!(shortcut_hint(|k| k == 117), "F6");
        assert_eq!(time_range("0.25 2.50").unwrap(), (SECOND / 4, 5 * SECOND / 2));
        assert!(time_range("nan 9").is_err() && time_range("5 3").is_err() && time_range("5 -1").is_err());
        assert!(crop_area("0 0 101 65").is_err());
        assert_eq!(p.size(rect(-1920, 0, 1921, 1081)), (1920, 1080));
    }
}
