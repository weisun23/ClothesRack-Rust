//! 全局偏好与每个工作场景独立的挂载顺序。只允许清理本应用自行创建并登记的截图。
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH};

pub const MATERIALS: [(&str, &str); 8] = [
    ("classic", "经典银灰"),
    ("linen", "棉麻木夹"),
    ("porcelain", "奶白轻盈"),
    ("color", "柔彩日常"),
    ("graphite", "石墨金属"),
    ("wood", "实木圆杆"),
    ("steel", "不锈钢圆管"),
    ("rainbow", "彩虹拱线"),
];
pub const MAX_ROPES: usize = 8;
pub const CAPACITY: usize = 50;

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn is_image(s: &str) -> bool {
    matches!(
        Path::new(s).extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "bmp" | "gif" | "tif" | "tiff" | "ico"
    )
}
pub fn web(s: &str) -> bool {
    let Some((scheme, rest)) = s.split_once("://") else { return false };
    (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
        && !rest.starts_with('/')
        && !rest.is_empty()
        && !s.chars().any(|c| c.is_control() || c.is_whitespace())
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
pub enum Item {
    Image(String),
    File(String),
    Note(String),
    Link(String),
}
impl Item {
    pub fn path(&self) -> &str {
        match self {
            Self::Image(s) | Self::File(s) | Self::Note(s) | Self::Link(s) => s,
        }
    }
    pub fn from_file(s: String) -> Self {
        if is_image(&s) && !Path::new(&s).is_dir() {
            Self::Image(s)
        } else {
            Self::File(s)
        }
    }
    pub fn name<'a>(&'a self, store: &'a State) -> &'a str {
        match self {
            Self::Note(id) => {
                store.texts.iter().find(|t| &t.id == id).map(|t| t.content.as_str()).unwrap_or("失效的便签")
            }
            Self::Link(s) => s,
            Self::Image(s) | Self::File(s) => Path::new(s).file_name().and_then(|v| v.to_str()).unwrap_or(s),
        }
    }
}
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Note {
    pub id: String,
    pub content: String,
    pub created: u64,
}
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Rod {
    pub name: String,
    pub items: Vec<Item>,
}
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Scene {
    pub name: String,
    pub rods: Vec<Rod>,
    pub default: usize,
    #[serde(default)]
    pub locked: Vec<Item>,
    #[serde(default)]
    pub id: u64,
}
impl Scene {
    pub fn new(name: String) -> Self {
        Self {
            name, rods: vec![Rod { name: "默认绳子".into(), items: vec![] }], default: 0, locked: vec![], id: now()
        }
    }
    pub fn locate(&self, item: &Item) -> Option<(usize, usize)> {
        self.rods.iter().enumerate().find_map(|(r, rod)| rod.items.iter().position(|i| i == item).map(|i| (r, i)))
    }
    /// 插入位置按排除被拖动项后的序列计算，操作失败前不修改原行。
    pub fn place(&mut self, item: Item, row: usize, slot: usize) -> bool {
        let old = self.locate(&item);
        if row >= self.rods.len() || (self.rods[row].items.len() >= CAPACITY && old.map(|p| p.0) != Some(row)) {
            return false;
        }
        if let Some((r, i)) = old {
            self.rods[r].items.remove(i);
        }
        let v = &mut self.rods[row].items;
        v.insert(slot.min(v.len()), item);
        true
    }
    pub fn remove(&mut self, item: &Item) {
        if let Some((r, i)) = self.locate(item) {
            self.rods[r].items.remove(i);
        }
        self.locked.retain(|i| i != item);
    }
}
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct State {
    pub version: u32,
    pub scenes: Vec<Scene>,
    pub scene: usize,
    pub theme: usize,
    pub images: Vec<String>,
    pub texts: Vec<Note>,
    pub owned: HashSet<String>,
    pub collect_image: bool,
    pub collect_text: bool,
    pub auto_hang: bool,
    pub image_feedback: bool,
    pub text_feedback: bool,
    pub hover: bool,
    pub zoom: i32,
    pub preview: i32,
    pub outside: bool,
    pub trigger: bool,
    pub slide: i32,
    pub min: i32,
    pub max: i32,
    pub basket: bool,
    pub envelope: bool,
    pub click_copy: bool,
    pub click_open: bool,
    pub double_open: bool,
    pub watch: bool,
    pub focus_until: u64,
    pub shortcuts: bool,
    pub copy_imports: bool,
    pub drag_out: bool,
    pub shortcut_key: u32,
    pub capture_key: u32,
    pub shortcut_mod: u32,
    pub capture_mod: u32,
}
impl Default for State {
    fn default() -> Self {
        Self {
            version: 2,
            scenes: vec![Scene::new("默认场景".into())],
            scene: 0,
            theme: 0,
            images: vec![],
            texts: vec![],
            owned: HashSet::new(),
            collect_image: false,
            collect_text: false,
            auto_hang: true,
            image_feedback: true,
            text_feedback: false,
            hover: false,
            zoom: 10,
            preview: 80,
            outside: true,
            trigger: true,
            slide: 3,
            min: 64,
            max: 142,
            basket: true,
            envelope: true,
            click_copy: true,
            click_open: true,
            double_open: true,
            watch: true,
            focus_until: 0,
            shortcuts: true,
            copy_imports: false,
            drag_out: true,
            shortcut_key: 84,
            capture_key: 83,
            shortcut_mod: 3,
            capture_mod: 3,
        }
    }
}
impl State {
    pub fn rack(&self) -> &Scene {
        &self.scenes[self.scene]
    }
    pub fn rack_mut(&mut self) -> &mut Scene {
        &mut self.scenes[self.scene]
    }
    pub fn focused(&self) -> bool {
        self.focus_until > now()
    }
    pub fn add_text(&mut self, s: String) -> Option<String> {
        if s.trim().is_empty() || s.len() > 4_000_000 {
            return None;
        }
        if let Some(t) = self.texts.iter().find(|t| t.content == s) {
            return Some(t.id.clone());
        }
        let mut n = now();
        while self.texts.iter().any(|t| t.id == n.to_string()) {
            n += 1
        }
        let id = n.to_string();
        self.texts.insert(0, Note { id: id.clone(), content: s, created: now() });
        Some(id)
    }
    pub fn collect(&mut self, s: String, owned: bool, hang: bool) -> bool {
        if !self.images.contains(&s) {
            self.images.insert(0, s.clone())
        }
        if owned {
            self.owned.insert(s.clone());
        }
        let row = self.rack().default;
        let item = Item::Image(s);
        if !hang || self.rack().locate(&item).is_some() {
            return false;
        }
        if self.rack().rods[row].items.len() >= CAPACITY {
            let old = self.rack().rods[row]
                .items
                .iter()
                .find(|i| matches!(i, Item::Image(_)) && !self.rack().locked.contains(i))
                .cloned();
            if let Some(old) = old {
                self.rack_mut().remove(&old)
            }
        }
        self.rack_mut().place(item, row, usize::MAX)
    }
    pub fn forget(&mut self, it: &Item) {
        for scene in &mut self.scenes {
            scene.remove(it)
        }
        match it {
            Item::Image(s) => {
                self.images.retain(|i| i != s);
                self.owned.remove(s);
            }
            Item::Note(id) => self.texts.retain(|t| &t.id != id),
            _ => {}
        }
    }
    pub fn shared_note(&self, it: &Item) -> bool {
        matches!(it, Item::Note(_))
            && self.scenes.iter().enumerate().any(|(i, s)| i != self.scene && s.locate(it).is_some())
    }
    /// 外部路径及从旧配置导入的图片永远只取下。目录穿越、链接或重解析点不得藉此扩大删除范围。
    pub fn can_recycle(&self, root: &Path, item: &Item) -> bool {
        let Item::Image(s) = item else { return false };
        let p = Path::new(s);
        self.owned.contains(s)
            && p.parent() == Some(root.join("Captures").as_path())
            && p.file_name()
                .and_then(|v| v.to_str())
                .is_some_and(|n| n.starts_with("截图_") && n.ends_with(".png") && !n.contains(':'))
            && p.is_file()
            && !p.is_symlink()
            && p.canonicalize()
                .ok()
                .and_then(|q| q.parent().map(Path::to_owned))
                .is_some_and(|parent| root.canonicalize().is_ok_and(|r| parent == r.join("Captures")))
    }
    fn validate(&mut self) -> io::Result<()> {
        if self.version != 2
            || self.scene >= self.scenes.len()
            || self.scenes.len() > 8
            || self.theme >= MATERIALS.len()
        {
            return Err(io::Error::other("版本、场景或材质编号无效"));
        }
        for scene in &self.scenes {
            if scene.rods.len() > MAX_ROPES || scene.default >= scene.rods.len() {
                return Err(io::Error::other("无效的杆布局"));
            }
            for row in &scene.rods {
                if row.items.len() > CAPACITY
                    || row.items.iter().any(|it| match it {
                        Item::Link(s) => !web(s),
                        Item::Note(id) => !self.texts.iter().any(|t| &t.id == id),
                        _ => !Path::new(it.path()).is_absolute() || it.path().contains('\0'),
                    })
                {
                    return Err(io::Error::other("挂件数量或来源无效"));
                }
            }
        }
        if self.images.iter().any(|s| !Path::new(s).is_absolute() || s.contains('\0')) {
            return Err(io::Error::other("图片路径无效"));
        }
        self.min = self.min.clamp(40, 240);
        self.max = self.max.clamp(self.min, 240);
        self.zoom = self.zoom.clamp(0, 50);
        self.preview = self.preview.clamp(30, 95);
        self.slide = self.slide.clamp(0, 100);
        Ok(())
    }
    pub fn read(path: &Path, import: bool) -> io::Result<Self> {
        if fs::metadata(path)?.len() > 64 * 1024 * 1024 {
            return Err(io::Error::other("配置文件过大"));
        }
        let body = fs::read_to_string(path)?;
        let json: serde_json::Value = serde_json::from_str(body.trim_start_matches('\u{feff}'))?;
        let mut state = if import && json["Ropes"].is_array() {
            Self::legacy(&json)?
        } else {
            if json["version"].as_u64() != Some(2) || !json["scenes"].is_array() {
                return Err(io::Error::other("请选择晾衣架配置文件"));
            }
            serde_json::from_value(json)?
        };
        if import {
            state.owned.clear();
            for (i, scene) in state.scenes.iter_mut().enumerate() {
                scene.id = now() + i as u64
            }
        }
        state.validate()?;
        Ok(state)
    }
    /// 映射 1.x 备份，保留虚拟挂件和文字之间的引用。原文件只读，当前架子优先于旧的场景快照。
    fn legacy(v: &serde_json::Value) -> io::Result<Self> {
        use serde_json::Value;
        fn array(v: &Value) -> &[Value] {
            v.as_array().map(Vec::as_slice).unwrap_or_default()
        }
        fn string(v: &Value) -> String {
            v.as_str().unwrap_or_default().to_owned()
        }
        let mut s = State::default();
        macro_rules! flag {
            ($f:ident,$key:expr) => {
                if let Some(b) = v[$key].as_bool() {
                    s.$f = b
                }
            };
        }
        flag!(auto_hang, "AutoHang");
        flag!(collect_image, "CollectClipboard");
        flag!(collect_text, "CollectTextClipboard");
        flag!(image_feedback, "ShowImageCopyFeedback");
        flag!(text_feedback, "ShowTextCopyFeedback");
        flag!(outside, "HideOnOutsideClick");
        flag!(basket, "ShowBasket");
        flag!(envelope, "ShowEnvelope");
        flag!(hover, "HoverPreview");
        flag!(trigger, "RevealOnTopHover");
        flag!(click_copy, "ClickCopyImage");
        flag!(click_open, "ClickOpenFile");
        flag!(double_open, "DoubleClickOpen");
        flag!(copy_imports, "CopyImportedImages");
        flag!(drag_out, "DragOutImage");
        let num = |key: &str, d: f64| v[key].as_f64().unwrap_or(d);
        s.min = num("ThumbnailMinWidth", 64.) as i32;
        s.max = num("ThumbnailMaxWidth", 142.) as i32;
        s.slide = num("SlideDistancePercent", 3.) as i32;
        if v["EdgeSlideTrigger"] == false {
            s.slide = 0
        }
        s.zoom = ((num("ImageHoverScale", 1.1) - 1.) * 100.).round() as i32;
        s.preview = num("HoverPreviewScreenPercent", 80.) as i32;
        s.theme = MATERIALS.iter().position(|(id, _)| Some(*id) == v["Theme"].as_str()).unwrap_or(0);
        s.shortcut_mod = num("HotkeyModifiers", 3.) as i32 as u32;
        s.shortcut_key = num("HotkeyVirtualKey", 84.) as i32 as u32;
        s.capture_mod = num("CaptureModifiers", 3.) as u32;
        s.capture_key = num("CaptureKey", 83.) as u32;
        s.images = array(&v["Collection"]).iter().rev().filter_map(|x| x.as_str().map(String::from)).collect();
        for t in array(&v["Texts"]) {
            let created = string(&t["CreatedUtc"])
                .trim_start_matches("/Date(")
                .split(|c: char| !c.is_ascii_digit())
                .next()
                .and_then(|n| n.parse().ok())
                .unwrap_or_else(now);
            s.texts.push(Note { id: string(&t["Id"]), content: string(&t["Content"]), created });
        }
        let mut work: Vec<_> = array(&v["Workspaces"]).iter().collect();
        if work.is_empty() {
            work.push(v)
        }
        s.scenes.clear();
        for w in work {
            let active = w["Id"] == v["ActiveWorkspaceId"];
            let data = if active {
                s.scene = s.scenes.len();
                v
            } else {
                w
            };
            let mut scene = Scene::new(w["Name"].as_str().unwrap_or("默认场景").into());
            let notes: HashMap<String, String> = serde_json::from_value(data["NoteMounts"].clone()).unwrap_or_default();
            let links: HashMap<String, String> = serde_json::from_value(data["LinkMounts"].clone()).unwrap_or_default();
            scene.rods.clear();
            for (i, r) in array(&data["Ropes"]).iter().enumerate() {
                if r["Id"] == data["DefaultRope"] {
                    scene.default = i
                }
                let mut items = vec![];
                for path in array(&r["Images"]).iter().filter_map(Value::as_str) {
                    let it = if let Some(id) = notes.get(path) {
                        Item::Note(id.clone())
                    } else if let Some(url) = links.get(path) {
                        Item::Link(url.clone())
                    } else if is_image(path) {
                        Item::Image(path.into())
                    } else {
                        Item::File(path.into())
                    };
                    if array(&data["LockedItems"]).iter().any(|p| p == path) {
                        scene.locked.push(it.clone())
                    }
                    items.push(it);
                }
                scene.rods.push(Rod { name: string(&r["Name"]), items });
            }
            s.scenes.push(scene)
        }
        s.validate()?;
        Ok(s)
    }
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let temp = path.with_extension("json.tmp");
        fs::write(&temp, serde_json::to_vec(self)?)?;
        let ok = unsafe {
            MoveFileExW(
                wide(&temp.to_string_lossy()).as_ptr(),
                wide(&path.to_string_lossy()).as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        if ok == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
}

/// 杆线与夹子共用物理坐标。刚性杆仅微移，柔性线固定两端。
pub fn height(theme: usize, row: usize, x: f32, anchor: f32, pull: f32) -> f32 {
    let x = x.clamp(0., 1.);
    let y = row as f32 * 29.;
    let base = match theme {
        5 | 6 => y + 35.,
        7 => y + 51. - 142. * x * (1. - x),
        _ => 4. * (y + 40.) * x * (1. - x),
    };
    let anchor = anchor.clamp(0.01, 0.99);
    let t = if x <= anchor { x / anchor } else { (1. - x) / (1. - anchor) };
    base + match theme {
        5 | 6 => pull * (0.6 + 0.4 * x),
        _ => pull * (t * std::f32::consts::FRAC_PI_2).sin(),
    }
}
pub fn stretch(theme: usize, dy: f32) -> f32 {
    let limit = match theme {
        5 => 12.,
        6 => 6.,
        0 | 4 => 48.,
        _ => 200.,
    };
    limit * (1. - (-dy.max(0.) / 220.).exp())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy() {
        let v = serde_json::json!({"Ropes":[{"Id":"r","Name":"素材","Images":["n","w","D:\\a.png"]}],"Theme":"steel",
            "DefaultRope":"r","Texts":[{"Id":"id","Content":"示例","CreatedUtc":"/Date(123456)/"}],
            "NoteMounts":{"n":"id"},"LinkMounts":{"w":"https://example.org"},"ShowTextCopyFeedback":true,"Collection":["D:\\a.png"]});
        let s = State::legacy(&v).unwrap();
        assert_eq!(s.theme, 6);
        assert!(s.text_feedback);
        assert_eq!(s.rack().rods[0].items[0].name(&s), "示例");
        assert_eq!(s.texts[0].created, 123456);
        assert!(s.owned.is_empty());
    }
    #[test]
    fn reorder() {
        let mut s = Scene::new(String::new());
        s.rods.push(s.rods[0].clone());
        let a = Item::File("a".into());
        let b = Item::File("b".into());
        s.place(a.clone(), 0, 0);
        s.place(b.clone(), 0, 1);
        s.place(b.clone(), 0, 0);
        assert_eq!(s.rods[0].items[0], b);
        s.place(a.clone(), 1, 0);
        s.place(b.clone(), 1, 0);
        assert_eq!(s.rods[1].items, vec![b, a]);
        assert!(s.rods[0].items.is_empty())
    }
    #[test]
    fn full_rack_keeps_locked_items() {
        let mut s = State::default();
        for i in 0..CAPACITY {
            let p = format!("D:\\挂件-{i}.png");
            assert!(s.collect(p.clone(), false, true));
            s.rack_mut().locked.push(Item::Image(p));
        }
        let before = s.rack().clone();
        assert!(!s.collect("D:\\新图.png".into(), true, true));
        assert_eq!(&before, s.rack());
        assert_eq!(s.images.len(), CAPACITY + 1);
        assert!(!s.text_feedback && s.image_feedback);
    }
    #[test]
    fn failed_move_preserves_order() {
        let mut s = Scene::new("场景".into());
        s.rods.push(s.rods[0].clone());
        for i in 0..CAPACITY {
            assert!(s.place(Item::File(i.to_string()), 1, i))
        }
        let a = Item::Note("a".into());
        s.place(a.clone(), 0, 0);
        let before = s.clone();
        assert!(!s.place(a, 1, 0));
        assert_eq!(s, before)
    }
    #[test]
    fn motion() {
        for i in 0..8 {
            let p = stretch(i, 400.);
            assert!(p > 0.);
            assert_eq!(stretch(i, -20.), 0.);
            if i != 5 && i != 6 {
                assert_eq!(height(i, 0, 0., 0.3, p), height(i, 0, 0., 0.3, 0.));
            } else {
                assert!(p <= 12.)
            }
        }
    }
}
