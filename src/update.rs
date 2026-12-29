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
    /// 发布页摘要只作纯文本展示，绝不自动访问其中的链接。
    pub notes: String,
    asset_id: u64,
}
pub enum ResultItem {
    Current,
    Found(Release),
    Downloaded(PathBuf, Release),
}
pub struct Job {
    pub manual: bool,
    pub cancelled: std::sync::Arc<std::sync::atomic::AtomicBool>,
    // 两个通道均从已保留的断点继续计数。
    pub progress: Option<(PathBuf, u64, std::sync::Arc<std::sync::atomic::AtomicU64>)>,
    pub task: thread::JoinHandle<io::Result<ResultItem>>,
    pub retrying: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    pub sample: Option<(std::time::Instant, u64, u64)>,
}
fn active(cancel: &std::sync::atomic::AtomicBool) -> io::Result<()> {
    if cancel.load(std::sync::atomic::Ordering::Relaxed) {
        return Err(io::Error::new(io::ErrorKind::Interrupted, "已取消更新，已完成的分段可续传"));
    }
    Ok(())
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
/// 优先保留短标题和变更条目，长发布说明可通过发布记录打开。
fn release_notes(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .filter(|v| !v.is_empty() && !v.starts_with(['[', '!', '|', '<']) && !v.contains("://"))
        .map(|v| v.trim_start_matches('#').trim().replace("**", "").replace('`', ""))
        .take(12)
        .collect::<Vec<_>>()
        .join("\r\n")
        .chars()
        .filter(|v| !v.is_control() || matches!(v, '\r' | '\n'))
        .take(620)
        .collect()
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
        found = Some(Release {
            tag: tag.into(),
            notes: release_notes(row["body"].as_str().unwrap_or_default()),
            digest: digest.to_lowercase(),
            size,
            public: false,
            asset_id: asset["id"].as_u64().unwrap_or_default(),
        })
    }
    if missing.is_some_and(|v| v > newest) {
        return Err(invalid("新版本的安装包或 SHA-256 尚未就绪，请稍后重试。"));
    }
    Ok(found)
}
type Response = io::Result<(Vec<u8>, u64)>;

/// WinHTTP 每一步都有单独的超时。代理、重定向和连接重试叠加时，额外限制连续无进展的时间。
fn await_http(
    rx: std::sync::mpsc::Receiver<Response>,
    cancel: &std::sync::atomic::AtomicBool,
    stop: &std::sync::atomic::AtomicBool,
    received: &std::sync::atomic::AtomicU64,
    progress: Option<&std::sync::atomic::AtomicU64>,
    idle: std::time::Duration,
) -> Response {
    use std::{
        sync::{atomic::Ordering, mpsc::RecvTimeoutError},
        time::{Duration, Instant},
    };
    let mut last = 0;
    let mut since = Instant::now();
    loop {
        if let Err(err) = active(cancel) {
            stop.store(true, Ordering::Relaxed);
            return Err(err);
        }
        let value = received.load(Ordering::Relaxed);
        if value != last {
            since = Instant::now();
            last = value;
            if let Some(visible) = progress {
                visible.store(value, Ordering::Relaxed);
            }
        }
        let left = idle.saturating_sub(since.elapsed());
        if left.is_zero() {
            stop.store(true, Ordering::Relaxed);
            return Err(io::Error::new(io::ErrorKind::TimedOut, "下载长时间无响应"));
        }
        match rx.recv_timeout(left.min(Duration::from_millis(90))) {
            Ok(reply) => {
                active(cancel)?;
                return reply;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Err(invalid("更新请求线程中断")),
        }
    }
}

fn public_request(
    host: &str,
    path: &str,
    limit: usize,
    range: Option<(u64, u64)>,
    cancel: &std::sync::atomic::AtomicBool,
    head: bool,
    progress: Option<&std::sync::atomic::AtomicU64>,
) -> io::Result<(Vec<u8>, u64)> {
    use std::sync::{
        atomic::{AtomicBool, AtomicU64},
        Arc,
    };
    active(cancel)?;
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let (host, path) = (host.to_owned(), path.to_owned());
    let received = Arc::new(AtomicU64::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let (bytes, signal) = (received.clone(), stop.clone());
    // 每次请求只写独立内存。取消后由原线程释放系统句柄，迟到的响应不能影响后续进度或文件。
    thread::Builder::new().name("update-https".into()).spawn(move || {
        let reply = request_bytes(&host, &path, limit, range, &signal, head, Some(&bytes));
        let _ = tx.send(reply);
    })?;
    await_http(
        rx,
        cancel,
        &stop,
        &received,
        progress,
        std::time::Duration::from_secs(if range.is_some() { 20 } else { 12 }),
    )
}

/// 使用系统证书和代理，不携带本机凭证。下载上限由发布元数据和安装包大小共同限制。
fn request_bytes(
    host: &str,
    path: &str,
    limit: usize,
    range: Option<(u64, u64)>,
    cancel: &std::sync::atomic::AtomicBool,
    head: bool,
    progress: Option<&std::sync::atomic::AtomicU64>,
) -> io::Result<(Vec<u8>, u64)> {
    active(cancel)?;
    use windows_sys::Win32::Networking::WinHttp::*;
    unsafe {
        let agent = wide(concat!("ClothesRack/", env!("CARGO_PKG_VERSION")));
        let session = WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0);
        if session.is_null() {
            return Err(io::Error::last_os_error());
        }
        let mut server = null_mut();
        let mut request = null_mut();
        active(cancel).inspect_err(|_| {
            WinHttpCloseHandle(session);
        })?;
        let result = (|| {
            let retries = 1u32;
            if WinHttpSetTimeouts(session, 5000, 8000, 10000, 18000) == 0
                || WinHttpSetOption(session, WINHTTP_OPTION_CONNECT_RETRIES, (&retries as *const u32).cast(), 4) == 0
            {
                return Err(io::Error::last_os_error());
            }
            server = WinHttpConnect(session, wide(host).as_ptr(), 443, 0);
            if server.is_null() {
                return Err(io::Error::last_os_error());
            }
            request = WinHttpOpenRequest(
                server,
                wide(if head { "HEAD" } else { "GET" }).as_ptr(),
                wide(path).as_ptr(),
                null(),
                null(),
                null(),
                WINHTTP_FLAG_SECURE,
            );
            let policy = WINHTTP_AUTOLOGON_SECURITY_LEVEL_HIGH;
            let redirect = WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP;
            let header = range.map(|(a, b)| wide(&format!("Range: bytes={a}-{b}\r\n")));
            let header = if host == "api.github.com" && range.is_some() {
                range.map(|(a, b)| wide(&format!("Range: bytes={a}-{b}\r\nAccept: application/octet-stream\r\n")))
            } else {
                header
            };
            let (headers, len) = header.as_ref().map_or((null(), 0), |s| (s.as_ptr(), u32::MAX));
            active(cancel)?;
            if request.is_null()
                || WinHttpSetOption(request, WINHTTP_OPTION_AUTOLOGON_POLICY, (&policy as *const u32).cast(), 4) == 0
                || WinHttpSetOption(request, WINHTTP_OPTION_REDIRECT_POLICY, (&redirect as *const u32).cast(), 4) == 0
                || WinHttpSendRequest(request, headers, len, null(), 0, 0, 0) == 0
            {
                return Err(io::Error::last_os_error());
            }
            active(cancel)?;
            if WinHttpReceiveResponse(request, null_mut()) == 0 {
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
            if code == 206 && range.is_some() {
                let mut buf = [0u16; 128];
                let mut n = 256;
                if WinHttpQueryHeaders(
                    request,
                    WINHTTP_QUERY_CONTENT_RANGE,
                    null(),
                    buf.as_mut_ptr().cast(),
                    &mut n,
                    null_mut(),
                ) == 0
                {
                    return Err(io::Error::last_os_error());
                }
                let (a, b) = range.unwrap_or_default();
                if String::from_utf16_lossy(&buf[..n as usize / 2]).trim_end_matches('\0')
                    != format!("bytes {a}-{b}/{limit}")
                {
                    return Err(invalid("更新数据范围不匹配"));
                }
            } else if matches!(code, 408 | 429 | 500 | 502 | 503 | 504) {
                return Err(io::Error::new(io::ErrorKind::TimedOut, format!("GitHub 暂不可用 HTTP {code}")));
            } else if matches!(code, 403 | 404) && range.is_some() {
                // 镜像未同步或匿名额度暂时耗尽时，仍可走已确认版本的原始发布地址。
                return Err(io::Error::new(io::ErrorKind::NotConnected, format!("GitHub 下载入口不可用 HTTP {code}")));
            } else if code != 200 {
                return Err(invalid(&match code {
                    403 => format!("请求受限 HTTP {code}，请稍后重试"),
                    404 => "未找到发布附件，请稍后重试".into(),
                    _ => format!("GitHub 响应 {code}"),
                }));
            }
            if head {
                // 最终地址可能含 GitHub 临时授权参数，严禁写入日志或落盘。
                let mut buf = vec![0u16; 8192];
                let mut len = (buf.len() * 2) as u32;
                if WinHttpQueryOption(request, WINHTTP_OPTION_URL, buf.as_mut_ptr().cast(), &mut len) == 0 {
                    return Err(io::Error::last_os_error());
                }
                let final_url = String::from_utf16_lossy(&buf[..len as usize / 2]).trim_end_matches('\0').to_owned();
                let mut length = 0u32;
                let mut n = 4;
                let known = WinHttpQueryHeaders(
                    request,
                    WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER,
                    null(),
                    (&mut length as *mut u32).cast(),
                    &mut n,
                    null_mut(),
                );
                return Ok((final_url.into_bytes(), if known == 0 { 0 } else { u64::from(length) }));
            }
            let mut data = Vec::new();
            let offset = if code == 206 { range.map_or(0, |r| r.0) } else { 0 };
            let mut buf = [0u8; 32768];
            loop {
                active(cancel)?;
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
                if let Some(bytes) = progress {
                    bytes.store(offset + data.len() as u64, std::sync::atomic::Ordering::Relaxed);
                }
            }
            if let Some((a, b)) = range {
                check_size(code, data.len(), a, b, limit as u64)?;
            }
            Ok((data, 0))
        })();
        for handle in [request, server, session] {
            if !handle.is_null() {
                WinHttpCloseHandle(handle);
            }
        }
        result
    }
}
fn gh(args: &[&str], cancel: &std::sync::atomic::AtomicBool) -> io::Result<Vec<u8>> {
    use std::{
        io::Read,
        process::Stdio,
        time::{Duration, Instant},
    };
    active(cancel)?;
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
    let mut child = Command::new(exe)
        .args(args)
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_HOST", "github.com")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env("GODEBUG", "http2client=0")
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    // 并行读取输出，防止管道满后等待退出形成死锁。只管理本次启动的子进程。
    let pipe = child.stdout.take().unwrap();
    let reader = thread::spawn(move || {
        let mut data = Vec::new();
        pipe.take(68 * 1024 * 1024).read_to_end(&mut data)?;
        Ok::<_, io::Error>(data)
    });
    let start = Instant::now();
    loop {
        if start.elapsed()
            > Duration::from_secs(if args.contains(&"Accept: application/octet-stream") { 100 } else { 25 })
            || active(cancel).is_err()
        {
            let _ = child.kill();
            let _ = child.wait();
            let _ = reader.join();
            active(cancel)?;
            return Err(io::Error::new(io::ErrorKind::TimedOut, "GitHub 响应超时"));
        }
        if let Some(status) = child.try_wait()? {
            let out = reader.join().map_err(|_| invalid("读取 GitHub 输出中断"))??;
            if !status.success() {
                return Err(io::Error::new(
                    io::ErrorKind::NotConnected,
                    "GitHub CLI 无法访问发布，请检查网络或访问权限。",
                ));
            }
            return Ok(out);
        }
        thread::sleep(Duration::from_millis(80))
    }
}
pub fn digest(data: &[u8]) -> io::Result<String> {
    let mut out = [0u8; 32];
    if unsafe {
        BCryptHash(BCRYPT_SHA256_ALG_HANDLE, null(), 0, data.as_ptr(), data.len() as u32, out.as_mut_ptr(), 32)
    } != 0
    {
        return Err(invalid("无法计算 SHA-256 摘要"));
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
/// 只用系统本机信任链，明确区分未签名和签名无效。校验状态无论成败均及时关闭。
pub fn signing(path: &Path) -> io::Result<bool> {
    use windows_sys::Win32::{Foundation::TRUST_E_NOSIGNATURE, Security::WinTrust::*};
    let text = wide(&path.to_string_lossy());
    unsafe {
        let mut file = WINTRUST_FILE_INFO {
            cbStruct: std::mem::size_of::<WINTRUST_FILE_INFO>() as u32,
            pcwszFilePath: text.as_ptr(),
            ..std::mem::zeroed()
        };
        let mut check = WINTRUST_DATA {
            cbStruct: std::mem::size_of::<WINTRUST_DATA>() as u32,
            dwUIChoice: WTD_UI_NONE,
            dwUnionChoice: WTD_CHOICE_FILE,
            Anonymous: WINTRUST_DATA_0 { pFile: &mut file },
            dwStateAction: WTD_STATEACTION_VERIFY,
            dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL,
            ..std::mem::zeroed()
        };
        let mut id = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        let result = WinVerifyTrust(null_mut(), &mut id, (&mut check as *mut WINTRUST_DATA).cast());
        check.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(null_mut(), &mut id, (&mut check as *mut WINTRUST_DATA).cast());
        match result {
            0 => Ok(true),
            TRUST_E_NOSIGNATURE => Ok(false),
            _ => Err(invalid(&format!("签名或本机信任验证未通过（0x{:08X}）", result as u32))),
        }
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
    signing(path)?;
    Ok(())
}

/// 只接受仓库正式发布标签，拒绝非本仓库的跳转和非正式版。
fn stable_tag(final_url: &str) -> io::Result<&str> {
    let tag = final_url
        .strip_prefix(PAGE)
        .and_then(|s| s.strip_prefix("/tag/"))
        .ok_or_else(|| invalid("发布地址与仓库不一致"))?;
    if !tag.starts_with('v') || version(tag).is_none_or(|v| v.3 != 3) {
        return Err(invalid("正式版标签无效"));
    }
    Ok(tag)
}
fn checksum_text(data: &[u8]) -> io::Result<String> {
    let mut parts = std::str::from_utf8(data).map_err(|_| invalid("发布校验文件编码异常"))?.split_whitespace();
    let digest = parts.next().unwrap_or_default();
    if digest.len() != 64
        || !digest.bytes().all(|v| v.is_ascii_hexdigit())
        || parts.next() != Some(NAME)
        || parts.next().is_some()
    {
        return Err(invalid("发布文件 SHA-256 无效"));
    }
    Ok(digest.to_ascii_lowercase())
}

/// 匿名 API 额度耗尽时走 GitHub 正式发布页和同版本校验附件。确认下载前仅读取头部和摘要文件。
pub(super) fn from_page(installed: &str, cancel: &std::sync::atomic::AtomicBool) -> io::Result<ResultItem> {
    let route = format!("/{REPO}/releases/latest");
    let (final_url, _) = public_request("github.com", &route, 0, None, cancel, true, None)?;
    let url = std::str::from_utf8(&final_url).map_err(|_| invalid("无效的发布地址"))?;
    let tag = stable_tag(url)?;
    if version(tag) <= version(installed) {
        return Ok(ResultItem::Current);
    }
    release_package(tag, cancel).map(ResultItem::Found)
}
/// 回退只从同一公开仓库取精确稳定标签，并沿用正常更新的校验、草稿保护和退出流程。
fn release_package(tag: &str, cancel: &std::sync::atomic::AtomicBool) -> io::Result<Release> {
    if !tag.starts_with('v') || version(tag).is_none_or(|v| v.3 != 3) {
        return Err(invalid("仅支持正式版本"));
    }
    let download = format!("/{REPO}/releases/download/{tag}/{NAME}");
    let (sum, _) = public_request("github.com", &format!("{download}.sha256"), 512, None, cancel, false, None)?;
    let digest = checksum_text(&sum)?;
    let (_, size) = public_request("github.com", &download, 0, None, cancel, true, None)?;
    if !(1..=67108864).contains(&size) {
        return Err(invalid("安装器长度异常"));
    }
    Ok(Release { tag: tag.into(), digest, size, public: true, asset_id: 0, notes: String::new() })
}
pub fn older(tag: &str) -> bool {
    version(tag).is_some_and(|v| Some(v) < version(env!("CARGO_PKG_VERSION")))
}
pub fn previous(tag: String) -> io::Result<Job> {
    if version(&tag).is_none_or(|v| v.3 != 3 || Some(v) >= version(env!("CARGO_PKG_VERSION")) || v < (4, 7, 2, 3, 0))
        || !tag.starts_with('v')
    {
        return Err(invalid("请输入低于当前版本且不低于 4.7.2 的稳定版"));
    }
    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    Ok(Job {
        manual: true,
        cancelled: cancel.clone(),
        progress: None,
        retrying: Default::default(),
        sample: None,
        task: thread::spawn(move || {
            let mut release = release_package(&tag, &cancel)?;
            release.notes = "正在请求旧版，安装后仅保留该版本支持的功能。请先备份资料。".into();
            Ok(ResultItem::Found(release))
        }),
    })
}

/// 仅获取版本和校验信息。用户确认下载前不创建安装包。
pub fn check(manual: bool, installed: &'static str) -> Job {
    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    Job {
        cancelled: cancel.clone(),
        manual,
        progress: None,
        retrying: Default::default(),
        sample: None,
        task: thread::spawn(move || {
            let route = format!("repos/{REPO}/releases?per_page=30");
            let (out, public) = match public_request(
                "api.github.com",
                &format!("/{route}"),
                4 * 1024 * 1024,
                None,
                &cancel,
                false,
                None,
            ) {
                Ok((data, _)) => (data, true),
                Err(http) => {
                    active(&cancel)?;
                    match from_page(installed, &cancel) {
                        Ok(result) => return Ok(result),
                        Err(page) => {
                            active(&cancel)?;
                            let data = gh(&["api", &route], &cancel).map_err(|cli| {
                                invalid(&format!("读取发布列表失败。{http}。发布页不可用。{page}。{cli}"))
                            })?;
                            (data, false)
                        }
                    }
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
        if stamp.strip_suffix(".part").filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())).is_some() {
            let meta = fs::symlink_metadata(entry.path())?;
            if version(tag).is_some()
                && tag.starts_with('v')
                && meta.is_file()
                && meta.file_attributes() & 0x400 == 0
                && meta.modified()?.elapsed().is_ok_and(|t| t.as_secs() >= 7 * 86400)
            {
                fs::remove_file(entry.path())?;
                removed += 1;
            }
            continue;
        }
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
/// 服务器可忽略 Range 并返回整包，此时只能从头替换，不能追加到断点之后。
fn check_size(status: u32, len: usize, start: u64, end: u64, total: u64) -> io::Result<()> {
    if (status == 200 && len as u64 == total) || (status == 206 && len as u64 == end - start + 1) {
        return Ok(());
    }
    Err(invalid("下载分段长度或状态异常"))
}
fn parse_chunk(raw: &[u8], start: u64, end: u64, total: u64) -> io::Result<&[u8]> {
    // gh 的状态行可能是 LF，HTTP 头是 CRLF，正文必须始终按原始二进制处理。
    let mut lines = raw.split_inclusive(|&b| b == b'\n');
    let line = lines.next().unwrap_or_default();
    let code = std::str::from_utf8(line)
        .ok()
        .and_then(|s| s.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let mut valid = false;
    let mut offset = line.len();
    for line in lines {
        offset += line.len();
        if line == b"\n" || line == b"\r\n" {
            if code == 206 && !valid {
                return Err(invalid("安装包分段位置异常"));
            }
            let data = &raw[offset..];
            check_size(code, data.len(), start, end, total)?;
            return Ok(data);
        }
        if let Some((k, v)) = std::str::from_utf8(line).ok().and_then(|s| s.split_once(':')) {
            if k.eq_ignore_ascii_case("content-range") {
                valid = v.trim() == format!("bytes {start}-{end}/{total}")
            }
        }
    }
    Err(invalid("未收到完整的下载响应"))
}
/// 仅重试网络故障，数据范围、长度、签名信息和文件系统错误直接返回。
fn retryable(e: &io::Error) -> bool {
    matches!(e.raw_os_error(), Some(12002 | 12007 | 12029 | 12030 | 12031 | 12032 | 12152))
        || matches!(
            e.kind(),
            io::ErrorKind::NotConnected
                | io::ErrorKind::TimedOut
                | io::ErrorKind::ConnectionReset
                | io::ErrorKind::ConnectionAborted
                | io::ErrorKind::UnexpectedEof
        )
}
fn retry<T>(
    cancel: &std::sync::atomic::AtomicBool,
    status: &std::sync::atomic::AtomicUsize,
    mut attempt: impl FnMut(usize) -> io::Result<T>,
) -> io::Result<T> {
    use std::sync::atomic::Ordering;
    for n in 0..=3 {
        active(cancel)?;
        if n > 0 {
            status.store(n, Ordering::Relaxed);
            for _ in 0..(3 << (n - 1)) {
                active(cancel)?;
                thread::sleep(std::time::Duration::from_millis(100));
            }
        }
        active(cancel)?;
        let result = attempt(n);
        status.store(0, Ordering::Relaxed);
        match &result {
            Err(e) if n < 3 && retryable(e) => continue,
            _ => return result,
        }
    }
    Err(invalid("下载重试已结束"))
}

fn chunk(
    release: &Release,
    start: u64,
    end: u64,
    cancel: &std::sync::atomic::AtomicBool,
    attempt: usize,
    progress: Option<&std::sync::atomic::AtomicU64>,
) -> io::Result<Vec<u8>> {
    if release.public {
        // 重试走同一仓库的另一个 HTTPS 入口。两条路径必须匹配首次确认的版本、长度及摘要。
        if attempt % 2 == 1 && release.asset_id != 0 {
            let route = format!("/repos/{REPO}/releases/assets/{}", release.asset_id);
            return public_request(
                "api.github.com",
                &route,
                release.size as usize,
                Some((start, end)),
                cancel,
                false,
                progress,
            )
            .map(|v| v.0);
        }
        let route = if attempt % 2 == 1
            && version(&release.tag).is_some_and(|v| v.3 == 3)
            && version(&release.tag) >= version(env!("CARGO_PKG_VERSION"))
        {
            format!("/{REPO}/releases/latest/download/{NAME}")
        } else {
            format!("/{REPO}/releases/download/{}/{NAME}", release.tag)
        };
        return public_request(
            "github.com",
            &route,
            release.size as usize,
            Some((start, end)),
            cancel,
            false,
            progress,
        )
        .map(|v| v.0);
    }
    if release.asset_id == 0 {
        return Err(invalid("无法识别发布附件"));
    }
    let route = format!("repos/{REPO}/releases/assets/{}", release.asset_id);
    let header = format!("Range: bytes={start}-{end}");
    let raw = gh(&["api", "-i", &route, "-H", "Accept: application/octet-stream", "-H", &header], cancel)?;
    Ok(parse_chunk(&raw, start, end, release.size)?.to_vec())
}
fn partial(root: &Path, release: &Release) -> PathBuf {
    root.join("Updates").join(format!("{}-{}.part", release.tag, release.digest))
}
/// 联网验收用真实发布的首段模拟中断，验证重试时读取的起点。
pub fn verify_first_chunk(root: &Path, release: &Release) -> io::Result<u64> {
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let data = retry(&cancel, &std::sync::atomic::AtomicUsize::new(0), |attempt| {
        chunk(release, 0, 65535.min(release.size - 1), &cancel, attempt, None)
    })?;
    fs::create_dir(root.join("Updates"))?;
    let part = partial(root, release);
    fs::write(&part, &data)?;
    Ok(data.len() as u64)
}
pub fn download(root: PathBuf, release: Release) -> Job {
    let part = partial(&root, &release);
    let retrying = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let bytes = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    Job {
        cancelled: cancel.clone(),
        progress: Some((part.clone(), release.size, bytes.clone())),
        retrying: retrying.clone(),
        sample: None,
        manual: true,
        task: thread::spawn(move || {
            use std::{
                io::{Read, Write},
                os::windows::fs::MetadataExt,
                sync::atomic::Ordering,
            };
            let base = root.join("Updates");
            fs::create_dir_all(&base)?;
            if fs::symlink_metadata(&base)?.file_attributes() & 0x400 != 0 {
                return Err(invalid("更新缓存目录为链接"));
            }
            let mut data = Vec::new();
            if part.try_exists()? {
                let m = fs::symlink_metadata(&part)?;
                if !m.is_file() || m.file_attributes() & 0x400 != 0 {
                    return Err(invalid("更新片段必须是普通文件"));
                }
                if m.len() <= release.size {
                    fs::File::open(&part)?.take(release.size).read_to_end(&mut data)?;
                }
            }
            let mut start = data.len() as u64;
            if start > 0 {
                crate::records::log(&root, &format!("继续下载安装器 版本={} 起始字节={start}", release.tag))
            }
            bytes.store(start, Ordering::Relaxed);
            // 在本次独有的文件中写入已读前缀，然后原子替换。不会写入外部硬链接指向的文件。
            let dir = base.join(format!("{}-{}", release.tag, now()));
            fs::create_dir(&dir)?;
            let out = dir.join(NAME);
            let result = (|| {
                use std::os::windows::fs::OpenOptionsExt;
                let mut f = fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
                    .open(&out)?;
                f.write_all(&data)?;
                drop(data);
                fs::rename(&out, &part)?;
                // 首选上一次可用的通道，避免每一段都先等待已知不通的入口。
                let mut channel = 0;
                while start < release.size {
                    // CLI 通道必须等整段返回；限速网络用短分段，避免每次超时都从 4 MiB 的起点重试。
                    let block = if release.public { 4 * 1024 * 1024 } else { 1024 * 1024 };
                    let end = (start + block).min(release.size) - 1;
                    active(&cancel)?;
                    let next = retry(&cancel, &retrying, |n| {
                        if n > 0 {
                            crate::records::log(
                                &root,
                                &format!("更新分段重试 版本={} 起点={start} 次数={n}", release.tag),
                            );
                        }
                        bytes.store(start, Ordering::Relaxed);
                        let selected = (channel + n) % 2;
                        let data = chunk(&release, start, end, &cancel, selected, Some(&bytes))?;
                        channel = selected;
                        Ok(data)
                    })?;
                    active(&cancel)?;
                    if next.len() as u64 == release.size && start != 0 {
                        use std::io::Seek;
                        f.set_len(0)?;
                        f.rewind()?;
                        start = 0;
                    }
                    f.write_all(&next)?;
                    start += next.len() as u64;
                    bytes.store(start, Ordering::Relaxed);
                }
                f.sync_all()?;
                drop(f);
                active(&cancel)?;
                fs::rename(&part, &out)?;
                validate(&out, &release).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
            })();
            if let Err(e) = result {
                if out.is_file() {
                    fs::remove_file(&out)?;
                }
                let _ = fs::remove_dir(&dir);
                crate::records::log(&root, &format!("安装器下载未完成 版本={} 进度={start} 错误={e}", release.tag));
                return Err(e);
            }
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
        notes: String::new(),
        public: false,
        asset_id: 0,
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
    /// 占用中的系统连接即使迟迟不返回，也不能拖住主更新任务或写入下一次进度。
    #[test]
    fn stalled_http_does_not_wait_for_system_timeout() {
        use std::sync::{
            atomic::{AtomicBool, AtomicU64, Ordering},
            mpsc::channel,
        };
        use std::time::{Duration, Instant};
        let cancel = AtomicBool::new(false);
        let stop = AtomicBool::new(false);
        let progress = AtomicU64::new(12);
        let visible = AtomicU64::new(0);
        let (sender, receiver) = channel();
        let since = Instant::now();
        let err =
            await_http(receiver, &cancel, &stop, &progress, Some(&visible), Duration::from_millis(90)).unwrap_err();
        assert!(since.elapsed() < Duration::from_secs(2));
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
        assert_eq!(visible.load(Ordering::Relaxed), 12);
        assert!(stop.load(Ordering::Relaxed));
        assert!(sender.send(Ok((vec![9], 0))).is_err());
        cancel.store(true, Ordering::Relaxed);
        let (reply, rx) = channel();
        reply.send(Ok((vec![42], 0))).unwrap();
        assert_eq!(
            await_http(rx, &cancel, &stop, &progress, None, Duration::from_secs(30)).unwrap_err().kind(),
            io::ErrorKind::Interrupted
        );
    }

    #[test]
    fn cancelled_never_uses_network_or_discards_resume() {
        let cancel = std::sync::atomic::AtomicBool::new(true);
        assert_eq!(
            public_request("localhost", "/", 1, None, &cancel, false, None).unwrap_err().kind(),
            io::ErrorKind::Interrupted
        );
        assert_eq!(gh(&[], &cancel).unwrap_err().kind(), io::ErrorKind::Interrupted);
    }
    #[test]
    fn published_page_accepts_only_stable_tag_and_expected_artifact() {
        assert_eq!(stable_tag(&format!("{PAGE}/tag/v3.0.0")).unwrap(), "v3.0.0");
        for url in [
            "https://example.invalid/tag/v3.0.0",
            &format!("{PAGE}/tag/v3.0.1-alpha.1"),
            &format!("{PAGE}/tag/v3.0.1/extra"),
        ] {
            assert!(stable_tag(url).is_err())
        }
        let sha = "a".repeat(64);
        assert_eq!(checksum_text(format!("{sha}  {NAME}\r\n").as_bytes()).unwrap(), sha);
        assert!(checksum_text(format!("{sha}  ClothesRack.exe").as_bytes()).is_err());
        assert!(checksum_text(format!("{sha}  {NAME}\nextra").as_bytes()).is_err());
        assert!(checksum_text(&[]).is_err());
    }
    #[test]
    fn retry_preserves_validation_and_cancel() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        let cancel = AtomicBool::new(false);
        let status = AtomicUsize::new(0);
        let mut tries = vec![];
        let value = retry(&cancel, &status, |n| {
            tries.push(n);
            if n == 0 {
                Err(io::Error::from_raw_os_error(12002))
            } else {
                Ok(67)
            }
        })
        .unwrap();
        assert_eq!((value, tries, status.load(Ordering::Relaxed)), (67, vec![0, 1], 0));
        assert!(retry(&cancel, &status, |n| {
            assert_eq!(n, 0);
            Err::<(), _>(invalid("分段不匹配"))
        })
        .is_err());
        cancel.store(true, Ordering::Relaxed);
        assert!(retry::<()>(&cancel, &status, |_| panic!("取消不应联网")).is_err());
        assert_eq!(release_notes("## 新增\n[下载](https://example.invalid)\n- **原文**\0"), "新增\r\n- 原文");
    }
    #[test]
    fn binary_ranges() {
        let valid = b"HTTP/2.0 206 Partial Content\nContent-range: bytes 5-7/8\r\n\r\n\xff\x00\xda";
        assert_eq!(parse_chunk(valid, 5, 7, 8).unwrap(), [255, 0, 218]);
        assert!(parse_chunk(valid, 0, 2, 8).is_err());
        assert!(parse_chunk(&valid[..valid.len() - 1], 5, 7, 8).is_err());
        assert!(parse_chunk(b"HTTP/2.0 200 OK\n\nwhole", 3, 4, 5).is_ok());
        assert!(parse_chunk(b"HTTP/2.0 200 OK\n\nab", 3, 4, 5).is_err());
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
