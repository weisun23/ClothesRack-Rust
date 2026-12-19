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
/// 本地提取网站标识，不请求网络图标，避免预览泄露浏览记录及 URL 参数。
pub fn website(url: &str) -> &str {
    let host = url
        .split_once("://")
        .map_or(url, |(_, s)| s)
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .rsplit('@')
        .next()
        .unwrap_or("");
    let host = host.strip_prefix("www.").unwrap_or(host);
    if host.is_empty() {
        "网页"
    } else {
        host
    }
}
pub fn web(s: &str) -> bool {
    let Some((scheme, rest)) = s.split_once("://") else { return false };
    (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
        && !rest.starts_with('/')
        && !rest.is_empty()
        && !s.chars().any(|c| c.is_control() || c.is_whitespace())
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Hash, Debug)]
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
    /// 列表和挂件只显示别名或网站主机名；复制和启动始终使用实际内容。
    pub fn label<'a>(&'a self, state: &'a State) -> &'a str {
        if let Self::Note(id) = self {
            return state.texts.iter().find(|n| &n.id == id).map_or("失效的便签", |n| {
                if n.title.is_empty() {
                    n.content.as_str()
                } else {
                    n.title.as_str()
                }
            });
        }
        if let Some(name) = state.labels.get(self.path()) {
            return name;
        }
        match self {
            Self::Link(url) => website(url),
            Self::File(path) if path.to_ascii_lowercase().ends_with(".lnk") => {
                Path::new(path).file_stem().and_then(|v| v.to_str()).unwrap_or(self.name(state))
            }
            _ => self.name(state),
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
    /// 展示名称和分类不参与复制，旧便签反序列化后仍以正文显示。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub category: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
}
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Rod {
    pub name: String,
    pub items: Vec<Item>,
    /// 仅保护这根杆免于下拉清空，不影响手动整理或外部文件。
    #[serde(default)]
    pub pull_locked: bool,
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
    /// 对应 1.x 的工作场景编号，用于关联独立贴图和阻止重复迁移。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy_id: Option<String>,
    #[serde(default = "default_groups")]
    pub groups: Vec<String>,
    #[serde(default)]
    pub active_group: Option<usize>,
    #[serde(default)]
    pub basket_target: Option<usize>,
}
fn default_groups() -> Vec<String> {
    vec!["默认组".into(), "贴图组 2".into(), "贴图组 3".into()]
}
impl Scene {
    /// 组名与当前场景绑定，旧版预览的三个编号沿用原位置。
    pub fn group_name(&mut self, index: usize, name: &str) -> bool {
        let name = name.trim();
        if index > self.groups.len()
            || index >= 8
            || name.is_empty()
            || name.chars().count() > 16
            || name.chars().any(char::is_control)
            || self.groups.iter().enumerate().any(|(i, n)| i != index && n.eq_ignore_ascii_case(name))
        {
            return false;
        }
        if index == self.groups.len() {
            self.groups.push(name.into())
        } else {
            self.groups[index] = name.into()
        }
        true
    }
    pub fn new(name: String) -> Self {
        Self {
            name,
            rods: vec![Rod { name: "默认绳子".into(), items: vec![], pull_locked: false }],
            default: 0,
            locked: vec![],
            id: now(),
            legacy_id: None,
            groups: vec!["默认组".into()],
            active_group: None,
            basket_target: None,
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
    // 外观仅影响界面绘制，旧配置沿用浅色。工具编号按原版按钮顺序保存。
    pub appearance: usize,
    pub toolbar: Vec<usize>,
    /// 区分 2.2 的默认排列与用户在新版手动隐藏吸管后的同一排列。
    pub toolbar_customized: bool,
    /// 保留每种标注的粗细，共用颜色与文字粗体偏好。
    pub pen_widths: [i32; 14],
    pub pen_color: usize,
    pub badge_size: i32,
    pub text_bold: bool,
    pub rod_gap: i32,
    pub rack_opacity: i32,
    pub filter_sensitive: bool,
    /// 只有用户打开时才创建每日历史快照，旧安装保持关闭。
    pub daily_backup: bool,
    pub crosshair: bool,
    pub lens: bool,
    pub shot_preview: bool,
    pub pin_auto_hide: bool,
    pub pin_snap: bool,
    pub scroll_speed: usize,
    pub favorites: HashSet<Item>,
    pub retention_days: u32,
    pub images: Vec<String>,
    pub texts: Vec<Note>,
    pub owned: HashSet<String>,
    /// 图片来源和可删除权限分别存储，备份导入只恢复来源。
    pub screenshots: HashSet<String>,
    pub preferred_display: String,
    pub disabled_displays: HashSet<String>,
    pub edge_slide: bool,
    pub edge_band: i32,
    pub last_regions: HashMap<String, [i32; 4]>,
    pub positions: HashMap<String, [i32; 2]>,
    pub basket_filter: usize,
    pub basket_days: usize,
    pub basket_pending: bool,
    pub basket_page: usize,
    /// 0 到 2 为紧凑、标准、大图，3 为列表，保留原有四列的默认值。
    pub basket_view: usize,
    /// 显示别名独立于路径和网址，避免重命名或改写外部文件。
    pub labels: HashMap<String, String>,
    pub long_press: bool,
    pub update_notice: bool,
    pub notified_version: String,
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
    /// 除挂架和截图外的全局组合，沿用原搜索和贴图键。键值为 0 表示未绑定。
    pub extra_keys: [(u32, u32); 14],
    /// 单独存储新入口，不改变历史配置的固定长度数组。
    pub quick_text_key: (u32, u32),
    pub plain_key: (u32, u32),
    pub sequence_key: (u32, u32),
    pub find_key: (u32, u32),
    pub clip_exclusions: Vec<String>,
    pub compact_tools: bool,
    pub pen_custom: Option<u32>,
    pub stroke_style: usize,
    pub recent_colors: Vec<u32>,
    pub pick_format: usize,
    /// 仅明确开启时临时保存已框选的截图。
    pub draft_enabled: bool,
    /// 首页的两类内容由本机独立授权，默认不预览。
    pub home_images: bool,
    pub folded: bool,
    /// 0 表示沿用 Windows 缩放，拖动窗口右下角后记录手动缩放百分比。
    pub panel_zoom: i32,
    pub home_notes: bool,
}
/// 优先排列绘图和输出工具。保留原编号，旧版自定义顺序不受升级影响。
pub fn default_toolbar() -> Vec<usize> {
    vec![
        0, 1, 2, 13, 3, 5, 4, 31, 14, 6, 15, 18, 16, 17, 30, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 7, 8, 9, 10,
        11, 12,
    ]
}
impl Default for State {
    fn default() -> Self {
        Self {
            version: 2,
            scenes: vec![Scene::new("默认场景".into())],
            scene: 0,
            theme: 0,
            appearance: 0,
            toolbar: default_toolbar(),
            toolbar_customized: false,
            pen_widths: [3; 14],
            pen_color: 0,
            badge_size: 16,
            text_bold: true,
            rod_gap: 29,
            rack_opacity: 100,
            filter_sensitive: true,
            daily_backup: false,
            crosshair: true,
            lens: true,
            shot_preview: true,
            pin_auto_hide: true,
            pin_snap: true,
            scroll_speed: 1,
            favorites: HashSet::new(),
            retention_days: 0,
            images: vec![],
            texts: vec![],
            owned: HashSet::new(),
            screenshots: HashSet::new(),
            preferred_display: String::new(),
            disabled_displays: HashSet::new(),
            edge_slide: true,
            edge_band: 4,
            last_regions: HashMap::new(),
            positions: HashMap::new(),
            basket_filter: 0,
            basket_days: 0,
            basket_pending: false,
            basket_page: 0,
            basket_view: 1,
            labels: HashMap::new(),
            long_press: true,
            update_notice: true,
            notified_version: String::new(),
            collect_image: false,
            collect_text: false,
            auto_hang: true,
            image_feedback: true,
            text_feedback: false,
            hover: true,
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
            quick_text_key: (0, 0),
            plain_key: (0, 0),
            sequence_key: (0, 0),
            find_key: (0, 0),
            clip_exclusions: vec![],
            compact_tools: true,
            pen_custom: None,
            stroke_style: 0,
            recent_colors: vec![],
            pick_format: 0,
            draft_enabled: false,
            home_images: false,
            folded: false,
            panel_zoom: 0,
            home_notes: false,
            extra_keys: [
                (32, 3),
                (86, 3),
                (0, 0),
                (0, 0),
                (0, 0),
                (0, 0),
                (0, 0),
                (0, 0),
                (0, 0),
                (0, 0),
                (0, 0),
                (0, 0),
                (0, 0),
                (0, 0),
            ],
        }
    }
}
pub const SHORTCUTS: [(&str, usize); 20] = [
    ("展开挂架", 14),
    ("区域截图", 1),
    ("搜索全部", 13),
    ("剪贴板贴图", 6),
    ("滚动长截图", 15),
    ("取色", 5),
    ("全屏截图", 2),
    ("上次选区", 3),
    ("白板", 4),
    ("显隐贴图", 9),
    ("管理贴图", 11),
    ("快捷操作", 0),
    ("偏好设置", 12),
    ("显示贴图", 7),
    ("隐藏贴图", 8),
    ("解除穿透", 10),
    ("常用文字", 16),
    ("纯文本粘贴", 17),
    ("连续粘贴", 18),
    ("快速搜索", 19),
];
impl State {
    /// 滑动、数值录入与恢复默认共用同一组上下限。
    pub fn flag(&mut self, i: usize) -> &mut bool {
        let s = self;
        match i {
            0 => &mut s.image_feedback,
            1 => &mut s.text_feedback,
            2 => &mut s.collect_image,
            3 => &mut s.collect_text,
            4 => &mut s.auto_hang,
            5 => &mut s.watch,
            6 => &mut s.hover,
            7 => &mut s.outside,
            8 => &mut s.trigger,
            9 => &mut s.double_open,
            10 => &mut s.basket,
            11 => &mut s.envelope,
            12 => &mut s.click_copy,
            13 => &mut s.click_open,
            14 => &mut s.copy_imports,
            16 => &mut s.crosshair,
            17 => &mut s.lens,
            18 => &mut s.shot_preview,
            19 => &mut s.pin_auto_hide,
            20 => &mut s.long_press,
            21 => &mut s.drag_out,
            22 => &mut s.edge_slide,
            23 => &mut s.update_notice,
            24 => &mut s.compact_tools,
            25 => &mut s.draft_enabled,
            26 => &mut s.home_images,
            27 => &mut s.home_notes,
            28 => &mut s.pin_snap,
            _ => unreachable!(),
        }
    }
    pub fn number(&self, id: usize) -> (i32, i32, i32) {
        match id {
            0 => (self.slide, 0, 100),
            1 => (self.preview, 30, 95),
            2 => (self.zoom, 0, 50),
            3 => (self.min, 40, self.max),
            4 => (self.max, self.min, 240),
            5 => (self.rod_gap, 26, 64),
            6 => (self.rack_opacity, 35, 100),
            _ => (self.edge_band, 1, 16),
        }
    }
    pub fn set_number(&mut self, id: usize, value: i32) {
        let (_, lo, hi) = self.number(id);
        let target = match id {
            0 => &mut self.slide,
            1 => &mut self.preview,
            2 => &mut self.zoom,
            3 => &mut self.min,
            4 => &mut self.max,
            5 => &mut self.rod_gap,
            6 => &mut self.rack_opacity,
            _ => &mut self.edge_band,
        };
        *target = value.clamp(lo, hi)
    }
    pub fn hotkey(&self, index: usize) -> (u32, u32) {
        match index {
            0 => (self.shortcut_key, self.shortcut_mod),
            1 => (self.capture_key, self.capture_mod),
            16 => self.quick_text_key,
            17 => self.plain_key,
            18 => self.sequence_key,
            19 => self.find_key,
            _ => self.extra_keys[index - 2],
        }
    }
    pub fn set_hotkey(&mut self, index: usize, binding: (u32, u32)) {
        match index {
            0 => (self.shortcut_key, self.shortcut_mod) = binding,
            1 => (self.capture_key, self.capture_mod) = binding,
            16 => self.quick_text_key = binding,
            17 => self.plain_key = binding,
            18 => self.sequence_key = binding,
            19 => self.find_key = binding,
            _ => self.extra_keys[index - 2] = binding,
        }
    }
    pub fn rack(&self) -> &Scene {
        &self.scenes[self.scene]
    }
    pub fn rack_mut(&mut self) -> &mut Scene {
        &mut self.scenes[self.scene]
    }
    pub fn focused(&self) -> bool {
        self.focus_until > now()
    }
    /// 显示专注状态，有限时长向上取整，避免到期前显示 0 分钟。
    pub fn focus_label(&self) -> String {
        let remaining = self.focus_until.saturating_sub(now());
        if remaining == 0 {
            "专注模式".into()
        } else if self.focus_until == u64::MAX {
            "持续专注".into()
        } else {
            format!("专注剩余 {} 分钟", remaining.div_ceil(60000))
        }
    }
    pub fn add_text(&mut self, s: String) -> Option<String> {
        if s.trim().is_empty() || s.len() > 4_000_000 {
            return None;
        }
        if let Some(i) = self.texts.iter().position(|t| t.content == s) {
            if i > 0 {
                let note = self.texts.remove(i);
                self.texts.insert(0, note);
            }
            return Some(self.texts[0].id.clone());
        }
        let mut n = now();
        while self.texts.iter().any(|t| t.id == n.to_string()) {
            n += 1
        }
        let id = n.to_string();
        self.texts.insert(
            0,
            Note {
                id: id.clone(),
                content: s,
                created: now(),
                title: String::new(),
                category: String::new(),
                pinned: false,
            },
        );
        Some(id)
    }
    pub fn collect(&mut self, s: String, owned: bool, hang: bool) -> bool {
        if !self.images.contains(&s) {
            self.images.insert(0, s.clone())
        }
        if owned {
            self.screenshots.insert(s.clone());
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
    /// 一次遍历清除选中记录和各场景引用。文件和网址只从当前场景取下，保留其他场景的挂载。
    pub fn forget(&mut self, items: &[Item]) {
        let selected: HashSet<_> = items.iter().collect();
        self.favorites.retain(|item| !selected.contains(item));
        let mut images = HashSet::new();
        let mut notes = HashSet::new();
        for item in items {
            match item {
                Item::Image(path) => {
                    images.insert(path);
                    self.owned.remove(path);
                    self.screenshots.remove(path);
                }
                Item::Note(id) => {
                    notes.insert(id);
                }
                _ => {}
            }
        }
        for path in &images {
            self.labels.remove(*path);
        }
        if !images.is_empty() {
            self.images.retain(|p| !images.contains(p));
        }
        if !notes.is_empty() {
            self.texts.retain(|n| !notes.contains(&n.id));
        }
        for (i, scene) in self.scenes.iter_mut().enumerate() {
            let keep =
                |it: &Item| !selected.contains(it) || i != self.scene && matches!(it, Item::File(_) | Item::Link(_));
            for rod in &mut scene.rods {
                rod.items.retain(keep);
            }
            scene.locked.retain(keep);
        }
    }
    /// 自动清理仅整理过期的本机截图记录和文字。外部原件、收藏、挂件一律保留。
    pub fn expired(&self, at: u64) -> Vec<Item> {
        if self.retention_days == 0 {
            return vec![];
        }
        let cutoff = at.saturating_sub(u64::from(self.retention_days) * 86400000);
        let protected: HashSet<_> = self
            .scenes
            .iter()
            .flat_map(|s| s.rods.iter().flat_map(|r| &r.items).chain(&s.locked))
            .chain(&self.favorites)
            .collect();
        self.texts
            .iter()
            .filter(|n| !n.pinned && n.created > 0 && n.created < cutoff)
            .map(|n| Item::Note(n.id.clone()))
            .chain(self.images.iter().filter(|p| self.owned.contains(*p)).filter_map(|p| {
                let created = Path::new(p).file_stem()?.to_str()?.strip_prefix("截图_")?.parse::<u64>().ok()?;
                (created > 0 && created < cutoff).then(|| Item::Image(p.clone()))
            }))
            .filter(|it| !protected.contains(it))
            .collect()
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
    pub fn allow_edge(&self, id: &str, connected: bool, drag: bool) -> bool {
        (drag || self.trigger && !self.focused())
            && !self.disabled_displays.contains(id)
            && (!connected || self.preferred_display.is_empty() || self.preferred_display == id)
    }
    pub fn relink(&mut self, old: &Item, new: Item) -> bool {
        if !matches!((old, &new), (Item::Image(_), Item::Image(_)) | (Item::File(_), Item::File(_)))
            || old == &new
            || self.images.iter().any(|p| p == new.path())
            || self.scenes.iter().any(|scene| scene.locate(&new).is_some())
        {
            return false;
        }
        let mut changed = false;
        for scene in &mut self.scenes {
            for it in scene.rods.iter_mut().flat_map(|r| r.items.iter_mut()).chain(scene.locked.iter_mut()) {
                if it == old {
                    *it = new.clone();
                    changed = true;
                }
            }
        }
        if let Item::Image(p) = old {
            for item in &mut self.images {
                if item == p {
                    *item = new.path().into();
                    changed = true
                }
            }
            self.owned.remove(p);
            self.screenshots.remove(p);
        }
        if changed {
            if let Some(label) = self.labels.remove(old.path()) {
                self.labels.insert(new.path().to_owned(), label);
            }
        }
        if changed && self.favorites.remove(old) {
            self.favorites.insert(new);
        }
        changed
    }
    pub fn validate(&mut self) -> io::Result<()> {
        if self.version != 2
            || self.scene >= self.scenes.len()
            || self.scenes.len() > 8
            || self.theme >= MATERIALS.len()
        {
            return Err(io::Error::other("版本、场景或材质编号无效"));
        }
        for w in &mut self.pen_widths {
            *w = (*w).clamp(1, 48)
        }
        self.pen_color = self.pen_color.min(5);
        self.badge_size = self.badge_size.clamp(9, 48);
        self.pick_format = self.pick_format.min(3);
        self.pen_custom = self.pen_custom.map(|c| c | 0xff000000);
        self.stroke_style = self.stroke_style.min(2);
        self.recent_colors.truncate(6);
        for c in &mut self.recent_colors {
            *c |= 0xff000000;
        }
        self.rod_gap = self.rod_gap.clamp(26, 64);
        self.rack_opacity = self.rack_opacity.clamp(35, 100);
        if self.panel_zoom != 0 {
            self.panel_zoom = self.panel_zoom.clamp(75, 180)
        }
        self.appearance = self.appearance.min(2);
        self.scroll_speed = self.scroll_speed.min(2);
        let mut seen = HashSet::new();
        self.toolbar.retain(|&id| id < crate::editor::BAR_NAMES.len() && seen.insert(id));
        for id in [0, 7] {
            if !seen.contains(&id) {
                self.toolbar.push(id);
            }
        }
        if !matches!(self.retention_days, 0 | 7 | 30 | 90 | 180) {
            self.retention_days = 0;
        }
        self.basket_filter = self.basket_filter.min(2);
        self.basket_days = self.basket_days.min(6);
        self.basket_view = self.basket_view.min(3);
        self.basket_page = self.basket_page.min(self.images.len());
        self.screenshots.extend(self.owned.iter().cloned());
        let note_ids: HashSet<_> = self.texts.iter().map(|t| &t.id).collect();
        if note_ids.len() != self.texts.len() || self.texts.iter().any(|t| t.id.is_empty()) {
            return Err(io::Error::other("便签编号为空或重复"));
        }
        let mut ids = HashSet::new();
        for scene in &mut self.scenes {
            if !ids.insert(scene.id) {
                return Err(io::Error::other("场景编号重复"));
            }
            if scene.groups.is_empty()
                || scene.groups.len() > 8
                || scene
                    .groups
                    .iter()
                    .enumerate()
                    .any(|(i, g)| scene.groups[..i].iter().any(|v| v.eq_ignore_ascii_case(g)))
                || scene
                    .groups
                    .iter()
                    .any(|g| g.trim().is_empty() || g.chars().count() > 16 || g.chars().any(char::is_control))
            {
                return Err(io::Error::other("贴图组配置无效"));
            }
            if scene.active_group.is_some_and(|n| n >= scene.groups.len()) {
                scene.active_group = Some(0)
            }
            if scene.basket_target.is_some_and(|n| n >= scene.rods.len()) {
                scene.basket_target = None
            }
            if scene.rods.len() > MAX_ROPES || scene.default >= scene.rods.len() {
                return Err(io::Error::other("无效的杆布局"));
            }
            for row in &scene.rods {
                if row.items.len() > CAPACITY
                    || row.items.iter().any(|it| match it {
                        Item::Link(s) => !web(s),
                        Item::Note(id) => !note_ids.contains(id),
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
        self.edge_band = self.edge_band.clamp(1, 16);
        self.prune_labels();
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
            // 仅对旧版原始工具栏补齐新图标。新版手动精简为同样顺序时也应保留。
            let legacy = json.get("extra_keys").is_none();
            let mut restored: Self = serde_json::from_value(json)?;
            let original = default_toolbar();
            if !restored.toolbar_customized
                && (legacy && restored.toolbar.iter().copied().eq(0..13)
                    || [30, 31].iter().any(|&omitted| {
                        restored.toolbar.iter().copied().eq(original.iter().copied().filter(|&i| i != omitted))
                    })
                    || restored.toolbar.iter().copied().eq(original.iter().copied().filter(|&i| i < 30)))
            {
                restored.toolbar = original;
            }
            restored
        };
        if import {
            // 通过备份导入时不继承自动清理，需在本机重新选择。
            state.retention_days = 0;
            // 未完成截图的保存授权只在本机生效，不能由备份开启。
            state.draft_enabled = false;
            state.home_images = false;
            state.home_notes = false;
            state.screenshots.extend(state.owned.drain());
            let base = now();
            for (i, scene) in state.scenes.iter_mut().enumerate() {
                scene.id = base + i as u64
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
        flag!(long_press, "LongPressEdit");
        flag!(update_notice, "BalloonNotify");
        flag!(edge_slide, "EdgeSlideTrigger");
        flag!(basket_pending, "BasketPendingOnly");
        s.preferred_display = string(&v["PreferredDisplay"]);
        s.disabled_displays =
            array(&v["DisabledDisplays"]).iter().filter_map(|i| i.as_str().map(String::from)).collect();
        s.basket_days = v["BasketTimeFilter"].as_u64().unwrap_or(0) as usize;
        s.basket_filter = v["BasketSourceFilter"].as_u64().unwrap_or(0) as usize;
        s.basket_page = v["BasketPageIndex"].as_u64().unwrap_or(0) as usize;
        if let Some(map) = v["ScreenshotSources"].as_object() {
            for (path, value) in map {
                if value == true {
                    s.screenshots.insert(path.clone());
                }
            }
        }
        if let Some(map) = v["WindowPlacements"].as_object() {
            for (key, value) in map {
                if let (Some(x), Some(y)) = (value["Left"].as_f64(), value["Top"].as_f64()) {
                    s.positions.insert(key.to_ascii_lowercase(), [x as i32, y as i32]);
                }
            }
        }
        let num = |key: &str, d: f64| v[key].as_f64().unwrap_or(d);
        s.min = num("ThumbnailMinWidth", 64.) as i32;
        s.max = num("ThumbnailMaxWidth", 142.) as i32;
        s.slide = num("SlideDistancePercent", 3.) as i32;
        s.edge_band = num("EdgeBand", 4.) as i32;
        if v["FocusMode"] == true {
            s.focus_until = if v["FocusUntilUtc"].is_null() {
                u64::MAX
            } else {
                string(&v["FocusUntilUtc"])
                    .trim_start_matches("/Date(")
                    .split(|c: char| !c.is_ascii_digit())
                    .next()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0)
            };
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
            s.texts.push(Note {
                id: string(&t["Id"]),
                content: string(&t["Content"]),
                created,
                title: String::new(),
                category: String::new(),
                pinned: false,
            });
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
            scene.legacy_id = w["Id"].as_str().filter(|id| !id.is_empty()).map(str::to_owned);
            while s.scenes.iter().any(|s| s.id == scene.id) {
                scene.id += 1
            }
            let notes: HashMap<String, String> = serde_json::from_value(data["NoteMounts"].clone()).unwrap_or_default();
            let links: HashMap<String, String> = serde_json::from_value(data["LinkMounts"].clone()).unwrap_or_default();
            scene.rods.clear();
            for (i, r) in array(&data["Ropes"]).iter().enumerate() {
                if let Some(key) = w["Id"].as_str() {
                    if r["Id"] == v["BasketTargetRopes"][key] {
                        scene.basket_target = Some(i)
                    }
                }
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
                scene.rods.push(Rod { name: string(&r["Name"]), items, pull_locked: false });
            }
            s.scenes.push(scene)
        }
        s.validate()?;
        Ok(s)
    }
    /// 写入文件前确认场景容量和旧版身份。只有未使用的默认场景可以被替换。
    pub fn legacy_start(&self, old: &Self, has_pins: bool) -> io::Result<usize> {
        let empty = !has_pins
            && self.scenes.len() == 1
            && self.rack().rods.len() == 1
            && self.rack().rods[0].items.is_empty()
            && self.rack().groups == ["默认组"]
            && self.images.is_empty()
            && self.texts.is_empty()
            && self.rack().legacy_id.is_none()
            && self.rack().name == Self::default().rack().name
            && self.rack().rods[0].name == "默认绳子";
        let start = if empty { 0 } else { self.scenes.len() };
        if old.scenes.len() + start > 8 {
            return Err(io::Error::other("合并后超过 8 个场景，未修改资料"));
        }
        let mut sources: HashSet<_> = self.scenes.iter().filter_map(|s| s.legacy_id.as_deref()).collect();
        for scene in &old.scenes {
            let id = scene.legacy_id.as_deref().ok_or_else(|| io::Error::other("缺少旧版场景编号，请使用导入备份"))?;
            if !sources.insert(id) {
                return Err(io::Error::other("包含已迁移或重复的场景，未修改资料"));
            }
        }
        Ok(start)
    }
    /// 已有资料只追加场景，保留本机采集、更新和快捷键偏好。
    pub fn merge_legacy(&self, mut old: Self, start: usize) -> io::Result<Self> {
        old.collect_image = self.collect_image;
        old.collect_text = self.collect_text;
        old.update_notice = self.update_notice;
        old.watch = self.watch;
        old.daily_backup = self.daily_backup;
        old.draft_enabled = self.draft_enabled;
        old.home_images = self.home_images;
        old.home_notes = self.home_notes;
        old.clip_exclusions.clone_from(&self.clip_exclusions);
        if start == 0 {
            old.validate()?;
            return Ok(old);
        }
        let mut merged = self.clone();
        let mut next = now();
        let mut ids: HashSet<_> = self.texts.iter().map(|t| t.id.clone()).collect();
        let mut notes = HashMap::new();
        for mut note in old.texts {
            let source = note.id.clone();
            if !ids.insert(source.clone()) {
                loop {
                    next += 1;
                    note.id = next.to_string();
                    if ids.insert(note.id.clone()) {
                        break;
                    }
                }
            }
            if notes.insert(source, note.id.clone()).is_some() {
                return Err(io::Error::other("旧版便签编号重复"));
            }
            merged.texts.push(note)
        }
        merged.texts.sort_by_key(|t| std::cmp::Reverse(t.created));
        let mut images: HashSet<_> = self.images.iter().cloned().collect();
        for p in old.images {
            if images.insert(p.clone()) {
                merged.images.push(p)
            }
        }
        merged.screenshots.extend(old.screenshots);
        for mut scene in old.scenes {
            for item in scene.rods.iter_mut().flat_map(|r| &mut r.items).chain(&mut scene.locked) {
                if let Item::Note(id) = item {
                    if let Some(new) = notes.get(id) {
                        *id = new.clone()
                    }
                }
            }
            if merged.scenes.iter().any(|s| s.name == scene.name) {
                scene.name.push_str(" · 1.x")
            }
            merged.scenes.push(scene)
        }
        merged.validate()?;
        Ok(merged)
    }
    /// 清掉已完全移除的文件与网址别名，不影响仍被其他场景引用的同一项目。
    pub fn prune_labels(&mut self) {
        if self.labels.is_empty() {
            return;
        }
        let paths: HashSet<_> = self
            .scenes
            .iter()
            .flat_map(|s| &s.rods)
            .flat_map(|r| &r.items)
            .filter(|it| !matches!(it, Item::Note(_)))
            .map(Item::path)
            .chain(self.images.iter().map(String::as_str))
            .collect();
        self.labels.retain(|path, name| {
            paths.contains(path.as_str())
                && !name.trim().is_empty()
                && name.chars().count() <= 40
                && !name.chars().any(char::is_control)
        });
    }
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let temp = path.with_extension("json.tmp");
        let bytes = serde_json::to_vec(self)?;
        if bytes.len() > 64 * 1024 * 1024 {
            return Err(io::Error::other("配置超过 64 MiB，已保留上次保存的版本"));
        }
        {
            use std::io::Write;
            let mut file = fs::File::create(&temp)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
        }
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
pub fn height(theme: usize, row: usize, x: f32, anchor: f32, pull: f32, gap: i32) -> f32 {
    let x = x.clamp(0., 1.);
    let y = row as f32 * gap as f32;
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
    fn expiration_is_opt_in_and_protects_mounts_and_stars() {
        let mut state = State::default();
        let at = 100 * 86400000u64;
        let mut list = Vec::new();
        for name in ["过期", "收藏", "另一个场景", "保留"] {
            let id = state.add_text(name.into()).unwrap();
            state.texts[0].created = if name == "保留" { at } else { 1 };
            list.push(Item::Note(id))
        }
        state.favorites.insert(list[1].clone());
        state.scenes.push(Scene::new("其他".into()));
        state.scenes[1].place(list[2].clone(), 0, 0);
        state.collect(r"D:\Captures\截图_1200.png".into(), true, false);
        state.collect(r"D:\外部\截图_1300.png".into(), false, false);
        assert!(state.expired(at).is_empty());
        state.retention_days = 7;
        let expired = state.expired(at);
        assert_eq!(expired, vec![list[0].clone(), Item::Image(r"D:\Captures\截图_1200.png".into())]);
        state.forget(&expired);
        assert_eq!(state.images, [r"D:\外部\截图_1300.png"]);
        assert_eq!(state.texts.len(), 3);
        assert_eq!(state.scenes[1].locate(&list[2]), Some((0, 0)));
    }
    #[test]
    fn migrate_toolbar_only_once_and_restore_all_bindings() {
        let mut state = State { toolbar: (0..13).collect(), ..State::default() };
        let file = std::env::temp_dir().join(format!("ClothesRack-keys-{}-{}.json", std::process::id(), now()));
        let mut legacy = serde_json::to_value(&state).unwrap();
        legacy.as_object_mut().unwrap().remove("extra_keys");
        std::fs::write(&file, serde_json::to_vec(&legacy).unwrap()).unwrap();
        let migrated = State::read(&file, false).unwrap();
        assert_eq!(migrated.toolbar, default_toolbar());
        assert_eq!(migrated.hotkey(2), (32, 3));
        assert_eq!(migrated.hotkey(3), (86, 3));
        for i in 0..SHORTCUTS.len() {
            state.set_hotkey(i, (65 + i as u32, 6))
        }
        state.draft_enabled = true;
        std::fs::write(&file, serde_json::to_vec(&state).unwrap()).unwrap();
        assert!(!State::read(&file, true).unwrap().draft_enabled);
        let restored = State::read(&file, false).unwrap();
        assert!(restored.draft_enabled);
        assert_eq!(restored.toolbar, state.toolbar);
        for i in 0..SHORTCUTS.len() {
            assert_eq!(restored.hotkey(i), (65 + i as u32, 6))
        }
        std::fs::remove_file(file).unwrap();
    }
    #[test]
    fn new_hover_and_toolbar_preserve_explicit_settings() {
        assert!(State::default().hover);
        let mut old = State { hover: false, ..State::default() };
        old.toolbar.retain(|&i| i != 30);
        let file = std::env::temp_dir().join(format!("Rack-hover-{}-{}.json", std::process::id(), now()));
        let mut fixture = serde_json::to_value(&old).unwrap();
        fixture.as_object_mut().unwrap().remove("toolbar_customized");
        std::fs::write(&file, serde_json::to_vec(&fixture).unwrap()).unwrap();
        let upgraded = State::read(&file, false).unwrap();
        assert!(!upgraded.hover && upgraded.toolbar.contains(&30));
        old.toolbar_customized = true;
        old.save(&file).unwrap();
        let restored = State::read(&file, false).unwrap();
        assert_eq!(old.toolbar, restored.toolbar);
        assert!(!restored.hover);
        std::fs::remove_file(file).unwrap();
    }
    #[test]
    fn toolbar_upgrade_preserves_choice_and_adds_badge() {
        let mut s = State::default();
        assert!(s.compact_tools);
        s.compact_tools = false;
        s.toolbar.retain(|id| *id != 31);
        let path = std::env::temp_dir().join(format!("Rack-toolbar-{}-{}.json", std::process::id(), now()));
        s.save(&path).unwrap();
        let restored = State::read(&path, false).unwrap();
        assert!(restored.toolbar.contains(&31) && !restored.compact_tools);
        s.toolbar_customized = true;
        s.save(&path).unwrap();
        assert!(!State::read(&path, false).unwrap().toolbar.contains(&31));
        std::fs::remove_file(path).unwrap()
    }
    #[test]
    fn preferences_compatibility_and_toolbar_bounds() {
        let mut state: State =
            serde_json::from_str(r#"{"toolbar":[99,2,2,1],"retention_days":1,"appearance":100}"#).unwrap();
        state.validate().unwrap();
        assert_eq!(state.toolbar, [2, 1, 0, 7]);
        assert_eq!((state.retention_days, state.appearance), (0, 2));
        assert!(state.lens && state.crosshair && state.pin_auto_hide);
    }
    #[test]
    fn batch_forget_preserves_other_scenes_and_unselected_records() {
        let mut s = State::default();
        let note = Item::Note(s.add_text("示例".into()).unwrap());
        let file = Item::File("保留".into());
        let photo = Item::Image("截图".into());
        s.collect("截图".into(), true, false);
        s.collect("外部".into(), false, false);
        s.scenes.push(Scene::new("其他".into()));
        for scene in &mut s.scenes {
            scene.rods[0].items = vec![note.clone(), photo.clone(), file.clone()];
            scene.locked = scene.rods[0].items.clone();
        }
        s.forget(&[note, photo, file.clone()]);
        assert!(s.rack().rods[0].items.is_empty() && s.rack().locked.is_empty());
        assert!(s.owned.is_empty() && s.screenshots.is_empty() && s.texts.is_empty());
        assert_eq!(s.images, ["外部"]);
        assert_eq!(s.scenes[1].rods[0].items, std::slice::from_ref(&file));
        assert_eq!(s.scenes[1].locked, [file]);
    }
    #[test]
    fn legacy() {
        let v = serde_json::json!({"Ropes":[{"Id":"r","Name":"素材","Images":["n","w","D:\\a.png"]}],"Theme":"steel",
            "FocusMode":true,"FocusUntilUtc":null,"EdgeBand":8,"DefaultRope":"r","Texts":[{"Id":"id","Content":"示例","CreatedUtc":"/Date(123456)/"}],
            "NoteMounts":{"n":"id"},"LinkMounts":{"w":"https://example.org"},"ShowTextCopyFeedback":true,"Collection":["D:\\a.png"]});
        let s = State::legacy(&v).unwrap();
        assert_eq!(s.theme, 6);
        assert_eq!(s.edge_band, 8);
        assert_eq!(s.focus_label(), "持续专注");
        assert!(s.text_feedback);
        assert_eq!(s.rack().rods[0].items[0].name(&s), "示例");
        assert_eq!(s.texts[0].created, 123456);
        assert!(s.owned.is_empty());
    }
    #[test]
    fn migration_capacity_and_preferences() {
        let current = State::default();
        let mut old = State { theme: 6, collect_image: true, collect_text: true, ..Default::default() };
        for i in 0..8 {
            let mut scene = Scene::new(format!("场景 {i}"));
            scene.id = 100 + i;
            scene.legacy_id = Some(format!("workspace-{i}"));
            if i == 0 {
                old.scenes[0] = scene
            } else {
                old.scenes.push(scene)
            }
        }
        assert!(current.legacy_start(&old, true).is_err());
        let start = current.legacy_start(&old, false).unwrap();
        let merged = current.merge_legacy(old, start).unwrap();
        assert_eq!(merged.scenes.len(), 8);
        assert_eq!(merged.theme, 6);
        assert!(!merged.collect_image && !merged.collect_text);
        let mut bad = State::default();
        bad.add_text("测试".into());
        bad.texts.push(bad.texts[0].clone());
        assert!(bad.validate().is_err());
    }
    #[test]
    fn display_and_group_limits() {
        let mut s = State { preferred_display: "B".into(), ..Default::default() };
        assert!(s.allow_edge("B", true, false));
        assert!(!s.allow_edge("A", true, false));
        assert!(s.allow_edge("A", false, false));
        s.trigger = false;
        assert!(s.allow_edge("A", false, true));
        s.disabled_displays.insert("A".into());
        assert!(!s.allow_edge("A", false, true));
        let scene = s.rack_mut();
        assert!(scene.group_name(0, "设计"));
        assert!(!scene.group_name(1, " 设计 "));
        for n in 1..8 {
            assert!(scene.group_name(n, &format!("示例{n}")))
        }
        assert!(!scene.group_name(8, "超限"));
        assert!(!scene.group_name(7, "\n"));
        scene.active_group = Some(12);
        scene.basket_target = Some(12);
        s.validate().unwrap();
        assert_eq!(s.rack().active_group, Some(0));
        assert_eq!(s.rack().basket_target, None);
        s.scenes.push(s.rack().clone());
        assert!(s.validate().is_err())
    }
    #[test]
    fn old_group_defaults_and_sources() {
        let mut v = serde_json::to_value(State::default()).unwrap();
        v["scenes"][0].as_object_mut().unwrap().remove("groups");
        v.as_object_mut().unwrap().remove("screenshots");
        v["owned"] = serde_json::json!([r"D:\test.png"]);
        let mut s: State = serde_json::from_value(v).unwrap();
        s.validate().unwrap();
        assert!(s.screenshots.contains(r"D:\test.png"));
        assert_eq!(s.rack().groups.len(), 3);
        assert_eq!(Scene::new("新建".into()).groups.len(), 1)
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
    fn labels_do_not_modify_paths_or_expose_link_credentials() {
        let mut s = State::default();
        let url = Item::Link("https://name:sample@www.demo.invalid:8080/space?a=1".into());
        assert_eq!(url.label(&s), "demo.invalid:8080");
        s.labels.insert(url.path().to_owned(), "开发文档".into());
        s.rack_mut().place(url.clone(), 0, 0);
        s.prune_labels();
        assert_eq!(url.label(&s), "开发文档");
        assert_eq!(url.name(&s), url.path());
        let file = Item::File(r"D:\示例\工具.lnk".into());
        assert_eq!(file.label(&s), "工具");
        s.labels.insert(file.path().into(), "软件".into());
        s.rack_mut().place(file.clone(), 0, 1);
        let renamed = Item::File(r"D:\示例\新版.lnk".into());
        assert!(s.relink(&file, renamed.clone()));
        assert_eq!(renamed.label(&s), "软件");
        s.rack_mut().remove(&url);
        s.prune_labels();
        assert_eq!(s.labels.len(), 1);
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
                assert_eq!(height(i, 0, 0., 0.3, p, 29), height(i, 0, 0., 0.3, 0., 29));
            } else {
                assert!(p <= 12.)
            }
        }
    }
}
