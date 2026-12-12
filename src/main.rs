#![windows_subsystem = "windows"]
//! 晾衣架 Windows 原生版本。应用状态只归消息循环所有，耗时的用户操作不会重入事件处理。
mod desk;
mod editor;
mod model;
mod native;
mod paint;
mod pin;
mod records;
mod stitch;
mod verify;
use desk::{button, hit, Act, Page, Ui};
use editor::Editor;
use model::{now, stretch, wide, Item, Rod, Scene, State, CAPACITY, MATERIALS, MAX_ROPES};
use native::*;
use paint::{rect, Area, Canvas, BLUE, INK, WHITE};
use pin::{release_mouse, Pin};
use std::{
    fs, io,
    mem::zeroed,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use stitch::Stitch;
use windows_sys::{
    core::w,
    Win32::System::{
        DataExchange::*,
        Ole::{OleInitialize, OleUninitialize},
        Registry::*,
        Threading::*,
    },
};
const PULSE: usize = 1;
const FRAME: usize = 2;
const INFO: usize = 3;
const FILES: usize = 4;
const LATER: usize = 5;
const CLICK: usize = 6;
const DEFER: usize = 7;
const SNIP: usize = 8;
const CACHE: usize = 9;
const HOVER: usize = 10;
const SAVE_PINS: usize = 11;

fn main() {
    if let Err(e) = run() {
        if std::env::args().any(|s| s == "--verify") {
            eprintln!("{e}");
            std::process::exit(1)
        }
        error(&e.to_string())
    }
}
fn run() -> io::Result<()> {
    unsafe {
        let args: Vec<_> = std::env::args_os().collect();
        if args.get(1).is_some_and(|s| s == "--verify") {
            let result = verify::run();
            if let Err(e) = &result {
                let _ = fs::write("verify-error.txt", e.to_string());
            }
            return result;
        }
        let _guard = CreateMutexW(null(), 0, w!("Local\\ClothesRack.Rust.Preview.2"));
        if _guard.is_null() {
            return Err(io::Error::last_os_error());
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let other = FindWindowW(PANEL_CLASS, w!("晾衣架 · Rust"));
            if !other.is_null() {
                PostMessageW(other, WM_APP + 12, 0, 0);
            }
            return Ok(());
        }
        let root = records::root()?;
        let runtime = paint::Runtime::start()?;
        if OleInitialize(null()) < 0 {
            return Err(io::Error::other("Windows 拖放组件初始化失败"));
        }
        let ico = icon();
        init(ico)?;
        let mut app = App::new(root, ico)?;
        if !app.root.join("state.json").exists() {
            app.save()?
        }
        if !tray(app.h, ico, true) {
            return Err(io::Error::other("托盘图标创建失败"));
        }
        app.sync();
        match pin::restore(&app.root, &app.s) {
            Ok((group, pins)) => {
                app.pins = pins;
                app.group = group;
            }
            Err(e) => {
                records::log(&app.root, &format!("贴图恢复失败 {e}"));
                app.flash("贴图恢复失败，原始数据仍保留")
            }
        }
        if !args.iter().any(|x| x == "--background") {
            app.open(Page::Home)?
        }
        let mut m = zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            match app.event(&m) {
                Ok(true) => continue,
                Ok(false) => {}
                Err(e) => {
                    app.report(&e);
                    continue;
                }
            }
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        if app.pins_dirty {
            app.save_pins();
        }
        tray(app.h, ico, false);
        RemoveClipboardFormatListener(app.h);
        for id in 1..=6 {
            UnregisterHotKey(app.h, id);
        }
        drop(app);
        DestroyIcon(ico);
        OleUninitialize();
        drop(runtime);
        CloseHandle(_guard);
        Ok(())
    }
}

fn startup(change: Option<bool>) -> bool {
    unsafe {
        let mut key = null_mut();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"),
            0,
            if change.is_some() { KEY_QUERY_VALUE | KEY_SET_VALUE } else { KEY_QUERY_VALUE },
            &mut key,
        ) != 0
        {
            return false;
        }
        let name = w!("ClothesRackRust");
        if let Some(enable) = change {
            if enable {
                if let Ok(p) = std::env::current_exe() {
                    let value = wide(&format!("\"{}\" --background", p.display()));
                    RegSetValueExW(key, name, 0, REG_SZ, value.as_ptr().cast(), (value.len() * 2) as u32);
                }
            } else {
                RegDeleteValueW(key, name);
            }
        }
        let mut len = 0;
        let yes = RegQueryValueExW(key, name, null(), null_mut(), null_mut(), &mut len) == 0;
        RegCloseKey(key);
        yes
    }
}
fn signed(b: isize) -> (i32, i32) {
    (b as i16 as i32, (b >> 16) as i16 as i32)
}
fn pressed(key: i32) -> bool {
    unsafe { GetAsyncKeyState(key) < 0 }
}
fn ask_number(title: &str, n: i32, min: i32, max: i32) -> Option<i32> {
    let text = input(&format!("{title}（{min}～{max}）"), &n.to_string(), false)?;
    let v = text.trim().parse::<i32>().ok().filter(|&v| v >= min && v <= max);
    if v.is_none() {
        error("数值超出范围，已保留原值。")
    }
    v
}

struct App {
    h: HWND,
    tip: HWND,
    ico: HICON,
    root: PathBuf,
    s: State,
    ui: Ui,
    frame: Option<Canvas>,
    area: Area,
    dpi: f32,
    ed: Option<Editor>,
    long: Option<(Stitch, Area, HWND)>,
    pins: Vec<Pin>,
    group: usize,
    last_pin: Option<Pin>,
    undo: Option<State>,
    down: Option<(Act, i32, i32, Instant)>,
    pulling: bool,
    release: Option<(Instant, f32)>,
    slide: Option<Instant>,
    hovered_since: Instant,
    edge: Option<(i32, i32, Instant)>,
    outside: bool,
    trigger_blocked: bool,
    away: Option<Instant>,
    timer: Instant,
    notified: u32,
    copy_later: Option<Item>,
    last_image: Option<(u64, Instant)>,
    watch: records::Watch,
    folder: Option<PathBuf>,
    saved_pin: Option<HWND>,
    moving: Option<(i32, i32)>,
    captured: bool,
    pins_dirty: bool,
}
impl Drop for App {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.tip);
            DestroyWindow(self.h);
        }
    }
}
impl App {
    fn new(root: PathBuf, ico: HICON) -> io::Result<Self> {
        let s = records::load(&root)?;
        let def = s.rack().default;
        let h = window("晾衣架 · Rust", WS_EX_ACCEPTFILES)?;
        let tip = window("晾衣架 · 操作提示", WS_EX_NOACTIVATE | WS_EX_TRANSPARENT)?;
        records::log(
            &root,
            &format!("启动 {}  场景数 {}  图片数 {}", env!("CARGO_PKG_VERSION"), s.scenes.len(), s.images.len()),
        );
        let mut ui = Ui::default();
        ui.target = def;
        ui.row = def;
        ui.page_size = 12;
        Ok(Self {
            h,
            tip,
            ico,
            root,
            s,
            ui,
            frame: None,
            area: Area::default(),
            dpi: 1.,
            ed: None,
            long: None,
            pins: vec![],
            group: 0,
            last_pin: None,
            undo: None,
            down: None,
            pulling: false,
            release: None,
            slide: None,
            hovered_since: Instant::now(),
            edge: None,
            outside: false,
            trigger_blocked: false,
            away: None,
            timer: Instant::now(),
            notified: 0,
            copy_later: None,
            last_image: None,
            watch: Default::default(),
            folder: None,
            saved_pin: None,
            moving: None,
            captured: false,
            pins_dirty: false,
        })
    }
    fn timer(&self, id: usize, ms: u32) {
        unsafe {
            if ms == 0 {
                KillTimer(self.h, id);
            } else {
                SetTimer(self.h, id, ms, None);
            }
        }
    }
    fn sync(&mut self) {
        unsafe {
            self.ui.startup = startup(None);
            self.ui.conflict = false;
            for id in 1..=4 {
                UnregisterHotKey(self.h, id);
            }
            if self.s.shortcuts {
                for (id, key, mods) in [
                    (1, self.s.shortcut_key, self.s.shortcut_mod),
                    (2, self.s.capture_key, self.s.capture_mod),
                    (3, 32, 3),
                    (4, 86, 3),
                ] {
                    if (1..=254).contains(&key)
                        && mods <= 15
                        && RegisterHotKey(self.h, id, mods | MOD_NOREPEAT, key) == 0
                    {
                        self.ui.conflict = true
                    }
                }
            }
            RemoveClipboardFormatListener(self.h);
            self.notified = GetClipboardSequenceNumber();
            if self.s.collect_text || self.s.collect_image {
                AddClipboardFormatListener(self.h);
            }
            self.folder = if self.s.watch { screenshots() } else { None };
            self.watch = Default::default();
            if let Some(folder) = &self.folder {
                self.watch.poll(folder, !self.s.focused());
            }
            self.timer(FILES, if self.folder.is_some() { 1250 } else { 0 });
            self.timer(PULSE, if self.s.trigger || self.ui.page != Page::Hidden { 75 } else { 0 });
        }
    }
    fn report(&self, e: &io::Error) {
        records::log(&self.root, &format!("操作失败 {e}"));
        error(&e.to_string())
    }
    fn flash(&mut self, msg: &str) {
        if self.ui.page == Page::Editor {
            if let Some(ed) = &mut self.ed {
                ed.flash = msg.into();
            }
            let _ = self.paint();
            return;
        }
        let (work, k) = monitor(true);
        let w = (358. * k) as i32;
        let h = (64. * k) as i32;
        if let Ok(mut c) = Canvas::new(w, h) {
            c.clear(0);
            c.scale(k);
            c.rounded(rect(6, 6, 346, 52), 14, 0xf51a3045);
            c.text(msg, rect(13, 6, 332, 52), 15, WHITE, false, true);
            if c.present(self.tip, work.x + work.w - w - 22, work.y + work.h - h - 18, 255).is_ok() {
                show(self.tip, false);
                self.timer(INFO, 1650);
            }
        }
    }
    fn notice_copy(&mut self, ok: bool, image: bool) {
        if !ok {
            self.flash("剪贴板暂时无法写入，请重试");
            return;
        }
        let enabled = if image { self.s.image_feedback } else { self.s.text_feedback };
        if enabled {
            self.flash(if image { "已复制图片" } else { "已复制文字" })
        }
    }
    fn save(&mut self) -> io::Result<()> {
        if let Err(e) = records::save(&self.root, &self.s) {
            self.s = records::load(&self.root)?;
            self.ui.refresh(&self.s);
            return Err(e);
        }
        self.ui.refresh(&self.s);
        Ok(())
    }
    /// 只有明确的挂载操作才保留一次撤销。后续采集或偏好修改必须使旧快照失效。
    fn invalidate_undo(&mut self) {
        self.undo = None
    }
    fn dirty_pins(&mut self) {
        self.pins_dirty = true;
        self.timer(SAVE_PINS, 350);
    }
    fn save_pins(&mut self) {
        self.timer(SAVE_PINS, 0);
        match pin::persist(&self.root, &mut self.pins, self.group) {
            Ok(()) => self.pins_dirty = false,
            Err(e) => {
                records::log(&self.root, &format!("贴图备份失败 {e}"));
                self.flash("贴图备份失败，请另存重要图片")
            }
        }
    }
    fn switch_pins(&mut self) {
        self.pins.retain(|p| !p.preview && self.s.scenes.iter().any(|s| s.id == p.scene));
        for p in &self.pins {
            if p.group == self.group && p.scene == self.s.rack().id {
                show(p.hwnd, false)
            } else {
                hide(p.hwnd)
            }
        }
        self.last_pin = None;
        self.dirty_pins();
    }
    fn change(&mut self) -> io::Result<()> {
        self.save()?;
        self.paint()
    }
    fn toggle(&mut self) -> io::Result<()> {
        if self.ui.page == Page::Rack {
            self.close();
            Ok(())
        } else {
            self.open(Page::Rack)
        }
    }
    fn close(&mut self) {
        self.stop_capture();
        release_mouse();
        hide(self.h);
        self.frame = None;
        self.timer(CLICK, 0);
        self.copy_later = None;
        self.ui.page = Page::Hidden;
        self.ui.hot = Act::None;
        self.ui.hovered = None;
        self.ui.motion = None;
        self.ui.drop = None;
        self.ui.reset_sprites();
        self.ui.hits.clear();
        self.ui.list.clear();
        self.ui.burst.clear();
        self.ui.selected.clear();
        self.ui.pull = 0.;
        self.ui.lift = 0.;
        self.down = None;
        self.moving = None;
        self.pulling = false;
        self.release = None;
        self.slide = None;
        self.away = None;
        self.trigger_blocked = true;
        self.edge = None;
        self.pins.retain(|p| !p.preview);
        self.timer(FRAME, 0);
        self.timer(HOVER, 0);
        self.timer(CACHE, 10000);
        self.timer(PULSE, if self.s.trigger { 85 } else { 0 });
        if self.ui.thumbs > 6_000_000 {
            self.ui.cache.clear();
            self.ui.thumbs = 0;
        }
    }
    fn stop_capture(&mut self) {
        unsafe {
            if self.long.is_some() {
                UnregisterHotKey(self.h, 5);
                UnregisterHotKey(self.h, 6);
                self.timer(SNIP, 0);
            }
            self.long = None;
            self.ed = None;
            self.captured = false;
            self.saved_pin = None;
        }
    }
    fn open(&mut self, page: Page) -> io::Result<()> {
        if page == Page::Hidden {
            self.close();
            return Ok(());
        }
        let animate = page == Page::Rack && self.ui.page != Page::Rack;
        self.close();
        self.ui.page = page;
        self.ui.index = 0;
        self.ui.query.clear();
        self.ui.offset = 0;
        self.ui.page_size = if page == Page::Images { 12 } else { 6 };
        self.ui.target = self.ui.row;
        self.ui.refresh(&self.s);
        self.outside = pressed(1) || pressed(2);
        let (screen, k) = monitor(page != Page::Rack);
        if page == Page::Rack {
            self.dpi = k.min(screen.w as f32 / 460.);
            self.area = rect(
                screen.x,
                screen.y,
                screen.w,
                screen.h.min(((236 + self.s.rack().rods.len() as i32 * 29) as f32 * self.dpi) as i32),
            );
            if animate {
                self.slide = Some(Instant::now());
            }
        } else {
            self.dpi = k.min(screen.w as f32 / 830.).min(screen.h as f32 / 568.);
            let (w, h) = ((830. * self.dpi).ceil() as i32, (568. * self.dpi).ceil() as i32);
            self.area = rect(screen.x + (screen.w - w) / 2, screen.y + (screen.h - h) / 2, w, h);
        }
        self.timer(CACHE, 0);
        self.paint()?;
        show(self.h, page != Page::Rack);
        self.timer(PULSE, 60);
        if animate {
            self.animate()
        }
        Ok(())
    }
    fn animate(&mut self) {
        self.timer = Instant::now();
        self.timer(FRAME, 12)
    }
    fn paint(&mut self) -> io::Result<()> {
        let a = self.area;
        let page = self.ui.page;
        if page == Page::Hidden {
            return Ok(());
        }
        if self.frame.as_ref().is_none_or(|c| c.w != a.w || c.h != a.h) {
            self.frame = Some(Canvas::new(a.w, a.h)?)
        }
        let c = self.frame.as_mut().unwrap();
        c.scale(self.dpi);
        self.ui.scale = self.dpi;
        match page {
            Page::Rack => {
                let w = (a.w as f32 / self.dpi).round() as i32;
                let h = (a.h as f32 / self.dpi).round() as i32;
                self.ui.rack(c, &self.s, w, h);
            }
            Page::Editor => {
                if let Some(e) = &self.ed {
                    e.draw(c, &mut self.ui.hits, self.ui.hot)
                }
            }
            Page::Long => {
                if let Some((s, _, _)) = &self.long {
                    self.ui.hits.clear();
                    c.clear(0);
                    c.card(rect(7, 7, 486, 64));
                    c.text(
                        &format!("长截图   ·   {} 帧    {} px", s.frames, s.height()),
                        rect(20, 12, 292, 26),
                        15,
                        INK,
                        true,
                        false,
                    );
                    c.text(s.status, rect(20, 38, 305, 24), 13, BLUE, false, false);
                    button(c, &mut self.ui.hits, Act::Close, rect(329, 22, 69, 34), "取消", false, self.ui.hot);
                    button(c, &mut self.ui.hits, Act::Copy, rect(405, 22, 73, 34), "完成", true, self.ui.hot);
                }
            }
            _ => self.ui.panel(c, &self.s),
        }
        let dy = self
            .slide
            .map_or(0, |t| (-((1. - t.elapsed().as_secs_f32() / 0.16).clamp(0., 1.)).powi(3) * a.h as f32) as i32);
        c.present(self.h, a.x, a.y + dy, 255)
    }
    fn tick_frame(&mut self) -> io::Result<()> {
        let dt = self.timer.elapsed().as_secs_f32().min(0.06);
        self.timer = Instant::now();
        if self.slide.is_some_and(|t| t.elapsed().as_millis() > 160) {
            self.slide = None;
            move_to(self.h, self.area.x, self.area.y)
        }
        if let Some((t, peak)) = self.release {
            let x = t.elapsed().as_secs_f32();
            self.ui.age = x;
            let stiff = matches!(self.s.theme, 5 | 6);
            self.ui.pull =
                peak * (-x * if stiff { 31. } else { 14. }).exp() * (x * if stiff { 49. } else { 33. }).cos();
            if x > 0.6 {
                self.release = None;
                self.ui.burst.clear();
                self.ui.pull = 0.;
                self.fit_height(false);
            }
        }
        let want = if self.ui.hovered.is_some() { 1. } else { 0. };
        self.ui.lift += (want - self.ui.lift) * (dt * 24.).min(1.);
        if (want - self.ui.lift).abs() < 0.005 {
            self.ui.lift = want;
        }
        if self.release.is_none() && self.ui.lift == want {
            if let Some(t) = self.slide {
                let dy = -((1. - t.elapsed().as_secs_f32() / 0.16).clamp(0., 1.)).powi(3) * self.area.h as f32;
                move_to(self.h, self.area.x, self.area.y + dy as i32);
                return Ok(());
            }
            self.timer(FRAME, 0);
        }
        self.paint()
    }
    fn fit_height(&mut self, pull: bool) {
        self.area.h = screen(self.area.x, self.area.y, false)
            .0
            .h
            .min(((236 + self.s.rack().rods.len() as i32 * 29 + if pull { 235 } else { 0 }) as f32 * self.dpi) as i32)
    }
    fn pulse(&mut self) -> io::Result<()> {
        let (x, y) = cursor();
        let down = pressed(1) || pressed(2);
        let first = down && !self.outside;
        self.outside = down;
        if self.ui.page == Page::Hidden {
            if !self.s.trigger || self.s.focused() {
                return Ok(());
            }
            let (m, _) = screen(x, y, false);
            if y > m.y + 3 {
                self.edge = None;
                self.trigger_blocked = false;
                return Ok(());
            }
            if self.trigger_blocked {
                return Ok(());
            }
            let (sx, screen_id, t) = *self.edge.get_or_insert((x, m.x, Instant::now()));
            if screen_id != m.x {
                self.edge = None;
                return Ok(());
            }
            let dx = (x - sx).abs();
            if down
                || self.s.slide == 0 && t.elapsed().as_millis() >= 320
                || self.s.slide > 0 && dx * 100 >= (m.w - 1) * self.s.slide
            {
                self.edge = None;
                self.open(Page::Rack)?;
            }
            return Ok(());
        }
        if matches!(self.ui.page, Page::Editor | Page::Long) || self.down.is_some() {
            return Ok(());
        }
        let inside = self.area.hit(x, y);
        let in_pin = self.pins.iter().any(|p| unsafe { IsWindowVisible(p.hwnd) != 0 } && pos(p.hwnd).hit(x, y));
        if !inside && !in_pin && first && self.s.outside && self.ui.page == Page::Rack {
            self.close();
            return Ok(());
        }
        if self.ui.page == Page::Rack {
            if !inside && !in_pin && !down {
                let away = self.away.get_or_insert_with(Instant::now);
                if away.elapsed().as_millis() > 1250 {
                    self.close();
                    return Ok(());
                }
            } else {
                self.away = None
            }
            if !in_pin
                && (!inside || !matches!(self.ui.hot, Act::Card(..) | Act::Clip(..) | Act::Remove(..)))
                && self.hovered_since.elapsed().as_millis() > 400
            {
                self.pins.retain(|p| !p.preview)
            }
        }
        Ok(())
    }
    fn add_paths(&mut self, paths: Vec<String>, row: usize, mut slot: usize) -> io::Result<()> {
        self.undo = Some(self.s.clone());
        let mut added = 0;
        for path in paths {
            if !desk::is_local(&path) {
                continue;
            }
            let mut item = Item::from_file(path);
            if let Item::Image(p) = &item {
                if self.s.copy_imports {
                    let folder = self.root.join("Imported");
                    fs::create_dir_all(&folder)?;
                    let dest = folder.join(format!(
                        "{}-{}-{}",
                        now(),
                        added,
                        Path::new(p).file_name().unwrap_or_default().to_string_lossy()
                    ));
                    fs::copy(p, &dest)?;
                    item = Item::Image(dest.to_string_lossy().into_owned());
                }
                self.s.collect(item.path().into(), false, false);
            }
            if self.s.rack_mut().place(item, row, slot) {
                added += 1;
                slot = slot.saturating_add(1)
            }
        }
        self.ui.row = row;
        self.save()?;
        self.open(Page::Rack)?;
        if added == 0 {
            self.flash("挂载失败，请检查文件或杆上限")
        }
        Ok(())
    }
    fn fresh(&mut self, img: Canvas, external: Option<PathBuf>, auto: bool) -> io::Result<()> {
        let fingerprint = img
            .pixels()
            .iter()
            .step_by((img.pixels().len() / 8192).max(1))
            .fold((img.w as u64) << 32 | img.h as u64, |h, &x| h.wrapping_mul(1099511628211) ^ x as u64);
        if auto && self.last_image.is_some_and(|(last, t)| last == fingerprint && t.elapsed().as_millis() < 2000) {
            return Ok(());
        }
        let file = if let Some(p) = &external {
            p.to_string_lossy().into_owned()
        } else {
            records::save_picture(&self.root, &img)?
        };
        self.invalidate_undo();
        let hang = self.s.collect(file.clone(), external.is_none(), self.s.auto_hang);
        self.save()?;
        self.last_image = Some((fingerprint, Instant::now()));
        if !auto && !copy_image(self.h, &img, Some(&file)) {
            self.flash("已保存截图，剪贴板写入失败")
        }
        if hang
            && !self.s.focused()
            && (external.is_some() || self.s.image_feedback)
            && matches!(self.ui.page, Page::Hidden | Page::Rack)
        {
            self.ui.row = self.s.rack().default;
            self.open(Page::Rack)?;
        } else {
            self.paint()?
        }
        Ok(())
    }
    fn collect(&mut self) -> io::Result<()> {
        let id = unsafe { GetClipboardSequenceNumber() };
        if self.notified == id || self.s.focused() || self.captured {
            return Ok(());
        }
        self.notified = id;
        match read_clip(true, self.s.collect_image, self.s.collect_text) {
            Some(Clip::Image(img)) => self.fresh(img, None, true)?,
            Some(Clip::Text(text)) => {
                let len = self.s.texts.len();
                self.s.add_text(text);
                if self.s.texts.len() != len {
                    self.invalidate_undo();
                    self.change()?;
                    if self.s.text_feedback {
                        self.flash("文字已收进信封")
                    }
                }
            }
            None => {}
        }
        Ok(())
    }
    fn pin(&mut self, img: Canvas, label: Option<String>, item: Option<Item>, preview: bool) -> io::Result<()> {
        self.pins.retain(|p| !p.preview);
        if self.pins.len() >= 32 {
            return Err(io::Error::other("请先关闭部分贴图"));
        }
        let mut pin = Pin::new(img, label, preview, self.s.preview, self.group)?;
        if let Some(Item::Image(p)) = &item {
            pin.gif = paint::Gif::read(p);
            if let Some(g) = &pin.gif {
                unsafe {
                    SetTimer(pin.hwnd, 19, g.delay(), None);
                }
            }
        }
        pin.item = item;
        pin.scene = self.s.rack().id;
        self.pins.push(pin);
        if !preview {
            self.dirty_pins()
        }
        Ok(())
    }
    fn paste(&mut self) -> io::Result<()> {
        match read_clip(false, true, true) {
            Some(Clip::Image(c)) => self.pin(c, None, None, false)?,
            Some(Clip::Text(s)) => self.pin(desk::text_pin(&s)?, Some(s), None, false)?,
            None => self.flash("剪贴板中没有可贴出的内容"),
        }
        Ok(())
    }
    fn copy(&mut self, it: &Item) -> io::Result<()> {
        match it {
            Item::Image(p) => {
                let img = Canvas::load(p, 32768)?;
                self.notice_copy(copy_image(self.h, &img, Some(p)), true)
            }
            Item::File(p) => {
                if !shell(p, None) {
                    self.flash("无法打开文件或文件夹")
                }
            }
            Item::Link(p) => {
                if model::web(p) && !shell(p, None) {
                    self.flash("无法打开网址")
                }
            }
            Item::Note(_) => self.notice_copy(copy_text(self.h, it.name(&self.s)), false),
        }
        Ok(())
    }
    fn pin_item(&mut self, it: Item, preview: bool) -> io::Result<()> {
        match &it {
            Item::Image(p) => self.pin(Canvas::load(p, 32768)?, None, Some(it), preview)?,
            Item::Note(_) | Item::Link(_) => {
                let text = it.name(&self.s).to_owned();
                self.pin(desk::text_pin(&text)?, Some(text), Some(it), preview)?
            }
            _ => self.copy(&it)?,
        }
        Ok(())
    }
    fn remove(&mut self, items: Vec<Item>, only_images: bool) -> io::Result<()> {
        if items.is_empty() {
            return Ok(());
        }
        if items.iter().any(|i| self.s.shared_note(i))
            && !confirm("所选便签也在其他场景中使用。确定同时删除这些文字吗？")
        {
            return Ok(());
        }
        self.undo = None;
        let mut failed = 0;
        for it in items {
            if self.s.can_recycle(&self.root, &it) {
                if recycle(it.path()) {
                    self.s.forget(&it)
                } else {
                    failed += 1
                }
            } else if !only_images {
                if matches!(it, Item::Note(_)) {
                    self.s.forget(&it)
                } else {
                    self.s.rack_mut().remove(&it)
                }
            }
        }
        self.change()?;
        if failed != 0 {
            self.flash("部分截图无法移入回收站，已保留")
        }
        Ok(())
    }
    fn tray_menu(&mut self) -> io::Result<()> {
        let a = popup(
            self.h,
            &[
                (1, "展开 / 收起挂架", false),
                (2, "快捷操作", false),
                (3, "区域截图", false),
                (4, "延时 3 秒截图", false),
                (5, "剪贴板贴图", false),
                (6, "管理贴图", false),
                (0, "", false),
                (7, "图片篮子", false),
                (8, "文字信封", false),
                (9, "搜索全部", false),
                (10, "新建便签", false),
                (11, "添加图片或文件", false),
                (12, "添加文件夹", false),
                (13, "挂载网页", false),
                (0, "", false),
                (14, "工作场景", false),
                (15, "专注模式", self.s.focused()),
                (16, "外观材质", false),
                (17, "偏好设置", false),
                (18, "退出晾衣架", false),
            ],
        );
        let act = match a {
            1 => return self.toggle(),
            2 => Act::Go(Page::Home),
            3 => Act::Capture,
            4 => Act::Delay,
            5 => Act::Pin,
            6 => Act::PinMenu,
            7 => Act::Go(Page::Images),
            8 => Act::Go(Page::Texts),
            9 => Act::Go(Page::Search),
            10 => Act::Note,
            11 => Act::File,
            12 => Act::Folder,
            13 => Act::Link,
            14 => Act::Go(Page::Scenes),
            15 => Act::Focus,
            16 => Act::Go(Page::Themes),
            17 => Act::Go(Page::Settings),
            18 => Act::Quit,
            _ => Act::None,
        };
        self.action(act)
    }
    fn edit_note(&mut self, it: &Item) -> io::Result<()> {
        if let Some(text) = input("编辑便签", it.name(&self.s), true).filter(|v| !v.trim().is_empty()) {
            if let Some(n) = self.s.texts.iter_mut().find(|n| n.id == it.path()) {
                n.content = text;
                self.invalidate_undo();
                self.change()?
            }
        }
        Ok(())
    }
    fn menu_item(&mut self, it: Item) -> io::Result<()> {
        let image = matches!(it, Item::Image(_));
        let note = matches!(it, Item::Note(_));
        let mut opts = vec![(1, if note { "复制正文" } else { "打开" }, false)];
        if image {
            opts.extend([
                (2, "复制图片", false),
                (3, "固定大图", false),
                (4, "编辑图片", false),
                (5, "另存副本", false),
            ]);
        }
        if note {
            opts.extend([(4, "编辑便签", false), (3, "贴到桌面", false)]);
        }
        if !note {
            opts.push((6, if matches!(it, Item::Link(_)) { "复制网址" } else { "复制路径" }, false));
        }
        if matches!(it, Item::Image(_) | Item::File(_)) {
            opts.push((7, "打开位置", false));
        }
        let mounted = self.s.rack().locate(&it);
        opts.push((0, "", false));
        opts.push((8, "挂到或移动到其他杆…", false));
        if mounted.is_some() {
            opts.push((9, "常驻", self.s.rack().locked.contains(&it)));
            let label = if self.s.can_recycle(&self.root, &it) {
                "截图移到回收站"
            } else if note {
                "删除便签文字"
            } else {
                "取下，保留原件"
            };
            opts.push((10, label, false));
            if image {
                opts.extend([
                    (11, "取下左侧图片", false),
                    (12, "取下右侧图片", false),
                    (13, "取下其他图片", false),
                    (14, "取下本杆全部图片", false),
                ]);
            }
        }
        match popup(self.h, &opts) {
            1 => {
                if image {
                    shell(it.path(), None);
                } else {
                    self.copy(&it)?
                }
            }
            2 => self.copy(&it)?,
            3 => self.pin_item(it, false)?,
            4 if note => self.edit_note(&it)?,
            4 => self.edit(Canvas::load(it.path(), 32768)?, true)?,
            5 => {
                if let Some(dest) = choose(true, "png") {
                    Canvas::load(it.path(), 32768)?.save(Path::new(&dest))?
                }
            }
            6 => self.notice_copy(copy_text(self.h, it.path()), false),
            7 => {
                shell("explorer.exe", Some(&format!("/select,\"{}\"", it.path())));
            }
            8 => {
                if let Some(row) = self.pick_row() {
                    self.undo = Some(self.s.clone());
                    if !self.s.rack_mut().place(it, row, usize::MAX) {
                        self.flash("目标杆已满")
                    }
                    self.change()?
                }
            }
            9 => {
                self.undo = Some(self.s.clone());
                let v = &mut self.s.rack_mut().locked;
                if v.contains(&it) {
                    v.retain(|i| i != &it)
                } else {
                    v.push(it)
                }
                self.change()?
            }
            10 => self.remove(vec![it], false)?,
            a @ 11..=14 => {
                if let Some((row, idx)) = mounted {
                    self.undo = Some(self.s.clone());
                    let remove: Vec<_> = self.s.rack().rods[row]
                        .items
                        .iter()
                        .enumerate()
                        .filter(|(i, v)| {
                            matches!(v, Item::Image(_))
                                && match a {
                                    11 => *i < idx,
                                    12 => *i > idx,
                                    13 => *i != idx,
                                    _ => true,
                                }
                        })
                        .map(|(_, v)| v.clone())
                        .collect();
                    for item in remove {
                        self.s.rack_mut().remove(&item)
                    }
                    self.change()?
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn pick_row(&self) -> Option<usize> {
        let v: Vec<_> = self
            .s
            .rack()
            .rods
            .iter()
            .enumerate()
            .map(|(i, r)| (i as u32 + 1, r.name.as_str(), i == self.ui.target))
            .collect();
        popup(self.h, &v).checked_sub(1).map(|v| v as usize)
    }
    fn row_menu(&mut self, i: usize) -> io::Result<()> {
        let n = self.s.rack().rods.len();
        let r = &self.s.rack().rods[i];
        let name = r.name.clone();
        let result = popup(
            self.h,
            &[
                (1, "设为默认接收杆", i == self.s.rack().default),
                (2, "重命名", false),
                (3, "向上移动", false),
                (4, "向下移动", false),
                (5, "移除杆，保留原件", false),
            ],
        );
        let row = self.s.rack_mut();
        match result {
            1 => row.default = i,
            2 => {
                if let Some(v) = input("杆名称", &name, false).filter(|v| !v.trim().is_empty()) {
                    row.rods[i].name = v
                }
            }
            3 | 4 => {
                let k = if result == 3 { i.saturating_sub(1) } else { (i + 1).min(n - 1) };
                row.rods.swap(i, k);
                if row.default == i {
                    row.default = k
                } else if row.default == k {
                    row.default = i
                }
                self.ui.row = k
            }
            5 if n > 1 && confirm("移除此杆并保留原文件、图片记录和文字？") => {
                row.rods.remove(i);
                if i <= row.default {
                    row.default = row.default.saturating_sub(1)
                }
                self.ui.row = row.default;
            }
            _ => return Ok(()),
        }
        self.invalidate_undo();
        self.save()?;
        self.open(Page::Rack)
    }
    fn right(&mut self, a: Act) -> io::Result<()> {
        match a {
            Act::Card(r, i) | Act::Clip(r, i) | Act::Remove(r, i) => {
                self.menu_item(self.s.rack().rods[r].items[i].clone())?
            }
            Act::Entry(i) | Act::Select(i) => self.menu_item(self.ui.list[i].clone())?,
            Act::Row(r) => self.row_menu(r)?,
            Act::Scene(i) => {
                match popup(self.h, &[(1, "重命名场景", false), (2, "删除此场景", false)]) {
                    1 => {
                        if let Some(v) =
                            input("场景名称", &self.s.scenes[i].name, false).filter(|s| !s.trim().is_empty())
                        {
                            self.s.scenes[i].name = v
                        }
                    }
                    2 if self.s.scenes.len() > 1 && confirm("确认删除此场景吗？原文件和共享的文字及图片会保留。") =>
                    {
                        self.s.scenes.remove(i);
                        if i <= self.s.scene {
                            self.s.scene = self.s.scene.saturating_sub(1)
                        }
                        self.ui.row = self.s.rack().default
                    }
                    _ => return Ok(()),
                }
                self.undo = None;
                self.change()?;
                self.switch_pins()
            }
            _ if self.ui.page == Page::Editor => self.close(),
            _ => self.tray_menu()?,
        }
        Ok(())
    }
    fn action(&mut self, a: Act) -> io::Result<()> {
        let p = self.ui.page;
        if p == Page::Editor {
            return self.edit_action(a);
        }
        if p == Page::Long {
            return self.scroll_action(a);
        }
        if matches!(
            a,
            Act::Add | Act::Note | Act::Link | Act::Theme(_) | Act::Switch(_) | Act::Number(_) | Act::Key | Act::Focus
        ) {
            self.invalidate_undo()
        }
        match a {
            Act::Go(to) => return self.open(to),
            Act::Close => self.close(),
            Act::Quit => unsafe { PostQuitMessage(0) },
            Act::File | Act::Folder => {
                let file = if a == Act::File { choose(false, "") } else { directory() };
                if let Some(path) = file {
                    return self.add_paths(vec![path], self.ui.target, usize::MAX);
                }
            }
            Act::Add => {
                let n = self.s.rack().rods.len();
                if n < MAX_ROPES {
                    self.s.rack_mut().rods.push(Rod { name: format!("绳子 {}", n + 1), items: vec![] });
                    self.ui.row = n;
                    self.save()?;
                    self.open(Page::Rack)?;
                }
            }
            Act::Row(i) => {
                self.ui.row = i;
                self.ui.target = i;
                self.ui.hovered = None;
                self.paint()?
            }
            Act::Note | Act::Link => {
                let row = self.ui.target;
                if self.s.rack().rods[row].items.len() >= CAPACITY {
                    self.flash("目标杆已满");
                    return Ok(());
                }
                if let Some(v) =
                    input(if a == Act::Note { "新建便签 · Ctrl+Enter 保存" } else { "挂载网址" }, "", a == Act::Note)
                {
                    let item = if a == Act::Note {
                        self.s.add_text(v).map(Item::Note)
                    } else if model::web(v.trim()) {
                        Some(Item::Link(v.trim().into()))
                    } else {
                        None
                    };
                    if let Some(item) = item {
                        self.s.rack_mut().place(item, row, usize::MAX);
                        self.ui.row = row;
                        self.save()?;
                        self.open(Page::Rack)?
                    } else {
                        self.flash("请输入有效的文字或网址")
                    }
                }
            }
            Act::Theme(i) => {
                self.s.theme = i;
                self.change()?
            }
            Act::AddScene => {
                if self.s.scenes.len() < 8 {
                    if let Some(n) = input("新建工作场景", "新场景", false).filter(|s| !s.trim().is_empty()) {
                        self.s.scenes.push(Scene::new(n));
                        self.action(Act::Scene(self.s.scenes.len() - 1))?
                    }
                } else {
                    self.flash("最多可以创建八个场景")
                }
            }
            Act::Scene(i) => {
                self.s.scene = i;
                self.ui.row = self.s.rack().default;
                self.undo = None;
                self.save()?;
                self.switch_pins();
                self.open(Page::Rack)?
            }
            Act::Root => {
                shell(&self.root.to_string_lossy(), None);
            }
            Act::Export => {
                if let Some(path) = choose(true, "json") {
                    if Path::new(&path).starts_with(&self.root) {
                        return Err(io::Error::other("请选择应用数据目录以外的文件"));
                    }
                    self.s.save(Path::new(&path))?;
                    self.flash("备份已保存")
                }
            }
            Act::Import => {
                if let Some(path) = choose(false, "json") {
                    let next = State::read(Path::new(&path), true)?;
                    if confirm(&format!(
                        "备份中有 {} 个场景、{} 张图片和 {} 条文字。替换预览版当前配置和记录？原文件不会被删除。",
                        next.scenes.len(),
                        next.images.len(),
                        next.texts.len()
                    )) {
                        if self.pins.iter().any(|p| !p.preview) {
                            self.flash("请先保存并关闭独立贴图，再导入备份");
                            return Ok(());
                        }
                        self.undo = None;
                        self.s = next;
                        self.ui.row = self.s.rack().default;
                        self.ui.cache.clear();
                        self.save()?;
                        self.sync();
                        self.paint()?;
                        self.flash("已导入备份")
                    }
                }
            }
            Act::Switch(i) => {
                let s = &mut self.s;
                let v = match i {
                    0 => &mut s.image_feedback,
                    1 => &mut s.text_feedback,
                    2 => &mut s.collect_image,
                    3 => &mut s.collect_text,
                    4 => &mut s.auto_hang,
                    5 => &mut s.watch,
                    6 => &mut s.hover,
                    7 => &mut s.outside,
                    8 => &mut s.trigger,
                    9 => &mut s.double_open,
                    10 => &mut s.basket,
                    11 => &mut s.envelope,
                    12 => &mut s.click_copy,
                    13 => &mut s.click_open,
                    14 => &mut s.copy_imports,
                    _ => return Ok(()),
                };
                *v = !*v;
                records::log(&self.root, &format!("设置变更 项目={i} 开启={v}"));
                self.save()?;
                if matches!(i, 2 | 3 | 5 | 8) {
                    self.sync()
                }
                self.paint()?
            }
            Act::Number(i) => {
                let s = &mut self.s;
                let (name, value, min, max) = match i {
                    0 => ("横向滑动距离占屏百分比，0 为停靠触发", &mut s.slide, 0, 100),
                    1 => ("预览占屏百分比", &mut s.preview, 30, 95),
                    2 => ("悬停放大百分比", &mut s.zoom, 0, 50),
                    3 => ("最小缩略图宽度", &mut s.min, 40, s.max),
                    _ => ("最大缩略图宽度", &mut s.max, s.min, 240),
                };
                if let Some(n) = ask_number(name, *value, min, max) {
                    *value = n;
                    self.change()?
                }
            }
            Act::Autostart => {
                self.ui.startup = startup(Some(!self.ui.startup));
                self.paint()?
            }
            Act::Key => {
                let label = |k: u32, m: u32| {
                    format!(
                        "{}{}{}{}{}",
                        if m & 2 != 0 { "Ctrl+" } else { "" },
                        if m & 1 != 0 { "Alt+" } else { "" },
                        if m & 4 != 0 { "Shift+" } else { "" },
                        if m & 8 != 0 { "Win+" } else { "" },
                        char::from_u32(k).unwrap_or('?')
                    )
                };
                let k1 = format!("展开挂架   {}", label(self.s.shortcut_key, self.s.shortcut_mod));
                let k2 = format!("区域截图   {}", label(self.s.capture_key, self.s.capture_mod));
                let cmd = popup(
                    self.h,
                    &[
                        (1, &k1, false),
                        (2, &k2, false),
                        (3, "启用全局快捷键", self.s.shortcuts),
                        (0, "", false),
                        (4, "允许拖到其他应用", self.s.drag_out),
                        (5, "搜索 Ctrl+Alt+Space · 贴图 Ctrl+Alt+V", false),
                    ],
                );
                if cmd == 3 {
                    self.s.shortcuts = !self.s.shortcuts
                } else if cmd == 4 {
                    self.s.drag_out = !self.s.drag_out
                } else if cmd == 1 || cmd == 2 {
                    let (key, mods) = if cmd == 1 {
                        (&mut self.s.shortcut_key, &mut self.s.shortcut_mod)
                    } else {
                        (&mut self.s.capture_key, &mut self.s.capture_mod)
                    };
                    let Some(v) = input("快捷键 · 例如 Ctrl+Shift+S", &label(*key, *mods), false) else {
                        return Ok(());
                    };
                    let mut mask = 0;
                    let mut code = 0;
                    for part in v.to_ascii_uppercase().split('+') {
                        match part.trim() {
                            "CTRL" => mask |= 2,
                            "ALT" => mask |= 1,
                            "SHIFT" => mask |= 4,
                            "WIN" => mask |= 8,
                            t if t.len() == 1 && t.as_bytes()[0].is_ascii_alphanumeric() && code == 0 => {
                                code = t.as_bytes()[0] as u32
                            }
                            _ => return Err(io::Error::other("请使用修饰键和一个字母或数字")),
                        }
                    }
                    if mask == 0 || code == 0 {
                        return Err(io::Error::other("请包含 Ctrl、Alt、Shift 或 Win"));
                    }
                    *key = code;
                    *mods = mask;
                } else {
                    return Ok(());
                }
                self.save()?;
                self.sync();
                if self.ui.conflict {
                    self.flash("部分快捷键已占用，请更换组合")
                }
                self.paint()?
            }
            Act::Focus => {
                let v = popup(
                    self.h,
                    &[
                        (1, "专注 15 分钟", false),
                        (2, "专注 60 分钟", false),
                        (3, "持续专注", false),
                        (4, "退出专注", false),
                    ],
                );
                self.s.focus_until = match v {
                    1 => now() + 900000,
                    2 => now() + 3600000,
                    3 => u64::MAX,
                    4 => 0,
                    _ => return Ok(()),
                };
                self.save()?;
                self.sync();
                self.paint()?
            }
            Act::Clip(r, i) => self.pin_item(self.s.rack().rods[r].items[i].clone(), false)?,
            Act::Remove(r, i) => self.remove(vec![self.s.rack().rods[r].items[i].clone()], false)?,
            Act::Card(r, i) => {
                if r != self.ui.row {
                    return self.action(Act::Row(r));
                }
                let it = self.s.rack().rods[r].items[i].clone();
                match it {
                    Item::Image(_) if !self.s.click_copy => {}
                    Item::Note(_) | Item::Image(_) if self.s.double_open || matches!(it, Item::Note(_)) => {
                        self.copy_later = Some(it);
                        self.timer(CLICK, unsafe { GetDoubleClickTime() })
                    }
                    Item::File(_) if !self.s.click_open => {}
                    _ => self.copy(&it)?,
                }
            }
            Act::Query => {
                if let Some(q) = input("输入关键词，清空以显示全部", &self.ui.query, false) {
                    self.ui.query = q;
                    self.ui.index = 0;
                    self.ui.refresh(&self.s);
                    self.paint()?
                }
            }
            Act::Filters => {
                let mode = popup(
                    self.h,
                    &[(1, "全部图片", false), (2, "自动截图", false), (3, "手动图片", false), (4, "待挂图片", false)],
                );
                if mode != 0 {
                    self.ui.pending = mode == 4;
                    self.ui.filter = if mode <= 3 { mode as usize - 1 } else { 0 };
                    self.ui.index = 0;
                    self.ui.refresh(&self.s);
                    self.paint()?
                }
            }
            Act::Prev | Act::Next => {
                self.ui.index = if a == Act::Prev {
                    self.ui.index.saturating_sub(1)
                } else {
                    (self.ui.index + 1).min(self.ui.list.len().saturating_sub(1) / self.ui.page_size)
                };
                self.ui.focus = self.ui.index * self.ui.page_size;
                self.paint()?
            }
            Act::Entry(i) => {
                let it = self.ui.list[i].clone();
                if p == Page::Images {
                    self.pin_item(it, false)?
                } else {
                    if p == Page::Search {
                        self.close()
                    }
                    self.copy(&it)?
                }
            }
            Act::Select(i) => {
                if !self.ui.selected.insert(i) {
                    self.ui.selected.remove(&i);
                }
                self.paint()?
            }
            Act::SelectAll => {
                if self.ui.list.len() == self.ui.selected.len() {
                    self.ui.selected.clear()
                } else {
                    self.ui.selected.extend(0..self.ui.list.len())
                }
                self.paint()?
            }
            Act::Target => {
                if let Some(r) = self.pick_row() {
                    self.ui.target = r;
                    self.paint()?
                }
            }
            Act::Hang | Act::Delete | Act::Forget | Act::Date => {
                let mut selected: Vec<_> = self
                    .ui
                    .list
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| self.ui.selected.contains(i))
                    .map(|(_, i)| i.clone())
                    .collect();
                if a == Act::Date {
                    let Some(d) = input("清空当日及之前的文字 · 年-月-日", &date(now()), false) else {
                        return Ok(());
                    };
                    if !valid_date(&d) {
                        return Err(io::Error::other("请填写有效的日期，格式为 YYYY-MM-DD"));
                    }
                    selected =
                        self.s.texts.iter().filter(|t| date(t.created) <= d).map(|t| Item::Note(t.id.clone())).collect()
                }
                if selected.is_empty() {
                    self.flash("没有选中可操作的项目");
                    return Ok(());
                }
                if a == Act::Delete || a == Act::Date {
                    if p == Page::Texts {
                        if !confirm(&format!("确认删除 {} 条文字及各场景引用？", selected.len())) {
                            return Ok(());
                        }
                    } else if selected.iter().all(|i| !self.s.can_recycle(&self.root, i)) {
                        self.flash("仅本版创建的截图可移到回收站");
                        return Ok(());
                    }
                    self.remove(selected, p == Page::Images)?
                } else {
                    self.undo = Some(self.s.clone());
                    let mut count = 0;
                    for it in selected {
                        if a == Act::Forget {
                            self.s.forget(&it);
                            count += 1
                        } else if self.s.rack_mut().place(it, self.ui.target, usize::MAX) {
                            count += 1
                        }
                    }
                    self.change()?;
                    self.flash(&format!("已处理 {count} 项"))
                }
            }
            Act::Undo => {
                if let Some(before) = self.undo.take() {
                    self.s = before;
                    self.save()?;
                    self.paint()?;
                    self.flash("已撤销")
                } else {
                    self.flash("当前没有可撤销的操作")
                }
            }
            Act::Pin => self.paste()?,
            Act::Capture => self.capture()?,
            Act::Delay => {
                self.close();
                self.timer(LATER, 3000)
            }
            Act::PinMenu => self.manage_pins()?,
            _ => {}
        }
        Ok(())
    }
    fn manage_pins(&mut self) -> io::Result<()> {
        let act = popup(
            self.h,
            &[
                (1, "显示当前组", false),
                (2, "隐藏全部贴图", false),
                (3, "解除鼠标穿透", false),
                (4, "恢复上次关闭的贴图", false),
                (0, "", false),
                (5, "贴图组 1", self.group == 0),
                (6, "贴图组 2", self.group == 1),
                (7, "贴图组 3", self.group == 2),
            ],
        );
        if (5..=7).contains(&act) {
            self.group = act as usize - 5
        }
        for p in &mut self.pins {
            match act {
                1 | 5..=7 => {
                    if p.group == self.group && p.scene == self.s.rack().id {
                        show(p.hwnd, false)
                    } else {
                        hide(p.hwnd)
                    }
                }
                2 => hide(p.hwnd),
                3 => p.pass(false),
                _ => {}
            }
        }
        if act == 4 {
            if let Some(mut pin) = self.last_pin.take() {
                pin.group = self.group;
                pin.snapshot = None;
                show(pin.hwnd, false);
                self.pins.push(pin)
            } else {
                self.flash("没有最近关闭的贴图")
            }
        }
        if act != 0 {
            self.dirty_pins()
        }
        Ok(())
    }
    fn pin_action(&mut self, i: usize, mut a: Act) -> io::Result<()> {
        if a == Act::PinMenu {
            let p = &self.pins[i];
            a = match popup(
                p.hwnd,
                &[
                    (1, "复制贴图    Ctrl+C", false),
                    (2, "复制原文    Ctrl+Shift+C", false),
                    (3, "标注    空格", false),
                    (4, "另存为…", false),
                    (5, "顺时针旋转", false),
                    (6, "水平翻转", false),
                    (7, "鼠标穿透    P", p.through),
                    (8, "缩略图", p.mini),
                    (9, "关闭贴图", false),
                    (10, "移到下一组", false),
                    (11, "从剪贴板替换", false),
                    (12, "打印…   Ctrl+P", false),
                ],
            ) {
                1 => Act::Copy,
                2 => Act::Note,
                3 => Act::Edit,
                4 => Act::Save,
                5 => Act::Number(0),
                6 => Act::Number(2),
                7 => Act::Opacity,
                8 => Act::Lock,
                9 => Act::Close,
                10 => Act::Scene(0),
                11 => Act::Pin,
                12 => Act::Print,
                _ => Act::None,
            };
        }
        let pin = &mut self.pins[i];
        match a {
            Act::Close => {
                let p = self.pins.remove(i);
                hide(p.hwnd);
                if !p.preview {
                    self.last_pin = Some(p)
                }
            }
            Act::Copy => {
                let ok = copy_image(self.h, &pin.img, None);
                self.notice_copy(ok, true)
            }
            Act::Note => {
                if let Some(s) = &pin.label {
                    let ok = copy_text(self.h, s);
                    self.notice_copy(ok, false)
                } else {
                    self.flash("这张贴图没有原文")
                }
            }
            Act::Lock => {
                if pin.preview {
                    pin.fixed()
                } else {
                    pin.mini = !pin.mini
                }
                pin.draw(false)?
            }
            Act::Save => {
                if let Some(dest) = choose(true, "png") {
                    pin.img.save(Path::new(&dest))?
                }
            }
            Act::Print => pin.img.print(pin.hwnd)?,
            Act::Opacity => {
                pin.pass(!pin.through);
                if pin.through {
                    self.flash("可从托盘的管理贴图中解除穿透")
                }
            }
            Act::Number(n) => {
                pin.gif = None;
                pin.img = pin.img.rotate(n as u8)?;
                pin.snapshot = None;
                pin.draw(false)?
            }
            Act::Scene(_) => {
                pin.group = (pin.group + 1) % 3;
                hide(pin.hwnd);
            }
            Act::Pin => {
                match read_clip(false, true, true) {
                    Some(Clip::Image(img)) => {
                        pin.img = img;
                        pin.label = None
                    }
                    Some(Clip::Text(s)) => {
                        pin.img = desk::text_pin(&s)?;
                        pin.label = Some(s)
                    }
                    _ => return Ok(()),
                }
                pin.snapshot = None;
                pin.gif = None;
                pin.draw(true)?
            }
            Act::Edit => {
                pin.fixed();
                let img = pin.img.crop(pin.img.area())?;
                let h = pin.hwnd;
                self.edit(img, true)?;
                self.saved_pin = Some(h);
                if let Some(ed) = self.ed.as_mut() {
                    ed.pin_edit = true
                }
                self.paint()?;
            }
            _ => {}
        }
        if !matches!(a, Act::None | Act::Save | Act::Copy | Act::Print | Act::Note) {
            self.dirty_pins()
        }
        Ok(())
    }
    fn capture(&mut self) -> io::Result<()> {
        self.close();
        hide(self.tip);
        let (a, _) = monitor(false);
        unsafe {
            GdiFlush();
        }
        std::thread::sleep(Duration::from_millis(45));
        let windows = candidates(a);
        let img = Canvas::capture(a)?;
        self.edit(img, false)?;
        self.area = a;
        let (x, y) = cursor();
        if let Some(ed) = &mut self.ed {
            ed.candidates = windows;
            ed.pointer = (x - a.x, y - a.y)
        }
        self.paint()
    }
    fn edit(&mut self, img: Canvas, existing: bool) -> io::Result<()> {
        self.close();
        let (a, _) = monitor(false);
        let editor = if existing { Editor::existing(img, a.w, a.h)? } else { Editor::new(img, false) };
        self.ed = Some(editor);
        self.area = a;
        self.ui.page = Page::Editor;
        self.dpi = 1.;
        self.captured = true;
        self.timer(PULSE, 0);
        self.paint()?;
        show(self.h, true);
        Ok(())
    }
    fn edit_action(&mut self, a: Act) -> io::Result<()> {
        let Some(ed) = &mut self.ed else { return Ok(()) };
        match a {
            Act::Mark(10) => ed.white = !ed.white,
            Act::Print => {
                if ed.area.w > 0 && ed.area.h > 0 {
                    ed.export()?.print(self.h)?
                }
            }
            Act::Mark(i) => ed.tool = i,
            Act::Color(i) => ed.color = i,
            Act::UndoMark => ed.undo(),
            Act::RedoMark => ed.redo(),
            Act::Close => {
                self.close();
                return Ok(());
            }
            Act::Scroll if ed.drawn() || ed.editing => ed.flash = "长截图需要未标注的屏幕选区".into(),
            Act::Scroll => {
                let r = ed.area.shifted(self.area.x, self.area.y);
                if r.w < 32 || r.h < 64 || r.w as i64 * r.h as i64 > 15_000_000 {
                    ed.flash = "请调整选区，最小 32 × 64，最大 1500 万像素".into()
                } else {
                    let stitch = Stitch::start(&ed.export()?);
                    hide(self.h);
                    self.ed = None;
                    let t =
                        unsafe { GetAncestor(WindowFromPoint(POINT { x: r.x + r.w / 2, y: r.y + r.h / 2 }), GA_ROOT) };
                    self.long = Some((stitch, r, t));
                    self.ui.page = Page::Long;
                    let m = self.area;
                    let y = if r.y + r.h + 80 < m.y + m.h { r.y + r.h + 1 } else { r.y - 79 };
                    let hidden = y < m.y;
                    self.area = rect((r.x + r.w - 500).max(m.x), y.max(m.y), 500, 78);
                    let (esc, f8) = unsafe {
                        (RegisterHotKey(self.h, 5, MOD_NOREPEAT, 27), RegisterHotKey(self.h, 6, MOD_NOREPEAT, 119))
                    };
                    if hidden && (esc == 0 || f8 == 0) {
                        self.close();
                        return Err(io::Error::other("快捷键冲突，请缩小选区给控制条留出空间"));
                    }
                    if !hidden {
                        self.paint()?;
                        show(self.h, false)
                    }
                    self.timer(SNIP, 175);
                    return Ok(());
                }
            }
            Act::Copy | Act::Pin | Act::Save => {
                if ed.area.w < 1 || ed.area.h < 1 {
                    return Ok(());
                }
                let img = ed.export()?;
                let existing = ed.editing;
                if a == Act::Save {
                    if let Some(dest) = choose(true, "png") {
                        img.save(Path::new(&dest))?;
                        ed.flash = "副本已保存".into()
                    }
                } else {
                    let pin = self.saved_pin;
                    self.close();
                    if a == Act::Pin {
                        return self.pin(img, None, None, false);
                    }
                    if let Some(pin) = pin.and_then(|h| self.pins.iter_mut().find(|p| p.hwnd == h)) {
                        pin.img = img;
                        pin.gif = None;
                        pin.snapshot = None;
                        pin.draw(false)?;
                        self.dirty_pins();
                        return Ok(());
                    }
                    if existing {
                        self.notice_copy(copy_image(self.h, &img, None), true);
                        return Ok(());
                    }
                    return self.fresh(img, None, false);
                }
            }
            _ => {}
        }
        self.paint()
    }
    fn sample(&mut self) -> io::Result<()> {
        let Some((s, r, target)) = &mut self.long else { return Ok(()) };
        let current = unsafe { GetAncestor(WindowFromPoint(POINT { x: r.x + r.w / 2, y: r.y + r.h / 2 }), GA_ROOT) };
        if current != *target || current.is_null() {
            s.status = "窗口已变化，暂停采集";
            self.timer(SNIP, 0);
            return self.paint();
        }
        let prev = s.status;
        let updated = s.push(&Canvas::capture(*r)?);
        if updated || prev != s.status {
            self.paint()?
        }
        Ok(())
    }
    fn scroll_action(&mut self, a: Act) -> io::Result<()> {
        if a == Act::Close {
            self.close();
            return Ok(());
        }
        if a == Act::Copy {
            self.sample()?;
            let Some((s, _, _)) = &self.long else { return Ok(()) };
            if (s.frames == 1 || s.status.starts_with("未对齐") || s.status.starts_with("窗口已变化"))
                && !confirm("最后一屏未能确认拼接。只保存已匹配的部分吗？")
            {
                return Ok(());
            }
            let output = s.output()?;
            self.close();
            self.fresh(output, None, false)?
        }
        Ok(())
    }
    fn key(&mut self, k: usize) -> io::Result<()> {
        let ctrl = unsafe { GetKeyState(17) < 0 };
        let shift = unsafe { GetKeyState(16) < 0 };
        if k == 27 {
            self.close();
            return Ok(());
        }
        if let Some(ed) = &mut self.ed {
            if (37..=40).contains(&k) && self.down.is_none() {
                let n = if shift { 10 } else { 1 };
                ed.adjust(n * ((k == 39) as i32 - (k == 37) as i32), n * ((k == 40) as i32 - (k == 38) as i32), ctrl);
                return self.paint();
            }
            if ctrl && k == 65 {
                ed.area = ed.bounds();
                ed.guide = true;
                return self.paint();
            }
            if ctrl && k == 67 && ed.pin_edit && ed.area.w > 0 && ed.area.h > 0 {
                let image = ed.export()?;
                self.notice_copy(copy_image(self.h, &image, None), true);
                return Ok(());
            }
            if !ctrl && k == 67 {
                let (x, y) = ed.pointer;
                if ed.source.area().hit(x, y) {
                    let col = ed.source.pixels()[(y * ed.source.w + x) as usize];
                    let v = if shift {
                        format!("rgb({}, {}, {})", col >> 16 & 255, col >> 8 & 255, col & 255)
                    } else {
                        format!("#{:06X}", col & 0xffffff)
                    };
                    self.notice_copy(copy_text(self.h, &v), false)
                }
                return Ok(());
            }
            let a = match (ctrl, k) {
                (true, 90) => Act::UndoMark,
                (true, 89) => Act::RedoMark,
                (true, 83) => Act::Save,
                (true, 80) => Act::Print,
                (true, 67) | (_, 13) => Act::Copy,
                (_, 114) | (true, 84) => Act::Pin,
                (_, 76) => Act::Scroll,
                (_, 87) => Act::Mark(10),
                (_, 32) => {
                    ed.guide = !ed.guide;
                    return self.paint();
                }
                _ => {
                    if let Some(i) = b"VFOIABHTMG".iter().position(|&b| b as usize == k) {
                        Act::Mark(i)
                    } else {
                        Act::None
                    }
                }
            };
            return self.edit_action(a);
        }
        if self.ui.page == Page::Long && k == 119 {
            return self.scroll_action(Act::Copy);
        }
        if matches!(self.ui.page, Page::Images | Page::Search | Page::Texts) {
            if ctrl && k == 65 {
                return self.action(Act::SelectAll);
            }
            if ctrl && k == 70 {
                return self.action(Act::Query);
            }
            if self.ui.page == Page::Search && !self.ui.list.is_empty() && matches!(k, 38 | 40) {
                self.ui.focus = if k == 38 {
                    self.ui.focus.saturating_sub(1)
                } else {
                    (self.ui.focus + 1).min(self.ui.list.len() - 1)
                };
                self.ui.index = self.ui.focus / self.ui.page_size;
                return self.paint();
            }
            if k == 13 && !self.ui.list.is_empty() {
                return self.action(Act::Entry(self.ui.focus));
            }
            if k == 46 && self.ui.page != Page::Search {
                return self.action(Act::Delete);
            }
        }
        if ctrl && k == 90 {
            return self.action(Act::Undo);
        }
        Ok(())
    }
    fn mouse(&mut self, m: &MSG, x: i32, y: i32) -> io::Result<()> {
        let page = self.ui.page;
        let a = hit(&self.ui.hits, x, y);
        if self.captured && matches!(m.message, WM_LBUTTONDOWN | WM_RBUTTONUP) && page == Page::Long && a == Act::None {
            return Ok(());
        }
        match m.message {
            WM_LBUTTONDBLCLK => {
                self.timer(CLICK, 0);
                self.copy_later = None;
                if let Act::Card(r, i) = a {
                    let it = &self.s.rack().rods[r].items[i];
                    if matches!(it, Item::Note(_)) {
                        self.edit_note(&it.clone())?
                    } else if matches!(it, Item::Image(_)) && self.s.double_open {
                        shell(it.path(), None);
                    }
                } else if page == Page::Editor && a == Act::None {
                    self.edit_action(Act::Copy)?
                }
            }
            WM_LBUTTONDOWN => {
                self.timer(HOVER, 0);
                self.hovered_since = Instant::now();
                let w = (self.area.w as f32 / self.dpi) as i32;
                if page == Page::Rack && a == Act::None {
                    if let Some(i) = self.ui.row_at(&self.s, x, y, w) {
                        if !self.s.rack().rods[i].items.is_empty() {
                            self.ui.row = i;
                            self.ui.anchor = x as f32 / w as f32;
                            self.pulling = true;
                            self.release = None;
                            self.fit_height(true)
                        }
                    }
                }
                if page == Page::Editor && a == Act::None {
                    let e = self.ed.as_mut().unwrap();
                    let text =
                        if e.tool == 7 { input("标注文字", "", false).unwrap_or_default() } else { String::new() };
                    e.begin((x, y), text);
                    if e.tool == 7 {
                        return self.paint();
                    }
                }
                if !matches!(page, Page::Rack | Page::Editor | Page::Long) && y < 80 && a == Act::None {
                    let p = cursor();
                    self.moving = Some((p.0 - self.area.x, p.1 - self.area.y))
                }
                self.down = Some((a, x, y, Instant::now()));
                unsafe {
                    SetCapture(self.h);
                }
            }
            WM_MOUSEMOVE => {
                if let Some((dx, dy)) = self.moving {
                    let (mx, my) = cursor();
                    self.area.x = mx - dx;
                    self.area.y = my - dy;
                    move_to(self.h, self.area.x, self.area.y);
                    return Ok(());
                }
                if let Some(e) = &mut self.ed {
                    e.pointer = (x, y);
                    if self.down.is_some_and(|d| d.0 == Act::None) {
                        e.drag((x, y));
                        return self.paint();
                    }
                    if e.area.w == 0 {
                        return self.paint();
                    }
                }
                if self.pulling {
                    if let Some((_, _, sy, _)) = self.down {
                        self.ui.pull = stretch(self.s.theme, (y - sy) as f32)
                    }
                    return self.paint();
                }
                if let Some((Act::Card(row, i), sx, sy, _)) = self.down {
                    if (sx - x).abs() + (sy - y).abs() > 6 || self.ui.motion.is_some() {
                        if y > 164 + self.s.rack().rods.len() as i32 * 29 && self.s.drag_out {
                            let item = self.s.rack().rods[row].items[i].clone();
                            if matches!(item, Item::Image(_) | Item::File(_)) {
                                self.close();
                                return drag_out(item.path());
                            }
                        }
                        self.ui.motion = Some((row, i, x, y));
                        self.ui.drop =
                            self.ui.row_at(&self.s, x, y, (self.area.w as f32 / self.dpi) as i32).map(|r| (r, x));
                        return self.paint();
                    }
                }
                let row = if page == Page::Rack {
                    self.ui.row_at(&self.s, x, y, (self.area.w as f32 / self.dpi) as i32)
                } else {
                    None
                };
                if self.ui.hot != a || row.is_some_and(|i| i != self.ui.row) {
                    self.ui.hot = a;
                    if page == Page::Rack {
                        if let Some(i) = row {
                            self.ui.row = i;
                            self.ui.target = i
                        }
                        self.ui.hovered = match a {
                            Act::Card(r, i) | Act::Clip(r, i) | Act::Remove(r, i) => Some((r, i)),
                            _ => None,
                        };
                        self.hovered_since = Instant::now();
                        self.timer(HOVER, if self.s.hover && matches!(a, Act::Card(..)) { 380 } else { 0 });
                        self.animate()
                    }
                    self.paint()?
                }
            }
            WM_LBUTTONUP => {
                let Some((start, _, sy, time)) = self.down.take() else { return Ok(()) };
                release_mouse();
                if self.moving.take().is_some() {
                    return Ok(());
                }
                if self.pulling {
                    self.pulling = false;
                    self.ui.pull = stretch(self.s.theme, (y - sy) as f32);
                    let row = self.ui.row;
                    if y - sy >= 180 {
                        let items = self.s.rack().rods[row].items.clone();
                        let snapshot = self
                            .ui
                            .hits
                            .iter()
                            .filter_map(|&(r, a)| {
                                if let Act::Card(rr, i) = a {
                                    if rr == row {
                                        return Some((items[i].clone(), r));
                                    }
                                    None
                                } else {
                                    None
                                }
                            })
                            .collect::<Vec<_>>();
                        self.ui.reset_sprites();
                        self.remove(items, false)?;
                        self.ui.burst =
                            snapshot.into_iter().filter(|(it, _)| self.s.rack().locate(it).is_none()).collect();
                    }
                    self.ui.age = 0.;
                    self.release = Some((Instant::now(), self.ui.pull));
                    self.animate();
                    return self.paint();
                }
                if let Some((r, i, _, _)) = self.ui.motion.take() {
                    self.ui.drop = None;
                    if let Some(row) = self.ui.row_at(&self.s, x, y, (self.area.w as f32 / self.dpi) as i32) {
                        let slot = self.ui.slot(row, x, Some((r, i)));
                        if let Some(it) = self.s.rack().rods.get(r).and_then(|rr| rr.items.get(i)).cloned() {
                            self.undo = Some(self.s.clone());
                            if !self.s.rack_mut().place(it, row, slot) {
                                self.flash("目标杆已满")
                            }
                            self.ui.row = row;
                            self.save()?;
                        }
                    }
                    return self.paint();
                }
                if let Some(e) = &mut self.ed {
                    if start == Act::None {
                        e.end((x, y));
                        return self.paint();
                    }
                }
                if page == Page::Rack && start == Act::None && a == Act::None && self.s.outside {
                    self.close();
                    return Ok(());
                }
                if a == start {
                    if let Act::Card(r, i) = a {
                        let it = &self.s.rack().rods[r].items[i];
                        if time.elapsed().as_millis() > 560 && matches!(it, Item::Image(_)) {
                            return self.edit(Canvas::load(it.path(), 32768)?, true);
                        }
                    }
                    self.action(a)?
                }
            }
            WM_RBUTTONUP => {
                if page == Page::Rack
                    || page == Page::Editor
                    || matches!(a, Act::Scene(_) | Act::Entry(_) | Act::Select(_))
                {
                    self.right(a)?
                }
            }
            WM_MBUTTONUP => {
                if let Act::Card(r, i) = a {
                    self.pin_item(self.s.rack().rods[r].items[i].clone(), false)?
                }
            }
            WM_MOUSEWHEEL => {
                let d = if (m.wParam >> 16) as i16 > 0 { -1 } else { 1 };
                if page == Page::Rack {
                    self.ui.offset = (self.ui.offset + d * 90).clamp(0, 13000);
                    self.paint()?
                } else if matches!(page, Page::Images | Page::Texts | Page::Search) {
                    self.action(if d == 1 { Act::Next } else { Act::Prev })?
                } else if let Some(ed) = &mut self.ed {
                    ed.size = (ed.size - d).clamp(1, 12);
                    ed.flash = format!("线宽 {} px", ed.size);
                    self.paint()?
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn event(&mut self, m: &MSG) -> io::Result<bool> {
        let (x, y) = signed(m.lParam);
        let msg = m.message;
        if m.hwnd != self.h {
            if let Some(i) = self.pins.iter().position(|p| p.hwnd == m.hwnd) {
                let a = self.pins[i].action(m, x, y);
                if matches!(msg, WM_LBUTTONUP | WM_MOUSEWHEEL | WM_KEYDOWN) && !self.pins[i].preview {
                    self.dirty_pins()
                }
                self.pin_action(i, a)?;
                return Ok(matches!(
                    msg,
                    WM_KEYDOWN
                        | WM_LBUTTONDBLCLK
                        | WM_MOUSEMOVE
                        | WM_LBUTTONDOWN
                        | WM_LBUTTONUP
                        | WM_RBUTTONUP
                        | WM_MOUSEWHEEL
                        | SHUT
                ));
            }
            return Ok(false);
        }
        match msg {
            WM_TIMER => match m.wParam {
                PULSE => self.pulse()?,
                FRAME => self.tick_frame()?,
                INFO => {
                    hide(self.tip);
                    self.timer(INFO, 0)
                }
                SAVE_PINS => self.save_pins(),
                CACHE => {
                    self.timer(CACHE, 0);
                    if self.ui.page == Page::Hidden {
                        self.ui.cache.clear();
                        self.ui.thumbs = 0;
                    }
                }
                FILES => {
                    if !self.captured && self.down.is_none() {
                        if let Some(folder) = &self.folder {
                            let files = self.watch.poll(folder, !self.s.focused());
                            for file in files {
                                if let Ok(img) = Canvas::load(&file.to_string_lossy(), 32768) {
                                    self.fresh(img, Some(file), true)?
                                }
                            }
                        }
                    }
                }
                LATER => {
                    self.timer(LATER, 0);
                    if !self.captured {
                        self.capture()?
                    }
                }
                CLICK => {
                    self.timer(CLICK, 0);
                    if let Some(item) = self.copy_later.take() {
                        self.copy(&item)?
                    }
                }
                DEFER => {
                    self.timer(DEFER, 0);
                    if self.down.is_some() {
                        self.timer(DEFER, 100)
                    } else {
                        self.collect()?
                    }
                }
                SNIP => {
                    if let Err(e) = self.sample() {
                        self.timer(SNIP, 0);
                        self.close();
                        return Err(e);
                    }
                }
                HOVER => {
                    self.timer(HOVER, 0);
                    if self.ui.page == Page::Rack && self.down.is_none() && self.s.hover {
                        if let Act::Card(r, i) = self.ui.hot {
                            if let Some(it @ Item::Image(_)) =
                                self.s.rack().rods.get(r).and_then(|row| row.items.get(i)).cloned()
                            {
                                self.pin_item(it, true)?
                            }
                        }
                    }
                }
                _ => {}
            },
            WM_HOTKEY => {
                if !self.captured {
                    match m.wParam {
                        1 => self.toggle()?,
                        2 => self.capture()?,
                        3 => {
                            self.open(Page::Search)?;
                            self.action(Act::Query)?
                        }
                        4 => self.paste()?,
                        _ => {}
                    }
                } else if self.long.is_some() {
                    if m.wParam == 5 {
                        self.close()
                    } else if m.wParam == 6 {
                        self.scroll_action(Act::Copy)?
                    }
                }
            }
            WM_KEYDOWN => self.key(m.wParam)?,
            WM_LBUTTONDBLCLK | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSEMOVE | WM_RBUTTONUP | WM_MBUTTONUP
            | WM_MOUSEWHEEL => {
                if self.ui.page != Page::Hidden {
                    self.mouse(m, (x as f32 / self.dpi) as i32, (y as f32 / self.dpi) as i32)?
                }
            }
            DROP => {
                let (pt, paths) = drop_files(m.wParam);
                if !self.captured {
                    let x = (pt.x as f32 / self.dpi) as i32;
                    let y = (pt.y as f32 / self.dpi) as i32;
                    let row = if self.ui.page == Page::Rack {
                        self.ui.row_at(&self.s, x, y, (self.area.w as f32 / self.dpi) as i32).unwrap_or(self.ui.row)
                    } else {
                        self.ui.row
                    };
                    let slot = if self.ui.page == Page::Rack { self.ui.slot(row, x, None) } else { usize::MAX };
                    self.add_paths(paths, row, slot)?
                }
            }
            CANCEL_DRAG => {
                if self.down.is_some() && unsafe { GetCapture() } != self.h {
                    self.down = None;
                    self.moving = None;
                    self.ui.motion = None;
                    self.ui.drop = None;
                    if self.pulling {
                        self.pulling = false;
                        self.release = Some((Instant::now(), self.ui.pull));
                        self.animate()
                    }
                    self.paint()?
                }
            }
            RECLIP => {
                if self.s.collect_image || self.s.collect_text {
                    self.timer(DEFER, 120)
                }
            }
            NEWTRAY => {
                tray(self.h, self.ico, true);
            }
            CHANGE => {
                if self.captured {
                    self.close()
                } else if self.ui.page != Page::Hidden {
                    self.open(self.ui.page)?
                }
            }
            SHUT => self.close(),
            id if id == WM_APP + 13 => {
                if !self.captured {
                    unsafe { PostQuitMessage(0) }
                }
            }
            id if id == WM_APP + 10 && !self.captured => match m.lParam as u32 {
                WM_LBUTTONUP => self.toggle()?,
                WM_RBUTTONUP => self.tray_menu()?,
                WM_MBUTTONUP => self.paste()?,
                _ => {}
            },
            id if id == WM_APP + 12 && !self.captured => self.open(Page::Home)?,
            _ => return Ok(false),
        }
        Ok(true)
    }
}
fn valid_date(d: &str) -> bool {
    if d.len() != 10 || !d.is_ascii() || d.as_bytes()[4] != b'-' || d.as_bytes()[7] != b'-' {
        return false;
    }
    let (y, m, day) =
        (d[..4].parse::<u32>().unwrap_or(0), d[5..7].parse::<u32>().unwrap_or(0), d[8..].parse::<u32>().unwrap_or(0));
    let limit = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if y % 400 == 0 || y % 4 == 0 && y % 100 != 0 => 29,
        2 => 28,
        _ => 0,
    };
    y >= 1601 && day > 0 && day <= limit
}
