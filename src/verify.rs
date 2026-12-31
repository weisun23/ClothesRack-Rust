//! 内置验收仅在指定参数下运行。使用合成窗口和临时数据，取色专项另用非交互窗口站的剪贴板。
mod plus;
use super::*;
use std::io::Write;
use windows_sys::Win32::System::{ProcessStatus::*, StationsAndDesktops::*};

pub(super) fn memory() -> (usize, usize) {
    unsafe {
        let mut p: PROCESS_MEMORY_COUNTERS_EX = zeroed();
        p.cb = std::mem::size_of_val(&p) as u32;
        GetProcessMemoryInfo(GetCurrentProcess(), (&mut p as *mut PROCESS_MEMORY_COUNTERS_EX).cast(), p.cb);
        (p.WorkingSetSize / 1024, p.PrivateUsage / 1024)
    }
}
fn cpu() -> u64 {
    unsafe {
        let (mut create, mut exit, mut kernel, mut user) = (zeroed(), zeroed(), zeroed(), zeroed());
        GetProcessTimes(GetCurrentProcess(), &mut create, &mut exit, &mut kernel, &mut user);
        let ticks = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
        (ticks(kernel) + ticks(user)) / 10000
    }
}
pub(super) fn assert_ok(b: bool, name: &str) -> io::Result<()> {
    if b {
        Ok(())
    } else {
        Err(io::Error::other(name.to_owned()))
    }
}
fn settle_dates(app: &mut App) -> io::Result<()> {
    let start = Instant::now();
    while app.date_reader.is_some() && start.elapsed() < Duration::from_secs(12) {
        std::thread::sleep(Duration::from_millis(6));
        app.accept_dates()?
    }
    assert_ok(!app.ui.loading_dates && app.date_reader.is_none(), "日期筛选超时")
}
pub(super) fn settle_thumbs(app: &mut App) -> io::Result<()> {
    settle_dates(app)?;
    let start = Instant::now();
    while app.decoding.is_some() && start.elapsed() < Duration::from_secs(12) {
        std::thread::sleep(Duration::from_millis(8));
        app.accept_thumbs()?
    }
    assert_ok(app.decoding.is_none() && app.ui.unreadable.is_empty(), "缩略图解码超时或失败")
}
pub(super) fn pump(app: &mut App, ms: u64) -> io::Result<()> {
    let until = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < until {
        assert_ok(app.dispatch(Some(until))?, "窗口提前退出")?;
    }
    Ok(())
}
pub fn run() -> io::Result<()> {
    unsafe {
        #[cfg(debug_assertions)]
        if std::env::args_os().nth(2).is_some_and(|arg| arg == "--taskbar-test") {
            return verify_taskbar();
        }
        if std::env::args_os().nth(2).is_some_and(|arg| arg == "--color-test") {
            return verify_color();
        }
        let name = wide(&format!("RackVerify-{}", GetCurrentProcessId()));
        let original = GetThreadDesktop(GetCurrentThreadId());
        let desk = CreateDesktopW(name.as_ptr(), null(), null(), 0, 0x1ff, null());
        if desk.is_null() || SetThreadDesktop(desk) == 0 {
            return Err(io::Error::last_os_error());
        }
        let ret = if OleInitialize(null()) < 0 {
            Err(io::Error::other("独立桌面 OLE 初始化失败"))
        } else {
            let result = verify_ui(desk);
            OleUninitialize();
            result
        };
        SetThreadDesktop(original);
        CloseDesktop(desk);
        ret
    }
}
/// 只有显式运行调试版专项才连接真实任务栏。测试窗不激活、不读取用户配置、不注册剪贴板或热键。
#[cfg(debug_assertions)]
fn verify_taskbar() -> io::Result<()> {
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    unsafe extern "system" fn notice(h: HWND, msg: u32, a: usize, b: isize, id: usize, _: usize) -> isize {
        if msg as usize == id {
            PostMessageW(h, WM_APP + 192, 0, 0);
        }
        DefSubclassProc(h, msg, a, b)
    }
    let _runtime = paint::Runtime::start()?;
    let ico = icon();
    init(ico)?;
    let h = window("晾衣架 · 任务栏测试", WS_EX_ACCEPTFILES)?;
    let mut frame = Canvas::new(320, 200)?;
    frame.clear(WHITE);
    let (work, _) = monitor(true);
    let notification = unsafe { RegisterWindowMessageW(w!("TaskbarButtonCreated")) };
    assert_ok(
        notification != 0 && unsafe { SetWindowSubclass(h, Some(notice), notification as usize, 0) != 0 },
        "无法监听任务栏创建",
    )?;
    let mut report = fs::File::create("taskbar.txt")?;
    for panel in [true, false, true] {
        hide(h);
        panel_taskbar(h, panel)?;
        topmost(h, false)?;
        frame.present(h, work.x + 5, work.y + 5, 0)?;
        show(h, false);
        let until = Instant::now() + Duration::from_millis(if panel { 4800 } else { 650 });
        let mut created = false;
        while Instant::now() < until {
            let mut msg: MSG = unsafe { zeroed() };
            if unsafe { PeekMessageW(&mut msg, h, 0, 0, PM_REMOVE) } == 0 {
                std::thread::sleep(Duration::from_millis(10));
            } else if msg.message == WM_APP + 192 {
                created = true;
                break;
            } else {
                unsafe {
                    DispatchMessageW(&msg);
                }
            }
        }
        hide(h);
        writeln!(report, "普通面板={panel} 收到 Windows TaskbarButtonCreated={created}")?;
        assert_ok(panel == created, "任务栏按钮实际创建与主窗样式不符")?;
    }
    unsafe {
        DestroyWindow(h);
        DestroyIcon(ico);
    }
    writeln!(report, "通过 非激活测试窗与真实任务栏创建通知，未读取本机资料")
}
/// 两个离线生成的固定测试矩阵。使用保留的 .invalid 域名，测试不需要访问网络。
fn qr_sample() -> io::Result<Canvas> {
    let url: [u32; 29] = [
        0x1fd0a47f, 0x1053c241, 0x1759085d, 0x175d225d, 0x174d6c5d, 0x105c0b41, 0x1fd5557f, 0x69d00, 0x19c5992f,
        0x1730e4ff, 0xcdc21c1, 0xa96cdb, 0xe42fb82, 0x1e052c7f, 0x12cbf40d, 0x2aeafe3, 0x4519a82, 0x1f3cf47b, 0x642865,
        0x5915f73, 0x1b42d9f9, 0x113311, 0x1fc3ef5d, 0x1052ab11, 0x17558ffa, 0x174cf921, 0x1740358f, 0x105d6d0b,
        0x1fd6d97a,
    ];
    let note: [u32; 21] = [
        0x1fd87f, 0x105541, 0x17485d, 0x174e5d, 0x17525d, 0x105f41, 0x1fd57f, 0x1300, 0x1cdef3, 0xea3e6, 0x19daa6,
        0x19a955, 0x6c511, 0x1d9d, 0x1fc288, 0x1057fe, 0x1749fb, 0x174d16, 0x1754af, 0x105f64, 0x1fd939,
    ];
    let mut c = Canvas::new(720, 360)?;
    c.clear(WHITE);
    let buf = c.data();
    for (start, code) in [(24, &url[..]), (264, &note[..]), (498, &url[..])] {
        for (y, row) in code.iter().enumerate() {
            for x in 0..code.len() {
                if row & (1 << (code.len() - 1 - x)) == 0 {
                    continue;
                }
                for i in 0..6 {
                    let offset = (56 + y * 6 + i) * 720 + start + x * 6;
                    buf[offset..offset + 6].fill(0xff000000);
                }
            }
        }
    }
    Ok(c)
}

/// 同一窗口站内的桌面共享剪贴板。只在非交互窗口站执行，隔离失败时禁止写入。
fn verify_color() -> io::Result<()> {
    unsafe {
        let rights = WINSTA_READATTRIBUTES | WINSTA_CREATEDESKTOP | WINSTA_ACCESSCLIPBOARD | WINSTA_ACCESSGLOBALATOMS;
        let original = GetProcessWindowStation();
        let station = CreateWindowStationW(null(), 0, rights as u32, null());
        let failed = |step: &str| io::Error::other(format!("{step} {}", io::Error::last_os_error()));
        if station.is_null() {
            return Err(failed("创建独立窗口站"));
        }
        if SetProcessWindowStation(station) == 0 {
            return Err(failed("切换到测试窗口站"));
        }
        let desk = CreateDesktopW(w!("ColorCheck"), null(), null(), 0, 0x1ff, null());
        if desk.is_null() {
            return Err(failed("创建测试桌面"));
        }
        if SetThreadDesktop(desk) == 0 {
            return Err(failed("进入测试桌面"));
        }
        let mut flags: USEROBJECTFLAGS = zeroed();
        let mut length = 0;
        let actual = GetProcessWindowStation();
        if actual == original
            || actual != station
            || GetUserObjectInformationW(
                actual,
                UOI_FLAGS,
                (&mut flags as *mut USEROBJECTFLAGS).cast(),
                std::mem::size_of_val(&flags) as u32,
                &mut length,
            ) == 0
            || flags.dwFlags & WSF_VISIBLE as u32 != 0
        {
            return Err(io::Error::other("剪贴板隔离校验失败"));
        }
        // 桌面剪贴板不参与测试，测试站已有内容时也不覆盖。
        if OpenClipboard(null_mut()) == 0 {
            return Err(failed("打开测试剪贴板"));
        }
        let empty = CountClipboardFormats() == 0 && GetClipboardOwner().is_null();
        let own = IsClipboardFormatAvailable(RegisterClipboardFormatW(w!("PicRope.OwnClipboard"))) != 0;
        CloseClipboard();
        // 同一非交互站的上一次测试若提前中断，仅识别本程序写入的固定测试样本。
        let previous = own
            && matches!(read_clip(false, false, true), Some(Clip::Text(s)) if matches!(s.as_str(),
            "两行文字\r\n剪贴板编辑" | "#118844" | "#125ABC" | "rgb(17, 136, 68)" | "rgb(18, 90, 188)"
                | "任务 #001 / 001" | "任务 #002 / 002" | "任务 #003 / 003"));
        assert_ok(empty || previous, "测试站剪贴板已被占用，跳过写入")?;
        let root = std::env::current_dir()?.join(format!("check-{}", GetCurrentProcessId()));
        fs::create_dir(&root)?;
        let mut report = fs::File::create(root.join("results.txt"))?;
        writeln!(report, "进入独立非交互窗口站")?;
        let _runtime = paint::Runtime::start()?;
        let ico = icon();
        init(ico)?;
        let mut app = App::new(root, ico)?;
        let edit = CreateWindowExW(
            0,
            w!("EDIT"),
            null(),
            WS_POPUP | (ES_AUTOHSCROLL | ES_MULTILINE | ES_AUTOVSCROLL) as u32,
            0,
            0,
            300,
            30,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        );
        assert_ok(!edit.is_null(), "测试输入框创建失败")?;
        let paste = || {
            SetWindowTextW(edit, w!(""));
            SendMessageW(edit, WM_PASTE, 0, 0);
            let mut text = [0u16; 64];
            let len = GetWindowTextW(edit, text.as_mut_ptr(), 64);
            String::from_utf16_lossy(&text[..len as usize])
        };
        // 使用系统编辑框的 WM_COPY 生成无应用私有标记的剪贴板内容。
        SetWindowTextW(edit, w!("仅作排除验收"));
        SendMessageW(edit, 0x00b1, 0, -1);
        SendMessageW(edit, WM_COPY, 0, 0);
        let name = std::env::current_exe()?.file_stem().unwrap().to_string_lossy().to_ascii_lowercase();
        let read = |excluded| {
            clipboard_read(GetClipboardSequenceNumber(), excluded, false, true)?
                .join()
                .map_err(|_| io::Error::other("采集线程异常"))
        };
        let ordinary = read(vec![])?;
        let excluded = read(vec![name])?;
        let manual = plain_text();
        let cleared = OpenClipboard(app.h) != 0 && GetClipboardOwner() == edit && EmptyClipboard() != 0;
        CloseClipboard();
        assert_ok(
            cleared
                && matches!(ordinary,Some(Collected::Text(s)) if s=="仅作排除验收")
                && excluded.is_none()
                && manual.as_deref() == Some("仅作排除验收"),
            "排除应用或手动读取失败",
        )?;
        writeln!(report, "通过 编辑框复制样本可采集、排除同一进程不采集、手动读取仍有效")?;
        let old = app.s.clone();
        app.read_cancelled = false;
        app.s.smart_clip = true;
        app.s.collect_text = true;
        app.accept_clip(Some(Collected::Text("select id from sample".into())))?;
        assert_ok(app.s.texts[0].category == "SQL", "智能分类未写入")?;
        app.s.collect_text = false;
        app.s.expire_secret = 15;
        app.notified = GetClipboardSequenceNumber();
        app.accept_clip(Some(Collected::Text("验证码 654321".into())))?;
        assert_ok(app.s.texts.len() == 1 && app.secret_deadline.is_some(), "敏感文字写入了历史或未安排到期清除")?;
        app.s = old;
        app.sync();
        app.save()?;
        writeln!(report, "通过 智能分类与敏感文字不入历史，独立清除开关不启用收集")?;
        let mut src = Canvas::new(800, 600)?;
        src.clear(0xff125abc);
        src.data()[344 * 800 + 420] = 0xff118844;
        let mut ed = Editor::new(src, false);
        ed.pointer = (123, 200);
        app.show_editor(ed, rect(0, 0, 800, 600), 1.)?;
        let context = windows_sys::Win32::UI::Input::Ime::ImmGetContext(app.h);
        if !context.is_null() {
            windows_sys::Win32::UI::Input::Ime::ImmReleaseContext(app.h, context);
            return Err(io::Error::other("绘图窗口仍关联输入法"));
        }
        let dispatch_c = |app: &mut App, msg, shift, ctrl| -> io::Result<()> {
            let mut keys = [0u8; 256];
            keys[16] = if shift { 128 } else { 0 };
            keys[17] = if ctrl { 128 } else { 0 };
            keys[18] = if msg == WM_SYSKEYDOWN { 128 } else { 0 };
            assert_ok(SetKeyboardState(keys.as_ptr()) != 0, "模拟按键状态失败")?;
            let target = GetFocus();
            assert_ok(target == app.h, "截图主窗未获得键盘焦点")?;
            assert_ok(PostMessageW(target, msg, 67, 0x002e0001) != 0, "测试按键投递失败")?;
            pump(app, 90)
        };
        for (msg, shift, expected) in
            [(WM_KEYDOWN, false, "#125ABC"), (WM_KEYDOWN, true, "rgb(18, 90, 188)"), (WM_SYSKEYDOWN, false, "#125ABC")]
        {
            dispatch_c(&mut app, msg, shift, false)?;
            assert_ok(paste() == expected, "原生编辑框未能粘贴色值")?;
            assert_ok(
                app.ed.as_ref().unwrap().picked.as_ref().is_some_and(|(_, v, ok)| *ok && v == expected),
                "取色提示与粘贴值不符",
            )?;
            writeln!(report, "通过 按键消息 {msg} Shift={shift} 实际粘贴 {expected}")?;
        }
        for format in [2, 3] {
            app.ed.as_mut().unwrap().format = format;
            dispatch_c(&mut app, WM_KEYDOWN, false, false)?;
            assert_ok(paste() == editor::color_value(0xff125abc, format), "HSL 或 HSV 粘贴异常")?;
        }
        app.ed.as_mut().unwrap().format = 0;
        writeln!(report, "通过 HSL 和 HSV 取色后实际粘贴")?;
        app.mouse(&MSG { hwnd: app.h, message: WM_LBUTTONDOWN, ..zeroed() }, 120, 192)?;
        app.mouse(&MSG { hwnd: app.h, message: WM_MOUSEMOVE, ..zeroed() }, 420, 344)?;
        dispatch_c(&mut app, WM_KEYDOWN, true, false)?;
        assert_ok(paste() == "rgb(17, 136, 68)", "拖动选区时未收到取色结果")?;
        dispatch_c(&mut app, WM_KEYDOWN, false, false)?;
        assert_ok(paste() == "#118844", "按住左键时 C 取色失败")?;
        app.frame.as_ref().unwrap().save(&app.root.join("取色回读.png"))?;
        app.mouse(&MSG { hwnd: app.h, message: WM_LBUTTONUP, ..zeroed() }, 420, 344)?;
        assert_ok(app.ed.as_ref().is_some_and(|e| e.area == rect(120, 192, 300, 152)), "取色改变原选区")?;
        writeln!(report, "通过 拖动时按键取色并保留框选")?;
        app.mouse(&MSG { hwnd: app.h, message: WM_MOUSEMOVE, ..zeroed() }, 125, 202)?;
        dispatch_c(&mut app, WM_KEYDOWN, false, false)?;
        app.key(27)?;
        assert_ok(app.ed.is_none() && paste() == "#125ABC", "退出后色值丢失")?;
        writeln!(report, "通过 框选后取色、Esc 退出、原生编辑框粘贴")?;
        let mut solid = Canvas::new(800, 600)?;
        solid.clear(0xff118844);
        let mut picker = Editor::new(solid, false);
        picker.pick_only = true;
        picker.pointer = (45, 67);
        app.show_editor(picker, rect(0, 0, 800, 600), 1.)?;
        dispatch_c(&mut app, WM_KEYDOWN, false, false)?;
        assert_ok(app.ed.is_none() && paste() == "#118844", "独立取色未退出或无法粘贴")?;
        writeln!(report, "通过 独立取色自动退出并可粘贴")?;
        // 筛掉重复内容，并检查只读结果不会写入贴板、文字历史或关闭截图。
        let mut codes = qr_sample()?;
        let sample_url = "https://example.invalid/coat?test=260";
        let values = paint::read_qr(codes.qr_pixels());
        assert_ok(
            values.len() == 2 && values.iter().any(|v| v == sample_url) && values.iter().any(|v| v == "晾衣架·离线"),
            "二维码多码或中文解码失败",
        )?;
        let blank = codes.crop(rect(0, 250, 710, 100))?;
        assert_ok(paint::read_qr(blank.qr_pixels()).is_empty(), "空白误报二维码")?;
        for p in codes.data() {
            *p ^= 0x00ffffff
        }
        let cropped = codes.crop(rect(24, 56, 174, 174))?;
        assert_ok(paint::read_qr(cropped.qr_pixels()) == [sample_url], "贴边反色二维码没有留出白边")?;
        let saved = app.root.join("合成反色二维码.png");
        codes.save(&saved)?;
        app.qr_file(saved.to_string_lossy().into_owned())?;
        let inverted = app.qr_task.take().unwrap().join().map_err(|_| io::Error::other("识别线程异常"))??;
        assert_ok(inverted == values, "反色图片识别失败")?;
        let mut editor = Editor::new(codes, false);
        editor.area = rect(0, 0, 226, 245);
        app.show_editor(editor, rect(0, 0, 720, 360), 1.)?;
        let sequence = GetClipboardSequenceNumber();
        app.key(81)?;
        let selected = app
            .qr_task
            .take()
            .ok_or_else(|| io::Error::other("未识别 Q 键"))?
            .join()
            .map_err(|_| io::Error::other("选区识别线程异常"))??;
        assert_ok(selected == [sample_url], "识别内容超出了截图选区")?;
        app.key(81)?;
        let start = Instant::now();
        while !app.qr_task.as_ref().is_some_and(|t| t.is_finished()) && start.elapsed() < Duration::from_secs(8) {
            std::thread::sleep(Duration::from_millis(10))
        }
        // 在真实的只读编辑框里尝试写入。回调只在本测试线程处理，不能接触交互桌面。
        unsafe extern "system" fn check_result(h: HWND, _: u32, id: usize, _: u32) {
            KillTimer(h, id);
            let field = GetFocus();
            let mut buf = [0u16; 128];
            let len = GetWindowTextW(field, buf.as_mut_ptr(), 128);
            let text = String::from_utf16_lossy(&buf[..len.max(0) as usize]);
            SendMessageW(field, WM_CHAR, 88, 0);
            let read_only = GetWindowLongW(field, GWL_STYLE) & ES_READONLY != 0 && GetWindowTextLengthW(field) == len;
            let valid = read_only && text == "https://example.invalid/coat?test=260";
            PostThreadMessageW(GetCurrentThreadId(), WM_KEYDOWN, 27, 0);
            PostThreadMessageW(GetCurrentThreadId(), WM_APP + 190, valid as usize, 0);
        }
        assert_ok(app.qr_task.as_ref().is_some_and(|t| t.is_finished()), "二维码任务超时")?;
        let timer = SetTimer(null_mut(), 0, 60, Some(check_result));
        assert_ok(timer != 0, "只读结果测试计时器启动失败")?;
        app.poll_qr()?;
        KillTimer(null_mut(), timer);
        let mut response: MSG = zeroed();
        assert_ok(
            PeekMessageW(&mut response, null_mut(), WM_APP + 190, WM_APP + 190, PM_REMOVE) != 0 && response.wParam == 1,
            "未在实际只读文本框显示选区内容",
        )?;
        assert_ok(
            app.ed.is_some()
                && app.qr_task.is_none()
                && sequence == GetClipboardSequenceNumber()
                && paste() == "#118844"
                && app.s.texts.is_empty(),
            "二维码改变了剪贴板、文字历史或截图状态",
        )?;
        app.key(81)?;
        app.close();
        let until = Instant::now() + Duration::from_secs(6);
        while app.qr_task.as_ref().is_some_and(|t| !t.is_finished()) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5))
        }
        assert_ok(app.discard_qr, "离开时没有取消扫码结果")?;
        app.poll_qr()?;
        assert_ok(app.qr_task.is_none() && sequence == GetClipboardSequenceNumber(), "残留扫码任务或覆盖贴板")?;
        writeln!(
            report,
            "通过 离线二维码、中文、多码去重、反色、贴边、空白、Q 选区、只读框拒绝写入及关闭后不弹出结果，剪贴板不变"
        )?;

        // 使用相同的非交互剪贴板验证文字两种保存行为，真实用户桌面的剪贴板保持原状。
        app.open(Page::Texts)?;
        let id = app.s.add_text("待编辑的剪贴文字".into()).unwrap();
        app.s.rack_mut().place(Item::Note(id.clone()), 0, 0);
        app.save_text(Some(&id), "仅保存样本".into(), false)?;
        assert_ok(
            paste() == "#118844" && Item::Note(id.clone()).name(&app.s) == "仅保存样本",
            "仅保存修改了剪贴板或丢失原记录",
        )?;
        // 独立窗口站复核两种单击偏好下的实际正文和剪贴板序号，不触碰用户桌面。
        for immediate in [false, true] {
            app.s.instant_copy = immediate;
            app.open(Page::Rack)?;
            app.timer(PULSE, 0);
            app.slide = None;
            app.paint()?;
            let b = app.ui.hits.iter().find(|(_, a)| *a == Act::Card(0, 0)).unwrap().0;
            let seq = GetClipboardSequenceNumber();
            let before = paste();
            for message in [WM_LBUTTONDOWN, WM_LBUTTONUP] {
                app.mouse(&MSG { hwnd: app.h, message, ..zeroed() }, b.x + b.w / 2, b.y + b.h / 2)?;
            }
            assert_ok(app.composer.is_some() && app.pending_copy.is_none(), "点击便签未直接编辑")?;
            let q = app.composer.as_ref().unwrap();
            let e = q.edit;
            // 在隔离剪贴板中拖手柄，确认拖动本身也不会触发挂件复制。
            let (h, k) = (q.h, q.k);
            let frame = pos(h);
            let inset = (11. * k).round() as i32;
            let (x, y) = (frame.x + frame.w - inset, frame.y + frame.h - inset);
            plus::note_mouse(&mut app, WM_LBUTTONDOWN, x, y)?;
            for msg in [WM_MOUSEMOVE, WM_LBUTTONUP] {
                plus::note_mouse(&mut app, msg, x - 2 * inset, y - inset)?;
            }
            assert_ok(
                pos(h).w < frame.w && paste() == before && seq == GetClipboardSequenceNumber(),
                "缩放便签未生效或改写了隔离剪贴板",
            )?;
            let body = if immediate { "单击编辑原文" } else { "临时更新一行" };
            SendMessageW(e, 0xb1, 0, -1);
            SendMessageW(e, 0xc2, 1, wide(body).as_ptr() as isize);
            let mut keys = [0u8; 256];
            keys[17] = 128;
            SetKeyboardState(keys.as_ptr());
            PostMessageW(e, WM_KEYDOWN, 13, 1);
            pump(&mut app, GetDoubleClickTime() as u64 + 75)?;
            SetKeyboardState([0u8; 256].as_ptr());
            assert_ok(
                app.composer.is_none()
                    && app.s.texts[0].content == body
                    && paste() == before
                    && seq == GetClipboardSequenceNumber(),
                "保存或等待后剪贴板内容变化",
            )?;
        }
        app.s.instant_copy = false;
        let b = app.ui.hits.iter().find(|(_, a)| *a == Act::Card(0, 0)).unwrap().0;
        plus::choose_first(app.h, || {
            for message in [WM_RBUTTONDOWN, WM_RBUTTONUP] {
                app.mouse(&MSG { hwnd: app.h, message, ..zeroed() }, b.x + b.w / 2, b.y + b.h / 2)?;
            }
            Ok(())
        })?;
        assert_ok(paste() == "单击编辑原文", "复制正文失败")?;
        app.open(Page::Texts)?;
        writeln!(
            report,
            "通过 隔离剪贴板单击编辑、缩放窗口、两档立即复制偏好、Ctrl+Enter、等待双击间隔和主动复制正文"
        )?;
        app.save_text(Some(&id), "两行文字\r\n剪贴板编辑".into(), true)?;
        assert_ok(app.s.rack().locate(&Item::Note(id)).is_some(), "编辑后挂架引用丢失")?;
        assert_ok(paste() == "两行文字\r\n剪贴板编辑", "保存并复制后多行文本不匹配")?;
        PostThreadMessageW(GetCurrentThreadId(), WM_KEYDOWN, 27, 0);
        app.action(Act::ClipboardText)?;
        assert_ok(paste() == "两行文字\r\n剪贴板编辑" && app.s.texts.len() == 1, "取消编辑改变剪贴板或历史")?;
        // 把注意力和粘贴目标限定在隔离站内创建的多行文本框。
        show(edit, true);
        SetWindowTextW(edit, w!(""));
        let focused = paste_target();

        assert_ok(focused == Some((edit, edit)) && paste_to((edit, edit)), "常用文字未送至原输入框")?;
        let mut copied = [0u16; 64];
        let n = GetWindowTextW(edit, copied.as_mut_ptr(), 64);
        assert_ok(String::from_utf16_lossy(&copied[..n as usize]) == "两行文字\r\n剪贴板编辑", "快捷粘贴正文错误")?;
        hide(edit);
        show(app.h, true);
        assert_ok(!paste_to((edit, edit)), "焦点转移后不应粘贴")?;
        writeln!(report, "通过 常用文字仅发送至原聚焦的原生多行输入框")?;
        app.save_text(None, "新记录".into(), false)?;
        assert_ok(records::load(&app.root)?.texts.len() == 2, "编辑当前剪贴板未写入文字历史")?;
        app.paste_plain(false)?;
        assert_ok(paste() == "两行文字\r\n剪贴板编辑", "纯文本处理改变了换行")?;
        let sample = app.s.texts.iter_mut().find(|n| n.content.starts_with("两行")).unwrap();
        sample.title = "报告名称".into();
        sample.category = "验收分类".into();
        sample.pinned = true;
        app.ui.refresh(&app.s);
        app.ui.selected.extend([0, 1]);
        app.action(Act::MergeNotes)?;
        assert_ok(paste() == "两行文字\r\n剪贴板编辑\r\n新记录", "合并复制没有按显示顺序使用正文")?;
        writeln!(report, "通过 按顺序合并复制并保留原文换行")?;
        app.next_text(false)?;
        assert_ok(app.paste_queue.len() == 2, "连续粘贴未按勾选建立队列")?;
        app.next_text(false)?;
        assert_ok(paste() == "两行文字\r\n剪贴板编辑", "置顶记录应先粘贴")?;
        app.next_text(false)?;
        assert_ok(paste() == "新记录" && app.paste_queue.is_empty(), "连续粘贴顺序或收尾错误")?;
        // 验证图文混排、在途取消与序号保护，始终只操作本测试窗口站。
        let qpath = saved.to_string_lossy().to_string();
        let pic = Item::Image(qpath.clone());
        app.paste_queue.extend([pic.clone(), Item::Note(app.s.texts[0].id.clone())]);
        app.next_text(false)?;
        assert_ok(app.file_job.is_some(), "未启动后台图片读取")?;
        app.paste_queue.clear();
        app.paste_version += 1;
        plus::files_ready(&mut app)?;
        assert_ok(paste() == "新记录", "队列取消后仍写入剪贴板")?;
        app.paste_queue.extend([pic, Item::Note(app.s.texts[0].id.clone())]);
        app.next_text(false)?;
        plus::files_ready(&mut app)?;
        assert_ok(app.paste_queue.len() == 1 && copied_files() == Some(vec![qpath]), "混排图片未写入原文件")?;
        app.next_text(false)?;
        assert_ok(app.paste_queue.is_empty() && paste() == app.s.texts[0].content, "混排文字错误")?;
        // 同一条模板的编号随便签还原，撤销无关整理不会倒退已复制的编号。
        let notes = app.s.clone();
        let template = app.s.add_text("任务 #{{编号}} / {{序号}}".into()).unwrap();
        let item = Item::Note(template.clone());
        app.save()?;
        assert_ok(app.copy_template(&template)? == Some(true) && paste() == "任务 #001 / 001", "模板首次编号错误")?;
        app.remember(app.s.clone());
        app.paste_queue.push_back(item.clone());
        app.next_text(false)?;
        assert_ok(paste() == "任务 #002 / 002" && app.paste_queue.is_empty(), "队列模板编号错误")?;
        app.restore_edit(false)?;
        app.remove(vec![item])?;
        app.restore_edit(false)?;
        app.s = records::load(&app.root)?;
        assert_ok(
            app.copy_template(&template)? == Some(true) && paste() == "任务 #003 / 003",
            "撤销删除后模板重复编号",
        )?;
        app.s = notes;
        app.invalidate_undo();
        assert_ok(copy_text(app.h, "新记录"), "复原隔离样本失败")?;
        app.save()?;
        writeln!(report, "通过 隔离剪贴板模板自增、队列复制、撤销删除与重读后编号连续")?;
        app.s.expire_secret = 15;
        assert_ok(copy_text(app.h, "123456"), "隔离站写入失败")?;
        app.secret_deadline = Some((GetClipboardSequenceNumber(), Instant::now()));
        assert_ok(copy_text(app.h, "更新的内容"), "独立剪贴板更换失败")?;
        app.expire_clip();
        assert_ok(paste() == "更新的内容", "计时器误删更新内容")?;
        assert_ok(copy_text(app.h, "123456"), "隔离站写入失败")?;
        app.secret_deadline = Some((GetClipboardSequenceNumber(), Instant::now()));
        app.expire_clip();
        assert_ok(
            IsClipboardFormatAvailable(windows_sys::Win32::System::Ole::CF_UNICODETEXT as u32) == 0,
            "到期敏感剪贴板没有清空",
        )?;
        app.s.expire_secret = 0;
        copy_text(app.h, "新记录");
        writeln!(report, "通过 图文队列异步拷贝、取消、敏感定时清除与新内容保护")?;
        app.ui.category = "验收分类".into();
        app.ui.refresh(&app.s);
        assert_ok(app.ui.list.len() == 1, "分类筛选失效")?;
        // 双击编辑既有便签时，第一次抬起左键不能污染剪贴板。
        app.paint()?;
        let b = app.ui.hits.iter().find(|(_, a)| *a == Act::Entry(0)).unwrap().0;
        let click = |app: &mut App, msg| app.mouse(&MSG { hwnd: app.h, message: msg, ..zeroed() }, b.x + 65, b.y + 21);
        click(&mut app, WM_LBUTTONDOWN)?;
        click(&mut app, WM_LBUTTONUP)?;
        assert_ok(app.pending_copy.is_some() && paste() == "新记录", "首次点击提前写入剪贴板")?;
        PostThreadMessageW(GetCurrentThreadId(), WM_KEYDOWN, 27, 0);
        click(&mut app, WM_LBUTTONDBLCLK)?;
        assert_ok(app.pending_copy.is_none() && paste() == "新记录", "双击编辑覆盖了剪贴板")?;
        click(&mut app, WM_LBUTTONDOWN)?;
        click(&mut app, WM_LBUTTONUP)?;
        pump(&mut app, GetDoubleClickTime() as u64 + 130)?;
        assert_ok(app.pending_copy.is_none() && paste() == "两行文字\r\n剪贴板编辑", "单击等待双击窗口后没有复制")?;
        click(&mut app, WM_LBUTTONDOWN)?;
        click(&mut app, WM_LBUTTONUP)?;
        assert_ok(copy_text(app.h, "新记录"), "隔离剪贴板写入错误")?;
        app.pending_copy.as_mut().unwrap().2 = Instant::now();
        app.finish_click()?;
        assert_ok(paste() == "新记录", "延迟点击覆盖更新的剪贴板内容")?;
        writeln!(report, "通过 双击取消首击复制、单击复制原文和延迟期间新剪贴板保护")?;
        app.action(Act::Find)?;
        SetWindowTextW(app.search_field.unwrap().0, wide("报告名称").as_ptr());
        app.search_tick()?;
        assert_ok(app.ui.quick_find && app.ui.list.len() == 1 && app.ui.category.is_empty(), "快速查找未匹配命名")?;
        app.end_search();
        app.paint()?;
        app.frame.as_ref().unwrap().save(&app.root.join("快速查找.png"))?;
        app.key(13)?;
        assert_ok(app.ui.page == Page::Hidden && paste() == "两行文字\r\n剪贴板编辑", "快速搜索回车未复制原文")?;
        writeln!(report, "通过 纯文本、分类和标题过滤、置顶顺序、连续粘贴两条与快速查找")?;
        app.quick_view(2)?;
        SetWindowTextW(app.search_field.unwrap().0, wide("报告名称").as_ptr());
        app.search_tick()?;
        assert_ok(app.ui.launcher.as_ref().is_some_and(|v| v.rows.len() == 1), "剪贴板浮窗筛选不正确")?;
        app.quick_filter(9)?;
        app.quick_key(49, true)?;
        assert_ok(paste() == "两行文字\r\n剪贴板编辑" && app.ui.quick_find, "固定浮窗快捷操作未写入或意外关闭")?;
        app.quick_key(27, false)?;
        assert_ok(app.ui.page == Page::Hidden, "浮窗 Esc 没有退出")?;
        writeln!(report, "通过 独立剪贴板验证浮窗查询、固定、数字键复制和取消")?;
        app.close();
        writeln!(report, "通过 仅保存、保存并复制、当前剪贴板编辑取消、挂载引用和多行文本粘贴")?;
        let mut photo = Canvas::new(800, 600)?;
        photo.clear(0xff125abc);
        let mut ed = Editor::new(photo, false);
        ed.area = rect(80, 60, 240, 105);
        app.s.shot_preview = false;
        app.s.auto_hang = false;
        app.s.image_feedback = false;
        app.show_editor(ed, rect(0, 0, 800, 600), 1.)?;
        app.edit_action(Act::Eyedropper)?;
        app.mouse(&MSG { hwnd: app.h, message: WM_LBUTTONDOWN, ..zeroed() }, 140, 120)?;
        let ed = app.ed.as_ref().unwrap();
        assert_ok(
            !ed.eyedropper && ed.area == rect(80, 60, 240, 105) && paste() == "#125ABC",
            "吸管取色破坏选区或剪贴板写入失败",
        )?;
        writeln!(report, "通过 点击吸管复制色值并保留选区")?;
        dispatch_c(&mut app, WM_KEYDOWN, false, true)?;
        let bitmap = windows_sys::Win32::System::Ole::CF_BITMAP as u32;
        let unicode = windows_sys::Win32::System::Ole::CF_UNICODETEXT as u32;
        assert_ok(
            app.ed.is_none() && IsClipboardFormatAvailable(bitmap) != 0 && IsClipboardFormatAvailable(unicode) == 0,
            "Ctrl+C 未复制截图",
        )?;
        // 所有拖出动作都从真实挂架的命中矩形开始，只在独立窗口站读写剪贴板。
        let original = app.s.clone();
        let demo = qr_sample()?;
        let path = records::save_picture(&app.root, &demo)?;
        let item = Item::Image(path.clone());
        app.s.collect(path.clone(), true, true);
        app.open(Page::Rack)?;
        app.timer(PULSE, 0);
        app.slide = None;
        app.paint()?;
        let rect_for = |app: &App| {
            app.ui
                .hits
                .iter()
                .find_map(|&(r, a)| match a {
                    Act::Card(row, i) if app.s.rack().rods[row].items[i] == item => Some(r),
                    _ => None,
                })
                .unwrap()
        };
        let start = rect_for(&app);
        let (cx, cy) = (start.x + start.w / 2, start.y + start.h / 2);
        let limit = desk::drag_limit(&app.s, (app.area.h as f32 / app.dpi).floor() as i32);
        let mouse = |app: &mut App, msg, x, y| app.mouse(&MSG { hwnd: app.h, message: msg, ..zeroed() }, x, y);
        let finish = |app: &mut App| -> io::Result<()> {
            let until = Instant::now() + Duration::from_secs(20);
            while app.file_job.is_some() && Instant::now() < until {
                app.poll_files()?;
                std::thread::sleep(Duration::from_millis(3));
            }
            assert_ok(app.file_job.is_none(), "异步拖出超时")
        };
        let seq = GetClipboardSequenceNumber();
        for stop in 0..3 {
            mouse(&mut app, WM_RBUTTONDOWN, cx, cy)?;
            mouse(&mut app, WM_MOUSEMOVE, cx, limit + 85)?;
            assert_ok(app.ui.motion.is_some() && app.pins.is_empty(), "拖动过程中提前创建贴图")?;
            if stop == 0 {
                app.key(27)?;
                mouse(&mut app, WM_RBUTTONUP, cx, cy)?;
            } else {
                let (tx, ty) = if stop == 1 { (cx, cy) } else { (40, limit - 21) };
                mouse(&mut app, WM_MOUSEMOVE, tx, ty)?;
                if stop == 2 {
                    app.paint()?;
                    app.frame.as_ref().unwrap().save(&app.root.join("拖出取消.png"))?
                }
                mouse(&mut app, WM_RBUTTONUP, tx, ty)?;
            }
            assert_ok(
                app.ui.motion.is_none()
                    && app.down.is_none()
                    && app.pins.is_empty()
                    && GetClipboardSequenceNumber() == seq,
                "取消拖出产生副作用",
            )?;
        }
        mouse(&mut app, WM_RBUTTONDOWN, cx, cy)?;
        mouse(&mut app, WM_MOUSEMOVE, cx, limit + 110)?;
        mouse(&mut app, WM_RBUTTONUP, cx, limit + 110)?;
        finish(&mut app)?;
        assert_ok(
            app.pins.len() == 1
                && !app.pins[0].preview
                && app.pins[0].img.pixels() == demo.pixels()
                && GetClipboardSequenceNumber() == seq,
            "右键拖出未贴图或覆盖剪贴板",
        )?;
        app.pin_action(0, Act::Destroy)?;
        app.s.drag_actions = [1, 2];
        app.open(Page::Rack)?;
        app.timer(PULSE, 0);
        app.slide = None;
        app.paint()?;
        mouse(&mut app, WM_RBUTTONDOWN, cx, cy)?;
        mouse(&mut app, WM_MOUSEMOVE, cx, limit + 75)?;
        assert_ok(GetClipboardSequenceNumber() == seq, "右键复制在松手前写入")?;
        mouse(&mut app, WM_RBUTTONUP, cx, limit + 75)?;
        finish(&mut app)?;
        assert_ok(
            IsClipboardFormatAvailable(bitmap) != 0
                && GetClipboardSequenceNumber() != seq
                && app.s.rack().locate(&item).is_some()
                && Path::new(&path).is_file(),
            "拖出复制丢失来源或未写入",
        )?;
        app.open(Page::Rack)?;
        app.timer(PULSE, 0);
        app.slide = None;
        app.paint()?;
        let initial = app.s.rack().rods.clone();
        mouse(&mut app, WM_LBUTTONDOWN, cx, cy)?;
        mouse(&mut app, WM_MOUSEMOVE, cx, limit + 95)?;
        mouse(&mut app, WM_MOUSEMOVE, 180, 35)?;
        mouse(&mut app, WM_LBUTTONUP, 180, 35)?;
        assert_ok(
            app.pins.is_empty() && app.s.rack().rods == initial && app.file_job.is_none(),
            "左键从架外拖回误触发贴图或排序",
        )?;
        mouse(&mut app, WM_LBUTTONDOWN, cx, cy)?;
        mouse(&mut app, WM_MOUSEMOVE, cx, limit + 75)?;
        mouse(&mut app, WM_LBUTTONUP, cx, limit + 75)?;
        finish(&mut app)?;
        assert_ok(app.pins.len() == 1 && app.pins[0].item.as_ref() == Some(&item), "左键映射贴图未执行")?;
        app.pin_action(0, Act::Destroy)?;
        app.s.rack_mut().temporary.push(model::Temporary { item: item.clone(), start: now(), until: 0 });
        app.copy(&item)?;
        assert_ok(copy_text(app.h, "刚复制的其他内容"), "模拟外部剪贴板写入失败")?;
        finish(&mut app)?;
        assert_ok(
            paste() == "刚复制的其他内容" && app.s.rack().locate(&item).is_some(),
            "过时的图片覆盖了新剪贴板或取下挂件",
        )?;
        app.copy(&item)?;
        finish(&mut app)?;
        assert_ok(
            app.s.rack().locate(&item).is_none() && app.s.images.contains(&path) && Path::new(&path).exists(),
            "使用后取下误删原件或未取下",
        )?;
        let settle = |app: &mut App| -> io::Result<()> {
            let start = Instant::now();
            while app.paste_job.is_some() && start.elapsed() < Duration::from_secs(8) {
                app.finish_paste()?;
                std::thread::sleep(Duration::from_millis(3))
            }
            assert_ok(app.paste_job.is_none(), "异步粘贴超时")
        };
        assert_ok(image_offer(&[]).is_some(), "剪贴板图片没有推荐")?;
        app.paste()?;
        settle(&mut app)?;
        assert_ok(app.pins.len() == 1 && app.pins[0].img.pixels() == demo.pixels(), "后台图片贴出像素不一致")?;
        app.pin_action(0, Act::Destroy)?;
        app.paste()?;
        assert_ok(copy_text(app.h, "已经更换剪贴板"), "测试剪贴板变化失败")?;
        settle(&mut app)?;
        assert_ok(app.pins.is_empty(), "异步贴出使用过期结果")?;
        assert_ok(
            copy_paths(app.h, &[&path, &path])
                && IsClipboardFormatAvailable(windows_sys::Win32::System::Ole::CF_HDROP as u32) != 0,
            "批量文件复制格式不正确",
        )?;
        writeln!(report, "通过 隔离剪贴板图像推荐、异步贴出、变更丢弃、批量文件格式")?;
        app.s = original;
        writeln!(report, "通过 左右键拖出独立配置、右键贴图、移动不复制、Esc、拖回与取消区、原挂件和外部原件保留")?;

        let save_image = |app: &mut App, change: bool| -> io::Result<()> {
            let mut image = Canvas::new(1366, 760)?;
            image.clear(0xff8267ab);
            let hash = records::fingerprint(&image);
            app.s.shot_preview = false;
            app.s.auto_hang = false;
            app.write_shot(image, hash)?;
            if change {
                copy_text(app.h, "新内容优先");
            }
            let until = Instant::now() + Duration::from_secs(12);
            while app.pending_shot.is_some() && Instant::now() < until {
                app.finish_shot()?;
                std::thread::sleep(Duration::from_millis(10))
            }
            assert_ok(app.pending_shot.is_none(), "截图后台保存超时")?;
            let path = &app.s.images[0];
            let original = Canvas::load(path, 32768)?;
            assert_ok(records::fingerprint(&original) == hash && app.s.owned.contains(path), "后台写入原件不一致")?;
            if change {
                assert_ok(paste() == "新内容优先", "后台保存误覆盖剪贴板")?
            } else {
                assert_ok(copied_files() == Some(vec![path.clone()]), "异步截图未同步文件格式")?
            }
            Ok(())
        };
        save_image(&mut app, false)?;
        save_image(&mut app, true)?;
        writeln!(report, "通过 后台单次 PNG 编码、原件回读及剪贴板变更保护")?;
        tools::verify_clip(&mut app, paste)?;
        writeln!(report, "通过 工具箱文字仅保存、保存并复制、Base64 正反转换、单位单行复制与二维码图片复制")?;
        assert_ok(OpenClipboard(app.h) != 0, "不能关闭测试剪贴板")?;
        let cleared = GetClipboardOwner() == app.h && EmptyClipboard() != 0;
        CloseClipboard();
        DestroyWindow(edit);
        assert_ok(cleared, "测试剪贴板清理失败")?;
        writeln!(report, "通过 Ctrl+C 保留图片复制，测试站剪贴板已清理")
    }
}

/// 新的工作流只用合成文件和独立窗口，避免写入用户资料和剪贴板。
fn verify_workspace(app: &mut App, root: &Path, report: &mut fs::File) -> io::Result<()> {
    let shot = Item::Image(app.s.images[0].clone());
    app.s
        .annotations
        .insert(shot.path().to_owned(), model::Annotation { text: "核对这张订单的运费".into(), mark: 1, alarm: 0 });
    let second = Item::Image(app.s.images[3].clone());
    let row = app.s.rack().locate(&shot).unwrap().0;
    assert_ok(Some(row) == app.s.rack().locate(&second).map(|p| p.0), "合成图片不在同杆")?;
    app.s.preview_files = true;
    app.s.preview_anchor = 2;
    app.s.hover = true;
    app.s.reduce_motion = true;
    app.open(Page::Rack)?;
    app.timer(PULSE, 0);
    app.ui.row = row;
    app.ui.rack_selection = [shot.clone(), second.clone()].into_iter().collect();
    app.rack_action(3)?;
    app.s
        .rack_mut()
        .covers
        .push(model::BundleCover { item: shot.clone(), name: "订单跟进".into(), color: 0xff165e88 });
    app.change()?;
    let original = app.s.clone();
    app.s.annotations.clear();
    app.remember(original.clone());
    app.restore_edit(false)?;
    assert_ok(app.s.annotations == original.annotations, "撤销未恢复附注")?;
    app.ui.hovered = app.s.rack().locate(&shot);
    app.ui.arrival = None;
    app.paint()?;
    settle_thumbs(app)?;
    plus::snap(app, "附注与分组")?;
    let settle = |app: &mut App| -> io::Result<()> {
        let end = Instant::now() + Duration::from_secs(26);
        while app.preview_task.is_some() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(6));
            app.poll_preview()?
        }
        assert_ok(app.preview_task.is_none(), "预览超时")
    };
    app.preview_image(shot.clone())?;
    settle(app)?;
    let p = app.pins.last_mut().ok_or_else(|| io::Error::other("预览未出现"))?;
    assert_ok(p.caption.as_ref().is_some_and(|x| x.contains("运费")), "缺少附注")?;
    p.render(false, Some(&root.join("附注预览.png")))?;
    app.stop_hover();
    let dir = root.join("预览样本");
    fs::create_dir(&dir)?;
    fs::write(
        dir.join("配置.json"),
        r#"{"项目":"晾衣架","记录":{"总数":38,"已完成":24},"分类":["设计","开发","测试"]}"#,
    )?;
    fs::write(dir.join("样例.md"), "# 评审记录\n\n确认三项修改\n- 单张附注\n- 分组封面\n- 结果挂回")?;
    fs::write(dir.join("出货.csv"), "地区,产品,数量,金额\n华东,书签,32,141\n华北,手账,48,396\n华南,钢笔,60,720")?;
    let mut book = rust_xlsxwriter::Workbook::new();
    let sheet = book.add_worksheet();
    for (row, cells) in
        [["项目", "状态", "负责人"], ["报告", "待核对", "设计组"], ["原型", "已确认", "体验组"]].iter().enumerate()
    {
        for (col, v) in cells.iter().enumerate() {
            sheet.write_string(row as u32, col as u16, *v).map_err(io::Error::other)?;
        }
    }
    book.save(dir.join("进度.xlsx")).map_err(io::Error::other)?;
    let mut zip = zip::ZipWriter::new(fs::File::create_new(dir.join("目录.zip"))?);
    zip.start_file("照片/样例.txt", zip::write::SimpleFileOptions::default())?;
    zip.write_all(b"ok")?;
    zip.finish()?;
    files::pdf(&dir, &app.s.images[..2], &std::sync::atomic::AtomicUsize::new(0))?;
    for name in [
        "配置.json",
        "样例.md",
        "出货.csv",
        "进度.xlsx",
        "目录.zip",
        "",
        "合并.pdf",
        "https://example.invalid/user?key=sample",
    ] {
        let item = if name.starts_with("https") {
            Item::Link(name.into())
        } else {
            Item::File(dir.join(name).to_string_lossy().into_owned())
        };
        app.stop_hover();
        app.preview_image(item.clone())?;
        settle(app)?;
        let i = app
            .pins
            .iter()
            .position(|p| p.preview && p.item.as_ref() == Some(&item))
            .ok_or_else(|| io::Error::other(format!("预览失败 {name}")))?;
        let page = app.pins[i].document.ok_or_else(|| io::Error::other("文件缺少页码"))?;
        let label = if name.is_empty() {
            "文件夹"
        } else if name.starts_with("https") {
            "网址"
        } else {
            name
        };
        app.pins[i].render(false, Some(&root.join(format!("预览-{label}.png"))))?;
        if page.json || name == "合并.pdf" {
            if name == "合并.pdf" {
                assert_ok(page.pages == 2, "PDF 页数错误")?
            }
            let action = if page.json { Act::Folder } else { Act::Next };
            let b = app.pins[i].hits.iter().find(|(_, a)| *a == action).unwrap().0;
            let msg = MSG {
                hwnd: app.pins[i].hwnd,
                message: WM_LBUTTONUP,
                lParam: ((b.x + 4) | ((b.y + 4) << 16)) as isize,
                ..unsafe { zeroed() }
            };
            app.event(&msg)?;
            settle(app)?;
            let after = app.pins.iter().find_map(|p| p.document).unwrap();
            assert_ok(if page.json { after.folded } else { after.index == 1 }, "折叠或翻页无效")?;
        }
    }
    app.stop_hover();
    app.open(Page::Search)?;
    app.ui.query = "订单跟进".into();
    app.ui.refresh(&app.s);
    assert_ok(app.ui.list.len() == 2, "分组名查询不完整")?;
    app.paint()?;
    plus::snap(app, "分组搜索")?;
    app.ui.query = "未处理的图片".into();
    app.ui.refresh(&app.s);
    assert_ok(app.ui.list == [shot], "未处理筛选错误")?;
    app.paint()?;
    plus::snap(app, "待处理截图")?;
    app.open(Page::Themes)?;
    // 从搜索切页会保存原面板坐标。以进入外观页之后的磁盘快照核对悬停、取消零写入。
    let before = records::load(root)?;
    let original_config = fs::read(root.join("state.json"))?;
    app.timer(PULSE, 0);
    app.paint()?;
    plus::snap(app, "主题总览")?;
    for group in 14..desk::ALL_SERIES {
        app.action(Act::Series(group, 0))?;
        plus::snap(app, desk::SERIES[group].0)?;
        for &theme in desk::SERIES[group].1 {
            let hit = app.ui.hits.iter().find(|(_, a)| *a == Act::Theme(theme)).unwrap().0;
            assert_ok(
                desk::hit(&app.ui.hits, hit.x + hit.w / 2, hit.y + hit.h / 2) == Act::Theme(theme),
                "新系列样卡命中偏移",
            )?;
        }
    }
    let mut p = app.s.pack();
    p.theme = 97;
    p.name = "七彩葫芦".into();
    p.kit.peg = Some(97);
    p.kit.pattern = 4;
    app.open_studio(p.clone())?;
    plus::snap(app, "自由搭配")?;
    let sample: model::ThemePack = serde_json::from_str(include_str!("../docs/示例/花间风铃.racktheme"))?;
    app.open_studio(sample)?;
    plus::snap(app, "花间风铃")?;
    app.key(27)?;
    assert_ok(
        app.ui.studio.is_none()
            && records::load(root)? == before
            && original_config == fs::read(root.join("state.json"))?,
        "取消搭配写入了偏好",
    )?;
    p.kit.png =
        tools::convert::encode_bytes(&desk::read_charm_png(include_bytes!("../assets/ClothesRack.png"))?.png()?)?;
    let file = root.join("示例.racktheme");
    fs::write(&file, serde_json::to_vec(&p)?)?;
    let x: model::ThemePack = serde_json::from_slice(&fs::read(&file)?)?;
    app.open_studio(x)?;
    app.action(Act::Studio(13))?;
    assert_ok(!records::load(root)?.kit.png.is_empty(), "未保存自选挂饰")?;
    app.open(Page::Rack)?;
    app.timer(PULSE, 0);
    app.slide = None;
    app.ui.row = 0;
    app.s.rack_mut().rods.truncate(1);
    app.s.rack_mut().rods[0].items.truncate(2);
    app.s.rack_mut().bundles.clear();
    app.s.rack_mut().covers.clear();
    app.ui.hovered = None;
    app.paint()?;
    settle_thumbs(app)?;
    plus::snap(app, "自选图片挂饰")?;
    let hits = app.ui.hits.clone();
    app.s.kit = Default::default();
    for (id, material) in MATERIALS.iter().enumerate().skip(97) {
        app.s.theme = id;
        app.ui.ambient_phase = 0.;
        app.paint()?;
        let a = records::fingerprint(app.frame.as_ref().unwrap());
        plus::snap(app, &format!("挂架-{}", material.name))?;
        app.ui.ambient_phase = 1.55;
        app.paint()?;
        assert_ok(
            records::fingerprint(app.frame.as_ref().unwrap()) != a && app.ui.hits == hits,
            "动效未变化或命中挂点偏移",
        )?;
    }
    app.ui.ambient_phase = 0.;
    app.s = before;
    app.save()?;
    let saved = app.s.clone();
    app.s.annotations.clear();
    app.remember(saved.clone());
    app.change()?;
    app.log_activity("转换图片 · 3 项".into(), Some(dir.clone()));
    app.log_activity("自动清理 8 条记录，原图保留".into(), None);
    app.activity_action(0)?;
    app.timer(PULSE, 0);
    assert_ok(!app.ui.history.is_empty() && app.ui.hits.iter().any(|(_, a)| *a == Act::Activity(1)), "缺少活动历史")?;
    plus::snap(app, "操作历史")?;
    app.activity_action(1)?;
    assert_ok(app.s.annotations == saved.annotations && app.ui.can_redo, "操作历史没有正确撤销")?;
    app.action(Act::Redo)?;
    assert_ok(app.s.annotations.is_empty(), "操作历史没有正确重做")?;
    app.action(Act::Undo)?;
    writeln!(report, "通过 操作历史页面、已完成事件、附注撤销和重做")?;
    app.open(Page::Settings)?;
    app.action(Act::Preferences(1))?;
    plus::snap(app, "挂架参数")?;
    app.action(Act::Preferences(8))?;
    plus::snap(app, "共享保护")?;
    app.action(Act::Preferences(6))?;
    plus::snap(app, "版本恢复")?;
    app.action(Act::Preferences(1))?;
    app.s.preview_anchor = 3;
    app.s.hover = true;
    app.action(Act::PreviewSample)?;
    let pin = app.pins.iter().find(|p| p.preview).ok_or_else(|| io::Error::other("设置示例预览未出现"))?;
    let area = pos(pin.hwnd);
    let (work, dpi) = screen(app.area.x + app.area.w / 2, app.area.y, true);
    let pad = (10. * dpi) as i32;
    assert_ok(
        (area.x - work.x - pad).abs() < 3 || (work.x + work.w - area.x - area.w - pad).abs() < 3,
        "试试预览未应用侧边位置",
    )?;
    app.stop_hover();
    app.s.preview_anchor = 4;
    app.s.preview_files = false;
    app.save()?;
    assert_ok(app.s.setting_recent.iter().any(|v| v == "位置与文件预览"), "最近修改未记住预览选项")?;
    app.reset_setting(Act::PreviewMode)?;
    assert_ok(app.s.preview_anchor == 0 && !app.s.preview_files, "单项重置未清除预览偏好")?;
    app.open(Page::Home)?;
    app.s.theme = 97;
    app.action(Act::Tour(0))?;
    app.timer(PULSE, 0);
    for step in 0..4 {
        assert_ok(
            app.ui.tour == Some(step) && app.ui.hits.iter().any(|(_, a)| *a == Act::DismissGuide),
            "引导跳过或页码错误",
        )?;
        plus::snap(app, &format!("新手引导-{step}"))?;
        app.key(39)?;
    }
    assert_ok(app.ui.tour.is_none() && app.s.guide_version == env!("CARGO_PKG_VERSION"), "引导未结束")?;
    let mut work = Scene::new("开发".into());
    work.id += 10000;
    app.s.scenes.push(work);
    app.s.independent_view(1, true);
    app.select_scene(1, false)?;
    app.s.choose_theme(115);
    app.s.preview = 75;
    app.s.tool_home = 1;
    app.s.rack_mut().capture_folder = dir.to_string_lossy().into_owned();
    app.select_scene(0, false)?;
    assert_ok(app.s.theme == 97 && app.s.tool_home == 0, "全局偏好被场景覆盖")?;
    app.s = records::load(root)?;
    app.select_scene(1, false)?;
    assert_ok(
        app.s.theme == 115 && app.s.preview == 75 && app.s.tool_home == 1 && !app.s.rack().capture_folder.is_empty(),
        "场景未记住独立布局",
    )?;
    let side = records::store_png_in(Path::new(&app.s.rack().capture_folder), &Canvas::new(12, 12)?.png()?)?;
    app.s.collect(side.clone(), false, true);
    assert_ok(
        !app.s.can_recycle(root, &Item::Image(side.clone())) && Path::new(&side).is_file(),
        "场景输出误登记为可回收",
    )?;
    app.select_scene(0, false)?;
    app.open(Page::Rack)?;
    app.timer(PULSE, 0);
    let screen_id = device(app.area.x + 100, app.area.y);
    app.s.displays.insert(screen_id, model::DisplayView { top: 36, anchor: 3, percent: 56 });
    let y = app.area.y;
    app.layout(None, false);
    assert_ok(
        app.preview_layout() == (3, 56) && app.area.y == y + (36. * app.dpi).round() as i32,
        "当前屏幕未应用独立偏好",
    )?;
    app.s.displays.clear();
    // 验收桌面只使用当前测试程序的前台信号，不启动会议软件或探测用户正使用的应用。
    app.open(Page::Home)?;
    app.timer(PULSE, 0);
    // Windows 隔离桌面没有交互桌面的全局前台窗口。把当前线程实际激活的 HWND 交给同一检测入口。
    let foreground = unsafe { GetActiveWindow() };
    assert_ok(foreground == app.h, "测试窗口未被激活")?;
    let name = window_app(foreground);
    assert_ok(!name.is_empty(), "不能读取测试应用名称")?;
    app.s.meeting_apps = vec![name];
    app.s.share_guard = false;
    app.check_sharing(foreground)?;
    assert_ok(!app.s.presenting, "保护关闭时错误触发")?;
    app.s.share_guard = true;
    app.check_sharing(foreground)?;
    assert_ok(app.s.presenting && app.ui.page == Page::Hidden, "指定前台应用未隐藏挂架")?;
    app.present_mode()?;
    app.open(Page::Home)?;
    app.timer(PULSE, 0);
    app.check_sharing(foreground)?;
    assert_ok(!app.s.presenting, "手动退出后重复触发演示保护")?;
    app.s.meeting_apps.clear();
    app.s.share_guard = false;
    let key = app.s.images[0].clone();
    let tag = "本机合成提醒正文";
    let now_ms = now();
    app.s.annotations.insert(key.clone(), model::Annotation { text: tag.into(), mark: 1, alarm: now_ms - 1 });
    app.save()?;
    app.note_due = now_ms - 1;
    app.smart_tick = Instant::now() - Duration::from_secs(3);
    app.check_organize()?;
    let log = fs::read_to_string(root.join("runtime.log"))?;
    assert_ok(app.note_due == 0 && log.contains("挂件提醒 到期数=1") && !log.contains(tag), "到期提醒或日志脱敏错误")?;
    app.open(Page::Search)?;
    app.ui.query = "到期".into();
    app.ui.refresh(&app.s);
    assert_ok(app.ui.list == [Item::Image(key)], "到期检索未找到提醒")?;
    app.s.share_guard = true;
    app.s.preview_files = true;
    app.save()?;
    writeln!(report, "通过 前台进程自动保护、手动退出、提醒到期、检索与日志正文保护")?;
    app.s.share_guard = false;
    let imported = State::read(&root.join("state.json"), true)?;
    assert_ok(
        !imported.share_guard
            && !imported.preview_files
            && imported.scenes.iter().all(|v| v.capture_folder.is_empty())
            && imported.annotations.values().all(|a| a.alarm == 0),
        "导入带入文件目录或隐私授权",
    )?;
    writeln!(
        report,
        "通过 引导四步、设置最近修改和单项恢复、独立场景往返、屏幕偏移与预览比例、场景截图文件保护和导入重置"
    )?;
    app.close();
    writeln!(report, "通过 四组新系列、24 款挂架的静态与动态、实体点击区、主题包回读、取消预览与自选 PNG")?;
    tools::verify_return(app, root)?;
    writeln!(
        report,
        "通过 工具箱首页分类、文字和图片结果挂回、两张图片限额压缩打包、ZIP 目录回读和挂回原位、不修改原件及同文保护"
    )?;
    writeln!(report, "通过 附注、状态、叠放组命名、撤销、原生预览和自然短语搜索")?;
    writeln!(report, "通过 本地 Markdown、CSV、XLSX、JSON 折叠、PDF 双页、ZIP 目录、文件夹和网址离线预览")?;
    Ok(())
}

fn verify_ui(desk: HDESK) -> io::Result<()> {
    let root = std::env::current_dir()?.join(format!("check-{}", std::process::id()));
    fs::create_dir(&root)?;
    let mut report = fs::File::create(root.join("results.txt"))?;
    let t = Instant::now();
    let _runtime = paint::Runtime::start()?;
    let ico = icon();
    init(ico)?;
    let mut app = App::new(root.clone(), ico)?;
    assert_ok(transfer::register(app.h), "独立窗口无法注册拖放目标")?;
    transfer::revoke(app.h);
    writeln!(report, "通过 独立窗口 OLE 注册和释放")?;
    let thread = unsafe { GetWindowThreadProcessId(app.h, null_mut()) };
    assert_ok(thread != 0 && unsafe { GetThreadDesktop(thread) } == desk, "桌面隔离失败")?;
    writeln!(report, "创建隐藏窗口 {:?}，初始工作集与私有提交量 KiB {:?}", t.elapsed(), memory())?;
    if std::env::args_os().nth(2).is_some_and(|s| s == "--desktop-test") {
        return plus::desktop(&mut app, &mut report);
    }
    if std::env::args_os().nth(2).is_some_and(|s| s == "--scene-test") {
        return plus::scenes(&mut app, &mut report);
    }
    if std::env::args_os().nth(2).is_some_and(|s| s == "--record-test") {
        sticky::verify(&mut app, &root)?;
        writeln!(report, "通过 桌面便签原生点击、提醒、收起、外观保持、隐私演示、合并、撤销与关闭保留")?;
        demo::verify(&root)?;
        writeln!(report, "通过 演示画笔、聚光灯、放大镜合成画面")?;
        record::verify(&root)?;
        app.s.preview_files = true;
        app.open(Page::Rack)?;
        app.timer(PULSE, 0);
        app.preview_image(Item::File(root.join("合成画面.mp4").to_string_lossy().into_owned()))?;
        let until = Instant::now() + Duration::from_secs(15);
        for n in 0..2 {
            while app.preview_task.is_some() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(8));
                app.poll_preview()?;
            }
            let i = app
                .pins
                .iter()
                .position(|p| p.preview && p.document.is_some_and(|a| a.video))
                .ok_or_else(|| io::Error::other("视频预览缺失"))?;
            let p = &mut app.pins[i];
            if n == 1 {
                assert_ok(p.document.unwrap().index > 0, "视频定位未生效")?;
                p.render(false, Some(&root.join("视频定位.png")))?;
                break;
            }
            let r = p.hits.iter().find(|v| v.1 == Act::Slider).unwrap().0;
            let h = p.hwnd;
            for (msg, x) in
                [(WM_LBUTTONDOWN, r.x + 10), (WM_MOUSEMOVE, r.x + r.w * 2 / 3), (WM_LBUTTONUP, r.x + r.w * 2 / 3)]
            {
                let m = MSG { hwnd: h, message: msg, lParam: (x | ((r.y + 10) << 16)) as isize, ..unsafe { zeroed() } };
                app.event(&m)?;
            }
        }
        app.stop_hover();
        app.close();
        app.s.preview_files = false;
        writeln!(report, "通过 静音视频封面、拖动滑块松手后重新解码预览、关闭释放")?;
        record::verify_panel(&mut app, &root)?;
        writeln!(report, "通过 独立桌面绑定合成窗口录制、按钮暂停继续、停止、挂载与临时文件保护")?;
        writeln!(report, "通过 MP4 与 GIF 逐帧写入、H.264 与静音 AAC 回读、时间与空间裁剪")?;
        return Ok(());
    }
    if std::env::args_os().nth(2).is_some_and(|s| s == "--tools-stress") {
        app.save()?;
        return tools::stress_tools(&mut app, &mut report);
    }
    if std::env::args_os().nth(2).is_some_and(|s| s == "--tools-test") {
        app.save()?;
        app.open(Page::Tools)?;
        return tools::verify(&mut app, &root, &mut report);
    }
    // 联网验收仅在显式传参时运行。按旧版检查和下载，绝不启动安装器。
    if let Some(mode) = std::env::args_os()
        .nth(2)
        .filter(|arg| arg == "--update-test" || arg == "--public-test" || arg == "--rollback-test")
    {
        let result = if mode == "--rollback-test" {
            update::previous("v4.7.2".into())?.task.join().map_err(|_| io::Error::other("旧版检查线程异常"))??
        } else if mode == "--public-test" {
            update::from_page("2.0.0", &std::sync::atomic::AtomicBool::new(false))?
        } else {
            update::check(true, "2.0.0").task.join().map_err(|_| io::Error::other("检查更新线程异常"))??
        };
        let update::ResultItem::Found(release) = result else { return Err(io::Error::other("未发现新版本")) };
        if mode == "--rollback-test" {
            assert_ok(release.tag == "v4.7.2" && update::older(&release.tag), "版本恢复目标异常")?;
        }
        writeln!(report, "识别正式版 {} 匿名访问={}", release.tag, release.public)?;
        let n = update::verify_first_chunk(&root, &release)?;
        assert_ok(n > 0 && n < release.size, "未获得可续传的首段")?;
        writeln!(report, "首次已保存 {n} 字节，模拟下载中断")?;
        let result =
            update::download(root.clone(), release).task.join().map_err(|_| io::Error::other("下载线程异常"))??;
        let update::ResultItem::Downloaded(path, info) = result else {
            return Err(io::Error::other("下载结果异常"));
        };
        update::validate(&path, &info)?;
        writeln!(report, "Windows 签名有效={}（此项不启动安装器）", update::signing(&path)?)?;
        return writeln!(report, "通过 {} 安装包下载、摘要和产品版本核验 {}", info.tag, info.digest);
    }
    if std::env::args_os().nth(2).is_some_and(|arg| arg == "--web-test") {
        // 用本地 Edge 渲染的固定样本测试，验收不读取当前桌面或用户网页。
        let mut ed = Editor::new(Canvas::load("web-grid.png", 2048)?, false);
        ed.elements = true;
        ed.candidates = vec![ed.bounds()];
        for (p, area) in [
            ((221, 130), rect(198, 110, 147, 41)),
            ((328, 135), rect(198, 110, 147, 41)),
            ((121, 174), rect(52, 150, 147, 41)),
            ((315, 350), rect(53, 277, 420, 156)),
        ] {
            ed.pointer = p;
            ed.refine()?;
            writeln!(report, "网页取点 {p:?} 识别 {:?}", ed.suggested(p))?;
            ed.begin(p, String::new());
            ed.end((p.0 + 1, p.1 + 1));
            assert_ok(ed.area == area, "网页单元格或卡片范围不符")?;
            ed.area = Area::default();
        }
        return Ok(());
    }
    if std::env::args_os().nth(2).is_some_and(|arg| arg == "--scroll-test") {
        return verify_long_editor(&mut app, &root, &mut report);
    }
    let stress = std::env::args_os().nth(2).is_some_and(|arg| arg == "--stress");
    if std::env::args_os().nth(2).is_some_and(|arg| arg == "--ocr-test") {
        let mut img = Canvas::new(690, 304)?;
        img.clear(WHITE);
        img.text("截图识别   2026", rect(12, 10, 666, 150), 68, INK, true, true);
        img.text("Simple English", rect(12, 159, 666, 119), 56, INK, true, true);
        let mut table = Canvas::new(750, 250)?;
        table.clear(WHITE);
        for (i, (left, right)) in [("合成示例", "2026"), ("本机离线", "3690")].iter().enumerate() {
            let y = 10 + i as i32 * 110;
            table.text(left, rect(15, y, 280, 95), 42, INK, true, false);
            table.text(right, rect(455, y, 241, 95), 42, INK, true, false);
        }
        let result = records::recognize_selection(table.pixels().to_vec(), table.w, table.h, true)?;
        assert_ok(
            result.text.contains("\t2026") && result.text.contains("\t3690") && result.text.lines().count() == 2,
            "选区表格未还原行列",
        )?;
        let mut pin = Pin::new(table.crop(table.area())?, None, false, 80, 0, None)?;
        pin.scan_words()?;
        let until = Instant::now() + Duration::from_secs(40);
        while pin.scanning.is_some() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
            pin.finish_words()?;
        }
        assert_ok(pin.words.is_some(), "贴图文字识别未完成")?;
        pin.verify_words(&root)?;
        drop(pin);
        writeln!(report, "通过 真实贴图选字、三档缩放命中、三击选行、跨行拖选与旋转失效")?;
        let sample = root.join("表格截图.png");
        table.save(&sample)?;
        app.direct_tool(120)?;
        app.toolbox.as_mut().unwrap().identify_table(vec![sample.to_string_lossy().into_owned(); 2], None)?;
        tools::check_ocr_table(&mut app)?;
        writeln!(report, "通过 多张真实 OCR 表格合并、相同首行保留、原图切换与网格对照")?;
        let mut redacted = Canvas::new(750, 250)?;
        redacted.clear(WHITE);
        redacted.text("138 0000 0000", rect(16, 30, 700, 100), 54, INK, true, false);
        let result = records::recognize_selection(redacted.pixels().to_vec(), redacted.w, redacted.h, false)?;
        assert_ok(!result.masks.is_empty(), "手机号码示例未识别遮挡位置")?;
        writeln!(report, "通过 匿名管道选区识别、中文行列位置和模拟号码遮挡")?;
        let mut frozen = Canvas::new(1024, 650)?;
        frozen.clear(WHITE);
        frozen.overlay(&redacted, 100, 40);
        let mut editor = Editor::new(frozen, false);
        editor.area = rect(100, 40, 750, 250);
        app.show_editor(editor, rect(0, 0, 1024, 650), 1.)?;
        let wait_result = |app: &App| -> io::Result<()> {
            let until = Instant::now() + Duration::from_secs(40);
            while app.selection_job.as_ref().is_some_and(|job| !job.is_finished()) && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(15))
            }
            assert_ok(app.selection_job.as_ref().is_some_and(|job| job.is_finished()), "未从选区识别快捷键收到结果")
        };
        app.key(89)?;
        wait_result(&app)?;
        app.ed.as_mut().unwrap().area.x += 3;
        app.poll_selection()?;
        assert_ok(app.ed.as_ref().unwrap().flash.contains("选区已变化"), "旧选区识别覆盖了当前画面")?;
        app.ed.as_mut().unwrap().area.x -= 3;
        app.edit_action(Act::Cover)?;
        wait_result(&app)?;
        app.poll_selection()?;
        assert_ok(app.ed.as_ref().unwrap().export()?.pixels().contains(&0xff192030), "编辑器没有实际遮挡文本")?;
        app.frame.as_ref().unwrap().save(&root.join("自动遮挡.png"))?;
        app.edit_action(Act::UndoMark)?;
        assert_ok(app.ed.as_ref().unwrap().export()?.pixels() == redacted.pixels(), "撤销遮挡后未还原原图")?;
        app.close();
        writeln!(report, "通过 Y 区域识别、旧选区丢弃、自动遮挡及逐像素撤销")?;
        let path = root.join("识别 样本.png");
        img.save(&path)?;
        let file = path.to_string_lossy().into_owned();
        let (tx, rx) = std::sync::mpsc::sync_channel(4);
        records::recognize(vec![file.clone()], tx)?;
        let (p, body) = rx.recv().map_err(|_| io::Error::other("无 OCR 输出"))?;
        let body = body.ok_or_else(|| io::Error::other("识别失败"))?;
        let compact = body.chars().filter(|c| !c.is_whitespace()).collect::<String>();
        writeln!(report, "识别输出 {} 行 / {} 字", body.lines().count(), body.chars().count())?;
        assert_ok(
            compact.contains("截图") && compact.contains("2026") && body.lines().count() >= 2,
            "中文、数字或分行识别错误",
        )?;
        app.s.collect(file.clone(), false, false);
        app.ui.recognized.insert(p, compact);
        app.open(Page::Search)?;
        app.ui.query = "截图 2026".into();
        app.ui.refresh(&app.s);
        app.paint()?;
        assert_ok(app.ui.list == [Item::Image(file.clone())], "无法通过识别正文搜索图片")?;
        app.frame.as_ref().unwrap().save(&root.join("图片文字搜索.png"))?;
        tools::verify_ocr(&mut app, &file)?;
        writeln!(report, "通过 工具箱离线提字、原图与文字回读、英译覆盖和独立翻译窗口")?;
        app.extract_text(file)?;
        let until = Instant::now() + Duration::from_secs(40);
        while app.ocr_task.as_ref().is_some_and(|t| !t.is_finished()) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10))
        }
        assert_ok(app.ocr_task.as_ref().is_some_and(|t| t.is_finished()), "单图识别超时")?;
        unsafe {
            PostThreadMessageW(GetCurrentThreadId(), WM_KEYDOWN, 27, 0);
        }
        app.poll_ocr()?;
        assert_ok(app.ocr_task.is_none() && app.s.texts.is_empty(), "单图取消改变了历史")?;
        return writeln!(report, "通过 本机 OCR 中文、数字、多行文字、带空格路径、双关键词检索和单图取消");
    }
    if let Some(path) = std::env::args_os().nth(2).filter(|v| {
        !stress && v != "--panel-test" && v != "--plus-test" && v != "--note-test" && v != "--workspace-test"
    }) {
        if path == "--upgrade-test" {
            // 测试子进程只接收自己隐藏窗口的消息。安装器异常退出时也能超时结束。
            fs::write(root.join("window-id"), (app.h as usize).to_string())?;
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(15) {
                let mut msg: MSG = unsafe { zeroed() };
                if unsafe { PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) } == 0 {
                    std::thread::sleep(Duration::from_millis(10));
                    continue;
                }
                if msg.message == WM_QUIT {
                    return Ok(());
                }
                if !app.event(&msg)? {
                    unsafe {
                        DispatchMessageW(&msg);
                    }
                }
            }
            return Err(io::Error::other("未收到正常退出请求"));
        }
        // Rust 原地升级走正常启动读写路径，保留场景身份和自有截图权限。备份导入另行测试。
        let old_path = Path::new(&path);
        let input = fs::read_to_string(old_path)?;
        let json: serde_json::Value = serde_json::from_str(input.trim_start_matches('\u{feff}'))?;
        if json["version"] == 2 && json["scenes"].is_array() {
            let upgraded = root.join("原地升级");
            fs::create_dir(&upgraded)?;
            fs::copy(old_path, upgraded.join("state.json"))?;
            let mut state = records::load(&upgraded)?;
            state.stamp_images(now());
            records::save(&upgraded, &state)?;
            assert_ok(records::load(&upgraded)? == state, "Rust 正常启动读写后配置变化")?;
            writeln!(
                report,
                "通过 Rust 配置副本正常加载、写盘和重读一致，保留 {} 个场景、{} 张自有截图",
                state.scenes.len(),
                state.owned.len()
            )?;
        }
        let legacy = State::read(old_path, true)?;
        assert_ok(legacy.owned.is_empty(), "不允许回收导入文件")?;
        writeln!(
            report,
            "导入备份通过，场景 {}，杆 {}，图片 {}，文字 {}，材质 {}，可回收原件 0",
            legacy.scenes.len(),
            legacy.rack().rods.len(),
            legacy.images.len(),
            legacy.texts.len(),
            MATERIALS[legacy.theme].name
        )?;
    }
    app.timer(PULSE, 85);
    let begin = cpu();
    pump(&mut app, 2400)?;
    writeln!(report, "空闲 2.4 秒 CPU 时间 {} ms，工作集与私有提交量 KiB {:?}", cpu() - begin, memory())?;
    let setup = std::env::current_exe()?.with_file_name("ClothesRackSetup.exe");
    if setup.is_file() && setup.parent().is_some_and(|p| p.ends_with("releases")) {
        update::verify_package(&setup)?;
        let signed = update::signing(&setup)?;
        let current = update::signing(&std::env::current_exe()?)?;
        assert_ok(signed == current, "主程序和安装器签名状态不一致")?;
        writeln!(report, "通过 Windows 离线签名检查，程序和安装器已签名={signed}")?;
        writeln!(report, "通过 正式版和 Alpha 更新器双表、版本、SHA-256 和错误摘要拦截")?;
    }
    for i in 0..9 {
        let mut c = Canvas::new(660, 400)?;
        c.clear(WHITE);
        let col = [0xff176aaf, 0xff107d70, 0xffba6a39, 0xff725399][i % 4];
        c.fill(rect(0, 0, 660, 69), col);
        c.text(&format!("晾衣架     /     示例  {:02}", i + 1), rect(24, 10, 560, 49), 25, WHITE, true, false);
        for row in 0..6 {
            c.text(&format!("项目  {}", row + 1), rect(30, 85 + row * 46, 124, 41), 18, INK, false, false);
            c.rounded(rect(158, 95 + row * 46, (i as i32 * 73 + row * 123) % 365 + 80, 20), 6, col);
        }
        let file = records::save_picture(&root, &c)?;
        app.s.collect(file, true, true);
    }
    for name in ["工作资料", "常用工具"] {
        app.s.rack_mut().rods.push(Rod {
            marker: None,
            rule: String::new(),
            name: name.into(),
            items: vec![],
            pull_locked: false,
            collapsed: false,
        })
    }
    let files = app.s.images.clone();
    for (i, p) in files.iter().enumerate() {
        app.s.rack_mut().place(Item::Image(p.clone()), i % 3, usize::MAX);
    }
    for text in ["核对截图与挂架间距", "文字信封支持搜索", "工作场景保持独立"] {
        app.s.add_text(text.into());
    }
    app.save()?;
    if stress {
        return stability(&mut app, &mut report);
    }
    if std::env::args_os().nth(2).is_some_and(|v| v == "--workspace-test") {
        return verify_workspace(&mut app, &root, &mut report);
    }
    if std::env::args_os().nth(2).is_some_and(|v| v == "--note-test") {
        return plus::quick_notes(&mut app, &mut report);
    }
    if std::env::args_os().nth(2).is_some_and(|v| v == "--plus-test") {
        return plus::run(&mut app, &mut report);
    }
    verify_search_storage(&mut app, &root, &mut report)?;
    if std::env::args_os().nth(2).is_some_and(|v| v == "--panel-test") {
        return verify_navigation(&mut app, &mut report);
    }
    let mut synthetic = Canvas::new(800, 600)?;
    synthetic.clear(0xff125abc);
    let mut ed = Editor::new(synthetic, false);
    ed.area = rect(80, 80, 350, 285);
    ed.pointer = (126, 140);
    ed.whiteboard();
    assert_ok(ed.sampled_color(false).unwrap().1 == "#FFFFFF", "白板取色读到底图")?;
    ed.whiteboard();
    ed.choose(5);
    ed.begin((140, 140), String::new());
    ed.end((230, 230));
    ed.pointer = (180, 180);
    let exported = ed.export()?;
    assert_ok(ed.sampled_color(false).unwrap().0 == exported.pixels()[100 * 350 + 100], "画笔取色与导出不一致")?;
    app.show_editor(ed, rect(0, 0, 800, 600), 1.)?;
    app.event(&MSG { hwnd: app.h, message: CHANGE, wParam: WM_DISPLAYCHANGE as usize, ..unsafe { zeroed() } })?;
    let kept = app.ed.as_ref().ok_or_else(|| io::Error::other("屏幕变化丢失截图"))?;
    assert_ok(kept.dirty() && kept.export()?.pixels() == exported.pixels(), "显示变更丢失未保存笔迹")?;
    app.edit_action(Act::Mark(5))?;
    app.edit_action(Act::Width(2))?;
    let width = app.ed.as_ref().unwrap().size;
    app.close();
    let mut next = Editor::new(Canvas::new(400, 300)?, false);
    next.configure(&records::load(&root)?);
    next.choose(5);
    assert_ok(next.size == width, "重启后画笔粗细丢失")?;
    writeln!(report, "通过 标注样式按工具记忆并重读")?;
    writeln!(report, "通过 白板、标注颜色和显示变化后选区与导出像素保留")?;
    verify_organize(&mut app, &root, &mut report)?;
    // 目标杆只剩一个位置。跨页选择时，第一项成功，其他项目仍可换杆重试。
    let saved = app.s.clone();
    app.s.rack_mut().rods[0].items =
        (0..CAPACITY - 1).map(|n| Item::Link(format!("https://example.org/{n}"))).collect();
    app.open(Page::Texts)?;
    app.ui.target = 0;
    let to_hang = app.ui.list.clone();
    app.action(Act::SelectAll)?;
    app.action(Act::Hang)?;
    assert_ok(
        app.ui.selected.len() == to_hang.len() - 1
            && app.ui.selected.iter().all(|&i| to_hang[1..].contains(&app.ui.list[i]))
            && app.s.rack().locate(&to_hang[0]) == Some((0, CAPACITY - 1)),
        "杆满未保留正确的失败项",
    )?;
    app.ui.target = 1;
    app.action(Act::Hang)?;
    assert_ok(
        app.ui.selected.is_empty()
            && to_hang[1..].iter().all(|it| app.s.rack().locate(it).is_some_and(|(r, _)| r == 1)),
        "换杆重试不正确",
    )?;
    app.close();
    app.s = saved;
    app.invalidate_undo();
    app.save()?;
    writeln!(report, "通过 批量挂载满额保留未挂项和换杆重试")?;
    // 直接枚举 Windows 子菜单，不打开用户桌面，也不执行任何命令。
    for active in [false, true] {
        if active {
            app.paste_queue.push_back(Item::Note("sample".into()));
            app.remember(app.s.clone());
        }
        let tray = app.build_tray_menu()?;
        let mut ids = std::collections::HashSet::new();
        let mut children = 0;
        let count = unsafe { GetMenuItemCount(tray) };
        for i in 0..count {
            let branch = unsafe { GetSubMenu(tray, i) };
            if branch.is_null() {
                ids.insert(unsafe { GetMenuItemID(tray, i) });
            } else {
                children += 1;
                for j in 0..unsafe { GetMenuItemCount(branch) } {
                    ids.insert(unsafe { GetMenuItemID(branch, j) });
                }
            }
        }
        unsafe {
            DestroyMenu(tray);
        }
        writeln!(report, "托盘菜单 队列={active} 顶层含分隔线={count} 分组={children}")?;
        assert_ok(
            children == 7
                && count <= 24
                && [
                    2, 3, 26, 5, 63, 7, 8, 17, 20, 18, 66, 67, 70, 75, 77, 78, 79, 80, 86, 87, 88, 89, 90, 100, 170,
                    171, 172, 173,
                ]
                .iter()
                .all(|i| ids.contains(i)),
            "托盘分组缺少常用命令",
        )?;
        assert_ok(
            [24, 62, 64].iter().all(|n| ids.contains(n) == active) && !ids.contains(&27),
            "托盘临时操作与状态不匹配",
        )?;
    }
    app.invalidate_undo();
    app.paste_queue.clear();
    writeln!(report, "通过 原生托盘七个子菜单及撤销、连续粘贴和长图恢复的动态显示")?;
    verify_navigation(&mut app, &mut report)?;
    for (page, name) in [
        (Page::Home, "首页"),
        (Page::Settings, "设置"),
        (Page::Themes, "材质"),
        (Page::Tools, "工具箱"),
        (Page::Images, "图片篮子"),
        (Page::Texts, "文字信封"),
        (Page::Scenes, "场景"),
        (Page::Search, "搜索"),
        (Page::Rack, "挂架"),
    ] {
        app.open(page)?;
        pump(&mut app, 210)?;
        settle_thumbs(&mut app)?;
        if page == Page::Tools {
            tools::verify(&mut app, &root, &mut report)?;
            continue;
        }
        if page == Page::Themes {
            let h = app.theme_rack.ok_or_else(|| io::Error::other("材质预览窗未建立"))?;
            let bounds = pos(h);
            let area = pos(app.h);
            let work = screen(area.x + area.w / 2, area.y + area.h / 2, true).0;
            assert_ok(
                unsafe { IsWindowVisible(h) != 0 && GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT != 0 }
                    && bounds == preview_slot(work, area, app.theme_height(), app.dpi)
                    && (area.y - work.y < 80 || bounds.y + bounds.h <= area.y),
                "挂架预览须可见、穿透且优先位于主窗上方",
            )?;
            verify_gallery(&mut app, &root, &mut report)?;
        } else {
            assert_ok(app.theme_rack.is_none(), "离开外观后仍有预览窗口")?;
        }
        if page == Page::Texts {
            assert_ok(
                [Act::ClipboardText, Act::EditNote(0)].iter().all(|&act| {
                    app.ui.hits.iter().any(|(r, a)| *a == act && hit(&app.ui.hits, r.x + r.w / 2, r.y + r.h / 2) == act)
                }),
                "文字编辑入口未命中",
            )?;
        }
        if page == Page::Home {
            assert_ok(app.ui.hits.iter().any(|(_, a)| *a == Act::Key), "首页缺少快捷键入口")?;
            assert_ok(app.ui.hits.iter().any(|(_, a)| *a == Act::Scroll), "首页缺少长截图入口")?;
            assert_ok(
                app.ui.list.is_empty()
                    && app.ui.requests.is_empty()
                    && !app.ui.hits.iter().any(|(_, a)| matches!(a, Act::Entry(_))),
                "未授权时首页显示了私人资料",
            )?;
            let prior = app.s.clone();
            for n in app.s.texts.iter().take(3) {
                app.s.favorites.insert(Item::Note(n.id.clone()));
            }
            app.action(Act::Switch(26))?;
            settle_thumbs(&mut app)?;
            assert_ok(
                app.ui.list.len() == 3 && app.ui.list.iter().all(|it| matches!(it, Item::Image(_))),
                "仅开启截图时错误展示了文字",
            )?;
            app.action(Act::Switch(26))?;
            app.action(Act::Switch(27))?;
            assert_ok(
                app.ui.list.len() == 3 && app.ui.list.iter().all(|it| matches!(it, Item::Note(_))),
                "仅开启文字时错误展示了截图",
            )?;
            app.action(Act::Switch(26))?;
            settle_thumbs(&mut app)?;
            app.frame.as_ref().unwrap().save(&root.join("首页预览.png"))?;
            app.s.appearance = 1;
            app.paint()?;
            app.frame.as_ref().unwrap().save(&root.join("深色首页.png"))?;
            app.s.focus_until = u64::MAX;
            app.ui.refresh(&app.s);
            app.paint()?;
            assert_ok(app.ui.list.is_empty() && app.ui.visible_images.is_empty(), "专注模式仍展示预览")?;
            let diagnostics = app.diagnostics();
            assert_ok(
                diagnostics.contains("工作集") && diagnostics.contains("GDI") && diagnostics.contains("挂架绘制"),
                "缺少本地性能读数",
            )?;
            assert_ok(
                !diagnostics.contains(&app.s.texts[0].content)
                    && !diagnostics.contains(&app.s.images[0])
                    && !diagnostics.contains(&app.root.to_string_lossy().to_string()),
                "诊断包含资料正文或本地路径",
            )?;
            app.s = prior;
            app.save()?;
            app.paint()?;
            writeln!(report, "通过 首页默认隐藏、截图与常用文字独立授权、专注暂停和深色画面")?;
        }
        if page == Page::Settings {
            assert_ok(app.ui.hits.iter().any(|(_, a)| *a == Act::CaptureKey), "设置缺少修改截图键的入口")?;
            assert_ok(
                unsafe { GetWindowLongPtrW(app.h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST == 0 },
                "设置窗口仍然置顶",
            )?;
            let original = pos(app.h);
            move_to(app.h, original.x + 5, original.y + 4);
            assert_ok(
                unsafe { GetWindowLongPtrW(app.h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST == 0 },
                "拖动设置窗口后重新置顶",
            )?;
            move_to(app.h, original.x, original.y);
            let mut found = vec![];
            for tab in 0..desk::TABS.len() {
                app.action(Act::Preferences(tab))?;
                if tab == 4 {
                    for i in 0..SHORTCUTS.len() {
                        assert_ok(app.ui.hits.iter().any(|(_, a)| *a == Act::Binding(i)), "快捷键入口缺失")?;
                    }
                    writeln!(report, "通过 设置取消置顶和 {} 个快捷键配置入口", SHORTCUTS.len())?;
                }
                found.extend(app.ui.hits.iter().filter_map(|(_, a)| match a {
                    Act::Autostart => Some(15),
                    Act::Switch(n) => Some(*n),
                    _ => None,
                }));
                app.frame.as_ref().unwrap().save(&root.join(format!("偏好-{tab}.png")))?;
                let old = app.s.appearance;
                app.s.appearance = 1;
                app.paint()?;
                app.frame.as_ref().unwrap().save(&root.join(format!("深色偏好-{tab}.png")))?;
                app.s.appearance = old;
                app.paint()?;
            }
            found.sort_unstable();
            assert_ok(found == (0..desk::FLAGS.len()).collect::<Vec<_>>(), "分类设置开关缺漏或重复")?;
            app.action(Act::Query)?;
            let field = app.search_field.unwrap().0;
            unsafe {
                SetWindowTextW(field, wide("异常退出").as_ptr());
            }
            app.search_tick()?;
            app.end_search();
            app.paint()?;
            app.frame.as_ref().unwrap().save(&root.join("搜索设置.png"))?;
            app.key(13)?;
            assert_ok(
                app.ui.preferences == 2 && app.ui.setting_focus == Act::Switch(25) && app.ui.query.is_empty(),
                "搜索未跳转到对应设置",
            )?;
            app.preference_page(1)?;
            assert_ok(
                desk::settings_matches("自启").iter().any(|e| e.1 == Act::Autostart)
                    && desk::settings_matches("暗色").iter().any(|e| e.1 == Act::Appearance),
                "设置同义词未匹配",
            )?;
            let initial = app.s.slide;
            for (value, key, expect) in [("34", 27, initial), ("101", 13, initial), ("0", 13, 0), ("100", 13, 100)] {
                app.action(Act::Number(0))?;
                let h = app.search_field.unwrap().0;
                unsafe {
                    SetWindowTextW(h, wide(value).as_ptr());
                }
                app.event(&MSG { hwnd: h, message: WM_KEYDOWN, wParam: key, ..unsafe { zeroed() } })?;
                assert_ok(app.search_field.is_none() && app.s.slide == expect, "滑块数字编辑取消、越界或保存异常")?;
            }
            app.s.slide = initial;
            app.save()?;
            writeln!(report, "通过 同义词定位、原位数值录入、Esc 取消、上下界与超限拒绝")?;

            let t = app.ui.hits.iter().find(|(_, a)| *a == Act::Range(6)).unwrap().0;
            let opacity = app.s.rack_opacity;
            app.mouse(&MSG { hwnd: app.h, message: WM_LBUTTONDOWN, ..unsafe { zeroed() } }, t.x + 2, t.y + 5)?;
            assert_ok(app.s.rack_opacity == 35 && app.theme_rack.is_some(), "滑块未预览最小值")?;
            app.key(27)?;
            assert_ok(app.s.rack_opacity == opacity, "取消滑动未恢复参数")?;
            for message in [WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_LBUTTONUP] {
                app.mouse(&MSG { hwnd: app.h, message, ..unsafe { zeroed() } }, t.x + t.w / 2, t.y + 5)?;
            }
            assert_ok(
                records::load(&root)?.rack_opacity == app.s.rack_opacity && app.s.rack_opacity != opacity,
                "拖动后保存异常",
            )?;
            app.reset_setting(Act::Range(6))?;
            assert_ok(app.s.rack_opacity == State::default().rack_opacity, "滑块单项重置异常")?;
            app.s.rack_opacity = opacity;
            app.action(Act::Preferences(6))?;
            assert_ok(app.theme_rack.is_none(), "切换设置分类未回收预览窗口")?;
            writeln!(report, "通过 设置搜索跳转、挂架预览、滑动保存、Esc 取消和单项重置")?;
            // 在隔离窗口使用模拟下载计数，检查进度和系统禁用提示，无需修改真实自启选项。
            let (tx, rx) = std::sync::mpsc::channel();
            app.ui.checking = true;
            app.updates = Some(update::Job {
                retrying: Default::default(),
                sample: None,
                cancelled: Default::default(),
                manual: false,
                progress: Some((
                    root.join("download-test"),
                    5_000_000,
                    std::sync::Arc::new(std::sync::atomic::AtomicU64::new(2_400_000)),
                )),
                task: std::thread::spawn(move || {
                    rx.recv().map_err(|_| io::Error::other("测试进度回调已失效"))?;
                    Ok(update::ResultItem::Current)
                }),
            });
            app.ui.startup_disabled = true;
            app.poll_update()?;
            assert_ok(app.ui.update_percent == Some(48), "更新进度计数异常")?;
            app.frame.as_ref().unwrap().save(&root.join("更新与自启示例.png"))?;
            app.check_update(true);
            assert_ok(
                app.updates.as_ref().is_some_and(|j| j.cancelled.load(std::sync::atomic::Ordering::Relaxed)),
                "取消下载未发出停止信号",
            )?;
            tx.send(()).map_err(|_| io::Error::other("测试更新任务已退出"))?;
            let until = Instant::now() + Duration::from_secs(3);
            while app.updates.is_some() && Instant::now() < until {
                app.poll_update()?;
                std::thread::yield_now()
            }
            assert_ok(
                app.updates.is_none() && app.ui.update_percent.is_none() && app.ui.update_status.contains("取消下载"),
                "更新取消后残留进度或未提示取消",
            )?;
            app.ui.startup_disabled = false;
            app.ui.update_status.clear();
            writeln!(report, "通过 模拟下载计数、完成清理和启动禁用提示")?;
            app.s.appearance = 1;
            app.action(Act::Preferences(1))?;
            app.frame.as_ref().unwrap().save(&root.join("深色设置.png"))?;
            app.s.appearance = 0;
            app.action(Act::Preferences(0))?;
        }
        if page == Page::Images {
            assert_ok(
                !app.ui
                    .hits
                    .iter()
                    .any(|(_, a)| matches!(a, Act::Delete | Act::Forget | Act::Hang | Act::Prev | Act::Next)),
                "空选择或单页操作未禁用",
            )?;
            assert_ok(files.iter().all(|p| app.ui.cache.contains_key(p)), "缩略图未全部显示")?;
            writeln!(report, "通过 9 张图片分批解码及页面回填")?;
        }
        assert_ok(unsafe { IsWindowVisible(app.h) } != 0 && app.frame.is_some(), "未显示原生窗口")?;
        app.frame.as_ref().unwrap().save(&root.join(format!("{name}.png")))?;
        writeln!(report, "通过 {name}  {} × {}   控件数 {}", app.area.w, app.area.h, app.ui.hits.len())?;
        if page == Page::Search {
            app.key(40)?;
            assert_ok(app.ui.focus == 1, "方向键未移动搜索结果")?;
            app.key(38)?;
            assert_ok(app.ui.focus == 0, "方向键未回到首行")?;
            app.action(Act::SelectAll)?;
            assert_ok(
                app.ui.list.iter().any(|it| matches!(it, Item::Note(_)))
                    && app.ui.list.iter().any(|it| matches!(it, Item::Image(_))),
                "混合搜索测试缺少文字或图片",
            )?;
            assert_ok(
                !app.ui.hits.iter().any(|(_, a)| matches!(a, Act::Delete | Act::Forget | Act::Date)),
                "混合搜索不应提供批量删除",
            )?;
            app.action(Act::SelectAll)?;
            writeln!(report, "通过 混合搜索全选仅用于挂载，不开放批量删除和清记录")?;
        }
    }
    let original_language = app.s.language;
    app.s.language = 1;
    for (page, name) in [
        (Page::Home, "home"),
        (Page::Tools, "tools"),
        (Page::Settings, "settings"),
        (Page::Themes, "materials"),
        (Page::Images, "images"),
    ] {
        app.open(page)?;
        settle_thumbs(&mut app)?;
        if page == Page::Settings {
            for i in 0..desk::TABS.len() {
                app.preference_page(i)?;
                app.frame.as_ref().unwrap().save(&root.join(format!("en-settings-{i}.png")))?;
            }
        }
        if page == Page::Themes {
            let scale = app.s.font_scale;
            app.s.font_scale = 115;
            app.action(Act::Series(3, 1))?;
            app.frame.as_ref().unwrap().save(&root.join("en-terms.png"))?;
            app.action(Act::Series(desk::SEASON_SERIES, 0))?;
            app.frame.as_ref().unwrap().save(&root.join("en-seasons.png"))?;
            app.action(Act::Series(8, 0))?;
            app.frame.as_ref().unwrap().save(&root.join("en-arcade.png"))?;
            app.s.font_scale = scale;
            app.action(Act::Series(desk::ALL_SERIES, 0))?;
        }
        if page == Page::Tools {
            app.toolbox.as_ref().unwrap().snapshot(&root.join("en-tools.png"))?;
            app.toolbox = None;
        } else {
            app.frame.as_ref().unwrap().save(&root.join(format!("en-{name}.png")))?;
        }
    }
    assert_ok(
        lang::english()
            && lang::label("工具箱") == "Tools"
            && lang::label("搜索工具").is_ascii()
            && lang::label("只点右键仍打开原菜单，拖出后按落点操作。").is_ascii()
            && lang::label("4 秒") == "4 s"
            && lang::label("30 天") == "30 days"
            && lang::label("2 条") == "2"
            && lang::label("0 项") == "0"
            && desk::settings_matches("preview").iter().any(|v| v.1 == Act::Switch(6)),
        "英文词表或设置搜索异常",
    )?;
    // 同步覆盖分段导航、搜索结果和独立数值标签。语言名称本身保留本地写法。
    let has_han = |s: &str| lang::label(s).chars().any(|ch| ('\u{4e00}'..='\u{9fff}').contains(&ch));
    for (section, act, title) in desk::settings_matches("") {
        let value = desk::setting_value(&app.s, false, act);
        if has_han(title) || has_han(desk::TABS[section]) || (act != Act::Language && has_han(&value)) {
            return Err(io::Error::other(format!("英文设置翻译不完整 {title}")));
        }
    }
    let text = desk::text_pin("工具箱")?;
    app.s.language = original_language;
    app.open(Page::Rack)?;
    assert_ok(desk::text_pin("工具箱")?.pixels() == text.pixels(), "界面语言改变了贴图原文")?;
    writeln!(report, "通过 中英文界面、设置标题与数值标签、双语设置搜索、贴图原文逐像素一致")?;
    app.ui.row = 0;
    app.timer(PULSE, 0);
    app.s.rod_gap = 43;
    app.s.rack_opacity = 76;
    app.s.theme = 5;
    app.fit_height(false);
    app.paint()?;
    let px = app.area.w / 2;
    let py = ((35. + 2. * 43.) * app.dpi) as i32;
    assert_ok(app.drop_point(px, py).is_some_and(|(row, _)| row == 2), "调整杆距后拖放落点错误")?;
    app.s.rod_gap = 29;
    app.s.rack_opacity = 100;
    app.fit_height(false);
    writeln!(report, "通过 自定义杆距、不透明度和拖放行判定")?;
    let tool = Act::Go(Page::Tools);
    app.s.theme = 1;
    app.ui.hot = tool;
    app.paint()?;
    let dock = app.ui.hits.iter().find(|v| v.1 == tool).ok_or_else(|| io::Error::other("挂架缺少工具入口"))?.0;
    app.frame.as_ref().unwrap().save(&root.join("挂架工具箱.png"))?;
    for message in [WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP] {
        app.mouse(&MSG { hwnd: app.h, message, ..unsafe { zeroed() } }, dock.x + dock.w / 2, dock.y + dock.h / 2)?;
    }
    assert_ok(
        app.ui.page == Page::Hidden && app.toolbox.as_ref().is_some_and(tools::Toolbox::visible),
        "点击挂架工具箱没有正常收起并打开工具窗",
    )?;
    app.toolbox = None;
    app.open(Page::Settings)?;
    app.preference_page(1)?;
    app.action(Act::Switch(31))?;
    assert_ok(!records::load(&root)?.toolbox, "隐藏工具入口没有保存")?;
    app.open(Page::Rack)?;
    assert_ok(!app.ui.hits.iter().any(|v| v.1 == tool), "挂架仍显示已隐藏的工具箱")?;
    app.open(Page::Settings)?;
    app.preference_page(1)?;
    app.reset_setting(Act::Switch(31))?;
    assert_ok(app.s.toolbox, "单项重置未恢复默认工具箱")?;
    app.open(Page::Rack)?;
    app.ui.row = 0;
    app.timer(PULSE, 0);
    app.slide = None;
    settle_thumbs(&mut app)?;
    writeln!(report, "通过 挂架默认工具箱、真实点击、偏好保存、关闭与单项重置")?;
    // 另存单杆与三杆实际帧，使用合成挂件，核对顶部锚点和前后层级。
    let all_rows = app.s.rack().rods.clone();
    app.s.rack_mut().rods.truncate(1);
    for (id, style) in MATERIALS.iter().enumerate().filter(|(i, _)| matches!(*i, 1 | 12..=15 | model::SPRING)) {
        let key = style.key;
        app.s.theme = id;
        app.paint()?;
        app.frame.as_ref().unwrap().save(&root.join(format!("single-{key}.png")))?;
    }
    // 两个挂件时展示两侧灯笼。另存空杆和密排样本，确保换主题不需要插入虚拟挂件。
    app.s.theme = model::SPRING;
    let sample = app.s.rack().rods[0].items.clone();
    for (name, count) in [("两件", 2), ("空杆", 0), ("密排", 16)] {
        let row = &mut app.s.rack_mut().rods[0];
        row.items = sample.iter().cycle().take(count).cloned().collect();
        app.paint()?;
        app.frame.as_ref().unwrap().save(&root.join(format!("新春-{name}.png")))?;
        if count == 2 {
            let decorated = records::fingerprint(app.frame.as_ref().unwrap());
            app.s.minimal_rack = !app.s.minimal_rack;
            app.paint()?;
            app.frame.as_ref().unwrap().save(&root.join("新春-极简.png"))?;
            assert_ok(decorated != records::fingerprint(app.frame.as_ref().unwrap()), "极简模式没有收起春节装饰")?;
            app.s.minimal_rack = !app.s.minimal_rack;
            app.paint()?;
            assert_ok(decorated == records::fingerprint(app.frame.as_ref().unwrap()), "关闭极简后未恢复春节主题")?;
        }
    }
    // 四挂件、空杆和满杆均走真实窗口。只使用内置合成样本，不读取桌面内容。
    for (id, style) in MATERIALS.iter().enumerate().skip(model::SPRING) {
        app.s.theme = id;
        for count in [0, 4, 16] {
            if count != 4 && !matches!(id, 23 | 24 | 42 | 64 | 76 | 92..=97 | 103 | 109 | 115) {
                continue;
            }
            app.s.rack_mut().rods[0].items = files.iter().cycle().take(count).cloned().map(Item::Image).collect();
            app.paint()?;
            app.frame.as_ref().unwrap().save(&root.join(format!("装饰-{count}-{}.png", style.key)))?;
        }
    }
    writeln!(report, "通过 全部系列单杆四挂件，以及四季、像素冒险等主题的空杆和密排绘制")?;
    app.s.rack_mut().rods[0].items = sample.into_iter().take(2).collect();
    for (id, style) in MATERIALS.iter().enumerate().skip(model::SPRING + 1) {
        app.s.theme = id;
        app.paint()?;
        app.frame.as_ref().unwrap().save(&root.join(format!("single-{}.png", style.key)))?;
    }
    app.s.rack_mut().rods = all_rows;
    for (id, style) in MATERIALS.iter().enumerate() {
        let key = style.key;
        app.s.theme = id;
        app.paint()?;
        app.frame.as_ref().unwrap().save(&root.join(format!("rack-{key}.png")))?;
        let before = app.ui.hits.iter().find(|p| p.1 == Act::Card(1, 0)).unwrap().0;
        if id >= 12 {
            let first = app.ui.hits.iter().find(|p| p.1 == Act::Card(0, 0)).unwrap().0;
            // 前排图盖住后排线时，鼠标应停在看得见的挂件上。拖放仍以杆线的物理位置为准。
            let cursor_x = first.x + first.w / 2;
            let width = (app.area.w as f32 / app.dpi) as i32;
            let cursor_y = model::height(id, 2, cursor_x as f32 / width as f32, 0.5, 0., app.s.spacing()) as i32;
            let pointer = MSG { hwnd: app.h, message: WM_MOUSEMOVE, ..unsafe { zeroed() } };
            app.mouse(&pointer, cursor_x, cursor_y)?;
            assert_ok(
                first.hit(cursor_x, cursor_y) && app.ui.row == 0 && app.ui.hovered == Some((0, 0)),
                "前排图片被后排绳线抢占悬停",
            )?;
            let line = app.ui.hits.iter().find(|p| p.1 == Act::Row(1)).unwrap().0;
            app.mouse(&pointer, line.x + line.w / 2, line.y + line.h / 2)?;
            app.paint()?;
            let rear = app.ui.hits.iter().find(|p| p.1 == Act::Card(0, 0)).unwrap().0;
            let front = app.ui.hits.iter().find(|p| p.1 == Act::Card(1, 0)).unwrap().0;
            let anchor = |r: Area| (r.x + r.w / 2, r.y);
            assert_ok(
                app.ui.row == 1
                    && anchor(before) == anchor(front)
                    && anchor(first) == anchor(rear)
                    && front.w > before.w
                    && rear.w < first.w,
                "悬停杆名应只切换前景与大小，保留挂点",
            )?;
            app.frame.as_ref().unwrap().save(&root.join(format!("front-{key}.png")))?;
            app.ui.hot = Act::None;
            app.action(Act::Row(0))?;
        }
        app.ui.anchor = 0.35;
        app.ui.pull = stretch(id, 300.);
        app.fit_height(true);
        app.paint()?;
        if matches!(id, 6 | 7 | 12..=15 | model::SPRING | 92..=96) {
            app.frame.as_ref().unwrap().save(&root.join(format!("pull-{key}.png")))?;
        }
        let after = app.ui.hits.iter().find(|p| p.1 == Act::Card(1, 0)).unwrap().0;
        assert_ok(before == after, "非活动杆发生位移")?;
        app.ui.pull = 0.;
        app.fit_height(false);
        app.paint()?;
    }
    writeln!(report, "通过 全系列绳线的单杆和多杆切换、杆名命中及缩略图锚点复核")?;
    // 用同一组挂件与相同位移比较各材质，最后保留彩虹供后面的拖放验收。
    for id in [1, 12, 13, 14, 15, model::SPRING, 22, 42, 72, 85, 92, 93, 94, 95, 96, 7] {
        app.s.theme = id;
        app.ui.pull = 0.;
        app.fit_height(true);
        app.paint()?;
        let mut times = Vec::new();
        for i in 0..90 {
            app.ui.pull = stretch(id, ((i % 45) * 5) as f32);
            let t = Instant::now();
            app.paint()?;
            times.push(t.elapsed().as_micros());
        }
        times.sort();
        writeln!(
            report,
            "{}三杆九图 90 次绘制及提交耗时，中位数 {} µs，P95 {} µs，工作集与私有提交量 KiB {:?}",
            MATERIALS[id].name,
            times[45],
            times[85],
            memory()
        )?;
    }
    app.ui.pull = 0.;
    app.fit_height(false);
    app.paint()?;
    let item = app.s.rack().rods[0].items[0].clone();
    let from = app.ui.hits.iter().find(|p| p.1 == Act::Card(0, 0)).unwrap().0;
    let dest = app.ui.hits.iter().find(|p| p.1 == Act::Card(1, 0)).unwrap().0;
    for (msg, x, y) in [
        (WM_LBUTTONDOWN, from.x + 5, from.y + 20),
        (WM_MOUSEMOVE, dest.x + 5, dest.y - 8),
        (WM_LBUTTONUP, dest.x + 5, dest.y - 8),
    ] {
        let m = MSG { hwnd: app.h, message: msg, ..unsafe { zeroed() } };
        app.mouse(&m, x, y)?
    }
    assert_ok(app.s.rack().locate(&item) == Some((1, 0)), "跨杆插入失败")?;
    app.action(Act::Undo)?;
    assert_ok(app.s.rack().locate(&item) == Some((0, 0)), "撤销失败")?;
    app.action(Act::Redo)?;
    assert_ok(app.s.rack().locate(&item) == Some((1, 0)), "重做挂载顺序错误")?;
    app.action(Act::Undo)?;
    assert_ok(app.s.rack().locate(&item) == Some((0, 0)), "再次撤销失败")?;
    let before = app.s.clone();
    let line_x = 211;
    let line_y = model::height(7, 0, line_x as f32 / (app.area.w as f32 / app.dpi), 0.5, 0., app.s.spacing()) as i32;
    for (msg, y) in
        [(WM_LBUTTONDOWN, line_y), (WM_MOUSEMOVE, line_y + 260), (WM_MOUSEMOVE, line_y + 4), (WM_LBUTTONUP, line_y + 4)]
    {
        let m = MSG { hwnd: app.h, message: msg, ..unsafe { zeroed() } };
        app.mouse(&m, line_x, y)?
    }
    assert_ok(
        app.s == before && (app.release.is_some() || !animations() && app.ui.pull == 0.),
        "下拉拖回产生错误操作",
    )?;
    if let Some((_, peak)) = app.release {
        // 模拟一次慢帧，取消后看不见的余振不应继续提交整屏像素。
        app.release = Some((Instant::now() - Duration::from_millis(450), peak));
        app.frame_pending = false;
        app.tick_frame()?;
        assert_ok(app.release.is_none() && app.ui.pull == 0. && app.s == before, "拖回后不足一个像素仍在重绘")?;
        writeln!(report, "通过 拖回取消后按物理摆幅停帧，图片、便签及顺序保留")?;
    }
    app.action(Act::Switch(0))?;
    app.action(Act::Switch(1))?;
    let saved = records::load(&root)?;
    assert_ok(!saved.image_feedback && saved.text_feedback, "复制提醒未保存")?;
    assert_ok(!app.s.can_recycle(&app.root, &Item::File(files[0].clone())), "普通文件误判为截图")?;
    // 用文件占住临时 Pins 目录，验证安装器请求不会强制退出未备份的实例。
    let blocked = root.join("备份受阻");
    fs::create_dir(&blocked)?;
    fs::write(blocked.join("Pins"), b"blocked")?;
    app.root = blocked;
    app.save_pins();
    assert_ok(app.pins_dirty, "备份失败被误判为成功")?;
    let upgrade = MSG { hwnd: app.h, message: WM_APP + 13, ..unsafe { zeroed() } };
    app.event(&upgrade)?;
    pump(&mut app, 25)?;
    assert_ok(app.pins_dirty, "有未保存贴图时仍允许升级")?;
    app.root = root.clone();
    app.pin_item(item.clone(), false)?;
    plus::files_ready(&mut app)?;
    pump(&mut app, 100)?;
    assert_ok(unsafe { IsWindowVisible(app.pins[0].hwnd) } != 0, "贴图不可见")?;
    app.pin_action(0, Act::Number(0))?;
    assert_ok(app.pins[0].img.w == 400, "贴图旋转失败")?;
    app.save_pins();
    let (group, restored) = pin::restore(&root, &app.s, &mut Vec::new())?;
    assert_ok(
        restored.len() == 1 && group == 0 && app.pins[0].img.pixels() == restored[0].img.pixels(),
        "恢复贴图内容变化",
    )?;
    drop(restored);
    app.pin_action(0, Act::Close)?;
    app.save_pins();
    assert_ok(pin::restore(&root, &app.s, &mut Vec::new())?.1.is_empty(), "关闭的贴图被错误恢复")?;
    writeln!(report, "通过 贴图原像素重载、关闭后不复活、下拉拖回取消")?;
    app.edit(Canvas::load(item.path(), 32768)?, true)?;
    app.event(&upgrade)?;
    pump(&mut app, 25)?;
    assert_ok(app.ed.is_some() && !app.pins_dirty, "升级请求打断编辑或贴图重试保存失败")?;
    writeln!(report, "通过 贴图备份失败拒绝升级、恢复后写盘、编辑中保留工作区")?;
    let output = app.ed.as_ref().unwrap().export()?;
    assert_ok(output.w == 660 && output.h == 400, "原图导出尺寸改变")?;
    app.paint()?;
    app.frame.as_ref().unwrap().save(&root.join("截图标注.png"))?;
    app.close();
    assert_ok(unsafe { IsWindowVisible(app.h) } == 0 && app.frame.is_none(), "收起未释放画布")?;
    writeln!(report, "通过全部材质、下拉对齐、跨杆插入、撤销、提醒开关、贴图与旋转、编辑和收起。")?;
    parity(&mut app, &root, &item, &mut report)?;
    app.ui.clear_thumbs();
    let prior = app.s.clone();
    app.open(Page::Images)?;
    settle_dates(&mut app)?;
    assert_ok(app.decoding.is_some(), "未启动后台解码")?;
    app.close();
    settle_thumbs(&mut app)?;
    assert_ok(app.ui.cache.is_empty() && app.s.images == prior.images, "收起后旧结果覆盖或篡改记录")?;
    writeln!(report, "通过 关闭窗口后丢弃后台解码结果，原始清单保持不变")?;
    verify_interactions(&mut app, &root, &mut report)?;
    verify_migration(&mut app, &root, &mut report)?;
    verify_background(&mut app, &root, &mut report)?;
    verify_snip(&mut app, &root, &mut report)?;
    verify_long_editor(&mut app, &root, &mut report)?;
    verify_history(&mut app, &root, &mut report)?;
    writeln!(report, "验收结束工作集与私有提交量 KiB {:?}", memory())?;
    drop(app);
    unsafe {
        DestroyIcon(ico);
    }
    Ok(())
}

/// 用隔离桌面实际窗口的坐标与各自渲染的画布生成对照图，不采集用户桌面和输入。
fn verify_search_storage(app: &mut App, root: &Path, report: &mut fs::File) -> io::Result<()> {
    let initial = app.s.clone();
    let (work, dpi) = monitor(true);
    let side_shot = |app: &mut App, name: &str| -> io::Result<()> {
        let a = pos(app.h);
        let pin = app.pins.iter_mut().find(|p| p.side.is_some()).ok_or_else(|| io::Error::other("未显示列表侧预览"))?;
        let path = root.join("侧栏预览画布.png");
        pin.render(false, Some(&path))?;
        let b = pos(pin.hwnd);
        assert_ok(
            a == app.area && (b.x + b.w <= a.x || a.x + a.w <= b.x || b.y + b.h <= a.y || a.y + a.h <= b.y),
            "图片预览遮挡主窗口或移动了列表",
        )?;
        assert_ok(
            work.hit(b.x, b.y)
                && work.hit(b.x + b.w - 1, b.y + b.h - 1)
                && b.w <= work.w * 35 / 100
                && b.h <= work.h * 44 / 100,
            "预览超出工作区或尺寸上限",
        )?;
        let shot = Canvas::load(&path.to_string_lossy(), 8192)?;
        let mut c = Canvas::new(work.w, work.h)?;
        c.clear(if pin.dark { 0xff0d1422 } else { 0xffe7eef6 });
        c.overlay(app.frame.as_ref().unwrap(), a.x - work.x, a.y - work.y);
        c.overlay(&shot, b.x - work.x, b.y - work.y);
        c.save(&root.join(format!("{name}.png")))
    };
    let hover = |app: &mut App, i| -> io::Result<()> {
        let row =
            app.ui.hits.iter().find(|(_, a)| *a == Act::Entry(i)).ok_or_else(|| io::Error::other("缺少搜索行"))?.0;
        app.mouse(&MSG { hwnd: app.h, message: WM_MOUSEMOVE, ..unsafe { zeroed() } }, row.x + 70, row.y + 18)?;
        assert_ok(app.ui.hot == Act::Entry(i), "搜索行鼠标悬停未命中")?;
        // 不移动实际鼠标。以命中区域内部的合成坐标调用同一悬停判断。
        let r = app.search_row().ok_or_else(|| io::Error::other("缺少可见搜索目标"))?;
        app.timer(HOVER, 0);
        app.list_hover(r.x + r.w / 2, r.y + r.h / 2)
    };
    let settle = |app: &mut App| -> io::Result<()> {
        let until = Instant::now() + Duration::from_secs(6);
        while app.preview_task.is_some() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(4));
            app.poll_preview()?;
        }
        assert_ok(app.preview_task.is_none(), "搜索悬停解码超时")
    };
    app.s.positions.clear();
    app.s.hover = true;
    app.s.auto_hang = false;
    app.open(Page::Search)?;
    app.timer(PULSE, 0);
    settle_thumbs(app)?;
    unsafe {
        SetActiveWindow(app.h);
    }
    hover(app, 2)?;
    settle(app)?;
    if app.search_slot().is_some() {
        side_shot(app, "搜索默认预览")?;
    }
    app.stop_hover();
    app.close();
    app.s.panel_zoom = 85;
    app.s.positions.insert("panel".into(), [work.x + 30, work.y + 36]);
    app.open(Page::Search)?;
    app.timer(PULSE, 0);
    settle_thumbs(app)?;
    unsafe {
        SetActiveWindow(app.h);
    }
    let style = |h| unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 };
    assert_ok(
        style(app.h) & (WS_EX_APPWINDOW | WS_EX_TOOLWINDOW | WS_EX_TOPMOST) == WS_EX_APPWINDOW
            && unsafe { GetWindow(app.h, GW_OWNER).is_null() },
        "搜索窗口没有普通任务栏样式",
    )?;
    let fixed = app.area;
    hover(app, 1)?;
    settle(app)?;
    side_shot(app, "搜索侧边预览")?;
    let card = pos(app.pins[0].hwnd);
    let row = app.search_row().unwrap();
    assert_ok(
        app.over_search_preview(card.x + card.w / 2, card.y + card.h / 2)
            && !app.over_search_preview(row.x + 60, row.y + row.h + 4),
        "预览区域边界错误",
    )?;
    if card.x > app.area.x + app.area.w {
        app.hovered_since = Instant::now();
        assert_ok(app.over_search_preview(card.x - 2, row.y + row.h / 2), "预览与列表间不能平移鼠标")?;
        app.hovered_since -= Duration::from_millis(200);
        assert_ok(!app.over_search_preview(card.x - 2, row.y + row.h / 2), "停留在列表外仍显示预览")?;
    }
    hover(app, 2)?;
    assert_ok(app.pins.is_empty() && app.area == fixed, "切换结果时旧预览没有立即关闭")?;
    hover(app, 3)?;
    settle(app)?;
    assert_ok(app.pins.len() == 1 && app.pins[0].item.as_ref() == app.ui.list.get(3), "过期解码覆盖最新搜索结果")?;
    app.mouse(&MSG { hwnd: app.h, message: WM_MOUSEMOVE, ..unsafe { zeroed() } }, 228, 138)?;
    assert_ok(app.pins.is_empty() && app.preview_wanted.is_none(), "移出搜索结果后未立即隐藏")?;
    hover(app, 4)?;
    app.event(&MSG { hwnd: app.h, message: PANEL_DEACTIVATED, ..unsafe { zeroed() } })?;
    settle(app)?;
    assert_ok(app.pins.is_empty() && app.ui.hot == Act::None, "失焦后迟到的预览又显示")?;
    hover(app, 1)?;
    settle(app)?;
    app.s.images.swap(0, 1);
    app.change()?;
    assert_ok(app.ui.hot == Act::None && app.pins.is_empty(), "后台调整搜索顺序后仍显示原位置的预览")?;
    app.s.images.swap(0, 1);
    app.change()?;
    app.s.appearance = 1;
    app.layout(Some([work.x + work.w - fixed.w - 18, fixed.y]), false);
    app.paint()?;
    hover(app, 2)?;
    settle(app)?;
    side_shot(app, "搜索靠右左侧预览")?;
    assert_ok(pos(app.pins[0].hwnd).x < app.area.x, "主窗靠右时没有优先使用左侧")?;
    let row = app.search_row().unwrap();
    let mid = ((row.y + row.h / 2 - app.area.y) as f32 / app.dpi).round() as i32;
    for x in [221, 193, 115, 23, 11] {
        app.mouse(&MSG { hwnd: app.h, message: WM_MOUSEMOVE, ..unsafe { zeroed() } }, x, mid)?;
        assert_ok(app.pins.iter().any(|p| p.side.is_some()), "移向左侧预览时侧栏提前关闭了预览")?;
    }
    let original = Canvas::load(app.pins[0].item.as_ref().unwrap().path(), 32768)?;
    app.pin_action(0, Act::Lock)?;
    plus::files_ready(app)?;
    app.stop_hover();
    assert_ok(
        app.pins[0].side.is_none() && !app.pins[0].preview && app.pins[0].img.pixels() == original.pixels(),
        "侧预览固定后原图丢失",
    )?;
    app.pins.clear();
    app.save_pins();
    app.s.appearance = 0;
    app.action(Act::Find)?;
    app.timer(PULSE, 0);
    unsafe {
        SetActiveWindow(app.search_field.unwrap().0);
    }
    assert_ok(style(app.h) & (WS_EX_APPWINDOW | WS_EX_TOOLWINDOW) == WS_EX_TOOLWINDOW, "快速搜索产生任务栏项")?;
    hover(app, 1)?;
    settle(app)?;
    side_shot(app, "快速搜索侧边预览")?;
    app.close();
    writeln!(
        report,
        "通过 搜索与快速搜索侧栏、右侧避让、切行关闭、跳过过期任务、失焦关闭、固定原图 工作区 {} × {} 缩放 {:.0}%",
        work.w,
        work.h,
        dpi * 100.
    )?;
    app.s = initial.clone();
    app.s.positions.clear();
    app.ui.preferences = 1;
    app.open(Page::Settings)?;
    let panel = pos(app.h);
    let main = unsafe { GetWindowLongPtrW(app.h, GWL_STYLE) as u32 };
    assert_ok(
        style(app.h) & (WS_EX_APPWINDOW | WS_EX_TOOLWINDOW | WS_EX_TOPMOST) == WS_EX_APPWINDOW
            && main & WS_MINIMIZEBOX != 0
            && unsafe { GetClassLongPtrW(app.h, GCLP_HICON) != 0 },
        "任务栏图标或最小化样式缺失",
    )?;
    unsafe {
        SendMessageW(app.h, WM_SYSCOMMAND, SC_MINIMIZE as usize, 0);
    }
    pump(app, 80)?;
    assert_ok(
        unsafe { IsIconic(app.h) != 0 && IsWindowVisible(app.theme_rack.unwrap()) == 0 },
        "最小化后仍展示挂架预览",
    )?;
    unsafe {
        SendMessageW(app.h, WM_SYSCOMMAND, SC_RESTORE as usize, 0);
    }
    pump(app, 100)?;
    assert_ok(
        pos(app.h) == panel && unsafe { IsWindowVisible(app.theme_rack.unwrap()) != 0 },
        "还原位置或材质预览错误",
    )?;
    app.open(Page::Images)?;
    settle_thumbs(app)?;
    unsafe {
        SendMessageW(app.h, WM_SYSCOMMAND, SC_MINIMIZE as usize, 0);
    }
    pump(app, 60)?;
    let sample = Canvas::new(90, 60)?;
    let added = records::save_picture(root, &sample)?;
    app.s.collect(added.clone(), true, false);
    app.change()?;
    unsafe {
        SendMessageW(app.h, WM_SYSCOMMAND, SC_RESTORE as usize, 0);
    }
    pump(app, 100)?;
    settle_thumbs(app)?;
    assert_ok(pos(app.h) == panel && app.ui.visible_images.contains(&added), "最小化期间的新截图未在还原后显示")?;
    unsafe {
        SendMessageW(app.h, WM_SYSCOMMAND, SC_MINIMIZE as usize, 0);
    }
    pump(app, 60)?;
    app.open(Page::Rack)?;
    assert_ok(unsafe { IsIconic(app.h) == 0 && IsWindowVisible(app.h) != 0 }, "从最小化窗口切换到挂架后仍最小化")?;
    assert_ok(
        style(app.h) & (WS_EX_APPWINDOW | WS_EX_TOOLWINDOW | WS_EX_TOPMOST) == WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
        "挂架产生任务栏项",
    )?;
    app.close();
    writeln!(report, "通过 设置主窗非置顶、应用图标、系统最小化和还原、后台加入新图、挂架预览联动与工具窗切换")?;
    app.s = initial.clone();
    verify_retention(app, root, report)?;
    app.close();
    app.s = initial;
    app.ui.preferences = 0;
    app.ui.clear_thumbs();
    app.invalidate_undo();
    app.save()
}

/// 用真实命中区编辑两种策略，覆盖取消、旧版范围、实际清理及原文件保护。
fn verify_retention(app: &mut App, root: &Path, report: &mut fs::File) -> io::Result<()> {
    let click = |app: &mut App, a| -> io::Result<()> {
        let r = app
            .ui
            .hits
            .iter()
            .rev()
            .find(|(_, act)| *act == a)
            .ok_or_else(|| io::Error::other(format!("未显示规则控件 {a:?}")))?
            .0;
        let (x, y) = (r.x + r.w / 2, r.y + r.h / 2);
        assert_ok(hit(&app.ui.hits, x, y) == a, "保留规则控件被遮挡")?;
        for message in [WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP] {
            app.mouse(&MSG { hwnd: app.h, message, ..unsafe { zeroed() } }, x, y)?;
        }
        Ok(())
    };
    let now_ms = now();
    let old = now_ms - 45 * 86_400_000;
    let mut image = Canvas::new(120, 90)?;
    image.clear(0xffcde4f6);
    let mut files = vec![];
    for name in ["导入图片.png", "系统截图.png", "固定图片.png", "最近加入.png", "收藏图片.png"] {
        let path = root.join(name);
        image.save(&path)?;
        let path = path.to_string_lossy().into_owned();
        app.s.collect(path.clone(), false, false);
        if name != "最近加入.png" {
            app.s.image_added.insert(path.clone(), old);
        }
        files.push(Item::Image(path));
    }
    app.s.screenshots.insert(files[1].path().into());
    app.s.favorites.insert(files[4].clone());
    let screenshot = records::save_picture(root, &image)?;
    app.s.collect(screenshot.clone(), true, false);
    app.s.image_added.insert(screenshot.clone(), old);
    let before = fs::read(&screenshot)?;
    for n in 0..105 {
        app.s.add_text(format!("整理样例 {n:03}"));
        if n < 22 {
            app.s.texts[0].created = old;
        }
    }
    app.s.texts[104].pinned = true;
    app.s.favorites.insert(Item::Note(app.s.texts[103].id.clone()));
    app.save()?;
    app.pin_item(files[2].clone(), false)?;
    plus::files_ready(app)?;
    app.save_pins();
    app.pins.clear();
    let (_, restored) = pin::restore(root, &app.s, &mut app.deferred_pins)?;
    app.pins = restored;
    assert_ok(app.pins.len() == 1 && app.pins[0].item.as_ref() == Some(&files[2]), "重启后的贴图关联未保留")?;
    app.open(Page::Images)?;
    settle_thumbs(app)?;
    click(app, Act::Retention(true))?;
    click(app, Act::KeepDays(30))?;
    assert_ok(app.ui.retention_edit.is_some_and(|(_, _, n)| n == 3), "图片规则误清近期、收藏、挂件或固定贴图")?;
    app.frame.as_ref().unwrap().save(&root.join("图片保留规则.png"))?;
    app.s.language = 1;
    app.s.appearance = 1;
    app.paint()?;
    app.frame.as_ref().unwrap().save(&root.join("en-retention.png"))?;
    app.s.language = 0;
    app.s.appearance = 0;
    app.paint()?;
    click(app, Act::KeepCount(100))?;
    assert_ok(app.ui.retention_edit.is_some_and(|(_, _, n)| n == 0), "图片未超过门槛仍然清理")?;
    app.key(27)?;
    assert_ok(app.ui.retention_edit.is_none() && app.s.retention(true).days == 0, "取消后仍保存图片规则")?;
    app.open(Page::Texts)?;
    click(app, Act::Retention(false))?;
    click(app, Act::KeepDays(7))?;
    click(app, Act::KeepCount(100))?;
    assert_ok(app.ui.retention_edit.is_some_and(|(_, _, n)| n == 20), "文字预计清理数量不符")?;
    app.frame.as_ref().unwrap().save(&root.join("文字保留规则.png"))?;
    let current = app.s.texts.len();
    app.s.add_text("编辑期间刚收集的一条示例".into());
    app.s.texts[0].created = old;
    app.change()?;
    assert_ok(app.ui.retention_edit.is_some_and(|(_, _, n)| n == 21), "编辑规则期间收集文字后没有更新预计条数")?;
    app.s.texts.remove(0);
    app.change()?;
    assert_ok(
        app.s.texts.len() == current && app.ui.retention_edit.is_some_and(|(_, _, n)| n == 20),
        "恢复记录数未更新试算",
    )?;
    app.s.appearance = 1;
    app.paint()?;
    app.frame.as_ref().unwrap().save(&root.join("深色文字保留.png"))?;
    app.s.appearance = 0;
    click(app, Act::SaveRetention)?;
    app.ui.flash = None;
    app.open(Page::Settings)?;
    app.preference_page(5)?;
    click(app, Act::Retention(true))?;
    click(app, Act::KeepDays(30))?;
    click(app, Act::SaveRetention)?;
    app.ui.flash = None;
    app.paint()?;
    app.frame.as_ref().unwrap().save(&root.join("存储保留规则.png"))?;
    let saved = records::load(root)?;
    assert_ok(
        saved.retention(false) == Retention { days: 7, threshold: 100 }
            && saved.retention(true) == Retention { days: 30, threshold: 0 },
        "两类保留设置未独立保存",
    )?;
    let imported = State::read(&root.join("state.json"), true)?;
    assert_ok(
        imported.retention(true).days == 0 && imported.retention(false).days == 0 && imported.expired(now()).is_empty(),
        "导入备份时开启了自动清理",
    )?;
    app.clean_history()?;
    assert_ok(app.s.images == saved.images && app.s.texts == saved.texts, "设置页打开时执行了清理")?;
    app.close();
    app.clean_history()?;
    assert_ok(
        app.s.texts.len() + 20 == saved.texts.len()
            && app.s.images.len() + 3 == saved.images.len()
            && !app.s.images.contains(&screenshot)
            && files[2..].iter().all(|it| app.s.images.iter().any(|p| p == it.path()))
            && files.iter().all(|it| fs::read(it.path()).is_ok_and(|data| data == before))
            && fs::read(&screenshot)? == before,
        "自动清理越界或改动原图",
    )?;
    app.action(Act::Undo)?;
    assert_ok(
        app.s.images == saved.images && app.s.texts == saved.texts && app.s.image_added == saved.image_added,
        "撤销未还原文字或图片加入时间",
    )?;
    app.pins.clear();
    app.save_pins();
    app.timer(CLEAN, 0);
    writeln!(report, "通过 图片与文字保留规则实际点击、预计数量、门槛、取消、重读、导入关闭、固定贴图重启保护、收起清理与撤销，原图逐字节保留")
}

/// 真实桌面与持久化验证使用同一批合成资料，覆盖鼠标、键盘、筛选、旧编号和配色回退。
fn verify_gallery(app: &mut App, root: &Path, report: &mut fs::File) -> io::Result<()> {
    let h = app.theme_rack.ok_or_else(|| io::Error::other("材质预览窗未建立"))?;
    let (before, link, accent, mode) = (app.s.theme, app.s.theme_link, app.s.accent, app.s.appearance);
    let old_tab = app.ui.preferences;
    let win = pos(app.h);
    let point = |app: &App, a| -> io::Result<Area> {
        let r =
            app.ui.hits.iter().find(|(_, v)| *v == a).ok_or_else(|| io::Error::other(format!("找不到样卡 {a:?}")))?.0;
        assert_ok(hit(&app.ui.hits, r.x + r.w / 2, r.y + r.h / 2) == a, "样卡命中错误")?;
        Ok(r)
    };
    let click = |app: &mut App, act| -> io::Result<()> {
        let r = point(app, act)?;
        for message in [WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP] {
            app.mouse(&MSG { hwnd: app.h, message, ..unsafe { zeroed() } }, r.x + r.w / 2, r.y + r.h / 2)?;
        }
        Ok(())
    };
    let snap = |app: &mut App, name: &str| -> io::Result<()> {
        app.ui.hot = Act::None;
        app.paint()?;
        app.frame.as_ref().unwrap().save(&root.join(format!("{name}.png")))
    };
    let back = Act::Series(desk::ALL_SERIES, 0);
    app.s.theme_link = Some(true);
    app.save()?;
    let unchanged = fs::read(root.join("state.json"))?;
    let mut visited = 0;
    for (group, &(label, themes)) in desk::SERIES.iter().enumerate() {
        let page = if themes.contains(&before) { desk::theme_location(before).1 } else { 0 };
        click(app, Act::Series(group, page))?;
        let mut cards = Vec::new();
        let pages = if group == 3 { 2 } else { 1 };
        for page in 0..pages {
            if pages > 1 {
                let delta = if page == 0 { 120i16 } else { -120 };
                app.mouse(
                    &MSG {
                        hwnd: app.h,
                        message: WM_MOUSEWHEEL,
                        wParam: (delta as u16 as usize) << 16,
                        ..unsafe { zeroed() }
                    },
                    210,
                    200,
                )?;
                assert_ok(app.ui.index == page, "节气滚轮切页失败")?;
            }
            cards.clear();
            snap(app, &format!("系列-{label}-{page}"))?;
            for &i in themes.iter().filter(|&&id| desk::theme_location(id).1 == page) {
                let card = point(app, Act::Theme(i))?;
                assert_ok(!cards.iter().any(|r: &Area| r.hit(card.x + 1, card.y + 1)), "材质选项重叠")?;
                cards.push(card);
                let (x, y) = (card.x + card.w / 2, card.y + card.h / 2);
                app.mouse(&MSG { hwnd: app.h, message: WM_MOUSEMOVE, ..unsafe { zeroed() } }, x, y)?;
                assert_ok(
                    app.ui.hot == Act::Theme(i)
                        && app.ui.shown_theme(&app.s) == i
                        && app.s.theme == before
                        && records::load(root)?.theme == before
                        && pos(app.h) == win,
                    "悬停材质错误、改变了配置或移动了窗口",
                )?;
                visited += 1;
            }
        }
        app.key(27)?;
        assert_ok(app.ui.series == desk::ALL_SERIES && app.ui.page == Page::Themes, "Esc 未回到系列页")?;
    }
    assert_ok(visited == MATERIALS.len() && unchanged == fs::read(root.join("state.json"))?, "漏验材质或浏览写盘")?;
    for i in 0..MATERIALS.len() {
        let (series, page) = desk::theme_location(i);
        if app.ui.series != series {
            if app.ui.series != desk::ALL_SERIES {
                click(app, back)?;
            }
            click(app, Act::Series(series, 0))?;
        }
        if app.ui.index != page {
            click(app, Act::Series(series, page))?;
        }
        click(app, Act::Theme(i))?;
        assert_ok(records::load(root)?.theme == i && unsafe { IsWindowVisible(h) != 0 }, "点击材质后预览消失或未保存")?;
    }
    snap(app, "幻想乐园")?;
    click(app, back)?;
    click(app, Act::Series(8, 0))?;
    click(app, Act::Theme(model::PIXEL_TRAIL))?;
    snap(app, "像素冒险")?;
    click(app, back)?;
    click(app, Act::Series(desk::SEASON_SERIES, 0))?;
    let original = fs::read(root.join("state.json"))?;
    for id in model::SEASONS {
        let b = point(app, Act::Theme(id))?;
        app.mouse(&MSG { hwnd: app.h, message: WM_MOUSEMOVE, ..unsafe { zeroed() } }, b.x + 9, b.y + 9)?;
        assert_ok(!app.s.follow_seasons && app.ui.shown_theme(&app.s) == id, "悬停意外开启自动换季")?;
    }
    assert_ok(original == fs::read(root.join("state.json"))?, "四季预览修改了配置")?;
    click(app, Act::FollowSeasons)?;
    let saved = records::load(root)?;
    let active = saved.theme;
    assert_ok(saved.follow_seasons && model::SEASONS.contains(&active) && active == app.s.theme, "自动换季重读不一致")?;
    snap(app, "自动四季")?;
    // 用另一季模拟跨月前已经打开的窗口，不修改系统时钟。
    app.s.theme = if active == model::SEASONS[0] { model::SEASONS[1] } else { model::SEASONS[0] };
    app.season_minute = 0;
    app.pulse()?;
    assert_ok(app.s.theme == active && app.s.follow_seasons, "运行中未按本机月份切换")?;
    click(app, back)?;
    snap(app, "四季总览")?;
    click(app, Act::CurrentTheme)?;
    assert_ok(app.ui.series == desk::SEASON_SERIES, "自动主题定位错误")?;
    click(app, Act::FollowSeasons)?;
    assert_ok(!app.s.follow_seasons && app.s.theme == active, "关闭换季后应锁定当前款式")?;
    click(app, Act::FollowSeasons)?;
    click(app, Act::Theme(active))?;
    assert_ok(!records::load(root)?.follow_seasons && app.s.theme == active, "手动选择当前季节未关闭自动模式")?;
    click(app, Act::FollowSeasons)?;
    click(app, back)?;
    click(app, Act::Series(3, 0))?;
    app.key(34)?;
    app.key(9)?;
    app.key(39)?;
    assert_ok(app.ui.hot == Act::Theme(45), "键盘翻页未选到秋冬第二款")?;
    app.key(13)?;
    assert_ok(!app.s.follow_seasons && !records::load(root)?.follow_seasons, "更换系列没有退出自动换季")?;
    writeln!(report, "通过 四季开关实际点击、悬停不写入、运行中换季、重读、关闭保留、手选和跨系列退出")?;
    click(app, back)?;
    click(app, Act::CurrentTheme)?;
    assert_ok((app.ui.series, app.ui.index, app.s.theme) == (3, 1, 45), "当前主题定位错误")?;
    let old_font = app.s.font_scale;
    app.s.appearance = 1;
    app.s.font_scale = 115;
    snap(app, "深色节气")?;
    app.s.font_scale = old_font;
    app.s.appearance = 0;
    click(app, back)?;
    click(app, Act::Series(2, 0))?;
    click(app, Act::Theme(24))?;
    snap(app, "生肖材质")?;
    click(app, back)?;
    click(app, Act::Series(1, 0))?;
    click(app, Act::Theme(model::SPRING))?;
    snap(app, "新春材质")?;
    click(app, back)?;
    snap(app, "主题总览")?;
    click(app, Act::Sidebar)?;
    snap(app, "折叠主题")?;
    click(app, Act::Sidebar)?;
    app.s.appearance = 1;
    snap(app, "深色材质")?;
    app.s.appearance = 0;
    app.s.accent = desk::ACCENTS[2].1;
    click(app, Act::ThemeLink)?;
    assert_ok(!records::load(root)?.linked() && app.s.panel_ink(24) == desk::ACCENTS[2].1, "关闭联动未恢复手动色")?;
    click(app, Act::ThemeLink)?;
    assert_ok(records::load(root)?.linked() && app.s.accent == desk::ACCENTS[2].1, "开启联动覆盖了手动色")?;
    app.ui.preferences = 0;
    app.open(Page::Settings)?;
    app.s.accent = accent;
    snap(app, "新春设置")?;
    click(app, Act::Visual)?;
    snap(app, "跟随挂架配色")?;
    app.key(27)?;
    // 从搜索进入是独立路径，不允许沿用设置结果的分页偏移。
    app.ui.query = "霜降".into();
    app.ui.index = 0;
    app.paint()?;
    let result = desk::settings_matches(&app.ui.query)
        .iter()
        .position(|row| row.1 == Act::Go(Page::Themes))
        .ok_or_else(|| io::Error::other("未找到节气设置"))?;
    click(app, Act::SettingResult(result))?;
    assert_ok(
        app.ui.page == Page::Themes && app.ui.series == 3 && app.ui.index == 1 && app.s.theme == model::SPRING,
        "设置搜索未定位秋冬或更改了选择",
    )?;
    let _ = point(app, Act::Theme(49))?;
    click(app, Act::MinimalRack)?;
    snap(app, "极简节气")?;
    click(app, Act::MinimalRack)?;
    app.open(Page::Settings)?;
    app.s.theme = 24;
    app.s.appearance = 1;
    snap(app, "生肖深色设置")?;
    app.ui.preferences = old_tab;
    (app.s.theme, app.s.theme_link, app.s.accent, app.s.appearance) = (before, link, accent, mode);
    app.save()?;
    app.open(Page::Themes)?;
    writeln!(
        report,
        "通过 {visited} 种材质真实预览、悬停不写盘、逐款点击写盘、键盘和滚轮翻页、定位、设置联动和手动色回退"
    )
}

/// 使用不同的旧版坐标，从真实菜单命中区切页，验证主窗口和独立预览的几何关系。
fn verify_navigation(app: &mut App, report: &mut fs::File) -> io::Result<()> {
    app.close();
    let original = app.s.positions.clone();
    let old_tab = app.ui.preferences;
    app.ui.preferences = 0;
    let (work, _) = monitor(true);
    app.s.positions.clear();
    for (key, x, y) in [("settings", 335, 110), ("basket", 225, 85), ("texts", 337, 138), ("search", 312, 107)] {
        app.s.positions.insert(key.into(), [work.x + x, work.y + y]);
    }
    app.open(Page::Settings)?;
    let base = pos(app.h);
    let expected =
        panel_layout(work, screen(work.x, work.y, true).1, app.s.positions.get("settings").copied(), false).0;
    assert_ok(base == expected, "旧版坐标未优先沿用偏好设置")?;
    app.key(9)?;
    assert_ok(app.ui.setting_focus == Act::Switch(5), "按 Tab 未选中本页第一个控件")?;
    app.key(9)?;
    assert_ok(app.ui.setting_focus == Act::Autostart, "Tab 未按显示顺序导航")?;
    app.key(39)?;
    assert_ok(app.ui.preferences == 1 && pos(app.h) == base, "键盘切换分类时窗口移动")?;
    app.key(39)?;
    assert_ok(app.ui.preferences == 9, "键盘分类顺序与界面不符")?;
    app.key(37)?;
    app.key(37)?;
    assert_ok(app.ui.preferences == 0 && pos(app.h) == base, "没有返回原始分类")?;
    let buffer = app.frame.as_ref().unwrap().pixels().as_ptr();
    let (display, _) = screen(base.x + base.w / 2, base.y + base.h / 2, true);
    let click = |app: &mut App, a: Act| -> io::Result<()> {
        let b = app
            .ui
            .hits
            .iter()
            .find(|(_, act)| *act == a)
            .ok_or_else(|| io::Error::other(format!("找不到导航 {a:?}")))?
            .0;
        let (x, y) = (b.x + b.w / 2, b.y + b.h / 2);
        assert_ok(hit(&app.ui.hits, x, y) == a, "导航中心点命中错误")?;
        for message in [WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP] {
            app.mouse(&MSG { hwnd: app.h, message, ..unsafe { zeroed() } }, x, y)?;
        }
        pump(app, 50)?;
        if let Act::Go(page) = a {
            if page == Page::Tools {
                assert_ok(app.toolbox.as_ref().is_some_and(tools::Toolbox::visible), "侧栏未打开工具箱")?;
                // 预览是独立置顶窗口，工具箱已打开不等同于预览已经收起。
                let preview = app.theme_rack.ok_or_else(|| io::Error::other("进入工具箱前缺少参数预览"))?;
                let tool = unsafe { GetActiveWindow() };
                assert_ok(app.toolbox.as_ref().is_some_and(|win| win.owns(tool)), "工具箱未激活")?;
                let visible = || unsafe { IsWindowVisible(preview) != 0 };
                assert_ok(!visible(), "工具箱仍被挂架预览遮住")?;
                let leave = windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
                app.event(&MSG { hwnd: app.h, message: leave, ..unsafe { zeroed() } })?;
                app.paint()?;
                settle_thumbs(app)?;
                assert_ok(!visible(), "后台重绘重新显示了挂架预览")?;
                unsafe { SetActiveWindow(app.h) };
                pump(app, 80)?;
                assert_ok(visible(), "切回外观页未恢复挂架预览")?;
                unsafe { SetActiveWindow(tool) };
                pump(app, 80)?;
                assert_ok(!visible(), "再次切至工具箱未自动隐藏预览")?;
                unsafe { SendMessageW(tool, WM_CLOSE, 0, 0) };
                pump(app, 100)?;
                assert_ok(app.toolbox.is_none() && visible() == app.panel_active(), "工具箱关闭时预览与焦点不符")?;
                unsafe { SetActiveWindow(app.h) };
                pump(app, 80)?;
                assert_ok(visible(), "回到原面板未恢复挂架预览")?;
            } else {
                assert_ok(app.ui.page == page, "侧栏点击未进入目标页面")?;
            }
        }
        assert_ok(
            unsafe { IsWindowVisible(app.h) != 0 && GetWindowLongPtrW(app.h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST == 0 },
            "普通面板隐藏或置顶",
        )?;
        if let Some(h) = app.theme_rack {
            let p = pos(h);
            let r = pos(app.h);
            assert_ok(
                p.w > 0
                    && p.h > 0
                    && p.x >= display.x
                    && p.y >= display.y
                    && p.x + p.w <= display.x + display.w
                    && p.y + p.h <= display.y + display.h,
                "挂架预览超出工作区",
            )?;
            assert_ok(
                p.x + p.w <= r.x || p.y + p.h <= r.y || r.x + r.w <= p.x || r.y + r.h <= p.y,
                "挂架预览遮住了面板",
            )?;
        }
        Ok(())
    };
    for page in
        [Page::Images, Page::Texts, Page::Search, Page::Home, Page::Scenes, Page::Themes, Page::Tools, Page::Settings]
    {
        click(app, Act::Go(page))?;
        assert_ok(app.frame.as_ref().unwrap().pixels().as_ptr() == buffer, "导航切换时重新分配了窗口画布")?;
        if pos(app.h) != base {
            return Err(io::Error::other(format!("切换到 {page:?} 窗口发生位移 {base:?} → {:?}", pos(app.h))));
        }
    }
    click(app, Act::Sidebar)?;
    let folded = pos(app.h);
    assert_ok(app.s.folded && folded.w <= base.w, "侧栏折叠没有缩小窗口")?;
    click(app, Act::Go(Page::Home))?;
    app.frame.as_ref().unwrap().save(&app.root.join("折叠侧栏.png"))?;
    click(app, Act::Go(Page::Settings))?;
    app.action(Act::Query)?;
    let field = app.search_field.unwrap().0;
    let input = pos(field);
    let search = app.ui.hits.iter().find(|(_, a)| *a == Act::Query).unwrap().0;
    assert_ok(
        search.hit(((input.x - folded.x) as f32 / app.dpi) as i32, ((input.y - folded.y) as f32 / app.dpi) as i32),
        "折叠后输入框错位",
    )?;
    app.end_search();
    app.paint()?;
    click(app, Act::Sidebar)?;
    assert_ok(!app.s.folded && pos(app.h) == base, "展开侧栏没有恢复窗口")?;
    writeln!(report, "通过 侧栏折叠与展开、菜单命中、原生搜索框定位")?;
    // 不移动真实鼠标，用固定逻辑坐标验证缩放的取消、保存、切换和恢复。
    let corner = app.ui.hits.iter().find(|(_, a)| *a == Act::ResizePanel).unwrap().0;
    for cancel in [true, false] {
        app.mouse(&MSG { hwnd: app.h, message: WM_LBUTTONDOWN, ..unsafe { zeroed() } }, corner.x + 7, corner.y + 7)?;
        assert_ok(matches!(app.down, Some((Act::ResizePanel, ..))), "未捕获缩放手柄")?;
        app.s.panel_zoom = 85;
        app.layout(Some([base.x, base.y]), false);
        app.paint()?;
        if cancel {
            app.key(27)?;
            assert_ok(app.s.panel_zoom == 0 && pos(app.h) == base, "取消缩放未还原大小")?;
        } else {
            app.mouse(&MSG { hwnd: app.h, message: WM_LBUTTONUP, ..unsafe { zeroed() } }, corner.x + 7, corner.y + 7)?;
            let scaled = pos(app.h);
            click(app, Act::Go(Page::Home))?;
            assert_ok(records::load(&app.root)?.panel_zoom == 85 && pos(app.h) == scaled, "切页未保留缩放比例")?;
            app.mouse(
                &MSG { hwnd: app.h, message: WM_LBUTTONDBLCLK, ..unsafe { zeroed() } },
                corner.x + 7,
                corner.y + 7,
            )?;
            click(app, Act::Go(Page::Settings))?;
            assert_ok(records::load(&app.root)?.panel_zoom == 0 && pos(app.h) == base, "双击缩放手柄未恢复")?;
        }
    }
    writeln!(report, "通过 主窗口缩放手柄命中、取消、85% 切页记忆及双击恢复")?;
    for tab in [1, 2, 0, 7, 4, 5, 8, 6, 3, 9, 1] {
        click(app, Act::Preferences(tab))?;
        assert_ok(pos(app.h) == base && app.theme_rack.is_some() == (tab == 1), "切换设置分类后位置或预览异常")?;
    }
    let preview = app.theme_rack.unwrap();
    app.action(Act::Number(0))?;
    pump(app, 80)?;
    let input = app.search_field.ok_or_else(|| io::Error::other("缺少数值框"))?.0;
    assert_ok(unsafe { IsWindowVisible(preview) != 0 }, "输入挂架参数时预览消失")?;
    app.event(&MSG { hwnd: input, message: WM_KEYDOWN, wParam: 27, ..unsafe { zeroed() } })?;
    pump(app, 80)?;
    // 从参数输入框直接切到其他窗口，不经过主面板，预览也必须收起。
    app.action(Act::Number(0))?;
    pump(app, 90)?;
    let other = window("验收 · 切换焦点", 0)?;
    show(other, true);
    unsafe { SetActiveWindow(other) };
    pump(app, 240)?;
    let (hidden, active) = unsafe { (IsWindowVisible(preview) == 0, GetActiveWindow() == other) };
    unsafe {
        DestroyWindow(other);
        SetActiveWindow(app.h);
    }
    pump(app, 100)?;
    assert_ok(active, "焦点未切换到其他窗口")?;
    assert_ok(hidden, "数值输入框直接失焦后预览仍在前台")?;
    assert_ok(unsafe { IsWindowVisible(preview) != 0 }, "返回数值设置时预览没有恢复")?;
    click(app, Act::Go(Page::Tools))?;
    assert_ok(pos(app.h) == base && app.ui.page == Page::Settings && app.ui.preferences == 1, "返回时挂架页变化")?;
    writeln!(report, "通过 外观与挂架设置进入工具箱、后台刷新、往返激活、关闭和数值编辑的预览显隐")?;
    // 将拖动终点限定在测试桌面的工作区左上角，不移动用户的系统指针。
    let (mx, my) = cursor();
    app.moving = Some((mx - work.x, my - work.y));
    app.down = Some((Act::None, 0, 0, Instant::now()));
    for message in [WM_MOUSEMOVE, WM_LBUTTONUP] {
        app.mouse(&MSG { hwnd: app.h, message, ..unsafe { zeroed() } }, 0, 0)?;
    }
    let edge = pos(app.h);
    assert_ok(edge.x == work.x && edge.y == work.y, "主窗拖动没有在贴边位置停下")?;
    click(app, Act::Go(Page::Themes))?;
    assert_ok(pos(app.h) == edge && app.theme_rack.is_some(), "贴边切换外观移动了主面板")?;
    app.close();
    let saved = records::load(&app.root)?;
    assert_ok(saved.positions.get("panel") == Some(&[edge.x, edge.y]), "拖动后主窗口坐标未保存")?;
    app.open(Page::Search)?;
    assert_ok(pos(app.h) == edge, "重新打开未使用主窗口位置")?;
    app.action(Act::Find)?;
    app.close();
    app.open(Page::Home)?;
    assert_ok(pos(app.h) == edge, "快速搜索覆盖了主窗口位置")?;
    app.close();
    app.s.positions = original;
    app.ui.preferences = old_tab;
    app.save()?;
    writeln!(
        report,
        "通过 八个侧栏页面与十个设置分类切换，窗口保持 {} × {}，贴边预览避让、重开记忆与快速搜索独立",
        base.w, base.h
    )
}

/// 临时资料验证搜索栏、收藏和区间选择，不访问桌面剪贴板。
fn verify_organize(app: &mut App, root: &Path, report: &mut fs::File) -> io::Result<()> {
    let saved = app.s.clone();
    app.open(Page::Texts)?;
    app.action(Act::Select(2))?;
    assert_ok(app.ui.focus == 2, "勾选后 F2 仍指向第 1 条")?;
    unsafe {
        PostThreadMessageW(GetCurrentThreadId(), WM_KEYDOWN, 27, 0);
    }
    app.key(113)?;
    // 当前记录刷新、插入、筛选时，F2 仍应指向原选中项。
    let focused = app.ui.list[2].clone();
    app.s.texts.swap(1, 2);
    app.ui.refresh(&app.s);
    assert_ok(app.ui.list[app.ui.focus] == focused, "刷新后键盘焦点错误")?;
    app.s.texts.swap(1, 2);
    app.ui.refresh(&app.s);
    writeln!(report, "通过 勾选第 3 条后 F2 和文字顺序变化保持编辑对象")?;
    app.action(Act::Query)?;
    let field = app.search_field.unwrap().0;
    unsafe {
        SetWindowTextW(field, w!("信封"));
    }
    app.search_tick()?;
    assert_ok(app.ui.list.len() == 1 && app.ui.list[0].name(&app.s).contains("信封"), "行内搜索没有过滤文字")?;
    app.end_search();
    app.paint()?;
    app.frame.as_ref().unwrap().save(&root.join("实时搜索.png"))?;
    app.open(Page::Images)?;
    settle_thumbs(app)?;
    assert_ok(app.ui.hits.iter().any(|(_, a)| *a == Act::ImageTools), "图片工具入口缺失")?;
    let sources: Vec<_> = app.ui.list.iter().take(2).map(|it| it.path().to_owned()).collect();
    app.start_files(sources.clone(), files::Task::Compare)?;
    let until = Instant::now() + Duration::from_secs(15);
    while app.file_job.is_some() && Instant::now() < until {
        pump(app, 40)?
    }
    assert_ok(app.ui.comparison.is_some(), "双图对比没有打开")?;
    for k in 0..4 {
        app.action(Act::Compare(k))?;
        app.frame.as_ref().unwrap().save(&root.join(format!("对比-{k}.png")))?;
        if k == 2 {
            let area = app.ui.hits.iter().find(|(_, a)| *a == Act::Compare(10)).unwrap().0;
            let mid = area.y + area.h / 2;
            let mouse =
                |app: &mut App, msg, x| app.mouse(&MSG { message: msg, hwnd: app.h, ..unsafe { zeroed() } }, x, mid);
            mouse(app, WM_LBUTTONDOWN, area.x + area.w / 2)?;
            let before = records::fingerprint(app.frame.as_ref().unwrap());
            let steps = if std::env::var_os("CLOTHESRACK_VERIFY_FRAMES").is_some() { 42 } else { 4 };
            for j in 0..steps {
                let t = j as f32 / steps as f32 * std::f32::consts::TAU;
                let x = area.x + (area.w as f32 * (0.5 + t.sin() * 0.43)) as i32;
                mouse(app, WM_MOUSEMOVE, x)?;
                if j == steps / 4 {
                    assert_ok(before != records::fingerprint(app.frame.as_ref().unwrap()), "拖动对比滑块未改变画面")?
                }
                if steps > 4 {
                    app.frame.as_ref().unwrap().save(&root.join(format!("滑动-{j:02}.png")))?
                }
            }
            mouse(app, WM_LBUTTONUP, area.x + area.w / 2)?;
            assert_ok(app.down.is_none(), "滑块松开仍然捕获鼠标")?;
        }
    }
    assert_ok(app.ui.hits.iter().any(|(_, a)| *a == Act::Compare(12)), "没有定位图片差异的入口")?;
    app.action(Act::Compare(12))?;
    app.frame.as_ref().unwrap().save(&root.join("定位差异.png"))?;
    app.action(Act::Compare(6))?;
    app.action(Act::Compare(9))?;
    app.key(27)?;
    assert_ok(app.ui.comparison.is_none() && app.ui.page == Page::Images, "退出对比没有回到篮子")?;
    files::verify_export(root, &sources)?;
    writeln!(report, "通过 双图联动、差异高亮、按 Esc 返回与合成图片离线导出")?;
    let item = app.ui.list[5].clone();
    app.action(Act::Star(5))?;
    assert_ok(app.ui.list[0] == item && records::load(root)?.favorites.contains(&item), "收藏未置顶或持久化")?;
    app.ui.select_item(1, false);
    app.ui.select_item(6, true);
    assert_ok(app.ui.selected.len() == 6 && !app.ui.selected.contains(&0), "区间多选错误")?;
    app.action(Act::Favorites)?;
    assert_ok(app.ui.list == [item.clone()] && app.ui.selected.is_empty(), "只看收藏错误")?;
    app.action(Act::Favorites)?;
    app.ui.selected.extend([0, 1, 2]);
    app.paint()?;
    assert_ok(app.ui.hits.iter().any(|(_, a)| *a == Act::PinSelection), "批量钉图按钮缺失")?;
    app.action(Act::PinSelection)?;
    let until = Instant::now() + Duration::from_secs(10);
    while app.pin_batch.is_some() && Instant::now() < until {
        pump(app, 40)?;
    }
    let positions: std::collections::HashSet<_> = app
        .pins
        .iter()
        .filter(|p| !p.preview && unsafe { IsWindowVisible(p.hwnd) != 0 })
        .map(|p| {
            let r = pos(p.hwnd);
            (r.x, r.y)
        })
        .collect();
    assert_ok(app.pins.len() == 3 && positions.len() == 3, "批量钉图窗口数量或错位错误")?;
    app.arrange_pins(30)?;
    let cells: Vec<_> = app.pins.iter().map(|p| pos(p.hwnd)).collect();
    for (i, cell) in cells.iter().enumerate() {
        assert_ok(
            !cells[..i]
                .iter()
                .any(|a| a.x < cell.x + cell.w && a.x + a.w > cell.x && a.y < cell.y + cell.h && a.y + a.h > cell.y),
            "贴图平铺重叠",
        )?;
    }
    app.arrange_pins(31)?;
    assert_ok(app.pins.iter().all(|p| pos(p.hwnd).x == pos(app.pins[0].hwnd).x), "贴图左对齐失败")?;
    app.arrange_pins(32)?;
    assert_ok(app.pins.iter().all(|p| pos(p.hwnd).y == pos(app.pins[0].hwnd).y), "贴图顶部对齐失败")?;
    app.arrange_pins(34)?;
    let edges = app.pins.iter().map(|p| pos(p.hwnd)).collect::<Vec<_>>();
    assert_ok(edges.iter().all(|p| p.x + p.w == edges[0].x + edges[0].w), "贴图右对齐失败")?;
    app.arrange_pins(35)?;
    let edges = app.pins.iter().map(|p| pos(p.hwnd)).collect::<Vec<_>>();
    assert_ok(edges.iter().all(|p| p.y + p.h == edges[0].y + edges[0].h), "贴图底部对齐失败")?;
    app.arrange_pins(33)?;
    assert_ok(app.pins.iter().all(|p| unsafe { IsWindowVisible(p.hwnd) == 0 }), "一键收纳仍有可见贴图")?;
    app.pins_command(1)?;
    assert_ok(app.pins.iter().all(|p| unsafe { IsWindowVisible(p.hwnd) != 0 }), "显示当前组未找回贴图")?;
    app.open(Page::Pins)?;
    app.action(Act::PinOp(2))?;
    assert_ok(app.ui.chosen_pins.len() == 3 && app.ui.pin_cards.len() == 3, "管理页全选错误")?;
    app.frame.as_ref().unwrap().save(&root.join("贴图管理.png"))?;
    app.action(Act::PinOp(3))?;
    app.pins[0].position_locked = true;
    let original = app.pins[0].scale;
    app.action(Act::PinOp(15))?;
    assert_ok(
        app.pins[0].scale == original && app.pins[1..].iter().all(|p| (p.scale - 0.5).abs() < 0.01),
        "统一缩放未排除锁定贴图",
    )?;
    app.pins[0].position_locked = false;
    app.action(Act::PinOp(9))?;
    app.action(Act::PinOp(8))?;
    assert_ok(
        app.pins.iter().all(|p| p.position_locked && unsafe { IsWindowVisible(p.hwnd) == 0 }),
        "批量锁定和隐藏失败",
    )?;
    app.action(Act::PinOp(4))?;
    assert_ok(
        app.pins.iter().all(|p| !p.position_locked && unsafe { IsWindowVisible(p.hwnd) != 0 }),
        "恢复本组布局失败",
    )?;
    writeln!(report, "通过 贴图管理缩略图、全选、锁定、隐藏和布局还原")?;
    files::verify_archive(app)?;
    writeln!(report, "通过 包含三张贴图和原始图片的迁移包、编号映射与布局回读")?;
    app.pins[1].visible(false);
    let prior_focus = app.s.focus_until;
    app.present_mode()?;
    app.action(Act::Go(Page::Home))?;
    app.event(&MSG { hwnd: app.h, message: WM_TIMER, wParam: LATER, ..unsafe { zeroed() } })?;
    assert_ok(
        app.s.presenting
            && app.ui.page == Page::Hidden
            && app.pins.iter().all(|p| unsafe { IsWindowVisible(p.hwnd) == 0 }),
        "演示中泄露贴图或延时截图",
    )?;
    app.present_mode()?;
    assert_ok(
        !app.s.presenting
            && app.s.focus_until == prior_focus
            && app.pins.iter().enumerate().all(|(i, p)| unsafe { (IsWindowVisible(p.hwnd) != 0) == (i != 1) }),
        "演示后未还原先前状态",
    )?;
    writeln!(report, "通过 演示模式阻止延时截图、隐藏全部贴图并按原状态恢复")?;
    app.pins.clear();
    app.save_pins();
    writeln!(report, "通过 多图等比平铺、左对齐、顶对齐、收纳和恢复")?;
    writeln!(report, "通过 篮子多选生成三个独立、可见且错位的贴图窗口")?;
    app.open(Page::Images)?;
    settle_thumbs(app)?;
    let bad = Item::Image(root.join("missing-230.png").to_string_lossy().into_owned());
    app.ui.list[1] = bad.clone();
    app.ui.selected.extend([0, 1, 2]);
    for _ in 0..2 {
        app.action(Act::PinSelection)?;
        let until = Instant::now() + Duration::from_secs(8);
        while app.pin_batch.is_some() && Instant::now() < until {
            pump(app, 30)?;
        }
        assert_ok(
            app.pins.len() == 2 && app.ui.selected.len() == 1 && app.ui.selected.contains(&1),
            "失败重试重复创建贴图或遗漏后续图片",
        )?;
    }
    app.pins.clear();
    app.save_pins();
    writeln!(report, "通过 批量钉图跳过坏图，失败项保持勾选，重试不重复")?;
    app.s = saved.clone();
    app.close();
    app.s.retention_days = 7;
    let old = app.s.add_text("过期样例".into()).unwrap();
    app.s.texts[0].created = 1;
    let keep = app.s.add_text("收藏样例".into()).unwrap();
    app.s.texts[0].created = 1;
    app.s.favorites.insert(Item::Note(keep.clone()));
    app.save()?;
    app.clean_history()?;
    assert_ok(
        !app.s.texts.iter().any(|n| n.id == old) && app.s.texts.iter().any(|n| n.id == keep),
        "过期清理范围错误",
    )?;
    app.action(Act::Undo)?;
    assert_ok(app.s.texts.iter().any(|n| n.id == old), "清理无法撤销")?;
    app.s = saved.clone();
    app.save()?;
    app.timer(CLEAN, 0);
    for n in 0..30 {
        let url = format!("https://example.org/{n}");
        let label = ["资料库", "日历", "设计稿", "文档", "书签", "清单", "主页"][n % 7];
        app.s.labels.insert(url.clone(), format!("{label} {n}"));
        app.s.rack_mut().rods[0].items.push(Item::Link(url));
    }
    app.open(Page::Rack)?;
    app.slide = None;
    app.ui.offset = 520;
    app.paint()?;
    app.frame.as_ref().unwrap().save(&root.join("多挂件滚动.png"))?;
    app.action(Act::Row(1))?;
    assert_ok(app.ui.offset == 0, "不同杆共享偏移")?;
    app.action(Act::Row(0))?;
    assert_ok(app.ui.offset == 520, "切回原杆丢失偏移")?;
    app.s.rack_mut().basket_target = Some(1);
    app.s.rack_mut().rods[0].pull_locked = true;
    let state = app.s.clone();
    let row_event =
        |app: &mut App, message, x, y| app.mouse(&MSG { hwnd: app.h, message, ..unsafe { zeroed() } }, x, y);
    let y = model::height(app.s.theme, 0, 0.5, 0.5, 0., app.s.spacing()) as i32;
    let center = (app.area.w as f32 / app.dpi / 2.) as i32;
    row_event(app, WM_LBUTTONDOWN, center, y)?;
    assert_ok(!app.pulling, "已锁定杆仍在下拉")?;
    row_event(app, WM_LBUTTONUP, center, y + 202)?;
    let target_y = 15 + 2 * app.s.rod_gap;
    row_event(app, WM_LBUTTONDOWN, 45, 15)?;
    row_event(app, WM_MOUSEMOVE, 45, target_y)?;
    app.key(27)?;
    assert_ok(app.s == state && app.ui.row_drag.is_none() && app.down.is_none(), "取消排序修改了杆顺序")?;
    row_event(app, WM_LBUTTONDOWN, 45, 15)?;
    row_event(app, WM_MOUSEMOVE, 45, target_y)?;
    row_event(app, WM_LBUTTONUP, 45, target_y)?;
    let rack = app.s.rack();
    assert_ok(
        rack.rods[2] == state.rack().rods[0]
            && rack.default == 2
            && rack.basket_target == Some(0)
            && app.ui.offset == 520,
        "拖动排序丢失杆状态",
    )?;
    assert_ok(records::load(root)?.rack() == rack, "挂杆顺序、保护或默认目标未保存")?;
    app.move_row(2, 0)?;
    assert_ok(app.s == state, "恢复排序后状态不匹配")?;
    app.s.rack_mut().rods[0].pull_locked = false;
    writeln!(report, "通过 下拉清空保护、拖动杆名排序、Esc 取消、默认杆及篮子目标和浏览位置跟随")?;

    app.action(Act::Newest)?;
    assert_ok(app.ui.row == 0 && app.ui.offset == 0, "最新截图没有进入视野")?;
    app.close();
    app.s = saved;
    app.save()?;
    writeln!(report, "通过 自动清理保留收藏、撤销、分杆浏览位置和返回最新截图")?;
    app.open(Page::Rack)?;
    app.timer(PULSE, 0);
    app.slide = None;
    let first = app.s.rack().rods[0].items[0].clone();
    let second = app.s.rack().rods[0].items[1].clone();
    // 先走真实窗口的悬停定时器，再检查快速切换时过期解码的丢弃。
    app.paint()?;
    let card = app.ui.hits.iter().find(|(r, a)| *a == Act::Card(0, 0) && r.h > 0).unwrap().0;
    let old = app.s.hover;
    app.s.hover = State::default().hover;
    app.mouse(
        &MSG { hwnd: app.h, message: WM_MOUSEMOVE, ..unsafe { zeroed() } },
        card.x + card.w / 2,
        card.y + card.h / 2,
    )?;
    let until = Instant::now() + Duration::from_secs(6);
    while app.pins.is_empty() && Instant::now() < until {
        pump(app, 40)?;
    }
    assert_ok(
        app.pins
            .iter()
            .any(|p| p.preview && p.item.as_ref() == Some(&first) && unsafe { IsWindowVisible(p.hwnd) != 0 }),
        "新装默认的挂架悬停大图未显示",
    )?;
    app.pins.clear();
    app.s.hover = old;
    writeln!(report, "通过 新装默认悬停显示中心大图和缩略图命中")?;
    app.preview_image(bad)?;
    app.preview_image(first.clone())?;
    let wait = Instant::now() + Duration::from_secs(8);
    while app.preview_task.is_some() && Instant::now() < wait {
        pump(app, 20)?;
    }
    assert_ok(app.pins.iter().any(|p| p.preview && p.item.as_ref() == Some(&first)), "坏图阻塞了正常图片悬停")?;
    writeln!(report, "通过 损坏图片后立即悬停正常图，正常图可见")?;
    app.pins.clear();
    app.preview_image(first.clone())?;
    app.preview_image(second.clone())?;
    let until = Instant::now() + Duration::from_secs(8);
    while app.preview_task.is_some() && Instant::now() < until {
        pump(app, 20)?;
    }
    assert_ok(
        app.pins.len() == 1 && app.pins[0].preview && app.pins[0].item.as_ref() == Some(&second),
        "过期解码覆盖最新预览",
    )?;
    app.pins[0].idle_tools(true)?;
    assert_ok(app.pins[0].hits.is_empty(), "贴图工具栏未收起")?;
    app.pins[0].idle_tools(false)?;
    assert_ok(!app.pins[0].hits.is_empty(), "贴图工具栏未恢复")?;
    app.cycle_preview(0, false)?;
    while app.preview_task.is_some() && Instant::now() < until {
        pump(app, 20)?;
    }
    assert_ok(app.pins.len() == 1 && app.pins[0].item.as_ref() == Some(&first), "预览滚轮切换错误")?;
    let path = root.join("preview-large.png");
    let mut large = Canvas::new(5500, 600)?;
    large.clear(0xff763531);
    large.data()[5111] = 0xffab3123;
    large.save(&path)?;
    app.preview_image(Item::Image(path.to_string_lossy().into_owned()))?;
    let until = Instant::now() + Duration::from_secs(10);
    while app.preview_task.is_some() && Instant::now() < until {
        pump(app, 25)?
    }
    let preview = app.pins[0].img.w;
    assert_ok(preview <= 4800 && app.pins[0].pending_size.is_some(), "大图预览未缩小")?;
    let win = app.pins[0].hwnd;
    let scale = app.pins[0].scale;
    app.event(&MSG { hwnd: win, message: WM_MOUSEWHEEL, wParam: 120 << 16, ..unsafe { zeroed() } })?;
    assert_ok(app.pins[0].preview && app.pins[0].scale > scale, "滚轮放大意外固定了临时预览")?;
    let area = app.pins[0].image_area();
    let inside = (area.x + area.w / 2) | ((area.y + area.h / 2) << 16);
    for message in [WM_LBUTTONDOWN, WM_LBUTTONUP, WM_LBUTTONDBLCLK, WM_LBUTTONUP] {
        app.event(&MSG { hwnd: win, message, lParam: inside as isize, ..unsafe { zeroed() } })?;
    }
    assert_ok(app.file_job.is_some(), "双击没有异步请求原图")?;
    plus::files_ready(app)?;
    assert_ok(
        app.pins[0].preview && app.pins[0].img.w == 5500 && (app.pins[0].scale - 1.).abs() < 0.001,
        "原始尺寸查看错误",
    )?;
    app.pins.clear();
    app.preview_image(Item::Image(path.to_string_lossy().into_owned()))?;
    let until = Instant::now() + Duration::from_secs(10);
    while app.preview_task.is_some() && Instant::now() < until {
        pump(app, 25)?
    }
    writeln!(report, "通过 大图预览滚轮缩放和双击 1:1，不改变临时预览身份")?;
    let pin = &app.pins[0];
    let hwnd = pin.hwnd;
    let b = pin.hits.iter().find(|(_, a)| *a == Act::Lock).ok_or_else(|| io::Error::other("大图固定按钮缺失"))?.0;
    for message in [WM_LBUTTONDOWN, WM_LBUTTONUP] {
        app.event(&MSG {
            hwnd,
            message,
            lParam: ((b.x + b.w / 2) | ((b.y + b.h / 2) << 16)) as isize,
            ..unsafe { zeroed() }
        })?;
        if message == WM_LBUTTONDOWN {
            assert_ok(app.pins[0].pending_size.is_some(), "仅按下按钮就阻塞读取原图")?
        }
    }
    assert_ok(app.file_job.is_some(), "没有后台解码固定大图")?;
    plus::files_ready(app)?;
    assert_ok(
        !app.pins[0].preview && app.pins[0].pending_size.is_none() && app.pins[0].img.pixels() == large.pixels(),
        "固定预览使用了低清图",
    )?;
    app.pin_action(0, Act::Destroy)?;
    writeln!(report, "通过 5500 像素大图预览宽 {preview}，固定后与原图逐像素相同")?;
    app.close();
    let img = Canvas::load(first.path(), 512)?;
    app.show_shot(&img, first.path(), Some(&root.join("截图完成.png")))?;
    let h = app.shot.as_ref().unwrap().hwnd;
    let card = app.shot.as_ref().unwrap();
    assert_ok(
        unsafe { IsWindowVisible(h) != 0 }
            && [Act::Pin, Act::Edit, Act::Ocr, Act::SendTool, Act::More]
                .iter()
                .all(|a| card.hits.iter().any(|(_, b)| a == b)),
        "截图卡片默认动作缺失",
    )?;
    let k = pos(h).w as f32 / 308.;
    let xy = (270. * k) as i32 | (((166. * k) as i32) << 16);
    app.event(&MSG { hwnd: h, message: WM_MOUSEMOVE, lParam: xy as isize, ..unsafe { zeroed() } })?;
    let card = app.shot.as_mut().unwrap();
    assert_ok(shot::ACTIONS.iter().all(|(a, _)| card.hits.iter().any(|(_, b)| a == b)), "悬停没有展开完整操作")?;
    for (i, &(b, a)) in card.hits.iter().enumerate() {
        assert_ok(b.x >= 0 && b.x + b.w <= 308 && b.y >= 0, "卡片控件越界")?;
        assert_ok(
            !card.hits[..i].iter().any(|(r, other)| *other != a && r.hit(b.x + b.w / 2, b.y + b.h / 2)),
            "卡片展开时操作遮挡",
        )?;
    }
    card.draw(&app.s, Some(&root.join("截图卡片展开.png")))?;
    let mut config = app.s.clone();
    config.shot_actions = [7, 8, 6];
    card.draw(&config, Some(&root.join("截图卡片翻译脱敏.png")))?;
    assert_ok(
        [Act::Translate, Act::Review, Act::Table].iter().all(|a| card.hits.iter().any(|(r, b)| a == b && r.w == 43)),
        "自定义操作卡未命中",
    )?;
    card.draw(&app.s, None)?;
    app.event(&MSG { hwnd: h, message: WM_MOUSEMOVE, ..unsafe { zeroed() } })?;
    assert_ok(app.shot_until.is_none(), "截图卡片悬停没有暂停")?;
    app.event(&MSG { hwnd: app.h, message: WM_TIMER, wParam: SHOT, ..unsafe { zeroed() } })?;
    assert_ok(app.shot.is_some(), "已入队定时消息关闭悬停卡片")?;
    app.event(&MSG { hwnd: h, message: windows_sys::Win32::UI::Controls::WM_MOUSELEAVE, ..unsafe { zeroed() } })?;
    assert_ok(app.shot_until.is_some_and(|t| t > Instant::now()), "离开卡片未开始倒计时")?;
    app.shot_until = Some(Instant::now());
    app.event(&MSG { hwnd: app.h, message: WM_TIMER, wParam: SHOT, ..unsafe { zeroed() } })?;
    writeln!(report, "通过 截图卡片悬停暂停、过期计时忽略、移出后关闭")?;
    assert_ok(unsafe { IsWindow(h) } == 0, "截图预览残留")?;
    let previous = (app.s.shot_seconds, app.s.shot_outside);
    app.s.shot_seconds = 1;
    app.s.shot_outside = true;
    app.show_shot(&img, first.path(), None)?;
    let h = app.shot.as_ref().unwrap().hwnd;
    // 不构造伪造设备句柄，也不操作真实桌面。验收事件路由和窗口队列，保证快速点击不依赖轮询。
    assert_ok(!app.event(&MSG { hwnd: h, message: WM_INPUT, ..unsafe { zeroed() } })?, "通知截断原始鼠标消息")?;
    app.event(&MSG { hwnd: h, message: WM_MOUSEMOVE, ..unsafe { zeroed() } })?;
    app.timer(PULSE, 0);
    assert_ok(unsafe { PostMessageW(h, OUTSIDE_SHOT, 0, 0) != 0 }, "外部点击消息入队失败")?;
    pump(app, 75)?;
    assert_ok(app.shot.is_none() && !app.shot_listening && unsafe { IsWindow(h) } == 0, "卡片悬停时外部点击未释放")?;
    writeln!(report, "通过 原始鼠标消息转发、停用轮询后队列短点击及通知窗口销毁")?;
    app.s.shot_outside = false;
    for round in 0..3 {
        app.show_shot(&img, first.path(), None)?;
        let h = app.shot.as_ref().unwrap().hwnd;
        app.event(&MSG { hwnd: h, message: OUTSIDE_SHOT, ..unsafe { zeroed() } })?;
        assert_ok(
            app.shot.is_some() && app.shot_until.is_some_and(|t| t <= Instant::now() + Duration::from_secs(1)),
            "通知配置未应用",
        )?;
        app.event(&MSG { hwnd: h, message: windows_sys::Win32::UI::Controls::WM_MOUSELEAVE, ..unsafe { zeroed() } })?;
        if round == 1 {
            app.timer(SHOT, 0);
            app.timer(PULSE, 0)
        }
        if round == 2 {
            for _ in 0..240 {
                unsafe {
                    PostMessageW(app.h, WM_NULL, 0, 0);
                }
            }
        }
        pump(app, 1220)?;
        writeln!(
            report,
            "卡片计时复核 剩余毫秒={:?} 指针位于卡片内={}",
            app.shot_until.map(|t| t.saturating_duration_since(Instant::now()).as_millis()),
            app.shot.as_ref().is_some_and(|card| {
                let h = &card.hwnd;
                let (x, y) = cursor();
                pos(*h).hit(x, y)
            })
        )?;
        assert_ok(app.shot.is_none(), "1 秒到时未关闭")?;
    }
    (app.s.shot_seconds, app.s.shot_outside) = previous;
    writeln!(report, "通过 截图通知外部点击、停留时长、悬停移开与资源回收")?;
    writeln!(
        report,
        "通过 行内中文搜索、收藏置顶与筛选、Shift 区间多选、预览过期结果保护、滚轮换图、操作栏显隐和截图操作卡"
    )
}
fn resources() -> io::Result<[u32; 3]> {
    unsafe {
        let proc = GetCurrentProcess();
        let mut handles = 0;
        if GetProcessHandleCount(proc, &mut handles) == 0 {
            return Err(io::Error::last_os_error());
        }
        let gdi = GetGuiResources(proc, GR_GDIOBJECTS);
        let user = GetGuiResources(proc, GR_USEROBJECTS);
        assert_ok(gdi > 0 && user > 0, "图形资源采样失败")?;
        Ok([gdi, user, handles])
    }
}
/// 在隔离桌面反复创建和销毁贴图窗口，系统第一次加载字体等资源计入预热。
fn stability(app: &mut App, report: &mut fs::File) -> io::Result<()> {
    let start = Instant::now();
    let mut baseline = [0; 3];
    let mut committed = 0;
    for n in 1..=216 {
        app.open([Page::Images, Page::Settings, Page::Home, Page::Texts][n % 4])?;
        app.timer(PULSE, 0);
        settle_thumbs(app)?;
        app.s.theme = n % MATERIALS.len();
        app.open(Page::Rack)?;
        app.timer(PULSE, 0);
        app.slide = None;
        settle_thumbs(app)?;
        let x = 211;
        let y = model::height(app.s.theme, 0, x as f32 * app.dpi / app.area.w as f32, 0.5, 0., app.s.spacing()) as i32;
        let mouse = |app: &mut App, message, y| app.mouse(&MSG { hwnd: app.h, message, ..unsafe { zeroed() } }, x, y);
        mouse(app, WM_LBUTTONDOWN, y)?;
        assert_ok(app.pulling, "未命中下拉区域")?;
        let before = app.frame_at;
        for offset in 1..=240 {
            mouse(app, WM_MOUSEMOVE, y + offset)?;
        }
        assert_ok(app.frame_pending && app.frame_at == before, "密集鼠标事件重置了帧时钟")?;
        pump(app, 44)?;
        assert_ok(app.frame_at > before && app.ui.pull > 0., "拖动时未提交画面")?;
        mouse(app, WM_MOUSEMOVE, y + 6)?;
        mouse(app, WM_LBUTTONUP, y + 6)?;
        pump(app, 650)?;
        assert_ok(
            !app.frame_pending && app.release.is_none() && app.ui.pull == 0.,
            &format!(
                "回弹后仍有动画 轮次={n} 材质={} 剩余位移={} 请求={} 正在回弹={}",
                app.s.theme,
                app.ui.pull,
                app.frame_pending,
                app.release.is_some()
            ),
        )?;
        assert_ok(app.s.images.len() == 9 && app.s.rack().rods[0].items.len() == 3, "拖回后挂件丢失")?;
        app.pin_item(Item::Image(app.s.images[0].clone()), true)?;
        assert_ok(app.pins.len() == 1, "预览贴图数量异常")?;
        app.close();
        assert_ok(app.pins.is_empty() && app.frame.is_none() && !app.frame_pending, "残留窗口或帧请求")?;
        if n == 16 || n % 40 == 16 {
            let values = resources()?;
            let (ws, private) = memory();
            writeln!(report, "第 {n} 轮 GDI、USER、进程句柄 {values:?}，工作集 {ws} KiB，私有提交 {private} KiB")?;
            if n == 16 {
                baseline = values;
                committed = private
            } else {
                assert_ok(values.iter().zip(baseline).all(|(v, b)| *v <= b + 5), "图形对象或进程句柄持续增长")?;
                assert_ok(private <= committed + 16384, "私有提交增长超过 16 MiB")?;
            }
        }
    }
    writeln!(
        report,
        "通过 16 轮预热和 200 轮全套材质切换、窗口开合、下拉拖回、回弹停帧、预览销毁，共用时 {:.1} 秒",
        start.elapsed().as_secs_f64()
    )
}

/// 只对合成图片操作。走窗口实际按键及保存路径，不采集屏幕、触发全局快捷键或写剪贴板。
fn parity(app: &mut App, root: &Path, item: &Item, report: &mut fs::File) -> io::Result<()> {
    let plain = root.join("示例原件.png");
    fs::copy(item.path(), &plain)?;
    let original = fs::read(&plain)?;
    let plain = plain.to_string_lossy().into_owned();
    let source = Item::Image(plain.clone());
    app.s.collect(plain.clone(), false, false);
    app.s.positions.insert("panel".into(), [700_000, 700_000]);
    app.open(Page::Images)?;
    let area = screen(app.area.x, app.area.y, true).0;
    assert_ok(area.hit(app.area.x, app.area.y), "窗口未回到可见区域")?;
    app.ui.target = 2;
    app.ui.days = 2;
    app.ui.filter = 2;
    app.ui.pending = true;
    app.ui.refresh(&app.s);
    app.paint()?;
    settle_dates(app)?;
    assert_ok(app.ui.list == [source.clone()], "手动图片筛选出错")?;
    app.close();
    app.open(Page::Images)?;
    assert_ok((app.ui.target, app.ui.days, app.ui.filter, app.ui.pending) == (2, 2, 2, true), "目标杆和筛选未恢复")?;
    settle_dates(app)?;
    app.ui.query = "示例".into();
    app.ui.refresh(&app.s);
    app.action(Act::SelectAll)?;
    assert_ok(
        !app.ui.hits.iter().any(|(_, a)| *a == Act::Delete) && app.ui.hits.iter().any(|(_, a)| *a == Act::Forget),
        "外部原图不应开放回收",
    )?;
    let before = app.ui.selected.clone();
    for kind in [WM_DPICHANGED, WM_DISPLAYCHANGE] {
        app.event(&MSG { hwnd: app.h, message: CHANGE, wParam: kind as usize, ..unsafe { zeroed() } })?;
        assert_ok(
            app.ui.query == "示例" && app.ui.selected == before && before.len() == 1 && app.ui.target == 2,
            "显示变化重置了页面状态",
        )?;
    }
    app.ui.query.clear();
    app.action(Act::Hang)?;
    assert_ok(app.ui.list.is_empty() && app.s.rack().locate(&source).is_some_and(|p| p.0 == 2), "待挂列表错误")?;
    app.ui.filter = 1;
    app.ui.pending = false;
    app.ui.refresh(&app.s);
    assert_ok(app.ui.list.len() == 9 && !app.ui.list.contains(&source), "截图来源筛选出错")?;
    app.ui.filter = 0;
    app.ui.refresh(&app.s);
    let first_item = app.ui.list[0].clone();
    app.s.labels.insert(first_item.path().to_owned(), "进度报告".into());
    app.ui.query = "进度报告".into();
    app.ui.refresh(&app.s);
    assert_ok(app.ui.list == [first_item.clone()], "无法通过别名搜索原图")?;
    app.action(Act::ClearFilters)?;
    app.ui.selected.insert(0);
    for mode in [0, 3, 2] {
        app.set_basket_view(mode)?;
        settle_thumbs(app)?;
        assert_ok(
            app.ui.selected.contains(&0) && app.ui.list[0] == first_item && app.ui.page_size == desk::VIEW_SIZES[mode],
            "切换视图改变已选项目",
        )?;
        app.frame.as_ref().unwrap().save(&root.join(format!("篮子视图-{mode}.png")))?;
    }
    app.ui.selected.clear();
    app.ui.scroll_list(1, 3);
    app.paint()?;
    assert_ok(
        app.ui.visible_start() == 3
            && app.ui.hits.iter().any(|(_, a)| *a == Act::Entry(3))
            && !app.ui.hits.iter().any(|(_, a)| *a == Act::Entry(2)),
        "逐行浏览命中失效",
    )?;
    app.ui.scroll_list(-1, 3);
    app.key(39)?;
    app.key(40)?;
    app.key(40)?;
    assert_ok(app.ui.focus == 7 && app.ui.visible_start() == 3, "网格方向键未逐行滚动")?;
    app.key(32)?;
    assert_ok(app.ui.selected.contains(&7), "空格未勾选当前图片")?;
    app.key(32)?;
    app.ui.scroll_list(-1, 3);
    app.remember_window();
    assert_ok(records::load(root)?.basket_view == 2 && !app.ui.view_changed, "浏览结束后视图未保存")?;
    let bar = app.ui.scroll_thumb(3);
    let drag = |app: &mut App, msg, y| app.mouse(&MSG { hwnd: app.h, message: msg, ..unsafe { zeroed() } }, bar.x, y);
    drag(app, WM_LBUTTONDOWN, bar.y + bar.h - 8)?;
    assert_ok(app.ui.visible_start() == 0, "按住滚动条时视图跳动")?;
    drag(app, WM_MOUSEMOVE, 455)?;
    drag(app, WM_LBUTTONUP, 455)?;
    assert_ok(app.ui.visible_start() == 6 && app.down.is_none(), "拖至底部未完整显示最后一行或捕获未释放")?;
    drag(app, WM_LBUTTONDOWN, 151)?;
    drag(app, WM_LBUTTONUP, 151)?;
    assert_ok(app.ui.visible_start() == 0, "滚动条未返回顶部")?;
    writeln!(report, "通过 图片别名、四种视图、逐行浏览、网格方向键和空格选择、命中和合并写盘")?;
    app.action(Act::SelectPage)?;
    assert_ok(app.ui.selected.len() == 6, "本页全选跨页")?;
    app.action(Act::Next)?;
    app.action(Act::SelectPage)?;
    let start = app.ui.visible_start();
    app.ui.scroll_list(1, 3);
    assert_ok(start == app.ui.visible_start(), "末页下滚反向跳动")?;
    assert_ok(app.ui.selected.len() == 10, "跨页保留选择失败")?;
    app.action(Act::SelectPage)?;
    assert_ok(app.ui.selected.len() == 6, "取消本页影响其他页")?;
    app.ui.index = 0;
    app.set_basket_view(1)?;
    app.action(Act::SelectAll)?;
    assert_ok(app.ui.selected.len() == 10, "全选结果数量错误")?;
    assert_ok(app.ui.hits.iter().any(|(_, a)| *a == Act::Delete), "包含本机截图时缺少回收入口")?;
    writeln!(report, "通过 首页快捷键、设置分类开关映射、空选与单页禁用、手动图片和混合选择回收入口")?;
    settle_thumbs(app)?;
    app.frame.as_ref().unwrap().save(&root.join("批量选择.png"))?;
    app.close();
    writeln!(report, "通过 篮子来源、异步日期和待挂筛选，显示变化保留查询与勾选，窗口越界回退，记住目标杆、本页全选、跨页保留和全选挂载")?;

    assert_ok(app.s.rack_mut().group_name(1, "设计校对"), "贴图组新建失败")?;
    app.select_group(1)?;
    app.pin_item(source.clone(), false)?;
    plus::files_ready(app)?;
    let hwnd = app.pins[0].hwnd;
    let visible = || unsafe { IsWindowVisible(hwnd) != 0 };
    app.pin_action(0, Act::Hide)?;
    assert_ok(!visible(), "隐藏贴图失败")?;
    app.pins_command(1)?;
    assert_ok(visible(), "找回隐藏贴图失败")?;
    app.select_group(0)?;
    assert_ok(!visible(), "跨组显示了贴图")?;
    app.select_group(1)?;
    assert_ok(visible(), "切回原组未恢复")?;
    app.pin_action(0, Act::Close)?;
    app.select_group(0)?;
    app.pins_command(5)?;
    // 默认组在上一段旋转测试中也关闭过一张，两条恢复记录相互独立。
    assert_ok(
        app.pins.len() == 1
            && app.pins[0].group == 0
            && app.pins[0].hwnd != hwnd
            && app.pins[0].img.w == 400
            && !visible(),
        "默认组没有恢复自己的旋转贴图",
    )?;
    app.pin_action(0, Act::Destroy)?;
    app.select_group(1)?;
    app.pins_command(5)?;
    assert_ok(app.pins.len() == 1 && visible(), "未恢复最近关闭的贴图")?;
    let mut second = Scene::new("独立场景".into());
    second.id = app.s.rack().id + 1;
    second.place(source.clone(), 0, 0);
    app.s.scenes.push(second);
    app.action(Act::Scene(1))?;
    assert_ok(!visible() && app.group == 0, "跨场景显示了贴图")?;
    app.action(Act::Scene(0))?;
    assert_ok(visible() && app.group == 1, "未恢复当前场景贴图组")?;
    app.pin_action(0, Act::LockPosition)?;
    let pin = &mut app.pins[0];
    let old = pos(pin.hwnd);
    for (message, key) in [(WM_KEYDOWN, 39), (WM_LBUTTONDOWN, 0)] {
        pin.action(&MSG { hwnd: pin.hwnd, message, wParam: key, ..unsafe { zeroed() } }, old.w / 2, old.h / 2);
    }
    assert_ok(pos(pin.hwnd) == old && pin.drag.is_none(), "锁定贴图仍能移动")?;
    app.save_pins();
    let (group, pins) = pin::restore(root, &records::load(root)?, &mut Vec::new())?;
    assert_ok(group == 1 && pins.len() == 1 && pins[0].group == 1, "重启恢复贴图组失败")?;
    assert_ok(pins[0].position_locked, "贴图位置锁定未恢复")?;
    drop(pins);
    app.pin_action(0, Act::LockPosition)?;
    writeln!(report, "通过 贴图锁定、鼠标和方向键保护、重启状态以及解锁")?;
    // 临时破坏一份测试快照，确认其余贴图保存后仍可恢复原图。
    let path = root.join("Pins").join(format!("{}.png", app.pins[0].snapshot.unwrap()));
    let bytes = fs::read(&path)?;
    fs::write(&path, b"invalid png")?;
    let mut deferred = vec![];
    let (_, mut partial) = pin::restore(root, &app.s, &mut deferred)?;
    assert_ok(partial.is_empty() && deferred.len() == 1, "损坏贴图被丢弃")?;
    pin::persist(root, &mut partial, app.group, &deferred)?;
    assert_ok(path.is_file(), "未恢复的快照被误清理")?;
    fs::write(&path, bytes)?;
    let (_, recovered) = pin::restore(root, &app.s, &mut Vec::new())?;
    assert_ok(recovered.len() == 1 && recovered[0].img.pixels() == app.pins[0].img.pixels(), "恢复贴图索引失效")?;
    drop(recovered);
    writeln!(report, "通过 贴图解码失败后保留快照及索引，恢复原文件后逐像素一致")?;
    app.pin_action(0, Act::Destroy)?;
    app.pins_command(5)?;
    assert_ok(app.pins.is_empty(), "销毁的贴图再次出现")?;
    app.save_pins();
    app.close();
    writeln!(report, "通过 贴图新建组、隐藏、恢复、跨组和跨场景隔离、最近关闭、重载和销毁")?;

    let (a, _) = monitor(false);
    let mut screen_image = Canvas::new(a.w, a.h)?;
    screen_image.clear(WHITE);
    app.edit(screen_image, false)?;
    app.capture_display = "模拟屏 B".into();
    app.s.last_regions.insert("模拟屏 A".into(), [0, 0, 120, 60]);
    app.s.last_regions.insert("模拟屏 B".into(), [64, 64, 320, 180]);
    app.key(9)?;
    // 在独立桌面创建真实子控件，不把用户打开的窗口作为识别对象。
    let child = unsafe {
        CreateWindowExW(
            0,
            w!("BUTTON"),
            w!("测试按钮"),
            WS_CHILD | WS_VISIBLE,
            28,
            36,
            126,
            41,
            app.h,
            null_mut(),
            null_mut(),
            null(),
        )
    };
    assert_ok(!child.is_null(), "无法创建测试控件")?;
    let expected = pos(child).shifted(-a.x, -a.y);
    let ed = app.ed.as_mut().unwrap();
    ed.screen = a;
    ed.parents.push(app.h);
    ed.candidates.push(ed.bounds());
    let point = (expected.x + 10, expected.y + 10);
    let handle = app.h as usize;
    let bounds = ed.bounds();
    // 独立线程访问原生按钮，窗口线程继续派发 COM 回调。
    let probe = std::thread::spawn(move || accessible_regions(handle, a, point, bounds));
    let deadline = Instant::now() + Duration::from_secs(4);
    while !probe.is_finished() && Instant::now() < deadline {
        pump(app, 10)?;
    }
    assert_ok(probe.is_finished(), "原生控件识别超时")?;
    let regions = probe.join().map_err(|_| io::Error::other("原生识别线程异常"))?;
    assert_ok(
        regions.iter().any(|r| r.hit(point.0, point.1) && r.w <= expected.w && r.h <= expected.h),
        "辅助功能未返回测试按钮",
    )?;
    writeln!(report, "通过 原生辅助功能异步获取控件边界")?;
    let ed = app.ed.as_mut().unwrap();
    ed.begin(point, String::new());
    ed.end(point);
    unsafe {
        DestroyWindow(child);
    }
    assert_ok(ed.area == expected, "未选中原生子控件")?;
    // 让一个带滚动条的客户区包含小按钮，普通控件和长图模式应吸附到不同层级。
    unsafe {
        let pane = CreateWindowExW(
            0,
            w!("STATIC"),
            null(),
            WS_CHILD | WS_VISIBLE | WS_VSCROLL,
            41,
            61,
            350,
            251,
            app.h,
            null_mut(),
            null_mut(),
            null(),
        );
        assert_ok(!pane.is_null(), "无法创建滚动测试窗口")?;
        let nested = CreateWindowExW(
            0,
            w!("BUTTON"),
            w!("行内按钮"),
            WS_CHILD | WS_VISIBLE,
            11,
            15,
            115,
            33,
            pane,
            null_mut(),
            null_mut(),
            null(),
        );
        assert_ok(!nested.is_null(), "无法创建滚动区按钮")?;
        let mut client: RECT = zeroed();
        GetClientRect(pane, &mut client);
        let mut origin = POINT { x: 0, y: 0 };
        ClientToScreen(pane, &mut origin);
        let view = rect(origin.x - a.x, origin.y - a.y, client.right, client.bottom);
        let child = pos(nested).shifted(-a.x, -a.y);
        let p = (child.x + 10, child.y + 10);
        let normal = child_bounds(app.h, a, p, ed.bounds(), false);
        let scrolling = child_bounds(app.h, a, p, ed.bounds(), true);
        DestroyWindow(pane);
        assert_ok(normal == child && scrolling == view && scrolling.w < 350, "滚动区未排除按钮和滚动条")?;
    }
    writeln!(report, "通过 原生滚动容器优先、忽略内层按钮、排除滚动条和控件模式精确选择")?;
    app.key(82)?;
    let ed = app.ed.as_mut().unwrap();
    assert_ok(ed.elements && ed.area == rect(64, 64, 320, 180), "识别开关或按屏恢复区域失败")?;
    let mut pointer = Canvas::new(8, 8)?;
    pointer.clear(0xff163654);
    ed.pointer_image = Some((rect(80, 80, 8, 8), pointer));
    app.key(192)?;
    let out = app.ed.as_ref().unwrap().export()?;
    assert_ok(out.pixels()[20 * 320 + 20] == 0xff163654, "指针没有进入导出图")?;
    app.key(188)?;
    app.key(188)?;
    assert_ok(app.history.as_ref().is_some_and(|(_, i)| *i == 1), "历史翻页失败")?;
    app.edit_action(Act::Scroll)?;
    assert_ok(app.long.is_none() && app.ed.as_ref().unwrap().flash.contains("长截图"), "历史图片开启了长截图")?;
    app.key(190)?;
    app.key(190)?;
    let ed = app.ed.as_mut().unwrap();
    assert_ok(
        app.history.is_none() && ed.show_pointer && ed.area == rect(64, 64, 320, 180),
        "返回截图时选区或指针丢失",
    )?;
    ed.transform(8, 0, 0)?;
    assert_ok(ed.region() == Some([64, 64, 320, 180]), "滤镜丢失原始截图坐标")?;
    app.close();
    writeln!(
        report,
        "通过 按屏恢复选区、原生按钮识别、指针合成、截图历史前进和返回、历史禁用长图、调色后保留截图来源"
    )?;

    let location = app.s.rack().locate(&source);
    app.s.rack_mut().locked.push(source.clone());
    app.save()?;
    app.edit(Canvas::load(&plain, 32768)?, true)?;
    app.edit_file = Some(plain.clone());
    let ed = app.ed.as_mut().unwrap();
    ed.file_mode = true;
    let r = ed.area;
    ed.choose(1);
    ed.begin((r.x + 20, r.y + 80), String::new());
    ed.end((r.x + 465, r.y + 123));
    ed.choose(11);
    for p in [(r.x + 340, r.y + 168), (r.x + 504, r.y + 168), (r.x + 530, r.y + 140)] {
        ed.begin(p, String::new());
        ed.end(p)
    }
    ed.finish_line();
    ed.choose(7);
    ed.begin((r.x + 480, r.y + 96), "核对数据".into());
    ed.choose(0);
    app.paint()?;
    assert_ok(
        [Act::Edit, Act::Tool(11), Act::RotateText, Act::Delete]
            .iter()
            .all(|a| app.ui.hits.iter().any(|(_, hit)| hit == a)),
        "选中文字没有显示编辑入口",
    )?;
    app.frame.as_ref().unwrap().save(&root.join("编辑文字.png"))?;
    app.ed.as_mut().unwrap().deselect();
    app.paint()?;
    app.frame.as_ref().unwrap().save(&root.join("图片编辑.png"))?;
    let before = app.ed.as_ref().unwrap().export()?;
    app.edit_action(Act::Tool(1))?;
    let track = app.ui.hits.iter().find(|(_, act)| *act == Act::Slider).unwrap().0;
    for (msg, part) in [(WM_LBUTTONDOWN, 50), (WM_MOUSEMOVE, 23), (WM_LBUTTONUP, 38)] {
        let m = MSG { hwnd: app.h, message: msg, ..unsafe { zeroed() } };
        app.mouse(&m, track.x + track.w * part / 100, track.y + 10)?
    }
    app.frame.as_ref().unwrap().save(&root.join("调色预览.png"))?;
    assert_ok(app.ed.as_ref().unwrap().export()?.pixels() == before.pixels(), "预览改写了原图")?;
    app.key(27)?;
    assert_ok(
        app.ed.as_ref().is_some_and(|e| !e.previewing())
            && app.ed.as_ref().unwrap().export()?.pixels() == before.pixels(),
        "取消调色丢失原图",
    )?;
    app.edit_action(Act::Tool(2))?;
    app.edit_action(Act::Effect(9))?;
    app.edit_action(Act::Apply)?;
    let ed = app.ed.as_mut().unwrap();
    let after = ed.export()?;
    writeln!(report, "通过 调色滑块拖动、取消预览、滤镜应用后保持标注、撤销重做")?;
    assert_ok(before.pixels() != after.pixels(), "反相滤镜未生效")?;
    app.edit_action(Act::UndoMark)?;
    assert_ok(app.ed.as_ref().unwrap().export()?.pixels() == before.pixels(), "撤销滤镜错误")?;
    app.edit_action(Act::RedoMark)?;
    assert_ok(app.ed.as_ref().unwrap().export()?.pixels() == after.pixels(), "重做滤镜错误")?;
    app.ed.as_mut().unwrap().transform(4, 330, 200)?;
    app.edit_action(Act::Finish)?;
    let saved = records::load(root)?;
    let copy = Item::Image(saved.images[0].clone());
    assert_ok(
        copy != source && saved.rack().locate(&copy) == location && saved.rack().locked.contains(&copy),
        "编辑副本挂点或锁定状态错误",
    )?;
    assert_ok(
        saved.scenes[1].locate(&source) == Some((0, 0)) && fs::read(&plain)? == original,
        "其他场景或原件被改写",
    )?;
    assert_ok(Canvas::load(copy.path(), 32768)?.area() == rect(0, 0, 330, 200), "调整后尺寸错误")?;
    assert_ok(saved.can_recycle(root, &copy) && !saved.can_recycle(root, &source), "副本和原件回收权限错误")?;
    app.action(Act::Undo)?;
    assert_ok(app.s.rack().locate(&source) == location && app.s.rack().locked.contains(&source), "撤销挂件替换失败")?;
    app.close();
    writeln!(report, "通过 折线、文字、滤镜撤销重做、调整尺寸、编辑副本、原件保护、跨场景锁定项与撤销")?;

    app.read_image(source.clone())?;
    plus::files_ready(app)?;
    let p = &mut app.pins[0];
    assert_ok(p.reader && !p.preview, "固定阅读状态异常")?;
    p.scale = 5.;
    p.draw(false)?;
    let window = pos(p.hwnd);
    let work = screen(window.x, window.y, true).0;
    assert_ok(work.hit(window.x + window.w - 1, window.y + window.h - 1), "放大后操作栏越界")?;
    let view = p.image_area();
    for (msg, dx) in [(WM_LBUTTONDOWN, 0), (WM_MOUSEMOVE, 30), (WM_LBUTTONUP, 30)] {
        let m = MSG { hwnd: p.hwnd, message: msg, ..unsafe { zeroed() } };
        p.action(&m, window.w / 2 + dx, window.h / 2);
    }
    assert_ok(pos(p.hwnd) == window && p.image_area().x > view.x, "放大后拖动未平移图片")?;
    app.pin_action(0, Act::Tool(2))?;
    assert_ok(app.pins[0].scale <= 1., "未回到适应大小")?;
    let dbl = |app: &mut App| -> io::Result<()> {
        let p = &app.pins[0];
        let b = p.image_area();
        let m = MSG {
            hwnd: p.hwnd,
            message: WM_LBUTTONDBLCLK,
            lParam: (((b.y + b.h / 2) as isize) << 16) | ((b.x + b.w / 2) as isize),
            ..unsafe { zeroed() }
        };
        app.event(&m)?;
        Ok(())
    };
    app.pins[0].scale = 1.;
    app.pins[0].draw(false)?;
    dbl(app)?;
    assert_ok((app.pins[0].scale - 1.).abs() > 0.001 && app.pins[0].scale <= 2.5, "双击切换未改变比例或超出放大上限")?;
    dbl(app)?;
    assert_ok(app.pins[0].scale == 1., "第二次双击未还原原大")?;
    writeln!(report, "通过 原生双击切换贴图阅读比例与原始比例")?;
    app.pin_action(0, Act::Tool(6))?;
    app.pin_action(0, Act::Tool(6))?;
    app.pins[0].render(false, Some(&root.join("贴图工具.png")))?;
    let menu = App::pin_menu(&app.pins[0])?;
    let mut ids = std::collections::HashSet::new();
    let count = unsafe { GetMenuItemCount(menu) };
    for i in 0..count {
        let child = unsafe { GetSubMenu(menu, i) };
        if child.is_null() {
            ids.insert(unsafe { GetMenuItemID(menu, i) });
        } else {
            for j in 0..unsafe { GetMenuItemCount(child) } {
                ids.insert(unsafe { GetMenuItemID(child, j) });
            }
        }
    }
    unsafe {
        DestroyMenu(menu);
    }
    assert_ok(count <= 20 && (1..=30).all(|id| id == 2 || ids.contains(&id)), "贴图右键菜单过长或缺少操作")?;
    writeln!(report, "通过 贴图原生右键菜单分组、锁定和二维码入口")?;
    let original_pin = app.pins[0].img.pixels().to_vec();
    app.pin_action(0, Act::Tool(7))?;
    app.pin_action(0, Act::Number(0))?;
    assert_ok(
        app.pins[0].alpha < 255 && app.pins[0].item.as_ref() == Some(&source) && app.pins[0].img.w == 400,
        "旋转或透明度操作丢失来源",
    )?;
    app.pin_action(0, Act::Edit)?;
    let ed = app.ed.as_mut().unwrap();
    let p = (ed.area.x + 17, ed.area.y + 17);
    ed.choose(1);
    ed.begin(p, String::new());
    ed.end((p.0 + 90, p.1 + 80));
    app.edit_action(Act::Copy)?;
    assert_ok(app.pins[0].item.as_ref() == Some(&source) && app.pins[0].img.w == 400, "应用标注重复旋转或丢失挂点")?;
    let m = MSG { hwnd: app.pins[0].hwnd, message: WM_KEYDOWN, wParam: 48, ..unsafe { zeroed() } };
    app.event(&m)?;
    let pin = &app.pins[0];
    assert_ok(
        pin.img.pixels() == original_pin && pin.memory_pixels() == original_pin.len() && pin.alpha == 255 && pin.smooth,
        "数字 0 未恢复初始画面",
    )?;
    let count = app.s.images.len();
    app.pin_action(0, Act::Number(2))?;
    app.pin_action(0, Act::Hang)?;
    assert_ok(
        app.s.images.len() == count
            && app.s.rack().locate(&source) == location
            && app.pins.is_empty()
            && fs::read(&plain)? == original,
        "挂回时生成多余图片或改写原件",
    )?;
    app.close();
    writeln!(report, "通过 贴图缩放、透明度、旋转后标注、数字 0 像素恢复、挂回不新增图片和来源保护")?;
    writeln!(report, "通过 固定阅读、放大后平移、操作栏留在工作区和适应大小")?;

    // 模拟系统回收结果，走真实结算和取消逻辑，绝不调用用户回收站。
    app.open(Page::Images)?;
    let selected: std::collections::HashSet<_> = [plain.clone(), item.path().to_owned()].into_iter().collect();
    let simulated = |success| Recycling {
        dirty: 0,
        basket: true,
        items: vec![],
        selected: selected.clone(),
        total: 1,
        finished: 0,
        failed: 0,
        running: Some((item.clone(), std::thread::spawn(move || success))),
        stopped: false,
    };
    settle_thumbs(app)?;
    app.recycling = Some(simulated(false));
    app.down = Some((Act::None, 0, 0, Instant::now()));
    app.poll_recycle(false)?;
    assert_ok(app.recycling.is_some(), "拖动期间提前变更了索引")?;
    app.down = None;
    app.paint()?;
    assert_ok(!app.ui.hits.iter().any(|(_, a)| matches!(a, Act::Delete | Act::SelectAll)), "回收期间未锁定选择")?;
    app.frame.as_ref().unwrap().save(&root.join("回收进度.png"))?;
    app.action(Act::Delete)?;
    let wait = |app: &mut App| -> io::Result<()> {
        let start = Instant::now();
        while app.recycling.is_some() && start.elapsed() < Duration::from_secs(3) {
            std::thread::yield_now();
            app.poll_recycle(false)?
        }
        assert_ok(app.recycling.is_none(), "回收任务未结算")
    };
    wait(app)?;
    assert_ok(
        app.ui.selected.len() == 2 && app.s.images.iter().any(|p| p == item.path()),
        "失败项或手动图片未保留勾选",
    )?;
    let later = app.s.images.iter().find(|p| p.as_str() != item.path() && app.s.owned.contains(*p)).unwrap().clone();
    let mut stopping = simulated(true);
    stopping.total = 2;
    stopping.items.push(Item::Image(later.clone()));
    app.recycling = Some(stopping);
    app.close();
    let addition = root.join("新加入.png");
    fs::copy(&plain, &addition)?;
    let addition = addition.to_string_lossy().into_owned();
    app.s.collect(addition.clone(), false, false);
    assert_ok(app.recycling.as_ref().is_some_and(|batch| batch.stopped), "关闭时没有停止后续回收")?;
    wait(app)?;
    let state = records::load(root)?;
    assert_ok(
        !state.images.iter().any(|p| p == item.path())
            && state.rack().locate(item).is_none()
            && state.images.contains(&later)
            && state.images.contains(&addition)
            && state.images.contains(&plain)
            && fs::read(&plain)? == original,
        "回收结算越界或漏项",
    )?;
    let mut failed = simulated(false);
    failed.stopped = true;
    failed.dirty = 1;
    failed.total = 2;
    failed.finished = 1;
    app.s.tags.insert(addition.clone(), "结算检查".into());
    app.recycling = Some(failed);
    wait(app)?;
    assert_ok(
        records::load(root)?.tags.get(&addition).is_some_and(|v| v == "结算检查"),
        "停止且末项失败时未保存已完成记录",
    )?;
    writeln!(report, "通过 模拟回收成功、失败、关窗停止、锁定选择、手动原件与新增项保护，未操作系统回收站")?;
    let mut scene = Scene::new("动画验收".into());
    scene.id = app.s.scenes.iter().map(|s| s.id).max().unwrap() + 1;
    app.s.scenes.push(scene);
    app.s.scene = app.s.scenes.len() - 1;
    app.ui.row = 0;
    app.group = 0;
    app.s.auto_hang = true;
    app.s.focus_until = 0;
    // 仅自动收集独立工作区内的手动测试图，确保下拉验收不会提交任何系统回收操作。
    let path = root.join("飞入测试.png");
    fs::copy(&plain, &path)?;
    app.accept_image(records::fingerprint(&Canvas::load(&plain, 32768)?), None, Some(path.clone()))?;
    assert_ok(app.ui.page == Page::Rack && app.ui.arrival.is_some() == animations(), "飞入动画没有跟随系统动画设置")?;
    settle_thumbs(app)?;
    app.ui.arrival = None;
    app.slide = None;
    let note = Item::Note(app.s.add_text("清空动作示例".into()).unwrap());
    app.s.rack_mut().place(note.clone(), 0, 1);
    let file = Item::File(plain.clone());
    app.s.rack_mut().place(file.clone(), 0, 2);
    let current = app.s.rack().rods[0].items.clone();
    assert_ok(current.len() == 3 && current.iter().all(|it| !app.s.can_recycle(root, it)), "清空样本不安全")?;
    for (theme, style) in MATERIALS.iter().enumerate() {
        let key = style.key;
        app.s.theme = theme;
        app.paint()?;
        let w = app.area.w as f32 / app.dpi;
        let x = 180;
        let y = model::height(theme, 0, x as f32 / w, 0.5, 0., app.s.spacing()) as i32;
        for (msg, py) in [(WM_LBUTTONDOWN, y), (WM_MOUSEMOVE, y + 216), (WM_LBUTTONUP, y + 216)] {
            let m = MSG { hwnd: app.h, message: msg, ..unsafe { zeroed() } };
            app.mouse(&m, x, py)?
        }
        assert_ok(
            app.s.rack().rods[0].items.is_empty()
                && app.recycling.is_none()
                && path.is_file()
                && fs::read(&plain)? == original
                && !app.s.texts.iter().any(|v| v.id == note.path()),
            "下拉释放未按来源清空",
        )?;
        if animations() {
            assert_ok(app.ui.burst.len() == 3, "散开数量不符")?;
            assert_ok(
                app.ui.burst.iter().all(|(tile, _)| tile.pixels().iter().any(|v| v >> 24 == 255)),
                "散开快照为空",
            )?;
            if theme == 6 {
                app.release = Some((Instant::now() - Duration::from_millis(280), 0.001));
                app.tick_frame()?;
                assert_ok(app.release.is_some() && app.ui.burst.len() == 3, "刚性杆回到原位时不应中断粒子")?;
            }
            app.ui.age = 0.22;
            app.ui.pull = 0.;
            app.paint()?;
            app.frame.as_ref().unwrap().save(&root.join(format!("释放-{key}.png")))?;
        }
        app.release = None;
        app.ui.burst.clear();
        app.ui.pull = 0.;
        app.fit_height(false);
        app.action(Act::Undo)?;
        assert_ok(app.s.rack().rods[0].items == current, "下拉撤销没有恢复原顺序")?;
    }
    app.close();
    writeln!(report, "通过 外部测试图飞入、全部材质下拉释放、移除便签、文件保留和原序撤销")?;
    Ok(())
}
/// 使用合成工作区测试拖放、重复通知、切换专注和布局。落点以当前窗口的物理像素表示。
fn verify_interactions(app: &mut App, root: &Path, report: &mut fs::File) -> io::Result<()> {
    let folder = root.join("测试文件夹");
    fs::create_dir(&folder)?;
    let text = folder.join("文件.txt");
    let link = folder.join("快捷方式.lnk");
    fs::write(&text, "示例原件")?;
    fs::write(&link, b"test fixture")?;
    let folder = folder.to_string_lossy().into_owned();
    let text = text.to_string_lossy().into_owned();
    let link = link.to_string_lossy().into_owned();
    let (screen, _) = monitor(false);
    app.probe_edge(Some(rect(screen.x, screen.y, screen.w, 6)))?;
    app.timer(PULSE, 0);
    assert_ok(app.drag_entered.is_none(), "普通按住鼠标被误认为拖入")?;
    let point = POINT { x: 160, y: 2 };
    assert_ok(transfer::verify_drop(app.h, point, &[], Some("普通文字"), false)? == 0, "普通文字不应自动展开")?;
    assert_ok(transfer::verify_drop(app.h, point, &[&text], None, false)? != 0, "文件拖入未命中上沿")?;
    pump(app, 30)?;
    assert_ok(app.drag_entered.is_some(), "OLE 格式认可后未开始停留计时")?;
    app.probe_edge(None)?;
    assert_ok(app.drag_entered.is_none() && unsafe { IsWindowVisible(app.h) } == 0, "取消拖入后接收带仍显示")?;
    app.s.theme = 6;
    app.s.rack_mut().rods.push(Rod {
        marker: None,
        rule: String::new(),
        name: "目标杆".into(),
        pull_locked: false,
        collapsed: false,
        items: vec![Item::Link("https://example.org/last".into())],
    });
    app.open(Page::Rack)?;
    app.slide = None;
    app.timer(PULSE, 0);
    app.paint()?;
    let point = |x: i32, y: i32, k: f32| POINT { x: (x as f32 * k).round() as i32, y: (y as f32 * k).round() as i32 };
    let gap = point(222, 49, app.dpi);
    let before = app.s.clone();
    assert_ok(transfer::verify_drop(app.h, gap, &[&text], None, true)? == 0, "间隙命中活动杆")?;
    pump(app, 30)?;
    assert_ok(app.s == before, "间隙放下后意外挂载")?;
    // OLE 依次投递进入、离开和接收。两次同步重绘可能超过固定的 40ms，等实际接收消息结算后再检查顺序。
    let settle_drop = |app: &mut App| -> io::Result<()> {
        let until = Instant::now() + Duration::from_secs(3);
        let mut msg: MSG = unsafe { zeroed() };
        while unsafe { PeekMessageW(&mut msg, app.h, transfer::RECEIVE, transfer::RECEIVE, PM_NOREMOVE) } != 0 {
            assert_ok(Instant::now() < until && app.dispatch(Some(until))?, "拖放接收超时")?;
        }
        Ok(())
    };
    let target = point(225, 64, app.dpi);
    assert_ok(
        transfer::verify_drop(app.h, target, &[&text, &link, &folder, &text], None, true)? != 0,
        "混合文件未提交",
    )?;
    settle_drop(app)?;
    let expected = vec![
        Item::File(text.clone()),
        Item::File(link.clone()),
        Item::File(folder.clone()),
        Item::Link("https://example.org/last".into()),
    ];
    assert_ok(
        app.s.rack().rods[1].items == expected && app.s.images == before.images,
        "混合拖入的目标、顺序或去重错误",
    )?;
    let first = point(200, 35, app.dpi);
    assert_ok(transfer::verify_drop(app.h, first, &[&text], None, true)? != 0, "跨杆文件未提交")?;
    settle_drop(app)?;
    assert_ok(app.s.rack().locate(&Item::File(text.clone())) == Some((0, 0)), "跨杆拖放未按落点插入")?;
    assert_ok(transfer::verify_drop(app.h, target, &[], Some("https://example.org/new"), true)? != 0, "网址未提交")?;
    settle_drop(app)?;
    assert_ok(app.s.rack().rods[1].items[0] == Item::Link("https://example.org/new".into()), "网页拖入顺序错误")?;
    assert_ok(
        Path::new(&folder).is_dir() && fs::read_to_string(&text)? == "示例原件" && fs::read(&link)? == b"test fixture",
        "外部文件被改写",
    )?;
    app.close();
    settle_thumbs(app)?;
    writeln!(
        report,
        "通过 OLE 文件列表和网址对象、边缘取消、杆间拒绝、文件夹、快捷方式样本、重复项、跨杆落点和原件保护"
    )?;
    let n = app.s.texts.len();
    app.s.collect_text = true;
    app.s.focus_until = u64::MAX;
    app.accept_clip(Some(Collected::Text("暂停内容".into())))?;
    app.s.focus_until = 0;
    app.read_cancelled = true;
    app.accept_clip(Some(Collected::Text("过期内容".into())))?;
    assert_ok(n == app.s.texts.len(), "调度过期误收")?;
    app.read_cancelled = false;
    app.accept_clip(Some(Collected::Text("测试正文".into())))?;
    assert_ok(n + 1 == app.s.texts.len(), "有效正文未收集")?;
    app.open(Page::Images)?;
    app.ui.days = 0;
    app.ui.filter = 0;
    app.ui.pending = false;
    app.ui.index = 0;
    app.ui.refresh(&app.s);
    app.action(Act::Select(0))?;
    let selected = app.ui.list[0].clone();
    let count = app.s.images.len();
    app.s.collect_image = true;
    app.s.auto_hang = false;
    let mut data = vec![WHITE; 256 * 256];
    for _ in 0..2 {
        app.accept_clip(Some(Collected::Image(256, 256, data.clone())))?
    }
    data[3] = INK;
    app.accept_clip(Some(Collected::Image(256, 256, data)))?;
    assert_ok(app.s.images.len() == count + 2, "重复通知或单像素变化判断错误")?;
    assert_ok(
        app.ui.selected.len() == 1 && app.ui.selected.contains(&2) && app.ui.list[2] == selected,
        "插入新图导致勾选错位",
    )?;
    settle_thumbs(app)?;
    app.close();
    writeln!(report, "通过 后台连续收图保留原勾选且新图不被误选")?;
    writeln!(report, "通过 专注期间和过期读取不入库、有效便签收集、同图两秒去重、单像素差异保留")?;
    Ok(())
}
/// 旧版资料全部现场合成，包括同编号不同正文的便签、锁定图片、外部文件和两个独立贴图组。
fn verify_migration(app: &mut App, root: &Path, report: &mut fs::File) -> io::Result<()> {
    let source = root.join("旧版样本");
    fs::create_dir_all(source.join("Captures"))?;
    fs::create_dir_all(source.join("PinGroups"))?;
    let original = source.join("Captures/截图_旧.png");
    let mut image = Canvas::new(144, 99)?;
    image.clear(0xff0c7a9e);
    image.save(&original)?;
    let bytes = fs::read(&original)?;
    let external = source.join("示例.txt");
    fs::write(&external, "外部文件")?;
    let pin = source.join("PinGroups/12345678123456781234567812345678.png");
    fs::copy(&original, &pin)?;
    let id = app.s.texts[0].id.clone();
    let legacy = serde_json::json!({
        "Workspaces":[{"Id":"space","Name":"旧版资料"}],"ActiveWorkspaceId":"space",
        "Ropes":[{"Id":"r","Name":"原杆","Images":[original,external,"note"]}],"DefaultRope":"r",
        "LockedItems":[original],"Collection":[original],"ScreenshotSources":{(original.to_string_lossy().to_string()):true},
        "Texts":[{"Id":id,"Content":"迁移测试便签","CreatedUtc":"/Date(1710000000000)/"}],"NoteMounts":{"note":id},
        "Theme":"wood","CollectClipboard":true,"CollectTextClipboard":true
    });
    let config = source.join("state.json");
    let raw = serde_json::to_vec(&legacy)?;
    fs::write(&config, &raw)?;
    let groups = source.join("PinGroups/groups.json");
    let mut list = serde_json::json!([
        {"Workspace":"space","Name":"第一组","Active":false,"Pins":[]},
        {"Workspace":"space","Name":"参考图","Active":true,"Pins":[{"Id":"../invalid","X":-1080.0,"Y":200.0,"Scale":0.75}]}
    ]);
    fs::write(&groups, serde_json::to_vec(&list)?)?;
    app.s.collect_image = false;
    app.s.collect_text = false;
    app.save()?;
    let prior = app.s.clone();
    assert_ok(
        app.migrate(&source, State::read(&config, true)?).is_err() && app.s == prior && records::load(root)? == prior,
        "无效贴图组污染当前资料",
    )?;
    list[1]["Pins"][0]["Id"] = "12345678-1234-5678-1234-567812345678".into();
    let manifest = serde_json::to_vec(&list)?;
    fs::write(&groups, &manifest)?;
    app.migrate(&source, State::read(&config, true)?)?;
    let kept = records::load(root)?;
    let scene = kept.scenes.last().unwrap();
    let items = &scene.rods[0].items;
    assert_ok(
        kept.scenes[..prior.scenes.len()] == prior.scenes
            && kept.scenes.len() == prior.scenes.len() + 1
            && kept.scene == prior.scene,
        "迁移覆盖已有场景",
    )?;
    assert_ok(
        scene.groups == ["第一组", "参考图"]
            && scene.active_group == Some(1)
            && app.pins.iter().any(|p| p.scene == scene.id && p.group == 1 && p.img.pixels() == image.pixels()),
        "旧版贴图组或像素错误",
    )?;
    assert_ok(
        kept.screenshots.contains(items[0].path())
            && scene.locked.contains(&items[0])
            && fs::read(items[0].path())? == bytes
            && Path::new(items[0].path()) != original
            && !kept.can_recycle(root, &items[0]),
        "复制、来源或原件保护错误",
    )?;
    assert_ok(
        Path::new(items[1].path()) == external
            && items[2].path() != id
            && items[2].name(&kept) == "迁移测试便签"
            && !kept.collect_image
            && !kept.collect_text,
        "文件、便签冲突或采集开关处理错误",
    )?;
    assert_ok(
        app.migrate(&source, State::read(&config, true)?).is_err() && records::load(root)? == kept,
        "重复迁移被接受",
    )?;
    let (_, pins) = pin::restore(root, &kept, &mut vec![])?;
    assert_ok(
        pins.iter().any(|p| p.scene == scene.id && p.group == 1 && p.img.pixels() == image.pixels()),
        "迁移后贴图不能恢复",
    )?;
    assert_ok(
        fs::read(&config)? == raw
            && fs::read(groups)? == manifest
            && fs::read(pin)? == bytes
            && fs::read(original)? == bytes,
        "旧版样本被修改",
    )?;
    writeln!(report, "通过 1.x 模拟迁移、便签编号冲突、贴图组重载、原件逐字节、重复迁移拒绝和无效清单保护")?;
    Ok(())
}
/// 不启动真实目录监听，向后台投递临时文件，检查异步结果在失效边界被丢弃。
fn verify_background(app: &mut App, root: &Path, report: &mut fs::File) -> io::Result<()> {
    let dir = root.join("监视样本");
    fs::create_dir(&dir)?;
    app.folder = Some(dir.clone());
    app.s.auto_hang = false;
    let mut frame = Canvas::new(192, 96)?;
    frame.clear(0xff119988);
    let existing = dir.join("基线.png");
    frame.save(&existing)?;
    let wait = |app: &mut App| -> io::Result<()> {
        let start = Instant::now();
        while app.scanning.is_some() && start.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(6));
            app.accept_scan()?;
        }
        assert_ok(app.scanning.is_none(), "后台扫描超时")
    };
    let n = app.s.images.len();
    app.scan_folder()?;
    wait(app)?;
    assert_ok(app.s.images.len() == n, "启动补收了历史文件")?;
    frame.save(&dir.join("切换前.png"))?;
    app.scan_folder()?;
    app.discard_scan = true;
    app.s.focus_until = u64::MAX;
    app.watch = Default::default();
    wait(app)?;
    frame.save(&dir.join("专注.png"))?;
    app.s.focus_until = 0;
    app.scan_folder()?;
    wait(app)?;
    assert_ok(app.s.images.len() == n, "专注或过期任务误收")?;
    frame.data()[29] = WHITE;
    let valid = dir.join("恢复后.png");
    frame.save(&valid)?;
    app.scan_folder()?;
    wait(app)?;
    assert_ok(
        app.s.images.len() == n + 1 && Path::new(&app.s.images[0]) == valid && !app.s.owned.contains(&app.s.images[0]),
        "恢复后收集或原件保护失败",
    )?;
    app.folder = None;
    writeln!(report, "通过 后台文件解码、专注暂停、丢弃旧扫描、恢复后接收新图和外部原件保护")?;
    // 仅测试合成长图停止状态，提前置为停止，避免触发桌面采集和系统热键。
    let (m, _) = monitor(false);
    let mut stitch = Stitch::start(&frame);
    stitch.stop("模拟停止");
    app.long = Some((stitch, rect(m.x, m.y, 192, 96), null_mut()));
    app.ui.page = Page::Long;
    app.captured = true;
    app.stop_long("显示器变化，可保存已拼部分")?;
    app.sample()?;
    let output = app.long.as_ref().unwrap().0.output()?;
    assert_ok(
        output.pixels() == frame.pixels()
            && app.ui.hits.iter().any(|(_, a)| *a == Act::Copy)
            && unsafe { IsWindowVisible(app.h) } != 0,
        "长图中断后部分像素丢失或无法完成",
    )?;
    app.frame.as_ref().unwrap().save(&root.join("长图保留.png"))?;
    app.long = None;
    app.close();
    writeln!(report, "通过 长图停止时保留已拼像素、显示器变化后找回操作栏和完成入口")?;
    Ok(())
}
/// 测试一万条历史记录的清单处理与实际翻页，所有路径为隔离工作区的临时样本。
fn verify_history(app: &mut App, root: &Path, report: &mut fs::File) -> io::Result<()> {
    let prior = app.s.clone();
    let mut state = State::default();
    let folder = root.join("万条记录");
    fs::create_dir(&folder)?;
    let mut c = Canvas::new(64, 48)?;
    c.clear(0xff2277cb);
    let seed = folder.join("样张.png");
    c.save(&seed)?;
    for n in 0..10000 {
        let path = folder.join(format!("样本-{n:05}.png"));
        // 只需首尾两页的图片文件，其他记录用于验证大清单搜索与分页，无需写一万张图片。
        if !(12..9996).contains(&n) {
            fs::copy(&seed, &path)?;
        }
        state.images.push(path.to_string_lossy().into_owned())
    }
    let json = folder.join("批量.json");
    state.save(&json)?;
    let t = Instant::now();
    app.s = State::read(&json, false)?;
    let read = t.elapsed().as_micros();
    app.ui.clear_thumbs();
    let start = Instant::now();
    app.open(Page::Images)?;
    settle_thumbs(app)?;
    let first = start.elapsed().as_micros();
    assert_ok(app.ui.list.len() == 10000 && app.ui.cache.len() == 12, "首屏加载超过实际所需的图片")?;
    let last = Instant::now();
    app.ui.index = 833;
    app.paint()?;
    settle_thumbs(app)?;
    let last = last.elapsed().as_micros();
    assert_ok(app.ui.cache.len() == 16, "末页缩略图数量错误")?;
    app.action(Act::SelectAll)?;
    assert_ok(app.ui.selected.len() == 10000, "大清单跨页全选遗漏")?;
    let first_file = PathBuf::from(&app.s.images[0]);
    let original = fs::read(&first_file)?;
    let start = Instant::now();
    app.action(Act::Forget)?;
    let clear = start.elapsed().as_micros();
    assert_ok(
        app.s.images.is_empty() && app.ui.list.is_empty() && fs::read(first_file)? == original,
        "仅清记录误删原件或记录未清空",
    )?;
    app.action(Act::Undo)?;
    assert_ok(app.s.images == state.images && app.ui.list.len() == 10000, "批量清记录撤销不完整")?;
    writeln!(report, "通过跨页全选并仅清 10000 条记录 {clear} µs、原件逐字节保留与撤销恢复顺序")?;
    let start = Instant::now();
    app.ui.query = "样本-09 png".into();
    app.ui.refresh(&app.s);
    let search = start.elapsed().as_micros();
    assert_ok(app.ui.list.len() == 1000 && app.s.images.len() == 10000, "大清单筛选截断或清单被修改")?;
    app.close();
    app.open(Page::Rack)?;
    app.slide = None;
    app.paint()?;
    app.frame.as_ref().unwrap().save(&root.join("万条计数.png"))?;
    app.close();
    app.s = prior;
    app.save()?;
    writeln!(report,"通过 10000 条合成路径，读取 {read} µs，首屏 12 张含解码 {first} µs，末页 4 张 {last} µs，双关键词筛选 {search} µs，缓存共 16 张")?;
    Ok(())
}
/// 在隔离窗口重放鼠标框选、按钮命中和选区外预览，数据来自合成页面。
fn verify_snip(app: &mut App, root: &Path, report: &mut fs::File) -> io::Result<()> {
    let (screen, _) = monitor(false);
    // 仅投递给当前隔离线程，验证按键录入与 Esc，不改变真实热键注册。
    unsafe {
        let tid = GetCurrentThreadId();
        PostThreadMessageW(tid, WM_KEYDOWN, 112, 0);
        PostThreadMessageW(tid, WM_KEYDOWN, 13, 0);
        let recorded = input_dialog("测试设置截图快捷键", "Ctrl+Alt+S", false, true);
        assert_ok(recorded.as_deref() == Some("F1"), "F1 快捷键录入失败")?;
        PostThreadMessageW(tid, WM_KEYDOWN, 8, 0);
        PostThreadMessageW(tid, WM_KEYDOWN, 13, 0);
        assert_ok(input_dialog("测试清除快捷键", "F1", false, true).as_deref() == Some(""), "退格未解除组合键")?;
        PostThreadMessageW(tid, WM_KEYDOWN, 27, 0);
        assert_ok(input_dialog("测试快捷键取消", "F1", false, true).is_none(), "Esc 未取消快捷键修改")?;
    }
    writeln!(report, "通过 隔离窗口截图快捷键 F1 直接录入及 Esc 取消，未修改用户组合键")?;
    let mut scene = Canvas::new(screen.w, screen.h)?;
    scene.clear(0xffccd6e4);
    let r = rect(screen.w / 8, screen.h / 6, screen.w * 5 / 9, screen.h / 2);
    // 仅使用合成像素模拟中断，验收从未写盘到恢复后清除的完整周期。
    let mut image = Canvas::new(800, 600)?;
    image.clear(0xff245156);
    image.data()[100 * 800 + 160] = WHITE;
    let draft = root.join("selected-draft.png");
    app.s.draft_enabled = false;
    app.show_editor(Editor::new(image, false), rect(0, 0, 800, 600), 1.)?;
    app.ed.as_mut().unwrap().area = rect(145, 90, 280, 164);
    app.draft_active = true;
    app.draft()?;
    assert_ok(!draft.exists(), "关闭恢复时写入了草稿")?;
    app.s.draft_enabled = true;
    app.ed.as_mut().unwrap().area = rect(0, 0, 0, 0);
    app.draft()?;
    assert_ok(!draft.exists(), "未完成框选时写入了草稿")?;
    app.ed.as_mut().unwrap().area = rect(145, 90, 280, 164);
    app.draft()?;
    app.draft()?;
    let saved = Canvas::load(&draft.to_string_lossy(), 800)?;
    assert_ok(
        saved.area() == rect(0, 0, 280, 164) && saved.pixels()[10 * 280 + 15] == WHITE,
        "恢复数据超出选区或像素不符",
    )?;
    assert_ok(app.ed.as_mut().unwrap().reselect(), "无法重新框选")?;
    app.paint()?;
    assert_ok(!draft.exists(), "重选后仍保留旧选区")?;
    app.ed.as_mut().unwrap().area = rect(145, 90, 280, 164);
    app.event(&MSG { hwnd: app.h, message: WM_KEYDOWN, wParam: 16, ..unsafe { zeroed() } })?;
    pump(app, 850)?;
    assert_ok(draft.is_file(), "定时保存未生效")?;
    app.draft_active = false;
    app.close();
    app.recover_draft()?;
    assert_ok(
        app.draft_recovered && app.ed.as_ref().unwrap().export()?.pixels() == saved.pixels(),
        "模拟中断恢复失败",
    )?;
    app.close();
    app.s.draft_enabled = false;
    assert_ok(!draft.exists() && !root.join("selected-draft.next.png").exists(), "正常退出残留草稿")?;
    writeln!(report, "通过 恢复关闭和未选择不写盘、仅框选区域、重复写入、中断后恢复、退出清理")?;
    scene.card(r);
    scene.rounded(rect(r.x + 24, r.y + 20, r.w - 48, 60), 9, 0xff1e5072);
    scene.text("资料中心    /    项目记录", rect(r.x + 43, r.y + 20, r.w - 78, 60), 22, WHITE, true, false);
    for (i, label) in ["项目概览", "图片素材", "本地记录", "草稿整理", "文档归档", "常用网址"].iter().enumerate()
    {
        let y = r.y + 98 + i as i32 * 65;
        if y + 52 >= r.y + r.h {
            break;
        }
        scene.rounded(rect(r.x + 24, y, r.w - 48, 53), 8, 0xfff2f6fb);
        scene.text(label, rect(r.x + 42, y, 146, 53), 18, INK, false, false);
        scene.rounded(
            rect(r.x + 208, y + 16, (r.w - 290) * (i as i32 + 1) / 7, 20),
            8,
            if i % 2 == 0 { 0xff258878 } else { 0xff477ad1 },
        );
    }
    let expected = scene.crop(r)?;
    app.edit(scene, false)?;
    let ed = app.ed.as_mut().unwrap();
    ed.candidates = vec![r, ed.bounds()];
    ed.screen = screen;
    let mouse = |app: &mut App, msg, x, y| app.mouse(&MSG { hwnd: app.h, message: msg, ..unsafe { zeroed() } }, x, y);
    let (x, y) = (r.x + 67, r.y + 53);
    mouse(app, WM_MOUSEMOVE, x, y)?;
    pump(app, 50)?;
    app.frame.as_ref().unwrap().save(&root.join("吸附与放大镜.png"))?;
    mouse(app, WM_LBUTTONDOWN, x, y)?;
    mouse(app, WM_LBUTTONUP, x, y)?;
    let ed = app.ed.as_ref().unwrap();
    assert_ok(ed.area == r && ed.export()?.pixels() == expected.pixels(), "吸附、放大镜或预览污染选区")?;
    let button = |app: &App, a| {
        app.ui
            .hits
            .iter()
            .find_map(|&(r, act)| (act == a).then_some(r))
            .ok_or_else(|| io::Error::other(format!("工具缺失 {a:?}")))
    };
    let bar = button(app, Act::Toolbar)?;
    for action in [
        Act::Mark(0),
        Act::Mark(1),
        Act::Mark(4),
        Act::Mark(5),
        Act::Mark(7),
        Act::Mark(8),
        Act::Eyedropper,
        Act::More,
        Act::Scroll,
        Act::Pin,
        Act::Save,
        Act::Close,
        Act::Copy,
    ] {
        let b = button(app, action)?;
        assert_ok(
            bar.hit(b.x + b.w / 2, b.y + b.h / 2) && hit(&app.ui.hits, b.x + b.w / 2, b.y + b.h / 2) == action,
            "主工具未在同一行或命中错误",
        )?;
    }
    app.ed.as_mut().unwrap().compact = false;
    app.paint()?;
    app.frame.as_ref().unwrap().save(&root.join("截图工具栏.png"))?;
    app.ed.as_mut().unwrap().compact = true;
    app.key(78)?;
    for i in 0..3 {
        let (px, py) = (r.x + 171, r.y + 126 + i * 65);
        mouse(app, WM_LBUTTONDOWN, px, py)?;
        mouse(app, WM_LBUTTONUP, px, py)?;
    }
    app.frame.as_ref().unwrap().save(&root.join("序号标注.png"))?;
    for _ in 0..3 {
        app.edit_action(Act::UndoMark)?;
    }
    assert_ok(app.ed.as_ref().unwrap().export()?.pixels() == expected.pixels(), "序号撤销后没有还原原图")?;
    app.ed.as_mut().unwrap().pointer = (x, y);
    writeln!(report, "通过 N 连续标注、三个序号逐步撤销与原选区像素复核")?;
    app.edit_action(Act::Mark(5))?;
    for action in [Act::Ink, Act::Recent(0), Act::Stroke, Act::More, Act::Copy, Act::Ocr] {
        let b = button(app, action)?;
        assert_ok(hit(&app.ui.hits, b.x + b.w / 2, b.y + b.h / 2) == action, "紧凑模式下工具命中错误")?;
    }
    app.edit_action(Act::Stroke)?;
    app.frame.as_ref().unwrap().save(&root.join("紧凑工具栏.png"))?;
    app.edit_action(Act::Stroke)?;
    app.edit_action(Act::Stroke)?;
    app.ed.as_mut().unwrap().compact = false;
    app.edit_action(Act::Mark(0))?;
    writeln!(report, "通过 紧凑工具栏、笔型切换、颜色和更多入口命中")?;
    assert_ok(unsafe { GetWindowLongPtrW(app.h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0 }, "截图窗口未置顶")?;
    let ed = app.ed.as_mut().unwrap();
    let (col, value) = ed.sampled_color(false).unwrap();
    assert_ok(value == "#1E5072" && ed.sampled_color(true).unwrap().1 == "rgb(30, 80, 114)", "取色值与原图不符")?;
    ed.picked = Some((col, value, true));
    app.edit_action(Act::Mark(7))?;
    for action in [Act::Width(-1), Act::Width(1), Act::Bold] {
        let b = button(app, action)?;
        assert_ok(hit(&app.ui.hits, b.x + b.w / 2, b.y + b.h / 2) == action, "标注属性无法点击")?;
        app.edit_action(action)?;
    }
    app.frame.as_ref().unwrap().save(&root.join("取色与字号.png"))?;
    let ed = app.ed.as_mut().unwrap();
    assert_ok(ed.export()?.pixels() == expected.pixels(), "取色提示污染导出")?;
    ed.picked = None;
    app.edit_action(Act::Mark(0))?;
    writeln!(report, "通过 截图置顶、原图 HEX 和 RGB、取色反馈、字号和粗体点击及导出无污染")?;
    let previous = app.ed.as_ref().unwrap().bar_order.clone();
    let src = button(app, Act::Mark(1))?;
    let dst = button(app, Act::Mark(4))?;
    let drag = |app: &mut App| -> io::Result<()> {
        mouse(app, WM_LBUTTONDOWN, src.x + 12, src.y + 12)?;
        mouse(app, WM_MOUSEMOVE, dst.x + 12, dst.y + 12)
    };
    drag(app)?;
    assert_ok(app.ed.as_ref().unwrap().tool_drag == Some((1, Some(3))), "工具拖动落点未命中")?;
    app.key(27)?;
    assert_ok(app.ed.as_ref().unwrap().bar_order == previous && app.down.is_none(), "取消工具排序仍有副作用")?;
    drag(app)?;
    mouse(app, WM_LBUTTONUP, dst.x + 12, dst.y + 12)?;
    let ed = app.ed.as_ref().unwrap();
    let mut style = app.s.clone();
    ed.save_style(&mut style);
    assert_ok(
        ed.tool == 0 && style.toolbar_customized && style.toolbar[4] == 1 && ed.export()?.pixels() == expected.pixels(),
        "工具排序改动选区或触发标注",
    )?;
    app.ed.as_mut().unwrap().bar_order = previous;
    app.paint()?;
    writeln!(report, "通过 工具栏直接拖动排序、Esc 取消、偏好写回和像素无污染")?;
    let grip = button(app, Act::BarDrag)?;
    mouse(app, WM_LBUTTONDOWN, grip.x + 6, grip.y + 10)?;
    mouse(app, WM_MOUSEMOVE, grip.x + 34, grip.y + 32)?;
    mouse(app, WM_LBUTTONUP, grip.x + 34, grip.y + 32)?;
    app.paint()?;
    let moved = button(app, Act::BarDrag)?;
    assert_ok(moved.x != grip.x || moved.y != grip.y, "工具栏未移动")?;
    app.ed.as_mut().unwrap().bar_position = None;
    app.paint()?;
    let b = button(app, Act::Scroll)?;
    mouse(app, WM_MOUSEMOVE, b.x + b.w / 2, b.y + b.h / 2)?;
    app.frame.as_ref().unwrap().save(&root.join("长图提示.png"))?;
    let b = button(app, Act::Mark(4))?;
    for msg in [WM_LBUTTONDOWN, WM_LBUTTONUP] {
        mouse(app, msg, b.x + b.w / 2, b.y + b.h / 2)?
    }
    assert_ok(app.ed.as_ref().unwrap().tool == 4 && button(app, Act::Color(0)).is_ok(), "点击箭头未显示颜色")?;
    mouse(app, WM_RBUTTONUP, 14, 24)?;
    assert_ok(app.ed.as_ref().is_some_and(|ed| ed.area.w == 0), "右键未返回重选")?;
    app.edit_action(Act::UndoMark)?;
    assert_ok(app.ed.as_ref().is_some_and(|ed| ed.area == r), "重新框选后撤销失败")?;
    mouse(app, WM_RBUTTONUP, 14, 24)?;
    mouse(app, WM_RBUTTONUP, 14, 24)?;
    assert_ok(app.ed.is_none(), "第二次右键未退出")?;
    writeln!(report, "通过 拖动工具栏、右键重选、撤销恢复、再次右键退出")?;
    app.edit(Canvas::new(screen.w, screen.h)?, false)?;
    app.key(76)?;
    assert_ok(app.ed.as_ref().is_some_and(|ed| ed.scroll_pick), "未框选时 L 没有进入长截图框选")?;
    app.ed.as_mut().unwrap().select_all();
    app.edit_action(Act::Scroll)?;
    assert_ok(
        app.long.is_none() && app.ed.as_ref().is_some_and(|ed| ed.flash.contains("缩小选区")),
        "全屏长截图没有保留选区",
    )?;
    app.close();
    writeln!(report, "通过 窗口吸附、框选放大镜、单排工具与颜色切换、截图原始像素、长图框选及全屏拦截")
}
/// 只向长图工作区提供合成帧，不启动热键与屏幕采集。
fn verify_long_editor(app: &mut App, root: &Path, report: &mut fs::File) -> io::Result<()> {
    let (screen, k) = monitor(false);
    let mut source = Canvas::new(512, 1320)?;
    for (i, p) in source.data().iter_mut().enumerate() {
        let (x, y) = (i % 512, i / 512);
        *p = if x < 16 || (x < 280 && y % 57 < 17) {
            0xff11736c
        } else if x < 470 && y % 57 >= 27 && y % 57 <= 33 {
            0xffdce8f5
        } else {
            WHITE
        };
        if x % 100 == 30 {
            *p = 0xff000000 | ((y as u32 * 30011) & 0xffffff)
        }
    }
    let frame = |y| source.crop(rect(0, y, 512, 520));
    let mut stitch = Stitch::start(&frame(0)?);
    for offset in [180, 360, 540, 720, 800] {
        assert_ok(stitch.push(&frame(offset)?), "合成页面拼接失败")?
    }
    let r = rect(screen.x + 40, screen.y + 60, 512, 520);
    let (bar, _, scale) = scroll_bar(screen, r, k);
    app.area = bar;
    app.dpi = scale;
    app.ui.page = Page::Long;
    app.captured = true;
    // 构造可滚动的系统编辑控件并读取其首个可见行，验证真实滚轮效果，无需采集桌面。
    unsafe {
        let lines = (0..160).map(|i| format!("第 {i} 行")).collect::<Vec<_>>().join("\r\n");
        let host = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("STATIC"),
            null(),
            WS_POPUP | WS_VISIBLE,
            r.x,
            r.y,
            r.w,
            r.h,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        );
        assert_ok(!host.is_null(), "测试窗口创建失败")?;
        let pane = CreateWindowExW(
            0,
            w!("EDIT"),
            null(),
            WS_CHILD | WS_VISIBLE | WS_VSCROLL | (ES_MULTILINE | ES_AUTOVSCROLL | ES_READONLY) as u32,
            0,
            0,
            r.w,
            r.h,
            host,
            null_mut(),
            null_mut(),
            null(),
        );
        assert_ok(!pane.is_null(), "无法创建滚动控件")?;
        use windows_sys::Win32::UI::Controls::{EM_GETFIRSTVISIBLELINE, EM_GETLINECOUNT};
        let font = CreateFontW(-24, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 0, 0, w!("Microsoft YaHei UI"));
        SendMessageW(pane, WM_SETFONT, font as usize, 1);
        SetWindowTextW(pane, wide(&lines).as_ptr());
        let first = SendMessageW(pane, EM_GETFIRSTVISIBLELINE, 0, 0);
        let preview = Stitch::start(&frame(0)?);
        app.long = Some((preview, r, host));
        app.scroll_target = pos(host);
        app.scroll_auto = true;
        app.auto_scroll()?;
        let after = SendMessageW(pane, EM_GETFIRSTVISIBLELINE, 0, 0);
        let count = SendMessageW(pane, EM_GETLINECOUNT, 0, 0);
        assert_ok(count == 160 && scroll_window(r) == host && app.scroll_auto, "滚动窗口或目标异常")?;
        app.scroll_auto = false;
        app.long = None;
        DestroyWindow(host);
        DeleteObject(font);
        assert_ok(after > first && after - first < 10, "自动滚动没有按步推进测试编辑框")?;
        writeln!(report, "通过 Windows 多行编辑框实际滚动 首行 {first} → {after}")?;
    }
    let target = window("长图测试内容", WS_EX_NOACTIVATE)?;
    let last = frame(800)?;
    last.present(target, r.x, r.y, 255)?;
    show(target, false);
    let before = scroll_window(r);
    app.long = Some((stitch, r, null_mut()));
    app.show_scroll_frame()?;
    app.paint()?;
    show(app.h, false);
    assert_ok(
        unsafe { IsWindowVisible(app.tip) } != 0
            && unsafe { GetWindowLongPtrW(app.tip, GWL_EXSTYLE) } as u32 & WS_EX_TRANSPARENT != 0,
        "选框没有穿透鼠标",
    )?;
    let during = scroll_window(r);
    app.scroll_target = pos(target);
    app.long.as_mut().unwrap().2 = target;
    app.scroll_action(Act::Auto)?;
    app.auto_scroll()?;
    assert_ok(app.scroll_auto && app.scroll_idle == 1, "未向隔离窗口提交滚轮动作")?;
    app.scroll_idle = 3;
    app.auto_scroll()?;
    assert_ok(!app.scroll_auto, "无进展未停滚")?;
    app.scroll_action(Act::Auto)?;
    app.scroll_target.x += 1;
    app.auto_scroll()?;
    assert_ok(!app.scroll_auto, "目标移位后仍自动滚动")?;
    app.long.as_mut().unwrap().2 = null_mut();
    app.scroll_action(Act::Collapse)?;
    assert_ok(app.scroll_collapsed && app.area.h < bar.h, "长图面板未折叠")?;
    app.scroll_action(Act::Collapse)?;
    app.resize_scroll(false, -0.15)?;
    app.resize_scroll(false, 0.15)?;
    assert_ok(!app.scroll_collapsed && app.area == bar, "长图面板缩放后位置或尺寸错误")?;
    writeln!(report, "通过 隔离窗口定向滚动、到底和移位停滚、预览折叠与缩放")?;
    unsafe {
        DestroyWindow(target);
    }
    assert_ok(before == target && during == target, "长图选框挡住了底层窗口")?;
    let mut composed = Canvas::new(screen.w, screen.h)?;
    composed.clear(0xffd6e1eb);
    composed.blit(&frame(800)?, r.shifted(-screen.x, -screen.y));
    composed.overlay(&scroll_frame(screen, r)?, 0, 0);
    composed.overlay(app.frame.as_ref().unwrap(), bar.x - screen.x, bar.y - screen.y);
    assert_ok(
        composed.crop(r.shifted(-screen.x, -screen.y))?.pixels() == frame(800)?.pixels(),
        "选框或预览进入采集区",
    )?;
    composed.save(&root.join("长图取景.png"))?;
    app.key(118)?;
    assert_ok(app.long.as_ref().unwrap().0.paused && unsafe { IsWindowVisible(app.h) } != 0, "F7 暂停未显示控制条")?;
    app.frame.as_ref().unwrap().save(&root.join("长图暂停.png"))?;
    assert_ok(app.ui.hits.iter().any(|(_, a)| *a == Act::JoinEdit), "暂停后不能重调最后一段")?;
    app.scroll_action(Act::JoinEdit)?;
    app.scroll_action(Act::JoinShift(-10))?;
    app.scroll_action(Act::JoinShift(0))?;
    assert_ok(app.long.as_ref().unwrap().0.output()?.pixels() == source.pixels(), "重调后放弃没有保留原画面")?;
    let s = &mut app.long.as_mut().unwrap().0;
    s.unmatched = true;
    s.remember_mismatch(frame(720)?);
    app.paint()?;
    assert_ok(app.ui.hits.iter().any(|(_, a)| *a == Act::JoinEdit), "未显示手动接缝入口")?;
    app.scroll_action(Act::JoinEdit)?;
    app.scroll_action(Act::JoinShift(1))?;
    let t = app.ui.hits.iter().find(|(_, a)| *a == Act::Seam).unwrap().0;
    let old = app.long.as_ref().unwrap().0.manual;
    for (message, dy) in [(WM_LBUTTONDOWN, 0), (WM_MOUSEMOVE, 4), (WM_LBUTTONUP, 4)] {
        app.mouse(&MSG { hwnd: app.h, message, ..unsafe { zeroed() } }, t.x + 20, t.y + 25 + dy)?;
    }
    assert_ok(app.seam_drag.is_none() && app.long.as_ref().unwrap().0.manual != old, "拖动接缝未生效")?;
    app.frame.as_ref().unwrap().save(&root.join("手动接缝.png"))?;
    app.scroll_action(Act::JoinShift(0))?;
    assert_ok(app.long.as_ref().unwrap().0.output()?.pixels() == source.pixels(), "取消接缝修改了原始拼图")?;
    writeln!(report, "通过 自动匹配失败后局部接缝预览、拖动、微调与取消")?;
    app.scroll_action(Act::UndoMark)?;
    let (s, _, _) = app.long.as_ref().unwrap();
    assert_ok(
        s.paused
            && s.height() == 1240
            && s.frames == 5
            && s.output()?.pixels() == source.crop(rect(0, 0, 512, 1240))?.pixels(),
        "退回一段未逐像素恢复",
    )?;
    app.frame.as_ref().unwrap().save(&root.join("长图回退.png"))?;
    app.scroll_action(Act::Edit)?;
    assert_ok(
        app.long.is_some()
            && app
                .ed
                .as_ref()
                .is_some_and(|e| e.region() == Some([40, 60, 512, 520]) && e.current_size() == (512, 1240)),
        "长图进入编辑后丢失尺寸或来源",
    )?;
    app.key(27)?;
    assert_ok(
        app.ui.page == Page::Long
            && app.ed.is_none()
            && app.long.as_ref().is_some_and(|(s, _, _)| s.paused && s.height() == 1240),
        "从长图标注返回时丢失拼接进度",
    )?;
    app.key(27)?;
    assert_ok(app.long.is_none() && app.recovery.is_some(), "取消多帧长图未保留恢复内容")?;
    app.action(Act::RestoreLong)?;
    assert_ok(app.long.as_ref().is_some_and(|(s, _, _)| s.height() == 1240 && s.stopped), "找回长图失败")?;
    writeln!(report, "通过 多帧长图取消保护与托盘恢复")?;
    app.scroll_action(Act::Edit)?;
    let ed = app.ed.as_mut().unwrap();
    let a = ed.area;
    ed.choose(1);
    ed.begin((a.x + 16, a.y + 18), String::new());
    ed.end((a.x + 150, a.y + 68));
    let out = ed.export()?;
    assert_ok(
        out.area() == rect(0, 0, 512, 1240) && out.pixels() != source.crop(out.area())?.pixels(),
        "长图标注或导出错误",
    )?;
    app.close();
    assert_ok(unsafe { IsWindowVisible(app.tip) } == 0, "退出后取景框仍显示")?;
    writeln!(report, "通过 取景框鼠标穿透、预览与边线在选区外、合成选区逐像素核对、退出无残留")?;
    writeln!(report, "通过 合成六帧长图、F7 暂停、退一段像素回读、转入标注、返回继续拼接与原尺寸导出")?;
    Ok(())
}
