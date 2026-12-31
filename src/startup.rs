//! 安装器与主程序使用相同的当前用户登录启动项。只接受本次安装的完整程序路径。
use std::{
    io,
    path::Path,
    ptr::{null, null_mut},
};
use windows_sys::{
    core::w,
    Win32::{Foundation::*, System::Registry::*},
};

/// 仅查询 Windows 对本应用的禁用标志，不绕过系统设置。未知格式维持注册表原有状态。
pub fn disabled() -> bool {
    unsafe {
        let mut data = [0u8; 64];
        let mut len = data.len() as u32;
        let status = RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run"),
            w!("ClothesRackRust"),
            RRF_RT_REG_BINARY,
            null_mut(),
            data.as_mut_ptr().cast(),
            &mut len,
        );
        status == ERROR_SUCCESS && len >= 4 && matches!(u32::from_le_bytes([data[0], data[1], data[2], data[3]]), 3 | 7)
    }
}
pub fn startup(exe: &Path, change: Option<bool>) -> io::Result<bool> {
    let name = w!("ClothesRackRust");
    if change == Some(true) && disabled() {
        return Err(io::Error::other("Windows 已禁用此启动项，请在系统设置的启动应用中启用"));
    }
    let command = format!("\"{}\" --background", exe.display());
    let value: Vec<u16> = command.encode_utf16().chain([0]).collect();
    if change == Some(true) && value.len() > 260 {
        return Err(io::Error::other("安装路径过长，无法设置登录启动"));
    }
    unsafe {
        let mut key = null_mut();
        let path = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
        let rc = if change == Some(true) {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                path,
                0,
                null(),
                0,
                KEY_QUERY_VALUE | KEY_SET_VALUE,
                null(),
                &mut key,
                null_mut(),
            )
        } else {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                path,
                0,
                if change.is_some() { KEY_QUERY_VALUE | KEY_SET_VALUE } else { KEY_QUERY_VALUE },
                &mut key,
            )
        };
        if rc == ERROR_FILE_NOT_FOUND {
            return Ok(false);
        }
        if rc != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(rc as i32));
        }
        let result = (|| {
            let enabled = || -> io::Result<bool> {
                let mut data = [0u16; 1024];
                let mut len = std::mem::size_of_val(&data) as u32;
                let code =
                    RegGetValueW(key, null(), name, RRF_RT_REG_SZ, null_mut(), data.as_mut_ptr().cast(), &mut len);
                if code == ERROR_FILE_NOT_FOUND {
                    return Ok(false);
                }
                if code != ERROR_SUCCESS {
                    return Err(io::Error::from_raw_os_error(code as i32));
                }
                Ok(String::from_utf16_lossy(&data[..(len as usize / 2).saturating_sub(1)])
                    .eq_ignore_ascii_case(&command))
            };
            if let Some(on) = change {
                if enabled()? == on {
                    return Ok(on);
                }
                let rc = if on {
                    RegSetValueExW(key, name, 0, REG_SZ, value.as_ptr().cast(), (value.len() * 2) as u32)
                } else {
                    RegDeleteValueW(key, name)
                };
                if rc != ERROR_SUCCESS {
                    return Err(io::Error::from_raw_os_error(rc as i32));
                }
                if enabled()? != on {
                    return Err(io::Error::other("登录启动设置写入后未生效，请检查系统启动应用管理"));
                }
                Ok(on)
            } else {
                enabled()
            }
        })();
        RegCloseKey(key);
        result
    }
}

/// 文件和目录共用一个静态入口。只改当前用户的自有命令，安装版和便携版不会接管对方。
pub fn explorer(exe: &Path, change: Option<bool>) -> io::Result<bool> {
    let result = explorer_in(exe, change, r"Software\Classes")?;
    if change.is_some() {
        use windows_sys::Win32::UI::Shell::*;
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, null(), null()) }
    }
    Ok(result)
}
fn explorer_in(exe: &Path, change: Option<bool>, root: &str) -> io::Result<bool> {
    let wide = |v: &str| v.encode_utf16().chain([0]).collect::<Vec<_>>();
    let command = format!("\"{}\" --explorer \"%1\"", exe.display());
    let paths = ["*", "Directory"].map(|name| format!(r"{root}\{name}\shell\ClothesRackRust.Quick"));
    let read = |path: &str| -> io::Result<Option<String>> {
        let mut buf = vec![0u16; 32768];
        let mut len = 65536;
        let rc = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                wide(path).as_ptr(),
                null(),
                RRF_RT_REG_SZ,
                null_mut(),
                buf.as_mut_ptr().cast(),
                &mut len,
            )
        };
        match rc {
            ERROR_SUCCESS => Ok(Some(String::from_utf16_lossy(&buf[..(len as usize / 2).saturating_sub(1)]))),
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(None),
            _ => Err(io::Error::from_raw_os_error(rc as i32)),
        }
    };
    let set = |key: &str, name: &str, value: &str| -> io::Result<()> {
        let data = wide(value);
        let rc = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                wide(key).as_ptr(),
                wide(name).as_ptr(),
                REG_SZ,
                data.as_ptr().cast(),
                (data.len() * 2) as u32,
            )
        };
        if rc == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(io::Error::from_raw_os_error(rc as i32))
        }
    };
    let remove = |key: &str| -> io::Result<()> {
        let sub = format!(r"{key}\command");
        if read(&sub)?.is_some_and(|v| v.eq_ignore_ascii_case(&command)) {
            for name in [&sub, key] {
                let rc = unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, wide(name).as_ptr()) };
                if !matches!(rc, ERROR_SUCCESS | ERROR_FILE_NOT_FOUND) {
                    return Err(io::Error::from_raw_os_error(rc as i32));
                }
            }
        }
        Ok(())
    };
    let mut enabled = 0;
    let mut missing = Vec::new();
    for key in &paths {
        let cur = read(&format!(r"{key}\command"))?;
        if cur.as_ref().is_some_and(|s| s.eq_ignore_ascii_case(&command)) {
            if change == Some(false) {
                remove(key)?
            } else {
                enabled += 1
            }
        } else if change == Some(true) {
            if cur.is_some() || read(key)?.is_some() {
                return Err(io::Error::other("该菜单已由其他安装目录管理"));
            }
            missing.push(key);
        }
    }
    let mut added = Vec::new();
    for key in missing {
        let commit = || -> io::Result<()> {
            set(&format!(r"{key}\command"), "", &command)?;
            set(key, "", "晾衣架…")?;
            set(key, "Icon", &format!("\"{}\",0", exe.display()))?;
            set(key, "MultiSelectModel", "Single")?;
            Ok(())
        };
        added.push(key);
        if let Err(err) = commit() {
            for k in added {
                remove(k)?
            }
            return Err(err);
        }
        enabled += 1;
    }
    Ok(enabled == paths.len())
}

#[cfg(test)]
mod shell_tests {
    use super::*;
    #[test]
    fn register_only_own_file_menu_under_synthetic_key() {
        let path = format!(
            r"Software\ClothesRack-Rust-Test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        );
        let own = Path::new(r"C:\合成 架\ClothesRack.exe");
        let other = Path::new(r"C:\另一份\ClothesRack.exe");
        assert!(!explorer_in(own, None, &path).unwrap());
        assert!(explorer_in(own, Some(true), &path).unwrap());
        assert!(explorer_in(own, None, &path).unwrap());
        assert!(explorer_in(other, Some(true), &path).is_err());
        assert!(!explorer_in(other, Some(false), &path).unwrap());
        assert!(explorer_in(own, None, &path).unwrap());
        assert!(!explorer_in(own, Some(false), &path).unwrap());
        assert!(!explorer_in(own, None, &path).unwrap());
        unsafe {
            assert_eq!(
                RegDeleteTreeW(HKEY_CURRENT_USER, path.encode_utf16().chain([0]).collect::<Vec<_>>().as_ptr()),
                0
            );
        }
    }
}
