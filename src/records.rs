//! 仅写入 Rust 独立数据目录。写盘失败时保留旧文件，并给出可恢复的错误。
use crate::{model::*, paint::Canvas};
use std::{
    collections::HashMap,
    fs, io,
    io::Write,
    path::{Path, PathBuf},
    time::SystemTime,
};
/// 独立目录只针对免安装副本，避免覆盖安装版资料或无意把资料存入程序升级目录。
#[cfg(windows)]
pub fn portable(exe: &Path, requested: bool) -> bool {
    !exe.with_file_name(".clothesrack-rust").is_file()
        && (requested || exe.with_file_name("ClothesRack.portable").is_file())
}
#[cfg(windows)]
pub fn root(portable: bool) -> io::Result<PathBuf> {
    let path = if portable {
        let dir = std::env::current_exe()?.with_file_name("PortableData");
        if dir.try_exists()? && is_link(&dir)? {
            return Err(io::Error::other("便携资料目录不能是链接"));
        }
        dir
    } else {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .ok_or_else(|| io::Error::other("无法定位本机数据目录"))?
            .join("ClothesRack-Rust")
    };
    fs::create_dir_all(path.join("Captures"))?;
    Ok(path)
}
#[cfg(target_os = "macos")]
pub(crate) use crate::macos::{portable, recognize, root};
fn is_link(path: &Path) -> io::Result<bool> {
    #[cfg(target_os = "macos")]
    use crate::macos::MetadataExt;
    #[cfg(windows)]
    use std::os::windows::fs::MetadataExt;
    Ok(fs::symlink_metadata(path)?.file_attributes() & 0x400 != 0)
}
/// 崩溃时仅记版本、时刻、模块和源码行号，绝不保存输入、堆栈参数或错误正文。
pub fn install_crash_log(root: &Path) {
    let folder = root.to_path_buf();
    std::panic::set_hook(Box::new(move |info| {
        let Some(loc) = info.location() else { return };
        let name = Path::new(loc.file()).file_name().and_then(|s| s.to_str()).unwrap_or("unknown");
        if name.len() > 64 || !name.bytes().all(|v| v.is_ascii_alphanumeric() || matches!(v, b'.' | b'_' | b'-')) {
            return;
        }
        let path = folder.join("crash.log");
        if path.exists() && (is_link(&path).unwrap_or(true) || fs::metadata(&path).map_or(true, |v| v.len() > 65000)) {
            return;
        }
        if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(f, "{} {} {} {}", now(), env!("CARGO_PKG_VERSION"), name, loc.line());
        }
    }));
}
pub fn crash_summary(root: &Path) -> String {
    let Ok(path) = legacy_file(root, "crash.log") else { return String::new() };
    if fs::metadata(&path).map_or(true, |m| m.len() > 66000) {
        return String::new();
    }
    let lines = fs::read_to_string(path).unwrap_or_default();
    let mut entries = vec![];
    for row in lines.lines().rev().take(4) {
        let parts: Vec<_> = row.split_whitespace().collect();
        if let [stamp, version, module, line] = &parts[..] {
            if stamp.parse::<u64>().is_ok()
                && version.len() <= 16
                && version.bytes().all(|c| c.is_ascii_digit() || c == b'.')
                && matches!(
                    *module,
                    "main.rs"
                        | "tools.rs"
                        | "update.rs"
                        | "native.rs"
                        | "paint.rs"
                        | "editor.rs"
                        | "stitch.rs"
                        | "pin.rs"
                        | "records.rs"
                        | "storage.rs"
                        | "model.rs"
                        | "files.rs"
                        | "desk.rs"
                        | "organize.rs"
                        | "batch.rs"
                        | "convert.rs"
                        | "record.rs"
                        | "media.rs"
                        | "sticky.rs"
                        | "translate.rs"
                        | "flow.rs"
                        | "demo.rs"
                        | "sheet.rs"
                        | "shot.rs"
                        | "extra.rs"
                        | "collection.rs"
                        | "graphics.rs"
                )
                && line.parse::<u32>().is_ok()
            {
                entries.push(format!("\r\n异常 {stamp}   {version}   {module} 第 {line} 行"));
            }
        }
    }
    entries.concat()
}
/// 1.x 迁移只拷贝指定数据目录中的普通文件，拒绝目录联接和越界引用。
pub fn legacy_file(dir: &Path, name: &str) -> io::Result<PathBuf> {
    #[cfg(target_os = "macos")]
    use crate::macos::MetadataExt;
    #[cfg(windows)]
    use std::os::windows::fs::MetadataExt;
    if name.is_empty() || name.contains(['/', '\\', ':']) || matches!(name, "." | "..") {
        return Err(io::Error::other("旧版文件名无效"));
    }
    let file = dir.join(name);
    if fs::symlink_metadata(dir)?.file_attributes() & 0x400 != 0
        || fs::symlink_metadata(&file)?.file_attributes() & 0x400 != 0
        || !file.is_file()
    {
        return Err(io::Error::other("旧版资料含有链接或无效文件"));
    }
    Ok(file)
}
/// 引用同一张图的篮子、杆和锁定项只复制一次。手动文件和软件保留原路径。
pub fn copy_legacy_images(source: &Path, archive: &Path, state: &mut State) -> io::Result<usize> {
    let captures = source.join("Captures");
    let mut mapped = HashMap::<String, String>::new();
    let copies = archive.join("Images");
    fs::create_dir(&copies)?;
    let mut relocate = |path: &mut String| -> io::Result<()> {
        let p = Path::new(path);
        // 将旧 Windows 盘符视作来源标识，只允许从用户选择的 Captures 目录按单个文件名复制。
        #[cfg(target_os = "macos")]
        let windows_name = path.rsplit_once('\\').filter(|(dir, _)| dir.ends_with("\\Captures")).map(|(_, file)| file);
        #[cfg(windows)]
        let windows_name: Option<&str> = None;
        if p.parent() != Some(captures.as_path()) && windows_name.is_none() || !is_image(path) {
            return Ok(());
        }
        if let Some(replacement) = mapped.get(path) {
            *path = replacement.clone();
            return Ok(());
        }
        let name = windows_name
            .or_else(|| p.file_name().and_then(|v| v.to_str()))
            .ok_or_else(|| io::Error::other("旧版图片路径无效"))?;
        let from = legacy_file(&captures, name)?;
        let dest = copies.join(name);
        if !dest.exists() {
            fs::copy(&from, &dest)?;
            if fs::metadata(&from)?.len() != fs::metadata(&dest)?.len() {
                return Err(io::Error::other("复制图片字节数不符"));
            }
        }
        let replacement = dest.to_string_lossy().into_owned();
        mapped.insert(path.clone(), replacement.clone());
        *path = replacement;
        Ok(())
    };
    for p in &mut state.images {
        relocate(p)?
    }
    for scene in &mut state.scenes {
        for item in scene.rods.iter_mut().flat_map(|r| &mut r.items).chain(&mut scene.locked) {
            if let Item::Image(p) = item {
                relocate(p)?
            }
        }
    }
    for (old, new) in &mapped {
        if let Some(stamp) = state.image_added.remove(old) {
            state.image_added.insert(new.clone(), stamp);
        }
        if state.screenshots.remove(old) {
            state.screenshots.insert(new.clone());
        }
    }
    Ok(mapped.len())
}
/// 只统计本应用管理的文件，跳过符号链接与目录联接，不遍历挂载的外部目标。
pub fn usage(root: &Path) -> io::Result<[u64; 6]> {
    visit_data(root, |_, _, _| Ok(()))
}
/// 磁盘提醒与文件清单共用一次遍历，确保子目录、本机配置文件和分类大小一致。
pub(crate) fn visit_data(
    root: &Path,
    mut visit: impl FnMut(usize, &Path, &fs::Metadata) -> io::Result<()>,
) -> io::Result<[u64; 6]> {
    #[cfg(target_os = "macos")]
    use crate::macos::MetadataExt;
    #[cfg(windows)]
    use std::os::windows::fs::MetadataExt;
    let mut total = [0; 6];
    let mut dirs = vec![(root.to_owned(), 5usize)];
    while let Some((dir, group)) = dirs.pop() {
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let m = entry.metadata()?;
            if m.file_attributes() & 0x400 != 0 {
                continue;
            }
            if m.is_dir() {
                let k = if dir != root {
                    group
                } else {
                    match entry.file_name().to_str().unwrap_or("") {
                        "Captures" => 0,
                        "Imported" => 1,
                        "Pins" => 2,
                        "Backups" => 3,
                        "Updates" => 4,
                        _ => 5,
                    }
                };
                dirs.push((entry.path(), k))
            } else {
                visit(group, &entry.path(), &m)?;
                total[group] += m.len()
            }
        }
    }
    Ok(total)
}
/// 批量识别共用一个隐藏的系统进程，文件路径仅经标准输入传入，不拼接命令行。
#[cfg(windows)]
pub fn recognize(paths: Vec<String>, tx: std::sync::mpsc::SyncSender<(String, Option<String>)>) -> io::Result<()> {
    use std::{
        io::{BufRead, BufReader},
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };
    let system = std::env::var_os("SystemRoot").ok_or_else(|| io::Error::other("找不到 Windows 目录"))?;
    let mut child = Command::new(PathBuf::from(system).join("System32/WindowsPowerShell/v1.0/powershell.exe"))
        .args(["-NoProfile", "-NonInteractive", "-Command", include_str!("../tools/ocr.ps1")])
        .env_remove("CLOTHESRACK_OCR_WIDTH")
        .env_remove("CLOTHESRACK_OCR_HEIGHT")
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let result = (|| -> io::Result<()> {
        let mut input = child.stdin.take().unwrap();
        let mut reader = BufReader::new(child.stdout.take().unwrap());
        for path in paths {
            if path.contains(['\n', '\r', '\0']) || !Path::new(&path).is_absolute() {
                continue;
            }
            writeln!(input, "{path}")?;
            input.flush()?;
            let mut line = String::new();
            if reader.read_line(&mut line)? == 0 {
                return Err(io::Error::other("请检查系统 OCR 语言包"));
            }
            let text = line.strip_prefix("OK ").map(|v| serde_json::from_str::<String>(v.trim_end())).transpose()?;
            if tx.send((path, text)).is_err() {
                break;
            }
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = child.kill();
    }
    let status = child.wait()?;
    result?;
    if !status.success() {
        return Err(io::Error::other("系统文字识别未完成"));
    }
    Ok(())
}

/// 识别时只传选区的 BGRA 和尺寸。工作线程走匿名管道，未授权的选区不会经过磁盘或索引。
#[derive(serde::Deserialize)]
struct Word {
    text: String,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}
#[derive(serde::Deserialize)]
struct Line {
    text: String,
    words: Vec<Word>,
}
pub struct Recognized {
    pub text: String,
    pub masks: Vec<crate::Area>,
    /// OCR 原始行和坐标仅留在本次识别内存，供脱敏复核与译文排版使用。
    pub regions: Vec<(crate::Area, String)>,
}
pub fn recognize_selection(pixels: Vec<u32>, w: i32, h: i32, table: bool) -> io::Result<Recognized> {
    if w <= 0 || h <= 0 || w > 4096 || h > 4096 || pixels.len() != (w * h) as usize {
        return Err(io::Error::other("识别选区无效"));
    }
    #[cfg(windows)]
    let lines = {
        use std::{
            os::windows::process::CommandExt,
            process::{Command, Stdio},
        };
        let system = std::env::var_os("SystemRoot").ok_or_else(|| io::Error::other("找不到 Windows 目录"))?;
        let mut child = Command::new(PathBuf::from(system).join("System32/WindowsPowerShell/v1.0/powershell.exe"))
            .args(["-NoProfile", "-NonInteractive", "-Command", include_str!("../tools/ocr.ps1")])
            .env("CLOTHESRACK_OCR_WIDTH", w.to_string())
            .env("CLOTHESRACK_OCR_HEIGHT", h.to_string())
            .creation_flags(0x08000000)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        // Windows 为小端，画布内存原生就是 WinRT 需要的预乘 BGRA。
        let bytes = unsafe { std::slice::from_raw_parts(pixels.as_ptr().cast::<u8>(), pixels.len() * 4) };
        let written = child.stdin.take().unwrap().write_all(bytes);
        drop(pixels);
        let output = child.wait_with_output()?;
        if !output.status.success() || written.is_err() || output.stdout.len() > 16 * 1024 * 1024 {
            return Err(io::Error::other("本机选区识别失败，请检查 Windows 文字识别语言包"));
        }
        let lines: Vec<Line> = serde_json::from_slice(&output.stdout).map_err(|_| io::Error::other("识别结果无效"))?;
        lines
    };
    #[cfg(target_os = "macos")]
    let lines: Vec<Line> = serde_json::from_slice(&crate::macos::ocr(&pixels, w, h)?)
        .map_err(|_| io::Error::other("本机 OCR 数据无效"))?;
    let raw = lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\r\n");
    let mut words: Vec<_> = lines.into_iter().flat_map(|l| l.words).collect();
    words.retain(|v| v.w > 0 && v.h > 0 && v.x >= 0 && v.y >= 0 && v.x < w && v.y < h && v.w <= w && v.h <= h);
    words.sort_unstable_by_key(|v| v.y + v.h / 2);
    let mut rows: Vec<Vec<Word>> = vec![];
    for word in words {
        let same = rows.last().is_some_and(|row| {
            let a = &row[0];
            (word.y + word.h / 2 - a.y - a.h / 2).abs() <= a.h.max(word.h) / 2
        });
        if !same {
            rows.push(vec![])
        }
        rows.last_mut().unwrap().push(word);
    }
    let mut masks = vec![];
    let mut regions = vec![];
    let mut cells = vec![];
    for row in &mut rows {
        row.sort_by_key(|v| v.x);
        let joined = row.iter().map(|v| v.text.as_str()).collect::<String>();
        {
            let x = row.iter().map(|v| v.x).min().unwrap().saturating_sub(5).max(0);
            let y = row.iter().map(|v| v.y).min().unwrap().saturating_sub(4).max(0);
            let right = row.iter().map(|v| v.x + v.w).max().unwrap() + 5;
            let bottom = row.iter().map(|v| v.y + v.h).max().unwrap() + 4;
            let area = crate::rect(x, y, right.min(w) - x, bottom.min(h) - y);
            if private_line(&joined) {
                masks.push(area)
            }
            let text = row.iter().map(|v| v.text.as_str()).collect::<Vec<_>>().join(" ");
            regions.push((area, text));
        }
        if !table {
            continue;
        }
        let mut parts: Vec<(i32, String)> = vec![];
        let mut end = 0;
        for v in row {
            let gap = v.x - end;
            if parts.is_empty() || gap > v.h.max(8) {
                parts.push((v.x, String::new()))
            } else if gap > v.h / 5 && v.text.is_ascii() {
                parts.last_mut().unwrap().1.push(' ');
            }
            parts.last_mut().unwrap().1.push_str(&v.text);
            end = v.x + v.w;
        }
        cells.push(parts);
    }
    // 使用列最完整的一行作参照，空缺处补制表符，保留后续列的位置。
    let text = if table {
        let cols =
            cells.iter().max_by_key(|r| r.len()).map(|r| r.iter().map(|p| p.0).collect::<Vec<_>>()).unwrap_or_default();
        cells
            .into_iter()
            .map(|row| {
                let mut out = Vec::new();
                for (x, mut text) in row {
                    while out.len() + 1 < cols.len() && x > (cols[out.len()] + cols[out.len() + 1]) / 2 {
                        out.push(String::new())
                    }
                    if text.trim_start().starts_with(['=', '-', '+', '@']) {
                        text.insert(0, '\'')
                    }
                    out.push(text)
                }
                out.resize(cols.len().max(out.len()), String::new());
                out.join("\t")
            })
            .collect::<Vec<_>>()
            .join("\r\n")
    } else {
        raw
    };
    Ok(Recognized { text, masks, regions })
}

/// 本机规则不允许运行脚本，限制编译规模并同时兼容 OCR 拆字。
pub fn mask_patterns(rules: &[String]) -> io::Result<regex::RegexSet> {
    if rules.len() > 12 || rules.iter().any(|p| p.len() > 300) {
        return Err(io::Error::other("最多 12 条规则，每条不超过 300 字节"));
    }
    let patterns = regex::RegexSetBuilder::new(rules)
        .size_limit(1024 * 1024)
        .dfa_size_limit(1024 * 1024)
        .build()
        .map_err(|_| io::Error::other("正则无效或过于复杂，未更改原规则"))?;
    if patterns.is_match("") {
        return Err(io::Error::other("正则不能匹配空字符串"));
    }
    Ok(patterns)
}
impl Recognized {
    pub fn add_masks(&mut self, rules: &[String]) -> io::Result<()> {
        if rules.is_empty() {
            return Ok(());
        }
        let patterns = mask_patterns(rules)?;
        for (area, line) in &self.regions {
            if !self.masks.contains(area)
                && (patterns.is_match(line) || patterns.is_match(&line.split_whitespace().collect::<String>()))
            {
                self.masks.push(*area)
            }
        }
        self.masks.sort_by_key(|r| r.y);
        Ok(())
    }
    /// 编号关联原始坐标，不用用户编辑后的正文反查，以免相同的文字遮错行。
    pub fn review(&self, selection: &str) -> Vec<crate::Area> {
        let mut chosen = Vec::new();
        for line in selection.lines() {
            let Some(index) = line
                .trim_start()
                .strip_prefix("[x]")
                .and_then(|s| s.split_whitespace().next())
                .and_then(|n| n.parse::<usize>().ok())
                .and_then(|i| i.checked_sub(1))
            else {
                continue;
            };
            if let Some(&area) = self.masks.get(index) {
                if !chosen.contains(&area) {
                    chosen.push(area)
                }
            }
        }
        chosen
    }
}

fn private_line(s: &str) -> bool {
    let text = s.trim().to_ascii_lowercase();
    if sensitive(&text)
        || text.contains('@') && text.contains('.')
        || ["密码", "验证码", "口令", "手机号", "身份证", "password", "secret", "token", "apikey", "verificationcode"]
            .iter()
            .any(|p| text.contains(p))
    {
        return true;
    }
    let mut digits = 0;
    for c in text.chars() {
        if c.is_ascii_digit() {
            digits += 1;
            if digits >= 7 {
                return true;
            }
        } else if !c.is_whitespace() && !matches!(c, '-' | '(' | ')') {
            digits = 0
        }
    }
    false
}

type SearchCache = HashMap<String, (u64, u128, String)>;
fn image_stamp(p: &str) -> Option<(u64, u128)> {
    let meta = fs::metadata(p).ok()?;
    let at = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
    Some((meta.len(), at))
}
/// 索引默认关闭。只缓存仍在篮子中的图片，在重新读取时校验文件大小和最后修改时间。
pub fn load_ocr(root: &Path, state: &State) -> io::Result<HashMap<String, String>> {
    let file = root.join("ocr.json");
    if !state.ocr_cache || !file.try_exists()? {
        return Ok(HashMap::new());
    }
    if fs::metadata(&file)?.len() > 32 * 1024 * 1024 {
        return Err(io::Error::other("索引超过 32 MiB"));
    }
    let allowed: std::collections::HashSet<_> = state.images.iter().collect();
    let cache: SearchCache = serde_json::from_slice(&fs::read(file)?)?;
    Ok(cache
        .into_iter()
        .filter_map(|(p, (size, time, text))| {
            (allowed.contains(&p) && image_stamp(&p) == Some((size, time))).then_some((p, text))
        })
        .collect())
}
pub fn cache_ocr(root: &Path, enabled: bool, values: &HashMap<String, String>) -> io::Result<()> {
    let file = root.join("ocr.json");
    let temp = root.join("ocr.json.tmp");
    if !enabled || values.is_empty() {
        for path in [file, temp] {
            if path.try_exists()? {
                fs::remove_file(path)?
            }
        }
        return Ok(());
    }
    let mut budget = 28 * 1024 * 1024usize;
    let mut cache = SearchCache::new();
    for (p, text) in values {
        let size = p.len() + text.len() + 64;
        if size > budget {
            break;
        }
        if let Some((len, time)) = image_stamp(p) {
            cache.insert(p.clone(), (len, time, text.clone()));
            budget -= size;
        }
    }
    let data = serde_json::to_vec(&cache)?;
    if data.len() > 32 * 1024 * 1024 {
        return Err(io::Error::other("索引过大"));
    }
    fs::write(&temp, data)?;
    fs::rename(temp, file)
}

pub fn log(root: &Path, event: &str) {
    let p = root.join("runtime.log");
    if fs::metadata(&p).is_ok_and(|m| m.len() > 1024 * 1024) {
        let _ = fs::rename(&p, root.join("previous.log"));
    }
    if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(p) {
        let _ = writeln!(file, "{} {event}", now());
    }
}
pub fn save_picture(root: &Path, img: &Canvas) -> io::Result<String> {
    store_png(root, &img.png()?)
}
/// 每个截图先写入独占临时文件，避免保存失败后留下截断的 PNG。
pub fn store_png(root: &Path, png: &[u8]) -> io::Result<String> {
    let dir = root.join("Captures");
    fs::create_dir_all(&dir)?;
    store_png_in(&dir, png)
}
/// 场景目录由本机显式选择。丢失时保留选区并允许另存，不暗中改写其他位置。
pub fn store_png_in(dir: &Path, png: &[u8]) -> io::Result<String> {
    if is_link(dir)? {
        return Err(io::Error::other("截图保存目录不能是链接"));
    }
    let mut id = now();
    let p = loop {
        let name = dir.join(format!("截图_{id}.png"));
        if !name.exists() {
            break name;
        }
        id += 1
    };
    let temp = p.with_extension("partial");
    let mut f = fs::File::create_new(&temp)?;
    let result = f.write_all(png).and_then(|_| f.flush());
    drop(f);
    // Windows 用不覆盖的移动提交；外部目录中重名时不能替换用户原件。
    if let Err(e) = result.and_then(|_| {
        #[cfg(windows)]
        {
            let ok = unsafe {
                windows_sys::Win32::Storage::FileSystem::MoveFileW(
                    crate::model::wide(&temp.to_string_lossy()).as_ptr(),
                    crate::model::wide(&p.to_string_lossy()).as_ptr(),
                )
            };
            if ok == 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        }
        #[cfg(target_os = "macos")]
        {
            crate::macos::move_new(&temp, &p)
        }
    }) {
        let _ = fs::remove_file(&temp);
        return Err(e);
    }
    Ok(p.to_string_lossy().into_owned())
}
/// 正常提交的主文件优先，恢复时先使用最近备份，首次保存被中断时还可采用完整的临时文件。
pub fn load(root: &Path) -> io::Result<State> {
    let path = root.join("state.json");
    let backup = root.join("state.backup");
    let pending = root.join("state.json.tmp");
    if !path.try_exists()? && !backup.try_exists()? && !pending.try_exists()? && snapshots(root)?.is_empty() {
        return Ok(State::default());
    }
    match State::read(&path, false) {
        Ok(s) => Ok(s),
        Err(e) => {
            let (s, source) = if let Ok(s) = State::read(&backup, false) {
                (s, "备份")
            } else if let Ok(s) = State::read(&pending, false) {
                (s, "完整临时文件")
            } else if let Some(s) = snapshots(root)?.into_iter().find_map(|p| State::read(&p, false).ok()) {
                (s, "每日快照")
            } else {
                return Err(io::Error::other(format!("读取配置失败，原文件已保留。{e}")));
            };
            if path.try_exists()? {
                fs::copy(&path, root.join(format!("state-{}.damaged", now())))?;
            }
            if pending.try_exists()? {
                fs::rename(&pending, root.join(format!("state-{}.pending", now())))?;
            }
            s.save(&path)?;
            log(root, &format!("配置恢复 来源={source} 图片数={} 场景数={}", s.images.len(), s.scenes.len()));
            Ok(s)
        }
    }
}
/// 仅识别本程序创建的日期文件，遇到目录联接或符号链接拒绝写入及清理。
pub fn snapshots(root: &Path) -> io::Result<Vec<PathBuf>> {
    #[cfg(target_os = "macos")]
    use crate::macos::MetadataExt;
    #[cfg(windows)]
    use std::os::windows::fs::MetadataExt;
    let dir = root.join("Backups");
    if !dir.try_exists()? {
        return Ok(vec![]);
    }
    if fs::symlink_metadata(&dir)?.file_attributes() & 0x400 != 0 {
        return Err(io::Error::other("备份目录不能是链接"));
    }
    let mut files = vec![];
    for entry in fs::read_dir(&dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(date) = name.to_str().and_then(|s| s.strip_prefix("daily-")).and_then(|s| s.strip_suffix(".json"))
        else {
            continue;
        };
        if crate::valid_date(date) && entry.file_type()?.is_file() {
            files.push(legacy_file(&dir, &name.to_string_lossy())?)
        }
    }
    files.sort_unstable_by(|a, b| b.cmp(a));
    Ok(files)
}
/// 每个本地自然日只生成一份 JSON，保留最近 7 天有实际运行的快照。
pub fn daily(root: &Path, day: &str) -> io::Result<()> {
    if !crate::valid_date(day) {
        return Err(io::Error::other("备份日期无效"));
    }
    let dir = root.join("Backups");
    fs::create_dir_all(&dir)?;
    let mut list = snapshots(root)?;
    let dest = dir.join(format!("daily-{day}.json"));
    if dest.try_exists()? {
        return Ok(());
    }
    let current = legacy_file(root, "state.json")?;
    let state = State::read(&current, false)?;
    if !state.daily_backup {
        return Ok(());
    }
    let pending = dir.join(format!("daily-{day}-{}.partial", now()));
    let mut tmp = fs::OpenOptions::new().create_new(true).write(true).open(&pending)?;
    tmp.write_all(&serde_json::to_vec(&state)?)?;
    tmp.sync_all()?;
    drop(tmp);
    fs::rename(pending, &dest)?;
    list.insert(0, dest);
    for p in list.into_iter().skip(7) {
        fs::remove_file(p)?;
    }
    log(root, &format!("每日记录备份完成 日期={day}"));
    Ok(())
}
/// 仅合并遗漏记录和仍存在的图片，保留当前编辑、偏好及场景，不从旧文件继承删除权限。
pub fn restore_records(current: &mut State, old: State) -> (usize, usize, usize) {
    use std::collections::HashSet;
    let mut ids: HashSet<_> = current.texts.iter().map(|n| n.id.clone()).collect();
    let mut images: HashSet<_> = current.images.iter().cloned().collect();
    let (mut notes, mut pics, mut lost) = (0, 0, 0);
    for n in old.texts {
        if ids.insert(n.id.clone()) {
            let item = Item::Note(n.id.clone());
            if old.favorites.contains(&item) {
                current.favorites.insert(item);
            }
            current.texts.push(n);
            notes += 1;
        }
    }
    for path in old.images {
        if !images.insert(path.clone()) {
            continue;
        }
        if !Path::new(&path).is_file() {
            lost += 1;
            continue;
        }
        let item = Item::Image(path.clone());
        if old.favorites.contains(&item) {
            current.favorites.insert(item);
        }
        if old.screenshots.contains(&path) {
            current.screenshots.insert(path.clone());
        }
        if let Some(title) = old.labels.get(&path) {
            current.labels.insert(path.clone(), title.clone());
        }
        if let Some(mut a) = old.annotations.get(&path).cloned() {
            a.alarm = 0;
            if a.active() {
                current.annotations.insert(path.clone(), a);
            }
        }
        if let Some(tag) = old.tags.get(&path) {
            current.tags.insert(path.clone(), tag.clone());
        }
        // 从备份主动找回视作重新加入，避免过期策略在下一轮立即清掉恢复项。
        current.image_added.insert(path.clone(), now());
        current.images.push(path);
        pics += 1;
    }
    (notes, pics, lost)
}
/// 仅对自动采集过滤。显式编辑、手动粘贴和复制保留用户意图。
pub fn sensitive(text: &str) -> bool {
    let lower = text.trim().to_ascii_lowercase();
    let digits = lower.bytes().filter(u8::is_ascii_digit).count();
    if (lower.starts_with("sk-") && lower.len() > 18 && !lower.contains(char::is_whitespace))
        || (lower.starts_with("eyj")
            && lower.matches('.').count() == 2
            && lower.len() > 32
            && !lower.contains(char::is_whitespace))
    {
        return true;
    }
    if (4..=8).contains(&digits) && lower.len() == digits {
        return true;
    }
    if digits >= 4
        && [
            "验证码",
            "动态码",
            "校验码",
            "一次性密码",
            "verification code",
            "one-time",
            " otp",
            "otp:",
            "security code",
        ]
        .iter()
        .any(|v| lower.contains(v))
    {
        return true;
    }
    [
        "password=",
        "password:",
        "密码：",
        "密码:",
        "bearer ",
        "-----begin private key",
        "-----begin rsa private key",
        "-----begin openssh private key",
        "ghp_",
        "github_pat_",
        "api_key=",
        "access_token=",
    ]
    .iter()
    .any(|v| lower.contains(v))
}
pub fn save(root: &Path, s: &State) -> io::Result<()> {
    let path = root.join("state.json");
    if path.try_exists()? {
        let temp = root.join("state.backup.tmp");
        fs::copy(&path, &temp)?;
        fs::rename(temp, root.join("state.backup"))?;
    }
    s.save(&path)
}
/// 整帧像素参与去重，单像素变化也应被保留。目录图片在工作线程计算后只传路径与指纹。
pub fn fingerprint(img: &Canvas) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    (img.w, img.h, img.pixels()).hash(&mut h);
    h.finish()
}
/// 文件夹变化时才枚举。首次建立快照不导入历史文件，等待写入稳定后再去重。
#[derive(Default)]
pub struct Watch {
    dir: PathBuf,
    stamp: Option<SystemTime>,
    pub offline: bool,
    waiting_since: Option<SystemTime>,
    known: HashMap<PathBuf, SystemTime>,
    pending: HashMap<PathBuf, u8>,
}
impl Watch {
    /// 目录无变化且没有重试任务时不创建工作线程。
    pub fn changed(&self, folder: &Path) -> bool {
        if !self.pending.is_empty() {
            return true;
        }
        match fs::metadata(folder).and_then(|m| m.modified()) {
            Ok(stamp) => self.offline || self.dir != folder || self.stamp != Some(stamp),
            Err(_) => self.waiting_since.is_none(),
        }
    }
    #[cfg(any(windows, test))]
    pub fn poll(&mut self, folder: &Path, enabled: bool) -> Vec<(PathBuf, u64)> {
        self.poll_images(folder, enabled, |_| true)
    }
    pub fn poll_images(&mut self, folder: &Path, enabled: bool, accept: fn(&Path) -> bool) -> Vec<(PathBuf, u64)> {
        let mut out = vec![];
        if !enabled {
            self.stamp = None;
            self.pending.clear();
            self.waiting_since = None;
            self.offline = false;
            return out;
        }
        // 首次启动时目录未创建是正常情况。中断时保留上次快照，重连后按文件时间补收。
        let Ok(stamp) = fs::metadata(folder).and_then(|m| m.modified()) else {
            if self.stamp.is_some() {
                self.offline = true
            }
            self.waiting_since.get_or_insert_with(SystemTime::now);
            return out;
        };
        if self.offline || self.stamp != Some(stamp) || self.dir != folder {
            let Ok(files) = fs::read_dir(folder) else {
                self.offline = self.stamp.is_some();
                self.waiting_since.get_or_insert_with(SystemTime::now);
                return out;
            };
            let mut map = HashMap::new();
            for f in files.flatten() {
                let p = f.path();
                if !is_image(&p.to_string_lossy()) || !accept(&p) {
                    continue;
                }
                let Ok(time) = f.metadata().and_then(|m| m.modified()) else { continue };
                if (self.stamp.is_some() && self.dir == folder && self.known.get(&p) != Some(&time))
                    || (self.stamp.is_none() && self.waiting_since.is_some_and(|start| time >= start))
                {
                    self.pending.insert(p.clone(), 0);
                }
                map.insert(p, time);
            }
            self.offline = false;
            self.waiting_since = None;
            self.dir = folder.into();
            self.stamp = Some(stamp);
            self.known = map;
        }
        self.pending.retain(|p, tries| {
            if out.len() >= 8 {
                return true;
            }
            *tries = tries.saturating_add(1);
            if !self.known.contains_key(p) || !accept(p) {
                return false;
            }
            if let Ok(image) = Canvas::load(&p.to_string_lossy(), 32768) {
                if fs::metadata(p).and_then(|m| m.modified()).ok().as_ref() != self.known.get(p) {
                    self.known.remove(p);
                    self.stamp = Some(std::time::UNIX_EPOCH);
                    return *tries < 8;
                }
                out.push((p.clone(), fingerprint(&image)));
                false
            } else {
                *tries < 8
            }
        });
        out.sort_by_key(|(p, _)| self.known.get(p).copied());
        out
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rules_match_ocr_words_and_review_by_index() {
        let (a, b) = (crate::rect(1, 1, 20, 8), crate::rect(1, 13, 20, 8));
        let mut result = Recognized {
            text: String::new(),
            regions: vec![(a, "Internal 123".into()), (b, "内 部 编 号".into())],
            masks: vec![b],
        };
        result.add_masks(&[r"Internal\s+\d+".into(), "内部编号".into()]).unwrap();
        assert_eq!(result.masks, vec![a, b]);
        assert_eq!(result.review("[ ] 1 keep\n[x] 2 mask\n[x] 2 repeat\n[x] 0\n[x] 3"), vec![b]);
        assert!(mask_patterns(&["[".into()]).is_err() && mask_patterns(&[".*".into()]).is_err());
        assert_eq!(crate::launcher::category("select a from b"), "SQL");
        assert_eq!(crate::launcher::category(r#"{"v":true}"#), "JSON");
        assert_eq!(crate::launcher::category("hello"), "");
    }
    #[test]
    fn backup_disabled_daily_retention_restore_and_recover() {
        let root = std::env::temp_dir().join(format!("Rack-snap-{}-{}", std::process::id(), now()));
        fs::create_dir_all(&root).unwrap();
        let mut state = State::default();
        assert!(!state.daily_backup);
        state.add_text("原文 {{编号}}".into()).unwrap();
        state.texts[0].template_number = Some(12);
        let file = root.join("example.png");
        fs::write(&file, b"sample").unwrap();
        state.collect(file.to_string_lossy().into_owned(), true, false);
        state.collect(root.join("missing.png").to_string_lossy().into_owned(), true, false);
        save(&root, &state).unwrap();
        daily(&root, "2026-12-01").unwrap();
        assert!(snapshots(&root).unwrap().is_empty());
        state.daily_backup = true;
        save(&root, &state).unwrap();
        fs::write(root.join("Backups/个人文件.json"), b"private").unwrap();
        for n in 1..=9 {
            daily(&root, &format!("2026-12-{n:02}")).unwrap()
        }
        let list = snapshots(&root).unwrap();
        assert_eq!(list.len(), 7);
        assert!(list[0].ends_with("daily-2026-12-09.json"));
        assert!(root.join("Backups/个人文件.json").is_file());
        let mut live = State::default();
        assert_eq!(restore_records(&mut live, state.clone()), (1, 1, 1));
        assert!(live.owned.is_empty());
        assert_eq!(live.texts[0].template_number, Some(12));
        live.texts[0].template_number = Some(14);
        live.texts[0].content = "后来编辑".into();
        assert_eq!(restore_records(&mut live, state.clone()), (0, 0, 1));
        assert_eq!(live.texts[0].content, "后来编辑");
        assert_eq!(live.texts[0].template_number, Some(14));
        for p in ["state.json", "state.backup", "Backups/daily-2026-12-09.json"] {
            fs::write(root.join(p), b"{").unwrap();
        }
        assert_eq!(load(&root).unwrap(), state);
    }
    #[test]
    fn clipboard_duplicate_and_filter() {
        let mut state = State::default();
        let id = state.add_text("第一条".into()).unwrap();
        state.add_text("第二条".into());
        assert_eq!(state.add_text("第一条".into()), Some(id.clone()));
        assert_eq!(state.texts[0].id, id);
        assert_eq!(state.texts.len(), 2);
        for input in ["123456", "验证码为 135790", "password=example", "Bearer example", "一次性密码 4567"] {
            assert!(sensitive(input))
        }
        for input in ["记得填写验证码", "周末去超市", "版本 2.4.0"] {
            assert!(!sensitive(input))
        }
    }
    #[test]
    fn original_protection() {
        let root = std::env::temp_dir().join(format!("Rack-fixtures-{}-{}", std::process::id(), now()));
        fs::create_dir_all(root.join("Captures")).unwrap();
        let mut s = State::default();
        for (path, owned, allowed) in [
            ("Captures/截图_41.png", true, true),
            ("Captures/截图_42.png", false, false),
            ("Captures/普通图片.png", true, false),
            ("截图_43.png", true, false),
        ] {
            let p = root.join(path);
            fs::write(&p, b"fixture").unwrap();
            let item = Item::Image(p.to_string_lossy().into_owned());
            s.collect(item.path().to_owned(), owned, true);
            assert_eq!(s.can_recycle(&root, &item), allowed);
            if allowed {
                save(&root, &s).unwrap();
                let imported = State::read(&root.join("state.json"), true).unwrap();
                assert!(!imported.can_recycle(&root, &item));
            }
            s.forget(&[item]);
            assert!(p.exists())
        }
    }
    #[test]
    fn watcher_recovers_silently() {
        let _rt = crate::paint::Runtime::start().unwrap();
        let root = std::env::temp_dir().join(format!("ClothesRack-Watch-{}-{}", std::process::id(), now()));
        let dir = root.join("Screenshots");
        let mut w = Watch::default();
        assert!(w.poll(&dir, true).is_empty() && !w.offline);
        fs::create_dir_all(&dir).unwrap();
        let img = Canvas::new(16, 16).unwrap();
        let first = dir.join("第一张.png");
        img.save(&first).unwrap();
        assert_eq!(w.poll(&dir, true), vec![(first.clone(), fingerprint(&img))]);
        assert!(w.poll(&dir, true).is_empty());
        // 同一临时根目录模拟挂载点消失，恢复前写入一张新的截图。
        let offline = root.join("Offline");
        fs::rename(&dir, &offline).unwrap();
        assert!(w.poll(&dir, true).is_empty() && w.offline);
        img.save(&offline.join("补收.png")).unwrap();
        fs::rename(&offline, &dir).unwrap();
        assert_eq!(w.poll(&dir, true), vec![(dir.join("补收.png"), fingerprint(&img))]);
        assert!(!w.offline);
        assert!(w.poll(&dir, false).is_empty());
        img.save(&dir.join("专注期间.png")).unwrap();
        assert!(w.poll(&dir, true).is_empty());
        assert!(usage(&root).unwrap().iter().sum::<u64>() > 0)
    }
    #[test]
    fn interrupted_first_save() {
        let root = std::env::temp_dir().join(format!("Rack-new-{}-{}", std::process::id(), now()));
        fs::create_dir(&root).unwrap();
        let mut s = State::default();
        s.add_text("完整首份".into());
        fs::write(root.join("state.json.tmp"), serde_json::to_vec(&s).unwrap()).unwrap();
        assert_eq!(load(&root).unwrap(), s);
        assert_eq!(load(&root).unwrap(), s);
        fs::write(root.join("state.json"), b"{").unwrap();
        assert!(load(&root).is_err());
        assert_eq!(fs::read(root.join("state.json")).unwrap(), b"{");
    }
    #[test]
    fn recognition_cache_is_opt_in_and_discards_changed_images() {
        let dir = std::env::temp_dir().join(format!("cr-index-{}-{}", std::process::id(), now()));
        fs::create_dir(&dir).unwrap();
        let image = dir.join("index.png");
        let key = image.to_string_lossy().into_owned();
        fs::write(&image, b"sample").unwrap();
        let mut s = State { images: vec![key.clone()], ..State::default() };
        let values = HashMap::from([(key.clone(), "合成".to_string())]);
        cache_ocr(&dir, false, &values).unwrap();
        assert!(!dir.join("ocr.json").exists());
        s.ocr_cache = true;
        cache_ocr(&dir, true, &values).unwrap();
        assert_eq!(load_ocr(&dir, &s).unwrap(), values);
        fs::write(&image, b"replacement").unwrap();
        assert!(load_ocr(&dir, &s).unwrap().is_empty());
        cache_ocr(&dir, false, &values).unwrap();
        assert!(!dir.join("ocr.json").exists());
        assert!(
            private_line("测试 test@example.invalid")
                && private_line("示例 138 0000 0000")
                && !private_line("日期2026")
        );
    }
    #[test]
    fn interrupted_snapshot() {
        let root = std::env::temp_dir().join(format!("Rack-backup-{}-{}", std::process::id(), now()));
        fs::create_dir(&root).unwrap();
        let mut s = State::default();
        s.add_text("上次保存".into());
        s.save(&root.join("state.backup")).unwrap();
        fs::write(root.join("state.json.tmp"), b"{").unwrap();
        assert_eq!(load(&root).unwrap(), s, "主配置缺失时不应返回空白清单");
        assert_eq!(State::read(&root.join("state.json"), false).unwrap(), s);
        let mut later = s.clone();
        later.add_text("未提交".into());
        fs::write(root.join("state.json.tmp"), serde_json::to_vec(&later).unwrap()).unwrap();
        assert_eq!(load(&root).unwrap(), s, "已提交的主文件优先");
    }
    #[test]
    fn save_and_recover() {
        let root = std::env::temp_dir().join(format!("ClothesRack-Rust-save-{}-{}", std::process::id(), now()));
        fs::create_dir(&root).unwrap();
        let mut s = State::default();
        s.add_text("保留正文".into());
        save(&root, &s).unwrap();
        assert_eq!(load(&root).unwrap(), s);
        s.text_feedback = true;
        save(&root, &s).unwrap();
        let imported = State::read(&root.join("state.json"), true).unwrap();
        assert!(imported.text_feedback);
        fs::write(root.join("state.json"), b"{").unwrap();
        assert!(!load(&root).unwrap().text_feedback);
        let restored = load(&root).unwrap();
        assert_eq!(restored.texts.len(), 1);
        assert_eq!(restored.texts[0].content, "保留正文");
    }
}
