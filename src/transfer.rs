//! 原生 OLE 拖放。跨应用只协商复制，不移动源文件。主窗口异步领取内容，不跨线程持有 COM 指针。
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
}
thread_local! {static INBOX:RefCell<Option<(POINT,Content)>>=const{RefCell::new(None)};}
pub fn take() -> Option<(POINT, Content)> {
    INBOX.with(|q| q.take())
}
fn format(kind: u16) -> FORMATETC {
    FORMATETC { cfFormat: kind, ptd: null_mut(), dwAspect: DVASPECT_CONTENT, lindex: -1, tymed: TYMED_HGLOBAL as u32 }
}
unsafe fn slot(p: Obj, i: usize) -> usize {
    *(*(p as *const *const usize)).add(i)
}
unsafe fn set_text(p: Obj, kind: u16, value: &str) -> io::Result<()> {
    let raw = crate::model::wide(value);
    let handle = GlobalAlloc(GMEM_MOVEABLE, raw.len() * 2);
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
pub fn drag_text(value: &str, link: bool) -> io::Result<()> {
    unsafe {
        let mut obj = null_mut();
        if SHCreateDataObject(null(), 0, null(), null_mut(), &DATA, &mut obj) < 0 {
            return Err(io::Error::other("无法创建拖放对象"));
        }
        let result = (|| {
            set_text(obj, CF_UNICODETEXT, value)?;
            if link {
                set_text(obj, url_format(), value)?
            }
            let mut effect = 0;
            if SHDoDragDrop(null_mut(), obj, null_mut(), DROPEFFECT_COPY, &mut effect) < 0 {
                return Err(io::Error::other("目标不接受文字"));
            }
            Ok(())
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
            block_data(m.u.hGlobal, 65536).map(|b| unicode(&b)).filter(|s| crate::model::web(s)).map(Content::Url)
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
    accept: bool,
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
    (*p).accept = [CF_HDROP, url_format(), CF_UNICODETEXT].iter().any(|k| supports(obj, &format(*k)) == S_OK);
    over(p, keys, pt, e)
}
unsafe extern "system" fn over(p: *mut Target, _keys: u32, mut pt: POINT, e: *mut u32) -> i32 {
    if e.is_null() {
        return E_POINTER;
    }
    *e = if (*p).accept { *e & DROPEFFECT_COPY } else { 0 };
    if *e != 0 {
        ScreenToClient((*p).hwnd, &mut pt);
        PostMessageW((*p).hwnd, OVER, 1, ((pt.y as u16 as u32) << 16 | pt.x as u16 as u32) as isize);
    }
    S_OK
}
unsafe extern "system" fn leave(p: *mut Target) -> i32 {
    (*p).accept = false;
    PostMessageW((*p).hwnd, OVER, 0, 0);
    S_OK
}
unsafe extern "system" fn receive(p: *mut Target, obj: Obj, _keys: u32, mut pt: POINT, e: *mut u32) -> i32 {
    if e.is_null() {
        return E_POINTER;
    }
    let allow = (*p).accept && *e & DROPEFFECT_COPY != 0;
    *e = 0;
    leave(p);
    if allow {
        if let Some(data) = content(obj) {
            ScreenToClient((*p).hwnd, &mut pt);
            INBOX.with(|v| {
                v.replace(Some((pt, data)));
            });
            if PostMessageW((*p).hwnd, RECEIVE, 0, 0) != 0 {
                *e = DROPEFFECT_COPY
            }
        }
    }
    S_OK
}
static TABLE: Vtable = Vtable { query, add, release, enter, over, leave, drop: receive };
pub fn register(h: HWND) -> bool {
    unsafe {
        let p = Box::into_raw(Box::new(Target { table: &TABLE, refs: AtomicU32::new(1), hwnd: h, accept: false }));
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
#[cfg(test)]
mod tests {
    use super::*;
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
