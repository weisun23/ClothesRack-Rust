//! Mac 验收使用专属临时目录和合成图。禁用系统剪贴板监听、全局热键和截图目录监听。
use super::*;
use std::io::Write;
extern "C" {
    fn cr_verify_status(click: bool, regular: bool) -> bool;
    fn cr_memory(resident: *mut usize, private: *mut usize);
}
pub(super) fn memory() -> (usize, usize) {
    let (mut a, mut b) = (0, 0);
    unsafe { cr_memory(&mut a, &mut b) };
    (a, b)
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
        // 等待时继续分发事件，覆盖生产窗口切换及后台返回的真实顺序。
        pump(app, 8)?;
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
#[path = "../verify/plus.rs"]
mod plus;
fn resources() -> io::Result<[u32; 3]> {
    let (objects, timers) = native::resource_counts();
    let fds = fs::read_dir("/dev/fd")?.count() as u32;
    Ok([objects, timers, fds])
}
include!("../verify_workspace.rs");
include!("../verify_capture.rs");
/// Dock 动画长度取决于机器和系统设置。必须收到窗口通知并确认原生状态，不能只等固定时长。
fn wait_for_panel_state(app: &mut App, minimized: bool) -> io::Result<()> {
    let until = Instant::now() + Duration::from_secs(5);
    let mut stable = None;
    loop {
        let iconic = unsafe { IsIconic(app.h) } != 0;
        let visible = unsafe { IsWindowVisible(app.h) } != 0;
        let preview = app.theme_rack.map(|h| unsafe { IsWindowVisible(h) } != 0);
        let expected = app.panel_minimized == minimized && iconic == minimized && preview != Some(minimized);
        if expected && (minimized || visible) {
            // 完成后再核对一次，确保异步到达的失焦通知不会把刚打开的预览隐藏。
            if stable.get_or_insert_with(Instant::now).elapsed() >= Duration::from_millis(160) {
                return Ok(());
            }
        } else {
            stable = None;
        }
        if Instant::now() >= until {
            return Err(io::Error::other(format!(
                "面板切换超时 页面={:?} 预期最小化={minimized} 系统={iconic} 可见={visible} 通知={} 挂架={preview:?} 活动={}",
                app.ui.page,
                app.panel_minimized,
                app.panel_active()
            )));
        }
        pump(app, 24)?;
    }
}
include!("../verify_navigation.rs");
include!("../verify_desktop.rs");
/// 只给测试目录内的合成图设置来源标志，不修改用户的系统截屏设置。
fn mark_screenshot(path: &Path) -> io::Result<()> {
    let p = macos::cpath(path)?;
    let name = c"com.apple.metadata:kMDItemIsScreenCapture";
    let rc = unsafe {
        libc::setxattr(p.as_ptr(), name.as_ptr(), c"1".as_ptr().cast(), 1, 0, libc::XATTR_CREATE | libc::XATTR_NOFOLLOW)
    };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    assert_ok(macos::system_screenshot(path), "没有读回合成截图来源标记")
}
pub fn run() -> io::Result<()> {
    let _rt = paint::Runtime::start()?;
    let ico = icon();
    let root = std::env::current_dir()?.join(format!("check-{}", std::process::id()));
    fs::create_dir(&root)?;
    if std::env::args_os().nth(2).is_some_and(|s| s == "--shell-test") {
        // 只锁本轮的临时资料目录，让第二个进程沿正式启动路径发送命令。
        let data = root.join("Library/Application Support/ClothesRack-Rust");
        fs::create_dir_all(data.join("Captures"))?;
        assert_ok(native::start_instance(&data, 0)?, "临时工作区单实例锁失败")?;
    }
    init(ico)?;
    let mut report = fs::File::create(root.join("results.txt"))?;
    let mut app = App::new(root.clone(), ico)?;
    assert_ok(
        !app.s.preview_files
            && !app.s.share_guard
            && !app.s.collect_image
            && !app.s.collect_text
            && !app.s.watch
            && !app.s.daily_backup
            && !app.s.draft_enabled
            && !app.s.tool_recovery,
        "初始隐私开关异常",
    )?;
    app.s.watch = false;
    app.s.update_notice = false;
    app.s.reduce_motion = true;
    app.s.shortcuts = false;
    writeln!(report, "macOS · {} · 合成数据原生窗口验收", std::env::consts::ARCH)?;
    match std::env::args().nth(2).as_deref() {
        Some("--image-test") => {
            // 只检查 CI 刚生成的测试包，不发起网络连接，也不打开 Finder 或安装应用。
            let path = std::env::args_os().nth(3).map(PathBuf::from).ok_or_else(|| io::Error::other("未指定 DMG"))?;
            let bytes = fs::read(&path)?;
            let mut release = update::Release {
                tag: format!("v{}", env!("CARGO_PKG_VERSION")),
                size: bytes.len() as u64,
                digest: update::digest(&bytes)?,
                notes: String::new(),
            };
            drop(bytes);
            update::validate(&path, &release)?;
            release.digest = "0".repeat(64);
            assert_ok(update::validate(&path, &release).is_err(), "更新器未拒绝错误摘要")?;
            return writeln!(report, "通过 磁盘映像离线校验、应用标识、版本、代码签名及错误摘要拦截");
        }
        Some("--shell-test") => {
            // 只操作本进程的菜单栏按钮，禁止真实按键、剪贴板监听、截图及登录项注册。
            assert_ok(tray(app.h, ico, true), "没有创建菜单栏图标")?;
            assert_ok(unsafe { cr_verify_status(true, false) }, "后台启动的菜单栏入口或 Dock 状态异常")?;
            pump(&mut app, 400)?;
            assert_ok(app.ui.page == Page::Rack && unsafe { IsWindowVisible(app.h) != 0 }, "点击菜单栏未展开挂架")?;
            let h = app.h;
            native::verify_menu(h, || app.tray_menu())?;
            assert_ok(app.ui.page == Page::Hidden, "菜单收起挂架未生效")?;
            // 现有实例收到命令前不允许第二次启动注册菜单或热键。子进程只使用上面锁定的临时 HOME。
            let exe = std::env::current_exe()?;
            assert_ok(!records::portable(&exe, false), "禁止从便携工作区启动第二个验收进程")?;
            let mut second = std::process::Command::new(exe)
                .arg("open-preferences")
                .env("HOME", &root)
                .current_dir(&root)
                .spawn()?;
            let until = Instant::now() + Duration::from_secs(10);
            let status = loop {
                if let Some(status) = second.try_wait()? {
                    break status;
                }
                if Instant::now() >= until {
                    second.kill()?;
                    second.wait()?;
                    return Err(io::Error::other("第二次启动未交回运行中的进程"));
                }
                pump(&mut app, 40)?;
            };
            while app.ui.page != Page::Settings && Instant::now() < until {
                pump(&mut app, 40)?;
            }
            let other = root.join("Library/Application Support/ClothesRack-Rust");
            assert_ok(
                status.success()
                    && app.ui.page == Page::Settings
                    && !other.join("state.json").exists()
                    && !other.join("runtime.log").exists(),
                "第二个进程没有把设置命令交给原窗口",
            )?;
            writeln!(report, "通过 临时资料目录互斥、第二实例唤起设置、原实例接收和重复写入防护")?;
            pump(&mut app, 500)?;
            assert_ok(
                unsafe { cr_verify_status(false, true) } && native::panel_status(app.h, true),
                "打开设置未进入 Dock",
            )?;
            app.action(Act::Minimize)?;
            wait_for_panel_state(&mut app, true)?;
            assert_ok(unsafe { cr_verify_status(true, true) }, "最小化期间菜单栏或 Dock 丢失")?;
            pump(&mut app, 80)?;
            wait_for_panel_state(&mut app, false)?;
            assert_ok(
                app.ui.page == Page::Rack && unsafe { cr_verify_status(false, false) },
                "菜单栏没有从最小化切换回挂架",
            )?;
            app.command(12)?;
            app.open(Page::Tools)?;
            app.close();
            pump(&mut app, 300)?;
            assert_ok(unsafe { cr_verify_status(false, true) }, "工具箱仍在时 Dock 图标消失")?;
            app.toolbox.take();
            pump(&mut app, 300)?;
            assert_ok(unsafe { cr_verify_status(false, false) }, "普通窗口全关后 Dock 图标未收起")?;
            assert_ok(tray(app.h, ico, false), "菜单栏图标卸载失败")?;
            return writeln!(report, "通过 菜单栏图标、单击与原生菜单、设置和工具箱共同维护 Dock 入口");
        }
        Some("--clipboard-test") => {
            app.save()?;
            let mut source = Canvas::new(800, 600)?;
            source.clear(0xff125abc);
            let mut ed = Editor::new(source, false);
            ed.pointer = (125, 202);
            app.show_editor(ed, rect(0, 0, 800, 600), 1.)?;
            for (shift, expected) in [(false, "#125ABC"), (true, "rgb(18, 90, 188)")] {
                assert_ok(native::verify_color_key(app.h, shift), "画布未收到按键")?;
                pump(&mut app, 90)?;
                assert_ok(
                    plain_text().as_deref() == Some(expected)
                        && app
                            .ed
                            .as_ref()
                            .and_then(|e| e.picked.as_ref())
                            .is_some_and(|(_, s, ok)| *ok && s == expected),
                    "按键取色、剪贴板和提示不一致",
                )?;
            }
            app.close();
            assert_ok(plain_text().as_deref() == Some("rgb(18, 90, 188)"), "退出后丢失色值")?;
            writeln!(report, "通过 画布的 C 与 Shift+C、提示、独立粘贴板及退出后读取")?;
            tools::verify_clip(&mut app, || plain_text().unwrap_or_default())?;
            return writeln!(report, "通过 剪贴板编辑页私有粘贴板、仅保存、保存并复制、二维码、组合试运行和后台切换");
        }
        Some("--ocr-test") => {
            app.save()?;
            return verify_ocr(&mut app, &root, &mut report);
        }
        Some("--capture-test") => {
            app.save()?;
            verify_snip(&mut app, &root, &mut report)?;
            verify_long_editor(&mut app, &root, &mut report)?;
            return Ok(());
        }
        Some("--history-test") => {
            app.save()?;
            verify_history(&mut app, &root, &mut report)?;
            app.s = State::default();
            app.save()?;
            return verify_retention(&mut app, &root, &mut report);
        }
        Some("--record-test") => {
            sticky::verify(&mut app, &root)?;
            writeln!(report, "通过 桌面便签提醒、合并、撤销与隐私保护")?;
            demo::verify(&root)?;
            writeln!(report, "通过 演示画笔、聚光灯、放大镜及冻结")?;
            record::verify(&root)?;
            writeln!(report, "通过 MP4、GIF、静音 AAC、存档、时长、多段裁剪、遮挡与封面回读")?;
            verify_video_preview(&mut app, &root, &mut report)?;
            record::verify_panel(&mut app, &root)?;
            writeln!(report, "通过 录屏面板和裁剪选区操作")?;
            return Ok(());
        }
        Some("--tools-test") => {
            app.save()?;
            app.open(Page::Tools)?;
            return tools::verify(&mut app, &root, &mut report);
        }
        _ => {}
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
    let first = Canvas::load(&files[0], 4096)?;
    assert_ok(
        copy_text(app.h, "仅用于本次验收") && plain_text().as_deref() == Some("仅用于本次验收"),
        "独立粘贴板文字异常",
    )?;
    assert_ok(
        copy_image(app.h, &first, None)
            && matches!(read_clip(false,true,false),Some(Clip::Image(v)) if v.pixels()==first.pixels()),
        "独立粘贴板图片回读异常",
    )?;
    assert_ok(
        copy_paths(app.h, &[&files[0], &files[1]]) && copied_files().is_some_and(|p| p == files[..2]),
        "独立粘贴板文件异常",
    )?;
    writeln!(report, "通过 独立粘贴板文字、图片像素和多文件回读")?;
    match std::env::args().nth(2).as_deref() {
        Some("--organize-test") => return verify_organize(&mut app, &root, &mut report),
        Some("--parity-test") => {
            // 与 Windows 验收相同，先在默认组保留一张已关闭的旋转贴图，再检查不同组各自的恢复历史。
            let item = app.s.rack().rods[0].items[0].clone();
            app.pin_item(item.clone(), false)?;
            plus::files_ready(&mut app)?;
            app.pin_action(0, Act::Number(0))?;
            app.save_pins();
            let (group, restored) = pin::restore(&root, &app.s, &mut Vec::new())?;
            assert_ok(
                group == 0 && restored.len() == 1 && app.pins[0].img.pixels() == restored[0].img.pixels(),
                "贴图像素回读不一致",
            )?;
            drop(restored);
            app.pin_action(0, Act::Close)?;
            app.save_pins();
            assert_ok(pin::restore(&root, &app.s, &mut Vec::new())?.1.is_empty(), "关闭贴图重启后重新出现")?;
            writeln!(report, "通过 旋转贴图像素、关闭后重载和默认组恢复历史")?;
            app.s.reduce_motion = false;
            return parity(&mut app, &root, &item, &mut report);
        }
        Some("--import-test") => {
            // 单独的空场景从边缘拖入，核对相对落点、图标和原件保护。
            app.s.scenes.push(Scene::new("拖入验证".into()));
            app.s.scene = app.s.scenes.len() - 1;
            app.save()?;
            verify_interactions(&mut app, &root, &mut report)?;
            verify_migration(&mut app, &root, &mut report)?;
            return verify_background(&mut app, &root, &mut report);
        }
        Some("--panel-test") => {
            verify_search_storage(&mut app, &root, &mut report)?;
            return verify_navigation(&mut app, &mut report);
        }
        Some("--gallery-test") => {
            app.open(Page::Themes)?;
            pump(&mut app, 250)?;
            settle_thumbs(&mut app)?;
            return verify_gallery(&mut app, &root, &mut report);
        }
        Some("--note-test") => return plus::quick_notes(&mut app, &mut report),
        Some("--plus-test") => return plus::run(&mut app, &mut report),
        _ => {}
    }
    verify_workspace(&mut app, &root, &mut report)?;
    app.close();
    let mut editor = Editor::new(Canvas::load(&files[0], 4096)?, false);
    editor.area = editor.bounds();
    editor.choose(5);
    editor.begin((130, 120), String::new());
    editor.end((270, 240));
    files::verify_stamp(&root, &files[..2], editor.stamp()?)?;
    files::verify_export(&root, &files[..2])?;
    files::verify_archive(&mut app)?;
    writeln!(report, "通过 批量标注、无损 WebP、PDF 拼图和跨目录迁移")?;
    smoke(&mut app, &root, &mut report)?;
    writeln!(report, "通过 macOS 应用级验证")?;
    Ok(())
}
fn smoke(app: &mut App, root: &Path, report: &mut fs::File) -> io::Result<()> {
    for (page, label) in [
        (Page::Home, "首页"),
        (Page::Settings, "设置"),
        (Page::Images, "图片篮子"),
        (Page::Texts, "文字信封"),
        (Page::Search, "搜索"),
        (Page::Scenes, "工作场景"),
    ] {
        writeln!(report, "检查面板 {label}")?;
        app.open(page)?;
        pump(app, 75)?;
        settle_thumbs(app)?;
        app.paint()?;
        plus::snap(app, label)?;
    }
    app.open(Page::Rack)?;
    app.slide = None;
    app.timer(PULSE, 0);
    settle_thumbs(app)?;
    for i in 0..MATERIALS.len() {
        if i % 12 == 0 {
            writeln!(report, "检查挂架主题 {i}")?;
            pump(app, 16)?;
        }
        app.s.theme = i;
        app.paint()?;
        if i == model::SPRING {
            plus::snap(app, "挂架预览")?;
        }
        assert_ok(app.ui.hits.iter().any(|(_, a)| matches!(a, Act::Card(..))), "切换主题后挂件不可用")?;
    }
    writeln!(report, "通过 {} 款主题与六个面板", MATERIALS.len())?;
    let before = app.s.clone();
    app.s.validate()?;
    app.save()?;
    assert_ok(records::load(root)? == app.s && app.s.images == before.images, "设置回读失败")?;
    Ok(())
}
