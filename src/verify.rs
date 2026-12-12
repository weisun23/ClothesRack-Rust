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
fn settle_thumbs(app: &mut App) -> io::Result<()> {
    let start = Instant::now();
    while app.decoding.is_some() && start.elapsed() < Duration::from_secs(12) {
        std::thread::sleep(Duration::from_millis(8));
        app.accept_thumbs()?
    }
    assert_ok(app.decoding.is_none() && app.ui.unreadable.is_empty(), "缩略图解码超时或失败")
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
fn verify_ui(desk: HDESK) -> io::Result<()> {
    let root = std::env::current_dir()?.join(format!("check-{}", std::process::id()));
    fs::create_dir(&root)?;
    let mut report = fs::File::create(root.join("results.txt"))?;
    let t = Instant::now();
    let _runtime = paint::Runtime::start()?;
    let ico = icon();
    init(ico)?;
    let setup = std::env::current_exe()?.with_file_name("ClothesRackSetup.exe");
    if setup.is_file() && setup.parent().is_some_and(|p| p.ends_with("releases")) {
        update::verify_package(&setup)?;
        writeln!(report, "通过 安装器产品、版本、SHA-256 和错误摘要拦截")?;
    }
    let mut app = App::new(root.clone(), ico)?;
    assert_ok(transfer::register(app.h), "独立窗口无法注册拖放目标")?;
    transfer::revoke(app.h);
    writeln!(report, "通过 独立窗口 OLE 注册和释放")?;
    let thread = unsafe { GetWindowThreadProcessId(app.h, null_mut()) };
    assert_ok(thread != 0 && unsafe { GetThreadDesktop(thread) } == desk, "桌面隔离失败")?;
    writeln!(report, "创建隐藏窗口 {:?}，初始工作集与私有提交量 KiB {:?}", t.elapsed(), memory())?;
    if let Some(path) = std::env::args_os().nth(2) {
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
        settle_thumbs(&mut app)?;
        if page == Page::Images {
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
    assert_ok(
        app.s == before && (app.release.is_some() || !animations() && app.ui.pull == 0.),
        "下拉拖回产生错误操作",
    )?;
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
    let output = app.ed.as_ref().unwrap().export()?;
    assert_ok(output.w == 660 && output.h == 400, "原图导出尺寸改变")?;
    app.paint()?;
    app.frame.as_ref().unwrap().save(&root.join("截图标注.png"))?;
    app.close();
    assert_ok(unsafe { IsWindowVisible(app.h) } == 0 && app.frame.is_none(), "收起未释放画布")?;
    writeln!(report, "通过 8 种材质、下拉对齐、跨杆插入、撤销、提醒开关、贴图与旋转、编辑和收起。")?;
    parity(&mut app, &root, &item, &mut report)?;
    app.ui.cache.clear();
    app.ui.thumbs = 0;
    let prior = app.s.clone();
    app.open(Page::Images)?;
    assert_ok(app.decoding.is_some(), "未启动后台解码")?;
    app.close();
    settle_thumbs(&mut app)?;
    assert_ok(app.ui.cache.is_empty() && app.s.images == prior.images, "收起后旧结果覆盖或篡改记录")?;
    writeln!(report, "通过 关闭窗口后丢弃后台解码结果，原始清单保持不变")?;
    writeln!(report, "验收结束工作集与私有提交量 KiB {:?}", memory())?;
    drop(app);
    unsafe {
        DestroyIcon(ico);
    }
    Ok(())
}

/// 只对合成图片操作。走窗口实际按键及保存路径，不采集屏幕、触发全局快捷键或写剪贴板。
fn parity(app: &mut App, root: &Path, item: &Item, report: &mut fs::File) -> io::Result<()> {
    let plain = root.join("示例原件.png");
    fs::copy(item.path(), &plain)?;
    let original = fs::read(&plain)?;
    let plain = plain.to_string_lossy().into_owned();
    let source = Item::Image(plain.clone());
    app.s.collect(plain.clone(), false, false);
    app.s.positions.insert("basket".into(), [700_000, 700_000]);
    app.open(Page::Images)?;
    let area = screen(app.area.x, app.area.y, true).0;
    assert_ok(area.hit(app.area.x, app.area.y), "窗口未回到可见区域")?;
    app.ui.target = 2;
    app.ui.days = 2;
    app.ui.filter = 2;
    app.ui.pending = true;
    app.ui.refresh(&app.s);
    assert_ok(app.ui.list == [source.clone()], "手动图片筛选出错")?;
    app.close();
    app.open(Page::Images)?;
    assert_ok((app.ui.target, app.ui.days, app.ui.filter, app.ui.pending) == (2, 2, 2, true), "目标杆和筛选未恢复")?;
    app.action(Act::SelectAll)?;
    app.action(Act::Hang)?;
    assert_ok(app.ui.list.is_empty() && app.s.rack().locate(&source).is_some_and(|p| p.0 == 2), "待挂列表错误")?;
    app.ui.filter = 1;
    app.ui.pending = false;
    app.ui.refresh(&app.s);
    assert_ok(app.ui.list.len() == 9 && !app.ui.list.contains(&source), "截图来源筛选出错")?;
    app.ui.filter = 0;
    app.ui.refresh(&app.s);
    app.ui.page_size = 6;
    app.action(Act::SelectPage)?;
    assert_ok(app.ui.selected.len() == 6, "本页全选跨页")?;
    app.action(Act::Next)?;
    app.action(Act::SelectPage)?;
    assert_ok(app.ui.selected.len() == 10, "跨页保留选择失败")?;
    app.action(Act::SelectPage)?;
    assert_ok(app.ui.selected.len() == 6, "取消本页影响其他页")?;
    app.ui.page_size = 12;
    app.ui.index = 0;
    app.action(Act::SelectAll)?;
    assert_ok(app.ui.selected.len() == 10, "全选结果数量错误")?;
    settle_thumbs(app)?;
    app.frame.as_ref().unwrap().save(&root.join("批量选择.png"))?;
    app.close();
    writeln!(report, "通过 篮子来源、日期和待挂筛选，窗口越界回退，记住目标杆、本页全选、跨页保留和全选挂载")?;

    assert_ok(app.s.rack_mut().group_name(1, "设计校对"), "贴图组新建失败")?;
    app.select_group(1)?;
    app.pin_item(source.clone(), false)?;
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
    app.save_pins();
    let (group, pins) = pin::restore(root, &records::load(root)?, &mut Vec::new())?;
    assert_ok(group == 1 && pins.len() == 1 && pins[0].group == 1, "重启恢复贴图组失败")?;
    drop(pins);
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
    ed.begin(point, String::new());
    ed.end(point);
    unsafe {
        DestroyWindow(child);
    }
    assert_ok(ed.area == expected, "未选中原生子控件")?;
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
    ed.deselect();
    app.paint()?;
    app.frame.as_ref().unwrap().save(&root.join("图片编辑.png"))?;
    let ed = app.ed.as_mut().unwrap();
    let before = ed.export()?;
    ed.transform(9, 0, 0)?;
    let after = ed.export()?;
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
    app.pin_action(0, Act::Destroy)?;
    writeln!(report, "通过 固定阅读、放大后平移、操作栏留在工作区和适应大小")?;

    // 模拟系统回收结果，走真实结算和取消逻辑，绝不调用用户回收站。
    app.open(Page::Images)?;
    let selected: std::collections::HashSet<_> = [plain.clone(), item.path().to_owned()].into_iter().collect();
    let simulated = |success| Recycling {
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
    app.fresh(Canvas::load(&plain, 32768)?, Some(path.clone()), true)?;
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
    for theme in [1, 5, 6, 7] {
        app.s.theme = theme;
        app.paint()?;
        let w = app.area.w as f32 / app.dpi;
        let x = 180;
        let y = model::height(theme, 0, x as f32 / w, 0.5, 0.) as i32;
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
            app.ui.age = 0.22;
            app.ui.pull = 0.;
            app.paint()?;
            app.frame.as_ref().unwrap().save(&root.join(format!("释放-{}.png", MATERIALS[theme].0)))?;
        }
        app.release = None;
        app.ui.burst.clear();
        app.ui.pull = 0.;
        app.fit_height(false);
        app.action(Act::Undo)?;
        assert_ok(app.s.rack().rods[0].items == current, "下拉撤销没有恢复原顺序")?;
    }
    app.close();
    writeln!(report, "通过 外部测试图飞入、棉麻/实木/不锈钢/彩虹下拉释放、移除便签、文件保留和原序撤销")?;
    Ok(())
}
