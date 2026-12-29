//! 仅把系统服务放在此处。业务数据和选择、编辑、恢复策略由共享 Rust 控制器管理。
use crate::{paint::Canvas, records};
use base64::prelude::*;
use std::{
    ffi::{c_char, CString},
    fs, io,
    net::Ipv4Addr,
    os::unix::{ffi::OsStrExt, fs::MetadataExt as UnixMetadata},
    path::{Component, Path, PathBuf},
    ptr::null_mut,
    sync::atomic::{AtomicUsize, Ordering},
};

pub(crate) use crate::record::media::{record_frame, Recording};

/// 原生返回值由桥接层分配，复制后走唯一释放路径。空指针表示用户取消或组件失败。
#[repr(C)]
pub(crate) struct Bytes {
    pub data: *mut u8,
    pub len: usize,
}
impl Bytes {
    pub fn take(self) -> Option<Vec<u8>> {
        if self.data.is_null() {
            return None;
        }
        unsafe {
            let out = std::slice::from_raw_parts(self.data, self.len).to_vec();
            libc::free(self.data.cast());
            Some(out)
        }
    }
    pub fn text(self) -> Option<String> {
        String::from_utf8(self.take()?).ok()
    }
}
pub(crate) fn cstr(text: &str) -> CString {
    CString::new(text).unwrap_or_default()
}
pub(crate) fn cpath(path: &Path) -> io::Result<CString> {
    CString::new(path.as_os_str().as_bytes()).map_err(|_| io::Error::other("路径中含无效字符"))
}

extern "C" {
    fn cr_chinese(s: *const c_char, traditional: bool) -> Bytes;
    fn cr_pdf(s: *const c_char, page: usize, count: *mut usize) -> Bytes;
    fn cr_ocr(pixels: *const u32, w: i32, h: i32) -> Bytes;
    fn cr_set_key(service: *const c_char, key: *const c_char) -> bool;
    fn cr_translate(
        service: *const c_char,
        url: *const c_char,
        body: *const u8,
        len: usize,
        stop: *const AtomicUsize,
        status: *mut i32,
    ) -> Bytes;
    fn cr_quarantine(path: *const c_char) -> bool;
    fn cr_local_file(path: *const c_char) -> bool;
}

#[no_mangle]
extern "C" fn cr_should_stop(flag: *const AtomicUsize) -> bool {
    !flag.is_null() && unsafe { (*flag).load(Ordering::Relaxed) == usize::MAX }
}

pub(crate) fn portable(exe: &Path, requested: bool) -> bool {
    requested || bundle_folder(exe).join("ClothesRack.portable").is_file()
}
fn bundle_folder(exe: &Path) -> &Path {
    let bin = exe.parent().unwrap_or_else(|| Path::new("."));
    if bin.ends_with("Contents/MacOS") {
        bin.ancestors().nth(3).unwrap_or(bin)
    } else {
        bin
    }
}
/// 便携数据放在应用包外，避免修改签名覆盖的资源。
pub(crate) fn root(portable: bool) -> io::Result<PathBuf> {
    let base = if portable {
        bundle_folder(&std::env::current_exe()?).join("PortableData")
    } else {
        PathBuf::from(std::env::var_os("HOME").ok_or_else(|| io::Error::other("找不到用户目录"))?)
            .join("Library/Application Support/ClothesRack-Rust")
    };
    if base.is_symlink() || base.join("Captures").is_symlink() {
        return Err(io::Error::other("资料目录不能是链接"));
    }
    fs::create_dir_all(base.join("Captures"))?;
    Ok(base)
}

/// 共用文件遍历只关心“不能跟随链接”这一位，不将 Finder 标签当作 Windows 文件属性。
pub(crate) trait MetadataExt {
    fn file_attributes(&self) -> u32;
}
impl MetadataExt for fs::Metadata {
    fn file_attributes(&self) -> u32 {
        if self.file_type().is_symlink() {
            0x400
        } else {
            0
        }
    }
}

pub(crate) fn move_new(src: &Path, dst: &Path) -> io::Result<()> {
    if unsafe { libc::renamex_np(cpath(src)?.as_ptr(), cpath(dst)?.as_ptr(), libc::RENAME_EXCL) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
fn volume(path: &Path) -> io::Result<libc::statfs> {
    let mut v = unsafe { std::mem::zeroed() };
    if unsafe { libc::statfs(cpath(path)?.as_ptr(), &mut v) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(v)
}
pub(crate) fn space(path: &Path) -> io::Result<u64> {
    let info = volume(path)?;
    Ok(info.f_bavail.saturating_mul(info.f_bsize as u64))
}
pub(crate) fn local_entry(path: &Path) -> io::Result<fs::Metadata> {
    // 逐层核对，先穿越再 canonicalize 会意外访问远程挂载。仅接受系统提供的固定目录别名。
    if !path.is_absolute() || path.components().any(|p| matches!(p, Component::ParentDir)) {
        return Err(io::Error::other("请使用普通本机路径"));
    }
    let mut device = None;
    for p in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
        let m = fs::symlink_metadata(p)?;
        if m.file_type().is_symlink() && !matches!(p.to_str(), Some("/var" | "/tmp" | "/etc")) {
            return Err(io::Error::other("不能通过符号链接预览或传输文件"));
        }
        if device != Some(m.dev()) {
            if volume(p)?.f_flags & libc::MNT_LOCAL as u32 == 0 {
                return Err(io::Error::other("请先将文件保存到本机"));
            }
            device = Some(m.dev());
        }
    }
    if !unsafe { cr_local_file(cpath(path)?.as_ptr()) } {
        return Err(io::Error::other("请先将云端文件下载到本机"));
    }
    fs::symlink_metadata(path)
}
/// 仅凭图片扩展名无法区分系统截图、用户拖入的照片和下载文件。先核对本机截图来源，再允许解码。
pub(crate) fn system_screenshot(path: &Path) -> bool {
    let Ok(name) = cpath(path) else { return false };
    if !path.is_absolute()
        || !path.symlink_metadata().is_ok_and(|m| m.is_file())
        || !unsafe { cr_local_file(name.as_ptr()) }
    {
        return false;
    }
    unsafe {
        libc::getxattr(
            name.as_ptr(),
            c"com.apple.metadata:kMDItemIsScreenCapture".as_ptr(),
            std::ptr::null_mut(),
            0,
            0,
            libc::XATTR_NOFOLLOW,
        ) > 0
    }
}
pub(crate) fn interfaces() -> io::Result<Vec<(Ipv4Addr, Ipv4Addr)>> {
    let mut out = Vec::new();
    let mut list = null_mut();
    unsafe {
        if libc::getifaddrs(&mut list) != 0 {
            return Err(io::Error::last_os_error());
        }
        let mut cur = list;
        while !cur.is_null() {
            let row = &*cur;
            cur = row.ifa_next;
            if row.ifa_addr.is_null()
                || row.ifa_netmask.is_null()
                || (*row.ifa_addr).sa_family != libc::AF_INET as u8
                || row.ifa_flags & libc::IFF_UP as u32 == 0
                || row.ifa_flags & (libc::IFF_LOOPBACK | libc::IFF_POINTOPOINT) as u32 != 0
            {
                continue;
            }
            let ip = |p: *const libc::sockaddr| {
                Ipv4Addr::from((*(p as *const libc::sockaddr_in)).sin_addr.s_addr.to_ne_bytes())
            };
            let pair = (ip(row.ifa_addr), ip(row.ifa_netmask));
            let mask = u32::from(pair.1);
            if pair.0.is_private()
                && (8..=30).contains(&mask.leading_ones())
                && mask.leading_ones() == mask.count_ones()
                && !out.contains(&pair)
            {
                out.push(pair)
            }
        }
        libc::freeifaddrs(list);
    }
    if out.is_empty() {
        return Err(io::Error::other("请先连接有私有 IPv4 地址的本机网络"));
    }
    Ok(out)
}
/// 接收文件标记为来自网络，由系统在首次打开时继续执行安全检查，不自动启动。
pub(crate) fn check_attachment(path: &Path, len: u64) -> io::Result<()> {
    let meta = local_entry(path)?;
    if !meta.is_file() || meta.len() != len || !unsafe { cr_quarantine(cpath(path)?.as_ptr()) } {
        return Err(io::Error::other("接收文件大小变化或无法添加系统隔离标记"));
    }
    Ok(())
}
pub(crate) fn encode_bytes(b: &[u8]) -> io::Result<String> {
    Ok(BASE64_STANDARD.encode(b))
}
pub(crate) fn decode_bytes(s: &str) -> io::Result<Vec<u8>> {
    let v = s.split_ascii_whitespace().collect::<String>();
    BASE64_STANDARD.decode(v).map_err(|_| io::Error::other("无效的 Base64"))
}
pub(crate) fn uuid() -> io::Result<String> {
    let mut id = [0; 16];
    getrandom::fill(&mut id).map_err(|_| io::Error::other("系统随机源不可用"))?;
    id[6] = (id[6] & 15) | 64;
    id[8] = (id[8] & 63) | 128;
    let s = format!("{:032x}", u128::from_be_bytes(id));
    Ok(format!("{}-{}-{}-{}-{}", &s[..8], &s[8..12], &s[12..16], &s[16..20], &s[20..]))
}
pub(crate) fn date_ms([y, m, d, h, min, s, ms]: [u16; 7], local: bool) -> io::Result<i64> {
    let invalid = || io::Error::other("无效日期时间或本地时间不存在");
    let date = chrono::NaiveDate::from_ymd_opt(y.into(), m.into(), d.into())
        .and_then(|v| v.and_hms_milli_opt(h.into(), min.into(), s.into(), ms.into()))
        .ok_or_else(invalid)?;
    if !local {
        return Ok(date.and_utc().timestamp_millis());
    }
    let mut t: libc::tm = unsafe { std::mem::zeroed() };
    t.tm_year = i32::from(y) - 1900;
    t.tm_mon = i32::from(m) - 1;
    t.tm_mday = d.into();
    t.tm_hour = h.into();
    t.tm_min = min.into();
    t.tm_sec = s.into();
    t.tm_isdst = -1;
    let seconds = unsafe { libc::mktime(&mut t) };
    if t.tm_year + 1900 != i32::from(y)
        || t.tm_mon + 1 != i32::from(m)
        || t.tm_mday != i32::from(d)
        || t.tm_hour != i32::from(h)
    {
        return Err(invalid());
    }
    Ok(seconds * 1000 + i64::from(ms))
}
pub(crate) fn time_parts(ms: i64, local: bool) -> io::Result<libc::tm> {
    let mut t = unsafe { std::mem::zeroed() };
    let a = ms.div_euclid(1000);
    let p = unsafe {
        if local {
            libc::localtime_r(&a, &mut t)
        } else {
            libc::gmtime_r(&a, &mut t)
        }
    };
    if p.is_null() {
        return Err(io::Error::other("时间戳超出范围"));
    }
    Ok(t)
}
pub(crate) fn timestamp(ms: i64, local: bool) -> io::Result<String> {
    let t = time_parts(ms, local)?;
    Ok(format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
        t.tm_year + 1900,
        t.tm_mon + 1,
        t.tm_mday,
        t.tm_hour,
        t.tm_min,
        t.tm_sec,
        ms.rem_euclid(1000)
    ))
}
pub(crate) fn chinese(text: &str, traditional: bool) -> io::Result<String> {
    unsafe { cr_chinese(cstr(text).as_ptr(), traditional) }.text().ok_or_else(|| io::Error::other("系统简繁转换失败"))
}
pub(crate) fn pdf_preview(file: &str, page: usize) -> io::Result<(Canvas, usize)> {
    let mut count = 0;
    let bytes = unsafe { cr_pdf(cstr(file).as_ptr(), page, &mut count) }
        .take()
        .ok_or_else(|| io::Error::other("PDF 已加密、损坏或无法读取"))?;
    Ok((Canvas::memory(&bytes, 1240)?, count))
}
pub(crate) fn ocr(pixels: &[u32], w: i32, h: i32) -> io::Result<Vec<u8>> {
    if w <= 0 || h <= 0 || w > 4096 || h > 4096 || pixels.len() != (w * h) as usize {
        return Err(io::Error::other("识别区域无效"));
    }
    unsafe { cr_ocr(pixels.as_ptr(), w, h) }.take().ok_or_else(|| io::Error::other("系统文字识别失败，请检查语言支持"))
}
pub(crate) fn recognize(
    paths: Vec<String>,
    tx: std::sync::mpsc::SyncSender<(String, Option<String>)>,
) -> io::Result<()> {
    for path in paths {
        let result = Canvas::load(&path, 4096)
            .and_then(|c| records::recognize_selection(c.pixels().to_vec(), c.w, c.h, false))
            .map(|r| r.text);
        if tx.send((path, result.ok())).is_err() {
            break;
        }
    }
    Ok(())
}
pub(crate) fn store_key(address: &str, mut value: String) -> io::Result<()> {
    let mut key = cstr(&value).into_bytes_with_nul();
    let ok = unsafe { cr_set_key(cstr(address).as_ptr(), key.as_ptr().cast()) };
    key.fill(0);
    unsafe { value.as_bytes_mut().fill(0) };
    if ok {
        Ok(())
    } else {
        Err(io::Error::other("无法访问 macOS 钥匙串"))
    }
}
pub(crate) fn translate(address: &str, url: &str, body: &[u8], stop: &AtomicUsize) -> io::Result<Vec<u8>> {
    let mut status = 0;
    let result = unsafe {
        cr_translate(cstr(address).as_ptr(), cstr(url).as_ptr(), body.as_ptr(), body.len(), stop, &mut status)
    }
    .take();
    result.ok_or_else(|| {
        io::Error::other(if status > 0 {
            format!("翻译服务返回 HTTP {status}，已停止")
        } else {
            "翻译已取消，或服务地址、密钥、证书、响应不符合要求".into()
        })
    })
}
