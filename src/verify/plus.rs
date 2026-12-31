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
pub(super) fn snap(app: &App, name: &str) -> io::Result<()> {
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

/// 原生菜单运行嵌套消息循环。只向隔离线程的焦点控件投递按键，超时取消。
pub(super) fn choose_first(h: HWND, open: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
    thread_local! {
        static ROUND:std::cell::Cell<usize>=const{std::cell::Cell::new(0)};
        static SELECTED:std::cell::Cell<usize>=const{std::cell::Cell::new(0)};
    }
    unsafe extern "system" fn selection(h: HWND, m: u32, w: usize, l: isize, _: usize, _: usize) -> isize {
        if m == WM_MENUSELECT && l != 0 {
            SELECTED.set(w & 0xffff);
        }
        windows_sys::Win32::UI::Shell::DefSubclassProc(h, m, w, l)
    }
    unsafe extern "system" fn select(_: HWND, _: u32, id: usize, _: u32) {
        let mut gui = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..zeroed() };
        let ready = GetGUIThreadInfo(GetCurrentThreadId(), &mut gui) != 0;
        let h = gui.hwndMenuOwner;
        let step = ROUND.get();
        ROUND.set(step + 1);
        if step >= 2 || !ready || h.is_null() || GetWindowThreadProcessId(h, null_mut()) != GetCurrentThreadId() {
            KillTimer(null_mut(), id);
            EndMenu();
        } else {
            let code = if step == 0 { VK_DOWN } else { VK_RETURN };
            let field = GetFocus();
            let info = 1 | ((MapVirtualKeyW(code as u32, MAPVK_VK_TO_VSC) as isize) << 16);
            PostMessageW(field, WM_KEYDOWN, code as usize, info);
            PostMessageW(field, WM_KEYUP, code as usize, info | 0xc0000000u32 as isize);
        }
    }
    ROUND.set(0);
    SELECTED.set(0);
    assert_ok(
        unsafe { windows_sys::Win32::UI::Shell::SetWindowSubclass(h, Some(selection), 1, 0) != 0 },
        "菜单选择监听失败",
    )?;
    let timer = unsafe { SetTimer(null_mut(), 0, 110, Some(select)) };
    assert_ok(timer != 0, "无法启动菜单验证")?;
    let result = open();
    unsafe {
        KillTimer(null_mut(), timer);
    }
    unsafe {
        windows_sys::Win32::UI::Shell::RemoveWindowSubclass(h, Some(selection), 1);
    }
    let steps = ROUND.get();
    let selected = SELECTED.get();
    assert_ok(steps == 2 && selected == 1, &format!("原生菜单未处理定位和确认 步数 {steps} 选择 {selected}"))?;
    result
}

/// 组合客户区坐标与 MSG.pt 验证随手记的移动与缩放，不移动系统指针。
pub(super) fn note_mouse(app: &mut App, message: u32, sx: i32, sy: i32) -> io::Result<()> {
    let q = app.composer.as_ref().ok_or_else(|| io::Error::other("定位期间随手记消失"))?;
    let frame = pos(q.h);
    let lp = ((sx - frame.x) as u16 as u32) | (((sy - frame.y) as u16 as u32) << 16);
    let msg = MSG { hwnd: q.h, message, lParam: lp as isize, pt: POINT { x: sx, y: sy }, ..unsafe { zeroed() } };
    assert_ok(app.event(&msg)?, "随手记未接收鼠标消息")
}

/// 原生编辑框、鼠标和键盘共用正式消息路径，避免把点击编辑退化成延迟复制。
pub(super) fn quick_notes(app: &mut App, report: &mut fs::File) -> io::Result<()> {
    let rack_click = |app: &mut App, a: Act| -> io::Result<()> {
        let b = bounds(app, a)?;
        for msg in [WM_LBUTTONDOWN, WM_LBUTTONUP] {
            mouse(app, msg, false, b.x + b.w / 2, b.y + b.h / 2)?;
        }
        Ok(())
    };
    let input = |app: &mut App, text: &str| -> io::Result<()> {
        let q = app.composer.as_ref().ok_or_else(|| io::Error::other("随手记未打开"))?;
        unsafe {
            SendMessageW(q.edit, 0xb1, 0, -1);
            SendMessageW(q.edit, 0xc2, 1, wide(&text.replace('\n', "\r\n")).as_ptr() as isize);
        }
        pump(app, 45)
    };
    let key = |app: &mut App, vk: usize, ctrl: bool| -> io::Result<()> {
        let edit = app.composer.as_ref().ok_or_else(|| io::Error::other("按键前便签已关闭"))?.edit;
        let mut keys = [0u8; 256];
        keys[17] = if ctrl { 128 } else { 0 };
        unsafe {
            assert_ok(SetKeyboardState(keys.as_ptr()) != 0, "按键模拟失败")?;
            assert_ok(PostMessageW(edit, WM_KEYDOWN, vk, 1) != 0, "便签按键投递失败")?;
        }
        pump(app, 45)?;
        unsafe {
            SetKeyboardState([0u8; 256].as_ptr());
        }
        Ok(())
    };
    let button = |app: &mut App, act: Act| -> io::Result<()> {
        let q = app.composer.as_ref().ok_or_else(|| io::Error::other("便签未显示"))?;
        let b =
            q.hits.iter().find(|(_, a)| *a == act).ok_or_else(|| io::Error::other(format!("便签缺少按钮 {act:?}")))?.0;
        let px = |v: i32| (v as f32 * q.k).round() as i32;
        let h = q.h;
        let lp = (px(b.x + b.w / 2) | (px(b.y + b.h / 2) << 16)) as isize;
        for msg in [WM_LBUTTONDOWN, WM_LBUTTONUP] {
            app.event(&MSG { hwnd: h, message: msg, lParam: lp, ..unsafe { zeroed() } })?;
        }
        Ok(())
    };
    let save_view = |app: &App, name: &str| -> io::Result<()> {
        let q = app.composer.as_ref().ok_or_else(|| io::Error::other("缺少便签窗口"))?;
        let frame = q.frame.as_ref().unwrap();
        let file = app.root.join(format!("{name}.png"));
        tools::snapshot_edits(q.h, frame, &[q.edit], &file)?;
        let h = pos(q.h);
        let e = pos(q.edit);
        let work = screen(h.x, h.y, true).0;
        assert_ok(
            work.hit(h.x, h.y)
                && work.hit(h.x + h.w - 1, h.y + h.h - 1)
                && h.hit(e.x, e.y)
                && h.hit(e.x + e.w - 1, e.y + e.h - 1),
            "便签窗口越界",
        )?;
        if app.ui.page == Page::Rack {
            let a = app.frame.as_ref().unwrap();
            // 保留完整工作区比例，便于从实拍核对居中和拖动后的位置。
            let mut composite = Canvas::new(a.w, a.h.max(work.y + work.h - app.area.y))?;
            composite.clear(if dark_mode(app.s.appearance) { 0xff202d43 } else { 0xfffcf4eb });
            composite.overlay(a, 0, 0);
            composite.overlay(&Canvas::load(&file.to_string_lossy(), 4096)?, h.x - app.area.x, h.y - app.area.y);
            composite.save(&app.root.join(format!("{name}-挂架.png")))?;
        }
        Ok(())
    };

    let hotkey = |app: &mut App| -> io::Result<()> {
        app.event(&MSG { hwnd: app.h, message: WM_HOTKEY, wParam: 32, ..unsafe { zeroed() } })?;
        pump(app, 35)
    };
    let saved = app.s.clone();
    let seq = unsafe { GetClipboardSequenceNumber() };
    app.s.theme = model::SPRING;
    app.s.reduce_motion = true;
    // 先固定合成样本的主题和动画偏好，之后逐字段比较拖动造成的落盘差异。
    app.s.positions.insert("panel".into(), [23, 38]);
    app.save()?;
    app.ui.row = 1;
    app.open(Page::Rack)?;
    app.timer(PULSE, 0);
    settle_thumbs(app)?;
    let old_len = app.s.texts.len();
    let sample = "周五下午三点\n确认春季活动海报";
    let pencil = bounds(app, Act::Note)?;
    mouse(app, WM_MOUSEMOVE, false, pencil.x + 12, pencil.y + 12)?;
    app.paint()?;
    snap(app, "铅笔入口")?;
    rack_click(app, Act::Note)?;
    pump(app, 55)?;
    let q = app.composer.as_ref().ok_or_else(|| io::Error::other("点击铅笔未打开"))?;
    let edit = q.edit;
    let initial = pos(q.h).h;
    let work = screen(app.area.x + app.area.w / 2, app.area.y + app.area.h / 2, true).0;
    let centered = |b: Area| b.x == work.x + (work.w - b.w) / 2 && b.y == work.y + (work.h - b.h) / 2;
    assert_ok(centered(pos(q.h)), &format!("铅笔打开未居中 {:?}，工作区 {work:?}", pos(q.h)))?;
    assert_ok(unsafe { GetFocus() == edit } && tools::get_text(edit).is_empty(), "随手记没有直接聚焦空编辑框")?;
    let context = unsafe { windows_sys::Win32::UI::Input::Ime::ImmGetContext(edit) };
    if !context.is_null() {
        unsafe {
            windows_sys::Win32::UI::Input::Ime::ImmReleaseContext(edit, context);
        }
    }
    writeln!(report, "通过 信封铅笔实际命中并聚焦原生 EDIT，输入法上下文可用={}", !context.is_null())?;
    input(app, "周五下午三点")?;
    key(app, 13, false)?;
    assert_ok(tools::get_text(edit) == "周五下午三点\n" && app.s.texts.len() == old_len, "Enter 未换行或误提交")?;
    input(app, sample)?;
    save_view(app, "随手记")?;
    let q = app.composer.as_ref().unwrap();
    let qh = q.h;
    let origin = pos(q.h);
    let (dx, dy) = ((100. * q.k) as i32, (24. * q.k) as i32);
    let start = (origin.x + dx, origin.y + dy);
    let x = work.x + (work.w - origin.w) * 9 / 10;
    let y = work.y + (work.h - origin.h) * 4 / 5;
    let previous = records::load(&app.root)?;
    unsafe {
        SendMessageW(edit, 0xb1, 2, 5);
    }
    note_mouse(app, WM_LBUTTONDOWN, start.0, start.1)?;
    note_mouse(app, WM_MOUSEMOVE, start.0 + 1, start.1 + 1)?;
    note_mouse(app, WM_LBUTTONUP, start.0 + 1, start.1 + 1)?;
    assert_ok(pos(qh) == origin && !app.s.positions.contains_key("quick_note"), "点击标题栏意外记住轻微手抖")?;
    note_mouse(app, WM_LBUTTONDOWN, start.0, start.1)?;
    note_mouse(app, WM_MOUSEMOVE, x + dx, y + dy)?;
    assert_ok(pos(qh).x == x && pos(qh).y == y && previous == records::load(&app.root)?, "未跟随指针或松手前写盘")?;
    key(app, 27, false)?;
    assert_ok(
        pos(qh) == origin && unsafe { GetCapture().is_null() } && app.composer.is_some(),
        "Esc 未取消移动或误关闭了草稿",
    )?;
    note_mouse(app, WM_LBUTTONDOWN, start.0, start.1)?;
    note_mouse(app, WM_MOUSEMOVE, x + dx, y + dy)?;
    unsafe {
        ReleaseCapture();
    }
    pump(app, 35)?;
    assert_ok(pos(qh) == origin && !app.s.positions.contains_key("quick_note"), "捕获中断后保留了错误坐标")?;
    note_mouse(app, WM_LBUTTONDOWN, start.0, start.1)?;
    note_mouse(app, WM_MOUSEMOVE, x + dx, y + dy)?;
    note_mouse(app, WM_LBUTTONUP, x + dx, y + dy)?;
    pump(app, 35)?;
    let moved = pos(qh);
    let mut disk = records::load(&app.root)?;
    let recorded = disk.positions.remove("quick_note");
    assert_ok(
        recorded == Some([x, y]) && moved == rect(x, y, origin.w, origin.h) && disk == previous,
        "拖动位置未保存或误改其他配置",
    )?;
    assert_ok(
        unsafe { GetFocus() == edit && SendMessageW(edit, 0xb0, 0, 0) == (5 << 16) + 2 }
            && tools::get_text(edit) == sample,
        "拖动丢失聚焦、选区或正文",
    )?;
    note_mouse(app, WM_MOUSEMOVE, moved.x + dx, moved.y + dy)?;
    save_view(app, "移动随手记")?;
    // 跨屏时只更新控件字号，不替换正文或改变选区。用相同工作区模拟四档缩放。
    let q = app.composer.as_mut().unwrap();
    let original_k = q.k;
    for k in [1., 1.25, 1.5, 2., original_k] {
        let factor = k.min(work.w as f32 / 424.).min(work.h as f32 / 292.);
        q.place(&app.s, work, k, Some([x, y]))?;
        let b = pos(q.h);
        assert_ok(
            b.w == (412. * factor).round() as i32
                && work.hit(b.x + b.w - 1, b.y + b.h - 1)
                && unsafe { GetFocus() == edit && SendMessageW(edit, 0xb0, 0, 0) == (5 << 16) + 2 }
                && tools::get_text(edit) == sample,
            "切换缩放时定位、选区或正文变化",
        )?;
    }
    assert_ok(pos(qh) == moved, "恢复缩放后位置不一致")?;
    key(app, 27, false)?;
    app.s = records::load(&app.root)?;
    hotkey(app)?;
    let resumed = app.composer.as_ref().unwrap();
    let qh = resumed.h;
    let edit = resumed.edit;
    assert_ok(pos(qh) == moved && tools::get_text(edit) == sample, "热键重开未还原拖动位置及正文")?;
    note_mouse(app, WM_LBUTTONDOWN, x + dx, y + dy)?;
    note_mouse(app, WM_LBUTTONUP, x + dx, y + dy)?;
    note_mouse(app, WM_LBUTTONDBLCLK, x + dx, y + dy)?;
    note_mouse(app, WM_LBUTTONUP, x + dx, y + dy)?;
    pump(app, 35)?;
    assert_ok(
        centered(pos(qh))
            && records::load(&app.root)? == previous
            && unsafe { GetFocus() == edit && SendMessageW(edit, 0xb0, 0, 0) == (5 << 16) + 2 },
        "双击未恢复居中、失焦或改动了数据",
    )?;
    writeln!(report, "通过 标题栏轻点、拖动、松手才保存、Esc 和捕获中断取消、重读位置、双击恢复居中、正文与选区保留")?;
    // 缩放使用真实窗口边缘的坐标，只有落点确认后才能记住尺寸。
    let from = (origin.x + origin.w - 10, origin.y + origin.h - 10);
    let delta = ((work.w - origin.w) / 3, (work.h - origin.h) / 3);
    note_mouse(app, WM_LBUTTONDOWN, from.0, from.1)?;
    note_mouse(app, WM_MOUSEMOVE, from.0 + delta.0, from.1 + delta.1)?;
    let larger = pos(qh);
    assert_ok(
        larger.w > origin.w && larger.h > origin.h && larger.x == origin.x && larger.y == origin.y,
        "右下角拖动没有独立放大编辑窗口",
    )?;
    assert_ok(records::load(&app.root)? == previous, "缩放松手前不应写入配置")?;
    key(app, 27, false)?;
    assert_ok(pos(qh) == origin && app.composer.is_some(), "取消缩放没有恢复原窗口")?;
    // 拖动八个方向时固定对边。使用最终的窗口坐标发送松手，检查布局不会在消息之间漂移。
    let resize = |app: &mut App, sides: (i32, i32), delta: (i32, i32)| -> io::Result<Area> {
        let q = app.composer.as_ref().unwrap();
        let here = pos(q.h);
        let border = (4. * q.k).round() as i32;
        let axis = |p: i32, n: i32, d: i32| {
            p + match d {
                -1 => border,
                1 => n - border,
                _ => n / 2,
            }
        };
        let (x, y) = (axis(here.x, here.w, sides.0), axis(here.y, here.h, sides.1));
        note_mouse(app, WM_LBUTTONDOWN, x, y)?;
        note_mouse(app, WM_MOUSEMOVE, x + delta.0, y + delta.1)?;
        note_mouse(app, WM_LBUTTONUP, x + delta.0, y + delta.1)?;
        pump(app, 25)?;
        Ok(pos(app.composer.as_ref().unwrap().h))
    };
    let reset_size = |app: &mut App| -> io::Result<()> {
        let q = app.composer.as_ref().unwrap();
        let area = pos(q.h);
        let inset = (11. * q.k) as i32;
        let (x, y) = (area.x + area.w - inset, area.y + area.h - inset);
        for msg in [WM_LBUTTONDOWN, WM_LBUTTONUP, WM_LBUTTONDBLCLK, WM_LBUTTONUP] {
            note_mouse(app, msg, x, y)?;
        }
        pump(app, 35)
    };
    let recenter = |app: &mut App| -> io::Result<()> {
        let q = app.composer.as_ref().unwrap();
        let area = pos(q.h);
        let (x, y) = (area.x + (80. * q.k) as i32, area.y + (24. * q.k) as i32);
        note_mouse(app, WM_LBUTTONDBLCLK, x, y)?;
        note_mouse(app, WM_LBUTTONUP, x, y)?;
        pump(app, 25)
    };
    let entry = pos(edit);
    let step = (24. * app.composer.as_ref().unwrap().k).round() as i32;
    for (horizontal, vertical) in [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, -1), (-1, 1), (1, 1)] {
        let drag = resize(app, (horizontal, vertical), (horizontal * step, vertical * step))?;
        let expected = rect(
            origin.x + horizontal.min(0) * step,
            origin.y + vertical.min(0) * step,
            origin.w + horizontal.abs() * step,
            origin.h + vertical.abs() * step,
        );
        assert_ok(
            drag == expected,
            &format!("缩放位置错误 方向 {horizontal} {vertical} 实际 {drag:?} 预期 {expected:?}"),
        )?;
        let field = pos(edit);
        assert_ok(
            field.w - entry.w == drag.w - origin.w && field.h - entry.h == drag.h - origin.h,
            "正文区未同步缩放",
        )?;
        reset_size(app)?;
        assert_ok(
            pos(qh).w == origin.w && pos(qh).h == origin.h && !app.s.positions.contains_key("quick_note_size"),
            "双击手柄未恢复自动大小",
        )?;
        recenter(app)?;
        assert_ok(pos(qh) == origin && records::load(&app.root)? == previous, "尺寸与位置复位互相覆盖")?;
    }
    // 紧贴边界反复拉动，失去捕获时必须退回原尺寸，不能留下配置或未释放的画布。
    let before_handles = resources()?;
    note_mouse(app, WM_LBUTTONDOWN, from.0, from.1)?;
    let mut frames = Vec::new();
    for n in 1..=48 {
        let tick = Instant::now();
        note_mouse(app, WM_MOUSEMOVE, from.0 + delta.0 * n / 48, from.1 + delta.1 * n / 48)?;
        frames.push(tick.elapsed().as_micros());
    }
    unsafe {
        ReleaseCapture();
    }
    pump(app, 90)?;
    let after_handles = resources()?;
    assert_ok(
        before_handles.iter().zip(after_handles).all(|(before, after)| after <= before + 5),
        "缩放绘制资源持续增长",
    )?;
    assert_ok(pos(qh) == origin && app.s == previous && records::load(&app.root)? == previous, "缩放失去捕获后未还原")?;
    frames.sort_unstable();
    writeln!(report,
        "通过 48 次连续缩放预览及捕获中断还原，中位数 {} 微秒，P95 {} 微秒，图形对象、窗口对象和进程句柄 {before_handles:?} → {after_handles:?}",
        frames[24], frames[45]
    )?;
    let large = resize(app, (1, 1), delta)?;
    assert_ok(large == larger, "缩放预览与松手后的尺寸不符")?;
    let size = records::load(&app.root)?.positions["quick_note_size"];
    let can_edit = unsafe { GetFocus() == edit && SendMessageW(edit, 0xb0, 0, 0) == (5 << 16) + 2 };
    assert_ok(
        can_edit && tools::get_text(edit) == sample && large.w > origin.w && large.h > origin.h,
        "缩放后选区或焦点丢失",
    )?;
    recenter(app)?;
    assert_ok(
        centered(pos(qh))
            && pos(qh).w == large.w
            && pos(qh).h == large.h
            && app.s.positions.get("quick_note_size") == Some(&size),
        "居中误重置尺寸",
    )?;
    let fixed = pos(qh);
    let body="春季活动准备清单\n\n周五 15:00　与设计组确认海报终稿\n周五 16:30　检查主会场物料和签到处指示牌\n\n现场分工\n· 场地组确认桌椅数量、投影与音响。\n· 设计组准备横版海报和手机端邀请函。\n· 活动结束后，统一整理照片和反馈。";
    input(app, body)?;
    assert_ok(pos(qh) == fixed, "固定高度随输入变化")?;
    let p = pos(qh);
    note_mouse(app, WM_MOUSEMOVE, p.x + p.w - 13, p.y + p.h - 13)?;
    save_view(app, "放大随手记")?;
    let q = app.composer.as_mut().unwrap();
    let k = q.k;
    for dpi in [1., 1.25, 1.5, 2., k] {
        q.place(&app.s, work, dpi, None)?;
        let b = pos(q.h);
        assert_ok(
            centered(b)
                && b.w <= work.w
                && b.h <= work.h
                && tools::get_text(edit) == body
                && app.s.positions.get("quick_note_size") == Some(&size),
            "自定义尺寸换屏后意外丢失",
        )?;
    }
    assert_ok(pos(qh) == fixed, "缩放切回后尺寸不一致")?;
    input(app, &"长文自动换行与滚动验证\n".repeat(130))?;
    assert_ok(
        pos(qh) == fixed && unsafe { GetWindowLongW(edit, GWL_STYLE) as u32 & WS_VSCROLL != 0 },
        "固定大小长文没有滚动",
    )?;
    // 光标在末尾，手动滚到正文中部。改变宽度后应继续读到原来的那段。
    let first_line = || unsafe { SendMessageW(edit, windows_sys::Win32::UI::Controls::EM_GETFIRSTVISIBLELINE, 0, 0) };
    unsafe {
        SendMessageW(edit, windows_sys::Win32::UI::Controls::EM_LINESCROLL, 0, -60);
    }
    let before_scroll = first_line();
    assert_ok(before_scroll > 0 && before_scroll < 80, "未滚动至正文中部")?;
    resize(app, (1, 0), (-step, 0))?;
    assert_ok(first_line() == before_scroll, &format!("缩放后长文跳行 {before_scroll} → {}", first_line()))?;
    resize(app, (1, 0), (step, 0))?;
    recenter(app)?;
    assert_ok(pos(qh) == fixed && first_line() == before_scroll, "还原宽度后丢失阅读位置")?;
    input(app, sample)?;
    key(app, 27, false)?;
    app.s = records::load(&app.root)?;
    hotkey(app)?;
    let q = app.composer.as_ref().unwrap();
    let (qh, edit) = (q.h, q.edit);
    assert_ok(pos(qh) == fixed && tools::get_text(edit) == sample, "重开后未保留尺寸或内容")?;
    reset_size(app)?;
    assert_ok(pos(qh) == origin && app.s == previous, "双击重置后尺寸、位置或其他配置异常")?;
    resize(app, (1, 1), (1, -1))?;
    assert_ok(pos(qh) == origin && app.s == previous, "点击手柄时的轻微抖动意外锁定了高度")?;
    let wide = resize(app, (1, 0), (step, 0))?;
    input(app, &"只改宽度时仍自动增高\n".repeat(40))?;
    assert_ok(
        pos(qh).w == wide.w && pos(qh).h > wide.h && app.s.positions["quick_note_size"][1] == 0,
        "横向调整导致自动高度失效",
    )?;
    input(app, sample)?;
    reset_size(app)?;
    recenter(app)?;
    assert_ok(pos(qh) == origin && app.s == previous, "自动高度未复位")?;
    writeln!(report, "通过 随手记四边四角缩放、固定对边、正文跟随、Esc 还原、轻微抖动、重开记忆与两种双击复位")?;
    writeln!(report, "通过 固定高度滚动、保留阅读位置、宽度独立调整")?;

    input(app, &"换行和滚动验收\n".repeat(120))?;
    assert_ok(
        pos(app.composer.as_ref().unwrap().h).h > initial && tools::get_text(edit).lines().count() == 120,
        "便签未增高或长文被截断",
    )?;
    save_view(app, "长便签")?;
    assert_ok(pos(qh).y == origin.y.min(work.y + work.h - pos(qh).h), "长文标题栏随输入跳动")?;
    input(app, sample)?;
    assert_ok(pos(app.composer.as_ref().unwrap().h).h == initial, "便签缩短后没有恢复高度")?;
    unsafe {
        SendMessageW(edit, 0xb1, 2, 5);
    }
    key(app, 27, false)?;
    assert_ok(
        app.composer.is_none()
            && app.ui.note_draft
            && app.unsaved_notes()
            && records::load(&app.root)?.texts.len() == old_len,
        "收起便签未保留内存草稿或提前写入",
    )?;
    snap(app, "草稿提示")?;
    hotkey(app)?;
    assert_ok(tools::get_text(app.composer.as_ref().unwrap().edit) == sample, "热键未恢复新建草稿")?;
    let q = app.composer.as_ref().unwrap();
    let field = q.edit;
    assert_ok(unsafe { SendMessageW(field, 0xb0, 0, 0) } == (5 << 16) + 2, "恢复时文字选区丢失")?;
    hotkey(app)?;
    assert_ok(app.composer.as_ref().is_some_and(|q| q.edit == field), "热键重复创建便签窗口")?;
    key(app, 13, true)?;
    let item = Item::Note(app.s.texts[0].id.clone());
    let location = app.s.rack().locate(&item);
    assert_ok(
        app.composer.is_none()
            && location == Some((1, 3))
            && item.name(&app.s) == sample
            && app.s.texts.len() == old_len + 1
            && !app.unsaved_notes(),
        "新建未送到活动杆或保存不完整",
    )?;
    snap(app, "随手记挂上")?;
    let b = bounds(app, Act::Card(1, 3))?;
    mouse(app, WM_MOUSEMOVE, false, b.x + 35, b.y + 25)?;
    app.paint()?;
    snap(app, "便签悬停")?;
    writeln!(report, "通过 多行输入、长文增高和收缩、Esc、内存草稿、热键恢复、重复热键聚焦和 Ctrl+Enter 挂到活动杆")?;
    let id = item.path().to_owned();
    app.s.texts[0].title = "联调".into();
    app.s.texts[0].category = "测试".into();
    app.s.texts[0].pinned = true;
    app.s.favorites.insert(item.clone());
    app.s.rack_mut().locked.push(item.clone());
    app.s.rack_mut().place(Item::Link("https://example.invalid/last".into()), 1, usize::MAX);
    app.change()?;
    let original = app.s.texts[0].clone();
    let cards = app.s.rack().clone();
    for instant in [false, true] {
        app.s.instant_copy = instant;
        rack_click(app, Act::Card(1, 3))?;
        assert_ok(app.pending_copy.is_none() && app.composer.is_some(), "挂架便签单击进入复制队列或未打开编辑")?;
        let edit = app.composer.as_ref().unwrap().edit;
        assert_ok(centered(pos(app.composer.as_ref().unwrap().h)), "点击已挂便签没有在工作区居中")?;
        assert_ok(tools::get_text(edit) == sample && unsafe { GetFocus() == edit }, "编辑框回填了名称或未聚焦")?;
        let b = bounds(app, Act::Card(1, 3))?;
        mouse(app, WM_LBUTTONDBLCLK, false, b.x + b.w / 2, b.y + b.h / 2)?;
        assert_ok(app.composer.as_ref().is_some_and(|q| q.edit == edit), "双击重复打开便签")?;
        if !instant {
            input(app, "放弃本条修改")?;
            button(app, Act::Forget)?;
            assert_ok(item.name(&app.s) == sample && !app.unsaved_notes(), "放弃编辑修改了原文")?;
        }
    }
    // 已有挂件与新建窗口共用尺寸，编辑、缩放和关窗不能误改正文或挂点。
    let resized = resize(app, (1, 1), (step, step))?;
    button(app, Act::Close)?;
    hotkey(app)?;
    assert_ok(pos(app.composer.as_ref().unwrap().h) == resized, "编辑窗口缩放后新建没有使用相同大小")?;
    button(app, Act::Close)?;
    app.s = records::load(&app.root)?;
    rack_click(app, Act::Card(1, 3))?;
    let q = app.composer.as_ref().unwrap();
    assert_ok(
        pos(q.h) == resized && tools::get_text(q.edit) == sample && app.s.rack() == &cards,
        "单击编辑未恢复尺寸或原文",
    )?;
    reset_size(app)?;
    recenter(app)?;
    writeln!(report, "通过 单击编辑、快捷键新建共享尺寸，恢复默认大小后挂点与正文不变")?;
    // 已有挂件编辑窗也应记住位置，关闭按钮不能当作标题栏拖动。
    let edge_x = work.x + work.w - 2;
    let edge_y = work.y + work.h - 2;
    note_mouse(app, WM_LBUTTONDOWN, start.0, start.1)?;
    note_mouse(app, WM_MOUSEMOVE, edge_x, edge_y)?;
    note_mouse(app, WM_LBUTTONUP, edge_x, edge_y)?;
    pump(app, 35)?;
    let corner = pos(app.composer.as_ref().unwrap().h);
    assert_ok(
        corner.x + corner.w == work.x + work.w && corner.y + corner.h == work.y + work.h,
        "松手时窗口未收回工作区",
    )?;
    button(app, Act::Close)?;
    assert_ok(app.composer.is_none() && !app.unsaved_notes(), "点关闭按钮意外进入拖动")?;
    app.s = records::load(&app.root)?;
    rack_click(app, Act::Card(1, 3))?;
    assert_ok(pos(app.composer.as_ref().unwrap().h) == corner, "单击编辑未恢复上次位置")?;
    note_mouse(app, WM_LBUTTONDBLCLK, corner.x + dx, corner.y + dy)?;
    note_mouse(app, WM_LBUTTONUP, corner.x + dx, corner.y + dy)?;
    pump(app, 35)?;
    assert_ok(centered(pos(app.composer.as_ref().unwrap().h)) && app.s.rack() == &cards, "编辑复位影响挂件或工作区")?;
    writeln!(report, "通过 模拟四档缩放保留选区、实际右下角约束、关闭按钮避让、重读单击编辑位置与双击复位")?;
    let updated = "周五下午四点\n确认印刷稿并归档";
    input(app, updated)?;
    save_view(app, "单击编辑")?;
    let started = now();
    button(app, Act::Save)?;
    let persisted = records::load(&app.root)?;
    let mut expected = original;
    expected.content = updated.into();
    let edited = app.s.texts[0].edited;
    assert_ok(edited.is_some_and(|at| (started..=now()).contains(&at)), "修改时间未单独更新")?;
    expected.edited = edited;
    assert_ok(
        persisted.texts[0] == expected && persisted.rack() == &cards && persisted.favorites.contains(&item),
        "编辑改变位置、元数据、常驻或收藏",
    )?;
    writeln!(report, "通过 两档单击复制偏好、挂架便签单击立即编辑、连续双击只打开一次、放弃修改、原位保存和重读")?;
    // 写到一半离开后仍可单击另一条，两份草稿不能互相覆盖。
    rack_click(app, Act::Note)?;
    input(app, "未挂出的新便签")?;
    unsafe {
        SetForegroundWindow(app.h);
        SetFocus(app.h);
    }
    pump(app, 90)?;
    assert_ok(app.composer.is_none() && app.ui.note_draft, "外部窗口激活后未保留草稿")?;
    rack_click(app, Act::Card(1, 3))?;
    input(app, "另一份修改")?;
    key(app, 27, false)?;
    hotkey(app)?;
    assert_ok(tools::get_text(app.composer.as_ref().unwrap().edit) == "未挂出的新便签", "编辑覆盖了新建草稿")?;
    button(app, Act::Forget)?;
    rack_click(app, Act::Card(1, 3))?;
    assert_ok(tools::get_text(app.composer.as_ref().unwrap().edit) == "另一份修改", "没有按编号恢复编辑")?;
    app.save_text(Some(&id), "另一窗口已修改".into(), false)?;
    key(app, 13, true)?;
    assert_ok(app.composer.is_some() && item.name(&app.s) == "另一窗口已修改", "并发编辑覆盖了新原文")?;
    button(app, Act::Save)?;
    assert_ok(
        app.s.texts.len() == old_len + 2
            && item.name(&app.s) == "另一窗口已修改"
            && app.s.texts[0].content == "另一份修改",
        "冲突另存失败",
    )?;
    writeln!(report, "通过 点击其他窗口收起、不同草稿互不覆盖、共享原文更新保护和另存新便签")?;
    app.s.instant_copy = false;
    app.s.rack_mut().default = 2; // 用非首杆区分上次活动杆和默认接收杆。
    app.s.positions.insert("quick_note".into(), [700_000, -700_000]);
    app.close();
    hotkey(app)?;
    let loc = pos(app.composer.as_ref().unwrap().h);
    let kwork = monitor(true).0;
    assert_ok(
        loc.x == kwork.x + (kwork.w - loc.w) / 2 && loc.y == kwork.y + (kwork.h - loc.h) / 2,
        "隐藏挂架热键未居中",
    )?;
    app.s.positions.remove("quick_note");
    writeln!(report, "通过 原屏幕坐标不可达时热键在当前工作区居中")?;
    input(app, "热键默认杆")?;
    key(app, 13, true)?;
    app.timer(PULSE, 0);
    assert_ok(app.s.rack().locate(&Item::Note(app.s.texts[0].id.clone())) == Some((2, 3)), "全局快捷键未选默认接收杆")?;
    let count = app.s.texts.len();
    let same = "另一窗口已修改";
    rack_click(app, Act::Note)?;
    input(app, same)?;
    key(app, 13, true)?;
    assert_ok(
        app.composer.is_some() && app.s.rack().locate(&item) == location && app.s.texts.len() == count,
        "重复便签擅自跨杆",
    )?;
    save_view(app, "同文确认")?;
    button(app, Act::Save)?;
    let moved = app.s.rack().locate(&item);
    assert_ok(moved == Some((2, 4)) && app.s.texts.len() == count, "重复便签确认后未移到目标")?;
    rack_click(app, Act::Note)?;
    input(app, same)?;
    key(app, 13, true)?;
    assert_ok(
        !app.unsaved_notes() && app.s.rack().locate(&item) == moved && app.s.texts.len() == count,
        "同杆重复挂出",
    )?;
    let b = bounds(app, Act::Card(2, 4))?;
    mouse(app, WM_LBUTTONDOWN, true, b.x + b.w / 2, b.y + b.h / 2)?;
    mouse(app, WM_LBUTTONUP, true, b.x + b.w / 2, b.y + b.h / 2)?;
    assert_ok(app.composer.is_none() && app.ui.rack_selection.contains(&item), "Ctrl 多选误开编辑框")?;
    app.key(27)?;
    let b = bounds(app, Act::Card(2, 4))?;
    let a = bounds(app, Act::Card(2, 0))?;
    let x = a.x + 1;
    let y = model::height(app.s.theme, 2, x as f32 * app.dpi / app.area.w as f32, 0.5, 0., app.s.spacing()) as i32;
    mouse(app, WM_LBUTTONDOWN, false, b.x + b.w / 2, b.y + b.h / 2)?;
    mouse(app, WM_MOUSEMOVE, false, x, y)?;
    mouse(app, WM_LBUTTONUP, false, x, y)?;
    assert_ok(app.composer.is_none() && app.s.rack().locate(&item) == Some((2, 0)), "左键拖动未排序或误开编辑")?;
    let b = bounds(app, Act::Card(2, 0))?;
    mouse(app, WM_RBUTTONDOWN, false, b.x + 20, b.y + 26)?;
    mouse(app, WM_MOUSEMOVE, false, b.x + 45, b.y + 26)?;
    mouse(app, WM_RBUTTONUP, false, b.x + 45, b.y + 26)?;
    assert_ok(app.composer.is_none() && app.s.rack().locate(&item) == Some((2, 0)), "右键拖动误开编辑或改序")?;
    writeln!(report, "通过 收起时默认接收杆、重复定位、跨杆明确确认、Ctrl 多选、左键排序和右键拖回")?;
    for n in app.s.rack().rods[2].items.len()..CAPACITY {
        app.s.rack_mut().rods[2].items.push(Item::Link(format!("https://example.invalid/item/{n}")));
    }
    app.s.appearance = 1;
    app.s.theme = model::SEASONS[3];
    app.s.font_scale = 115;
    app.change()?;
    let count = app.s.texts.len();
    rack_click(app, Act::Note)?;
    input(app, "记录下午的评审意见")?;
    key(app, 13, true)?;
    assert_ok(app.composer.is_some() && app.s.texts.len() == count, "满杆意外丢稿或创建孤立记录")?;
    save_view(app, "满杆换杆")?;
    let minimum = resize(app, (1, 1), (-work.w, -work.h))?;
    let q = app.composer.as_ref().unwrap();
    assert_ok(minimum.w == (320. * q.k).round() as i32 && minimum.h == (240. * q.k).round() as i32, "未限制最小尺寸")?;
    save_view(app, "缩小随手记")?;
    for action in [Act::Target, Act::Save, Act::Close, Act::Forget] {
        let rect = q.hits.iter().find(|(_, a)| *a == action).unwrap().0;
        assert_ok(
            hit(&q.hits, rect.x + rect.w / 2, rect.y + rect.h / 2) == action
                && rect.x + rect.w <= 320
                && rect.y + rect.h <= 240,
            "小窗点击区重叠",
        )?;
    }
    choose_first(app.composer.as_ref().unwrap().h, || button(app, Act::Target))?;
    pump(app, 55)?;
    save_view(app, "原生菜单选杆")?;
    for _ in 0..3 {
        key(app, 9, false)?;
    }
    assert_ok(tools::get_text(app.composer.as_ref().unwrap().edit) == "记录下午的评审意见", "切换目标丢失正文")?;
    reset_size(app)?;
    recenter(app)?;
    save_view(app, "深色随手记")?;
    key(app, 13, true)?;
    assert_ok(app.s.rack().locate(&Item::Note(app.s.texts[0].id.clone())) == Some((0, 3)), "切杆后未挂到新目标")?;
    app.action(Act::Row(2))?;
    rack_click(app, Act::Card(2, 0))?;
    input(app, "满杆允许修改原便签")?;
    key(app, 13, true)?;
    assert_ok(
        item.name(&app.s) == "满杆允许修改原便签" && app.s.rack().rods[2].items.len() == CAPACITY,
        "满杆编辑失败",
    )?;
    app.s.language = 1;
    app.s.appearance = 0;
    app.s.theme = model::SEASONS[0];
    app.action(Act::Row(0))?;
    rack_click(app, Act::Note)?;
    input(app, "Review the spring artwork\nFriday, 3 PM")?;
    save_view(app, "en-quick-note")?;
    resize(app, (1, 1), (-work.w, -work.h))?;
    save_view(app, "en-small-note")?;
    reset_size(app)?;
    recenter(app)?;
    writeln!(report, "通过 尺寸记忆与四档模拟缩放、最小尺寸、深色满杆提示和英文窄窗操作区")?;
    button(app, Act::Forget)?;
    app.s.language = 0;
    app.s.font_scale = 100;
    app.s.theme = model::SPRING;
    app.open(Page::Settings)?;
    app.action(Act::Preferences(4))?;
    snap(app, "随手记快捷键")?;
    app.open(Page::Texts)?;
    rack_click(app, Act::Note)?;
    input(app, "演示前暂存的文字")?;
    app.present_mode()?;
    assert_ok(app.composer.is_none() && app.unsaved_notes(), "演示时输入框未隐藏或未保留草稿")?;
    hotkey(app)?;
    assert_ok(app.composer.is_none(), "演示期间热键打开了便签")?;
    app.present_mode()?;
    app.event(&MSG { hwnd: app.h, message: WM_APP + 13, ..unsafe { zeroed() } })?;
    pump(app, 35)?;
    hotkey(app)?;
    assert_ok(
        tools::get_text(app.composer.as_ref().unwrap().edit) == "演示前暂存的文字",
        "演示结束或安装请求后草稿丢失",
    )?;
    button(app, Act::Forget)?;
    assert_ok(!app.unsaved_notes(), "放弃随手记后仍有未保存的草稿")?;
    // 本专项使用独立桌面，剪贴板序号仍与同一窗口站共享。实际内容另在非交互窗口站核验。
    assert_ok(unsafe { GetClipboardSequenceNumber() } == seq, "随手记验收期间窗口站剪贴板序号发生变化")?;
    let log = fs::read_to_string(app.root.join("runtime.log"))?;
    assert_ok(!log.contains("确认春季活动海报") && !log.contains("未挂出的新便签"), "日志出现便签正文")?;
    writeln!(report, "通过 满杆编辑、换杆保存、深色与英文、115% 字号、演示显隐、安装请求保护、剪贴板序号与日志检查")?;
    // 在独立资料目录中占住备份临时路径，实际触发保存失败；解除后允许重试。
    app.s.rack_mut().default = 0;
    app.open(Page::Rack)?;
    app.timer(PULSE, 0);
    app.action(Act::Row(0))?;
    app.save()?;
    let old = records::load(&app.root)?;
    let locked = app.root.join("state.backup.tmp");
    let sample = "写盘失败后仍可继续修改";
    rack_click(app, Act::Note)?;
    input(app, sample)?;
    let original = pos(app.composer.as_ref().unwrap().h);
    fs::create_dir(&locked)?;
    let result = resize(app, (1, 1), (step, step));
    fs::remove_dir(&locked)?;
    assert_ok(
        result? == original
            && app.s == old
            && records::load(&app.root)? == old
            && tools::get_text(app.composer.as_ref().unwrap().edit) == sample,
        "布局保存失败未还原或干扰草稿",
    )?;
    writeln!(report, "通过 缩放写盘失败时回退窗口布局，保留原配置与待保存正文")?;
    fs::create_dir(&locked)?;
    let failed = key(app, 13, true);
    fs::remove_dir(locked)?;
    failed?;
    assert_ok(app.unsaved_notes() && app.s == old && records::load(&app.root)? == old, "保存失败后污染配置或清空草稿")?;
    assert_ok(tools::get_text(app.composer.as_ref().unwrap().edit) == sample, "保存失败丢失正文")?;
    key(app, 13, true)?;
    assert_ok(!app.unsaved_notes() && records::load(&app.root)?.texts[0].content == sample, "保存重试未完成")?;
    let gone = Item::Note(app.s.texts[0].id.clone());
    let no_change = app.s.clone();
    rack_click(app, Act::Note)?;
    input(app, "   \n  ")?;
    key(app, 13, true)?;
    assert_ok(app.composer.is_some() && app.s == no_change, "空白输入错误地创建记录")?;
    button(app, Act::Forget)?;
    let (mounted, slot) = app.s.rack().locate(&gone).unwrap();
    let clip = bounds(app, Act::Clip(mounted, slot))?;
    mouse(app, WM_LBUTTONDOWN, false, clip.x + 10, clip.y + 10)?;
    mouse(app, WM_LBUTTONUP, false, clip.x + 10, clip.y + 10)?;
    assert_ok(
        app.composer.is_none() && app.pins.iter().any(|p| p.item.as_ref() == Some(&gone)),
        "点击夹子未贴出原便签",
    )?;
    app.pins.clear();
    app.save_pins();
    writeln!(report, "通过 空白拒绝保存、单击夹子贴出文字和单击正文编辑分离")?;
    let (r, i) = app.s.rack().locate(&gone).unwrap();
    rack_click(app, Act::Card(r, i))?;
    input(app, "收起后跨杆")?;
    key(app, 27, false)?;
    app.move_cards(std::slice::from_ref(&gone), 1, None)?;
    let (r, i) = app.s.rack().locate(&gone).unwrap();
    assert_ok(r == 1, "测试挂件未移动")?;
    rack_click(app, Act::Card(r, i))?;
    key(app, 13, true)?;
    assert_ok(
        app.s.rack().locate(&gone) == Some((r, i)) && gone.name(&app.s) == "收起后跨杆",
        "恢复编辑把便签移回原杆",
    )?;
    writeln!(report, "通过 草稿恢复文字选区、收起后移动挂件再原位编辑")?;
    rack_click(app, Act::Card(r, i))?;
    input(app, "保留的编辑副本")?;
    key(app, 27, false)?;
    app.s.forget(std::slice::from_ref(&gone));
    app.change()?;
    rack_click(app, Act::Note)?;
    assert_ok(app.composer.as_ref().unwrap().hits.iter().any(|(_, a)| *a == Act::More), "缺少草稿入口")?;
    choose_first(app.composer.as_ref().unwrap().h, || button(app, Act::More))?;
    pump(app, 55)?;
    assert_ok(tools::get_text(app.composer.as_ref().unwrap().edit) == "保留的编辑副本", "记录删除后无法取回草稿")?;
    button(app, Act::Save)?;
    assert_ok(
        app.s.texts[0].content == "保留的编辑副本" && app.s.rack().locate(&gone).is_none(),
        "原文删除后草稿未能独立另存",
    )?;
    writeln!(report, "通过 挂杆与草稿原生菜单、真实写盘失败、原记录回读、草稿重试、原文删除后手动另存")?;
    app.close();
    app.s.reduce_motion = false;
    app.s.theme = model::SEASONS[1];
    app.s.envelope = false;
    app.s.minimal_rack = true;
    hotkey(app)?;
    input(app, "隐藏信封时仍能使用快捷键")?;
    button(app, Act::Save)?;
    app.timer(PULSE, 0);
    assert_ok(
        app.ui.arrival.is_some() == animations() && bounds(app, Act::Note).is_err(),
        "动画或隐藏信封入口未跟随设置",
    )?;
    pump(app, 650)?;
    assert_ok(app.ui.arrival.is_none() && !app.frame_pending, "便签保存后动画未能停止")?;
    app.s.envelope = true;
    app.paint()?;
    rack_click(app, Act::Note)?;
    input(app, "此处只做草稿压力测试")?;
    key(app, 27, false)?;
    app.close();
    let mut base = [0; 3];
    for n in 0..=54 {
        app.command(24)?;
        let q = app.composer.as_ref().ok_or_else(|| io::Error::other("反复打开失败"))?;
        assert_ok(tools::get_text(q.edit) == "此处只做草稿压力测试", "快速开关草稿丢失")?;
        app.fold_note(true, true);
        pump(app, 4)?;
        if n == 6 {
            base = resources()?;
        }
    }
    let end = resources()?;
    assert_ok(end.iter().zip(base).all(|(v, b)| *v <= b + 5), "随手记重复开关资源持续增长")?;
    hotkey(app)?;
    button(app, Act::Forget)?;
    assert_ok(!app.unsaved_notes(), "放弃后残留草稿")?;
    writeln!(
        report,
        "通过 隐藏信封与极简、动画收尾及 48 轮草稿恢复和窗口销毁，GDI、USER、进程句柄 {base:?} → {end:?}"
    )?;
    app.close();
    app.s = saved;
    app.ui.row = 0;
    app.invalidate_undo();
    app.save()?;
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
    app.s.texts[0].template_number = Some(41);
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
    assert_ok(app.s.texts[0].template_number == Some(41), "回收站丢失模板编号")?;
    app.close();
    writeln!(report, "通过 快捷启动、计算、标签和拼音搜索、磁盘扫描、记录回收默认关闭、手动恢复及模板编号")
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

/// 从设置侧栏实际点击新建。用隐藏方式启动全新进程，不能在此前打开其他带标题栏的窗口。
pub(super) fn scenes(app: &mut App, report: &mut fs::File) -> io::Result<()> {
    thread_local! {
        static STEP: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
        static OBSERVED: std::cell::Cell<Option<(bool, bool, bool)>> = const { std::cell::Cell::new(None) };
    }
    unsafe extern "system" fn respond(owner: HWND, _: u32, timer: usize, _: u32) {
        KillTimer(owner, timer);
        // GetActiveWindow 找不到被隐藏的窗口。在独立桌面按精确标题查找，并且只操作本测试线程。
        let frame = FindWindowW(w!("Static"), w!("新建工作场景"));
        if frame.is_null() || GetWindowThreadProcessId(frame, null_mut()) != GetCurrentThreadId() {
            PostThreadMessageW(GetCurrentThreadId(), WM_KEYDOWN, VK_ESCAPE as usize, 0);
            return;
        }
        let field = FindWindowExW(frame, null_mut(), w!("Edit"), null());
        let ok = GetDlgItem(frame, IDOK);
        let cancel = GetDlgItem(frame, IDCANCEL);
        let visible = [frame, field, ok, cancel].iter().all(|&h| !h.is_null() && IsWindowVisible(h) != 0)
            && IsIconic(frame) == 0
            && !MonitorFromWindow(frame, MONITOR_DEFAULTTONULL).is_null();
        let focus = !field.is_null() && GetFocus() == field && GetActiveWindow() == frame;
        let modal = GetWindow(frame, GW_OWNER) == owner && IsWindowEnabled(owner) == 0;
        OBSERVED.set(Some((visible, focus, modal)));
        let step = STEP.get();
        if !visible || !focus || step == 0 {
            PostMessageW(frame, WM_KEYDOWN, VK_ESCAPE as usize, 0);
        } else if step == 1 {
            PostMessageW(frame, WM_SYSCOMMAND, SC_CLOSE as usize, 0);
        } else if step == 3 || step == 4 {
            SetWindowTextW(field, if step == 3 { w!("   ") } else { w!("键盘场景") });
            PostMessageW(field, WM_KEYDOWN, VK_RETURN as usize, 1);
        } else {
            SetWindowTextW(field, w!("鼠标场景"));
            let target = if step == 2 { cancel } else { ok };
            PostMessageW(target, WM_LBUTTONDOWN, 1, 0x00050005);
            PostMessageW(target, WM_LBUTTONUP, 0, 0x00050005);
        }
    }
    let click = |app: &mut App, action| -> io::Result<()> {
        let b = bounds(app, action)?;
        for msg in [WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP] {
            mouse(app, msg, false, b.x + b.w / 2, b.y + b.h / 2)?;
        }
        Ok(())
    };
    app.save()?;
    app.open(Page::Home)?;
    click(app, Act::Go(Page::Scenes))?;
    let initial = app.s.clone();
    for (step, expected) in [None, None, None, None, Some("键盘场景"), Some("鼠标场景")].into_iter().enumerate()
    {
        let count = app.s.scenes.len();
        STEP.set(step as u32);
        OBSERVED.set(None);
        let timer = unsafe { SetTimer(app.h, 0x781, 125, Some(respond)) };
        assert_ok(timer != 0, "输入框验收定时器启动失败")?;
        let result = click(app, Act::AddScene);
        unsafe { KillTimer(app.h, timer) };
        result?;
        let (visible, focus, modal) = OBSERVED.take().ok_or_else(|| io::Error::other("未找到新建场景窗口"))?;
        writeln!(report, "新建场景 第{}次 可见={visible} 编辑焦点={focus} 所属窗口已禁用={modal}", step + 1)?;
        assert_ok(visible && focus, "新建场景的输入框隐藏或未聚焦")?;
        assert_ok(modal && unsafe { IsWindowEnabled(app.h) != 0 }, "场景输入期间或返回后窗口状态不正确")?;
        let saved = records::load(&app.root)?;
        if let Some(name) = expected {
            assert_ok(
                saved.scenes.len() == count + 1
                    && saved.rack().name == name
                    && saved == app.s
                    && app.ui.page == Page::Rack,
                "确认新场景未保存或未切换",
            )?;
            app.open(Page::Scenes)?;
        } else {
            assert_ok(app.ui.page == Page::Scenes && app.s == initial && saved == initial, "取消或空白输入改变了场景")?;
            let (active, focused) = unsafe { (GetActiveWindow() == app.h, GetFocus() == app.h) };
            assert_ok(active && focused, &format!("结束输入后焦点异常 主窗激活={active} 聚焦={focused}"))?;
        }
        click(app, Act::Go(Page::Settings))?;
        click(app, Act::Go(Page::Scenes))?;
        assert_ok(app.ui.page == Page::Scenes, "输入框关闭后侧栏无法继续使用")?;
    }
    assert_ok(app.s.scenes[1].id != app.s.scenes[2].id, "连续新建的场景编号重复")?;
    writeln!(report, "通过 首次打开、Esc、标题栏关闭、取消、空白名称、回车与鼠标确认、切页和场景读回")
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

/// 全程使用合成记录，测试键位、结果投放和剪贴板视图，不启动本机应用或写入用户剪贴板。
pub(super) fn desktop(app: &mut App, report: &mut fs::File) -> io::Result<()> {
    use launcher::{Binding, Target};
    let root = app.root.clone();
    let file = root.join("合成菜单.txt");
    fs::write(&file, "本机合成文件")?;
    let sample = explorer_path(&["--explorer".into(), file.as_os_str().to_owned()])?.unwrap();
    forward_path(app.h, &sample)?;
    assert_ok(next_shell_file() == Some(sample), "已有实例未接收 Unicode 本机路径")?;
    assert_ok(explorer_path(&["--explorer".into(), "https://example.org".into()]).is_err(), "右键入口不应接受网址")?;
    writeln!(report, "通过 实例间传递本机路径与入口限制")?;
    app.open(Page::Settings)?;
    for (n, name) in [(0, "常规设置"), (4, "快捷键列表")] {
        app.action(Act::Preferences(n))?;
        snap(app, name)?;
    }
    app.open(Page::Home)?;
    snap(app, "新版首页")?;
    app.open(Page::Scenes)?;
    snap(app, "工作场景")?;
    app.s.glass = true;
    app.quick_view(1)?;
    snap(app, "磨砂面板")?;
    app.close();
    app.s.language = 1;
    app.s.appearance = 1;
    app.s.font_scale = 115;
    app.s.folded = true;
    app.ui.preferences = 0;
    app.open(Page::Settings)?;
    app.action(Act::Preferences(0))?;
    snap(app, "深色英文设置")?;
    app.quick_view(1)?;
    snap(app, "深色英文键位")?;
    app.s.language = 0;
    app.s.appearance = 0;
    app.s.font_scale = 100;
    app.s.folded = false;
    app.s.glass = false;
    app.close();
    for text in [
        "订单接口返回参数",
        "会议日程与发布计划",
        "周报 · 周四前完成",
        "SELECT order_id FROM orders",
        "图片处理规范",
        "项目上线计划",
        "下次设计评审",
        "{\"name\":\"海风\",\"count\":42}",
    ] {
        app.s.add_text(text.to_owned());
    }
    let id = app.s.texts[0].id.clone();
    app.s.favorites.insert(Item::Note(id.clone()));
    app.s.clip_source = true;
    app.s.origins.insert(id.clone(), "Example".into());
    let img = root.join("蓝色示例.png");
    let mut c = Canvas::new(440, 246)?;
    c.clear(0xff1565af);
    c.text("Workspace", rect(0, 20, 440, 196), 43, WHITE, true, true);
    c.save(&img)?;
    let path = img.to_string_lossy().to_string();
    app.s.collect_from(path.clone(), false, true, "");
    app.s.file_clips.push(root.to_string_lossy().to_string());
    app.save()?;
    app.launcher()?;
    let field = app.search_field.unwrap().0;
    unsafe {
        SetWindowTextW(field, w!("JSON"));
    }
    app.search_tick()?;
    assert_ok(app.ui.launcher.as_ref().unwrap().rows.iter().any(|v| matches!(v, Target::Tool(18, _))), "工具未命中")?;
    app.end_search();
    app.paint()?;
    snap(app, "统一搜索")?;
    app.quick_view(1)?;
    assert_ok(app.search_field.is_none(), "键位模式误建输入框")?;
    let r = bounds(app, Act::DeckKey(b'M'))?;
    let pt = POINT { x: ((r.x + 4) as f32 * app.dpi) as i32, y: ((r.y + 4) as f32 * app.dpi) as i32 };
    app.receive_drop(pt, transfer::Content::Files(vec![path.clone()]))?;
    app.bind(b'W', Binding::Item(Item::Link("https://example.com".into())))?;
    settle_thumbs(app)?;
    snap(app, "键位直达")?;
    let end = bounds(app, Act::DeckKey(b'B'))?;
    mouse(app, WM_LBUTTONDOWN, false, r.x + 4, r.y + 7)?;
    mouse(app, WM_LBUTTONUP, false, end.x + 2, end.y + 4)?;
    let saved = records::load(&root)?;
    assert_ok(
        saved.rack().bindings.get(&b'B') == Some(&Binding::Item(Item::Image(path.clone()))),
        "拖入或交换后键位未写回",
    )?;
    app.quick_key(9, false)?;
    assert_ok(app.ui.launcher.as_ref().is_some_and(|p| p.mode == 2), "Tab 未切换剪贴板")?;
    app.end_search();
    app.paint()?;
    settle_thumbs(app)?;
    snap(app, "剪贴板浮窗")?;
    app.quick_filter(4)?;
    assert_ok(
        app.ui.launcher.as_ref().unwrap().rows
            == [Target::Record(Item::Note(id)), Target::Record(Item::File(root.to_string_lossy().into_owned()))],
        "文字和手动收藏文件范围错误",
    )?;
    app.quick_filter(3)?;
    assert_ok(
        matches!(&app.ui.launcher.as_ref().unwrap().rows[..], [Target::Record(Item::File(_))]),
        "文件筛选混入文字",
    )?;
    app.quick_filter(2)?;
    assert_ok(matches!(&app.ui.launcher.as_ref().unwrap().rows[..], [Target::Record(Item::Image(_))]), "图片筛选错误")?;
    app.s.clip_horizontal = true;
    app.quick_view(2)?;
    app.end_search();
    app.paint()?;
    settle_thumbs(app)?;
    snap(app, "横向剪贴板")?;
    app.quick_key(27, false)?;
    assert_ok(app.ui.page == Page::Hidden && app.search_field.is_none(), "浮窗未关闭")?;
    writeln!(report, "通过 统一搜索、切换视图、外部投放、键位调整与持久化、剪贴板筛选和横向布局")?;
    // 以合成时间推进停留判断，避免依赖测试桌面的真实鼠标位置和机器速度。
    let (area, _) = monitor(false);
    app.s.corners[0] = 26;
    app.s.corner_skip.insert(device(area.x, area.y));
    assert_ok(!app.corner_tick(area.x, area.y, false)?, "排除的屏幕仍触发")?;
    app.s.corner_skip.clear();
    assert_ok(!app.corner_tick(area.x, area.y, true)?, "拖动时触发了角落")?;
    assert_ok(app.corner_tick(area.x, area.y, false)? && app.ui.launcher.is_none(), "未等待停留时间")?;
    app.corner = Some((0, Instant::now() - Duration::from_secs(3)));
    app.corner_tick(area.x, area.y, false)?;
    assert_ok(app.ui.launcher.as_ref().is_some_and(|p| p.mode == 1), "角落未打开键位直达")?;
    app.close();
    app.corner_tick(area.x, area.y, false)?;
    assert_ok(app.ui.launcher.is_none(), "未离开同一个角落却重复触发")?;
    app.corner_tick(area.x + 6, area.y + 6, false)?;
    app.s.corners = [0; 4];
    let time = local_time(now());
    let minute = time.wHour * 60 + time.wMinute;
    let mut scene = Scene::new("定时切换".into());
    scene.clock_rule = Some((minute, (minute + 5) % 1440));
    let next = app.s.scenes.len();
    app.s.scenes.push(scene);
    app.s.validate()?;
    let tick = |app: &mut App| {
        app.smart_tick = Instant::now() - Duration::from_secs(2);
        app.check_organize()
    };
    app.s.suspend_rules = true;
    tick(app)?;
    assert_ok(app.s.scene == 0, "暂停自动化未生效")?;
    app.s.suspend_rules = false;
    tick(app)?;
    assert_ok(app.s.scene == next, "时段内未激活场景")?;
    app.select_scene(0, false)?;
    tick(app)?;
    assert_ok(app.s.scene == 0, "手动选择立即被相同的时段规则覆盖")?;
    app.s.scenes.pop();
    app.last_trigger = None;
    writeln!(report, "通过 屏幕角停留和排除、避免重复触发、时段切换、暂停与手动覆盖")?;
    let note = Item::Note(app.s.texts[0].id.clone());
    app.s.rack_mut().bindings.insert(b'J', Binding::Item(note.clone()));
    app.s.rack_mut().key_style.insert(b'J', ("计划".into(), "⭐".into()));
    app.remember(app.s.clone());
    app.s.forget(std::slice::from_ref(&note));
    app.s.rack_mut().bindings.insert(b'K', Binding::Tool(18));
    app.restore_edit(false)?;
    let live = app.s.rack();
    assert_ok(
        live.bindings.get(&b'J') == Some(&Binding::Item(note.clone()))
            && live.key_style.get(&b'J').is_some_and(|v| v.0 == "计划")
            && live.bindings.get(&b'K') == Some(&Binding::Tool(18)),
        "撤销删除未保留对应键位和后续独立设置",
    )?;
    app.restore_edit(true)?;
    assert_ok(app.s.rack().bindings.get(&b'J') == Some(&Binding::Empty), "重做删除后留下了无效的键位")?;
    app.s.rack_mut().bindings.insert(b'J', Binding::Tool(63));
    app.restore_edit(false)?;
    assert_ok(app.s.rack().bindings.get(&b'J') == Some(&Binding::Tool(63)), "撤销不应覆盖重新分配的按键")?;
    writeln!(report, "通过 撤销删除恢复便签键位和图标，重做及独立修改互不覆盖")?;
    app.s.drop_text = true;
    app.s.rack_mut().tool_dock = vec![113, 63, 83];
    app.open(Page::Rack)?;
    app.timer(PULSE, 0);
    app.slide = None;
    app.paint()?;
    settle_thumbs(app)?;
    snap(app, "常用工具挂件")?;
    let before = app.s.clone();
    let pointer = POINT { x: 300, y: 5 };
    transfer::verify_drop(app.h, pointer, &[&path], None, false)?;
    pump(app, 100)?;
    assert_ok(before == app.s && app.ui.incoming.is_some(), "悬停时不得修改资料")?;
    let shot = bounds(app, Act::DropTool(83))?;
    let pos =
        |r: Area, k: f32| POINT { x: ((r.x + r.w / 2) as f32 * k) as i32, y: ((r.y + r.h / 2) as f32 * k) as i32 };
    transfer::verify_drop(app.h, pos(shot, app.dpi), &[&path], None, false)?;
    pump(app, 130)?;
    app.paint()?;
    snap(app, "图片投放区")?;
    app.event(&MSG { hwnd: app.h, message: transfer::OVER, ..unsafe { zeroed() } })?;
    assert_ok(app.s == before && app.ui.incoming.is_none(), "取消拖动不应执行工具")?;
    let msg = "合成便签甲";
    transfer::verify_drop(app.h, pointer, &[], Some(msg), false)?;
    pump(app, 130)?;
    app.paint()?;
    let destination = bounds(app, Act::DropTool(200))?;
    assert_ok(transfer::verify_drop(app.h, pos(destination, app.dpi), &[], Some(msg), true)? != 0, "临时区未接收文本")?;
    pump(app, 230)?;
    assert_ok(
        app.s.texts.first().is_some_and(|v| v.content == msg) && app.s.rack().temporary.len() == 1,
        "临时挂载失败",
    )?;
    app.s.expire_mounts(now() + 3600001);
    assert_ok(
        app.s.texts.iter().any(|n| n.content == msg) && app.s.rack().temporary.is_empty(),
        "取下临时挂件时错误删除原件",
    )?;
    let input = root.join("测试文件.txt");
    fs::write(&input, "未修改")?;
    app.open(Page::Rack)?;
    app.timer(PULSE, 0);
    app.slide = None;
    app.paint()?;
    let input = input.to_string_lossy().into_owned();
    let dest = bounds(app, Act::DropTool(113))?;
    assert_ok(transfer::verify_drop(app.h, pos(dest, app.dpi), &[&input], None, true)? != 0, "工具未命中")?;
    pump(app, 320)?;
    assert_ok(
        app.toolbox.as_ref().is_some_and(|t| t.visible()) && fs::read_to_string(&input)? == "未修改",
        "中转站未打开或原件损坏",
    )?;
    app.toolbox.as_ref().unwrap().snapshot(&root.join("投放到文件中转站.png"))?;
    app.close();
    writeln!(report, "通过 真实 OLE 投放图像、文字、文件，取消无操作，临时挂载到期保留记录，文件中转不改变原件")?;
    sticky::verify_rich(app, &root)?;
    let mut base = Canvas::new(1100, 720)?;
    base.clear(WHITE);
    let mut editor = Editor::new(base, true);
    editor.choose(1);
    editor.begin((160, 170), String::new());
    editor.end((420, 260));
    editor.choose(2);
    editor.begin((490, 220), String::new());
    editor.end((740, 350));
    editor.choose(0);
    editor.begin_pick((115, 100));
    editor.end((780, 420));
    editor.layers(8);
    editor.layers(4);
    let project = root.join("编组.rackshot");
    tools::save_bytes(&project, &editor.project_bytes()?)?;
    assert_ok(editor.multi(), "未框选两个图层")?;
    let mut restored = Editor::open_project(&project, 1100, 720)?;
    restored.choose(0);
    // 载入工程时为工具栏预留空间，命中点也要从源图坐标映射到可视区域。
    let view = restored.area;
    let point = (view.x + 290 * view.w / 1100, view.y + 215 * view.h / 720);
    assert_ok(restored.select_at(point), "工程重开后未命中第一块矩形")?;
    assert_ok(restored.multi(), "工程未保留标注编组")?;
    app.show_editor(restored, rect(0, 0, 1100, 720), 1.)?;
    snap(app, "编组与对齐")?;
    app.close();
    writeln!(report, "通过 多选标注、对齐、保存及重新打开工程保留分组")?;
    let mut pattern = Canvas::new(820, 320)?;
    for (n, p) in pattern.data().iter_mut().enumerate() {
        *p = 0xff000000 | ((n as u32).wrapping_mul(7919) & 0xffffff)
    }
    let mut long = Stitch::start(&pattern.crop(rect(0, 0, 400, 320))?);
    long.set_direction(2)?;
    for dx in [140, 280, 420] {
        let img = long.orient(pattern.crop(rect(dx, 0, 400, 320))?)?;
        assert_ok(long.push(&img), "横向拼接失败")?
    }
    assert_ok(long.output()?.pixels() == pattern.pixels(), "横向输出与原图不一致")?;
    writeln!(report, "通过 横向拼接实际画布和逐像素导出")?;
    if let Some(sample) = std::env::var_os("CLOTHESRACK_TEST_WAV") {
        tools::verify_voice(app, &PathBuf::from(sample), &root)?;
        writeln!(report, "通过 本机离线听写、中间静音后继续识别和工具结果区")?;
    }
    writeln!(report, "通过 图文草稿、封面、附件原件保护、智能挂杆和手动恢复搜索条件")
}
