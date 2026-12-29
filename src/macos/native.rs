//! AppKit 只投递数据，Rust 在主循环中消费事件，避免弹出菜单和文本输入时重入同一份 App。
//! 复用旧控制器的消息值和小型结构定义，不链接 Windows 动态库。
#![allow(non_snake_case)]
pub(crate) use crate::startup::startup;
use crate::{
    macos::{cpath, cstr, Bytes},
    model::wide,
    paint::{rect, Area, Canvas},
    records,
};
use std::{
    ffi::{c_char, c_void, CString},
    io,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
pub use windows_sys::Win32::{
    Foundation::{HANDLE, HINSTANCE, HMODULE, HWND, POINT, RECT, SYSTEMTIME},
    Graphics::Gdi::{HDC, HFONT},
    UI::{
        Input::KeyboardAndMouse::{MOD_NOREPEAT, TME_LEAVE, TRACKMOUSEEVENT},
        WindowsAndMessaging::{
            ES_AUTOHSCROLL, ES_AUTOVSCROLL, ES_MULTILINE, ES_NOHIDESEL, ES_READONLY, ES_WANTRETURN, GWLP_USERDATA,
            GWL_EXSTYLE, GWL_STYLE, HICON, HMENU, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCLIENT, HTLEFT, HTRIGHT,
            HTTOP, HTTOPLEFT, HTTOPRIGHT, HWND_TOPMOST, IDC_SIZEALL, IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE,
            IDC_SIZEWE, IDNO, IDYES, MB_DEFBUTTON3, MB_ICONINFORMATION, MB_ICONQUESTION, MB_ICONWARNING, MB_TOPMOST,
            MB_YESNO, MB_YESNOCANCEL, MSG, PM_REMOVE, SIZE_MINIMIZED, SM_CXDRAG, SM_CYDRAG, SWP_NOACTIVATE, SWP_NOMOVE,
            SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, SW_SHOWMAXIMIZED,
            SW_SHOWNORMAL, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WINDOWPLACEMENT, WM_APP, WM_CLOSE, WM_DISPLAYCHANGE,
            WM_DPICHANGED, WM_HOTKEY, WM_INPUT, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
            WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP,
            WM_SETFONT, WM_SETREDRAW, WM_SETTINGCHANGE, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_THEMECHANGED, WM_TIMER, WM_USER,
            WS_CHILD, WS_CLIPCHILDREN, WS_EX_ACCEPTFILES, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
            WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_OVERLAPPEDWINDOW, WS_POPUP, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
        },
    },
};
include!("../text_common.rs");

pub const SHUT: u32 = WM_APP + 3;
pub const RECLIP: u32 = WM_APP + 4;
pub const NEWTRAY: u32 = WM_APP + 5;
pub const CHANGE: u32 = WM_APP + 6;
pub const DROP: u32 = WM_APP + 7;
pub const CANCEL_DRAG: u32 = WM_APP + 8;
pub const OUTSIDE_SHOT: u32 = WM_APP + 35;
pub const PANEL_DEACTIVATED: u32 = WM_APP + 36;
pub const PANEL_SIZE: u32 = WM_APP + 37;
pub const PANEL_ACTIVATED: u32 = WM_APP + 38;
const QUIT_REQUEST: u32 = WM_APP + 199;
const CLIPBOARD_TICK: u32 = WM_APP + 200;
const FILE_EVENT: u32 = WM_APP + 201;

type Obj = *mut c_void;
/// 内部事件单独复制，禁止跨异步边界借用 NSEvent、剪贴板或输入法对象。
#[repr(C)]
#[derive(Default)]
struct Event {
    h: usize,
    kind: u32,
    key: usize,
    detail: isize,
    x: i32,
    y: i32,
    flags: u32,
}
extern "C" {
    fn cr_start(verify: bool) -> bool;
    fn cr_singleton(root: *const c_char, action: usize) -> i32;
    fn cr_event(out: *mut Event, wait: f64) -> bool;
    fn cr_pop(h: HWND, kind: u32, out: *mut Event) -> bool;
    fn cr_send(h: HWND, kind: u32, key: usize, data: isize);
    fn cr_pump_done();
    fn cr_window(label: *const c_char, r: Area, style: u32, kind: i32) -> HWND;
    fn cr_edit(h: HWND, r: Area, multi: bool, visible: bool, readonly: bool, tag: usize) -> HWND;
    fn cr_dispose(h: HWND);
    fn cr_show(h: HWND, mode: i32);
    fn cr_set(h: HWND, op: i32, v: isize);
    fn cr_get(h: HWND, op: i32) -> isize;
    fn cr_pos(h: HWND, normal: bool) -> Area;
    fn cr_move(h: HWND, r: Area, flags: u32) -> bool;
    fn cr_corner(h: HWND, radius: i32);
    fn cr_content(h: HWND, ctx: Obj) -> bool;
    fn cr_timer(h: HWND, id: usize, ms: u32) -> bool;
    fn cr_key(h: HWND, id: i32, flags: u32, key: u32) -> bool;
    fn cr_state(key: i32) -> bool;
    fn cr_get_text(h: HWND, data: *mut u16, n: i32) -> i32;
    fn cr_set_text(h: HWND, s: *const u16);
    fn cr_edit_command(h: HWND, cmd: u32, p: usize, v: isize) -> isize;
    fn cr_edit_font(h: HWND, size: i32, mono: bool) -> i32;
    fn cr_current(what: i32) -> HWND;
    fn cr_combo(h: HWND, op: i32) -> bool;
    fn cr_cursor_at(x: *mut i32, y: *mut i32);
    fn cr_screen(x: i32, y: i32, work: bool, scale: *mut f32, id: *mut u32, hz: *mut u32) -> Area;
    fn cr_display(n: usize, area: *mut Area, id: *mut u32) -> bool;
    fn cr_candidates(screen: Area) -> Bytes;
    fn cr_regions(window: usize, screen: Area, x: i32, y: i32, scroll: bool) -> Bytes;
    fn cr_target(area: Area) -> HWND;
    fn cr_scroll(h: HWND, x: i32, y: i32) -> bool;
    fn cr_menu() -> HMENU;
    fn cr_option(menu: HMENU, id: u32, label: *const c_char, checked: bool, child: HMENU);
    fn cr_popup(owner: HWND, menu: HMENU) -> u32;
    fn cr_alert(title: *const c_char, body: *const c_char, flags: u32) -> i32;
    fn cr_dialog(title: *const c_char, body: *const c_char, flags: u32, copy: *mut bool) -> Bytes;
    fn cr_pick(mode: i32, ext: *const c_char) -> Bytes;
    fn cr_tint(initial: u32) -> i64;
    fn cr_open(name: *const c_char, operation: i32) -> bool;
    fn cr_status(h: HWND, add: bool) -> bool;
    fn cr_app(h: HWND) -> Bytes;
    fn cr_path(kind: i32) -> Bytes;
    fn cr_clip_count() -> u32;
    fn cr_clip_flags() -> u32;
    fn cr_clip_read(kind: i32) -> Bytes;
    fn cr_clip_write(h: HWND, kind: i32, p: *const u8, n: usize, file: *const c_char, seq: u32) -> bool;
    fn cr_clip_watch(h: HWND, on: bool);
    fn cr_shot(h: HWND, on: bool);
    fn cr_focus_target(window: HWND) -> HWND;
    fn cr_paste(window: HWND, target: HWND) -> bool;
    fn cr_counts(a: *mut u32, b: *mut u32);
    fn cr_verify_window(h: HWND, path: *const c_char) -> bool;
}
pub fn init(_: HICON) -> io::Result<()> {
    if unsafe { cr_start(std::env::args_os().nth(1).is_some_and(|v| v == "--verify")) } {
        Ok(())
    } else {
        Err(io::Error::other("无法启动 AppKit"))
    }
}
pub fn start_instance(root: &Path, action: usize) -> io::Result<bool> {
    match unsafe { cr_singleton(cpath(root)?.as_ptr(), action) } {
        1 => Ok(true),
        0 => Ok(false),
        _ => Err(io::Error::other("无法锁定本机资料目录")),
    }
}
pub fn icon() -> HICON {
    null_mut()
}
pub fn tray(h: HWND, _icon: HICON, add: bool) -> bool {
    unsafe { cr_status(h, add) }
}
pub fn cursor() -> (i32, i32) {
    let (mut x, mut y) = (0, 0);
    unsafe { cr_cursor_at(&mut x, &mut y) };
    (x, y)
}
pub fn window(title: &str, extra: u32) -> io::Result<HWND> {
    let h = unsafe { cr_window(cstr(title).as_ptr(), rect(0, 0, 2, 2), extra | WS_EX_TOPMOST, 0) };
    if h.is_null() {
        Err(io::Error::other("无法创建窗口"))
    } else {
        Ok(h)
    }
}
pub fn topmost(h: HWND, on: bool) -> io::Result<()> {
    unsafe { cr_set(h, 1, on as isize) };
    Ok(())
}
pub fn panel_taskbar(h: HWND, panel: bool) -> io::Result<()> {
    unsafe { cr_set(h, 2, panel as isize) };
    Ok(())
}
pub fn show(h: HWND, active: bool) {
    unsafe { cr_show(h, if active { 1 } else { 2 }) }
}
pub fn hide(h: HWND) {
    unsafe { cr_show(h, 0) }
}
pub fn pos(h: HWND) -> Area {
    unsafe { cr_pos(h, false) }
}
pub fn move_to(h: HWND, x: i32, y: i32) {
    unsafe {
        cr_move(h, rect(x, y, 0, 0), SWP_NOSIZE | SWP_NOACTIVATE);
    }
}
pub fn shot_input(h: HWND, on: bool) -> io::Result<()> {
    unsafe { cr_shot(h, on) };
    Ok(())
}
pub fn resource_counts() -> (u32, u32) {
    let (mut a, mut b) = (0, 0);
    unsafe { cr_counts(&mut a, &mut b) };
    (a, b)
}
pub fn animations_enabled() -> bool {
    unsafe { cr_combo(null_mut(), 0) }
}
pub fn external_power() -> bool {
    unsafe { cr_combo(null_mut(), 1) }
}
pub fn in_presentation() -> bool {
    unsafe { cr_combo(null_mut(), 2) }
}
pub fn dark_mode(mode: usize) -> bool {
    mode == 1 || mode == 2 && unsafe { cr_combo(null_mut(), 3) }
}
pub fn composing(h: HWND) -> bool {
    unsafe { cr_combo(h, 4) }
}
pub fn device(x: i32, y: i32) -> String {
    let mut id = 0;
    unsafe { cr_screen(x, y, false, null_mut(), &mut id, null_mut()) };
    format!("display-{id}")
}
pub fn displays() -> Vec<(String, Area)> {
    let mut all = Vec::new();
    let mut r = Area::default();
    let mut id = 0;
    while all.len() < 32 && unsafe { cr_display(all.len(), &mut r, &mut id) } {
        all.push((format!("display-{id}"), r));
    }
    all
}
pub fn refresh_rate(r: Area) -> u32 {
    let mut hz = 60;
    unsafe { cr_screen(r.x, r.y, false, null_mut(), null_mut(), &mut hz) };
    hz.clamp(30, 165)
}
pub fn screen(x: i32, y: i32, work: bool) -> (Area, f32) {
    let mut dpi = 1.;
    let r = unsafe { cr_screen(x, y, work, &mut dpi, null_mut(), null_mut()) };
    (r, dpi.max(1.))
}
pub fn monitor(work: bool) -> (Area, f32) {
    let (x, y) = cursor();
    screen(x, y, work)
}
pub fn window_app(h: HWND) -> String {
    unsafe { cr_app(h) }.text().unwrap_or_default().to_lowercase()
}
pub fn clipboard_app() -> String {
    window_app(unsafe { GetForegroundWindow() })
}
pub fn candidates(screen: Area) -> Vec<(HWND, Area)> {
    let rows: Vec<(usize, i32, i32, i32, i32)> =
        unsafe { cr_candidates(screen) }.take().and_then(|data| serde_json::from_slice(&data).ok()).unwrap_or_default();
    rows.into_iter().map(|(h, x, y, w, height)| (h as HWND, rect(x, y, w, height))).collect()
}
pub fn accessible_regions(id: usize, screen: Area, (x, y): (i32, i32), parent: Area, scroll: bool) -> Vec<Area> {
    let rows: Vec<[i32; 4]> = unsafe { cr_regions(id, screen, x, y, scroll) }
        .take()
        .and_then(|v| serde_json::from_slice(&v).ok())
        .unwrap_or_default();
    rows.into_iter()
        .filter_map(|[a, b, w, h]| {
            let r = rect(a, b, w, h);
            let fits = if scroll { w >= 128 && h >= 120 } else { w >= 6 && h >= 6 };
            (fits && parent.hit(a, b) && parent.hit(a + w - 1, b + h - 1) && r.hit(x, y)).then_some(r)
        })
        .collect()
}
pub fn scroll_target(r: Area) -> HWND {
    unsafe { cr_target(r) }
}
pub fn scroll_step(h: HWND, p: POINT) -> bool {
    unsafe { cr_scroll(h, p.x, p.y) }
}

pub fn local_time(ms: u64) -> SYSTEMTIME {
    let Ok(t) = crate::macos::time_parts(ms.min(i64::MAX as u64) as i64, true) else {
        return unsafe { std::mem::zeroed() };
    };
    SYSTEMTIME {
        wYear: (t.tm_year + 1900) as u16,
        wMonth: (t.tm_mon + 1) as u16,
        wDay: t.tm_mday as u16,
        wDayOfWeek: t.tm_wday as u16,
        wHour: t.tm_hour as u16,
        wMinute: t.tm_min as u16,
        wSecond: t.tm_sec as u16,
        wMilliseconds: (ms % 1000) as u16,
    }
}
pub fn week_start() -> String {
    let t = crate::model::now();
    date(t.saturating_sub(u64::from((local_time(t).wDayOfWeek + 6) % 7) * 86400000))
}
pub fn date(ms: u64) -> String {
    let v = local_time(ms);
    format!("{:04}-{:02}-{:02}", v.wYear, v.wMonth, v.wDay)
}
pub fn local_stamp(ms: u64) -> String {
    let v = local_time(ms);
    format!("{:02}-{:02} {:02}:{:02}", v.wMonth, v.wDay, v.wHour, v.wMinute)
}

fn label(s: &str) -> CString {
    cstr(&crate::lang::label(s))
}
pub fn error(s: &str) {
    unsafe {
        cr_alert(c"晾衣架".as_ptr(), label(s).as_ptr(), 0);
    }
}
pub fn confirm(s: &str) -> bool {
    unsafe { cr_alert(c"晾衣架".as_ptr(), label(s).as_ptr(), MB_YESNO) == IDYES }
}
fn text_dialog(
    title: &str,
    value: &str,
    multi: bool,
    record: bool,
    note: bool,
    read_only: bool,
    secret: bool,
) -> Option<(String, bool)> {
    let flags = u32::from(multi)
        | u32::from(record) << 1
        | u32::from(note) << 2
        | u32::from(read_only) << 3
        | u32::from(secret) << 4;
    let mut copy = false;
    unsafe { cr_dialog(label(title).as_ptr(), cstr(value).as_ptr(), flags, &mut copy) }.text().map(|v| (v, copy))
}
/// 原生多行编辑框保留输入法、选区、粘贴和系统撤销行为。Esc 取消，Ctrl+Enter 确认。
pub fn input(title: &str, value: &str, multi: bool) -> Option<String> {
    input_dialog(title, value, multi, false)
}
/// 快捷键在编辑框有焦点时录入，仍然允许手工输入。只有确认后才修改全局注册。
pub fn input_dialog(title: &str, value: &str, multi: bool, record_keys: bool) -> Option<String> {
    edit_dialog(title, value, multi, record_keys, false, false).map(|(text, _)| text)
}
/// 识别结果只交给原生只读文本框，关闭时不回传正文，也不改动剪贴板。
pub fn show_qr(results: &[String]) -> io::Result<()> {
    let title = format!("二维码 · {} 条结果    只读，选中后可按 Ctrl+C 复制", results.len());
    let value = results.join("\n\n────────────\n\n");
    edit_dialog(&title, &value, true, false, false, true)
        .map(|_| ())
        .ok_or_else(|| io::Error::other("无法显示二维码结果"))
}
/// 便签才显示两个保存动作，避免普通输入框误写剪贴板。
pub fn edit_dialog(
    title: &str,
    value: &str,
    multi: bool,
    record_keys: bool,
    note: bool,
    read_only: bool,
) -> Option<(String, bool)> {
    text_dialog(title, value, multi, record_keys, note, read_only, false)
}
/// 不回填已有密钥，输入仅交给 macOS 钥匙串。
pub fn key_dialog() -> Option<String> {
    text_dialog("翻译服务密钥 · 留空移除，Esc 取消", "", false, false, false, false, true).map(|(s, _)| s)
}
pub fn pick_ink(_: HWND, ink: u32, _recent: &[u32]) -> Option<u32> {
    unsafe { cr_tint(ink) }.try_into().ok()
}
pub fn choose(save: bool, ext: &str) -> Option<String> {
    unsafe { cr_pick(i32::from(save), cstr(ext).as_ptr()) }.text()
}
pub fn choose_many(images: bool) -> io::Result<Vec<String>> {
    let Some(v) = unsafe { cr_pick(if images { 3 } else { 2 }, null()) }.take() else { return Ok(vec![]) };
    Ok(serde_json::from_slice(&v)?)
}
pub fn directory() -> Option<String> {
    select_directory("选择文件夹")
}
pub fn select_directory(title: &str) -> Option<String> {
    unsafe { cr_pick(4, label(title).as_ptr()) }.text()
}
pub fn system_tool(id: usize) -> io::Result<()> {
    if unsafe { cr_open(null(), id as i32) } {
        Ok(())
    } else {
        Err(io::Error::other("系统工具不可用"))
    }
}
pub fn shell(file: &str, args: Option<&str>) -> bool {
    if file == "explorer.exe" {
        let Some(p) = args.and_then(|v| v.strip_prefix("/select,")).map(|v| v.trim_matches('"')) else { return false };
        return unsafe { cr_open(cstr(p).as_ptr(), 1) };
    }
    unsafe { cr_open(cstr(file).as_ptr(), 0) }
}
pub fn screenshots() -> Option<PathBuf> {
    unsafe { cr_path(0) }.text().map(PathBuf::from)
}
pub fn quick_save(image: &Canvas) -> io::Result<PathBuf> {
    let root = unsafe { cr_path(1) }.text().ok_or_else(|| io::Error::other("无法获取图片目录"))?;
    let dir = PathBuf::from(root).join("晾衣架");
    std::fs::create_dir_all(&dir)?;
    Ok(PathBuf::from(records::store_png_in(&dir, &image.png()?)?))
}
pub fn recycle(file: &str) -> bool {
    unsafe { cr_open(cstr(file).as_ptr(), 2) }
}
pub unsafe fn CreatePopupMenu() -> HMENU {
    cr_menu()
}
pub fn append_commands(menu: HMENU, rows: &[(u32, &str, bool)]) {
    for &(id, text, on) in rows {
        unsafe { cr_option(menu, id, label(text).as_ptr(), on, null_mut()) }
    }
}
pub fn append_group(root: HMENU, title: &str, rows: &[(u32, &str, bool)]) -> io::Result<()> {
    let child = unsafe { cr_menu() };
    append_commands(child, rows);
    unsafe { cr_option(root, 0, label(title).as_ptr(), false, child) };
    Ok(())
}
pub fn content_menu(owner: HWND, rows: &[(u32, &str, bool)]) -> u32 {
    let menu = unsafe { cr_menu() };
    for &(id, text, on) in rows {
        unsafe { cr_option(menu, id, cstr(text).as_ptr(), on, null_mut()) }
    }
    show_menu(owner, menu)
}
pub fn popup(owner: HWND, rows: &[(u32, &str, bool)]) -> u32 {
    let menu = unsafe { cr_menu() };
    append_commands(menu, rows);
    show_menu(owner, menu)
}
pub fn show_menu(owner: HWND, h: HMENU) -> u32 {
    unsafe { cr_popup(owner, h) }
}

// 系统剪贴板按变更序号读取。主动粘贴和自动收集分开，保留排除程序和自有内容标记。
pub enum Clip {
    Image(Canvas),
    Text(String),
}
pub enum Collected {
    Image(i32, i32, Vec<u32>),
    Text(String),
}
pub unsafe fn GetClipboardSequenceNumber() -> u32 {
    cr_clip_count()
}
pub unsafe fn GetClipboardOwner() -> HWND {
    cr_current(3)
}
pub unsafe fn AddClipboardFormatListener(h: HWND) {
    cr_clip_watch(h, true)
}
pub unsafe fn RemoveClipboardFormatListener(h: HWND) {
    cr_clip_watch(h, false)
}
pub fn plain_text() -> Option<String> {
    unsafe { cr_clip_read(1) }.text()
}
pub fn copied_files() -> Option<Vec<String>> {
    unsafe { cr_clip_read(3) }.take().and_then(|v| serde_json::from_slice(&v).ok())
}
pub fn copy_text(owner: HWND, s: &str) -> bool {
    unsafe { cr_clip_write(owner, 1, s.as_ptr(), s.len(), null(), cr_clip_count()) }
}
pub fn copy_paths(owner: HWND, files: &[&str]) -> bool {
    let Ok(b) = serde_json::to_vec(files) else { return false };
    unsafe { cr_clip_write(owner, 3, b.as_ptr(), b.len(), null(), cr_clip_count()) }
}
pub fn clear_matching(owner: HWND, seq: u32) -> Option<bool> {
    if unsafe { cr_clip_count() } != seq {
        return Some(false);
    }
    Some(unsafe { cr_clip_write(owner, 0, null(), 0, null(), seq) })
}
pub fn copy_image(owner: HWND, image: &Canvas, path: Option<&str>) -> bool {
    let sequence = unsafe { GetClipboardSequenceNumber() };
    copy_ready(owner, image, path, image.png().ok().as_deref(), sequence)
}
/// 大图可提前在后台编码，写入时持有系统剪贴板再核对序号，避免覆盖用户刚复制的内容。
pub fn copy_ready(owner: HWND, image: &Canvas, path: Option<&str>, png: Option<&[u8]>, sequence: u32) -> bool {
    let own;
    let png = if let Some(b) = png {
        b
    } else {
        let Ok(data) = image.png() else { return false };
        own = data;
        &own
    };
    let name = path.map(cstr);
    unsafe { cr_clip_write(owner, 2, png.as_ptr(), png.len(), name.as_ref().map_or(null(), |v| v.as_ptr()), sequence) }
}
fn excluded(names: &[String]) -> bool {
    if names.is_empty() {
        return false;
    }
    let name = clipboard_app();
    name.is_empty() || names.iter().any(|n| name.eq_ignore_ascii_case(n))
}
pub fn image_offer(names: &[String]) -> Option<u32> {
    if excluded(names) {
        return None;
    }
    let f = unsafe { cr_clip_flags() };
    (f & 2 != 0 && f & 8 == 0).then(|| unsafe { cr_clip_count() })
}
pub fn read_clip(auto: bool, pictures: bool, text: bool) -> Option<Clip> {
    read_clip_filtered(auto, pictures, text, &[])
}
pub fn read_clip_filtered(auto: bool, pictures: bool, text: bool, names: &[String]) -> Option<Clip> {
    if auto && excluded(names) {
        return None;
    }
    let f = unsafe { cr_clip_flags() };
    if f & 8 != 0 || auto && f & 4 != 0 {
        return None;
    }
    if pictures && f & 2 != 0 {
        let bytes = unsafe { cr_clip_read(2) }.take()?;
        return Canvas::memory(&bytes, 32768).ok().map(Clip::Image);
    }
    if text && f & 1 != 0 {
        return plain_text().map(Clip::Text);
    }
    None
}
pub fn clipboard_read(
    sequence: u32,
    excluded: Vec<String>,
    pictures: bool,
    text: bool,
) -> io::Result<std::thread::JoinHandle<Option<Collected>>> {
    read_worker(sequence, true, excluded, pictures, text)
}
pub fn read_worker(
    seq: u32,
    auto: bool,
    names: Vec<String>,
    pictures: bool,
    text: bool,
) -> io::Result<std::thread::JoinHandle<Option<Collected>>> {
    // NSPasteboard 在主线程取得不可变副本，大图片解码转交后台，提交前再次比对序号。
    let flags = unsafe { cr_clip_flags() };
    let allowed = unsafe { cr_clip_count() } == seq && flags & 8 == 0 && (!auto || !excluded(&names) && flags & 4 == 0);
    let img = allowed && pictures && flags & 2 != 0;
    let bytes = if img { unsafe { cr_clip_read(2) }.take() } else { None };
    let value = if allowed && !img && text && flags & 1 != 0 { plain_text() } else { None };
    std::thread::Builder::new().name("clipboard".into()).spawn(move || {
        if let Some(data) = bytes {
            let image = Canvas::memory(&data, 32768).ok()?;
            return Some(Collected::Image(image.w, image.h, image.pixels().to_vec()));
        }
        value.map(Collected::Text)
    })
}
pub fn paste_target() -> Option<(HWND, HWND)> {
    let h = unsafe { GetForegroundWindow() };
    let target = unsafe { cr_focus_target(h) };
    (!target.is_null()).then_some((h, target))
}
pub fn image_target() -> Option<(usize, usize)> {
    paste_target().map(|(a, b)| (a as usize, b as usize))
}
pub fn paste_to((h, field): (HWND, HWND)) -> bool {
    unsafe { cr_paste(h, field) }
}
pub fn drag_out(path: &str, right: bool, cancel: Option<(Area, Area)>) -> io::Result<bool> {
    crate::transfer::drag_selection(path, &[path], false, right, cancel.unwrap_or_default())
}
pub fn drop_files(token: usize) -> (POINT, Vec<String>) {
    crate::transfer::file_list(token)
}
/// 仅验收进程投递本应用编辑器的按键。外部窗口和系统输入状态不受影响。
pub fn verify_key(h: HWND, key: usize, ctrl: bool) -> io::Result<()> {
    extern "C" {
        fn cr_verify_key(h: HWND, vk: usize, command: bool) -> bool;
    }
    if unsafe { cr_verify_key(h, key, ctrl) } {
        Ok(())
    } else {
        Err(io::Error::other("编辑器按键投递失败"))
    }
}
pub fn verify_menu(h: HWND, open: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
    extern "C" {
        fn cr_select_first(h: HWND);
    }
    unsafe {
        cr_select_first(h);
    }
    let result = open();
    unsafe {
        cr_select_first(null_mut());
    }
    result
}
/// 检查 AppKit 面板的真实层级、最小化和窗口切换行为。
pub fn panel_status(h: HWND, panel: bool) -> bool {
    unsafe { cr_combo(h, if panel { 5 } else { 6 }) }
}
pub fn verify_line(h: HWND) -> bool {
    extern "C" {
        fn cr_verify_line(h: HWND) -> bool;
    }
    unsafe { cr_verify_line(h) }
}
pub fn verify_color_key(h: HWND, shift: bool) -> bool {
    extern "C" {
        fn cr_verify_color_key(h: HWND, shift: bool) -> bool;
    }
    unsafe { cr_verify_color_key(h, shift) }
}
pub fn verify_hotkey() -> bool {
    extern "C" {
        fn cr_verify_hotkey() -> bool;
    }
    unsafe { cr_verify_hotkey() }
}
pub fn verify_pin_menu(menu: HMENU) -> bool {
    extern "C" {
        fn cr_verify_pin_menu(menu: HMENU) -> bool;
    }
    unsafe { cr_verify_pin_menu(menu) }
}
pub fn verify_cancel() -> bool {
    extern "C" {
        fn cr_verify_cancel() -> bool;
    }
    unsafe { cr_verify_cancel() }
}
pub fn verify_file_drop(window: HWND, path: &Path) -> io::Result<()> {
    extern "C" {
        fn cr_verify_drop(h: HWND, file: *const c_char) -> bool;
    }
    if unsafe { cr_verify_drop(window, cpath(path)?.as_ptr()) } {
        Ok(())
    } else {
        Err(io::Error::other("无法投递原生文件"))
    }
}
pub fn snapshot(window: HWND, path: &Path) -> io::Result<()> {
    if unsafe { cr_verify_window(window, cpath(path)?.as_ptr()) } {
        Ok(())
    } else {
        Err(io::Error::other("无法导出验收窗口"))
    }
}

pub unsafe fn GetActiveWindow() -> HWND {
    cr_current(0)
}
pub unsafe fn GetForegroundWindow() -> HWND {
    cr_current(1)
}
pub unsafe fn GetFocus() -> HWND {
    cr_current(2)
}
pub unsafe fn SetFocus(h: HWND) {
    cr_set(h, 3, 1)
}
/// 激活本进程面板，使用 AppKit 的实际第一响应者核对切页焦点。
pub unsafe fn SetActiveWindow(h: HWND) {
    cr_set(h, 4, 1);
}
pub unsafe fn SetForegroundWindow(h: HWND) {
    cr_set(h, 4, 1)
}
pub unsafe fn SetCapture(h: HWND) {
    cr_set(h, 5, 1)
}
pub unsafe fn GetCapture() -> HWND {
    cr_current(5)
}
pub unsafe fn ReleaseCapture() {
    cr_set(null_mut(), 5, 0)
}
pub unsafe fn IsWindow(h: HWND) -> i32 {
    cr_get(h, 0) as i32
}
pub unsafe fn IsWindowVisible(h: HWND) -> i32 {
    cr_get(h, 1) as i32
}
pub unsafe fn IsIconic(h: HWND) -> i32 {
    cr_get(h, 2) as i32
}
pub unsafe fn IsZoomed(h: HWND) -> i32 {
    cr_get(h, 3) as i32
}
pub unsafe fn GetDpiForWindow(h: HWND) -> u32 {
    cr_get(h, 4) as u32
}
pub unsafe fn GetWindowThreadProcessId(h: HWND, id: &mut u32) -> u32 {
    *id = cr_get(h, 5) as u32;
    *id
}
pub unsafe fn IsHungAppWindow(h: HWND) -> i32 {
    (cr_get(h, 0) == 0) as i32
}
pub unsafe fn GetWindowLongPtrW(h: HWND, index: i32) -> isize {
    cr_get(h, index)
}
pub unsafe fn GetWindowLongW(h: HWND, index: i32) -> i32 {
    cr_get(h, index) as i32
}
pub unsafe fn SetWindowLongPtrW(h: HWND, index: i32, value: isize) {
    cr_set(h, index, value)
}
pub unsafe fn GetDoubleClickTime() -> u32 {
    cr_get(null_mut(), 6) as u32
}
pub unsafe fn GetSystemMetricsForDpi(_index: i32, dpi: u32) -> i32 {
    (4 * dpi / 96) as i32
}
pub unsafe fn GetKeyState(k: i32) -> i16 {
    if cr_state(k) {
        -1
    } else {
        0
    }
}
pub unsafe fn GetAsyncKeyState(k: i32) -> i16 {
    GetKeyState(k)
}
pub unsafe fn GetLastError() -> u32 {
    cr_get(null_mut(), 7) as u32
}
pub unsafe fn DestroyWindow(h: HWND) {
    cr_dispose(h)
}
pub unsafe fn ShowWindow(h: HWND, cmd: i32) {
    cr_show(
        h,
        match cmd {
            SW_HIDE => 0,
            SW_MINIMIZE => 3,
            SW_MAXIMIZE => 4,
            SW_RESTORE => 5,
            _ => 1,
        },
    )
}
pub unsafe fn SetWindowDisplayAffinity(h: HWND, mask: u32) -> i32 {
    cr_set(h, 6, mask as isize);
    IsWindow(h)
}
pub unsafe fn GetClientRect(h: HWND, rect: &mut RECT) -> i32 {
    let r = pos(h);
    *rect = RECT { left: 0, top: 0, right: r.w, bottom: r.h };
    IsWindow(h)
}
pub unsafe fn ClientToScreen(h: HWND, p: &mut POINT) {
    let r = pos(h);
    p.x += r.x;
    p.y += r.y;
}
pub unsafe fn GetWindowPlacement(h: HWND, p: &mut WINDOWPLACEMENT) -> i32 {
    let r = cr_pos(h, true);
    p.rcNormalPosition = RECT { left: r.x, top: r.y, right: r.x + r.w, bottom: r.y + r.h };
    p.showCmd = if IsZoomed(h) != 0 { SW_SHOWMAXIMIZED as u32 } else { SW_SHOWNORMAL as u32 };
    IsWindow(h)
}
pub unsafe fn SetWindowPlacement(h: HWND, p: &WINDOWPLACEMENT) -> i32 {
    let b = p.rcNormalPosition;
    if !cr_move(h, rect(b.left, b.top, b.right - b.left, b.bottom - b.top), 0) {
        return 0;
    }
    cr_show(h, if p.showCmd == SW_SHOWMAXIMIZED as u32 { 4 } else { 1 });
    1
}
pub unsafe fn SetWindowPos(h: HWND, z: HWND, x: i32, y: i32, w: i32, height: i32, flags: u32) -> i32 {
    if z == HWND_TOPMOST {
        cr_set(h, 1, 1)
    }
    cr_move(h, rect(x, y, w, height), flags) as i32
}
pub unsafe fn MoveWindow(h: HWND, x: i32, y: i32, w: i32, height: i32, _paint: i32) -> i32 {
    cr_move(h, rect(x, y, w, height), 0) as i32
}
pub unsafe fn GetWindowTextLengthW(h: HWND) -> i32 {
    cr_get_text(h, null_mut(), 0)
}
pub unsafe fn GetWindowTextW(h: HWND, ptr: *mut u16, n: i32) -> i32 {
    cr_get_text(h, ptr, n)
}
pub unsafe fn SetWindowTextW(h: HWND, s: *const u16) {
    cr_set_text(h, s)
}
pub unsafe fn SendMessageW(h: HWND, msg: u32, p: usize, data: isize) -> isize {
    cr_edit_command(h, msg, p, data)
}
pub unsafe fn PostMessageW(h: HWND, msg: u32, p: usize, data: isize) {
    cr_send(h, msg, p, data)
}
pub unsafe fn PostQuitMessage(_: i32) {
    cr_send(null_mut(), WM_QUIT, 0, 0)
}
pub unsafe fn SetTimer(
    h: HWND,
    id: usize,
    ms: u32,
    _cb: Option<unsafe extern "system" fn(HWND, u32, usize, u32)>,
) -> usize {
    if cr_timer(h, id, ms.max(1)) {
        id
    } else {
        0
    }
}
pub unsafe fn KillTimer(h: HWND, id: usize) -> i32 {
    cr_timer(h, id, 0) as i32
}
pub unsafe fn RegisterHotKey(h: HWND, id: i32, flags: u32, key: u32) -> i32 {
    cr_key(h, id, flags, key) as i32
}
pub unsafe fn UnregisterHotKey(h: HWND, id: i32) -> i32 {
    cr_key(h, id, 0, 0) as i32
}
pub unsafe fn LoadCursorW(_: HINSTANCE, icon: *const u16) -> usize {
    icon as usize
}
pub unsafe fn SetCursor(id: usize) {
    cr_set(null_mut(), 7, id as isize)
}
pub fn scrollbar(h: HWND, v: bool) {
    unsafe { cr_set(h, 8, v as isize) }
}
pub fn edit_font(h: HWND, size: i32, mono: bool) -> i32 {
    unsafe { cr_edit_font(h, size, mono) }
}
pub fn rich_text() -> HMODULE {
    std::ptr::dangling_mut::<u8>().cast()
}
pub unsafe fn InvalidateRect(h: HWND, _r: *const RECT, _erase: i32) {
    cr_set(h, 9, 1)
}
pub unsafe fn UpdateWindow(h: HWND) {
    cr_set(h, 9, 2)
}
pub unsafe fn FlashWindow(h: HWND, on: i32) -> i32 {
    cr_set(h, 10, on as isize);
    1
}
pub unsafe fn GdiFlush() {
    cr_set(null_mut(), 11, 0)
}
pub unsafe fn TrackMouseEvent(track: &mut TRACKMOUSEEVENT) -> i32 {
    cr_set(track.hwndTrack, 12, 1);
    IsWindow(track.hwndTrack)
}
pub unsafe fn MessageBoxW(_: HWND, body: *const u16, title: *const u16, flags: u32) -> i32 {
    cr_alert(label(&read_wide(title)).as_ptr(), label(&read_wide(body)).as_ptr(), flags)
}
unsafe fn read_wide(s: *const u16) -> String {
    if s.is_null() {
        return String::new();
    }
    let mut n = 0;
    while *s.add(n) != 0 {
        n += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(s, n))
}
pub unsafe fn SetPropW(h: HWND, name: *const u16, v: HANDLE) -> i32 {
    if read_wide(name).ends_with(".Dark") {
        cr_set(h, 13, 1);
        1
    } else {
        cr_content(h, v) as i32
    }
}
pub unsafe fn RemovePropW(h: HWND, name: *const u16) {
    if read_wide(name).ends_with(".Dark") {
        cr_set(h, 13, 0)
    } else {
        cr_content(h, null_mut());
    }
}
pub unsafe fn CreateRoundRectRgn(_: i32, _: i32, _: i32, _: i32, r: i32, _: i32) -> Obj {
    (r.max(1) as usize) as Obj
}
pub unsafe fn SetWindowRgn(h: HWND, r: Obj, _: i32) -> i32 {
    cr_corner(h, (r as usize / 2) as i32);
    1
}
/// 兼容共享编辑控件的字体调用，仅需字号和等宽标志。
#[allow(clippy::too_many_arguments)] // 与已有 Windows 调用签名一致。
pub unsafe fn CreateFontW(
    height: i32,
    _w: i32,
    _a: i32,
    _b: i32,
    _weight: i32,
    _i: u32,
    _u: u32,
    _s: u32,
    _ch: u32,
    _op: u32,
    _cp: u32,
    _q: u32,
    _pitch: u32,
    name: *const u16,
) -> HFONT {
    let sz = height.unsigned_abs().clamp(1, 1000) as usize;
    ((sz << 1) | usize::from(read_wide(name) == "Consolas")) as HFONT
}
pub unsafe fn DeleteObject(_obj: Obj) -> i32 {
    1
}
/// 共享窗口创建参数按用途交给 AppKit 面板或文本控件。
#[allow(clippy::too_many_arguments)] // 与已有 Windows 调用签名一致。
pub unsafe fn CreateWindowExW(
    extra: u32,
    _class: *const u16,
    title: *const u16,
    style: u32,
    x: i32,
    y: i32,
    w: i32,
    height: i32,
    parent: HWND,
    tag: HMENU,
    _instance: HINSTANCE,
    _param: *const c_void,
) -> HWND {
    let r = rect(x, y, w, height);
    if style & WS_CHILD != 0 {
        return cr_edit(
            parent,
            r,
            style & ES_MULTILINE as u32 != 0,
            style & WS_VISIBLE != 0,
            style & ES_READONLY as u32 != 0,
            tag as usize,
        );
    }
    cr_window(cstr(&read_wide(title)).as_ptr(), r, extra, if extra & WS_EX_TOOLWINDOW != 0 { 2 } else { 1 })
}
pub fn search_edit(owner: HWND, r: Area, value: &str, dpi: f32) -> io::Result<(HWND, HFONT)> {
    let p = pos(owner);
    let field = unsafe { cr_edit(owner, r.shifted(-p.x, -p.y), false, true, false, 0) };
    if field.is_null() {
        return Err(io::Error::other("无法创建输入框"));
    }
    edit_font(field, (16. * dpi) as i32, false);
    unsafe {
        SetWindowTextW(field, wide(value).as_ptr());
        SetForegroundWindow(owner);
        SetFocus(field);
        SendMessageW(field, 0xb1, 0, -1);
    }
    Ok((field, null_mut()))
}
fn message(e: Event) -> MSG {
    MSG {
        hwnd: e.h as HWND,
        message: e.kind,
        wParam: e.key,
        lParam: e.detail,
        pt: POINT { x: e.x, y: e.y },
        ..unsafe { std::mem::zeroed() }
    }
}
pub unsafe fn PeekMessageW(m: &mut MSG, h: HWND, lo: u32, hi: u32, _remove: u32) -> i32 {
    let mut e = Event::default();
    if lo != hi || !cr_pop(h, lo, &mut e) {
        return 0;
    }
    *m = message(e);
    1
}
impl crate::App {
    /// 事件泵在 AppKit 返回后才借用控制器。事件和位图在同一主线程提交，重绘不唤醒闲置应用。
    pub(super) fn dispatch(&mut self, until: Option<Instant>) -> io::Result<bool> {
        if self.shot_until.is_some_and(|t| t <= Instant::now()) {
            self.dismiss_shot()
        }
        if self.frame_pending && self.frame_at.elapsed() >= self.frame_period {
            self.frame_pending = false;
            self.tick_frame()?;
        }
        let mut wait = until.map_or(Duration::from_secs(30), |t| t.saturating_duration_since(Instant::now()));
        if self.frame_pending {
            wait = wait.min(self.frame_period.saturating_sub(self.frame_at.elapsed()))
        }
        if let Some(t) = self.shot_until {
            wait = wait.min(t.saturating_duration_since(Instant::now()))
        }
        let mut e = Event::default();
        if !unsafe { cr_event(&mut e, wait.as_secs_f64()) } {
            return Ok(true);
        }
        let result = match e.kind {
            WM_QUIT => Ok(false),
            QUIT_REQUEST => self.action(crate::Act::Quit).map(|_| true),
            CLIPBOARD_TICK => self.event(&message(Event { kind: RECLIP, ..e })).map(|_| true),
            FILE_EVENT => crate::transfer::receive(self, e.h as HWND, e.key, e.x, e.y).map(|_| true),
            _ => self.event(&message(e)).map(|_| true),
        };
        unsafe {
            cr_pump_done();
        }
        result
    }
}
