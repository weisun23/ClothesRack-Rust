//! 文件中转站只引用用户选中的路径。预览与导出均重新核对来源，输出只能位于新目录中。
use super::*;
use std::fmt::Write as _;
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

fn archive_error(e: zip::result::ZipError) -> io::Error {
    io::Error::other(format!("ZIP 格式或压缩方式不支持：{e}"))
}

/// Windows 同时接受两种分隔符。拒绝设备名、绝对路径、点段和备用数据流。
fn relative(s: &str) -> io::Result<PathBuf> {
    let raw = s.trim_end_matches(['/', '\\']);
    let mut rel = PathBuf::new();
    for part in raw.split(['/', '\\']) {
        if !safe_name(part) || part == "." || part == ".." || part.trim().is_empty() {
            return Err(problem("压缩包内有不安全的文件名，拒绝解压"));
        }
        rel.push(part);
    }
    if rel.as_os_str().is_empty() || rel.components().count() > 80 || s.len() > 3000 {
        return Err(problem("压缩包路径为空或过深"));
    }
    Ok(rel)
}

/// 解压前完整验证目录树，禁止链接、设备文件与大小写碰撞，限制单个包的解压空间。
fn unzip(path: &Path, dest: Option<&Path>, stop: &AtomicUsize) -> io::Result<String> {
    if !ordinary(path)?.is_file() {
        return Err(problem("请选择 ZIP 文件"));
    }
    let mut zip = ZipArchive::new(fs::File::open(path)?).map_err(archive_error)?;
    if zip.len() > 50000 {
        return Err(problem("ZIP 条目超过五万项，请缩小范围"));
    }
    let mut output = String::new();
    let mut files = Vec::new();
    let mut seen = HashSet::new();
    let mut directories = HashSet::new();
    let mut total = 0u64;
    for i in 0..zip.len() {
        checked(stop)?;
        let entry = zip.by_index(i).map_err(archive_error)?;
        if entry.is_symlink()
            || entry.encrypted()
            || entry.unix_mode().is_some_and(|u| !matches!(u & 0o170000, 0 | 0o100000 | 0o040000))
        {
            return Err(problem("不支持链接、特殊文件或加密条目"));
        }
        let rel = relative(entry.name().map_err(archive_error)?.as_ref())?;
        let id = rel.to_string_lossy().to_lowercase();
        if !seen.insert(id.clone()) {
            return Err(problem("压缩包内存在同名路径"));
        }
        if entry.is_dir() {
            directories.insert(id);
        }
        total = total
            .checked_add(entry.size())
            .filter(|n| *n <= 8 * 1024 * 1024 * 1024)
            .ok_or_else(|| problem("解压结果超过 8 GiB"))?;
        if entry.size() > 128 * 1024 * 1024 && entry.size() / entry.compressed_size().max(1) > 1000 {
            return Err(problem("解压比例过高，请检查压缩包"));
        }
        if i < 2000 {
            writeln!(output, "{}    {} B", rel.display(), entry.size()).unwrap()
        }
        files.push((rel, entry.size(), entry.is_dir()));
    }
    for (rel, _, _) in &files {
        for p in rel.ancestors().skip(1) {
            let id = p.to_string_lossy().to_lowercase();
            if seen.contains(&id) && !directories.contains(&id) {
                return Err(problem("ZIP 内有同名文件与目录冲突"));
            }
        }
    }
    if let Some(d) = dest {
        for (i, (rel, size, is_dir)) in files.iter().enumerate() {
            checked(stop)?;
            let mut current = d.to_owned();
            for c in rel.parent().unwrap_or(Path::new("")).components() {
                current.push(c.as_os_str());
                if !current.try_exists()? {
                    fs::create_dir(&current)?
                }
                if !ordinary(&current)?.is_dir() {
                    return Err(problem("输出目录发生变化，已停止"));
                }
            }
            let target = d.join(rel);
            if *is_dir {
                if !target.try_exists()? {
                    fs::create_dir(&target)?
                }
                if !ordinary(&target)?.is_dir() {
                    return Err(problem("输出路径冲突"));
                }
            } else {
                let mut src = zip.by_index(i).map_err(archive_error)?;
                let mut file = fs::File::create_new(&target)?;
                let result = (|| {
                    let mut buf = [0u8; 65536];
                    let mut left = *size;
                    loop {
                        checked(stop)?;
                        let n = src.read(&mut buf)?;
                        if n == 0 {
                            break;
                        }
                        left = left.checked_sub(n as u64).ok_or_else(|| problem("解压内容超过声明大小"))?;
                        file.write_all(&buf[..n])?;
                    }
                    if left != 0 {
                        return Err(problem("压缩包内容不完整"));
                    }
                    file.flush()
                })();
                drop(file);
                if let Err(e) = result {
                    let _ = fs::remove_file(target);
                    return Err(e);
                }
            }
            next(stop)?;
        }
    }
    Ok(format!(
        "{} 项 · 解压后 {:.2} MiB\n{}\n{output}",
        files.len(),
        total as f64 / 1048576.,
        if files.len() > 2000 { "仅展示前 2000 项" } else { "" }
    ))
}

struct Entry {
    path: PathBuf,
    rel: PathBuf,
    size: u64,
    folder: bool,
}

fn collect(paths: &[&str], skip: Option<&Path>, stop: &AtomicUsize) -> io::Result<Vec<Entry>> {
    let mut stack = Vec::new();
    let mut roots = HashSet::new();
    for p in paths.iter().rev() {
        let file = Path::new(p);
        if !roots.insert(file.to_string_lossy().to_lowercase()) {
            continue;
        }
        let name = file.file_name().ok_or_else(|| problem("请选具体文件夹，不支持磁盘根目录"))?;
        stack.push((file.to_owned(), PathBuf::from(name)));
    }
    let mut out = Vec::new();
    let mut count = 0;
    while let Some((path, rel)) = stack.pop() {
        checked(stop)?;
        let meta = ordinary(&path)?;
        if rel.components().count() > 80 {
            return Err(problem("路径层级超过 80 层"));
        }
        if meta.is_dir() {
            if let Some(skip) = skip {
                if path.canonicalize()? == skip {
                    return Err(problem("输出目录不能位于所选文件夹内"));
                }
            }
            let mut children = vec![];
            for file in fs::read_dir(&path)? {
                checked(stop)?;
                let f = file?;
                count += 1;
                if count > 100000 {
                    return Err(problem("超过十万项，请选择较小目录"));
                }
                if f.metadata()?.file_attributes() & 0x400 != 0 {
                    return Err(problem("包含目录联接或符号链接，请缩小范围"));
                }
                children.push((f.path(), rel.join(f.file_name())));
            }
            children.sort_by(|a, b| b.1.cmp(&a.1));
            stack.extend(children);
        }
        out.push(Entry { path, rel, size: if meta.is_dir() { 0 } else { meta.len() }, folder: meta.is_dir() });
    }
    Ok(out)
}

fn pack(files: &[Entry], dest: &Path, stop: &AtomicUsize) -> io::Result<()> {
    let file = fs::File::create_new(dest)?;
    let result = (|| {
        let mut writer = ZipWriter::new(file);
        for f in files {
            checked(stop)?;
            let name = f.rel.to_string_lossy().replace('\\', "/");
            let opts = SimpleFileOptions::default().large_file(f.size > u32::MAX as u64);
            if f.folder {
                writer.add_directory(name, opts).map_err(archive_error)?;
            } else {
                if !ordinary(&f.path)?.is_file() {
                    return Err(problem("原文件已变化"));
                }
                writer.start_file(name, opts).map_err(archive_error)?;
                let mut input = fs::File::open(&f.path)?;
                let mut buf = [0u8; 65536];
                let mut bytes = 0;
                loop {
                    checked(stop)?;
                    let n = input.read(&mut buf)?;
                    if n == 0 {
                        break;
                    }
                    writer.write_all(&buf[..n])?;
                    bytes += n as u64;
                }
                if bytes != f.size {
                    return Err(problem("打包时原文件大小发生变化"));
                }
            }
            next(stop)?;
        }
        writer.finish().map_err(archive_error)?.sync_all()
    })();
    if result.is_err() {
        let _ = fs::remove_file(dest);
    }
    result
}
fn extension(path: &Path) -> String {
    path.extension().and_then(|v| v.to_str()).unwrap_or("").to_lowercase()
}
fn classify(path: &Path) -> &'static str {
    match extension(path).as_str() {
        "png" | "gif" | "jpg" | "jpeg" | "tiff" | "bmp" | "svg" | "webp" | "ico" => "图片",
        "mp3" | "wav" | "mp4" | "mkv" | "mov" | "avi" | "aac" | "flac" => "音视频",
        "txt" | "pdf" | "doc" | "docx" | "pptx" | "xlsx" | "xls" | "ppt" | "csv" | "md" => "文档",
        "zip" | "7z" | "gz" | "rar" | "tar" => "压缩包",
        "rs" | "ts" | "js" | "java" | "xml" | "ini" | "sql" | "py" | "json" | "html" | "css" => "代码",
        _ => "其他",
    }
}

pub(crate) fn run(
    id: usize,
    m: usize,
    paths: &[&str],
    rule: &str,
    dest: Option<&Path>,
    stop: &AtomicUsize,
) -> io::Result<String> {
    if id == 109 && m == 1 {
        if paths.len() != 1 {
            return Err(problem("一次请选择一个 ZIP 包"));
        }
        return unzip(Path::new(paths[0]), dest, stop);
    }
    let target = dest.map(Path::canonicalize).transpose()?;
    let files = collect(paths, target.as_deref(), stop)?;
    let total = files.iter().map(|f| f.size as u128).sum::<u128>();
    let count = files.iter().filter(|f| !f.folder).count();
    let mut out = format!(
        "{count} 个文件，{} 个目录  ·  {:.2} MiB  ·  {total} 字节\n\n",
        files.len() - count,
        total as f64 / 1048576.
    );
    if id == 110 {
        let mut sizes = BTreeMap::<u64, Vec<&Entry>>::new();
        let mut unique = HashSet::new();
        for f in files.iter().filter(|f| !f.folder) {
            if unique.insert(f.path.canonicalize()?.to_string_lossy().to_lowercase()) {
                sizes.entry(f.size).or_default().push(f)
            }
        }
        let mut groups = 0;
        let mut savings = 0u128;
        for (size, entries) in sizes.into_iter().filter(|(_, v)| v.len() > 1) {
            let mut same = BTreeMap::<String, Vec<&Entry>>::new();
            for entry in entries {
                checked(stop)?;
                let hash = checksum(&entry.path.to_string_lossy(), stop)?;
                same.entry(hash).or_default().push(entry);
                next(stop)?;
            }
            for v in same.values().filter(|v| v.len() > 1) {
                groups += 1;
                savings += u128::from(size) * (v.len() - 1) as u128;
                if out.len() < 3_000_000 {
                    writeln!(out, "组 {groups} · 每份 {size} 字节").unwrap();
                    for entry in v {
                        if out.len() < 3_000_000 {
                            writeln!(out, "{}", entry.path.display()).unwrap()
                        }
                    }
                    out.push('\n')
                }
            }
        }
        return Ok(format!("重复 {groups} 组   重复内容 {:.2} MiB   仅列出，不删除\n{out}", savings as f64 / 1048576.));
    }
    if id == 111 {
        let mut kinds = BTreeMap::<String, (usize, u128)>::new();
        for f in files.iter().filter(|v| !v.folder) {
            let key = match m {
                1 => extension(&f.path),
                2 => f.path.to_string_lossy().into_owned(),
                _ => f
                    .rel
                    .components()
                    .nth(1)
                    .filter(|_| f.rel.components().count() > 2)
                    .map_or_else(|| "当前目录".to_owned(), |v| v.as_os_str().to_string_lossy().into_owned()),
            };
            let item = kinds.entry(if key.is_empty() { "无扩展名".into() } else { key }).or_default();
            item.0 += 1;
            item.1 += u128::from(f.size);
        }
        let mut list = kinds.into_iter().collect::<Vec<_>>();
        list.sort_by_key(|r| std::cmp::Reverse(r.1 .1));
        for (k, (n, size)) in list.into_iter().take(5000) {
            writeln!(out, "{:.2} MiB   {n} 项    {k}", size as f64 / 1048576.).unwrap();
            if out.len() > 3_000_000 {
                out.push_str("已截断过长列表");
                break;
            }
        }
        return Ok(out);
    }
    if id == 112 {
        out.clear();
        for f in files.iter().filter(|v| !v.folder) {
            let v = match m {
                0 => f.path.file_name(),
                1 => f.path.file_stem(),
                2 => Some(f.path.as_os_str()),
                _ => f.path.extension(),
            };
            writeln!(out, "{}", v.unwrap_or_default().to_string_lossy()).unwrap();
            if out.len() > 4_000_000 {
                return Err(problem("文件名列表超过 4 MB，请分批处理"));
            }
        }
        return Ok(out);
    }
    if id == 113 && m == 3 {
        let names = plan(paths, rule, false)?;
        return Ok(out + &rename(paths, &names, dest, stop)?);
    }
    let zip = id == 109 || m == 2;
    let mut seen = HashSet::new();
    let mut layout = vec![];
    for f in &files {
        let rel = if !zip && m == 1 {
            if f.folder {
                continue;
            }
            PathBuf::from(classify(&f.path)).join(f.path.file_name().unwrap())
        } else {
            f.rel.clone()
        };
        relative(&rel.to_string_lossy())?;
        if !seen.insert(rel.to_string_lossy().to_lowercase()) {
            return Err(problem("输出有重名，请分批或先用改名模式生成副本"));
        }
        if layout.len() < 1000 {
            writeln!(out, "{}    {} B", rel.display(), f.size).unwrap()
        }
        layout.push((f, rel));
    }
    if layout.len() > 1000 {
        out.push_str("仅预览前 1000 项，导出将包含全部内容。")
    }
    if let Some(d) = dest {
        if zip {
            pack(&files, &d.join("中转文件.zip"), stop)?
        } else {
            for (entry, rel) in layout {
                checked(stop)?;
                let to = d.join(&rel);
                if entry.folder {
                    fs::create_dir_all(&to)?
                } else {
                    if let Some(parent) = to.parent() {
                        fs::create_dir_all(parent)?
                    }
                    verified_copy(&entry.path, &to, None, stop)?;
                }
                next(stop)?;
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn archive_paths_and_roundtrip() {
        for name in ["../x", "a/../b", "c:/a", "a:1", "x/CON.txt", "/tmp", r"..\file", r"a\LPT1. "] {
            assert!(relative(name).is_err())
        }
        let tmp = std::env::temp_dir().join(format!("rack-zip-{}-{}", std::process::id(), now()));
        for name in ["来源/空", "打包", "解压", "分类"] {
            fs::create_dir_all(tmp.join(name)).unwrap();
        }
        for name in ["A.md", "B.txt"] {
            fs::write(tmp.join("来源").join(name), "示例").unwrap()
        }
        let stop = AtomicUsize::new(0);
        let source = tmp.join("来源").to_string_lossy().to_string();
        let ok = run(109, 0, &[&source], "", Some(&tmp.join("打包")), &stop).unwrap();
        assert!(ok.contains("2 个文件"));
        let archive = tmp.join("打包/中转文件.zip");
        unzip(&archive, Some(&tmp.join("解压")), &stop).unwrap();
        assert_eq!(fs::read(tmp.join("解压/来源/A.md")).unwrap(), "示例".as_bytes());
        assert!(tmp.join("解压/来源/空").is_dir());
        assert!(run(110, 0, &[&source], "", None, &stop).unwrap().contains("重复 1 组"));
        run(113, 1, &[&source], "", Some(&tmp.join("分类")), &stop).unwrap();
        assert!(tmp.join("分类/文档/B.txt").is_file());
        assert!(run(112, 1, &[&source], "", None, &stop).unwrap().contains("A"));
        assert!(run(111, 1, &[&source], "", None, &stop).unwrap().contains("md"));
    }
}
