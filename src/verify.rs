//! 内置验收仅在指定参数下运行。独立桌面、合成窗口和临时数据，不注册热键、不接触系统剪贴板。
use super::*;
use std::io::Write;
use windows_sys::Win32::System::{ProcessStatus::*, StationsAndDesktops::*};

fn memory() -> (usize, usize) {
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
fn assert_ok(b: bool, name: &str) -> io::Result<()> {
    if b {
        Ok(())
    } else {
        Err(io::Error::other(name.to_owned()))
    }
}
fn pump(app: &mut App, ms: u64) -> io::Result<()> {
    let until = Instant::now() + Duration::from_millis(ms);
    unsafe {
        while Instant::now() < until {
            let mut msg = zeroed();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    return Err(io::Error::other("窗口提前退出"));
                }
                if !app.event(&msg)? {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            MsgWaitForMultipleObjects(0, null(), 0, 12, QS_ALLINPUT);
        }
    }
    Ok(())
}
pub fn run() -> io::Result<()> {
    unsafe {
        let name = wide(&format!("RackVerify-{}", GetCurrentProcessId()));
        let original = GetThreadDesktop(GetCurrentThreadId());
        let desk = CreateDesktopW(name.as_ptr(), null(), null(), 0, 0x1ff, null());
        if desk.is_null() || SetThreadDesktop(desk) == 0 {
            return Err(io::Error::last_os_error());
        }
        let ret = verify_ui(desk);
        SetThreadDesktop(original);
        CloseDesktop(desk);
        ret
    }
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
    let thread = unsafe { GetWindowThreadProcessId(app.h, null_mut()) };
    assert_ok(thread != 0 && unsafe { GetThreadDesktop(thread) } == desk, "桌面隔离失败")?;
    writeln!(report, "创建隐藏窗口 {:?}，初始工作集与私有提交量 KiB {:?}", t.elapsed(), memory())?;
    if let Some(path) = std::env::args_os().nth(2) {
        let legacy = State::read(Path::new(&path), true)?;
        assert_ok(legacy.owned.is_empty(), "不允许回收导入文件")?;
        writeln!(
            report,
            "导入备份通过，场景 {}，杆 {}，图片 {}，文字 {}，材质 {}，可回收原件 0",
            legacy.scenes.len(),
            legacy.rack().rods.len(),
            legacy.images.len(),
            legacy.texts.len(),
            MATERIALS[legacy.theme].1
        )?;
    }
    app.timer(PULSE, 85);
    let begin = cpu();
    pump(&mut app, 2400)?;
    writeln!(report, "空闲 2.4 秒 CPU 时间 {} ms，工作集与私有提交量 KiB {:?}", cpu() - begin, memory())?;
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
        app.s.rack_mut().rods.push(Rod { name: name.into(), items: vec![] })
    }
    let files = app.s.images.clone();
    for (i, p) in files.iter().enumerate() {
        app.s.rack_mut().place(Item::Image(p.clone()), i % 3, usize::MAX);
    }
    for text in ["核对截图与挂架间距", "文字信封支持搜索", "工作场景保持独立"] {
        app.s.add_text(text.into());
    }
    app.save()?;
    for (page, name) in [
        (Page::Home, "首页"),
        (Page::Settings, "设置"),
        (Page::Themes, "材质"),
        (Page::Images, "图片篮子"),
        (Page::Texts, "文字信封"),
        (Page::Scenes, "场景"),
        (Page::Search, "搜索"),
        (Page::Rack, "挂架"),
    ] {
        app.open(page)?;
        pump(&mut app, 210)?;
        assert_ok(unsafe { IsWindowVisible(app.h) } != 0 && app.frame.is_some(), "未显示原生窗口")?;
        app.frame.as_ref().unwrap().save(&root.join(format!("{name}.png")))?;
        writeln!(report, "通过 {name}  {} × {}   控件数 {}", app.area.w, app.area.h, app.ui.hits.len())?;
        if page == Page::Search {
            app.key(40)?;
            assert_ok(app.ui.focus == 1, "方向键未移动搜索结果")?;
            app.key(38)?;
            assert_ok(app.ui.focus == 0, "方向键未回到首行")?;
        }
    }
    app.ui.row = 0;
    app.timer(PULSE, 0);
    for (id, (key, _)) in MATERIALS.iter().enumerate() {
        app.s.theme = id;
        app.paint()?;
        app.frame.as_ref().unwrap().save(&root.join(format!("rack-{key}.png")))?;
        let before = app.ui.hits.iter().find(|p| p.1 == Act::Card(1, 0)).unwrap().0;
        app.ui.anchor = 0.35;
        app.ui.pull = stretch(id, 300.);
        app.fit_height(true);
        app.paint()?;
        if id == 7 || id == 6 {
            app.frame.as_ref().unwrap().save(&root.join(format!("pull-{key}.png")))?;
        }
        let after = app.ui.hits.iter().find(|p| p.1 == Act::Card(1, 0)).unwrap().0;
        assert_ok(before == after, "非活动杆发生位移")?;
        app.ui.pull = 0.;
        app.fit_height(false);
        app.paint()?;
    }
    let mut times = Vec::new();
    for i in 0..90 {
        app.ui.pull = stretch(7, ((i % 45) * 5) as f32);
        if i == 0 {
            app.fit_height(true);
        }
        let t = Instant::now();
        app.paint()?;
        times.push(t.elapsed().as_micros());
    }
    times.sort();
    writeln!(
        report,
        "彩虹三杆九图 90 次绘制及提交耗时，中位数 {} µs，P95 {} µs，工作集与私有提交量 KiB {:?}",
        times[45],
        times[85],
        memory()
    )?;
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
    let before = app.s.clone();
    let line_x = 211;
    let line_y = model::height(7, 0, line_x as f32 / (app.area.w as f32 / app.dpi), 0.5, 0.) as i32;
    for (msg, y) in
        [(WM_LBUTTONDOWN, line_y), (WM_MOUSEMOVE, line_y + 260), (WM_MOUSEMOVE, line_y + 4), (WM_LBUTTONUP, line_y + 4)]
    {
        let m = MSG { hwnd: app.h, message: msg, ..unsafe { zeroed() } };
        app.mouse(&m, line_x, y)?
    }
    assert_ok(app.s == before && app.release.is_some(), "下拉拖回产生错误操作")?;
    app.release = None;
    app.ui.pull = 0.;
    app.fit_height(false);
    app.action(Act::Switch(0))?;
    app.action(Act::Switch(1))?;
    let saved = records::load(&root)?;
    assert_ok(!saved.image_feedback && saved.text_feedback, "复制提醒未保存")?;
    assert_ok(!app.s.can_recycle(&app.root, &Item::File(files[0].clone())), "普通文件误判为截图")?;
    app.pin_item(item.clone(), false)?;
    pump(&mut app, 100)?;
    assert_ok(unsafe { IsWindowVisible(app.pins[0].hwnd) } != 0, "贴图不可见")?;
    app.pin_action(0, Act::Number(0))?;
    assert_ok(app.pins[0].img.w == 400, "贴图旋转失败")?;
    app.save_pins();
    let (group, restored) = pin::restore(&root, &app.s)?;
    assert_ok(
        restored.len() == 1 && group == 0 && app.pins[0].img.pixels() == restored[0].img.pixels(),
        "恢复贴图内容变化",
    )?;
    drop(restored);
    app.pin_action(0, Act::Close)?;
    app.save_pins();
    assert_ok(pin::restore(&root, &app.s)?.1.is_empty(), "关闭的贴图被错误恢复")?;
    writeln!(report, "通过 贴图原像素重载、关闭后不复活、下拉拖回取消")?;
    app.edit(Canvas::load(item.path(), 32768)?, true)?;
    let output = app.ed.as_ref().unwrap().export()?;
    assert_ok(output.w == 660 && output.h == 400, "原图导出尺寸改变")?;
    app.paint()?;
    app.frame.as_ref().unwrap().save(&root.join("截图标注.png"))?;
    app.close();
    assert_ok(unsafe { IsWindowVisible(app.h) } == 0 && app.frame.is_none(), "收起未释放画布")?;
    writeln!(report, "通过 8 种材质、下拉对齐、跨杆插入、撤销、提醒开关、贴图与旋转、编辑和收起。")?;
    writeln!(report, "验收结束工作集与私有提交量 KiB {:?}", memory())?;
    drop(app);
    unsafe {
        DestroyIcon(ico);
    }
    Ok(())
}
