#![windows_subsystem = "windows"]
//! 晾衣架 Windows 原生版本。应用状态只归消息循环所有，耗时的用户操作不会重入事件处理。
mod demo;
mod desk;
mod editor;
mod files;
mod lang;
mod launcher;
mod model;
mod native;
mod organize;
mod paint;
mod pin;
mod record;
mod records;
mod shot;
mod startup;
mod sticky;
mod stitch;
mod storage;
mod tools;
mod transfer;
mod update;
mod verify;
use desk::{hit, Act, Page, Ui};
use editor::Editor;
use model::{now, stretch, wide, Item, Retention, Rod, Scene, State, CAPACITY, MATERIALS, MAX_ROPES, SHORTCUTS};
use native::*;
use paint::{rect, Area, Canvas, INK, WHITE};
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
        Threading::*,
    },
};
const PULSE: usize = 1;
const INFO: usize = 3;
const FILES: usize = 4;
const LATER: usize = 5;
const SEARCH: usize = 6;
const LOCAL_SEARCH: usize = 41;
const AWAKE: usize = 42;
const OCR: usize = 18;
const PREVIEW: usize = 19;
const SHOT: usize = 20;
const SHOT_SCAN: usize = 37;
const SHOT_SAVED: usize = 40;
const CLEAN: usize = 21;
const AUTO_SCROLL: usize = 22;
const RECOVER: usize = 23;
const PICKED: usize = 24;
const SNAP: usize = 25;
const PIN_BATCH: usize = 26;
const DAILY: usize = 27;
const DRAFT: usize = 28;
const CLICK_COPY: usize = 29;
const QR: usize = 30;
const FILE_RESULT: usize = 31;
const SELECTION_OCR: usize = 32;
const QUOTA: usize = 33;
const QUOTA_DONE: usize = 34;
const PASTE_READY: usize = 35;
const RESTORE_PIN: usize = 36;
const EXPIRE_CLIP: usize = 38;
const DEFER: usize = 7;
const SNIP: usize = 8;
const CACHE: usize = 9;
const HOVER: usize = 10;
const SAVE_PINS: usize = 11;
const CHECK_UPDATE: usize = 12;
const UPDATE_RESULT: usize = 13;
const RECYCLE_RESULT: usize = 14;
const THUMBNAILS: usize = 15;
const DATES: usize = 16;
const WATCH_RESULT: usize = 17;
const TOOL_MSG: u32 = WM_APP + 20;
const COMMANDS: [&str; 16] = [
    "home",
    "snip",
    "snip --full",
    "snip --last",
    "whiteboard",
    "pick-color",
    "paste",
    "show-images",
    "hide-images",
    "toggle-images",
    "no-click-through",
    "switch-groups",
    "open-preferences",
    "search",
    "toggle",
    "snip --scroll",
];
fn command_id(args: &[std::ffi::OsString]) -> Option<usize> {
    let cmd = args.iter().map(|v| v.to_string_lossy()).collect::<Vec<_>>().join(" ");
    COMMANDS.iter().position(|&s| s == cmd)
}

/// 静态右键入口仅传一个本机路径，不接受动作编号或程序参数。已有实例只在消息泵中显示操作选择。
fn explorer_path(args: &[std::ffi::OsString]) -> io::Result<Option<String>> {
    if args.first().is_none_or(|a| a != "--explorer") {
        return Ok(None);
    }
    let [_, file] = args else { return Err(io::Error::other("请从资源管理器选择一个文件或目录")) };
    let value = file
        .to_str()
        .filter(|v| v.len() <= 32767 && !v.contains(['\0', '\n', '\r', '"']))
        .ok_or_else(|| io::Error::other("不支持此文件名"))?;
    files::local_entry(Path::new(value))?;
    Ok(Some(value.into()))
}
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
        let incoming = explorer_path(&args[1..])?;
        let portable = records::portable(&std::env::current_exe()?, args.iter().any(|a| a == "--portable"));
        let root = records::root(portable)?;
        let mut mutex = String::from("Local\\ClothesRack.Rust.Preview.2");
        let mut title = String::from("晾衣架 · Rust");
        if portable {
            let id = update::digest(root.canonicalize()?.to_string_lossy().to_lowercase().as_bytes())?;
            mutex.push_str(&id);
            title.push_str(&id[..12]);
        }
        let _guard = CreateMutexW(null(), 0, wide(&mutex).as_ptr());
        if _guard.is_null() {
            return Err(io::Error::last_os_error());
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let other = FindWindowW(PANEL_CLASS, wide(&title).as_ptr());
            if !other.is_null() {
                if let Some(p) = incoming {
                    return forward_path(other, &p);
                }
                PostMessageW(other, TOOL_MSG, command_id(&args[1..]).unwrap_or(0), 0);
            }
            return Ok(());
        }
        records::install_crash_log(&root);
        let runtime = paint::Runtime::start()?;
        if OleInitialize(null()) < 0 {
            return Err(io::Error::other("Windows 拖放组件初始化失败"));
        }
        let ico = icon();
        init(ico)?;
        let mut app = App::new(root, ico)?;
        if portable {
            SetWindowTextW(app.h, wide(&title).as_ptr());
        }
        let stamped = app.s.stamp_images(now());
        if app.s.expire_mounts(now()) > 0 || !app.root.join("state.json").exists() {
            app.save()?
        } else if stamped > 0 {
            // 补时间失败不能阻断旧配置启动。保留原文件和本次内存中的时间，下次正常保存时重试。
            if let Err(e) = records::save(&app.root, &app.s) {
                records::log(&app.root, &format!("图片加入时间暂未写回 数量={stamped} 原因={e}"));
                app.flash("图片加入时间未保存，请检查本地存储空间");
            }
        }
        if stamped > 0 {
            records::log(&app.root, &format!("补齐图片加入时间 数量={stamped}"));
        }
        if !tray(app.h, ico, true) {
            return Err(io::Error::other("托盘图标创建失败"));
        }
        if !transfer::register(app.h) {
            records::log(&app.root, "OLE 拖放不可用，使用系统文件拖放")
        }
        app.sync();
        // 在恢复贴图和桌面便签前确认演示信号，避免开机即露出私人内容。
        app.check_sharing(GetForegroundWindow())?;
        if let Err(e) = app.sync_sticky() {
            records::log(&app.root, &format!("便签恢复失败 类型={:?}", e.kind()));
        }
        if let Err(e) = app.begin_restore_pins() {
            records::log(&app.root, &format!("贴图恢复启动失败 类型={:?}", e.kind()));
            app.flash("贴图恢复失败，原始数据仍保留")
        }
        app.timer(CLEAN, 60000);
        if app.s.disk_limit_mb > 0 {
            app.timer(QUOTA, 30000)
        }
        if app.s.daily_backup {
            app.timer(DAILY, 3000);
        }
        if let Err(e) = update::cleanup(&app.root) {
            records::log(&app.root, &format!("更新缓存清理失败 {e}"))
        }
        let failure = app.root.join("setup-error.txt");
        if failure.is_file() {
            app.ui.update_status = "上次退出更新失败，可重新检查更新".into();
            app.flash("上次更新未完成，请重新检查更新");
            if let Err(e) = fs::rename(&failure, app.root.join(format!("setup-error-{}.log", now()))) {
                records::log(&app.root, &format!("保留更新失败记录 {e}"))
            }
        }
        if app.s.update_notice {
            app.timer(CHECK_UPDATE, 120000)
        }
        let draft = app.root.join("selected-draft.png").is_file() || app.root.join("selected-draft.next.png").is_file();
        if !app.s.draft_enabled && draft {
            if let Err(e) = app.delete_draft_files() {
                records::log(&app.root, &format!("清除停用的截图草稿失败 {e}"))
            }
        }
        if app.s.draft_enabled
            && draft
            && confirm("检测到上次未完成的截图。现在打开吗？取消后可稍后从偏好设置的截图页找回。")
        {
            app.recover_draft()?
        }
        if let Some(file) = incoming {
            if let Err(e) = app.explorer_menu(file) {
                app.report(&e)
            }
        } else if app.ed.is_none() && !args.iter().any(|x| x == "--background") {
            app.command(command_id(&args[1..]).unwrap_or(0))?
        }
        loop {
            match app.dispatch(None) {
                Ok(true) => {}
                Ok(false) => match app.persist_tools() {
                    Ok(()) => break,
                    // 退出时与点关闭使用同一套保护，写入失败后仍允许另存或关闭恢复开关。
                    Err(e) => app.report(&e),
                },
                Err(e) => app.report(&e),
            }
        }
        if app.awake.is_some() {
            app.set_awake(0, None)?;
        }
        app.remember_window();
        // 最近工具只记录编号，正常退出时合并提交，避免每次切换工具重写整个资料库。
        if app.recent_changed {
            if let Err(e) = app.save() {
                records::log(&app.root, &format!("保存最近工具失败 类型={:?}", e.kind()))
            }
        }
        while app.recycling.is_some() {
            app.poll_recycle(true)?;
        }
        if app.pins_dirty {
            app.save_pins();
        }
        transfer::revoke(app.h);
        tray(app.h, ico, false);
        RemoveClipboardFormatListener(app.h);
        for id in 1..=SHORTCUTS.len() as i32 + 7 {
            UnregisterHotKey(app.h, id);
        }
        for id in 40..48 {
            UnregisterHotKey(app.h, id);
        }
        let pending = app.pending_update.take().filter(|_| !app.pins_dirty);
        let root = app.root.clone();
        drop(app);
        if let Some((path, release)) = pending {
            if let Err(e) = update::validate(&path, &release).and_then(|_| {
                std::process::Command::new(&path)
                    .args(["--silent", "--wait-for-exit", &std::process::id().to_string()])
                    .current_dir(&root)
                    .spawn()
                    .map(|_| ())
            }) {
                records::log(&root, &format!("退出安装失败 {e}"));
                error("更新未能启动，请重新检查更新");
            }
        }
        DestroyIcon(ico);
        OleUninitialize();
        drop(runtime);
        CloseHandle(_guard);
        Ok(())
    }
}

fn startup(change: Option<bool>) -> io::Result<bool> {
    if records::portable(&std::env::current_exe()?, std::env::args_os().any(|a| a == "--portable")) {
        if change == Some(true) {
            return Err(io::Error::other("独立便携模式请直接从原目录启动，登录启动由安装版管理"));
        }
        return Ok(false);
    }
    startup::startup(&std::env::current_exe()?, change)
}
fn signed(b: isize) -> (i32, i32) {
    (b as i16 as i32, (b >> 16) as i16 as i32)
}
/// 跟随 Windows 的客户端动画偏好，未能读取时保留默认设置。
fn animations() -> bool {
    let mut enabled = 1i32;
    unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&mut enabled as *mut i32).cast(), 0);
    }
    enabled != 0
}
/// 预览优先停在选区右侧，横向取景改用上下紧凑条。采集时面板和阴影都在框外。
fn scroll_bar(screen: Area, selection: Area, dpi: f32) -> (Area, bool, f32) {
    let right = selection.x + selection.w;
    let bottom = selection.y + selection.h;
    let gap = 6;
    let sides = (selection.x - screen.x).max(screen.x + screen.w - right) - gap;
    let ends = (selection.y - screen.y).max(screen.y + screen.h - bottom) - gap;
    for (side, width, height, minimum) in
        [(true, 246., 364., 1.), (false, 398., 124., 1.), (true, 246., 364., 0.78), (false, 398., 124., 0.78)]
    {
        let available = if side { sides as f32 / width } else { ends as f32 / height };
        let k = dpi.min(available).min(screen.w as f32 / width).min(screen.h as f32 / height);
        if k < minimum {
            continue;
        }
        let (w, h) = ((width * k).round() as i32, (height * k).round() as i32);
        let x = (right - w).clamp(screen.x, screen.x + screen.w - w);
        let y = selection.y.clamp(screen.y, screen.y + screen.h - h);
        let options = if side {
            [(right + gap, y), (selection.x - w - gap, y)]
        } else {
            [(x, bottom + gap), (x, selection.y - h - gap)]
        };
        for (x, y) in options {
            if screen.hit(x, y) && screen.hit(x + w - 1, y + h - 1) {
                return (rect(x, y, w, h), false, k);
            }
        }
    }
    // 只在采集已停止时允许面板覆盖选区，便于显示器变化后另存已拼部分。
    let k = dpi.min(screen.w as f32 / 246.).min(screen.h as f32 / 364.);
    (rect(screen.x, screen.y, (246. * k) as i32, (364. * k) as i32), true, k)
}
/// 当前屏没有空间时借用副屏，预览与滚动源保持不同的 DPI，绝不改变选取范围。
fn dock_scroll(m: Area, selection: Area, k: f32) -> (Area, bool, f32) {
    let local = scroll_bar(m, selection, k);
    if !local.1 || selection == m {
        return local;
    }
    for (_, other) in displays() {
        if other == m || other.hit(selection.x, selection.y) {
            continue;
        }
        let (work, dpi) = screen(other.x + other.w / 2, other.y + other.h / 2, true);
        let scale = dpi.min(work.w as f32 / 246.).min(work.h as f32 / 364.);
        if scale >= 0.78 {
            let w = (246. * scale).round() as i32;
            let h = (364. * scale).round() as i32;
            return (rect(work.x + (work.w - w) / 2, work.y + (work.h - h) / 2, w, h), false, scale);
        }
    }
    local
}
/// 在目标中心和内侧四角核验顶层窗口，防止把其他窗口滚动内容拼进选区。
fn scroll_window(r: Area) -> HWND {
    let at = |x, y| unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) };
    let root = at(r.x + r.w / 2, r.y + r.h / 2);
    let pad = 12.min(r.w / 4).min(r.h / 4);
    for x in [r.x + pad, r.x + r.w - 1 - pad] {
        for y in [r.y + pad, r.y + r.h - 1 - pad] {
            if at(x, y) != root {
                return null_mut();
            }
        }
    }
    root
}
fn scroll_frame(screen: Area, selection: Area) -> io::Result<Canvas> {
    let mut mask = Canvas::new(screen.w, screen.h)?;
    let r = selection.shifted(-screen.x, -screen.y);
    if r.w < 1 || r.h < 1 || r.x < 0 || r.y < 0 || r.x + r.w > screen.w || r.y + r.h > screen.h {
        return Err(io::Error::other("长截图选区不在原屏幕内"));
    }
    let width = screen.w as usize;
    let data = mask.data();
    data.fill(0x61050c15);
    // 直接写预乘透明度，避免抗锯齿边缘落入采样区。
    for y in (r.y - 3).max(0)..(r.y + r.h + 3).min(screen.h) {
        let row = &mut data[y as usize * width..(y + 1) as usize * width];
        row[(r.x - 3).max(0) as usize..(r.x + r.w + 3).min(screen.w) as usize].fill(0xff20b28b);
        if y >= r.y && y < r.y + r.h {
            row[r.x as usize..(r.x + r.w) as usize].fill(0)
        }
    }
    Ok(mask)
}
/// 所有主面板共用工作区、缩放和坐标。小屏只在四周没有预览空间时统一预留高度。
fn panel_layout(work: Area, dpi: f32, saved: Option<[i32; 2]>, folded: bool) -> (Area, f32) {
    let width = if folded { (830 - desk::SIDEBAR_FOLD) as f32 } else { 830. };
    let mut scale = dpi.min(work.w as f32 / width).min(work.h as f32 / 568.);
    if work.w as f32 - width * scale < 160. {
        scale = scale.min((work.h - 80).max(1) as f32 / 568.);
    }
    let w = ((width * scale).ceil() as i32).min(work.w);
    let h = ((568. * scale).ceil() as i32).min(work.h);
    let [x, y] = saved.unwrap_or([work.x + (work.w - w) / 2, work.y + (work.h - h) / 2]);
    let area = rect(x.clamp(work.x, work.x + work.w - w), y.clamp(work.y, work.y + work.h - h), w, h);
    (area, scale)
}
/// 优先使用面板上方的空间。贴顶时选可容纳更多预览内容的空白区域，不移动面板。
fn preview_slot(work: Area, panel: Area, height: i32, dpi: f32) -> Area {
    let top = panel.y - work.y;
    let below = panel.y + panel.h;
    let right = panel.x + panel.w;
    let mut slot = rect(work.x, work.y, work.w, top);
    if top < 80 {
        let candidates = [
            rect(work.x, below, work.w, work.y + work.h - below),
            rect(work.x, work.y, panel.x - work.x, work.h),
            rect(right, work.y, work.x + work.w - right, work.h),
        ];
        // 预览沿用真实挂架的最小逻辑宽度，侧边过窄时优先使用下方。
        for other in candidates {
            if (other.h * 460).min(other.w * height) > (slot.h * 460).min(slot.w * height) {
                slot = other
            }
        }
    }
    slot.h = slot.h.min((height as f32 * dpi.min(slot.w as f32 / 460.)).ceil() as i32).max(1);
    slot
}
fn pressed(key: i32) -> bool {
    unsafe { GetAsyncKeyState(key) < 0 }
}
fn track_leave(h: HWND) -> bool {
    let mut track = TRACKMOUSEEVENT {
        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: h,
        dwHoverTime: 0,
    };
    unsafe { TrackMouseEvent(&mut track) != 0 }
}
fn ask_number(title: &str, n: i32, min: i32, max: i32) -> Option<i32> {
    let text = input(&format!("{title}（{min}～{max}）"), &n.to_string(), false)?;
    let v = text.trim().parse::<i32>().ok().filter(|&v| v >= min && v <= max);
    if v.is_none() {
        error("数值超出范围，已保留原值。")
    }
    v
}

/// 图片回收只让一个系统操作在途。主线程持有索引，关窗只取消尚未开始的项。
struct Recycling {
    basket: bool,
    items: Vec<Item>,
    selected: std::collections::HashSet<String>,
    dirty: usize,
    total: usize,
    finished: usize,
    failed: usize,
    running: Option<(Item, std::thread::JoinHandle<bool>)>,
    stopped: bool,
}

/// 预览位置使用当前可用工作区和真实挂架高度，避开任务栏及鼠标所在挂点。
fn preview_position(mode: usize, work: Area, rack: Area, card: Area, point: (i32, i32), k: f32) -> (i32, i32) {
    let gap = (10. * k) as i32;
    let (mx, my) = point;
    let right = work.x + work.w - card.w;
    let bottom = work.y + work.h - card.h;
    let x = if mx < work.x + work.w / 2 { right - gap } else { work.x + gap };
    let below = rack.y + rack.h + gap;
    let center = (work.x + (work.w - card.w) / 2, work.y + (work.h - card.h) / 2);
    let (x, y) = match mode {
        1 => (if mx + gap <= right { mx + gap } else { mx - gap - card.w }, my + gap),
        2 => (center.0, below),
        3 => (x, center.1),
        4 if below <= bottom => (if (mx - center.0).abs() < card.w + gap { x } else { center.0 }, below),
        4 => (x, bottom - gap),
        _ => center,
    };
    (x.clamp(work.x, right.max(work.x)), y.clamp(work.y, bottom.max(work.y)))
}

// 后台线程只传递普通像素，所有 Windows 画布在创建线程销毁。
struct Thumb {
    modified: Option<std::time::SystemTime>,
    path: String,
    width: i32,
    height: i32,
    pixels: Vec<u32>,
    info: (u32, u32, u64, String),
}
fn decode_image(path: String, limit: i32) -> io::Result<Thumb> {
    let (c, w, h) = Canvas::load_size(&path, limit, if limit > 290 { 24_000_000 } else { 80_000_000 })?;
    let meta = fs::metadata(&path)?;
    let day = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|t| date(t.as_millis() as u64))
        .unwrap_or_default();
    Ok(Thumb {
        modified: meta.modified().ok(),
        path,
        width: c.w,
        height: c.h,
        pixels: c.pixels().to_vec(),
        info: (w, h, meta.len(), day),
    })
}
type PreviewJob = (Item, files::FilePage, io::Result<(Thumb, Option<files::FilePage>)>);
type FolderScan = std::thread::JoinHandle<(records::Watch, Vec<(PathBuf, u64)>)>;
#[derive(Clone, Copy)]
enum PasteTarget {
    New,
    Edit,
    Qr,
    Replace(HWND),
    Insert,
    Cancelled,
}
struct PasteJob {
    sequence: u32,
    scene: u64,
    group: usize,
    target: PasteTarget,
    task: std::thread::JoinHandle<Option<Collected>>,
}
struct SelectionResult {
    mode: usize,
    frame: Area,
    digest: u64,
    w: i32,
    h: i32,
    scan: records::Recognized,
}
struct App {
    scanning: Option<FolderScan>,
    discard_scan: bool,
    folder_offline: bool,
    decoding: Option<std::thread::JoinHandle<Vec<Thumb>>>,
    discard_thumbs: bool,
    date_reader: Option<std::sync::mpsc::Receiver<Vec<(String, String)>>>,
    recycling: Option<Recycling>,
    h: HWND,
    tip: HWND,
    /// 材质页独立展示真实挂架，不抢焦点，不接收点击和拖放。
    theme_rack: Option<HWND>,
    /// 复用现有托盘轮询，每分钟最多核对一次本地月份。
    season_minute: u64,
    /// 工具箱只在第一次打开时分配，独立于托盘和截图面板的生命周期。
    toolbox: Option<tools::Toolbox>,
    recorder: Option<record::Panel>,
    record_area: Option<(Area, Area)>,
    overlay: Option<demo::Overlay>,
    stickies: Vec<sticky::Window>,
    /// 随手记由主消息循环分发，草稿不进入配置、备份或日志。
    composer: Option<sticky::QuickNote>,
    note_drafts: Vec<sticky::NoteDraft>,
    recent_changed: bool,
    detached: Vec<tools::Toolbox>,
    ico: HICON,
    root: PathBuf,
    s: State,
    ui: Ui,
    frame: Option<Canvas>,
    // 最小化时不把任务栏图标坐标写入窗口位置，收到还原通知后只补绘一次。
    panel_minimized: bool,
    area: Area,
    dpi: f32,
    editor_dpi: f32,
    ed: Option<Editor>,
    long: Option<(Stitch, Area, HWND)>,
    scroll_start: Instant,
    // 对照初始窗口几何，移位或遮挡期间不采入其他内容。
    scroll_target: Area,
    capture_display: String,
    history: Option<(Editor, usize)>,
    updates: Option<update::Job>,
    edit_file: Option<String>,
    pins: Vec<Pin>,
    group: usize,
    last_pin: std::collections::HashMap<(u64, usize), Pin>,
    // 历史仅在内存中保存，回收文件前丢弃相关还原点，避免复活已删除的文件引用。
    undo: Vec<State>,
    redo: Vec<State>,
    down: Option<(Act, i32, i32, Instant)>,
    pulling: bool,
    release: Option<(Instant, f32)>,
    slide: Option<Instant>,
    hovered_since: Instant,
    edge: Option<(i32, i32, i32, Instant)>,
    drop_strip: Option<Area>,
    drag_entered: Option<Instant>,
    outside: bool,
    trigger_blocked: bool,
    away: Option<Instant>,
    // 同一刷新周期仅提交鼠标最后一次位置，不因输入密集重置动画时钟。
    frame_pending: bool,
    frame_at: Instant,
    frame_period: Duration,
    frame_clock: HANDLE,
    notified: u32,
    // 剪贴板读取串行进行，切换场景或暂停收集时废弃尚未提交的结果。
    reading: Option<(u32, std::thread::JoinHandle<Option<Collected>>)>,
    read_cancelled: bool,
    paste_job: Option<PasteJob>,
    search_field: Option<(HWND, HFONT)>,
    paste_queue: std::collections::VecDeque<Item>,
    paste_version: u64,
    secret_deadline: Option<(u32, Instant)>,
    draft_active: bool,
    draft_area: Option<Area>,
    draft_recovered: bool,
    seam_drag: Option<(i32, usize)>,
    // 单图提取复用批量识别进程，只有用户明确选择的图片才进入校对窗口。
    extract_single: bool,
    ocr_reader: Option<std::sync::mpsc::Receiver<(String, Option<String>)>>,
    ocr_task: Option<std::thread::JoinHandle<io::Result<()>>>,
    // 解码线程只拿到选区灰度副本或用户指定的图片，关闭截图时丢弃尚未显示的结果。
    selection_job: Option<std::thread::JoinHandle<io::Result<SelectionResult>>>,
    discard_selection: bool,
    qr_task: Option<std::thread::JoinHandle<io::Result<Vec<String>>>>,
    discard_qr: bool,
    pending_update: Option<(PathBuf, update::Release)>,
    preview_task: Option<std::thread::JoinHandle<PreviewJob>>,
    preview_page: files::FilePage,
    // 每次只解码一张，避免在界面线程串行读取整组原图。
    pin_batch: Option<std::sync::mpsc::Receiver<(Item, io::Result<Thumb>)>>,
    pin_total: usize,
    pin_finished: usize,
    pin_worker: Option<std::thread::JoinHandle<()>>,
    file_job: Option<files::Job>,
    quota_job: Option<std::thread::JoinHandle<io::Result<[u64; 6]>>>,
    pin_done: usize,
    preview_wanted: Option<Item>,
    last_outside: Option<(i32, i32)>,
    smart_tick: Instant,
    ambient_start: Option<Instant>,
    note_due: u64,
    last_app: HWND,
    app_cache: Option<(Instant, Vec<Item>)>,
    // 仅在绑定集合改变时才释放并重新注册场景直达键。
    registered_keys: Vec<u8>,
    /// 配置或匹配条件改变时才重新做场景决策，不定时抢回用户手选场景。
    last_trigger: Option<(usize, usize)>,
    corner: Option<(usize, Instant)>,
    last_screen_check: Instant,
    connected_screens: Vec<String>,
    rule_events: std::collections::VecDeque<String>,
    /// 用户显式请求的一次性防休眠，进程退出自动失效，不修改电源计划。
    awake: Option<(Instant, Option<u32>)>,
    quiet_app: HWND,
    full_screen: bool,
    presentation_pins: Vec<HWND>,
    share_ignore: bool,
    capture_source: String,
    space_preview: bool,
    shot: Option<shot::Card>,
    pending_shot: Option<shot::Pending>,
    shot_scan: Option<std::thread::JoinHandle<(String, Option<u8>)>>,
    // 只在 Windows 双击时间内挂起单击，使用条目身份，防止排序后误复制。
    pending_copy: Option<(Item, u32, Instant)>,
    shot_until: Option<Instant>,
    shot_listening: bool,
    shot_held: bool,
    cancel_right: bool,
    scroll_auto: bool,
    scroll_collapsed: bool,
    scroll_idle: u8,
    scroll_drag: Option<(i32, i32)>,
    scroll_scale: f32,
    recovery: Option<(Stitch, Area)>,
    last_image: Option<(u64, Instant)>,
    watch: records::Watch,
    folder: Option<PathBuf>,
    saved_pin: Option<HWND>,
    moving: Option<(i32, i32)>,
    captured: bool,
    pins_dirty: bool,
    deferred_pins: Vec<pin::SavedPin>,
    restoring: Option<pin::Restoring>,
}
impl Drop for App {
    fn drop(&mut self) {
        self.recorder = None;
        if let Some(p) = self.pending_shot.take() {
            let _ = p.worker.join();
        }
        if let Some(job) = self.shot_scan.take() {
            let _ = job.join();
        }
        self.composer = None;
        self.toolbox = None;
        self.detached.clear();
        self.restoring = None;
        if let Some(job) = self.updates.take() {
            job.cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        if let Some(job) = self.file_job.take() {
            job.finish()
        }
        self.end_search();
        self.dismiss_shot();
        self.ocr_reader = None;
        if let Some(job) = self.selection_job.take() {
            let _ = job.join();
        }
        if let Some(task) = self.qr_task.take() {
            let _ = task.join();
        }
        self.pin_batch = None;
        if let Some(job) = self.pin_worker.take() {
            let _ = job.join();
        }
        if let Some(job) = self.preview_task.take() {
            let _ = job.join();
        }
        if let Some(task) = self.scanning.take() {
            let _ = task.join();
        }
        if let Some(job) = self.paste_job.take() {
            let _ = job.task.join();
        }
        if let Some((_, job)) = self.reading.take() {
            let _ = job.join();
        }
        if let Some(job) = self.decoding.take() {
            let _ = job.join();
        }
        unsafe {
            if !self.frame_clock.is_null() {
                CloseHandle(self.frame_clock);
            }
            if let Some(h) = self.theme_rack.take() {
                DestroyWindow(h);
            }
            DestroyWindow(self.tip);
            DestroyWindow(self.h);
        }
    }
}
impl App {
    fn new(root: PathBuf, ico: HICON) -> io::Result<Self> {
        let s = records::load(&root)?;
        lang::set(s.language);
        let def = s.rack().default;
        let h = window("晾衣架 · Rust", WS_EX_ACCEPTFILES)?;
        // 绘图主窗只用快捷键。搜索框和文字标注有各自的 EDIT 窗口，继续使用中文输入法。
        unsafe {
            windows_sys::Win32::UI::Input::Ime::ImmAssociateContext(h, null_mut());
        }
        let tip = window("晾衣架 · 操作提示", WS_EX_NOACTIVATE | WS_EX_TRANSPARENT)?;
        records::log(
            &root,
            &format!("启动 {}  场景数 {}  图片数 {}", env!("CARGO_PKG_VERSION"), s.scenes.len(), s.images.len()),
        );
        let mut ui = Ui::default();
        if s.ocr_cache {
            match records::load_ocr(&root, &s) {
                Ok(rows) => ui.recognized = rows,
                Err(e) => records::log(&root, &format!("索引不可用，将以空索引启动 {e}")),
            }
        }
        ui.target = def;
        ui.row = def;
        ui.page_size = 12;
        Ok(Self {
            decoding: None,
            discard_thumbs: false,
            date_reader: None,
            recycling: None,
            h,
            tip,
            theme_rack: None,
            season_minute: 0,
            toolbox: None,
            recorder: None,
            record_area: None,
            overlay: None,
            stickies: vec![],
            composer: None,
            note_drafts: Vec::new(),
            recent_changed: false,
            detached: vec![],
            ico,
            root,
            note_due: s.annotations.values().map(|a| a.alarm).filter(|t| *t > 0).min().unwrap_or_default(),
            s,
            ui,
            frame: None,
            panel_minimized: false,
            area: Area::default(),
            dpi: 1.,
            editor_dpi: 1.,
            ed: None,
            long: None,
            pins: vec![],
            group: 0,
            last_pin: Default::default(),
            scroll_start: Instant::now(),
            scroll_target: Area::default(),
            capture_display: String::new(),
            history: None,
            updates: None,
            edit_file: None,
            undo: vec![],
            redo: vec![],
            down: None,
            pulling: false,
            release: None,
            slide: None,
            hovered_since: Instant::now(),
            edge: None,
            drop_strip: None,
            drag_entered: None,
            outside: false,
            trigger_blocked: false,
            away: None,
            frame_pending: false,
            frame_at: Instant::now(),
            frame_period: Duration::from_secs_f64(1. / 60.),
            frame_clock: unsafe {
                CreateWaitableTimerExW(
                    null(),
                    null(),
                    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                    TIMER_MODIFY_STATE | SYNCHRONIZATION_SYNCHRONIZE,
                )
            },
            notified: 0,
            reading: None,
            read_cancelled: false,
            paste_job: None,
            search_field: None,
            paste_queue: Default::default(),
            paste_version: 0,
            secret_deadline: None,
            draft_active: false,
            draft_area: None,
            draft_recovered: false,
            seam_drag: None,
            extract_single: false,
            ocr_reader: None,
            ocr_task: None,
            qr_task: None,
            selection_job: None,
            discard_selection: false,
            discard_qr: false,
            pending_update: None,
            preview_task: None,
            preview_page: Default::default(),
            pin_batch: None,
            pin_total: 0,
            pin_finished: 0,
            pin_worker: None,
            file_job: None,
            quota_job: None,
            pin_done: 0,
            preview_wanted: None,
            last_outside: None,
            smart_tick: Instant::now(),
            ambient_start: None,
            last_app: null_mut(),
            app_cache: None,
            registered_keys: Vec::new(),
            last_trigger: None,
            corner: None,
            last_screen_check: Instant::now(),
            connected_screens: Vec::new(),
            rule_events: Default::default(),
            awake: None,
            quiet_app: null_mut(),
            full_screen: false,
            presentation_pins: Vec::new(),
            share_ignore: false,
            capture_source: String::new(),
            space_preview: false,
            shot: None,
            shot_scan: None,
            pending_shot: None,
            pending_copy: None,
            shot_until: None,
            shot_listening: false,
            shot_held: false,
            cancel_right: false,
            scroll_auto: false,
            scroll_collapsed: false,
            scroll_idle: 0,
            scroll_drag: None,
            scroll_scale: 1.,
            recovery: None,
            last_image: None,
            watch: Default::default(),
            scanning: None,
            discard_scan: false,
            folder_offline: false,
            folder: None,
            saved_pin: None,
            moving: None,
            captured: false,
            pins_dirty: false,
            deferred_pins: Vec::new(),
            restoring: None,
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
    fn register_keys(&mut self) {
        if std::env::args_os().nth(1).is_some_and(|s| s == "--verify") {
            return;
        }
        unsafe {
            // 5 到 7 是长截图期间临时使用的按键。全局入口从 8 起独立注册。
            // 释放上一场景的组合键，常规快捷键优先。
            for k in self.registered_keys.drain(..) {
                UnregisterHotKey(self.h, 300 + k as i32);
            }
            self.ui.conflicts = 0;
            for i in 0..SHORTCUTS.len() {
                UnregisterHotKey(self.h, i as i32 + 8);
            }
            if self.s.shortcuts && !self.s.presenting {
                for i in 0..SHORTCUTS.len() {
                    let (key, mods) = self.s.hotkey(i);
                    if self.ui.quiet & (1 << i) == 0
                        && key != 0
                        && (key > 254
                            || mods > 15
                            || RegisterHotKey(self.h, i as i32 + 8, mods | MOD_NOREPEAT, key) == 0)
                    {
                        self.ui.conflicts |= 1 << i;
                        records::log(&self.root, &format!("全局快捷键注册失败 入口={i} 错误={}", GetLastError()));
                    }
                }
            }
            for id in 40..48 {
                UnregisterHotKey(self.h, id);
            }
            self.ui.scene_conflicts = 0;
            if self.s.shortcuts && !self.s.presenting {
                for (i, scene) in self.s.scenes.iter().enumerate() {
                    let (key, mods) = scene.trigger_key;
                    if self.ui.quiet & organize::QUIET_SCENE == 0
                        && key != 0
                        && RegisterHotKey(self.h, 40 + i as i32, mods | MOD_NOREPEAT, key) == 0
                    {
                        self.ui.scene_conflicts |= 1 << i;
                        records::log(&self.root, &format!("场景快捷键冲突 编号={i}"));
                    }
                }
            }
            self.ui.conflict = self.ui.conflicts != 0;
            self.sync_bindings();
        }
    }
    fn sync(&mut self) {
        if self.s.expire_secret == 0 || self.s.presenting || self.s.focused() || self.s.clip_pause_until != 0 {
            self.timer(EXPIRE_CLIP, 0);
            self.secret_deadline = None
        }
        // 隔离验收不注册全局快捷键、监听真实剪贴板或读取系统截图目录。
        if std::env::args_os().nth(1).is_some_and(|v| v == "--verify") {
            self.read_cancelled = true;
            self.timer(PULSE, if self.s.presenting { 0 } else { 75 });
            return;
        }
        unsafe {
            self.ui.startup = startup(None).unwrap_or_else(|e| {
                records::log(&self.root, &format!("读取登录启动失败 {e}"));
                false
            });
            self.ui.startup_disabled = startup::disabled();
            self.register_keys();
            RemoveClipboardFormatListener(self.h);
            self.read_cancelled = true;
            self.notified = GetClipboardSequenceNumber();
            if !self.s.presenting && (self.s.collect_text || self.s.collect_image || self.s.expire_secret > 0) {
                AddClipboardFormatListener(self.h);
            }
            let folder = if self.s.watch && !self.s.presenting { screenshots() } else { None };
            if folder != self.folder || self.s.focused() {
                self.folder = folder;
                self.discard_scan = true;
                self.folder_offline = false;
                self.watch = Default::default();
            }
            self.timer(FILES, if self.folder.is_some() { 1250 } else { 0 });
            if self.folder.is_some() && !self.s.focused() {
                if let Err(e) = self.scan_folder() {
                    records::log(&self.root, &format!("截图目录初始化失败 {e}"))
                }
            }
            self.last_outside = None;
            self.timer(PULSE, if self.s.presenting { 0 } else { 75 });
        }
    }
    fn report(&self, e: &io::Error) {
        records::log(&self.root, &format!("操作失败 {e}"));
        error(&e.to_string())
    }
    fn flash(&mut self, msg: &str) {
        if self.s.presenting && !msg.starts_with("演示中") {
            return;
        }
        if self.ui.page == Page::Long {
            records::log(&self.root, &format!("长图操作提示 {msg}"));
            return;
        }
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
            c.style(self.s.accent, self.s.font_scale);
            c.rounded(rect(6, 6, 346, 52), 14, 0xf51a3045);
            c.rounded(rect(14, 19, 4, 26), 2, if self.s.accent == 0 { 0xff74bdff } else { paint::BLUE });
            c.text(msg, rect(21, 6, 322, 52), 14, WHITE, false, true);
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
        if self.ui.quiet & organize::QUIET_NOTIFY != 0 {
            return;
        }
        let enabled = if image { self.s.image_feedback } else { self.s.text_feedback };
        if enabled {
            self.flash(if image { "已复制图片" } else { "已复制文字" })
        }
    }
    fn save(&mut self) -> io::Result<()> {
        self.s.prune_labels();
        let removed = self
            .registered_keys
            .iter()
            .any(|k| matches!(self.s.rack().bindings.get(k), None | Some(launcher::Binding::Empty)));
        if !self.s.origins.is_empty() {
            let live: std::collections::HashSet<_> =
                self.s.images.iter().chain(self.s.texts.iter().map(|n| &n.id)).collect();
            self.s.origins.retain(|k, _| self.s.clip_source && live.contains(k));
        }
        if self.s.annotations.is_empty() {
            self.note_due = 0;
        }
        // 同下标的内容可能因保存或失败回读而变化，下次绘制都要重新取样。
        self.ui.reset_sprites();
        if self.ui.page == Page::Settings && self.ui.editing_number.is_none() {
            self.track_settings();
        }
        if let Err(e) = records::save(&self.root, &self.s) {
            self.s = records::load(&self.root)?;
            self.group = self.s.rack().active_group.unwrap_or_default();
            self.invalidate_undo();
            self.ui.refresh(&self.s);
            return Err(e);
        }
        if removed {
            self.sync_bindings()
        }
        self.recent_changed = false;
        if !self.stickies.is_empty() || !self.s.stickies.is_empty() {
            if let Err(e) = self.sync_sticky() {
                records::log(&self.root, &format!("记录已保存，便签窗口刷新失败 类型={:?}", e.kind()));
                self.flash("记录已保存，便签窗口刷新失败")
            }
        }
        if !self.ui.recognized.is_empty() {
            let before = self.ui.recognized.len();
            let allowed: std::collections::HashSet<_> = self.s.images.iter().collect();
            self.ui.recognized.retain(|p, _| allowed.contains(p));
            if self.s.ocr_cache && before != self.ui.recognized.len() {
                if let Err(e) = records::cache_ocr(&self.root, true, &self.ui.recognized) {
                    records::log(&self.root, &format!("清理文字索引失败 {e}"));
                    self.flash("记录已保存，请检查本机索引文件")
                }
            }
        }
        // 新收集内容可改变相同下标的含义，写入时就丢弃未完成的预览任务。
        if self.ui.page == Page::Search {
            self.stop_hover();
        }
        self.ui.refresh(&self.s);
        if let Some((images, rule, _)) = self.ui.retention_edit {
            self.preview_retention(images, rule);
        }
        // 跨过数量门槛后提前安排下一轮检查。批量导入和规则变更仍由常规定时器覆盖。
        if [(false, self.s.texts.len()), (true, self.s.images.len())].into_iter().any(|(images, total)| {
            let rule = self.s.retention(images);
            rule.days > 0 && rule.threshold > 0 && total == rule.threshold + 1
        }) {
            self.timer(CLEAN, 60000);
        }
        Ok(())
    }
    fn invalidate_undo(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.ui.history.clear();
        self.ui.can_redo = false;
    }
    /// 以实际记录量限制内存，大清单缩短历史，小清单最多保留十二步。
    fn remember(&mut self, before: State) {
        let bytes =
            before.texts.iter().map(|n| n.content.len() + n.category.len() + n.title.len() + 160).sum::<usize>()
                + before.images.iter().map(|p| p.len() * 4 + 136).sum::<usize>()
                + before.annotations.iter().map(|(p, a)| p.len() + a.text.len() + 80).sum::<usize>();
        let limit = (24 * 1024 * 1024 / bytes.max(1)).clamp(1, 12);
        self.redo.clear();
        if self.undo.len() >= limit {
            self.undo.drain(..=self.undo.len() - limit);
        }
        self.undo.push(before);
    }
    fn restore_edit(&mut self, redo: bool) -> io::Result<()> {
        let prior = if redo { self.redo.pop() } else { self.undo.pop() };
        let Some(mut saved) = prior else {
            self.flash(if redo { "没有可重做的整理" } else { "没有可撤销的整理" });
            return Ok(());
        };
        // 交换资料字段，当前窗口、工具栏、隐私开关和快捷键均不随历史回退。
        let s = &mut self.s;
        if s.rack().id != saved.rack().id {
            self.invalidate_undo();
            return Ok(());
        }
        saved.rack_mut().basket_target = s.rack().basket_target;
        // 整理历史只回退资料。场景偏好与键位按当前设置保留，已经删除的图文不再被快捷键引用。
        for old in &mut saved.scenes {
            if let Some(live) = s.scenes.iter().find(|v| v.id == old.id) {
                old.workspace.clone_from(&live.workspace);
                old.tool_dock.clone_from(&live.tool_dock);
                old.smart_lane = live.smart_lane;
                old.clock_rule = live.clock_rule;
                old.screen_rule.clone_from(&live.screen_rule);
                old.priority = live.priority;
                old.key_prefix = live.key_prefix;
                // 删除会把引用的键位设为空。只在对应记录随本步恢复时找回原绑定，保留后来改绑的键位。
                use launcher::Binding;
                let keys = std::mem::replace(&mut old.bindings, live.bindings.clone());
                let mut styles = std::mem::replace(&mut old.key_style, live.key_style.clone());
                for (key, binding) in &mut old.bindings {
                    let (restore, target) = match (&*binding, keys.get(key)) {
                        (Binding::Empty, Some(Binding::Item(it))) => (true, it),
                        (Binding::Item(it), _) => (false, it),
                        _ => continue,
                    };
                    let (present, recovered) = match target {
                        Item::Note(id) => {
                            (s.texts.iter().any(|n| n.id == *id), saved.texts.iter().any(|n| n.id == *id))
                        }
                        Item::Image(path) => (s.images.contains(path), saved.images.contains(path)),
                        _ => continue,
                    };
                    if restore && !present && recovered {
                        *binding = Binding::Item(target.clone());
                        if let Some(style) = styles.remove(key) {
                            old.key_style.insert(*key, style);
                        }
                    } else if !restore && present && !recovered {
                        *binding = Binding::Empty;
                        old.key_style.remove(key);
                    }
                }
            }
        }
        std::mem::swap(&mut saved.scenes, &mut s.scenes);
        std::mem::swap(&mut saved.images, &mut s.images);
        std::mem::swap(&mut saved.image_added, &mut s.image_added);
        // 撤销删除需要编号随便签恢复。对仍存在的模板保留实际复制或重置的进度，避免重复发号。
        if saved.texts.iter().chain(&s.texts).any(|n| n.template_number.is_some()) {
            let current: std::collections::HashMap<_, _> = s.texts.iter().map(|n| (&n.id, n.template_number)).collect();
            for note in &mut saved.texts {
                if let Some(v) = current.get(&note.id) {
                    note.template_number = *v;
                }
            }
        }
        std::mem::swap(&mut saved.texts, &mut s.texts);
        std::mem::swap(&mut saved.stickies, &mut s.stickies);
        std::mem::swap(&mut saved.labels, &mut s.labels);
        std::mem::swap(&mut saved.tags, &mut s.tags);
        std::mem::swap(&mut saved.annotations, &mut s.annotations);
        std::mem::swap(&mut saved.mounted_at, &mut s.mounted_at);
        self.note_due = s.annotations.values().map(|a| a.alarm).filter(|t| *t > 0).min().unwrap_or_default();
        std::mem::swap(&mut saved.owned, &mut s.owned);
        std::mem::swap(&mut saved.screenshots, &mut s.screenshots);
        std::mem::swap(&mut saved.favorites, &mut s.favorites);
        if redo {
            self.undo.push(saved)
        } else {
            self.redo.push(saved)
        }
        self.stop_hover();
        self.ui.rack_selection.clear();
        self.ui.hovered = None;
        self.ui.hot = Act::None;
        self.refresh_history();
        self.change()?;
        self.sync_bindings();
        self.flash(if redo { "已重做" } else { "已撤销" });
        records::log(
            &self.root,
            &format!("还原整理 重做={redo} 可撤销={} 可重做={}", self.undo.len(), self.redo.len()),
        );
        Ok(())
    }
    fn dirty_pins(&mut self) {
        self.pins_dirty = true;
        self.timer(SAVE_PINS, 350);
    }
    fn save_pins(&mut self) {
        self.timer(SAVE_PINS, 0);
        match pin::persist(&self.root, &mut self.pins, self.group, &self.deferred_pins) {
            Ok(()) => self.pins_dirty = false,
            Err(e) => {
                self.pins_dirty = true;
                records::log(&self.root, &format!("贴图备份失败 {e}"));
                self.flash("贴图备份失败，请另存重要图片")
            }
        }
    }
    fn switch_pins(&mut self) {
        self.pending_visibility(true);
        self.pins.retain(|p| !p.preview && self.s.scenes.iter().any(|s| s.id == p.scene));
        for p in &self.pins {
            if p.group == self.group && p.scene == self.s.rack().id {
                p.visible(true)
            } else {
                p.visible(false)
            }
        }
        self.last_pin.retain(|(id, _), _| self.s.scenes.iter().any(|s| s.id == *id));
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
    fn remember_window(&mut self) {
        if self.ui.quick_find || !self.ui.page.is_panel() {
            return;
        }
        let key = "panel";
        let p = [self.area.x, self.area.y];
        let mut changed = self.s.positions.get(key) != Some(&p) || self.ui.view_changed;
        self.s.positions.insert(key.into(), p);
        if self.ui.page == Page::Images {
            changed |= (
                self.s.basket_page,
                self.s.basket_filter,
                self.s.basket_days,
                self.s.basket_pending,
                self.s.rack().basket_target,
            ) != (self.ui.index, self.ui.filter, self.ui.days, self.ui.pending, Some(self.ui.target));
            self.s.basket_page = self.ui.index;
            self.s.basket_filter = self.ui.filter;
            self.s.basket_days = self.ui.days;
            self.s.basket_pending = self.ui.pending;
            self.s.rack_mut().basket_target = Some(self.ui.target);
        }
        if changed {
            if let Err(e) = records::save(&self.root, &self.s) {
                records::log(&self.root, &format!("窗口位置保存失败 {e}"))
            } else {
                self.ui.view_changed = false
            }
        }
    }
    /// 草稿只写入已框选的导出像素，不持久化全屏底图、选区外的内容或文件编辑会话。
    fn draft(&mut self) -> io::Result<()> {
        self.timer(DRAFT, 0);
        if !self.s.draft_enabled || !self.draft_active {
            return Ok(());
        }
        let Some(ed) = &self.ed else { return Ok(()) };
        if self.history.is_some() || ed.editing && !self.draft_recovered {
            return Ok(());
        }
        if ed.busy() || ed.previewing() {
            self.timer(DRAFT, 700);
            return Ok(());
        }
        if ed.area.w <= 0 || ed.area.h <= 0 {
            if !self.draft_recovered {
                self.delete_draft_files()?
            }
            return Ok(());
        }
        let path = self.root.join("selected-draft.png");
        let tmp = self.root.join("selected-draft.next.png");
        let image = ed.export()?;
        if tmp.try_exists()? {
            fs::remove_file(&tmp)?
        }
        image.save(&tmp)?;
        fs::rename(&tmp, &path)?;
        self.draft_area = Some(ed.area);
        Ok(())
    }
    fn delete_draft_files(&self) -> io::Result<()> {
        for name in ["selected-draft.png", "selected-draft.next.png"] {
            let p = self.root.join(name);
            if p.try_exists()? {
                fs::remove_file(p)?
            }
        }
        Ok(())
    }
    fn clear_draft(&mut self) -> io::Result<()> {
        self.timer(DRAFT, 0);
        self.draft_area = None;
        self.draft_active = false;
        self.draft_recovered = false;
        self.delete_draft_files()
    }
    fn recover_draft(&mut self) -> io::Result<()> {
        if !self.s.draft_enabled {
            self.flash("请先开启异常退出恢复");
            return Ok(());
        }
        for name in ["selected-draft.next.png", "selected-draft.png"] {
            if let Ok(path) = records::legacy_file(&self.root, name) {
                if let Ok(image) = Canvas::load(&path.to_string_lossy(), 32768) {
                    self.edit(image, true)?;
                    self.draft_active = true;
                    self.draft_recovered = true;
                    self.flash("已恢复选区 · Ctrl+S 另存 · Esc 放弃");
                    records::log(&self.root, "恢复上次异常退出的截图选区");
                    return Ok(());
                }
            }
        }
        self.flash("没有可恢复的截图");
        Ok(())
    }
    fn cancel_range(&mut self) {
        if let Some((Act::ResizePanel, previous, _, _)) = self.down {
            self.s.panel_zoom = previous;
            self.down = None;
            release_mouse();
            self.layout(Some([self.area.x, self.area.y]), false);
        }
        if let Some((Act::Range(i), start, _, _)) = self.down {
            self.s.set_number(i, start);
            self.down = None;
            release_mouse()
        }
    }
    fn close(&mut self) {
        self.leave_page(false)
    }
    // 左侧导航只结束原页面的输入和任务，保留主窗及缓冲，避免切换时闪烁。
    fn leave_page(&mut self, keep_panel: bool) {
        self.fold_note(true, false);
        self.discard_selection = true;
        if let Some(job) = &self.file_job {
            job.stop()
        }
        self.ui.file_progress = None;
        self.ui.pin_cards.clear();
        self.ui.chosen_pins.clear();
        self.ui.pin_count = 0;
        self.ui.retention_edit = None;
        self.ui.visual_edit = None;
        self.ui.line_edit = None;
        self.ui.studio = None;
        self.ui.tour = None;
        self.ambient_start = None;
        self.ui.ambient_phase = 0.;
        self.ui.disk = Default::default();
        self.ui.month.clear();
        self.ui.pick_month = false;
        self.ui.comparison = None;
        // 关闭来源面板或截图时放弃未显示的单次结果，批量索引继续按原来的规则运行。
        if self.ui.page != Page::Hidden {
            self.discard_qr = true;
            if self.extract_single {
                self.ocr_reader = None;
            }
        }
        self.cancel_copy();
        self.cancel_range();
        if self.draft_active {
            if let Err(e) = self.clear_draft() {
                records::log(&self.root, &format!("清理截图草稿失败 {e}"));
                self.flash("草稿清理失败，请检查数据目录")
            }
        }
        self.seam_drag = None;
        if self.ui.quick_find {
            self.ui.page = Page::Hidden;
            self.ui.quick_find = false;
            self.ui.launcher = None;
            self.timer(LOCAL_SEARCH, 0);
        }
        self.pin_batch = None;
        self.timer(PIN_BATCH, 0);
        if let Some(h) = self.theme_rack.take() {
            unsafe {
                DestroyWindow(h);
            }
        }
        if let Some(batch) = self.recycling.as_mut().filter(|b| b.basket) {
            batch.stopped = true
        }
        self.remember_window();
        // 截图结束时合并保存工具偏好，避免每次滚轮都重写整个资料文件。
        if self.ed.as_ref().is_some_and(|ed| ed.save_style(&mut self.s)) {
            if let Err(e) = records::save(&self.root, &self.s) {
                records::log(&self.root, &format!("保存标注样式失败 {e}"))
            }
        }
        self.stop_capture();
        self.drop_strip = None;
        self.ui.incoming = None;
        self.drag_entered = None;
        transfer::target(Page::Hidden, 0, 1., 0, 0, self.s.spacing(), false);
        release_mouse();
        if !keep_panel {
            hide(self.h);
            self.panel_minimized = false;
            if let Err(e) = panel_taskbar(self.h, false) {
                records::log(&self.root, &format!("退出主面板时重置任务栏样式失败 {e}"));
            }
            self.frame = None;
        }
        self.end_search();
        self.preview_wanted = None;
        self.space_preview = false;
        self.last_outside = None;
        self.ui.page = Page::Hidden;
        self.ui.hot = Act::None;
        self.ui.hovered = None;
        self.ui.motion = None;
        self.ui.drag_right = false;
        self.ui.left_rack = false;
        self.ui.stay_open = false;
        self.ui.drop = None;
        self.ui.row_drag = None;
        self.ui.rack_selection.clear();
        self.ui.marquee = None;
        self.ui.fan = None;
        self.ui.fan_page = 0;
        self.ui.reset_sprites();
        self.ui.hits.clear();
        self.ui.list.clear();
        self.ui.requests.clear();
        self.ui.lane.clear();
        self.discard_thumbs = self.decoding.is_some();
        self.ui.visible_images.clear();
        self.ui.unreadable.clear();
        self.date_reader = None;
        self.ui.dates.clear();
        self.ui.search_file_date = None;
        self.ui.loading_dates = false;
        self.timer(DATES, 0);
        self.ui.burst.clear();
        self.ui.arrival = None;
        self.ui.selected.clear();
        self.ui.pending_selection.clear();
        self.ui.pull = 0.;
        self.ui.lift = 0.;
        self.ui.insert_shift.clear();
        self.ui.swing = 0.;
        self.down = None;
        self.moving = None;
        self.pulling = false;
        self.release = None;
        self.slide = None;
        self.away = None;
        self.trigger_blocked = true;
        self.edge = None;
        self.pins.retain(|p| !p.preview);
        self.frame_pending = false;
        if !self.frame_clock.is_null() {
            unsafe { CancelWaitableTimer(self.frame_clock) };
        }
        self.timer(HOVER, 0);
        self.timer(PICKED, 0);
        self.timer(SNAP, 0);
        self.timer(CACHE, self.s.idle_secs * 1000);
        self.timer(PULSE, if self.s.presenting { 0 } else { 85 });
        if self.ui.thumbs > 6_000_000 {
            self.ui.clear_thumbs();
        }
    }
    fn stop_capture(&mut self) {
        if let Some(job) = self.paste_job.as_mut().filter(|job| matches!(job.target, PasteTarget::Insert)) {
            job.target = PasteTarget::Cancelled
        }
        unsafe {
            if self.long.is_some() {
                hide(self.tip);
                UnregisterHotKey(self.h, 5);
                UnregisterHotKey(self.h, 6);
                UnregisterHotKey(self.h, 7);
                self.timer(SNIP, 0);
            }
            self.timer(AUTO_SCROLL, 0);
            self.scroll_auto = false;
            self.scroll_drag = None;
            self.seam_drag = None;
            self.scroll_collapsed = false;
            self.scroll_scale = 1.;
            self.long = None;
            self.scroll_target = Area::default();
            self.history = None;
            self.edit_file = None;
            self.ed = None;
            self.captured = false;
            self.saved_pin = None;
        }
    }
    /// 按物理工作区重算窗口几何，跨屏时不重建页面、筛选或勾选。
    fn layout(&mut self, saved: Option<[i32; 2]>, animate: bool) {
        let page = self.ui.page;
        let (screen, k) = if page == Page::Rack {
            displays()
                .into_iter()
                .find(|(id, _)| id == &self.s.preferred_display)
                .map_or_else(|| monitor(false), |(_, r)| screen(r.x, r.y, false))
        } else if let Some([x, y]) = saved {
            screen(x, y, true)
        } else {
            monitor(true)
        };
        if page == Page::Rack {
            self.dpi = k.min(screen.w as f32 / 460.);
            let mut mode: DEVMODEW = unsafe { zeroed() };
            mode.dmSize = std::mem::size_of_val(&mode) as u16;
            let id = device(screen.x, screen.y);
            let offset =
                self.s.displays.get(&id).map_or(0, |v| (v.top as f32 * self.dpi).round() as i32).min(screen.h / 5);
            let display = wide(&id);
            let hz = if unsafe { EnumDisplaySettingsW(display.as_ptr(), ENUM_CURRENT_SETTINGS, &mut mode) } != 0
                && mode.dmDisplayFrequency > 1
            {
                mode.dmDisplayFrequency.clamp(30, 165)
            } else {
                60
            };
            self.frame_period = Duration::from_secs_f64(1. / f64::from(hz));
            self.area = rect(
                screen.x,
                screen.y + offset,
                screen.w,
                (screen.h - offset)
                    .min(((236 + self.s.rack().rods.len() as i32 * self.s.rod_gap) as f32 * self.dpi) as i32),
            );
            if animate && !self.s.reduce_motion && animations() {
                self.slide = Some(Instant::now());
            }
        } else if self.ui.quick_find {
            let (width, height) = self.ui.launcher.as_ref().map_or((544, 362), |p| p.size(&self.s));
            self.dpi = k.min(screen.w as f32 / width as f32).min(screen.h as f32 / height as f32);
            let (w, h) = ((width as f32 * self.dpi).ceil() as i32, (height as f32 * self.dpi).ceil() as i32);
            self.area = rect(screen.x + (screen.w - w) / 2, screen.y + (screen.h - h) / 3, w, h);
            if self.s.clip_near && self.ui.launcher.as_ref().is_some_and(|p| p.mode == 2) {
                let (x, y) = cursor();
                self.area.x = (x + 12).clamp(screen.x, screen.x + (screen.w - w).max(0));
                self.area.y = (y + 16).clamp(screen.y, screen.y + (screen.h - h).max(0));
            }
        } else {
            let zoom = if self.s.panel_zoom == 0 { 1. } else { self.s.panel_zoom as f32 / 100. };
            (self.area, self.dpi) = panel_layout(screen, k * zoom, saved, self.s.folded);
        }
    }
    fn theme_height(&self) -> i32 {
        let cards = (self.s.max * 2 / 3).clamp(42, 184);
        (84 + cards).max(136) + (self.s.rack().rods.len() as i32 - 1) * self.s.rod_gap
    }
    fn open(&mut self, page: Page) -> io::Result<()> {
        if self.s.presenting {
            return Ok(());
        }
        if page == Page::Tools {
            return self.open_tools();
        }
        if page == Page::Hidden {
            self.close();
            return Ok(());
        }
        let animate = page == Page::Rack && self.ui.page != Page::Rack && self.drop_strip.is_none();
        let keep_panel = self.ui.page.is_panel() && page.is_panel() && !self.ui.quick_find;
        self.leave_page(keep_panel);
        if page.is_panel() && !keep_panel {
            panel_taskbar(self.h, true)?;
        }
        topmost(self.h, page == Page::Rack)?;
        if page == Page::Settings {
            self.ui.startup = startup(None)?;
            self.ui.startup_disabled = startup::disabled();
        }
        if page == Page::Themes || page == Page::Settings && self.ui.preferences == 1 {
            self.theme_rack = Some(window("晾衣架 · 材质预览", WS_EX_NOACTIVATE | WS_EX_TRANSPARENT)?);
        }
        self.ui.page = page;
        self.refresh_history();
        if page == Page::Settings {
            self.ui.setting_baseline.clear();
            self.track_settings();
        }
        self.ui.series = desk::ALL_SERIES;
        self.ui.index = 0;
        if page == Page::Pins {
            self.update_pin_panel()?
        }
        self.ui.kind = 0;
        self.ui.row_offset = 0;
        self.ui.query.clear();
        self.ui.category.clear();
        self.ui.setting_focus = Act::None;
        self.ui.offset = self.ui.offsets.get(&(self.s.rack().id, self.ui.row)).copied().unwrap_or(0);
        self.ui.only_favorites = false;
        self.ui.days = 0;
        self.ui.anchor_item = None;
        self.ui.page_size = if page == Page::Images {
            desk::VIEW_SIZES[self.s.basket_view]
        } else if self.s.compact_panel && matches!(page, Page::Texts | Page::Search) {
            8
        } else {
            6
        };
        self.ui.target = self.ui.row;
        if page == Page::Images {
            self.ui.target = self.s.rack().basket_target.unwrap_or(self.ui.row);
            self.ui.index = self.s.basket_page;
            self.ui.filter = self.s.basket_filter;
            self.ui.days = self.s.basket_days;
            self.ui.pending = self.s.basket_pending;
        }
        self.ui.refresh(&self.s);
        self.outside = pressed(1) || pressed(2);
        if !keep_panel {
            // 旧配置分别保存了四个坐标。首次打开优先沿用设置位置，之后只写统一的 panel。
            let saved = if page == Page::Rack {
                None
            } else {
                ["panel", "settings", "basket", "texts", "search"]
                    .iter()
                    .find_map(|key| self.s.positions.get(*key).copied())
            };
            self.layout(saved, animate);
        }
        if page == Page::Rack
            && self.s.theme >= model::SPRING
            && self.s.ambient != 0
            && !self.s.reduce_motion
            && !self.s.minimal_rack
            && !self.s.focused()
            && animations()
        {
            // 省电模式和电池供电时不触发环境帧。只在挂架展开初期使用已有消息泵。
            use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
            let mut power: SYSTEM_POWER_STATUS = unsafe { zeroed() };
            if unsafe { GetSystemPowerStatus(&mut power) } != 0
                && power.ACLineStatus == 1
                && power.SystemStatusFlag == 0
            {
                self.ambient_start = Some(Instant::now());
            }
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
        self.frame_pending = true;
    }
    /// 主循环与隔离验收共用同一个消息泵。仅动画期间等待单次高精度时钟，旧系统退回消息超时。
    fn dispatch(&mut self, until: Option<Instant>) -> io::Result<bool> {
        // WM_TIMER 在持续输入时可能排在队尾。以单调时钟确定截止时间，消息泵最长只等到卡片到期。
        if self.shot_until.is_some_and(|t| t <= Instant::now()) {
            self.dismiss_shot()
        }
        unsafe {
            if self.frame_pending && self.frame_at.elapsed() >= self.frame_period {
                self.frame_pending = false;
                self.tick_frame()?;
            }
            // 每次提交后至少让出一次消息处理机会，慢帧和连续移动都不能饿死另一方。
            let mut msg: MSG = zeroed();
            if PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) == 0 {
                let mut wait = until.map_or(INFINITE, |t| {
                    t.saturating_duration_since(Instant::now()).as_millis().min(u32::MAX as u128 - 1) as u32 + 1
                });
                if let Some(t) = self.shot_until {
                    wait = wait.min(t.saturating_duration_since(Instant::now()).as_millis() as u32 + 1)
                }
                let mut count = 0;
                if self.frame_pending {
                    let left = self.frame_period.saturating_sub(self.frame_at.elapsed());
                    let due = -((left.as_nanos() / 100).max(1) as i64);
                    if left.is_zero() {
                        return Ok(true);
                    }
                    if !self.frame_clock.is_null() && SetWaitableTimer(self.frame_clock, &due, 0, None, null(), 0) != 0
                    {
                        count = 1;
                    } else {
                        wait = wait.min(left.as_millis() as u32 + 1);
                    }
                }
                if MsgWaitForMultipleObjectsEx(count, &self.frame_clock, wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
                    == WAIT_FAILED
                {
                    return Err(io::Error::last_os_error());
                }
                if self.shot_until.is_some_and(|t| t <= Instant::now()) {
                    self.dismiss_shot()
                }
                return Ok(true);
            }
            if msg.message == WM_QUIT {
                return Ok(false);
            }
            if !self.event(&msg)? {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if self.shot_until.is_some_and(|t| t <= Instant::now()) {
                self.dismiss_shot()
            }
            Ok(true)
        }
    }
    fn paint(&mut self) -> io::Result<()> {
        self.paint_frame(false)
    }
    // 在设置控件之间移动时，保留上方挂架图层及正在解码的缩略图请求。
    fn paint_frame(&mut self, keep_rack: bool) -> io::Result<()> {
        lang::set(self.s.language);
        for win in &mut self.detached {
            win.sync_preferences(&self.s)?;
        }
        if let Some(win) = self.toolbox.as_mut() {
            win.sync_preferences(&self.s)?;
        }
        // 重选、移动或缩小选区时立即丢弃旧区域，不能让防抖间隔保留选区外的像素。
        if self.draft_active
            && !self.draft_recovered
            && self.history.is_none()
            && self.draft_area.is_some_and(|a| self.ed.as_ref().is_some_and(|e| a != e.area))
        {
            self.delete_draft_files()?;
            self.draft_area = None;
        }
        let a = self.area;
        let page = self.ui.page;
        if page == Page::Hidden || page.is_panel() && unsafe { IsIconic(self.h) != 0 } {
            return Ok(());
        }
        if page == Page::Search
            && !matches!(self.ui.hot, Act::Entry(_))
            && (self.preview_wanted.is_some() || self.pins.iter().any(|p| p.side.is_some()))
        {
            self.stop_hover();
        }
        if self.ui.loading_dates && self.date_reader.is_none() {
            let unknown: Vec<_> = self.s.images.iter().filter(|p| !self.ui.dates.contains_key(*p)).cloned().collect();
            let mut added = std::collections::HashMap::new();
            if !self.ui.search_file_date.unwrap_or(self.s.use_file_date) {
                for p in &unknown {
                    if let Some(t) = self.s.image_added.get(p) {
                        added.insert(p.clone(), *t);
                    }
                }
            }
            let (sender, reader) = std::sync::mpsc::sync_channel(2);
            // 关闭时丢弃接收端，后台最多多查一个小批次，不让慢盘阻塞界面或退出。
            std::thread::Builder::new().name("image-dates".into()).spawn(move || {
                for chunk in unknown.chunks(128) {
                    let rows = chunk
                        .iter()
                        .map(|p| {
                            let day = if let Some(t) = added.get(p) {
                                date(*t)
                            } else {
                                fs::metadata(p)
                                    .and_then(|m| m.modified())
                                    .ok()
                                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                                    .map(|t| date(t.as_millis() as u64))
                                    .unwrap_or_default()
                            };
                            (p.clone(), day)
                        })
                        .collect();
                    if sender.send(rows).is_err() {
                        break;
                    }
                }
            })?;
            self.date_reader = Some(reader);
            self.timer(DATES, 20);
        } else if !self.ui.loading_dates && self.date_reader.is_some() {
            self.timer(DATES, 0);
            self.date_reader = None
        }
        if self.frame.as_ref().is_none_or(|c| c.w != a.w || c.h != a.h) {
            self.frame = Some(Canvas::new(a.w, a.h)?)
        }
        let rack_start = (page == Page::Rack).then(Instant::now);
        let rack_alpha = (self.s.rack_opacity * 255 / 100) as u8;
        // 外观页仍可留在工具箱后方。缩略图解码和鼠标移出触发的重绘不能把预览再次置顶。
        let preview_window = match self.theme_rack {
            // 原生数值框直接失焦时主面板收不到第二次 WM_ACTIVATE，编辑结束的重绘也要收起预览。
            Some(h) if !self.panel_active() => {
                hide(h);
                None
            }
            other => other,
        };
        let theme_height = if preview_window.is_some() { self.theme_height() } else { 0 };
        let c = self.frame.as_mut().unwrap();
        c.scale(if page == Page::Editor { 1. } else { self.dpi });
        c.dark = !matches!(page, Page::Editor | Page::Rack) && dark_mode(self.s.appearance);
        if !page.is_panel() {
            c.style(0, 100)
        }
        self.ui.scale = self.dpi;
        if !keep_rack {
            self.ui.visible_images.clear();
            self.ui.requests.clear();
            if let Some(h) = preview_window {
                let (work, _) = screen(a.x + a.w / 2, a.y + a.h / 2, true);
                let slot = preview_slot(work, a, theme_height, self.dpi);
                let scale = self.dpi.min(slot.h as f32 / theme_height as f32).min(slot.w as f32 / 460.);
                let mut preview = Canvas::new(slot.w, slot.h)?;
                preview.scale(scale);
                self.ui.rack(&mut preview, &self.s, (slot.w as f32 / scale).round() as i32, theme_height)?;
                preview.present(h, slot.x, slot.y, rack_alpha)?;
                show(h, false);
            }
        }
        match page {
            Page::Rack => {
                let w = (a.w as f32 / self.dpi).round() as i32;
                let h = (a.h as f32 / self.dpi).round() as i32;
                self.ui.rack(c, &self.s, w, h)?;
            }
            Page::Editor => {
                if let Some(e) = &self.ed {
                    e.draw(c, &mut self.ui.hits, self.ui.hot, self.editor_dpi)
                }
            }
            Page::Long => {
                if let Some((s, selection, _)) = &self.long {
                    self.ui.hits.clear();
                    c.clear(0);
                    let side = a.h > a.w;
                    let (full_w, full_h) = s.size();
                    if self.scroll_collapsed {
                        let w = (a.w as f32 / self.dpi) as i32;
                        c.card(rect(6, 6, w - 12, 72));
                        self.ui.hits.push((rect(10, 7, w - 20, 27), Act::ScrollDrag));
                        c.text(&format!("长截图   {full_w} × {full_h}"), rect(12, 7, w - 24, 27), 13, INK, true, true);
                        for (i, (action, label)) in [
                            (Act::Collapse, "展开"),
                            (Act::Pause, if s.paused { "继续" } else { "暂停" }),
                            (Act::Copy, "完成"),
                            (Act::Close, "取消"),
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            let step = (w - 24) / 4;
                            desk::button(
                                c,
                                &mut self.ui.hits,
                                action,
                                rect(12 + i as i32 * step, 36, step - 3, 32),
                                label,
                                action == Act::Copy,
                                self.ui.hot,
                            )
                        }
                    } else {
                        let (card, paper, label, controls) = if side {
                            (rect(7, 7, 232, 350), rect(18, 48, 210, 184), rect(18, 232, 210, 31), (18, 311))
                        } else {
                            (rect(7, 7, 384, 110), rect(17, 15, 126, 56), rect(151, 43, 231, 24), (161, 73))
                        };
                        c.card(card);
                        self.ui.hits.push((card, Act::ScrollDrag));
                        let (ax, ay) = if side { (18, 266) } else { (14, 77) };
                        if s.manual.is_some() {
                            let dx = if side { 42 } else { 34 };
                            for (i, n) in [-10, -1, 1, 10].into_iter().enumerate() {
                                desk::button(
                                    c,
                                    &mut self.ui.hits,
                                    Act::JoinShift(n),
                                    rect(ax + dx * i as i32, ay, dx - 2, 30),
                                    &format!("{n:+}"),
                                    false,
                                    self.ui.hot,
                                );
                            }
                        } else if s.can_adjust() {
                            let revisit = s.can_revisit();
                            desk::button(
                                c,
                                &mut self.ui.hits,
                                Act::JoinEdit,
                                rect(
                                    ax,
                                    ay,
                                    if revisit {
                                        if side {
                                            85
                                        } else {
                                            58
                                        }
                                    } else if side {
                                        154
                                    } else {
                                        99
                                    },
                                    30,
                                ),
                                if revisit {
                                    if side {
                                        "重调上段"
                                    } else {
                                        "接缝"
                                    }
                                } else {
                                    "调整接缝"
                                },
                                false,
                                self.ui.hot,
                            );
                            if revisit {
                                desk::button(
                                    c,
                                    &mut self.ui.hits,
                                    Act::Auto,
                                    rect(ax + if side { 90 } else { 60 }, ay, if side { 64 } else { 41 }, 30),
                                    "自动",
                                    false,
                                    self.ui.hot,
                                )
                            }
                        } else if !s.stopped {
                            desk::button(
                                c,
                                &mut self.ui.hits,
                                Act::Auto,
                                rect(ax, ay, if side { 96 } else { 65 }, 30),
                                if self.scroll_auto {
                                    "停滚"
                                } else if side {
                                    "自动滚动"
                                } else {
                                    "自动"
                                },
                                self.scroll_auto,
                                self.ui.hot,
                            );
                            desk::button(
                                c,
                                &mut self.ui.hits,
                                Act::Speed,
                                rect(ax + if side { 100 } else { 67 }, ay, if side { 54 } else { 34 }, 30),
                                ["慢", "中", "快"][self.s.scroll_speed],
                                false,
                                self.ui.hot,
                            );
                        }
                        if s.manual.is_none() {
                            desk::button(
                                c,
                                &mut self.ui.hits,
                                Act::Collapse,
                                rect(ax + if side { 158 } else { 103 }, ay, if side { 50 } else { 29 }, 30),
                                if side { "折叠" } else { "−" },
                                false,
                                self.ui.hot,
                            );
                        }
                        let color = if s.unmatched || s.stopped {
                            0xffb25627
                        } else if s.paused {
                            0xff966318
                        } else {
                            0xff078469
                        };
                        let left = if side { 21 } else { 156 };
                        desk::button(
                            c,
                            &mut self.ui.hits,
                            if s.manual.is_some() { Act::JoinEdit } else { Act::Trim },
                            rect(left + 158, 15, 48, 29),
                            if s.manual.is_some() { "采用" } else { "裁剪" },
                            false,
                            self.ui.hot,
                        );
                        c.rounded(rect(left, 25, 8, 8), 4, color);
                        let title = if s.stopped {
                            "已停止"
                        } else if s.paused {
                            "已暂停"
                        } else {
                            "长截图"
                        };
                        if s.at_start() {
                            desk::button(
                                c,
                                &mut self.ui.hits,
                                Act::ScrollDirection,
                                rect(left + 11, 14, 57, 30),
                                ["向下 ▾", "向上 ▾", "向右 ▾", "向左 ▾"][s.direction],
                                false,
                                self.ui.hot,
                            );
                        } else {
                            c.text(title, rect(left + 13, 13, 61, 31), 14, INK, true, false)
                        }
                        c.text(
                            &format!("{full_w} × {full_h} px"),
                            rect(left + 65, 13, 92, 31),
                            12,
                            paint::MUTED,
                            false,
                            true,
                        );
                        c.rounded(paper, 8, 0xffecf1f7);
                        let slot = paper.inset(7);
                        let size = rect(0, 0, (slot.w as f32 * self.dpi) as i32, (slot.h as f32 * self.dpi) as i32);
                        if s.manual.is_some() {
                            self.ui.hits.push((paper, Act::Seam))
                        }
                        let image = if s.manual.is_some() { s.join_preview(size)? } else { s.preview(size)? };
                        let dst = slot.fit(image.w, image.h);
                        c.blit(&image, dst);
                        if s.manual.is_some() && s.horizontal() {
                            for y in [dst.y - 5, dst.y + dst.h] {
                                c.fill(rect(dst.x + dst.w / 2, y, 2, 5), paint::BLUE)
                            }
                        } else if s.manual.is_some() {
                            let mid = dst.y + dst.h / 2;
                            for x in [dst.x - 5, dst.x + dst.w] {
                                c.fill(rect(x, mid, 5, 2), paint::BLUE)
                            }
                        } else if !s.stopped {
                            let vh = (dst.h * selection.h / full_h as i32).max(2);
                            let vw = (dst.w * selection.w / full_w as i32).max(2);
                            let (dx, dy) = if s.reverse() { (0, 0) } else { (dst.w - vw, dst.h - vh) };
                            c.outline(rect(dst.x + dx - 1, dst.y + dy - 1, vw + 2, vh + 2), false, 2., color);
                        }
                        let remaining =
                            format!("接缝 {} px · 向{}回滚", s.height(), ["上", "下", "左", "右"][s.direction]);
                        let manual = s
                            .manual
                            .map(|dy| format!("{}移 {dy} px · 拖动微调", ["下", "上", "右", "左"][s.direction]));
                        let mut text = if let Some(text) = manual.as_deref() {
                            text
                        } else if s.unmatched && !s.stopped && s.status.starts_with("未对齐") {
                            remaining.as_str()
                        } else {
                            s.status
                        };
                        if s.manual.is_some() {
                            desk::button(
                                c,
                                &mut self.ui.hits,
                                Act::JoinShift(0),
                                rect(controls.0, controls.1, 202, 34),
                                "放弃调整 · 保留原图",
                                false,
                                self.ui.hot,
                            );
                        } else {
                            for (i, (action, name, enabled)) in [
                                (Act::Pause, if s.paused { "继续  F7" } else { "暂停  F7" }, !s.stopped),
                                (Act::UndoMark, "退回上一段", s.can_back()),
                                (Act::Save, "另存为", true),
                                (Act::Edit, "裁剪与标注", true),
                                (Act::Close, "取消  Esc", true),
                                (Act::Copy, "完成并复制  F8", true),
                            ]
                            .into_iter()
                            .enumerate()
                            {
                                let r = rect(controls.0 + i as i32 * 35, controls.1, 34, 34);
                                editor::icon_button(
                                    c,
                                    &mut self.ui.hits,
                                    r,
                                    action,
                                    self.ui.hot,
                                    action == Act::Pause && s.paused,
                                    enabled,
                                );
                                if enabled && self.ui.hot == action && !s.unmatched && !s.stopped {
                                    text = name
                                }
                            }
                        }
                        c.text(text, label, 12, color, true, true);
                    }
                }
            }
            _ => {
                let progress =
                    self.recycling.as_ref().filter(|b| b.basket && !b.stopped).map(|b| (b.finished, b.total));
                self.ui.pinning = self.pin_batch.is_some();
                self.ui.offline = self.s.watch && !self.s.focused() && self.folder_offline;
                self.ui.panel(
                    c,
                    &self.s,
                    !self.undo.is_empty(),
                    progress.or_else(|| self.ui.pinning.then_some((self.pin_finished, self.pin_total))),
                )?
            }
        }
        let dy = self.slide.map_or(0, |t| {
            (-((1. - t.elapsed().as_secs_f32() * self.s.motion_speed as f32 / 16.).clamp(0., 1.)).powi(3) * a.h as f32)
                as i32
        });
        if page == Page::Editor && self.dpi < 1. {
            // 缩小显示时仍保留原始画布，鼠标按相同比例反算。导出无需重采样。
            let mut view =
                Canvas::new(((a.w as f32 * self.dpi) as i32).max(1), ((a.h as f32 * self.dpi) as i32).max(1))?;
            view.blit(c, view.area());
            view.present(self.h, a.x, a.y, 255)?;
        } else {
            c.present(self.h, a.x, a.y + dy, if page == Page::Rack { rack_alpha } else { 255 })?;
        }
        if let Some(start) = rack_start {
            if self.ui.frame_times.len() >= 120 {
                self.ui.frame_times.pop_front();
            }
            self.ui.frame_times.push_back(start.elapsed().as_micros().min(u32::MAX as u128) as u32);
        }
        transfer::target(
            if self.recycling.is_some()
                || self.pin_batch.is_some()
                || self.ui.comparison.is_some()
                || self.ui.file_progress.is_some()
            {
                Page::Hidden
            } else if self.ui.launcher.as_ref().is_some_and(|p| p.mode == 1) {
                Page::Home
            } else {
                page
            },
            a.w,
            self.dpi,
            self.s.theme,
            self.s.rack().rods.len(),
            self.s.spacing(),
            false,
        );
        let deck = self.ui.launcher.as_ref().is_some_and(|p| p.mode == 1);
        if page == Page::Rack || deck {
            transfer::actions(self.s.drop_text, &self.ui.hits, self.dpi, deck)
        }
        if self.decoding.is_none() && !self.ui.requests.is_empty() {
            self.discard_thumbs = false;
            let paths = std::mem::take(&mut self.ui.requests);
            self.decoding = Some(std::thread::Builder::new().name("thumbnails".into()).spawn(move || {
                paths
                    .into_iter()
                    .map(|(path, file)| {
                        // Shell 扩展取文件图标也可能访问磁盘，避免阻塞挂架动画。
                        let decoded = if let Some(cover) = path.strip_prefix("note-cover:") {
                            files::local_entry(Path::new(cover)).and_then(|_| decode_image(cover.to_owned(), 220)).map(
                                |mut t| {
                                    t.path = path.clone();
                                    t
                                },
                            )
                        } else if file {
                            Canvas::file_icon(&path).map(|c| Thumb {
                                path: path.clone(),
                                width: c.w,
                                height: c.h,
                                pixels: c.pixels().to_vec(),
                                info: Default::default(),
                                modified: None,
                            })
                        } else {
                            decode_image(path.clone(), 290)
                        };
                        decoded.unwrap_or_else(|_| Thumb {
                            path,
                            width: 0,
                            height: 0,
                            pixels: vec![],
                            info: Default::default(),
                            modified: None,
                        })
                    })
                    .collect()
            })?);
            self.timer(THUMBNAILS, 24);
        }
        Ok(())
    }
    /// 翻页、切场景和收起后丢弃旧结果，后台线程不修改挂件与顺序。
    fn accept_thumbs(&mut self) -> io::Result<()> {
        if self.decoding.as_ref().is_some_and(|t| !t.is_finished()) {
            return Ok(());
        }
        self.timer(THUMBNAILS, 0);
        let Some(job) = self.decoding.take() else { return Ok(()) };
        let rows = job.join().map_err(|_| io::Error::other("缩略图解码异常"))?;
        if !matches!(self.ui.page, Page::Images | Page::Rack | Page::Themes | Page::Home | Page::Search)
            && self.theme_rack.is_none()
        {
            return Ok(());
        }
        // 上一窗口或同名旧文件的解码结果不能覆盖刚收到的截图，重新按可见区域调度。
        if self.discard_thumbs {
            return self.paint();
        }
        for thumb in rows {
            if !self.ui.visible_images.contains(&thumb.path) || self.ui.cache.contains_key(&thumb.path) {
                continue;
            }
            if thumb.pixels.is_empty() {
                self.ui.unreadable.insert(thumb.path);
                continue;
            }
            let mut pic = Canvas::new(thumb.width, thumb.height)?;
            pic.data().copy_from_slice(&thumb.pixels);
            if thumb.info.0 > 0 {
                self.ui.image_info.insert(thumb.path.clone(), thumb.info);
            }
            self.ui.cache_thumb(thumb.path, pic);
        }
        self.ui.reset_sprites();
        self.paint()
    }
    fn accept_dates(&mut self) -> io::Result<()> {
        use std::sync::mpsc::TryRecvError;
        let Some(rx) = self.date_reader.as_ref() else { return Ok(()) };
        for _ in 0..24 {
            match rx.try_recv() {
                Ok(entries) => self.ui.dates.extend(entries),
                Err(TryRecvError::Empty) => return Ok(()),
                Err(TryRecvError::Disconnected) => {
                    self.timer(DATES, 0);
                    self.date_reader = None;
                    if std::mem::take(&mut self.ui.pick_month) && self.ui.page == Page::Images {
                        self.ui.refresh(&self.s);
                        self.paint()?;
                        return self.image_groups(true);
                    }
                    if matches!(self.ui.page, Page::Images | Page::Search) {
                        self.ui.refresh(&self.s);
                        self.paint()?
                    }
                    break;
                }
            }
        }
        Ok(())
    }
    fn tick_frame(&mut self) -> io::Result<()> {
        let speed = self.s.motion_speed as f32 / 100.;
        let dt = self.frame_at.elapsed().as_secs_f32().min(0.035) * speed;
        self.frame_at = Instant::now();
        if self.ui.page == Page::Editor || self.ui.page.is_panel() {
            return self.paint();
        }
        if self.slide.is_some_and(|t| t.elapsed().as_secs_f32() * speed > 0.16) {
            self.slide = None;
            move_to(self.h, self.area.x, self.area.y)
        }
        if let Some((t, peak)) = self.release {
            let x = t.elapsed().as_secs_f32() * speed;
            self.ui.age = x;
            let (damping, omega) = match self.s.theme {
                5 | 10 => (25., 35.),
                8 => (30., 43.),
                9 => (27., 39.),
                6 => (36., 56.),
                7 => (12., 30.),
                12 => (21., 34.),
                13 => (17., 30.),
                14 => (15., 36.),
                15 => (18., 39.),
                model::SPRING..=31 => (17., 36.),
                32..=55 | 92..=95 => (18., 34.),
                72..=79 | model::PIXEL_TRAIL => (21., 41.),
                84..=87 => (25., 38.),
                0 | 4 => (22., 41.),
                _ => (14., 33.),
            };
            // 拖回取消后，在摆幅包络低于 0.15 个物理像素时停止重绘。按包络而非当帧位移判断，避免经过平衡点时提前停住。
            let amplitude = peak * (-x * damping).exp();
            self.ui.pull = amplitude * (x * omega).cos();
            if x > 0.6 || self.ui.burst.is_empty() && amplitude.abs() * self.dpi < 0.15 {
                self.release = None;
                self.ui.burst.clear();
                self.ui.pull = 0.;
                self.fit_height(false);
            }
        }
        let want = if self.ui.hovered.is_some() { 1. } else { 0. };
        if self.s.reduce_motion {
            self.ui.lift = want;
            self.ui.swing = 0.
        } else {
            self.ui.lift += (want - self.ui.lift) * (1. - (-32. * dt).exp());
            self.ui.swing = (self.ui.swing - 7. * dt).max(0.);
        }
        // 命中始终采用原始挂点，只有绘制层让开指针，避免相邻卡片来回抢夺插入位置。
        let mut spacing = false;
        if !self.s.reduce_motion && (self.ui.drop.is_some() || !self.ui.insert_shift.is_empty()) {
            let reach = (self.s.max + 18) as f32;
            for &(r, a) in &self.ui.hits {
                let Act::Card(row, i) = a else { continue };
                let dx = self.ui.drop.filter(|(n, _)| *n == row && r.h > 0).map_or(0., |(_, cursor)| {
                    let d = (r.x + r.w / 2 - cursor) as f32;
                    let t = (1. - d.abs() / reach).clamp(0., 1.);
                    let gap = (r.w as f32 * 0.23).clamp(9., 25.);
                    t * t * (3. - 2. * t) * if d < 0. { -gap } else { gap }
                });
                let offset = self.ui.insert_shift.entry((row, i)).or_default();
                *offset += (dx - *offset) * (1. - (-26. * dt).exp());
                if (dx - *offset).abs() > 0.3 {
                    spacing = true
                } else {
                    *offset = dx
                }
            }
            self.ui.insert_shift.retain(|_, d| d.abs() > 0.01);
        }
        if (want - self.ui.lift).abs() < 0.005 {
            self.ui.lift = want;
        }
        if self.ui.arrival.as_ref().is_some_and(|(_, t, _)| t.elapsed().as_secs_f32() * speed >= 0.38) {
            self.ui.arrival = None
        }
        if spacing
            || self.ui.swing > 0.
            || self.release.is_some()
            || self.ui.arrival.is_some()
            || self.ui.lift != want
            || self.slide.is_some()
        {
            self.animate();
        }
        if self.release.is_none()
            && self.ui.arrival.is_none()
            && self.ui.lift == want
            && !self.pulling
            && self.ui.motion.is_none()
            && self.ui.hot == Act::None
        {
            if let Some(t) = self.slide {
                let dy = -((1. - t.elapsed().as_secs_f32() * self.s.motion_speed as f32 / 16.).clamp(0., 1.)).powi(3)
                    * self.area.h as f32;
                move_to(self.h, self.area.x, self.area.y + dy as i32);
                return Ok(());
            }
        }
        self.paint()
    }
    fn fit_height(&mut self, pull: bool) {
        let bounds = screen(self.area.x, self.area.y, false).0;
        self.area.h = (bounds.y + bounds.h - self.area.y).max(1).min(
            ((236 + self.s.rack().rods.len() as i32 * self.s.rod_gap + if pull { 235 } else { 0 }) as f32 * self.dpi)
                as i32,
        )
    }
    /// 只在左键靠近屏幕上沿时布置拖放接收带。OLE 确认格式后才开始计时，不拦截普通点击。
    fn probe_edge(&mut self, area: Option<Area>) -> io::Result<()> {
        if area == self.drop_strip {
            return Ok(());
        }
        self.drag_entered = None;
        if let Some(r) = area {
            topmost(self.h, true)?;
            let mut probe = Canvas::new(r.w, r.h)?;
            probe.clear(0x01000000);
            probe.present(self.h, r.x, r.y, 255)?;
            show(self.h, false)
        } else {
            hide(self.h)
        }
        self.drop_strip = area;
        transfer::target(Page::Hidden, 0, 1., 0, 0, self.s.spacing(), area.is_some());
        if area.is_some() {
            transfer::actions(self.s.drop_text, &Vec::new(), self.dpi, false)
        }
        Ok(())
    }
    fn pulse(&mut self) -> io::Result<()> {
        if self.overlay.is_some() || self.recorder.as_ref().is_some_and(record::Panel::active) {
            return Ok(());
        }
        if self.s.presenting {
            return Ok(());
        }
        if self.s.follow_seasons || self.s.schedule.mode != 0 || self.s.schedule.holiday {
            let at = now();
            if at / 60000 != self.season_minute {
                self.season_minute = at / 60000;
                if self.s.refresh_theme(at) {
                    // 自动模式本身已持久化。跨季只刷新可见窗口，避免触碰用户记录。
                    records::log(&self.root, &format!("自动换装 主题={}", MATERIALS[self.s.theme].key));
                    self.ui.reset_sprites();
                    self.paint()?;
                }
            }
        }
        self.check_quiet();
        self.check_organize()?;
        if self.s.presenting {
            return Ok(());
        }
        if let Some(start) = self.ambient_start.filter(|_| self.ui.page == Page::Rack) {
            let phase = start.elapsed().as_secs_f32();
            let duration = if self.s.ambient == 1 { 3.1 } else { 6.2 };
            let stop = phase > duration
                || self.down.is_some()
                || self.ui.motion.is_some()
                || self.s.focused()
                || self.s.reduce_motion
                || self.ui.stay_open;
            if stop {
                self.ambient_start = None;
            }
            if stop || phase - self.ui.ambient_phase >= if self.s.ambient == 1 { 0.095 } else { 0.048 } {
                self.ui.ambient_phase = if stop { 0. } else { phase };
                if !self.frame_pending {
                    self.paint()?;
                }
            }
        }
        // 定时专注到期先丢弃暂停期间的剪贴板通知，重新建立监视快照。
        if self.s.focus_until != 0 && !self.s.focused() {
            self.s.focus_until = 0;
            self.read_cancelled = true;
            self.discard_scan = true;
            self.notified = unsafe { GetClipboardSequenceNumber() };
            self.watch = Default::default();
            self.timer(DEFER, 0);
            if self.reading.is_some() {
                self.timer(DEFER, 55)
            }
            records::log(&self.root, "专注到期，恢复收集");
            if self.ui.page == Page::Home {
                self.ui.refresh(&self.s);
            }
            self.paint()?
        }
        let (x, y) = cursor();
        let left_button = pressed(1);
        let down = left_button || pressed(2);
        let first = down && !self.outside;
        if let Some(card) = &self.shot {
            let h = &card.hwnd;
            let held = down || pressed(4);
            let inside = pos(*h).hit(x, y);
            if self.shot_until.is_some_and(|end| end <= Instant::now())
                || self.s.shot_outside && held && !self.shot_held && !inside
            {
                self.dismiss_shot();
            } else if !inside && self.shot_until.is_none() {
                // WM_MOUSELEAVE 可能因切屏或弹窗丢失，避免操作卡永久悬挂。
                self.arm_shot();
            }
            self.shot_held = held;
        }
        self.outside = down;
        // 写便签期间保持当前挂架，不因悬停、空格或输入法候选框改变挂点。
        if self.composer.is_some() {
            self.away = None;
            return Ok(());
        }
        if self.ui.page == Page::Hidden {
            if self.corner_tick(x, y, down)? || self.ui.quiet & organize::QUIET_EDGE != 0 {
                self.edge = None;
                return self.probe_edge(None);
            }
            if !left_button && (!self.s.trigger || self.s.focused()) {
                self.trigger_blocked = false;
                self.edge = None;
                return self.probe_edge(None);
            }
            // 光标静止且上次已确认离开触发带时，省去重复的显示器和 DPI 查询。
            if !down && self.last_outside == Some((x, y)) && self.drop_strip.is_none() {
                return Ok(());
            }
            self.last_outside = None;
            let (m, dpi) = screen(x, y, false);
            let band = (self.s.edge_band as f32 * dpi).round().max(1.) as i32;
            if y < m.y || y >= m.y + band || !m.hit(x, y) {
                self.last_outside = Some((x, y));
                self.edge = None;
                self.trigger_blocked = false;
                return self.probe_edge(None);
            }
            if self.trigger_blocked || pressed(27) || self.recycling.is_some() || down && !left_button {
                self.edge = None;
                return self.probe_edge(None);
            }
            let id = device(x, y);
            let connected = !self.s.preferred_display.is_empty()
                && displays().iter().any(|(key, _)| key == &self.s.preferred_display);
            if !self.s.allow_edge(&id, connected, left_button) {
                self.edge = None;
                return self.probe_edge(None);
            }
            if left_button {
                self.edge = None;
                self.probe_edge(Some(rect(m.x, m.y, m.w, band)))?;
                if self.drag_entered.is_some_and(|at| at.elapsed() >= Duration::from_millis(250)) {
                    self.open(Page::Rack)?;
                }
                return Ok(());
            }
            if self.drop_strip.is_some() {
                self.trigger_blocked = true;
                return self.probe_edge(None);
            }
            let (sx, left, top, t) = *self.edge.get_or_insert((x, m.x, m.y, Instant::now()));
            if left != m.x || top != m.y || ((!self.s.edge_slide || self.s.slide == 0) && (x - sx).abs() > 4) {
                self.edge = None;
                return Ok(());
            }
            let dx = (x - sx).abs();
            if (!self.s.edge_slide || self.s.slide == 0) && t.elapsed().as_millis() >= 320
                || self.s.edge_slide && self.s.slide > 0 && dx * 100 >= (m.w - 1) * self.s.slide
            {
                self.edge = None;
                self.open(Page::Rack)?;
            }
            return Ok(());
        }
        if self.ui.page == Page::Rack {
            if self.ui.arrival.as_ref().is_some_and(|(_, _, source)| source.is_some()) && !first {
                self.away = None;
                return Ok(());
            }
            if self.down.is_some() && self.ui.motion.is_some() && pressed(27) {
                self.end_drag();
                return self.paint();
            }
            if self.ui.last_used.as_ref().is_some_and(|(_, t)| t.elapsed().as_secs() >= 180) {
                self.ui.last_used = None;
                self.animate()
            }
            let (mx, my) = (((x - self.area.x) as f32 / self.dpi) as i32, ((y - self.area.y) as f32 / self.dpi) as i32);
            let w = (self.area.w as f32 / self.dpi) as i32;
            let (left, right) = desk::rack_margins(&self.s, w);
            let dir = if matches!(hit(&self.ui.hits, mx, my), Act::Go(_) | Act::Add | Act::Note | Act::Row(_)) {
                0
            } else if mx >= left - 36 && mx <= left + 12 {
                -1
            } else if mx >= w - right - 12 && mx <= w - right + 36 {
                1
            } else {
                0
            };
            if dir != 0
                && (!self.ui.stay_open || self.ui.motion.is_some() || self.ui.row_at(&self.s, mx, my, w).is_some())
                && (5..180 + self.s.rack().rods.len() as i32 * self.s.rod_gap).contains(&my)
                && (self.ui.motion.is_some() || self.down.is_none() && self.hovered_since.elapsed().as_millis() > 280)
            {
                let next = (self.ui.offset + dir * 24).clamp(0, self.ui.limit);
                if next != self.ui.offset {
                    self.ui.offset = next;
                    self.timer(HOVER, 0);
                    self.animate();
                }
            }
            let held = pressed(32);
            if held && self.area.hit(x, y) && !self.space_preview && self.down.is_none() {
                if let Act::Card(r, i) = self.ui.hot {
                    if let Some(it) = self.s.rack().rods.get(r).and_then(|r| r.items.get(i)).cloned() {
                        self.space_preview = true;
                        self.preview_image(it)?;
                    }
                }
            } else if !held && self.space_preview {
                self.space_preview = false;
                self.preview_wanted = None;
                self.pins.retain(|p| !p.preview);
            }
        }
        if matches!(self.ui.page, Page::Editor | Page::Long) || self.down.is_some() {
            return Ok(());
        }
        let inside = self.area.hit(x, y);
        if first && !inside && self.ui.launcher.as_ref().is_some_and(|p| !p.pinned && p.held.is_none()) {
            self.close();
            return Ok(());
        }
        let in_pin = self.pins.iter().any(|p| unsafe { IsWindowVisible(p.hwnd) != 0 } && pos(p.hwnd).hit(x, y));
        let keep_open = self.ui.stay_open || self.ui.file_progress.is_some();
        if !keep_open && !inside && !in_pin && first && self.s.outside && self.ui.page == Page::Rack {
            self.close();
            return Ok(());
        }
        if self.ui.page == Page::Search && (self.preview_wanted.is_some() || self.pins.iter().any(|p| p.side.is_some()))
        {
            // 离开消息可能在切屏、切换输入法或激活其他应用时丢失。
            if !self.over_search_preview(x, y) || first && !inside && !in_pin || !self.panel_active() {
                self.stop_hover();
                self.ui.hot = Act::None;
                self.paint()?;
            }
        }
        if matches!(self.ui.page, Page::Images | Page::Home) {
            if in_pin {
                self.hovered_since = Instant::now()
            }
            if !in_pin
                && (!inside || !matches!(self.ui.hot, Act::Entry(_)))
                && self.hovered_since.elapsed() > Duration::from_millis(1050)
            {
                self.preview_wanted = None;
                self.pins.retain(|p| !p.preview);
            }
        }
        if self.ui.page == Page::Rack {
            if !keep_open && !inside && !in_pin && !down {
                let away = self.away.get_or_insert_with(Instant::now);
                if away.elapsed().as_millis() > u128::from(self.s.hide_delay) {
                    self.close();
                    return Ok(());
                }
            } else {
                self.away = None
            }
            let approaching = self.pins.iter().filter(|p| p.preview).any(|p| {
                let b = pos(p.hwnd);
                let below = self.area.y + (95. * self.dpi) as i32;
                x >= b.x - 80 && x <= b.x + b.w + 80 && y >= below && y < b.y
            });
            if in_pin || approaching {
                self.hovered_since = Instant::now();
                self.away = None;
            }
            if !in_pin
                && !approaching
                && (!inside || !matches!(self.ui.hot, Act::Card(..) | Act::Clip(..) | Act::Remove(..)))
                && !self.space_preview
                && self.hovered_since.elapsed().as_millis() > 1050
            {
                self.preview_wanted = None;
                self.pins.retain(|p| !p.preview)
            }
        }
        Ok(())
    }
    fn drop_point(&self, x: i32, y: i32) -> Option<(usize, i32)> {
        let row =
            desk::drop_row(self.area.w, self.dpi, self.s.theme, self.s.rack().rods.len(), x, y, self.s.spacing())?;
        Some((row, (x as f32 / self.dpi) as i32))
    }
    fn receive_drop(&mut self, pt: POINT, data: transfer::Content) -> io::Result<()> {
        if self.captured
            || self.s.presenting
            || self.recycling.is_some()
            || self.pin_batch.is_some()
            || self.file_job.is_some()
            || self.ui.comparison.is_some()
        {
            return Ok(());
        }
        if self.ui.launcher.as_ref().is_some_and(|p| p.mode == 1) {
            let a = hit(&self.ui.hits, (pt.x as f32 / self.dpi) as i32, (pt.y as f32 / self.dpi) as i32);
            if let Act::DeckKey(k) = a {
                let item = match data {
                    transfer::Content::Files(mut paths) if paths.len() == 1 => Item::from_file(paths.remove(0)),
                    transfer::Content::Url(url) => Item::Link(url),
                    _ => {
                        self.flash("每个键位请放入一个项目");
                        return Ok(());
                    }
                };
                return self.bind(k, launcher::Binding::Item(item));
            }
            return Ok(());
        }
        let (row, slot) = match self.ui.page {
            Page::Rack => {
                let Some((row, x)) = self.drop_point(pt.x, pt.y) else { return Ok(()) };
                (row, self.ui.slot(row, x, None))
            }
            Page::Images | Page::Home => (self.ui.target, usize::MAX),
            _ => return Ok(()),
        };
        match data {
            transfer::Content::Files(paths) => self.add_paths(paths, row, slot),
            transfer::Content::Text(text) => self.drop_note(text, row, slot, false),
            transfer::Content::Url(url) => {
                let item = Item::Link(url);
                let row = if self.ui.page == Page::Rack { row } else { self.s.route(&item, "").unwrap_or(row) };
                if self.s.rack().locate(&item).is_some_and(|(r, _)| r == row) {
                    return Ok(());
                }
                let prior = self.s.clone();
                if self.s.rack_mut().place(item.clone(), row, slot) {
                    self.s.mounted_at.entry(item.path().into()).or_insert_with(now);
                    self.remember(prior);
                    self.save()?;
                    self.ui.row = row;
                    self.open(Page::Rack)?
                } else {
                    self.flash("目标杆已满")
                }
                Ok(())
            }
        }
    }
    fn add_paths(&mut self, paths: Vec<String>, row: usize, mut slot: usize) -> io::Result<()> {
        if row >= self.s.rack().rods.len() {
            return Ok(());
        }
        let prior = self.s.clone();
        let mut seen = std::collections::HashSet::new();
        let (mut added, mut moved, mut repeated, mut failed) = (0, 0, 0, 0);
        for path in paths {
            if !seen.insert(path.to_lowercase()) {
                repeated += 1;
                continue;
            }
            if !desk::is_local(&path) {
                failed += 1;
                continue;
            }
            let mut item = Item::from_file(path);
            if let Some(old) = self.s.rack().rods.iter().flat_map(|rod| &rod.items).find(|old| {
                matches!(old, Item::Image(_) | Item::File(_)) && old.path().eq_ignore_ascii_case(item.path())
            }) {
                item = old.clone()
            }
            let origin = self.s.rack().locate(&item);
            let row = if self.ui.page == Page::Rack || origin.is_some() {
                row
            } else {
                self.s.route(&item, "").unwrap_or(row)
            };
            if origin.is_some_and(|(r, _)| r == row) {
                repeated += 1;
                continue;
            }
            if self.s.rack().rods[row].items.len() >= CAPACITY {
                failed += 1;
                continue;
            }
            // 先确认目标有空位。已存在的挂件跨杆仅移动，避免生成多余副本和篮子记录。
            if let Item::Image(p) = &item {
                if self.s.copy_imports && origin.is_none() && !self.s.images.contains(p) {
                    let folder = self.root.join("Imported");
                    let dest = folder.join(format!(
                        "{}-{}-{}",
                        now(),
                        added,
                        Path::new(p).file_name().unwrap_or_default().to_string_lossy()
                    ));
                    if fs::create_dir_all(&folder).and_then(|_| fs::copy(p, &dest)).is_err() {
                        failed += 1;
                        continue;
                    }
                    item = Item::Image(dest.to_string_lossy().into_owned());
                }
                self.s.collect(item.path().into(), false, false);
            }
            if self.s.rack_mut().place(item.clone(), row, slot) {
                if let Item::File(path) = item {
                    self.s.mounted_at.entry(path).or_insert_with(now);
                }
                if origin.is_some() {
                    moved += 1
                } else {
                    added += 1
                }
                slot = slot.saturating_add(1)
            } else {
                failed += 1
            }
        }
        if added + moved > 0 {
            self.remember(prior);
            self.ui.row = row;
            self.save()?;
            self.open(Page::Rack)?
        }
        let summary = format!("新增 {added}  移动 {moved}  重复 {repeated}  失败 {failed}");
        records::log(&self.root, &format!("批量挂载 杆={row} {summary}"));
        if failed + repeated > 0 || added + moved > 1 {
            self.flash(&summary)
        }
        Ok(())
    }
    fn fresh(&mut self, img: Canvas, auto: bool) -> io::Result<()> {
        let fingerprint = records::fingerprint(&img);
        if !auto {
            return self.write_shot(img, fingerprint);
        }
        self.accept_image(fingerprint, Some(img), None)
    }
    fn accept_image(&mut self, fingerprint: u64, img: Option<Canvas>, external: Option<PathBuf>) -> io::Result<()> {
        if self.last_image.is_some_and(|(last, t)| last == fingerprint && t.elapsed().as_millis() < 2000) {
            return Ok(());
        }
        let file = match (&external, &img) {
            (Some(p), _) => p.to_string_lossy().into_owned(),
            (_, Some(c)) => records::save_picture(&self.root, c)?,
            _ => return Err(io::Error::other("没有可保存的图片")),
        };
        self.register_image(fingerprint, file, external.is_some(), None)
    }
    fn register_image(
        &mut self,
        fingerprint: u64,
        file: String,
        external: bool,
        manual: Option<(Canvas, Vec<u8>, u32)>,
    ) -> io::Result<()> {
        let auto = manual.is_none();
        self.invalidate_undo();
        self.s.screenshots.insert(file.clone());
        if self.decoding.is_some() && self.ui.visible_images.contains(&file) {
            self.discard_thumbs = true;
        }
        self.ui.remove_thumb(&file);
        let source = if auto
            && !external
            && (self.s.clip_source || self.s.rack().rods.iter().any(|r| r.rule.contains("app:")))
        {
            clipboard_app()
        } else if !auto {
            self.capture_source.clone()
        } else {
            String::new()
        };
        let hang = self.s.collect_from(file.clone(), !external, self.s.auto_hang && !self.s.focused(), &source);
        if self.s.clip_source && !source.is_empty() {
            self.s.origins.insert(file.clone(), source);
        }
        self.ui.remember_selection();
        if let Err(error) = self.save() {
            if !external {
                if let Err(e) = fs::remove_file(&file) {
                    records::log(&self.root, &format!("保存失败后清理未登记截图失败 {e}"))
                }
            }
            return Err(error);
        }
        self.last_image = Some((fingerprint, Instant::now()));
        // 写盘成功才释放原画面，磁盘忙时截图和长图仍可另存或重试。
        if !auto && self.captured {
            self.close()
        }
        if let Some((img, png, seq)) = manual {
            let ok = copy_ready(self.h, &img, Some(&file), Some(&png), seq);
            self.notified = unsafe { GetClipboardSequenceNumber() };
            if !ok {
                self.flash(if seq != self.notified {
                    "已保存截图，保留了新复制的内容"
                } else {
                    "已保存截图，剪贴板写入失败"
                })
            } else if self.s.shot_preview && !self.s.focused() && self.ui.quiet & organize::QUIET_NOTIFY == 0 {
                if let Err(e) = self.show_shot(&img, &file, None) {
                    records::log(&self.root, &format!("截图预览失败 {e}"))
                }
            } else if self.s.image_feedback && !hang && self.ui.quiet & organize::QUIET_NOTIFY == 0 {
                self.flash("已保存并复制截图")
            }
        }
        if hang
            && self.composer.is_none()
            && !self.s.focused()
            && self.ui.quiet & (organize::QUIET_NOTIFY | organize::QUIET_EDGE) == 0
            && (external || !auto || self.s.image_feedback)
            && matches!(self.ui.page, Page::Hidden | Page::Rack)
        {
            self.ui.last_used = Some((Item::Image(file.clone()), Instant::now()));
            self.ui.row = self.s.rack().locate(&Item::Image(file.clone())).map_or(self.s.rack().default, |p| p.0);
            self.open(Page::Rack)?;
            self.ui.offset = CAPACITY as i32 * (self.s.max + 18);
            if !self.s.reduce_motion && animations() {
                self.ui.arrival = Some((Item::Image(file), Instant::now(), None));
                self.animate();
            }
            self.paint()?;
        } else {
            self.paint()?
        }
        Ok(())
    }
    fn arm_shot(&mut self) {
        let ms = self.s.shot_seconds.clamp(1, 60) * 1000;
        self.shot_until = Some(Instant::now() + Duration::from_millis(ms.into()));
        self.timer(SHOT, ms);
    }
    fn dismiss_shot(&mut self) {
        self.shot_until = None;
        if let Some(card) = self.shot.take() {
            let h = card.hwnd;
            self.timer(SHOT, 0);
            if self.shot_listening {
                self.shot_listening = false;
                if let Err(e) = shot_input(h, false) {
                    records::log(&self.root, &format!("释放截图卡片鼠标通知失败 {e}"))
                }
            }
            unsafe {
                DestroyWindow(h);
            }
        }
    }
    /// 操作卡只保留路径和命中矩形，原始像素随本次复制释放。
    fn show_shot(&mut self, img: &Canvas, path: &str, sample: Option<&Path>) -> io::Result<()> {
        self.dismiss_shot();
        let (work, k) = monitor(true);
        let k = k.min(work.w as f32 / 328.).min(work.h as f32 / 264.);
        let h = window("晾衣架 · 截图预览", WS_EX_NOACTIVATE)?;
        let mut card = match shot::Card::new(h, path, img, work, k) {
            Ok(card) => card,
            Err(e) => {
                unsafe {
                    DestroyWindow(h);
                }
                return Err(e);
            }
        };
        if let Err(e) = card.draw(&self.s, sample) {
            unsafe {
                DestroyWindow(h);
            }
            return Err(e);
        }
        self.shot = Some(card);
        if let Err(e) = self.start_suggestion(img) {
            records::log(&self.root, &format!("截图建议未启动 类型={:?}", e.kind()));
        }
        self.arm_shot();
        self.shot_held = pressed(1) || pressed(2) || pressed(4);
        if self.s.shot_outside {
            match shot_input(h, true) {
                Ok(()) => self.shot_listening = true,
                Err(e) => records::log(&self.root, &format!("卡片外部点击改用窗口检测 {e}")),
            }
        }
        show(h, false);
        Ok(())
    }
    fn scan_folder(&mut self) -> io::Result<()> {
        let Some(folder) = self.folder.as_ref() else { return Ok(()) };
        if self.s.focus_until != 0 || self.scanning.is_some() || !self.watch.changed(folder) {
            return Ok(());
        }
        let mut watch = std::mem::take(&mut self.watch);
        let dir = folder.clone();
        self.discard_scan = false;
        self.scanning = Some(std::thread::Builder::new().name("screenshots".into()).spawn(move || {
            let rows = watch.poll(&dir, true);
            (watch, rows)
        })?);
        self.timer(WATCH_RESULT, 80);
        Ok(())
    }
    fn accept_scan(&mut self) -> io::Result<()> {
        if self.captured
            || self.down.is_some()
            || self.recycling.is_some()
            || self.scanning.as_ref().is_some_and(|t| !t.is_finished())
        {
            return Ok(());
        }
        self.timer(WATCH_RESULT, 0);
        let Some(task) = self.scanning.take() else { return Ok(()) };
        let (watch, files) = task.join().map_err(|_| io::Error::other("截图目录扫描异常"))?;
        if self.discard_scan || self.s.focus_until != 0 || self.folder.is_none() {
            if self.folder.is_some() && !self.s.focused() {
                self.scan_folder()?
            }
            return Ok(());
        }
        let offline = watch.offline;
        self.watch = watch;
        if offline != self.folder_offline {
            self.folder_offline = offline;
            self.ui.offline = offline;
            records::log(&self.root, &format!("截图目录状态变化 中断={offline}"));
            if offline {
                self.flash("截图目录暂时无法读取，恢复后将补收新图")
            }
        }
        for (file, hash) in files {
            if file.is_file() {
                self.accept_image(hash, None, Some(file))?
            }
        }
        Ok(())
    }
    /// 在拖动、回收、专注期间不修改清单。读取时若用户再次复制，直接转向最新序号。
    fn collect(&mut self) -> io::Result<()> {
        let id = unsafe { GetClipboardSequenceNumber() };
        let disabled = self.s.focus_until != 0
            || self.s.presenting
            || self.s.clip_pause_until != 0
            || self.captured
            || !(self.s.collect_image || self.s.collect_text || self.s.expire_secret > 0);
        if disabled {
            self.notified = id;
            self.read_cancelled = true
        }
        if let Some((seq, task)) = self.reading.take() {
            if !task.is_finished() {
                self.reading = Some((seq, task));
                self.timer(DEFER, 55);
                return Ok(());
            }
            let result = task.join().map_err(|_| io::Error::other("剪贴板读取线程异常"))?;
            if !disabled && !self.read_cancelled && seq == id {
                self.accept_clip(result)?
            }
        }
        if !disabled && id != self.notified {
            self.reading = Some((
                id,
                clipboard_read(
                    id,
                    self.s.clip_exclusions.clone(),
                    self.s.collect_image,
                    self.s.collect_text || self.s.expire_secret > 0,
                )?,
            ));
            self.read_cancelled = false;
            self.notified = id;
            self.timer(DEFER, 35)
        }
        Ok(())
    }
    fn accept_clip(&mut self, result: Option<Collected>) -> io::Result<()> {
        if self.captured || self.s.focused() || self.s.clip_pause_until > now() || self.read_cancelled {
            return Ok(());
        }
        match result {
            Some(Collected::Image(w, h, pixels)) if self.s.collect_image => {
                let mut c = Canvas::new(w, h)?;
                c.data().copy_from_slice(&pixels);
                drop(pixels);
                self.fresh(c, true)?
            }
            Some(Collected::Text(text)) => {
                let sensitive = records::sensitive(&text);
                if sensitive && self.s.expire_secret > 0 {
                    // 使用读取任务的序号，后台解码期间发生的再次复制不能被迟到的定时器清空。
                    self.secret_deadline =
                        Some((self.notified, Instant::now() + Duration::from_secs(self.s.expire_secret as u64)));
                    self.timer(EXPIRE_CLIP, self.s.expire_secret * 1000)
                }
                if !self.s.collect_text
                    || (self.s.filter_sensitive || self.s.expire_secret > 0) && sensitive
                    || self.s.ignore_phrases.iter().any(|p| text.contains(p))
                {
                    return Ok(());
                }
                let changed = self.s.texts.first().is_none_or(|n| {
                    n.content != text || now().saturating_sub(n.activity()) > 60000 || date(n.activity()) != date(now())
                });
                if changed {
                    let Some(id) = self.s.add_text(text) else { return Ok(()) };
                    if self.s.smart_clip && self.s.texts[0].category.is_empty() {
                        self.s.texts[0].category = launcher::category(&self.s.texts[0].content).into()
                    }
                    let item = Item::Note(id);
                    let app = if self.s.clip_source || self.s.rack().rods.iter().any(|r| r.rule.contains("app:")) {
                        clipboard_app()
                    } else {
                        String::new()
                    };
                    if self.s.clip_source && !app.is_empty() {
                        self.s.origins.insert(item.path().into(), app.clone());
                    }
                    if self.s.rack().locate(&item).is_none() {
                        if let Some(row) = self.s.route(&item, &app) {
                            self.s.rack_mut().place(item, row, usize::MAX);
                        }
                    }
                    self.invalidate_undo();
                    self.ui.remember_selection();
                    self.change()?;
                    if self.s.text_feedback && self.ui.quiet & organize::QUIET_NOTIFY == 0 {
                        self.flash("文字已收进信封")
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
    /// 对新建、替换、移动、恢复使用同一像素预算，隐藏的贴图也占用内存。
    fn pin_capacity(&self, img: &Canvas, group: usize, except: Option<HWND>, keep_original: bool) -> io::Result<()> {
        let mut pixels = img.pixels().len();
        let mut in_group = pixels;
        let mut count = 1;
        if pixels > 24_000_000 {
            return Err(io::Error::other("单张贴图上限为 2400 万像素"));
        }
        for p in self.pins.iter().chain(self.last_pin.values()) {
            if Some(p.hwnd) == except {
                if keep_original {
                    pixels += p.retained_pixels()
                }
                continue;
            }
            pixels += p.memory_pixels();
            count += 1;
            if p.scene == self.s.rack().id
                && p.group == group
                && self.last_pin.get(&(p.scene, p.group)).is_none_or(|q| q.hwnd != p.hwnd)
            {
                in_group += p.img.pixels().len()
            }
        }
        if count > 128 || in_group > 64_000_000 || pixels > 256 * 1024 * 1024 / 4 {
            return Err(io::Error::other("贴图数量或像素超出上限，请缩小图片或销毁部分贴图"));
        }
        Ok(())
    }
    fn preview_layout(&self) -> (usize, i32) {
        if matches!(self.ui.page, Page::Rack | Page::Settings) && !self.s.displays.is_empty() {
            let id = device(self.area.x + self.area.w / 2, self.area.y);
            if let Some(v) = self.s.displays.get(&id) {
                return (v.anchor, v.percent);
            }
        }
        (self.s.preview_anchor, self.s.preview)
    }
    fn pin(&mut self, img: Canvas, label: Option<String>, item: Option<Item>, preview: bool) -> io::Result<()> {
        self.pins.retain(|p| !p.preview);
        self.pin_capacity(&img, self.group, None, false)?;
        let side = if preview && self.ui.page == Page::Search { self.search_slot() } else { None };
        let (anchor, percent) = self.preview_layout();
        let mut pin = Pin::new(img, label, preview, percent, self.group, side)?;
        if let Some(Item::Image(p)) = &item {
            pin.gif = paint::Gif::read(p);
            if let Some(g) = &pin.gif {
                unsafe {
                    SetTimer(pin.hwnd, 19, g.delay(), None);
                }
            }
        }
        if preview {
            pin.caption =
                item.as_ref().and_then(|it| self.s.annotations.get(it.path())).map(model::Annotation::summary);
        }
        pin.item = item;
        pin.scene = self.s.rack().id;
        pin.dark = dark_mode(self.s.appearance);
        if pin.dark || pin.caption.is_some() {
            pin.draw(false)?
        }
        if self.s.pin_auto_hide {
            unsafe {
                SetTimer(pin.hwnd, 20, 2500, None);
            }
        }
        if !preview {
            self.stagger_pin(pin.hwnd);
        } else if matches!(self.ui.page, Page::Rack | Page::Settings) {
            let (work, k) = screen(self.area.x + self.area.w / 2, self.area.y, true);
            // 「试试预览」按当前显示器的挂架占位计算，避免把整个设置窗口当作挂架。
            let rack = if self.ui.page == Page::Rack {
                self.area
            } else {
                self.theme_rack
                    .map(pos)
                    .unwrap_or_else(|| rect(work.x, work.y, work.w, (self.theme_height() as f32 * k) as i32))
            };
            let (x, y) = preview_position(anchor, work, rack, pos(pin.hwnd), cursor(), k);
            move_to(pin.hwnd, x, y);
        }
        pin.visible(true);
        self.pins.push(pin);
        if !preview {
            self.dirty_pins()
        }
        Ok(())
    }
    /// 同组多图错开放置，不移动用户已经摆好的窗口。
    fn stagger_pin(&self, h: HWND) {
        let a = pos(h);
        let (work, dpi) = screen(a.x + a.w / 2, a.y + a.h / 2, true);
        let step = (32. * dpi).round() as i32;
        let occupied: Vec<_> = self
            .pins
            .iter()
            .filter(|p| {
                p.hwnd != h
                    && !p.preview
                    && p.group == self.group
                    && p.scene == self.s.rack().id
                    && unsafe { IsWindowVisible(p.hwnd) != 0 }
            })
            .map(|p| pos(p.hwnd))
            .collect();
        if occupied.is_empty() {
            return;
        }
        let candidate = |x: i32, y: i32| {
            (x.clamp(work.x, (work.x + work.w - a.w).max(work.x)), y.clamp(work.y, (work.y + work.h - a.h).max(work.y)))
        };
        let mut best = None;
        let mut overlap = i64::MAX;
        for (dx, dy) in
            [(0, 0), (a.w + 10, 0), (-a.w - 10, 0), (0, a.h + 10), (0, -a.h - 10)].into_iter().chain((1..=12).flat_map(
                |i| [(i * step, i * step), (-i * step, -i * step), (i * step, -i * step), (-i * step, i * step)],
            ))
        {
            let (x, y) = candidate(a.x + dx, a.y + dy);
            let coverage = occupied
                .iter()
                .map(|b| {
                    ((x + a.w).min(b.x + b.w) - x.max(b.x)).max(0) as i64
                        * ((y + a.h).min(b.y + b.h) - y.max(b.y)).max(0) as i64
                })
                .sum::<i64>();
            if coverage < overlap {
                overlap = coverage;
                best = Some((x, y));
                if coverage == 0 {
                    break;
                }
            }
        }
        if let Some((x, y)) = best {
            move_to(h, x, y)
        }
    }
    /// 贴图和插入截图都要求本次手动读取仍对应发起操作时的序号与窗口。
    fn paste(&mut self) -> io::Result<()> {
        self.paste_action(PasteTarget::New)
    }
    fn paste_action(&mut self, target: PasteTarget) -> io::Result<()> {
        if self.paste_job.is_some() {
            self.flash("正在读取剪贴板，请稍候");
            return Ok(());
        }
        let sequence = unsafe { GetClipboardSequenceNumber() };
        let task = native::read_worker(
            sequence,
            false,
            vec![],
            true,
            matches!(target, PasteTarget::New | PasteTarget::Replace(_)),
        )?;
        self.paste_job = Some(PasteJob { sequence, scene: self.s.rack().id, group: self.group, target, task });
        self.timer(PASTE_READY, 20);
        Ok(())
    }
    fn finish_paste(&mut self) -> io::Result<()> {
        if self.paste_job.as_ref().is_some_and(|p| !p.task.is_finished()) {
            return Ok(());
        }
        self.timer(PASTE_READY, 0);
        let Some(job) = self.paste_job.take() else { return Ok(()) };
        let result = job.task.join().map_err(|_| io::Error::other("剪贴板读取异常"))?;
        if matches!(job.target, PasteTarget::Cancelled)
            || self.s.presenting
            || self.captured != matches!(job.target, PasteTarget::Insert)
            || job.scene != self.s.rack().id
            || job.group != self.group
        {
            return Ok(());
        }
        if unsafe { GetClipboardSequenceNumber() } != job.sequence {
            self.flash("剪贴板已变化，请重试");
            return Ok(());
        }
        let (image, text) = match result {
            Some(Collected::Image(w, h, pixels)) => {
                let mut img = Canvas::new(w, h)?;
                img.data().copy_from_slice(&pixels);
                (img, None)
            }
            Some(Collected::Text(value)) if matches!(job.target, PasteTarget::New | PasteTarget::Replace(_)) => {
                (desk::text_pin(&value)?, Some(value))
            }
            _ => {
                self.flash("剪贴板中没有可贴出的内容");
                return Ok(());
            }
        };
        match job.target {
            PasteTarget::Edit => self.edit(image, true)?,
            PasteTarget::Qr => {
                let qr = image.qr_pixels();
                self.start_qr(move || Ok(qr))?
            }
            PasteTarget::Replace(h) => {
                let Some(i) =
                    self.pins.iter().position(|p| p.hwnd == h && p.group == job.group && p.scene == job.scene)
                else {
                    return Ok(());
                };
                self.pin_capacity(&image, job.group, Some(h), false)?;
                self.pins[i].label = text;
                self.pins[i].apply_image(image, true)?;
                self.dirty_pins()
            }
            PasteTarget::Insert => {
                if let Some(ed) = self.ed.as_mut().filter(|ed| !ed.busy() && !ed.previewing() && !ed.ruler) {
                    ed.insert(image);
                    self.paint()?
                }
            }
            PasteTarget::New => self.pin(image, text, None, false)?,
            PasteTarget::Cancelled => {}
        }
        Ok(())
    }
    fn cancel_copy(&mut self) {
        if self.ui.file_progress.is_none() && !self.ui.disk.scanning {
            if let Some(job) = &self.file_job {
                job.stop()
            }
        }
        if self.pending_copy.take().is_some() {
            self.timer(CLICK_COPY, 0)
        }
    }
    /// 只接管有双击动作的鼠标单击。快捷键、回车和菜单继续立即执行。
    fn defer_click(&mut self, a: Act) -> bool {
        if self.ui.quick_find || self.s.instant_copy || pressed(16) || pressed(17) {
            return false;
        }
        let item = match a {
            Act::Entry(i) => self.ui.list.get(i),
            Act::Card(r, i) if r == self.ui.row => self.s.rack().rods.get(r).and_then(|rod| rod.items.get(i)),
            _ => None,
        };
        let Some(it) = item else { return false };
        // 挂架便签抬起左键即编辑，文字列表保留单击复制、双击编辑的系统等待时间。
        if matches!(a, Act::Card(..)) && matches!(it, Item::Note(_)) {
            return false;
        }
        if !(matches!(it, Item::Note(_)) || matches!(it, Item::Image(_)) && self.s.click_copy && self.s.double_open) {
            return false;
        }
        let wait = unsafe { GetDoubleClickTime() }.max(1);
        self.pending_copy = Some((
            it.clone(),
            unsafe { GetClipboardSequenceNumber() },
            Instant::now() + Duration::from_millis(wait.into()),
        ));
        self.timer(CLICK_COPY, wait);
        true
    }
    fn finish_click(&mut self) -> io::Result<()> {
        self.timer(CLICK_COPY, 0);
        let Some((it, sequence, end)) = self.pending_copy.take() else { return Ok(()) };
        let left = end.saturating_duration_since(Instant::now());
        if !left.is_zero() {
            self.pending_copy = Some((it, sequence, end));
            self.timer(CLICK_COPY, left.as_millis() as u32 + 1);
            return Ok(());
        }
        if sequence != unsafe { GetClipboardSequenceNumber() } || self.captured || self.down.is_some() {
            return Ok(());
        }
        let still_here = match self.ui.page {
            Page::Rack => self.s.rack().locate(&it).is_some(),
            Page::Images | Page::Texts | Page::Search | Page::Home => self.ui.list.contains(&it),
            _ => false,
        };
        if still_here {
            if self.ui.page == Page::Search && matches!(it, Item::Note(_)) {
                self.close()
            }
            self.copy(&it)?;
        }
        Ok(())
    }
    fn copy(&mut self, it: &Item) -> io::Result<()> {
        let ok = match it {
            Item::Image(p) => return self.request_photo(p, false, None),
            Item::File(p) => {
                let ok = shell(p, None);
                if !ok {
                    self.flash("无法打开文件或文件夹")
                }
                ok
            }
            Item::Link(p) => {
                let ok = model::web(p) && shell(p, None);
                if !ok {
                    self.flash("无法打开网址")
                }
                ok
            }
            Item::Note(_) => {
                let ok = copy_text(self.h, it.name(&self.s));
                self.notice_copy(ok, false);
                ok
            }
        };
        if ok {
            self.used(it)?
        }
        Ok(())
    }
    /// 不在消息线程读取大图。任务完成时复查窗口、来源和文件时间，移走后不再弹出预览。
    fn original_preview(&mut self, i: usize, action: Act) -> io::Result<()> {
        let p = &self.pins[i];
        let Some(expected) = p.pending_size else { return Ok(()) };
        let Some(Item::Image(path)) = &p.item else { return Err(io::Error::other("找不到预览原件")) };
        let bounds = p.image_area();
        let point = p.sample_at.filter(|&(x, y)| bounds.hit(x, y)).map(|(x, y)| {
            ((x - bounds.x) * expected.0 as i32 / bounds.w, (y - bounds.y) * expected.1 as i32 / bounds.h)
        });
        let mode = files::Photo::Promote(p.hwnd as usize, action, expected, point);
        let path = path.clone();
        self.load_photo(&path, mode)
    }
    fn read_image(&mut self, item: Item) -> io::Result<()> {
        if !matches!(item, Item::Image(_)) {
            return self.pin_item(item, false);
        }
        if let Some(p) = self.pins.iter_mut().find(|p| p.preview && p.item.as_ref() == Some(&item)) {
            if p.pending_size.is_none() {
                p.fixed();
                p.draw(false)?;
                self.dirty_pins();
                return self.used(&item);
            }
            let pending = p.pending_size;
            return self.load_photo(item.path(), files::Photo::Read(pending));
        }
        self.load_photo(item.path(), files::Photo::Read(None))
    }
    /// 搜索框和挂架参数输入框由主窗拥有，编辑时仍视为面板活动。
    fn panel_active(&self) -> bool {
        let active = unsafe { GetActiveWindow() };
        unsafe { IsIconic(self.h) == 0 && (active == self.h || self.search_field.is_some_and(|(h, _)| h == active)) }
    }
    /// 定时器触发时复核实际命中行，避免滚轮或快速经过时弹出前一个目标。
    fn list_hover(&mut self, x: i32, y: i32) -> io::Result<()> {
        if self.down.is_some() || !self.s.hover || self.ui.retention_edit.is_some() || !self.area.hit(x, y) {
            return Ok(());
        }
        if self.ui.page == Page::Search && !(self.panel_active() && self.search_row().is_some_and(|r| r.hit(x, y))) {
            return Ok(());
        }
        if let Act::Entry(i) = self.ui.hot {
            if let Some(it) = self.ui.list.get(i).cloned() {
                self.preview_image(it)?;
            }
        }
        Ok(())
    }
    /// 从当页真实命中区定位，兼容侧栏折叠、快速搜索和窗口缩放。坐标均转换为屏幕物理像素。
    fn search_row(&self) -> Option<Area> {
        let Act::Entry(i) = self.ui.hot else { return None };
        if !matches!(self.ui.list.get(i), Some(Item::Image(_)))
            && !(self.s.preview_files && matches!(self.ui.list.get(i), Some(Item::File(_) | Item::Link(_))))
        {
            return None;
        }
        let &(r, _) = self.ui.hits.iter().find(|(_, a)| *a == self.ui.hot)?;
        let px = |v: i32| (v as f32 * self.dpi).ceil() as i32;
        Some(rect(self.area.x + px(r.x), self.area.y + px(r.y), px(r.x + r.w) - px(r.x), px(r.y + r.h) - px(r.y)))
    }
    fn search_slot(&self) -> Option<Area> {
        let row = self.search_row()?;
        let (work, dpi) = screen(self.area.x + self.area.w / 2, self.area.y + self.area.h / 2, true);
        pin::side_preview(work, self.area, row, dpi)
    }
    /// 沿当前行到预览保留一条通路。左侧预览还需要横穿导航栏，其他结果行不能延续上一次悬停。
    fn over_search_preview(&self, x: i32, y: i32) -> bool {
        let Some(row) = self.search_row() else { return false };
        if row.hit(x, y) {
            return true;
        }
        let Some(p) = self.pins.iter().find(|p| p.side.is_some()) else { return false };
        let card = pos(p.hwnd);
        if card.hit(x, y) {
            return true;
        }
        let bridge = if card.x >= self.area.x + self.area.w {
            rect(row.x + row.w, row.y, card.x - row.x - row.w, row.h)
        } else if card.x + card.w <= self.area.x {
            rect(card.x + card.w, row.y, row.x - card.x - card.w, row.h)
        } else {
            return false;
        };
        // 穿越侧栏只在移动中短暂连通；停在侧栏或边框时不能一直保留图片。
        bridge.hit(x, y) && self.hovered_since.elapsed() < Duration::from_millis(130)
    }
    /// 悬停只保留最后一个解码请求，任务过期时直接丢弃像素，避免快速掠过时闪烁。
    /// 图片和文件共用单个后台任务。连续滚轮请求只保留最后一页。
    fn browse_document(&mut self, index: usize, mut page: files::FilePage) -> io::Result<()> {
        let Some(it) = self.pins[index].item.clone() else { return Ok(()) };
        page.index = page.index.min(page.pages.saturating_sub(1));
        self.preview_page = page;
        self.load_preview(it)
    }

    /// 视频拖动中只移动滑块，松手才解码，翻页不会更改文件或写入贴图历史。
    fn document_event(&mut self, i: usize, m: &MSG, x: i32, y: i32) -> io::Result<bool> {
        let p = &mut self.pins[i];
        let Some(mut page) = p.document else { return Ok(false) };
        let action = hit(&p.hits, x, y);
        if page.video && (action == Act::Slider || p.seeking.is_some()) {
            let Some((b, _)) = p.hits.iter().find(|(_, a)| *a == Act::Slider) else { return Ok(false) };
            let progress = (x - b.x - 5).clamp(0, (b.w - 10).max(1)) as usize * page.pages.saturating_sub(1)
                / (b.w - 10).max(1) as usize;
            match m.message {
                WM_LBUTTONDOWN => {
                    unsafe {
                        SetCapture(p.hwnd);
                    }
                    p.seeking = Some(progress);
                    p.draw(false)?;
                    return Ok(true);
                }
                WM_MOUSEMOVE if p.seeking.is_some() => {
                    p.seeking = Some(progress);
                    p.draw(false)?;
                    return Ok(true);
                }
                WM_LBUTTONUP if p.seeking.take().is_some() => {
                    release_mouse();
                    page.index = progress;
                    self.browse_document(i, page)?;
                    return Ok(true);
                }
                CANCEL_DRAG if unsafe { GetCapture() != p.hwnd } => {
                    p.seeking = None;
                    p.draw(false)?;
                    return Ok(true);
                }
                _ => (),
            }
        }
        if m.message == WM_MOUSEWHEEL && !pressed(16) && !pressed(17)
            || m.message == WM_LBUTTONUP && matches!(action, Act::Next | Act::Prev | Act::Folder)
        {
            let next = if m.message == WM_MOUSEWHEEL { ((m.wParam >> 16) as i16) < 0 } else { action == Act::Next };
            if self.preview_wanted.as_ref() == p.item.as_ref() {
                page = self.preview_page
            }
            let step = if page.video { 10 } else { 1 };
            if m.message == WM_LBUTTONUP && action == Act::Folder {
                page.index = 0;
                page.folded = !page.folded;
            } else if next {
                page.index = page.index.saturating_add(step).min(page.pages.saturating_sub(1))
            } else {
                page.index = page.index.saturating_sub(step)
            }
            self.browse_document(i, page)?;
            return Ok(true);
        }
        if m.message == WM_RBUTTONUP {
            if let Some(it) = p.item.clone() {
                self.menu_item(it)?;
            }
            return Ok(true);
        }
        Ok(false)
    }

    fn preview_image(&mut self, it: Item) -> io::Result<()> {
        if self.pins.iter().any(|p| p.preview && p.item.as_ref() == Some(&it)) {
            self.preview_wanted = None;
            return Ok(());
        }
        self.preview_page = files::FilePage::default();
        self.load_preview(it)
    }
    fn load_preview(&mut self, it: Item) -> io::Result<()> {
        if self.pin_batch.is_some() || self.ui.comparison.is_some() || self.file_job.is_some() || self.s.focused() {
            return Ok(());
        }
        let file = matches!(it, Item::File(_) | Item::Link(_)) && self.s.preview_files;
        if !file && !matches!(it, Item::Image(_)) {
            self.stop_hover();
            return Ok(());
        }
        let path = it.path().to_owned();
        if self.ui.image_info.get(&path).is_some_and(|(w, h, _, _)| u64::from(*w) * u64::from(*h) > 24_000_000) {
            self.preview_wanted = None;
            self.pins.retain(|p| !p.preview);
            self.flash("图片超过预览上限，请打开原图");
            return Ok(());
        }
        self.preview_wanted = Some(it.clone());
        if self.preview_task.is_none() {
            // 仅将悬停所需尺寸送到主线程，GIF 动画保持原有帧尺寸。
            let limit = if path.to_ascii_lowercase().ends_with(".gif") {
                32768
            } else if self.ui.page == Page::Search {
                let Some(slot) = self.search_slot() else {
                    self.preview_wanted = None;
                    return Ok(());
                };
                slot.w.max(slot.h)
            } else {
                let work = monitor(true).0;
                work.w.max(work.h).clamp(1280, 4800)
            };
            let page = self.preview_page;
            let dark = dark_mode(self.s.appearance);
            self.preview_task = Some(std::thread::Builder::new().name("preview".into()).spawn(move || {
                let result = if file {
                    files::file_preview(&it, page, dark).map(|(data, preview)| (data, Some(preview)))
                } else {
                    decode_image(path, limit).map(|img| (img, None))
                };
                (it, page, result)
            })?);
            self.timer(PREVIEW, 20);
        }
        Ok(())
    }
    fn poll_preview(&mut self) -> io::Result<()> {
        if self.preview_task.as_ref().is_some_and(|task| !task.is_finished()) {
            return Ok(());
        }
        self.timer(PREVIEW, 0);
        let Some(job) = self.preview_task.take() else { return Ok(()) };
        let (requested, page, result) = job.join().map_err(|_| io::Error::other("预览线程异常"))?;
        let Some(it) = self.preview_wanted.take() else { return Ok(()) };
        if !matches!(self.ui.page, Page::Rack | Page::Images | Page::Search | Page::Home) || self.down.is_some() {
            return Ok(());
        }
        if self.ui.page == Page::Search
            && (self.search_slot().is_none()
                || !self.panel_active()
                || !self.pins.iter().any(|p| p.side.is_some())
                    && !matches!(self.ui.hot, Act::Entry(i) if self.ui.list.get(i) == Some(&it)))
        {
            return Ok(());
        }
        // 无论成功或失败，先核对任务目标。前一个坏图不能吞掉最新请求。
        if requested != it || page != self.preview_page {
            return self.load_preview(it);
        }
        if self.s.focused() || (!self.s.preview_files && !matches!(it, Item::Image(_))) {
            return Ok(());
        }
        let (data, doc) = match result {
            Ok(data) => data,
            Err(e) => {
                self.pins.retain(|p| !p.preview);
                records::log(&self.root, &format!("悬停预览失败 类型={:?}", e.kind()));
                let message = match &it {
                    Item::File(p) if p.to_ascii_lowercase().ends_with(".pdf") => {
                        "PDF 不可用，请检查加密、大小或系统 PDF 组件"
                    }
                    Item::File(p)
                        if Path::new(p).extension().is_some_and(|e| {
                            matches!(
                                e.to_string_lossy().to_lowercase().as_str(),
                                "mp4" | "avi" | "mov" | "mkv" | "wmv" | "m4v" | "webm"
                            )
                        }) =>
                    {
                        "请检查视频文件或系统媒体功能包"
                    }
                    Item::File(_) => "仅预览本地文件，请检查权限、格式或大小",
                    _ => "预览失败，请检查图片大小和原文件",
                };
                self.flash(message);
                return Ok(());
            }
        };
        let mut image = Canvas::new(data.width, data.height)?;
        image.data().copy_from_slice(&data.pixels);
        let pending = if data.width != data.info.0 as i32 || data.height != data.info.1 as i32 {
            Some((
                data.info.0,
                data.info.1,
                data.modified.ok_or_else(|| io::Error::other("无法获取预览原件的修改时间"))?,
            ))
        } else {
            None
        };
        drop(data);
        self.pin(image, None, Some(it), true)?;
        if let Some(p) = self.pins.last_mut() {
            p.pending_size = pending;
            p.document = doc;
            if pending.is_some() || doc.is_some() {
                p.draw(false)?;
            }
        }
        self.hovered_since = Instant::now();
        Ok(())
    }
    fn start_pin_batch(&mut self, work: Vec<Item>) -> io::Result<()> {
        if work.is_empty() {
            return Ok(());
        }
        let total = work.len();
        let (tx, rx) = std::sync::mpsc::sync_channel(0);
        if total > 128 {
            self.flash("一次最多钉 128 张，请减少选择");
            return Ok(());
        }
        if self.pin_worker.as_ref().is_some_and(|job| !job.is_finished()) {
            self.flash("上一批贴图正在结束，请稍后重试");
            return Ok(());
        }
        if let Some(old) = self.pin_worker.take() {
            old.join().map_err(|_| io::Error::other("贴图解码未正常结束"))?
        }
        self.pin_worker = Some(std::thread::Builder::new().name("pin-images".into()).spawn(move || {
            for it in work {
                let image = decode_image(it.path().to_owned(), 32768);
                if tx.send((it, image)).is_err() {
                    break;
                }
            }
        })?);
        self.timer(HOVER, 0);
        self.preview_wanted = None;
        self.pins.retain(|p| !p.preview);
        self.pin_batch = Some(rx);
        self.pin_finished = 0;
        self.pin_total = total;
        self.pin_done = 0;
        self.timer(PIN_BATCH, 30);
        records::log(&self.root, &format!("批量钉图开始 数量={total}"));
        self.paint()
    }
    fn poll_pins(&mut self) -> io::Result<()> {
        use std::sync::mpsc::TryRecvError;
        let Some(rx) = &self.pin_batch else { return Ok(()) };
        if self.down.is_some() {
            return Ok(());
        }
        match rx.try_recv() {
            Err(TryRecvError::Empty) => return Ok(()),
            Err(TryRecvError::Disconnected) => {
                self.pin_batch = None;
                self.timer(PIN_BATCH, 0);
                if let Some(job) = self.pin_worker.take() {
                    job.join().map_err(|_| io::Error::other("批量贴图线程异常"))?;
                }
                let done = self.pin_done;
                records::log(&self.root, &format!("批量钉图结束 成功={done} 总数={}", self.pin_total));
                if done == self.pin_total {
                    self.close();
                    self.flash(&format!("已钉到桌面 {done} 张"))
                } else {
                    self.flash(&format!("已钉 {done} 张，失败 {} 张，可重试", self.pin_total - done));
                    self.paint()?
                }
            }
            Ok((it, result)) => {
                self.pin_finished += 1;
                let result = result.and_then(|data| {
                    let mut img = Canvas::new(data.width, data.height)?;
                    img.data().copy_from_slice(&data.pixels);
                    drop(data);
                    self.pin(img, None, Some(it.clone()), false)
                });
                match result {
                    Ok(()) => {
                        self.pin_done += 1;
                        self.used(&it)?;
                        if let Some(i) = self.ui.list.iter().position(|v| v == &it) {
                            self.ui.selected.remove(&i);
                        }
                        self.ui.pending_selection.remove(&it);
                    }
                    Err(e) => records::log(&self.root, &format!("批量钉图单项失败 {e}")),
                }
                self.paint()?
            }
        }
        Ok(())
    }
    fn cycle_preview(&mut self, i: usize, next: bool) -> io::Result<()> {
        if self.ui.page != Page::Rack {
            if let Some(index) = self.ui.list.iter().position(|it| Some(it) == self.pins[i].item.as_ref()) {
                let len = self.ui.list.len();
                for step in 1..len {
                    let j = (index + if next { step } else { len - step }) % len;
                    if let it @ Item::Image(_) = &self.ui.list[j] {
                        return self.preview_image(it.clone());
                    }
                }
            }
            return Ok(());
        }
        let Some((row, index)) = self.pins[i].item.as_ref().and_then(|item| self.s.rack().locate(item)) else {
            return Ok(());
        };
        let items = &self.s.rack().rods[row].items;
        for step in 1..items.len() {
            let j = (index + if next { step } else { items.len() - step }) % items.len();
            if let it @ Item::Image(_) = &items[j] {
                return self.preview_image(it.clone());
            }
        }
        Ok(())
    }
    fn pin_item(&mut self, it: Item, preview: bool) -> io::Result<()> {
        match &it {
            Item::Image(p) if !preview => return self.request_photo(p, true, None),
            Item::Image(p) => self.pin(Canvas::load(p, 32768)?, None, Some(it.clone()), preview)?,
            Item::Note(_) | Item::Link(_) => {
                let text = it.name(&self.s).to_owned();
                self.pin(desk::text_pin(&text)?, Some(text), Some(it.clone()), preview)?
            }
            _ => return self.copy(&it),
        }
        if !preview {
            self.used(&it)?
        }
        Ok(())
    }
    /// 以路径绑定勾选，收集新图或列表重新排序后，失败项和受保护的原件仍然选中。
    fn start_recycle(&mut self, mut items: Vec<Item>, basket: bool) -> io::Result<()> {
        if self.recycling.is_some() {
            return Ok(());
        }
        let selected: std::collections::HashSet<_> = items.iter().map(|it| it.path().to_owned()).collect();
        items.retain(|it| self.s.can_recycle(&self.root, it));
        if items.is_empty() {
            self.flash("仅本版创建的截图可移到回收站");
            return Ok(());
        }
        let total = items.len();
        items.reverse();
        self.invalidate_undo();
        records::log(&self.root, &format!("开始回收截图 数量={total}"));
        if !basket {
            self.ui.clearing = selected.clone()
        }
        self.recycling = Some(Recycling {
            basket,
            items,
            selected,
            dirty: 0,
            total,
            finished: 0,
            failed: 0,
            running: None,
            stopped: false,
        });
        self.timer(RECYCLE_RESULT, 40);
        self.poll_recycle(false)
    }
    fn poll_recycle(&mut self, exiting: bool) -> io::Result<()> {
        let Some(mut batch) = self.recycling.take() else { return Ok(()) };
        // 鼠标捕获期间不改变索引，否则正在拖动的编号会指向下一张图片。
        if !exiting && (self.down.is_some() || batch.running.as_ref().is_some_and(|(_, job)| !job.is_finished())) {
            self.recycling = Some(batch);
            return Ok(());
        }
        self.timer(RECYCLE_RESULT, 0);
        if let Some((item, job)) = batch.running.take() {
            batch.finished += 1;
            self.ui.clearing.remove(item.path());
            if job.join().unwrap_or(false) {
                if let Err(e) = storage::remember_removed(&self.root, &self.s, std::slice::from_ref(&item)) {
                    records::log(&self.root, &format!("图片已回收，历史记录暂存失败 类型={:?}", e.kind()));
                    self.flash("图片已回收，记录写入本地回收站失败");
                }
                self.s.forget(std::slice::from_ref(&item));
                self.invalidate_undo();
                batch.selected.remove(item.path());
                self.ui.remove_thumb(item.path());
                // 批量回收按小批次写回，停止、退出和末项必须立即持久化。
                batch.dirty += 1;
                if batch.dirty >= 12 || batch.items.is_empty() || batch.stopped || exiting {
                    batch.dirty = 0;
                    if let Err(error) = self.save() {
                        self.ui.clearing.clear();
                        return Err(error);
                    }
                } else {
                    self.ui.refresh(&self.s)
                }
            } else {
                batch.failed += 1
            }
        }
        if (!exiting || !batch.basket) && !batch.stopped {
            if batch.basket {
                self.ui.selected = self
                    .ui
                    .list
                    .iter()
                    .enumerate()
                    .filter_map(|(i, it)| batch.selected.contains(it.path()).then_some(i))
                    .collect();
            }
            while let Some(item) = batch.items.pop() {
                // 每一项都在提交前重新判定可回收范围，避免旧选择误删后来替换的文件。
                if !self.s.can_recycle(&self.root, &item) {
                    batch.failed += 1;
                    batch.finished += 1;
                    continue;
                }
                let path = item.path().to_owned();
                let task = std::thread::Builder::new().name("recycle".into()).spawn(move || unsafe {
                    if OleInitialize(null()) < 0 {
                        return false;
                    }
                    let done = recycle(&path);
                    OleUninitialize();
                    done
                });
                let job = match task {
                    Ok(t) => t,
                    Err(e) => {
                        self.ui.clearing.clear();
                        if batch.dirty > 0 {
                            self.save()?
                        }
                        return Err(e);
                    }
                };
                batch.running = Some((item, job));
                self.recycling = Some(batch);
                if exiting {
                    return Ok(());
                }
                self.timer(RECYCLE_RESULT, 40);
                return self.paint();
            }
        }
        self.ui.clearing.clear();
        // 最后一项失败、提前关窗或只剩失效项时，同样落盘之前的成功记录。
        if batch.dirty > 0 {
            self.save()?
        }
        let count = batch.finished - batch.failed;
        if count > 0 {
            self.log_activity(format!("已回收 {count} 张截图"), None);
        }
        records::log(
            &self.root,
            &format!("截图回收结束 成功={count} 失败={} 已停止={}", batch.failed, batch.stopped || exiting),
        );
        if !batch.basket && batch.failed > 0 && !exiting {
            self.flash("部分截图回收失败，原挂件已保留")
        }
        if batch.basket && !batch.stopped && !exiting {
            self.flash(&format!("已回收 {count} 张，保留 {} 张", batch.selected.len()))
        }
        if !exiting {
            self.paint()?
        }
        Ok(())
    }
    /// 遵循列表顺序，已在当前杆的项目保留原位，挂不下的按身份继续勾选。
    fn hang_selected(&mut self, items: Vec<Item>) -> io::Result<()> {
        let target = self.ui.target;
        if target >= self.s.rack().rods.len() {
            return Err(io::Error::other("目标杆已不存在，请重新选择"));
        }
        let before = self.s.clone();
        let (mut added, mut moved, mut unchanged) = (0, 0, 0);
        self.ui.pending_selection.clear();
        for it in items {
            let origin = self.s.rack().locate(&it);
            if origin.is_some_and(|p| p.0 == target) {
                unchanged += 1;
                continue;
            }
            if self.s.rack().rods[target].items.len() >= CAPACITY {
                self.ui.pending_selection.insert(it);
                continue;
            }
            if self.s.rack_mut().place(it, target, usize::MAX) {
                if origin.is_some() {
                    moved += 1
                } else {
                    added += 1
                }
            }
        }
        let failed = self.ui.pending_selection.len();
        if added + moved > 0 {
            self.remember(before);
            self.save()?;
        } else {
            self.ui.refresh(&self.s)
        }
        if let Some(i) = self.ui.selected.iter().min().copied() {
            self.ui.index = i / self.ui.page_size;
            self.ui.focus = i;
            self.ui.row_offset = 0;
        }
        self.paint()?;
        records::log(
            &self.root,
            &format!("批量挂载 杆={target} 新增={added} 移动={moved} 已在杆上={unchanged} 满额={failed}"),
        );
        let result = if failed != 0 {
            format!("杆已满 · 已挂 {} 项，未挂 {failed} 项仍勾选", added + moved)
        } else if added + moved == 0 {
            "所选项目已在这根杆上".into()
        } else {
            format!("已挂 {} 项 · 移动 {moved} 项 · 原位 {unchanged} 项", added + moved)
        };
        self.flash(&result);
        Ok(())
    }
    fn remove(&mut self, items: Vec<Item>) -> io::Result<()> {
        if items.is_empty() {
            return Ok(());
        }
        if self.ui.page != Page::Texts
            && items.iter().any(|i| self.s.shared_note(i))
            && !confirm("所选便签也在其他场景中使用。确定同时删除这些文字吗？")
        {
            return Ok(());
        }
        if self.recycling.is_some() {
            self.flash("请等待本批截图回收完成");
            return Ok(());
        }
        let prior = self.s.clone();
        let mut items = items;
        // 清空或点 × 时，仅从本场景取下跨场景使用的自有截图。
        items.retain(|it| {
            if matches!(it, Item::Image(_))
                && self.s.scenes.iter().enumerate().any(|(i, sc)| i != self.s.scene && sc.locate(it).is_some())
            {
                self.s.rack_mut().remove(it);
                false
            } else {
                true
            }
        });
        let (owned, rest): (Vec<_>, Vec<_>) = items.into_iter().partition(|it| self.s.can_recycle(&self.root, it));
        if owned.is_empty() {
            self.remember(prior)
        } else {
            self.invalidate_undo()
        }
        // 只取下外部图片，绝不从图片篮子或其他场景清除其引用。
        let (notes, others): (Vec<_>, Vec<_>) = rest.into_iter().partition(|it| matches!(it, Item::Note(_)));
        if !notes.is_empty() {
            storage::remember_removed(&self.root, &self.s, &notes)?;
            self.s.forget(&notes)
        }
        for it in others {
            self.s.rack_mut().remove(&it)
        }
        self.save()?;
        if !owned.is_empty() {
            return self.start_recycle(owned, false);
        }
        self.paint()
    }
    /// 菜单按任务分组。只展示有内容的恢复、撤销和连续粘贴入口，快捷键来自实际注册结果。
    fn build_tray_menu(&self) -> io::Result<HMENU> {
        let root = unsafe { CreatePopupMenu() };
        if root.is_null() {
            return Err(io::Error::last_os_error());
        }
        let key = |name: &str, i: usize| {
            let (vk, mods) = self.s.hotkey(i);
            if self.s.shortcuts && vk != 0 && self.ui.conflicts & (1 << i) == 0 {
                format!("{name}\t{}", desk::key_label(vk, mods))
            } else {
                name.to_owned()
            }
        };
        let group = |title: &str, rows: &[(u32, &str, bool)]| append_group(root, title, rows);
        let sep = (0, "", false);
        append_commands(
            root,
            &[
                (1, &key(if self.ui.page == Page::Rack { "收起挂架" } else { "展开挂架" }, 0), false),
                (66, &key("工具箱…", 20), false),
                (67, &key("快捷启动", 21), false),
                sep,
                (3, &key("区域截图", 1), false),
                (26, &key("滚动长截图", 4), false),
            ],
        );
        if self.recovery.is_some() {
            append_commands(root, &[(27, "找回刚取消的长图", false)])
        }
        group(
            "截图工具",
            &[
                (70, &key("取色", 5), false),
                (71, &key("全屏截图", 6), false),
                (72, &key("上次选区", 7), false),
                (4, "延时 3 秒截图", false),
                (73, &key("白板", 8), false),
                (78, "屏幕尺子", false),
                (79, "打开截图工程…", false),
                sep,
                (87, &key("屏幕录制…", 23), false),
                (88, "裁剪录像…", false),
            ],
        )?;
        append_commands(root, &[(5, &key("剪贴板贴图", 3), false)]);
        let manage = key("贴图管理…", 10);
        let toggle = key("显示或隐藏当前组", 9);
        let release = key("解除鼠标穿透", 15);
        let mut pins = vec![(6, manage.as_str(), false), (74, toggle.as_str(), false), (75, release.as_str(), false)];
        if self.last_pin.contains_key(&(self.s.rack().id, self.group)) {
            pins.push((76, "恢复刚关闭的贴图", false))
        }
        group("贴图管理", &pins)?;
        append_commands(
            root,
            &[sep, (63, &key("快速搜索", 19), false), (7, "图片篮子", false), (8, "文字信封", false)],
        );
        let quick = key("常用文字", 16);
        let history = key("剪贴板浮窗", 26);
        let mut clipboard = vec![
            (171, history.as_str(), false),
            (60, quick.as_str(), false),
            (61, "转为纯文本", false),
            (77, "编辑当前剪贴板", false),
            (86, "文件复制收藏…", false),
        ];
        if !self.paste_queue.is_empty() {
            append_commands(root, &[(62, &format!("连续粘贴 · 剩余 {} 条", self.paste_queue.len()), false)]);
            clipboard.push((64, "结束连续粘贴", false))
        }
        clipboard.extend([
            sep,
            (84, if self.s.clip_pause_until > now() { "恢复剪贴板收集…" } else { "暂停剪贴板收集…" }, false),
            (21, "收集剪贴板图片", self.s.collect_image),
            (22, "收集剪贴板文字", self.s.collect_text),
        ]);
        group("剪贴板工具", &clipboard)?;
        let search = key("搜索全部", 2);
        let quick_action = key("快捷操作", 11);
        let flow = key("工具组合…", 22);
        let new_note = key("随手记", 24);
        let mut organize = vec![
            (2, quick_action.as_str(), false),
            (10, &new_note, false),
            (89, "桌面便签…", false),
            (91, "操作历史与恢复…", false),
            (90, &flow, false),
            (11, "添加图片或文件", false),
            (12, "添加文件夹", false),
            (13, "挂载网页", false),
            sep,
            (9, search.as_str(), false),
            (23, "自动挂上新图", self.s.auto_hang),
            (25, "当前场景全部取下 · 保留原件", false),
        ];
        if self.recycling.is_none() {
            if !self.undo.is_empty() {
                organize.push((24, "撤销最近一次整理    Ctrl+Z", false))
            }
            if !self.redo.is_empty() {
                organize.push((65, "重做上次整理    Ctrl+Y", false))
            }
        }
        group("添加与整理", &organize)?;
        let deck = key("键位直达", 25);
        let mut scenes = vec![(14, "管理工作场景", false), (170, deck.as_str(), false), sep];
        scenes.extend(
            self.s.scenes.iter().enumerate().map(|(i, scene)| (100 + i as u32, scene.name.as_str(), self.s.scene == i)),
        );
        group("工作场景", &scenes)?;
        append_commands(root, &[sep]);
        let mut focus = vec![
            (85, "演示模式 · 隐藏挂架和贴图", false),
            (172, "临时防休眠…", self.awake.is_some()),
            (173, "提醒与待办", false),
            sep,
            (80, "专注 15 分钟", false),
            (81, "专注 60 分钟", false),
            (82, "持续专注", self.s.focus_until == u64::MAX),
        ];
        if self.s.focused() {
            focus.push((83, "退出专注", false))
        }
        group(&self.s.focus_label(), &focus)?;
        group("外观与显示器", &[(16, "外观材质", false), (19, "显示器与上沿响应", false)])?;
        append_commands(
            root,
            &[
                (17, &key("偏好设置", 12), false),
                (
                    20,
                    if self.pending_update.is_some() {
                        "取消退出时更新…"
                    } else if self.updates.is_some() {
                        "取消更新任务"
                    } else {
                        "检查更新…"
                    },
                    false,
                ),
                sep,
                (18, "退出晾衣架", false),
            ],
        );
        Ok(root)
    }
    fn set_focus_duration(&mut self, v: u32) -> io::Result<()> {
        self.s.focus_until = match v {
            1 => now() + 900000,
            2 => now() + 3600000,
            3 => u64::MAX,
            4 => 0,
            _ => return Ok(()),
        };
        self.invalidate_undo();
        self.save()?;
        self.sync();
        if self.s.focused() {
            self.discard_selection = true;
            self.discard_qr = true;
            if self.extract_single {
                self.ocr_reader = None;
            }
            self.dismiss_shot();
            self.pins.retain(|pin| !pin.preview);
            self.timer(HOVER, 0);
            self.preview_wanted = None;
            self.cancel_copy();
        }
        records::log(&self.root, &format!("专注模式 选项={v}"));
        self.paint()
    }
    fn tray_menu(&mut self) -> io::Result<()> {
        if self.s.presenting {
            return match popup(self.h, &[(85, "退出演示模式", false), (18, "退出晾衣架", false)]) {
                85 => self.present_mode(),
                18 => self.action(Act::Quit),
                _ => Ok(()),
            };
        }
        let a = show_menu(self.h, self.build_tray_menu()?);
        let act = match a {
            1 => return self.toggle(),
            2 => Act::Go(Page::Home),
            3 => Act::Capture,
            26 => Act::Scroll,
            27 => Act::RestoreLong,
            4 => Act::Delay,
            5 => Act::Pin,
            6 => Act::PinMenu,
            7 => Act::Go(Page::Images),
            8 => Act::Go(Page::Texts),
            9 => Act::Go(Page::Search),
            10 => return self.command(24),
            11 => Act::File,
            12 => Act::Folder,
            13 => Act::Link,
            14 => Act::Go(Page::Scenes),
            70 => return self.command(5),
            71 => return self.command(2),
            72 => return self.command(3),
            73 => return self.command(4),
            74 => return self.pins_command(3),
            75 => return self.pins_command(4),
            76 => return self.pins_command(5),
            77 => Act::ClipboardText,
            66 => Act::Go(Page::Tools),
            78 => return self.capture(78),
            79 => return self.open_project(),
            67 => Act::Launcher,
            170 => Act::QuickView(1),
            171 => Act::QuickView(2),
            172 => return self.awake_menu(),
            173 => return self.agenda(),
            80..=83 => return self.set_focus_duration(a - 79),
            86 => Act::FileClips,
            87 => return self.open_recorder(false),
            88 => return self.open_recorder(true),
            89 => return self.desktop_note(None),
            90 => return self.flow_menu(),
            91 => Act::Activity(0),
            84 => Act::ClipPause,
            85 => Act::Presentation,
            100..=107 if ((a - 100) as usize) < self.s.scenes.len() => Act::Scene((a - 100) as usize),
            16 => Act::Go(Page::Themes),
            17 => Act::Go(Page::Settings),
            18 => Act::Quit,
            19 => Act::Display,
            20 => Act::Update,
            21 => Act::Switch(2),
            22 => Act::Switch(3),
            23 => Act::Switch(4),
            24 => Act::Undo,
            65 => Act::Redo,
            60 => Act::QuickText,
            61 => Act::Plain,
            62 => Act::Sequence,
            63 => Act::Find,
            64 => {
                self.paste_queue.clear();
                self.paste_version = self.paste_version.wrapping_add(1);
                self.flash("已结束连续粘贴");
                return Ok(());
            }
            25 if self.recycling.is_none() => {
                self.remember(self.s.clone());
                for rod in &mut self.s.rack_mut().rods {
                    rod.items.clear()
                }
                self.s.rack_mut().locked.clear();
                self.s.rack_mut().temporary.clear();
                return self.change();
            }
            _ => Act::None,
        };
        self.action(act)
    }
    /// 粘贴前只接受当前仍聚焦的可写输入框；不支持的应用保留纯文本供 Ctrl+V 使用。
    fn paste_plain(&mut self, direct: bool) -> io::Result<()> {
        let target = if direct { paste_target() } else { None };
        let Some(text) = plain_text() else {
            self.flash("剪贴板没有可转换的文字");
            return Ok(());
        };
        if !copy_text(self.h, &text) {
            self.notice_copy(false, false)
        } else if !target.is_some_and(paste_to) {
            self.flash("已复制纯文本 · Ctrl+V 粘贴")
        }
        Ok(())
    }
    /// 每次发出后只移除这一项。原件缺失时略过，剪贴板占用或取消则保留队首。
    fn advance_queue(&mut self, target: Option<(HWND, HWND)>) {
        self.notified = unsafe { GetClipboardSequenceNumber() };
        self.paste_queue.pop_front();
        self.paste_version = self.paste_version.wrapping_add(1);
        let status = if target.is_some_and(paste_to) { "已粘贴" } else { "已复制 · Ctrl+V 粘贴" };
        self.flash(&format!("{status}   剩余 {} 条", self.paste_queue.len()))
    }
    fn next_text(&mut self, direct: bool) -> io::Result<()> {
        if !direct && matches!(self.ui.page, Page::Texts | Page::Images | Page::Search) && !self.ui.selected.is_empty()
        {
            self.paste_queue = self
                .ui
                .list
                .iter()
                .enumerate()
                .filter(|(i, _)| self.ui.selected.contains(i))
                .map(|(_, it)| it.clone())
                .collect();
            self.paste_version = self.paste_version.wrapping_add(1);
            let n = self.paste_queue.len();
            self.ui.selected.clear();
            self.ui.pending_selection.clear();
            records::log(&self.root, &format!("开始连续粘贴 数量={n}"));
            self.paint()?;
            if self.s.shortcuts && self.s.hotkey(18).0 != 0 && self.ui.conflicts & (1 << 18) == 0 {
                let (key, mods) = self.s.hotkey(18);
                self.flash(&format!("已排好 {n} 条 · 按 {} 逐条粘贴", desk::key_label(key, mods)))
            } else {
                self.flash(&format!("已排好 {n} 条 · 托盘点连续粘贴逐条复制"))
            }
            return Ok(());
        }
        while let Some(it) = self.paste_queue.front().cloned() {
            let mut target = if direct { paste_target() } else { None };
            let ok = match &it {
                Item::Note(id) => {
                    if !self.s.texts.iter().any(|n| &n.id == id) {
                        self.paste_queue.pop_front();
                        continue;
                    };
                    let Some(ok) = self.copy_template(id)? else { return Ok(()) };
                    ok
                }
                Item::Link(url) => copy_text(self.h, url),
                Item::File(path) | Item::Image(path) if !Path::new(path).exists() => {
                    self.paste_queue.pop_front();
                    continue;
                }
                Item::File(path) => {
                    target = None;
                    copy_paths(self.h, &[path])
                }
                Item::Image(path) => {
                    let target = if direct { image_target() } else { None };
                    return self.load_photo(path, files::Photo::Queue(target, self.paste_version));
                }
            };
            if ok {
                self.advance_queue(target)
            } else {
                self.notice_copy(false, false)
            }
            return Ok(());
        }
        self.flash("请在搜索全部、图片篮子或文字信封勾选并建立队列");
        Ok(())
    }
    /// 仅按明确操作收藏路径或重放文件列表，不打开文件，也不移动原件。
    fn favorite_files(&mut self) -> io::Result<()> {
        let mut menu = vec![(1, "收藏剪贴板中的文件或文件夹", false)];
        if !self.s.file_clips.is_empty() {
            menu.extend([(2, "复制全部有效文件", false), (0, "", false)])
        }
        let labels = self
            .s
            .file_clips
            .iter()
            .map(|p| Path::new(p).file_name().and_then(|v| v.to_str()).unwrap_or(p).to_owned())
            .collect::<Vec<_>>();
        menu.extend(labels.iter().enumerate().map(|(i, l)| (i as u32 + 10, l.as_str(), false)));
        match content_menu(self.h, &menu) {
            1 => {
                let paths = copied_files().ok_or_else(|| io::Error::other("剪贴板暂时被占用"))?;
                if paths.is_empty() {
                    self.flash("请先在资源管理器中复制文件");
                    return Ok(());
                }
                let mut count = 0;
                for path in paths {
                    if self.s.file_clips.len() == 50 {
                        break;
                    }
                    if !self.s.file_clips.iter().any(|p| p.eq_ignore_ascii_case(&path))
                        && Path::new(&path).is_absolute()
                    {
                        self.s.file_clips.push(path);
                        count += 1
                    }
                }
                self.change()?;
                self.flash(&format!("新增收藏 {count} 项 · 最多 50 项"))
            }
            2 => {
                let paths =
                    self.s.file_clips.iter().filter(|p| Path::new(p).exists()).map(String::as_str).collect::<Vec<_>>();
                if paths.is_empty() {
                    self.flash("收藏的文件均不在原位置")
                } else {
                    let ok = copy_paths(self.h, &paths);
                    self.notice_copy(ok, false)
                }
            }
            n if n >= 10 => {
                let i = (n - 10) as usize;
                let path = &self.s.file_clips[i];
                let label = format!("复制路径   {}", path.chars().take(78).collect::<String>());
                match content_menu(
                    self.h,
                    &[(1, "复制文件", false), (2, &label, false), (3, "移出收藏 · 保留原文件", false)],
                ) {
                    1 if !Path::new(path).exists() => self.flash("原件不存在，请检查路径"),
                    1 => {
                        let ok = copy_paths(self.h, &[path]);
                        self.notice_copy(ok, false)
                    }
                    2 => {
                        let ok = copy_text(self.h, path);
                        self.notice_copy(ok, false)
                    }
                    3 => {
                        self.s.file_clips.remove(i);
                        self.change()?
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn expire_clip(&mut self) {
        self.timer(EXPIRE_CLIP, 0);
        let Some((seq, due)) = self.secret_deadline.take() else { return };
        if self.s.expire_secret == 0
            || self.s.focused()
            || self.s.presenting
            || self.captured
            || self.s.clip_pause_until != 0
        {
            return;
        }
        let now = Instant::now();
        if now < due {
            self.timer(EXPIRE_CLIP, (due - now).as_millis().max(1) as u32);
            self.secret_deadline = Some((seq, due));
            return;
        }
        match clear_matching(self.h, seq) {
            Some(true) => records::log(&self.root, "到期已清除同一份敏感剪贴板文字"),
            None if now.duration_since(due) < Duration::from_secs(3) => {
                self.secret_deadline = Some((seq, due));
                self.timer(EXPIRE_CLIP, 180)
            }
            _ => {}
        }
    }
    /// 仅在用户调用时显示收藏条目。选择后写入剪贴板，不模拟键盘输入。
    fn quick_text(&mut self, direct: bool) -> io::Result<()> {
        let target = if direct { paste_target() } else { None };
        let favorites: Vec<_> =
            self.s.texts.iter().filter(|n| self.s.favorites.contains(&Item::Note(n.id.clone()))).collect();
        // 空列表也能从菜单新建模板。
        let labels: Vec<_> = favorites
            .iter()
            .map(|n| {
                (if n.title.is_empty() { n.content.lines().next().unwrap_or("") } else { &n.title })
                    .chars()
                    .take(44)
                    .collect::<String>()
            })
            .collect();
        let mut menu: Vec<_> = labels.iter().enumerate().map(|(i, l)| (i as u32 + 1, l.as_str(), false)).collect();
        let add = lang::label("＋ 新建常用模板…");
        menu.push((u32::MAX - 1, add.as_ref(), false));
        let chosen = content_menu(self.h, &menu);
        if chosen == u32::MAX - 1 {
            return self.sample_template();
        }
        if let Some(id) = chosen.checked_sub(1).and_then(|i| favorites.get(i as usize)).map(|it| it.id.clone()) {
            let Some(ok) = self.copy_template(&id)? else { return Ok(()) };
            if ok {
                // 只从本程序弹出的菜单恢复焦点，用户已切换到别的应用时绝不抢回。
                if let Some((window, _)) = target {
                    unsafe {
                        if GetForegroundWindow() == self.h && IsWindow(window) != 0 {
                            SetForegroundWindow(window);
                        }
                    }
                }
                if !target.is_some_and(paste_to) {
                    self.flash("常用文字已复制 · Ctrl+V 粘贴")
                }
            } else {
                self.notice_copy(false, false)
            }
        }
        Ok(())
    }
    fn edit_note(&mut self, it: &Item) -> io::Result<()> {
        let Item::Note(id) = it else { return Ok(()) };
        self.edit_text(Some(id), it.name(&self.s).to_owned())
    }
    /// 编辑历史记录保持原编号和日期。编辑系统剪贴板另存为记录，不覆盖同名的旧便签。
    fn edit_text(&mut self, id: Option<&str>, value: String) -> io::Result<()> {
        let title = if id.is_some() {
            "编辑便签 · Ctrl+Enter 保存并复制"
        } else {
            "编辑当前剪贴板 · Ctrl+Enter 保存并复制"
        };
        let seq = unsafe { GetClipboardSequenceNumber() };
        let Some((text, copy)) = edit_dialog(title, &value, true, false, true, false) else { return Ok(()) };
        // Win32 多行控件以 CRLF 表示换行。仅打开后保存时保留原文，避免产生内容相同的副本。
        let text = if text.replace("\r\n", "\n") == value.replace("\r\n", "\n") { value } else { text };
        let copy = copy
            && (seq == unsafe { GetClipboardSequenceNumber() }
                || confirm("编辑期间剪贴板已经变化。是否替换为编辑后的文字？选择“取消”只保存记录。"));
        self.save_text(id, text, copy)
    }
    fn save_text(&mut self, id: Option<&str>, text: String, copy: bool) -> io::Result<()> {
        self.ui.remember_selection();
        self.s.write_note(id, text.clone())?;
        self.invalidate_undo();
        self.save()?;
        let copied = copy && copy_text(self.h, &text);
        if copied {
            self.notified = unsafe { GetClipboardSequenceNumber() }
        }
        records::log(&self.root, &format!("文字编辑 已有记录={} 请求复制={copy} 已复制={copied}", id.is_some()));
        self.paint()?;
        if copied {
            self.notice_copy(true, false)
        } else if copy {
            self.flash("文字已保存，剪贴板写入失败")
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
                (21, "提取图片文字…", false),
                (22, "识别二维码…", false),
                (5, "另存副本", false),
            ]);
        }
        if note {
            let pinned = self.s.texts.iter().any(|n| n.id == it.path() && n.pinned);
            opts.extend([
                (4, "编辑便签", false),
                (54, "按模板复制…", false),
                (45, "预览代码与 Markdown", false),
                (3, "贴到桌面", false),
                (47, "桌面便签 · 待办与提醒", self.s.stickies.iter().any(|p| p.id == it.path())),
                (18, "自定义名称…", false),
                (19, "设置分类…", false),
                (20, if pinned { "取消置顶" } else { "置顶" }, pinned),
            ]);
        }
        if note && self.s.texts.iter().any(|n| n.id == it.path() && n.template_number.is_some()) {
            opts.push((55, "重置模板编号", false));
        }
        if !note {
            let a = self.s.annotations.get(it.path());
            opts.extend([
                (48, if a.is_some_and(|m| !m.text.is_empty()) { "编辑附注…" } else { "添加附注…" }, false),
                (49, "快速标记…", a.is_some_and(|m| m.mark > 0)),
                (50, "设置提醒…", a.is_some_and(|m| m.alarm > 0)),
            ]);
            opts.push((18, "自定义显示名称…", false));
            opts.push((6, if matches!(it, Item::Link(_)) { "复制网址" } else { "复制路径" }, false));
        }
        if matches!(it, Item::Image(_) | Item::File(_)) {
            opts.push((7, "打开位置", false));
            if !Path::new(it.path()).exists() {
                opts.push((15, "重新选择文件…", false));
                if !image {
                    opts.push((16, "重新选择文件夹…", false));
                }
            }
        }
        if image || note {
            opts.push((17, "加入收藏", self.s.favorites.contains(&it)))
        }
        opts.push((46, "加入连续粘贴队列", false));
        opts.push((41, "发送到工具", false));
        if self.ui.page == Page::Rack {
            opts.push((42, "多选    Ctrl + 单击", self.ui.rack_selection.contains(&it)));
            if self.s.rack().bundles.iter().any(|g| g.contains(&it)) {
                opts.extend([(51, "叠放组命名…", false), (52, "分组标识色…", false), (53, "选择封面…", false)]);
                opts.push((43, "选择整组", false));
                opts.push((44, "取消叠放", false));
            }
        }
        let mounted = self.s.rack().locate(&it);
        opts.push((0, "", false));
        opts.push((8, "挂到或移动到其他杆…", false));
        if mounted.is_some() {
            opts.push((9, "常驻", self.s.rack().locked.contains(&it)));
            opts.push((40, "临时挂载…", self.s.rack().temporary.iter().any(|t| t.item == it)));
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
        let kind = match it {
            Item::Image(_) => 0,
            Item::Note(_) => 1,
            Item::File(_) => 2,
            Item::Link(_) => 3,
        };
        match self.item_popup(kind, &opts)? {
            54 if note => {
                if let Some(ok) = self.copy_template(it.path())? {
                    self.notice_copy(ok, false);
                }
            }
            55 if note && confirm("下一次编号将从 001 开始，继续？") => {
                if let Some(n) = self.s.texts.iter_mut().find(|n| n.id == it.path()) {
                    n.template_number = None;
                    self.save()?;
                    records::log(&self.root, "模板编号已重置");
                }
            }
            48 => return self.annotate(&it, Act::Annotate),
            49 => return self.annotate(&it, Act::Flag),
            50 => return self.annotate(&it, Act::Alarm),
            cmd @ 51..=53 => return self.bundle_style(&it, cmd),
            47 => return self.desktop_note(Some(it.path().into())),
            46 => {
                if self.paste_queue.len() >= 1000 {
                    self.flash("粘贴队列已满")
                } else {
                    self.paste_queue.push_back(it);
                    self.flash(&format!("已加入队列 · 共 {} 项", self.paste_queue.len()))
                }
            }
            17 => self.toggle_favorite(it)?,
            40 => return self.set_temporary(it),
            41 => return self.send_items(vec![it]),
            42 => {
                if let Some((row, index)) = mounted {
                    return self.pick_card(row, index, false);
                }
            }
            n @ (43 | 44) => {
                if let Some(group) = self.s.rack().bundles.iter().find(|g| g.contains(&it)) {
                    self.ui.rack_selection = group.iter().cloned().collect();
                    if n == 44 {
                        return self.rack_action(7);
                    }
                    return self.paint();
                }
            }
            18 if !note => {
                let old = self.s.labels.get(it.path()).map_or("", String::as_str);
                let Some(next) = input("显示名称 · 留空恢复原名，不修改原件", old, false) else {
                    return Ok(());
                };
                let next = next.trim();
                if next.chars().count() > 40 || next.chars().any(char::is_control) {
                    return Err(io::Error::other("请输入最多 40 个可见字符"));
                }
                if next == old {
                    return Ok(());
                }
                self.remember(self.s.clone());
                self.ui.remember_selection();
                if next.is_empty() {
                    self.s.labels.remove(it.path());
                } else {
                    self.s.labels.insert(it.path().to_owned(), next.into());
                }
                self.change()?;
                records::log(&self.root, &format!("更新挂件显示名 清除={}", next.is_empty()));
            }
            cmd @ 18..=20 if note => {
                if let Some(n) = self.s.texts.iter_mut().find(|n| n.id == it.path()) {
                    if cmd == 20 {
                        n.pinned = !n.pinned
                    } else {
                        let field = if cmd == 18 { &mut n.title } else { &mut n.category };
                        let Some(value) = input(
                            if cmd == 18 {
                                "自定义名称 · 留空恢复正文"
                            } else {
                                "文字分类 · 留空移出分类"
                            },
                            field,
                            false,
                        ) else {
                            return Ok(());
                        };
                        if value.trim().chars().count() > 40 {
                            return Err(io::Error::other("名称或分类不能超过 40 个字符"));
                        }
                        *field = value.trim().to_owned();
                    }
                    self.ui.remember_selection();
                    self.invalidate_undo();
                    self.change()?;
                    records::log(&self.root, &format!("便签整理 操作={cmd}"));
                }
            }
            1 => {
                if image {
                    if shell(it.path(), None) {
                        self.used(&it)?
                    }
                } else {
                    self.copy(&it)?
                }
            }
            21 if image => return self.extract_text(it.path().to_owned()),
            22 if image => return self.qr_file(it.path().to_owned()),
            2 => self.copy(&it)?,
            3 => self.read_image(it)?,
            45 if note => return self.preview_note(it.name(&self.s).to_owned()),
            4 if note && self.ui.page == Page::Rack => {
                return self.quick_note(Some(it.path().to_owned()), mounted.map_or(self.ui.row, |p| p.0))
            }
            4 if note => self.edit_note(&it)?,
            4 => return self.load_photo(it.path(), files::Photo::Edit),
            cmd @ 15..=16 => {
                let candidate = if cmd == 16 { directory() } else { choose(false, "") };
                if let Some(p) = candidate {
                    let new = Item::from_file(p);
                    if image {
                        Canvas::load(new.path(), 96)?;
                    }
                    self.remember(self.s.clone());
                    if !self.s.relink(&it, new) {
                        self.flash("目标重复或类型不一致")
                    } else {
                        self.ui.remove_thumb(it.path());
                        self.change()?
                    }
                }
            }
            5 => {
                if let Some(dest) = choose(true, "png") {
                    Canvas::load(it.path(), 32768)?.save_copy(Path::new(&dest), Some(it.path()))?
                }
            }
            6 => {
                let ok = copy_text(self.h, it.path());
                if ok {
                    self.used(&it)?
                }
                self.notice_copy(ok, false)
            }
            7 => {
                shell("explorer.exe", Some(&format!("/select,\"{}\"", it.path())));
            }
            8 => {
                if let Some(row) = self.pick_row() {
                    self.remember(self.s.clone());
                    if !self.s.rack_mut().place(it, row, usize::MAX) {
                        self.flash("目标杆已满")
                    }
                    self.change()?
                }
            }
            9 => {
                self.remember(self.s.clone());
                self.s.rack_mut().temporary.retain(|t| t.item != it);
                let v = &mut self.s.rack_mut().locked;
                if v.contains(&it) {
                    v.retain(|i| i != &it)
                } else {
                    v.push(it)
                }
                self.change()?
            }
            10 => self.remove(vec![it])?,
            a @ 11..=14 => {
                if let Some((row, idx)) = mounted {
                    self.remember(self.s.clone());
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
    /// 杆名拖动和右键移动共用顺序变更逻辑。默认接收杆、篮子目标和浏览进度跟随原杆。
    fn move_row(&mut self, from: usize, to: usize) -> io::Result<()> {
        let scene = self.s.rack_mut();
        if from == to || from.max(to) >= scene.rods.len() {
            return self.paint();
        }
        let remap = |i: usize| {
            if i == from {
                to
            } else if from < i && i <= to {
                i - 1
            } else if to <= i && i < from {
                i + 1
            } else {
                i
            }
        };
        let rod = scene.rods.remove(from);
        scene.rods.insert(to, rod);
        scene.default = remap(scene.default);
        scene.basket_target = scene.basket_target.map(remap);
        let id = scene.id;
        let old = std::mem::take(&mut self.ui.offsets);
        for ((key, i), value) in old {
            self.ui.offsets.insert((key, if key == id { remap(i) } else { i }), value);
        }
        self.ui.row = to;
        self.ui.target = to;
        self.ui.offset = self.ui.offsets.get(&(id, to)).copied().unwrap_or(0);
        self.ui.hovered = None;
        self.ui.hot = Act::None;
        self.invalidate_undo();
        self.change()?;
        records::log(&self.root, &format!("挂杆排序 原位置={from} 新位置={to}"));
        Ok(())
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
                (6, "防止下拉清空", r.pull_locked),
                (8, if r.collapsed { "展开本杆" } else { "折叠本杆" }, r.collapsed),
                (9, "只显示当前杆的挂件", self.s.rack_focus),
                (11, "挂杆标识色…", r.marker.is_some()),
                (12, "极简模式", self.s.minimal_rack),
                (10, "选择本杆全部挂件    Ctrl+A", false),
                (13, "本次保持展开    Ctrl+L", self.ui.stay_open),
                (14, "按相似度叠放本杆图片", false),
                (7, "智能接收 · 上方优先…", !r.rule.is_empty()),
                (3, "向上移动", false),
                (4, "向下移动", false),
                (5, "移除杆，保留原件", false),
            ],
        );
        let row = self.s.rack_mut();
        match result {
            1 => row.default = i,
            11 => {
                let mut list = vec![(1, "跟随主题", row.rods[i].marker.is_none())];
                for (k, (label, hex)) in desk::ACCENTS.iter().enumerate() {
                    let ink = if *hex == 0 { 0xff1667be } else { 0xff000000 | hex };
                    list.push((k as u32 + 2, *label, row.rods[i].marker == Some(ink)));
                }
                let choice = popup(self.h, &list);
                if choice == 0 {
                    return Ok(());
                }
                row.rods[i].marker = if choice == 1 {
                    None
                } else {
                    let value = desk::ACCENTS[choice as usize - 2].1;
                    Some(if value == 0 { 0xff1667be } else { 0xff000000 | value })
                };
                records::log(&self.root, &format!("挂杆标识色 杆号={i} 选项={choice}"));
            }
            12 => return self.action(Act::MinimalRack),
            13 => return self.action(Act::RackPick(9)),
            14 => {
                let paths = row.rods[i]
                    .items
                    .iter()
                    .filter(|it| {
                        matches!(it, Item::Image(_))
                            && !row.locked.contains(it)
                            && !row.bundles.iter().any(|g| g.contains(it))
                    })
                    .map(|it| it.path().to_owned())
                    .collect::<Vec<_>>();
                if paths.len() < 2 {
                    self.flash("本杆至少需要两张未叠放、未锁定的图片");
                    return Ok(());
                }
                let scene = row.id;
                return self.start_files(paths, files::Task::Bundle(scene));
            }
            8 => {
                row.rods[i].collapsed = !row.rods[i].collapsed;
                records::log(&self.root, &format!("挂杆显示 位置={i} 折叠={}", row.rods[i].collapsed));
            }
            9 => {
                self.ui.row = i;
                self.ui.target = i;
                return self.action(Act::RackFocus);
            }
            10 => {
                self.ui.rack_selection = row.rods[i].items.iter().cloned().collect();
                self.ui.row = i;
                if row.rods[i].collapsed {
                    row.rods[i].collapsed = false;
                    self.save()?
                }
                return self.paint();
            }
            7 => return self.smart_rule(i),
            2 => {
                if let Some(v) = input("杆名称", &name, false).filter(|v| !v.trim().is_empty()) {
                    row.rods[i].name = v
                }
            }
            3 | 4 => {
                let target = if result == 3 { i.saturating_sub(1) } else { (i + 1).min(n - 1) };
                return self.move_row(i, target);
            }
            6 => {
                let enabled = !row.rods[i].pull_locked;
                row.rods[i].pull_locked = enabled;
                records::log(&self.root, &format!("挂杆防止下拉清空 位置={i} 开启={enabled}"));
            }
            5 if n > 1 && confirm("移除此杆并保留原文件、图片记录和文字？") => {
                let removed = row.rods.remove(i);
                row.locked.retain(|item| !removed.items.contains(item));
                row.temporary.retain(|t| !removed.items.contains(&t.item));
                self.ui.offsets.remove(&(row.id, i));
                for j in i + 1..n {
                    if let Some(offset) = self.ui.offsets.remove(&(row.id, j)) {
                        self.ui.offsets.insert((row.id, j - 1), offset);
                    }
                }
                row.basket_target = row.basket_target.filter(|&t| t != i).map(|t| if t > i { t - 1 } else { t });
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
        if self.recycling.is_some() && self.ui.page == Page::Images {
            return Ok(());
        }
        match a {
            Act::Launch(i) => return self.result_menu(i),
            Act::Lane(i) => return self.lane_action(i, true),
            Act::Go(Page::Home) if self.ui.page == Page::Rack => return self.right(Act::Scene(self.s.scene)),
            Act::DropTool(_) => return self.configure_dock(),
            Act::DeckKey(k) => return self.binding_menu(k),
            Act::Theme(i) if i < MATERIALS.len() => return self.theme_options(i),
            Act::Card(r, i) | Act::Clip(r, i) | Act::Remove(r, i) => {
                let Some(it) = self.s.rack().rods.get(r).and_then(|v| v.items.get(i)).cloned() else { return Ok(()) };
                if self.ui.rack_selection.contains(&it) {
                    return self.rack_menu();
                }
                self.menu_item(it)?
            }
            Act::Entry(i) | Act::Select(i) => self.menu_item(self.ui.list[i].clone())?,
            Act::Row(r) => self.row_menu(r)?,
            Act::Go(Page::Tools) => return self.rack_tools(),
            Act::Scene(i) | Act::SceneMenu(i) => {
                match popup(
                    self.h,
                    &[
                        (1, "重命名场景", false),
                        (3, "场景快捷键…", self.s.scenes[i].trigger_key.0 != 0),
                        (4, "按前台应用切换…", !self.s.scenes[i].foreground.is_empty()),
                        (5, "独立记住外观、预览和常用工具", self.s.scenes[i].view.is_some()),
                        (6, "场景截图目录…", !self.s.scenes[i].capture_folder.is_empty()),
                        (7, "智能挂杆…", self.s.scenes[i].smart_lane != 0),
                        (8, "按时间段切换…", self.s.scenes[i].clock_rule.is_some()),
                        (9, "接入显示器时切换…", !self.s.scenes[i].screen_rule.is_empty()),
                        (10, "规则优先级…", self.s.scenes[i].priority > 0),
                        (11, "设置工作区…", false),
                        (12, "恢复工作区", false),
                        (2, "删除此场景", false),
                    ],
                ) {
                    k @ 3..=6 => return self.scene_config(i, k),
                    k @ 7..=12 => return self.workspace_menu(i, k),
                    1 => {
                        if let Some(v) =
                            input("场景名称", &self.s.scenes[i].name, false).filter(|s| !s.trim().is_empty())
                        {
                            self.s.scenes[i].name = v
                        }
                    }
                    2 if self.s.scenes.len() > 1 && confirm("确认删除此场景吗？原文件和共享的文字及图片会保留。") =>
                    {
                        if i == self.s.scene {
                            self.s.switch_view(if i == 0 { 1 } else { i - 1 });
                        }
                        let removed = self.s.scenes.remove(i);
                        self.deferred_pins.retain(|p| p.scene != removed.id);
                        if i <= self.s.scene {
                            self.s.scene = self.s.scene.saturating_sub(1);
                            self.group = self.s.rack().active_group.unwrap_or_default()
                        }
                        self.ui.row = self.s.rack().default
                    }
                    _ => return Ok(()),
                }
                self.invalidate_undo();
                self.change()?;
                self.sync();
                self.switch_pins()
            }
            _ if self.ui.page == Page::Editor => self.close(),
            _ => self.tray_menu()?,
        }
        Ok(())
    }
    /// 只在挂架偏好和材质页使用同一预览窗口。离开页面立即释放，避免遮挡其他应用。
    fn preference_page(&mut self, tab: usize) -> io::Result<()> {
        self.end_search();
        self.ui.preferences = tab.min(desk::TABS.len() - 1);
        self.ui.query.clear();
        self.ui.index = 0;
        self.ui.focus = 0;
        self.ui.setting_focus = Act::None;
        self.ui.hot = Act::None;
        if self.ui.page == Page::Settings {
            if tab == 1 && self.theme_rack.is_none() {
                self.theme_rack = Some(window("晾衣架 · 参数预览", WS_EX_NOACTIVATE | WS_EX_TRANSPARENT)?)
            }
            if tab != 1 {
                if let Some(h) = self.theme_rack.take() {
                    unsafe {
                        DestroyWindow(h);
                    }
                }
            }
        }
        self.paint()
    }
    /// 只比较设置的显示值，只持久化名称。取消选择、输入中和单纯浏览不进入最近修改。
    fn track_settings(&mut self) {
        let all = desk::settings_matches("");
        let mut seen = std::collections::HashMap::new();
        for (_, act, name) in all {
            let next = desk::setting_value(&self.s, self.ui.startup, act);
            if next.is_empty() {
                continue;
            }
            if self.ui.setting_baseline.get(name).is_some_and(|s| *s != next) {
                self.s.setting_recent.retain(|item| item != name);
                self.s.setting_recent.insert(0, name.into());
            }
            seen.insert(name, next);
        }
        self.ui.setting_baseline = seen;
        self.s.setting_recent.truncate(12);
    }
    fn reset_setting(&mut self, a: Act) -> io::Result<()> {
        let mut defaults = State::default();
        let tab = self.ui.preferences;
        let reset_all = a == Act::ResetAll;
        let all = a == Act::ResetTab || reset_all;
        let selected = |act| all || a == act;
        let mut any = false;
        for (i, &(_, _, section)) in desk::FLAGS.iter().enumerate() {
            if (!reset_all && section != tab) || !selected(desk::switch_action(i)) || reset_all && i == 15 {
                continue;
            }
            any = true;
            if i == 15 {
                if self.ui.startup {
                    self.ui.startup = startup(Some(false))?;
                }
            } else {
                *self.s.flag(i) = *defaults.flag(i)
            }
        }
        if tab == 1 || reset_all {
            if all {
                self.s.min = defaults.min;
                self.s.max = defaults.max;
            }
            for i in 0..desk::NUMBERS.len() {
                if all || a == Act::Range(i) || a == Act::Number(i) {
                    self.s.set_number(i, defaults.number(i).0);
                    any = true
                }
            }
        }
        if tab == 4 || reset_all {
            if all || a == Act::EnableKeys {
                self.s.shortcuts = true;
                any = true
            }
            for i in 0..SHORTCUTS.len() {
                if selected(Act::Binding(i)) {
                    let value = defaults.hotkey(i);
                    if !all && value.0 != 0 {
                        if let Some(other) = (0..SHORTCUTS.len()).find(|&j| j != i && self.s.hotkey(j) == value) {
                            return Err(io::Error::other(format!(
                                "默认按键已分配给「{}」，请先修改该操作",
                                SHORTCUTS[other].0
                            )));
                        }
                    }
                    if !all && i == 24 && self.s.scenes.iter().any(|scene| scene.trigger_key == value) {
                        return Err(io::Error::other("默认按键已分配给工作场景，请先修改场景快捷键"));
                    }
                    self.s.set_hotkey(i, value);
                    any = true
                }
            }
            if all {
                self.s.reserve_note_key();
            }
        }
        for &(section, act, _, _) in desk::OPTIONS {
            if (!reset_all && section != tab) || !selected(act) {
                continue;
            }
            match act {
                Act::Appearance => {
                    self.s.appearance = defaults.appearance;
                    self.s.glass = false;
                }
                Act::Resources => self.s.idle_secs = defaults.idle_secs,
                Act::Automate => {
                    self.s.silenced.clear();
                    self.s.suspend_rules = false;
                    self.s.corners = [0; 4];
                    self.s.corner_skip.clear();
                    self.s.corner_ms = defaults.corner_ms;
                    self.s.quiet_fullscreen = false;
                    self.ui.quiet = 0;
                    self.quiet_app = null_mut();
                }
                Act::QuickView(1) => self.s.deck_key = (0, 0),
                Act::Language => self.s.language = 0,
                Act::HomeSetup => self.s.home_actions = defaults.home_actions,
                Act::Separator => self.s.merge_separator.clone_from(&defaults.merge_separator),
                Act::IgnoreWords => self.s.ignore_phrases.clear(),
                Act::ClipPause => self.s.clip_pause_until = 0,
                Act::OcrCache => {
                    records::cache_ocr(&self.root, false, &self.ui.recognized)?;
                    self.s.ocr_cache = false;
                }
                Act::Animation => {
                    self.s.reduce_motion = false;
                    self.s.clear_sparks = true;
                    self.s.ambient = defaults.ambient;
                    self.s.motion_speed = 100;
                }
                Act::ShareGuard => {
                    self.s.share_guard = false;
                    self.s.meeting_apps.clear();
                }
                Act::PreviewMode => {
                    self.s.preview_anchor = 0;
                    self.s.preview_files = false;
                }
                Act::Display => {
                    self.s.displays.clear();
                    self.s.preferred_display.clear();
                    self.s.disabled_displays.clear();
                }
                Act::Format => self.s.pick_format = defaults.pick_format,
                Act::DragAction(i) => self.s.drag_actions[i] = defaults.drag_actions[i],
                Act::ShotTime => self.s.shot_seconds = defaults.shot_seconds,
                Act::ShotActions => {
                    self.s.shot_actions = defaults.shot_actions;
                    self.s.suggest_shot = false;
                }
                Act::HoverTime => self.s.hover_delay = defaults.hover_delay,
                Act::HideTime => self.s.hide_delay = defaults.hide_delay,
                Act::Customize => {
                    self.s.toolbar = model::default_toolbar();
                    self.s.toolbar_customized = false;
                }
                Act::Speed => self.s.scroll_speed = defaults.scroll_speed,
                Act::Sensitive => self.s.filter_sensitive = defaults.filter_sensitive,
                Act::Exclude => self.s.clip_exclusions.clear(),
                Act::Retention(images) => self.s.set_retention(images, Retention::default()),
                Act::Backup => self.s.daily_backup = false,
                Act::ToolRecovery => {
                    self.s.tool_recovery = false;
                    self.clear_session()?;
                }
                Act::Trash => {
                    self.s.trash_days = 0;
                    self.purge_bin()?
                }
                Act::Usage => self.s.disk_limit_mb = 0,
                Act::Visual => {
                    self.s.accent = 0;
                    self.s.theme_link = None;
                    self.s.font_scale = 100;
                    self.s.compact_panel = false;
                }
                Act::RackFocus => self.s.rack_focus = false,
                Act::SmartClip => self.s.smart_clip = false,
                Act::Protection => self.s.expire_secret = 0,
                Act::Redact => self.s.redact_rules.clear(),
                _ => continue,
            }
            any = true
        }
        if tab == 2 && all || reset_all {
            self.s.pen_color = defaults.pen_color;
            self.s.badge_size = defaults.badge_size;
            self.s.pen_widths = defaults.pen_widths;
            self.s.text_bold = defaults.text_bold;
            self.s.pen_custom = None;
            self.s.stroke_style = 0;
            self.s.recent_colors.clear();
        }
        if reset_all {
            self.s.local_index = false;
            self.s.suggest_apps = false;
            self.s.recent_apps.clear();
            self.s.index_skip.clear();
            self.s.index_roots.clear();
            self.s.origins.clear();
            self.s.clip_source = false;
            self.s.drop_text = false;
            self.s.drop_bar = true;
            self.s.clip_near = false;
            self.s.clip_horizontal = false;
            for scene in &mut self.s.scenes {
                scene.key_prefix = 0;
                scene.clock_rule = None;
                scene.screen_rule.clear();
            }
            self.s.folded = false;
            self.s.panel_zoom = 0;
            self.s.minimal_rack = false;
            self.s.theme = defaults.theme;
            self.s.schedule = Default::default();
            self.s.kit = Default::default();
            self.s.ambient = defaults.ambient;
            self.s.item_actions.clear();
            self.s.tool_home = 0;
            self.s.follow_seasons = false;
            self.s.line_color = defaults.line_color;
            self.s.line_width = defaults.line_width;
            self.s.line_curve = defaults.line_curve;
            self.s.line_clip = defaults.line_clip;
            self.s.line_braid = defaults.line_braid;
            self.s.focus_until = 0;
            self.s.basket_page = 0;
            self.s.basket_days = 0;
            self.s.basket_view = 1;
            self.s.use_file_date = false;
            self.s.basket_pending = false;
            self.s.basket_filter = 0;
            self.layout(Some([self.area.x, self.area.y]), false);
        }
        if !any {
            return Ok(());
        }
        self.invalidate_undo();
        self.save()?;
        if reset_all || matches!(tab, 0 | 4 | 7 | 8) {
            self.sync()
        }
        self.timer(CHECK_UPDATE, if self.s.update_notice { 120000 } else { 0 });
        self.timer(DAILY, if self.s.daily_backup { 60000 } else { 0 });
        if (reset_all || tab == 2) && selected(Act::Switch(25)) && !self.s.draft_enabled {
            self.clear_draft()?
        }
        if reset_all || tab == 0 || tab == 3 {
            for p in &mut self.pins {
                p.dark = dark_mode(self.s.appearance);
                if self.s.pin_auto_hide {
                    unsafe {
                        SetTimer(p.hwnd, 20, 2500, None);
                    }
                } else {
                    p.idle_tools(false)?
                }
                p.draw(false)?;
            }
        }
        records::log(&self.root, &format!("恢复偏好 分类={tab} 操作={a:?}"));
        self.paint()?;
        self.flash(if self.ui.conflict {
            "部分默认快捷键被占用，请在快捷键页查看"
        } else {
            "已恢复默认"
        });
        Ok(())
    }
    /// 仅显示对当前文件有意义的操作。入口不会以命令行执行选中文件。
    fn explorer_menu(&mut self, path: String) -> io::Result<()> {
        if self.captured
            || self.s.presenting
            || self.recorder.as_ref().is_some_and(record::Panel::active)
            || self.file_job.is_some()
            || self.down.is_some()
            || self.composer.is_some()
        {
            self.flash("请先结束当前操作，再从右键菜单打开");
            return Ok(());
        }
        let exe = std::env::current_exe()?;
        if !startup::explorer(&exe, None)? {
            return Err(io::Error::other("请先在偏好设置中启用资源管理器右键"));
        }
        let meta = files::local_entry(Path::new(&path))?;
        let item = Item::from_file(path.clone());
        let mut choices: Vec<(u32, &str, bool)> =
            vec![(1, "挂到晾衣架", false), (113, "加入文件中转站", false), (6, "复制完整路径", false)];
        if matches!(item, Item::Image(_)) {
            choices.extend([
                (201, "贴到桌面", false),
                (83, "压缩图片…", false),
                (2, "转换格式…", false),
                (3, "识别文字…", false),
            ])
        }
        choices.extend([(109, "压缩打包…", false), (79, "批量重命名…", false)]);
        if meta.is_file() {
            choices.push((128, "局域网发送…", false))
        }
        choices.retain(|(id, _, _)| !self.s.explorer_hide.contains(id));
        let label = Path::new(&path).file_name().unwrap_or_default().to_string_lossy();
        let menu = unsafe { CreatePopupMenu() };
        if menu.is_null() {
            return Err(io::Error::last_os_error());
        }
        unsafe {
            AppendMenuW(menu, MF_DISABLED, 0, wide(&format!("晾衣架   ·   {}", label.replace('&', "&&"))).as_ptr());
        }
        append_commands(menu, &choices);
        match show_menu(self.h, menu) {
            0 => Ok(()),
            1 => self.mount_result(item),
            6 => {
                let ok = copy_text(self.h, &path);
                self.notice_copy(ok, false);
                Ok(())
            }
            id => self.dock_items(id as usize, vec![item]),
        }
    }

    fn explorer_options(&mut self) -> io::Result<()> {
        let exe = std::env::current_exe()?;
        if std::env::args_os().nth(1).is_some_and(|s| s == "--verify")
            || records::portable(&exe, std::env::args_os().any(|a| a == "--portable"))
        {
            return Err(io::Error::other("请在安装版中配置资源管理器菜单"));
        }
        let enabled = startup::explorer(&exe, None)?;
        let mut menu = vec![(500, "显示「晾衣架…」右键菜单", enabled), (0, "", false)];
        for (id, title) in [
            (113, "文件中转"),
            (6, "复制完整路径"),
            (201, "固定贴图"),
            (83, "压缩图片"),
            (2, "转换格式"),
            (3, "识别文字"),
            (109, "压缩打包"),
            (79, "批量重命名"),
            (128, "局域网发送"),
        ] {
            menu.push((id, title, !self.s.explorer_hide.contains(&id)));
        }
        match popup(self.h, &menu) {
            0 => return Ok(()),
            500 => {
                if !enabled && !confirm("在当前 Windows 用户的文件和文件夹右键菜单添加「晾衣架…」？Windows 11 可能需点「显示更多选项」。可随时在此关闭。"){return Ok(())}
                let on = startup::explorer(&exe, Some(!enabled))?;
                records::log(&self.root, &format!("资源管理器菜单 启用={on}"));
                self.flash(if on { "已添加右键菜单" } else { "已移除右键菜单" });
            }
            id => {
                if !self.s.explorer_hide.remove(&id) {
                    self.s.explorer_hide.insert(id);
                }
                self.save()?
            }
        }
        self.paint()
    }
    /// 进程内存包括系统的共享页面。各功能只统计可确定的缓冲区字节，不把估计当成实际进程占用。
    fn resources_menu(&mut self) -> io::Result<()> {
        let items = self.pins.iter().map(|p| p.memory_pixels() * 4).sum::<usize>();
        let panels = self.frame.iter().map(|s| s.pixels().len() * 4).sum::<usize>();
        let tools = self.toolbox.iter().chain(&self.detached).map(|t| t.pixel_bytes()).sum::<usize>();
        let (ram, private) = verify::memory();
        let lines = [
            format!("工作集 {:.1} MiB   ·   私有提交 {:.1} MiB", ram as f32 / 1024., private as f32 / 1024.),
            format!(
                "缩略图 {:.1} MiB   ·   贴图像素 {:.1} MiB",
                self.ui.thumbs as f32 / 1048576.,
                items as f32 / 1048576.
            ),
            format!("面板画布 {:.1} MiB   ·   工具画布 {:.1} MiB", panels as f32 / 1048576., tools as f32 / 1048576.),
        ];
        let menu = unsafe { CreatePopupMenu() };
        if menu.is_null() {
            return Err(io::Error::last_os_error());
        }
        for line in &lines {
            unsafe {
                AppendMenuW(menu, MF_DISABLED, 0, wide(line).as_ptr());
            }
        }
        append_commands(
            menu,
            &[
                (0, "", false),
                (1, "收起后 2 秒释放缩略图", self.s.idle_secs == 2),
                (2, "收起后 10 秒释放缩略图", self.s.idle_secs == 10),
                (3, "收起后 60 秒释放缩略图", self.s.idle_secs == 60),
                (4, "立即释放空闲缓存", false),
                (5, "详细运行诊断…", false),
            ],
        );
        match show_menu(self.h, menu) {
            n @ 1..=3 => {
                self.s.idle_secs = [2, 10, 60][n as usize - 1];
                self.change()?
            }
            4 => {
                self.clear_idle();
                self.flash("空闲缓存已释放，保留编辑和资料");
                self.paint()?
            }
            5 => return self.action(Act::Diagnostics),
            _ => (),
        }
        Ok(())
    }
    fn clear_idle(&mut self) {
        self.ui.clear_thumbs();
        self.ui.image_info.clear();
        self.ui.lane.clear();
        self.app_cache = None;
    }
    /// 诊断只输出固定字段和统计信息，避免导出个人路径、窗口名称和剪贴板内容。
    fn diagnostics(&self) -> String {
        let state = |on| if on { "开启" } else { "关闭" };
        let watch = if !self.s.watch {
            "关闭"
        } else if self.folder_offline || self.folder.is_none() {
            "目录不可用"
        } else if self.s.focused() {
            "专注暂停"
        } else {
            "正常"
        };
        let overlay = self.pins.iter().filter(|p| !p.preview).count();
        let conflicts = self.ui.conflicts.count_ones();
        let (working, private) = verify::memory();
        let (gdi, user) = unsafe {
            (GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS), GetGuiResources(GetCurrentProcess(), GR_USEROBJECTS))
        };
        let mut timing = self.ui.frame_times.iter().copied().collect::<Vec<_>>();
        timing.sort_unstable();
        let speed = if timing.is_empty() {
            "暂无样本".into()
        } else {
            let n = timing.len();
            format!(
                "{n} 帧 · 中位 {:.2} ms · P95 {:.2} ms",
                timing[n / 2] as f32 / 1000.,
                timing[(n - 1) * 95 / 100] as f32 / 1000.
            )
        };
        format!(
            concat!(
                "晾衣架 Rust {} · Windows x64\r\n显示器 {} 个，窗口缩放 {:.0}%\r\n",
                "全局快捷键{}，冲突 {} 项\r\n登录启动{}，截图目录监听{}\r\n",
                "剪贴板图片收集{}，文字收集{}\r\n专注模式{}，每日备份{}，选区恢复{}\r\n",
                "固定贴图 {} 张，缩略图缓存 {:.1} MiB\r\n",
                "工作集 {:.1} MiB，私有提交 {:.1} MiB，GDI {}，USER {}\r\n挂架绘制 {}"
            ),
            env!("CARGO_PKG_VERSION"),
            displays().len(),
            self.dpi * 100.,
            state(self.s.shortcuts),
            conflicts,
            state(self.ui.startup && !self.ui.startup_disabled),
            watch,
            state(self.s.collect_image),
            state(self.s.collect_text),
            state(self.s.focused()),
            state(self.s.daily_backup),
            state(self.s.draft_enabled),
            overlay,
            self.ui.thumbs as f64 / 1048576.,
            working as f32 / 1024.,
            private as f32 / 1024.,
            gdi,
            user,
            speed
        ) + &records::crash_summary(&self.root)
    }
    fn configure_home(&mut self, a: Act) -> io::Result<()> {
        match a {
            Act::HomeSetup => {
                let titles = self.s.home_actions.map(|i| desk::HOME[i].1);
                let options: Vec<_> = titles.iter().enumerate().map(|(i, n)| (i as u32 + 1, *n, false)).collect();
                let slot = popup(self.h, &options);
                if slot == 0 {
                    return Ok(());
                }
                let slot = slot as usize - 1;
                let options: Vec<_> = desk::HOME
                    .iter()
                    .enumerate()
                    .map(|(i, v)| (i as u32 + 1, v.1, i == self.s.home_actions[slot]))
                    .collect();
                let k = popup(self.h, &options);
                if k == 0 {
                    return Ok(());
                }
                let value = k as usize - 1;
                if let Some(prev) = self.s.home_actions.iter().position(|j| *j == value) {
                    self.s.home_actions.swap(prev, slot)
                } else {
                    self.s.home_actions[slot] = value
                }
            }
            Act::Changes => {
                let rows = desk::changed(&self.s, self.ui.startup);
                if rows.is_empty() {
                    self.flash("当前偏好均为默认值");
                    return Ok(());
                }
                let options: Vec<_> =
                    rows.iter().enumerate().map(|(i, (_, name))| (i as u32 + 1, name.as_str(), false)).collect();
                if let Some(i) = popup(self.h, &options).checked_sub(1) {
                    if let Some((tab, act, _)) =
                        desk::settings_matches("").into_iter().find(|v| v.1 == rows[i as usize].0)
                    {
                        self.preference_page(tab)?;
                        self.ui.setting_focus = act;
                        return self.paint();
                    }
                }
                return Ok(());
            }
            Act::RecentActions => {
                let entries: Vec<_> =
                    self.ui.recent_actions.iter().enumerate().map(|(i, &name)| (i as u32 + 1, name, false)).collect();
                if let Some(index) = popup(self.h, &entries).checked_sub(1) {
                    let title = entries[index as usize].1;
                    if let Some(&(a, ..)) = desk::HOME.iter().find(|v| v.1 == title) {
                        return self.action(a);
                    }
                }
                return Ok(());
            }
            Act::Guide => {
                let k = popup(
                    self.h,
                    &[
                        (128, "局域网传输", false),
                        (127, "录屏裁剪", false),
                        (9, "打开绳线设计…", false),
                        (122, "屏幕录制…", false),
                        (120, "截图转表格", false),
                        (121, "截图翻译", false),
                        (119, "工具组合", false),
                        (113, "文件中转站", false),
                        (126, "桌面便签…", false),
                        (0, "", false),
                        (1, "大图预览 · 鼠标悬停试用", self.s.hover),
                        (2, "左右键拖出与取消…", false),
                        (3, "截图通知与时长…", false),
                        (6, "多选与叠放 · 展开挂架", false),
                        (7, "浏览磁盘用量与记录回收站", false),
                        (8, "选择配色、字号与密度", false),
                        (4, "打开工具箱", false),
                        (5, "不再显示本版提示", false),
                    ],
                );
                if k == 0 {
                    return Ok(());
                }
                self.s.guide_version = env!("CARGO_PKG_VERSION").into();
                self.save()?;
                if k == 9 {
                    self.open(Page::Themes)?;
                    return self.action(Act::LineStyle);
                }
                if matches!(k, 113 | 119..=122 | 126..=128) {
                    self.paint()?;
                    return self.direct_tool(k as usize);
                }
                if k == 6 {
                    self.open(Page::Rack)?;
                    self.flash("Ctrl 多选或拖框 · Ctrl+G 叠放");
                    return Ok(());
                }
                if k == 7 {
                    return self.scan_disk(0);
                }
                if k == 8 {
                    self.ui.preferences = 0;
                    self.open(Page::Settings)?;
                    return self.action(Act::Visual);
                }
                if k == 4 {
                    return self.open(Page::Tools);
                }
                if k <= 3 {
                    self.ui.preferences = [0, 1, 9, 2][k as usize];
                    self.open(Page::Settings)?;
                    self.ui.setting_focus = [Act::None, Act::Switch(6), Act::DragAction(1), Act::ShotTime][k as usize];
                }
                return self.paint();
            }
            Act::DismissGuide => self.s.guide_version = env!("CARGO_PKG_VERSION").into(),
            _ => return Ok(()),
        }
        records::log(&self.root, &format!("首页配置 操作={a:?}"));
        self.change()
    }
    /// 新增记录可能恰好超过门槛，保存资料或编辑条件时更新预计数量，普通鼠标移动不用重复扫描。
    fn preview_retention(&mut self, images: bool, rule: Retention) {
        let mut expired = self.s.expired_for(now(), images, Some(rule));
        self.exclude_pins(&mut expired);
        self.ui.retention_edit = Some((images, rule, expired.len()));
    }
    /// 先在面板内试算，再由保存动作提交。保存本身不移除任何记录。
    fn edit_retention(&mut self, action: Act) -> io::Result<()> {
        let (images, mut rule) = if let Act::Retention(images) = action {
            self.stop_hover();
            self.end_search();
            (images, self.s.retention(images))
        } else if let Some((images, rule, _)) = self.ui.retention_edit {
            (images, rule)
        } else {
            return Ok(());
        };
        match action {
            Act::CancelRetention => {
                self.ui.retention_edit = None;
                self.ui.hot = Act::None;
                return self.paint();
            }
            Act::SaveRetention => {
                self.s.set_retention(images, rule);
                self.ui.retention_edit = None;
                self.ui.hot = Act::None;
                self.save()?;
                self.timer(
                    CLEAN,
                    if self.s.retention(true).days == 0 && self.s.retention(false).days == 0 && self.s.trash_days == 0 {
                        0
                    } else {
                        60000
                    },
                );
                records::log(
                    &self.root,
                    &format!("保留规则已保存 图片={images} 天数={} 门槛={}", rule.days, rule.threshold),
                );
                self.flash("保留规则已保存");
                return self.paint();
            }
            Act::KeepDays(days) => {
                rule.days = if days == u32::MAX {
                    let title = if lang::english() { "Days to keep" } else { "保留天数" };
                    let Some(n) = ask_number(title, rule.days.max(1) as i32, 1, Retention::MAX_DAYS as i32) else {
                        return Ok(());
                    };
                    n as u32
                } else {
                    days
                };
                if rule.days == 0 {
                    rule.threshold = 0;
                }
            }
            Act::KeepCount(n) if rule.days > 0 => {
                rule.threshold = if n == usize::MAX {
                    let title =
                        if lang::english() { "Only above this count" } else { "总数超过多少时才清理" };
                    let Some(v) = ask_number(title, rule.threshold.max(1) as i32, 1, Retention::MAX_COUNT as i32)
                    else {
                        return Ok(());
                    };
                    v as usize
                } else {
                    n
                };
            }
            Act::Retention(_) => {}
            _ => return Ok(()),
        }
        self.preview_retention(images, rule);
        self.paint()
    }
    /// 试搭只改内存中的预览，导入数据使用相同的确认流程。退出或切页都不写盘。
    fn open_studio(&mut self, mut pack: model::ThemePack) -> io::Result<()> {
        pack.check()?;
        if !pack.kit.png.is_empty() && self.ui.studio.as_ref().is_none_or(|old| old.kit.png != pack.kit.png) {
            let img = desk::theme_picture(&pack.kit.png)?;
            pack.kit.png = tools::convert::encode_bytes(&img.png()?)?;
            pack.check()?;
        }
        self.ui.studio = Some(pack);
        self.ui.hot = Act::None;
        self.ui.reset_sprites();
        self.paint()
    }

    /// 可以复用任一内置主题的配件，无需单独下载图集。取消选择不改变当前方案。
    fn pick_theme(&self, start: usize) -> io::Result<Option<usize>> {
        let root = unsafe { CreatePopupMenu() };
        if root.is_null() {
            return Err(io::Error::last_os_error());
        }
        for &(title, all) in desk::SERIES {
            let opts = all
                .iter()
                .filter(|&&id| id >= start)
                .map(|&id| (id as u32 + 1, MATERIALS[id].name, id == self.s.theme))
                .collect::<Vec<_>>();
            if !opts.is_empty() {
                append_group(root, title, &opts)?;
            }
        }
        Ok(show_menu(self.h, root).checked_sub(1).map(|i| i as usize))
    }
    fn studio_action(&mut self, n: usize) -> io::Result<()> {
        let Some(mut p) = self.ui.studio.clone() else { return Ok(()) };
        let kit = &mut p.kit;
        match n {
            0 => {
                self.ui.studio = None;
                self.ui.reset_sprites();
                return self.paint();
            }
            1 => {
                if let Some(id) = self.pick_theme(0)? {
                    p.theme = id;
                    p.name = MATERIALS[id].name.into()
                }
            }
            2 => {
                match popup(
                    self.h,
                    &[
                        (1, "配套挂饰", kit.charm.is_none() && kit.png.is_empty()),
                        (2, "从主题中选…", kit.charm.is_some()),
                        (3, "本地静态 PNG…", !kit.png.is_empty()),
                    ],
                ) {
                    1 => {
                        kit.charm = None;
                        kit.png.clear()
                    }
                    2 => {
                        if let Some(i) = self.pick_theme(model::SPRING + 1)? {
                            kit.charm = Some(i);
                            kit.png.clear()
                        }
                    }
                    3 => {
                        let Some(path) = choose(false, "png") else { return Ok(()) };
                        let path = Path::new(&path);
                        if files::local_entry(path)?.len() > 4_000_000 {
                            return Err(io::Error::other("请选择 4 MB 以内的 PNG"));
                        }
                        let image = desk::read_charm_png(&fs::read(path)?)?;
                        kit.png = tools::convert::encode_bytes(&image.png()?)?;
                        kit.charm = None;
                    }
                    _ => return Ok(()),
                }
            }
            3 | 6 => {
                let field = if n == 3 { &mut kit.peg } else { &mut kit.tools };
                match popup(self.h, &[(1, "跟随材质", field.is_none()), (2, "从主题中选…", field.is_some())])
                {
                    1 => *field = None,
                    2 => {
                        if let Some(id) = self.pick_theme(0)? {
                            *field = Some(id)
                        }
                    }
                    _ => return Ok(()),
                }
            }
            4 | 5 => {
                let field = if n == 4 { &mut kit.basket } else { &mut kit.envelope };
                let opts = ["跟随材质", "原色", "亚麻", "青瓷", "彩色", "石墨"]
                    .into_iter()
                    .enumerate()
                    .map(|(i, t)| (i as u32 + 1, t, i.checked_sub(1) == *field))
                    .collect::<Vec<_>>();
                let id = popup(self.h, &opts);
                if id != 0 {
                    *field = (id as usize).checked_sub(2);
                }
            }
            7 => {
                let opts = ["跟随材质", "简洁", "星点", "细格", "叶影"]
                    .into_iter()
                    .enumerate()
                    .map(|(i, n)| (i as u32 + 1, n, kit.pattern == i))
                    .collect::<Vec<_>>();
                if let Some(i) = popup(self.h, &opts).checked_sub(1) {
                    kit.pattern = i as usize
                }
            }
            8 => {
                let opts = desk::ACCENTS
                    .iter()
                    .enumerate()
                    .map(|(i, (n, color))| (i as u32 + 2, *n, *color == p.ink && p.ink != 0))
                    .collect::<Vec<_>>();
                let mut list = vec![(1, "跟随材质", p.ink == 0)];
                list.extend(opts);
                match popup(self.h, &list) {
                    1 => p.ink = 0,
                    2 => p.ink = 0x1764af,
                    id if id > 2 => p.ink = desk::ACCENTS[id as usize - 2].1,
                    _ => return Ok(()),
                }
            }
            9 | 10 => {
                let (field, title, min) = if n == 9 {
                    (&mut kit.size, "挂饰大小 %", 60)
                } else {
                    (&mut kit.density, "挂饰密度 %", 40)
                };
                if let Some(v) = ask_number(title, *field, min, 150) {
                    *field = v;
                }
            }
            11 => {
                p.kit = Default::default();
                p.ink = 0;
            }
            12 => {
                if !p.kit.png.is_empty() && !confirm("导出的主题包会包含当前自选图片，确认你有权分享这张图片并继续？")
                {
                    return Ok(());
                }
                let Some(path) = choose(true, "racktheme") else { return Ok(()) };
                let path = Path::new(&path);
                if !path.extension().is_some_and(|v| v.eq_ignore_ascii_case("racktheme"))
                    || path.starts_with(&self.root)
                {
                    return Err(io::Error::other("请选择资料目录外的 .racktheme 文件"));
                }
                tools::save_bytes(path, &serde_json::to_vec_pretty(&p)?)?;
                records::log(&self.root, "导出静态主题包");
                self.flash("主题包已导出");
                return Ok(());
            }
            13 => {
                self.s.apply_pack(p)?;
                self.ui.studio = None;
                self.ui.hot = Act::None;
                self.s.minimal_rack = false;
                self.ui.reset_sprites();
                self.invalidate_undo();
                self.change()?;
                records::log(&self.root, &format!("应用主题组合 编号={}", self.s.theme));
                return Ok(());
            }
            14 => {
                let Some(path) = choose(false, "racktheme") else { return Ok(()) };
                let path = Path::new(&path);
                if !files::local_entry(path)?.is_file() || fs::metadata(path)?.len() > 360_000 {
                    return Err(io::Error::other("主题包过大或不可读"));
                }
                p = serde_json::from_slice(&fs::read(path)?)
                    .map_err(|_| io::Error::other("主题包不是支持的静态格式"))?;
                records::log(&self.root, "读取静态主题包，等待预览确认");
            }
            _ => return Ok(()),
        }
        self.open_studio(p)
    }

    fn theme_options(&mut self, id: usize) -> io::Result<()> {
        let star = self.s.star_themes.contains(&id);
        let schedule = &self.s.schedule;
        let op = popup(
            self.h,
            &[
                (1, "放大预览和自由搭配…", false),
                (2, if star { "取消收藏" } else { "收藏这款主题" }, star),
                (3, "我的收藏…", false),
                (4, "最近使用…", false),
                (0, "", false),
                (5, "每天换一款", schedule.mode == 1),
                (6, "每天从收藏中换一款", schedule.mode == 2),
                (7, "白天与夜晚…", schedule.mode == 3),
                (8, "节日自动换装", schedule.holiday),
                (9, "固定当前主题", schedule.mode == 0 && !schedule.holiday && !self.s.follow_seasons),
                (0, "", false),
                (10, "导入主题包…", false),
                (11, "导出当前主题…", false),
            ],
        );
        match op {
            1 | 10 | 11 => {
                let mut pack = self.s.pack();
                if id != self.s.theme {
                    pack.kit = Default::default();
                }
                pack.theme = id;
                pack.name = MATERIALS[id].name.into();
                self.open_studio(pack)?;
                return if op == 10 {
                    self.studio_action(14)
                } else if op == 11 {
                    self.studio_action(12)
                } else {
                    Ok(())
                };
            }
            2 => {
                self.s.star_themes.retain(|&t| t != id);
                if !star {
                    self.s.star_themes.insert(0, id);
                }
            }
            3 | 4 => {
                let ids = if op == 3 { &self.s.star_themes } else { &self.s.recent_themes };
                if ids.is_empty() {
                    self.flash("右键主题可收藏，应用后也会保留最近使用");
                    return Ok(());
                }
                let list =
                    ids.iter().map(|&n| (n as u32 + 1, MATERIALS[n].name, n == self.s.theme)).collect::<Vec<_>>();
                if let Some(n) = popup(self.h, &list).checked_sub(1) {
                    return self.action(Act::Theme(n as usize));
                }
                return Ok(());
            }
            5..=7 => {
                if op == 6 && self.s.star_themes.is_empty() {
                    self.flash("请先收藏喜欢的主题");
                    return Ok(());
                }
                if op == 7 {
                    self.flash("先选择白天 7:00 至 19:00 的主题");
                    let Some(day) = self.pick_theme(0)? else { return Ok(()) };
                    self.flash("再选择夜晚的主题");
                    let Some(night) = self.pick_theme(0)? else { return Ok(()) };
                    self.s.schedule.day = day;
                    self.s.schedule.night = night;
                }
                self.s.follow_seasons = false;
                self.s.schedule.base = self.s.theme;
                self.s.schedule.mode = op as usize - 4;
            }
            8 => {
                if !self.s.schedule.holiday {
                    self.s.schedule.base = self.s.theme;
                } else if self.s.schedule.mode == 0 && !self.s.follow_seasons {
                    self.s.theme = self.s.schedule.base;
                }
                self.s.schedule.holiday = !self.s.schedule.holiday;
            }
            9 => self.s.choose_theme(id),
            _ => return Ok(()),
        }
        self.s.refresh_theme(now());
        self.ui.hot = Act::None;
        records::log(&self.root, &format!("管理主题 操作={op} 收藏数={}", self.s.star_themes.len()));
        self.change()
    }

    fn action(&mut self, a: Act) -> io::Result<()> {
        let p = self.ui.page;
        if self.s.presenting && !matches!(a, Act::Presentation | Act::Quit) {
            return Ok(());
        }
        if let Act::Tour(n) = a {
            if p == Page::Home && n < 4 {
                self.ui.tour = Some(n);
                self.ui.hot = Act::None;
                return self.paint();
            }
            return Ok(());
        }
        if self.ui.tour.take().is_some() {
            self.ui.hot = Act::None;
            if a == Act::None || matches!(a, Act::Utility(_)) {
                return self.paint();
            }
            if a != Act::DismissGuide {
                self.s.guide_version = env!("CARGO_PKG_VERSION").into();
                self.save()?;
                self.paint()?;
            }
        }
        if a == Act::CancelFiles {
            if let Some(job) = &self.file_job {
                job.stop();
                self.flash("正在停止，已生成的副本会保留")
            }
            return Ok(());
        }
        if self.ui.file_progress.is_some() && !matches!(a, Act::Close | Act::Go(_) | Act::Quit | Act::None) {
            return Ok(());
        }
        if self.ui.comparison.is_some()
            && !matches!(a, Act::Close | Act::Go(_) | Act::Quit | Act::Compare(_) | Act::Sidebar)
        {
            return Ok(());
        }
        if self.pin_batch.is_some() && !matches!(a, Act::Close | Act::Go(_) | Act::Quit | Act::None) {
            return Ok(());
        }
        if self.recycling.is_some()
            && (matches!(a, Act::Migrate | Act::Import | Act::Delete | Act::Forget | Act::Undo | Act::Redo)
                || p == Page::Images && !matches!(a, Act::Close | Act::Go(_) | Act::Quit | Act::Scene(_) | Act::None))
        {
            return Ok(());
        }
        if p == Page::Editor {
            return self.edit_action(a);
        }
        if p == Page::Long {
            return self.scroll_action(a);
        }
        if a == Act::Visual {
            self.end_search();
            self.ui.visual_edit = Some((self.s.accent, self.s.font_scale, self.s.compact_panel, self.s.linked()));
            return self.paint();
        }
        if let (Act::VisualChoice(n), Some((color, font, compact, linked))) = (a, &mut self.ui.visual_edit) {
            match n {
                0..=5 => {
                    *color = desk::ACCENTS[n].1;
                    *linked = false;
                }
                6 => *linked = !*linked,
                10..=14 => *font = desk::FONT_SCALES[n - 10],
                20 | 21 => *compact = n == 21,
                30 => self.ui.visual_edit = Some((0, 100, false, true)),
                31 => self.ui.visual_edit = None,
                32 => {
                    (self.s.accent, self.s.font_scale, self.s.compact_panel) = (*color, *font, *compact);
                    self.s.theme_link = Some(*linked);
                    self.ui.visual_edit = None;
                    records::log(
                        &self.root,
                        &format!(
                            "应用界面外观 字号={} 紧凑={} 联动={}",
                            self.s.font_scale,
                            self.s.compact_panel,
                            self.s.linked()
                        ),
                    );
                    return self.change();
                }
                _ => (),
            }
            return self.paint();
        }
        if (self.ui.retention_edit.is_some() && !matches!(a, Act::Quit | Act::Presentation | Act::Go(_)))
            || matches!(a, Act::Retention(_))
        {
            return self.edit_retention(a);
        }
        if matches!(a, Act::Add | Act::Link | Act::Theme(_) | Act::Switch(_) | Act::Number(_) | Act::Key | Act::Focus) {
            self.invalidate_undo()
        }
        if !self.s.focused() {
            if let Some((_, label, ..)) = desk::HOME.iter().find(|v| v.0 == a) {
                self.ui.recent_actions.retain(|v| v != label);
                self.ui.recent_actions.push_front(label);
                self.ui.recent_actions.truncate(5);
            }
        }
        match a {
            a @ (Act::HomeSetup | Act::RecentActions | Act::DismissGuide | Act::Guide | Act::Changes) => {
                return self.configure_home(a)
            }
            Act::Go(to) => return self.open(to),
            Act::RepairLinks => return self.repair_links(),
            Act::Portable => return self.portable(),
            Act::OcrCache => {
                let enable = !self.s.ocr_cache;
                if enable&&!confirm("保存本机图片识别索引？它含图片路径及识别文字，关闭时会清除索引文件。只在手动识别已有图片时记录。"){return Ok(())}
                records::cache_ocr(&self.root, enable, &self.ui.recognized)?;
                self.s.ocr_cache = enable;
                self.change()?;
                records::log(&self.root, &format!("本机文字索引 开启={enable}"));
            }
            Act::Language => {
                let k = popup(self.h, &[(1, "简体中文", self.s.language == 0), (2, "English", self.s.language == 1)]);
                if k != 0 {
                    self.s.language = k as usize - 1;
                    self.change()?
                }
            }
            Act::Utility(i) => return self.utility(i),
            Act::ImageTools => return self.image_tools(),
            Act::ShareGuard => return self.share_settings(),
            Act::Presentation => return self.present_mode(),
            Act::ClipPause | Act::Separator | Act::IgnoreWords | Act::Template => return self.clip_settings(a),
            Act::Compare(k) => return self.compare_action(k),
            Act::Sidebar => {
                self.s.folded = !self.s.folded;
                self.ui.hot = Act::None;
                records::save(&self.root, &self.s)?;
                self.layout(Some([self.area.x, self.area.y]), false);
                records::log(&self.root, &format!("导航栏折叠={}", self.s.folded));
                self.paint()?
            }
            Act::Close => self.close(),
            Act::Quit if self.recorder.as_ref().is_some_and(record::Panel::has_work) => {
                self.flash("请先结束录制或裁剪")
            }
            Act::Quit => {
                if self.unsaved_notes() && !confirm("还有未保存的随手记。放弃全部草稿并退出吗？") {
                    return Ok(());
                }
                let writing = self.file_job.is_some()
                    || self.toolbox.iter().chain(self.detached.iter()).any(tools::Toolbox::writing_files);
                if !writing || confirm("局域网连接或文件写入尚未结束。停止任务并退出晾衣架吗？已生成的文件会保留。")
                {
                    unsafe { PostQuitMessage(0) }
                }
            }
            Act::File | Act::Folder => {
                let file = if a == Act::File { choose(false, "") } else { directory() };
                if let Some(path) = file {
                    return self.add_paths(vec![path], self.ui.target, usize::MAX);
                }
            }
            Act::SceneMenu(i) => return self.right(Act::Scene(i)),
            Act::Add => {
                let n = self.s.rack().rods.len();
                if n < MAX_ROPES {
                    self.s.rack_mut().rods.push(Rod {
                        marker: None,
                        rule: String::new(),
                        name: format!("挂杆 {}", n + 1),
                        items: vec![],
                        pull_locked: false,
                        collapsed: false,
                    });
                    self.ui.row = n;
                    self.save()?;
                    self.open(Page::Rack)?;
                }
            }
            Act::RackPick(9) if p == Page::Rack => {
                self.ui.stay_open = !self.ui.stay_open;
                self.away = None;
                self.stop_hover();
                records::log(&self.root, &format!("临时固定挂架 固定={}", self.ui.stay_open));
                return self.paint();
            }
            Act::RackPick(op) => return self.rack_action(op),
            Act::Row(i) => {
                if self.s.rack().rods[i].collapsed {
                    self.s.rack_mut().rods[i].collapsed = false;
                    self.save()?;
                }
                self.ui.offset = self.ui.offsets.get(&(self.s.rack().id, i)).copied().unwrap_or(0);
                self.ui.row = i;
                self.ui.target = i;
                self.ui.hovered = None;
                self.paint()?
            }
            Act::NotePreview(i) => {
                if let Some(item @ Item::Note(_)) = self.ui.list.get(i) {
                    let value = item.name(&self.s).to_owned();
                    return self.preview_note(value);
                }
            }
            Act::EditNote(i) => {
                if let Some(it @ Item::Note(_)) = self.ui.list.get(i).cloned() {
                    self.ui.focus = i;
                    self.paint()?;
                    self.edit_note(&it)?
                }
            }
            Act::Sensitive => {
                self.s.filter_sensitive = !self.s.filter_sensitive;
                self.invalidate_undo();
                self.change()?;
            }
            Act::QuickText => self.quick_text(false)?,
            Act::Plain => self.paste_plain(false)?,
            Act::Sequence => self.next_text(false)?,
            Act::ToolRecovery => {
                if !self.s.tool_recovery && !confirm("开启工具工作恢复？关闭主工具箱时保存文字输入到本机，可能包含私人内容。文件和剪贴板工具不会保存。"){return Ok(())}
                self.s.tool_recovery = !self.s.tool_recovery;
                if !self.s.tool_recovery {
                    self.clear_session()?;
                }
                records::log(&self.root, &format!("工具工作恢复 启用={}", self.s.tool_recovery));
                return self.change();
            }
            Act::RackFocus => {
                self.s.rack_focus = !self.s.rack_focus;
                return self.change();
            }
            Act::Launcher => return self.launcher(),
            Act::Launch(i) => return self.launch_entry(i),
            Act::QuickView(i) => return self.quick_view(i),
            Act::Automate => return self.automate(),
            Act::Workspace(op) => return self.workspace_menu(self.s.scene, op),
            Act::Explorer => return self.explorer_options(),
            Act::Resources => return self.resources_menu(),
            Act::Lane(i) => return self.lane_action(i, false),
            Act::LaneStep(d) => {
                self.ui.lane_offset =
                    self.ui.lane_offset.saturating_add_signed(d as isize).min(self.ui.lane.len().saturating_sub(1));
                return self.paint();
            }
            Act::DeckKey(k) => return self.use_binding(k),
            Act::QuickFilter(i) => return self.quick_filter(i),
            Act::DropTool(i) if tools::DOCK_TOOLS.contains(&i) => return self.direct_tool(i),
            Act::Minimize => unsafe {
                ShowWindow(self.h, SW_MINIMIZE);
            },
            Act::SendTool => {
                let selected = self
                    .ui
                    .list
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| self.ui.selected.contains(i))
                    .map(|(_, it)| it.clone())
                    .collect();
                return self.send_items(selected);
            }
            Act::Find => return self.open_quick(None),
            Act::Categories => {
                let mut groups: Vec<_> =
                    self.s.texts.iter().map(|n| n.category.as_str()).filter(|v| !v.is_empty()).collect();
                groups.sort_unstable();
                groups.dedup();
                let mut options = vec![(1, "全部分类", self.ui.category.is_empty())];
                options
                    .extend(groups.iter().enumerate().map(|(i, &name)| (i as u32 + 2, name, name == self.ui.category)));
                let n = content_menu(self.h, &options);
                if n != 0 {
                    self.ui.category =
                        groups.get(n.saturating_sub(2) as usize).filter(|_| n != 1).copied().unwrap_or("").into();
                    self.ui.index = 0;
                    self.ui.row_offset = 0;
                    self.ui.list.clear();
                    self.ui.refresh(&self.s);
                    self.paint()?;
                }
            }
            Act::ClipboardText => {
                if let Some(Clip::Text(text)) = read_clip(false, false, true) {
                    self.edit_text(None, text)?
                } else {
                    self.flash("当前剪贴板没有可编辑的文字")
                }
            }
            Act::Note => {
                let row = match p {
                    Page::Rack => self.ui.row,
                    Page::Texts => self.ui.target,
                    _ => self.s.rack().default,
                };
                return self.quick_note(None, row);
            }
            Act::Link => {
                let row = self.ui.target;
                if self.s.rack().rods[row].items.len() >= CAPACITY {
                    self.flash("目标杆已满");
                    return Ok(());
                }
                if let Some(v) = input("挂载网址", "", false) {
                    if model::web(v.trim()) {
                        let item = Item::Link(v.trim().into());
                        self.s.mounted_at.entry(item.path().into()).or_insert_with(now);
                        self.s.rack_mut().place(item, row, usize::MAX);
                        self.ui.row = row;
                        self.save()?;
                        self.open(Page::Rack)?
                    } else {
                        self.flash("请输入有效的文字或网址")
                    }
                }
            }
            Act::LineStyle => {
                self.ui.line_edit = Some(desk::LineEdit::from_state(&self.s));
                self.ui.hot = Act::None;
                return self.paint();
            }
            Act::LineChoice(n) => {
                let Some(trial) = self.ui.line_edit.as_mut() else { return Ok(()) };
                match n {
                    0..=7 => trial.color = desk::LINE_COLORS[n],
                    8 => {
                        let Some(v) =
                            input("自定义颜色 · #RRGGBB 或 rgb(…)", &format!("#{:06X}", trial.color & 0xffffff), false)
                        else {
                            return self.paint();
                        };
                        trial.color =
                            0xff000000 | desk::color_value(&v).ok_or_else(|| io::Error::other("请输入有效色值"))?;
                    }
                    10..=14 => trial.width = desk::LINE_WIDTHS[n - 10],
                    20..=24 => trial.curve = desk::LINE_CURVES[n - 20],
                    15 | 25 => {
                        let (label, field, range) = if n == 15 {
                            ("线径 · 2 到 16", &mut trial.width, 2..=16)
                        } else {
                            ("弧度 · -45 到 65，负数向上拱", &mut trial.curve, -45..=65)
                        };
                        let Some(v) = input(label, &field.to_string(), false) else { return self.paint() };
                        *field = v
                            .trim()
                            .parse()
                            .ok()
                            .filter(|v| range.contains(v))
                            .ok_or_else(|| io::Error::other("请输入提示范围内的整数"))?;
                    }
                    30..=33 => trial.clip = n - 30,
                    40 | 41 => trial.braid = n == 40,
                    50 => *trial = desk::LineEdit::from_state(&State::default()),
                    51 => self.ui.line_edit = None,
                    52 => {
                        self.s.line_color = trial.color;
                        self.s.line_width = trial.width;
                        self.s.line_curve = trial.curve;
                        self.s.line_clip = trial.clip;
                        self.s.line_braid = trial.braid;
                        self.s.minimal_rack = false;
                        self.ui.line_edit = None;
                        self.ui.hot = Act::None;
                        self.ui.reset_sprites();
                        return self.action(Act::Theme(11));
                    }
                    _ => (),
                }
                return self.paint();
            }
            Act::ThemeOptions => return self.theme_options(self.s.theme),
            Act::Studio(15) => return self.open_studio(self.s.pack()),
            Act::Studio(n) => return self.studio_action(n),
            Act::Animation => {
                let speed = format!("动画速度    {}%…", self.s.motion_speed);
                match popup(
                    self.h,
                    &[
                        (1, "减少动态效果", self.s.reduce_motion),
                        (2, "清空时散开特效", self.s.clear_sparks),
                        (3, &speed, false),
                        (0, "", false),
                        (4, "环境动效 · 关闭", self.s.ambient == 0),
                        (5, "环境动效 · 轻微", self.s.ambient == 1),
                        (6, "环境动效 · 丰富", self.s.ambient == 2),
                    ],
                ) {
                    1 => self.s.reduce_motion = !self.s.reduce_motion,
                    2 => self.s.clear_sparks = !self.s.clear_sparks,
                    n @ 4..=6 => self.s.ambient = n as u8 - 4,
                    3 => {
                        let Some(v) = input("动画速度 · 50 至 200%", &self.s.motion_speed.to_string(), false)
                        else {
                            return Ok(());
                        };
                        self.s.motion_speed = v
                            .trim()
                            .trim_end_matches('%')
                            .parse::<i32>()
                            .ok()
                            .filter(|n| (50..=200).contains(n))
                            .ok_or_else(|| io::Error::other("请输入 50 至 200 的整数"))?
                    }
                    _ => return Ok(()),
                }
                records::log(
                    &self.root,
                    &format!(
                        "动效 减少={} 散开={} 速度={}",
                        self.s.reduce_motion, self.s.clear_sparks, self.s.motion_speed
                    ),
                );
                self.change()?
            }
            Act::ThemeLink if p == Page::Themes => {
                self.s.theme_link = Some(!self.s.linked());
                records::log(&self.root, &format!("挂架与设置联动={}", self.s.linked()));
                self.change()?
            }
            Act::FollowSeasons if p == Page::Themes => {
                self.s.schedule = Default::default();
                self.s.follow_seasons = !self.s.follow_seasons;
                self.s.refresh_season(local_time(now()).wMonth);
                self.ui.hot = Act::None;
                self.change()?;
                records::log(
                    &self.root,
                    &format!("跟随四季={} 主题={}", self.s.follow_seasons, MATERIALS[self.s.theme].key),
                );
            }
            Act::CurrentTheme if p == Page::Themes => {
                let (group, page) = desk::theme_location(self.s.theme);
                return self.action(Act::Series(group, page));
            }
            Act::Series(group, page) if p == Page::Themes && group <= desk::ALL_SERIES => {
                self.ui.series = group;
                self.ui.index = if group == desk::SOLAR_TERMS { page.min(1) } else { 0 };
                self.ui.hot = Act::None;
                self.paint()?
            }
            Act::Theme(i) if i < MATERIALS.len() => {
                records::log(
                    &self.root,
                    &format!("切换挂架材质 {} → {}", MATERIALS[self.s.theme].key, MATERIALS[i].key),
                );
                self.s.choose_theme(i);
                self.s.kit = Default::default();
                self.ui.hot = Act::None;
                self.change()?
            }
            Act::AddScene => {
                if self.s.scenes.len() < 8 {
                    if let Some(n) = input("新建工作场景", "新场景", false).filter(|s| !s.trim().is_empty()) {
                        let mut scene = Scene::new(n);
                        while self.s.scenes.iter().any(|s| s.id == scene.id) {
                            scene.id += 1
                        }
                        self.s.scenes.push(scene);
                        self.action(Act::Scene(self.s.scenes.len() - 1))?;
                        records::log(&self.root, &format!("新建工作场景 数量={}", self.s.scenes.len()));
                    }
                } else {
                    self.flash("最多可以创建八个场景")
                }
            }
            Act::Scene(i) => return self.select_scene(i, true),
            Act::RecoverDraft => self.recover_draft()?,
            Act::Root => {
                shell(&self.root.to_string_lossy(), None);
            }
            Act::Backup => {
                let enable = !self.s.daily_backup;
                if enable
                    && !confirm(
                        "开启本机每日备份？保留最近 7 份配置和文字记录，含剪贴板历史及图片路径，不复制图片原件。",
                    )
                {
                    return Ok(());
                }
                self.s.daily_backup = enable;
                self.invalidate_undo();
                self.change()?;
                self.timer(DAILY, if enable { 60000 } else { 0 });
                records::log(&self.root, &format!("每日备份 启用={enable}"));
                if enable {
                    records::daily(&self.root, &date(now()))?;
                }
            }
            Act::Activity(n) => {
                if !self.s.focused() {
                    return self.activity_action(n);
                }
                self.flash("专注期间已隐藏历史");
            }
            Act::RestoreRecords if self.s.focused() => {
                self.flash("专注期间已隐藏历史");
                return Ok(());
            }
            Act::RestoreRecords => {
                let mut files = records::snapshots(&self.root)?;
                if let Ok(prev) = records::legacy_file(&self.root, "state.backup") {
                    files.insert(0, prev)
                }
                let labels: Vec<_> = files
                    .iter()
                    .map(|p| {
                        if p.ends_with("state.backup") {
                            "最近一次保存前".to_string()
                        } else {
                            p.file_stem().unwrap_or_default().to_string_lossy().replace("daily-", "每日备份  ")
                        }
                    })
                    .collect();
                let mut options: Vec<_> =
                    labels.iter().enumerate().map(|(i, l)| (i as u32 + 1, l.as_str(), false)).collect();
                for (i, state) in self.undo.iter().rev().enumerate() {
                    if state.images.len() > self.s.images.len() || state.texts.len() > self.s.texts.len() {
                        options.insert(0, (110 + i as u32, "最近移除 · 本次会话", false));
                        break;
                    }
                }
                options.push((96, "从备份 JSON 选择记录…", false));
                options.push((97, "操作历史…", false));
                options.push((98, "打开 Windows 回收站", false));
                let pick = popup(self.h, &options);
                if pick == 98 {
                    shell("shell:RecycleBinFolder", None);
                    return Ok(());
                }
                if pick == 97 {
                    self.ui.preferences = 5;
                    return self.activity_action(0);
                }
                let mut old = if pick == 96 {
                    let Some(path) = choose(false, "json") else { return Ok(()) };
                    State::read(Path::new(&path), true)?
                } else if pick >= 110 {
                    let Some(old) = self.undo.iter().rev().nth((pick - 110) as usize) else { return Ok(()) };
                    old.clone()
                } else {
                    let Some(path) = pick.checked_sub(1).and_then(|n| files.get(n as usize)) else { return Ok(()) };
                    State::read(path, false)?
                };
                let kind = popup(
                    self.h,
                    &[
                        (4, "预览并选择缺失项…", false),
                        (1, "补回全部缺失记录", false),
                        (2, "仅补回图片记录", false),
                        (3, "仅补回文字记录", false),
                    ],
                );
                match kind {
                    1 => {}
                    2 => old.texts.clear(),
                    3 => old.images.clear(),
                    4 => {
                        if !self.select_restore(&mut old) {
                            return Ok(());
                        }
                    }
                    _ => return Ok(()),
                }
                let mut next = self.s.clone();
                let (notes, images, lost) = records::restore_records(&mut next, old);
                if notes + images == 0 {
                    self.flash(&format!("无可补回的记录，缺失原图 {lost} 张"));
                    return Ok(());
                }
                if confirm(&format!(
                    "补回 {notes} 条文字、{images} 张图片记录？跳过 {lost} 张缺失原图。保留当前配置、挂架与已有编辑。"
                )) {
                    let previous = std::mem::replace(&mut self.s, next);
                    self.remember(previous);
                    self.change()?;
                    records::log(&self.root, &format!("合并恢复 文字={notes} 图片={images} 缺失={lost}"));
                    self.flash("记录已恢复")
                }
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
            Act::Migrate => {
                let base = std::env::var_os("LOCALAPPDATA")
                    .map(PathBuf::from)
                    .ok_or_else(|| io::Error::other("找不到本机应用数据目录"))?;
                let mut source = base.join("ClothesRack/data");
                if !source.join("state.json").is_file() {
                    source = base.join("PicRope/data")
                }
                if !source.join("state.json").is_file() {
                    let Some(path) = directory() else { return Ok(()) };
                    source = PathBuf::from(path)
                }
                let path = records::legacy_file(&source, "state.json")?;
                let old = State::read(&path, true)?;
                if old.scenes.iter().any(|s| s.legacy_id.is_none()) {
                    return Err(io::Error::other("请选择包含 1.x 工作场景的资料目录"));
                }
                let message = format!(
                    concat!(
                        "合并 {} 个旧场景、{} 张图片、{} 条文字和对应贴图组？\n\n来源  {}\n\n",
                        "会先备份当前配置，复制旧版管理的图片，外部文件只保留原路径。旧版资料保持不变。"
                    ),
                    old.scenes.len(),
                    old.images.len(),
                    old.texts.len(),
                    source.display()
                );
                if confirm(&message) {
                    self.migrate(&source, old)?;
                    self.sync();
                    self.open(Page::Scenes)?;
                    self.flash("旧版资料已迁移，原目录保持不变");
                }
            }
            Act::Import => {
                if let Some(path) = choose(false, "json") {
                    let mut next = State::read(Path::new(&path), true)?;
                    if confirm(&format!(
                        "备份中有 {} 个场景、{} 张图片和 {} 条文字。替换 Rust 版当前配置和记录？原文件不会被删除。",
                        next.scenes.len(),
                        next.images.len(),
                        next.texts.len()
                    )) {
                        if self.pins.iter().any(|p| !p.preview) {
                            self.flash("请先保存并关闭独立贴图，再导入备份");
                            return Ok(());
                        }
                        self.invalidate_undo();
                        next.keep_local(&self.s);
                        self.paste_queue.clear();
                        self.paste_version = self.paste_version.wrapping_add(1);
                        self.s = next;
                        self.note_due =
                            self.s.annotations.values().map(|a| a.alarm).filter(|v| *v > 0).min().unwrap_or_default();
                        self.ocr_reader = None;
                        self.ui.recognized.clear();
                        records::cache_ocr(&self.root, false, &self.ui.recognized)?;
                        self.ui.image_info.clear();
                        self.ui.offsets.clear();
                        self.discard_scan = true;
                        self.watch = Default::default();
                        self.group = self.s.rack().active_group.unwrap_or_default();
                        self.last_pin.clear();
                        self.ui.row = self.s.rack().default;
                        self.ui.clear_thumbs();
                        self.save()?;
                        self.sync();
                        self.paint()?;
                        self.flash("已导入备份")
                    }
                }
            }
            Act::Display => self.display_menu()?,
            Act::Preferences(i) if p == Page::Home => {
                self.ui.preferences = i;
                return self.open(Page::Settings);
            }
            Act::Preferences(i) => return self.preference_page(i),
            Act::SettingResult(i) => {
                if let Some(&(tab, act, _)) = desk::settings_matches(&self.ui.query).get(i) {
                    if act == Act::Go(Page::Themes) {
                        let (group, page) = desk::find_series(&self.ui.query);
                        self.open(Page::Themes)?;
                        return self.action(Act::Series(group, page));
                    }
                    self.preference_page(tab)?;
                    self.ui.setting_focus = act;
                    self.paint()?
                }
            }
            Act::ResetAll => {
                if confirm(concat!(
                    "恢复全部偏好和快捷键？将停止自动收集、每日备份和截图恢复，清除临时选区及应用排除名单。",
                    "图片、文字、场景、挂件、收藏和登录启动保持不变。"
                )) {
                    return self.reset_setting(Act::ResetAll);
                }
            }
            Act::ResetTab => {
                let name = desk::TABS[self.ui.preferences];
                let note = if self.ui.preferences == 0 {
                    "包括关闭开机启动。"
                } else if self.ui.preferences == 7 {
                    "会关闭自动收集。"
                } else if self.ui.preferences == 8 {
                    "将隐藏首页预览并清空排除名单，不改变自动收集开关。"
                } else if self.ui.preferences == 2 {
                    "将关闭异常退出恢复并清除未完成截图。"
                } else {
                    ""
                };
                if confirm(&format!("恢复「{name}」的默认设置？{note} 原有挂件、记录和收藏会保留。"))
                {
                    return self.reset_setting(Act::ResetTab);
                }
            }
            Act::ClearKey(i) if i < SHORTCUTS.len() => {
                self.s.set_hotkey(i, (0, 0));
                self.invalidate_undo();
                self.save()?;
                self.sync();
                self.paint()?;
                records::log(&self.root, &format!("移除全局按键 入口={i}"));
            }
            Act::Exclude => {
                if let Some(value) = input(
                    "排除应用 · 输入进程名，用逗号分隔，如 notepad.exe",
                    &self.s.clip_exclusions.join(", "),
                    false,
                ) {
                    let mut list = Vec::new();
                    for v in value.split([',', '，', ';', '；', '\n']).map(str::trim).filter(|v| !v.is_empty()) {
                        let name = v.to_ascii_lowercase();
                        let name = name.strip_suffix(".exe").unwrap_or(&name);
                        if name.is_empty() || name.len() > 255 || name.contains(['/', '\\', ':', '*', '?']) {
                            return Err(io::Error::other("请填写进程名，无需路径或通配符"));
                        }
                        if !list.iter().any(|n| n == name) {
                            list.push(name.to_owned());
                        }
                    }
                    self.s.clip_exclusions = list;
                    self.invalidate_undo();
                    self.change()?;
                    self.sync();
                    records::log(&self.root, &format!("剪贴板排除应用 数量={}", self.s.clip_exclusions.len()))
                }
            }
            Act::Format => {
                let list: Vec<_> = ["HEX", "RGB", "HSL", "HSV"]
                    .into_iter()
                    .enumerate()
                    .map(|(i, t)| (i as u32 + 1, t, i == self.s.pick_format))
                    .collect();
                let n = popup(self.h, &list);
                if n > 0 {
                    self.s.pick_format = n as usize - 1;
                    self.invalidate_undo();
                    self.change()?
                }
            }
            Act::PreviousVersion => return self.recover_version(),
            Act::CheckSignature => {
                let file = std::env::current_exe()?;
                let signed = update::signing(&file)?;
                let status = if signed {
                    "Windows 本机信任检查通过"
                } else {
                    "未签名 · 不能据此验证发布者身份"
                };
                let summary = format!(
                    "晾衣架 {}\r\n{status}\r\n\r\nSHA-256\r\n{}\r\n\r\n请与公开发布页同名 .sha256 附件核对。",
                    env!("CARGO_PKG_VERSION"),
                    update::digest(&fs::read(file)?)?
                );
                edit_dialog("本机版本与签名", &summary, true, false, false, true);
            }
            Act::Releases => {
                match popup(
                    self.h,
                    &[
                        (1, "版本更新日志", false),
                        (2, "查看 GitHub 发布页", false),
                        (3, "快捷键与常见问题", false),
                        (4, "手动下载安装器", false),
                        (5, "首次使用引导", false),
                    ],
                ) {
                    cmd @ (1 | 3) => {
                        let (title, doc) = if cmd == 1 {
                            ("版本更新日志", include_str!("../CHANGELOG.md"))
                        } else {
                            ("快捷键与常见问题", include_str!("../docs/常见问题.md"))
                        };
                        let text = doc
                            .lines()
                            .filter(|line| !line.starts_with(['[', '!', '|']))
                            .map(|l| l.trim_start_matches('#').trim_start().replace("**", "").replace('`', ""))
                            .collect::<Vec<_>>()
                            .join("\n");
                        edit_dialog(title, &text, true, false, false, true);
                    }
                    2 => {
                        shell(update::PAGE, None);
                    }
                    4 => {
                        shell(&format!("{}/latest", update::PAGE), None);
                    }
                    5 => {
                        self.open(Page::Home)?;
                        return self.action(Act::Tour(0));
                    }
                    _ => {}
                }
            }
            Act::License => {
                let file = std::env::current_exe()?.with_file_name("LICENSE.txt");
                if file.is_file() {
                    shell(&file.to_string_lossy(), None);
                } else {
                    shell(update::PAGE, None);
                }
            }
            Act::Appearance => {
                let n = popup(
                    self.h,
                    &[
                        (1, "浅色", self.s.appearance == 0),
                        (2, "深色", self.s.appearance == 1),
                        (3, "跟随系统", self.s.appearance == 2),
                        (0, "", false),
                        (4, "面板磨砂配色", self.s.glass),
                    ],
                );
                if n > 0 {
                    if n == 4 {
                        self.s.glass = !self.s.glass
                    } else {
                        self.s.appearance = n as usize - 1
                    }
                    self.invalidate_undo();
                    self.change()?;
                    for pin in &mut self.pins {
                        pin.dark = dark_mode(self.s.appearance);
                        pin.draw(false)?;
                    }
                }
            }
            Act::Speed => self.choose_speed()?,
            Act::Customize => self.customize_tools()?,
            Act::MinimalRack => {
                self.s.minimal_rack = !self.s.minimal_rack;
                self.ui.reset_sprites();
                return self.change();
            }
            Act::FavoriteSettings => {
                let all = desk::settings_matches("");
                let get = |items: &[String]| {
                    items.iter().filter_map(|label| all.iter().position(|v| v.2 == label)).collect::<Vec<_>>()
                };
                let favorites = get(&self.s.setting_favorites);
                let recent = get(&self.s.setting_recent);
                let mut selected = favorites.clone();
                let quick = [
                    Act::Binding(1),
                    Act::Binding(24),
                    Act::PreviewMode,
                    Act::Number(1),
                    Act::ShotActions,
                    Act::ShareGuard,
                    Act::RestoreRecords,
                ];
                if favorites.is_empty() {
                    selected = all.iter().enumerate().filter_map(|(i, v)| quick.contains(&v.1).then_some(i)).collect()
                }
                let mut labels = Vec::new();
                for (title, indices) in
                    [(if favorites.is_empty() { "常用" } else { "收藏" }, selected), ("最近修改", recent)]
                {
                    for i in indices {
                        labels.push((i as u32 + 1, format!("{} · {}", lang::label(title), lang::label(all[i].2))));
                    }
                }
                let mut entries = labels.iter().map(|(i, text)| (*i, text.as_str(), false)).collect::<Vec<_>>();
                entries.extend([(0, "", false), (501, "对照默认值…", false), (502, "清空最近修改", false)]);
                if let Some(idx) = popup(self.h, &entries).checked_sub(1) {
                    if idx == 500 {
                        return self.configure_home(Act::Changes);
                    }
                    if idx == 501 {
                        self.s.setting_recent.clear();
                        return self.change();
                    }
                    let (tab, a, _) = all[idx as usize];
                    self.preference_page(tab)?;
                    self.ui.setting_focus = a;
                    self.paint()?
                }
            }
            Act::FileClips => return self.favorite_files(),
            Act::SmartClip => {
                self.s.smart_clip = !self.s.smart_clip;
                return self.change();
            }
            Act::Protection => {
                let choices = [0, 15, 30, 60, 120, 300];
                let labels = ["关闭", "15 秒", "30 秒", "1 分钟", "2 分钟", "5 分钟"];
                let menu = choices
                    .iter()
                    .enumerate()
                    .map(|(i, &v)| (i as u32 + 1, labels[i], v == self.s.expire_secret))
                    .collect::<Vec<_>>();
                if let Some(idx) = popup(self.h, &menu).checked_sub(1) {
                    self.s.expire_secret = choices[idx as usize];
                    self.secret_deadline = None;
                    self.sync();
                    self.change()?;
                    if self.s.expire_secret != 0 {
                        self.flash("仅处理新复制的敏感文字，不收进历史")
                    }
                }
            }
            Act::Redact => {
                if let Some(value) =
                    input("附加脱敏正则 · 每行一条，最多 12 条", &self.s.redact_rules.join("\r\n"), true)
                {
                    let rules =
                        value.lines().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect::<Vec<_>>();
                    records::mask_patterns(&rules)?;
                    self.s.redact_rules = rules;
                    return self.change();
                }
            }
            Act::ShotActions => return self.card_settings(),
            Act::ShotTime | Act::HoverTime | Act::HideTime => {
                let (title, val, min, max) = match a {
                    Act::ShotTime => ("截图通知停留时间（1～60 秒）", self.s.shot_seconds, 1, 60),
                    Act::HoverTime => ("悬停大图延迟（0～3000 毫秒）", self.s.hover_delay, 0, 3000),
                    _ => ("鼠标离开后自动收起（250～10000 毫秒）", self.s.hide_delay, 250, 10000),
                };
                if let Some(v) = input(title, &val.to_string(), false) {
                    let Some(n) = v.trim().parse::<u32>().ok().filter(|v| (min..=max).contains(v)) else {
                        self.flash(&format!("请输入 {min}～{max} 之间的整数"));
                        return Ok(());
                    };
                    match a {
                        Act::ShotTime => self.s.shot_seconds = n,
                        Act::HoverTime => self.s.hover_delay = n,
                        _ => self.s.hide_delay = n,
                    }
                    self.invalidate_undo();
                    self.change()?;
                    records::log(&self.root, &format!("设置时间 项目={a:?} 值={n}"))
                }
            }
            Act::DragAction(i) if i < 2 => {
                let options: Vec<_> = desk::DRAG_ACTIONS
                    .iter()
                    .enumerate()
                    .map(|(j, n)| (j as u32 + 1, *n, self.s.drag_actions[i] == j))
                    .collect();
                let n = popup(self.h, &options);
                if (1..=4).contains(&n) {
                    self.s.drag_actions[i] = n as usize - 1;
                    self.invalidate_undo();
                    self.change()?;
                    records::log(&self.root, &format!("挂架拖出设置 按键={i} 动作={}", n - 1));
                    if !self.s.drag_out {
                        self.flash("请先开启「允许外部拖出」")
                    }
                }
            }
            Act::PreviewMode => {
                match popup(
                    self.h,
                    &[
                        (1, "屏幕居中", self.s.preview_anchor == 0),
                        (2, "鼠标附近", self.s.preview_anchor == 1),
                        (3, "挂架下方", self.s.preview_anchor == 2),
                        (4, "屏幕侧边", self.s.preview_anchor == 3),
                        (5, "智能避让", self.s.preview_anchor == 4),
                        (0, "", false),
                        (6, "本地文件与网址预览", self.s.preview_files),
                    ],
                ) {
                    n @ 1..=5 => self.s.preview_anchor = n as usize - 1,
                    6 => self.s.preview_files = !self.s.preview_files,
                    _ => return Ok(()),
                }
                records::log(
                    &self.root,
                    &format!("预览位置={} 文件预览={}", self.s.preview_anchor, self.s.preview_files),
                );
                self.stop_hover();
                self.change()?;
            }
            Act::PreviewSample => {
                if !self.s.hover {
                    if !confirm("当前已关闭悬停大图预览。开启后用示例图试一下吗？") {
                        return Ok(());
                    }
                    self.s.hover = true;
                    self.invalidate_undo();
                    self.change()?;
                }
                let mut c = Canvas::new(1200, 700)?;
                c.clear(WHITE);
                c.rounded(rect(40, 36, 1120, 98), 20, 0xff175ea1);
                c.text(
                    &format!("悬停大图预览    ·    占屏上限 {}%", self.preview_layout().1),
                    rect(64, 36, 1080, 98),
                    32,
                    WHITE,
                    true,
                    false,
                );
                for (i, name) in ["缩略图放大", "大图出现延迟", "挂架收起时间"].into_iter().enumerate()
                {
                    let y = 160 + i as i32 * 140;
                    c.rounded(rect(40, y, 1120, 120), 14, 0xffeff5fb);
                    c.text(name, rect(85, y, 360, 120), 28, INK, true, false);
                    let val = [
                        format!("{}%", self.s.zoom),
                        format!("{} ms", self.s.hover_delay),
                        format!("{} ms", self.s.hide_delay),
                    ];
                    c.text(&val[i], rect(820, y, 285, 120), 30, 0xff1764af, true, true)
                }
                c.text("示例图片   ·   关闭或按 Esc 返回", rect(44, 600, 1100, 74), 24, INK, false, true);
                self.pin(c, None, None, true)?;
            }
            Act::Newest => {
                if let Some((r, i)) = self
                    .s
                    .images
                    .iter()
                    .filter(|p| self.s.screenshots.contains(*p))
                    .chain(self.s.images.iter())
                    .find_map(|p| self.s.rack().locate(&Item::Image(p.clone())))
                {
                    self.ui.row = r;
                    self.ui.target = r;
                    let w = (self.area.w as f32 / self.dpi) as i32;
                    let (left, right) = desk::rack_margins(&self.s, w);
                    let room = (w - left - right).max(70);
                    let width = (room / self.s.rack().rods[r].items.len().max(1) as i32 - 18)
                        .clamp(self.s.min, self.s.max)
                        .min(room - 18);
                    self.ui.offset = ((i as i32) * (width + 18) - room / 2 + width / 2).max(0);
                    self.paint()?;
                } else {
                    self.open(Page::Images)?;
                }
            }
            Act::Favorites => {
                self.ui.only_favorites = !self.ui.only_favorites;
                self.ui.hot = Act::None;
                self.stop_hover();
                self.ui.index = 0;
                self.ui.row_offset = 0;
                self.ui.list.clear();
                self.ui.refresh(&self.s);
                self.paint()?
            }
            Act::Star(i) => {
                if let Some(it) = self.ui.list.get(i).cloned() {
                    self.toggle_favorite(it)?
                }
            }
            Act::Ocr => self.start_ocr()?,
            Act::Update => {
                self.ui.preferences = 6;
                if self.ui.page != Page::Settings {
                    self.open(Page::Settings)?;
                }
                if self.ui.page == Page::Settings {
                    self.preference_page(6)?;
                }
                self.check_update(true)
            }
            Act::Diagnostics => {
                let info = self.diagnostics();
                let ok = unsafe {
                    MessageBoxW(
                        self.h,
                        wide(&format!("{info}\n\n导出以上信息到本地文本文件？")).as_ptr(),
                        w!("运行诊断"),
                        MB_YESNO | MB_ICONINFORMATION,
                    )
                } == IDYES;
                if ok {
                    if let Some(name) = choose(true, "txt") {
                        let path = Path::new(&name);
                        if !path.extension().is_some_and(|s| s.eq_ignore_ascii_case("txt")) {
                            return Err(io::Error::other("请使用 .txt 扩展名保存诊断报告"));
                        }
                        fs::write(path, info)?;
                        records::log(&self.root, "导出本机运行诊断");
                        self.flash("已保存诊断报告")
                    }
                }
            }
            Act::Usage => return self.scan_disk(0),
            Act::Trash => return self.scan_disk(9),
            Act::Disk(_) | Act::DiskRow(_) | Act::DiskPick(_) if p == Page::Storage => return self.disk_action(a),
            Act::Switch(i) => {
                if i == 25
                    && !self.s.draft_enabled
                    && !confirm(concat!(
                        "仅在本机临时保存已框选内容，可能包含敏感信息。正常完成、取消或关闭此选项时删除，",
                        "异常退出后可恢复。开启吗？"
                    ))
                {
                    return Ok(());
                }
                let v = self.s.flag(i);
                *v = !*v;
                records::log(&self.root, &format!("设置变更 项目={i} 开启={v}"));
                self.save()?;
                if i == 18 && !self.s.shot_preview || i == 29 {
                    self.dismiss_shot()
                }
                if matches!(i, 26 | 27) || i == 6 && !self.s.hover {
                    self.stop_hover();
                    self.ui.hot = Act::None;
                }
                if i == 23 {
                    self.timer(CHECK_UPDATE, if self.s.update_notice { 120000 } else { 0 })
                }
                if i == 25 && !self.s.draft_enabled {
                    self.clear_draft()?
                }
                if i == 19 {
                    for pin in &mut self.pins {
                        if self.s.pin_auto_hide {
                            unsafe {
                                SetTimer(pin.hwnd, 20, 2500, None);
                            }
                        } else {
                            pin.idle_tools(false)?
                        }
                    }
                }
                if matches!(i, 2 | 3 | 5 | 8) {
                    self.sync()
                }
                self.paint()?
            }
            Act::Number(i) if p == Page::Settings && self.ui.preferences == 1 => {
                if let Some(&(r, _)) = self.ui.hits.iter().find(|(_, a)| *a == Act::Number(i)) {
                    self.end_search();
                    let k = self.dpi;
                    let field = rect(
                        self.area.x + ((r.x + 6) as f32 * k) as i32,
                        self.area.y + ((r.y + 4) as f32 * k) as i32,
                        ((r.w - 12) as f32 * k) as i32,
                        ((r.h - 8) as f32 * k) as i32,
                    );
                    self.search_field = Some(search_edit(self.h, field, &self.s.number(i).0.to_string(), k)?);
                    self.ui.editing_number = Some(i);
                    self.timer(SEARCH, 90);
                    self.paint()?
                }
            }
            Act::Autostart => {
                if startup::disabled() {
                    if confirm("Windows 已禁用晾衣架登录启动。要打开系统启动应用设置吗？") {
                        shell("ms-settings:startupapps", None);
                    }
                    return Ok(());
                }
                self.ui.startup = startup(Some(!self.ui.startup))?;
                self.ui.startup_disabled = startup::disabled();
                records::log(&self.root, &format!("开机启动 已启用={}", self.ui.startup));
                self.paint()?
            }
            Act::Key => {
                self.ui.preferences = 4;
                if p == Page::Settings {
                    self.preference_page(4)?
                } else {
                    self.open(Page::Settings)?
                }
                if self.ui.conflicts != 0 {
                    return self.action(Act::Conflicts);
                }
            }
            Act::Conflicts if self.ui.conflicts != 0 => {
                let first = match self.ui.setting_focus {
                    Act::Binding(i) => i + 1,
                    _ => 0,
                };
                if let Some(i) = (0..SHORTCUTS.len())
                    .map(|n| (first + n) % SHORTCUTS.len())
                    .find(|&n| self.ui.conflicts & (1 << n) != 0)
                {
                    self.ui.setting_focus = Act::Binding(i);
                    self.paint()?;
                    self.flash(&format!("「{}」被占用，点击红色按键修改", SHORTCUTS[i].0))
                }
            }
            Act::CaptureKey => return self.action(Act::Binding(1)),
            Act::Binding(i) if i < SHORTCUTS.len() => {
                let old = self.s.hotkey(i);
                let title = format!("{} · 直接按下组合键，退格清除", SHORTCUTS[i].0);
                let initial = if old.0 == 0 { String::new() } else { desk::key_label(old.0, old.1) };
                let Some(v) = input_dialog(&title, &initial, false, true) else { return Ok(()) };
                let binding = parse_hotkey(&v, &self.s, i).map_err(|e| {
                    if let Some(n) = (0..SHORTCUTS.len()).find(|&n| {
                        n != i
                            && self.s.hotkey(n).0 != 0
                            && desk::key_label(self.s.hotkey(n).0, self.s.hotkey(n).1).eq_ignore_ascii_case(v.trim())
                    }) {
                        return io::Error::other(format!("与「{}」的按键重复，请换一个组合", SHORTCUTS[n].0));
                    }
                    e
                })?;
                if binding == old {
                    return Ok(());
                }
                if binding.0 != 0 && self.s.shortcuts {
                    unsafe {
                        if RegisterHotKey(self.h, 91, binding.1 | MOD_NOREPEAT, binding.0) == 0 {
                            return Err(io::Error::other("快捷键已被占用，已保留原组合"));
                        }
                        UnregisterHotKey(self.h, 91);
                    }
                }
                self.invalidate_undo();
                self.s.set_hotkey(i, binding);
                self.save()?;
                self.sync();
                if self.ui.conflicts & (1 << i) != 0 {
                    self.s.set_hotkey(i, old);
                    self.save()?;
                    self.sync();
                    self.flash("快捷键冲突，已恢复原组合");
                }
                records::log(&self.root, &format!("修改快捷键 入口={i} 已绑定={}", self.s.hotkey(i).0 != 0));
                self.paint()?
            }
            Act::EnableKeys | Act::ResetKeys => {
                if a == Act::EnableKeys {
                    self.s.shortcuts = !self.s.shortcuts
                } else if confirm("恢复全部全局快捷键的默认值并启用快捷键？") {
                    self.s.shortcuts = true;
                    let defaults = State::default();
                    for i in 0..SHORTCUTS.len() {
                        self.s.set_hotkey(i, defaults.hotkey(i))
                    }
                    self.s.reserve_note_key();
                } else {
                    return Ok(());
                }
                self.invalidate_undo();
                self.save()?;
                self.sync();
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
                self.set_focus_duration(v)?
            }
            Act::Clip(r, i) => self.pin_item(self.s.rack().rods[r].items[i].clone(), false)?,
            Act::Remove(r, i) => self.remove(vec![self.s.rack().rods[r].items[i].clone()])?,
            Act::Card(r, i) => {
                if let Some(Item::Note(id)) = self.s.rack().rods.get(r).and_then(|rod| rod.items.get(i)) {
                    return self.quick_note(Some(id.clone()), r);
                }
                if r != self.ui.row {
                    return self.action(Act::Row(r));
                }
                let it = self.s.rack().rods[r].items[i].clone();
                match it {
                    Item::Image(_) if !self.s.click_copy => {}

                    Item::File(_) if !self.s.click_open => {}
                    _ => self.copy(&it)?,
                }
            }
            Act::Query => {
                if self.search_field.is_none() {
                    let k = self.dpi;
                    let (mut sx, sy, width) = if let Some(panel) = self.ui.launcher.as_ref() {
                        if panel.mode == 1 {
                            return Ok(());
                        }
                        (63., 76., panel.size(&self.s).0 as f32 - 102.)
                    } else if self.ui.quick_find {
                        (27., 22., 450.)
                    } else {
                        match p {
                            Page::Settings => (386., 35., 162.),
                            Page::Images => (238., 105., 155.),
                            Page::Texts => (238., 105., 130.),
                            _ => (238., 105., 277.),
                        }
                    };
                    if self.s.folded && !self.ui.quick_find {
                        sx -= desk::SIDEBAR_FOLD as f32
                    }
                    let r = rect(
                        self.area.x + (sx * k) as i32,
                        self.area.y + (sy * k) as i32,
                        (width * k) as i32,
                        (23. * k) as i32,
                    );
                    self.search_field = Some(search_edit(self.h, r, &self.ui.query, k)?);
                    self.ui.searching = true;
                    self.timer(SEARCH, 60);
                    self.paint()?
                }
            }
            Act::ViewMode if p == Page::Images => {
                let opts: Vec<_> = desk::VIEW_NAMES
                    .iter()
                    .enumerate()
                    .map(|(i, name)| (i as u32 + 1, *name, self.s.basket_view == i))
                    .collect();
                let n = popup(self.h, &opts);
                if n != 0 {
                    self.set_basket_view(n as usize - 1)?
                }
            }
            Act::MergeNotes if p == Page::Texts => {
                let ids: std::collections::HashMap<_, _> =
                    self.s.texts.iter().map(|t| (t.id.as_str(), t.content.as_str())).collect();
                let lines: Vec<_> = self
                    .ui
                    .list
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| self.ui.selected.contains(i))
                    .filter_map(|(_, it)| ids.get(it.path()).copied())
                    .collect();
                if lines.is_empty() {
                    return Ok(());
                }
                let n = lines.len();
                let combined = lines.join(&self.s.merge_separator.replace('\n', "\r\n"));
                let ok = copy_text(self.h, &combined);
                self.notice_copy(ok, false);
                records::log(&self.root, &format!("合并复制 条数={n} 成功={ok}"));
            }
            Act::SavedSearch | Act::SearchKind | Act::ClearFilters | Act::Days | Act::Filters | Act::Pending => {
                match a {
                    Act::SavedSearch => self.saved_search()?,
                    Act::ClearFilters => {
                        self.ui.month.clear();
                        self.ui.days = 0;
                        self.ui.only_favorites = false;
                        self.ui.kind = 0;
                        self.ui.query.clear();
                        self.ui.category.clear();
                        if p == Page::Images {
                            self.ui.pending = false;
                            self.ui.filter = 0;
                        }
                    }
                    Act::SearchKind => {
                        let types: Vec<_> = desk::SEARCH_KINDS
                            .iter()
                            .enumerate()
                            .map(|(i, n)| (i as u32 + 1, *n, self.ui.kind == i))
                            .collect();
                        let n = popup(self.h, &types);
                        if n == 0 {
                            return Ok(());
                        }
                        self.ui.kind = n as usize - 1;
                        if self.ui.kind >= 3 {
                            self.ui.days = 0;
                        }
                    }
                    Act::Days => {
                        let mut items: Vec<_> = [0, 1, 4, 2, 3, 5, 6]
                            .into_iter()
                            .map(|i| (i as u32 + 1, desk::PERIODS[i], self.ui.days == i))
                            .collect();
                        if matches!(p, Page::Images | Page::Search) {
                            items.extend([
                                (0, "", false),
                                (20, "按图片加入时间", !self.ui.search_file_date.unwrap_or(self.s.use_file_date)),
                                (21, "按文件修改时间", self.ui.search_file_date.unwrap_or(self.s.use_file_date)),
                            ]);
                        }
                        let n = popup(self.h, &items);
                        if n == 0 {
                            return Ok(());
                        }
                        if n >= 20 {
                            let file_date = n == 21;
                            if self.s.use_file_date != file_date || self.ui.search_file_date.take().is_some() {
                                self.ui.search_file_date = None;
                                self.s.use_file_date = file_date;
                                self.ui.dates.clear();
                                self.date_reader = None;
                                self.ui.pick_month = false;
                                self.timer(DATES, 0);
                                self.ui.remember_selection();
                                self.stop_hover();
                                self.change()?;
                                records::log(&self.root, &format!("图片时间依据 文件修改={file_date}"));
                            }
                            return Ok(());
                        }
                        self.ui.month.clear();
                        self.ui.days = n as usize - 1;
                        if self.ui.days != 0 && self.ui.kind >= 3 {
                            self.ui.kind = 0;
                        }
                    }
                    Act::Filters => {
                        let mode = popup(
                            self.h,
                            &[
                                (1, "全部来源", self.ui.filter == 0),
                                (2, "自动截图", self.ui.filter == 1),
                                (3, "手动图片", self.ui.filter == 2),
                            ],
                        );
                        if mode == 0 {
                            return Ok(());
                        }
                        self.ui.filter = mode as usize - 1;
                    }
                    _ => self.ui.pending = !self.ui.pending,
                }
                self.ui.hot = Act::None;
                self.stop_hover();
                self.ui.index = 0;
                self.ui.anchor_item = None;
                self.ui.pending_selection.clear();
                self.ui.focus = 0;
                self.ui.list.clear();
                self.ui.row_offset = 0;
                self.ui.refresh(&self.s);
                self.paint()?;
            }
            Act::Prev | Act::Next if p == Page::Settings => {
                let max = desk::settings_matches(&self.ui.query).len().saturating_sub(1) / 7;
                self.ui.index =
                    if a == Act::Next { (self.ui.index + 1).min(max) } else { self.ui.index.saturating_sub(1) };
                self.ui.focus = self.ui.index * 7;
                self.paint()?
            }
            Act::Prev | Act::Next => {
                let n = self.ui.page_size;
                let start = self.ui.visible_start();
                let to = if a == Act::Prev {
                    start.saturating_sub(n)
                } else if start + n < self.ui.list.len() {
                    start + n
                } else {
                    start
                };
                self.ui.index = to / n;
                self.ui.row_offset = to % n;
                self.ui.focus = to;
                self.ui.hot = Act::None;
                self.stop_hover();
                self.paint()?
            }
            Act::Entry(i) => {
                if i < self.ui.list.len() {
                    self.ui.focus = i;
                }

                let Some(it) = self.ui.list.get(i).cloned() else { return Ok(()) };
                if (pressed(16) || pressed(17)) && p != Page::Home && !self.ui.quick_find {
                    self.ui.select_item(i, pressed(16));
                    return self.paint();
                }
                if self.ui.quick_find {
                    self.close();
                    return self.copy(&it);
                }
                if p == Page::Search && !matches!(it, Item::Image(_)) {
                    self.close()
                }
                if !matches!(it, Item::Image(_)) || self.s.click_copy {
                    self.copy(&it)?;
                } else if !self.s.double_open && p != Page::Home {
                    self.ui.select_item(i, false);
                }
                if self.ui.page.is_panel() {
                    self.paint()?
                }
            }
            Act::Select(i) => {
                self.ui.select_item(i, pressed(16));
                self.paint()?
            }
            Act::SelectPage => {
                let n = self.ui.page_size;
                let start = self.ui.visible_start();
                let range = start..(start + n).min(self.ui.list.len());
                if range.clone().all(|i| self.ui.selected.contains(&i)) {
                    for i in range {
                        self.ui.selected.remove(&i);
                    }
                } else {
                    self.ui.selected.extend(range)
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
                if a != Act::Hang && !matches!(p, Page::Texts | Page::Images) {
                    return Ok(());
                }
                let mut selected: Vec<_> = self
                    .ui
                    .list
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| self.ui.selected.contains(i))
                    .map(|(_, i)| i.clone())
                    .collect();
                let mut scope = String::new();
                if a == Act::Date {
                    if p != Page::Texts {
                        return Ok(());
                    }
                    let filtered = self.ui.days != 0
                        || self.ui.only_favorites
                        || !self.ui.category.is_empty()
                        || !self.ui.query.trim().is_empty();
                    let range = if !self.ui.selected.is_empty() {
                        "勾选的文字"
                    } else if filtered {
                        "当前筛选结果（含其他页）"
                    } else {
                        "全部文字（含其他页）"
                    };
                    let Some(d) = input(&format!("按日期清空 · {range} · 年-月-日"), &date(now()), false)
                    else {
                        return Ok(());
                    };
                    let end = d.trim();
                    if !valid_date(end) {
                        return Err(io::Error::other("请填写有效日期，格式为 YYYY-MM-DD"));
                    }
                    selected = self.ui.notes_through(&self.s, end);
                    scope = format!("仅处理{range}中截至 {end} 的记录，含当天。\n");
                }
                if selected.is_empty() {
                    self.flash(if a == Act::Date {
                        "当前范围没有符合日期的文字"
                    } else {
                        "没有选中可操作的项目"
                    });
                    return Ok(());
                }
                if p == Page::Images && matches!(a, Act::Delete | Act::Forget) {
                    let chosen: std::collections::HashSet<_> = selected.iter().collect();
                    let affected = self
                        .s
                        .scenes
                        .iter()
                        .filter(|scene| scene.rods.iter().flat_map(|rod| &rod.items).any(|it| chosen.contains(it)))
                        .count();
                    if affected > 0 {
                        let scope = popup(
                            self.h,
                            &[
                                (1, "仅从当前场景取下，保留记录与原件", false),
                                (
                                    2,
                                    if a == Act::Forget {
                                        "清除记录及全部场景引用，保留原件"
                                    } else {
                                        "回收自有截图，同时清除全部场景引用"
                                    },
                                    false,
                                ),
                                (3, "取消", false),
                            ],
                        );
                        if scope == 1 {
                            let before = self.s.clone();
                            for item in &selected {
                                self.s.rack_mut().remove(item)
                            }
                            self.remember(before);
                            self.change()?;
                            self.flash("当前场景已取下，其他场景和原件保留");
                            return Ok(());
                        }
                        if scope != 2
                            || !confirm(&format!("所选图片涉及 {affected} 个场景，将同步移除相关挂件。继续吗？"))
                        {
                            return Ok(());
                        }
                    }
                }
                if a == Act::Delete || a == Act::Date {
                    if p != Page::Texts {
                        return self.start_recycle(selected, true);
                    }
                    let ids: std::collections::HashSet<_> = selected.iter().map(Item::path).collect();
                    let pinned = self.s.texts.iter().filter(|n| n.pinned && ids.contains(n.id.as_str())).count();
                    let favorite = selected.iter().filter(|it| self.s.favorites.contains(it)).count();
                    let mounted = self
                        .s
                        .scenes
                        .iter()
                        .flat_map(|sc| &sc.rods)
                        .flat_map(|rod| &rod.items)
                        .filter(|it| matches!(it,Item::Note(id) if ids.contains(id.as_str())))
                        .count();
                    let warning = if pinned + favorite + mounted > 0 {
                        format!("\n涉及置顶 {pinned} 条、收藏 {favorite} 条，将同时移除 {mounted} 个挂件。")
                    } else {
                        String::new()
                    };
                    if !confirm(&format!("{scope}确认删除 {} 条文字？{warning}", selected.len())) {
                        return Ok(());
                    }
                    records::log(
                        &self.root,
                        &format!("删除文字 按日期={} 条数={} 挂件={mounted}", a == Act::Date, selected.len()),
                    );
                    self.remove(selected)?
                } else if a == Act::Hang {
                    self.hang_selected(selected)?
                } else {
                    self.remember(self.s.clone());
                    storage::remember_removed(&self.root, &self.s, &selected)?;
                    self.s.forget(&selected);
                    self.change()?;
                    self.flash(&format!("已清除 {} 条记录，原件保留", selected.len()))
                }
            }
            Act::Undo | Act::Redo => return self.restore_edit(a == Act::Redo),
            Act::PinSelection if p == Page::Images => {
                if self.pin_batch.is_some() {
                    return Ok(());
                }
                let work: Vec<_> = self
                    .ui
                    .list
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| self.ui.selected.contains(i))
                    .map(|(_, it)| it.clone())
                    .collect();
                return self.start_pin_batch(work);
            }
            Act::Pin => self.paste()?,
            Act::Capture => self.capture(1)?,
            Act::Scroll => self.command(15)?,
            Act::RestoreLong => {
                if let Some((mut stitch, selection)) = self.recovery.take() {
                    self.close();
                    self.timer(RECOVER, 0);
                    let (m, k) = screen(selection.x, selection.y, true);
                    let (bar, _, scale) = scroll_bar(m, selection, k);
                    stitch.stopped = true;
                    stitch.unmatched = false;
                    stitch.status = "已恢复 · 可裁剪、标注或保存";
                    self.long = Some((stitch, selection, null_mut()));
                    topmost(self.h, true)?;
                    self.ui.page = Page::Long;
                    self.area = bar;
                    self.dpi = scale;
                    self.discard_qr = true;
                    self.captured = true;
                    self.paint()?;
                    show(self.h, true)
                } else {
                    self.flash("没有可恢复的长图")
                }
            }
            Act::Delay => {
                self.close();
                self.timer(LATER, 3000)
            }
            Act::PinMenu => return self.open(Page::Pins),
            Act::PinOp(_) | Act::CheckPin(_) | Act::LocatePin(_) if p == Page::Pins => return self.pin_panel_action(a),
            _ => {}
        }
        Ok(())
    }
    /// 先校验与合并旧版资料，准备贴图和回退副本，最后原子提交新配置。所有写入都位于本版数据目录。
    fn migrate(&mut self, source: &Path, mut old: State) -> io::Result<()> {
        if self.recycling.is_some() || self.captured || source.canonicalize()? == self.root.canonicalize()? {
            return Err(io::Error::other("当前状态无法迁移，请检查资料目录或等待正在进行的操作结束"));
        }
        let has_pins = !self.pins.is_empty() || !self.deferred_pins.is_empty();
        let count = old.scenes.len();
        let start = self.s.legacy_start(&old, has_pins)?;
        let mut ids: std::collections::HashSet<_> = self.s.scenes.iter().map(|scene| scene.id).collect();
        ids.extend(self.deferred_pins.iter().map(|p| p.scene));
        for scene in &mut old.scenes {
            while !ids.insert(scene.id) {
                scene.id = scene.id.wrapping_add(1)
            }
        }
        let mut pins = pin::legacy_groups(source, &mut old.scenes)?;
        let mut pixels = 0usize;
        for p in self.pins.iter().chain(self.last_pin.values()).chain(&pins) {
            pixels += p.memory_pixels()
        }
        if self.pins.len() + self.last_pin.len() + pins.len() + self.deferred_pins.len() > 128
            || pixels > 256 * 1024 * 1024 / 4
        {
            return Err(io::Error::other("合并后贴图数量或像素超过上限，未更改当前资料"));
        }
        // 组和贴图对应新分配的场景 ID。复制仅修改旧资料中的路径，不改变现有 Rust 挂件。
        let archive = self.root.join(format!("Migration-{}", now()));
        fs::create_dir(&archive)?;
        self.s.save(&archive.join("before.json"))?;
        let copied = records::copy_legacy_images(source, &archive, &mut old)?;
        let merged = self.s.merge_legacy(old, start)?;
        let group = if start == 0 { merged.rack().active_group.unwrap_or(0) } else { self.group };
        let original_count = self.pins.len();
        self.pins.append(&mut pins);
        for p in &self.pins[original_count..] {
            if p.scene == merged.rack().id && p.group == group {
                p.visible(true)
            }
        }
        let commit = pin::persist(&self.root, &mut self.pins, group, &self.deferred_pins)
            .and_then(|_| records::save(&self.root, &merged));
        if let Err(e) = commit {
            self.pins.truncate(original_count);
            if let Err(rollback) = pin::persist(&self.root, &mut self.pins, self.group, &self.deferred_pins) {
                records::log(&self.root, &format!("迁移失败，贴图清单恢复失败 {rollback}"))
            }
            return Err(e);
        }
        self.invalidate_undo();
        self.s = merged;
        self.group = group;
        self.discard_scan = true;
        self.watch = Default::default();
        self.ui.row = self.s.rack().default;
        self.ui.refresh(&self.s);
        self.ui.clear_thumbs();
        self.pins_dirty = false;
        self.timer(SAVE_PINS, 0);
        records::log(
            &self.root,
            &format!("迁移 1.x 完成 场景={count} 本地图片={copied} 贴图={}", self.pins.len() - original_count),
        );
        Ok(())
    }
    fn toggle_favorite(&mut self, item: Item) -> io::Result<()> {
        self.invalidate_undo();
        self.ui.remember_selection();
        if !self.s.favorites.remove(&item) {
            self.s.favorites.insert(item);
        }
        self.change()
    }
    /// 复用原生编辑框。回车或点击别处提交，超出范围不改写设置，Esc 原样退出。
    fn finish_number(&mut self, submit: bool) -> io::Result<()> {
        let (Some(i), Some((h, _))) = (self.ui.editing_number, self.search_field) else { return Ok(()) };
        let mut buf = [0u16; 257];
        let len = unsafe { GetWindowTextW(h, buf.as_mut_ptr(), 257) } as usize;
        let value = String::from_utf16_lossy(&buf[..len]);
        self.end_search();
        if submit {
            let (old, min, max) = self.s.number(i);
            if let Some(n) = value.trim().parse::<i32>().ok().filter(|n| (min..=max).contains(n)) {
                if old != n {
                    self.s.set_number(i, n);
                    self.invalidate_undo();
                    self.save()?;
                    records::log(&self.root, &format!("精确设置 参数={i} 数值={n}"))
                }
            } else {
                self.flash(&format!("有效范围 {min}～{max}，已保留原值"))
            }
        }
        self.paint()
    }
    /// 首帧就按目标模式呈现，快捷启动不会先闪出搜索历史。
    fn open_quick(&mut self, launcher: Option<launcher::Launcher>) -> io::Result<()> {
        self.close();
        self.ui.quick_find = true;
        self.ui.launcher = launcher;
        self.ui.kind = 0;
        self.ui.row_offset = 0;
        self.ui.page = Page::Search;
        self.ui.page_size = 6;
        self.ui.index = 0;
        self.ui.query.clear();
        self.ui.category.clear();
        self.ui.days = 0;
        self.ui.only_favorites = false;
        self.ui.refresh(&self.s);
        self.layout(None, false);
        topmost(self.h, false)?;
        self.paint()?;
        show(self.h, true);
        if self.ui.launcher.is_some() {
            self.timer(LOCAL_SEARCH, 60)
        }
        self.action(Act::Query)
    }
    fn end_search(&mut self) {
        self.ui.editing_number = None;
        if let Some((h, font)) = self.search_field.take() {
            self.timer(SEARCH, 0);
            self.ui.searching = false;
            unsafe {
                DestroyWindow(h);
                DeleteObject(font);
            }
        }
    }
    fn search_tick(&mut self) -> io::Result<()> {
        let Some((field, _)) = self.search_field else { return Ok(()) };
        if self.ui.editing_number.is_some() {
            if unsafe { GetFocus() } != field {
                return self.finish_number(true);
            }
            return Ok(());
        }
        let mut buf = [0u16; 257];
        let length = unsafe { GetWindowTextW(field, buf.as_mut_ptr(), 257) } as usize;
        let query = String::from_utf16_lossy(&buf[..length]);
        if self.ui.query != query && self.down.is_none() {
            self.preview_wanted = None;
            self.timer(HOVER, 0);
            self.ui.hot = Act::None;
            self.pins.retain(|p| !p.preview);
            self.ui.query = query;
            self.ui.index = 0;
            self.ui.focus = 0;
            self.ui.row_offset = 0;
            self.ui.list.clear();
            if self.ui.page == Page::Settings {
                self.paint()?;
                return Ok(());
            }
            self.ui.anchor_item = None;
            self.ui.pending_selection.clear();
            self.ui.refresh(&self.s);
            if self.ui.launcher.is_some() {
                self.timer(LOCAL_SEARCH, 60)
            }
            self.paint()?
        }
        if unsafe { GetFocus() } != field {
            self.end_search();
            self.paint()?
        }
        Ok(())
    }
    fn qr_file(&mut self, path: String) -> io::Result<()> {
        self.start_qr(move || Ok(Canvas::load(&path, 2560)?.qr_pixels()))
    }
    /// 图片解码在工作线程完成，截图和贴图的画布始终留在界面线程。
    fn start_qr(&mut self, load: impl FnOnce() -> io::Result<(usize, Vec<u8>)> + Send + 'static) -> io::Result<()> {
        if self.qr_task.is_some() {
            self.flash("正在识别二维码，请稍候");
            return Ok(());
        }
        self.qr_task =
            Some(std::thread::Builder::new().name("local-qr".into()).spawn(move || load().map(paint::read_qr))?);
        self.discard_qr = false;
        self.timer(QR, 70);
        Ok(())
    }
    fn poll_qr(&mut self) -> io::Result<()> {
        if self.down.is_some() || !self.qr_task.as_ref().is_some_and(|t| t.is_finished()) {
            return Ok(());
        }
        self.timer(QR, 0);
        let result = self.qr_task.take().unwrap().join().map_err(|_| io::Error::other("二维码识别线程异常"))?;
        if self.discard_qr {
            return Ok(());
        }
        match result {
            Ok(values) if !values.is_empty() => {
                records::log(&self.root, &format!("本机识别二维码 完成 数量={}", values.len()));
                show_qr(&values)?;
            }
            Ok(_) => self.flash("未识别到二维码，请框选完整、清晰的码再试"),
            Err(e) => {
                records::log(&self.root, &format!("二维码图片解码失败 类型={:?}", e.kind()));
                self.flash("二维码识别失败，请检查图片是否可读")
            }
        }
        Ok(())
    }

    fn run_selection_ocr(&mut self, mode: usize) -> io::Result<()> {
        if self.selection_job.is_some() {
            self.flash("正在识别选区，请稍候");
            return Ok(());
        }
        let Some(ed) = self.ed.as_mut() else { return Ok(()) };
        if ed.area.w < 1 || ed.area.h < 1 {
            self.flash("请先框选要识别的范围");
            return Ok(());
        }
        let image = ed.export()?;
        let digest = records::fingerprint(&image);
        let source = if image.w.max(image.h) > 4096 {
            Canvas::thumbnail(image.pixels(), image.w as usize, image.area(), rect(0, 0, 4096, 4096))?
        } else {
            image
        };
        let (w, h) = (source.w, source.h);
        let pixels = source.pixels().to_vec();
        let frame = ed.area;
        let rules = self.s.redact_rules.clone();
        self.selection_job = Some(std::thread::Builder::new().name("selection-ocr".into()).spawn(move || {
            let mut scan = records::recognize_selection(pixels, w, h, mode == 1)?;
            if matches!(mode, 2 | 3) {
                scan.add_masks(&rules)?
            }
            Ok(SelectionResult { mode, frame, digest, w, h, scan })
        })?);
        self.discard_selection = false;
        self.timer(SELECTION_OCR, 80);
        records::log(&self.root, &format!("开始选区识别 类型={mode} 宽={w} 高={h}"));
        self.flash("正在本机识别选区…");
        Ok(())
    }
    fn poll_selection(&mut self) -> io::Result<()> {
        if self.down.is_some() || !self.selection_job.as_ref().is_some_and(|j| j.is_finished()) {
            return Ok(());
        }
        self.timer(SELECTION_OCR, 0);
        let result = self.selection_job.take().unwrap().join().map_err(|_| io::Error::other("选区识别中断"))?;
        if self.discard_selection || self.ui.page != Page::Editor {
            return Ok(());
        }
        let Some(ed) = self.ed.as_mut() else { return Ok(()) };
        let result = match result {
            Ok(v) => v,
            Err(e) => {
                records::log(&self.root, &format!("选区识别失败 类型={:?}", e.kind()));
                self.flash("识别失败，请检查 Windows OCR 语言包");
                return Ok(());
            }
        };
        // 异步结果不能套用到后来移动、重画的选区，也不能覆盖后来进入的截图会话。
        if ed.previewing()
            || ed.area != result.frame
            || ed.busy()
            || records::fingerprint(&ed.export()?) != result.digest
        {
            self.flash("选区已变化，请重新识别");
            return Ok(());
        }
        let SelectionResult { mode, w, h, scan, .. } = result;
        if matches!(mode, 2 | 3) {
            if scan.masks.is_empty() {
                self.flash("未发现疑似敏感信息，请人工复核");
                return Ok(());
            }
            let chosen = if mode == 3 {
                let choices = scan
                    .masks
                    .iter()
                    .enumerate()
                    .map(|(i, area)| {
                        let text = scan.regions.iter().find(|(a, _)| a == area).map_or("", |(_, s)| s.as_str());
                        format!("[x] {}   {}", i + 1, text)
                    })
                    .collect::<Vec<_>>()
                    .join("\r\n");
                let Some(value) = input("复核敏感行 · 删去不遮挡的行，确定后可再次检查", &choices, true)
                else {
                    return Ok(());
                };
                scan.review(&value)
            } else {
                scan.masks
            };
            if chosen.is_empty() {
                self.flash("未勾选遮挡行");
                return Ok(());
            }
            ed.cover_lines(&chosen, w, h);
            ed.flash = format!("已遮挡 {} 处 · 再次复核可查漏 · Ctrl+Z 撤销", chosen.len());
            if self.draft_active {
                self.timer(DRAFT, 650)
            }
            return self.paint();
        }
        if scan.text.trim().is_empty() {
            self.flash("未找到文字，请重新框选");
            return Ok(());
        }
        let title = if mode == 1 {
            "识别表格 · 确定复制为制表符文本"
        } else {
            "选区提字 · 确定复制，Esc 返回"
        };
        ed.flash.clear();
        self.paint()?;
        if let Some(v) = input(title, &scan.text, true) {
            let ok = !v.trim().is_empty() && copy_text(self.h, &v);
            if ok {
                self.notified = unsafe { GetClipboardSequenceNumber() }
            }
            self.flash(if ok { "已复制识别结果" } else { "未复制，请检查内容或剪贴板" })
        }
        Ok(())
    }

    fn start_ocr(&mut self) -> io::Result<()> {
        if self.ocr_task.is_some() {
            self.ocr_reader = None;
            self.flash("已停止后续识别");
            return Ok(());
        }
        let paths: Vec<_> = self.s.images.iter().filter(|p| !self.ui.recognized.contains_key(*p)).cloned().collect();
        if paths.is_empty() {
            self.flash("当前图片已识别，可直接搜索");
            return Ok(());
        }
        let scope = if self.s.ocr_cache { "索引保存在本机" } else { "索引仅保留到退出" };
        if !confirm(&format!("用本机 Windows OCR 识别 {} 张图片？{scope}，再点进度可停止。", paths.len()))
        {
            return Ok(());
        }
        self.run_ocr(paths, false)
    }
    fn extract_text(&mut self, path: String) -> io::Result<()> {
        if self.ocr_task.is_some() {
            self.flash("已有图片识别任务，请稍后再试");
            return Ok(());
        }
        self.flash("正在本机提取文字…");
        self.run_ocr(vec![path], true)
    }
    fn run_ocr(&mut self, paths: Vec<String>, single: bool) -> io::Result<()> {
        let total = paths.len();
        let (tx, rx) = std::sync::mpsc::sync_channel(16);
        self.ui.ocr_progress = Some((0, total));
        self.extract_single = single;
        records::log(&self.root, &format!("开始本机文字识别 单图={single} 数量={total}"));
        self.ocr_task =
            Some(std::thread::Builder::new().name("local-ocr".into()).spawn(move || records::recognize(paths, tx))?);
        self.ocr_reader = Some(rx);
        self.timer(OCR, 220);
        self.paint()
    }
    fn poll_ocr(&mut self) -> io::Result<()> {
        if self.down.is_some() || self.captured || self.recycling.is_some() {
            return Ok(());
        }
        let finished = self.ocr_task.as_ref().is_some_and(|t| t.is_finished());
        let mut changed = false;
        if let Some(rx) = self.ocr_reader.take() {
            while let Ok((p, text)) = rx.try_recv() {
                if let Some((n, _)) = &mut self.ui.ocr_progress {
                    *n += 1
                }
                if let Some(v) = text {
                    if self.s.images.contains(&p) {
                        let compact = v.chars().filter(|c| !c.is_whitespace()).take(12000).collect::<String>();
                        self.ui.recognized.insert(p, compact);
                    }
                    if self.extract_single {
                        if v.trim().is_empty() {
                            self.flash("未识别到文字，请尝试更清晰的图片")
                        } else if let Some(result) = input("提取文字 · 确定后复制，Esc 取消", &v, true) {
                            if !result.trim().is_empty() {
                                let ok = copy_text(self.h, &result);
                                self.notice_copy(ok, false)
                            }
                        }
                    }
                } else if self.extract_single {
                    self.flash("无法提取文字，请检查图片或识别语言")
                }

                changed = true;
            }
            self.ocr_reader = Some(rx);
        }
        if finished {
            self.timer(OCR, 0);
            let result = self.ocr_task.take().unwrap().join().map_err(|_| io::Error::other("识别线程异常"))?;
            let active = self.ocr_reader.take().is_some();
            self.ui.ocr_progress = None;
            if self.s.ocr_cache {
                if let Err(e) = records::cache_ocr(&self.root, true, &self.ui.recognized) {
                    records::log(&self.root, &format!("保存文字索引失败 {e}"));
                    self.flash("识别完成，索引未能保存");
                }
            }
            changed = true;
            if active {
                if let Err(e) = result {
                    records::log(&self.root, &format!("本地 OCR 未完成 {e}"));
                    self.flash("请检查 Windows OCR 语言包")
                } else if !self.extract_single {
                    self.flash(&format!("已识别 {} 张，共 {} 张", self.ui.recognized.len(), self.s.images.len()))
                }
            }
        }
        if changed && matches!(self.ui.page, Page::Search | Page::Images) {
            self.ui.remember_selection();
            self.ui.refresh(&self.s);
            self.paint()?
        }
        Ok(())
    }
    /// 贴图可以跨场景隐藏或暂时延迟恢复，这些状态不表示用户已关闭贴图。
    fn exclude_pins(&self, entries: &mut Vec<Item>) {
        if entries.is_empty() || self.pins.is_empty() && self.deferred_pins.is_empty() {
            return;
        }
        let pinned: std::collections::HashSet<_> = self
            .pins
            .iter()
            .filter(|p| !p.preview)
            .filter_map(|p| p.item.as_ref())
            .chain(self.deferred_pins.iter().filter_map(|p| p.source.as_ref()))
            .collect();
        entries.retain(|it| !pinned.contains(it));
    }
    fn clean_history(&mut self) -> io::Result<()> {
        if self.s.presenting {
            return Ok(());
        }
        self.maintain_bin()?;
        if self.s.retention(false).days == 0 && self.s.retention(true).days == 0 {
            self.timer(CLEAN, if self.s.trash_days > 0 { 3600000 } else { 0 });
            return Ok(());
        }
        if self.ui.page != Page::Hidden
            || self.captured
            || self.recycling.is_some()
            || self.ocr_task.is_some()
            || self.file_job.is_some()
            || self.pin_batch.is_some()
        {
            self.timer(CLEAN, 60000);
            return Ok(());
        }
        self.timer(CLEAN, 3600000);
        let mut expired = self.s.expired(now());
        self.exclude_pins(&mut expired);
        if !expired.is_empty() {
            let images = expired.iter().filter(|it| matches!(it, Item::Image(_))).count();
            self.remember(self.s.clone());
            storage::remember_removed(&self.root, &self.s, &expired)?;
            self.s.forget(&expired);
            self.save()?;
            self.log_activity(format!("自动清理 {} 条记录，原图保留", expired.len()), None);
            for it in &expired {
                if let Item::Image(path) = it {
                    self.ui.remove_thumb(path);
                }
            }
            records::log(
                &self.root,
                &format!("自动清理过期记录 图片={images} 文字={} 原图保留", expired.len() - images),
            )
        }
        Ok(())
    }
    /// 只列出缺失项。分页和选择都在内存中完成，确认前不更改现有记录。
    fn select_restore(&self, old: &mut State) -> bool {
        use std::collections::HashSet;
        let known: HashSet<_> =
            self.s.images.iter().map(String::as_str).chain(self.s.texts.iter().map(|t| t.id.as_str())).collect();
        let mut candidates: Vec<(Item, String)> = old
            .texts
            .iter()
            .filter(|t| !known.contains(t.id.as_str()))
            .map(|t| {
                let title = if t.title.is_empty() { t.content.as_str() } else { t.title.as_str() };
                (
                    Item::Note(t.id.clone()),
                    format!(
                        "文字 · {}   {}",
                        local_stamp(t.activity()),
                        title.lines().next().unwrap_or_default().chars().take(43).collect::<String>()
                    ),
                )
            })
            .collect();
        for p in old.images.iter().filter(|p| !known.contains(p.as_str())) {
            let item = Item::Image(p.clone());
            candidates.push((item.clone(), format!("图片 · {}", item.label(old).chars().take(55).collect::<String>())));
        }
        if candidates.is_empty() {
            return false;
        }
        let mut page = 0;
        let mut checked = HashSet::new();
        loop {
            let start = page * 12;
            let mut labels = Vec::new();
            for (i, (_, name)) in candidates.iter().enumerate().skip(start).take(12) {
                labels.push((100 + i as u32, name.clone(), checked.contains(&i)));
            }
            if page > 0 {
                labels.push((1, "‹ 上一页".into(), false))
            }
            if start + 12 < candidates.len() {
                labels.push((2, "下一页 ›".into(), false))
            }
            labels.push((3, "选择本页".into(), false));
            labels.push((4, "清空选择".into(), false));
            labels.push((5, format!("继续 · 已选 {} / {} 项", checked.len(), candidates.len()), false));
            let rows = labels.iter().map(|(i, s, v)| (*i, s.as_str(), *v)).collect::<Vec<_>>();
            match content_menu(self.h, &rows) {
                1 => page -= 1,
                2 => page += 1,
                3 => checked.extend(start..(start + 12).min(candidates.len())),
                4 => checked.clear(),
                5 if !checked.is_empty() => break,
                5 => continue,
                i if i >= 100 => {
                    let i = i as usize - 100;
                    if !checked.insert(i) {
                        checked.remove(&i);
                    }
                }
                _ => return false,
            }
        }
        let selected = checked.into_iter().map(|i| candidates[i].0.path()).collect::<HashSet<_>>();
        old.images.retain(|p| selected.contains(p.as_str()));
        old.texts.retain(|n| selected.contains(n.id.as_str()));
        true
    }

    /// 旧程序不理解新字段和新增主题。回退前必须另存一份可回到新版的资料，不在后台切换版本。
    fn recover_version(&mut self) -> io::Result<()> {
        if self.updates.is_some() || self.pending_update.is_some() {
            self.flash("请先结束当前更新");
            return Ok(());
        }
        if !std::env::current_exe()?.with_file_name(".clothesrack-rust").is_file() {
            self.flash("免安装版可从发布记录下载历史版本");
            return Ok(());
        }
        if self.s.theme > model::PIXEL_TRAIL || self.s.schedule.mode != 0 || self.s.schedule.holiday {
            self.flash("请先选择 4.7.2 支持的旧款主题并关闭轮换");
            return Ok(());
        }
        if !confirm("将从原仓库查找 4.7.2。旧版没有附注、新主题和场景偏好，写盘后会忽略新字段。先另存配置和记录，再确认下载。备份含文字和文件路径，请妥善保管。"){return Ok(())}
        let Some(dest) = choose(true, "json") else { return Ok(()) };
        let dest = Path::new(&dest);
        if dest.starts_with(&self.root)
            || dest.exists()
            || !dest.extension().is_some_and(|v| v.eq_ignore_ascii_case("json"))
        {
            return Err(io::Error::other("请在资料目录外选择新的 JSON 文件名"));
        }
        let data = serde_json::to_vec(&self.s)?;
        let mut f = fs::File::create_new(dest)?;
        std::io::Write::write_all(&mut f, &data)?;
        f.sync_all()?;
        drop(f);
        if fs::read(dest)? != data {
            return Err(io::Error::other("备份复核未通过，已停止"));
        }
        self.updates = Some(update::previous("v4.7.2".into())?);
        self.ui.checking = true;
        self.ui.update_status = "已备份，正在核对 4.7.2…".into();
        self.timer(UPDATE_RESULT, 400);
        records::log(&self.root, "版本恢复 已备份 开始核对旧版");
        self.paint()
    }

    fn check_update(&mut self, manual: bool) {
        if self.pending_update.is_some() {
            if manual && confirm("已安排退出时安装更新，取消这次安排？") {
                self.pending_update = None;
                self.ui.update_status = "已取消退出时安装".into();
                if let Err(e) = self.paint() {
                    self.report(&e)
                }
            }
            return;
        }
        if let Some(job) = &self.updates {
            if manual {
                job.cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
                self.ui.update_status = if job.progress.is_some() {
                    "正在停止下载，已完成分段会保留"
                } else {
                    "正在停止检查"
                }
                .into();
                self.flash(&self.ui.update_status.clone());
                if let Err(e) = self.paint() {
                    self.report(&e)
                }
            }
            return;
        }
        records::log(&self.root, &format!("检查 Rust 版本更新 手动={manual}"));
        if manual {
            self.flash("正在检查更新…")
        }
        self.ui.update_status = "正在检查 GitHub 正式发布…".into();
        if manual && self.ui.page == Page::Settings {
            if let Err(e) = self.paint() {
                self.report(&e)
            }
        }
        self.updates = Some(update::check(manual, env!("CARGO_PKG_VERSION")));
        self.ui.checking = true;
        if self.ui.page == Page::Settings {
            if let Err(e) = self.paint() {
                self.report(&e)
            }
        }
        self.timer(UPDATE_RESULT, 400)
    }
    fn poll_update(&mut self) -> io::Result<()> {
        if self.ui.page == Page::Settings
            && self.updates.as_ref().is_some_and(|j| !j.cancelled.load(std::sync::atomic::Ordering::Relaxed))
        {
            if let Some(job) = self.updates.as_mut().filter(|j| j.progress.is_some()) {
                let (path, total, count) = job.progress.as_ref().unwrap();
                let bytes =
                    count.load(std::sync::atomic::Ordering::Relaxed).max(fs::metadata(path).map_or(0, |v| v.len()));
                let percent = bytes.min(*total) * 100 / (*total).max(1);
                self.ui.update_percent = Some(percent as u32);
                // 用滑动时间窗口估速，断点之前的字节不计入本次速度。
                let (at, previous, speed) = job.sample.get_or_insert((Instant::now(), bytes, 0));
                if at.elapsed() >= Duration::from_millis(1400) {
                    *speed = (bytes.saturating_sub(*previous) as f64 / at.elapsed().as_secs_f64()) as u64;
                    *at = Instant::now();
                    *previous = bytes;
                }
                let retry = job.retrying.load(std::sync::atomic::Ordering::Relaxed);
                let status = if retry > 0 {
                    format!("网络不稳定，重试 {retry}/3    ·    已下载 {percent}%")
                } else if bytes >= *total {
                    "校验安装包…".to_owned()
                } else {
                    format!(
                        "下载 {percent}%    {:.2} / {:.2} MiB   ·   {:.0} KiB/s",
                        bytes as f64 / 1048576.,
                        *total as f64 / 1048576.,
                        *speed as f64 / 1024.
                    )
                };
                if self.ui.update_status != status {
                    self.ui.update_status = status;
                    self.paint()?
                }
            }
        }
        if self.overlay.is_some()
            || self.captured
            || self.recorder.as_ref().is_some_and(record::Panel::has_work)
            || self.recycling.is_some()
            || self.down.is_some()
            || self.s.presenting
            || self.file_job.is_some()
            || self.pin_batch.is_some()
            || !self.updates.as_ref().is_some_and(|j| j.task.is_finished())
        {
            return Ok(());
        }
        self.timer(UPDATE_RESULT, 0);
        self.ui.update_percent = None;
        let job = self.updates.take().unwrap();
        let manual = job.manual;
        let download = job.progress.is_some();
        self.ui.checking = false;
        use update::ResultItem::*;
        let result = job.task.join().map_err(|_| io::Error::other("更新任务中断"))?;
        if job.cancelled.load(std::sync::atomic::Ordering::Relaxed) {
            self.ui.update_status =
                if download { "已取消下载，重新检查可续传" } else { "已取消检查" }.into();
            records::log(&self.root, &format!("用户取消更新 下载={download}"));
            if self.ui.page == Page::Settings {
                self.paint()?
            }
            return Ok(());
        }
        match result {
            Ok(Current) => {
                self.ui.update_status = format!("当前已是最新正式版  {}", env!("CARGO_PKG_VERSION"));
                if manual {
                    self.flash("已是最新版本")
                }
            }
            Ok(Found(r)) => {
                self.ui.update_status = format!("可更新到 {}  ·  {:.1} MiB", r.tag, r.size as f64 / 1048576.);
                if manual || self.s.update_notice && self.s.notified_version != r.tag && !self.s.focused() {
                    if !manual {
                        self.s.notified_version = r.tag.clone();
                        records::save(&self.root, &self.s)?;
                    }
                    let detail = if r.notes.is_empty() { String::new() } else { format!("\n\n{}\n", r.notes) };
                    if confirm(&format!(
                        "发现晾衣架 {}（{:.1} MiB）{detail}\n下载并校验安装包？",
                        r.tag,
                        r.size as f64 / 1048576.
                    )) {
                        self.ui.update_status = format!("正在下载 {}，完成后自动校验…", r.tag);
                        self.updates = Some(update::download(self.root.clone(), r));
                        self.ui.update_percent = Some(0);
                        self.ui.checking = true;
                        self.timer(UPDATE_RESULT, 400);
                        self.flash("正在下载安装器…")
                    }
                }
            }
            Ok(Downloaded(path, release)) => {
                let signer =
                    if update::signing(&path)? { "Windows 签名验证通过" } else { "未签名，请确认来源" };
                let reverting = update::older(&release.tag);
                self.ui.update_status = format!("{} 已下载，摘要校验通过 · {signer}", release.tag);
                let prompt = format!(
                    "{} 已核对 SHA-256 和版本。{signer}。\n现在安装并重启吗？\n{}",
                    release.tag,
                    if reverting {
                        "回退会影响新版设置，选择否或取消均保留当前版本。"
                    } else {
                        "是 · 正常关闭安装版，完成后重启托盘。\n否 · 本次退出时安装。取消 · 保持当前版本。"
                    }
                );

                let choice = unsafe {
                    MessageBoxW(
                        self.h,
                        wide(&prompt).as_ptr(),
                        w!("晾衣架更新"),
                        MB_YESNOCANCEL | MB_ICONINFORMATION | MB_TOPMOST,
                    )
                };
                if reverting
                    && choice == IDYES
                    && (self.s.theme > model::PIXEL_TRAIL || self.s.schedule.mode != 0 || self.s.schedule.holiday)
                {
                    self.flash("请先选回旧版主题并关闭轮换，再重新发起版本恢复");
                    return Ok(());
                }
                if choice == IDNO && !reverting {
                    if !std::env::current_exe()?.with_file_name(".clothesrack-rust").is_file() {
                        self.flash("免安装版请从发布页替换主程序");
                        return Ok(());
                    }
                    self.ui.update_status = format!("{} 将在退出时安装", release.tag);
                    self.pending_update = Some((path, release));
                    self.flash("已安排退出时安装，可在检查更新中取消");
                } else if choice == IDYES {
                    if self.unsaved_notes() {
                        self.ui.update_status = "请先保存或放弃随手记草稿，再安装更新".into();
                        self.paint()?;
                        return Ok(());
                    }
                    if self.toolbox.as_ref().is_some_and(|w| w.has_input())
                        || self.detached.iter().any(tools::Toolbox::has_input)
                    {
                        self.ui.update_status = "请先保存工具箱中的内容并关闭工具箱，再安装更新".into();
                        self.paint()?;
                        return Ok(());
                    }
                    self.save_pins();
                    if self.pins_dirty {
                        return Ok(());
                    }
                    if let Err(e) = update::validate(&path, &release) {
                        self.ui.update_status = "安装前校验失败，已停止更新".into();
                        self.paint()?;
                        return Err(e);
                    }
                    let mut command = std::process::Command::new(path);
                    if std::env::current_exe()?.with_file_name(".clothesrack-rust").is_file() {
                        command.arg("--apply-update");
                    }
                    records::log(&self.root, &format!("启动已校验更新 版本={}", release.tag));
                    if let Err(e) = command.spawn() {
                        self.ui.update_status = "安装器未启动，请检查安装目录和权限".into();
                        self.paint()?;
                        return Err(e);
                    }
                }
            }
            Err(e) => {
                self.ui.update_status = if download && e.kind() == io::ErrorKind::InvalidData {
                    "安装包校验失败，已拒绝安装"
                } else if download {
                    "下载中断，检查网络和存储后可重试续传"
                } else if e.to_string().contains("SHA-256") {
                    "发布附件未就绪，请稍后重试"
                } else {
                    "无法读取 GitHub 发布列表，请检查网络或稍后重试"
                }
                .into();
                records::log(&self.root, &format!("检查更新失败 {e}"));
                if manual {
                    let choice = unsafe {
                        MessageBoxW(
                            self.h,
                            wide(&format!(
                                "{e}\n\n是 · 重新检查最新版本\n否 · 打开原仓库正式发布页，手动下载安装器\n取消 · 返回"
                            ))
                            .as_ptr(),
                            w!("更新未完成"),
                            MB_YESNOCANCEL | MB_ICONWARNING | MB_DEFBUTTON3,
                        )
                    };
                    if choice == IDNO {
                        shell(&format!("{}/latest", update::PAGE), None);
                    } else if choice == IDYES {
                        self.check_update(true);
                    }
                }
            }
        }
        if self.ui.page == Page::Settings {
            self.paint()?
        }
        Ok(())
    }
    fn command(&mut self, index: usize) -> io::Result<()> {
        if self.s.presenting {
            return Ok(());
        }
        if index != 23 && self.recorder.as_ref().is_some_and(record::Panel::active) {
            return Ok(());
        }
        self.overlay = None;
        records::log(&self.root, &format!("快捷入口 编号={index}"));
        match index {
            1..=5 | 15 => self.capture(index)?,
            6 => self.paste()?,
            7..=10 => self.pins_command(index - 6)?,
            11 => self.open(Page::Pins)?,
            12 => self.open(Page::Settings)?,
            13 => self.open(Page::Search)?,
            14 => self.toggle()?,
            16 => self.quick_text(true)?,
            17 => self.paste_plain(true)?,
            18 => self.next_text(true)?,
            19 => self.action(Act::Find)?,
            20 => self.open_tools()?,
            21 => self.launcher()?,
            25 => self.quick_view(1)?,
            26 => self.quick_view(2)?,
            22 => self.flow_menu()?,
            23 => self.open_recorder(false)?,
            24 => {
                let row = if self.ui.page == Page::Rack { self.ui.row } else { self.s.rack().default };
                self.quick_note(None, row)?;
            }
            _ => self.open(Page::Home)?,
        }
        Ok(())
    }
    fn display_menu(&mut self) -> io::Result<()> {
        let devices = displays();
        let labels: Vec<_> = devices
            .iter()
            .enumerate()
            .map(|(i, (_, r))| format!("显示器 {}   {} × {}   ({}, {})", i + 1, r.w, r.h, r.x, r.y))
            .collect();
        let mut opts = vec![(1, "跟随鼠标所在屏幕", self.s.preferred_display.is_empty())];
        for (i, (id, _)) in devices.iter().enumerate() {
            opts.push((10 + i as u32, labels[i].as_str(), id == &self.s.preferred_display))
        }
        opts.push((0, "", false));
        opts.push((2, "逐屏设置上沿响应…", false));
        opts.push((3, "逐屏位置和预览…", !self.s.displays.is_empty()));
        match popup(self.h, &opts) {
            1 => self.s.preferred_display.clear(),
            2 => {
                let choices: Vec<_> = devices
                    .iter()
                    .enumerate()
                    .map(|(i, (id, _))| (i as u32 + 1, labels[i].as_str(), !self.s.disabled_displays.contains(id)))
                    .collect();
                let n = popup(self.h, &choices);
                if n == 0 {
                    return Ok(());
                }
                let id = devices[n as usize - 1].0.clone();
                if !self.s.disabled_displays.remove(&id) {
                    self.s.disabled_displays.insert(id);
                }
            }
            3 => {
                let choices = devices
                    .iter()
                    .enumerate()
                    .map(|(i, (id, _))| (i as u32 + 1, labels[i].as_str(), self.s.displays.contains_key(id)))
                    .collect::<Vec<_>>();
                let Some(idx) = popup(self.h, &choices).checked_sub(1) else { return Ok(()) };
                let id = devices[idx as usize].0.clone();
                let mut pref = self.s.displays.get(&id).cloned().unwrap_or(model::DisplayView {
                    top: 0,
                    anchor: self.s.preview_anchor,
                    percent: self.s.preview,
                });
                let options = [format!("距屏幕上沿  {} px…", pref.top), format!("预览占屏  {}%…", pref.percent)];
                match popup(
                    self.h,
                    &[
                        (1, &options[0], false),
                        (2, &options[1], false),
                        (0, "", false),
                        (3, "屏幕居中", pref.anchor == 0),
                        (4, "鼠标附近", pref.anchor == 1),
                        (5, "挂架下方", pref.anchor == 2),
                        (6, "屏幕侧边", pref.anchor == 3),
                        (7, "智能避让", pref.anchor == 4),
                        (0, "", false),
                        (8, "清除该屏独立设置", false),
                    ],
                ) {
                    1 => {
                        if let Some(n) = ask_number("距屏幕上沿（0～160 逻辑像素）", pref.top, 0, 160) {
                            pref.top = n
                        } else {
                            return Ok(());
                        }
                    }
                    2 => {
                        if let Some(n) = ask_number("大图占屏上限（30～95%）", pref.percent, 30, 95) {
                            pref.percent = n
                        } else {
                            return Ok(());
                        }
                    }
                    n @ 3..=7 => pref.anchor = n as usize - 3,
                    8 => {
                        self.s.displays.remove(&id);
                        self.invalidate_undo();
                        return self.change();
                    }
                    _ => return Ok(()),
                }
                self.s.displays.insert(id, pref);
            }
            n @ 10.. => self.s.preferred_display = devices[(n - 10) as usize].0.clone(),
            _ => return Ok(()),
        }
        self.invalidate_undo();
        self.edge = None;
        self.change()?;
        self.flash("已保存显示器偏好");
        Ok(())
    }
    fn pins_command(&mut self, n: usize) -> io::Result<()> {
        let scene = self.s.rack().id;
        let visible = self
            .pins
            .iter()
            .any(|p| p.scene == scene && p.group == self.group && unsafe { IsWindowVisible(p.hwnd) != 0 });
        if (1..=3).contains(&n) {
            self.pending_visibility(n == 1 || n == 3 && !visible)
        }
        for p in &mut self.pins {
            if p.scene != scene || p.group != self.group || p.preview {
                continue;
            }
            match n {
                1 => p.visible(true),
                2 => p.visible(false),
                3 => {
                    if visible {
                        p.visible(false)
                    } else {
                        p.visible(true)
                    }
                }
                4 => p.pass(false),
                _ => {}
            }
        }
        if n == 5 {
            if let Some(p) = self.last_pin.get(&(scene, self.group)) {
                self.pin_capacity(&p.img, self.group, Some(p.hwnd), p.memory_pixels() > p.img.pixels().len())?
            }
            if let Some(mut pin) = self.last_pin.remove(&(scene, self.group)) {
                pin.snapshot = None;
                pin.pass(false);
                pin.visible(true);
                self.pins.push(pin)
            } else {
                self.flash("当前组没有最近关闭的贴图")
            }
        }
        self.dirty_pins();
        Ok(())
    }
    fn select_group(&mut self, n: usize) -> io::Result<()> {
        if n >= self.s.rack().groups.len() {
            return Ok(());
        }
        self.invalidate_undo();
        self.s.rack_mut().active_group = Some(n);
        self.save()?;
        self.group = n;
        self.switch_pins();
        records::log(&self.root, &format!("切换贴图组 场景={} 组={}", self.s.scene, n));
        Ok(())
    }
    /// 只移动当前场景与组的可见固定贴图。平铺按单元格等比适配，不修改源图。
    fn arrange_pins(&mut self, mode: usize) -> io::Result<()> {
        if self.pin_batch.is_some() {
            return Ok(());
        }
        let scene = self.s.rack().id;
        let group = self.group;
        let (work, k) = monitor(true);
        let ids: Vec<_> = self
            .pins
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                (p.scene == scene
                    && p.group == group
                    && !p.preview
                    && (mode == 33 || !p.position_locked)
                    && unsafe { IsWindowVisible(p.hwnd) != 0 })
                .then_some(i)
            })
            .collect();
        if ids.is_empty() {
            self.flash("当前组没有可见的固定贴图");
            return Ok(());
        }
        let count = ids.len() as i32;
        let cols = (((count as f32 * work.w as f32 / work.h as f32).sqrt().ceil() as i32).clamp(1, count))
            .min((work.w / 72).max(1));
        let rows = (count + cols - 1) / cols;
        let (cw, ch) = (work.w / cols, work.h / rows);
        if mode == 30 && (cw < 68 || ch < 52) {
            self.flash("当前屏幕空间不足，请先分组");
            return Ok(());
        }
        let bounds: Vec<_> = ids.iter().map(|&i| pos(self.pins[i].hwnd)).collect();
        let left = bounds.iter().map(|a| a.x).min().unwrap();
        let top = bounds.iter().map(|a| a.y).min().unwrap();
        let right = bounds.iter().map(|a| a.x + a.w).max().unwrap();
        let bottom = bounds.iter().map(|a| a.y + a.h).max().unwrap();
        for (n, i) in ids.into_iter().enumerate() {
            let p = &mut self.pins[i];
            let a = bounds[n];
            match mode {
                31 => move_to(p.hwnd, left, a.y),
                32 => move_to(p.hwnd, a.x, top),
                33 => p.visible(false),
                34 => move_to(p.hwnd, right - a.w, a.y),
                35 => move_to(p.hwnd, a.x, bottom - a.h),
                _ => {
                    p.tile(cw, ch, k)?;
                    let b = pos(p.hwnd);
                    let x = work.x + n as i32 % cols * cw + (cw - b.w) / 2;
                    let y = work.y + n as i32 / cols * ch + (ch - b.h) / 2;
                    move_to(p.hwnd, x, y)
                }
            }
        }
        records::log(&self.root, &format!("贴图排列 操作={mode} 组={group} 数量={count}"));
        self.dirty_pins();
        if mode == 33 {
            self.flash("已收纳，管理贴图中可显示当前组")
        }
        Ok(())
    }
    fn manage_pins(&mut self) -> io::Result<()> {
        let scene = self.s.rack();
        let names: Vec<_> = scene
            .groups
            .iter()
            .enumerate()
            .map(|(i, g)| {
                format!(
                    "{}    ·    {} 张",
                    g,
                    self.pins.iter().filter(|p| p.scene == scene.id && p.group == i && !p.preview).count()
                )
            })
            .collect();
        let mut opts: Vec<_> =
            names.iter().enumerate().map(|(i, n)| (i as u32 + 10, n.as_str(), i == self.group)).collect();
        opts.extend([
            (0, "", false),
            (6, "新建贴图组…", false),
            (7, "重命名当前组…", false),
            (8, "删除当前组…", false),
            (0, "", false),
            (1, "显示当前组", false),
            (2, "隐藏当前组", false),
            (3, "切换可见性", false),
            (4, "解除鼠标穿透", false),
            (5, "恢复刚关闭的贴图", false),
            (0, "", false),
            (30, "平铺当前组 · 保持比例", false),
            (31, "左对齐当前组", false),
            (34, "右对齐当前组", false),
            (32, "顶部对齐当前组", false),
            (35, "底部对齐当前组", false),
            (33, "一键收纳当前组", false),
        ]);
        let cmd = popup(self.h, &opts) as usize;
        let count = scene.groups.len();
        match cmd {
            1..=5 => return self.pins_command(cmd),
            30..=35 => return self.arrange_pins(cmd),
            6 | 7 => {
                let idx = if cmd == 6 { count } else { self.group };
                if idx >= 8 {
                    self.flash("每个场景最多 8 个贴图组");
                    return Ok(());
                }
                let default = scene.groups.get(idx).cloned().unwrap_or_else(|| format!("贴图组 {}", idx + 1));
                let Some(name) = input("贴图组名称（最多 16 个字）", &default, false) else { return Ok(()) };
                if !self.s.rack_mut().group_name(idx, &name) {
                    self.flash("组名无效或重复");
                    return Ok(());
                }
                self.invalidate_undo();
                self.select_group(idx)?
            }
            8 if count > 1 => {
                let id = scene.id;
                let i = self.group;
                if !confirm("删除当前贴图组及组内贴图？请先另存需要保留的图片。") {
                    return Ok(());
                }
                self.invalidate_undo();
                self.s.rack_mut().groups.remove(i);
                self.s.rack_mut().active_group = Some(0);
                self.save()?;
                self.deferred_pins.retain(|p| p.scene != id || p.group != i);
                for p in self.deferred_pins.iter_mut().filter(|p| p.scene == id && p.group > i) {
                    p.group -= 1
                }
                // 删除组时只丢弃该组，保留其他组的最近关闭记录并同步重排编号。
                self.last_pin = std::mem::take(&mut self.last_pin)
                    .into_iter()
                    .filter_map(|((scene, g), mut p)| {
                        if scene == id && g == i {
                            return None;
                        }
                        if scene == id && g > i {
                            p.group -= 1
                        }
                        Some(((scene, p.group), p))
                    })
                    .collect();
                self.pins.retain(|p| p.scene != id || p.group != i);
                for p in &mut self.pins {
                    if p.scene == id && p.group > i {
                        p.group -= 1
                    }
                }
                self.group = 0;
                self.switch_pins()
            }
            8 => self.flash("至少保留一个贴图组"),
            10.. => self.select_group(cmd - 10)?,
            _ => {}
        }
        Ok(())
    }
    fn pin_menu(pin: &Pin) -> io::Result<HMENU> {
        let menu = unsafe { CreatePopupMenu() };
        if menu.is_null() {
            return Err(io::Error::last_os_error());
        }
        let sep = (0, "", false);
        append_commands(
            menu,
            &[
                (1, "复制贴图\tCtrl+C", false),
                (3, "标注\t空格", false),
                (4, "另存为…\tCtrl+S", false),
                (30, "识别二维码\tQ", false),
            ],
        );
        if pin.gif.is_none() && pin.document.is_none() && !pin.mini {
            append_commands(
                menu,
                &[(31, if pin.text_active() { "退出选字    Y" } else { "直接选字    Y" }, pin.text_active())],
            );
            if pin.words.is_some() {
                append_commands(menu, &[(32, "复制为表格", false)]);
                if let Some(text) = pin.selected_words() {
                    append_commands(
                        menu,
                        &[
                            (33, "复制选中文字    Ctrl+C", false),
                            (34, "翻译选中文字…", false),
                            (35, "在晾衣架中搜索", false),
                        ],
                    );
                    if model::web(text.trim()) {
                        append_commands(menu, &[(36, "复制网址", false)])
                    }
                    if desk::color_value(text.trim()).is_some() {
                        append_commands(menu, &[(36, "复制颜色值", false)])
                    }
                    if text.chars().filter(char::is_ascii_digit).count() >= 7
                        && text.chars().all(|c| c.is_ascii_digit() || " -+()".contains(c))
                    {
                        append_commands(menu, &[(36, "复制电话号码", false)])
                    }
                }
            }
        }
        if pin.label.is_some() {
            append_commands(menu, &[(2, "复制原文\tCtrl+Shift+C", false)])
        }
        append_commands(
            menu,
            &[
                sep,
                (29, "锁定位置\tL", pin.position_locked),
                (7, "鼠标穿透\tP", pin.through),
                (8, if pin.preview { "固定到桌面" } else { "缩略图" }, pin.mini),
                (19, "适应窗口", false),
            ],
        );
        append_group(
            menu,
            "缩放与透明度",
            &[
                (25, "放大\t+", false),
                (26, "缩小\t−", false),
                (18, "平滑缩放\tS", pin.smooth),
                sep,
                (27, "增加不透明度\tCtrl++", false),
                (28, "降低不透明度\tCtrl+−", false),
            ],
        )?;
        append_group(
            menu,
            "旋转与翻转",
            &[
                (5, "顺时针旋转\t1", false),
                (23, "逆时针旋转\t2", false),
                (6, "水平翻转\t3", false),
                (24, "垂直翻转\t4", false),
                (22, "恢复原状\t0", false),
            ],
        )?;
        let mut more = vec![
            (14, "复制色值\tC", false),
            (11, "从剪贴板替换\tCtrl+V", false),
            (13, "快速保存\tCtrl+Shift+S", false),
            (12, "打印…\tCtrl+P", false),
        ];
        if matches!(pin.item, Some(Item::Image(_))) {
            more.extend([sep, (20, "打开原图", false), (21, "打开所在位置", false)])
        }
        append_group(menu, "更多操作", &more)?;
        append_commands(
            menu,
            &[
                sep,
                (10, "移到贴图组…", false),
                (17, "挂回原杆", false),
                sep,
                (15, "隐藏\tEsc", false),
                (9, "关闭贴图", false),
                (16, "销毁贴图\tShift+Esc", false),
            ],
        );
        Ok(menu)
    }
    fn pin_action(&mut self, i: usize, mut a: Act) -> io::Result<()> {
        if a == Act::PinMenu {
            let p = &self.pins[i];
            a = match show_menu(p.hwnd, Self::pin_menu(p)?) {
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
                13 => Act::Quick,
                14 => Act::PinColor,
                15 => Act::Hide,
                16 => Act::Destroy,
                17 => Act::Hang,
                18 => Act::Tool(1),
                19 => Act::Tool(2),
                20 => Act::Tool(3),
                21 => Act::Tool(4),
                22 => Act::Reset,
                23 => Act::Number(1),
                24 => Act::Number(3),
                25 => Act::Tool(6),
                26 => Act::Tool(5),
                27 => Act::Tool(8),
                28 => Act::Tool(7),
                29 => Act::LockPosition,
                30 => Act::Qr,
                31 => Act::Ocr,
                n @ 32..=36 => Act::Tool(n as usize),
                _ => Act::None,
            };
        }
        if self.pins[i].pending_size.is_some()
            && !matches!(a, Act::None | Act::Hide | Act::Close | Act::Destroy | Act::Tool(3 | 4))
        {
            return self.original_preview(i, a);
        }
        if a == Act::Ocr {
            if !self.pins[i].text_active() && self.pins.iter().any(|p| p.scanning.is_some()) {
                self.flash("已有贴图在识别，请稍候");
                return Ok(());
            }
            self.pins[i].scan_words()?;
            records::log(&self.root, &format!("贴图选字 开启={}", self.pins[i].text_active()));
            return Ok(());
        }
        if let Act::Tool(n @ 32..=36) = a {
            let p = &self.pins[i];
            let Some(text) = (if n == 32 { p.words.as_ref().map(|v| v.text.clone()) } else { p.selected_words() })
            else {
                return Ok(());
            };
            if n == 34 {
                return self.send_text(121, text, None);
            }
            if n == 35 {
                self.open(Page::Search)?;
                self.ui.query = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect();
                self.ui.refresh(&self.s);
                return self.paint();
            }
            let out = if n == 36
                && text.chars().filter(char::is_ascii_digit).count() >= 7
                && text.chars().all(|c| c.is_ascii_digit() || " +-()".contains(c))
            {
                text.chars().filter(|c| c.is_ascii_digit() || *c == '+').collect()
            } else {
                text
            };
            let ok = copy_text(self.h, &out);
            self.notice_copy(ok, false);
            return Ok(());
        }
        let pin = &mut self.pins[i];
        let was_preview = pin.preview;
        let mut used = None;
        match a {
            Act::Qr => {
                let pixels = pin.img.qr_pixels();
                return self.start_qr(move || Ok(pixels));
            }
            Act::Hide => {
                if pin.preview {
                    self.pins.remove(i);
                } else {
                    pin.visible(false)
                }
            }
            Act::Destroy => {
                let p = self.pins.remove(i);
                self.last_pin.remove(&(p.scene, p.group));
            }
            Act::Hang => {
                let row = self.s.rack().default;
                let item = match pin.item.clone() {
                    Some(it) if self.s.rack().locate(&it).is_some() => it,
                    Some(it @ Item::Image(_)) if Path::new(it.path()).is_file() => it,
                    _ => {
                        let path = records::save_picture(&self.root, &pin.img)?;
                        self.s.collect(path.clone(), true, false);
                        Item::Image(path)
                    }
                };
                let target = if let Some((r, _)) = self.s.rack().locate(&item) {
                    r
                } else if self.s.rack_mut().place(item, row, usize::MAX) {
                    row
                } else {
                    self.flash("目标杆已满");
                    return Ok(());
                };
                self.invalidate_undo();
                self.save()?;
                self.pins.remove(i);
                self.ui.row = target;
                self.open(Page::Rack)?
            }
            Act::Tool(1) => {
                pin.smooth = !pin.smooth;
                pin.draw(false)?
            }
            Act::Tool(2) => pin.fit(false)?,
            Act::Tool(mode @ 9..=10) => pin.actual(mode == 10)?,
            Act::Tool(mode @ 3..=4) => {
                if let Some(Item::Image(file)) = &pin.item {
                    if mode == 3 {
                        shell(file, None);
                    } else {
                        shell("explorer.exe", Some(&format!("/select,\"{file}\"")));
                    }
                }
            }
            Act::Quick => {
                quick_save(&pin.img)?;
                self.flash("已保存到图片 / 晾衣架")
            }
            Act::PinColor => {
                if let Some(color) = pin.sample {
                    let label =
                        editor::color_value(color, if unsafe { GetKeyState(16) < 0 } { 1 } else { self.s.pick_format });
                    self.notice_copy(copy_text(self.h, &label), false)
                } else {
                    self.flash("请先将指针移到图片上")
                }
            }
            Act::Close => {
                let p = self.pins.remove(i);
                p.visible(false);
                if !p.preview {
                    self.last_pin.insert((p.scene, p.group), p);
                }
            }
            Act::Copy => {
                let ok = copy_image(self.h, &pin.img, None);
                if ok {
                    used = pin.item.clone()
                }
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
                    let side = pin.side.is_some();
                    pin.fixed();
                    if side {
                        pin.fit(false)?
                    }
                    used = pin.item.clone();
                } else {
                    pin.mini = !pin.mini
                }
                pin.draw(false)?
            }
            Act::Save => {
                if let Some(dest) = choose(true, "png") {
                    pin.img.save_copy(Path::new(&dest), pin.item.as_ref().map(Item::path))?
                }
            }
            Act::Print => pin.img.print(pin.hwnd)?,
            Act::Opacity => {
                pin.pass(!pin.through);
                if pin.through {
                    self.flash("托盘 → 贴图管理 → 解除鼠标穿透")
                }
            }
            Act::LockPosition => {
                if pin.preview {
                    pin.fixed()
                }
                pin.position_locked = !pin.position_locked;
                pin.draw(false)?;
                let on = pin.position_locked;
                records::log(&self.root, &format!("贴图位置锁定={on}"));
                self.flash(if on { "位置已锁定 · 按 L 解锁" } else { "已解除位置锁定" });
            }
            Act::Reset => pin.restore_original()?,
            Act::Tool(n @ 5..=8) => pin.zoom(n == 6 || n == 8, n >= 7)?,
            Act::Number(n) => {
                let img = pin.img.rotate(n as u8)?;
                let (group, h) = (pin.group, pin.hwnd);
                self.pin_capacity(&img, group, Some(h), true)?;
                self.pins[i].apply_image(img, false)?
            }
            Act::Scene(_) => {
                let opts: Vec<_> = self
                    .s
                    .rack()
                    .groups
                    .iter()
                    .enumerate()
                    .map(|(i, s)| (i as u32 + 1, s.as_str(), i == pin.group))
                    .collect();
                let n = popup(pin.hwnd, &opts);
                if n > 0 && n as usize - 1 != pin.group {
                    let group = n as usize - 1;
                    self.pin_capacity(
                        &self.pins[i].img,
                        group,
                        Some(self.pins[i].hwnd),
                        self.pins[i].memory_pixels() > self.pins[i].img.pixels().len(),
                    )?;
                    let pin = &mut self.pins[i];
                    pin.group = group;
                    if pin.preview {
                        pin.fixed()
                    }
                    pin.visible(false);
                }
            }
            Act::Pin => {
                let hwnd = pin.hwnd;
                return self.paste_action(PasteTarget::Replace(hwnd));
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
        if was_preview {
            if let Some(it) = used {
                self.used(&it)?
            }
        }
        Ok(())
    }
    fn capture(&mut self, mode: usize) -> io::Result<()> {
        if self.s.presenting {
            return Ok(());
        }
        self.close();
        self.dismiss_shot();
        hide(self.tip);
        let (a, k) = monitor(false);
        unsafe {
            GdiFlush();
        }
        std::thread::sleep(Duration::from_millis(45));
        self.capture_source = if self.s.rack().rods.iter().any(|r| r.rule.contains("app:")) {
            window_app(unsafe { GetForegroundWindow() })
        } else {
            String::new()
        };
        let windows = candidates(a);
        self.capture_display = device(a.x, a.y);
        let (x, y) = cursor();
        // 在首帧显示前就定位光标、吸附窗口和模式，避免出现一帧左上角的放大镜。
        let mut ed = Editor::new(Canvas::capture(a)?, false);
        (ed.parents, ed.candidates) = windows.into_iter().unzip();
        ed.screen = a;
        ed.pointer_image = ed.source.pointer(a);
        ed.pointer = (x - a.x, y - a.y);
        ed.scroll_pick = mode == 15;
        ed.ruler = mode == 78;
        ed.elements = !ed.scroll_pick && mode != 5 && !ed.ruler;
        if matches!(mode, 2 | 4) {
            ed.area = ed.bounds()
        }
        if mode == 3 {
            ed.recall(self.s.last_regions.get(&self.capture_display).copied())
        }
        if mode == 4 {
            ed.white = true;
            ed.tool = 5
        }
        if mode == 5 {
            ed.lens = true;
            ed.pick_only = true
        }
        self.show_editor(ed, a, k)?;
        if self.s.draft_enabled && mode == 1 {
            let prior =
                self.root.join("selected-draft.png").exists() || self.root.join("selected-draft.next.png").exists();
            self.draft_active = !prior;
            if prior {
                self.flash("保留了上次草稿，本次不会覆盖。请到截图设置中恢复。")
            }
        }
        Ok(())
    }
    /// 在打开前验证整个工程，损坏文件不会替换当前页面。
    fn open_project(&mut self) -> io::Result<()> {
        let Some(path) = choose(false, "rackshot") else { return Ok(()) };
        let (a, k) = monitor(false);
        let editor = Editor::open_project(Path::new(&path), a.w, a.h)?;
        records::log(&self.root, &format!("载入可编辑工程 尺寸={:?}", editor.current_size()));
        self.close();
        self.show_editor(editor, a, k)
    }
    fn edit(&mut self, img: Canvas, existing: bool) -> io::Result<()> {
        self.close();
        let (a, k) = monitor(false);
        let editor = if existing { Editor::existing(img, a.w, a.h)? } else { Editor::new(img, false) };
        self.show_editor(editor, a, k)
    }
    fn show_editor(&mut self, mut editor: Editor, a: Area, k: f32) -> io::Result<()> {
        topmost(self.h, true)?;
        editor.configure(&self.s);
        self.dismiss_shot();
        self.editor_dpi = k;
        self.ed = Some(editor);
        self.area = a;
        self.ui.page = Page::Editor;
        self.dpi = 1.;
        self.read_cancelled = true;
        self.discard_qr = true;
        self.captured = true;
        self.timer(PULSE, 0);
        if self.ed.as_ref().is_some_and(|e| e.elements && e.area.w == 0) {
            self.timer(SNAP, 55)
        }
        self.paint()?;
        show(self.h, true);
        Ok(())
    }
    fn history(&mut self, direction: i32) -> io::Result<()> {
        self.discard_selection = true;
        let Some(current) = &mut self.ed else { return Ok(()) };
        if current.drawn() || current.busy() || current.editing && (current.dirty() || self.history.is_none()) {
            current.flash = "请先完成当前编辑或撤销标注".into();
            return self.paint();
        }
        let items: Vec<_> = self.s.images.iter().filter(|p| self.s.screenshots.contains(*p)).collect();
        let mut index = self.history.as_ref().map_or(-1, |(_, i)| *i as i32);
        loop {
            index += direction;
            if index < 0 {
                if let Some((screen, _)) = self.history.take() {
                    self.ed = Some(screen)
                }
                return self.paint();
            }
            let Some(file) = items.get(index as usize) else {
                current.flash = "没有更早的截图".into();
                return self.paint();
            };
            if let Ok(img) = Canvas::load(file, 32768) {
                let mut ed = Editor::existing(img, self.area.w, self.area.h)?;
                ed.configure(&self.s);
                ed.history_path = Some((*file).clone());
                ed.history_label = format!("截图历史  {}/{}    逗号向前 · 句号返回", index + 1, items.len());
                let previous = self.ed.replace(ed).unwrap();
                if let Some((_, pos)) = &mut self.history {
                    *pos = index as usize
                } else {
                    self.history = Some((previous, index as usize))
                }
                return self.paint();
            }
        }
    }
    /// 外部图片创建可编辑副本。只替换当前场景挂件，旧文件、其他场景与旧篮子记录不动。
    fn finish_file(&mut self) -> io::Result<()> {
        let Some(file) = self.edit_file.clone() else { return Ok(()) };
        let ed = self.ed.as_ref().unwrap();
        if !ed.dirty() {
            self.close();
            return Ok(());
        }
        let image = ed.export()?;
        let replacement = records::save_picture(&self.root, &image)?;
        let old = Item::Image(file);
        let new = Item::Image(replacement.clone());
        self.remember(self.s.clone());
        if let Some((row, i)) = self.s.rack().locate(&old) {
            self.s.rack_mut().rods[row].items[i] = new.clone();
            for entry in &mut self.s.rack_mut().temporary {
                if entry.item == old {
                    entry.item = new.clone()
                }
            }
            for lock in &mut self.s.rack_mut().locked {
                if *lock == old {
                    *lock = new.clone()
                }
            }
        }
        self.s.collect(replacement.clone(), true, false);
        if let Err(e) = self.save() {
            let _ = fs::remove_file(replacement);
            return Err(e);
        }
        self.close();
        self.flash("修改已保存为副本，原图保留");
        Ok(())
    }
    fn close_editor(&mut self) -> io::Result<()> {
        if self.ed.as_ref().is_some_and(|e| e.busy()) {
            self.down = None;
            release_mouse();
            self.ed.as_mut().unwrap().cancel_drag();
            return self.paint();
        }
        if self.ed.as_ref().is_some_and(|e| e.previewing()) {
            self.down = None;
            release_mouse();
            return self.edit_action(Act::Close);
        }
        if let Some((s, selection, _)) = &mut self.long {
            // 从标注返回原拼接会话，不重采集，也不丢弃回退记录。
            if self.ed.as_ref().is_some_and(|e| e.dirty()) && !confirm("放弃本次标注，回到已拼好的长截图？")
            {
                return Ok(());
            }
            let (work, k) = screen(selection.x, selection.y, s.stopped);
            let (area, hidden, dpi) = dock_scroll(work, *selection, k);
            self.area = area;
            self.dpi = dpi;
            if hidden && !s.stopped {
                s.stop("空间不足，可保存已拼部分")
            }
            if self.ed.as_ref().is_some_and(|ed| ed.save_style(&mut self.s)) {
                records::save(&self.root, &self.s)?;
            }
            self.ed = None;
            self.frame = None;
            self.ui.page = Page::Long;
            self.ui.hot = Act::None;
            self.frame_pending = false;
            self.scroll_collapsed = false;
            self.show_scroll_frame()?;
            self.down = None;
            release_mouse();
            self.paint()?;
            show(self.h, false);
            return Ok(());
        }
        if self.ed.as_ref().is_some_and(|e| !e.batch.is_empty() && e.dirty())
            && !confirm("结束批注并放弃本次编辑？已导出的图片副本会保留。")
        {
            return Ok(());
        }
        if self.ed.as_ref().is_some_and(|e| !e.parts.is_empty()) && !confirm("退出会放弃保留的多个选区，确认退出？")
        {
            return Ok(());
        }
        if self.draft_recovered && !confirm("关闭将丢弃这份恢复的截图。确认已另存或不再需要吗？")
        {
            return Ok(());
        }
        if self.edit_file.is_some() && self.ed.as_ref().is_some_and(|e| e.dirty()) {
            match unsafe {
                MessageBoxW(
                    self.h,
                    w!("是否保存修改？选择“是”会另存为新图片，原件保留。"),
                    w!("保存更改"),
                    MB_YESNOCANCEL | MB_ICONQUESTION | MB_DEFBUTTON3 | MB_TOPMOST,
                )
            } {
                IDYES => return self.finish_file(),
                IDNO => {}
                _ => return Ok(()),
            }
        }
        self.close();
        Ok(())
    }

    fn mark_styles(&mut self) -> io::Result<()> {
        let mut menu = vec![(1, "保存当前标注样式…", false), (2, "移除样式…", false)];
        menu.extend(
            self.s.mark_presets.iter().enumerate().map(|(i, (title, _))| (10 + i as u32, title.as_str(), false)),
        );
        let Some(ed) = &mut self.ed else { return Ok(()) };
        match popup(self.h, &menu) {
            1 => {
                let Some(name) = input("输入样式名称", "", false) else { return Ok(()) };
                let name = name.trim();
                if name.is_empty() || name.chars().count() > 24 {
                    return Err(io::Error::other("样式名称应为 1 至 24 个字"));
                }
                let style = ed.style_preset();
                if let Some(old) = self.s.mark_presets.iter_mut().find(|v| v.0 == name) {
                    if !confirm("同名样式已存在，确定替换？") {
                        return Ok(());
                    }
                    old.1 = style
                } else {
                    if self.s.mark_presets.len() >= 12 {
                        return Err(io::Error::other("最多保存 12 种样式"));
                    }
                    self.s.mark_presets.push((name.into(), style))
                }
            }
            2 => {
                if self.s.mark_presets.is_empty() {
                    self.flash("还没有保存过样式");
                    return Ok(());
                }
                let n = content_menu(self.h, &menu[2..]);
                if n < 10 {
                    return Ok(());
                }
                self.s.mark_presets.remove(n as usize - 10);
            }
            n if n >= 10 => {
                ed.apply_preset(self.s.mark_presets[n as usize - 10].1);
                return self.paint();
            }
            _ => return Ok(()),
        }
        self.save()?;
        records::log(&self.root, &format!("更新常用标注样式 数量={}", self.s.mark_presets.len()));
        self.paint()
    }
    fn editor_help(&mut self) -> io::Result<()> {
        let body=lang::label("拖动框选截图，滚轮切换吸附范围，Tab 切换整窗。\nC 复制颜色，Shift+C 复制 RGB，Q 扫码，Y 提字，Shift+Y 转表格。\nL 滚动长截图，首帧可选方向。F7 暂停，F8 完成。\n\n选择工具下 Ctrl+单击多选，Ctrl+拖动框选整批标注。\nCtrl+G 编组，Ctrl+Shift+G 取消编组，右键对齐。\nCtrl+[ / ] 上下移动图层，加 Shift 移到最底部或最顶部。\n使用画笔等工具可直接在已有标注上绘制。\nCtrl+D 复制选中标注，Ctrl+Z 撤销，Ctrl+Y 重做。\nCtrl+Shift+E 保存可编辑工程，F3 贴图，Esc 返回。");
        unsafe {
            MessageBoxW(
                self.h,
                wide(&body).as_ptr(),
                wide(&lang::label("截图快捷键")).as_ptr(),
                MB_OK | MB_ICONINFORMATION,
            );
        }
        self.paint()
    }
    /// 一个入口处理双击和右键属性，不触发截图完成。
    fn mark_menu(&mut self, double: bool) -> io::Result<()> {
        let text = self.ed.as_ref().and_then(Editor::selected_text).is_some();
        if double && text {
            return self.edit_action(Act::Edit);
        }
        self.paint()?;
        let mut opts = vec![(1, "加粗", false), (2, "减细", false), (3, "复制一份", false), (4, "删除", false)];
        if text {
            opts.extend([(5, "修改文字", false), (6, "旋转文字", false)])
        }
        opts.extend([
            (0, "", false),
            (10, "上移一层    Ctrl+]", false),
            (11, "下移一层    Ctrl+[", false),
            (12, "置于顶层    Ctrl+Shift+]", false),
            (13, "置于底层    Ctrl+Shift+[", false),
            (26, "常用标注样式…", false),
        ]);
        if self.ed.as_ref().is_some_and(Editor::multi) {
            opts.extend([
                (14, "编组    Ctrl+G", false),
                (15, "取消编组    Ctrl+Shift+G", false),
                (16, "左对齐", false),
                (17, "右对齐", false),
                (18, "顶对齐", false),
                (19, "底对齐", false),
                (20, "水平居中", false),
                (21, "垂直居中", false),
            ]);
        }
        match popup(self.h, &opts) {
            n @ 10..=21 => {
                self.ed.as_mut().unwrap().layers(n as usize - 10);
                self.paint()
            }
            26 => self.mark_styles(),
            n @ 1..=2 => {
                self.ed.as_mut().unwrap().width(if n == 1 { 1 } else { -1 });
                self.paint()
            }
            3 => self.edit_action(Act::Tool(11)),
            4 => self.edit_action(Act::Delete),
            5 => self.edit_action(Act::Edit),
            6 => self.edit_action(Act::RotateText),
            _ => Ok(()),
        }
    }
    fn customize_tools(&mut self) -> io::Result<()> {
        // 拖动排序后再打开自定义菜单，沿用尚未写盘的工具顺序。
        let mut order = self.ed.as_ref().map_or(&self.s.toolbar, |e| &e.bar_order).clone();
        loop {
            let mut labels: Vec<_> = order
                .iter()
                .enumerate()
                .map(|(i, &n)| (n + 1, format!("{}    {}", i + 1, editor::BAR_NAMES[n]), true))
                .collect();
            labels.extend(
                editor::BAR_NAMES
                    .iter()
                    .enumerate()
                    .filter(|(n, _)| !order.contains(n))
                    .map(|(n, label)| (n + 1, format!("添加    {label}"), false)),
            );
            let mut options: Vec<_> = labels.iter().map(|(n, label, on)| (*n as u32, label.as_str(), *on)).collect();
            options.extend([(0, "", false), (90, "恢复默认顺序", false), (91, "保存并关闭", false)]);
            let choice = popup(self.h, &options);
            match choice {
                0 => return Ok(()),
                90 => order = model::default_toolbar(),
                91 => break,
                n => {
                    let id = n as usize - 1;
                    if let Some(i) = order.iter().position(|&v| v == id) {
                        let mut actions = vec![(1, "移到最前", false), (2, "向前移", false), (3, "向后移", false)];
                        if !matches!(id, 0 | 7) {
                            actions.push((4, "隐藏到更多", false))
                        }
                        match popup(self.h, &actions) {
                            1 => {
                                order.remove(i);
                                order.insert(0, id)
                            }
                            2 if i > 0 => order.swap(i, i - 1),
                            3 if i + 1 < order.len() => order.swap(i, i + 1),
                            4 => {
                                order.remove(i);
                            }
                            _ => {}
                        }
                    } else if id < editor::BAR_NAMES.len() {
                        order.push(id)
                    }
                }
            }
        }
        self.s.toolbar_customized = order != model::default_toolbar();
        self.s.toolbar = order;
        self.invalidate_undo();
        self.save()?;
        if let Some(ed) = &mut self.ed {
            ed.bar_order = self.s.toolbar.clone();
            ed.bar_position = None;
        }
        self.paint()
    }
    fn edit_action(&mut self, a: Act) -> io::Result<()> {
        let Some(ed) = &mut self.ed else { return Ok(()) };
        if ed.previewing() {
            match a {
                Act::Effect(mode) => ed.preview_effect(mode)?,
                Act::Apply => ed.finish_preview(true)?,
                Act::Close => ed.finish_preview(false)?,
                Act::Reset => ed.adjust_preview(0),
                _ => {}
            }
            return self.paint();
        }
        if ed.busy() && a != Act::Close {
            return Ok(());
        }
        if a == Act::Eyedropper {
            ed.eyedropper = !ed.eyedropper;
            if ed.eyedropper {
                ed.lens = false;
            }
            return self.paint();
        }
        if a != Act::None {
            ed.eyedropper = false;
        }
        if !matches!(a, Act::UndoMark | Act::RedoMark | Act::Close | Act::Width(_)) {
            ed.finish_line();
        }
        if !ed.parts.is_empty() {
            if matches!(a, Act::Save | Act::Copy | Act::Print | Act::Pin | Act::Quick | Act::Tool(9)) {
                ed.combine(true)?;
            } else if matches!(a,Act::Scroll|Act::History(_)|Act::Tool(1..=3|5..=8|13|15)|Act::Reset) {
                self.flash("请先按 U 合并多个选区");
                return Ok(());
            }
        }
        match a {
            Act::Ocr => return self.run_selection_ocr(0),
            Act::Table => return self.run_selection_ocr(1),
            Act::Cover => return self.run_selection_ocr(2),
            Act::Review => return self.run_selection_ocr(3),
            Act::NextRegion => ed.next_region()?,
            Act::Combine(v) => ed.combine(v)?,
            Act::Qr => {
                if ed.area.w < 1 || ed.area.h < 1 {
                    self.flash("请先框选二维码");
                    return Ok(());
                }
                let pixels = ed.export()?.qr_pixels();
                return self.start_qr(move || Ok(pixels));
            }
            Act::History(delta) => return self.history(delta),
            Act::Finish => return self.finish_file(),
            Act::Quick => {
                if ed.area.w > 0 && ed.area.h > 0 {
                    quick_save(&ed.export()?)?;
                    ed.flash = "已快速保存到图片 / 晾衣架".into()
                }
            }
            Act::Size => {
                let preset = popup(
                    self.h,
                    &[
                        (1, "320 × 240", false),
                        (2, "640 × 480", false),
                        (3, "800 × 600", false),
                        (4, "1280 × 720", false),
                        (5, "1920 × 1080", false),
                        (6, "自定义选区…", false),
                        (7, "全屏 / 全图    Ctrl+A", false),
                        (0, "", false),
                        (8, "裁成 1∶1", false),
                        (9, "裁成 4∶3", false),
                        (10, "裁成 16∶9", false),
                        (11, "裁成 9∶16", false),
                    ],
                );
                if (1..=5).contains(&preset) {
                    let (w, h) = [(320, 240), (640, 480), (800, 600), (1280, 720), (1920, 1080)][preset as usize - 1];
                    ed.preset(w, h)
                }
                if preset == 6 {
                    if let Some((w, h)) = ask_size(ed.area.w, ed.area.h) {
                        ed.preset(w, h)
                    }
                }
                if (8..=11).contains(&preset) {
                    let (w, h) = [(1, 1), (4, 3), (16, 9), (9, 16)][preset as usize - 8];
                    ed.aspect(w, h)
                }
                if preset == 7 {
                    ed.select_all()
                }
            }
            Act::More => {
                let mut options = vec![
                    (20, "识别选区二维码    Q", false),
                    (21, "提取选区文字    Y", false),
                    (38, "截图翻译…", false),
                    (22, "识别表格    Shift+Y", false),
                    (23, "自动遮挡疑似敏感行    Shift+M", false),
                    (37, "检查敏感信息并逐行复核…", false),
                    (0, "", false),
                    (36, "将选区发送到工具…", false),
                    (28, "矩形放大镜", ed.tool == 17),
                    (29, "椭圆放大镜", ed.tool == 18),
                    (30, "聚光灯", ed.tool == 19),
                    (31, "美化背景…", false),
                    (32, "添加文字水印…", false),
                    (33, "保存可编辑工程…    Ctrl+Shift+E", false),
                    (34, "回看编辑步骤…    Ctrl+H", false),
                    (19, "自定义工具栏…", false),
                    (73, "常用标注样式…", false),
                    (74, "截图快捷键    F1", false),
                    (0, "", false),
                ];
                if !ed.batch.is_empty() {
                    options.insert(0, (35, "批量输出标注副本…    Ctrl+Enter", false));
                }
                if !ed.editing {
                    options.push((24, "保留此区，继续框选    J", false));
                    if !ed.parts.is_empty() {
                        options.extend([
                            (25, "竖向合并选区    U", false),
                            (26, "横向合并选区    Shift+U", false),
                            (27, "清除保留的选区", false),
                        ])
                    }
                }
                let visible =
                    ed.visible_tools(self.area.w, ed.toolbar_scale(self.area.w, self.area.h, self.editor_dpi));
                for (i, &label) in editor::BAR_NAMES.iter().enumerate() {
                    if i != 32 && !visible.contains(&i) && !(ed.editing && i == 29 && visible.contains(&21)) {
                        options.push((40 + i as u32, label, editor::bar_action(i, ed.editing) == Act::Mark(ed.tool)))
                    }
                }
                options.extend([
                    (6, "逆时针旋转 90°", false),
                    (8, "垂直翻转", false),
                    (9, "旋转选中文字    Ctrl+R", false),
                ]);
                if ed.file_mode {
                    options.push((13, "保存副本并完成    Ctrl+S", false));
                    options.push((14, "复制图片    Ctrl+Shift+C", false))
                }
                if !ed.editing {
                    if self.history.is_none() {
                        options.push((15, "上一张截图    ,", false));
                    }
                    options.push((16, "显示指针    `", ed.show_pointer))
                }
                if self.history.is_some() {
                    options.extend([(15, "上一张截图    ,", false), (17, "下一张截图    .", false)])
                }
                let editing = ed.editing;
                let choice = popup(self.h, &options);
                if choice == 73 {
                    return self.mark_styles();
                }
                if choice == 74 {
                    return self.editor_help();
                }
                if (40..=72).contains(&choice) {
                    ed.temporary_tool = Some(choice as usize - 40)
                }
                if choice == 27 {
                    ed.parts.clear();
                    return self.paint();
                }
                if choice == 19 {
                    return self.customize_tools();
                }
                return self.edit_action(match choice {
                    n @ 1..=8 => Act::Tool(n as usize),
                    9 => Act::RotateText,
                    10 => Act::Reset,
                    11 => Act::Quick,
                    12 => Act::Print,
                    13 => Act::Finish,
                    14 => Act::Tool(9),
                    15 => Act::History(1),
                    16 => Act::Tool(10),
                    17 => Act::History(-1),
                    18 => Act::Size,
                    20 => Act::Qr,
                    21 => Act::Ocr,
                    22 => Act::Table,
                    23 => Act::Cover,
                    37 => Act::Review,
                    38 => Act::Translate,
                    24 => Act::NextRegion,
                    25 | 26 => Act::Combine(choice == 25),
                    n @ 28..=30 => Act::Mark(n as usize - 11),
                    n @ 31..=35 => Act::Tool(n as usize - 18),
                    36 => Act::SendTool,
                    n @ 40..=72 => editor::bar_action(n as usize - 40, editing),
                    _ => Act::None,
                });
            }
            Act::SendTool | Act::Translate => {
                if ed.area.w < 1 || ed.area.h < 1 || !ed.parts.is_empty() {
                    self.flash("请先框选一处或合并多个选区");
                    return Ok(());
                }
                let choices = [
                    (2, "图片工具 · 缩放与旋转", false),
                    (74, "图片转 Base64", false),
                    (3, "提取选区文字", false),
                    (120, "识别表格 · 校对与导出 Excel", false),
                    (121, "截图翻译 · 本机提字与对照", false),
                    (119, "工具组合", false),
                    (4, "识别选区二维码", false),
                ];
                let choice = if a == Act::Translate { 121 } else { popup(self.h, &choices) };
                match choice {
                    3 => return self.edit_action(Act::Ocr),
                    4 => return self.edit_action(Act::Qr),
                    2 | 74 | 119..=121 => {
                        if !ed.batch.is_empty() || ed.pin_edit || self.long.is_some() {
                            self.flash("请先完成贴图、长图或多图批注");
                            return Ok(());
                        }
                        let (w, h) = ed.current_size();
                        if i64::from(w) * i64::from(h) > 24_000_000 {
                            return Err(io::Error::other("请缩小选区至 2400 万像素内"));
                        }
                        let bytes = ed.export()?.png()?;
                        if choice == 74 && bytes.len() > 2_950_000 {
                            self.flash("图片过大，请先缩小后重试");
                            return Ok(());
                        }
                        let note = "将合成后的选区送入工具箱并结束本次编辑？如需继续编辑标注，请先保存工程。";
                        if ed.dirty() && !confirm(note) {
                            return Ok(());
                        }
                        if self.send_crop(choice as usize, bytes)? {
                            self.close()
                        } else {
                            show(self.h, true);
                            self.flash("未替换工具中的内容，已保留截图")
                        }
                        return Ok(());
                    }
                    _ => return Ok(()),
                }
            }
            Act::Tool(13..=15 | 17) if ed.area.w < 1 || ed.area.h < 1 => ed.flash = "请先选择区域".into(),
            Act::Tool(13) if ed.white => ed.flash = "请先退出白板模式".into(),
            Act::Tool(13) => {
                let choices = [(1, "晴空蓝", false), (2, "暖杏粉", false), (3, "深海蓝", false), (4, "雾面灰", false)];
                if let Some(n) = popup(self.h, &choices).checked_sub(1) {
                    ed.beautify(n as usize)?
                }
            }
            Act::Tool(14) => {
                let choices = [(1, "右下角 · 白色", false), (2, "右下角 · 深色", false), (3, "居中 · 白色", false)];
                let Some(n) = popup(self.h, &choices).checked_sub(1) else { return Ok(()) };
                if let Some(text) = input("水印文字 · 可选中后移动和编辑", &date(now()), false) {
                    ed.signature(&text, n as usize)?
                }
            }
            Act::Tool(15) => {
                let warning = concat!(
                    "工程会保留所选区域遮挡前的底图、标注和插图，其他人可还原内容。",
                    "只分享脱敏结果请另存 PNG。仍保存工程吗？"
                );
                if confirm(warning) {
                    if let Some(path) = choose(true, "rackshot") {
                        let path = Path::new(&path);
                        if !path.extension().is_some_and(|v| v.eq_ignore_ascii_case("rackshot")) {
                            return Err(io::Error::other("请选择 .rackshot 文件名"));
                        }
                        let bytes = ed.project_bytes()?;
                        tools::save_bytes(path, &bytes)?;
                        records::log(&self.root, &format!("手动保存可编辑工程 字节={}", bytes.len()));
                        ed.flash = "工程已保存 · 可在工具箱重新打开".into();
                    }
                }
            }
            Act::Tool(16) => ed.timeline(self.h),
            Act::Tool(17) if !ed.batch.is_empty() => {
                let stamp = ed.stamp()?;
                let paths = ed.batch.clone();
                let caution = "请逐张核对遮挡效果再分享。";
                if confirm(&format!("将当前标注按相对位置应用到 {} 张完整原图，另存为 PNG。{caution}", paths.len()))
                {
                    return self.start_files(paths, files::Task::Stamp(stamp));
                }
            }
            Act::Tool(1) => ed.preview_effect(5)?,
            Act::Tool(2) => ed.preview_effect(8)?,
            Act::Tool(3) => {
                let (w, h) = ed.current_size();
                if let Some((x, y)) = ask_size(w, h) {
                    ed.transform(4, x, y)?
                }
            }
            Act::Tool(4) => {
                if let Some(path) = choose(false, "") {
                    ed.insert(Canvas::load(&path, 32768)?)
                }
            }
            Act::Tool(n @ 5..=8) => ed.transform(n - 5, 0, 0)?,
            Act::Tool(9) => {
                let img = ed.export()?;
                self.notice_copy(copy_image(self.h, &img, None), true)
            }
            Act::Tool(10) => {
                if ed.pointer_image.is_some() && !ed.editing {
                    ed.show_pointer = !ed.show_pointer
                }
            }
            Act::RotateText => ed.rotate_label(),
            Act::Reset => ed.transform(14, 0, 0)?,
            Act::Mark(10) => ed.whiteboard(),
            Act::Edit => {
                if let Some(text) = ed.selected_text() {
                    if let Some(value) = input("编辑标注文字 · Ctrl+Enter 确认", text, true) {
                        ed.edit_label(value)
                    }
                }
            }
            Act::Tool(11) => ed.duplicate(),
            Act::Tool(12) => {
                ed.deselect();
            }
            Act::Delete => {
                ed.remove_selected();
            }
            Act::Print => {
                if ed.area.w > 0 && ed.area.h > 0 {
                    ed.export()?.print(self.h)?
                }
            }
            Act::Mark(i) => ed.choose(i),
            Act::Ink => {
                if let Some(col) = pick_ink(self.h, ed.ink(), &ed.recent) {
                    ed.custom_color(col)
                }
            }
            Act::Recent(_) => {
                if ed.recent.is_empty() {
                    ed.flash = "点 + 选择自定义颜色".into()
                } else {
                    let labels: Vec<_> = ed.recent.iter().map(|&c| editor::color_value(c, 0)).collect();
                    let items: Vec<_> = labels
                        .iter()
                        .enumerate()
                        .map(|(i, v)| (i as u32 + 1, v.as_str(), ed.recent[i] == ed.ink()))
                        .collect();
                    if let Some(&c) = popup(self.h, &items).checked_sub(1).and_then(|i| ed.recent.get(i as usize)) {
                        ed.custom_color(c)
                    }
                }
            }
            Act::Color(i) => ed.recolor(i),
            Act::Width(step) => ed.width(step),
            Act::Stroke => ed.cycle_stroke(),
            Act::Bold => ed.toggle_bold(),
            Act::UndoMark => ed.undo(),
            Act::RedoMark => ed.redo(),
            Act::Close => return self.close_editor(),
            Act::Scroll if !ed.editing && !ed.drawn() && (ed.area.w == 0 || ed.area.h == 0) => {
                ed.scroll_pick = true;
                ed.elements = false;
                ed.tool = 0;
                ed.flash.clear();
            }
            Act::Scroll if ed.drawn() || ed.editing => ed.flash = "长截图需要未标注的屏幕选区".into(),
            Act::Scroll => {
                ed.scroll_pick = false;
                let r = ed.area.shifted(self.area.x, self.area.y);
                if r.w < 32 || r.h < 64 || r.w as i64 * r.h as i64 > 15_000_000 {
                    ed.flash = "请调整选区，最小 32 × 64，最大 1500 万像素".into()
                } else {
                    let m = self.area;
                    let (bar, hidden, k) = dock_scroll(m, r, screen(m.x, m.y, false).1);
                    if hidden {
                        ed.flash = "请缩小选区，为长图预览留出侧边或上下空间，再按 L".into();
                        ed.guide = true;
                        return self.paint();
                    }
                    let stitch = Stitch::start(&ed.source.crop(ed.area)?);
                    hide(self.h);
                    hide(self.tip);
                    let t = scroll_window(r);
                    if t.is_null() {
                        ed.flash = "请在同一个窗口内框选滚动内容，再按 L".into();
                        ed.guide = true;
                        self.paint()?;
                        show(self.h, true);
                        return Ok(());
                    }
                    for (id, key) in [(5, 27), (6, 119), (7, 118)] {
                        if unsafe { RegisterHotKey(self.h, id, MOD_NOREPEAT, key) } == 0 {
                            records::log(&self.root, &format!("长截图快捷键冲突 编号={id}"));
                        }
                    }
                    self.timer(INFO, 0);
                    self.frame_pending = false;
                    self.scroll_start = Instant::now();
                    self.scroll_target = pos(t);
                    self.recovery = None;
                    self.timer(RECOVER, 0);
                    if self.draft_active {
                        self.clear_draft()?;
                    }
                    self.ed = None;
                    self.long = Some((stitch, r, t));
                    self.ui.page = Page::Long;
                    self.ui.hot = Act::None;
                    self.area = bar;
                    self.dpi = k;
                    self.frame = None;
                    self.ui.hits.clear();
                    transfer::target(Page::Long, 0, 1., 0, 0, self.s.spacing(), false);
                    records::log(&self.root, &format!("开始区域长截图 宽={} 高={}", r.w, r.h));
                    if let Err(e) = self.show_scroll_frame().and_then(|_| self.paint()) {
                        self.close();
                        return Err(e);
                    }
                    show(self.h, false);
                    self.timer(SNIP, 175);
                    return Ok(());
                }
            }
            Act::Copy | Act::Pin | Act::Save => {
                if ed.area.w < 1 || ed.area.h < 1 {
                    return Ok(());
                }
                let img = ed.export()?;
                let region = ed.region();
                let existing = region.is_none();
                if a == Act::Save {
                    if let Some(dest) = choose(true, "png") {
                        let source = self.edit_file.as_deref().or(ed.history_path.as_deref()).or_else(|| {
                            self.saved_pin
                                .and_then(|h| self.pins.iter().find(|p| p.hwnd == h))
                                .and_then(|p| p.item.as_ref().map(Item::path))
                        });
                        img.save_copy(Path::new(&dest), source)?;
                        ed.flash = "副本已保存".into();
                        if let Some(r) = region {
                            self.s.last_regions.insert(self.capture_display.clone(), r);
                            self.save()?
                        }
                    }
                } else {
                    let pin = self.saved_pin;
                    if a == Act::Pin || pin.is_some() {
                        self.pin_capacity(&img, self.group, if a == Act::Pin { None } else { pin }, a != Act::Pin)?
                    }
                    if a == Act::Copy && self.draft_recovered {
                        let copied = copy_image(self.h, &img, None);
                        if copied {
                            self.close()
                        }
                        self.notice_copy(copied, true);
                        return Ok(());
                    }
                    if a == Act::Pin || existing {
                        self.close()
                    }
                    if a == Act::Pin {
                        self.pin(img, None, None, false)?;
                        if let Some(r) = region {
                            self.s.last_regions.insert(self.capture_display.clone(), r);
                            self.save()?
                        }
                        return Ok(());
                    }
                    if let Some(pin) = pin.and_then(|h| self.pins.iter_mut().find(|p| p.hwnd == h)) {
                        pin.apply_image(img, false)?;
                        self.dirty_pins();
                        return Ok(());
                    }
                    if existing {
                        self.notice_copy(copy_image(self.h, &img, None), true);
                        return Ok(());
                    }
                    if let Some(r) = region {
                        self.s.last_regions.insert(self.capture_display.clone(), r);
                    }
                    return self.fresh(img, false);
                }
            }
            _ => {}
        }
        self.paint()
    }
    /// 复用鼠标穿透的浮窗，仅绘制选区外的像素。框内保持完全透明，滚轮交给底下的应用。
    fn show_scroll_frame(&self) -> io::Result<()> {
        let Some((s, r, _)) = &self.long else { return Ok(()) };
        if s.stopped || self.ui.page != Page::Long {
            hide(self.tip);
            return Ok(());
        }
        let (monitor, _) = screen(r.x, r.y, false);
        let frame = scroll_frame(monitor, *r)?;
        frame.present(self.tip, monitor.x, monitor.y, 255)?;
        show(self.tip, false);
        Ok(())
    }
    /// 停止时保留已拼好的像素。无论哪个显示器断开，都将保存和取消入口放回可见区域。
    fn stop_long(&mut self, message: &'static str) -> io::Result<()> {
        let Some((s, r, _)) = &mut self.long else { return Ok(()) };
        s.stop(message);
        self.scroll_auto = false;
        self.scroll_collapsed = false;
        hide(self.tip);
        records::log(&self.root, &format!("长截图已停止 原因={message}"));
        let (work, k) = screen(r.x, r.y, true);
        let (mut bar, _, dpi) = scroll_bar(work, *r, k);
        self.timer(AUTO_SCROLL, 0);
        bar.y = bar.y.clamp(work.y, (work.y + work.h - bar.h).max(work.y));
        self.area = bar;
        self.dpi = dpi;
        self.timer(SNIP, 0);
        self.paint()?;
        show(self.h, false);
        Ok(())
    }
    fn choose_speed(&mut self) -> io::Result<()> {
        let speed = self.s.scroll_speed;
        let n = popup(self.h, &[(1, "慢速", speed == 0), (2, "标准", speed == 1), (3, "快速", speed == 2)]);
        if n > 0 {
            self.s.scroll_speed = n as usize - 1;
            self.invalidate_undo();
            self.save()?;
            if self.scroll_auto {
                self.timer(AUTO_SCROLL, [820, 560, 360][self.s.scroll_speed])
            }
            self.paint()?;
        }
        Ok(())
    }
    /// 每次只向框内的原窗口发送一次滚轮。目标改变、匹配失败或页面到底立即停下。
    fn auto_scroll(&mut self) -> io::Result<()> {
        if !self.scroll_auto || self.ui.page != Page::Long {
            self.timer(AUTO_SCROLL, 0);
            return Ok(());
        }
        let Some((s, r, target)) = &mut self.long else { return Ok(()) };
        if self.scroll_drag.is_some() {
            return Ok(());
        }
        if s.paused
            || s.stopped
            || s.unmatched
            || self.scroll_idle >= 3
            || target.is_null()
            || scroll_window(*r) != *target
            || pos(*target) != self.scroll_target
        {
            if self.scroll_idle >= 3 && !s.unmatched {
                s.status = "已停止滚动 · 请检查末尾";
            }
            self.scroll_auto = false;
            self.timer(AUTO_SCROLL, 0);
            return self.paint();
        }
        let center = POINT { x: r.x + r.w / 2, y: r.y + r.h / 2 };
        let hwnd = unsafe { WindowFromPoint(center) };
        let point = ((center.y as u16 as u32) << 16 | center.x as u16 as u32) as isize;
        let ok = unsafe {
            let mut class = [0u16; 96];
            let n = GetClassNameW(hwnd, class.as_mut_ptr(), 96).max(0) as usize;
            let name = String::from_utf16_lossy(&class[..n]).to_ascii_lowercase();
            // 标准多行编辑框固定推进两行，避免系统滚轮设置为整页时失去拼接所需的重叠。
            let (message, w, l) = if (name == "edit" || name.starts_with("richedit"))
                && GetWindowLongPtrW(hwnd, GWL_STYLE) as i32 & ES_MULTILINE != 0
            {
                let step = if s.reverse() { -2isize } else { 2 };
                (
                    windows_sys::Win32::UI::Controls::EM_LINESCROLL,
                    if s.horizontal() { (step * 4) as usize } else { 0 },
                    if s.horizontal() { 0 } else { step },
                )
            } else {
                let delta = if s.reverse() == s.horizontal() { -120i16 } else { 120 };
                (if s.horizontal() { WM_MOUSEHWHEEL } else { WM_MOUSEWHEEL }, (delta as u16 as usize) << 16, point)
            };
            !hwnd.is_null()
                && GetAncestor(hwnd, GA_ROOT) == *target
                && SendMessageTimeoutW(hwnd, message, w, l, SMTO_ABORTIFHUNG | SMTO_BLOCK, 100, null_mut()) != 0
        };
        if !ok {
            s.status = "自动滚动不可用，请手动滚动";
            self.scroll_auto = false;
            self.timer(AUTO_SCROLL, 0);
            self.paint()?
        } else {
            self.scroll_idle += 1
        }
        Ok(())
    }
    fn resize_scroll(&mut self, fold: bool, delta: f32) -> io::Result<()> {
        let Some((s, r, _)) = &self.long else { return Ok(()) };
        if fold {
            self.scroll_collapsed = !self.scroll_collapsed
        }
        let (m, k) = screen(r.x, r.y, s.stopped);
        self.scroll_scale = (self.scroll_scale + delta).clamp(0.75, 1.6);
        let (mut bar, hidden, scale) = dock_scroll(m, *r, k * self.scroll_scale);
        if hidden && !s.stopped {
            return Ok(());
        }
        if self.scroll_collapsed {
            bar.h = (84. * scale).ceil() as i32;
        }
        let (m, _) = screen(bar.x, bar.y, false);
        let x = self.area.x.clamp(m.x, (m.x + m.w - bar.w).max(m.x));
        let y = self.area.y.clamp(m.y, (m.y + m.h - bar.h).max(m.y));
        if s.stopped || x + bar.w <= r.x || y + bar.h <= r.y || x >= r.x + r.w || y >= r.y + r.h {
            bar.x = x;
            bar.y = y;
        }
        self.area = bar;
        self.dpi = scale;
        self.paint()
    }
    fn sample(&mut self) -> io::Result<()> {
        let Some((s, r, target)) = &mut self.long else { return Ok(()) };
        if s.stopped || s.paused || self.ui.page != Page::Long {
            return Ok(());
        }
        if self.scroll_start.elapsed() >= Duration::from_secs(300) {
            return self.stop_long("已到 5 分钟上限，按 F8 完成");
        }
        let current = scroll_window(*r);
        if current != *target || current.is_null() || pos(current) != self.scroll_target {
            if s.status == "窗口变化，返回原窗口继续" {
                return Ok(());
            }
            s.cancel_adjustment();
            s.unmatched = true;
            s.status = "窗口变化，返回原窗口继续";
            return self.paint();
        }
        let frame = match Canvas::capture(*r) {
            Ok(frame) => frame,
            Err(e) => {
                records::log(&self.root, &format!("长截图采集中断 {e}"));
                return self.stop_long("画面读取失败，可保存已拼部分");
            }
        };
        let frame = match s.orient(frame) {
            Ok(v) => v,
            Err(e) => {
                records::log(&self.root, &format!("长截图方向转换失败 类型={:?}", e.kind()));
                return self.stop_long("内存不足，请保存已拼接的内容");
            }
        };
        let previous = s.status;
        let previous_mismatch = s.unmatched;
        let started = Instant::now();
        let updated = s.push(&frame);
        if !updated && s.unmatched {
            s.remember_mismatch(frame)
        }
        if self.scroll_idle >= 3 && !updated && !s.unmatched && !self.scroll_auto {
            s.status = "已停止滚动 · 请检查末尾"
        }
        if previous_mismatch && !s.unmatched && !updated {
            s.status = "已回到接缝 · 可继续滚动"
        }
        if updated {
            if self.scroll_auto {
                unsafe {
                    SetTimer(self.h, AUTO_SCROLL, s.delay(self.s.scroll_speed, started.elapsed()), None);
                }
            }
            self.scroll_idle = 0;
        }
        if s.unmatched && self.scroll_auto {
            self.scroll_auto = false;
            unsafe {
                KillTimer(self.h, AUTO_SCROLL);
            }
        }
        if s.stopped {
            let status = s.status;
            return self.stop_long(status);
        }
        if updated || previous != s.status {
            self.paint()?
        }
        Ok(())
    }
    fn scroll_action(&mut self, a: Act) -> io::Result<()> {
        if a == Act::ScrollDirection {
            if let Some((s, _, _)) = self.long.as_mut().filter(|(s, _, _)| s.at_start()) {
                self.scroll_auto = false;
                unsafe {
                    KillTimer(self.h, AUTO_SCROLL);
                }
                let n = popup(
                    self.h,
                    &[
                        (1, "向下滚动", s.direction == 0),
                        (2, "向上滚动", s.direction == 1),
                        (3, "向右滚动", s.direction == 2),
                        (4, "向左滚动", s.direction == 3),
                    ],
                );
                if n > 0 {
                    s.set_direction(n as usize - 1)?;
                    self.scroll_idle = 0;
                    self.timer(SNIP, 175);
                    records::log(&self.root, &format!("长截图选择方向 选项={n}"));
                }
            }
            return self.paint();
        }
        if self.long.as_ref().is_some_and(|(s, _, _)| s.manual.is_some()) || a == Act::JoinEdit {
            self.scroll_auto = false;
            self.timer(AUTO_SCROLL, 0);
            self.timer(SNIP, 0);
            if let Some((s, _, _)) = &mut self.long {
                match a {
                    Act::JoinEdit if s.manual.is_none() => s.adjust(0),
                    Act::JoinEdit => {
                        let dy = s.manual.unwrap_or_default();
                        let ok = s.apply_adjustment();
                        records::log(&self.root, &format!("手动接缝 位移={dy} 采用={ok}"));
                    }
                    Act::JoinShift(0) | Act::Close => s.cancel_adjustment(),
                    Act::JoinShift(delta) => s.adjust(delta),
                    _ => return Ok(()),
                }
            }
            return self.paint();
        }
        if a == Act::Auto {
            if let Some((s, _, t)) = &mut self.long {
                if t.is_null() || s.stopped {
                    return Ok(());
                }
                if s.paused {
                    s.pause();
                    self.timer(SNIP, 175)
                }
                self.scroll_auto = !self.scroll_auto;
                self.scroll_idle = 0;
                self.timer(AUTO_SCROLL, if self.scroll_auto { [820, 560, 360][self.s.scroll_speed] } else { 0 });
                records::log(&self.root, &format!("自动滚动 开启={} 速度={}", self.scroll_auto, self.s.scroll_speed));
                return self.paint();
            }
        }
        if a == Act::Trim {
            self.scroll_auto = false;
            self.timer(AUTO_SCROLL, 0);
            self.timer(SNIP, 0);
            let Some((s, _, _)) = &mut self.long else { return Ok(()) };
            if !s.stopped && !s.paused {
                s.pause()
            }
            let height = s.height() as i32;
            let horizontal = s.horizontal();
            self.paint()?;
            let Some(top) = ask_number(
                if horizontal {
                    "左侧去掉像素，裁剪后结束拼接"
                } else {
                    "顶部去掉像素，裁剪后结束拼接"
                },
                0,
                0,
                height - 1,
            ) else {
                return Ok(());
            };
            let Some(bottom) =
                ask_number(if horizontal { "右侧去掉像素" } else { "底部去掉像素" }, 0, 0, height - top - 1)
            else {
                return Ok(());
            };
            if top + bottom > 0 && confirm(&format!("保留 {} 像素并结束拼接？", height - top - bottom)) {
                if let Some((s, _, _)) = &mut self.long {
                    s.trim(top as usize, bottom as usize);
                }
                hide(self.tip);
                self.paint()?
            }
            return Ok(());
        }
        if a == Act::Speed {
            return self.choose_speed();
        }
        if a == Act::Collapse {
            return self.resize_scroll(true, 0.);
        }
        if a == Act::Close {
            let recover =
                self.long.as_ref().is_some_and(|(s, _, target)| s.frames > 1 && (!s.stopped || !target.is_null()));
            if recover {
                let (s, r, _) = self.long.take().unwrap();
                self.recovery = Some((s, r));
                // 释放本轮临时快捷键，保留拼接内容 60 秒，避免常驻整张长图。
                unsafe {
                    for id in 5..=7 {
                        UnregisterHotKey(self.h, id);
                    }
                }
                self.timer(SNIP, 0);
                hide(self.tip);
                self.timer(RECOVER, 60000);
            }
            self.close();
            if recover {
                self.flash("60 秒内可从托盘找回刚取消的长图")
            }
            return Ok(());
        }
        if !matches!(a, Act::None | Act::Toolbar | Act::ScrollDrag) {
            self.scroll_auto = false;
            self.timer(AUTO_SCROLL, 0)
        }
        if matches!(a, Act::Pause | Act::UndoMark | Act::Save | Act::Edit) {
            if a == Act::Pause && self.long.as_ref().is_some_and(|(s, _, _)| s.stopped) {
                return Ok(());
            }
            if (a == Act::Pause || a == Act::Save || a == Act::Edit)
                && self.long.as_ref().is_some_and(|(s, _, target)| !s.paused && !s.stopped && !target.is_null())
            {
                self.sample()?
            }
            let Some((s, r, _)) = &mut self.long else { return Ok(()) };
            if a == Act::UndoMark && !s.back() {
                return Ok(());
            }
            if a == Act::Pause || !s.paused && !s.stopped {
                s.pause()
            }
            let running = !s.paused && !s.stopped;
            let selection = *r;
            let output = if matches!(a, Act::Save | Act::Edit) { Some(s.output()?) } else { None };
            self.timer(SNIP, 0);
            self.paint()?;
            show(self.h, false);
            if running {
                self.timer(SNIP, 175)
            }
            if let Some(output) = output {
                if a == Act::Save {
                    if let Some(path) = choose(true, "png") {
                        output.save_copy(Path::new(&path), None)?;
                        if let Some((s, _, _)) = &mut self.long {
                            s.status = "已另存 · 可继续或完成"
                        }
                        self.paint()?
                    }
                } else {
                    let (screen, k) = screen(selection.x, selection.y, false);
                    self.editor_dpi = k;
                    let region = [selection.x - screen.x, selection.y - screen.y, selection.w, selection.h];
                    let mut editor = Editor::existing(output, screen.w, screen.h)?;
                    hide(self.tip);
                    editor.configure(&self.s);
                    editor.set_capture_region(region);
                    self.ed = Some(editor);
                    self.frame = None;
                    self.ui.hot = Act::None;
                    self.area = screen;
                    self.dpi = 1.;
                    self.discard_qr = true;
                    self.captured = true;
                    self.read_cancelled = true;
                    self.ui.page = Page::Editor;
                    self.timer(PULSE, 0);
                    self.paint()?;
                    show(self.h, true);
                }
            }
            return Ok(());
        }
        if a == Act::Copy {
            self.sample()?;
            let Some((s, r, _)) = &self.long else { return Ok(()) };
            if (s.unmatched || s.frames == 1 && !s.paused) && !confirm("最后一屏未能确认拼接。只保存已匹配的部分吗？")
            {
                return Ok(());
            }
            let output = s.output()?;
            let (screen, _) = screen(r.x, r.y, false);
            if self.capture_display == device(r.x, r.y)
                && screen.hit(r.x, r.y)
                && screen.hit(r.x + r.w - 1, r.y + r.h - 1)
            {
                self.s.last_regions.insert(self.capture_display.clone(), [r.x - screen.x, r.y - screen.y, r.w, r.h]);
            }
            self.fresh(output, false)?
        }
        Ok(())
    }
    fn key(&mut self, k: usize) -> io::Result<()> {
        self.cancel_copy();
        if self.quick_key(k, pressed(18))? {
            return Ok(());
        }
        if let Some(n) = self.ui.tour {
            return match k {
                27 => self.action(Act::DismissGuide),
                37 => self.action(Act::Tour(n.saturating_sub(1))),
                13 | 39 if n < 3 => self.action(Act::Tour(n + 1)),
                13 | 39 => self.action(Act::DismissGuide),
                _ => Ok(()),
            };
        }
        if self.ui.studio.is_some() {
            return match k {
                27 => self.studio_action(0),
                13 => self.studio_action(13),
                _ => Ok(()),
            };
        }
        if self.ui.line_edit.is_some() {
            return match k {
                27 => self.action(Act::LineChoice(51)),
                13 => self.action(Act::LineChoice(52)),
                _ => Ok(()),
            };
        }
        if self.ui.visual_edit.is_some() {
            return match k {
                27 => self.action(Act::VisualChoice(31)),
                13 => self.action(Act::VisualChoice(32)),
                _ => Ok(()),
            };
        }
        if self.ui.retention_edit.is_some() {
            return if k == 27 { self.edit_retention(Act::CancelRetention) } else { Ok(()) };
        }
        if self.ui.file_progress.is_some() {
            if k == 27 {
                return self.action(Act::CancelFiles);
            }
            return Ok(());
        }
        if self.ui.comparison.is_some() {
            return self.compare_action(match k {
                27 => 8,
                187 | 107 => 6,
                189 | 109 => 4,
                48 => 5,
                49..=52 => k - 49,
                68 => 12,
                _ => return Ok(()),
            });
        }
        if k == 27 && self.ui.page == Page::Rack && matches!(self.down, Some((Act::Card(..) | Act::Clip(..), ..))) {
            self.end_drag();
            return self.paint();
        }
        if let Some(ed) = self.ed.as_mut().filter(|ed| ed.tool_drag.is_some()) {
            if k == 27 {
                ed.tool_drag = None;
                self.down = None;
                release_mouse();
                self.ui.hot = Act::None;
                return self.paint();
            }
            return Ok(());
        }
        if k == 27 && matches!(self.down, Some((Act::ResizePanel, ..))) {
            self.cancel_range();
            return self.paint();
        }
        if k == 27 && self.ui.row_drag.take().is_some() {
            self.down = None;
            release_mouse();
            return self.paint();
        }
        if k == 27 && matches!(self.down, Some((Act::Range(_), ..))) {
            self.cancel_range();
            return self.paint();
        }
        let ctrl = unsafe { GetKeyState(17) < 0 };
        let shift = unsafe { GetKeyState(16) < 0 };
        if self.ui.page == Page::Rack {
            if ctrl && k == 76 {
                return self.action(Act::RackPick(9));
            }
            if k == 27 && (self.ui.marquee.is_some() || !self.ui.rack_selection.is_empty()) {
                self.ui.marquee = None;
                self.ui.rack_selection.clear();
                self.down = None;
                release_mouse();
                return self.paint();
            }
            if ctrl && k == 65 {
                if self.s.rack().rods[self.ui.row].collapsed {
                    self.s.rack_mut().rods[self.ui.row].collapsed = false;
                    self.save()?
                }
                self.ui.rack_selection = self.s.rack().rods[self.ui.row].items.iter().cloned().collect();
                self.stop_hover();
                return self.paint();
            }
            if ctrl && k == 75 {
                return self.launcher();
            }
            if !self.ui.rack_selection.is_empty() {
                if ctrl && k == 67 {
                    return self.rack_action(1);
                }
                if ctrl && k == 83 {
                    return self.rack_action(8);
                }
                if ctrl && k == 71 {
                    return self.rack_action(if shift { 7 } else { 3 });
                }
                if k == 46 {
                    return self.rack_action(4);
                }
            }
        }
        if let Some(ed) = self.ed.as_mut().filter(|e| e.previewing()) {
            if matches!(k, 13 | 27) {
                self.down = None;
                release_mouse()
            }
            match k {
                13 | 27 => ed.finish_preview(k == 13)?,
                37 | 40 => ed.adjust_preview(if shift { -10 } else { -1 }),
                38 | 39 => ed.adjust_preview(if shift { 10 } else { 1 }),
                32 => ed.comparing = true,
                _ => {}
            }
            return self.paint();
        }
        if self.ui.page == Page::Themes && self.down.is_none() && !ctrl {
            match k {
                27 | 8 if self.ui.series != desk::ALL_SERIES => return self.action(Act::Series(desk::ALL_SERIES, 0)),
                33 | 34 if self.ui.series == desk::SOLAR_TERMS => {
                    return self.action(Act::Series(desk::SOLAR_TERMS, k - 33))
                }
                13 | 32
                    if matches!(
                        self.ui.hot,
                        Act::Theme(_) | Act::Series(..) | Act::FollowSeasons | Act::ThemeLink | Act::CurrentTheme
                    ) =>
                {
                    return self.action(self.ui.hot)
                }
                9 | 37..=40 => {
                    // 键盘预览沿用真实卡片顺序，不会自动保存或越过当前页。
                    let overview = self.ui.series == desk::ALL_SERIES;
                    let choices: Vec<_> = self
                        .ui
                        .hits
                        .iter()
                        .filter_map(|(_, a)| match a {
                            // Tab 可达额外入口，方向键沿下方卡片网格移动。
                            Act::Series(group, _)
                                if overview && (k == 9 || *group != 0 && *group != desk::SEASON_SERIES) =>
                            {
                                Some(*a)
                            }
                            Act::Theme(_) => Some(*a),
                            Act::FollowSeasons | Act::ThemeLink | Act::CurrentTheme
                                if k == 9 && (overview || self.ui.series == desk::SEASON_SERIES) =>
                            {
                                Some(*a)
                            }
                            _ => None,
                        })
                        .collect();
                    if !choices.is_empty() {
                        let cols = if choices.len() <= 5 { 2 } else { 4 };
                        let step = match k {
                            9 if shift => -1,
                            37 => -1,
                            38 => -cols,
                            40 => cols,
                            _ => 1,
                        };
                        let next = choices
                            .iter()
                            .position(|&a| a == self.ui.hot)
                            .map_or(if step < 0 { choices.len() - 1 } else { 0 }, |at| {
                                (at as i32 + step).rem_euclid(choices.len() as i32) as usize
                            });
                        self.ui.hot = choices[next];
                        return self.paint();
                    }
                }
                _ => (),
            }
        }
        if self.ui.page == Page::Pins && ctrl && k == 65 {
            return self.pin_panel_action(Act::PinOp(2));
        }
        if self.ui.page == Page::Settings
            && self.search_field.is_none()
            && self.ui.query.trim().is_empty()
            && self.down.is_none()
        {
            match k {
                37 | 39 if !ctrl => {
                    let tabs = desk::TAB_ORDER;
                    let at = tabs.iter().position(|&id| id == self.ui.preferences).unwrap_or(0);
                    let next = (at + if k == 37 { tabs.len() - 1 } else { 1 }) % tabs.len();
                    return self.preference_page(tabs[next]);
                }
                9 if !ctrl => {
                    let mut order = Vec::new();
                    for (r, a) in &self.ui.hits {
                        let edge = if self.s.folded { 204 - desk::SIDEBAR_FOLD } else { 204 };
                        if (135..480).contains(&r.y) && r.x >= edge && !matches!(a, Act::Range(_) | Act::ClearKey(_)) {
                            order.push(*a)
                        }
                    }
                    if !order.is_empty() {
                        let next = order
                            .iter()
                            .position(|a| *a == self.ui.setting_focus)
                            .map_or(if shift { order.len() - 1 } else { 0 }, |i| {
                                (i + if shift { order.len() - 1 } else { 1 }) % order.len()
                            });
                        self.ui.setting_focus = order[next];
                        self.ui.hot = Act::None;
                        return self.paint();
                    }
                }
                13 | 32 if self.ui.setting_focus != Act::None && !ctrl => return self.action(self.ui.setting_focus),
                _ => {}
            }
        }
        if self.ui.page == Page::Settings && !self.ui.query.trim().is_empty() {
            let last = desk::settings_matches(&self.ui.query).len().saturating_sub(1);
            match k {
                27 => return self.preference_page(self.ui.preferences),
                13 => return self.action(Act::SettingResult(self.ui.focus)),
                38 | 40 => {
                    self.ui.focus =
                        if k == 38 { self.ui.focus.saturating_sub(1) } else { (self.ui.focus + 1).min(last) };
                    self.ui.index = self.ui.focus / 7;
                    return self.paint();
                }
                _ => (),
            }
        }
        if k == 27 {
            if let Some(ed) = self.ed.as_mut().filter(|e| e.eyedropper) {
                ed.eyedropper = false;
                return self.paint();
            }
            if self.ed.is_some() {
                return self.close_editor();
            }
            if self.ui.page == Page::Long {
                return self.scroll_action(Act::Close);
            }
            self.close();
            return Ok(());
        }
        if let Some(ed) = &mut self.ed {
            if ed.ruler {
                if (ctrl && k == 67 || k == 13) && ed.measuring.is_some() {
                    let value = ed.measure_label();
                    let ok = copy_text(self.h, &value);
                    if ok {
                        self.notified = unsafe { GetClipboardSequenceNumber() };
                        self.close()
                    }
                    self.notice_copy(ok, false)
                }
                return Ok(());
            }
            // 放大镜在按住左键框选时仍会跟随光标。取色只读冻结底图，不能被拖动保护拦截。
            if !ctrl && k == 67 && !ed.comparing {
                let Some((col, value)) = ed.sampled_color(shift) else {
                    ed.flash = "请将取色点移回截图范围".into();
                    return self.paint();
                };
                let ok = copy_text(self.h, &value);
                if ok {
                    self.notified = unsafe { GetClipboardSequenceNumber() };
                } else {
                    records::log(
                        &self.root,
                        &format!("取色写入剪贴板失败 拖动={} 独立取色={}", ed.busy(), ed.pick_only),
                    );
                }
                if ed.pick_only && ok {
                    self.close();
                    self.flash(&format!("已复制到剪贴板   {value}"));
                } else {
                    if ok {
                        ed.eyedropper = false;
                    }
                    ed.picked = Some((col, value, ok));
                    self.timer(PICKED, 2200);
                    self.paint()?;
                }
                return Ok(());
            }
            if ed.busy() || ed.comparing {
                return Ok(());
            }
            if k == 112 {
                return self.editor_help();
            }
            if ctrl && (k == 71 || matches!(k, 219 | 221)) {
                ed.layers(match (k, shift) {
                    (71, true) => 5,
                    (71, false) => 4,
                    (219, true) => 3,
                    (221, true) => 2,
                    (219, false) => 1,
                    _ => 0,
                });
                return self.paint();
            }
            if !ctrl && matches!(k, 88 | 90) {
                if k == 88 {
                    ed.crosshair = !ed.crosshair
                } else {
                    ed.magnify = !ed.magnify;
                    ed.lens = false;
                }
                return self.paint();
            }
            if ctrl && k == 13 && !ed.batch.is_empty() {
                return self.edit_action(Act::Tool(17));
            }
            if ctrl && shift && k == 69 {
                return self.edit_action(Act::Tool(15));
            }
            if ctrl && k == 72 {
                return self.edit_action(Act::Tool(16));
            }
            if k == 13 && ed.finish_line() {
                return self.paint();
            }
            if k == 113 && ed.selected_text().is_some() {
                return self.edit_action(Act::Edit);
            }
            if ctrl && k == 68 {
                return self.edit_action(Act::Tool(11));
            }
            if !ctrl && matches!(k, 49 | 50 | 219 | 221) {
                ed.width(if matches!(k, 49 | 219) { -1 } else { 1 });
                return self.paint();
            }
            if k == 46 && ed.remove_selected() {
                return self.paint();
            }
            if k == 9 && !ed.editing {
                ed.elements = !ed.elements;
                ed.region_index = 0;
                self.timer(SNAP, 30);
                return self.paint();
            }
            // R 在选中控件后仍可恢复旧选区，文字识别使用独立的 Y。
            if k == 82 && !ctrl && !ed.editing {
                ed.recall(self.s.last_regions.get(&self.capture_display).copied());
                return self.paint();
            }
            if k == 192 {
                return self.edit_action(Act::Tool(10));
            }
            if matches!(k, 188 | 190) {
                return self.history(if k == 188 { 1 } else { -1 });
            }
            if ctrl && k == 82 {
                return self.edit_action(Act::RotateText);
            }
            if ctrl && k == 83 && shift {
                return self.edit_action(Act::Quick);
            }
            if ctrl && k == 83 && ed.file_mode {
                return self.edit_action(Act::Finish);
            }
            if ctrl && k == 67 && ed.file_mode {
                return self.edit_action(Act::Tool(9));
            }
            if ctrl && k == 86 {
                return self.paste_action(PasteTarget::Insert);
            }
            if ctrl && k == 79 {
                return self.edit_action(Act::Tool(4));
            }
            if !ctrl && k == 89 {
                return self.edit_action(if shift { Act::Table } else { Act::Ocr });
            }
            if !ctrl && shift && k == 77 {
                return self.edit_action(Act::Cover);
            }
            if !ctrl && k == 74 && !ed.editing {
                return self.edit_action(Act::NextRegion);
            }
            if !ctrl && k == 85 && !ed.parts.is_empty() {
                return self.edit_action(Act::Combine(!shift));
            }
            if !ctrl && k == 81 {
                return self.edit_action(Act::Qr);
            }
            if !ctrl && k == 78 && ed.area.w > 0 {
                return self.edit_action(Act::Mark(15));
            }
            if !ctrl && k == 80 {
                return self.edit_action(Act::Mark(11));
            }
            if !ctrl && k == 69 {
                return self.edit_action(Act::Mark(12));
            }
            if !ctrl && ed.area.w == 0 && matches!(k, 65 | 87 | 83 | 68) {
                ed.nudge((k == 68) as i32 - (k == 65) as i32, (k == 83) as i32 - (k == 87) as i32, false, false, true);
                return self.paint();
            }
            if (37..=40).contains(&k) && self.down.is_none() {
                ed.nudge(
                    (k == 39) as i32 - (k == 37) as i32,
                    (k == 40) as i32 - (k == 38) as i32,
                    ctrl,
                    shift,
                    unsafe { GetKeyState(18) < 0 },
                );
                return self.paint();
            }
            if ctrl && k == 65 {
                ed.select_all();
                return self.paint();
            }
            if ctrl && k == 67 && ed.pin_edit && ed.area.w > 0 && ed.area.h > 0 {
                let image = ed.export()?;
                self.notice_copy(copy_image(self.h, &image, None), true);
                return Ok(());
            }
            let a = match (ctrl, k) {
                (true, 90) if shift => Act::RedoMark,
                (true, 90) => Act::UndoMark,
                (true, 89) => Act::RedoMark,
                (true, 83) => Act::Save,
                (true, 80) => Act::Print,
                (true, 67) => Act::Copy,
                (_, 114) | (true, 84) => Act::Pin,
                (_, 76) => Act::Scroll,
                (_, 13) => {
                    if ed.file_mode {
                        Act::Finish
                    } else {
                        Act::Copy
                    }
                }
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
        if self.ui.page == Page::Long {
            return self.scroll_action(match k {
                119 => Act::Copy,
                118 => Act::Pause,
                90 if ctrl => Act::UndoMark,
                83 if ctrl => Act::Save,
                _ => Act::None,
            });
        }
        if self.ui.launcher.is_some() {
            return Ok(());
        }
        if ctrl && k == 75 && self.ui.page.is_panel() {
            return self.launcher();
        }
        if self.ui.page == Page::Home && ctrl && k == 70 {
            return self.action(Act::Find);
        }
        if self.ui.page == Page::Settings && ctrl && k == 70 {
            return self.action(Act::Query);
        }
        if matches!(self.ui.page, Page::Images | Page::Search | Page::Texts) {
            if ctrl && k == 65 {
                return self.action(Act::SelectAll);
            }
            if k == 113 && self.ui.page != Page::Images {
                return self.action(Act::EditNote(self.ui.focus));
            }
            if ctrl && k == 70 {
                return self.action(Act::Query);
            }
            if self.recycling.is_some() || self.pin_batch.is_some() {
                return Ok(());
            }
            if !self.ui.list.is_empty() {
                let cols = if self.ui.page == Page::Images { desk::GRID_COLS[self.s.basket_view] } else { 1 };
                if matches!(k, 38 | 40) || cols > 1 && matches!(k, 37 | 39) {
                    let delta = match k {
                        37 => -1,
                        39 => 1,
                        38 => -(cols as isize),
                        _ => cols as isize,
                    };
                    let i = self.ui.focus.saturating_add_signed(delta).min(self.ui.list.len() - 1);
                    let n = self.ui.page_size;
                    let start = self.ui.visible_start();
                    if i < start || i >= start + n {
                        let to = if self.ui.quick_find {
                            i / n * n
                        } else if i < start {
                            i / cols * cols
                        } else {
                            (i / cols + 1) * cols - n
                        };
                        self.ui.index = to / n;
                        self.ui.row_offset = to % n;
                    }
                    self.stop_hover();
                    self.ui.hot = Act::None;
                    if shift && !self.ui.quick_find {
                        if self.ui.anchor_item.is_none() {
                            self.ui.anchor_item = self.ui.list.get(self.ui.focus).cloned()
                        }
                        self.ui.select_item(i, true)
                    }
                    self.ui.focus = i;
                    return self.paint();
                }
                if k == 32 && !self.ui.quick_find && matches!(self.ui.list.get(self.ui.focus), Some(Item::Note(_))) {
                    return self.action(Act::NotePreview(self.ui.focus));
                }
                if k == 32 && !self.ui.quick_find {
                    return self.action(Act::Select(self.ui.focus));
                }
                if !ctrl && k == 81 {
                    if let Some(Item::Image(path)) = self.ui.list.get(self.ui.focus) {
                        return self.qr_file(path.clone());
                    }
                }
            }
            if k == 13 && !self.ui.list.is_empty() {
                return self.action(Act::Entry(self.ui.focus));
            }
            if k == 46 && self.ui.page != Page::Search {
                return self.action(Act::Delete);
            }
        }
        if ctrl && (k == 89 || k == 90 && shift) {
            return self.action(Act::Redo);
        }
        if ctrl && k == 90 {
            return self.action(Act::Undo);
        }
        Ok(())
    }
    fn stop_hover(&mut self) {
        self.timer(HOVER, 0);
        self.preview_wanted = None;
        self.pins.retain(|p| !p.preview);
    }
    /// 视图切换只改变可视范围，跨页已选项仍按列表身份保留。
    fn set_basket_view(&mut self, mode: usize) -> io::Result<()> {
        if mode >= desk::VIEW_SIZES.len() || mode == self.s.basket_view {
            return Ok(());
        }
        self.stop_hover();
        self.ui.change_view(mode);
        self.s.basket_view = mode;
        // 正常退出面板时与浏览位置合并写入，快速滚轮切换不反复序列化整个资料库。
        self.ui.view_changed = true;
        self.paint()
    }
    /// 全程以主窗逻辑坐标判定拖出，释放才复制或贴图。原挂件保持原位。
    fn end_drag(&mut self) {
        self.cancel_right = self.ui.drag_right;
        self.ui.motion = None;
        self.ui.insert_shift.clear();
        self.ui.drop = None;
        self.ui.drag_right = false;
        self.ui.left_rack = false;
        self.down = None;
        self.ui.hovered = None;
        self.ui.hot = Act::None;
        hide(self.tip);
        release_mouse();
    }
    fn drag_card(&mut self, row: usize, index: usize, x: i32, y: i32, release: bool) -> io::Result<()> {
        let Some(item) = self.s.rack().rods.get(row).and_then(|r| r.items.get(index)).cloned() else {
            self.end_drag();
            return self.paint();
        };
        let multiple = self.ui.rack_selection.contains(&item) && self.ui.rack_selection.len() > 1;
        let right = self.ui.drag_right;
        let action = if self.s.drag_out { self.s.drag_actions[usize::from(right)] } else { 3 };
        let width = (self.area.w as f32 / self.dpi).round() as i32;
        let limit = desk::drag_limit(&self.s, (self.area.h as f32 / self.dpi).floor() as i32);
        let outside = y >= limit;
        let cancel = desk::cancel_area(width, limit);
        let on_cancel = cancel.hit(x, y);
        let px = self.area.x + (x as f32 * self.dpi).round() as i32;
        let py = self.area.y + (y as f32 * self.dpi).round() as i32;
        if !release {
            if self.ui.motion.is_none() {
                self.stop_hover();
                self.timer(INFO, 0);
                self.ui.hovered = None;
            }
            if outside && action == 0 {
                // Shell 内部运行自己的消息循环，保留独立取消区直到它结束。
                let (zone, k) = screen(px, py, true);
                let strip = rect(self.area.x, self.area.y, self.area.w, (limit as f32 * self.dpi).ceil() as i32);
                let selected = if multiple { self.picked_rack() } else { vec![item.clone()] };
                self.end_drag();
                self.close();
                let mut c = Canvas::new((236. * k) as i32, (46. * k) as i32)?;
                c.scale(k);
                c.clear(0);
                c.rounded(rect(2, 2, 232, 42), 14, 0xfa27394e);
                c.text("×   拖回此处取消    Esc", rect(4, 3, 228, 39), 15, WHITE, true, true);
                let (tx, ty) = (zone.x + (zone.w - c.w) / 2, zone.y + 12);
                c.present(self.tip, tx, ty, 255)?;
                show(self.tip, false);
                let cancel = rect(tx, ty, c.w, c.h);
                let sent = match &selected[..] {
                    [Item::Image(p) | Item::File(p)] => drag_out(p, right, Some((strip, cancel))),
                    _ => {
                        let paths = if selected.iter().all(|it| matches!(it, Item::Image(_) | Item::File(_))) {
                            selected.iter().map(Item::path).collect::<Vec<_>>()
                        } else {
                            vec![]
                        };
                        transfer::drag_selection(
                            &self.text_for(&selected),
                            &paths,
                            matches!(&selected[..], [Item::Link(_)]),
                            right,
                            (strip, cancel),
                        )
                    }
                };
                hide(self.tip);
                if matches!(sent, Ok(true)) {
                    self.used_set(&selected)?
                } else {
                    self.open(Page::Rack)?
                }
                records::log(&self.root, &format!("外部拖放 右键={right} 完成={}", matches!(sent, Ok(true))));
                sent?;
                return Ok(());
            }
            self.ui.left_rack |= outside;
            let already_out = self.ui.motion.is_some_and(|(_, _, _, y)| y >= limit);
            self.ui.motion = Some((row, index, x, y));
            self.ui.drop = if right || on_cancel || self.ui.left_rack {
                None
            } else {
                self.ui.row_at(&self.s, x, y, width).map(|to| (to, x))
            };
            if outside && action != 3 {
                let (work, k) = screen(px, py, true);
                let (cw, ch) = ((184. * k) as i32, (38. * k) as i32);
                let tx = (px + 16).clamp(work.x, (work.x + work.w - cw).max(work.x));
                let ty = if py + ch + 18 < work.y + work.h { py + 16 } else { py - ch - 14 };
                if already_out && pos(self.tip).w == cw && unsafe { IsWindowVisible(self.tip) != 0 } {
                    move_to(self.tip, tx, ty)
                } else {
                    let mut c = Canvas::new(cw, ch)?;
                    c.scale(k);
                    c.clear(0);
                    c.rounded(rect(1, 1, 182, 36), 11, 0xf01c3954);
                    c.text(
                        if action == 1 { "松开贴图  ·  Esc 取消" } else { "松开复制  ·  Esc 取消" },
                        rect(3, 2, 178, 34),
                        14,
                        WHITE,
                        false,
                        true,
                    );
                    c.present(self.tip, tx, ty, 245)?;
                    show(self.tip, false);
                }
            } else {
                hide(self.tip)
            }
            if !already_out || !outside {
                self.animate()
            }
            return Ok(());
        }
        let came_back = self.ui.left_rack && !outside;
        let destination = hit(&self.ui.hits, x, y);
        self.end_drag();
        if on_cancel || came_back || right && !outside {
            return self.paint();
        }
        let items = if multiple { self.picked_rack() } else { vec![item.clone()] };
        if !outside {
            match destination {
                Act::DropTool(id) => return self.dock_items(id, items),
                Act::Go(target @ (Page::Images | Page::Texts)) => return self.unmount_set(&items, Some(target)),
                // 铅笔仍属于信封。拖到按钮边缘松手时仍走放回信封，不触发编辑。
                Act::Note => return self.unmount_set(&items, Some(Page::Texts)),
                Act::Go(Page::Tools) => return self.send_items(items),
                _ => {}
            }
        }
        if outside && multiple {
            if action == 2 {
                self.copy_rack(&items)?
            } else if action == 1 {
                if items.iter().all(|it| matches!(it, Item::Image(_))) {
                    return self.start_pin_batch(items);
                }
                let text = self.text_for(&items);
                self.pin(desk::text_pin(&text)?, Some(text), None, false)?;
                self.place_last_pin(px, py);
                self.used_set(&items)?;
                self.close()
            }
            return self.paint();
        }
        if outside {
            if let Item::Image(path) = &item {
                if matches!(action, 1 | 2) {
                    if self.file_job.is_some() {
                        self.flash("请等待当前图片处理结束");
                        return self.paint();
                    }
                    self.close();
                    records::log(&self.root, &format!("图片拖出 右键={right} 动作={action}"));
                    return self.request_photo(path, action == 1, Some((px, py)));
                }
            }
            match action {
                1 => {
                    if matches!(item, Item::File(_)) {
                        let text = item.path().to_owned();
                        self.pin(desk::text_pin(&text)?, Some(text), Some(item.clone()), false)?;
                        self.used(&item)?;
                    } else {
                        self.pin_item(item.clone(), false)?;
                    }
                    self.place_last_pin(px, py);
                    self.close();
                }
                2 => {
                    let ok = match &item {
                        Item::Image(_) => return Ok(()),
                        Item::File(path) | Item::Link(path) => copy_text(self.h, path),
                        Item::Note(_) => copy_text(self.h, item.name(&self.s)),
                    };
                    if ok {
                        self.notified = unsafe { GetClipboardSequenceNumber() };
                        self.used(&item)?;
                        self.close()
                    }
                    self.notice_copy(ok, matches!(item, Item::Image(_)));
                }
                _ => return self.paint(),
            }
            records::log(&self.root, &format!("挂件拖出 右键={right} 动作={action}"));
        } else if let Some(to) = self.ui.row_at(&self.s, x, y, width) {
            return self.move_cards(&items, to, Some(x));
        }
        self.paint()
    }
    fn mouse(&mut self, m: &MSG, x: i32, y: i32) -> io::Result<()> {
        if self.ui.retention_edit.is_some()
            || self.ui.visual_edit.is_some()
            || self.ui.line_edit.is_some()
            || self.ui.studio.is_some()
            || self.ui.tour.is_some()
        {
            let a = hit(&self.ui.hits, x, y);
            match m.message {
                WM_MOUSEMOVE if a != self.ui.hot => {
                    self.ui.hot = a;
                    self.paint()?;
                }
                WM_LBUTTONDOWN => {
                    self.down = Some((a, x, y, Instant::now()));
                    unsafe {
                        SetCapture(self.h);
                    }
                }
                WM_LBUTTONUP => {
                    release_mouse();
                    if self.down.take().is_some_and(|(start, ..)| start == a) {
                        if self.ui.visual_edit.is_some()
                            || self.ui.line_edit.is_some()
                            || self.ui.studio.is_some()
                            || self.ui.tour.is_some()
                        {
                            self.action(a)?
                        } else {
                            self.edit_retention(a)?
                        }
                    }
                }
                _ => {}
            }
            return Ok(());
        }
        if self.ui.page == Page::Themes
            && self.ui.series == desk::SOLAR_TERMS
            && self.down.is_none()
            && m.message == WM_MOUSEWHEEL
        {
            let page = usize::from(((m.wParam >> 16) as i16) < 0);
            return if page == self.ui.index { Ok(()) } else { self.action(Act::Series(desk::SOLAR_TERMS, page)) };
        }
        if self.ui.page == Page::Activity && m.message == WM_MOUSEWHEEL {
            return self.activity_action(if ((m.wParam >> 16) as i16) > 0 { 20 } else { 21 });
        }
        if self.ui.page == Page::Storage && m.message == WM_MOUSEWHEEL {
            return self.disk_action(Act::Disk(if (m.wParam >> 16) as i16 > 0 { 65 } else { 66 }));
        }
        if self.ui.page == Page::Pins && m.message == WM_MOUSEWHEEL {
            return self.pin_panel_action(Act::PinOp(if (m.wParam >> 16) as i16 > 0 { 5 } else { 6 }));
        }
        if self.ui.comparison.is_some() && self.compare_pointer(m, x, y)? {
            return Ok(());
        }
        if self.ui.file_progress.is_some()
            && matches!(m.message, WM_MOUSEWHEEL | WM_MBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP)
        {
            return Ok(());
        }
        let page = self.ui.page;
        if matches!(
            m.message,
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN | WM_RBUTTONUP | WM_MBUTTONUP | WM_MOUSEWHEEL
        ) {
            self.cancel_copy()
        }
        if m.message == WM_LBUTTONDOWN && self.search_field.is_some() {
            if self.ui.editing_number.is_some() {
                self.finish_number(true)?
            } else {
                self.search_tick()?;
                self.end_search();
                self.paint()?
            }
        }
        let a = hit(&self.ui.hits, x, y);
        if self.ui.launcher.is_some() && self.quick_mouse(m.message, a, x, y)? {
            return Ok(());
        }
        if page == Page::Search && matches!(m.message, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_RBUTTONUP) {
            self.stop_hover();
            self.ui.hot = Act::None;
        }
        if page == Page::Rack {
            let ctrl = pressed(17) || m.wParam & 8 != 0;
            let shift = pressed(16) || m.wParam & 4 != 0;
            if self.ui.marquee.is_some() {
                if let Some((_, sx, sy, _)) = self.down {
                    let r = Area::between((sx, sy), (x, y));
                    match m.message {
                        WM_MOUSEMOVE => {
                            self.ui.marquee = Some(r);
                            self.animate()
                        }
                        WM_LBUTTONUP | WM_RBUTTONDOWN => {
                            self.ui.marquee = None;
                            self.down = None;
                            release_mouse();
                            if m.message == WM_LBUTTONUP {
                                self.select_rect(r)
                            }
                            self.paint()?
                        }
                        _ => {}
                    }
                } else {
                    self.ui.marquee = None
                }
                return Ok(());
            }
            if m.message == WM_LBUTTONDOWN {
                if ctrl || shift {
                    match a {
                        Act::Card(row, i) | Act::Clip(row, i) | Act::Remove(row, i) => {
                            return self.pick_card(row, i, shift)
                        }
                        Act::None => {
                            self.stop_hover();
                            self.ui.hovered = None;
                            self.down = Some((Act::None, x, y, Instant::now()));
                            self.ui.marquee = Some(rect(x, y, 0, 0));
                            unsafe {
                                SetCapture(self.h);
                            }
                            return self.paint();
                        }
                        _ => (),
                    }
                }
                if !self.ui.rack_selection.is_empty() {
                    match a {
                        Act::None => {
                            self.ui.rack_selection.clear();
                            self.ui.anchor_item = None;
                            return self.paint();
                        }
                        Act::Card(rr, i) | Act::Clip(rr, i)
                            if !self.ui.rack_selection.contains(&self.s.rack().rods[rr].items[i]) =>
                        {
                            self.ui.rack_selection.clear()
                        }
                        _ => {}
                    }
                }
            }
            if m.message == WM_MOUSEWHEEL && self.ui.fan.is_some_and(|(r, _, _)| r.hit(x, y)) {
                self.ui.fan_page =
                    self.ui.fan_page.saturating_add_signed(if (m.wParam >> 16) as i16 > 0 { -1 } else { 1 });
                return self.paint();
            }
            if m.message == WM_RBUTTONDOWN {
                self.cancel_right = false
            }
            if m.message == WM_RBUTTONUP && std::mem::take(&mut self.cancel_right) {
                return Ok(());
            }
            if m.message == WM_RBUTTONDOWN && self.down.is_none() && matches!(a, Act::Card(..) | Act::Clip(..)) {
                self.stop_hover();
                self.ui.drag_right = true;
                self.down = Some((a, x, y, Instant::now()));
                unsafe {
                    SetCapture(self.h);
                }
                return Ok(());
            }
            if let Some((source @ (Act::Card(row, i) | Act::Clip(row, i)), sx, sy, _)) = self.down {
                let right = self.ui.drag_right;
                let release = if right { WM_RBUTTONUP } else { WM_LBUTTONUP };
                if matches!(m.message, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONUP)
                    || (self.ui.motion.is_some() && m.message == WM_RBUTTONUP && !right)
                {
                    self.end_drag();
                    return self.paint();
                }
                if m.message == WM_MOUSEMOVE || m.message == release {
                    if self.ui.motion.is_some() || (sx - x).abs() + (sy - y).abs() > 6 {
                        return self.drag_card(row, i, x, y, m.message == release);
                    }
                    if right && m.message == release {
                        self.end_drag();
                        self.cancel_right = false;
                        if a == source {
                            return self.right(a);
                        }
                        return self.paint();
                    }
                }
            }
        }
        if page == Page::Rack && self.s.rack().rods.len() > 1 {
            if let Some((Act::Row(from), _, start_y, _)) = self.down {
                if matches!(m.message, WM_MOUSEMOVE | WM_LBUTTONUP)
                    && (self.ui.row_drag.is_some() || (y - start_y).abs() >= 6)
                {
                    let target = match a {
                        Act::Row(i) => Some(i),
                        _ => None,
                    };
                    if m.message == WM_LBUTTONUP {
                        self.ui.row_drag = None;
                        self.down = None;
                        release_mouse();
                        return self.move_row(from, target.unwrap_or(from));
                    }
                    let next = Some((from, target));
                    if self.ui.row_drag != next {
                        self.ui.row_drag = next;
                        self.paint()?
                    }
                    return Ok(());
                }
            }
        }
        if !self.ui.quick_find
            && matches!(page, Page::Images | Page::Texts | Page::Search)
            && self.recycling.is_none()
            && self.pin_batch.is_none()
        {
            let cols = if page == Page::Images { desk::GRID_COLS[self.s.basket_view] } else { 1 };
            if a == Act::ScrollList && m.message == WM_LBUTTONDOWN {
                let bar = self.ui.scroll_thumb(cols);
                let grab = if (bar.y..bar.y + bar.h).contains(&y) { y - bar.y } else { bar.h / 2 };
                self.down = Some((a, grab, y, Instant::now()));
                unsafe {
                    SetCapture(self.h);
                }
            }
            if let Some((Act::ScrollList, grab, _, _)) =
                self.down.filter(|_| matches!(m.message, WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSEMOVE))
            {
                let track = (301 - self.ui.scroll_thumb(cols).h).max(1) as usize;
                let position = (y - 151 - grab).clamp(0, track as i32) as usize;
                let last = self.ui.list.len().div_ceil(cols).saturating_sub(self.ui.page_size / cols);
                let start = (last * position + track / 2) / track * cols;
                self.ui.index = start / self.ui.page_size;
                self.ui.row_offset = start % self.ui.page_size;
                self.ui.focus = start;
                self.ui.hot = Act::None;
                self.stop_hover();
                if m.message == WM_LBUTTONUP {
                    self.down = None;
                    release_mouse();
                }
                return self.paint();
            }
        }
        if page.is_panel() && !self.ui.quick_find {
            if a == Act::ResizePanel && matches!(m.message, WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONDBLCLK) {
                unsafe {
                    SetCursor(LoadCursorW(null_mut(), IDC_SIZENWSE));
                }
                if m.message == WM_LBUTTONDBLCLK {
                    self.s.panel_zoom = 0;
                    self.layout(Some([self.area.x, self.area.y]), false);
                    records::save(&self.root, &self.s)?;
                    return self.paint();
                }
                if m.message == WM_LBUTTONDOWN {
                    let (_, k) = screen(self.area.x, self.area.y, true);
                    let zoom = (self.dpi * 100. / k).round() as i32;
                    self.down = Some((a, self.s.panel_zoom, zoom, Instant::now()));
                    unsafe {
                        SetCapture(self.h);
                    }
                    return Ok(());
                }
            }
            if let Some((Act::ResizePanel, original, start, _)) = self.down {
                if m.message == WM_MOUSEMOVE {
                    unsafe {
                        SetCursor(LoadCursorW(null_mut(), IDC_SIZENWSE));
                    }
                    let (work, k) = screen(self.area.x, self.area.y, true);
                    let (mx, my) = cursor();
                    let width = if self.s.folded { 830 - desk::SIDEBAR_FOLD } else { 830 };
                    let zx = 100. * (mx - self.area.x) as f32 / (width - 15) as f32 / k;
                    let zy = 100. * (my - self.area.y) as f32 / 553. / k;
                    let next = if (zx - start as f32).abs() > (zy - start as f32).abs() { zx } else { zy };
                    let max_zoom = 100.
                        * ((work.x + work.w - self.area.x) as f32 / width as f32)
                            .min((work.y + work.h - self.area.y) as f32 / 568.)
                        / k;
                    let zoom = (next.round() as i32).clamp(75, (max_zoom.floor() as i32).clamp(75, 180));
                    if self.s.panel_zoom != zoom {
                        self.s.panel_zoom = zoom;
                        self.layout(Some([self.area.x, self.area.y]), false);
                        self.animate();
                    }
                    return Ok(());
                }
                if matches!(m.message, WM_LBUTTONUP | WM_RBUTTONUP) {
                    self.down = None;
                    release_mouse();
                    if m.message == WM_RBUTTONUP {
                        self.s.panel_zoom = original;
                        self.layout(Some([self.area.x, self.area.y]), false);
                    } else if original != self.s.panel_zoom {
                        records::save(&self.root, &self.s)?;
                        records::log(&self.root, &format!("主窗口缩放={}%", self.s.panel_zoom))
                    }
                    return self.paint();
                }
            }
        }
        if page == Page::Settings {
            let can_reset = matches!(
                a,
                Act::Switch(_)
                    | Act::Range(_)
                    | Act::Number(_)
                    | Act::Binding(_)
                    | Act::Appearance
                    | Act::Sensitive
                    | Act::Backup
                    | Act::Visual
                    | Act::PreviewMode
                    | Act::ShareGuard
                    | Act::Language
                    | Act::HomeSetup
                    | Act::Animation
                    | Act::Separator
                    | Act::IgnoreWords
                    | Act::OcrCache
                    | Act::ClipPause
                    | Act::ToolRecovery
                    | Act::Trash
                    | Act::RackFocus
                    | Act::Customize
                    | Act::ShotTime
                    | Act::ShotActions
                    | Act::SmartClip
                    | Act::Protection
                    | Act::Redact
                    | Act::HoverTime
                    | Act::HideTime
                    | Act::DragAction(_)
                    | Act::Format
                    | Act::Retention(_)
                    | Act::Speed
                    | Act::Display
                    | Act::Exclude
                    | Act::Autostart
                    | Act::EnableKeys
            );
            if m.message == WM_RBUTTONUP {
                let key = match a {
                    Act::Range(i) => Act::Number(i),
                    _ => a,
                };
                if let Some((_, _, label)) = desk::settings_matches("").into_iter().find(|v| v.1 == key) {
                    let saved = self.s.setting_favorites.iter().position(|v| v == label);
                    let mut choices = vec![(1, if saved.is_some() { "取消收藏设置" } else { "收藏设置" }, false)];
                    if can_reset {
                        choices.push((2, "恢复默认值", false))
                    }
                    let choice = popup(self.h, &choices);
                    if choice == 1 {
                        if let Some(index) = saved {
                            self.s.setting_favorites.remove(index);
                        } else if self.s.setting_favorites.len() < 32 {
                            self.s.setting_favorites.push(label.into())
                        } else {
                            self.flash("最多收藏 32 项设置");
                            return Ok(());
                        }
                        return self.change();
                    }
                    if choice != 2 {
                        return Ok(());
                    }
                }
            }
            if m.message == WM_RBUTTONUP && can_reset {
                if confirm("将此设置恢复为默认值吗？") {
                    return self.reset_setting(a);
                }
                return Ok(());
            }
            if let (WM_LBUTTONDOWN, Act::Range(i)) = (m.message, a) {
                // 滑块捕获期间第二个字段暂存原值，取消操作时恢复。
                self.down = Some((a, self.s.number(i).0, y, Instant::now()));
                unsafe {
                    SetCapture(self.h);
                }
            }
            if let Some((Act::Range(i), _, _, _)) = self.down {
                if matches!(m.message, WM_LBUTTONDOWN | WM_MOUSEMOVE | WM_LBUTTONUP) {
                    if let Some((track, _)) = self.ui.hits.iter().find(|(_, a)| *a == Act::Range(i)) {
                        let t = track.inset(4);
                        let (_, min, max) = self.s.number(i);
                        let value = min + ((x - t.x).clamp(0, t.w) * (max - min) + t.w / 2) / t.w;
                        if m.message == WM_MOUSEMOVE && value == self.s.number(i).0 {
                            return Ok(());
                        }
                        self.s.set_number(i, value);
                        self.ui.hot = Act::Range(i);
                    }
                    if m.message == WM_LBUTTONUP {
                        self.down = None;
                        release_mouse();
                        self.invalidate_undo();
                        self.save()?;
                        records::log(&self.root, &format!("调整挂架 参数={i} 数值={}", self.s.number(i).0));
                    }
                    return self.paint();
                }
            }
        }
        if page == Page::Long {
            if m.message == WM_LBUTTONDOWN && a == Act::Seam {
                if let Some(n) = self.long.as_ref().and_then(|(s, _, _)| s.manual) {
                    self.seam_drag = Some((if self.long.as_ref().unwrap().0.horizontal() { x } else { y }, n));
                    unsafe {
                        SetCapture(self.h);
                    }
                }
                return Ok(());
            }
            if let Some((origin, start)) = self.seam_drag {
                if matches!(m.message, WM_MOUSEMOVE | WM_LBUTTONUP) {
                    if m.message == WM_LBUTTONUP {
                        self.seam_drag = None;
                        release_mouse();
                    }
                    if let Some((s, _, _)) = &mut self.long {
                        if let Some(n) = s.manual {
                            let delta = if s.horizontal() { x - origin } else { y - origin };
                            s.adjust(start as i32 + if s.reverse() { -delta } else { delta } - n as i32)
                        }
                    }
                    return self.paint();
                }
            }
            if m.message == WM_MOUSEWHEEL && self.long.as_ref().is_some_and(|(s, _, _)| s.manual.is_some()) {
                return self.scroll_action(Act::JoinShift(if (m.wParam >> 16) as i16 > 0 { -1 } else { 1 }));
            }
            if m.message == WM_MOUSEWHEEL {
                return self.resize_scroll(false, if (m.wParam >> 16) as i16 > 0 { 0.10 } else { -0.10 });
            }
            if m.message == WM_LBUTTONDOWN && a == Act::ScrollDrag {
                let (mx, my) = cursor();
                self.scroll_drag = Some((mx - self.area.x, my - self.area.y));
                unsafe {
                    SetCapture(self.h);
                }
                return Ok(());
            }
            if let Some((dx, dy)) = self.scroll_drag {
                if m.message == WM_LBUTTONUP {
                    self.scroll_drag = None;
                    release_mouse()
                } else if m.message == WM_MOUSEMOVE {
                    let (mx, my) = cursor();
                    let (s, r, _) = self.long.as_ref().unwrap();
                    let (work, _) = screen(mx, my, false);
                    let left = (mx - dx).clamp(work.x, (work.x + work.w - self.area.w).max(work.x));
                    let top = (my - dy).clamp(work.y, (work.y + work.h - self.area.h).max(work.y));
                    if s.stopped
                        || left + self.area.w <= r.x
                        || top + self.area.h <= r.y
                        || left >= r.x + r.w
                        || top >= r.y + r.h
                    {
                        self.area.x = left;
                        self.area.y = top;
                        move_to(self.h, left, top)
                    }
                }
                return Ok(());
            }
        }
        if let Some(ed) = &mut self.ed {
            // 拖动工具只改变同一行的排序。跨出工具栏或按 Esc 时不执行原来的点击动作。
            if let Some((start, sx, sy, _)) = self.down {
                if start != Act::None
                    && matches!(m.message, WM_MOUSEMOVE | WM_LBUTTONUP)
                    && (ed.tool_drag.is_some() || (sx - x).abs() + (sy - y).abs() >= 8)
                    && self.ui.hits.iter().find(|(_, a)| *a == Act::Toolbar).is_some_and(|(r, _)| r.hit(sx, sy))
                    && !ed.previewing()
                {
                    let visible =
                        ed.visible_tools(self.area.w, ed.toolbar_scale(self.area.w, self.area.h, self.editor_dpi));
                    let id = |a| visible.iter().copied().find(|n| editor::bar_action(*n, ed.editing) == a);
                    if let Some(source) = id(start) {
                        let target = id(a);
                        if m.message == WM_LBUTTONUP {
                            ed.tool_drag = None;
                            self.down = None;
                            release_mouse();
                            self.ui.hot = Act::None;
                            if let Some(to) = target.filter(|to| *to != source) {
                                let order = &mut ed.bar_order;
                                if let (Some(i), Some(j)) =
                                    (order.iter().position(|t| *t == source), order.iter().position(|t| *t == to))
                                {
                                    order.remove(i);
                                    order.insert(j, source);
                                    records::log(&self.root, &format!("截图工具排序 编号={source} 原位={i} 新位={j}"));
                                }
                            }
                            return self.paint();
                        }
                        let next = Some((source, target));
                        if ed.tool_drag != next {
                            ed.tool_drag = next;
                            self.paint()?
                        }
                        return Ok(());
                    }
                }
            }
            if a == Act::BarDrag && m.message == WM_LBUTTONDOWN {
                let r = self.ui.hits.iter().find(|(_, a)| *a == Act::BarDrag).unwrap().0;
                ed.bar_drag = Some((x - r.x, y - r.y));
                unsafe {
                    SetCapture(self.h);
                }
                return Ok(());
            }
            if let Some((dx, dy)) = ed.bar_drag {
                if m.message == WM_MOUSEMOVE {
                    ed.bar_position = Some((x - dx, y - dy));
                    self.animate()
                } else if m.message == WM_LBUTTONUP {
                    ed.bar_drag = None;
                    release_mouse();
                }
                return Ok(());
            }
        }
        if a == Act::Toolbar && matches!(m.message, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONUP | WM_MBUTTONUP) {
            return Ok(());
        }
        if let Some(ed) = self.ed.as_mut().filter(|ed| ed.previewing()) {
            match m.message {
                WM_LBUTTONDOWN | WM_LBUTTONDBLCLK if a == Act::Slider => {
                    self.down = Some((a, x, y, Instant::now()));
                    unsafe {
                        SetCapture(self.h);
                    }
                    if let Some((track, _)) = self.ui.hits.iter().find(|(_, a)| *a == Act::Slider) {
                        ed.slide(x, *track)
                    }
                    return self.paint();
                }
                WM_MOUSEMOVE | WM_LBUTTONUP if self.down.is_some_and(|p| p.0 == Act::Slider) => {
                    if let Some((track, _)) = self.ui.hits.iter().find(|(_, a)| *a == Act::Slider) {
                        ed.slide(x, *track)
                    }
                    if m.message == WM_LBUTTONUP {
                        self.down = None;
                        release_mouse()
                    }
                    return self.paint();
                }
                WM_MOUSEWHEEL => {
                    ed.adjust_preview(if (m.wParam >> 16) as i16 > 0 { 1 } else { -1 });
                    return self.paint();
                }
                WM_RBUTTONUP => {
                    self.down = None;
                    release_mouse();
                    return self.edit_action(Act::Close);
                }
                WM_LBUTTONDBLCLK | WM_MBUTTONUP => return Ok(()),
                WM_LBUTTONDOWN | WM_LBUTTONUP if a == Act::None => {
                    self.down = None;
                    release_mouse();
                    return Ok(());
                }
                _ => {}
            }
        }
        if let Some(ed) = self.ed.as_mut().filter(|e| e.ruler) {
            let pt = (x.clamp(0, ed.source.w - 1), y.clamp(0, ed.source.h - 1));
            ed.pointer = pt;
            match m.message {
                WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                    ed.measuring = Some((pt, pt));
                    self.down = Some((Act::None, x, y, Instant::now()));
                    unsafe {
                        SetCapture(self.h);
                    }
                }
                WM_MOUSEMOVE | WM_LBUTTONUP => {
                    if let Some((_, sx, sy, _)) = self.down {
                        ed.measuring = Some(((sx, sy), pt))
                    }
                    if m.message == WM_LBUTTONUP {
                        self.down = None;
                        release_mouse()
                    }
                }
                WM_RBUTTONUP => {
                    self.close();
                    return Ok(());
                }
                _ => return Ok(()),
            }
            self.animate();
            return Ok(());
        }
        if self.ed.as_ref().is_some_and(|e| e.comparing && !e.previewing()) && m.message != WM_LBUTTONUP {
            return Ok(());
        }
        if self.captured && matches!(m.message, WM_LBUTTONDOWN | WM_RBUTTONUP) && page == Page::Long && a == Act::None {
            return Ok(());
        }
        match m.message {
            WM_LBUTTONDBLCLK => {
                if let Act::Entry(i) = a {
                    if let Some(it) = self.ui.list.get(i).cloned() {
                        if matches!(it, Item::Image(_)) && self.s.double_open {
                            if shell(it.path(), None) {
                                self.used(&it)?
                            }
                        } else if matches!(it, Item::Note(_)) {
                            self.edit_note(&it)?
                        }
                    }
                } else if let Act::Card(r, i) = a {
                    let Some(it) = self.s.rack().rods.get(r).and_then(|rod| rod.items.get(i)).cloned() else {
                        return Ok(());
                    };
                    // 便签在首次抬键时已打开，快速再点只恢复焦点，不重置草稿。
                    if let Item::Note(id) = it {
                        return self.quick_note(Some(id), r);
                    } else if matches!(it, Item::Image(_)) && self.s.double_open && shell(it.path(), None) {
                        self.used(&it)?
                    }
                } else if page == Page::Editor && a == Act::None {
                    if self.ed.as_mut().is_some_and(Editor::finish_line) {
                        self.paint()?
                    } else if self.ed.as_mut().is_some_and(|e| e.select_at((x, y))) {
                        self.mark_menu(true)?
                    } else if self.edit_file.is_some() {
                        self.edit_action(Act::Finish)?
                    } else {
                        self.edit_action(Act::Copy)?
                    }
                }
            }
            WM_LBUTTONDOWN => {
                self.timer(HOVER, 0);
                self.hovered_since = Instant::now();
                let w = (self.area.w as f32 / self.dpi) as i32;
                if page == Page::Rack && a == Act::None {
                    if let Some(i) = self.ui.row_at(&self.s, x, y, w) {
                        if !self.s.rack().rods[i].collapsed
                            && !self.s.rack().rods[i].pull_locked
                            && !self.s.rack().rods[i].items.is_empty()
                            && self.ui.rack_selection.is_empty()
                            && (!self.s.rack_focus || self.ui.row == i)
                        {
                            self.ui.row = i;
                            self.ui.offset = self.ui.offsets.get(&(self.s.rack().id, i)).copied().unwrap_or(0);
                            self.ui.anchor = x as f32 / w as f32;
                            self.pulling = true;
                            self.release = None;
                            self.fit_height(true)
                        }
                    }
                }
                if page == Page::Editor && a == Act::None {
                    let e = self.ed.as_mut().unwrap();
                    e.pointer = (x, y);
                    if e.pick_only || e.eyedropper {
                        if !pressed(17) {
                            return self.key(67);
                        }
                        return Ok(());
                    }
                    let text = if e.tool == 7 && e.area.hit(x, y) {
                        let Some(value) =
                            input("标注文字 · Ctrl+Enter 确认", "", true).filter(|v| !v.trim().is_empty())
                        else {
                            return Ok(());
                        };
                        value
                    } else {
                        String::new()
                    };
                    if e.tool == 0 && (pressed(17) || m.wParam & 8 != 0) && e.area.hit(x, y) && e.drawn() {
                        e.begin_pick((x, y))
                    } else {
                        e.begin((x, y), text);
                    }
                    if matches!(e.tool, 7 | 15) {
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
                if page == Page::Search && matches!(self.ui.hot, Act::Entry(_)) {
                    self.hovered_since = Instant::now();
                }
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
                        self.animate();
                        return Ok(());
                    }
                    if e.area.w == 0 || e.area.h == 0 || e.lens || e.eyedropper {
                        if e.elements && e.area.w == 0 {
                            self.timer(SNAP, 65)
                        }
                        self.animate();
                        return Ok(());
                    }
                }
                if self.pulling {
                    if let Some((_, _, sy, _)) = self.down {
                        self.ui.pull = stretch(self.s.theme, (y - sy) as f32)
                    }
                    self.animate();
                    return Ok(());
                }
                // 只有拖出本窗口才交给外部应用，松手前取消时不会从篮子移除原记录。
                if self.s.drag_out && page == Page::Images && self.pin_batch.is_none() && self.recycling.is_none() {
                    if let Some((Act::Entry(i), sx, sy, _)) = self.down {
                        let inside =
                            rect(0, 0, (self.area.w as f32 / self.dpi) as i32, (self.area.h as f32 / self.dpi) as i32);
                        if !inside.hit(x, y) && (sx - x).abs() + (sy - y).abs() > 8 {
                            self.down = None;
                            release_mouse();
                            self.stop_hover();
                            if let Some(Item::Image(path)) = self.ui.list.get(i) {
                                return drag_out(path, false, None).map(|_| ());
                            }
                            return Ok(());
                        }
                    }
                }

                // 悬停优先选中看得见的挂件。拖拽时仍由 row_at 按绳线找目标杆，允许穿过前景图投放。
                let row = match (page, a) {
                    (Page::Rack, Act::Card(r, _) | Act::Clip(r, _) | Act::Fan(r, _)) => Some(r),
                    (Page::Rack, _) => self.ui.row_at(&self.s, x, y, (self.area.w as f32 / self.dpi) as i32),
                    _ => None,
                };
                if page == Page::Search && self.ui.hot != a {
                    if self.pins.iter().any(|p| p.side.is_some())
                        && self.over_search_preview(
                            self.area.x + (x as f32 * self.dpi).round() as i32,
                            self.area.y + (y as f32 * self.dpi).round() as i32,
                        )
                        && !matches!(a, Act::Entry(_))
                    {
                        return Ok(());
                    }
                    self.stop_hover();
                }
                if self.ui.hot != a || row.is_some_and(|i| i != self.ui.row) {
                    // 从一张卡快速掠到另一张时，立刻收掉过期画面，不让旧附注错配新挂件。
                    if page == Page::Rack && matches!(a, Act::Card(..) | Act::Clip(..)) {
                        if let Act::Card(r, i) | Act::Clip(r, i) = a {
                            let it = self.s.rack().rods.get(r).and_then(|v| v.items.get(i));
                            if self.pins.iter().any(|p| p.preview && p.item.as_ref() != it) {
                                self.stop_hover()
                            }
                        }
                    }
                    let keep_rack = self.theme_rack.is_some()
                        && !matches!(self.ui.hot, Act::Theme(_))
                        && !matches!(a, Act::Theme(_));
                    self.ui.hot = a;
                    // 快速搜索与完整搜索的键盘操作跟随高亮行，离开行后也保留这个选择。
                    if page == Page::Search {
                        if let Act::Entry(i) = a {
                            self.ui.focus = i;
                        } else if let (Act::Launch(i), Some(panel)) = (a, &mut self.ui.launcher) {
                            panel.cursor = i;
                        }
                    }
                    if matches!(page, Page::Images | Page::Search | Page::Home) {
                        self.hovered_since = Instant::now();
                        self.preview_wanted = None;
                        self.timer(
                            HOVER,
                            if self.s.hover
                                && matches!(a, Act::Entry(i) if matches!(self.ui.list.get(i), Some(Item::Image(_))) || self.s.preview_files && matches!(self.ui.list.get(i),Some(Item::Link(_)|Item::File(_))))
                            {
                                self.s.hover_delay.max(1)
                            } else {
                                0
                            },
                        );
                    }
                    if (page == Page::Long || page.is_panel() || page == Page::Rack && self.ui.stay_open)
                        && a != Act::None
                    {
                        track_leave(self.h);
                    }
                    if page == Page::Rack {
                        if let Some(i) = row {
                            if i != self.ui.row {
                                self.ui.offset = self.ui.offsets.get(&(self.s.rack().id, i)).copied().unwrap_or(0)
                            }
                            self.ui.row = i;
                            self.ui.target = i
                        }
                        if !self.s.reduce_motion && matches!(a, Act::Card(..) | Act::Clip(..)) {
                            self.ui.swing = 1.;
                        }
                        self.ui.hovered = match a {
                            Act::Card(r, i) | Act::Clip(r, i) | Act::Remove(r, i) | Act::Fan(r, i) => Some((r, i)),
                            _ => None,
                        };
                        self.hovered_since = Instant::now();
                        self.preview_wanted = None;
                        self.timer(
                            HOVER,
                            if self.s.hover
                                && self.ui.rack_selection.is_empty()
                                && matches!(a, Act::Card(..) | Act::Clip(..))
                            {
                                if self.pins.iter().any(|p| p.preview) {
                                    (self.s.hover_delay / 2).max(1)
                                } else {
                                    self.s.hover_delay.max(1)
                                }
                            } else {
                                0
                            },
                        );
                        self.animate();
                        return Ok(());
                    }
                    self.paint_frame(keep_rack)?
                }
            }
            WM_LBUTTONUP => {
                let Some((start, _, sy, time)) = self.down.take() else { return Ok(()) };
                release_mouse();
                if self.moving.take().is_some() {
                    self.layout(Some([self.area.x, self.area.y]), false);
                    self.remember_window();
                    return self.paint();
                }
                if self.pulling {
                    self.pulling = false;
                    self.frame_pending = false;
                    self.ui.pull = stretch(self.s.theme, (y - sy) as f32);
                    let row = self.ui.row;
                    if y - sy >= 180 && !self.s.rack().rods[row].collapsed {
                        // 快速拖出后直接松手时，最后一帧可能仍待提交，先按释放点生成快照。
                        self.paint()?;
                        let items = self.s.rack().rods[row].items.clone();
                        let snapshot = self
                            .ui
                            .hits
                            .iter()
                            .filter_map(|&(r, a)| {
                                if let Act::Card(rr, i) = a {
                                    if rr == row && self.s.clear_sparks && !self.s.reduce_motion {
                                        // 仅冻结可见卡片。回收或删除文字后，动画不再访问资料索引。
                                        let frame = self.frame.as_ref()?;
                                        let px = |v: i32| (v as f32 * self.dpi).round() as i32;
                                        let area = rect(px(r.x), px(r.y), px(r.w), px(r.h));
                                        let tile = frame.crop(area).ok()?;
                                        return Some((items.get(i)?.clone(), tile, r));
                                    }
                                    None
                                } else {
                                    None
                                }
                            })
                            .collect::<Vec<_>>();
                        self.ui.reset_sprites();
                        self.remove(items)?;
                        self.ui.burst = snapshot
                            .into_iter()
                            .filter_map(|(it, tile, r)| {
                                (self.s.rack().locate(&it).is_none() || self.ui.clearing.contains(it.path()))
                                    .then_some((tile, r))
                            })
                            .collect();
                    }
                    self.ui.age = 0.;
                    if self.s.reduce_motion || !animations() {
                        self.ui.burst.clear();
                        self.ui.pull = 0.;
                        self.fit_height(false);
                        return self.paint();
                    }
                    self.release = Some((Instant::now(), self.ui.pull));
                    self.animate();
                    return self.paint();
                }

                if let Some(e) = &mut self.ed {
                    if start == Act::None {
                        e.pointer = (x, y);
                        e.end((x, y));
                        if e.scroll_pick && e.area.w > 0 && e.area.h > 0 {
                            e.scroll_pick = false;
                            return self.edit_action(Act::Scroll);
                        }
                        return self.paint();
                    }
                }
                if page == Page::Rack
                    && start == Act::None
                    && a == Act::None
                    && self.s.outside
                    && !self.ui.stay_open
                    && self.ui.file_progress.is_none()
                {
                    self.close();
                    return Ok(());
                }
                if a == start {
                    if !self.ui.rack_selection.is_empty() {
                        if let Act::Card(r, i) | Act::Clip(r, i) = a {
                            return self.pick_card(r, i, false);
                        }
                    }
                    if let Act::Card(r, i) = a {
                        let it = &self.s.rack().rods[r].items[i];
                        if self.s.long_press && time.elapsed().as_millis() > 560 && matches!(it, Item::Image(_)) {
                            let file = it.path().to_owned();
                            return self.load_photo(&file, files::Photo::Edit);
                        }
                    }
                    if self.defer_click(a) {
                        if let Act::Entry(i) = a {
                            self.ui.focus = i;
                            self.paint()?
                        }
                        return Ok(());
                    }
                    self.action(a)?
                }
            }
            WM_RBUTTONUP => {
                if let Some(e) = self.ed.as_mut() {
                    if e.eyedropper {
                        e.eyedropper = false;
                        return self.paint();
                    }
                    if e.select_at((x, y)) {
                        return self.mark_menu(false);
                    }
                    if e.deselect() || e.reselect() {
                        return self.paint();
                    }
                    return self.close_editor();
                }
                if page == Page::Rack
                    || page == Page::Editor
                    || matches!(
                        a,
                        Act::Scene(_)
                            | Act::SceneMenu(_)
                            | Act::Entry(_)
                            | Act::Select(_)
                            | Act::Launch(_)
                            | Act::DeckKey(_)
                    )
                {
                    self.right(a)?
                }
            }
            WM_MBUTTONUP => {
                if page == Page::Editor {
                    return self.edit_action(Act::Pin);
                }
                if let Act::Entry(i) = a {
                    if let Some(it) = self.ui.list.get(i).cloned() {
                        self.read_image(it)?
                    }
                } else if let Act::Card(r, i) = a {
                    self.read_image(self.s.rack().rods[r].items[i].clone())?
                }
            }
            WM_MOUSEWHEEL => {
                let d = if (m.wParam >> 16) as i16 > 0 { -1 } else { 1 };
                if page == Page::Rack {
                    self.ui.offset = (self.ui.offset + d * 90).clamp(0, 13000);
                    self.paint()?
                } else if matches!(page, Page::Images | Page::Texts | Page::Search) && !self.ui.quick_find {
                    if self.down.is_some() || self.recycling.is_some() || self.pin_batch.is_some() {
                        return Ok(());
                    }
                    if page == Page::Images && (pressed(17) || m.wParam & 8 != 0) {
                        let base = if self.s.basket_view >= 4 { 4 } else { 0 };
                        let mode = (self.s.basket_view as i32 - d).clamp(base, base + 2);
                        return self.set_basket_view(mode as usize);
                    }
                    let cols = if page == Page::Images { desk::GRID_COLS[self.s.basket_view] } else { 1 };
                    self.ui.scroll_list(d, cols);
                    self.stop_hover();
                    self.paint()?
                } else if self.ui.launcher.is_some() {
                    return self.key(if d > 0 { 40 } else { 38 });
                } else if self.ui.quick_find || page == Page::Settings && !self.ui.query.is_empty() {
                    self.action(if d == 1 { Act::Next } else { Act::Prev })?
                } else if let Some(ed) = &mut self.ed {
                    if !ed.busy() {
                        if ed.area.w == 0 && ed.elements && ed.region_at == Some(ed.pointer) && !ed.regions.is_empty() {
                            ed.region_index = (ed.region_index as i32 + d).rem_euclid(ed.regions.len() as i32) as usize;
                        } else {
                            ed.width(-d)
                        }
                    }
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
        if m.hwnd == self.h
            && !self.captured
            && self.composer.is_some()
            && matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN)
        {
            self.fold_note(true, false);
        }
        if m.hwnd == self.h && self.pending_shot.is_some() {
            if msg == WM_TIMER && m.wParam == SHOT_SAVED {
                return self.finish_shot().map(|_| true);
            }
            if matches!(
                msg,
                WM_HOTKEY
                    | WM_KEYDOWN
                    | WM_KEYUP
                    | WM_SYSKEYDOWN
                    | WM_SYSKEYUP
                    | WM_MOUSEMOVE
                    | WM_MOUSEWHEEL
                    | WM_LBUTTONDOWN
                    | WM_LBUTTONUP
                    | WM_LBUTTONDBLCLK
                    | WM_RBUTTONDOWN
                    | WM_RBUTTONUP
                    | SHUT
                    | CHANGE
                    | TOOL_MSG
            ) || msg == WM_TIMER && matches!(m.wParam, DRAFT | AUTO_SCROLL | SNIP | SELECTION_OCR | SNAP)
            {
                return Ok(true);
            }
        }
        // 原始输入必须交给窗口过程读取并调用 DefWindowProcW，不能被下方卡片的消息分支吞掉。
        if msg == WM_INPUT {
            return Ok(false);
        }
        if self.draft_active
            && m.hwnd == self.h
            && matches!(msg, WM_LBUTTONUP | WM_RBUTTONUP | WM_KEYDOWN | WM_MOUSEWHEEL | WM_LBUTTONDBLCLK)
        {
            self.timer(DRAFT, 650)
        }
        if let Some(shot) = &self.shot {
            let card = &shot.hwnd;
            if self.s.shot_outside
                && (msg == OUTSIDE_SHOT && *card == m.hwnd
                    || *card != m.hwnd && matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN))
            {
                self.dismiss_shot();
                if msg == OUTSIDE_SHOT {
                    return Ok(true);
                }
            }
        }
        if self.shot.as_ref().is_some_and(|card| card.hwnd == m.hwnd) {
            return self.card_event(m, x, y);
        }
        if self.composer.as_ref().is_some_and(|q| m.hwnd == q.h || m.hwnd == q.edit) {
            return self.note_event(m);
        }
        if !self.stickies.is_empty() && self.sticky_event(m)? {
            return Ok(true);
        }
        if msg == WM_TIMER && m.hwnd == self.h && self.sticky_timer(m.wParam)? {
            return Ok(true);
        }
        if self.overlay.as_ref().is_some_and(|v| v.owns(m.hwnd))
            && matches!(
                msg,
                SHUT | CHANGE
                    | WM_TIMER
                    | WM_MOUSEMOVE
                    | CANCEL_DRAG
                    | WM_LBUTTONDOWN
                    | WM_LBUTTONUP
                    | WM_RBUTTONUP
                    | WM_MOUSEWHEEL
                    | WM_KEYDOWN
            )
        {
            return self.demo_event(m);
        }
        if self.recorder.as_ref().is_some_and(|p| p.owns(m.hwnd))
            && matches!(
                msg,
                SHUT | CHANGE
                    | WM_KEYDOWN
                    | WM_HOTKEY
                    | WM_TIMER
                    | CANCEL_DRAG
                    | WM_MOUSEMOVE
                    | WM_LBUTTONDOWN
                    | WM_LBUTTONUP
                    | WM_RBUTTONUP
            )
        {
            return self.recorder_event(m);
        }
        if self.detached.iter().any(|win| win.owns(m.hwnd)) {
            return self.detached_event(m);
        }
        if self.toolbox.as_ref().is_some_and(|win| win.owns(m.hwnd)) {
            return self.tool_event(m);
        }
        if self.search_field.is_some_and(|(h, _)| h == m.hwnd) {
            if self.ui.editing_number.is_some() {
                if msg == WM_KEYDOWN && matches!(m.wParam, 13 | 27) {
                    self.finish_number(m.wParam == 13)?;
                    unsafe {
                        SetFocus(self.h);
                    }
                    return Ok(true);
                }
                return Ok(false);
            }
            if self.ui.launcher.is_some() && matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN) {
                self.search_tick()?;
                if self.quick_key(m.wParam, msg == WM_SYSKEYDOWN || pressed(18))? {
                    return Ok(true);
                }
            }
            if msg == WM_KEYDOWN && matches!(m.wParam, 13 | 27 | 38 | 40) {
                self.search_tick()?;
                if matches!(m.wParam, 38 | 40) && (!self.ui.query.is_empty() || self.ui.quick_find) {
                    self.key(m.wParam)?;
                    return Ok(true);
                }
                self.end_search();
                unsafe {
                    SetForegroundWindow(self.h);
                    SetFocus(self.h);
                }
                if self.ui.quick_find && m.wParam == 27 {
                    self.close();
                    return Ok(true);
                }
                if self.ui.page == Page::Settings {
                    self.key(m.wParam)?;
                    return Ok(true);
                }
                if m.wParam == 27 {
                    self.ui.query.clear();
                    self.ui.refresh(&self.s)
                } else if !self.ui.list.is_empty() || self.ui.launcher.is_some() {
                    self.key(m.wParam)?
                }
                self.paint()?;
                return Ok(true);
            }
            return Ok(false);
        }
        if m.hwnd != self.h {
            if let Some(i) = self.pins.iter().position(|p| p.hwnd == m.hwnd) {
                if self.s.presenting {
                    return Ok(true);
                }
                if self.pins[i].side.is_some() {
                    if msg == WM_MOUSEMOVE {
                        self.hovered_since = Instant::now();
                        track_leave(m.hwnd);
                    } else if msg == windows_sys::Win32::UI::Controls::WM_MOUSELEAVE {
                        let (x, y) = cursor();
                        if !self.over_search_preview(x, y) {
                            self.stop_hover();
                            self.ui.hot = Act::None;
                            self.paint()?;
                        }
                        return Ok(true);
                    }
                }
                if self.captured
                    && matches!(
                        msg,
                        WM_RBUTTONUP | WM_LBUTTONUP | WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_KEYDOWN | SHUT
                    )
                {
                    return Ok(true);
                }
                if msg == CHANGE {
                    self.pins[i].dark = dark_mode(self.s.appearance);
                    if self.pins[i].drag.is_none() {
                        self.pins[i].draw(false)?;
                        self.dirty_pins();
                    }
                    return Ok(true);
                }
                if self.pins[i].document.is_some() && self.document_event(i, m, x, y)? {
                    return Ok(true);
                }
                if msg == WM_LBUTTONDOWN && self.pins[i].preview {
                    self.preview_wanted = None;
                    self.timer(HOVER, 0);
                }
                if msg == WM_MOUSEWHEEL
                    && self.pins[i].preview
                    && !pressed(17)
                    && (pressed(16) || self.pins[i].side.is_some())
                {
                    self.cycle_preview(i, ((m.wParam >> 16) as i16) < 0)?;
                    return Ok(true);
                }
                if msg == WM_TIMER && m.wParam == 21 {
                    if let Some(count) = self.pins[i].finish_words()? {
                        records::log(&self.root, &format!("贴图选字 字词数={count}"));
                        self.flash(if count == 0 {
                            "未识别到文字"
                        } else {
                            "拖选文字 · Ctrl+C 复制 · 三击选行"
                        })
                    }
                    return Ok(true);
                }
                if self.pins[i].text_active() {
                    if msg == WM_KEYDOWN && m.wParam == 27 {
                        self.pins[i].clear_words();
                        self.pins[i].draw(false)?;
                        return Ok(true);
                    }
                    if msg == WM_KEYDOWN
                        && m.wParam == 67
                        && pressed(17)
                        && !pressed(16)
                        && self.pins[i].range.is_some()
                    {
                        self.pin_action(i, Act::Tool(33))?;
                        return Ok(true);
                    }
                    if self.pins[i].touch_words(msg, x, y)? {
                        return Ok(true);
                    }
                }
                if msg == WM_TIMER && m.wParam == 20 {
                    unsafe {
                        KillTimer(m.hwnd, 20);
                    }
                    if self.s.pin_auto_hide && unsafe { IsWindowVisible(m.hwnd) } != 0 {
                        self.pins[i].idle_tools(true)?;
                    }
                    return Ok(true);
                }
                if matches!(msg, WM_MOUSEMOVE | WM_LBUTTONUP | WM_KEYDOWN) {
                    self.pins[i].idle_tools(false)?;
                    if self.s.pin_auto_hide {
                        unsafe {
                            SetTimer(m.hwnd, 20, 2500, None);
                        }
                    }
                }
                if self.pins[i].preview && self.pins[i].side.is_none() && msg == WM_MOUSEWHEEL {
                    self.pins[i].zoom((m.wParam >> 16) as i16 > 0, pressed(17))?;
                    self.hovered_since = Instant::now();
                    return Ok(true);
                }
                if let (WM_MOUSEMOVE, Some((ox, oy))) = (msg, self.pins[i].drag) {
                    if self.pins[i].preview {
                        if (x - ox).abs() + (y - oy).abs() < 5 {
                            return Ok(true);
                        }
                        if self.pins[i].pending_size.is_some() {
                            self.pins[i].drag = None;
                            release_mouse();
                            self.original_preview(i, Act::Lock)?;
                            return Ok(true);
                        }
                        self.pins[i].fixed();
                        self.pins[i].draw(false)?;
                        self.dirty_pins();
                    }
                    let (mx, my) = cursor();
                    let pin = &self.pins[i];
                    let b = pos(pin.hwnd);
                    let drag = rect(mx - ox, my - oy, b.w, b.h);
                    let together = !pin.preview && pressed(16);
                    let (left, top) = if self.s.pin_snap && !pressed(18) && !together {
                        let (work, dpi) = screen(mx, my, true);
                        let visible = self
                            .pins
                            .iter()
                            .filter(|p| {
                                p.hwnd != pin.hwnd
                                    && p.group == pin.group
                                    && p.scene == pin.scene
                                    && !p.preview
                                    && unsafe { IsWindowVisible(p.hwnd) != 0 }
                            })
                            .map(|p| pos(p.hwnd));
                        pin::snap_position(work, drag, visible, (dpi * 8.).round() as i32)
                    } else {
                        (drag.x, drag.y)
                    };
                    if together {
                        let (dx, dy) = (left - b.x, top - b.y);
                        for other in self.pins.iter().filter(|p| {
                            p.hwnd != pin.hwnd
                                && p.group == pin.group
                                && p.scene == pin.scene
                                && !p.preview
                                && !p.position_locked
                                && unsafe { IsWindowVisible(p.hwnd) != 0 }
                        }) {
                            let a = pos(other.hwnd);
                            let work = screen(a.x + dx + a.w / 2, a.y + dy + a.h / 2, true).0;
                            move_to(
                                other.hwnd,
                                (a.x + dx).clamp(work.x - a.w + 32, work.x + work.w - 32),
                                (a.y + dy).clamp(work.y, work.y + work.h - 32),
                            );
                        }
                    }
                    move_to(pin.hwnd, left, top);
                    return Ok(true);
                }
                let a = self.pins[i].action(m, x, y);
                if matches!(msg, WM_LBUTTONUP | WM_LBUTTONDBLCLK | WM_MBUTTONUP | WM_MOUSEWHEEL | WM_KEYDOWN)
                    && !self.pins[i].preview
                {
                    self.dirty_pins()
                }
                self.pin_action(i, a)?;
                if self.ui.page == Page::Pins
                    && (a != Act::None || matches!(msg, WM_MOUSEWHEEL | WM_LBUTTONUP | WM_KEYDOWN))
                {
                    self.update_pin_panel()?;
                    self.paint()?
                }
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
                SHOT_SAVED => self.finish_shot()?,
                EXPIRE_CLIP => self.expire_clip(),
                DRAFT => self.draft()?,
                PIN_BATCH => self.poll_pins()?,
                CHECK_UPDATE => {
                    self.timer(CHECK_UPDATE, 43200000);
                    if self.s.update_notice && !self.s.focused() && !self.captured {
                        self.check_update(false)
                    }
                }
                UPDATE_RESULT => self.poll_update()?,
                RECYCLE_RESULT => self.poll_recycle(false)?,
                THUMBNAILS => self.accept_thumbs()?,
                DATES => self.accept_dates()?,
                PULSE => self.pulse()?,
                SNAP => {
                    self.timer(SNAP, 0);
                    if let Some(ed) = &mut self.ed {
                        let (changed, waiting) = ed.refine()?;
                        if waiting {
                            self.timer(SNAP, 40);
                        }
                        if changed {
                            self.paint()?
                        }
                    }
                }
                PICKED => {
                    self.timer(PICKED, 0);
                    if let Some(ed) = &mut self.ed {
                        ed.picked = None;
                        self.paint()?
                    }
                }
                INFO => {
                    if self.ui.page != Page::Long {
                        hide(self.tip);
                    }
                    self.timer(INFO, 0)
                }
                SAVE_PINS => self.save_pins(),
                CACHE => {
                    self.timer(CACHE, 0);
                    if self.ui.page == Page::Hidden && self.drop_strip.is_none() {
                        self.clear_idle();
                        // 隐藏后释放上次全屏位图在分层窗口上的系统副本。
                        let blank = Canvas::new(1, 1)?;
                        blank.present(self.h, self.area.x, self.area.y, 0)?;
                        if unsafe { IsWindowVisible(self.tip) } == 0 {
                            blank.present(self.tip, self.area.x, self.area.y, 0)?;
                        }
                    }
                }
                FILES => {
                    if !self.captured && self.down.is_none() && self.recycling.is_none() {
                        self.scan_folder()?
                    }
                }
                WATCH_RESULT => self.accept_scan()?,
                LATER => {
                    self.timer(LATER, 0);
                    if !self.captured && !self.s.presenting {
                        self.capture(1)?
                    }
                }
                SEARCH => self.search_tick()?,
                LOCAL_SEARCH => self.poll_local_search()?,
                AWAKE => self.check_awake()?,
                OCR => self.poll_ocr()?,
                QR => self.poll_qr()?,
                FILE_RESULT => self.poll_files()?,
                PASTE_READY => self.finish_paste()?,
                RESTORE_PIN => self.restore_next_pin()?,
                SELECTION_OCR => self.poll_selection()?,
                CLEAN => self.clean_history()?,
                QUOTA => self.check_quota()?,
                QUOTA_DONE => self.quota_done()?,
                DAILY => {
                    self.timer(DAILY, if self.s.daily_backup { 3600000 } else { 0 });
                    if self.s.daily_backup {
                        if let Err(e) = records::daily(&self.root, &date(now())) {
                            records::log(&self.root, &format!("每日备份失败 {e}"));
                            self.flash("每日备份失败，请检查存储空间")
                        }
                    }
                }
                PREVIEW => self.poll_preview()?,
                SHOT_SCAN => self.poll_suggestion()?,
                SHOT => {
                    // 计时消息略早或旧消息入队时，只等待剩余的时间，避免整段重复等待。
                    if let Some(end) = self.shot_until {
                        let remaining = end.saturating_duration_since(Instant::now());
                        if remaining.is_zero() {
                            self.dismiss_shot()
                        } else {
                            self.timer(SHOT, remaining.as_millis() as u32 + 1)
                        }
                    }
                }
                CLICK_COPY => self.finish_click()?,
                AUTO_SCROLL => self.auto_scroll()?,
                RECOVER => {
                    self.timer(RECOVER, 0);
                    self.recovery = None;
                }
                DEFER => {
                    self.timer(DEFER, 0);
                    if self.down.is_some() || self.recycling.is_some() {
                        self.timer(DEFER, 100)
                    } else {
                        self.collect()?
                    }
                }
                SNIP => {
                    if let Err(e) = self.sample() {
                        self.timer(SNIP, 0);
                        return Err(e);
                    }
                }
                HOVER => {
                    self.timer(HOVER, 0);
                    if matches!(self.ui.page, Page::Images | Page::Search | Page::Home) {
                        let (x, y) = cursor();
                        self.list_hover(x, y)?;
                    }
                    if self.ui.page == Page::Rack && self.down.is_none() && self.s.hover {
                        if let Act::Card(r, i) | Act::Clip(r, i) = self.ui.hot {
                            if let Some(it) = self.s.rack().rods.get(r).and_then(|row| row.items.get(i)).cloned() {
                                self.preview_image(it)?
                            }
                        }
                    }
                }
                _ => {}
            },
            WM_HOTKEY => {
                if self.recorder.as_ref().is_some_and(record::Panel::active) {
                    // 录制中只让录制快捷键控制暂停，阻止其他入口抢走焦点或弹出搜索历史。
                    if m.wParam == 31 {
                        self.open_recorder(false)?
                    }
                    return Ok(true);
                }
                if !self.captured && !self.s.presenting {
                    if (348..=390).contains(&m.wParam) && self.ui.quiet & organize::QUIET_DIRECT == 0 {
                        let k = (m.wParam - 300) as u8;
                        if self.s.shortcuts
                            && self.s.rack().key_prefix != 0
                            && self.registered_keys.contains(&k)
                            && self.s.rack().key_prefix == m.lParam as u32 & 15
                        {
                            self.use_binding(k)?
                        }
                    } else if (40..48).contains(&m.wParam) && self.ui.quiet & organize::QUIET_SCENE == 0 {
                        self.select_scene(m.wParam - 40, true)?
                    } else if let Some((_, cmd)) = m.wParam.checked_sub(8).and_then(|i| SHORTCUTS.get(i)) {
                        if self.ui.quiet & (1 << (m.wParam - 8)) != 0 {
                            return Ok(true);
                        }
                        self.command(*cmd)?;
                        if *cmd == 13 {
                            self.action(Act::Query)?
                        }
                    }
                } else if self.long.is_some() {
                    // 用户将 F7/F8 绑定到其他入口时，长图会话仍然接收暂停和完成。
                    let id = match (m.wParam, m.lParam as u32 & 15, (m.lParam as u32) >> 16) {
                        (8..=34 | 40..=47, 0, 118) => 7,
                        (8..=34 | 40..=47, 0, 119) => 6,
                        _ => m.wParam,
                    };
                    if self.ed.is_some() {
                        match id {
                            5 => self.close_editor()?,
                            6 => self.edit_action(Act::Copy)?,
                            _ => {}
                        }
                    } else {
                        match id {
                            5 => self.scroll_action(Act::Close)?,
                            7 => self.scroll_action(Act::Pause)?,
                            6 => self.scroll_action(Act::Copy)?,
                            _ => {}
                        }
                    }
                }
            }
            WM_SYSKEYDOWN | WM_SYSKEYUP if m.wParam == 18 && self.ed.is_some() => {
                if let Some(ed) = &mut self.ed {
                    ed.lens = msg == WM_SYSKEYDOWN
                }
                self.paint()?
            }
            // 按住 Alt 查看放大镜时，Windows 将 C 投递成系统按键，需和普通取色共用处理。
            WM_SYSKEYDOWN if self.ed.is_some() && matches!(m.wParam, 37..=40 | 67) => self.key(m.wParam)?,
            WM_KEYDOWN if m.wParam == 32 && self.ed.as_ref().is_some_and(|e| e.file_mode && !e.busy()) => {
                if let Some(ed) = &mut self.ed {
                    ed.comparing = true
                }
                self.paint()?
            }
            WM_KEYUP if m.wParam == 32 && self.ed.is_some() => {
                if let Some(ed) = &mut self.ed {
                    ed.comparing = false
                }
                self.paint()?
            }
            windows_sys::Win32::UI::Controls::WM_MOUSELEAVE
                if self.ui.page == Page::Rack
                    && self.ui.stay_open
                    && self.down.is_none()
                    && self.ui.hot != Act::None =>
            {
                // 穿透空白后不再收到移动消息，撤掉延时预览。已显示的大图仍允许鼠标移入。
                self.timer(HOVER, 0);
                self.preview_wanted = None;
                self.ui.hovered = None;
                self.ui.hot = Act::None;
                self.animate()
            }
            windows_sys::Win32::UI::Controls::WM_MOUSELEAVE
                if (self.ui.page == Page::Long || self.ui.page.is_panel()) && self.ui.hot != Act::None =>
            {
                if self.ui.page == Page::Search {
                    let (x, y) = cursor();
                    if self.pins.iter().any(|p| p.side.is_some()) && self.over_search_preview(x, y) {
                        return Ok(true);
                    }
                    self.stop_hover();
                }
                self.ui.hot = Act::None;
                self.paint()?
            }
            WM_SYSKEYDOWN if self.ui.launcher.is_some() => {
                self.quick_key(m.wParam, true)?;
            }
            WM_KEYDOWN => self.key(m.wParam)?,
            WM_LBUTTONDBLCLK | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSEMOVE | WM_RBUTTONDOWN | WM_RBUTTONUP
            | WM_MBUTTONDOWN | WM_MBUTTONUP | WM_MOUSEWHEEL => {
                if self.ui.page != Page::Hidden {
                    self.mouse(m, (x as f32 / self.dpi) as i32, (y as f32 / self.dpi) as i32)?
                }
            }
            transfer::OVER if self.drop_strip.is_some() => {
                if m.wParam != 0 {
                    self.drag_entered.get_or_insert_with(Instant::now);
                } else {
                    self.drag_entered = None
                }
            }
            transfer::OVER if self.ui.launcher.as_ref().is_some_and(|p| p.mode == 1) => {
                let a = if m.wParam == 0 {
                    Act::None
                } else {
                    hit(&self.ui.hits, (x as f32 / self.dpi) as i32, (y as f32 / self.dpi) as i32)
                };
                if a != self.ui.hot {
                    self.ui.hot = a;
                    self.paint()?
                }
            }
            transfer::OVER if self.ui.page == Page::Rack => {
                let next = if m.wParam == 0 { None } else { self.drop_point(x, y) };
                let incoming =
                    (m.wParam != 0).then_some((m.wParam, (x as f32 / self.dpi) as i32, (y as f32 / self.dpi) as i32));
                let over = |pt: Option<(usize, i32, i32)>| pt.map(|(k, x, y)| (k, hit(&self.ui.hits, x, y)));
                if self.ui.drop != next || over(incoming) != over(self.ui.incoming) {
                    self.ui.incoming = incoming;
                    self.ui.drop = next;
                    if !self.s.reduce_motion {
                        self.animate()
                    }
                    self.timer(HOVER, 0);
                    self.pins.retain(|p| !p.preview);
                    self.paint()?
                }
            }
            transfer::RECEIVE => {
                if let Some((pt, data, target)) = transfer::take() {
                    if let Some(id) = target.filter(|&id| {
                        id < 300
                            && self.ui.page == Page::Rack
                            && !self.s.presenting
                            && self.file_job.is_none()
                            && !self.captured
                    }) {
                        self.external_tool(id, data)?
                    } else if target.is_none() || self.ui.launcher.as_ref().is_some_and(|p| p.mode == 1) {
                        self.receive_drop(pt, data)?
                    }
                }
            }
            DROP => {
                let (pt, paths) = drop_files(m.wParam);
                self.receive_drop(pt, transfer::Content::Files(paths))?
            }
            CANCEL_DRAG => {
                if unsafe { GetCapture() } != self.h {
                    if let Some(panel) = &mut self.ui.launcher {
                        panel.held = None;
                    }
                }
                if unsafe { GetCapture() } != self.h {
                    self.seam_drag = None;
                    if matches!(self.down, Some((Act::Range(_) | Act::ResizePanel, ..))) {
                        self.cancel_range();
                        self.paint()?;
                    }
                }
                if unsafe { GetCapture() } != self.h {
                    self.scroll_drag = None;
                    if let Some(ed) = &mut self.ed {
                        ed.bar_drag = None;
                    }
                }
                if self.down.is_some() && unsafe { GetCapture() } != self.h {
                    self.down = None;
                    self.ui.marquee = None;
                    if let Some(ed) = &mut self.ed {
                        ed.bar_drag = None;
                        ed.cancel_drag()
                    }
                    self.moving = None;
                    self.ui.motion = None;
                    self.ui.drop = None;
                    self.ui.row_drag = None;
                    self.cancel_right = self.ui.drag_right;
                    self.ui.drag_right = false;
                    self.ui.left_rack = false;
                    self.ui.insert_shift.clear();
                    hide(self.tip);
                    if self.pulling {
                        self.pulling = false;
                        self.release = Some((Instant::now(), self.ui.pull));
                        self.animate()
                    }
                    self.paint()?
                }
            }
            RECLIP => {
                if self.s.focus_until != 0 || self.s.presenting || self.s.clip_pause_until != 0 || self.captured {
                    self.read_cancelled = true;
                    self.notified = unsafe { GetClipboardSequenceNumber() };
                } else if self.s.collect_image || self.s.collect_text || self.s.expire_secret > 0 {
                    self.timer(DEFER, 120)
                }
            }
            PANEL_ACTIVATED | PANEL_DEACTIVATED if self.theme_rack.is_some() => {
                // 快速切换时只按处理消息时的焦点更新，避免过期的激活消息让预览闪回。
                if let Some(h) = self.theme_rack {
                    if !self.panel_active() {
                        self.ui.hot = Act::None;
                        hide(h);
                    } else if unsafe { IsWindowVisible(h) == 0 } {
                        self.paint()?;
                    }
                }
            }
            PANEL_DEACTIVATED if self.ui.page == Page::Search => {
                if self.search_field.is_none_or(|(h, _)| h as isize != m.lParam) {
                    self.ui.hot = Act::None;
                    self.stop_hover();
                    self.paint()?;
                }
            }
            PANEL_SIZE if self.ui.page.is_panel() && !self.ui.quick_find => {
                if m.wParam == SIZE_MINIMIZED as usize {
                    self.panel_minimized = true;
                    self.stop_hover();
                    self.ui.hot = Act::None;
                    if let Some(h) = self.theme_rack {
                        hide(h);
                    }
                } else if self.panel_minimized && unsafe { IsIconic(self.h) == 0 } {
                    self.panel_minimized = false;
                    self.paint()?;
                }
            }
            NEWTRAY => {
                tray(self.h, self.ico, true);
            }
            CHANGE => {
                self.last_outside = None;
                if self.ui.page == Page::Search {
                    self.ui.hot = Act::None;
                    self.stop_hover();
                }
                if m.wParam as u32 == WM_DISPLAYCHANGE {
                    // 显示器断开时先收起小窗，下次按热键会在当前工作区恢复。
                    self.fold_note(true, false);
                }
                if matches!(m.wParam as u32, WM_THEMECHANGED | WM_SETTINGCHANGE) {
                    if self.ui.page == Page::Settings {
                        self.ui.startup = startup(None)?;
                        self.ui.startup_disabled = startup::disabled();
                        self.paint()?;
                    }
                    if self.s.appearance == 2 {
                        if let Some(ed) = &mut self.ed {
                            ed.dark = dark_mode(2)
                        }
                        self.paint()?;
                    }
                    return Ok(true);
                }
                self.end_search();
                if self.moving.is_some() {
                    return Ok(true);
                }
                if self.long.is_some() && m.wParam == WM_DISPLAYCHANGE as usize {
                    if self.ed.is_none() {
                        self.stop_long("显示器变化，可保存已拼部分")?;
                        return Ok(true);
                    }
                    if let Some((s, _, _)) = &mut self.long {
                        s.stop("显示器变化，可保存已拼部分")
                    }
                }
                if self.ed.as_ref().is_some_and(|ed| ed.file_mode || ed.pin_edit || ed.dirty() || ed.area.w > 0) {
                    // 保留画布坐标与未保存标注，显示器断开时将画布移回可见工作区。
                    let (m, k) = screen(self.area.x, self.area.y, false);
                    self.dpi = (m.w as f32 / self.area.w as f32).min(m.h as f32 / self.area.h as f32).min(1.);
                    if self.down.take().is_some() {
                        release_mouse();
                        if let Some(ed) = &mut self.ed {
                            ed.cancel_drag();
                        }
                    }
                    self.editor_dpi = k / self.dpi;
                    if let Some(ed) = &mut self.ed {
                        ed.flash = "显示区域有变化，已保留原选区和标注".into();
                        ed.scroll_pick = false;
                    }
                    records::log(&self.root, &format!("显示变化保留截图 显示比例={}", self.dpi));
                    self.area.x = m.x;
                    self.area.y = m.y;
                    self.paint()?
                } else if self.captured {
                    if m.wParam == WM_DISPLAYCHANGE as usize {
                        self.close()
                    }
                } else if self.ui.page == Page::Hidden {
                    self.probe_edge(None)?
                } else {
                    self.layout(Some([self.area.x, self.area.y]), false);
                    self.ui.reset_sprites();
                    self.paint()?
                }
            }
            EXPLORER_ITEM => {
                if let Some(path) = next_shell_file() {
                    self.explorer_menu(path)?
                }
            }
            id if id == TOOL_MSG && !self.captured => self.command(m.wParam)?,
            SHUT if self.ed.is_some() => self.close_editor()?,
            SHUT => self.close(),
            id if id == WM_APP + 13 => {
                // 安装器只可请求正常退出。编辑、回收或贴图保存失败时保留当前进程。
                if !self.captured
                    && !self.recorder.as_ref().is_some_and(record::Panel::has_work)
                    && self.ed.is_none()
                    && self.recycling.is_none()
                    && self.file_job.is_none()
                    && self.paste_job.is_none()
                    && !self.unsaved_notes()
                    && !self.toolbox.as_ref().is_some_and(|w| w.has_input())
                    && !self.detached.iter().any(tools::Toolbox::has_input)
                {
                    if self.pins_dirty {
                        self.save_pins();
                    }
                    if !self.pins_dirty && self.pin_batch.is_none() {
                        // 已有安装器正在接管更新，避免上次安排的退出安装同时启动。
                        self.pending_update = None;
                        unsafe { PostQuitMessage(0) }
                    }
                }
            }
            id if id == WM_APP + 10 && !self.captured => match m.lParam as u32 {
                WM_LBUTTONUP => self.toggle()?,
                WM_RBUTTONUP => self.tray_menu()?,
                WM_MBUTTONUP if !self.s.presenting => self.paste()?,
                _ => {}
            },
            id if id == WM_APP + 12 && !self.captured => self.open(Page::Home)?,
            _ => return Ok(false),
        }
        Ok(true)
    }
}
/// 校验当前实际绑定，解除的快捷键可以重新分配给其他操作。
fn parse_hotkey(value: &str, state: &State, index: usize) -> io::Result<(u32, u32)> {
    if value.trim().is_empty() {
        return Ok((0, 0));
    }
    let (mut code, mut mask) = (0, 0);
    for part in value.to_ascii_uppercase().split('+') {
        match part.trim() {
            "CTRL" => mask |= 2,
            "ALT" => mask |= 1,
            "SHIFT" => mask |= 4,
            "WIN" => mask |= 8,
            "SPACE" | "空格" if code == 0 => code = 32,
            "PRTSC" | "PRINTSCREEN" if code == 0 => code = 44,
            s if code == 0 && s.len() == 1 && s.as_bytes()[0].is_ascii_alphanumeric() => code = s.as_bytes()[0] as u32,
            s if code == 0 && s.starts_with('F') => {
                let n = s[1..]
                    .parse::<u32>()
                    .ok()
                    .filter(|n| (1..=24).contains(n))
                    .ok_or_else(|| io::Error::other("功能键范围为 F1 到 F24"))?;
                code = 111 + n
            }
            _ => return Err(io::Error::other("请使用修饰键和一个字母、数字或功能键")),
        }
    }
    if code == 0 || mask == 0 && code != 44 && !(112..=135).contains(&code) {
        return Err(io::Error::other("请使用组合键或功能键"));
    }
    if (0..SHORTCUTS.len()).any(|i| i != index && state.hotkey(i) == (code, mask))
        || state.scenes.iter().enumerate().any(|(i, s)| 40 + i != index && s.trigger_key == (code, mask))
    {
        return Err(io::Error::other("与晾衣架其他快捷键重复"));
    }
    Ok((code, mask))
}
fn ask_size(w: i32, h: i32) -> Option<(i32, i32)> {
    let s = input("像素尺寸 · 宽 × 高", &format!("{w} x {h}"), false)?;
    let (a, b) = s.split_once(['x', 'X', '×', ',', '，'])?;
    let (x, y) = (a.trim().parse::<i32>().ok()?, b.trim().parse::<i32>().ok()?);
    if x < 1 || y < 1 || x as i64 * y as i64 > 24_000_000 {
        error("尺寸超出范围");
        return None;
    }
    Some((x, y))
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

#[cfg(test)]
mod command_tests {
    use super::*;
    #[test]
    fn preview_anchor_avoids_offscreen_placement() {
        for work in [rect(0, 0, 1280, 700), rect(-1920, -500, 1920, 1080), rect(4, 3, 800, 500)] {
            let rack = rect(work.x, work.y, work.w, 180);
            let card = rect(0, 0, work.w * 2 / 3, work.h / 2);
            for mode in 0..5 {
                for point in [(work.x + 7, work.y + 12), (work.x + work.w - 5, work.y + work.h - 1)] {
                    let (x, y) = preview_position(mode, work, rack, card, point, 1.5);
                    assert!(work.hit(x, y) && work.hit(x + card.w - 1, y + card.h - 1));
                    if matches!(mode, 2 | 4) {
                        assert!(y >= rack.y + rack.h);
                    }
                }
            }
        }
    }
    #[test]
    fn panel_and_preview_stay_separate_across_scales() {
        for work in [
            rect(0, 0, 1920, 1128),
            rect(-1366, 0, 1366, 720),
            rect(0, -768, 1024, 768),
            rect(32, 48, 800, 560),
            rect(-3840, -1080, 3840, 2070),
        ] {
            for dpi in [1., 1.25, 1.5, 2., 3.] {
                for saved in [
                    None,
                    Some([work.x, work.y]),
                    Some([work.x + 70, work.y + 35]),
                    Some([700000, 700000]),
                    Some([-700000, -700000]),
                ] {
                    let (a, k) = panel_layout(work, dpi, saved, false);
                    assert!(work.hit(a.x, a.y) && work.hit(a.x + a.w - 1, a.y + a.h - 1));
                    assert_eq!(panel_layout(work, dpi, Some([a.x, a.y]), false), (a, k));
                    for height in [136, 178, 236, 692] {
                        let b = preview_slot(work, a, height, k);
                        assert!(b.w > 0 && b.h > 0 && work.hit(b.x, b.y) && work.hit(b.x + b.w - 1, b.y + b.h - 1));
                        assert!(b.x + b.w <= a.x || b.y + b.h <= a.y || b.x >= a.x + a.w || b.y >= a.y + a.h);
                        if a.y - work.y >= 80 {
                            assert_eq!(b.y, work.y);
                            assert_eq!(b.w, work.w)
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn scroll_controls_with_negative_coordinates() {
        let m = rect(-2560, -1440, 2560, 1440);
        for k in [1., 1.25, 1.5, 2.] {
            for region in [rect(-2400, -1400, 1250, 1300), rect(-2559, -1440, 1050, 1440), rect(-2500, -890, 2000, 520)]
            {
                let (bar, hidden, actual) = scroll_bar(m, region, k);
                assert!((1.0..=k).contains(&actual));
                assert!(!hidden && m.hit(bar.x, bar.y) && m.hit(bar.x + bar.w - 1, bar.y + bar.h - 1));
                assert!(
                    bar.x >= region.x + region.w
                        || bar.y >= region.y + region.h
                        || bar.x + bar.w <= region.x
                        || bar.y + bar.h <= region.y
                )
            }
            assert!(scroll_bar(m, m, k).1)
        }
    }
    #[test]
    fn scroll_mask_and_dock_never_touch_selection() {
        let _runtime = paint::Runtime::start().unwrap();
        let screen = rect(-1280, 190, 1280, 820);
        for region in [rect(-1280, 190, 610, 820), rect(-1150, 210, 1070, 540), rect(-500, 190, 500, 660)] {
            let mask = scroll_frame(screen, region).unwrap();
            let pixels = mask.pixels();
            for row in region.y..region.y + region.h {
                let i = ((row - screen.y) * screen.w + region.x - screen.x) as usize;
                assert!(pixels[i..i + region.w as usize].iter().all(|p| *p == 0));
            }
            assert!(pixels.contains(&0xff20b28b));
            let (bar, hidden, _) = scroll_bar(screen, region, 1.5);
            assert!(!hidden);
            assert!(
                bar.x + bar.w <= region.x
                    || bar.y + bar.h <= region.y
                    || bar.x >= region.x + region.w
                    || bar.y >= region.y + region.h
            );
        }
        assert!(scroll_frame(screen, rect(-1300, 190, 100, 100)).is_err());
        assert!(scroll_bar(screen, screen, 1.5).1);
    }
    #[test]
    fn cleanup_dates() {
        for day in ["2000-02-29", "2024-02-29", "2026-12-31"] {
            assert!(valid_date(day))
        }
        for day in ["1900-02-29", "2023-02-29", "2026-02-30", "2026-13-01", "2026-2-01", "2026-01-00"] {
            assert!(!valid_date(day))
        }
    }
    #[test]
    fn hotkey_conflicts() {
        let mut state = State::default();
        for s in ["Ctrl+Alt+S", "Ctrl+Alt+V", "S", "Ctrl", "Win+A+A", "F25"] {
            assert!(parse_hotkey(s, &state, 0).is_err())
        }
        assert_eq!(parse_hotkey(" shift + ctrl + f10 ", &state, 0).unwrap(), (121, 6));
        assert_eq!(parse_hotkey("F1", &state, 0).unwrap(), (112, 0));
        assert_eq!(parse_hotkey("Ctrl+Alt+Space", &state, 2).unwrap(), (32, 3));
        state.set_hotkey(3, (0, 0));
        assert_eq!(parse_hotkey("Ctrl+Alt+V", &state, 4).unwrap(), (86, 3));
        for binding in [(112, 0), (83, 3), (81, 6), (135, 9)] {
            let label = desk::key_label(binding.0, binding.1);
            assert_eq!(parse_hotkey(&label, &state, 1).unwrap(), binding)
        }
    }
    #[test]
    fn forward_exact_commands() {
        for (i, command) in COMMANDS.iter().enumerate() {
            let args: Vec<_> = command.split_whitespace().map(std::ffi::OsString::from).collect();
            assert_eq!(command_id(&args), Some(i));
        }
        assert_eq!(command_id(&["snip".into(), "--unknown".into()]), None)
    }
}
