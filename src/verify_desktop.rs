/// 两端都从实际生成的视频读取帧，检查定位后再次解码，不申请屏幕或麦克风权限。
fn verify_video_preview(app: &mut App, root: &Path, report: &mut fs::File) -> io::Result<()> {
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
    Ok(())
}

/// 临时资料验证搜索栏、收藏和区间选择，不访问桌面剪贴板。
fn verify_organize(app: &mut App, root: &Path, report: &mut fs::File) -> io::Result<()> {
    let saved = app.s.clone();
    app.open(Page::Texts)?;
    app.action(Act::Select(2))?;
    assert_ok(app.ui.focus == 2, "勾选后 F2 仍指向第 1 条")?;
    #[cfg(windows)]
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
    // 选择一段没有被夹子和缩略图覆盖的实体绳，避免不同屏幕宽度碰巧命中挂件。
    let w = (app.area.w as f32 / app.dpi) as i32;
    let (center, y) = (w / 4..w * 3 / 4)
        .find_map(|x| {
            let y = model::height(app.s.theme, 0, x as f32 / w as f32, 0.5, 0., app.s.spacing()) as i32;
            (hit(&app.ui.hits, x, y) == Act::None && app.ui.row_at(&app.s, x, y, w) == Some(0)).then_some((x, y))
        })
        .ok_or_else(|| io::Error::other("缺少可点击的锁定杆线"))?;
    row_event(app, WM_LBUTTONDOWN, center, y)?;
    assert_ok(!app.pulling, "已锁定杆仍在下拉")?;
    row_event(app, WM_LBUTTONUP, center, y + 202)?;
    assert_ok(app.ui.page == Page::Rack && app.s == state, "锁定杆拖回导致挂架收起或内容变化")?;
    let target_y = 15 + 2 * app.s.rod_gap;
    row_event(app, WM_LBUTTONDOWN, 45, 15)?;
    row_event(app, WM_MOUSEMOVE, 45, target_y)?;
    assert_ok(app.ui.row_drag == Some((0, Some(2))), "排序起点或落点未命中")?;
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
    #[cfg(windows)]
    assert_ok(unsafe { PostMessageW(h, OUTSIDE_SHOT, 0, 0) != 0 }, "外部点击消息入队失败")?;
    #[cfg(target_os = "macos")]
    unsafe {
        PostMessageW(h, OUTSIDE_SHOT, 0, 0);
    }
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
                    PostMessageW(app.h, windows_sys::Win32::UI::WindowsAndMessaging::WM_NULL, 0, 0);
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
    #[cfg(windows)]
    {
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
    }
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
    writeln!(report, "通过 按屏恢复选区、指针合成、截图历史前进和返回、历史禁用长图、调色后保留截图来源")?;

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
    #[cfg(windows)]
    {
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
    }
    #[cfg(target_os = "macos")]
    assert_ok(native::verify_pin_menu(menu), "贴图右键菜单过长或缺少操作")?;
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
    #[cfg(windows)]
    let link = folder.join("快捷方式.lnk");
    #[cfg(target_os = "macos")]
    let link = folder.join("测试应用.app");
    fs::write(&text, "示例原件")?;
    #[cfg(windows)]
    fs::write(&link, b"test fixture")?;
    #[cfg(target_os = "macos")]
    fs::create_dir(&link)?;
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
    assert_ok(app.drag_entered.is_some(), "拖入格式认可后未开始停留计时")?;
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
    #[cfg(windows)]
    // OLE 依次投递进入、离开和接收。两次同步重绘可能超过固定的 40ms，等实际接收消息结算后再检查顺序。
    let settle_drop = |app: &mut App| -> io::Result<()> {
        let until = Instant::now() + Duration::from_secs(3);
        let mut msg: MSG = unsafe { zeroed() };
        while unsafe { PeekMessageW(&mut msg, app.h, transfer::RECEIVE, transfer::RECEIVE, PM_NOREMOVE) } != 0 {
            assert_ok(Instant::now() < until && app.dispatch(Some(until))?, "拖放接收超时")?;
        }
        Ok(())
    };
    #[cfg(target_os = "macos")]
    let settle_drop = |app: &mut App| -> io::Result<()> {
        let until = Instant::now() + Duration::from_secs(3);
        while transfer::pending_drop() {
            assert_ok(Instant::now() < until && app.dispatch(Some(until))?, "拖放接收超时")?;
        }
        // 合成投放不移动运行机的鼠标。等待系统图标时用应用的临时固定，避免触发离开挂架后的自动收起。
        assert_ok(app.ui.page == Page::Rack, "拖放结果未回到挂架")?;
        if !app.ui.stay_open {
            app.action(Act::RackPick(9))?;
        }
        settle_thumbs(app)?;
        assert_ok(app.ui.stay_open && app.ui.page == Page::Rack, "等待图标期间固定挂架意外关闭")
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
    #[cfg(target_os = "macos")]
    assert_ok(
        [&text, &link, &folder]
            .into_iter()
            .all(|name| app.ui.cache.get(name).is_some_and(|pic| pic.pixels().iter().any(|p| p >> 24 != 0))),
        "访达文件、应用或文件夹缺少图标像素",
    )?;
    let first = point(200, 35, app.dpi);
    assert_ok(transfer::verify_drop(app.h, first, &[&text], None, true)? != 0, "跨杆文件未提交")?;
    settle_drop(app)?;
    assert_ok(app.s.rack().locate(&Item::File(text.clone())) == Some((0, 0)), "跨杆拖放未按落点插入")?;
    assert_ok(transfer::verify_drop(app.h, target, &[], Some("https://example.org/new"), true)? != 0, "网址未提交")?;
    settle_drop(app)?;
    assert_ok(app.s.rack().rods[1].items[0] == Item::Link("https://example.org/new".into()), "网页拖入顺序错误")?;
    #[cfg(windows)]
    let kept = fs::read(&link)? == b"test fixture";
    #[cfg(target_os = "macos")]
    let kept = Path::new(&link).is_dir() && fs::read_dir(&link)?.next().is_none();
    assert_ok(Path::new(&folder).is_dir() && fs::read_to_string(&text)? == "示例原件" && kept, "外部文件被改写")?;
    app.close();
    settle_thumbs(app)?;
    writeln!(report, "通过 文件列表和网址对象、边缘取消、杆间拒绝、文件夹、应用样本、重复项、跨杆落点和原件保护")?;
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
    #[cfg(target_os = "macos")]
    {
        // Mac 只收系统截图，普通图片即使出现在截图目录也不能入库。
        let mut ordinary = Canvas::new(100, 80)?;
        ordinary.clear(0xff489233);
        ordinary.save(&dir.join("普通照片.png"))?;
        mark_screenshot(&valid)?;
    }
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
