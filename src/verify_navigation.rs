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
    #[cfg(windows)]
    let style = |h| unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 };
    #[cfg(windows)]
    assert_ok(
        style(app.h) & (WS_EX_APPWINDOW | WS_EX_TOOLWINDOW | WS_EX_TOPMOST) == WS_EX_APPWINDOW
            && unsafe { GetWindow(app.h, GW_OWNER).is_null() },
        "搜索窗口没有普通任务栏样式",
    )?;
    #[cfg(target_os = "macos")]
    assert_ok(native::panel_status(app.h, true), "搜索面板未加入窗口切换或意外置顶")?;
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
    #[cfg(windows)]
    assert_ok(style(app.h) & (WS_EX_APPWINDOW | WS_EX_TOOLWINDOW) == WS_EX_TOOLWINDOW, "快速搜索产生任务栏项")?;
    #[cfg(target_os = "macos")]
    assert_ok(native::panel_status(app.h, false), "快速搜索应为轻量浮窗")?;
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
    #[cfg(windows)]
    {
        let main = unsafe { GetWindowLongPtrW(app.h, GWL_STYLE) as u32 };
        assert_ok(
            style(app.h) & (WS_EX_APPWINDOW | WS_EX_TOOLWINDOW | WS_EX_TOPMOST) == WS_EX_APPWINDOW
                && main & WS_MINIMIZEBOX != 0
                && unsafe { GetClassLongPtrW(app.h, GCLP_HICON) != 0 },
            "任务栏图标或最小化样式缺失",
        )?;
    }
    #[cfg(target_os = "macos")]
    assert_ok(native::panel_status(app.h, true), "设置面板的层级、切换或最小化样式缺失")?;
    unsafe {
        #[cfg(windows)]
        SendMessageW(app.h, WM_SYSCOMMAND, SC_MINIMIZE as usize, 0);
        #[cfg(target_os = "macos")]
        ShowWindow(app.h, SW_MINIMIZE);
    }
    #[cfg(windows)]
    pump(app, 80)?;
    #[cfg(target_os = "macos")]
    wait_for_panel_state(app, true)?;
    assert_ok(
        unsafe { IsIconic(app.h) != 0 && IsWindowVisible(app.theme_rack.unwrap()) == 0 },
        "最小化后仍展示挂架预览",
    )?;
    unsafe {
        #[cfg(windows)]
        SendMessageW(app.h, WM_SYSCOMMAND, SC_RESTORE as usize, 0);
        #[cfg(target_os = "macos")]
        ShowWindow(app.h, SW_RESTORE);
    }
    #[cfg(windows)]
    pump(app, 100)?;
    #[cfg(target_os = "macos")]
    wait_for_panel_state(app, false)?;
    assert_ok(
        pos(app.h) == panel && unsafe { IsWindowVisible(app.theme_rack.unwrap()) != 0 },
        "还原位置或材质预览错误",
    )?;
    app.open(Page::Images)?;
    settle_thumbs(app)?;
    unsafe {
        #[cfg(windows)]
        SendMessageW(app.h, WM_SYSCOMMAND, SC_MINIMIZE as usize, 0);
        #[cfg(target_os = "macos")]
        ShowWindow(app.h, SW_MINIMIZE);
    }
    #[cfg(windows)]
    pump(app, 60)?;
    #[cfg(target_os = "macos")]
    wait_for_panel_state(app, true)?;
    let sample = Canvas::new(90, 60)?;
    let added = records::save_picture(root, &sample)?;
    app.s.collect(added.clone(), true, false);
    app.change()?;
    unsafe {
        #[cfg(windows)]
        SendMessageW(app.h, WM_SYSCOMMAND, SC_RESTORE as usize, 0);
        #[cfg(target_os = "macos")]
        ShowWindow(app.h, SW_RESTORE);
    }
    #[cfg(windows)]
    pump(app, 100)?;
    #[cfg(target_os = "macos")]
    wait_for_panel_state(app, false)?;
    settle_thumbs(app)?;
    assert_ok(pos(app.h) == panel && app.ui.visible_images.contains(&added), "最小化期间的新截图未在还原后显示")?;
    unsafe {
        #[cfg(windows)]
        SendMessageW(app.h, WM_SYSCOMMAND, SC_MINIMIZE as usize, 0);
        #[cfg(target_os = "macos")]
        ShowWindow(app.h, SW_MINIMIZE);
    }
    #[cfg(windows)]
    pump(app, 60)?;
    #[cfg(target_os = "macos")]
    wait_for_panel_state(app, true)?;
    app.open(Page::Rack)?;
    #[cfg(target_os = "macos")]
    wait_for_panel_state(app, false)?;
    assert_ok(unsafe { IsIconic(app.h) == 0 && IsWindowVisible(app.h) != 0 }, "从最小化窗口切换到挂架后仍最小化")?;
    #[cfg(windows)]
    assert_ok(
        style(app.h) & (WS_EX_APPWINDOW | WS_EX_TOOLWINDOW | WS_EX_TOPMOST) == WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
        "挂架产生任务栏项",
    )?;
    #[cfg(target_os = "macos")]
    assert_ok(native::panel_status(app.h, false), "挂架意外产生了普通窗口")?;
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
                assert_ok(
                    visible(),
                    &format!(
                        "切回外观页未恢复挂架预览，面板活动={}，工具箱活动={}",
                        app.panel_active(),
                        unsafe { GetActiveWindow() == tool }
                    ),
                )?;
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
