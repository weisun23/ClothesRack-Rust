//! macOS 只处理同仓库的通用 DMG，忽略 Windows 独立更新与所有未正式发布的版本。
use super::*;
use crate::macos::{cpath, cstr, Bytes};
use sha2::{Digest, Sha256};
use std::{
    ffi::c_char,
    io::Write,
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        Arc,
    },
    thread,
};
pub const PAGE: &str = "https://github.com/weisun23/ClothesRack-Rust/releases";
const INDEX: &str = "https://api.github.com/repos/weisun23/ClothesRack-Rust/releases?per_page=100";
const DMG: &str = "ClothesRack-macOS.dmg";
const MAX: u64 = 192 * 1024 * 1024;
pub struct Release {
    pub tag: String,
    pub digest: String,
    pub size: u64,
    pub notes: String,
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
extern "C" {
    fn cr_fetch(url: *const c_char, start: u64, end: u64, full: u64, stop: *const AtomicBool) -> Bytes;
    fn cr_signed(path: *const c_char) -> i32;
    fn cr_install(path: *const c_char, version: *const c_char, commit: bool) -> bool;
}
#[no_mangle]
unsafe extern "C" fn cr_fetch_stop(stop: *const AtomicBool) -> bool {
    !stop.is_null() && (*stop).load(Ordering::Relaxed)
}
pub fn signing(path: &Path) -> io::Result<bool> {
    match unsafe { cr_signed(cpath(path)?.as_ptr()) } {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(invalid("代码签名核对失败")),
    }
}
pub fn digest(data: &[u8]) -> io::Result<String> {
    Ok(Sha256::digest(data).iter().map(|v| format!("{v:02x}")).collect())
}
fn latest(data: &[u8], installed: &str, older: bool) -> io::Result<Option<Release>> {
    let current = version(installed).ok_or_else(|| invalid("本地版本号无效"))?;
    let list: Vec<serde_json::Value> = serde_json::from_slice(data)?;
    let mut available = vec![];
    for row in list {
        if row["draft"] != false || row["prerelease"] != false {
            continue;
        }
        let Some(tag) = row["tag_name"].as_str() else { continue };
        let Some(v) = version(tag) else { continue };
        if !tag.starts_with('v') || v.3 != 3 || v == current || (v < current) != older {
            continue;
        }
        let Some(a) = row["assets"].as_array().and_then(|items| items.iter().find(|a| a["name"] == DMG)) else {
            continue;
        };
        let size = a["size"].as_u64().unwrap_or_default();
        let hash = a["digest"].as_str().and_then(|s| s.strip_prefix("sha256:")).unwrap_or("");
        if !(1..=MAX).contains(&size) || hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(invalid("Mac 安装包摘要未就绪"));
        }
        available.push((
            v,
            Release {
                tag: tag.to_string(),
                size,
                digest: hash.to_ascii_lowercase(),
                notes: release_notes(row["body"].as_str().unwrap_or_default()),
            },
        ));
    }
    Ok(available.into_iter().max_by_key(|(v, _)| *v).map(|(_, release)| release))
}
fn query(manual: bool, installed: &'static str, older: bool) -> Job {
    let stop = Arc::new(AtomicBool::new(false));
    Job {
        manual,
        cancelled: stop.clone(),
        progress: None,
        retrying: Default::default(),
        sample: None,
        task: thread::spawn(move || {
            let data = unsafe { cr_fetch(cstr(INDEX).as_ptr(), 0, 0, 0, &*stop) }
                .take()
                .ok_or_else(|| invalid("读取公开版本列表失败"))?;
            active(&stop)?;
            Ok(match latest(&data, installed, older)? {
                Some(mut r) => {
                    if older {
                        r.notes = "恢复旧版前请保存草稿并备份资料。旧版不会保留新字段。".into()
                    }
                    ResultItem::Found(r)
                }
                None if older => return Err(invalid("仓库暂无可用的 macOS 历史版本")),
                _ => ResultItem::Current,
            })
        }),
    }
}
pub fn check(manual: bool, installed: &'static str) -> Job {
    query(manual, installed, false)
}
pub fn download(root: PathBuf, release: Release) -> Job {
    let stop = Arc::new(AtomicBool::new(false));
    let done = Arc::new(AtomicU64::new(0));
    let retry = Arc::new(AtomicUsize::new(0));
    let dir = root.join("Updates");
    let path = dir.join(format!("{}-{}.part", release.tag, release.digest));
    Job {
        manual: true,
        cancelled: stop.clone(),
        progress: Some((path.clone(), release.size, done.clone())),
        sample: None,
        retrying: retry.clone(),
        task: thread::spawn(move || {
            fs::create_dir_all(&dir)?;
            files::ordinary(&dir)?;
            if path.is_symlink() {
                return Err(invalid("不能写入链接"));
            }
            let url = cstr(&format!("{PAGE}/download/{}/{DMG}", release.tag));
            let mut f = fs::OpenOptions::new().create(true).append(true).open(&path)?;
            let mut pos = f.metadata()?.len();
            if pos > release.size {
                f.set_len(0)?;
                pos = 0
            }
            while pos < release.size {
                let end = (pos + 4 * 1024 * 1024).min(release.size) - 1;
                let mut data = None;
                for i in 0..4 {
                    retry.store(i, Ordering::Relaxed);
                    active(&stop)?;
                    data = unsafe { cr_fetch(url.as_ptr(), pos, end, release.size, &*stop) }.take();
                    if data.is_some() {
                        break;
                    }
                    thread::sleep(Duration::from_millis(250 * (i + 1) as u64));
                }
                active(&stop)?;
                let bytes = data.ok_or_else(|| invalid("连接中断，已保留可续传的部分"))?;
                if bytes.len() as u64 == release.size {
                    f.set_len(0)?;
                    pos = 0
                } else if bytes.len() as u64 != end - pos + 1 {
                    return Err(invalid("安装包长度异常"));
                }
                f.write_all(&bytes)?;
                pos += bytes.len() as u64;
                done.store(pos, Ordering::Relaxed);
            }
            f.sync_all()?;
            drop(f);
            active(&stop)?;
            if digest(&fs::read(&path)?)? != release.digest {
                fs::remove_file(&path)?;
                return Err(io::Error::new(io::ErrorKind::InvalidData, "安装包 SHA-256 校验失败"));
            }
            let dest = dir.join(format!("ClothesRack-{}-{}.dmg", release.tag, now()));
            crate::macos::move_new(&path, &dest)?;
            validate(&dest, &release)?;
            Ok(ResultItem::Downloaded(dest, release))
        }),
    }
}
pub fn validate(path: &Path, r: &Release) -> io::Result<()> {
    if files::ordinary(path)?.len() != r.size
        || r.size > MAX
        || digest(&fs::read(path)?)? != r.digest
        || !unsafe { cr_install(cpath(path)?.as_ptr(), cstr(r.tag.trim_start_matches('v')).as_ptr(), false) }
    {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Mac 安装包、签名或版本验证失败"));
    }
    Ok(())
}
/// 只打开已核验的磁盘映像。由 Finder 的替换确认、系统签名和隔离检查完成最终安装。
pub fn install(path: &Path) -> io::Result<()> {
    if !unsafe { cr_install(cpath(path)?.as_ptr(), std::ptr::null(), true) } {
        return Err(invalid("无法打开已校验的安装包"));
    }
    Ok(())
}
pub fn cleanup(root: &Path) -> io::Result<usize> {
    let dir = root.join("Updates");
    if !dir.try_exists()? {
        return Ok(0);
    }
    files::ordinary(&dir)?;
    let rule = regex::Regex::new(
        r"^(?:ClothesRack-v[0-9]+\.[0-9]+\.[0-9]+-\d{13}\.dmg|v[0-9]+\.[0-9]+\.[0-9]+-[a-f0-9]{64}\.part)$",
    )
    .unwrap();
    let mut total = 0;
    for f in fs::read_dir(dir)? {
        let f = f?;
        if f.file_type()?.is_file()
            && rule.is_match(&f.file_name().to_string_lossy())
            && f.metadata()?.modified()?.elapsed().is_ok_and(|t| t.as_secs() > 604800)
        {
            fs::remove_file(f.path())?;
            total += 1;
        }
    }
    Ok(total)
}
impl App {
    pub(super) fn offer_macos_update(&mut self, path: PathBuf, release: Release) -> io::Result<()> {
        self.ui.update_status = format!("已核验 {} · macOS", release.tag);
        if confirm("安装包已验证。现在打开磁盘映像吗？请保存编辑、退出晾衣架，再将新版本拖入应用程序文件夹。")
        {
            validate(&path, &release)?;
            install(&path)?;
        } else if confirm("是否在本次正常退出时打开已经验证的安装包？") {
            self.pending_update = Some((path, release))
        }
        Ok(())
    }
    pub(super) fn recover_version(&mut self) -> io::Result<()> {
        if self.updates.is_some() || self.pending_update.is_some() {
            self.flash("请先结束当前更新");
            return Ok(());
        }
        if !confirm("仅查询本仓库的 Mac 正式版。需要先另存当前配置及记录，原图请另行备份，继续吗？")
        {
            return Ok(());
        }
        let Some(dest) = choose(true, "json") else { return Ok(()) };
        if Path::new(&dest).starts_with(&self.root) {
            return Err(invalid("请选择其他保存位置"));
        }
        let mut f = fs::File::create_new(&dest)?;
        let bytes = serde_json::to_vec(&self.s)?;
        f.write_all(&bytes)?;
        f.sync_all()?;
        drop(f);
        if fs::read(dest)? != bytes {
            return Err(invalid("备份回读失败"));
        }
        self.updates = Some(query(true, env!("CARGO_PKG_VERSION"), true));
        self.ui.checking = true;
        self.timer(UPDATE_RESULT, 400);
        self.paint()
    }
}
#[test]
fn mac_updates_require_a_stable_tag_and_platform_asset() {
    let release = |tag: &str, asset: &str| serde_json::json!({"tag_name":tag,"draft":false,"prerelease":false,"assets":[{"name":asset,"size":10,"digest":format!("sha256:{}","a".repeat(64))}]});
    let data = serde_json::to_vec(&[
        release("v9.0.0", "ClothesRackSetup.exe"),
        release("v6.0.0", DMG),
        release("v6.5.0-rc.1", DMG),
        release("v4.5.0", DMG),
    ])
    .unwrap();
    assert_eq!(latest(&data, "5.0.0", false).unwrap().unwrap().tag, "v6.0.0");
    assert_eq!(latest(&data, "5.0.0", true).unwrap().unwrap().tag, "v4.5.0");
    assert!(latest(&data, "7.0.0", false).unwrap().is_none());
}
