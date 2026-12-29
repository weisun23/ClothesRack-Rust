/// 使用合成的中英文和表格检查本机 OCR、选区变化、遮挡、翻译和搜索。
fn verify_ocr(app: &mut App, root: &Path, report: &mut fs::File) -> io::Result<()> {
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
    let sample = root.join("表格截图.png");
    table.save(&sample)?;
    app.direct_tool(120)?;
    app.toolbox.as_mut().unwrap().identify_table(vec![sample.to_string_lossy().into_owned(); 2], None)?;
    tools::check_ocr_table(app)?;
    writeln!(report, "通过 多张真实 OCR 表格合并、相同首行保留、原图切换与网格对照")?;
    let mut redacted = Canvas::new(750, 250)?;
    redacted.clear(WHITE);
    redacted.text("138 0000 0000", rect(16, 30, 700, 100), 54, INK, true, false);
    let result = records::recognize_selection(redacted.pixels().to_vec(), redacted.w, redacted.h, false)?;
    assert_ok(!result.masks.is_empty(), "手机号码示例未识别遮挡位置")?;
    writeln!(report, "通过 本机选区识别、中文行列位置和模拟号码遮挡")?;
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
    wait_result(app)?;
    app.ed.as_mut().unwrap().area.x += 3;
    app.poll_selection()?;
    assert_ok(app.ed.as_ref().unwrap().flash.contains("选区已变化"), "旧选区识别覆盖了当前画面")?;
    app.ed.as_mut().unwrap().area.x -= 3;
    app.edit_action(Act::Cover)?;
    wait_result(app)?;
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
    tools::verify_ocr(app, &file)?;
    writeln!(report, "通过 工具箱离线提字、原图与文字回读、英译覆盖和独立翻译窗口")?;
    app.extract_text(file)?;
    let until = Instant::now() + Duration::from_secs(40);
    while app.ocr_task.as_ref().is_some_and(|t| !t.is_finished()) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10))
    }
    assert_ok(app.ocr_task.as_ref().is_some_and(|t| t.is_finished()), "单图识别超时")?;
    #[cfg(windows)]
    unsafe {
        PostThreadMessageW(GetCurrentThreadId(), WM_KEYDOWN, 27, 0);
    }
    app.poll_ocr()?;
    assert_ok(app.ocr_task.is_none() && app.s.texts.is_empty(), "单图取消改变了历史")?;
    writeln!(report, "通过 本机 OCR 中文、数字、多行文字、带空格路径、双关键词检索和单图取消")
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
    #[cfg(windows)]
    {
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
    }
    #[cfg(target_os = "macos")]
    {
        assert_ok(native::verify_hotkey(), "快捷键录入或清除失败")?;
        writeln!(report, "通过 原生快捷键 F1、组合键和退格清除，未修改系统快捷键")?;
    }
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
    // 取样选在色带的纯色留白中。字体回退和字形宽度会让标题所在位置混入抗锯齿文字像素。
    let (x, y) = (r.x + 34, r.y + 53);
    assert_ok(expected.pixels()[53 * r.w as usize + 34] == 0xff1e5072, "测试取色点不是纯色底图")?;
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
    assert_ok(
        value == "#1E5072" && ed.sampled_color(true).unwrap().1 == "rgb(30, 80, 114)",
        &format!("取色值与原图不符，合成样本={value}，取样点={:?}", ed.pointer),
    )?;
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
    #[cfg(windows)]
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
    #[cfg(windows)]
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
    #[cfg(windows)]
    {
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
        assert_ok(before == target && during == target, "长图选框挡住了底层窗口")?;
        writeln!(report, "通过 隔离窗口定向滚动、到底和移位停滚")?;
    }
    #[cfg(target_os = "macos")]
    {
        // 验收时不得向测试机上其他应用发送滚轮。没有绑定目标时必须安全停滚。
        app.scroll_auto = true;
        app.auto_scroll()?;
        assert_ok(!app.scroll_auto, "没有目标窗口时仍在自动滚动")?;
    }
    app.scroll_action(Act::Collapse)?;
    assert_ok(app.scroll_collapsed && app.area.h < bar.h, "长图面板未折叠")?;
    app.scroll_action(Act::Collapse)?;
    app.resize_scroll(false, -0.15)?;
    app.resize_scroll(false, 0.15)?;
    assert_ok(!app.scroll_collapsed && app.area == bar, "长图面板缩放后位置或尺寸错误")?;
    writeln!(report, "通过 长图预览折叠与缩放")?;
    unsafe {
        DestroyWindow(target);
    }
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
