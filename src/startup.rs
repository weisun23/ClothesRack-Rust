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
