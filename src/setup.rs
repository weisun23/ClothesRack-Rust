#![windows_subsystem = "windows"]
//! 当前用户的独立安装器。只更新带本产品标志的目录，不关闭 C# 版，不改旧版注册信息和用户资料。
use std::{
    ffi::c_void,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
    ptr::{null, null_mut},
};
use windows_sys::{
    core::{w, GUID},
    Win32::{
        Foundation::*,
        System::{Com::*, LibraryLoader::*, Registry::*, Threading::*},
        UI::{Controls::*, Shell::*, WindowsAndMessaging::*},
    },
};
const KEY: *const u16 = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\ClothesRackRust");
const ID: &str = "ClothesRack.Rust.2";
const PRODUCT: &str = "晾衣架 Rust";
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn file(p: &Path) -> Vec<u16> {
    wide(&p.to_string_lossy())
}
fn fail(s: &str) -> io::Error {
    io::Error::other(s.to_owned())
}
fn message(s: &str, buttons: u32) -> bool {
    unsafe { MessageBoxW(null_mut(), wide(s).as_ptr(), wide(PRODUCT).as_ptr(), buttons | MB_TOPMOST) == IDYES }
}
fn target() -> io::Result<PathBuf> {
    unsafe {
        let mut data = [0u16; 32768];
        let mut n = std::mem::size_of_val(&data) as u32;
        if RegGetValueW(
            HKEY_CURRENT_USER,
            KEY,
            w!("InstallLocation"),
            RRF_RT_REG_SZ,
            null_mut(),
            data.as_mut_ptr().cast(),
            &mut n,
        ) == 0
        {
            let path = PathBuf::from(String::from_utf16_lossy(
                &data[..data.iter().position(|&v| v == 0).unwrap_or(data.len())],
            ));
            if path.is_absolute() && ours(&path) {
                return Ok(path);
            }
        }
    }
    Ok(PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or_else(|| fail("无法确定安装目录"))?)
        .join("Programs/ClothesRack-Rust"))
}
fn asset(id: usize) -> io::Result<&'static [u8]> {
    unsafe {
        let module = GetModuleHandleW(null());
        let res = FindResourceW(module, id as _, 10 as _);
        if res.is_null() {
            return Err(fail("安装包缺少资源，请下载正式打包的 EXE"));
        }
        let size = SizeofResource(module, res) as usize;
        let data = LockResource(LoadResource(module, res));
        if data.is_null() || size == 0 {
            return Err(fail("安装资源损坏"));
        }
        Ok(std::slice::from_raw_parts(data.cast(), size))
    }
}
fn stop_owned(exe: &Path) -> io::Result<()> {
    unsafe {
        let hwnd = FindWindowW(w!("ClothesRack.Rust.2"), w!("晾衣架 · Rust"));
        if hwnd.is_null() {
            return Ok(());
        }
        stop_window(hwnd, exe)
    }
}
/// 只通知目标安装目录中的实例正常退出，路径不符或编辑尚未结束时停止升级。
fn stop_window(hwnd: HWND, exe: &Path) -> io::Result<()> {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | 0x100000, 0, pid);
        if process.is_null() {
            return Err(fail("请先关闭正在运行的晾衣架 Rust"));
        }
        let mut buf = [0u16; 32768];
        let mut n = buf.len() as u32;
        let matched = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut n) != 0
            && fs::canonicalize(PathBuf::from(String::from_utf16_lossy(&buf[..n as usize])))
                .is_ok_and(|p| exe.canonicalize().is_ok_and(|t| p == t));
        let done = matched
            && PostMessageW(hwnd, WM_APP + 13, 0, 0) != 0
            && WaitForSingleObject(process, 6000) == WAIT_OBJECT_0;
        CloseHandle(process);
        if !done {
            return Err(fail("请完成截图或编辑并退出晾衣架 Rust，再继续安装。"));
        }
        Ok(())
    }
}
/// 只记录安装器需要写入的值。失败时恢复旧类型与字节，保留其他值和子键。
fn register_at(dir: &Path, key_name: *const u16, inject: bool) -> io::Result<()> {
    unsafe {
        let mut key = null_mut();
        let mut disposition = 0;
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            key_name,
            0,
            null(),
            0,
            KEY_SET_VALUE | KEY_QUERY_VALUE,
            null(),
            &mut key,
            &mut disposition,
        ) != 0
        {
            return Err(fail("无法登记卸载信息"));
        }
        let mut old: Vec<(Vec<u16>, u32, Option<Vec<u8>>)> = vec![];
        let result = (|| -> io::Result<()> {
            for (name, data) in [
                ("DisplayName", PRODUCT.into()),
                ("DisplayVersion", env!("CARGO_PKG_VERSION").into()),
                ("InstallLocation", dir.display().to_string()),
                ("DisplayIcon", dir.join("ClothesRack.exe").display().to_string()),
                ("UninstallString", format!("\"{}\" --uninstall", dir.join("Uninstall.exe").display())),
            ] {
                let name = wide(name);
                let mut kind = 0;
                let mut len = 0;
                let rc = RegQueryValueExW(key, name.as_ptr(), null_mut(), &mut kind, null_mut(), &mut len);
                let prev = match rc {
                    ERROR_FILE_NOT_FOUND => None,
                    ERROR_SUCCESS if len <= 1024 * 1024 => {
                        let mut buf = vec![0u8; len as usize];
                        if RegQueryValueExW(key, name.as_ptr(), null_mut(), &mut kind, buf.as_mut_ptr(), &mut len) != 0
                        {
                            return Err(fail("原卸载信息读取失败"));
                        }
                        buf.truncate(len as usize);
                        Some(buf)
                    }
                    _ => return Err(fail("无法保存原安装信息")),
                };
                let v = wide(&data);
                if RegSetValueExW(key, name.as_ptr(), 0, REG_SZ, v.as_ptr().cast(), (v.len() * 2) as u32) != 0 {
                    return Err(fail("卸载信息更新失败"));
                }
                old.push((name, kind, prev));
                if inject && old.len() == 3 {
                    return Err(fail("测试注册失败"));
                }
            }
            Ok(())
        })();
        let mut ok = true;
        if result.is_err() {
            for (name, kind, before) in old.into_iter().rev() {
                let status = if let Some(data) = before {
                    RegSetValueExW(key, name.as_ptr(), 0, kind, data.as_ptr(), data.len() as u32)
                } else {
                    RegDeleteValueW(key, name.as_ptr())
                };
                ok &= status == 0;
            }
        }
        RegCloseKey(key);
        if result.is_err() && disposition == REG_CREATED_NEW_KEY {
            ok &= RegDeleteKeyW(HKEY_CURRENT_USER, key_name) == 0
        }
        if !ok {
            return Err(fail("注册信息回滚不完整，请重新安装。"));
        }
        result
    }
}
fn desktop() -> io::Result<PathBuf> {
    unsafe {
        let mut p = null_mut();
        if SHGetKnownFolderPath(&FOLDERID_Desktop, 0, null_mut(), &mut p) != 0 || p.is_null() {
            return Err(fail("找不到桌面"));
        }
        let mut n = 0;
        while *p.add(n) != 0 {
            n += 1
        }
        let home = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
        CoTaskMemFree(p.cast());
        Ok(PathBuf::from(home).join("晾衣架 Rust.lnk"))
    }
}
/// 通过系统 ShellLink 创建快捷方式。已存在的用户同名链接不会被覆盖。
fn shortcut(exe: &Path, dest: &Path) -> io::Result<()> {
    unsafe {
        let clsid = GUID::from_u128(0x00021401_0000_0000_c000_000000000046);
        let link_id = GUID::from_u128(0x000214f9_0000_0000_c000_000000000046);
        let persist_id = GUID::from_u128(0x0000010b_0000_0000_c000_000000000046);
        let mut link = null_mut();
        if CoCreateInstance(&clsid, null_mut(), CLSCTX_INPROC_SERVER, &link_id, &mut link) < 0 {
            return Err(fail("无法创建桌面快捷方式"));
        }
        type Obj = *mut c_void;
        let slot = |p: Obj, i: usize| *(*(p as *const *const usize)).add(i);
        let release = |p: Obj| {
            let f: unsafe extern "system" fn(Obj) -> u32 = std::mem::transmute(slot(p, 2));
            f(p);
        };
        let set: unsafe extern "system" fn(Obj, *const u16) -> i32 = std::mem::transmute(slot(link, 20));
        let query: unsafe extern "system" fn(Obj, *const GUID, *mut Obj) -> i32 = std::mem::transmute(slot(link, 0));
        let mut persist = null_mut();
        let mut ok = false;
        if set(link, file(exe).as_ptr()) >= 0 && query(link, &persist_id, &mut persist) >= 0 {
            let save: unsafe extern "system" fn(Obj, *const u16, i32) -> i32 = std::mem::transmute(slot(persist, 6));
            ok = save(persist, file(dest).as_ptr(), 1) >= 0;
            release(persist)
        }
        release(link);
        if !ok {
            return Err(fail("快捷方式保存失败"));
        }
        Ok(())
    }
}
/// 只迁移安装器登记且内容未被修改的旧链接。桌面重定向到其他卷时也不覆盖同名文件。
fn install_link(dir: &Path, link: &Path) -> io::Result<()> {
    use std::io::Write;
    if link.try_exists()? {
        return Ok(());
    }
    let old = link.with_file_name("晾衣架 Rust 预览版.lnk");
    let backup = dir.join(".shortcut");
    if old.try_exists()? {
        let Some(content) =
            fs::read(&backup).ok().filter(|data| !data.is_empty() && fs::read(&old).is_ok_and(|v| &v == data))
        else {
            return Ok(());
        };
        fs::File::create_new(link)?.write_all(&content)?;
        fs::remove_file(old)?;
    } else {
        shortcut(&dir.join("ClothesRack.exe"), link)?;
        fs::write(backup, fs::read(link)?)?;
    }
    Ok(())
}
fn ours(dir: &Path) -> bool {
    fs::read_to_string(dir.join(".clothesrack-rust")).is_ok_and(|v| v == ID)
}
fn install(dir: &Path, system: bool) -> io::Result<()> {
    install_checked(dir, system, null_mut(), || if system { register_at(dir, KEY, false) } else { Ok(()) })
}
fn install_checked(dir: &Path, system: bool, owner: HWND, commit: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
    let progress = |n| {
        if !owner.is_null() {
            unsafe {
                PostMessageW(owner, TDM_SET_PROGRESS_BAR_POS as u32, n, 0);
            }
        }
    };
    progress(5);
    let program = asset(101)?;
    let notice = asset(102)?;
    if !program.starts_with(b"MZ") {
        return Err(fail("主程序不是有效的 Windows 文件"));
    }
    fs::create_dir_all(dir)?;
    if dir.is_symlink() || !ours(dir) && fs::read_dir(dir)?.next().is_some() {
        return Err(fail("安装目录中有其他内容，已保留原文件并停止安装。"));
    }
    let exe = dir.join("ClothesRack.exe");
    let upgrade = system && exe.exists();
    let stage = dir.join(format!(".install-{}", std::process::id()));
    fs::create_dir(&stage)?;
    progress(15);
    fs::write(stage.join("ClothesRack.exe"), program)?;
    fs::write(stage.join("LICENSE.txt"), notice)?;
    fs::write(stage.join(".clothesrack-rust"), ID)?;
    fs::copy(std::env::current_exe()?, stage.join("Uninstall.exe"))?;
    let names = ["ClothesRack.exe", "LICENSE.txt", "Uninstall.exe", ".clothesrack-rust"];
    progress(35);
    let mut written = vec![];
    let result = (|| -> io::Result<()> {
        if upgrade {
            stop_owned(&exe)?
        }
        for (n, name) in names.iter().enumerate() {
            let path = dir.join(name);
            let backup = stage.join(format!("old{n}"));
            if path.exists() {
                fs::rename(&path, &backup)?
            }
            written.push((path.clone(), backup));
            fs::rename(stage.join(name), &path)?;
            progress(45 + n * 10);
        }
        if fs::read(&exe)? != program {
            return Err(fail("安装后校验失败"));
        }
        progress(85);
        commit()?;
        progress(95);
        Ok(())
    })();
    for (path, backup) in written.into_iter().rev() {
        if result.is_err() {
            if path.exists() {
                fs::remove_file(path.as_path())?
            }
            if backup.exists() {
                fs::rename(backup, path)?
            }
        } else if backup.exists() {
            fs::remove_file(backup)?
        }
    }
    for name in names {
        let p = stage.join(name);
        if p.exists() {
            fs::remove_file(p)?
        }
    }
    fs::remove_dir(stage)?;
    result?;
    if system {
        if let Ok(link) = desktop() {
            if let Err(e) = install_link(dir, &link) {
                eprintln!("桌面快捷方式未更新 {e}");
            }
        }
    }
    Ok(())
}
fn remove(dir: &Path) -> io::Result<()> {
    if !ours(dir) || dir.is_symlink() {
        return Err(fail("找不到晾衣架 Rust 的安装标志，已停止卸载。"));
    }
    stop_owned(&dir.join("ClothesRack.exe"))?;
    if let (Ok(link), Ok(copy)) = (desktop(), fs::read(dir.join(".shortcut"))) {
        for path in [link.with_file_name("晾衣架 Rust 预览版.lnk"), link] {
            if !copy.is_empty() && fs::read(&path).is_ok_and(|v| v == copy) {
                fs::remove_file(path)?
            }
        }
    }
    remove_program_files(dir)?;
    unsafe {
        let mut run = null_mut();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"),
            0,
            KEY_SET_VALUE,
            &mut run,
        ) == 0
        {
            RegDeleteValueW(run, w!("ClothesRackRust"));
            RegCloseKey(run);
        }
        RegDeleteKeyW(HKEY_CURRENT_USER, KEY);
    }
    Ok(())
}
/// 已验证安装标志后，仅卸载本程序登记的文件，保留所在目录里的个人文件。
fn remove_program_files(dir: &Path) -> io::Result<()> {
    for name in ["ClothesRack.exe", "LICENSE.txt", "Uninstall.exe", ".shortcut", ".clothesrack-rust"] {
        let p = dir.join(name);
        if p.is_file() {
            fs::remove_file(p)?
        }
    }
    if fs::read_dir(dir)?.next().is_none() {
        fs::remove_dir(dir)?
    }
    Ok(())
}
/// 临时程序自行创建独立桌面。校验进程号和路径后再发送安装器使用的退出消息。
fn verify_running(root: &Path, exe: &Path) -> io::Result<()> {
    use std::time::{Duration, Instant};
    let mut child = Command::new(exe).current_dir(root).args(["--verify", "--upgrade-test"]).spawn()?;
    let marker = root.join(format!("check-{}/window-id", child.id()));
    let start = Instant::now();
    let hwnd = loop {
        if let Some(id) = fs::read_to_string(&marker).ok().and_then(|v| v.parse::<usize>().ok()) {
            break id as HWND;
        }
        if child.try_wait()?.is_some() || start.elapsed() > Duration::from_secs(10) {
            return Err(fail("独立升级窗口启动失败"));
        }
        std::thread::sleep(Duration::from_millis(30))
    };
    // COM 所在的安装线程已有窗口，在新线程进入子程序的隔离桌面，验证和实际安装相同的查找路径。
    let expected = child.id();
    let handle = hwnd as usize;
    let path = exe.to_owned();
    std::thread::spawn(move || -> io::Result<()> {
        use windows_sys::Win32::System::StationsAndDesktops::*;
        unsafe {
            let name = wide(&format!("RackVerify-{expected}"));
            let desk = OpenDesktopW(name.as_ptr(), 0, 0, 0x1ff);
            if desk.is_null() {
                return Err(io::Error::last_os_error());
            }
            let original = GetThreadDesktop(GetCurrentThreadId());
            if SetThreadDesktop(desk) == 0 {
                let error = io::Error::last_os_error();
                CloseDesktop(desk);
                return Err(error);
            }
            let result = (|| {
                let hwnd = FindWindowW(w!("ClothesRack.Rust.2"), w!("晾衣架 · Rust"));
                let mut pid = 0;
                GetWindowThreadProcessId(hwnd, &mut pid);
                if pid != expected || hwnd as usize != handle {
                    return Err(fail("独立桌面的窗口和测试进程不匹配"));
                }
                if stop_owned(&std::env::current_exe()?).is_ok() || IsWindow(hwnd) == 0 {
                    return Err(fail("不同安装路径测试失败"));
                }
                stop_owned(&path)
            })();
            SetThreadDesktop(original);
            CloseDesktop(desk);
            result
        }
    })
    .join()
    .map_err(|_| fail("升级测试线程异常"))??;
    if !child.wait()?.success() {
        return Err(fail("运行中的临时实例未正常退出"));
    }
    Ok(())
}
/// 安装在后台完成，界面线程仍能重绘。写入期间禁止退出，避免中断备份和回滚。
struct Wizard {
    dir: PathBuf,
    system: bool,
    worker: Option<std::thread::JoinHandle<io::Result<()>>>,
    result: Option<io::Result<()>>,
}
const INSTALL: i32 = 101;
const BROWSE: i32 = 102;

fn choose_directory(owner: HWND) -> io::Result<Option<PathBuf>> {
    unsafe {
        let info = BROWSEINFOW {
            hwndOwner: owner,
            lpszTitle: w!("选择安装位置，程序将新建 ClothesRack-Rust 子目录"),
            ulFlags: BIF_NEWDIALOGSTYLE | BIF_RETURNONLYFSDIRS,
            ..std::mem::zeroed()
        };
        let pidl = SHBrowseForFolderW(&info);
        if pidl.is_null() {
            return Ok(None);
        }
        let mut buf = [0u16; 260];
        let ok = SHGetPathFromIDListW(pidl, buf.as_mut_ptr());
        CoTaskMemFree(pidl.cast());
        if ok == 0 {
            return Err(fail("目录无效"));
        }
        let path = String::from_utf16_lossy(&buf[..buf.iter().position(|&x| x == 0).unwrap_or(buf.len())]);
        Ok(Some(PathBuf::from(path).join("ClothesRack-Rust")))
    }
}
fn dialog_text(hwnd: HWND, element: i32, s: &str) {
    unsafe {
        SendMessageW(hwnd, TDM_SET_ELEMENT_TEXT as u32, element as usize, wide(s).as_ptr() as isize);
    }
}
unsafe extern "system" fn wizard_event(h: HWND, msg: i32, id: usize, _: isize, data: isize) -> i32 {
    if !matches!(msg, TDN_CREATED | TDN_BUTTON_CLICKED | TDN_TIMER) {
        return 0;
    }
    // 目录选择器会进入嵌套消息循环，打开时不保留可变借用。
    if msg == TDN_BUTTON_CLICKED && id as i32 == BROWSE {
        if (*(data as *const Wizard)).worker.is_some() || (*(data as *const Wizard)).result.is_some() {
            return 1;
        }
        match choose_directory(h) {
            Ok(Some(path)) => {
                let wizard = &mut *(data as *mut Wizard);
                wizard.dir = path;
                dialog_text(h, TDE_CONTENT, &wizard.content());
            }
            Ok(None) => (),
            Err(e) => dialog_text(h, TDE_FOOTER, &e.to_string()),
        }
        return 1;
    }
    let wizard = &mut *(data as *mut Wizard);
    let enable = |button: i32, on: bool| {
        SendMessageW(h, TDM_ENABLE_BUTTON as u32, button as usize, on as isize);
    };
    match msg {
        TDN_CREATED if !wizard.system => {
            PostMessageW(h, TDM_CLICK_BUTTON as u32, INSTALL as usize, 0);
        }
        TDN_BUTTON_CLICKED => {
            if wizard.worker.is_some() {
                return 1;
            }
            if wizard.result.is_some() || id as i32 == IDCANCEL {
                return 0;
            }
            if id as i32 != INSTALL {
                return 1;
            }
            for b in [INSTALL, BROWSE, IDCANCEL] {
                enable(b, false);
            }
            dialog_text(h, TDE_MAIN_INSTRUCTION, "正在安装晾衣架");
            dialog_text(h, TDE_FOOTER, "正在准备文件并安全退出旧版，请稍候…");
            let owner = h as usize;
            let dir = wizard.dir.clone();
            let system = wizard.system;
            wizard.worker = Some(std::thread::spawn(move || {
                if CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) < 0 {
                    return Err(fail("安装线程初始化失败"));
                }
                let result = install_checked(&dir, system, owner as HWND, || {
                    if system {
                        register_at(&dir, KEY, false)
                    } else {
                        Ok(())
                    }
                });
                CoUninitialize();
                result
            }));
            return 1;
        }
        TDN_TIMER if wizard.worker.as_ref().is_some_and(|job| job.is_finished()) => {
            let mut result = wizard.worker.take().unwrap().join().unwrap_or_else(|_| Err(fail("安装线程异常退出")));
            if !wizard.system && result.is_ok() {
                unsafe extern "system" fn check_progress(control: HWND, data: isize) -> BOOL {
                    let mut name = [0u16; 64];
                    let n = GetClassNameW(control, name.as_mut_ptr(), 64) as usize;
                    if String::from_utf16_lossy(&name[..n]).eq_ignore_ascii_case("msctls_progress32") {
                        *(data as *mut isize) = SendMessageW(control, PBM_GETPOS, 0, 0);
                        return 0;
                    }
                    1
                }
                let mut progress = 0isize;
                EnumChildWindows(h, Some(check_progress), (&mut progress as *mut isize) as isize);
                if progress < 5 {
                    result = Err(fail("安装进度条未响应"));
                }
            }
            let success = result.is_ok();
            wizard.result = Some(result);
            if success {
                SendMessageW(h, TDM_SET_PROGRESS_BAR_POS as u32, 100, 0);
                dialog_text(h, TDE_MAIN_INSTRUCTION, "安装完成");
                dialog_text(
                    h,
                    TDE_CONTENT,
                    &format!(
                        "晾衣架 Rust {} 已准备就绪。\n\n安装位置\n{}",
                        env!("CARGO_PKG_VERSION"),
                        wizard.dir.display()
                    ),
                );
                dialog_text(h, TDE_FOOTER, "启动后可在系统托盘打开晾衣架，或在偏好设置中修改快捷键。");
                let browse = GetDlgItem(h, BROWSE);
                if !browse.is_null() {
                    ShowWindow(browse, SW_HIDE);
                }
                SetDlgItemTextW(h, INSTALL, w!("立即启动"));
                SetDlgItemTextW(h, IDCANCEL, w!("关闭"));
                enable(INSTALL, true);
                enable(IDCANCEL, true);
            }
            if !success || !wizard.system {
                enable(IDCANCEL, true);
                PostMessageW(h, TDM_CLICK_BUTTON as u32, IDCANCEL as usize, 0);
            }
        }
        _ => (),
    }
    0
}
impl Wizard {
    fn content(&self) -> String {
        let hint = if ours(&self.dir) {
            "将正常退出正在运行的 Rust 版，保留图片、文字和个人设置。"
        } else {
            "仅为当前用户安装，与原 1.x 版互不影响。"
        };
        format!("{hint}\n\n安装位置\n{}", self.dir.display())
    }
    fn show(dir: PathBuf, system: bool) -> io::Result<()> {
        let mut wizard = Self { dir, system, worker: None, result: None };
        let upgrade = ours(&wizard.dir);
        let verb = if upgrade { "升级" } else { "安装" };
        let title = wide(&format!("{}晾衣架 Rust  {}", verb, env!("CARGO_PKG_VERSION")));
        let content = wide(&wizard.content());
        let buttons = [
            TASKDIALOG_BUTTON {
                nButtonID: INSTALL,
                pszButtonText: if upgrade { w!("开始升级") } else { w!("开始安装") },
            },
            TASKDIALOG_BUTTON { nButtonID: IDCANCEL, pszButtonText: w!("取消") },
            TASKDIALOG_BUTTON { nButtonID: BROWSE, pszButtonText: w!("更改位置…") },
        ];
        let mut button = 0;
        unsafe {
            let icon = LoadIconW(GetModuleHandleW(null()), 1 as _);
            let config = TASKDIALOGCONFIG {
                cbSize: std::mem::size_of::<TASKDIALOGCONFIG>() as u32,
                dwFlags: TDF_ALLOW_DIALOG_CANCELLATION
                    | TDF_CALLBACK_TIMER
                    | TDF_SHOW_PROGRESS_BAR
                    | TDF_USE_HICON_MAIN,
                Anonymous1: TASKDIALOGCONFIG_0 { hMainIcon: icon },
                pszWindowTitle: w!("晾衣架安装程序"),
                pszMainInstruction: title.as_ptr(),
                pszContent: content.as_ptr(),
                pszFooter: w!("安装程序会校验写入的文件，并在桌面创建快捷方式。"),
                cButtons: if upgrade { 2 } else { 3 },
                pButtons: buttons.as_ptr(),
                nDefaultButton: INSTALL,
                pfCallback: Some(wizard_event),
                lpCallbackData: (&mut wizard as *mut Self) as isize,
                cxWidth: 285,
                ..std::mem::zeroed()
            };
            let hr = TaskDialogIndirect(&config, &mut button, null_mut(), null_mut());
            if hr < 0 {
                return Err(io::Error::other(format!("安装窗口初始化失败 {hr:#x}")));
            }
        }
        if let Some(result) = wizard.result {
            result?;
            if system && button == INSTALL {
                Command::new(wizard.dir.join("ClothesRack.exe")).spawn()?;
            }
        } else if !system {
            return Err(fail("安装向导未完成"));
        }
        Ok(())
    }
}

/// 在独立桌面走真实的安装按钮、进度和关闭事件，禁止写入系统安装记录。
fn verify_wizard(dir: PathBuf) -> io::Result<()> {
    use windows_sys::Win32::System::StationsAndDesktops::*;
    std::thread::spawn(move || unsafe {
        let original = GetThreadDesktop(GetCurrentThreadId());
        let name = wide(&format!("RackSetup-{}", std::process::id()));
        let desk = CreateDesktopW(name.as_ptr(), null(), null(), 0, 0x1ff, null());
        if desk.is_null() {
            return Err(io::Error::last_os_error());
        }
        let result = if SetThreadDesktop(desk) == 0 {
            Err(io::Error::last_os_error())
        } else if CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) < 0 {
            Err(fail("安装测试初始化失败"))
        } else {
            let result = Wizard::show(dir, false);
            CoUninitialize();
            result
        };
        SetThreadDesktop(original);
        CloseDesktop(desk);
        result
    })
    .join()
    .unwrap_or_else(|_| Err(fail("安装界面校验失败")))
}

fn run(mode: &str) -> io::Result<()> {
    if mode == "--verify" {
        let root = std::env::current_dir()?.join(format!("安装校验-{}", std::process::id()));
        fs::create_dir(&root)?;
        verify_wizard(root.clone())?;
        let exe = root.join("ClothesRack.exe");
        let old = root.join("晾衣架 Rust 预览版.lnk");
        let link = root.join("晾衣架 Rust.lnk");
        shortcut(&exe, &old)?;
        let original = fs::read(&old)?;
        fs::write(root.join(".shortcut"), &original)?;
        fs::write(&link, "个人链接")?;
        install_link(&root, &link)?;
        if fs::read_to_string(&link)? != "个人链接" || fs::read(&old)? != original {
            return Err(fail("个人快捷方式保护失败"));
        }
        fs::remove_file(&link)?;
        fs::write(&old, "已修改")?;
        install_link(&root, &link)?;
        if link.exists() || fs::read_to_string(&old)? != "已修改" {
            return Err(fail("修改过的旧快捷方式未保留"));
        }
        fs::write(&old, &original)?;
        install_link(&root, &link)?;
        if old.exists() || fs::read(link)? != original {
            return Err(fail("旧快捷方式迁移失败"));
        }
        verify_running(&root, &exe)?;
        // 可选传入历史主程序来演练实际文件升级。只读取样本，绝不启动外部提供的文件。
        if let Some(previous) = std::env::args_os().nth(2) {
            fs::copy(previous, &exe)?;
        }
        verify_wizard(root.clone())?;
        if fs::read(exe)? != asset(101)? {
            return Err(fail("升级验证失败"));
        }
        let exe = root.join("ClothesRack.exe");
        let previous = b"old-version-fixture";
        fs::write(&exe, previous)?;
        fs::write(root.join("other.user"), "保留")?;
        let key = wide(&format!(
            r"Software\ClothesRackRust-Test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis()
        ));
        let injected = install_checked(&root, false, null_mut(), || register_at(&root, key.as_ptr(), true));
        let mut handle = null_mut();
        let code = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, key.as_ptr(), 0, KEY_QUERY_VALUE, &mut handle) };
        if code == 0 {
            unsafe {
                RegCloseKey(handle);
                RegDeleteKeyW(HKEY_CURRENT_USER, key.as_ptr());
            }
        }
        if injected.is_ok()
            || code != ERROR_FILE_NOT_FOUND
            || fs::read(&exe)? != previous
            || fs::read_to_string(root.join("other.user"))? != "保留"
        {
            return Err(fail("升级失败回滚校验未通过"));
        }
        install(&root, false)?;
        if fs::read(&exe)? != asset(101)? || !ours(&root) {
            return Err(fail("回滚后再次升级失败"));
        }
        // 另建卸载样本，主安装结果留给外部构建脚本独立比较 SHA-256。
        let removal = root.join("卸载样本");
        install(&removal, false)?;
        fs::write(removal.join("other.user"), "保留")?;
        remove_program_files(&removal)?;
        if removal.join("ClothesRack.exe").exists()
            || ours(&removal)
            || fs::read_to_string(removal.join("other.user"))? != "保留"
        {
            return Err(fail("卸载文件范围校验失败"));
        }
        fs::write(
            root.join("result.txt"),
            "独立桌面首次安装与升级向导、进度和完成、Alpha 快捷方式迁移与个人链接保护、不同路径进程保护、运行实例正常退出、重复安装、主程序逐字节、登记失败的文件与临时注册表回滚、再次升级、卸载程序文件并保留个人文件通过",
        )?;
        return Ok(());
    }
    let mut dir = target()?;
    if mode == "--uninstall" {
        let temp = std::env::temp_dir().join(format!("ClothesRackRust-{}", std::process::id()));
        fs::create_dir(&temp)?;
        let helper = temp.join("remove.exe");
        fs::copy(std::env::current_exe()?, &helper)?;
        Command::new(helper).arg("--remove").spawn()?;
        return Ok(());
    }
    if mode == "--remove" {
        if !message("确定卸载晾衣架 Rust？个人数据和原晾衣架会保留。", MB_YESNO | MB_DEFBUTTON2) {
            return Ok(());
        }
        remove(&dir)?;
        message("卸载完成，个人数据已保留。", MB_OK);
        return Ok(());
    }
    let silent = mode == "--silent";
    if silent {
        let args: Vec<_> = std::env::args_os().collect();
        if let Some(index) = args.iter().position(|x| x == "--wait-for-exit") {
            // 退出更新只等待同一路径的父应用，避免旧 EXE 仍被占用时替换文件。
            let pid = args
                .get(index + 1)
                .and_then(|v| v.to_str())
                .and_then(|s| s.parse::<u32>().ok())
                .ok_or_else(|| fail("缺少退出进程号"))?;
            if !ours(&dir) || args.iter().any(|x| x == "--dir") {
                return Err(fail("退出更新仅适用于当前已安装版本"));
            }
            unsafe {
                let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, 0, pid);
                if !handle.is_null() {
                    let mut buffer = [0u16; 32768];
                    let mut size = buffer.len() as u32;
                    let same = QueryFullProcessImageNameW(handle, 0, buffer.as_mut_ptr(), &mut size) != 0
                        && PathBuf::from(String::from_utf16_lossy(&buffer[..size as usize]))
                            .canonicalize()
                            .is_ok_and(|p| dir.join("ClothesRack.exe").canonicalize().is_ok_and(|exe| exe == p));
                    let ok = same && WaitForSingleObject(handle, 15000) == WAIT_OBJECT_0;
                    CloseHandle(handle);
                    if !ok {
                        return Err(fail("旧程序尚未安全退出，已取消更新"));
                    }
                } else if GetLastError() != ERROR_INVALID_PARAMETER {
                    return Err(io::Error::last_os_error());
                }
            }
        }
        if let Some(path) = args.iter().position(|x| x == "--dir").and_then(|i| args.get(i + 1)) {
            let chosen = PathBuf::from(path);
            if !chosen.is_absolute() || chosen.parent().is_none() {
                return Err(fail("请指定完整的安装目录"));
            }
            if ours(&dir) && dir != chosen {
                return Err(fail("升级时请使用原 Rust 安装位置"));
            }
            dir = chosen;
        }
        install(&dir, true)
    } else {
        Wizard::show(dir, true)
    }
}
fn main() {
    let mode = std::env::args().nth(1).unwrap_or_default();
    unsafe {
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
    }
    let result = run(&mode);
    unsafe {
        CoUninitialize();
    }
    if let Err(e) = result {
        if mode == "--verify" || mode == "--silent" {
            let _ = fs::write("setup-error.txt", e.to_string());
        } else {
            message(&e.to_string(), MB_OK | MB_ICONERROR);
        }
        std::process::exit(1)
    }
}
