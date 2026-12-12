//! Windows 消息、文件选择和剪贴板。消息过程只投递事件，避免原生菜单和模态框重入时重复借用应用状态。
use crate::{
    model::wide,
    paint::{rect, Area, Canvas},
};
use std::{
    io,
    mem::{size_of, zeroed},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
pub use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
use windows_sys::{
    core::{w, GUID},
    Win32::{
        Storage::FileSystem::FileTimeToLocalFileTime,
        System::{Com::CoTaskMemFree, DataExchange::*, LibraryLoader::GetModuleHandleW, Memory::*, Ole::*, Time::*},
        UI::{Controls::Dialogs::*, Shell::*},
    },
};

pub const TRAY: u32 = WM_APP + 2;
pub const SHUT: u32 = WM_APP + 3;
pub const RECLIP: u32 = WM_APP + 4;
pub const NEWTRAY: u32 = WM_APP + 5;
pub const CHANGE: u32 = WM_APP + 6;
pub const DROP: u32 = WM_APP + 7;
pub const CANCEL_DRAG: u32 = WM_APP + 8;
pub const PANEL_CLASS: *const u16 = w!("ClothesRack.Rust.2");
pub fn error(msg: &str) {
    unsafe {
        MessageBoxW(null_mut(), wide(msg).as_ptr(), w!("晾衣架 · Rust 预览版"), MB_OK | MB_ICONWARNING | MB_TOPMOST);
    }
}
pub fn confirm(s: &str) -> bool {
    unsafe {
        MessageBoxW(null_mut(), wide(s).as_ptr(), w!("晾衣架"), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2 | MB_TOPMOST)
            == IDYES
    }
}
pub fn cursor() -> (i32, i32) {
    unsafe {
        let mut p = zeroed();
        GetCursorPos(&mut p);
        (p.x, p.y)
    }
}
/// 截图覆盖层出现前记录本屏可见窗口，按前后层级取第一个命中项，忽略自身窗口和系统桌面。
pub fn candidates(screen: Area) -> Vec<(HWND, Area)> {
    unsafe {
        let mut out = vec![];
        let mut h = GetTopWindow(null_mut());
        for _ in 0..512 {
            if h.is_null() {
                break;
            }
            let mut pid = 0;
            GetWindowThreadProcessId(h, &mut pid);
            if pid != std::process::id()
                && IsWindowVisible(h) != 0
                && IsIconic(h) == 0
                && h != GetShellWindow()
                && GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT == 0
            {
                let r = pos(h);
                let x = (r.x - screen.x).max(0);
                let y = (r.y - screen.y).max(0);
                let w = (r.x + r.w - screen.x).min(screen.w) - x;
                let height = (r.y + r.h - screen.y).min(screen.h) - y;
                if w >= 32 && height >= 20 {
                    out.push((h, rect(x, y, w, height)));
                }
            }
            h = GetWindow(h, GW_HWNDNEXT);
        }
        out
    }
}
/// 用保存的父窗口句柄逐层命中，限制深度且不穿越遮挡的顶层窗口。
pub fn child_bounds(mut h: HWND, screen: Area, p: (i32, i32), mut parent: Area) -> Area {
    unsafe {
        for _ in 0..16 {
            let mut pt = POINT { x: screen.x + p.0, y: screen.y + p.1 };
            if h.is_null() || ScreenToClient(h, &mut pt) == 0 {
                break;
            }
            let child = ChildWindowFromPointEx(h, pt, CWP_SKIPINVISIBLE | CWP_SKIPTRANSPARENT | CWP_SKIPDISABLED);
            if child.is_null() || child == h {
                break;
            }
            let r = pos(child).shifted(-screen.x, -screen.y);
            let x = r.x.max(parent.x);
            let y = r.y.max(parent.y);
            let next = rect(x, y, (r.x + r.w).min(parent.x + parent.w) - x, (r.y + r.h).min(parent.y + parent.h) - y);
            if next.w < 4 || next.h < 4 || !next.hit(p.0, p.1) {
                break;
            }
            h = child;
            parent = next;
        }
    }
    parent
}
pub fn device(x: i32, y: i32) -> String {
    unsafe {
        let mut info: MONITORINFOEXW = zeroed();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        let m = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        if GetMonitorInfoW(m, &mut info.monitorInfo) == 0 {
            return String::new();
        }
        utf(&info.szDevice)
    }
}
pub fn displays() -> Vec<(String, Area)> {
    unsafe extern "system" fn add(_m: HMONITOR, _dc: HDC, r: *mut RECT, p: LPARAM) -> i32 {
        let v = &mut *(p as *mut Vec<(String, Area)>);
        let b = *r;
        v.push((device(b.left, b.top), rect(b.left, b.top, b.right - b.left, b.bottom - b.top)));
        1
    }
    let mut list = Vec::new();
    unsafe {
        EnumDisplayMonitors(null_mut(), null(), Some(add), &mut list as *mut _ as isize);
    }
    list
}
pub fn quick_save(image: &Canvas) -> io::Result<PathBuf> {
    let dir = known(&FOLDERID_Pictures).ok_or_else(|| io::Error::other("找不到图片目录"))?.join("晾衣架");
    std::fs::create_dir_all(&dir)?;
    let mut id = crate::model::now();
    loop {
        let path = dir.join(format!("截图_{id}.png"));
        if !path.exists() {
            image.save(&path)?;
            return Ok(path);
        }
        id += 1;
    }
}
pub fn screen(x: i32, y: i32, work: bool) -> (Area, f32) {
    unsafe {
        let display = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..zeroed() };
        GetMonitorInfoW(display, &mut info);
        let mut a = 96;
        let mut b = 96;
        GetDpiForMonitor(display, MDT_EFFECTIVE_DPI, &mut a, &mut b);
        let r = if work { info.rcWork } else { info.rcMonitor };
        (rect(r.left, r.top, r.right - r.left, r.bottom - r.top), (a as f32 / 96.).clamp(1., 5.))
    }
}
pub fn monitor(work: bool) -> (Area, f32) {
    let (x, y) = cursor();
    screen(x, y, work)
}
pub fn icon() -> HICON {
    unsafe {
        let data = include_bytes!("../assets/ClothesRack.ico");
        let n = u16::from_le_bytes([data[4], data[5]]) as usize;
        for i in 0..n {
            let entry = &data[6 + i * 16..][..16];
            if entry[0] != 32 && i + 1 < n {
                continue;
            }
            let len = u32::from_le_bytes(entry[8..12].try_into().unwrap());
            let offset = u32::from_le_bytes(entry[12..16].try_into().unwrap());
            let h = CreateIconFromResourceEx(data[offset as usize..].as_ptr(), len, 1, 0x30000, 32, 32, 0);
            if !h.is_null() {
                return h;
            }
        }
        null_mut()
    }
}
unsafe extern "system" fn procedure(h: HWND, m: u32, a: usize, b: isize) -> isize {
    let event = match m {
        WM_CLOSE => SHUT,
        WM_CLIPBOARDUPDATE => RECLIP,
        WM_DISPLAYCHANGE | WM_DPICHANGED => CHANGE,
        WM_DROPFILES => DROP,
        TRAY => WM_APP + 10,
        WM_CAPTURECHANGED | WM_CANCELMODE => CANCEL_DRAG,
        WM_MOUSEACTIVATE if GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_NOACTIVATE != 0 => {
            return MA_NOACTIVATE as isize
        }
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            ValidateRect(h, null());
            return 0;
        }
        _ if m >= 0xc000 && m == RegisterWindowMessageW(w!("TaskbarCreated")) => NEWTRAY,
        _ => return DefWindowProcW(h, m, a, b),
    };
    PostMessageW(h, event, a, b);
    0
}
pub fn init(icon: HICON) -> io::Result<()> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: GetModuleHandleW(null()),
            hIcon: icon,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: PANEL_CLASS,
            style: CS_DBLCLKS,
            ..zeroed()
        };
        if RegisterClassW(&class) == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}
pub fn window(title: &str, extra: u32) -> io::Result<HWND> {
    unsafe {
        let h = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TOPMOST | extra,
            PANEL_CLASS,
            wide(title).as_ptr(),
            WS_POPUP,
            0,
            0,
            2,
            2,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if h.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(h)
    }
}
pub fn show(h: HWND, active: bool) {
    unsafe {
        ShowWindow(h, if active { SW_SHOW } else { SW_SHOWNOACTIVATE });
        if active {
            SetForegroundWindow(h);
            SetFocus(h);
        }
    }
}
pub fn hide(h: HWND) {
    unsafe {
        ShowWindow(h, SW_HIDE);
    }
}
pub fn pos(h: HWND) -> Area {
    unsafe {
        let mut r = zeroed();
        GetWindowRect(h, &mut r);
        rect(r.left, r.top, r.right - r.left, r.bottom - r.top)
    }
}
pub fn move_to(h: HWND, x: i32, y: i32) {
    unsafe {
        SetWindowPos(h, HWND_TOPMOST, x, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
    }
}
pub fn tray(h: HWND, icon: HICON, add: bool) -> bool {
    unsafe {
        let mut n = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: h,
            uID: 1,
            uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE,
            uCallbackMessage: TRAY,
            hIcon: icon,
            ..zeroed()
        };
        let tip = wide("晾衣架 · Rust 预览版");
        n.szTip[..tip.len()].copy_from_slice(&tip);
        Shell_NotifyIconW(if add { NIM_ADD } else { NIM_DELETE }, &n) != 0
    }
}
pub fn popup(owner: HWND, items: &[(u32, &str, bool)]) -> u32 {
    unsafe {
        let menu = CreatePopupMenu();
        for &(id, title, sel) in items {
            let flags = if id == 0 {
                MF_SEPARATOR
            } else if sel {
                MF_CHECKED
            } else {
                MF_STRING
            };
            AppendMenuW(menu, flags, id as usize, wide(&title.replace('&', "&&")).as_ptr());
        }
        SetForegroundWindow(owner);
        let (x, y) = cursor();
        let result = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, x, y, 0, owner, null());
        DestroyMenu(menu);
        PostMessageW(owner, WM_NULL, 0, 0);
        result as u32
    }
}
pub fn shell(path: &str, params: Option<&str>) -> bool {
    unsafe {
        let args = params.map(wide);
        ShellExecuteW(
            null_mut(),
            w!("open"),
            wide(path).as_ptr(),
            args.as_ref().map_or(null(), |s| s.as_ptr()),
            null(),
            SW_SHOWNORMAL,
        ) as isize
            > 32
    }
}
pub fn known(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let mut p = null_mut();
        if SHGetKnownFolderPath(id, 0, null_mut(), &mut p) != 0 || p.is_null() {
            return None;
        }
        let mut n = 0;
        while *p.add(n) != 0 {
            n += 1
        }
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
        CoTaskMemFree(p.cast());
        Some(PathBuf::from(s))
    }
}
pub fn screenshots() -> Option<PathBuf> {
    known(&FOLDERID_Screenshots).or_else(|| known(&FOLDERID_Pictures).map(|p| p.join("Screenshots")))
}
pub fn recycle(file: &str) -> bool {
    unsafe {
        let mut from = wide(file);
        from.push(0);
        let mut op = SHFILEOPSTRUCTW {
            wFunc: FO_DELETE,
            pFrom: from.as_ptr(),
            fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI) as u16,
            ..zeroed()
        };
        SHFileOperationW(&mut op) == 0 && op.fAnyOperationsAborted == 0 && !Path::new(file).exists()
    }
}
pub fn choose(save: bool, ext: &str) -> Option<String> {
    unsafe {
        let mut buf = vec![0u16; 32768];
        let filter = wide(match ext {
            "json" => "配置文件\0*.json\0",
            "png" => "PNG 图片\0*.png\0",
            _ => "所有文件\0*.*\0",
        });
        let suffix = wide(ext);
        let mut ofn = OPENFILENAMEW {
            lStructSize: size_of::<OPENFILENAMEW>() as u32,
            lpstrFile: buf.as_mut_ptr(),
            nMaxFile: buf.len() as u32,
            lpstrFilter: filter.as_ptr(),
            lpstrDefExt: suffix.as_ptr(),
            Flags: OFN_EXPLORER
                | OFN_NOCHANGEDIR
                | if save { OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST } else { OFN_FILEMUSTEXIST },
            ..zeroed()
        };
        let ret = if save { GetSaveFileNameW(&mut ofn) } else { GetOpenFileNameW(&mut ofn) };
        (ret != 0).then(|| utf(&buf))
    }
}
fn utf(buf: &[u16]) -> String {
    String::from_utf16_lossy(&buf[..buf.iter().position(|&v| v == 0).unwrap_or(buf.len())])
}
pub fn directory() -> Option<String> {
    unsafe {
        let info = BROWSEINFOW {
            lpszTitle: w!("选择挂载目录"),
            ulFlags: BIF_NEWDIALOGSTYLE | BIF_RETURNONLYFSDIRS,
            ..zeroed()
        };
        let id = SHBrowseForFolderW(&info);
        if id.is_null() {
            return None;
        }
        let mut buf = [0u16; 260];
        let ok = SHGetPathFromIDListW(id, buf.as_mut_ptr());
        CoTaskMemFree(id.cast());
        (ok != 0).then(|| utf(&buf))
    }
}
/// 交由 Windows Shell 生成标准文件拖放对象。只允许复制，外部应用取消时原挂件和文件保持原状。
pub fn drag_out(path: &str) -> io::Result<()> {
    unsafe {
        type Obj = *mut std::ffi::c_void;
        let iid = GUID::from_u128(0x43826d1e_e718_42ee_bc55_a1e261c37bfe);
        let data_id = GUID::from_u128(0x0000010e_0000_0000_c000_000000000046);
        let mut item = null_mut();
        if SHCreateItemFromParsingName(wide(path).as_ptr(), null_mut(), &iid, &mut item) < 0 {
            return Err(io::Error::other("找不到拖动的文件"));
        }
        let slot = |p: Obj, n: usize| *(*(p as *const *const usize)).add(n);
        let release = |p: Obj| {
            let f: unsafe extern "system" fn(Obj) -> u32 = std::mem::transmute(slot(p, 2));
            f(p);
        };
        let bind: unsafe extern "system" fn(Obj, Obj, *const GUID, *const GUID, *mut Obj) -> i32 =
            std::mem::transmute(slot(item, 3));
        let mut data = null_mut();
        let result = bind(item, null_mut(), &BHID_DataObject, &data_id, &mut data);
        release(item);
        if result < 0 {
            return Err(io::Error::other("无法准备文件拖放"));
        }
        let mut effect = 0;
        let result = SHDoDragDrop(null_mut(), data, null_mut(), DROPEFFECT_COPY, &mut effect);
        release(data);
        if result < 0 {
            return Err(io::Error::other("目标程序不接受此文件"));
        }
        Ok(())
    }
}
pub fn drop_files(a: usize) -> (POINT, Vec<String>) {
    unsafe {
        let hd = a as HDROP;
        let mut p = zeroed();
        DragQueryPoint(hd, &mut p);
        let mut out = vec![];
        for i in 0..DragQueryFileW(hd, u32::MAX, null_mut(), 0).min(50) {
            let mut path = vec![0u16; 32768];
            if DragQueryFileW(hd, i, path.as_mut_ptr(), path.len() as u32) > 0 {
                out.push(utf(&path))
            }
        }
        DragFinish(hd);
        (p, out)
    }
}
pub fn date(ms: u64) -> String {
    unsafe {
        let t = ms.saturating_mul(10000).saturating_add(116444736000000000);
        let src = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 };
        let mut local = zeroed();
        let mut date: SYSTEMTIME = zeroed();
        FileTimeToLocalFileTime(&src, &mut local);
        FileTimeToSystemTime(&local, &mut date);
        format!("{:04}-{:02}-{:02}", date.wYear, date.wMonth, date.wDay)
    }
}
/// 原生多行编辑框保留输入法、选区、粘贴和系统撤销行为。Esc 取消，Ctrl+Enter 确认。
pub fn input(title: &str, value: &str, multi: bool) -> Option<String> {
    unsafe {
        let (area, ratio) = monitor(true);
        let w = (430. * ratio) as i32;
        let h = (if multi { 268. } else { 130. } * ratio) as i32;
        let pad = (14. * ratio) as i32;
        let frame = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            w!("STATIC"),
            wide(title).as_ptr(),
            WS_CAPTION | WS_POPUP | WS_SYSMENU | WS_CLIPCHILDREN,
            area.x + (area.w - w) / 2,
            area.y + (area.h - h) / 2,
            w,
            h,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if frame.is_null() {
            return None;
        }
        let mut r = zeroed();
        GetClientRect(frame, &mut r);
        let edit = CreateWindowExW(
            WS_EX_CLIENTEDGE,
            w!("EDIT"),
            wide(value).as_ptr(),
            WS_CHILD
                | WS_VISIBLE
                | WS_TABSTOP
                | if multi {
                    WS_VSCROLL | (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32
                } else {
                    ES_AUTOHSCROLL as u32
                },
            pad,
            pad,
            r.right - 2 * pad,
            r.bottom - 5 * pad,
            frame,
            null_mut(),
            null_mut(),
            null(),
        );
        let button = CreateWindowExW(
            0,
            w!("BUTTON"),
            w!("确定"),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
            r.right - 7 * pad,
            r.bottom - 3 * pad,
            6 * pad,
            2 * pad,
            frame,
            1 as HMENU,
            null_mut(),
            null(),
        );
        let cancel = CreateWindowExW(
            0,
            w!("BUTTON"),
            w!("取消"),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP,
            r.right - 14 * pad,
            r.bottom - 3 * pad,
            6 * pad,
            2 * pad,
            frame,
            2 as HMENU,
            null_mut(),
            null(),
        );
        let font = CreateFontW(-pad, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, w!("Microsoft YaHei UI"));
        for h in [edit, button, cancel] {
            SendMessageW(h, WM_SETFONT, font as usize, 1);
        }
        ShowWindow(frame, SW_SHOW);
        SetForegroundWindow(frame);
        SetFocus(edit);
        SendMessageW(edit, 0x00B1, 0, -1);
        let mut m: MSG = zeroed();
        let mut accept = false;
        while IsWindow(frame) != 0 {
            let res = GetMessageW(&mut m, null_mut(), 0, 0);
            if res <= 0 {
                if res == 0 {
                    PostQuitMessage(0)
                }
                break;
            }
            if m.message == WM_KEYDOWN && m.wParam == 27 || m.message == WM_LBUTTONUP && m.hwnd == cancel {
                break;
            }
            if m.message == WM_LBUTTONUP && m.hwnd == button
                || m.message == WM_KEYDOWN && m.wParam == 13 && (!multi || GetKeyState(17) < 0)
            {
                accept = true;
                break;
            }
            if m.message == WM_HOTKEY {
                continue;
            }
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        let mut buf = vec![0u16; (GetWindowTextLengthW(edit) + 1) as usize];
        GetWindowTextW(edit, buf.as_mut_ptr(), buf.len() as i32);
        DestroyWindow(frame);
        DeleteObject(font);
        accept.then(|| utf(&buf))
    }
}

pub enum Clip {
    Image(Canvas),
    Text(String),
}
struct Guard;
impl Drop for Guard {
    fn drop(&mut self) {
        unsafe {
            CloseClipboard();
        }
    }
}
fn clipboard(h: HWND) -> Option<Guard> {
    unsafe {
        for n in 0..5 {
            if OpenClipboard(h) != 0 {
                return Some(Guard);
            }
            if n < 4 {
                std::thread::sleep(std::time::Duration::from_millis(8))
            }
        }
        None
    }
}
unsafe fn put(fmt: u32, data: &[u8]) -> bool {
    let block = GlobalAlloc(GMEM_MOVEABLE, data.len());
    if block.is_null() {
        return false;
    }
    let p = GlobalLock(block);
    if p.is_null() {
        GlobalFree(block);
        return false;
    }
    std::ptr::copy_nonoverlapping(data.as_ptr(), p.cast(), data.len());
    GlobalUnlock(block);
    if SetClipboardData(fmt, block).is_null() {
        GlobalFree(block);
        return false;
    }
    true
}
unsafe fn bytes<T>(v: &[T]) -> &[u8] {
    std::slice::from_raw_parts(v.as_ptr().cast(), std::mem::size_of_val(v))
}
fn own() -> u32 {
    unsafe { RegisterClipboardFormatW(w!("PicRope.OwnClipboard")) }
}
pub fn copy_text(owner: HWND, s: &str) -> bool {
    unsafe {
        let Some(_lock) = clipboard(owner) else { return false };
        if EmptyClipboard() == 0 || !put(CF_UNICODETEXT as u32, bytes(&wide(s))) {
            return false;
        }
        put(own(), &[1]);
        true
    }
}
pub fn copy_image(owner: HWND, image: &Canvas, path: Option<&str>) -> bool {
    unsafe {
        let bmp = image.bitmap();
        if bmp.is_null() {
            return false;
        }
        let png = image.png().ok();
        let Some(_lock) = clipboard(owner) else {
            DeleteObject(bmp);
            return false;
        };
        if EmptyClipboard() == 0 || SetClipboardData(CF_BITMAP as u32, bmp).is_null() {
            DeleteObject(bmp);
            return false;
        }
        put(own(), &[1]);
        if let Some(data) = png {
            put(RegisterClipboardFormatW(w!("PNG")), &data);
        }
        if let Some(path) = path {
            let mut v = vec![0u8; 20];
            v[0] = 20;
            v[16] = 1;
            v.extend_from_slice(bytes(&wide(path)));
            v.extend_from_slice(&[0, 0]);
            put(CF_HDROP as u32, &v);
        }
        true
    }
}
/// 仅在持有剪贴板或有效 STGMEDIUM 的期间复制字节，解码前释放系统锁。
pub unsafe fn block_data(h: HGLOBAL, limit: usize) -> Option<Vec<u8>> {
    let len = GlobalSize(h);
    if h.is_null() || len == 0 || len > limit {
        return None;
    }
    let ptr = GlobalLock(h);
    if ptr.is_null() {
        return None;
    }
    let bytes = std::slice::from_raw_parts(ptr.cast::<u8>(), len).to_vec();
    GlobalUnlock(h);
    Some(bytes)
}
pub fn unicode(bytes: &[u8]) -> String {
    let chars: Vec<_> =
        bytes.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).take_while(|c| *c != 0).collect();
    String::from_utf16_lossy(&chars)
}
pub fn files(h: HDROP) -> Vec<String> {
    unsafe {
        if h.is_null() {
            return vec![];
        }
        let mut names = vec![];
        for i in 0..DragQueryFileW(h, u32::MAX, null_mut(), 0).min(50) {
            let n = DragQueryFileW(h, i, null_mut(), 0);
            if n == 0 || n > 32767 {
                continue;
            }
            let mut buf = vec![0u16; n as usize + 1];
            if DragQueryFileW(h, i, buf.as_mut_ptr(), n + 1) > 0 {
                names.push(utf(&buf))
            }
        }
        names
    }
}
/// 只抽取 CF_HTML 的正文，不创建浏览器、不加载网络内容。
fn html_body(bytes: &[u8]) -> String {
    let html = String::from_utf8_lossy(bytes);
    let text = html
        .split_once("<!--StartFragment-->")
        .map(|(_, v)| v)
        .or_else(|| html.split_once('<').map(|(_, v)| &html[html.len() - v.len() - 1..]))
        .unwrap_or(&html);
    let text = text.split("<!--EndFragment-->").next().unwrap_or_default();
    let mut out = String::new();
    let mut skip = false;
    for segment in text.split('<') {
        if let Some((tag, rest)) = segment.split_once('>') {
            let tag = tag.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
            match tag.as_str() {
                "style" | "script" | "head" => skip = true,
                "/style" | "/script" | "/head" => skip = false,
                "br" | "br/" | "/p" | "/div" | "/li" if !skip && !out.ends_with('\n') => out.push('\n'),
                _ => {}
            }
            if !skip {
                out.push_str(rest)
            }
        } else if !skip {
            out.push_str(segment)
        }
    }
    out.trim_matches(['\0', '\r', '\n'])
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}
fn clipboard_app() -> String {
    unsafe {
        use windows_sys::Win32::System::Threading::*;
        let mut pid = 0;
        GetWindowThreadProcessId(GetClipboardOwner(), &mut pid);
        if pid == 0 {
            return String::new();
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return String::new();
        }
        let mut buf = [0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut size);
        CloseHandle(process);
        if ok == 0 {
            return String::new();
        }
        Path::new(&String::from_utf16_lossy(&buf[..size as usize]))
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase()
    }
}
pub fn read_clip(auto: bool, pictures: bool, text: bool) -> Option<Clip> {
    unsafe {
        let lock = clipboard(null_mut())?;
        let has = |n| IsClipboardFormatAvailable(n) != 0;
        if auto && (has(own()) || has(RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")))) {
            return None;
        }
        let html = RegisterClipboardFormatW(w!("HTML Format"));
        let formats = ["PNG", "image/png", "image/jpeg", "image/jpg", "image/gif", "image/tiff", "image/bmp", "JFIF"]
            .map(|k| RegisterClipboardFormatW(wide(k).as_ptr()));
        let has_image =
            has(CF_BITMAP as u32) || has(CF_DIB as u32) || has(CF_DIBV5 as u32) || formats.iter().any(|&n| has(n));
        if has(CF_HDROP as u32) {
            let files = files(GetClipboardData(CF_HDROP as u32));
            if auto {
                if !pictures
                    || files.len() != 1
                    || !has_image
                    || has(html)
                    || has(CF_UNICODETEXT as u32)
                    || !crate::model::is_image(&files[0])
                {
                    return None;
                }
                let owner = clipboard_app();
                if !matches!(owner.as_str(), "qq" | "tim")
                    && !(matches!(owner.as_str(), "weixin" | "wechat") && has(formats[1]) && has(CF_DIB as u32))
                {
                    return None;
                }
            }
            drop(lock);
            if files.len() == 1 && pictures && crate::model::is_image(&files[0]) {
                if let Ok(img) = Canvas::load(&files[0], 32768) {
                    return Some(Clip::Image(img));
                }
            }
            return (!auto && text && !files.is_empty()).then(|| Clip::Text(files.join("\n")));
        }
        if has_image {
            if !pictures {
                return None;
            }
            if auto
                && (has(RegisterClipboardFormatW(w!("Rich Text Format"))) || has(CF_UNICODETEXT as u32) && !has(html))
            {
                return None;
            }
            if auto && has(html) {
                let raw = block_data(GetClipboardData(html), 1024 * 1024)?;
                if !html_body(&raw).trim().is_empty()
                    || String::from_utf8_lossy(&raw).to_ascii_lowercase().matches("<img").count() != 1
                {
                    return None;
                }
            }
            let mut payloads = vec![];
            let mut total = 0;
            for format in formats {
                if has(format) {
                    if let Some(bytes) = block_data(GetClipboardData(format), 64 * 1024 * 1024 - total) {
                        total += bytes.len();
                        payloads.push(bytes);
                    }
                }
            }
            if !payloads.is_empty() {
                let seq = GetClipboardSequenceNumber();
                drop(lock);
                for data in payloads {
                    if let Ok(img) = Canvas::memory(&data, 32768) {
                        return Some(Clip::Image(img));
                    }
                }
                let _retry = clipboard(null_mut())?;
                if GetClipboardSequenceNumber() != seq {
                    return None;
                }
                let bmp = GetClipboardData(CF_BITMAP as u32);
                return if bmp.is_null() { None } else { Canvas::from_bitmap(bmp).ok().map(Clip::Image) };
            }
            let bmp = GetClipboardData(CF_BITMAP as u32);
            if !bmp.is_null() {
                return Canvas::from_bitmap(bmp).ok().map(Clip::Image);
            }
            return None;
        }
        if text && has(CF_UNICODETEXT as u32) {
            let s = unicode(&block_data(GetClipboardData(CF_UNICODETEXT as u32), 4_000_002)?);
            if !s.trim().is_empty() {
                return Some(Clip::Text(s));
            }
        }
        if text && !auto && has(html) {
            let s = html_body(&block_data(GetClipboardData(html), 4_000_000)?);
            if !s.trim().is_empty() {
                return Some(Clip::Text(s));
            }
        }
        None
    }
}
#[cfg(test)]
mod clipboard_tests {
    use super::*;
    #[test]
    fn fragments() {
        let html =
            "Version:1.0\n<!--StartFragment--><p>示例 &amp; 测试<br>二</p><script>不可见</script><!--EndFragment-->";
        assert_eq!(html_body(html.as_bytes()), "示例 & 测试\n二");
        assert_eq!(unicode(&[65, 0, 0, 0, 66, 0]), "A");
    }
}
