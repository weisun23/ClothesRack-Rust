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
fn settle_thumbs(app: &mut App) -> io::Result<()> {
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

include!("verify_workspace.rs");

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
    if std::env::args_os().nth(2).is_some_and(|s| s == "--record-test") {
        sticky::verify(&mut app, &root)?;
        writeln!(report, "通过 桌面便签原生点击、提醒、收起、外观保持、隐私演示、合并、撤销与关闭保留")?;
        demo::verify(&root)?;
        writeln!(report, "通过 演示画笔、聚光灯、放大镜合成画面")?;
        record::verify(&root)?;
        verify_video_preview(&mut app, &root, &mut report)?;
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
        return verify_ocr(&mut app, &root, &mut report);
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
                && [2, 3, 26, 5, 63, 7, 8, 17, 20, 18, 66, 67, 70, 75, 77, 78, 79, 80, 86, 87, 88, 89, 90, 100]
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

include!("verify_capture.rs");

include!("verify_navigation.rs");

include!("verify_desktop.rs");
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
