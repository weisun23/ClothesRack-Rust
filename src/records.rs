//! 仅写入 Rust 独立数据目录。写盘失败时保留旧文件，并给出可恢复的错误。
use crate::{model::*, paint::Canvas};
use std::{
    collections::HashMap,
    fs, io,
    io::Write,
    path::{Path, PathBuf},
    time::SystemTime,
};
pub fn root() -> io::Result<PathBuf> {
    let path = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::other("无法定位本机数据目录"))?
        .join("ClothesRack-Rust");
    fs::create_dir_all(path.join("Captures"))?;
    Ok(path)
}
/// 1.x 迁移只拷贝指定数据目录中的普通文件，拒绝目录联接和越界引用。
pub fn legacy_file(dir: &Path, name: &str) -> io::Result<PathBuf> {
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
        if p.parent() != Some(captures.as_path()) || !is_image(path) {
            return Ok(());
        }
        if let Some(replacement) = mapped.get(path) {
            *path = replacement.clone();
            return Ok(());
        }
        let name = p.file_name().and_then(|v| v.to_str()).ok_or_else(|| io::Error::other("旧版图片路径无效"))?;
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
        if state.screenshots.remove(old) {
            state.screenshots.insert(new.clone());
        }
    }
    Ok(mapped.len())
}
/// 只统计本应用管理的文件，跳过符号链接与目录联接，不遍历挂载的外部目标。
pub fn usage(root: &Path) -> io::Result<u64> {
    use std::os::windows::fs::MetadataExt;
    let mut total = 0;
    let mut dirs = vec![root.to_owned()];
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let m = entry.metadata()?;
            if m.file_attributes() & 0x400 != 0 {
                continue;
            }
            if m.is_dir() {
                dirs.push(entry.path())
            } else {
                total += m.len()
            }
        }
    }
    Ok(total)
}
/// 批量识别共用一个隐藏的系统进程，文件路径仅经标准输入传入，不拼接命令行。
pub fn recognize(paths: Vec<String>, tx: std::sync::mpsc::SyncSender<(String, Option<String>)>) -> io::Result<()> {
    use std::{
        io::{BufRead, BufReader},
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };
    let system = std::env::var_os("SystemRoot").ok_or_else(|| io::Error::other("找不到 Windows 目录"))?;
    let mut child = Command::new(PathBuf::from(system).join("System32/WindowsPowerShell/v1.0/powershell.exe"))
        .args(["-NoProfile", "-NonInteractive", "-Command", include_str!("../tools/ocr.ps1")])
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
            let text = line
                .strip_prefix("OK ")
                .map(|v| v.chars().filter(|c| !c.is_whitespace()).take(12000).collect::<String>());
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
    let dir = root.join("Captures");
    fs::create_dir_all(&dir)?;
    let mut id = now();
    let p = loop {
        let name = dir.join(format!("截图_{id}.png"));
        if !name.exists() {
            break name;
        }
        id += 1
    };
    let temp = p.with_extension("partial");
    img.save(&temp)?;
    fs::rename(temp, &p)?;
    Ok(p.to_string_lossy().into_owned())
}
/// 正常提交的主文件优先，恢复时先使用最近备份，首次保存被中断时还可采用完整的临时文件。
pub fn load(root: &Path) -> io::Result<State> {
    let path = root.join("state.json");
    let backup = root.join("state.backup");
    let pending = root.join("state.json.tmp");
    if !path.try_exists()? && !backup.try_exists()? && !pending.try_exists()? {
        return Ok(State::default());
    }
    match State::read(&path, false) {
        Ok(s) => Ok(s),
        Err(e) => {
            let (s, source) = if let Ok(s) = State::read(&backup, false) {
                (s, "备份")
            } else if let Ok(s) = State::read(&pending, false) {
                (s, "完整临时文件")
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
    pub fn poll(&mut self, folder: &Path, enabled: bool) -> Vec<(PathBuf, u64)> {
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
                if !is_image(&p.to_string_lossy()) {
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
            if !self.known.contains_key(p) {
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
        assert!(usage(&root).unwrap() > 0)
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
