//! 仅写入预览版目录。写盘失败时保留旧文件，并给出可恢复的错误。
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
pub fn load(root: &Path) -> io::Result<State> {
    let path = root.join("state.json");
    if !path.exists() {
        return Ok(State::default());
    }
    match State::read(&path, false) {
        Ok(s) => Ok(s),
        Err(e) => {
            let s = State::read(&root.join("state.backup"), false)
                .map_err(|_| io::Error::other(format!("读取配置失败，原文件已保留。{e}")))?;
            fs::rename(&path, root.join(format!("state-{}.damaged", now())))?;
            // 在返回前落盘，避免恢复后未做修改直接退出，下一次启动得到空白配置。
            s.save(&path)?;
            log(root, "配置损坏，已恢复最近一次成功备份");
            Ok(s)
        }
    }
}
pub fn save(root: &Path, s: &State) -> io::Result<()> {
    let path = root.join("state.json");
    if path.exists() {
        fs::copy(&path, root.join("state.backup"))?;
    }
    s.save(&path)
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
    pub fn poll(&mut self, folder: &Path, enabled: bool) -> Vec<PathBuf> {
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
            *tries += 1;
            if Canvas::load(&p.to_string_lossy(), 32).is_ok() {
                out.push(p.clone());
                false
            } else {
                *tries < 8
            }
        });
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
            s.forget(&item);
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
        assert_eq!(w.poll(&dir, true), vec![first.clone()]);
        assert!(w.poll(&dir, true).is_empty());
        // 同一临时根目录模拟挂载点消失，恢复前写入一张新的截图。
        let offline = root.join("Offline");
        fs::rename(&dir, &offline).unwrap();
        assert!(w.poll(&dir, true).is_empty() && w.offline);
        img.save(&offline.join("补收.png")).unwrap();
        fs::rename(&offline, &dir).unwrap();
        assert_eq!(w.poll(&dir, true), vec![dir.join("补收.png")]);
        assert!(!w.offline);
        assert!(w.poll(&dir, false).is_empty());
        img.save(&dir.join("专注期间.png")).unwrap();
        assert!(w.poll(&dir, true).is_empty());
        assert!(usage(&root).unwrap() > 0)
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
