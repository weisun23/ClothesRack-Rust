//! 私有仓库更新使用用户已登录的 GitHub CLI。版本、归属、官方资产摘要和安装器版本均通过后才允许启动。
use crate::model::{now, wide};
use std::{
    fs, io,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    ptr::{null, null_mut},
    thread,
};
use windows_sys::Win32::{Security::Cryptography::*, Storage::FileSystem::*};
pub const PAGE: &str = "https://github.com/weisun23/ClothesRack-Rust/releases";
const REPO: &str = "weisun23/ClothesRack-Rust";
const NAME: &str = "ClothesRackSetup.exe";
#[derive(Debug)]
pub struct Release {
    pub tag: String,
    pub digest: String,
    pub size: u64,
}
pub enum ResultItem {
    Current,
    Found(Release),
    Downloaded(PathBuf, Release),
}
pub struct Job {
    pub manual: bool,
    pub task: thread::JoinHandle<io::Result<ResultItem>>,
}
fn invalid(s: &str) -> io::Error {
    io::Error::other(s.to_owned())
}
fn version(text: &str) -> Option<(u32, u32, u32, u8, u32)> {
    let clean = text.strip_prefix('v').unwrap_or(text);
    let (base, stage, seq) = if let Some((b, suffix)) = clean.split_once('-') {
        let (kind, n) = suffix.split_once('.')?;
        (
            b,
            match kind {
                "alpha" => 0,
                "beta" => 1,
                "rc" => 2,
                _ => return None,
            },
            n.parse().ok()?,
        )
    } else {
        (clean, 3, 0)
    };
    let mut it = base.split('.');
    let v = (it.next()?.parse().ok()?, it.next()?.parse().ok()?, it.next()?.parse().ok()?, stage, seq);
    (it.next().is_none() && clean.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'))).then_some(v)
}
fn latest(data: &[u8], installed: &str) -> io::Result<Option<Release>> {
    let all: Vec<serde_json::Value> = serde_json::from_slice(data)?;
    let installed = version(installed).ok_or_else(|| invalid("本地版本格式异常"))?;
    let mut newest = installed;
    let mut found = None;
    for row in all {
        let Some(tag) = row["tag_name"].as_str() else { continue };
        let Some(v) = version(tag) else { continue };
        if !tag.starts_with('v')
            || v <= newest
            || row["draft"] != false
            || installed.3 == 3 && (v.3 != 3 || row["prerelease"] != false)
        {
            continue;
        }
        let Some(asset) = row["assets"].as_array().and_then(|a| a.iter().find(|item| item["name"] == NAME)) else {
            continue;
        };
        let size = asset["size"].as_u64().unwrap_or(0);
        let digest = asset["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).unwrap_or("");
        if !(1..=67108864).contains(&size) || digest.len() != 64 || !digest.bytes().all(|v| v.is_ascii_hexdigit()) {
            continue;
        }
        newest = v;
        found = Some(Release { tag: tag.into(), digest: digest.to_lowercase(), size })
    }
    Ok(found)
}
fn gh(args: &[&str]) -> io::Result<Vec<u8>> {
    let mut dirs = Vec::new();
    if let Some(dir) = std::env::var_os("LOCALAPPDATA") {
        let p = PathBuf::from(dir);
        dirs.push(p.join("Microsoft/WinGet/Links"));
        dirs.push(p.join("Programs/GitHub CLI"))
    }
    if let Some(dir) = std::env::var_os("ProgramFiles") {
        dirs.push(PathBuf::from(dir).join("GitHub CLI"))
    }
    let exe = dirs
        .into_iter()
        .map(|p| p.join("gh.exe"))
        .find(|p| p.is_file())
        .ok_or_else(|| invalid("未找到 GitHub CLI，请在发布页手动下载。"))?;
    let out = Command::new(exe)
        .args(args)
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_HOST", "github.com")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .creation_flags(0x08000000)
        .output()?;
    if !out.status.success() {
        return Err(invalid("无法访问私有发布，请检查 GitHub CLI 登录、仓库权限或网络。"));
    }
    Ok(out.stdout)
}
fn digest(data: &[u8]) -> io::Result<String> {
    let mut out = [0u8; 32];
    if unsafe {
        BCryptHash(BCRYPT_SHA256_ALG_HANDLE, null(), 0, data.as_ptr(), data.len() as u32, out.as_mut_ptr(), 32)
    } != 0
    {
        return Err(invalid("无法计算安装包摘要"));
    }
    Ok(out.iter().map(|b| format!("{b:02x}")).collect())
}
fn resource(path: &Path, table: &str, key: &str) -> io::Result<String> {
    unsafe {
        let p = wide(&path.to_string_lossy());
        let n = GetFileVersionInfoSizeW(p.as_ptr(), null_mut());
        if !(1..=1024 * 1024).contains(&n) {
            return Err(invalid("安装器缺少版本信息"));
        }
        let mut data = vec![0u8; n as usize];
        if GetFileVersionInfoW(p.as_ptr(), 0, n, data.as_mut_ptr().cast()) == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut ptr = null_mut();
        let mut size = 0;
        let name = wide(&format!(r"\StringFileInfo\{table}\{key}"));
        if VerQueryValueW(data.as_ptr().cast(), name.as_ptr(), &mut ptr, &mut size) == 0
            || ptr.is_null()
            || !(1..=256).contains(&size)
        {
            return Err(invalid("安装器身份信息无效"));
        }
        let addr = ptr as usize;
        let start = data.as_ptr() as usize;
        if addr < start || addr + 2 * size as usize > start + data.len() || !addr.is_multiple_of(2) {
            return Err(invalid("安装器版本资源异常"));
        }
        Ok(String::from_utf16_lossy(std::slice::from_raw_parts(ptr.cast(), size as usize - 1)))
    }
}
pub fn validate(path: &Path, release: &Release) -> io::Result<()> {
    if fs::metadata(path)?.len() != release.size
        || release.size > 67108864
        || digest(&fs::read(path)?)? != release.digest
    {
        return Err(invalid("安装器 SHA-256 校验失败"));
    }
    if resource(path, "080403a8", "OriginalFilename")? != NAME
        || resource(path, "080403a8", "ProductName")? != "晾衣架 Rust"
        || resource(path, "080403a8", "ProductVersion")? != release.tag.trim_start_matches('v')
    {
        return Err(invalid("安装器产品或版本不符"));
    }
    Ok(())
}
pub fn check(manual: bool) -> Job {
    Job {
        manual,
        task: thread::spawn(move || {
            let out = gh(&["api", "repos/weisun23/ClothesRack-Rust/releases?per_page=30"])?;
            Ok(latest(&out, env!("CARGO_PKG_VERSION"))?.map_or(ResultItem::Current, ResultItem::Found))
        }),
    }
}
pub fn download(root: PathBuf, release: Release) -> Job {
    Job {
        manual: true,
        task: thread::spawn(move || {
            let dir = root.join("Updates").join(format!("{}-{}", release.tag, now()));
            fs::create_dir_all(&dir)?;
            let out = dir.join(NAME);
            gh(&[
                "release",
                "download",
                &release.tag,
                "--repo",
                REPO,
                "--pattern",
                NAME,
                "--dir",
                &dir.to_string_lossy(),
            ])?;
            validate(&out, &release)?;
            Ok(ResultItem::Downloaded(out, release))
        }),
    }
}
pub fn verify_package(path: &Path) -> io::Result<()> {
    let data = fs::read(path)?;
    let mut r =
        Release { tag: format!("v{}", env!("CARGO_PKG_VERSION")), size: data.len() as u64, digest: digest(&data)? };
    drop(data);
    validate(path, &r)?;
    // 另走一次 Alpha 的固定表读取路径，防止改动安装资源后旧版无法升级。
    if resource(path, "080404b0", "ProductName")? != "晾衣架 Rust 预览版"
        || resource(path, "080404b0", "OriginalFilename")? != NAME
        || resource(path, "080404b0", "ProductVersion")? != env!("CARGO_PKG_VERSION")
    {
        return Err(invalid("安装器与 Alpha 更新器不兼容"));
    }
    r.digest = "0".repeat(64);
    if validate(path, &r).is_ok() {
        return Err(invalid("错误哈希被接受"));
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn order_and_integrity() {
        assert!(version("v2.0.0-alpha.11") > version("2.0.0-alpha.2"));
        assert!(version("v2.0.0") > version("2.0.0-rc.9"));
        assert!(version("v2.0.0-rc.1/../").is_none());
        assert_eq!(digest(b"abc").unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let asset = serde_json::json!({"name":NAME,"size":4096,"digest":format!("sha256:{}","c".repeat(64))});
        let rows = serde_json::json!([{"tag_name":"v3.0.0","draft":true,"assets":[asset.clone()]},
        {"tag_name":"v2.5.0-rc.1","draft":false,"prerelease":false,"assets":[asset.clone()]},
        {"tag_name":"v2.4.0","draft":false,"prerelease":true,"assets":[asset.clone()]},
        {"tag_name":"v2.2.0","draft":false,"assets":[{"name":NAME,"size":10}]},
        {"tag_name":"v2.1.0","draft":false,"prerelease":false,"assets":[asset]}]);
        let bytes = serde_json::to_vec(&rows).unwrap();
        assert_eq!(latest(&bytes, "2.0.0").unwrap().unwrap().tag, "v2.1.0");
        assert!(latest(&bytes, "2.1.0").unwrap().is_none());
        let rows = serde_json::json!([{"tag_name":"v2.0.0","draft":false,"prerelease":false,"assets":[asset]}]);
        let release = serde_json::to_vec(&rows).unwrap();
        assert_eq!(latest(&release, "2.0.0-alpha.4").unwrap().unwrap().tag, "v2.0.0");
        assert!(latest(&release, "2.0.0").unwrap().is_none());
    }
}
