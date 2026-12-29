//! 大文件工具串行读取原图，在后台编码。每批使用全新目录，成功的副本和原件不会因取消而丢失。
use super::*;
use std::{
    collections::{HashMap, HashSet},
    io::{Read, Seek, Write},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
};
#[cfg(windows)]
use windows_sys::Win32::Security::Cryptography::*;

/// 每个文件预览只保留当前页的像素。格式化切换、翻页和视频定位都复用悬停解码队列。
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(super) struct FilePage {
    pub index: usize,
    pub pages: usize,
    pub json: bool,
    pub folded: bool,
    /// 视频使用十分之一秒为步长，不播放声音。
    pub video: bool,
}

/// 由 Windows PDF 引擎在工作线程中读取指定页面，使用内存流，绝不在原文件旁创建副本。
#[cfg(windows)]
fn pdf_preview(path: &str, index: usize) -> io::Result<(Canvas, usize)> {
    use windows::{
        core::HSTRING,
        Data::Pdf::{PdfDocument, PdfPageRenderOptions},
        Storage::{
            StorageFile,
            Streams::{DataReader, InMemoryRandomAccessStream},
        },
        Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
    };
    let run = || -> windows::core::Result<(Vec<u8>, usize)> {
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.replace('/', "\\")))?.join()?;
        let pdf = PdfDocument::LoadFromFileAsync(&file)?.join()?;
        let pages = pdf.PageCount()? as usize;
        let page = pdf.GetPage(index.min(pages.saturating_sub(1)) as u32)?;
        let size = page.Size()?;
        let config = PdfPageRenderOptions::new()?;
        let scale = (1024. / size.Width).min(1240. / size.Height);
        config.SetDestinationWidth((size.Width * scale).clamp(1., 1024.) as u32)?;
        config.SetDestinationHeight((size.Height * scale).clamp(1., 1240.) as u32)?;
        let out = InMemoryRandomAccessStream::new()?;
        page.RenderWithOptionsToStreamAsync(&out, &config)?.join()?;
        page.Close()?;
        let reader = DataReader::CreateDataReader(&out.GetInputStreamAt(0)?)?;
        let bytes = out.Size()?.min(12 * 1024 * 1024) as u32;
        let received = reader.LoadAsync(bytes)?.join()?;
        let mut data = vec![0u8; received as usize];
        reader.ReadBytes(&mut data)?;
        Ok((data, pages))
    };
    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map_err(|_| io::Error::other("系统无法初始化 PDF 预览"))?;
    let result = run();
    unsafe {
        RoUninitialize();
    }
    let (bytes, pages) = result.map_err(|_| io::Error::other("PDF 已加密、损坏或系统组件不可用"))?;
    Ok((Canvas::memory(&bytes, 1240)?, pages))
}

/// 按盘符、父目录、目标的顺序检查。先检查叶子可能已经穿过目录联接，触发远程或云端读取。
#[cfg(windows)]
pub(super) fn local_entry(path: &Path) -> io::Result<fs::Metadata> {
    use std::os::windows::fs::MetadataExt;
    let name = path.to_str().unwrap_or_default();
    if !path.is_absolute()
        || name.as_bytes().get(1) != Some(&b':')
        || name.get(2..).is_none_or(|v| v.contains(':'))
        || path.components().any(|v| matches!(v, std::path::Component::ParentDir))
    {
        return Err(io::Error::other("请使用普通本机路径"));
    }
    let root = wide(&format!("{}:\\", name.as_bytes()[0] as char));
    let drive = unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(root.as_ptr()) };
    if !matches!(drive, 2 | 3 | 6) {
        return Err(io::Error::other("请先将文件保存到本机"));
    }
    let mut meta = None;
    for part in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
        let info = fs::symlink_metadata(part)?;
        if info.file_attributes() & (0x1000 | 0x40000 | 0x400000) != 0 {
            return Err(io::Error::other("请先将云端文件下载到本机"));
        }
        if info.file_attributes() & 0x400 != 0 {
            return Err(io::Error::other("请使用本机普通路径，避开链接和联接"));
        }
        meta = Some(info);
    }
    meta.ok_or_else(|| io::Error::other("请使用普通本机路径"))
}

#[cfg(target_os = "macos")]
pub(crate) use crate::macos::{local_entry, pdf_preview};
/// 不解包、不执行、不请求网页。大文件、远程共享和联接只提示手动打开。
pub(super) fn file_preview(item: &Item, mut page: FilePage, dark: bool) -> io::Result<(Thumb, FilePage)> {
    let name = item.path();
    let path = Path::new(name);
    let mut table = Vec::<Vec<String>>::new();
    let mut picture = None;
    let mut body = Vec::new();
    let title;
    let mut kind = String::new();
    page.pages = 1;
    if let Item::Link(url) = item {
        title = model::website(url);
        kind.push_str("URL");
        body.push(format!("{}://{title}", url.split(':').next().unwrap_or_default()));
        body.push("本地网址预览 · 不访问网站，隐藏账号、路径与参数。".into());
    } else {
        let info = local_entry(path)?;
        title = path.file_name().and_then(|s| s.to_str()).unwrap_or("文件");
        let ext = path.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
        if info.is_dir() {
            kind.push_str("文件夹");
            for f in fs::read_dir(path)?.take(300) {
                let f = f?;
                body.push(format!(
                    "{}  {}",
                    if f.file_type()?.is_dir() { "▸" } else { "·" },
                    f.file_name().to_string_lossy()
                ));
            }
            body.sort();
            if body.len() == 300 {
                body.push("仅列出前 300 项".into())
            }
        } else if !info.is_file() {
            return Err(io::Error::other("请选择普通文件"));
        } else {
            kind = ext.to_uppercase();
            match ext.as_str() {
                "pdf" if info.len() <= 96 * 1024 * 1024 => {
                    let (frame, count) = pdf_preview(name, page.index)?;
                    picture = Some(frame);
                    page.pages = count;
                }
                "mp4" | "m4v" | "mov" | "avi" | "wmv" | "mkv" | "webm" => {
                    let frame = record::media::still(path, page.index.min(864000) as i64 * 1_000_000)?;
                    let mut c = Canvas::new(frame.w, frame.h)?;
                    c.data().copy_from_slice(&frame.pixels);
                    picture = Some(c);
                    page.pages = ((frame.duration + 999999) / 1_000_000).max(1) as usize;
                    page.video = true;
                }
                "zip" if info.len() <= 256 * 1024 * 1024 => {
                    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(fs::File::open(path)?))
                        .map_err(|_| io::Error::other("无法读取 ZIP 目录"))?;
                    for i in 0..zip.len().min(300) {
                        let f = zip.by_index_raw(i)?;
                        body.push(format!(
                            "{}   ·   {} KB",
                            f.name()?.chars().take(120).collect::<String>(),
                            f.size().div_ceil(1024)
                        ));
                    }
                    if zip.len() > 300 {
                        body.push(format!("显示前 300 项，共 {} 项", zip.len()))
                    }
                }
                "xlsx" | "xlsm" => table = tools::convert::sheet_preview(name)?,
                "xls" if info.len() <= 4_000_000 => {
                    use calamine::{Reader, Xls};
                    let mut book: Xls<_> =
                        calamine::open_workbook(path).map_err(|_| io::Error::other("无法读取 XLS 文件"))?;
                    let sheet = book
                        .worksheet_range_at(0)
                        .and_then(Result::ok)
                        .ok_or_else(|| io::Error::other("没有可用工作表"))?;
                    table = sheet
                        .rows()
                        .take(120)
                        .map(|r| r.iter().take(8).map(|v| v.to_string().chars().take(80).collect()).collect())
                        .collect();
                }
                "txt" | "md" | "markdown" | "json" | "log" | "rs" | "java" | "js" | "ts" | "html" | "xml" | "yml"
                | "yaml" | "sql" | "ini" | "toml" | "py" | "css" | "csv" | "tsv" => {
                    let text = tools::convert::decode_file(name, 0)?;
                    let raw = text.split_once("\n\n").map_or(text.as_str(), |(_, v)| v);
                    match ext.as_str() {
                        "csv" | "tsv" => {
                            let mut reader = csv::ReaderBuilder::new()
                                .has_headers(false)
                                .flexible(true)
                                .delimiter(if ext == "csv" { b',' } else { b'\t' })
                                .from_reader(raw.as_bytes());
                            for row in reader.records().take(120) {
                                table.push(row?.iter().take(8).map(|c| c.chars().take(80).collect()).collect())
                            }
                        }
                        "json" => {
                            let mut v: serde_json::Value = serde_json::from_str(raw)?;
                            page.json = true;
                            if page.folded {
                                let fold = |value: &mut serde_json::Value| {
                                    let label = match value {
                                        serde_json::Value::Object(m) => format!("{{…}}  {} 项", m.len()),
                                        serde_json::Value::Array(a) => format!("[…]  {} 项", a.len()),
                                        _ => return,
                                    };
                                    *value = serde_json::Value::String(label);
                                };
                                match &mut v {
                                    serde_json::Value::Object(m) => m.values_mut().for_each(fold),
                                    serde_json::Value::Array(a) => a.iter_mut().for_each(fold),
                                    _ => (),
                                }
                            }
                            // 深层大数组的缩进比源文件大得多。直接写入有上限的缓冲区，避免悬停耗尽内存。
                            let mut buffer = vec![0u8; (raw.len() * 16).clamp(64 * 1024, 8 * 1024 * 1024)];
                            let mut cursor = io::Cursor::new(&mut buffer[..]);
                            serde_json::to_writer_pretty(&mut cursor, &v)
                                .map_err(|_| io::Error::other("JSON 展开内容过长，请在工具箱打开"))?;
                            let written = cursor.position() as usize;
                            body = String::from_utf8_lossy(&buffer[..written])
                                .lines()
                                .take(1200)
                                .map(|line| line.chars().take(512).collect())
                                .collect()
                        }
                        _ => {
                            for line in raw.lines().take(1200) {
                                if body.len() >= 1200 {
                                    break;
                                }
                                let mut s = String::new();
                                let mut width = 0;
                                for ch in line.chars().take(4096) {
                                    width += if ch.is_ascii() { 1 } else { 2 };
                                    if width > 68 {
                                        body.push(std::mem::take(&mut s));
                                        width = if ch.is_ascii() { 1 } else { 2 };
                                    }
                                    s.push(ch)
                                }
                                body.push(s)
                            }
                        }
                    }
                }
                _ => {
                    body.push(format!("{} KB", info.len().div_ceil(1024)));
                    body.push("当前格式或文件大小不支持内容预览，可单击原挂件打开。".into());
                }
            }
        }
    }
    let img = if let Some(frame) = picture {
        frame
    } else {
        if table.is_empty() && body.is_empty() {
            body.push("没有可预览的内容".into())
        }
        let per = 12;
        page.pages = table.len().max(body.len()).div_ceil(per).max(1);
        let start = page.index.min(page.pages - 1) * per;
        let count = table.len().max(body.len()).saturating_sub(start).min(per);
        let mut c = Canvas::new(880, 118 + count.max(2) as i32 * 43)?;
        c.dark = dark;
        c.clear(WHITE);
        c.rounded(rect(19, 16, 112, 44), 10, paint::PALE);
        c.text(&kind, rect(20, 16, 110, 44), 18, paint::BLUE, true, true);
        c.literal(title, rect(148, 13, 704, 50), 24, INK, true, false);
        c.fill(rect(21, 74, 838, 2), paint::HAIR);
        if !table.is_empty() {
            let cols = table.iter().map(Vec::len).max().unwrap_or(1).clamp(1, 8) as i32;
            let w = 838 / cols;
            for (i, row) in table.iter().skip(start).take(per).enumerate() {
                for j in 0..cols {
                    let b = rect(20 + w * j, 87 + i as i32 * 43, w - 1, 42);
                    c.fill(
                        b,
                        if i + start == 0 {
                            0xffcee3ff
                        } else if i % 2 == 0 {
                            paint::PALE
                        } else {
                            WHITE
                        },
                    );
                    if let Some(value) = row.get(j as usize) {
                        c.literal(value, b.inset(6), 19, INK, start + i == 0, false);
                    }
                }
            }
        } else {
            for (i, line) in body.iter().skip(start).take(per).enumerate() {
                let y = 86 + i as i32 * 43;
                let head = line.starts_with('#') && (kind == "MD" || kind == "MARKDOWN");
                c.literal(&format!("{:02}", i + start + 1), rect(14, y, 58, 41), 17, paint::MUTED, false, true);
                c.literal(
                    line,
                    rect(78, y, 776, 41),
                    if head { 24 } else { 21 },
                    if head { paint::BLUE } else { INK },
                    head,
                    false,
                );
            }
        }
        c
    };
    page.index = page.index.min(page.pages.saturating_sub(1));
    Ok((
        Thumb {
            modified: None,
            path: name.into(),
            width: img.w,
            height: img.h,
            pixels: img.pixels().to_vec(),
            info: (img.w as u32, img.h as u32, 0, String::new()),
        },
        page,
    ))
}

/// 不让后台线程持有窗口指针。已经显示的预览只通过来源、原始尺寸和修改时间校验。
#[derive(Clone, Copy)]
pub(super) enum Photo {
    Copy,
    Queue(Option<(usize, usize)>, u64),
    Promote(usize, Act, (u32, u32, std::time::SystemTime), Option<(i32, i32)>),
    Pin(Option<(i32, i32)>),
    Read(Option<(u32, u32, std::time::SystemTime)>),
    Review,
    Edit,
}
pub(super) enum Task {
    Convert(&'static str, i32, u32),
    Rename(String),
    Stamp(editor::Stamp),
    Montage(bool),
    Pdf,
    Compare,
    Duplicates,
    Bundle(u64),
    RackCopy(Vec<String>),
    Scan(PathBuf, HashSet<String>, usize, bool),
    Archive(PathBuf, Box<State>),
    Restore(PathBuf),
    Repair,
    Photo(Photo, u32, u64, usize),
}
enum Output {
    Photo { pic: Thumb, png: Option<Vec<u8>>, mode: Photo, sequence: u32, scene: u64, group: usize },
    Directory(PathBuf),
    Compared(Box<[Thumb; 3]>),
    Duplicates(HashSet<String>, usize),
    Bundles(u64, Vec<Vec<String>>, usize),
    Disk(Box<storage::Disk>),
    Imported(Box<State>, PathBuf, Vec<PathBuf>),
    Relink(Vec<(String, String)>, usize),
}

pub(super) struct Job {
    label: &'static str,
    done: Arc<AtomicUsize>,
    total: usize,
    worker: std::thread::JoinHandle<io::Result<Output>>,
}
impl Job {
    pub(super) fn stop(&self) {
        self.done.store(usize::MAX, Ordering::Relaxed)
    }
    pub(super) fn finish(self) {
        self.stop();
        if let Ok(Ok(Output::Imported(_, dir, files))) = self.worker.join() {
            clean_stage(&dir, files, false)
        }
    }
}
fn check(done: &AtomicUsize) -> io::Result<()> {
    if done.load(Ordering::Relaxed) == usize::MAX {
        return Err(io::Error::new(io::ErrorKind::Interrupted, "操作已取消"));
    }
    Ok(())
}
fn advance(done: &AtomicUsize, n: usize) -> io::Result<()> {
    done.fetch_max(n, Ordering::Relaxed);
    check(done)
}

/// 按块求文件校验值，避免把大文件整体映射到内存。
#[cfg(windows)]
pub(super) fn checksum(path: &str, done: &AtomicUsize) -> io::Result<String> {
    let mut file = fs::File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("请指定普通文件"));
    }
    let mut hash = null_mut();
    if unsafe { BCryptCreateHash(BCRYPT_SHA256_ALG_HANDLE, &mut hash, null_mut(), 0, null(), 0, 0) } != 0 {
        return Err(io::Error::other("无法开始计算文件校验值"));
    }
    let result = (|| {
        let mut buffer = vec![0u8; 256 * 1024];
        loop {
            check(done)?;
            let size = file.read(&mut buffer)?;
            if size == 0 {
                break;
            }
            if unsafe { BCryptHashData(hash, buffer.as_ptr(), size as u32, 0) } != 0 {
                return Err(io::Error::other("文件摘要计算失败"));
            }
        }
        let mut value = [0u8; 32];
        if unsafe { BCryptFinishHash(hash, value.as_mut_ptr(), 32, 0) } != 0 {
            return Err(io::Error::other("无法读取文件校验值"));
        }
        Ok(value.iter().map(|b| format!("{b:02x}")).collect())
    })();
    unsafe {
        BCryptDestroyHash(hash);
    }
    result
}
#[cfg(target_os = "macos")]
pub(super) fn checksum(path: &str, done: &AtomicUsize) -> io::Result<String> {
    use sha2::{Digest, Sha256};
    let mut file = fs::File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("请指定普通文件"));
    }
    let mut hash = Sha256::new();
    let mut buf = vec![0; 262144];
    loop {
        check(done)?;
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    Ok(hash.finalize().iter().map(|v| format!("{v:02x}")).collect())
}

/// GIF 和多帧图按完整文件识别，避免只比较第一帧造成误选。其余格式核对解码后的尺寸和完整像素。
fn duplicates(paths: &[String], done: &AtomicUsize) -> io::Result<Output> {
    let mut seen = HashSet::new();
    let mut extra = HashSet::new();
    let mut skipped = 0;
    for (i, path) in paths.iter().enumerate() {
        advance(done, i)?;
        let ext = Path::new(path).extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
        let digest = if matches!(ext.as_str(), "gif" | "webp" | "tif" | "tiff" | "ico" | "png") {
            checksum(path, done).map(|v| (0, 0, v))
        } else {
            Canvas::load_size(path, 32768, 32_000_000).and_then(|(pic, w, h)| {
                let pixels = pic.pixels();
                // 像素切片在摘要计算期间只读，生命周期与当前画布一致。
                let bytes =
                    unsafe { std::slice::from_raw_parts(pixels.as_ptr().cast::<u8>(), std::mem::size_of_val(pixels)) };
                Ok((w, h, update::digest(bytes)?))
            })
        };
        match digest {
            Ok(key) => {
                if !seen.insert(key) {
                    extra.insert(path.clone());
                }
            }
            Err(_) => skipped += 1,
        }
    }
    check(done)?;
    Ok(Output::Duplicates(extra, skipped))
}

/// 每根杆最多 50 个挂件。只与组首比较，避免相似关系链把首尾差异大的画面叠到一起。
fn similar_groups(paths: &[String], done: &AtomicUsize) -> io::Result<(Vec<Vec<String>>, usize)> {
    let mut groups = Vec::<Vec<String>>::new();
    let mut samples = Vec::<(u64, u32, u32)>::new();
    let mut skipped = 0;
    for (i, path) in paths.iter().enumerate() {
        advance(done, i)?;
        let Ok(sample) = storage::pixels(path) else {
            skipped += 1;
            continue;
        };
        if let Some(pos) = samples.iter().position(|&(hash, aspect, light)| {
            (hash ^ sample.0).count_ones() <= 4 && aspect.abs_diff(sample.1) < 5 && light.abs_diff(sample.2) < 12
        }) {
            groups[pos].push(path.clone())
        } else {
            samples.push(sample);
            groups.push(vec![path.clone()]);
        }
    }
    groups.retain(|g| g.len() > 1);
    Ok((groups, skipped))
}

fn render_sheet(paths: &[String], vertical: bool, done: &AtomicUsize) -> io::Result<Canvas> {
    let mut sizes = Vec::new();
    let (mut width, mut height) = (0, 0);
    for p in paths {
        check(done)?;
        let (_, w, h) = Canvas::load_size(p, 1, 32_000_000)?;
        let (w, h) = (w as i32, h as i32);
        if vertical {
            width = width.max(w);
            height += h
        } else {
            width += w;
            height = height.max(h)
        }
        if width > 32768 || height > 32768 || i64::from(width) * i64::from(height) > 40_000_000 {
            return Err(io::Error::other("拼接后太大，请减少张数或先缩小长边"));
        }
        sizes.push((w, h));
    }
    let mut out = Canvas::new(width, height)?;
    out.clear(WHITE);
    let mut cursor = 0;
    for (i, (p, (w, h))) in paths.iter().zip(sizes).enumerate() {
        advance(done, i)?;
        let (img, _, _) = Canvas::load_size(p, 32768, 32_000_000)?;
        if (img.w, img.h) != (w, h) {
            return Err(io::Error::other("原件尺寸已改变，请重新选择"));
        }
        if vertical {
            out.overlay(&img, (width - w) / 2, cursor);
            cursor += h
        } else {
            out.overlay(&img, cursor, (height - h) / 2);
            cursor += w
        }
    }
    check(done)?;
    Ok(out)
}

/// PDF 每页只持有一张照片。交叉引用偏移来自文件实际位置，失败时仅清理本次新建的中间文件。
pub(super) fn pdf(dir: &Path, paths: &[String], done: &AtomicUsize) -> io::Result<()> {
    let tmp = dir.join("合并.pdf.part");
    let mut out = fs::File::create_new(&tmp)?;
    let mut offsets = vec![0];
    let result = (|| {
        out.write_all(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n")?;
        offsets.push(out.stream_position()?);
        writeln!(out, "1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj")?;
        offsets.push(out.stream_position()?);
        write!(out, "2 0 obj << /Type /Pages /Count {} /Kids [", paths.len())?;
        for i in 0..paths.len() {
            write!(out, "{} 0 R ", 3 + 3 * i)?
        }
        writeln!(out, "] >> endobj")?;
        for (i, p) in paths.iter().enumerate() {
            advance(done, i)?;
            let (pic, _, _) = Canvas::load_size(p, 8192, 40_000_000)?;
            let (w, h) = (pic.w, pic.h);
            let image = dir.join(format!(".page-{}-{i}.jpg", std::process::id()));
            if image.exists() {
                return Err(io::Error::other("PDF 页面暂存路径冲突"));
            }
            pic.save_quality(&image, Some(p), 92)?;
            drop(pic);
            let result = (|| {
                let page = i * 3 + 3;
                let scale = (840. / f64::from(w.max(h))).min(0.75);
                let (pw, ph) = ((f64::from(w) * scale).max(1.), (f64::from(h) * scale).max(1.));
                offsets.push(out.stream_position()?);
                writeln!(out,"{page} 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw:.3} {ph:.3}] /Resources << /XObject << /Im {} 0 R >> >> /Contents {} 0 R >> endobj",page+1,page+2)?;
                offsets.push(out.stream_position()?);
                let mut data = fs::File::open(&image)?;
                let n = data.metadata()?.len();
                writeln!(out,"{} 0 obj << /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {n} >>\nstream",page+1)?;
                if io::copy(&mut data, &mut out)? != n {
                    return Err(io::Error::other("PDF 页面写入不完整"));
                }
                writeln!(out, "\nendstream\nendobj")?;
                let draw = format!("q {pw:.3} 0 0 {ph:.3} 0 0 cm /Im Do Q\n");
                offsets.push(out.stream_position()?);
                writeln!(out, "{} 0 obj << /Length {} >>\nstream\n{draw}endstream\nendobj", page + 2, draw.len())?;
                Ok(())
            })();
            fs::remove_file(image)?;
            result?;
        }
        let xref = out.stream_position()?;
        let count = offsets.len();
        writeln!(out, "xref\n0 {count}\n0000000000 65535 f ")?;
        for &n in &offsets[1..] {
            if n >= 10_000_000_000 {
                return Err(io::Error::other("PDF 文件过大，请分批导出"));
            }
            writeln!(out, "{n:010} 00000 n ")?;
        }
        writeln!(out, "trailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF")?;
        check(done)?;
        out.sync_all()?;
        drop(out);
        fs::rename(&tmp, dir.join("合并.pdf"))
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

fn run(task: Task, paths: Vec<String>, dir: Option<PathBuf>, done: &AtomicUsize) -> io::Result<Output> {
    let directory = || dir.as_deref().ok_or_else(|| io::Error::other("请选择资料目录"));
    match task {
        Task::Scan(root, refs, mode, similar) => {
            return storage::scan(&root, &refs, mode, similar, done).map(|d| Output::Disk(Box::new(d)))
        }
        Task::Archive(root, state) => return export_archive(&root, directory()?, &state, done),
        Task::Restore(root) => return stage_archive(directory()?, &root, done),
        Task::Repair => return relinks(directory()?, paths, done),
        Task::Bundle(scene) => {
            let (groups, skipped) = similar_groups(&paths, done)?;
            return Ok(Output::Bundles(scene, groups, skipped));
        }
        Task::RackCopy(notes) => {
            check(done)?;
            let dest = directory()?.join(format!("挂架副本-{}", now()));
            fs::create_dir(&dest)?;
            let result = (|| -> io::Result<()> {
                if !paths.is_empty() {
                    let files = paths.iter().map(String::as_str).collect::<Vec<_>>();
                    crate::tools::batch::collection::run(113, 0, &files, "", Some(&dest), done)?;
                }
                if !notes.is_empty() {
                    let mut sub = dest.join("文字与链接");
                    for n in 2..=paths.len() + 1 {
                        if !sub.try_exists()? {
                            break;
                        }
                        sub = dest.join(format!("文字与链接-{n}"));
                    }
                    fs::create_dir(&sub)?;
                    for (i, text) in notes.iter().enumerate() {
                        advance(done, paths.len() + i)?;
                        let mut f = fs::File::create_new(sub.join(format!("{:03}.txt", i + 1)))?;
                        f.write_all(text.as_bytes())?;
                        f.sync_all()?;
                    }
                }
                Ok(())
            })();
            if let Err(e) = result {
                let _ = fs::remove_dir(&dest);
                return Err(e);
            }
            return Ok(Output::Directory(dest));
        }
        _ => {}
    }
    if paths.is_empty() {
        return Err(io::Error::other("请先选择图片"));
    }
    match task {
        Task::Photo(mode, sequence, scene, group) => {
            let path = paths.into_iter().next().unwrap();
            let info = fs::metadata(&path)?;
            let modified = info.modified().ok();
            let image = Canvas::load_size(
                &path,
                32768,
                if matches!(mode, Photo::Pin(_) | Photo::Read(_) | Photo::Promote(..)) {
                    24_000_000
                } else {
                    80_000_000
                },
            )?
            .0;
            check(done)?;
            if let Photo::Read(Some((w, h, stamp))) | Photo::Promote(_, _, (w, h, stamp), _) = mode {
                if modified != Some(stamp) || (w, h) != (image.w as u32, image.h as u32) {
                    return Err(io::Error::other("预览原件已更改，请重新选择"));
                }
            }
            let png = if matches!(mode, Photo::Copy | Photo::Queue(..) | Photo::Promote(_, Act::Copy, _, _)) {
                image.png().ok()
            } else {
                None
            };
            check(done)?;
            let pic = Thumb {
                width: image.w,
                height: image.h,
                path,
                modified,
                info: (image.w as u32, image.h as u32, info.len(), String::new()),
                pixels: image.pixels().into(),
            };
            return Ok(Output::Photo { pic, png, mode, sequence, scene, group });
        }
        Task::Compare => return compare(&paths, done),
        Task::Duplicates => return duplicates(&paths, done),
        _ => {}
    }
    let dest = dir.ok_or_else(|| io::Error::other("请选择保存位置"))?.join(format!("晾衣架-{}", now()));
    fs::create_dir(&dest)?;
    let result = (|| {
        match task {
            Task::Pdf => pdf(&dest, &paths, done)?,
            Task::Montage(v) => render_sheet(&paths, v, done)?.save_copy(&dest.join("拼图.png"), None)?,
            _ => {
                for (i, path) in paths.iter().enumerate() {
                    advance(done, i)?;
                    let source = Path::new(path);
                    if let Task::Stamp(ref stamp) = task {
                        let mut image = Canvas::load_size(path, 32768, 40_000_000)?.0;
                        stamp.apply(&mut image)?;
                        check(done)?;
                        image.save_copy(&dest.join(format!("批注-{:03}.png", i + 1)), Some(path))?
                    } else if let Task::Rename(ref name) = task {
                        let ext = source
                            .extension()
                            .and_then(|s| s.to_str())
                            .filter(|s| s.len() < 10 && s.chars().all(|c| c.is_ascii_alphanumeric()))
                            .ok_or_else(|| io::Error::other("源文件扩展名无效"))?;
                        let out = dest.join(format!("{name}-{:03}.{ext}", i + 1));
                        let mut file = fs::File::create_new(&out)?;
                        let original = fs::File::open(source)?;
                        let n = original.metadata()?.len();
                        let copy = io::copy(&mut &original, &mut file).and_then(|bytes| {
                            if bytes == n {
                                file.sync_all()
                            } else {
                                Err(io::Error::other("读取原件不完整"))
                            }
                        });
                        drop(file);
                        if copy.is_err() {
                            let _ = fs::remove_file(out);
                        }
                        copy?;
                    } else if let Task::Convert(ext, limit, quality) = task {
                        let stem = source
                            .file_stem()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .chars()
                            .take(70)
                            .collect::<String>();
                        let out = dest.join(format!("{:03}-{stem}.{ext}", i + 1));
                        let (pic, _, _) = Canvas::load_size(path, limit, 40_000_000)?;
                        check(done)?;
                        pic.save_quality(&out, Some(path), quality)?;
                    }
                }
            }
        }
        Ok(())
    })();
    if let Err(e) = result {
        // remove_dir 只会移除空目录，不会影响成功导出的文件。
        let _ = fs::remove_dir(dest);
        return Err(e);
    }
    Ok(Output::Directory(dest))
}

/// 对比图与差异层只在当前篮子会话内保留。两张图都对齐到同一像素原点，尺寸不同的空白也标红。
fn compare(paths: &[String], done: &AtomicUsize) -> io::Result<Output> {
    if paths.len() != 2 {
        return Err(io::Error::other("请选择两张图片"));
    }
    let mut left = decode_image(paths[0].clone(), 2560)?;
    advance(done, 1)?;
    let mut right = decode_image(paths[1].clone(), 2560)?;
    // 两张图按同一个原始像素比例缩放。单独缩至上限会把 2 倍尺寸的同图当作完全一致。
    let longest = left.info.0.max(left.info.1).max(right.info.0).max(right.info.1);
    if longest > 2560 {
        for thumb in [&mut left, &mut right] {
            let side = thumb.info.0.max(thumb.info.1);
            let limit = ((side * 2560 + longest / 2) / longest).max(1) as i32;
            if limit < thumb.width.max(thumb.height) {
                let pic = Canvas::thumbnail(
                    &thumb.pixels,
                    thumb.width as usize,
                    rect(0, 0, thumb.width, thumb.height),
                    rect(0, 0, limit, limit),
                )?;
                thumb.width = pic.w;
                thumb.height = pic.h;
                thumb.pixels = pic.pixels().to_vec();
            }
        }
    }
    let (w, h) = (left.width.max(right.width), left.height.max(right.height));
    let mut diff = Thumb {
        path: String::new(),
        width: w,
        height: h,
        pixels: vec![0; (w * h) as usize],
        modified: None,
        info: Default::default(),
    };
    for y in 0..h {
        check(done)?;
        for x in 0..w {
            let get = |a: &Thumb| (x < a.width && y < a.height).then(|| a.pixels[(y * a.width + x) as usize]);
            let (a, b) = (get(&left), get(&right));
            let color = match (a, b) {
                (Some(p), Some(q)) if p == q => {
                    let l = ((p >> 16 & 255) * 3 + (p >> 8 & 255) * 6 + (p & 255)) / 10;
                    0xff000000 | (((l + 480) / 3) * 0x010101)
                }
                (None, None) => 0xfff3f6fb,
                _ => {
                    diff.info.2 += 1;
                    0xfff33e5e
                }
            };
            diff.pixels[(y * w + x) as usize] = color;
        }
    }
    Ok(Output::Compared(Box::new([left, right, diff])))
}

pub(super) struct Compare {
    pics: [Canvas; 3],
    dimensions: [(u32, u32); 2],
    difference: f64,
    changes: Option<Area>,
    reduced: bool,
    mode: usize,
    split: f32,
    zoom: f32,
    dx: f32,
    dy: f32,
}
const VIEW: Area = Area { x: 205, y: 141, w: 585, h: 342 };
impl Compare {
    fn new(rows: [Thumb; 3]) -> io::Result<Self> {
        let [a, b, d] = rows;
        let reduced = a.width as u32 != a.info.0
            || a.height as u32 != a.info.1
            || b.width as u32 != b.info.0
            || b.height as u32 != b.info.1;
        let dimensions = [(a.info.0, a.info.1), (b.info.0, b.info.1)];
        let valid = a.width * a.height + b.width * b.height - a.width.min(b.width) * a.height.min(b.height);
        let difference = d.info.2 as f64 * 100. / f64::from(valid.max(1));
        let mut bounds = (d.width, d.height, -1, -1);
        // 差异层只有红色表示变化。定位所需边界只在首次载入时求一次。
        for (y, row) in d.pixels.chunks_exact(d.width as usize).enumerate() {
            if let Some(first) = row.iter().position(|p| *p == 0xfff33e5e) {
                let last = row.iter().rposition(|p| *p == 0xfff33e5e).unwrap_or(first);
                bounds = (bounds.0.min(first as i32), bounds.1.min(y as i32), bounds.2.max(last as i32), y as i32)
            }
        }
        let (x, y, right, bottom) = bounds;
        let changes = (right >= x).then(|| rect(x, y, right - x + 1, bottom - y + 1));
        let canvas = |thumb: Thumb| -> io::Result<Canvas> {
            let mut c = Canvas::new(thumb.width, thumb.height)?;
            c.data().copy_from_slice(&thumb.pixels);
            Ok(c)
        };
        Ok(Self {
            pics: [canvas(a)?, canvas(b)?, canvas(d)?],
            mode: 0,
            split: 0.5,
            zoom: 1.,
            dx: 0.,
            dy: 0.,
            dimensions,
            difference,
            changes,
            reduced,
        })
    }
    fn views(&self, r: Area) -> [Area; 2] {
        let mut left = r;
        let mut right = r;
        match self.mode {
            0 => {
                left.w = (r.w - 6) / 2;
                right.w = left.w;
                right.x = r.x + r.w - left.w;
            }
            1 => {
                left.h = (r.h - 6) / 2;
                right.h = left.h;
                right.y = r.y + r.h - left.h;
            }
            _ => {}
        }
        [left, right]
    }
    fn draw(&self, c: &mut Canvas, r: Area) {
        c.fill(r, 0xffdce5ee);
        let mid = r.x + (r.w as f32 * self.split) as i32;
        for (i, view) in self.views(r).into_iter().enumerate() {
            if i == 1 && self.mode == 3 {
                break;
            }
            let mut crop = view;
            if self.mode == 2 {
                if i == 0 {
                    crop.w = mid - r.x
                } else {
                    crop.w = r.x + r.w - mid;
                    crop.x = mid
                }
            }
            c.fill(crop, WHITE);
            let pic = &self.pics[if self.mode == 3 { 2 } else { i }];
            let bound = &self.pics[2];
            let k = (view.w as f32 / bound.w as f32).min(view.h as f32 / bound.h as f32) * self.zoom;
            let w = bound.w as f32 * k;
            let h = bound.h as f32 * k;
            let dx = (self.dx * w).clamp(-(w - view.w as f32).max(0.) / 2., (w - view.w as f32).max(0.) / 2.);
            let dy = (self.dy * h).clamp(-(h - view.h as f32).max(0.) / 2., (h - view.h as f32).max(0.) / 2.);
            let dst = rect(
                view.x + ((view.w as f32 - w) * 0.5 + dx).round() as i32,
                view.y + ((view.h as f32 - h) * 0.5 + dy).round() as i32,
                ((pic.w as f32 * k).round() as i32).max(1),
                ((pic.h as f32 * k).round() as i32).max(1),
            );
            c.clipped(pic, dst, crop);
        }
        if self.mode == 2 {
            c.fill(rect(mid - 1, r.y, 3, r.h), paint::BLUE);
            c.rounded(rect(mid - 9, r.y + r.h / 2 - 15, 18, 30), 8, paint::BLUE);
            for x in [-3, 2] {
                c.fill(rect(mid + x, r.y + r.h / 2 - 6, 2, 12), WHITE)
            }
        }
    }
    fn locate_changes(&mut self) -> bool {
        let Some(area) = self.changes else { return false };
        let img = &self.pics[2];
        let k = (VIEW.w as f32 / img.w as f32).min(VIEW.h as f32 / img.h as f32);
        self.mode = 3;
        self.zoom = ((VIEW.w as f32 / area.w as f32).min(VIEW.h as f32 / area.h as f32) * 0.82 / k).clamp(1., 12.);
        self.dx = 0.5 - (2 * area.x + area.w) as f32 / (2 * img.w) as f32;
        self.dy = 0.5 - (2 * area.y + area.h) as f32 / (2 * img.h) as f32;
        true
    }
    fn zoom_by(&mut self, scale: f32) {
        self.zoom = (self.zoom * scale).clamp(1., 12.);
        if self.zoom <= 1. {
            self.dx = 0.;
            self.dy = 0.;
        }
    }
}

impl Ui {
    pub(super) fn compare_panel(&mut self, c: &mut Canvas) {
        let Some(view) = &self.comparison else { return };
        let mut btn = |a, r, t: &str, on| desk::button(c, &mut self.hits, a, r, t, on, self.hot);
        btn(Act::Compare(8), rect(406, 28, 96, 35), "返回篮子", false);
        btn(Act::Compare(9), rect(511, 28, 106, 35), "交换 A/B", false);
        btn(Act::Compare(7), rect(628, 28, 122, 35), "导出视图", true);
        for (i, title) in ["左右", "上下", "滑动", "差异"].into_iter().enumerate() {
            btn(Act::Compare(i), rect(205 + i as i32 * 82, 96, 74, 33), title, view.mode == i)
        }
        btn(Act::Compare(12), rect(532, 96, 58, 33), "定位", false);
        btn(Act::Compare(4), rect(596, 96, 45, 33), "−", false);
        btn(Act::Compare(5), rect(648, 96, 89, 33), &format!("{:.0}%", view.zoom * 100.), false);
        btn(Act::Compare(6), rect(744, 96, 45, 33), "+", false);
        view.draw(c, VIEW);
        let [(aw, ah), (bw, bh)] = view.dimensions;
        let reduced = if view.reduced {
            if lang::english() {
                " · scaled preview"
            } else {
                " · 缩小预览"
            }
        } else {
            ""
        };
        let label = if lang::english() { "Diff" } else { "差异" };
        c.text(
            &format!("A {aw} × {ah}   B {bw} × {bh}   {label} {:.2}%{reduced}", view.difference),
            rect(205, 488, 583, 25),
            13,
            INK,
            true,
            false,
        );
        c.text(
            if view.mode == 2 {
                "拖动蓝线切换对照，拖动图片同步平移，滚轮缩放。"
            } else {
                "滚轮同步缩放，拖动平移，点比例复位。红色表示差异。"
            },
            rect(205, 516, 580, 22),
            12,
            paint::MUTED,
            false,
            false,
        );
        self.hits.push((VIEW, Act::Compare(10)));
    }
}

impl App {
    pub(super) fn compare_action(&mut self, k: usize) -> io::Result<()> {
        let Some(v) = &mut self.ui.comparison else { return Ok(()) };
        match k {
            0..=3 => v.mode = k,
            4 => v.zoom_by(0.8),
            5 => {
                v.zoom_by(0.);
                v.split = 0.5;
            }
            6 => v.zoom_by(1.25),
            12 => {
                if !v.locate_changes() {
                    self.flash("当前对比清晰度下没有发现差异");
                    return Ok(());
                }
            }
            7 => {
                let Some(path) = choose(true, "png") else { return Ok(()) };
                let p = Path::new(&path);
                if p.try_exists()? || self.s.images.iter().any(|it| it.eq_ignore_ascii_case(&path)) {
                    return Err(io::Error::other("导出请使用新的文件名"));
                }
                let mut out = Canvas::new(VIEW.w * 3, VIEW.h * 3)?;
                out.clear(WHITE);
                v.draw(&mut out, rect(0, 0, VIEW.w * 3, VIEW.h * 3));
                out.save_copy(p, None)?;
                self.flash("已导出当前对比视图");
            }
            8 => {
                self.ui.comparison = None;
                self.ui.hot = Act::None;
                self.down = None;
                release_mouse();
            }
            9 => {
                v.pics.swap(0, 1);
                v.dimensions.swap(0, 1);
            }
            _ => return Ok(()),
        }
        self.paint()
    }
    pub(super) fn compare_pointer(&mut self, m: &MSG, x: i32, y: i32) -> io::Result<bool> {
        let Some(view) = &mut self.ui.comparison else { return Ok(false) };
        let r = VIEW.shifted(if self.s.folded { -desk::SIDEBAR_FOLD } else { 0 }, 0);
        match (m.message, self.down) {
            (WM_MOUSEWHEEL, _) => view.zoom_by(if (m.wParam >> 16) as i16 > 0 { 1.25 } else { 0.8 }),
            (WM_LBUTTONDOWN, _) if r.hit(x, y) => {
                let divider = view.mode == 2 && ((x - r.x) as f32 - r.w as f32 * view.split).abs() < 18.;
                self.down = Some((Act::Compare(if divider { 11 } else { 10 }), x, y, Instant::now()));
                unsafe {
                    SetCapture(self.h);
                }
            }
            (WM_MOUSEMOVE, Some((a @ Act::Compare(k @ 10..=11), sx, sy, when))) => {
                if k == 11 {
                    view.split = ((x - r.x) as f32 / r.w as f32).clamp(0.02, 0.98)
                } else if view.zoom > 1. {
                    let area = view.views(r)[0];
                    let pic = &view.pics[2];
                    let scale = (area.w as f32 / pic.w as f32).min(area.h as f32 / pic.h as f32) * view.zoom;
                    let offset = |n: f32, d: i32, dim: i32, len: i32| {
                        let f = dim as f32 * scale;
                        let limit = ((f - len as f32) / f * 0.5).max(0.);
                        (n + d as f32 / f).clamp(-limit, limit)
                    };
                    view.dx = offset(view.dx, x - sx, pic.w, area.w);
                    view.dy = offset(view.dy, y - sy, pic.h, area.h);
                }
                self.down = Some((a, x, y, when));
            }
            (WM_LBUTTONUP, Some((Act::Compare(10..=11), ..))) => {
                self.down = None;
                release_mouse();
            }
            _ => return Ok(false),
        }
        self.paint()?;
        Ok(true)
    }
}

impl App {
    /// 大图只在后台解码，复制额外准备 PNG。明确落点时按当时所在的显示器定位，不跟随之后的指针。
    pub(super) fn request_photo(&mut self, path: &str, pin: bool, point: Option<(i32, i32)>) -> io::Result<()> {
        self.load_photo(path, if pin { Photo::Pin(point) } else { Photo::Copy })
    }
    pub(super) fn load_photo(&mut self, path: &str, mode: Photo) -> io::Result<()> {
        if self.file_job.is_some() {
            self.flash("正在处理上一张图片，请稍后再试");
            return Ok(());
        }
        let seq = unsafe { GetClipboardSequenceNumber() };
        self.start_files(vec![path.to_owned()], Task::Photo(mode, seq, self.s.rack().id, self.group))
    }

    pub(super) fn place_last_pin(&mut self, px: i32, py: i32) {
        if let Some(pin) = self.pins.last() {
            let b = pos(pin.hwnd);
            let work = screen(px, py, true).0;
            move_to(
                pin.hwnd,
                (px - b.w / 2).clamp(work.x, (work.x + work.w - b.w).max(work.x)),
                (py - b.h / 2).clamp(work.y, (work.y + work.h - b.h).max(work.y)),
            );
            self.dirty_pins()
        }
    }

    /// 只保留一条工作线程，进度与取消共享一个计数。切换页面时放弃尚未展示的私密内容。
    pub(super) fn start_files(&mut self, paths: Vec<String>, task: Task) -> io::Result<()> {
        if self.file_job.is_some() {
            self.flash("当前文件任务尚未结束");
            return Ok(());
        }
        let total = match &task {
            Task::Archive(_, s) => s.images.len().max(1),
            Task::RackCopy(notes) => paths.len() + notes.len(),
            Task::Restore(_) | Task::Scan(..) => 1,
            _ => paths.len(),
        };
        if total == 0 {
            self.flash("请先在篮子中勾选图片");
            return Ok(());
        }
        let dir = match task {
            Task::Duplicates | Task::Compare | Task::Photo(..) | Task::Scan(..) | Task::Bundle(..) => None,
            _ => {
                let Some(dir) = select_directory("选择输出或资料目录") else { return Ok(()) };
                Some(PathBuf::from(dir))
            }
        };
        if matches!(task, Task::Stamp(..)) {
            // 选择输出位置之后才离开编辑器；取消选择仍可接着编辑。
            self.open(Page::Images)?;
        }
        let label = match &task {
            Task::Convert(..) => "转换图片",
            Task::Rename(_) => "批量改名",
            Task::Stamp(_) => "批量标注",
            Task::Montage(_) => "拼接图片",
            Task::Pdf => "生成 PDF",
            Task::Archive(..) => "创建迁移包",
            Task::RackCopy(_) => "导出挂件",
            _ => "生成副本",
        };
        let quick = matches!(task, Task::Photo(..) | Task::Scan(..));
        if !matches!(task, Task::Photo(Photo::Promote(..), ..)) {
            self.stop_hover()
        }
        let done = Arc::new(AtomicUsize::new(0));
        let counter = done.clone();
        let worker =
            std::thread::Builder::new().name("image-export".into()).spawn(move || run(task, paths, dir, &counter))?;
        self.file_job = Some(Job { done, total, worker, label });
        if !quick {
            self.ui.file_progress = Some((0, total));
        }
        self.timer(FILE_RESULT, if quick { 20 } else { 100 });
        records::log(&self.root, &format!("启动文件任务 数量={total}"));
        self.paint()
    }

    pub(super) fn poll_files(&mut self) -> io::Result<()> {
        let Some(job) = &self.file_job else { return Ok(()) };
        if !job.worker.is_finished() {
            let p = job.done.load(Ordering::Relaxed);
            if self.ui.file_progress.is_some() && p <= job.total && self.ui.file_progress != Some((p, job.total)) {
                self.ui.file_progress = Some((p, job.total));
                self.paint()?;
            }
            return Ok(());
        }
        if self.down.is_some() {
            return Ok(());
        }
        self.timer(FILE_RESULT, 0);
        let job = self.file_job.take().unwrap();
        self.ui.file_progress = None;
        self.ui.disk.scanning = false;
        self.paint()?;
        let result = job.worker.join().map_err(|_| io::Error::other("文件处理意外中断"))?;
        let stopped = check(&job.done).is_err();
        records::log(&self.root, &format!("文件处理结束 数量={} 取消={stopped} 成功={}", job.total, result.is_ok()));
        if stopped {
            if let Ok(Output::Imported(_, dir, files)) = result {
                clean_stage(&dir, files, false)
            }
            return Ok(());
        }
        match result? {
            Output::Disk(disk) => {
                if self.ui.page == Page::Storage {
                    self.ui.disk = *disk;
                    self.paint()?
                }
            }
            Output::Relink(pairs, n) => return self.apply_relinks(pairs, n),
            Output::Imported(state, dir, files) => {
                let result = self.apply_import(*state, &dir);
                clean_stage(&dir, files, matches!(result, Ok(true)));
                if result? {
                    self.open(Page::Scenes)?
                }
            }
            Output::Photo { pic, png, mode, sequence, scene, group } => {
                if self.captured || self.s.presenting || self.s.rack().id != scene || self.group != group {
                    return Ok(());
                }
                let meta = fs::metadata(&pic.path)?;
                if pic.modified != meta.modified().ok() || pic.info.2 != meta.len() {
                    self.flash("来源图片已变化，请重试");
                    return Ok(());
                }
                if matches!(mode, Photo::Copy | Photo::Queue(..) | Photo::Promote(_, Act::Copy, _, _))
                    && unsafe { GetClipboardSequenceNumber() } != sequence
                {
                    self.flash("剪贴板已有新内容，已取消复制");
                    return Ok(());
                }
                let mut image = Canvas::new(pic.width, pic.height)?;
                image.data().copy_from_slice(&pic.pixels);
                let item = Item::Image(pic.path);
                drop(pic.pixels);
                if let Photo::Promote(hwnd, action, expected, point) = mode {
                    let Some(i) = self.pins.iter().position(|p| {
                        p.hwnd as usize == hwnd
                            && p.preview
                            && p.item.as_ref() == Some(&item)
                            && p.pending_size == Some(expected)
                    }) else {
                        return Ok(());
                    };
                    self.pin_capacity(&image, self.pins[i].group, Some(self.pins[i].hwnd), false)?;
                    let pin = &mut self.pins[i];
                    pin.promote(image);
                    pin.draw(false)?;
                    if action == Act::Copy {
                        let ok = copy_ready(self.h, &pin.img, None, png.as_deref(), sequence);
                        self.notice_copy(ok, true);
                        if ok {
                            self.used(&item)?
                        }
                    } else {
                        if let Some((x, y)) = point.filter(|_| action == Act::PinColor) {
                            pin.sample = pin.img.pixels().get((y * pin.img.w + x) as usize).copied()
                        }
                        self.pin_action(i, action)?
                    }
                } else if let Photo::Queue(target, version) = mode {
                    if version != self.paste_version || self.paste_queue.front() != Some(&item) {
                        return Ok(());
                    }
                    if copy_ready(self.h, &image, Some(item.path()), png.as_deref(), sequence) {
                        self.advance_queue(target.map(|(window, field)| (window as HWND, field as HWND)))
                    } else {
                        self.notice_copy(false, true)
                    }
                } else if let Photo::Pin(point) = mode {
                    self.pin(image, None, Some(item.clone()), false)?;
                    if let Some((x, y)) = point {
                        self.place_last_pin(x, y)
                    }
                    self.used(&item)?;
                } else if matches!(mode, Photo::Read(_)) {
                    self.pin(image, None, Some(item.clone()), true)?;
                    if let Some(p) = self.pins.last_mut() {
                        p.fixed();
                        p.draw(false)?
                    }
                    self.dirty_pins();
                    self.used(&item)?;
                } else if matches!(mode, Photo::Edit | Photo::Review) {
                    self.edit(image, true)?;
                    self.edit_file = Some(item.path().to_owned());
                    self.ed.as_mut().unwrap().file_mode = true;
                    self.paint()?;
                    if matches!(mode, Photo::Review) {
                        // 沿用编辑器的本机 OCR、逐行确认和导出副本，原始截图保持不变。
                        self.edit_action(Act::Review)?
                    }
                } else {
                    let ok = copy_ready(self.h, &image, Some(item.path()), png.as_deref(), sequence);
                    if ok {
                        self.notified = unsafe { GetClipboardSequenceNumber() };
                        self.used(&item)?
                    }
                    self.notice_copy(ok, true)
                }
            }
            Output::Directory(path) => {
                self.log_activity(format!("{} · {} 项", job.label, job.total), Some(path.clone()));
                if !shell(&path.to_string_lossy(), None) {
                    self.flash("已生成副本，请到所选目录查看")
                }
            }
            Output::Compared(data) => {
                self.stop_hover();
                self.ui.comparison = Some(Compare::new(*data)?);
                self.ui.hot = Act::None;
                self.paint()?;
            }
            Output::Bundles(scene, groups, skipped) => {
                if self.ui.page != Page::Rack || self.s.rack().id != scene {
                    return Ok(());
                }
                let old = self.s.clone();
                let rack = self.s.rack_mut();
                let mut count = 0;
                for group in groups {
                    let members = group.into_iter().map(Item::Image).collect::<Vec<_>>();
                    let Some((row, _)) = rack.locate(&members[0]) else { continue };
                    if members.iter().all(|item| {
                        rack.rods[row].items.contains(item)
                            && !rack.locked.contains(item)
                            && !rack.bundles.iter().any(|g| g.contains(item))
                    }) {
                        rack.bundles.push(members);
                        count += 1;
                    }
                }
                if count != 0 {
                    self.remember(old);
                    self.ui.hot = Act::None;
                    self.ui.hovered = None;
                    self.ui.rack_selection.clear();
                    self.stop_hover();
                    self.change()?;
                }
                self.flash(&format!("叠放 {count} 组 · 跳过 {skipped} 张 · 原图均保留"));
                records::log(&self.root, &format!("相似图片叠放 组数={count} 跳过={skipped}"))
            }
            Output::Duplicates(extra, skipped) => {
                self.ui.selected = self
                    .ui
                    .list
                    .iter()
                    .enumerate()
                    .filter_map(|(i, it)| extra.contains(it.path()).then_some(i))
                    .collect();
                let n = self.ui.selected.len();
                if let Some(first) = self.ui.selected.iter().min() {
                    self.ui.index = first / self.ui.page_size.max(1);
                    self.ui.row_offset = 0;
                }
                self.paint()?;
                self.flash(&format!("已勾选 {n} 张副本，跳过 {skipped} 张，未删除"));
            }
        }
        Ok(())
    }

    pub(super) fn image_tools(&mut self) -> io::Result<()> {
        let mut paths: Vec<_> = self
            .ui
            .list
            .iter()
            .enumerate()
            .filter(|(i, _)| self.ui.selected.contains(i))
            .map(|(_, item)| item.path().to_owned())
            .collect();
        let options = &[
            (1, "两图对比…", false),
            (2, "查找重复图片 · 无勾选时检查当前结果", false),
            (3, "图片标签…", false),
            (4, "按标签浏览…", !self.ui.category.is_empty()),
            (5, "按月浏览…", !self.ui.month.is_empty()),
            (6, "批量修改显示名…", false),
            (0, "", false),
            (7, "按序号另存副本…", false),
            (8, "转为 PNG…", false),
            (9, "压缩为 JPEG…", false),
            (10, "无损 WebP…", false),
            (11, "限制长边 · PNG…", false),
            (12, "竖向拼接…", false),
            (13, "横向拼接…", false),
            (14, "合并为 PDF…", false),
            (0, "", false),
            (15, "按目标大小压缩…", false),
            (16, "添加文字水印…", false),
            (17, "九宫格切图…", false),
            (18, "多图标注…", false),
            (19, "按显示顺序连续粘贴", false),
        ];
        let k = popup(self.h, options);
        if k == 0 {
            return Ok(());
        }
        if k == 19 {
            return self.next_text(false);
        }
        if k == 4 || k == 5 {
            let month = k == 5;
            if month && self.s.images.iter().any(|p| !self.ui.dates.contains_key(p)) {
                self.ui.pick_month = true;
                self.ui.loading_dates = true;
                self.ui.remember_selection();
                return self.paint();
            }
            return self.image_groups(month);
        }
        if k == 2 && paths.is_empty() {
            paths.extend(self.ui.list.iter().map(|it| it.path().into()))
        }
        if paths.is_empty() {
            self.flash("请先勾选要处理的图片");
            return Ok(());
        }
        let task = match k {
            1 => Task::Compare,
            2 => Task::Duplicates,
            3 | 6 | 7 => {
                let tag = k == 3;
                let title = match k {
                    3 => "图片标签 · 空格分隔，留空清除",
                    6 => "显示名加序号 · 留空恢复原名",
                    _ => "副本名前缀 · 保留原件",
                };
                let value = if tag { self.s.tags.get(&paths[0]).map_or("", String::as_str) } else { "图片" };
                let Some(value) = input(title, value, false) else { return Ok(()) };
                let name = value.trim();
                if name.chars().any(char::is_control) || name.chars().count() > 30 {
                    return Err(io::Error::other("最多输入 30 个可见字符"));
                }
                if k == 7 {
                    if name.is_empty()
                        || name.contains(['<', '>', ':', '"', '/', '\\', '|', '?', '*'])
                        || name.ends_with('.')
                    {
                        return Err(io::Error::other("文件名前缀含无效字符"));
                    }
                    Task::Rename(name.into())
                } else {
                    self.remember(self.s.clone());
                    self.ui.remember_selection();
                    let map = if tag { &mut self.s.tags } else { &mut self.s.labels };
                    for (i, p) in paths.into_iter().enumerate() {
                        if name.is_empty() {
                            map.remove(&p);
                        } else {
                            map.insert(p, if tag { name.to_owned() } else { format!("{name}-{:03}", i + 1) });
                        }
                    }
                    return self.change();
                }
            }
            8 => Task::Convert("png", 32768, 100),
            9 | 11 => {
                let jpg = k == 9;
                let Some(v) = input(
                    if jpg {
                        "JPEG 质量 · 1 至 100，透明处为白底"
                    } else {
                        "长边像素 · 64 至 16384，不放大"
                    },
                    if jpg { "82" } else { "1920" },
                    false,
                ) else {
                    return Ok(());
                };
                let n = v.trim().parse::<i32>().unwrap_or_default();
                if jpg && (1..=100).contains(&n) {
                    Task::Convert("jpg", 32768, n as u32)
                } else if !jpg && (64..=16384).contains(&n) {
                    Task::Convert("png", n, 100)
                } else {
                    return Err(io::Error::other("请输入提示范围内的整数"));
                }
            }
            10 => Task::Convert("webp", 16383, 100),
            12 | 13 => Task::Montage(k == 12),
            14 => Task::Pdf,
            15..=18 => return self.picture_export([83, 84, 85, 90][k as usize - 15], paths),
            _ => return Ok(()),
        };
        if k >= 8
            && paths.iter().any(|p| {
                Path::new(p)
                    .extension()
                    .is_some_and(|e| ["gif", "webp", "tif", "tiff"].iter().any(|x| e.eq_ignore_ascii_case(x)))
            })
            && !confirm("本次导出为静态图片，动图或多页文件仅取第一帧。继续生成副本？")
        {
            return Ok(());
        }
        self.start_files(paths, task)
    }
    pub(super) fn image_groups(&mut self, month: bool) -> io::Result<()> {
        let mut groups: HashMap<&str, usize> = HashMap::new();
        for p in &self.s.images {
            if month {
                if let Some(m) = self.ui.dates.get(p).and_then(|day| day.get(..7)) {
                    *groups.entry(m).or_default() += 1
                }
            } else if let Some(text) = self.s.tags.get(p) {
                for tag in text.split_whitespace().collect::<HashSet<_>>() {
                    *groups.entry(tag).or_default() += 1
                }
            }
        }
        let current = if month { &mut self.ui.month } else { &mut self.ui.category };
        let mut list: Vec<_> = groups.into_iter().collect();
        list.sort_unstable();
        if month {
            list.reverse()
        }
        let titles: Vec<_> = list.iter().map(|(tag, count)| format!("{tag}    ({count})")).collect();
        let mut menu = vec![(1, if month { "全部月份" } else { "全部标签" }, current.is_empty())];
        menu.extend(titles.iter().enumerate().map(|(i, t)| (i as u32 + 2, t.as_str(), list[i].0 == current)));
        let k = popup(self.h, &menu);
        if k == 0 {
            return Ok(());
        }
        *current = if k == 1 { String::new() } else { list[k as usize - 2].0.to_owned() };
        if month {
            self.ui.days = 0
        }
        self.ui.index = 0;
        self.ui.row_offset = 0;
        self.ui.selected.clear();
        self.ui.pending_selection.clear();
        self.ui.refresh(&self.s);
        self.paint()
    }
}

/// 使用独立桌面中的图片及贴图复核跨目录转移。验收只处理这次运行生成的文件。
pub(super) fn verify_archive(app: &mut App) -> io::Result<()> {
    app.save_pins();
    if app.pins_dirty {
        return Err(io::Error::other("测试贴图未持久化"));
    }
    let done = AtomicUsize::new(0);
    let dest = app.root.parent().ok_or_else(|| io::Error::other("缺少验收目录"))?;
    let Output::Directory(folder) = export_archive(&app.root, dest, &app.s, &done)? else { unreachable!() };
    let copy = app.root.join("迁移校验");
    fs::create_dir(&copy)?;
    let Output::Imported(next, dir, files) = stage_archive(&folder, &copy, &done)? else { unreachable!() };
    let mut deferred = vec![];
    let (_, pins) = pin::restore(&dir, &next, &mut deferred)?;
    if pins.len() != app.pins.len()
        || !deferred.is_empty()
        || pins
            .iter()
            .zip(&app.pins)
            .any(|(a, b)| a.img.pixels() != b.img.pixels() || a.placement.is_none() || a.scene != next.rack().id)
    {
        return Err(io::Error::other("贴图跨目录重建失败"));
    }
    drop(pins);
    clean_stage(&dir, files, false);
    Ok(())
}

/// 验收程序传入独立桌面的合成样本，不弹出目录对话框或打开资源管理器。
pub(super) fn verify_stamp(root: &Path, paths: &[String], stamp: editor::Stamp) -> io::Result<()> {
    let done = AtomicUsize::new(0);
    let Output::Directory(dir) = run(Task::Stamp(stamp), paths.to_vec(), Some(root.to_owned()), &done)? else {
        return Err(io::Error::other("未生成批注目录"));
    };
    for (i, p) in paths.iter().enumerate() {
        let before = Canvas::load(p, 4096)?;
        let after = Canvas::load(&dir.join(format!("批注-{:03}.png", i + 1)).to_string_lossy(), 4096)?;
        verify::assert_ok(before.area() == after.area() && before.pixels() != after.pixels(), "批量批注覆盖或遗漏")?
    }
    Ok(())
}
pub(super) fn verify_export(root: &Path, paths: &[String]) -> io::Result<()> {
    let done = AtomicUsize::new(0);
    let dir = root.join("静态导出");
    fs::create_dir(&dir)?;
    pdf(&dir, paths, &done)?;
    let sheet = render_sheet(paths, true, &done)?;
    let webp = dir.join("拼图.webp");
    sheet.save_copy(&webp, None)?;
    let decoded = Canvas::load(&webp.to_string_lossy(), 32768)?;
    if decoded.area() != sheet.area() || decoded.pixels() != sheet.pixels() {
        return Err(io::Error::other("WebP 拼图回读不一致"));
    }
    Ok(())
}

// 清单只列出应用自行管理且仍被引用的原件。外部挂件只保留原记录，永远不随导出遍历外部目录。
#[derive(serde::Serialize, serde::Deserialize)]
struct Manifest {
    version: u32,
    files: Vec<(String, String, String)>,
    pins: Vec<(u64, String)>,
    index: String,
    state: String,
}

pub(crate) fn ordinary(path: &Path) -> io::Result<fs::Metadata> {
    #[cfg(target_os = "macos")]
    use crate::macos::MetadataExt;
    #[cfg(windows)]
    use std::os::windows::fs::MetadataExt;
    let data = fs::symlink_metadata(path)?;
    if data.file_attributes() & 0x400 != 0 {
        return Err(io::Error::other("不能通过链接或联接复制资料"));
    }
    Ok(data)
}

pub(crate) fn verified_copy(
    source: &Path,
    to: &Path,
    expected: Option<&str>,
    done: &AtomicUsize,
) -> io::Result<String> {
    check(done)?;
    if !ordinary(source)?.is_file() {
        return Err(io::Error::other("备份文件不可读"));
    }
    let mut input = fs::File::open(source)?;
    let mut out = fs::File::create_new(to)?;
    let n = io::copy(&mut input, &mut out)?;
    out.sync_all()?;
    drop(out);
    let digest = checksum(&to.to_string_lossy(), done)?;
    let original = match expected {
        Some(v) => v.to_owned(),
        None => checksum(&source.to_string_lossy(), done)?,
    };
    if n != input.metadata()?.len() || original != digest {
        return Err(io::Error::other("备份文件校验不一致，请重新导出"));
    }
    Ok(digest)
}

fn export_archive(root: &Path, dest: &Path, state: &State, done: &AtomicUsize) -> io::Result<Output> {
    let folder = dest.join(format!("晾衣架-迁移-{}", now()));
    if dest.canonicalize()?.starts_with(root.canonicalize()?) {
        return Err(io::Error::other("请将迁移包保存在数据目录以外"));
    }
    fs::create_dir(&folder)?;
    let mut created = Vec::new();
    let result = (|| {
        let mut manifest =
            Manifest { version: 1, files: vec![], pins: vec![], index: String::new(), state: String::new() };
        let image_dir = folder.join("Images");
        fs::create_dir(&image_dir)?;
        let mut seen = HashSet::new();
        let images = state.images.iter().chain(
            state.scenes.iter().flat_map(|s| &s.rods).flat_map(|r| &r.items).filter_map(|it| {
                if let Item::Image(p) = it {
                    Some(p)
                } else {
                    None
                }
            }),
        );
        for (i, p) in images.enumerate() {
            advance(done, i.min(state.images.len()))?;
            let path = Path::new(p);
            if !seen.insert(p) || !model::is_image(p) {
                continue;
            }
            let Ok(rel) = path.strip_prefix(root) else { continue };
            let mut it = rel.components();
            let Some(std::path::Component::Normal(first)) = it.next() else { continue };
            let group = first.to_string_lossy();
            let levels = rel.components().count();
            let local = group == "Captures" && levels == 2
                || group == "Imported"
                    && (levels == 2
                        || levels == 3
                            && rel
                                .components()
                                .nth(1)
                                .is_some_and(|p| p.as_os_str().to_string_lossy().starts_with("Transfer-")))
                || group.starts_with("Migration-")
                    && levels == 3
                    && rel.components().nth(1).is_some_and(|p| p.as_os_str() == "Images");
            if !local {
                continue;
            }
            if rel
                .components()
                .any(|v| !matches!(v, std::path::Component::Normal(_)) || v.as_os_str().to_string_lossy().contains(':'))
            {
                return Err(io::Error::other("资料引用越界"));
            }
            let mut value = root.to_owned();
            for part in rel.components() {
                value.push(part);
                ordinary(&value)?;
            }
            if !path.canonicalize()?.starts_with(root.canonicalize()?) {
                return Err(io::Error::other("资料位于数据目录以外"));
            }
            let name = format!(
                "{}.{}",
                manifest.files.len(),
                path.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase()
            );
            let target = image_dir.join(&name);
            created.push(target.clone());
            let hash = verified_copy(path, &target, None, done)?;
            manifest.files.push((p.clone(), name, hash));
        }
        let index = root.join("Pins/pins.json");
        if index.try_exists()? {
            let from = root.join("Pins");
            ordinary(&from)?;
            let target = folder.join("Pins");
            fs::create_dir(&target)?;
            let idx = target.join("pins.json");
            created.push(idx.clone());
            manifest.index = verified_copy(&index, &idx, None, done)?;
            let (_, rows): (usize, Vec<pin::SavedPin>) = serde_json::from_slice(&fs::read(idx)?)?;
            let mut copied = HashSet::new();
            for row in rows {
                if !copied.insert(row.snapshot) {
                    continue;
                }
                let name = format!("{}.png", row.snapshot);
                created.push(target.join(&name));
                let hash = verified_copy(&from.join(&name), &target.join(name), None, done)?;
                manifest.pins.push((row.snapshot, hash))
            }
        }
        let config = folder.join("state.json");
        created.push(config.clone());
        state.save(&config)?;
        manifest.state = checksum(&config.to_string_lossy(), done)?;
        check(done)?;
        let path = folder.join("ClothesRack.json");
        created.push(path.clone());
        fs::write(path, serde_json::to_vec(&manifest)?)?;
        Ok(Output::Directory(folder.clone()))
    })();
    if result.is_err() {
        for p in created {
            let _ = fs::remove_file(p);
        }
        for dir in ["Images", "Pins"] {
            let _ = fs::remove_dir(folder.join(dir));
        }
        let _ = fs::remove_dir(folder);
    }
    result
}

/// 仅使用本程序生成的序号和允许的扩展名解析包内路径，先完整校验，再交给界面线程提交。
fn stage_archive(folder: &Path, root: &Path, done: &AtomicUsize) -> io::Result<Output> {
    ordinary(folder)?;
    let index = records::legacy_file(folder, "ClothesRack.json")?;
    if fs::metadata(&index)?.len() > 64 * 1024 * 1024 {
        return Err(io::Error::other("迁移清单过大"));
    }
    let manifest: Manifest = serde_json::from_slice(&fs::read(index)?)?;
    let config = records::legacy_file(folder, "state.json")?;
    if manifest.version != 1 || manifest.state != checksum(&config.to_string_lossy(), done)? {
        return Err(io::Error::other("迁移包版本或配置校验失败"));
    }
    let mut state = State::read(&config, false)?;
    let mut scenes = HashMap::new();
    let base = now();
    for (i, s) in state.scenes.iter_mut().enumerate() {
        scenes.insert(s.id, base + i as u64);
        s.id = base + i as u64;
    }
    state.screenshots.extend(state.owned.drain());
    state.retention_days = 0;
    let parent = root.join("Imported");
    fs::create_dir_all(&parent)?;
    ordinary(&parent)?;
    let dir = parent.join(format!("Transfer-{base}"));
    fs::create_dir(&dir)?;
    let mut created = Vec::new();
    let result = (|| {
        let linked: HashSet<_> = state
            .images
            .iter()
            .map(String::as_str)
            .chain(state.scenes.iter().flat_map(|s| &s.rods).flat_map(|r| &r.items).filter_map(|it| {
                if let Item::Image(p) = it {
                    Some(p.as_str())
                } else {
                    None
                }
            }))
            .collect();
        let mut paths = HashMap::new();
        for (i, (p, name, hash)) in manifest.files.iter().enumerate() {
            advance(done, i)?;
            if !linked.contains(p.as_str())
                || !model::is_image(p)
                || !model::is_image(name)
                || *name
                    != format!(
                        "{}.{}",
                        i,
                        Path::new(p).extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase()
                    )
                || paths.contains_key(p)
            {
                return Err(io::Error::other("图片清单路径或类型无效"));
            }
            let source = records::legacy_file(&folder.join("Images"), name)?;
            let to = dir.join(name);
            created.push(to.clone());
            verified_copy(&source, &to, Some(hash), done)?;
            paths.insert(p.clone(), to.to_string_lossy().to_string());
        }
        for p in &mut state.images {
            if let Some(new) = paths.get(p) {
                p.clone_from(new)
            }
        }
        for scene in &mut state.scenes {
            for it in scene
                .rods
                .iter_mut()
                .flat_map(|r| &mut r.items)
                .chain(scene.bundles.iter_mut().flatten())
                .chain(scene.covers.iter_mut().map(|v| &mut v.item))
                .chain(&mut scene.locked)
                .chain(scene.temporary.iter_mut().map(|t| &mut t.item))
            {
                if let Item::Image(p) = it {
                    if let Some(new) = paths.get(p) {
                        p.clone_from(new)
                    }
                }
            }
        }
        for (old, new) in &paths {
            if let Some(added) = state.image_added.remove(old) {
                state.image_added.insert(new.clone(), added);
            }
            if state.favorites.remove(&Item::Image(old.clone())) {
                state.favorites.insert(Item::Image(new.clone()));
            }
            if state.screenshots.remove(old) {
                state.screenshots.insert(new.clone());
            }
            if let Some(v) = state.labels.remove(old) {
                state.labels.insert(new.clone(), v);
            }
            if let Some(v) = state.annotations.remove(old) {
                state.annotations.insert(new.clone(), v);
            }
            if let Some(v) = state.tags.remove(old) {
                state.tags.insert(new.clone(), v);
            }
        }
        state.validate()?;
        if !manifest.index.is_empty() {
            let source = folder.join("Pins");
            let index = records::legacy_file(&source, "pins.json")?;
            if fs::metadata(&index)?.len() > 8 * 1024 * 1024
                || manifest.index != checksum(&index.to_string_lossy(), done)?
            {
                return Err(io::Error::other("贴图清单校验失败"));
            }
            let (group, mut rows): (usize, Vec<pin::SavedPin>) = serde_json::from_slice(&fs::read(index)?)?;
            if rows.len() > 128 {
                return Err(io::Error::other("贴图数量超过本机恢复上限"));
            }
            let pins = dir.join("Pins");
            fs::create_dir(&pins)?;
            let mut used = HashSet::new();
            for row in &mut rows {
                row.scene = *scenes.get(&row.scene).ok_or_else(|| io::Error::other("找不到贴图所属场景"))?;
                if let Some(Item::Image(path)) = &mut row.source {
                    if let Some(new) = paths.get(path) {
                        path.clone_from(new);
                    }
                }
                if !used.insert(row.snapshot) {
                    return Err(io::Error::other("贴图编号重复"));
                }
                let hash = manifest
                    .pins
                    .iter()
                    .find(|(k, _)| *k == row.snapshot)
                    .ok_or_else(|| io::Error::other("缺失贴图校验信息"))?;
                let name = format!("{}.png", row.snapshot);
                let to = pins.join(&name);
                created.push(to.clone());
                verified_copy(&records::legacy_file(&source, &name)?, &to, Some(&hash.1), done)?;
            }
            let idx = pins.join("pins.json");
            created.push(idx.clone());
            fs::write(idx, serde_json::to_vec(&(group, rows))?)?;
        }
        check(done)?;
        Ok(Output::Imported(Box::new(state), dir.clone(), created.clone()))
    })();
    if result.is_err() {
        clean_stage(&dir, created, false)
    }
    result
}

fn clean_stage(dir: &Path, files: Vec<PathBuf>, keep: bool) {
    for p in files {
        if p.parent() == Some(&dir.join("Pins")) || !keep && p.parent() == Some(dir) {
            let _ = fs::remove_file(p);
        }
    }
    let _ = fs::remove_dir(dir.join("Pins"));
    if !keep {
        let _ = fs::remove_dir(dir);
    }
}

/// 按失效路径的文件名寻找候选。跳过有多个同名目标、重解析点、已有关联和类型不一致的项目。
fn relinks(dir: &Path, paths: Vec<String>, done: &AtomicUsize) -> io::Result<Output> {
    #[cfg(target_os = "macos")]
    use crate::macos::MetadataExt;
    #[cfg(windows)]
    use std::os::windows::fs::MetadataExt;
    let mut wanted: HashMap<String, Option<String>> = HashMap::new();
    let mut missing = 0;
    for (i, p) in paths.into_iter().enumerate() {
        advance(done, i)?;
        let path = Path::new(&p);
        if !matches!(path.try_exists(), Ok(false)) {
            continue;
        }
        if path.file_name().is_some() {
            missing += 1;
            wanted.entry(crate::model::base_name(&p).to_lowercase()).and_modify(|v| *v = None).or_insert(Some(p));
        }
    }
    if missing == 0 {
        return Ok(Output::Relink(Vec::new(), 0));
    }
    ordinary(dir)?;
    let mut dirs = vec![dir.to_owned()];
    let mut candidates = HashMap::new();
    let mut count = 0;
    while let Some(dir) = dirs.pop() {
        check(done)?;
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            count += 1;
            if count > 200000 {
                return Err(io::Error::other("候选目录过大，请选择更具体的文件夹"));
            }
            let meta = entry.metadata()?;
            if meta.file_attributes() & 0x400 != 0 {
                continue;
            }
            if meta.is_dir() {
                dirs.push(entry.path())
            }
            if let Some(Some(old)) = wanted.get(&entry.file_name().to_string_lossy().to_lowercase()) {
                candidates
                    .entry(old.clone())
                    .and_modify(|v| *v = None)
                    .or_insert(Some(entry.path().to_string_lossy().to_string()));
            }
        }
    }
    let mut pairs: Vec<_> = candidates.into_iter().filter_map(|(k, v)| v.map(|p| (k, p))).collect();
    pairs.sort_unstable();
    Ok(Output::Relink(pairs, missing))
}

impl App {
    pub(super) fn portable(&mut self) -> io::Result<()> {
        let k = popup(
            self.h,
            &[
                (1, "导出偏好 · 不含历史和路径", false),
                (2, "导入偏好 · 保留资料和收集权限", false),
                (0, "", false),
                (3, "导出迁移目录 · 包含本机原图和贴图", false),
                (4, "从迁移目录恢复…", false),
            ],
        );
        match k {
            1 | 2 => {
                let Some(path) = choose(k == 1, "json") else { return Ok(()) };
                let file = Path::new(&path);
                if k == 1 {
                    if file.parent().is_none_or(|p| {
                        p.canonicalize().is_err()
                            || p.canonicalize()
                                .is_ok_and(|p| self.root.canonicalize().is_ok_and(|root| p.starts_with(root)))
                    }) {
                        return Err(io::Error::other("请选择数据目录以外的位置"));
                    }
                    let temp = file.with_extension(format!("{}.tmp", now()));
                    let mut writer = fs::File::create_new(&temp)?;
                    let result = (|| {
                        writer.write_all(&serde_json::to_vec_pretty(&self.s.preferences())?)?;
                        writer.sync_all()?;
                        drop(writer);
                        fs::rename(&temp, file)
                    })();
                    if result.is_err() {
                        let _ = fs::remove_file(temp);
                    }
                    result?;
                    self.flash("偏好已导出，未包含历史记录")
                } else {
                    if fs::metadata(file)?.len() > 1024 * 1024 {
                        return Err(io::Error::other("偏好文件超过 1 MiB"));
                    }
                    let next = self.s.with_preferences(serde_json::from_slice(&fs::read(file)?)?)?;
                    if !confirm("应用外观、鼠标、截图和快捷键偏好？保留当前资料、登录启动和隐私开关。")
                    {
                        return Ok(());
                    }
                    self.s = next;
                    self.save()?;
                    self.sync();
                    self.layout(Some([self.area.x, self.area.y]), false);
                    self.paint()?;
                    self.flash(if self.ui.conflict {
                        "偏好已导入，请检查按键冲突"
                    } else {
                        "偏好已导入"
                    })
                }
            }
            3 => {
                if !confirm(
                    "将以明文导出配置、文字历史、挂件路径、本机图片和贴图，不复制外部文件。请仅选择可信的私有目录。",
                ) {
                    return Ok(());
                }
                if self.pins_dirty {
                    self.save_pins()
                }
                if self.pins_dirty {
                    return Err(io::Error::other("贴图未保存，无法导出"));
                }
                return self.start_files(vec![], Task::Archive(self.root.clone(), Box::new(self.s.clone())));
            }
            4 => {
                if !self.pins.is_empty() || !self.deferred_pins.is_empty() {
                    self.flash("请先另存并关闭当前贴图，避免覆盖");
                    return Ok(());
                }
                if !confirm("选择可信的迁移目录。校验后将再次确认是否替换当前记录，原有文件不会被删除。")
                {
                    return Ok(());
                }
                return self.start_files(vec![], Task::Restore(self.root.clone()));
            }
            _ => return Ok(()),
        }
        records::log(&self.root, &format!("便携偏好 操作={k}"));
        Ok(())
    }
    pub(super) fn repair_links(&mut self) -> io::Result<()> {
        let mut paths: HashSet<_> = self.s.images.iter().cloned().collect();
        paths.extend(
            self.s
                .scenes
                .iter()
                .flat_map(|s| &s.rods)
                .flat_map(|r| &r.items)
                .filter(|it| matches!(it, Item::Image(_) | Item::File(_)))
                .map(|it| it.path().to_string()),
        );
        if paths.is_empty() {
            self.flash("暂无文件或图片引用");
            return Ok(());
        }
        self.start_files(paths.into_iter().collect(), Task::Repair)
    }
    fn apply_relinks(&mut self, pairs: Vec<(String, String)>, missing: usize) -> io::Result<()> {
        if pairs.is_empty() {
            self.flash(&format!("缺失 {missing} 项，未找到唯一同名候选"));
            return Ok(());
        }
        let mut accepted = Vec::new();
        for (old, new) in pairs {
            let original = if self.s.images.contains(&old) { Item::Image(old) } else { Item::File(old) };
            let next = Item::from_file(new);
            if std::mem::discriminant(&original) == std::mem::discriminant(&next) {
                accepted.push((original, next))
            }
        }
        if accepted.is_empty() {
            self.flash("候选项类型不匹配，未修改");
            return Ok(());
        }
        let details =
            accepted.iter().map(|(p, q)| format!("{}\n→ {}", p.path(), q.path())).collect::<Vec<_>>().join("\n\n");
        edit_dialog("待修复引用 · 请核对路径，关闭后可决定是否应用", &details, true, false, false, true);
        if !confirm(&format!(
            "发现 {missing} 个失效路径。更新 {} 个同名引用？将跳过冲突和已恢复的项目，不移动原文件。",
            accepted.len()
        )) {
            return Ok(());
        }
        let before = self.s.clone();
        let mut updated = 0;
        for (old, next) in accepted {
            if matches!(Path::new(old.path()).try_exists(), Ok(false))
                && Path::new(next.path()).exists()
                && self.s.relink(&old, next)
            {
                self.ui.remove_thumb(old.path());
                updated += 1
            }
        }
        if updated > 0 {
            self.remember(before);
            self.change()?
        }
        self.flash(&format!("已修复 {updated} 项，跳过 {} 项", missing - updated));
        records::log(&self.root, &format!("修复引用 成功={updated} 缺失={missing}"));
        Ok(())
    }
    fn apply_import(&mut self, mut next: State, dir: &Path) -> io::Result<bool> {
        if !self.pins.is_empty() || !self.deferred_pins.is_empty() || self.recycling.is_some() {
            return Err(io::Error::other("请先完成当前操作并关闭所有贴图"));
        }
        if !confirm(&format!(
            "已校验 {} 个场景、{} 张图片和 {} 条文字。用此迁移包替换当前记录及设置？自动收集和隐私权限保留本机设置。",
            next.scenes.len(),
            next.images.len(),
            next.texts.len()
        )) {
            return Ok(false);
        }
        let mut deferred = vec![];
        next.keep_local(&self.s);
        let (group, mut pins) = pin::restore(dir, &next, &mut deferred)?;
        if !deferred.is_empty() {
            return Err(io::Error::other("迁移包中的贴图缺失或超过恢复上限，原配置已保留"));
        }
        for p in &mut pins {
            p.snapshot = None;
        }
        let group = next.rack().active_group.unwrap_or(group);
        self.s.save(&dir.join("before.json"))?;
        pin::persist(&self.root, &mut pins, group, &[])?;
        if let Err(e) = records::save(&self.root, &next) {
            if let Err(rollback) = pin::persist(&self.root, &mut [], self.group, &[]) {
                records::log(&self.root, &format!("贴图清单回退失败 {rollback}"))
            }
            return Err(e);
        }
        self.s = next;
        self.pins = pins;
        self.pins_dirty = false;
        self.invalidate_undo();
        self.group = group;
        self.ui.row = self.s.rack().default;
        self.ui.clear_thumbs();
        self.ui.recognized.clear();
        if let Err(e) = records::cache_ocr(&self.root, false, &self.ui.recognized) {
            records::log(&self.root, &format!("迁移后清理索引失败 {e}"))
        }
        self.ui.image_info.clear();
        self.ui.offsets.clear();
        self.last_pin.clear();
        self.paste_queue.clear();
        self.ocr_reader = None;
        self.discard_scan = true;
        self.watch = Default::default();
        self.sync();
        records::log(&self.root, &format!("迁移包导入 图片={} 贴图={}", self.s.images.len(), self.pins.len()));
        self.flash("迁移完成，外部路径可用批量修复重新关联");
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_preview_skips_remote_paths_and_oversized_expansion() {
        for path in [r"\\server\share\sample.md", r"relative.json", r"C:\a\..\b", r"C:\sample.txt:extra"] {
            assert!(local_entry(Path::new(path)).is_err());
        }
        let file = std::env::temp_dir().join(format!("rack-preview-{}-{}.json", std::process::id(), now()));
        let text = format!("{}[{}0]{}", "[".repeat(80), "0,".repeat(30000), "]".repeat(80));
        fs::write(&file, text).unwrap();
        let item = Item::File(file.to_string_lossy().into_owned());
        let err = file_preview(&item, FilePage::default(), false).err().unwrap();
        fs::remove_file(file).unwrap();
        assert!(err.to_string().contains("JSON 展开内容过长"), "{err}");
    }
    #[test]
    fn archive_roundtrip_avoids_external_files_and_detects_corruption() {
        let _runtime = paint::Runtime::start().unwrap();
        let root = std::env::temp_dir().join(format!("clothesrack-transfer-{}-{}", std::process::id(), now()));
        let from = root.join("source");
        let to = root.join("new");
        fs::create_dir_all(&from).unwrap();
        fs::create_dir_all(&to).unwrap();
        let mut pic = Canvas::new(28, 35).unwrap();
        pic.clear(WHITE);
        let path = records::save_picture(&from, &pic).unwrap();
        let ext = root.join("external.png");
        pic.save(&ext).unwrap();
        let mut s = State::default();
        s.collect(path.clone(), true, true);
        s.tags.insert(path.clone(), "测试".into());
        s.rack_mut().locked.push(Item::Image(path.clone()));
        s.collect(ext.to_string_lossy().to_string(), false, true);
        s.add_text("合成内容".into());
        let done = AtomicUsize::new(0);
        let Output::Directory(bundle) = export_archive(&from, &root, &s, &done).unwrap() else { panic!() };
        assert_eq!(fs::read_dir(bundle.join("Images")).unwrap().count(), 1);
        let Output::Imported(new, dir, files) = stage_archive(&bundle, &to, &done).unwrap() else { panic!() };
        assert_eq!(new.texts, s.texts);
        assert!(new.owned.is_empty());
        assert!(new.images.contains(&ext.to_string_lossy().to_string()));
        let key = &new.rack().locked[0];
        assert!(Path::new(key.path()).starts_with(&to));
        assert!(new.screenshots.contains(key.path()) && new.tags.contains_key(key.path()));
        assert_eq!(fs::read(key.path()).unwrap(), fs::read(path).unwrap());
        clean_stage(&dir, files, false);
        assert!(!dir.exists());
        fs::write(bundle.join("Images/0.png"), b"bad").unwrap();
        assert!(stage_archive(&bundle, &to, &done).is_err());
        assert_eq!(fs::read_dir(to.join("Imported")).unwrap().count(), 0);
        let missing = to.join("missing/external.png").to_string_lossy().to_string();
        let Output::Relink(pairs, n) = relinks(&root, vec![missing.clone()], &done).unwrap() else { panic!() };
        assert_eq!((pairs.len(), n), (1, 1));
        pic.save(&to.join("external.png")).unwrap();
        let Output::Relink(pairs, n) = relinks(&root, vec![missing], &done).unwrap() else { panic!() };
        assert_eq!((pairs.len(), n), (0, 1));
    }
    #[test]
    fn different_sizes_keep_the_same_scale_and_ignore_empty_corners() {
        let _runtime = paint::Runtime::start().unwrap();
        let dir = std::env::temp_dir().join(format!("Rack-compare-{}-{}", std::process::id(), now()));
        fs::create_dir(&dir).unwrap();
        let mut paths = vec![];
        for (w, h) in [(5120, 64), (2560, 32), (32, 64), (64, 32)] {
            let mut img = Canvas::new(w, h).unwrap();
            img.clear(WHITE);
            let path = dir.join(format!("{w}.png"));
            img.save(&path).unwrap();
            paths.push(path.to_string_lossy().into_owned());
        }
        let done = AtomicUsize::new(0);
        let Output::Compared(first) = compare(&paths[..2], &done).unwrap() else { panic!() };
        assert_eq!((first[0].width, first[1].width), (2560, 1280));
        let Output::Compared(second) = compare(&paths[2..], &done).unwrap() else { panic!() };
        let view = Compare::new(*second).unwrap();
        assert!((view.difference - 200. / 3.).abs() < 0.01);
        for path in paths {
            fs::remove_file(path).unwrap()
        }
        fs::remove_dir(dir).unwrap()
    }
    #[test]
    fn similar_grouping_and_mixed_export_keep_sources() {
        let _runtime = paint::Runtime::start().unwrap();
        let root = std::env::temp_dir().join(format!("ClothesRack-picked-{}-{}", std::process::id(), now()));
        fs::create_dir(&root).unwrap();
        let mut img = Canvas::new(180, 120).unwrap();
        img.clear(WHITE);
        img.fill(rect(10, 12, 80, 50), 0xff105890);
        let mut paths = Vec::new();
        for i in 0..3 {
            if i == 1 {
                img.fill(rect(10, 11, 3, 3), 0xff125790);
            }
            if i == 2 {
                img.clear(0xff102030);
            }
            let path = root.join(format!("图{i}.png"));
            img.save(&path).unwrap();
            paths.push(path.to_string_lossy().into_owned());
        }
        let stop = AtomicUsize::new(0);
        let (sets, skipped) = similar_groups(&paths, &stop).unwrap();
        assert_eq!(skipped, 0);
        assert_eq!(sets, vec![paths[..2].to_vec()]);
        let source = fs::read(&paths[0]).unwrap();
        let Output::Directory(exported) = run(
            Task::RackCopy(vec!["原文内容".into(), "https://example.org/".into()]),
            paths[..1].to_vec(),
            Some(root.clone()),
            &stop,
        )
        .unwrap() else {
            panic!()
        };
        assert_eq!(fs::read(exported.join("图0.png")).unwrap(), source);
        assert_eq!(fs::read(&paths[0]).unwrap(), source);
        assert_eq!(fs::read_to_string(exported.join("文字与链接/001.txt")).unwrap(), "原文内容");
        assert_eq!(fs::read_to_string(exported.join("文字与链接/002.txt")).unwrap(), "https://example.org/");
        stop.store(usize::MAX, Ordering::Relaxed);
        assert!(similar_groups(&paths, &stop).is_err());
        for name in ["图0.png", "文字与链接/001.txt", "文字与链接/002.txt"] {
            fs::remove_file(exported.join(name)).unwrap()
        }
        fs::remove_dir(exported.join("文字与链接")).unwrap();
        fs::remove_dir(exported).unwrap();
        for p in paths {
            fs::remove_file(p).unwrap()
        }
        fs::remove_dir(root).unwrap();
    }
    #[test]
    fn batch_preserves_sources_and_checks_cancellation() {
        let _runtime = paint::Runtime::start().unwrap();
        let root = std::env::temp_dir().join(format!("clothesrack-files-{}-{}", std::process::id(), now()));
        fs::create_dir(&root).unwrap();
        let mut img = Canvas::new(63, 42).unwrap();
        img.clear(0xff123abc);
        let mut paths = Vec::new();
        for i in 0..3 {
            let p = root.join(format!("sample-{i}.png"));
            // 直接写入九个像素，规避 GDI+ 平滑矩形边缘额外覆盖相邻像素。
            if i == 2 {
                for y in 6..9 {
                    img.data()[y * 63 + 6..y * 63 + 9].fill(WHITE)
                }
            }
            img.save(&p).unwrap();
            paths.push(p.to_string_lossy().to_string());
        }
        let before = fs::read(&paths[0]).unwrap();
        let count = AtomicUsize::new(0);
        assert_eq!(checksum(&paths[0], &count).unwrap(), update::digest(&before).unwrap());
        let Output::Duplicates(extra, skipped) = duplicates(&paths, &count).unwrap() else { panic!() };
        assert_eq!(skipped, 0);
        assert_eq!(extra, HashSet::from([paths[1].clone()]));
        let Output::Compared(pair) = compare(&paths[1..], &count).unwrap() else { panic!() };
        assert_eq!(pair[2].info.2, 9);
        let mut comparison = Compare::new(*pair).unwrap();
        assert_eq!(comparison.changes, Some(rect(6, 6, 3, 3)));
        assert!(comparison.locate_changes() && comparison.zoom > 1. && comparison.dx > 0. && comparison.dy > 0.);
        for (i, task) in [
            Task::Convert("png", 32, 100),
            Task::Convert("webp", 16383, 100),
            Task::Convert("jpg", 32768, 82),
            Task::Montage(false),
            Task::Pdf,
            Task::Rename("测试".into()),
        ]
        .into_iter()
        .enumerate()
        {
            let dir = root.join(i.to_string());
            fs::create_dir(&dir).unwrap();
            let Output::Directory(out) = run(task, paths.clone(), Some(dir), &AtomicUsize::new(0)).unwrap() else {
                panic!()
            };
            let n = fs::read_dir(&out).unwrap().count();
            assert_eq!(n, if matches!(i, 3 | 4) { 1 } else { 3 });
            if i == 4 {
                let bytes = fs::read(out.join("合并.pdf")).unwrap();
                assert!(bytes.starts_with(b"%PDF-1.4") && bytes.ends_with(b"%%EOF\n"))
            }
            if i == 5 {
                assert_eq!(fs::read(out.join("测试-001.png")).unwrap(), before)
            }
        }
        let cancel = AtomicUsize::new(usize::MAX);
        assert!(render_sheet(&paths, true, &cancel).is_err());
        assert!(pdf(&root, &paths, &cancel).is_err());
        assert!(!root.join("合并.pdf.part").exists());
        assert_eq!(fs::read(&paths[0]).unwrap(), before);
    }
}
