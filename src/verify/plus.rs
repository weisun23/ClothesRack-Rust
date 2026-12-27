//! 新功能在隔离桌面操作实际应用窗口，所有输入来自本进程合成的记录。
use super::*;
fn mouse(app: &mut App, msg: u32, ctrl: bool, x: i32, y: i32) -> io::Result<()> {
    app.mouse(&MSG { hwnd: app.h, message: msg, wParam: if ctrl { 8 } else { 0 }, ..unsafe { zeroed() } }, x, y)
}
fn bounds(app: &App, a: Act) -> io::Result<Area> {
    app.ui
        .hits
        .iter()
        .find(|(r, b)| *b == a && r.h > 0)
        .map(|(r, _)| *r)
        .ok_or_else(|| io::Error::other(format!("没有命中区 {a:?}")))
}
fn snap(app: &App, name: &str) -> io::Result<()> {
    app.frame.as_ref().ok_or_else(|| io::Error::other("缺少窗口帧"))?.save(&app.root.join(format!("{name}.png")))
}
pub(super) fn files_ready(app: &mut App) -> io::Result<()> {
    let start = Instant::now();
    while app.file_job.is_some() && start.elapsed() < Duration::from_secs(20) {
        app.poll_files()?;
        std::thread::sleep(Duration::from_millis(5))
    }
    assert_ok(app.file_job.is_none(), "文件任务超时")
}
/// 使用与产品相同的挂架绘制路径生成文档演示。所有挂件均来自本轮合成资料。
fn rack_gallery(app: &mut App) -> io::Result<()> {
    let path = app.root.join("挂架演示-4.4.gif");
    let file = fs::File::create_new(path)?;
    let mut enc = gif::Encoder::new(file, 960, 214, &[]).map_err(io::Error::other)?;
    enc.set_repeat(gif::Repeat::Infinite).map_err(io::Error::other)?;
    let saved = app.s.clone();
    let old = app.ui.row;
    app.s.rack_focus = false;
    app.s.hover = false;
    app.s.reduce_motion = true;
    app.s.rack_mut().rods[1].marker = Some(0xff3173b4);
    app.open(Page::Rack)?;
    app.timer(PULSE, 0);
    app.slide = None;
    app.paint()?;
    settle_thumbs(app)?;
    for (id, row, minimal, caption) in [
        (1, 0, false, "01    悬停时放大缩略图"),
        (13, 1, false, "02    移到另一根杆，挂点保持不动"),
        (15, 2, false, "03    更换整架材质"),
        (14, 1, true, "04    极简模式与挂杆标识色"),
    ] {
        app.s.theme = id;
        app.s.minimal_rack = minimal;
        app.ui.reset_sprites();
        app.ui.row = row;
        app.ui.hovered = None;
        app.ui.lift = 0.;
        app.paint()?;
        let target = bounds(app, Act::Card(row, 1))?;
        for i in 0..9 {
            let mut c = Canvas::new(960, 214)?;
            c.clear(if id == 15 { 0xff25334b } else { 0xffedf3fa });
            let hover = (1..=7).contains(&i);
            app.ui.hovered = hover.then_some((row, 1));
            app.ui.lift = [0., 0.25, 0.6, 0.9, 1., 1., 0.7, 0.35, 0.][i];
            app.paint()?;
            let rendered = app.frame.as_ref().ok_or_else(|| io::Error::other("缺少挂架帧"))?;
            let h = rendered.h * 960 / rendered.w;
            c.smoothing(true);
            c.blit(rendered, rect(0, 0, 960, h));
            if hover {
                let k = app.dpi * 960. / rendered.w as f32;
                let x = ((target.x + target.w / 2) as f32 * k) as i32;
                let y = ((target.y + target.h / 2) as f32 * k) as i32;
                let p = [
                    (x, y),
                    (x + 2, y + 18),
                    (x + 7, y + 13),
                    (x + 12, y + 21),
                    (x + 15, y + 19),
                    (x + 10, y + 11),
                    (x + 16, y + 10),
                    (x, y),
                ];
                c.stroke(&p, 4., 0xfffefefe);
                c.stroke(&p, 2., 0xff1f334b);
            }
            let tone = if id == 15 { 0xffedf6ff } else { INK };
            c.literal(caption, rect(32, 165, 710, 31), 17, tone, true, false);
            c.literal(
                if minimal { "极简模式" } else { MATERIALS[id].name },
                rect(760, 165, 172, 31),
                15,
                tone,
                false,
                true,
            );
            let mut rgb = Vec::with_capacity(960 * 214 * 3);
            for &p in c.pixels() {
                rgb.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8])
            }
            let mut frame = gif::Frame::from_rgb_speed(960, 214, &rgb, 12);
            frame.delay = match i {
                0 => 37,
                4 => 90,
                8 => 18,
                _ => 6,
            };
            enc.write_frame(&frame).map_err(io::Error::other)?;
        }
    }
    enc.into_inner().map_err(io::Error::other)?.sync_all()?;
    app.ui.row = old;
    app.ui.lift = 0.;
    app.ui.hovered = None;
    app.s = saved;
    app.ui.reset_sprites();
    app.close();
    Ok(())
}

fn rack_actions(app: &mut App, report: &mut fs::File) -> io::Result<()> {
    app.s.theme = 12;
    app.s.rack_focus = true;
    app.s.hover = false;
    app.s.reduce_motion = true;
    app.ui.row = 0;
    app.open(Page::Rack)?;
    app.timer(PULSE, 0);
    app.slide = None;
    app.paint()?;
    settle_thumbs(app)?;
    app.s.minimal_rack = true;
    app.s.rack_mut().rods[0].marker = Some(0xff28a393);
    app.paint()?;
    snap(app, "极简挂架")?;
    app.s.minimal_rack = false;
    app.s.rack_mut().rods[0].marker = None;
    let pin = bounds(app, Act::RackPick(9))?;
    let (px, py) = (pin.x + pin.w / 2, pin.y + pin.h / 2);
    mouse(app, WM_LBUTTONDOWN, false, px, py)?;
    mouse(app, WM_LBUTTONUP, false, px, py)?;
    app.away = Some(Instant::now() - Duration::from_secs(40));
    app.pulse()?;
    assert_ok(app.ui.page == Page::Rack && app.ui.stay_open, "临时固定未生效")?;
    snap(app, "挂架临时固定")?;
    // 验证透明处让出系统点击，同时保留绳子周围 12 像素的文件投放区。
    let frame = app.frame.as_ref().unwrap();
    let sample = |x: i32, y: i32| {
        let (dx, dy) = ((x as f32 * app.dpi) as usize, (y as f32 * app.dpi) as usize);
        frame.pixels()[dy * frame.w as usize + dx] >> 24
    };
    let w = (frame.w as f32 / app.dpi).round() as i32;
    let target = crate::model::height(app.s.theme, 0, 0.5, 0.5, 0., app.s.spacing()).round() as i32;
    assert_ok(sample(w / 2, 3) == 0, "固定时透明处挡住下层窗口")?;
    assert_ok(sample(w / 2, target - 9) > 0 && sample(px, py) > 0, "固定后绳子或图钉不能接收点击")?;
    let mut ui = desk::Ui::default();
    ui.page = Page::Rack;
    ui.stay_open = true;
    for scale in [1., 1.25, 1.5, 2.] {
        let mut sample = Canvas::new((1060. * scale) as i32, (340. * scale) as i32)?;
        sample.scale(scale);
        ui.scale = scale;
        ui.rack(&mut sample, &app.s, 1060, 340)?;
        let alpha =
            |row: i32| sample.pixels()[(row as f32 * scale) as usize * sample.w as usize + sample.w as usize / 2] >> 24;
        assert_ok(alpha(3) == 0 && alpha(target - 11) > 0, &format!("挂架透明区与投放区缩放异常 {scale}"))?;
    }
    let first = bounds(app, Act::Card(0, 0))?;
    mouse(app, WM_MOUSEMOVE, false, first.x + 22, first.y + 23)?;
    app.event(&MSG { hwnd: app.h, message: windows_sys::Win32::UI::Controls::WM_MOUSELEAVE, ..unsafe { zeroed() } })?;
    assert_ok(app.ui.hovered.is_none() && app.ui.hot == Act::None, "固定时移出挂件仍有悬停")?;
    app.key(27)?;
    assert_ok(app.ui.page == Page::Hidden && !app.ui.stay_open, "关闭后未解除本次固定")?;
    app.open(Page::Rack)?;
    app.timer(PULSE, 0);
    app.slide = None;
    app.paint()?;
    let before = app.s.rack().clone();
    let first = bounds(app, Act::Card(0, 0))?;
    let second = bounds(app, Act::Card(0, 1))?;
    assert_ok(bounds(app, Act::Card(1, 0)).is_err(), "单杆专注泄露后排挂件")?;
    let (x, y) = (first.x + first.w / 2, first.y + first.h / 2);
    mouse(app, WM_LBUTTONDOWN, true, x, y)?;
    assert_ok(app.ui.rack_selection.len() == 1, "Ctrl+点击没有选择")?;
    app.key(27)?;
    assert_ok(app.ui.rack_selection.is_empty() && app.ui.page == Page::Rack, "Esc 应先取消选中")?;
    let (l, t) = (first.x - 5, first.y + first.h + 10);
    mouse(app, WM_LBUTTONDOWN, true, l, t)?;
    mouse(app, WM_MOUSEMOVE, true, second.x + second.w - 5, second.y + 6)?;
    app.paint()?;
    snap(app, "挂架框选")?;
    mouse(app, WM_LBUTTONUP, true, second.x + second.w - 5, second.y + 6)?;
    assert_ok(app.picked_rack() == before.rods[0].items[..2], "选区多选范围错误")?;
    assert_ok(bounds(app, Act::RackPick(8))?.w > 30, "多选后缺少导出入口")?;
    snap(app, "挂架多选")?;
    app.action(Act::RackPick(3))?;
    assert_ok(
        records::load(&app.root)?.rack().bundles.len() == 1 && bounds(app, Act::Card(0, 1)).is_err(),
        "合组没有持久化或未收拢",
    )?;
    let cover = bounds(app, Act::Card(0, 0))?;
    mouse(app, WM_MOUSEMOVE, false, cover.x + 20, cover.y + 20)?;
    app.paint()?;
    let card = bounds(app, Act::Card(0, 1))?;
    mouse(app, WM_MOUSEMOVE, false, card.x + 12, card.y + 12)?;
    app.paint()?;
    assert_ok(app.ui.fan.is_some() && bounds(app, Act::Card(0, 1))? == card, "移向组内下一张后浮层收起")?;
    snap(app, "挂架分组")?;
    app.action(Act::Undo)?;
    assert_ok(app.s.rack() == &before, "撤销分组未恢复")?;
    app.s.rack_focus = false;
    app.ui.hovered = None;
    app.ui.hot = Act::None;
    app.paint()?;
    settle_thumbs(app)?;
    let a = bounds(app, Act::Card(0, 0))?;
    let b = bounds(app, Act::Card(0, 1))?;
    mouse(app, WM_LBUTTONDOWN, true, a.x + 12, a.y + 12)?;
    mouse(app, WM_LBUTTONDOWN, true, b.x + 12, b.y + 12)?;
    let picked = app.picked_rack();
    assert_ok(picked.len() == 2, "跨杆前多选丢失")?;
    let target = bounds(app, Act::Card(1, 1))?;
    let col = target.x + 2;
    let w = (app.area.w as f32 / app.dpi) as i32;
    let row = model::height(app.s.theme, 1, col as f32 / w as f32, 0.5, 0., app.s.spacing()) as i32;
    mouse(app, WM_LBUTTONDOWN, false, a.x + 14, a.y + 14)?;
    mouse(app, WM_MOUSEMOVE, false, col, row)?;
    mouse(app, WM_LBUTTONUP, false, col, row)?;
    assert_ok(app.s.rack().rods[1].items.get(1..3) == Some(&picked[..]), "多选跨杆未按落点插入")?;
    app.action(Act::Undo)?;
    assert_ok(app.s.rack() == &before, "撤销移动未恢复")?;
    app.action(Act::Row(0))?;
    let original = app.s.images.clone();
    let basket = bounds(app, Act::Go(Page::Images))?;
    app.drag_card(0, 0, basket.x + 20, basket.y + 24, true)?;
    assert_ok(
        app.s.rack().rods[0].items.len() == 2
            && app.s.images == original
            && original.iter().all(|p| Path::new(p).is_file()),
        "放入篮子误删原件",
    )?;
    app.action(Act::Undo)?;
    let note = Item::Note(app.s.texts[0].id.clone());
    app.s.rack_mut().place(note.clone(), 0, 0);
    app.paint()?;
    let env = bounds(app, Act::Go(Page::Texts))?;
    app.drag_card(0, 0, env.x + 18, env.y + 23, true)?;
    assert_ok(app.s.rack().locate(&note).is_none() && app.s.texts[0].id == note.path(), "放回信封误删文字")?;
    app.s.rack_mut().rods[0].collapsed = true;
    app.change()?;
    assert_ok(bounds(app, Act::Card(0, 0)).is_err() && bounds(app, Act::Row(0)).is_ok(), "折叠杆命中不正确")?;
    app.action(Act::Row(0))?;
    assert_ok(bounds(app, Act::Card(0, 0)).is_ok(), "点击杆名无法展开")?;
    writeln!(report, "通过 Ctrl 多选、拖框、取消、叠放展开、跨杆按落点插入、撤销、折叠与投回篮子和信封")
}

fn workspace(app: &mut App, report: &mut fs::File) -> io::Result<()> {
    app.s.tags.insert(app.s.images[0].clone(), "工作 报告".into());
    app.launcher()?;
    assert_ok(
        app.ui.launcher.is_some() && app.ui.hits.iter().all(|(_, a)| !matches!(a, Act::Entry(_))),
        "快捷启动首屏显示历史",
    )?;
    snap(app, "快捷启动")?;
    let field = app.search_field.unwrap().0;
    for (value, kind) in [("= (48+2)*8", 0), ("#报告", 1), ("jsq", 2), ("pingmuchizi", 3)] {
        unsafe {
            SetWindowTextW(field, wide(value).as_ptr());
        }
        app.search_tick()?;
        let panel = app.ui.launcher.as_ref().unwrap();
        let row = panel.rows.first();
        let pass = match kind {
            0 => matches!(row,Some(launcher::Target::Answer(s)) if s=="400"),
            1 => matches!(row,Some(launcher::Target::Record(Item::Image(p))) if p==&app.s.images[0]),
            _ => !panel.rows.is_empty(),
        };
        assert_ok(pass, &format!("启动检索失败 {value}"))?;
        if kind == 0 {
            app.ui.searching = false;
            app.paint()?;
            snap(app, "快捷计算")?;
            app.ui.searching = true;
        }
    }
    app.close();
    app.scan_disk(0)?;
    files_ready(app)?;
    snap(app, "存储管理")?;
    assert_ok(
        app.ui
            .hits
            .iter()
            .filter(|(r, a)| matches!(a, Act::DiskRow(_)) && hit(&app.ui.hits, r.x + 20, r.y + 12) == *a)
            .count()
            == 4,
        "大小排序后首屏应有四行可点击的存储记录",
    )?;
    app.disk_action(Act::Disk(4))?;
    assert_ok(app.ui.hits.iter().filter(|(_, a)| matches!(a, Act::DiskRow(_))).count() == 4, "截图分类缺少记录")?;
    app.scan_disk(2)?;
    files_ready(app)?;
    let note = Item::Note(app.s.texts[0].id.clone());
    storage::remember_removed(&app.root, &app.s, std::slice::from_ref(&note))?;
    assert_ok(!app.root.join("removed-records.json").exists(), "回收站未授权时写入历史")?;
    app.s.trash_days = 7;
    storage::remember_removed(&app.root, &app.s, std::slice::from_ref(&note))?;
    app.s.forget(std::slice::from_ref(&note));
    app.save()?;
    app.scan_disk(9)?;
    snap(app, "记录回收站")?;
    app.disk_action(Act::DiskPick(0))?;
    assert_ok(
        app.s.texts.iter().any(|v| v.id == note.path()) && !app.root.join("removed-records.json").exists(),
        "回收记录还原失败",
    )?;
    app.close();
    writeln!(report, "通过 快捷启动、计算、标签和拼音搜索、磁盘扫描、记录回收默认关闭与手动恢复")
}

fn project(app: &mut App, report: &mut fs::File) -> io::Result<()> {
    let a = rect(0, 0, 1366, 768);
    let mut img = Canvas::new(a.w, a.h)?;
    img.clear(0xffe7eff9);
    let sample = Canvas::load(&app.s.images[0], 1024)?;
    img.blit(&sample, rect(230, 80, 880, 530));
    let mut ed = Editor::new(img, false);
    ed.area = rect(230, 80, 880, 530);
    app.show_editor(ed, a, 1.)?;
    for (kind, start, end) in [(18, (483, 182), (706, 405)), (19, (275, 177), (905, 444)), (4, (988, 482), (728, 338))]
    {
        app.edit_action(Act::Mark(kind))?;
        mouse(app, WM_LBUTTONDOWN, false, start.0, start.1)?;
        mouse(app, WM_MOUSEMOVE, false, end.0, end.1)?;
        mouse(app, WM_LBUTTONUP, false, end.0, end.1)?;
    }
    app.ed.as_mut().unwrap().signature("内部预览 · 2026", 0)?;
    app.paint()?;
    snap(app, "聚光灯与放大标注")?;
    let path = app.root.join("测试工程.rackshot");
    let ed = app.ed.as_ref().unwrap();
    let stamp = ed.stamp()?;
    tools::save_bytes(&path, &ed.project_bytes()?)?;
    let mut opened = Editor::open_project(&path, a.w, a.h)?;
    assert_ok(
        opened.current_size() == (880, 530) && opened.export()?.pixels() == ed.export()?.pixels(),
        "工程重开丢失裁剪或标注",
    )?;
    opened.beautify(0)?;
    app.close();
    app.show_editor(opened, a, 1.)?;
    snap(app, "截图美化")?;
    app.close();
    files::verify_stamp(&app.root, &app.s.images[..3], stamp)?;
    let mut screen = Canvas::new(a.w, a.h)?;
    screen.clear(0xffe7eff9);
    screen.blit(&sample, rect(230, 80, 880, 530));
    let mut e = Editor::new(screen, false);
    e.ruler = true;
    app.show_editor(e, a, 1.)?;
    mouse(app, WM_LBUTTONDOWN, false, 270, 125)?;
    mouse(app, WM_MOUSEMOVE, false, 670, 425)?;
    mouse(app, WM_LBUTTONUP, false, 670, 425)?;
    app.paint()?;
    assert_ok(app.ed.as_ref().unwrap().measure_label().contains("500.0 px"), "标尺长度错误")?;
    snap(app, "屏幕尺子")?;
    app.close();
    writeln!(report, "通过 编辑器真实命中、工程重开、批量批注、背景美化、屏幕尺子 3-4-5 长度")
}

/// 在隔离桌面只给当前线程的确认框发回车，确认危险操作默认取消，且不影响主窗口。
fn verify_cancel(app: &App, report: &mut fs::File) -> io::Result<()> {
    // 系统任务对话框会在返回前继续分发线程消息，测试结果不能借消息队列传回。
    thread_local! {
        static ENTER: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    }
    unsafe extern "system" fn cancel_dialog(_: HWND, _: u32, id: usize, _: u32) {
        let dialog = GetActiveWindow();
        if dialog.is_null() || GetWindowThreadProcessId(dialog, null_mut()) != GetCurrentThreadId() {
            return;
        }
        let mut class = [0u16; 48];
        let n = GetClassNameW(dialog, class.as_mut_ptr(), class.len() as i32);
        if String::from_utf16_lossy(&class[..n.max(0) as usize]) != "#32770" {
            return;
        }
        let focus = GetFocus();
        if ENTER.get().is_some() || focus.is_null() || (IsChild(dialog, focus) == 0 && focus != dialog) {
            // 没有处理回车时关闭并报告失败，不能把超时关闭当作取消成功。
            ENTER.set(Some(false));
            KillTimer(null_mut(), id);
            PostMessageW(dialog, WM_CLOSE, 0, 0);
        } else {
            // 任务对话框的焦点可能在无控件编号的容器上，直接验证用户按下回车的结果。
            ENTER.set(Some(true));
            PostMessageW(focus, WM_KEYDOWN, VK_RETURN as usize, 1);
        }
    }
    unsafe {
        ENTER.set(None);
        let timer = SetTimer(null_mut(), 0, 325, Some(cancel_dialog));
        assert_ok(timer != 0, "无法启动确认框检查")?;
        let ok = confirm("确认取消本次合成测试？");
        KillTimer(null_mut(), timer);
        assert_ok(ENTER.take() == Some(true), "原生确认框未响应默认回车")?;
        assert_ok(!ok, "原生确认框按回车意外提交")?;
        assert_ok(IsWindow(app.h) != 0, "关闭确认框关闭了主窗口")?;
        writeln!(report, "通过 原生确认框显示、回车默认取消且不提交，主窗口保留")
    }
}

fn visuals(app: &mut App, report: &mut fs::File) -> io::Result<()> {
    app.open(Page::Settings)?;
    app.preference_page(0)?;
    verify_cancel(app, report)?;
    let area = app.area;
    let before = fs::read(app.root.join("state.json"))?;
    let click = |app: &mut App, a| -> io::Result<()> {
        let b = bounds(app, a)?;
        let (x, y) = (b.x + b.w / 2, b.y + b.h / 2);
        assert_ok(hit(&app.ui.hits, x, y) == a, &format!("控件不可达 {a:?}"))?;
        mouse(app, WM_LBUTTONDOWN, false, x, y)?;
        mouse(app, WM_LBUTTONUP, false, x, y)
    };
    click(app, Act::Visual)?;
    click(app, Act::VisualChoice(1))?;
    click(app, Act::VisualChoice(13))?;
    click(app, Act::VisualChoice(21))?;
    snap(app, "配色字号预览")?;
    app.key(27)?;
    assert_ok(
        app.ui.visual_edit.is_none() && before == fs::read(app.root.join("state.json"))?,
        "预览取消后修改了设置",
    )?;
    click(app, Act::Visual)?;
    for n in [1, 13, 21, 32] {
        click(app, Act::VisualChoice(n))?
    }
    let updated = records::load(&app.root)?;
    assert_ok(
        !updated.linked() && updated.accent == desk::ACCENTS[1].1 && updated.font_scale == 110 && updated.compact_panel,
        "界面试选没有保存",
    )?;
    for follow in [true, false] {
        click(app, Act::Visual)?;
        click(app, Act::VisualChoice(6))?;
        click(app, Act::VisualChoice(32))?;
        let saved = records::load(&app.root)?;
        assert_ok(saved.linked() == follow && saved.accent == updated.accent, "切换界面联动覆盖了手选强调色")?;
    }
    app.open(Page::Themes)?;
    let old = (app.s.theme, app.s.line_width, app.s.line_curve);
    let state = fs::read(app.root.join("state.json"))?;
    for save in [false, true] {
        click(app, Act::LineStyle)?;
        for n in [50, 2, 13, 21, 32, 40] {
            click(app, Act::LineChoice(n))?;
        }
        snap(app, "自定义绳线预览")?;
        if save {
            click(app, Act::LineChoice(52))?;
            let saved = records::load(&app.root)?;
            assert_ok(
                saved.theme == 11
                    && saved.line_width == 12
                    && saved.line_curve == -20
                    && saved.line_clip == 2
                    && saved.line_braid,
                "应用绳线没有保存所选参数",
            )?;
        } else {
            app.key(27)?;
            assert_ok(
                app.ui.line_edit.is_none()
                    && old == (app.s.theme, app.s.line_width, app.s.line_curve)
                    && state == fs::read(app.root.join("state.json"))?,
                "取消绳线预览污染了实际设置",
            )?;
        }
    }
    app.open(Page::Settings)?;
    app.action(Act::Minimize)?;
    assert_ok(unsafe { IsIconic(app.h) != 0 }, "主面板无法最小化")?;
    unsafe {
        ShowWindow(app.h, SW_RESTORE);
    }
    for tab in 0..desk::TABS.len() {
        app.preference_page(tab)?;
        assert_ok(app.area == area, "切换设置项后主窗口位置漂移")?;
        for (r, a) in &app.ui.hits {
            assert_ok(
                hit(&app.ui.hits, r.x + r.w / 2, r.y + r.h / 2) == *a,
                &format!("紧凑模式设置命中错误 {tab} {a:?}"),
            )?
        }
        if tab == 0 || tab == 5 {
            snap(app, &format!("紧凑偏好-{tab}"))?
        }
    }
    for i in 0..13 {
        let w = 200 + i * 11;
        let h = [90, 350, 120, 195][i as usize % 4];
        let mut c = Canvas::new(w, h)?;
        c.clear(0xffd8efff);
        c.fill(rect(0, 0, w, 37), [0xff456ca4, 0xff386d59, 0xff834f88][i as usize % 3]);
        c.text(&format!("资料 {i}"), rect(12, 0, w - 24, 37), 16, WHITE, true, false);
        for j in 0..(h - 36) / 24 {
            c.rounded(rect(18, 52 + 24 * j, w - 46 - (j * 13) % 90, 9), 4, 0xff9cb8d8);
        }
        let path = records::save_picture(&app.root, &c)?;
        app.s.collect(path, true, false);
    }
    app.open(Page::Images)?;
    let chosen = app.ui.list[0].clone();
    app.action(Act::Select(0))?;
    for view in [4, 5, 6] {
        app.set_basket_view(view)?;
        settle_thumbs(app)?;
        let rects: Vec<_> =
            app.ui.hits.iter().filter_map(|(b, a)| if matches!(a, Act::Entry(_)) { Some(*b) } else { None }).collect();
        assert_ok(
            rects.len() == desk::VIEW_SIZES[view] && rects.iter().any(|b| b.h != rects[0].h),
            "瀑布流首屏数量或高度错误",
        )?;
        for (i, b) in rects.iter().enumerate() {
            assert_ok(
                b.y >= 145 && b.y + b.h < 461 && hit(&app.ui.hits, b.x + b.w / 2, b.y + b.h / 2) == Act::Entry(i),
                "瀑布流卡片越界或位置错误",
            )?;
            for c in &rects[..i] {
                assert_ok(
                    b.x >= c.x + c.w || c.x >= b.x + b.w || b.y >= c.y + c.h || c.y >= b.y + b.h,
                    "瀑布流卡片重叠",
                )?
            }
        }
        assert_ok(app.ui.selected.contains(&0) && app.ui.list[0] == chosen, "改变瀑布流密度后丢失选择")?;
        snap(app, &format!("瀑布流-{view}"))?;
    }
    app.s.add_text("fn example() {\n    let value = 23;\n    println!(\"hello\");\n}".into());
    app.s.add_text("# 发布说明\n**本次更新**\n\n- 标注\n- 贴图\n\n> 在本机处理".into());
    app.open(Page::Texts)?;
    assert_ok(app.ui.page_size == 8 && bounds(app, Act::NotePreview(0)).is_ok(), "紧凑文字列表或预览按钮缺失")?;
    snap(app, "紧凑文字信封")?;
    app.close();
    writeln!(report, "通过 强调色、字体与密度试选、取消未写盘、设置最小化、10 页命中校验、瀑布流与选中保持")
}
pub(super) fn run(app: &mut App, report: &mut fs::File) -> io::Result<()> {
    let saved = app.s.clone();
    rack_gallery(app)?;
    writeln!(report, "通过 合成挂件导出切杆、悬停缩放、材质与极简挂架的 36 帧演示")?;
    rack_actions(app, report)?;
    workspace(app, report)?;
    project(app, report)?;
    visuals(app, report)?;
    // 仅用模拟工作线程结果测试异步消息，不打开或写入共享剪贴板。
    let seq = unsafe { GetClipboardSequenceNumber() };
    for (ticket, scene, group) in [
        (seq.wrapping_add(1), app.s.rack().id, app.group),
        (seq, app.s.rack().id.wrapping_add(1), app.group),
        (seq, app.s.rack().id, app.group + 1),
    ] {
        let task = std::thread::spawn(|| Some(Collected::Text("不应显示".into())));
        while !task.is_finished() {
            std::thread::yield_now()
        }
        app.paste_job = Some(PasteJob { sequence: ticket, scene, group, target: PasteTarget::New, task });
        app.finish_paste()?;
        assert_ok(app.pins.is_empty() && app.paste_job.is_none(), "场景、分组或序号改变时仍贴出了旧剪贴板")?;
    }
    let mut c = Canvas::new(112, 66)?;
    c.clear(0xffe85d31);
    c.data()[100] = 0xff123abc;
    let encoded = c.png()?;
    let task = std::thread::spawn(move || {
        let pic = native::decode_image(0xc001, &encoded)?;
        Some(Collected::Image(pic.w, pic.h, pic.pixels().to_vec()))
    });
    while !task.is_finished() {
        std::thread::yield_now()
    }
    app.paste_job = Some(PasteJob {
        sequence: unsafe { GetClipboardSequenceNumber() },
        scene: app.s.rack().id,
        group: app.group,
        target: PasteTarget::New,
        task,
    });
    app.finish_paste()?;
    assert_ok(app.pins.len() == 1 && app.pins[0].img.pixels() == c.pixels(), "后台解码图像与贴图像素不一致")?;
    app.pins.clear();
    writeln!(report, "通过 合成数据的异步贴图、图片逐像素回读、剪贴板序号和贴图组变化拦截，未打开系统剪贴板")?;
    let path = app.s.images[0].clone();
    app.read_image(Item::Image(path.clone()))?;
    files_ready(app)?;
    app.save_pins();
    app.pins.clear();
    app.begin_restore_pins()?;
    assert_ok(!app.deferred_pins.is_empty(), "贴图恢复未先保留索引")?;
    app.save_pins();
    let start = Instant::now();
    while app.restoring.is_some() && start.elapsed() < Duration::from_secs(10) {
        app.restore_next_pin()?;
        std::thread::sleep(Duration::from_millis(4))
    }
    assert_ok(
        app.deferred_pins.is_empty()
            && app.pins.len() == 1
            && app.pins[0].img.pixels() == Canvas::load(&path, 32768)?.pixels(),
        "异步恢复快照丢失内容",
    )?;
    app.pins.clear();
    app.save_pins();
    writeln!(report, "通过 启动异步恢复、恢复期间写入索引和像素回读")?;
    app.close();
    app.s = saved;
    app.invalidate_undo();
    app.save()
}
