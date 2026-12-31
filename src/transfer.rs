//! 原生 OLE 拖放。接收时只协商链接或复制，不移动原件。主窗口异步领取内容，不跨线程持有 COM 指针。
use crate::native::*;
use std::{
    cell::RefCell,
    ffi::c_void,
    io,
    mem::{transmute, zeroed},
    ptr::{null, null_mut},
    sync::atomic::{AtomicU32, Ordering},
};
use windows_sys::{
    core::GUID,
    Win32::{
        System::{Com::*, DataExchange::RegisterClipboardFormatW, Memory::*, Ole::*},
        UI::Shell::*,
    },
};
type Obj = *mut c_void;
const DATA: GUID = GUID::from_u128(0x0000010e_0000_0000_c000_000000000046);
const TARGET: GUID = GUID::from_u128(0x00000122_0000_0000_c000_000000000046);
const UNKNOWN: GUID = GUID::from_u128(0x00000000_0000_0000_c000_000000000046);
pub const RECEIVE: u32 = WM_APP + 32;
pub const OVER: u32 = WM_APP + 33;
pub enum Content {
    Files(Vec<String>),
    Url(String),
    Text(String),
}
thread_local! {
    static INBOX:RefCell<std::collections::VecDeque<(POINT,Content,Option<usize>)>>=const{RefCell::new(std::collections::VecDeque::new())};
    // 消息循环之外的 OLE 回调只读本次绘制的落点快照，避免重入可变的 App。
    static ZONE:RefCell<Zone>=const{RefCell::new(Zone::Off)};
    static TEXT:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};
    // 保留本帧可投放按钮的位置。OLE 会先发离开再由主循环接收，松手目标随数据一起投递。
    static BUTTONS:RefCell<Vec<(crate::Area,usize)>>=const{RefCell::new(Vec::new())};
}
enum Zone {
    Off,
    Edge,
    Panel,
    Rack(i32, f32, usize, usize, (i32, i32)),
}
pub fn target(page: crate::desk::Page, width: i32, dpi: f32, theme: usize, count: usize, gap: (i32, i32), edge: bool) {
    use crate::desk::Page;
    BUTTONS.with_borrow_mut(Vec::clear);
    TEXT.set(false);
    ZONE.with(|z| {
        *z.borrow_mut() = match page {
            Page::Hidden if edge => Zone::Edge,
            Page::Rack => Zone::Rack(width, dpi, theme, count, gap),
            Page::Home | Page::Images => Zone::Panel,
            _ => Zone::Off,
        }
    })
}
pub fn actions(allow_text: bool, hits: &crate::desk::Hits, dpi: f32, deck: bool) {
    TEXT.set(allow_text && !deck);
    BUTTONS.with_borrow_mut(|buttons| {
        for &(r, a) in hits {
            let id = match a {
                crate::Act::DropTool(id) if !deck => id,
                crate::Act::DeckKey(k) if deck => 300 + k as usize,
                _ => continue,
            };
            let scale = |v: i32| (dpi * v as f32).round() as i32;
            buttons.push((crate::rect(scale(r.x), scale(r.y), scale(r.w), scale(r.h)), id));
        }
    });
}
fn button(pt: POINT) -> Option<usize> {
    BUTTONS.with_borrow(|v| v.iter().find(|(r, _)| r.hit(pt.x, pt.y)).map(|(_, i)| *i))
}
fn effect(allowed: u32) -> u32 {
    if allowed & DROPEFFECT_LINK != 0 {
        DROPEFFECT_LINK
    } else {
        allowed & DROPEFFECT_COPY
    }
}
fn available(pt: POINT, release: bool) -> bool {
    ZONE.with(|zone| match *zone.borrow() {
        Zone::Off => false,
        Zone::Panel => BUTTONS.with_borrow(|v| v.is_empty()) || button(pt).is_some(),
        Zone::Edge => !release,
        Zone::Rack(w, dpi, theme, count, gap) => {
            button(pt).is_some() || crate::desk::drop_row(w, dpi, theme, count, pt.x, pt.y, gap).is_some()
        }
    })
}
pub fn take() -> Option<(POINT, Content, Option<usize>)> {
    INBOX.with(|q| q.borrow_mut().pop_front())
}
fn format(kind: u16) -> FORMATETC {
    FORMATETC { cfFormat: kind, ptd: null_mut(), dwAspect: DVASPECT_CONTENT, lindex: -1, tymed: TYMED_HGLOBAL as u32 }
}
unsafe fn slot(p: Obj, i: usize) -> usize {
    *(*(p as *const *const usize)).add(i)
}
unsafe fn set_text(p: Obj, kind: u16, value: &str) -> io::Result<()> {
    let raw = crate::model::wide(value);
    set_data(p, kind, std::slice::from_raw_parts(raw.as_ptr().cast(), raw.len() * 2))
}
unsafe fn set_data(p: Obj, kind: u16, raw: &[u8]) -> io::Result<()> {
    let handle = GlobalAlloc(GMEM_MOVEABLE, raw.len());
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    let mem = GlobalLock(handle);
    if mem.is_null() {
        GlobalFree(handle);
        return Err(io::Error::last_os_error());
    }
    std::ptr::copy_nonoverlapping(raw.as_ptr(), mem.cast(), raw.len());
    GlobalUnlock(handle);
    let mut m =
        STGMEDIUM { tymed: TYMED_HGLOBAL as u32, u: STGMEDIUM_0 { hGlobal: handle }, pUnkForRelease: null_mut() };
    let set: unsafe extern "system" fn(Obj, *const FORMATETC, *const STGMEDIUM, i32) -> i32 = transmute(slot(p, 7));
    if set(p, &format(kind), &m, 1) < 0 {
        ReleaseStgMedium(&mut m);
        return Err(io::Error::other("无法准备拖动内容"));
    }
    Ok(())
}
/// Windows OLE 接管鼠标后主窗口不再收到抬键。保留来源架子的取消带，
/// 让拖回原架、落在取消按钮、Esc 或同时按下另一键都在实际复制前终止。
#[repr(C)]
struct SourceTable {
    query: unsafe extern "system" fn(*mut Source, *const GUID, *mut Obj) -> i32,
    add: unsafe extern "system" fn(*mut Source) -> u32,
    release: unsafe extern "system" fn(*mut Source) -> u32,
    cont: unsafe extern "system" fn(*mut Source, i32, u32) -> i32,
    feedback: unsafe extern "system" fn(*mut Source, u32) -> i32,
}
#[repr(C)]
struct Source {
    table: &'static SourceTable,
    refs: AtomicU32,
    button: u32,
    cancel: (crate::Area, crate::Area),
}
unsafe extern "system" fn source_query(p: *mut Source, id: *const GUID, out: *mut Obj) -> i32 {
    if id.is_null() || out.is_null() {
        return E_POINTER;
    }
    *out = null_mut();
    let iid = GUID::from_u128(0x00000121_0000_0000_c000_000000000046);
    if ![iid, UNKNOWN]
        .iter()
        .any(|i| (*id).data1 == i.data1 && (*id).data2 == i.data2 && (*id).data3 == i.data3 && (*id).data4 == i.data4)
    {
        return E_NOINTERFACE;
    }
    source_add(p);
    *out = p.cast();
    S_OK
}
unsafe extern "system" fn source_add(p: *mut Source) -> u32 {
    (*p).refs.fetch_add(1, Ordering::Relaxed) + 1
}
unsafe extern "system" fn source_release(p: *mut Source) -> u32 {
    let rest = (*p).refs.fetch_sub(1, Ordering::AcqRel) - 1;
    if rest == 0 {
        drop(Box::from_raw(p))
    }
    rest
}
fn drag_result(button: u32, esc: bool, keys: u32, on_rack: bool) -> i32 {
    if esc || keys & 3 & !button != 0 {
        return DRAGDROP_S_CANCEL;
    }
    if keys & button != 0 {
        return S_OK;
    }
    if on_rack {
        DRAGDROP_S_CANCEL
    } else {
        DRAGDROP_S_DROP
    }
}
unsafe extern "system" fn source_continue(p: *mut Source, esc: i32, keys: u32) -> i32 {
    let (x, y) = cursor();
    drag_result((*p).button, esc != 0, keys, (*p).cancel.0.hit(x, y) || (*p).cancel.1.hit(x, y))
}
unsafe extern "system" fn source_feedback(_: *mut Source, _: u32) -> i32 {
    DRAGDROP_S_USEDEFAULTCURSORS
}
static SOURCE_TABLE: SourceTable = SourceTable {
    query: source_query,
    add: source_add,
    release: source_release,
    cont: source_continue,
    feedback: source_feedback,
};
/// 返回是否实际完成复制，避免取消时触发「用后取下」。
pub unsafe fn send(data: Obj, right: bool, cancel: (crate::Area, crate::Area)) -> io::Result<bool> {
    let src = Box::into_raw(Box::new(Source {
        table: &SOURCE_TABLE,
        refs: AtomicU32::new(1),
        button: if right { 2 } else { 1 },
        cancel,
    }));
    let mut effect = 0;
    let result = SHDoDragDrop(null_mut(), data, src.cast(), DROPEFFECT_COPY, &mut effect);
    source_release(src);
    if result < 0 {
        return Err(io::Error::other("目标程序未接受拖放"));
    }
    Ok(result == DRAGDROP_S_DROP && effect & DROPEFFECT_COPY != 0)
}
pub fn drag_selection(
    value: &str,
    files: &[&str],
    link: bool,
    right: bool,
    cancel: (crate::Area, crate::Area),
) -> io::Result<bool> {
    unsafe {
        let mut obj = null_mut();
        if SHCreateDataObject(null(), 0, null(), null_mut(), &DATA, &mut obj) < 0 {
            return Err(io::Error::other("无法创建拖放对象"));
        }
        let result = (|| {
            if !files.is_empty() {
                set_data(obj, CF_HDROP, &file_list(files))?
            }
            set_text(obj, CF_UNICODETEXT, value)?;
            if link {
                set_text(obj, url_format(), value)?
            }
            send(obj, right, cancel)
        })();
        let release: unsafe extern "system" fn(Obj) -> u32 = transmute(slot(obj, 2));
        release(obj);
        result
    }
}
fn url_format() -> u16 {
    unsafe { RegisterClipboardFormatW(windows_sys::core::w!("UniformResourceLocatorW")) as u16 }
}
unsafe fn content(obj: Obj) -> Option<Content> {
    if obj.is_null() {
        return None;
    }
    let get: unsafe extern "system" fn(Obj, *const FORMATETC, *mut STGMEDIUM) -> i32 = transmute(slot(obj, 3));
    for kind in [url_format(), CF_HDROP, CF_UNICODETEXT] {
        let mut m: STGMEDIUM = zeroed();
        if get(obj, &format(kind), &mut m) < 0 {
            continue;
        }
        let result = if m.tymed != TYMED_HGLOBAL as u32 {
            None
        } else if kind == CF_HDROP {
            let paths = files(m.u.hGlobal);
            (!paths.is_empty()).then_some(Content::Files(paths))
        } else {
            block_data(m.u.hGlobal, 65536).map(|b| unicode(&b)).and_then(|text| {
                if crate::model::web(&text) {
                    Some(Content::Url(text))
                } else if kind == CF_UNICODETEXT && TEXT.get() && !text.trim().is_empty() {
                    Some(Content::Text(text))
                } else {
                    None
                }
            })
        };
        ReleaseStgMedium(&mut m);
        if result.is_some() {
            return result;
        }
    }
    None
}
#[repr(C)]
struct Vtable {
    query: unsafe extern "system" fn(*mut Target, *const GUID, *mut Obj) -> i32,
    add: unsafe extern "system" fn(*mut Target) -> u32,
    release: unsafe extern "system" fn(*mut Target) -> u32,
    enter: unsafe extern "system" fn(*mut Target, Obj, u32, POINT, *mut u32) -> i32,
    over: unsafe extern "system" fn(*mut Target, u32, POINT, *mut u32) -> i32,
    leave: unsafe extern "system" fn(*mut Target) -> i32,
    drop: unsafe extern "system" fn(*mut Target, Obj, u32, POINT, *mut u32) -> i32,
}
#[repr(C)]
struct Target {
    table: &'static Vtable,
    refs: AtomicU32,
    hwnd: HWND,
    accept: usize,
}
unsafe extern "system" fn query(p: *mut Target, id: *const GUID, out: *mut Obj) -> i32 {
    if id.is_null() || out.is_null() {
        return E_POINTER;
    }
    *out = null_mut();
    let equal =
        |i: GUID| (*id).data1 == i.data1 && (*id).data2 == i.data2 && (*id).data3 == i.data3 && (*id).data4 == i.data4;
    if !equal(TARGET) && !equal(UNKNOWN) {
        return E_NOINTERFACE;
    }
    add(p);
    *out = p.cast();
    S_OK
}
unsafe extern "system" fn add(p: *mut Target) -> u32 {
    (*p).refs.fetch_add(1, Ordering::Relaxed) + 1
}
unsafe extern "system" fn release(p: *mut Target) -> u32 {
    let n = (*p).refs.fetch_sub(1, Ordering::AcqRel) - 1;
    if n == 0 {
        drop(Box::from_raw(p))
    }
    n
}
unsafe extern "system" fn enter(p: *mut Target, obj: Obj, keys: u32, pt: POINT, e: *mut u32) -> i32 {
    if obj.is_null() {
        return E_POINTER;
    }
    let supports: unsafe extern "system" fn(Obj, *const FORMATETC) -> i32 = transmute(slot(obj, 5));
    (*p).accept = if [CF_HDROP, url_format(), CF_UNICODETEXT].iter().any(|k| supports(obj, &format(*k)) == S_OK) {
        match content(obj) {
            Some(Content::Files(paths)) if paths.iter().all(|s| crate::model::is_image(s)) => {
                if paths.len() == 1 {
                    2
                } else {
                    5
                }
            }
            Some(Content::Files(_)) => 1,
            Some(Content::Url(_)) => 3,
            Some(Content::Text(_)) => 4,
            None => 0,
        }
    } else {
        0
    };
    over(p, keys, pt, e)
}
unsafe extern "system" fn over(p: *mut Target, _keys: u32, mut pt: POINT, e: *mut u32) -> i32 {
    if e.is_null() {
        return E_POINTER;
    }
    let negotiated = effect(*e);
    *e = 0;
    if (*p).accept != 0 && negotiated != 0 && ScreenToClient((*p).hwnd, &mut pt) != 0 {
        if available(pt, false) {
            *e = negotiated
        }
        PostMessageW((*p).hwnd, OVER, (*p).accept, ((pt.y as u16 as u32) << 16 | pt.x as u16 as u32) as isize);
    }
    S_OK
}
unsafe extern "system" fn leave(p: *mut Target) -> i32 {
    (*p).accept = 0;
    PostMessageW((*p).hwnd, OVER, 0, 0);
    S_OK
}
unsafe extern "system" fn receive(p: *mut Target, obj: Obj, _keys: u32, mut pt: POINT, e: *mut u32) -> i32 {
    if e.is_null() {
        return E_POINTER;
    }
    let negotiated = effect(*e);
    let allow = (*p).accept != 0 && negotiated != 0 && ScreenToClient((*p).hwnd, &mut pt) != 0 && available(pt, true);
    *e = 0;
    leave(p);
    if allow {
        if let Some(data) = content(obj) {
            INBOX.with(|v| {
                let mut inbox = v.borrow_mut();
                if inbox.len() < 16 && PostMessageW((*p).hwnd, RECEIVE, 0, 0) != 0 {
                    inbox.push_back((pt, data, button(pt)));
                    *e = negotiated
                }
            });
        }
    }
    S_OK
}
static TABLE: Vtable = Vtable { query, add, release, enter, over, leave, drop: receive };
pub fn register(h: HWND) -> bool {
    unsafe {
        let p = Box::into_raw(Box::new(Target { table: &TABLE, refs: AtomicU32::new(1), hwnd: h, accept: 0 }));
        let hr = RegisterDragDrop(h, p.cast());
        release(p);
        hr == S_OK
    }
}
pub fn revoke(h: HWND) {
    unsafe {
        RevokeDragDrop(h);
    }
}
/// 向隔离桌面的真实窗口投递系统 IDataObject，使用正式的 OLE 回调与消息队列，不写剪贴板。
pub(super) fn verify_drop(
    hwnd: HWND,
    mut point: POINT,
    paths: &[&str],
    url: Option<&str>,
    release_now: bool,
) -> io::Result<u32> {
    unsafe {
        let mut data = null_mut();
        if SHCreateDataObject(null(), 0, null(), null_mut(), &DATA, &mut data) < 0 {
            return Err(io::Error::other("测试拖放对象创建失败"));
        }
        let result = (|| {
            if let Some(url) = url {
                set_text(data, CF_UNICODETEXT, url)?
            } else {
                set_data(data, CF_HDROP, &file_list(paths))?
            }
            ClientToScreen(hwnd, &mut point);
            let mut target = Target { table: &TABLE, refs: AtomicU32::new(1), hwnd, accept: 0 };
            let mut negotiated = DROPEFFECT_LINK | DROPEFFECT_COPY | DROPEFFECT_MOVE;
            enter(&mut target, data, 1, point, &mut negotiated);
            if release_now {
                receive(&mut target, data, 0, point, &mut negotiated);
            }
            Ok(negotiated)
        })();
        let release: unsafe extern "system" fn(Obj) -> u32 = transmute(slot(data, 2));
        release(data);
        result
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancel_drop_before_copy() {
        for button in [1, 2] {
            assert_eq!(drag_result(button, false, button, false), S_OK);
            assert_eq!(drag_result(button, false, 0, false), DRAGDROP_S_DROP);
            assert_eq!(drag_result(button, false, 0, true), DRAGDROP_S_CANCEL);
            assert_eq!(drag_result(button, true, button, false), DRAGDROP_S_CANCEL);
            assert_eq!(drag_result(button, false, 3, false), DRAGDROP_S_CANCEL);
        }
    }
    #[test]
    fn moves_are_never_requested() {
        assert_eq!(effect(DROPEFFECT_MOVE), 0);
        assert_eq!(effect(DROPEFFECT_MOVE | DROPEFFECT_COPY), DROPEFFECT_COPY);
        assert_eq!(effect(DROPEFFECT_COPY | DROPEFFECT_LINK), DROPEFFECT_LINK)
    }
    #[test]
    fn ole_uses_only_synthetic_pixels() {
        let _runtime = crate::paint::Runtime::start().unwrap();
        let mut img = crate::paint::Canvas::new(67, 47).unwrap();
        img.clear(0xff994422);
        img.data()[9] = 0x80008000;
        unsafe {
            assert!(OleInitialize(null()) >= 0);
            let mut o = null_mut();
            assert_eq!(SHCreateDataObject(null(), 0, null(), null_mut(), &DATA, &mut o), S_OK);
            let png = RegisterClipboardFormatW(windows_sys::core::w!("PNG")) as u16;
            let alt = RegisterClipboardFormatW(windows_sys::core::w!("image/png")) as u16;
            set_data(o, png, b"broken").unwrap();
            set_data(o, alt, &img.png().unwrap()).unwrap();
            let get: unsafe extern "system" fn(Obj, *const FORMATETC, *mut STGMEDIUM) -> i32 = transmute(slot(o, 3));
            let mut recovered = None;
            for id in [png, alt] {
                let mut m: STGMEDIUM = zeroed();
                assert_eq!(get(o, &format(id), &mut m), S_OK);
                let bytes = block_data(m.u.hGlobal, 1024 * 1024).unwrap();
                ReleaseStgMedium(&mut m);
                if let Some(image) = decode_image(id as u32, &bytes) {
                    recovered = Some(image);
                    break;
                }
            }
            let done: unsafe extern "system" fn(Obj) -> u32 = transmute(slot(o, 2));
            done(o);
            OleUninitialize();
            assert_eq!(img.pixels(), recovered.unwrap().pixels())
        }
    }
    #[test]
    fn text_url() {
        unsafe {
            assert!(OleInitialize(null()) >= 0);
            let mut o = null_mut();
            assert_eq!(SHCreateDataObject(null(), 0, null(), null_mut(), &DATA, &mut o), S_OK);
            set_text(o, CF_UNICODETEXT, "https://example.org/示例").unwrap();
            assert!(matches!(content(o),Some(Content::Url(s)) if s=="https://example.org/示例"));
            let done: unsafe extern "system" fn(Obj) -> u32 = transmute(slot(o, 2));
            done(o);
            OleUninitialize()
        }
    }
}
