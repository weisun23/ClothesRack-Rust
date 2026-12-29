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
