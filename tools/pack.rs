//! 用 Windows 资源接口生成带图标、版本及 DPI 清单的独立程序，并把校验过的程序完整嵌入安装器。
use std::{fs, io, path::Path};
use windows_sys::Win32::{System::LibraryLoader::*, UI::WindowsAndMessaging::*};
fn push16(v: &mut Vec<u8>, n: u16) {
    v.extend(n.to_le_bytes())
}
fn utf(s: &str) -> Vec<u8> {
    s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}
fn pad(v: &mut Vec<u8>) {
    while !v.len().is_multiple_of(4) {
        v.push(0)
    }
}
fn block(name: &str, text: bool, data: &[u8], children: Vec<Vec<u8>>) -> Vec<u8> {
    let mut v = vec![0, 0];
    push16(&mut v, (data.len() / if text { 2 } else { 1 }) as u16);
    push16(&mut v, text as u16);
    v.extend(utf(name));
    pad(&mut v);
    v.extend(data);
    for c in children {
        pad(&mut v);
        v.extend(c)
    }
    let length = (v.len() as u16).to_le_bytes();
    v[..2].copy_from_slice(&length);
    v
}
fn version(file: &str) -> Vec<u8> {
    let ver = env!("CARGO_PKG_VERSION");
    let a = env!("CARGO_PKG_VERSION_MAJOR").parse::<u32>().unwrap() << 16
        | env!("CARGO_PKG_VERSION_MINOR").parse::<u32>().unwrap();
    // 2.0.0 的四个 Alpha 已占用修订号 1–4，正式版必须排在它们之后。
    let revision: u16 = if ver == "2.0.0" { 5 } else { 0 };
    let flags = if env!("CARGO_PKG_VERSION_PRE").is_empty() { 0 } else { 2 };
    let b = env!("CARGO_PKG_VERSION_PATCH").parse::<u32>().unwrap() << 16 | u32::from(revision);
    let fixed: Vec<_> = [0xfeef04bd, 0x10000, a, b, a, b, 0x3f, flags, 0x40004, 1, 0, 0, 0]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    let table = |code: &str, product: &str| {
        let strings = [
            ("ProductName", product),
            ("FileDescription", if file.contains("Setup") { "晾衣架 Rust 安装程序" } else { "晾衣架 Rust" }),
            ("FileVersion", ver),
            ("ProductVersion", ver),
            ("OriginalFilename", file),
            ("CompanyName", "ClothesRack"),
        ];
        let fields = strings.iter().map(|(k, v)| block(k, true, &utf(v), vec![])).collect();
        block(code, true, &[], fields)
    };
    let mut tables = vec![table("080403a8", "晾衣架 Rust")];
    if file.contains("Setup") {
        // Alpha 更新器固定查询旧中文 Unicode 表并精确比对产品名。系统默认表只展示正式名称。
        tables.push(table("080404b0", "晾衣架 Rust 预览版"));
    }
    block(
        "VS_VERSION_INFO",
        false,
        &fixed,
        vec![
            block("StringFileInfo", true, &[], tables),
            block("VarFileInfo", true, &[], vec![block("Translation", false, &[4, 8, 168, 3], vec![])]),
        ],
    )
}
fn pack(name: &str, setup: bool) -> io::Result<()> {
    let output = Path::new("releases").join(name);
    fs::copy(Path::new("target/release").join(name), &output)?;
    let file: Vec<u16> = output.to_string_lossy().encode_utf16().chain([0]).collect();
    unsafe {
        let h = BeginUpdateResourceW(file.as_ptr(), 0);
        if h.is_null() {
            return Err(io::Error::last_os_error());
        }
        let put = |kind: *const u16, id: usize, data: &[u8]| -> io::Result<()> {
            if UpdateResourceW(h, kind, id as _, 0x804, data.as_ptr().cast(), data.len() as u32) == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        };
        let result = (|| -> io::Result<()> {
            let ico = include_bytes!("../assets/ClothesRack.ico");
            let n = u16::from_le_bytes([ico[4], ico[5]]) as usize;
            let mut group = ico[..6].to_vec();
            for i in 0..n {
                let e = &ico[6 + i * 16..][..16];
                let start = u32::from_le_bytes(e[12..16].try_into().unwrap()) as usize;
                let len = u32::from_le_bytes(e[8..12].try_into().unwrap()) as usize;
                group.extend(&e[..12]);
                push16(&mut group, (i + 1) as u16);
                put(RT_ICON, i + 1, &ico[start..start + len])?;
            }
            put(RT_GROUP_ICON, 1, &group)?;
            put(RT_VERSION, 1, &version(name))?;
            put(RT_MANIFEST, 1, include_bytes!("app.manifest"))?;
            if setup {
                put(10 as _, 101, &fs::read("releases/ClothesRack.exe")?)?;
                put(10 as _, 102, &fs::read("releases/LICENSE.txt")?)?;
            }
            Ok(())
        })();
        let done = EndUpdateResourceW(h, result.is_err() as i32);
        result?;
        if done == 0 {
            return Err(io::Error::last_os_error());
        }
        println!("已打包 {}，大小 {} 字节", output.display(), fs::metadata(&output)?.len());
    }
    Ok(())
}
fn main() -> io::Result<()> {
    fs::create_dir_all("releases")?;
    // 构建脚本在两次封装之间签署主程序，安装器内嵌的字节必须与独立下载相同。
    match std::env::args().nth(1).as_deref() {
        Some("--program") => return pack("ClothesRack.exe", false),
        Some("--setup") => return pack("ClothesRackSetup.exe", true),
        Some(_) => return Err(io::Error::other("未知封装参数")),
        None => pack("ClothesRack.exe", false)?,
    }
    pack("ClothesRackSetup.exe", true)
}
