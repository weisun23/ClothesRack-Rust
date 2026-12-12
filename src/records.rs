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
            fs::rename(path, root.join(format!("state-{}.damaged", now())))?;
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
    known: HashMap<PathBuf, SystemTime>,
    pending: HashMap<PathBuf, u8>,
}
impl Watch {
    pub fn poll(&mut self, folder: &Path, enabled: bool) -> Vec<PathBuf> {
        let mut out = vec![];
        if !enabled {
            self.stamp = None;
            self.pending.clear();
            return out;
        }
        let Ok(stamp) = fs::metadata(folder).and_then(|m| m.modified()) else {
            self.stamp = None;
            return out;
        };
        if self.stamp != Some(stamp) || self.dir != folder {
            let Ok(files) = fs::read_dir(folder) else { return out };
            let mut map = HashMap::new();
            for f in files.flatten() {
                let p = f.path();
                if !is_image(&p.to_string_lossy()) {
                    continue;
                }
                let Ok(time) = f.metadata().and_then(|m| m.modified()) else { continue };
                if self.stamp.is_some() && self.dir == folder && self.known.get(&p) != Some(&time) {
                    self.pending.insert(p.clone(), 0);
                }
                map.insert(p, time);
            }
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
    }
}
