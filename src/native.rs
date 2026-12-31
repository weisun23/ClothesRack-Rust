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
pub const OUTSIDE_SHOT: u32 = WM_APP + 35;
pub const PANEL_DEACTIVATED: u32 = WM_APP + 36;
pub const PANEL_SIZE: u32 = WM_APP + 37;
pub const PANEL_ACTIVATED: u32 = WM_APP + 38;

/// 卡片存活期间只接收鼠标按下事件，既不拦截输入也不记录按键和轨迹。
pub fn shot_input(hwnd: HWND, on: bool) -> io::Result<()> {
    use windows_sys::Win32::UI::Input::*;
    let device = RAWINPUTDEVICE {
        usUsagePage: 1,
        usUsage: 2,
        dwFlags: if on { RIDEV_INPUTSINK } else { RIDEV_REMOVE },
        hwndTarget: if on { hwnd } else { null_mut() },
    };
    if unsafe { RegisterRawInputDevices(&device, 1, size_of::<RAWINPUTDEVICE>() as u32) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
/// 与安装器使用同一套系统对话框和程序图标，危险操作默认停在取消。旧主题下回退到系统消息框。
fn message(content: &str, question: bool) -> bool {
    use windows_sys::Win32::UI::Controls::{
        TASKDIALOGCONFIG, TASKDIALOGCONFIG_0, TASKDIALOG_BUTTON, TDF_ALLOW_DIALOG_CANCELLATION,
        TDF_POSITION_RELATIVE_TO_WINDOW, TDF_USE_HICON_MAIN,
    };
    let title = wide(&crate::lang::label("晾衣架"));
    let header = wide(&crate::lang::label(if question { "请确认操作" } else { "操作未完成" }));
    let body = wide(&crate::lang::label(content));
    let proceed = wide(&crate::lang::label(if question { "继续" } else { "知道了" }));
    let cancel = wide(&crate::lang::label("取消"));
    let buttons = [
        TASKDIALOG_BUTTON { nButtonID: IDOK, pszButtonText: proceed.as_ptr() },
        TASKDIALOG_BUTTON { nButtonID: IDCANCEL, pszButtonText: cancel.as_ptr() },
    ];
    unsafe {
        let owner = GetActiveWindow();
        let mut result = 0;
        let icon = LoadIconW(GetModuleHandleW(null()), 1 as _);
        let show = !owner.is_null() && IsWindowVisible(owner) != 0 && IsIconic(owner) == 0;
        let cfg = TASKDIALOGCONFIG {
            cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
            hwndParent: if show { owner } else { null_mut() },
            dwFlags: TDF_ALLOW_DIALOG_CANCELLATION
                | TDF_USE_HICON_MAIN
                | if show { TDF_POSITION_RELATIVE_TO_WINDOW } else { 0 },
            Anonymous1: TASKDIALOGCONFIG_0 { hMainIcon: icon },
            pszWindowTitle: title.as_ptr(),
            pszMainInstruction: header.as_ptr(),
            pszContent: body.as_ptr(),
            cButtons: if question { 2 } else { 1 },
            pButtons: buttons.as_ptr(),
            nDefaultButton: if question { IDCANCEL } else { IDOK },
            cxWidth: 278,
            ..zeroed()
        };
        // 未嵌入清单的开发版使用 Comctl32 5。静态导入仅在版本 6 提供的入口会让加载器在 main 前终止。
        use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
        let controls = LoadLibraryExW(w!("comctl32.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if !controls.is_null() {
            type Dialog = unsafe extern "system" fn(*const TASKDIALOGCONFIG, *mut i32, *mut i32, *mut BOOL) -> i32;
            let shown = GetProcAddress(controls, c"TaskDialogIndirect".as_ptr().cast()).is_some_and(|callback| {
                let open: Dialog = std::mem::transmute(callback);
                open(&cfg, &mut result, null_mut(), null_mut()) >= 0
            });
            FreeLibrary(controls);
            if shown {
                return result == IDOK;
            }
        }
        let flags = if question { MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2 } else { MB_OK | MB_ICONWARNING };
        MessageBoxW(if show { owner } else { null_mut() }, body.as_ptr(), title.as_ptr(), flags) == IDYES
    }
}
pub fn error(msg: &str) {
    message(msg, false);
}
pub fn confirm(s: &str) -> bool {
    message(s, true)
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
    use windows_sys::Win32::Graphics::Dwm::*;
    unsafe {
        let mut out = vec![];
        let mut h = GetTopWindow(null_mut());
        for _ in 0..512 {
            if h.is_null() {
                break;
            }
            let mut pid = 0;
            let mut cloaked = 0u32;
            GetWindowThreadProcessId(h, &mut pid);
            if pid != std::process::id()
                && IsWindowVisible(h) != 0
                && IsIconic(h) == 0
                && h != GetShellWindow()
                && GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT == 0
            {
                // 隐藏的虚拟桌面窗口仍可能带 WS_VISIBLE。DWM 的可见边界不包含透明缩放边框。
                let mut bounds: RECT = zeroed();
                if DwmGetWindowAttribute(h, DWMWA_CLOAKED as u32, (&mut cloaked as *mut u32).cast(), 4) >= 0
                    && cloaked != 0
                {
                    h = GetWindow(h, GW_HWNDNEXT);
                    continue;
                }
                let r = if DwmGetWindowAttribute(
                    h,
                    DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                    (&mut bounds as *mut RECT).cast(),
                    size_of::<RECT>() as u32,
                ) >= 0
                    && bounds.right > bounds.left
                    && bounds.bottom > bounds.top
                {
                    rect(bounds.left, bounds.top, bounds.right - bounds.left, bounds.bottom - bounds.top)
                } else {
                    pos(h)
                };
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
pub fn child_bounds(mut h: HWND, screen: Area, p: (i32, i32), mut parent: Area, scrolling: bool) -> Area {
    unsafe {
        let mut viewport = parent;
        let mut scrollable = None;
        for _ in 0..16 {
            let mut pt = POINT { x: screen.x + p.0, y: screen.y + p.1 };
            if h.is_null() || ScreenToClient(h, &mut pt) == 0 {
                break;
            }
            if scrolling {
                // 滚动区只取客户区，优先使用带纵向滚动条的容器，避免吸附到行内小按钮。
                let mut client: RECT = zeroed();
                let mut origin = POINT { x: 0, y: 0 };
                if GetClientRect(h, &mut client) != 0 && ClientToScreen(h, &mut origin) != 0 {
                    let left = origin.x - screen.x;
                    let top = origin.y - screen.y;
                    let x = parent.x.max(left);
                    let y = parent.y.max(top);
                    let r = rect(
                        x,
                        y,
                        (left + client.right).min(parent.x + parent.w) - x,
                        (top + client.bottom).min(parent.y + parent.h) - y,
                    );
                    if r.w >= 128 && r.h >= 120 && r.hit(p.0, p.1) {
                        viewport = r;
                        // 浏览器渲染子窗和富文本编辑器不一定声明 WS_VSCROLL。
                        let mut class = [0u16; 96];
                        let n = GetClassNameW(h, class.as_mut_ptr(), 96).max(0) as usize;
                        let class = String::from_utf16_lossy(&class[..n]).to_ascii_lowercase();
                        if GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_VSCROLL != 0
                            || class.contains("renderwidgethost")
                            || class.starts_with("richedit")
                            || matches!(class.as_str(), "scintilla" | "internet explorer_server" | "syslistview32")
                        {
                            scrollable = Some(r)
                        }
                    }
                }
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
        if scrolling {
            scrollable.unwrap_or(viewport)
        } else {
            parent
        }
    }
}
/// 只从截图前缓存的目标窗口向下查找，不让当前置顶的截图遮罩成为候选。
/// 只读取边界，不访问 Value、Name、文本或控件操作。拒绝无限枚举和无响应的辅助程序。
fn uia_bounds(
    h: HWND,
    screen: Area,
    point: (i32, i32),
    parent: Area,
    out: &mut Vec<Area>,
) -> windows::core::Result<()> {
    use windows::Win32::{
        System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
        UI::Accessibility::{CUIAutomation8, IUIAutomation2},
    };
    unsafe {
        let client: IUIAutomation2 = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
        client.SetConnectionTimeout(140)?;
        client.SetTransactionTimeout(110)?;
        let start = std::time::Instant::now();
        let mut current = client.ElementFromHandle(windows::Win32::Foundation::HWND(h))?;
        let walker = client.ControlViewWalker()?;
        let mut scanned = 0;
        for _ in 0..18 {
            let mut child = walker.GetFirstChildElement(&current);
            let mut next = None;
            while let Ok(node) = child {
                scanned += 1;
                if scanned > 120 || start.elapsed().as_millis() > 260 {
                    return Ok(());
                }
                if let Ok(r) = node.CurrentBoundingRectangle() {
                    let x = r.left.saturating_sub(screen.x).max(parent.x);
                    let y = r.top.saturating_sub(screen.y).max(parent.y);
                    let b = r.right.saturating_sub(screen.x).min(parent.x + parent.w);
                    let d = r.bottom.saturating_sub(screen.y).min(parent.y + parent.h);
                    if x <= point.0 && point.0 < b && y <= point.1 && point.1 < d {
                        let a = rect(x, y, b - x, d - y);
                        if a.w >= 12 && a.h >= 10 && a != parent && !out.contains(&a) {
                            out.push(a)
                        }
                        next = Some(node);
                        break;
                    }
                }
                child = walker.GetNextSiblingElement(&node);
            }
            let Some(node) = next else { break };
            current = node;
        }
    }
    Ok(())
}
/// 从截图前缓存的目标窗口进入系统辅助功能树，避免命中截图遮罩。只读取控件边界。
pub fn accessible_regions(hwnd: usize, screen: Area, point: (i32, i32), parent: Area) -> Vec<Area> {
    use std::ffi::c_void;
    use windows_sys::Win32::{
        System::{
            Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED},
            Variant::*,
        },
        UI::Accessibility::*,
    };
    type Obj = *mut c_void;
    let mut result = Vec::new();
    let (x, y) = (screen.x + point.0, screen.y + point.1);
    unsafe {
        if CoInitializeEx(null(), COINIT_MULTITHREADED as u32) < 0 {
            return result;
        }
        let iid = GUID::from_u128(0x618736e0_3c3d_11cf_810c_00aa00389b71);
        let slot = |p: Obj, i: usize| *(*(p as *const *const usize)).add(i);
        let release = |p: Obj| {
            let f: unsafe extern "system" fn(Obj) -> u32 = std::mem::transmute(slot(p, 2));
            f(p);
        };
        let root = hwnd as HWND;
        let mut h = root;
        for _ in 0..16 {
            let mut pt = POINT { x, y };
            if ScreenToClient(h, &mut pt) == 0 {
                break;
            }
            let child = ChildWindowFromPointEx(h, pt, CWP_SKIPINVISIBLE | CWP_SKIPTRANSPARENT | CWP_SKIPDISABLED);
            if child.is_null() || child == h {
                break;
            }
            h = child;
        }
        let mut current = null_mut();
        if IsWindow(root) != 0
            && AccessibleObjectFromWindow(h, OBJID_CLIENT as u32, &iid, &mut current) >= 0
            && !current.is_null()
        {
            // IAccessible 继承 IDispatch。accHitTest 返回子编号或带引用的 IDispatch。
            for _ in 0..24 {
                let hit: unsafe extern "system" fn(Obj, i32, i32, *mut VARIANT) -> i32 =
                    std::mem::transmute(slot(current, 24));
                let locate: unsafe extern "system" fn(Obj, *mut i32, *mut i32, *mut i32, *mut i32, VARIANT) -> i32 =
                    std::mem::transmute(slot(current, 22));
                let mut child: VARIANT = zeroed();
                let ok = hit(current, x, y, &mut child) >= 0;
                let mut id: VARIANT = zeroed();
                id.Anonymous.Anonymous.vt = VT_I4;
                let simple = ok && child.Anonymous.Anonymous.vt == VT_I4;
                if simple {
                    id.Anonymous.Anonymous.Anonymous.lVal = child.Anonymous.Anonymous.Anonymous.lVal
                }
                let (mut a, mut b, mut w, mut height) = (0, 0, 0, 0);
                if locate(current, &mut a, &mut b, &mut w, &mut height, id) >= 0 && w >= 10 && height >= 8 {
                    let l = a.saturating_sub(screen.x).max(parent.x);
                    let t = b.saturating_sub(screen.y).max(parent.y);
                    let right = a.saturating_add(w).saturating_sub(screen.x).min(parent.x + parent.w);
                    let bottom = b.saturating_add(height).saturating_sub(screen.y).min(parent.y + parent.h);
                    if l <= point.0
                        && t <= point.1
                        && right > point.0
                        && bottom > point.1
                        && right - l >= 10
                        && bottom - t >= 8
                    {
                        let r = rect(l, t, right - l, bottom - t);
                        if r != parent && !result.contains(&r) {
                            result.push(r)
                        }
                    }
                }
                let mut next = null_mut();
                if ok && child.Anonymous.Anonymous.vt == VT_DISPATCH {
                    let disp = child.Anonymous.Anonymous.Anonymous.pdispVal;
                    if !disp.is_null() {
                        let query: unsafe extern "system" fn(Obj, *const GUID, *mut Obj) -> i32 =
                            std::mem::transmute(slot(disp, 0));
                        if query(disp, &iid, &mut next) < 0 {
                            next = null_mut()
                        }
                    }
                }
                VariantClear(&mut child);
                if next.is_null() {
                    break;
                }
                if next == current {
                    release(next);
                    break;
                }
                release(current);
                current = next;
            }
            release(current);
        }
        // 老式 Win32 不一定实现 UIA，失败时保留上方 MSAA 已找到的候选。
        if IsWindow(root) != 0 && (result.is_empty() || result.iter().all(|a| a.w > 260 || a.h > 100)) {
            let _ = uia_bounds(h, screen, point, parent, &mut result);
        }
        CoUninitialize();
    }
    result.sort_by_key(|a| a.w * a.h);
    result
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
        let data = include_bytes!("../assets/ClothesRackTray.ico");
        let n = u16::from_le_bytes([data[4], data[5]]) as usize;
        // 托盘实际使用 16～32 像素小图。优先按当前系统小图尺寸选取简化轮廓。
        let size = GetSystemMetrics(SM_CXSMICON).clamp(16, 32);
        let wanted = [16u8, 20, 24, 32].into_iter().find(|&v| v as i32 >= size).unwrap_or(32);
        for i in 0..n {
            let entry = &data[6 + i * 16..][..16];
            if entry[0] != wanted && i + 1 < n {
                continue;
            }
            let len = u32::from_le_bytes(entry[8..12].try_into().unwrap());
            let offset = u32::from_le_bytes(entry[12..16].try_into().unwrap());
            let h = CreateIconFromResourceEx(data[offset as usize..].as_ptr(), len, 1, 0x30000, size, size, 0);
            if !h.is_null() {
                return h;
            }
        }
        null_mut()
    }
}

pub const EXPLORER_ITEM: u32 = WM_APP + 45;
thread_local! {
    static SHELL_FILES:std::cell::RefCell<std::collections::VecDeque<String>>=const{std::cell::RefCell::new(std::collections::VecDeque::new())};
}
pub fn next_shell_file() -> Option<String> {
    SHELL_FILES.with_borrow_mut(|v| v.pop_front())
}
/// Windows 在同步消息期间复制缓冲区，绝不异步使用发送方指针。
pub fn forward_path(hwnd: HWND, path: &str) -> io::Result<()> {
    let data = COPYDATASTRUCT { dwData: 0x5241434b, cbData: path.len() as u32, lpData: path.as_ptr() as *mut _ };
    let mut received = 0;
    if unsafe {
        SendMessageTimeoutW(
            hwnd,
            WM_COPYDATA,
            0,
            &data as *const _ as isize,
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            1500,
            &mut received,
        )
    } == 0
        || received != 1
    {
        return Err(io::Error::other("晾衣架正忙，请稍后再试"));
    }
    Ok(())
}
unsafe extern "system" fn procedure(h: HWND, m: u32, a: usize, b: isize) -> isize {
    // 分层主窗与挂架复用 HWND，任务栏切换和失焦消息由主循环处理，保留系统的焦点及最小化行为。
    if matches!(m, WM_ACTIVATE | WM_SIZE) && GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_APPWINDOW != 0 {
        if m == WM_SIZE {
            PostMessageW(h, PANEL_SIZE, a, 0);
        } else if a as u16 == WA_INACTIVE as u16 {
            PostMessageW(h, PANEL_DEACTIVATED, 0, b);
        } else {
            PostMessageW(h, PANEL_ACTIVATED, 0, b);
        }
    }
    let event = match m {
        WM_COPYDATA if b != 0 && GetWindow(h, GW_OWNER).is_null() => {
            let data = &*(b as *const COPYDATASTRUCT);
            if data.dwData != 0x5241434b || data.cbData == 0 || data.cbData > 32767 || data.lpData.is_null() {
                return 0;
            }
            let Ok(path) = std::str::from_utf8(std::slice::from_raw_parts(data.lpData.cast(), data.cbData as usize))
            else {
                return 0;
            };
            if path.contains(['\0', '\r', '\n', '"']) || !Path::new(path).is_absolute() {
                return 0;
            }
            return SHELL_FILES.with_borrow_mut(|q| {
                if q.len() >= 16 || PostMessageW(h, EXPLORER_ITEM, 0, 0) == 0 {
                    return 0;
                }
                q.push_back(path.into());
                1
            });
        }
        WM_INPUT => {
            use windows_sys::Win32::UI::Input::*;
            let mut data: RAWINPUT = zeroed();
            let mut size = size_of::<RAWINPUT>() as u32;
            if GetRawInputData(
                b as HRAWINPUT,
                RID_INPUT,
                (&mut data as *mut RAWINPUT).cast(),
                &mut size,
                size_of::<RAWINPUTHEADER>() as u32,
            ) != u32::MAX
                && data.header.dwType == RIM_TYPEMOUSE
                && u32::from(data.data.mouse.Anonymous.Anonymous.usButtonFlags)
                    & (RI_MOUSE_LEFT_BUTTON_DOWN
                        | RI_MOUSE_RIGHT_BUTTON_DOWN
                        | RI_MOUSE_MIDDLE_BUTTON_DOWN
                        | RI_MOUSE_BUTTON_4_DOWN
                        | RI_MOUSE_BUTTON_5_DOWN)
                    != 0
            {
                let (x, y) = cursor();
                if !pos(h).hit(x, y) {
                    PostMessageW(h, OUTSIDE_SHOT, 0, 0);
                }
            }
            return DefWindowProcW(h, m, a, b);
        }
        WM_CLOSE => SHUT,
        WM_CLIPBOARDUPDATE => RECLIP,
        WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE | WM_THEMECHANGED => {
            // WM_DPICHANGED 的建议矩形只在消息期间有效，不把临时地址投递到消息队列。
            PostMessageW(h, CHANGE, m as usize, 0);
            return 0;
        }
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
        // 正式版窗口取主程序资源，未打包的本地调试版本仍可使用托盘小图。
        let app_icon = LoadIconW(GetModuleHandleW(null()), 1 as _);
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: GetModuleHandleW(null()),
            hIcon: if app_icon.is_null() { icon } else { app_icon },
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
/// 只在主窗隐藏时切换任务栏归属，避免侧栏切页时注销并重建按钮。挂架和截图继续使用工具窗。
pub fn panel_taskbar(h: HWND, panel: bool) -> io::Result<()> {
    unsafe {
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        let style = GetWindowLongPtrW(h, GWL_STYLE) as u32;
        let target =
            if panel { (ex & !WS_EX_TOOLWINDOW) | WS_EX_APPWINDOW } else { (ex & !WS_EX_APPWINDOW) | WS_EX_TOOLWINDOW };
        let system = WS_SYSMENU | WS_MINIMIZEBOX;
        let next = if panel { style | system } else { style & !(system | WS_MINIMIZE) };
        if ex == target && style == next {
            return Ok(());
        }
        if ex != target && SetWindowLongPtrW(h, GWL_EXSTYLE, target as isize) == 0
            || style != next && SetWindowLongPtrW(h, GWL_STYLE, next as isize) == 0
            || SetWindowPos(
                h,
                null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE | SWP_NOZORDER | SWP_FRAMECHANGED,
            ) == 0
        {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}
/// 主窗口复用于挂架、截图和普通面板。切换页面前同步 Z 序，避免设置压住别的应用。
pub fn topmost(h: HWND, on: bool) -> io::Result<()> {
    unsafe {
        if (GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0) == on {
            return Ok(());
        }
        if SetWindowPos(
            h,
            if on { HWND_TOPMOST } else { HWND_NOTOPMOST },
            0,
            0,
            0,
            0,
            SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}
pub fn show(h: HWND, active: bool) {
    unsafe {
        ShowWindow(
            h,
            if active && IsIconic(h) != 0 {
                SW_RESTORE
            } else if active {
                SW_SHOW
            } else {
                SW_SHOWNOACTIVATE
            },
        );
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
        // 拖动仅改变位置，保留普通窗口与挂架各自的层级。
        SetWindowPos(h, null_mut(), x, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER);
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
        let tip = wide(&crate::lang::label("晾衣架 · Rust"));
        n.szTip[..tip.len()].copy_from_slice(&tip);
        Shell_NotifyIconW(if add { NIM_ADD } else { NIM_DELETE }, &n) != 0
    }
}
/// 快捷粘贴只面向用户呼出菜单前已聚焦的原生输入框，焦点变化或密码框一律只复制。
pub fn paste_target() -> Option<(HWND, HWND)> {
    unsafe {
        // 非交互窗口站没有全局前台窗口，退回当前线程自己的活动窗口。
        let mut window = GetForegroundWindow();
        if window.is_null() {
            window = GetActiveWindow()
        }
        if window.is_null() {
            return None;
        }
        let mut info: GUITHREADINFO = zeroed();
        info.cbSize = size_of::<GUITHREADINFO>() as u32;
        if GetGUIThreadInfo(GetWindowThreadProcessId(window, null_mut()), &mut info) == 0 || info.hwndFocus.is_null() {
            return None;
        }
        let field = info.hwndFocus;
        let mut class = [0u16; 64];
        let n = GetClassNameW(field, class.as_mut_ptr(), 64) as usize;
        let class = String::from_utf16_lossy(&class[..n]).to_ascii_lowercase();
        if (class == "edit" || class.starts_with("richedit"))
            && GetWindowLongW(field, GWL_STYLE) & (ES_PASSWORD | ES_READONLY) == 0
        {
            Some((window, field))
        } else {
            None
        }
    }
}
/// 普通 Edit 不支持位图粘贴，保留图像供用户在目标应用中使用。
pub fn image_target() -> Option<(usize, usize)> {
    let (window, field) = paste_target()?;
    let mut name = [0u16; 64];
    let n = unsafe { GetClassNameW(field, name.as_mut_ptr(), 64) } as usize;
    String::from_utf16_lossy(&name[..n])
        .to_ascii_lowercase()
        .starts_with("richedit")
        .then_some((window as usize, field as usize))
}
pub fn paste_to(target: (HWND, HWND)) -> bool {
    unsafe {
        paste_target() == Some(target)
            && SendMessageTimeoutW(target.1, WM_PASTE, 0, 0, SMTO_ABORTIFHUNG | SMTO_BLOCK, 300, null_mut()) != 0
    }
}
/// 普通菜单和托盘子菜单共用命令编码、分隔线和 Windows 的 & 转义。
pub fn append_commands(menu: HMENU, items: &[(u32, &str, bool)]) {
    for &(id, title, sel) in items {
        let flags = if id == 0 {
            MF_SEPARATOR
        } else if sel {
            MF_CHECKED
        } else {
            MF_STRING
        };
        unsafe {
            let label = crate::lang::label(title).replace('&', "&&");
            // 菜单快捷键统一按 Windows 的制表符右对齐，正文里的单个空格保持原样。
            let label = if let Some((name, key)) =
                label.rsplit_once("    ").filter(|(_, s)| s.is_ascii() && !s.contains(' '))
            {
                format!("{name}\t{key}")
            } else {
                label
            };
            AppendMenuW(menu, flags, id as usize, wide(&label).as_ptr());
        }
    }
}
/// 成功时子菜单由父菜单统一释放，构建失败时立即清理整棵菜单。
pub fn append_group(root: HMENU, title: &str, rows: &[(u32, &str, bool)]) -> io::Result<()> {
    let child = unsafe { CreatePopupMenu() };
    if child.is_null()
        || unsafe {
            AppendMenuW(root, MF_POPUP, child as usize, wide(&crate::lang::label(title).replace('&', "&&")).as_ptr())
        } == 0
    {
        let err = io::Error::last_os_error();
        unsafe {
            if !child.is_null() {
                DestroyMenu(child);
            }
            DestroyMenu(root);
        }
        return Err(err);
    }
    append_commands(child, rows);
    Ok(())
}
/// 收藏正文等动态菜单保留原文，即使其内容恰好与某个界面指令相同。
pub fn content_menu(owner: HWND, rows: &[(u32, &str, bool)]) -> u32 {
    let menu = unsafe { CreatePopupMenu() };
    for &(id, label, checked) in rows {
        unsafe {
            AppendMenuW(
                menu,
                if checked { MF_CHECKED } else { MF_STRING },
                id as usize,
                wide(&label.replace('&', "&&")).as_ptr(),
            );
        }
    }
    show_menu(owner, menu)
}
pub fn popup(owner: HWND, items: &[(u32, &str, bool)]) -> u32 {
    let menu = unsafe { CreatePopupMenu() };
    append_commands(menu, items);
    show_menu(owner, menu)
}
/// 子菜单挂接后由顶层菜单一并释放。
pub fn show_menu(owner: HWND, menu: HMENU) -> u32 {
    unsafe {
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
/// 颜色对话框用 BGR，画布使用 ARGB。颜色历史独立保存在当前用户的偏好里。
pub fn pick_ink(h: HWND, ink: u32, recent: &[u32]) -> Option<u32> {
    let swap = |n: u32| ((n & 255) << 16) | (n & 0xff00) | ((n >> 16) & 255);
    let mut colors = [0xffffffu32; 16];
    for (cell, &color) in colors.iter_mut().zip(recent) {
        *cell = swap(color)
    }
    unsafe {
        let mut chooser = CHOOSECOLORW {
            lStructSize: size_of::<CHOOSECOLORW>() as u32,
            hwndOwner: h,
            rgbResult: swap(ink),
            lpCustColors: colors.as_mut_ptr(),
            Flags: CC_RGBINIT | CC_FULLOPEN,
            ..zeroed()
        };
        (ChooseColorW(&mut chooser) != 0).then(|| 0xff000000 | swap(chooser.rgbResult))
    }
}
pub fn choose(save: bool, ext: &str) -> Option<String> {
    unsafe {
        let mut buf = vec![0u16; 32768];
        let filter = wide(match ext {
            "json" => "配置文件\0*.json\0",
            "txt" => "文本文件\0*.txt\0",
            "csv" => "CSV 表格\0*.csv\0",
            "tsv" => "制表符分隔\0*.tsv\0",
            "md" => "Markdown 文档\0*.md\0",
            "xml" => "XML 文件\0*.xml\0",
            "sql" => "SQL 文件\0*.sql\0",
            "ts" => "TypeScript 文件\0*.ts\0",
            "java" => "Java 源文件\0*.java\0",
            "xlsx" => "Excel 工作簿\0*.xlsx\0",
            "zip"=>"ZIP 压缩包\0*.zip\0","gif"=>"GIF 动画\0*.gif\0","svg"=>"SVG 图片\0*.svg\0",
            "ico"=>"Windows 图标\0*.ico\0","mp4"=>"MP4 视频\0*.mp4\0",
            "yaml" => "YAML 文件\0*.yaml;*.yml\0",
            "racktheme" => "晾衣架静态主题包\0*.racktheme\0",
            "rackshot" => "晾衣架可编辑截图\0*.rackshot\0",
            "rackparts" => "晾衣架分片清单\0*.rackparts\0",
            "video"=>"录制文件\0*.mp4;*.gif\0","pdf"=>"PDF 文档\0*.pdf\0",
            "png" => "PNG 图片（保留透明）\0*.png\0JPEG 图片（白底）\0*.jpg;*.jpeg\0BMP 图片（白底）\0*.bmp\0无损 WebP\0*.webp\0",
            _ => "所有文件\0*.*\0",
        });
        let suffix = wide(ext);
        let mut ofn = OPENFILENAMEW {
            lStructSize: size_of::<OPENFILENAMEW>() as u32,
            lpstrFile: buf.as_mut_ptr(),
            nMaxFile: buf.len() as u32,
            lpstrFilter: filter.as_ptr(),
            lpstrDefExt: if ext == "png" { null() } else { suffix.as_ptr() },
            nFilterIndex: 1,
            Flags: OFN_EXPLORER
                | OFN_NOCHANGEDIR
                | if save { OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST } else { OFN_FILEMUSTEXIST },
            ..zeroed()
        };
        let ret = if save { GetSaveFileNameW(&mut ofn) } else { GetOpenFileNameW(&mut ofn) };
        if ret == 0 {
            return None;
        }
        let mut path = PathBuf::from(utf(&buf));
        if ext == "png" && path.extension().is_none() {
            path.set_extension(match ofn.nFilterIndex {
                2 => "jpg",
                3 => "bmp",
                4 => "webp",
                _ => "png",
            });
            if path.exists() && !confirm(&format!("{} 已存在，确认替换？", path.display())) {
                return None;
            }
        }
        Some(path.to_string_lossy().into_owned())
    }
}
fn utf(buf: &[u16]) -> String {
    String::from_utf16_lossy(&buf[..buf.iter().position(|&v| v == 0).unwrap_or(buf.len())])
}
/// 批量选择仍然通过原生文件框授权。多选结果首项是共同目录，单选则是完整路径。
pub fn choose_many(images: bool) -> io::Result<Vec<String>> {
    unsafe {
        let mut buf = vec![0u16; 512 * 1024];
        let filter = wide(if images {
            "图片\0*.png;*.jpg;*.jpeg;*.bmp;*.webp;*.gif;*.tif;*.tiff;*.ico\0"
        } else {
            "所有文件\0*.*\0"
        });
        let mut dlg = OPENFILENAMEW {
            lStructSize: size_of::<OPENFILENAMEW>() as u32,
            lpstrFile: buf.as_mut_ptr(),
            nMaxFile: buf.len() as u32,
            lpstrFilter: filter.as_ptr(),
            Flags: OFN_EXPLORER | OFN_ALLOWMULTISELECT | OFN_NOCHANGEDIR | OFN_FILEMUSTEXIST,
            ..zeroed()
        };
        if GetOpenFileNameW(&mut dlg) == 0 {
            if CommDlgExtendedError() != 0 {
                return Err(io::Error::other("文件选择失败，请分批选择"));
            }
            return Ok(Vec::new());
        }
        let mut parts = buf.split(|&ch| ch == 0).take_while(|a| !a.is_empty()).map(String::from_utf16_lossy);
        let Some(dir) = parts.next() else { return Ok(Vec::new()) };
        let mut paths: Vec<_> = parts.map(|p| Path::new(&dir).join(p).to_string_lossy().into_owned()).collect();
        if paths.is_empty() {
            paths.push(dir)
        }
        Ok(paths)
    }
}
pub fn directory() -> Option<String> {
    select_directory("选择文件夹")
}
pub fn select_directory(label: &str) -> Option<String> {
    let title = wide(label);
    unsafe {
        let info =
            BROWSEINFOW { lpszTitle: title.as_ptr(), ulFlags: BIF_NEWDIALOGSTYLE | BIF_RETURNONLYFSDIRS, ..zeroed() };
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
pub fn drag_out(path: &str, right: bool, cancel: Option<(Area, Area)>) -> io::Result<bool> {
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
        let result = crate::transfer::send(data, right, cancel.unwrap_or_default());
        release(data);
        result
    }
}
pub fn drop_files(a: usize) -> (POINT, Vec<String>) {
    unsafe {
        let hd = a as HDROP;
        let mut p = zeroed();
        DragQueryPoint(hd, &mut p);
        let out = files(hd);
        DragFinish(hd);
        (p, out)
    }
}
/// 只在选择跟随系统时读取个人主题。键不存在时保持默认浅色。
pub fn dark_mode(appearance: usize) -> bool {
    use windows_sys::Win32::System::Registry::*;
    if appearance != 2 {
        return appearance == 1;
    }
    let mut light = 1u32;
    let mut size = 4;
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&mut light as *mut u32).cast(),
            &mut size,
        ) == 0
            && light == 0
    }
}

pub fn week_start() -> String {
    let mut local: SYSTEMTIME = unsafe { zeroed() };
    unsafe {
        windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut local);
    }
    date(crate::model::now().saturating_sub(u64::from((local.wDayOfWeek + 6) % 7) * 86400000))
}
pub fn local_time(ms: u64) -> SYSTEMTIME {
    unsafe {
        let t = ms.saturating_mul(10000).saturating_add(116444736000000000);
        let src = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 };
        let mut local = zeroed();
        let mut date: SYSTEMTIME = zeroed();
        FileTimeToLocalFileTime(&src, &mut local);
        FileTimeToSystemTime(&local, &mut date);
        date
    }
}
pub fn date(ms: u64) -> String {
    let v = local_time(ms);
    format!("{:04}-{:02}-{:02}", v.wYear, v.wMonth, v.wDay)
}
pub fn local_stamp(ms: u64) -> String {
    let v = local_time(ms);
    format!("{:02}-{:02} {:02}:{:02}", v.wMonth, v.wDay, v.wHour, v.wMinute)
}
/// 分层窗口不承载原生子编辑框，搜索时把无标题编辑框定位在搜索栏内以保留输入法和选区。
pub fn search_edit(owner: HWND, r: Area, value: &str, dpi: f32) -> io::Result<(HWND, HFONT)> {
    unsafe {
        let h = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("EDIT"),
            wide(value).as_ptr(),
            WS_POPUP | WS_VISIBLE | ES_AUTOHSCROLL as u32,
            r.x,
            r.y,
            r.w,
            r.h,
            owner,
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if h.is_null() {
            return Err(io::Error::last_os_error());
        }
        let font = CreateFontW(-(16. * dpi) as i32, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 0, 0, w!("Microsoft YaHei UI"));
        SendMessageW(h, WM_SETFONT, font as usize, 1);
        SendMessageW(h, 0xc5, 256, 0);
        SetForegroundWindow(h);
        SetFocus(h);
        SendMessageW(h, 0xb1, 0, -1);
        Ok((h, font))
    }
}
/// 只改变 JSON 的空白，不重排键、合并重名字段或把长整数转成浮点。
fn tidy_json(source: &str) -> Result<String, &'static str> {
    serde_json::from_str::<serde::de::IgnoredAny>(source).map_err(|_| "不是有效的 JSON，原文已保留")?;
    let mut out = String::with_capacity(source.len());
    let (mut quoted, mut escaped, mut depth) = (false, false, 0usize);
    let mut last = ' ';
    for ch in source.chars() {
        if out.len() > 4_000_000 || depth > 128 {
            return Err("整理后内容太长或嵌套过深，原文已保留");
        }
        if quoted {
            out.push(ch);
            if escaped {
                escaped = false
            } else if ch == '\\' {
                escaped = true
            } else if ch == '"' {
                quoted = false
            }
            continue;
        }
        if ch.is_whitespace() {
            continue;
        }
        let closed = matches!(ch, ']' | '}');
        let opened = matches!(last, '[' | '{');
        if closed {
            depth = depth.saturating_sub(1)
        }
        if last == ',' || closed != opened {
            out.push_str("\r\n");
            for _ in 0..depth {
                out.push_str("  ")
            }
        }
        out.push(ch);
        match ch {
            '[' | '{' => depth += 1,
            ':' => out.push(' '),
            '"' => quoted = true,
            _ => {}
        }
        last = ch;
    }
    Ok(out)
}
/// 整理后的文字留在原生编辑框，使用可撤销替换，只有用户确认后才交给保存流程。
pub fn tidy_note(source: &str, choice: u32) -> Result<String, &'static str> {
    let value = match choice {
        1 => source.lines().filter(|l| !l.trim().is_empty()).collect::<Vec<_>>().join("\r\n"),
        2 => {
            let mut seen = std::collections::HashSet::new();
            source.lines().filter(|line| seen.insert(*line)).collect::<Vec<_>>().join("\r\n")
        }
        3 => source.lines().map(str::trim).collect::<Vec<_>>().join("\r\n"),
        4 => source.to_uppercase(),
        5 => source.to_lowercase(),
        6 => tidy_json(source)?,
        _ => return Err("未知文字操作"),
    };
    if value.len() > 4_000_000 || value.trim().is_empty() {
        return Err("整理后为空或超过 400 万字节，原文已保留");
    }
    Ok(value)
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
/// 不回填已有密钥，输入仅交给 Windows 凭据管理器。
pub fn key_dialog() -> Option<String> {
    text_dialog("翻译服务密钥 · 留空移除，Esc 取消", "", false, false, false, false, true).map(|(s, _)| s)
}
fn text_dialog(
    title: &str,
    value: &str,
    multi: bool,
    record_keys: bool,
    note: bool,
    read_only: bool,
    password: bool,
) -> Option<(String, bool)> {
    unsafe {
        // 只绑定本线程可交互的顶层窗口。托盘唤起时主窗可能已隐藏，不能让它连带隐藏输入框。
        let active = GetActiveWindow();
        let owner = if !active.is_null()
            && IsWindowVisible(active) != 0
            && IsIconic(active) == 0
            && IsWindowEnabled(active) != 0
        {
            active
        } else {
            null_mut()
        };
        let focus = GetFocus();
        let (area, ratio) = if owner.is_null() {
            monitor(true)
        } else {
            let r = pos(owner);
            screen(r.x + r.w / 2, r.y + r.h / 2, true)
        };
        let w = ((if note || read_only { 536. } else { 430. }) * ratio) as i32;
        let h = ((if note || read_only {
            344.
        } else if multi {
            268.
        } else {
            130.
        }) * ratio) as i32;
        let pad = (14. * ratio) as i32;
        let frame = CreateWindowExW(
            WS_EX_TOOLWINDOW | if owner.is_null() && !record_keys && !note { WS_EX_TOPMOST } else { 0 },
            w!("STATIC"),
            wide(&crate::lang::label(title)).as_ptr(),
            WS_CAPTION | WS_POPUP | WS_SYSMENU | WS_CLIPCHILDREN,
            area.x + (area.w - w) / 2,
            area.y + (area.h - h) / 2,
            w,
            h,
            owner,
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if frame.is_null() {
            return None;
        }
        let mut r = zeroed();
        GetClientRect(frame, &mut r);
        let normalized;
        let value = if multi {
            normalized = value.replace("\r\n", "\n").replace('\n', "\r\n");
            &normalized
        } else {
            value
        };
        let edit = CreateWindowExW(
            WS_EX_CLIENTEDGE,
            w!("EDIT"),
            wide(value).as_ptr(),
            WS_CHILD
                | WS_VISIBLE
                | WS_TABSTOP
                | if read_only {
                    ES_READONLY as u32
                } else if password {
                    ES_PASSWORD as u32
                } else {
                    0
                }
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
        if note {
            SendMessageW(edit, 0x00c5, 4_000_000, 0);
        }
        let button = CreateWindowExW(
            0,
            w!("BUTTON"),
            if read_only {
                if crate::lang::english() {
                    w!("Close")
                } else {
                    w!("关闭")
                }
            } else if note {
                if crate::lang::english() {
                    w!("Save+copy")
                } else {
                    w!("保存并复制")
                }
            } else {
                if crate::lang::english() {
                    w!("OK")
                } else {
                    w!("确定")
                }
            },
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
        let cancel = if read_only {
            null_mut()
        } else {
            CreateWindowExW(
                0,
                w!("BUTTON"),
                if crate::lang::english() { w!("Cancel") } else { w!("取消") },
                WS_CHILD | WS_VISIBLE | WS_TABSTOP,
                r.right - if note { 21 } else { 14 } * pad,
                r.bottom - 3 * pad,
                6 * pad,
                2 * pad,
                frame,
                2 as HMENU,
                null_mut(),
                null(),
            )
        };
        let save = if note {
            CreateWindowExW(
                0,
                w!("BUTTON"),
                if crate::lang::english() { w!("Save only") } else { w!("仅保存") },
                WS_CHILD | WS_VISIBLE | WS_TABSTOP,
                r.right - 14 * pad,
                r.bottom - 3 * pad,
                6 * pad,
                2 * pad,
                frame,
                3 as HMENU,
                null_mut(),
                null(),
            )
        } else {
            null_mut()
        };
        let tidy = if note {
            CreateWindowExW(
                0,
                w!("BUTTON"),
                if crate::lang::english() { w!("Clean up…") } else { w!("整理文字…") },
                WS_CHILD | WS_VISIBLE | WS_TABSTOP,
                pad,
                r.bottom - 3 * pad,
                7 * pad,
                2 * pad,
                frame,
                4 as HMENU,
                null_mut(),
                null(),
            )
        } else {
            null_mut()
        };
        let body = || {
            let mut buf = vec![0u16; (GetWindowTextLengthW(edit) + 1) as usize];
            GetWindowTextW(edit, buf.as_mut_ptr(), buf.len() as i32);
            utf(&buf)
        };
        if edit.is_null()
            || button.is_null()
            || !read_only && cancel.is_null()
            || note && (save.is_null() || tidy.is_null())
        {
            DestroyWindow(frame);
            return None;
        }
        let font = CreateFontW(-pad, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, w!("Microsoft YaHei UI"));
        for h in [edit, button, cancel, save, tidy].into_iter().filter(|h| !h.is_null()) {
            SendMessageW(h, WM_SETFONT, font as usize, 1);
        }
        // 隐藏启动时，首个带标题栏的窗口可能继承 SW_HIDE。直接显示，避免等一个用户看不见的输入框。
        // 非交互窗口站的桌面本身不可见，IsWindowVisible 会连同桌面一起判断。这里核对窗口自己的状态。
        let shown = |h| GetWindowLongW(h, GWL_STYLE) as u32 & WS_VISIBLE != 0;
        if SetWindowPos(frame, null_mut(), 0, 0, 0, 0, SWP_SHOWWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER) == 0
            || !shown(frame)
            || !shown(edit)
        {
            DestroyWindow(frame);
            DeleteObject(font);
            error("无法显示输入框，请重新打开后再试");
            return None;
        }
        if !owner.is_null() {
            EnableWindow(owner, 0);
        }
        SetForegroundWindow(frame);
        SetFocus(edit);
        if !read_only {
            SendMessageW(edit, 0x00B1, 0, -1);
        }
        let mut m: MSG = zeroed();
        let mut accept = false;
        let mut copy = false;
        while shown(frame) {
            let res = GetMessageW(&mut m, null_mut(), 0, 0);
            if res <= 0 {
                if res == 0 {
                    PostQuitMessage(0)
                }
                break;
            }
            if m.message == WM_KEYDOWN && m.wParam == 27
                || !read_only && m.message == WM_LBUTTONUP && m.hwnd == cancel
                || m.hwnd == frame && m.message == WM_CLOSE
            {
                break;
            }
            if m.message == WM_KEYDOWN && m.wParam == 65 && !record_keys && GetKeyState(17) < 0 && GetFocus() == edit {
                SendMessageW(edit, 0x00B1, 0, -1);
                continue;
            }
            if note && m.message == WM_LBUTTONUP && m.hwnd == tidy {
                // 先释放按钮的系统捕获，菜单关闭后继续保留当前输入和撤销历史。
                DispatchMessageW(&m);
                let choice = popup(
                    frame,
                    &[
                        (1, "去掉空白行", false),
                        (2, "去掉重复行", false),
                        (3, "去掉每行首尾空格", false),
                        (0, "", false),
                        (4, "转为大写", false),
                        (5, "转为小写", false),
                        (0, "", false),
                        (6, "格式化 JSON", false),
                    ],
                );
                if choice != 0 {
                    let source = body();
                    match tidy_note(&source, choice) {
                        Ok(v) if v != source => {
                            SendMessageW(edit, 0x00b1, 0, -1);
                            SendMessageW(edit, 0x00c2, 1, wide(&v).as_ptr() as isize);
                            SendMessageW(edit, 0x00b1, 0, 0);
                            SendMessageW(edit, 0x00b7, 0, 0);
                        }
                        Err(msg) => error(msg),
                        _ => {}
                    }
                }
                SetFocus(edit);
                continue;
            }
            if note && m.message == WM_LBUTTONUP && m.hwnd == save {
                accept = true;
                break;
            }
            if m.message == WM_LBUTTONUP && m.hwnd == button
                || m.message == WM_KEYDOWN && m.wParam == 13 && (read_only || !multi || GetKeyState(17) < 0)
            {
                accept = true;
                copy = note;
                break;
            }
            if record_keys && GetFocus() == edit && matches!(m.message, WM_KEYDOWN | WM_SYSKEYDOWN | WM_HOTKEY) {
                let key = if m.message == WM_HOTKEY { ((m.lParam as u32) >> 16) & 0xffff } else { m.wParam as u32 };
                let mask = if m.message == WM_HOTKEY {
                    m.lParam as u32 & 15
                } else {
                    u32::from(GetKeyState(18) < 0)
                        | u32::from(GetKeyState(17) < 0) << 1
                        | u32::from(GetKeyState(16) < 0) << 2
                        | u32::from(GetKeyState(91) < 0 || GetKeyState(92) < 0) << 3
                };
                if key == 8 && mask == 0 {
                    SetWindowTextW(edit, w!(""));
                    continue;
                }
                if matches!(key, 44 | 112..=135)
                    || mask != 0 && key == 32
                    || mask & 11 != 0 && matches!(key,48..=57 | 65..=90)
                {
                    SetWindowTextW(edit, wide(&crate::desk::key_label(key, mask)).as_ptr());
                    SendMessageW(edit, 0x00B1, 0, -1);
                    continue;
                }
            }
            if m.message == WM_HOTKEY {
                continue;
            }
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        let result = if read_only { Some((String::new(), false)) } else { accept.then(|| (body(), copy)) };
        // 标题栏关闭可能在 DispatchMessageW 内同步销毁输入框，不能只依赖 Windows 自动还原焦点。
        if !owner.is_null() && IsWindow(owner) != 0 {
            EnableWindow(owner, 1);
            if (GetActiveWindow() == frame || GetActiveWindow().is_null())
                && IsWindowVisible(owner) != 0
                && IsIconic(owner) == 0
            {
                SetActiveWindow(owner);
            }
        }
        if IsWindow(frame) != 0 {
            DestroyWindow(frame);
        }
        if !owner.is_null() && GetActiveWindow() == owner && (focus == owner || IsChild(owner, focus) != 0) {
            SetFocus(focus);
        }
        DeleteObject(font);
        result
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
/// 纯文本入口不把复制的文件列表误转为路径，也不读取图片数据。
pub fn plain_text() -> Option<String> {
    unsafe {
        let _guard = clipboard(null_mut())?;
        if IsClipboardFormatAvailable(CF_HDROP as u32) != 0 || IsClipboardFormatAvailable(CF_UNICODETEXT as u32) == 0 {
            return None;
        }
        let text = unicode(&block_data(GetClipboardData(CF_UNICODETEXT as u32), 4_000_002)?);
        (!text.is_empty()).then_some(text)
    }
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
/// 批量复制同时提供文件列表与路径文字，资源管理器与编辑器可各自取用。
pub fn copy_paths(owner: HWND, paths: &[&str]) -> bool {
    if paths.is_empty() {
        return false;
    }
    let data = file_list(paths);
    let text = wide(&paths.join("\r\n"));
    unsafe {
        let Some(_lock) = clipboard(owner) else { return false };
        if EmptyClipboard() == 0 || !put(CF_HDROP as u32, &data) {
            return false;
        }
        put(CF_UNICODETEXT as u32, bytes(&text));
        put(own(), &[1]);
        true
    }
}
/// DROPFILES 的宽字符列表以双空字符结束，剪贴板和系统拖放共用同一数据布局。
pub fn file_list(paths: &[&str]) -> Vec<u8> {
    let mut v = vec![0u8; 20];
    v[0] = 20;
    v[16] = 1;
    for path in paths {
        for unit in path.encode_utf16().chain([0]) {
            v.extend_from_slice(&unit.to_le_bytes())
        }
    }
    v.extend_from_slice(&[0, 0]);
    v
}
pub fn copy_image(owner: HWND, image: &Canvas, path: Option<&str>) -> bool {
    let sequence = unsafe { GetClipboardSequenceNumber() };
    copy_ready(owner, image, path, image.png().ok().as_deref(), sequence)
}
/// 大图可提前在后台编码，写入时持有系统剪贴板再核对序号，避免覆盖用户刚复制的内容。
pub fn copy_ready(owner: HWND, image: &Canvas, path: Option<&str>, png: Option<&[u8]>, sequence: u32) -> bool {
    unsafe {
        let bmp = image.bitmap();
        if bmp.is_null() {
            return false;
        }
        let Some(_lock) = clipboard(owner) else {
            DeleteObject(bmp);
            return false;
        };
        if GetClipboardSequenceNumber() != sequence
            || EmptyClipboard() == 0
            || SetClipboardData(CF_BITMAP as u32, bmp).is_null()
        {
            DeleteObject(bmp);
            return false;
        }
        put(own(), &[1]);
        if let Some(data) = png {
            put(RegisterClipboardFormatW(w!("PNG")), data);
        }
        if let Some(path) = path {
            put(CF_HDROP as u32, &file_list(&[path]));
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
/// 只在用户选择收藏时获取资源管理器文件列表，不自动采集。
pub fn copied_files() -> Option<Vec<String>> {
    let _lock = clipboard(null_mut())?;
    Some(unsafe { files(GetClipboardData(CF_HDROP as u32)) })
}
/// 加锁后重新核对版本，避免清除倒计时内新复制的内容。占用时由短定时器重试。
pub fn clear_matching(owner: HWND, sequence: u32) -> Option<bool> {
    let _lock = clipboard(owner)?;
    unsafe { Some(GetClipboardSequenceNumber() == sequence && EmptyClipboard() != 0) }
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
        .or_else(|| html.starts_with("Version:").then(|| html.find('<').map(|i| &html[i..])).flatten())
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
pub fn clipboard_app() -> String {
    unsafe { window_app(GetClipboardOwner()) }
}
/// 只读取进程文件名，场景和分流均不记录窗口标题及路径。
pub fn window_app(window: HWND) -> String {
    unsafe {
        use windows_sys::Win32::System::Threading::*;
        let mut pid = 0;
        GetWindowThreadProcessId(window, &mut pid);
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
/// 只接收单图 HTML，网页正文、脚本和附带的说明文字都不能被当成截图。
fn single_image(html: &[u8], extra: &str) -> bool {
    let source = String::from_utf8_lossy(html);
    let lower = source.to_ascii_lowercase();
    if !html_body(html).trim().is_empty()
        || ["<script", "<iframe", "<object", "<svg"].iter().any(|tag| lower.contains(tag))
    {
        return false;
    }
    let mut images =
        lower.split('<').filter(|v| v.strip_prefix("img").is_some_and(|s| s.starts_with([' ', '\t', '\r', '\n', '>'])));
    let Some(tag) = images.next() else { return false };
    if images.next().is_some() {
        return false;
    }
    let text = extra.trim();
    if text.is_empty() {
        return true;
    }
    if !crate::model::web(text) {
        return false;
    }
    let text = text.to_ascii_lowercase();
    let Some((_, src)) = tag.split_once("src=") else { return false };
    let src = src
        .trim_start_matches(['\'', '"'])
        .split(['\'', '"', ' ', '>'])
        .next()
        .unwrap_or_default()
        .replace("&amp;", "&");
    text == src
}
/// 资源管理器复制文件通常也会携带缩略图，必须有明确的聊天软件格式和来源。
fn chat_image(owner: &str, paths: &[String], wechat_formats: bool, mixed: bool) -> bool {
    !mixed
        && paths.len() == 1
        && crate::model::is_image(&paths[0])
        && (matches!(owner, "qq" | "tim") || wechat_formats && matches!(owner, "wechat" | "weixin"))
}
/// 原生剪贴板 DIB 没有 BMP 文件头。校验行跨度、位域与调色板后，保留 V5 显式透明度。
fn decode_dib(raw: &[u8]) -> Option<Canvas> {
    if !(40..=64 * 1024 * 1024).contains(&raw.len()) {
        return None;
    }
    let word = |i: usize| u32::from_le_bytes(raw[i..i + 4].try_into().unwrap());
    let header = word(0) as usize;
    let w = word(4) as i32;
    let signed = word(8) as i32;
    let h = signed.checked_abs()?;
    let depth = (word(12) >> 16) as usize;
    let mode = word(16);
    if !matches!(header, 40 | 52 | 56 | 108 | 124)
        || raw.len() < header
        || !(1..=32768).contains(&w)
        || !(1..=32768).contains(&h)
        || w as u64 * h as u64 > 24_000_000
        || word(12) & 0xffff != 1
        || !matches!(depth, 1 | 4 | 8 | 16 | 24 | 32)
        || !matches!(mode, 0 | 3 | 6)
        || mode != 0 && !matches!(depth, 16 | 32)
    {
        return None;
    }
    let used = word(32) as usize;
    if depth <= 8 && used > 1 << depth {
        return None;
    }
    let palette = if used == 0 && depth <= 8 { 1 << depth } else { used };
    let masks = if header == 40 && mode != 0 {
        if mode == 6 {
            16
        } else {
            12
        }
    } else {
        0
    };
    if header == 124 && word(116) != 0 {
        return None;
    }
    let offset = header + masks + palette * 4;
    let stride = (w as usize * depth).div_ceil(32) * 4;
    let end = offset + stride * h as usize;
    if end > raw.len() {
        return None;
    }
    if mode != 0 {
        let mut seen = 0u32;
        for i in 0..if header >= 56 || mode == 6 { 4 } else { 3 } {
            if 44 + i * 4 > header + masks {
                return None;
            }
            let mask = word(40 + i * 4);
            if i == 3 && mode == 3 && mask == 0 {
                continue;
            }
            if mask == 0 || mask & seen != 0 || (mask as u64) >= (1u64 << depth) {
                return None;
            }
            let norm = mask >> mask.trailing_zeros();
            if norm & norm.wrapping_add(1) != 0 {
                return None;
            }
            seen |= mask;
        }
    }
    if depth == 32 && (mode == 0 || word(40) == 0xff0000 && word(44) == 0xff00 && word(48) == 255) {
        let alpha = (header >= 56 || mode == 6 && header == 40) && word(52) == 0xff000000;
        let mut c = Canvas::new(w, h).ok()?;
        for (y, dst) in c.data().chunks_exact_mut(w as usize).enumerate() {
            let row = if signed < 0 { y } else { h as usize - 1 - y };
            for (x, px) in dst.iter_mut().enumerate() {
                let color = word(offset + row * stride + x * 4);
                let a = if alpha { color >> 24 } else { 255 };
                let channel = |shift: u32| (((color >> shift & 255) * a + 127) / 255) << shift;
                *px = a << 24 | channel(16) | channel(8) | channel(0)
            }
        }
        return Some(c);
    }
    let mut bmp = vec![0u8; 14];
    bmp[0..2].copy_from_slice(b"BM");
    bmp[2..6].copy_from_slice(&((end + 14) as u32).to_le_bytes());
    bmp[10..14].copy_from_slice(&((offset + 14) as u32).to_le_bytes());
    bmp.extend_from_slice(&raw[..end]);
    Canvas::memory(&bmp, 32768).ok()
}
pub(super) fn decode_image(format: u32, data: &[u8]) -> Option<Canvas> {
    if format == CF_DIBV5 as u32 || format == CF_DIB as u32 {
        decode_dib(data)
    } else {
        Canvas::memory(data, 32768).ok()
    }
}
/// 工作线程不能转交 Windows 画布或系统句柄，只向消息线程发送自有像素或文字。
pub enum Collected {
    Image(i32, i32, Vec<u32>),
    Text(String),
}
/// 快捷启动只判断格式。选择具体操作时才在后台解码，避免展开窗口就读取图片或文件。
pub(super) fn image_offer(excluded: &[String]) -> Option<u32> {
    unsafe {
        let _guard = clipboard(null_mut())?;
        let source = clipboard_app();
        if !excluded.is_empty() && (source.is_empty() || excluded.iter().any(|v| v.eq_ignore_ascii_case(&source))) {
            return None;
        }
        if IsClipboardFormatAvailable(RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing"))) != 0
        {
            return None;
        }
        [
            CF_BITMAP as u32,
            CF_DIB as u32,
            CF_DIBV5 as u32,
            RegisterClipboardFormatW(w!("PNG")),
            RegisterClipboardFormatW(w!("image/png")),
        ]
        .iter()
        .any(|&v| IsClipboardFormatAvailable(v) != 0)
        .then(|| GetClipboardSequenceNumber())
    }
}
pub fn clipboard_read(
    sequence: u32,
    excluded: Vec<String>,
    pictures: bool,
    text: bool,
) -> io::Result<std::thread::JoinHandle<Option<Collected>>> {
    read_worker(sequence, true, excluded, pictures, text)
}
pub(super) fn read_worker(
    sequence: u32,
    auto: bool,
    excluded: Vec<String>,
    pictures: bool,
    text: bool,
) -> io::Result<std::thread::JoinHandle<Option<Collected>>> {
    std::thread::Builder::new().name("clipboard".into()).spawn(move || unsafe {
        if OleInitialize(null()) < 0 {
            return None;
        }
        let result = if sequence == GetClipboardSequenceNumber() {
            read_clip_filtered(auto, pictures, text, &excluded).map(|clip| match clip {
                Clip::Image(img) => Collected::Image(img.w, img.h, img.pixels().to_vec()),
                Clip::Text(s) => Collected::Text(s),
            })
        } else {
            None
        };
        OleUninitialize();
        result
    })
}
pub fn read_clip(auto: bool, pictures: bool, text: bool) -> Option<Clip> {
    read_clip_filtered(auto, pictures, text, &[])
}
/// 在锁定同一份剪贴板后核对来源，避免先复制正文再判定排除应用。
pub(super) fn read_clip_filtered(auto: bool, pictures: bool, text: bool, excluded: &[String]) -> Option<Clip> {
    unsafe {
        let lock = clipboard(null_mut())?;
        if auto && !excluded.is_empty() {
            let source = clipboard_app();
            if source.is_empty() || excluded.iter().any(|v| v.eq_ignore_ascii_case(&source)) {
                return None;
            }
        }
        let has = |n| IsClipboardFormatAvailable(n) != 0;
        if auto && (has(own()) || has(RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")))) {
            return None;
        }
        let html = RegisterClipboardFormatW(w!("HTML Format"));
        let formats = ["PNG", "image/png", "image/jpeg", "image/jpg", "image/gif", "image/tiff", "image/bmp", "JFIF"]
            .map(|k| RegisterClipboardFormatW(wide(k).as_ptr()));
        let has_image =
            has(CF_BITMAP as u32) || has(CF_DIB as u32) || has(CF_DIBV5 as u32) || formats.iter().any(|&n| has(n));
        let has_text = has(CF_UNICODETEXT as u32) || has(CF_TEXT as u32);
        let rich = has(RegisterClipboardFormatW(w!("Rich Text Format")));
        let mut fallback = None;
        if has(CF_HDROP as u32) {
            let files = files(GetClipboardData(CF_HDROP as u32));
            if !auto && !(has_image && has(own())) {
                drop(lock);
                if files.len() == 1 && pictures && crate::model::is_image(&files[0]) {
                    if let Ok(img) = Canvas::load(&files[0], 32768) {
                        return Some(Clip::Image(img));
                    }
                }
                return (text && !files.is_empty()).then(|| Clip::Text(files.join("\n")));
            }
            if auto
                && (!pictures
                    || !has_image
                    || !chat_image(
                        &clipboard_app(),
                        &files,
                        has(formats[1]) && has(CF_DIB as u32),
                        has_text || has(html) || rich,
                    ))
            {
                return None;
            }
            fallback = files.into_iter().next().filter(|p| Path::new(p).is_absolute() && !p.starts_with(r"\\"));
        }
        if has_image {
            if !pictures || auto && (rich || has_text && !has(html)) {
                return None;
            }
            if auto && has(html) {
                let raw = block_data(GetClipboardData(html), 1024 * 1024)?;
                let extra = if has_text {
                    unicode(&block_data(GetClipboardData(CF_UNICODETEXT as u32), 65536)?)
                } else {
                    String::new()
                };
                if !single_image(&raw, &extra) {
                    return None;
                }
            }
            // 按优先级逐个尝试，避免一次复制 PNG、DIBV5 和 DIB 的全部像素。
            // 重新获取剪贴板锁时核对序号，拒绝把下一次复制的内容拼到本次结果里。
            let mut guard = Some(lock);
            let mut seq = GetClipboardSequenceNumber();
            for format in formats.into_iter().chain([CF_DIBV5 as u32, CF_DIB as u32]) {
                if guard.is_none() {
                    guard = Some(clipboard(null_mut())?);
                    if GetClipboardSequenceNumber() != seq {
                        return None;
                    }
                }
                if !has(format) {
                    continue;
                }
                let Some(data) = block_data(GetClipboardData(format), 64 * 1024 * 1024) else { continue };
                seq = GetClipboardSequenceNumber();
                drop(guard.take());
                if let Some(img) = decode_image(format, &data) {
                    return Some(Clip::Image(img));
                }
            }
            if guard.is_none() {
                guard = Some(clipboard(null_mut())?);
                if GetClipboardSequenceNumber() != seq {
                    return None;
                }
            }
            let bmp = GetClipboardData(CF_BITMAP as u32);
            if !bmp.is_null() {
                if let Ok(img) = Canvas::from_bitmap(bmp) {
                    return Some(Clip::Image(img));
                }
            }
            drop(guard);
            return fallback.and_then(|path| Canvas::load(&path, 32768).ok()).map(Clip::Image);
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
    fn file_list_is_unicode_and_double_terminated() {
        let paths = [r"C:\合成目录\图 1.png", r"C:\合成目录\文件 2.txt"];
        let bytes = file_list(&paths);
        assert_eq!(bytes[0], 20);
        assert_eq!(bytes[16], 1);
        let (pairs, rest) = bytes[20..].as_chunks::<2>();
        assert!(rest.is_empty());
        let units: Vec<u16> = pairs.iter().copied().map(u16::from_le_bytes).collect();
        assert_eq!(String::from_utf16(&units).unwrap(), format!("{}\0{}\0\0", paths[0], paths[1]));
    }
    #[test]
    fn tidy_preview_keeps_order_and_json_literals() {
        let lines = " A \r\n\r\nB\r\n A ";
        assert_eq!(tidy_note(lines, 1).unwrap(), " A \r\nB\r\n A ");
        assert_eq!(tidy_note(lines, 2).unwrap(), " A \r\n\r\nB");
        assert_eq!(tidy_note(lines, 3).unwrap(), "A\r\n\r\nB\r\nA");
        assert_eq!(tidy_note("大小Abc", 4).unwrap(), "大小ABC");
        assert_eq!(tidy_note("ABC", 5).unwrap(), "abc");
        let json = r#"{"z":12345678901234567890123456,"a":[" x, \"y:",{},[],null],"z":1.00}"#;
        let pretty = tidy_note(json, 6).unwrap();
        assert!(pretty.starts_with("{\r\n  \"z\": 12345678901234567890123456,"));
        assert!(pretty.contains(r#"" x, \"y:""#));
        assert!(pretty.ends_with("\"z\": 1.00\r\n}"));
        assert_eq!(tidy_note(&pretty, 6).unwrap(), pretty);
        assert!(tidy_note("[}", 6).is_err() && tidy_note("   ", 1).is_err());
    }
    #[test]
    fn single_web_picture() {
        let html = b"Version:1.0\n<!--StartFragment--><a><IMG src='https://example.org/a.png'></a><!--EndFragment-->";
        assert!(single_image(html, ""));
        assert!(single_image(html, "https://example.org/a.png"));
        for text in ["额外正文", "https://example.org/b.png"] {
            assert!(!single_image(html, text))
        }
        for body in ["<script>x</script><img src='a'>", "图文<img src='a'>", "<img src='a'><IMG src='b'>", "<imgx>"] {
            assert!(!single_image(body.as_bytes(), ""))
        }
    }
    #[test]
    fn chat_and_bitmap_fallback() {
        let _rt = crate::paint::Runtime::start().unwrap();
        let files = vec![r"D:\不存在的临时目录\示例.png".to_owned()];
        for owner in ["qq", "tim", "weixin", "wechat"] {
            assert!(chat_image(owner, &files, true, false));
            assert!(!chat_image(owner, &files, true, true));
            assert!(!chat_image(owner, &[files[0].clone(), files[0].clone()], true, false));
        }
        assert!(!chat_image("explorer", &files, true, false));
        assert!(!chat_image("wechat", &files, false, false));
        assert!(!chat_image("qq", &["示例.txt".into()], true, false));
        let mut img = Canvas::new(19, 13).unwrap();
        img.clear(0xff1a3355);
        img.data()[4] = 0x80008000;
        let out = decode_image(0xc000, &[0, 1]).or_else(|| decode_image(0xc001, &img.png().unwrap())).unwrap();
        assert_eq!(img.pixels(), out.pixels());
    }
    #[test]
    fn dib_orientation_alpha_and_bounds() {
        let _rt = crate::paint::Runtime::start().unwrap();
        let mut raw = vec![0u8; 132];
        for (i, v) in [
            (0, 124u32),
            (4, 1),
            (8, (-2i32) as u32),
            (12, 0x00200001),
            (16, 3),
            (20, 8),
            (40, 0xff0000),
            (44, 0xff00),
            (48, 0xff),
            (52, 0xff000000),
            (124, 0x80ff0000),
            (128, 0x0000ff00),
        ] {
            raw[i..i + 4].copy_from_slice(&v.to_le_bytes())
        }
        assert_eq!(decode_dib(&raw).unwrap().pixels(), [0x80800000, 0]);
        raw[8..12].copy_from_slice(&2u32.to_le_bytes());
        assert_eq!(decode_dib(&raw).unwrap().pixels(), [0, 0x80800000]);
        for (i, v) in [
            (0, 100u32),
            (4, u32::MAX),
            (8, 0x80000000),
            (12, 0x00100002),
            (16, 2),
            (32, 0xffff_ffff),
            (40, 0xff00),
            (116, 1),
        ] {
            let mut bad = raw.clone();
            bad[i..i + 4].copy_from_slice(&v.to_le_bytes());
            assert!(decode_dib(&bad).is_none())
        }
        for n in 0..raw.len() {
            assert!(decode_dib(&raw[..n]).is_none())
        }
        let mut rgb = vec![0; 44];
        rgb[0] = 40;
        rgb[4] = 1;
        rgb[8] = 1;
        rgb[12] = 1;
        rgb[14] = 32;
        rgb[42] = 0xff;
        assert_eq!(decode_dib(&rgb).unwrap().pixels(), [0xffff0000])
    }
    #[test]
    fn fragments() {
        let html =
            "Version:1.0\n<!--StartFragment--><p>示例 &amp; 测试<br>二</p><script>不可见</script><!--EndFragment-->";
        assert_eq!(html_body(html.as_bytes()), "示例 & 测试\n二");
        assert_eq!(unicode(&[65, 0, 0, 0, 66, 0]), "A");
    }
}
