//! 公开发布走系统 HTTPS，私有仓库回退到已登录的 GitHub CLI。两种渠道共用资产、版本与摘要校验。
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
    pub public: bool,
}
pub enum ResultItem {
    Current,
    Found(Release),
    Downloaded(PathBuf, Release),
}
pub struct Job {
    pub manual: bool,
    // 匿名通道按已读字节计数，私有通道只读 GitHub CLI 写入中的安装包大小。
    pub progress: Option<(PathBuf, u64, std::sync::Arc<std::sync::atomic::AtomicU64>)>,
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
    let mut missing = None;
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
        missing = Some(missing.map_or(v, |prev| std::cmp::max(prev, v)));
        let Some(asset) = row["assets"].as_array().and_then(|a| a.iter().find(|item| item["name"] == NAME)) else {
            continue;
        };
        let size = asset["size"].as_u64().unwrap_or(0);
        let digest = asset["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).unwrap_or("");
        if !(1..=67108864).contains(&size) || digest.len() != 64 || !digest.bytes().all(|v| v.is_ascii_hexdigit()) {
            continue;
        }
        newest = v;
        found = Some(Release { tag: tag.into(), digest: digest.to_lowercase(), size, public: false })
    }
    if missing.is_some_and(|v| v > newest) {
        return Err(invalid("新版本的安装包或 SHA-256 尚未就绪，请稍后重试。"));
    }
    Ok(found)
}
/// 使用系统证书和代理，不携带本机凭证。下载上限由发布元数据和安装包大小共同限制。
fn public_get(
    host: &str,
    path: &str,
    limit: usize,
    progress: Option<&std::sync::atomic::AtomicU64>,
) -> io::Result<Vec<u8>> {
    use windows_sys::Win32::Networking::WinHttp::*;
    unsafe {
        let agent = wide(concat!("ClothesRack/", env!("CARGO_PKG_VERSION")));
        let session = WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0);
        if session.is_null() {
            return Err(io::Error::last_os_error());
        }
        let mut server = null_mut();
        let mut request = null_mut();
        let result = (|| {
            if WinHttpSetTimeouts(session, 5000, 6500, 8000, 20000) == 0 {
                return Err(io::Error::last_os_error());
            }
            server = WinHttpConnect(session, wide(host).as_ptr(), 443, 0);
            if server.is_null() {
                return Err(io::Error::last_os_error());
            }
            request = WinHttpOpenRequest(
                server,
                wide("GET").as_ptr(),
                wide(path).as_ptr(),
                null(),
                null(),
                null(),
                WINHTTP_FLAG_SECURE,
            );
            let policy = WINHTTP_AUTOLOGON_SECURITY_LEVEL_HIGH;
            if request.is_null()
                || WinHttpSetOption(request, WINHTTP_OPTION_AUTOLOGON_POLICY, (&policy as *const u32).cast(), 4) == 0
                || WinHttpSendRequest(request, null(), 0, null(), 0, 0, 0) == 0
                || WinHttpReceiveResponse(request, null_mut()) == 0
            {
                return Err(io::Error::last_os_error());
            }
            let mut code = 0u32;
            let mut bytes = 4;
            if WinHttpQueryHeaders(
                request,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                (&mut code as *mut u32).cast(),
                &mut bytes,
                null_mut(),
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            if code != 200 {
                return Err(invalid(&format!("GitHub 响应 {code}")));
            }
            let mut data = Vec::new();
            let mut buf = [0u8; 32768];
            loop {
                let mut len = 0;
                if WinHttpReadData(request, buf.as_mut_ptr().cast(), buf.len() as u32, &mut len) == 0 {
                    return Err(io::Error::last_os_error());
                }
                if len == 0 {
                    break;
                }
                if data.len() + len as usize > limit {
                    return Err(invalid("更新数据超出预期大小"));
                }
                data.extend_from_slice(&buf[..len as usize]);
                if let Some(p) = progress {
                    p.store(data.len() as u64, std::sync::atomic::Ordering::Relaxed)
                }
            }
            Ok(data)
        })();
        for handle in [request, server, session] {
            if !handle.is_null() {
                WinHttpCloseHandle(handle);
            }
        }
        result
    }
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
        .env("GODEBUG", "http2client=0")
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
/// 仅获取版本和校验信息。用户确认下载前不创建安装包。
pub fn check(manual: bool, installed: &'static str) -> Job {
    Job {
        manual,
        progress: None,
        task: thread::spawn(move || {
            let route = format!("repos/{REPO}/releases?per_page=30");
            let (out, public) = match public_get("api.github.com", &format!("/{route}"), 4 * 1024 * 1024, None) {
                Ok(data) => (data, true),
                Err(http) => {
                    (gh(&["api", &route]).map_err(|cli| invalid(&format!("无法读取发布列表。{http}。{cli}")))?, false)
                }
            };
            Ok(match latest(&out, installed)? {
                Some(mut release) => {
                    release.public = public;
                    ResultItem::Found(release)
                }
                None => ResultItem::Current,
            })
        }),
    }
}
/// 自动清理只处理生成的过期版本目录和安装包，不越过重解析点，也不递归处理个人文件。
pub fn cleanup(root: &Path) -> io::Result<usize> {
    use std::os::windows::fs::MetadataExt;
    let base = root.join("Updates");
    if !base.try_exists()? {
        return Ok(0);
    }
    if fs::symlink_metadata(&base)?.file_attributes() & 0x400 != 0 {
        return Err(invalid("更新缓存目录为链接"));
    }
    let mut removed = 0;
    for entry in fs::read_dir(&base)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some((tag, stamp)) = name.to_str().and_then(|n| n.rsplit_once('-')) else { continue };
        let Some(time) = stamp.parse::<u64>().ok() else { continue };
        if !tag.starts_with('v')
            || version(tag).is_none()
            || stamp.len() != 13
            || now().saturating_sub(time) < 7 * 86400000
        {
            continue;
        }
        let dir = entry.path();
        if !entry.file_type()?.is_dir() || fs::symlink_metadata(&dir)?.file_attributes() & 0x400 != 0 {
            continue;
        }
        let exe = dir.join(NAME);
        if exe.try_exists()? && fs::symlink_metadata(&exe)?.file_attributes() & 0x400 == 0 && exe.is_file() {
            fs::remove_file(exe)?;
            removed += 1;
        }
        if fs::read_dir(&dir)?.next().is_none() {
            fs::remove_dir(dir)?
        }
    }
    Ok(removed)
}
pub fn download(root: PathBuf, release: Release) -> Job {
    let dir = root.join("Updates").join(format!("{}-{}", release.tag, now()));
    let out = dir.join(NAME);
    let bytes = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    Job {
        progress: Some((out.clone(), release.size, bytes.clone())),
        manual: true,
        task: thread::spawn(move || {
            fs::create_dir_all(&dir)?;
            if release.public {
                // 不接受返回 JSON 中的任意下载地址，始终限定本项目的正式资产。
                let route = format!("/{REPO}/releases/download/{}/{NAME}", release.tag);
                let bytes = public_get("github.com", &route, release.size as usize, Some(&bytes))?;
                if bytes.len() as u64 != release.size || digest(&bytes)? != release.digest {
                    return Err(invalid("公开安装包摘要不符"));
                }
                fs::write(&out, bytes)?;
            } else {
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
            }
            validate(&out, &release)?;
            Ok(ResultItem::Downloaded(out, release))
        }),
    }
}
pub fn verify_package(path: &Path) -> io::Result<()> {
    let data = fs::read(path)?;
    let mut r = Release {
        tag: format!("v{}", env!("CARGO_PKG_VERSION")),
        size: data.len() as u64,
        digest: digest(&data)?,
        public: false,
    };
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
    fn expires_only_old_installers() {
        let root = std::env::temp_dir().join(format!("Rack-updates-{}-{}", std::process::id(), now()));
        let base = root.join("Updates");
        let old = base.join("v2.2.0-1600000000000");
        let keep = base.join(format!("v2.4.0-{}", now()));
        let other = base.join("other-1600000000000");
        for d in [&old, &keep, &other] {
            fs::create_dir_all(d).unwrap();
            fs::write(d.join(NAME), b"test").unwrap();
        }
        fs::write(old.join("保留.txt"), b"keep").unwrap();
        assert_eq!(cleanup(&root).unwrap(), 1);
        assert!(old.join("保留.txt").exists() && keep.join(NAME).exists() && other.join(NAME).exists());
        assert!(!old.join(NAME).exists());
    }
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
        let invalid_release = serde_json::json!([{"tag_name":"v2.2.0","draft":false,"prerelease":false,"assets":[{"name":NAME,"size":10}]}]);
        assert!(latest(&serde_json::to_vec(&invalid_release).unwrap(), "2.1.0").is_err());
        let rows = serde_json::json!([{"tag_name":"v2.0.0","draft":false,"prerelease":false,"assets":[asset]}]);
        let release = serde_json::to_vec(&rows).unwrap();
        assert_eq!(latest(&release, "2.0.0-alpha.4").unwrap().unwrap().tag, "v2.0.0");
        assert!(latest(&release, "2.0.0").unwrap().is_none());
    }
}
