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
        UI::{Shell::*, WindowsAndMessaging::*},
    },
};
const KEY: *const u16 = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\ClothesRackRust");
const ID: &str = "ClothesRack.Rust.2";
const PRODUCT: &str = "晾衣架 Rust 预览版";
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
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | 0x100000, 0, pid);
        if process.is_null() {
            return Err(fail("请先关闭正在运行的 Rust 预览版"));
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
            return Err(fail("请完成截图或编辑并退出 Rust 预览版，再继续安装。"));
        }
        Ok(())
    }
}
fn register(dir: &Path) -> io::Result<()> {
    unsafe {
        let mut key = null_mut();
        if RegCreateKeyExW(HKEY_CURRENT_USER, KEY, 0, null(), 0, KEY_SET_VALUE, null(), &mut key, null_mut()) != 0 {
            return Err(fail("无法登记卸载信息"));
        }
        let mut result = Ok(());
        for (name, data) in [
            ("DisplayName", PRODUCT.into()),
            ("DisplayVersion", env!("CARGO_PKG_VERSION").into()),
            ("InstallLocation", dir.display().to_string()),
            ("DisplayIcon", dir.join("ClothesRack.exe").display().to_string()),
            ("UninstallString", format!("\"{}\" --uninstall", dir.join("Uninstall.exe").display())),
        ] {
            let v = wide(&data);
            if RegSetValueExW(key, wide(name).as_ptr(), 0, REG_SZ, v.as_ptr().cast(), (v.len() * 2) as u32) != 0 {
                result = Err(fail("卸载信息写入失败"));
                break;
            }
        }
        RegCloseKey(key);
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
        Ok(PathBuf::from(home).join("晾衣架 Rust 预览版.lnk"))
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
fn ours(dir: &Path) -> bool {
    fs::read_to_string(dir.join(".clothesrack-rust")).is_ok_and(|v| v == ID)
}
fn install(dir: &Path, system: bool) -> io::Result<()> {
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
    if system && exe.exists() {
        stop_owned(&exe)?
    }
    let stage = dir.join(format!(".install-{}", std::process::id()));
    fs::create_dir(&stage)?;
    fs::write(stage.join("ClothesRack.exe"), program)?;
    fs::write(stage.join("LICENSE.txt"), notice)?;
    fs::write(stage.join(".clothesrack-rust"), ID)?;
    fs::copy(std::env::current_exe()?, stage.join("Uninstall.exe"))?;
    let names = ["ClothesRack.exe", "LICENSE.txt", "Uninstall.exe", ".clothesrack-rust"];
    let mut written = vec![];
    let result = (|| -> io::Result<()> {
        for (n, name) in names.iter().enumerate() {
            let path = dir.join(name);
            let backup = stage.join(format!("old{n}"));
            if path.exists() {
                fs::rename(&path, &backup)?
            }
            written.push((path.clone(), backup));
            fs::rename(stage.join(name), &path)?
        }
        if fs::read(&exe)? != program {
            return Err(fail("安装后校验失败"));
        }
        if system {
            register(dir)?
        }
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
            if !link.exists() && shortcut(&exe, &link).is_ok() {
                fs::write(dir.join(".shortcut"), fs::read(&link)?)?;
            }
        }
    }
    Ok(())
}
fn remove(dir: &Path) -> io::Result<()> {
    if !ours(dir) || dir.is_symlink() {
        return Err(fail("找不到此预览版的安装标志，已停止卸载。"));
    }
    stop_owned(&dir.join("ClothesRack.exe"))?;
    if let (Ok(link), Ok(copy)) = (desktop(), fs::read(dir.join(".shortcut"))) {
        if fs::read(&link).is_ok_and(|v| v == copy) {
            fs::remove_file(link)?
        }
    }
    for name in ["ClothesRack.exe", "LICENSE.txt", "Uninstall.exe", ".shortcut", ".clothesrack-rust"] {
        let p = dir.join(name);
        if p.is_file() {
            fs::remove_file(p)?
        }
    }
    let _ = fs::remove_dir(dir);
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
fn run(mode: &str) -> io::Result<()> {
    if mode == "--verify" {
        let root = std::env::current_dir()?.join(format!("安装校验-{}", std::process::id()));
        fs::create_dir(&root)?;
        install(&root, false)?;
        let exe = root.join("ClothesRack.exe");
        shortcut(&exe, &root.join("预览版.lnk"))?;
        install(&root, false)?;
        if fs::read(exe)? != asset(101)? {
            return Err(fail("升级验证失败"));
        }
        fs::write(root.join("result.txt"), "临时安装、生成快捷方式、重复安装、主程序逐字节校验通过")?;
        return Ok(());
    }
    let dir = target()?;
    if mode == "--uninstall" {
        let temp = std::env::temp_dir().join(format!("ClothesRackRust-{}", std::process::id()));
        fs::create_dir(&temp)?;
        let helper = temp.join("remove.exe");
        fs::copy(std::env::current_exe()?, &helper)?;
        Command::new(helper).arg("--remove").spawn()?;
        return Ok(());
    }
    if mode == "--remove" {
        if !message("确定卸载 Rust 预览版？个人数据和原晾衣架会保留。", MB_YESNO | MB_DEFBUTTON2) {
            return Ok(());
        }
        remove(&dir)?;
        message("卸载完成，个人数据已保留。", MB_OK);
        return Ok(());
    }
    if !message(
        &format!(
            "安装晾衣架 Rust 预览版 {}？\n\n{}\n\n与 1.x 独立安装，不自动迁移资料。已有 Rust 预览版会先尝试正常退出。",
            env!("CARGO_PKG_VERSION"),
            dir.display()
        ),
        MB_YESNO | MB_ICONINFORMATION,
    ) {
        return Ok(());
    }
    install(&dir, true)?;
    if message("已安装。现在启动晾衣架 Rust 预览版吗？", MB_YESNO | MB_ICONINFORMATION) {
        Command::new(dir.join("ClothesRack.exe")).spawn()?;
    }
    Ok(())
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
        if mode == "--verify" {
            let _ = fs::write("setup-error.txt", e.to_string());
        } else {
            message(&e.to_string(), MB_OK | MB_ICONERROR);
        }
        std::process::exit(1)
    }
}
