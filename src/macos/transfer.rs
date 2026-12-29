//! Finder 拖放只提供复制，先协商目标，再由主控制器处理完整内容。
use crate::{macos::Bytes, native::*, App, Area};
use std::{cell::RefCell, io};
pub const RECEIVE: u32 = WM_APP + 32;
pub const OVER: u32 = WM_APP + 33;
pub enum Content {
    Files(Vec<String>),
    Url(String),
}
thread_local! {
    static INBOX:RefCell<std::collections::VecDeque<(POINT,Content)>>=const{RefCell::new(std::collections::VecDeque::new())};
    // 消息循环之外的 AppKit 拖放回调只读本次绘制的落点快照，避免重入可变的 App。
    static ZONE:RefCell<Zone>=const{RefCell::new(Zone::Off)};
}
enum Zone {
    Off,
    Edge,
    Panel,
    Rack(i32, f32, usize, usize, (i32, i32)),
}
pub fn target(page: crate::desk::Page, width: i32, dpi: f32, theme: usize, count: usize, gap: (i32, i32), edge: bool) {
    use crate::desk::Page;
    ZONE.with(|z| {
        *z.borrow_mut() = match page {
            Page::Hidden if edge => Zone::Edge,
            Page::Rack => Zone::Rack(width, dpi, theme, count, gap),
            Page::Home | Page::Images => Zone::Panel,
            _ => Zone::Off,
        }
    })
}
fn available(pt: POINT, release: bool) -> bool {
    ZONE.with(|zone| match *zone.borrow() {
        Zone::Off => false,
        Zone::Panel => true,
        Zone::Edge => !release,
        Zone::Rack(w, dpi, theme, count, gap) => crate::desk::drop_row(w, dpi, theme, count, pt.x, pt.y, gap).is_some(),
    })
}
pub fn take() -> Option<(POINT, Content)> {
    INBOX.with(|q| q.borrow_mut().pop_front())
}
extern "C" {
    fn cr_drop_target(h: HWND, enable: bool);
    fn cr_drag(payload: *const u8, n: usize, right: bool, cancel: Area, rack: Area) -> bool;
    fn cr_dropped(token: usize) -> Bytes;
}
#[no_mangle]
extern "C" fn cr_drop_allowed(x: i32, y: i32, release: bool) -> bool {
    available(POINT { x, y }, release)
}
/// 用隔离粘贴板让 AppKit 读回文件与网址，再由正常事件循环分发。
pub fn verify_drop(h: HWND, point: POINT, files: &[&str], text: Option<&str>, commit: bool) -> io::Result<u32> {
    extern "C" {
        fn cr_verify_delivery(win: HWND, json: *const u8, n: usize, x: i32, y: i32, commit: bool) -> bool;
    }
    let data = serde_json::to_vec(&text.map_or_else(|| files.to_vec(), |s| vec![s]))?;
    Ok(unsafe { cr_verify_delivery(h, data.as_ptr(), data.len(), point.x, point.y, commit) } as u32)
}
pub fn pending_drop() -> bool {
    extern "C" {
        fn cr_delivery_pending() -> bool;
    }
    unsafe { cr_delivery_pending() }
}
pub fn register(h: HWND) -> bool {
    unsafe { cr_drop_target(h, true) };
    true
}
pub fn revoke(h: HWND) {
    unsafe { cr_drop_target(h, false) }
}
pub fn drag_selection(
    value: &str,
    files: &[&str],
    link: bool,
    right: bool,
    (cancel, rack): (Area, Area),
) -> io::Result<bool> {
    let data = serde_json::to_vec(&(value, files, link))?;
    Ok(unsafe { cr_drag(data.as_ptr(), data.len(), right, cancel, rack) })
}
pub fn file_list(token: usize) -> (POINT, Vec<String>) {
    let data = unsafe { cr_dropped(token) }.take().unwrap_or_default();
    let (x, y, paths) = serde_json::from_slice::<(i32, i32, Vec<String>)>(&data).unwrap_or_default();
    (POINT { x, y }, paths)
}
pub(crate) fn receive(app: &mut App, hwnd: HWND, token: usize, x: i32, y: i32) -> io::Result<()> {
    if hwnd != app.h {
        let m = MSG { hwnd, message: DROP, wParam: token, pt: POINT { x, y }, ..unsafe { std::mem::zeroed() } };
        app.event(&m)?;
        return Ok(());
    }
    let (point, paths) = file_list(token);
    if paths.is_empty() {
        return Ok(());
    }
    let what = if paths.len() == 1 && crate::model::web(&paths[0]) {
        Content::Url(paths[0].clone())
    } else if paths.iter().all(|s| std::path::Path::new(s).is_absolute()) {
        Content::Files(paths)
    } else {
        return Err(io::Error::other("请拖入本机文件或有效网址"));
    };
    INBOX.with(|q| q.borrow_mut().push_back((point, what)));
    app.event(&MSG { hwnd, message: RECEIVE, ..unsafe { std::mem::zeroed() } })?;
    Ok(())
}
