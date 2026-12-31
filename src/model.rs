//! 全局偏好与每个工作场景独立的挂载顺序。只允许清理本应用自行创建并登记的截图。
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH};

/// 挂架、样卡和设置面板共用颜色。深色用于白字底，绳色和点缀色用于挂件。
#[derive(Clone, Copy)]
pub struct Material {
    pub key: &'static str,
    pub name: &'static str,
    pub ink: u32,
    pub cord: u32,
    pub trim: u32,
}

// 主题编号已随配置和迁移包持久化，按末尾追加，展示顺序由外观页单独控制。
pub const MATERIALS: [Material; 121] = [
    // 基础材质
    Material { key: "classic", name: "经典银灰", ink: 0xff385577, cord: 0xffa9bccb, trim: 0xfff5fbff },
    Material { key: "linen", name: "棉麻木夹", ink: 0xff855229, cord: 0xffd89853, trim: 0xffffd59b },
    Material { key: "porcelain", name: "奶白轻盈", ink: 0xff785847, cord: 0xffe5d9c4, trim: 0xfffffdf4 },
    Material { key: "color", name: "柔彩日常", ink: 0xff656097, cord: 0xff92aed0, trim: 0xffeba9ac },
    Material { key: "graphite", name: "石墨金属", ink: 0xff324050, cord: 0xff435366, trim: 0xff9baebf },
    Material { key: "wood", name: "实木圆杆", ink: 0xff7a462c, cord: 0xffbc743a, trim: 0xffffd490 },
    Material { key: "steel", name: "不锈钢圆管", ink: 0xff3e5f78, cord: 0xffa8bfd2, trim: 0xffeef9ff },
    Material { key: "rainbow", name: "彩虹拱线", ink: 0xff6553a1, cord: 0xffa781e9, trim: 0xffff9173 },
    Material { key: "frost", name: "磨砂玻璃", ink: 0xff316484, cord: 0xff70abbe, trim: 0xffe1faff },
    Material { key: "acrylic", name: "透明亚克力", ink: 0xff206d6a, cord: 0xff6abdb3, trim: 0xffd8fffa },
    Material { key: "walnut", name: "深胡桃木", ink: 0xff5c3829, cord: 0xff955835, trim: 0xffdb9a65 },
    Material { key: "custom", name: "自定义绳线", ink: 0xff32596d, cord: 0xff24897f, trim: 0xffa8ede8 },
    Material { key: "lantern", name: "暖光灯串", ink: 0xff895021, cord: 0xffbd8247, trim: 0xffffce88 },
    Material { key: "sakura", name: "樱花藤蔓", ink: 0xff944361, cord: 0xff759c62, trim: 0xffef879e },
    Material { key: "marine", name: "海盐编绳", ink: 0xff126071, cord: 0xff107b90, trim: 0xff76d4cf },
    Material { key: "starlight", name: "月夜星河", ink: 0xff4f4387, cord: 0xff7265b5, trim: 0xffffd789 },
    // 新春特辑
    Material { key: "spring", name: "新春纳福", ink: 0xffb51d2d, cord: 0xffd7212f, trim: 0xffffc452 },
    Material { key: "koi", name: "锦鲤迎春", ink: 0xffb31e32, cord: 0xfff04527, trim: 0xffffd653 },
    Material { key: "plum", name: "梅开五福", ink: 0xff98234c, cord: 0xffc7436c, trim: 0xffffbf8b },
    Material { key: "ingot", name: "金玉满堂", ink: 0xff913527, cord: 0xffcd2c2e, trim: 0xfff9c445 },
    // 十二生肖
    Material { key: "rat", name: "子鼠探春", ink: 0xff524477, cord: 0xff8673bd, trim: 0xfff7b8b1 },
    Material { key: "ox", name: "丑牛耕福", ink: 0xff784536, cord: 0xffb1664a, trim: 0xffffd67b },
    Material { key: "tiger", name: "寅虎生威", ink: 0xffa0401a, cord: 0xffe57721, trim: 0xff543346 },
    Material { key: "rabbit", name: "卯兔望月", ink: 0xffa93464, cord: 0xffd7588d, trim: 0xffffe9a3 },
    Material { key: "dragon", name: "辰龙腾云", ink: 0xff126457, cord: 0xff158675, trim: 0xffffd172 },
    Material { key: "snake", name: "巳蛇衔珠", ink: 0xff356729, cord: 0xff7eae46, trim: 0xfff7dd69 },
    Material { key: "horse", name: "午马逐风", ink: 0xff9d3625, cord: 0xffd95327, trim: 0xffffbe65 },
    Material { key: "goat", name: "未羊如意", ink: 0xff7d5036, cord: 0xffc48e61, trim: 0xffffe5ae },
    Material { key: "monkey", name: "申猴摘桃", ink: 0xff873b27, cord: 0xffb95c35, trim: 0xffffba79 },
    Material { key: "rooster", name: "酉鸡报晓", ink: 0xff9f2430, cord: 0xffda3731, trim: 0xffffd365 },
    Material { key: "dog", name: "戌狗守岁", ink: 0xff815026, cord: 0xffdd8a30, trim: 0xfffff3c8 },
    Material { key: "pig", name: "亥猪迎喜", ink: 0xffa13651, cord: 0xffea6f87, trim: 0xffffc374 },
    // 二十四节气
    Material { key: "lichun", name: "立春·抽芽", ink: 0xff326724, cord: 0xff68a549, trim: 0xfff9da63 },
    Material { key: "yushui", name: "雨水·新霁", ink: 0xff136578, cord: 0xff2897af, trim: 0xff92edee },
    Material { key: "jingzhe", name: "惊蛰·初雷", ink: 0xff5f4b89, cord: 0xff9075b9, trim: 0xffffc453 },
    Material { key: "chunfen", name: "春分·纸鸢", ink: 0xff9d3653, cord: 0xffe56766, trim: 0xff75cfc5 },
    Material { key: "qingming", name: "清明·柳色", ink: 0xff246248, cord: 0xff439170, trim: 0xffbfe575 },
    Material { key: "guyu", name: "谷雨·新茶", ink: 0xff4e6b24, cord: 0xff89a936, trim: 0xfff2cf70 },
    Material { key: "lixia", name: "立夏·青蛙", ink: 0xff146944, cord: 0xff31a865, trim: 0xfffce17e },
    Material { key: "xiaoman", name: "小满·麦青", ink: 0xff80601c, cord: 0xff9dba4e, trim: 0xffffd96d },
    Material { key: "mangzhong", name: "芒种·金穗", ink: 0xff935212, cord: 0xffd79225, trim: 0xffffe98b },
    Material { key: "xiazhi", name: "夏至·向阳", ink: 0xffa04c15, cord: 0xfffca321, trim: 0xffffe675 },
    Material { key: "xiaoshu", name: "小暑·荷风", ink: 0xff0d695c, cord: 0xff1da595, trim: 0xffff96b0 },
    Material { key: "dashu", name: "大暑·冰瓜", ink: 0xffb32946, cord: 0xffe95669, trim: 0xff65bd73 },
    Material { key: "liqiu", name: "立秋·梧叶", ink: 0xff945016, cord: 0xffe08828, trim: 0xffffbf54 },
    Material { key: "chushu", name: "处暑·流萤", ink: 0xff264d5c, cord: 0xff33797f, trim: 0xfff8ed66 },
    Material { key: "bailu", name: "白露·凝珠", ink: 0xff346080, cord: 0xff6aa6c0, trim: 0xffe8fafe },
    Material { key: "qiufen", name: "秋分·桂香", ink: 0xff885614, cord: 0xffe49b30, trim: 0xfffff0a0 },
    Material { key: "hanlu", name: "寒露·南雁", ink: 0xff425478, cord: 0xff7988aa, trim: 0xfffdaf7d },
    Material { key: "shuangjiang", name: "霜降·柿红", ink: 0xffac361b, cord: 0xffe55e2c, trim: 0xff93ae57 },
    Material { key: "lidong", name: "立冬·松果", ink: 0xff584337, cord: 0xff955637, trim: 0xff88b394 },
    Material { key: "xiaoxue", name: "小雪·初晶", ink: 0xff2d6088, cord: 0xff509bd3, trim: 0xffc9f7ff },
    Material { key: "daxue", name: "大雪·雪人", ink: 0xff385289, cord: 0xff526fa9, trim: 0xfff18a73 },
    Material { key: "dongzhi", name: "冬至·汤圆", ink: 0xff943b55, cord: 0xffd45d6d, trim: 0xfffde5b8 },
    Material { key: "xiaohan", name: "小寒·红莓", ink: 0xff97273d, cord: 0xffd83e52, trim: 0xff6cb696 },
    Material { key: "dahan", name: "大寒·腊梅", ink: 0xff734427, cord: 0xff936045, trim: 0xffffcc4b },
    // 节日庆典
    Material { key: "duanwu", name: "端午粽香", ink: 0xff176048, cord: 0xff309265, trim: 0xffe2c874 },
    Material { key: "mid-autumn", name: "桂月中秋", ink: 0xff494286, cord: 0xff6a5cb6, trim: 0xffffd364 },
    Material { key: "xmas", name: "雪夜圣诞", ink: 0xff12624e, cord: 0xff188266, trim: 0xffed4a50 },
    Material { key: "pumpkin", name: "南瓜夜游", ink: 0xff66367e, cord: 0xff9247a3, trim: 0xffffa337 },
    // 国漫经典
    Material { key: "sword", name: "云海飞剑", ink: 0xff1c5879, cord: 0xff297daa, trim: 0xffd2edea },
    Material { key: "lotus-lamp", name: "青莲宝灯", ink: 0xff186457, cord: 0xff1a927a, trim: 0xffffca66 },
    Material { key: "fox", name: "玄山灵狐", ink: 0xffa4322a, cord: 0xffda4b37, trim: 0xffffdc97 },
    Material { key: "lion", name: "锦绣狮舞", ink: 0xffa92427, cord: 0xffe33831, trim: 0xffffc43f },
    // 日漫物语
    Material { key: "furin", name: "夏祭风铃", ink: 0xff1a5d83, cord: 0xff3194c3, trim: 0xffff8977 },
    Material { key: "rail", name: "星轨电车", ink: 0xff354886, cord: 0xff5766b2, trim: 0xfff8b85b },
    Material { key: "crane", name: "晴空纸鹤", ink: 0xff256785, cord: 0xff339ab6, trim: 0xfff57985 },
    Material { key: "ramen", name: "海街拉面", ink: 0xff9d3533, cord: 0xffd34531, trim: 0xffffc157 },
    // 环球动画
    Material { key: "balloon", name: "浮岛气球", ink: 0xff99345d, cord: 0xffe45675, trim: 0xffffd662 },
    Material { key: "whale", name: "鲸游云海", ink: 0xff18578b, cord: 0xff3689cb, trim: 0xff7de6dd },
    Material { key: "castle", name: "奇妙城堡", ink: 0xff6241a2, cord: 0xff885cc7, trim: 0xffffaac7 },
    Material { key: "rocket", name: "星港火箭", ink: 0xff274a85, cord: 0xff4269ae, trim: 0xfff96748 },
    // 经典游戏
    Material { key: "joystick", name: "像素街机", ink: 0xff693a99, cord: 0xff944ae8, trim: 0xff4fe2ec },
    Material { key: "treasure", name: "幻境宝箱", ink: 0xff74401b, cord: 0xffb4502b, trim: 0xffffc93f },
    Material { key: "starship", name: "星际战机", ink: 0xff1e507d, cord: 0xff297dc5, trim: 0xfff7675e },
    Material { key: "handheld", name: "掌上时光", ink: 0xff176459, cord: 0xff35977b, trim: 0xff9adb92 },
    // 电影光影
    Material { key: "film", name: "复古放映", ink: 0xff6a4530, cord: 0xff9f6234, trim: 0xffebc182 },
    Material { key: "slate", name: "银幕开场", ink: 0xff273445, cord: 0xff415369, trim: 0xffe1e7eb },
    Material { key: "western", name: "落日西部", ink: 0xff893520, cord: 0xffc6502b, trim: 0xfffdbc4b },
    Material { key: "neon", name: "霓虹雨巷", ink: 0xff783492, cord: 0xffb44fd9, trim: 0xff46e8f2 },
    // 绘画风格
    Material { key: "ink", name: "水墨远山", ink: 0xff344c55, cord: 0xff5d7881, trim: 0xffd7e4da },
    Material { key: "oils", name: "油彩星夜", ink: 0xff2d4589, cord: 0xff3a66b8, trim: 0xffffd344 },
    Material { key: "watercolor", name: "水彩花束", ink: 0xffa23866, cord: 0xffd75c81, trim: 0xff6ac8b6 },
    Material { key: "collage", name: "几何拼贴", ink: 0xff274898, cord: 0xff3466c3, trim: 0xffffc443 },
    // 材质质感
    Material { key: "blue-china", name: "青花瓷韵", ink: 0xff1c4b97, cord: 0xff2c69bb, trim: 0xffe3f5ff },
    Material { key: "amber", name: "琥珀流金", ink: 0xff894117, cord: 0xffcc681f, trim: 0xffffc545 },
    Material { key: "jade", name: "翡翠玉环", ink: 0xff115f4f, cord: 0xff15916a, trim: 0xff96f3bd },
    Material { key: "crystal", name: "切面水晶", ink: 0xff5d3b9f, cord: 0xff8466d1, trim: 0xff79e3f5 },
    // 经典配色
    Material { key: "coast", name: "蓝白海岸", ink: 0xff135088, cord: 0xff1676bc, trim: 0xfff5fbff },
    Material { key: "onyx", name: "黑金典藏", ink: 0xff252737, cord: 0xff202230, trim: 0xffeeb653 },
    Material { key: "matcha", name: "抹茶奶绿", ink: 0xff46642c, cord: 0xff709a57, trim: 0xffffe6b9 },
    Material { key: "berry", name: "莓果撞色", ink: 0xff9b2856, cord: 0xffdf3772, trim: 0xff47c8cd },
    // 旧编号不变。春夏秋冬按顺序排列，自动跟随和手动选择共用主题。
    Material { key: "spring-garden", name: "春·花间蝶", ink: 0xff25684b, cord: 0xff62ad71, trim: 0xffffa3b2 },
    Material { key: "summer-bay", name: "夏·逐浪湾", ink: 0xff105f89, cord: 0xff1ba8c1, trim: 0xffffcc56 },
    Material { key: "autumn-woods", name: "秋·枫林集", ink: 0xff9c401d, cord: 0xffd5672a, trim: 0xffffc853 },
    Material { key: "winter-cabin", name: "冬·雪夜灯", ink: 0xff304780, cord: 0xff689cda, trim: 0xffe2f9ff },
    Material { key: "pixel-trail", name: "像素冒险", ink: 0xff204788, cord: 0xff278cc6, trim: 0xffffce3c },
    // 新主题仅追加，持久化编号与旧安装一致。
    Material { key: "vine", name: "七彩葫芦", ink: 0xff15624c, cord: 0xff508747, trim: 0xffffd05b },
    Material { key: "sky-patrol", name: "云端巡航", ink: 0xff19588b, cord: 0xff3d98bf, trim: 0xffffc240 },
    Material { key: "paper-kites", name: "纸鸢放学", ink: 0xff964052, cord: 0xffdc7277, trim: 0xffffc76e },
    Material { key: "go-club", name: "少年棋社", ink: 0xff55402d, cord: 0xffa87244, trim: 0xfff4d38c },
    Material { key: "tape", name: "随身磁带", ink: 0xff392c83, cord: 0xff705ece, trim: 0xffff8ab4 },
    Material { key: "blocks", name: "积木小镇", ink: 0xff1a5290, cord: 0xff247fc5, trim: 0xffffad4a },
    Material { key: "reed", name: "墨池初晴", ink: 0xff154e4b, cord: 0xff3f7365, trim: 0xfff1aca5 },
    Material { key: "ribbon", name: "莲火红绫", ink: 0xff981e41, cord: 0xffdd3750, trim: 0xffffd378 },
    Material { key: "desert", name: "鹿鸣沙海", ink: 0xff7e4121, cord: 0xffc87546, trim: 0xff7bdfca },
    Material { key: "cloud-palace", name: "云上仙阙", ink: 0xff23617b, cord: 0xff4496ad, trim: 0xffffd66e },
    Material { key: "carp", name: "海棠游鲤", ink: 0xff9b2e4a, cord: 0xffdb5169, trim: 0xffffb0a5 },
    Material { key: "forest-letter", name: "竹隐来信", ink: 0xff216047, cord: 0xff65a467, trim: 0xfff6ce61 },
    Material { key: "flying-home", name: "云游小屋", ink: 0xff205978, cord: 0xff2893aa, trim: 0xffff9666 },
    Material { key: "sky-lights", name: "天灯夜航", ink: 0xff673570, cord: 0xff9961ab, trim: 0xffffbf46 },
    Material { key: "glass-tower", name: "冰晶城", ink: 0xff225589, cord: 0xff61a2dd, trim: 0xffe3faff },
    Material { key: "reef", name: "珊瑚来客", ink: 0xff035d73, cord: 0xff028dad, trim: 0xffff8968 },
    Material { key: "spring-train", name: "花间小站", ink: 0xff913855, cord: 0xffd8618c, trim: 0xffffdc9a },
    Material { key: "post-cat", name: "午夜邮差", ink: 0xff433673, cord: 0xff5d538e, trim: 0xfffec94f },
    Material { key: "cap-scout", name: "蘑菇远征", ink: 0xff245081, cord: 0xff3285b1, trim: 0xffffc353 },
    Material { key: "orbital", name: "星环漫游", ink: 0xff272970, cord: 0xff5453be, trim: 0xff6de3e1 },
    Material { key: "brass", name: "黄铜齿轮", ink: 0xff624025, cord: 0xffa66429, trim: 0xffffd66c },
    Material { key: "oak", name: "橡果林间", ink: 0xff335730, cord: 0xff669342, trim: 0xfff3c35a },
    Material { key: "sugar-boat", name: "糖果飞艇", ink: 0xff98375c, cord: 0xffe07192, trim: 0xffffcc64 },
    Material { key: "rain-tea", name: "雨巷茶铺", ink: 0xff215a58, cord: 0xff599a89, trim: 0xffffb172 },
];
/// 春节绳线沿用普通柔性挂点，编号在已有材质后追加。
pub const SPRING: usize = 16;
pub const SEASONS: [usize; 4] = [92, 93, 94, 95];
pub const PIXEL_TRAIL: usize = 96;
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
        "png" | "jpg" | "jpeg" | "bmp" | "gif" | "tif" | "tiff" | "ico" | "webp"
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
    /// 便签只保存文件引用，图片原件不会因移除附件或删除便签而回收。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<String>,
    /// 编辑时间单独参与检索，避免编辑操作重置收集和保留期限。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edited: Option<u64>,
    /// 最近一次成功复制的编号随便签保存，确保回收站和按条恢复不会遗漏进度。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template_number: Option<u64>,
    pub id: String,
    pub content: String,
    pub created: u64,
    /// 最近一次再次收集的时间，原始创建时间保持不变。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_collected: Option<u64>,
    /// 展示名称和分类不参与复制，旧便签反序列化后仍以正文显示。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub category: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
}
impl Note {
    /// 筛选、显示和清理以同一个日期为准，兼容没有再次收集时间的历史记录。
    pub fn activity(&self) -> u64 {
        self.last_collected.unwrap_or(self.created).max(self.created)
    }
}

/// 轻量识别只决定文字的标记样式和可选分流，不执行代码或访问网址。
pub fn note_kind(s: &str) -> &'static str {
    let s = s.trim();
    if web(s) {
        return "网址";
    }
    if (s.starts_with('{') && s.ends_with('}') || s.starts_with('[') && s.ends_with(']')) && s.contains(['"', ':', ','])
        || [
            "fn ",
            "const ",
            "def ",
            "class ",
            "import ",
            "pub ",
            "function ",
            "let ",
            "SELECT ",
            "<html",
            "<?xml",
            "#!",
            "\x60\x60\x60",
        ]
        .iter()
        .any(|p| s.starts_with(p))
        || s.contains('\n') && ["=>", "();", " {", "</", "::", " = "].iter().any(|p| s.contains(p))
    {
        return "代码";
    }
    if s.contains('\t') && s.contains('\n') {
        return "表格";
    }
    if s.contains("{{") && s.contains("}}") {
        return "模板";
    }
    "文字"
}

/// until 为 0 表示成功使用一次后取下。
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Temporary {
    pub item: Item,
    pub start: u64,
    pub until: u64,
}
/// 仅在主动标记、附注或提醒时写入，始终与文件内容及剪贴板分开。
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Annotation {
    pub text: String,
    pub mark: u8,
    pub alarm: u64,
}
impl Annotation {
    pub fn label(&self) -> &'static str {
        ["附注", "待处理", "重要", "稍后查看", "已处理"].get(self.mark as usize).copied().unwrap_or("附注")
    }
    pub fn color(&self) -> u32 {
        [0xff3466bc, 0xff975012, 0xffbd354f, 0xff6849b0, 0xff13795b]
            .get(self.mark as usize)
            .copied()
            .unwrap_or(0xff3466bc)
    }
    pub fn summary(&self) -> String {
        let time = if self.alarm == 0 {
            String::new()
        } else if self.alarm <= now() {
            " · 到期".into()
        } else {
            format!(" · {}", crate::native::local_stamp(self.alarm))
        };
        format!(
            "{}{}  {}",
            crate::lang::label(self.label()),
            time,
            self.text.lines().next().unwrap_or_default().chars().take(180).collect::<String>()
        )
    }
    pub fn active(&self) -> bool {
        !self.text.trim().is_empty() || self.mark != 0 || self.alarm != 0
    }
}

/// 分组样式锚定封面挂件，分组顺序变化时仍能找回。保留旧版 bundles 数据结构。
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct BundleCover {
    pub item: Item,
    pub name: String,
    pub color: u32,
}

/// 保存相对时间筛选条件，再次打开时重新计算日期，不复制搜索结果。
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct SavedSearch {
    pub name: String,
    pub query: String,
    pub kind: usize,
    pub days: usize,
    pub stars: bool,
    pub file_date: bool,
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Rod {
    /// 材质仍全架共用，色标仅跟随本杆，用于多杆辨认。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marker: Option<u32>,
    /// 空表示普通杆，非空时每行一种自动接收条件。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rule: String,
    pub name: String,
    pub items: Vec<Item>,
    /// 仅保护这根杆免于下拉清空，不影响手动整理或外部文件。
    #[serde(default)]
    pub pull_locked: bool,
    /// 收起挂件时杆名仍可选中，拖到杆名上仍可投放。
    #[serde(default)]
    pub collapsed: bool,
}
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct Workspace {
    pub paths: Vec<String>,
    pub notes: Vec<crate::sticky::Layout>,
    pub search: String,
    pub tool: Option<usize>,
}
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Scene {
    /// 固定键按场景独立保存。只引用挂件标识、文件或工具编号，不接受命令行。
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub bindings: HashMap<u8, crate::launcher::Binding>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub key_style: HashMap<u8, (String, String)>,
    #[serde(default)]
    pub key_prefix: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_dock: Vec<usize>,
    #[serde(default)]
    pub smart_lane: usize,
    /// 只保留本机用户明确选择的工作区，前台或时间规则不会运行这些程序。
    #[serde(default)]
    pub workspace: Workspace,
    #[serde(default)]
    pub clock_rule: Option<(u16, u16)>,
    #[serde(default)]
    pub screen_rule: String,
    #[serde(default)]
    pub priority: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<SceneView>,
    /// 只在本机选择过的场景导出截图到自选目录，外部副本永不登记为可回收原件。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub capture_folder: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub temporary: Vec<Temporary>,
    /// 以内容身份记录叠放关系，拖动或接收新截图不依赖旧下标。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bundles: Vec<Vec<Item>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub covers: Vec<BundleCover>,
    #[serde(default)]
    pub trigger_key: (u32, u32),
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub foreground: String,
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
            temporary: Vec::new(),
            bundles: Vec::new(),
            covers: Vec::new(),
            view: None,
            capture_folder: String::new(),
            trigger_key: (0, 0),
            bindings: HashMap::new(),
            key_style: HashMap::new(),
            key_prefix: 0,
            tool_dock: vec![],
            smart_lane: 0,
            workspace: Workspace::default(),
            clock_rule: None,
            screen_rule: String::new(),
            priority: 0,
            foreground: String::new(),
            rods: vec![Rod {
                marker: None,
                rule: String::new(),
                name: "默认绳子".into(),
                items: vec![],
                pull_locked: false,
                collapsed: false,
            }],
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
    /// 按原有阅读顺序整体插入；先验证容量和成员，避免满杆时只移动一半。
    pub fn move_set(&mut self, items: &[Item], target: usize, slot: usize) -> bool {
        let Some(dest) = self.rods.get(target) else { return false };
        let set: HashSet<_> = items.iter().collect();
        if set.len() != items.len()
            || set.is_empty()
            || items.iter().any(|it| self.locate(it).is_none())
            || dest.items.iter().filter(|it| !set.contains(it)).count() + items.len() > CAPACITY
        {
            return false;
        }
        for rod in &mut self.rods {
            rod.items.retain(|it| !set.contains(it))
        }
        let dest = &mut self.rods[target];
        dest.collapsed = false;
        let pos = slot.min(dest.items.len());
        dest.items.splice(pos..pos, items.iter().cloned());
        true
    }
    /// 同一挂件只在一组中，组员必须属于同一根杆。仅留下有效组，避免旧路径留在配置或导出包。
    pub fn prune_bundles(&mut self) {
        if self.bundles.is_empty() {
            self.covers.clear();
            return;
        }
        let mut seen = HashSet::new();
        self.bundles.retain_mut(|members| {
            let Some(rod) = self.rods.iter().find(|r| r.items.iter().filter(|p| members.contains(p)).count() >= 2)
            else {
                return false;
            };
            let group =
                rod.items.iter().filter(|it| members.contains(it) && !seen.contains(*it)).cloned().collect::<Vec<_>>();
            if group.len() < 2 {
                return false;
            }
            seen.extend(group.iter().cloned());
            if let Some(cover) = self.covers.iter_mut().find(|c| members.contains(&c.item)) {
                cover.item = group[0].clone();
            }
            *members = group;
            true
        });
        let mut assigned = HashSet::new();
        self.covers.retain_mut(|style| {
            style.color |= 0xff000000;
            style.name.chars().count() <= 24
                && !style.name.chars().any(char::is_control)
                && self.bundles.iter().position(|g| g.contains(&style.item)).is_some_and(|i| assigned.insert(i))
        });
    }
    pub fn cover(&self, members: &[Item]) -> Option<&BundleCover> {
        self.covers.iter().find(|v| members.first() == Some(&v.item))
    }
    /// 单件移出时若带走了封面，名称和颜色转交剩余首项。整组移动则无需拆散。
    pub fn separate_members(&mut self, items: &[Item]) {
        for members in &mut self.bundles {
            if members.iter().all(|p| items.contains(p)) {
                continue;
            }
            let owner = self.covers.iter_mut().find(|c| members.first() == Some(&c.item));
            members.retain(|p| !items.contains(p));
            if let (Some(owner), Some(next)) = (owner, members.first()) {
                owner.item = next.clone()
            }
        }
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
        self.temporary.retain(|t| &t.item != item);
    }
}
/// 总数超过门槛后才检查过期时间。天数为零表示关闭，门槛为零表示只按日期。
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
pub struct Retention {
    pub days: u32,
    pub threshold: usize,
}
impl Retention {
    pub const MAX_DAYS: u32 = 3650;
    pub const MAX_COUNT: usize = 1_000_000;

    pub fn cutoff(self, total: usize, at: u64) -> Option<u64> {
        (self.days > 0 && self.days <= Self::MAX_DAYS && total > self.threshold && self.threshold <= Self::MAX_COUNT)
            .then(|| at.saturating_sub(u64::from(self.days) * 86_400_000))
    }
}
/// 主题只包含有限的编号、颜色和重编码的 PNG 数据。未知字段、路径、脚本和远程资源均不接受。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct ThemeKit {
    pub size: i32,
    pub density: i32,
    pub charm: Option<usize>,
    pub peg: Option<usize>,
    pub basket: Option<usize>,
    pub envelope: Option<usize>,
    pub tools: Option<usize>,
    pub pattern: usize,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub png: String,
}
impl Default for ThemeKit {
    fn default() -> Self {
        Self {
            size: 100,
            density: 100,
            charm: None,
            peg: None,
            basket: None,
            envelope: None,
            tools: None,
            pattern: 0,
            png: String::new(),
        }
    }
}
impl ThemeKit {
    pub fn check(&self) -> io::Result<()> {
        if !(60..=150).contains(&self.size)
            || !(40..=150).contains(&self.density)
            || self.pattern > 4
            || self.charm.is_some_and(|n| !(SPRING + 1..MATERIALS.len()).contains(&n))
            || self.peg.is_some_and(|v| v >= MATERIALS.len())
            || self.basket.is_some_and(|v| v >= 5)
            || self.envelope.is_some_and(|v| v >= 5)
            || self.tools.is_some_and(|v| v >= MATERIALS.len())
            || self.png.len() > 320_000
            || !self.png.is_empty() && self.charm.is_some()
            || !self.png.is_empty()
                && (!self.png.starts_with("iVBORw0KGgo")
                    || !self.png.len().is_multiple_of(4)
                    || !self.png.bytes().all(|v| v.is_ascii_alphanumeric() || matches!(v, b'+' | b'/' | b'=')))
        {
            return Err(io::Error::other("主题包的编号、图片大小或装饰参数无效"));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ThemePack {
    pub format: String,
    pub name: String,
    pub theme: usize,
    pub ink: u32,
    pub line: [i32; 4],
    pub braid: bool,
    pub kit: ThemeKit,
}
impl ThemePack {
    pub fn check(&self) -> io::Result<()> {
        if self.format != "ClothesRack.Theme.1"
            || self.name.trim().is_empty()
            || self.name.chars().count() > 32
            || self.name.chars().any(char::is_control)
            || self.theme >= MATERIALS.len()
            || self.ink > 0xffffff
            || !(0..=0xffffff).contains(&self.line[0])
            || !(2..=16).contains(&self.line[1])
            || !(-45..=65).contains(&self.line[2])
            || !(0..=3).contains(&self.line[3])
        {
            return Err(io::Error::other("主题包格式、配色或绳线参数无效"));
        }
        self.kit.check()
    }
}

/// 本地日期自动切换。不保存地点、网络地址或每天的随机顺序。
#[derive(Clone, Default, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ThemeSchedule {
    pub mode: usize,
    pub holiday: bool,
    pub base: usize,
    pub day: usize,
    pub night: usize,
}
impl ThemeSchedule {
    fn clean(&mut self) {
        if self.mode > 3 || [self.base, self.day, self.night].into_iter().any(|id| id >= MATERIALS.len()) {
            *self = Self::default()
        }
    }
}

/// 公历月日表由系统 ChineseLunisolarCalendar 取正月初一、五月初五和八月十五，遇闰月跳过闰月。
fn festival(year: usize, mmdd: u16) -> Option<usize> {
    const LUNAR: [[u16; 3]; 76] = [
        [129, 531, 1006],
        [217, 619, 925],
        [206, 609, 915],
        [126, 528, 1003],
        [213, 616, 922], // 2029
        [203, 605, 912],
        [123, 624, 1001],
        [211, 612, 919],
        [131, 601, 908],
        [219, 620, 927], // 2034
        [208, 610, 916],
        [128, 530, 1004],
        [215, 618, 924],
        [204, 607, 913],
        [124, 527, 1002], // 2039
        [212, 614, 920],
        [201, 603, 910],
        [122, 622, 928],
        [210, 611, 917],
        [130, 531, 1005], // 2044
        [217, 619, 925],
        [206, 608, 915],
        [126, 529, 1004],
        [214, 615, 922],
        [202, 604, 911], // 2049
        [123, 623, 930],
        [211, 613, 919],
        [201, 601, 907],
        [219, 620, 926],
        [208, 610, 916], // 2054
        [128, 530, 1005],
        [215, 617, 924],
        [204, 606, 913],
        [124, 625, 1002],
        [212, 614, 921], // 2059
        [202, 603, 909],
        [121, 622, 928],
        [209, 611, 917],
        [129, 601, 1006],
        [217, 619, 925], // 2064
        [205, 608, 915],
        [126, 528, 1003],
        [214, 616, 923],
        [203, 604, 911],
        [123, 623, 929], // 2069
        [211, 613, 919],
        [131, 602, 908],
        [219, 620, 926],
        [207, 610, 916],
        [127, 530, 1005], // 2074
        [215, 617, 924],
        [205, 606, 912],
        [124, 624, 1001],
        [212, 614, 920],
        [202, 604, 910], // 2079
        [122, 622, 928],
        [209, 611, 917],
        [129, 601, 1006],
        [217, 619, 926],
        [206, 607, 914], // 2084
        [126, 527, 1003],
        [214, 615, 922],
        [203, 605, 911],
        [124, 623, 929],
        [210, 613, 918], // 2089
        [130, 602, 908],
        [218, 621, 927],
        [207, 609, 916],
        [127, 529, 1005],
        [215, 617, 924], // 2094
        [205, 606, 913],
        [125, 624, 930],
        [212, 614, 920],
        [201, 604, 909],
        [121, 623, 929], // 2099
        [209, 612, 918], // 2100
    ];
    if let Some(&[spring, boat, moon]) = year.checked_sub(2025).and_then(|i| LUNAR.get(i)) {
        if mmdd == spring || mmdd == spring + 1 || mmdd == 201 && spring == 131 {
            return Some(SPRING);
        }
        if mmdd == boat {
            return Some(56);
        }
        if mmdd == moon {
            return Some(57);
        }
    }
    match mmdd {
        101 => Some(19),
        214 => Some(91),
        601 => Some(102),
        1031 => Some(59),
        1224 | 1225 => Some(58),
        _ => None,
    }
}

/// 场景仅覆盖可见布局与常用工具。贴图布局与挂点继续复用原有场景数据，不复制正文与快捷键。
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct SceneView {
    pub theme: usize,
    pub seasons: bool,
    pub kit: ThemeKit,
    pub schedule: ThemeSchedule,
    pub line: [i32; 4],
    pub braid: bool,
    pub accent: u32,
    pub linked: Option<bool>,
    pub width: [i32; 2],
    pub gap: i32,
    pub hover: bool,
    pub zoom: i32,
    pub percent: i32,
    pub anchor: usize,
    pub focus: bool,
    pub minimal: bool,
    pub tools: Vec<usize>,
    pub favorites: Vec<usize>,
    pub home: usize,
}
impl SceneView {
    fn clean(&mut self) {
        self.theme = self.theme.min(MATERIALS.len() - 1);
        self.schedule.clean();
        if self.kit.check().is_err() {
            self.kit = Default::default()
        }
        self.width[0] = self.width[0].clamp(40, 240);
        self.width[1] = self.width[1].clamp(self.width[0], 240);
        self.gap = self.gap.clamp(26, 64);
        self.percent = self.percent.clamp(30, 95);
        self.zoom = self.zoom.clamp(0, 50);
        self.anchor = self.anchor.min(4);
        self.home = self.home.min(8);
        for list in [&mut self.tools, &mut self.favorites] {
            let mut unique = HashSet::new();
            list.retain(|&i| i < crate::tools::CARDS.len() && unique.insert(i));
        }
        self.tools.truncate(12)
    }
}
/// 设备名称由 Windows 返回。纵向留白按逻辑像素记录，显示器移除后使用全局设置。
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct DisplayView {
    pub top: i32,
    pub anchor: usize,
    pub percent: i32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct State {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shared_view: Option<SceneView>,
    #[serde(skip_serializing_if = "HashMap::is_empty")]
    pub displays: HashMap<String, DisplayView>,
    /// 演示保护只在本机手动开启，应用匹配只读当前进程名。
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub share_guard: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub meeting_apps: Vec<String>,
    pub version: u32,
    pub scenes: Vec<Scene>,
    pub scene: usize,
    pub theme: usize,
    pub kit: ThemeKit,
    pub schedule: ThemeSchedule,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub star_themes: Vec<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub recent_themes: Vec<usize>,
    /// 0 关闭，1 轻微，2 丰富。省电与减少动效优先。
    pub ambient: u8,
    /// 仅在主动开启后按本机月份选用四季主题，普通主题沿用旧配置。
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub follow_seasons: bool,
    // 外观仅影响界面绘制，旧配置沿用浅色。工具编号按原版按钮顺序保存。
    pub appearance: usize,
    pub glass: bool,
    pub toolbar: Vec<usize>,
    /// 区分 2.2 的默认排列与用户在新版手动隐藏吸管后的同一排列。
    pub toolbar_customized: bool,
    /// 保留每种标注的粗细，共用颜色与文字粗体偏好。
    pub pen_widths: [i32; 14],
    pub pen_color: usize,
    pub badge_size: i32,
    pub text_bold: bool,
    pub rod_gap: i32,
    /// 自定义线的颜色、线径与中点高度由绘制、命中和外部拖放共用。
    pub line_color: u32,
    pub line_width: i32,
    pub line_curve: i32,
    /// 自定义绳线的夹子和编织纹理，旧配置保持青瓷光面。
    pub line_clip: usize,
    pub line_braid: bool,
    pub reduce_motion: bool,
    pub clear_sparks: bool,
    pub motion_speed: i32,
    pub rack_opacity: i32,
    pub filter_sensitive: bool,
    /// 只有用户打开时才创建每日历史快照，旧安装保持关闭。
    pub daily_backup: bool,
    pub crosshair: bool,
    pub lens: bool,
    pub shot_preview: bool,
    /// 卡片停留秒数，离开操作区后按同一设置重新倒计时。
    pub shot_seconds: u32,
    pub shot_outside: bool,
    pub hover_delay: u32,
    /// 挂架预览位置，搜索结果继续优先使用窗口外的空位。
    pub preview_anchor: usize,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub preview_files: bool,
    pub hide_delay: u32,
    /// 依次为左右键拖出动作。0 系统拖放，1 贴图，2 复制，3 取消。
    pub drag_actions: [usize; 2],
    pub instant_copy: bool,
    pub guide_version: String,
    pub home_actions: [usize; 3],
    pub language: usize,
    /// 文字识别缓存仅在本机显式启用，不跟随其他电脑的备份打开。
    pub ocr_cache: bool,
    pub pin_auto_hide: bool,
    pub pin_snap: bool,
    pub scroll_speed: usize,
    pub favorites: HashSet<Item>,
    /// 3.2 及以前的共用天数。旧授权只覆盖文字和本机截图，首次改各自规则前保持原范围。
    pub retention_days: u32,
    pub note_retention: Option<Retention>,
    pub image_retention: Option<Retention>,
    /// 记录加入篮子的时刻，不能用原图的创建或修改日期推算。
    pub image_added: HashMap<String, u64>,
    pub images: Vec<String>,
    pub texts: Vec<Note>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stickies: Vec<crate::sticky::Layout>,
    pub owned: HashSet<String>,
    /// 图片来源和可删除权限分别存储，备份导入只恢复来源。
    pub screenshots: HashSet<String>,
    pub preferred_display: String,
    pub disabled_displays: HashSet<String>,
    pub edge_slide: bool,
    pub edge_band: i32,
    pub last_regions: HashMap<String, [i32; 4]>,
    pub positions: HashMap<String, [i32; 2]>,
    /// 主工具箱还原时的工作区坐标（左上、右下）及最大化状态。最小化和临时工具窗口不参与恢复。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_window: Option<([i32; 4], bool)>,
    pub basket_filter: usize,
    pub basket_days: usize,
    pub basket_pending: bool,
    pub basket_page: usize,
    /// 0 到 2 为紧凑、标准、大图，3 为列表，保留原有四列的默认值。
    pub basket_view: usize,
    /// 显示别名独立于路径和网址，避免重命名或改写外部文件。
    pub labels: HashMap<String, String>,
    /// 按路径保存用户填写的图片标签，不修改原文件的元数据。
    pub tags: HashMap<String, String>,
    #[serde(skip_serializing_if = "HashMap::is_empty")]
    pub annotations: HashMap<String, Annotation>,
    /// 文件和链接没有篮子记录，只在明确挂入时记下加入日期，旧项目不猜测时间。
    #[serde(skip_serializing_if = "HashMap::is_empty")]
    pub mounted_at: HashMap<String, u64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub searches: Vec<SavedSearch>,
    /// 各类型用户主动置顶或隐藏的菜单项，其余仍在「全部操作」中。
    #[serde(skip_serializing_if = "HashMap::is_empty")]
    pub item_actions: HashMap<usize, Vec<i32>>,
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
    /// 默认杆右侧的工具箱入口。只保存工具编号，不存用户输入和结果。
    pub toolbox: bool,
    pub favorite_tools: Vec<usize>,
    /// 最近工具只存编号，不记录曾经输入或打开的内容。
    pub recent_tools: Vec<usize>,
    /// 仅保存运行方向和非敏感数值，不保存文件名、输入文字或剪贴板。
    pub tool_modes: HashMap<usize, usize>,
    pub tool_numbers: HashMap<usize, String>,
    pub tool_zoom: i32,
    pub tool_theme: usize,
    pub remember_tools: bool,
    pub common_tools: Vec<usize>,
    /// 新建工具箱时打开的分类，不保存搜索词或上次处理内容。
    pub tool_home: usize,
    pub setting_favorites: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub setting_recent: Vec<String>,
    /// 主卡片上的三个常用动作，其余始终保留在更多菜单。
    pub shot_actions: [u8; 3],
    pub suggest_shot: bool,
    pub smart_clip: bool,
    /// 只保存用户手动收藏的文件路径，不保留文件内容或程序启动命令。
    pub file_clips: Vec<String>,
    pub expire_secret: u32,
    pub redact_rules: Vec<String>,
    pub minimal_rack: bool,
    pub click_copy: bool,
    pub click_open: bool,
    pub double_open: bool,
    pub watch: bool,
    pub focus_until: u64,
    /// 暂停仅影响自动收集，不关闭原有开关。
    pub clip_pause_until: u64,
    pub ignore_phrases: Vec<String>,
    pub merge_separator: String,
    #[serde(skip)]
    pub presenting: bool,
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
    /// 工具箱和快捷启动单独登记，保留旧版快捷键的顺序和含义。
    pub toolbox_key: (u32, u32),
    pub launcher_key: (u32, u32),
    pub flow_key: (u32, u32),
    pub recording_key: (u32, u32),
    /// 单独存放，避免扩展旧版快捷键定长数组后无法读取原有配置。
    pub quick_note_key: (u32, u32),
    pub deck_key: (u32, u32),
    pub clipboard_key: (u32, u32),
    /// 只有本机主动启用后才查询系统文件名索引，目录限制不随配置导入。
    pub local_index: bool,
    pub index_roots: Vec<String>,
    pub index_skip: Vec<String>,
    pub clip_horizontal: bool,
    pub clip_near: bool,
    pub clip_source: bool,
    pub drop_bar: bool,
    pub drop_text: bool,
    /// 规则按进程名保存。最低 27 位对应快捷键，另保留边缘、场景和直达键开关。
    pub silenced: HashMap<String, u32>,
    pub quiet_fullscreen: bool,
    pub corners: [usize; 4],
    pub corner_ms: u32,
    pub corner_skip: HashSet<String>,
    pub recent_files: Vec<String>,
    /// 只记录从快捷启动成功打开的开始菜单项目，不监听系统其他程序。
    pub suggest_apps: bool,
    pub recent_apps: Vec<String>,
    pub suspend_rules: bool,
    pub explorer_hide: HashSet<u32>,
    pub idle_secs: u32,
    #[serde(skip_serializing_if = "HashMap::is_empty")]
    pub origins: HashMap<String, String>,
    /// 主动保存的工具组合只记录名称和步骤，不携带当次处理的文件与正文。
    pub recipes: Vec<(String, String)>,
    /// 图片筛选、分月与列表统一使用加入日期，允许改回文件修改日期。
    pub use_file_date: bool,
    /// 只在本机设置后生效，禁止通过导入文件静默开启历史留存。
    pub tool_recovery: bool,
    pub trash_days: u32,
    pub disk_limit_mb: u64,
    pub accent: u32,
    /// 旧配置未指定联动时，保留手选强调色，默认配色则跟随挂架。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme_link: Option<bool>,
    pub font_scale: i32,
    pub compact_panel: bool,
    pub rack_focus: bool,
    pub clip_exclusions: Vec<String>,
    pub compact_tools: bool,
    pub pen_custom: Option<u32>,
    /// 命名样式只含颜色、宽度、线型和粗体。
    pub mark_presets: Vec<(String, (u32, i32, usize, bool))>,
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
        0, 1, 2, 13, 3, 5, 4, 31, 14, 6, 15, 18, 16, 17, 30, 32, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 7, 8, 9,
        10, 11, 12,
    ]
}
impl Default for State {
    fn default() -> Self {
        Self {
            kit: ThemeKit::default(),
            schedule: ThemeSchedule::default(),
            star_themes: Vec::new(),
            recent_themes: Vec::new(),
            ambient: 1,
            shared_view: None,
            displays: HashMap::new(),
            share_guard: false,
            meeting_apps: Vec::new(),
            version: 2,
            scenes: vec![Scene::new("默认场景".into())],
            scene: 0,
            theme: 0,
            follow_seasons: false,
            appearance: 0,
            glass: false,
            toolbar: default_toolbar(),
            toolbar_customized: false,
            pen_widths: [3; 14],
            pen_color: 0,
            badge_size: 16,
            text_bold: true,
            rod_gap: 29,
            line_color: 0xff24897f,
            line_width: 7,
            line_curve: 36,
            line_clip: 0,
            line_braid: false,
            reduce_motion: false,
            clear_sparks: true,
            motion_speed: 100,
            rack_opacity: 100,
            filter_sensitive: true,
            daily_backup: false,
            crosshair: true,
            lens: true,
            shot_preview: true,
            shot_seconds: 4,
            shot_outside: true,
            hover_delay: 380,
            preview_anchor: 0,
            preview_files: false,
            hide_delay: 1250,
            drag_actions: [0, 1],
            instant_copy: false,
            guide_version: String::new(),
            home_actions: [0, 1, 2],
            language: 0,
            ocr_cache: false,
            pin_auto_hide: true,
            pin_snap: true,
            scroll_speed: 1,
            favorites: HashSet::new(),
            retention_days: 0,
            note_retention: None,
            image_retention: None,
            image_added: HashMap::new(),
            images: vec![],
            texts: vec![],
            stickies: vec![],
            owned: HashSet::new(),
            screenshots: HashSet::new(),
            preferred_display: String::new(),
            disabled_displays: HashSet::new(),
            edge_slide: true,
            edge_band: 4,
            last_regions: HashMap::new(),
            positions: HashMap::new(),
            tool_window: None,
            basket_filter: 0,
            basket_days: 0,
            basket_pending: false,
            basket_page: 0,
            basket_view: 1,
            labels: HashMap::new(),
            tags: HashMap::new(),
            annotations: HashMap::new(),
            mounted_at: HashMap::new(),
            searches: Vec::new(),
            item_actions: HashMap::new(),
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
            toolbox: true,
            favorite_tools: Vec::new(),
            recent_tools: Vec::new(),
            tool_modes: HashMap::new(),
            tool_numbers: HashMap::new(),
            tool_zoom: 16,
            tool_theme: 0,
            remember_tools: true,
            common_tools: vec![],
            tool_home: 0,
            setting_favorites: vec![],
            setting_recent: Vec::new(),
            shot_actions: [1, 2, 3],
            suggest_shot: false,
            smart_clip: false,
            file_clips: vec![],
            expire_secret: 0,
            redact_rules: vec![],
            minimal_rack: false,
            click_copy: true,
            click_open: true,
            double_open: true,
            watch: true,
            focus_until: 0,
            clip_pause_until: 0,
            ignore_phrases: Vec::new(),
            merge_separator: "\n".into(),
            presenting: false,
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
            toolbox_key: (0, 0),
            launcher_key: (0, 0),
            flow_key: (0, 0),
            recording_key: (0, 0),
            quick_note_key: (78, 3),
            deck_key: (0, 0),
            clipboard_key: (0, 0),
            local_index: false,
            index_roots: vec![],
            index_skip: vec![],
            clip_horizontal: false,
            clip_near: false,
            clip_source: false,
            drop_bar: true,
            drop_text: false,
            silenced: HashMap::new(),
            quiet_fullscreen: false,
            corners: [0; 4],
            corner_ms: 480,
            corner_skip: HashSet::new(),
            recent_files: vec![],
            suggest_apps: false,
            recent_apps: vec![],
            suspend_rules: false,
            explorer_hide: HashSet::new(),
            idle_secs: 10,
            origins: HashMap::new(),
            recipes: vec![],
            use_file_date: false,
            tool_recovery: false,
            trash_days: 0,
            disk_limit_mb: 0,
            accent: 0,
            theme_link: None,
            font_scale: 100,
            compact_panel: false,
            rack_focus: false,
            clip_exclusions: vec![],
            compact_tools: true,
            pen_custom: None,
            mark_presets: vec![],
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
pub const SHORTCUTS: [(&str, usize); 27] = [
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
    ("工具箱", 20),
    ("快捷启动", 21),
    ("工具组合", 22),
    ("屏幕录制", 23),
    ("随手记", 24),
    ("键位直达", 25),
    ("剪贴板浮窗", 26),
];
impl State {
    /// 主题包只含明确允许的绘制参数，不能捎带路径和工作区内容。
    pub fn pack(&self) -> ThemePack {
        ThemePack {
            format: "ClothesRack.Theme.1".into(),
            name: MATERIALS[self.theme].name.to_owned(),
            theme: self.theme,
            ink: if self.linked() { 0 } else { self.accent & 0xffffff },
            line: [(self.line_color & 0xffffff) as i32, self.line_width, self.line_curve, self.line_clip as i32],
            braid: self.line_braid,
            kit: self.kit.clone(),
        }
    }
    pub fn apply_pack(&mut self, pack: ThemePack) -> io::Result<()> {
        pack.check()?;
        self.choose_theme(pack.theme);
        self.kit = pack.kit;
        self.accent = pack.ink;
        self.theme_link = Some(pack.ink == 0);
        self.line_color = 0xff000000 | pack.line[0] as u32;
        self.line_width = pack.line[1];
        self.line_curve = pack.line[2];
        self.line_clip = pack.line[3] as usize;
        self.line_braid = pack.braid;
        Ok(())
    }
    pub fn choose_theme(&mut self, id: usize) {
        self.theme = id;
        self.follow_seasons = false;
        self.schedule.mode = 0;
        self.schedule.holiday = false;
        self.schedule.base = id;
        self.recent_themes.retain(|v| *v != id);
        self.recent_themes.insert(0, id);
        self.recent_themes.truncate(12);
    }
    /// 先算常规轮换，再覆盖当天节日。节后自动回到原模式，普通手选不会被日期覆盖。
    pub fn scheduled_theme(&self, year: usize, month: u16, day: u16, hour: u16) -> usize {
        let schedule = &self.schedule;
        if schedule.holiday {
            if let Some(id) = festival(year, 100 * month + day) {
                return id;
            }
        }
        if self.follow_seasons {
            return SEASONS[usize::from((month + 9) % 12 / 3)];
        }
        match schedule.mode {
            1 | 2 => {
                let mut seed = year as u64 * 372 + u64::from(month) * 31 + u64::from(day);
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                if schedule.mode == 1 {
                    SPRING + seed as usize % (MATERIALS.len() - SPRING)
                } else if self.star_themes.is_empty() {
                    schedule.base
                } else {
                    self.star_themes[seed as usize % self.star_themes.len()]
                }
            }
            3 => {
                if (7..19).contains(&hour) {
                    schedule.day
                } else {
                    schedule.night
                }
            }
            _ if schedule.holiday => schedule.base,
            _ => self.theme,
        }
    }
    pub fn refresh_theme(&mut self, at: u64) -> bool {
        if !self.follow_seasons && self.schedule.mode == 0 && !self.schedule.holiday {
            return false;
        }
        let t = crate::native::local_time(at);
        let next = self.scheduled_theme(t.wYear as usize, t.wMonth, t.wDay, t.wHour);
        let changed = self.theme != next;
        self.theme = next;
        changed
    }

    pub fn scene_view(&self) -> SceneView {
        SceneView {
            theme: self.theme,
            seasons: self.follow_seasons,
            kit: self.kit.clone(),
            schedule: self.schedule.clone(),
            line: [(self.line_color & 0xffffff) as i32, self.line_width, self.line_curve, self.line_clip as i32],
            braid: self.line_braid,
            accent: self.accent,
            linked: self.theme_link,
            width: [self.min, self.max],
            gap: self.rod_gap,
            hover: self.hover,
            zoom: self.zoom,
            percent: self.preview,
            anchor: self.preview_anchor,
            focus: self.rack_focus,
            minimal: self.minimal_rack,
            tools: self.common_tools.clone(),
            favorites: self.favorite_tools.clone(),
            home: self.tool_home,
        }
    }
    pub fn apply_view(&mut self, mut v: SceneView) {
        v.clean();
        self.theme = v.theme;
        self.follow_seasons = v.seasons;
        self.kit = v.kit;
        self.schedule = v.schedule;
        self.line_color = 0xff000000 | v.line[0] as u32;
        self.line_width = v.line[1].clamp(2, 16);
        self.line_curve = v.line[2].clamp(-45, 65);
        self.line_clip = v.line[3].clamp(0, 3) as usize;
        self.line_braid = v.braid;
        self.accent = v.accent;
        self.theme_link = v.linked;
        self.refresh_theme(now());
        [self.min, self.max] = v.width;
        self.rod_gap = v.gap;
        self.hover = v.hover;
        self.zoom = v.zoom;
        self.preview = v.percent;
        self.preview_anchor = v.anchor;
        self.rack_focus = v.focus;
        self.minimal_rack = v.minimal;
        self.common_tools = v.tools;
        self.favorite_tools = v.favorites;
        self.tool_home = v.home;
    }
    /// 切换前保存当前偏好。连续进入两个独立场景仍保留最初的共用项。
    pub fn switch_view(&mut self, next: usize) {
        if next >= self.scenes.len() || next == self.scene {
            return;
        }
        if self.rack().view.is_some() {
            self.rack_mut().view = Some(self.scene_view());
        } else if self.scenes[next].view.is_some() {
            self.shared_view = Some(self.scene_view())
        }
        self.scene = next;
        if let Some(view) = self.rack().view.clone() {
            self.apply_view(view)
        } else if let Some(v) = self.shared_view.take() {
            self.apply_view(v)
        }
    }
    pub fn independent_view(&mut self, i: usize, enable: bool) {
        if enable == self.scenes[i].view.is_some() {
            return;
        }
        if enable {
            let view = self.scene_view();
            if self.scene == i {
                self.shared_view = Some(view.clone());
            }
            self.scenes[i].view = Some(view);
        } else {
            self.scenes[i].view = None;
            if self.scene == i {
                if let Some(v) = self.shared_view.take() {
                    self.apply_view(v);
                }
            }
        }
    }

    /// 冬季跨年，无效月份不改变当前外观。
    pub fn refresh_season(&mut self, month: u16) -> bool {
        if !self.follow_seasons {
            return false;
        }
        let index = match month {
            3..=5 => 0,
            6..=8 => 1,
            9..=11 => 2,
            12 | 1 | 2 => 3,
            _ => return false,
        };
        let next = SEASONS[index];
        let changed = self.theme != next;
        self.theme = next;
        changed
    }

    /// 手动设置优先于旧版默认值，不改写用户之前的强调色。
    pub fn linked(&self) -> bool {
        self.theme_link.unwrap_or(self.accent == 0)
    }

    /// 预览只传入当前看到的材质，主界面之外的图片和标注沿用原始配色。
    pub fn panel_ink(&self, id: usize) -> u32 {
        if self.linked() {
            self.theme_ink(id)
        } else {
            self.accent
        }
    }

    /// 跟随挂架试色时也要能预览未保存的开关。
    pub fn theme_ink(&self, id: usize) -> u32 {
        if id == 11 {
            // 自定义绳色允许近白，压暗到白字按钮仍能看清。
            let shade = ((self.line_color & 0x00fcfcfc) >> 2) + ((self.line_color & 0x00f8f8f8) >> 3);
            return 0xff000000 | shade;
        }
        MATERIALS[id].ink
    }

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
            29 => &mut s.shot_outside,
            30 => &mut s.instant_copy,
            31 => &mut s.toolbox,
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
            20 => self.toolbox_key,
            21 => self.launcher_key,
            22 => self.flow_key,
            23 => self.recording_key,
            24 => self.quick_note_key,
            25 => self.deck_key,
            26 => self.clipboard_key,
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
            20 => self.toolbox_key = binding,
            21 => self.launcher_key = binding,
            22 => self.flow_key = binding,
            23 => self.recording_key = binding,
            24 => self.quick_note_key = binding,
            25 => self.deck_key = binding,
            26 => self.clipboard_key = binding,
            _ => self.extra_keys[index - 2] = binding,
        }
    }
    /// 旧版可能已经把 Ctrl+Alt+N 分给其他操作或场景，新增入口不得抢占。
    pub fn reserve_note_key(&mut self) {
        let binding = self.quick_note_key;
        if binding.0 != 0
            && ((0..24).any(|i| self.hotkey(i) == binding) || self.scenes.iter().any(|s| s.trigger_key == binding))
        {
            self.quick_note_key = (0, 0);
        }
    }
    pub fn spacing(&self) -> (i32, i32) {
        (self.rod_gap, self.line_curve)
    }
    pub fn rack(&self) -> &Scene {
        &self.scenes[self.scene]
    }
    pub fn rack_mut(&mut self) -> &mut Scene {
        &mut self.scenes[self.scene]
    }
    pub fn focused(&self) -> bool {
        self.presenting || self.focus_until > now()
    }
    /// 显示专注状态，有限时长向上取整，避免到期前显示 0 分钟。
    pub fn focus_label(&self) -> String {
        if self.presenting {
            return "演示中".into();
        }
        let remaining = self.focus_until.saturating_sub(now());
        if remaining == 0 {
            "专注模式".into()
        } else if self.focus_until == u64::MAX {
            "持续专注".into()
        } else {
            format!("专注剩余 {} 分钟", remaining.div_ceil(60000))
        }
    }
    /// 编辑器和随手记共同校验正文。修改已有内容保留编号、创建时间和所有挂载引用。
    pub fn write_note(&mut self, id: Option<&str>, text: String) -> io::Result<String> {
        if text.trim().is_empty() || text.len() > 4_000_000 {
            return Err(io::Error::other("文字不能为空或超过 400 万字节，原记录未修改"));
        }
        let Some(id) = id else {
            return self.add_text(text).ok_or_else(|| io::Error::other("无法新建便签"));
        };
        if self.stickies.iter().any(|s| s.id == id) && (text.len() > 64000 || text.lines().count() > 3000) {
            return Err(io::Error::other("桌面便签最多 64 KB、3000 行。可关闭桌面便签后继续编辑原记录。"));
        }
        let note = self.texts.iter_mut().find(|n| n.id == id).ok_or_else(|| io::Error::other("原便签已不存在"))?;
        if note.content != text {
            note.content = text;
            note.edited = Some(now());
        }
        Ok(note.id.clone())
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
            self.texts[0].last_collected = Some(now());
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
                edited: None,
                template_number: None,
                last_collected: None,
                title: String::new(),
                category: String::new(),
                pinned: false,
                attachments: vec![],
            },
        );
        Some(id)
    }

    /// 只对新收集内容分流，按杆从上到下取首个匹配项。显式指定落点时调用方跳过此规则。
    pub fn route(&self, item: &Item, source: &str) -> Option<usize> {
        if self.rack().rods.iter().all(|r| r.rule.is_empty()) {
            return None;
        }
        let path = Path::new(item.path());
        let ext = path.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
        let text = if matches!(item, Item::Note(_)) { item.name(self) } else { "" };
        let image = matches!(item, Item::Image(_));
        let file = matches!(item, Item::File(_));
        let app = matches!(ext.as_str(), "lnk" | "exe" | "url" | "appref-ms");
        self.rack().rods.iter().position(|rod| {
            if rod.rule.is_empty() || rod.items.len() >= CAPACITY {
                return false;
            }
            rod.rule.lines().any(|line| {
                let v = line.trim();
                match v {
                    "截图" => image && self.screenshots.contains(item.path()),
                    "图片" => image,
                    "文字" => !text.is_empty(),
                    "网址" => matches!(item, Item::Link(_)) || web(text.trim()),
                    "代码" => !text.is_empty() && note_kind(text) == "代码",
                    "文件" => file && !app && !path.is_dir(),
                    "文件夹" => file && path.is_dir(),
                    "软件" => file && app,
                    _ if v.starts_with("*.") => (file || image) && ext.eq_ignore_ascii_case(&v[2..]),
                    _ if v.starts_with("app:") => {
                        !source.is_empty() && source.eq_ignore_ascii_case(v[4..].trim().trim_end_matches(".exe"))
                    }
                    _ if v.starts_with("folder:") => {
                        (file || image)
                            && path.parent().is_some_and(|folder| {
                                folder.ancestors().any(|p| p.to_string_lossy().eq_ignore_ascii_case(v[7..].trim()))
                            })
                    }
                    _ => false,
                }
            })
        })
    }
    /// 过期时只移除引用。关闭后跨天也保留截图、文字和外部来源。
    pub fn expire_mounts(&mut self, at: u64) -> usize {
        let mut n = 0;
        for scene in &mut self.scenes {
            let mut expired = Vec::new();
            scene.temporary.retain(|t| {
                if t.until != 0 && at >= t.until {
                    expired.push(t.item.clone());
                    false
                } else {
                    true
                }
            });
            n += expired.len();
            for item in expired {
                scene.remove(&item)
            }
        }
        n
    }

    pub fn collect(&mut self, s: String, owned: bool, hang: bool) -> bool {
        self.collect_from(s, owned, hang, "")
    }
    pub fn collect_from(&mut self, s: String, owned: bool, hang: bool, source: &str) -> bool {
        if !self.images.contains(&s) {
            self.image_added.insert(s.clone(), now());
            self.images.insert(0, s.clone())
        }
        if owned {
            self.screenshots.insert(s.clone());
            self.owned.insert(s.clone());
        }
        let item = Item::Image(s);
        let row = if hang { self.route(&item, source).unwrap_or(self.rack().default) } else { self.rack().default };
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
                    self.image_added.remove(path);
                }
                Item::Note(id) => {
                    notes.insert(id);
                }
                _ => {}
            }
        }
        for path in &images {
            self.labels.remove(*path);
            self.tags.remove(*path);
            self.annotations.remove(*path);
        }
        if !images.is_empty() {
            self.images.retain(|p| !images.contains(p));
        }
        if !notes.is_empty() {
            self.texts.retain(|n| !notes.contains(&n.id));
            self.stickies.retain(|p| !notes.contains(&p.id));
        }
        for (i, scene) in self.scenes.iter_mut().enumerate() {
            let keep =
                |it: &Item| !selected.contains(it) || i != self.scene && matches!(it, Item::File(_) | Item::Link(_));
            for rod in &mut scene.rods {
                rod.items.retain(keep);
            }
            scene.locked.retain(keep);
            scene.temporary.retain(|t| keep(&t.item));
            // 手动删除已收集的图文时清掉所有同一身份的键位，自定义文件与网址仍可独立启动。
            for (key, b) in &mut scene.bindings {
                if matches!(b,crate::launcher::Binding::Item(it @ (Item::Image(_)|Item::Note(_))) if selected.contains(&*it))
                {
                    *b = crate::launcher::Binding::Empty;
                    scene.key_style.remove(key);
                }
            }
            scene.workspace.notes.retain(|n| !notes.contains(&n.id));
            scene.prune_bundles();
        }
    }
    /// 沿用旧程序写入文件名的本机截图时间。外部图片即使同名也不信任其文件名。
    fn capture_time(&self, path: &str) -> Option<u64> {
        if !self.owned.contains(path) {
            return None;
        }
        let ms = Path::new(path).file_stem()?.to_str()?.strip_prefix("截图_")?.parse::<u64>().ok()?;
        (ms > 0).then_some(ms)
    }
    /// 升级后没有可靠时间的旧记录从本次加入开始计算。返回新增数量供启动时一次写回。
    pub fn stamp_images(&mut self, at: u64) -> usize {
        let mut added = 0;
        for path in &self.images {
            if !self.image_added.contains_key(path) {
                self.image_added.insert(path.clone(), self.capture_time(path).unwrap_or(at));
                added += 1
            }
        }
        added
    }
    pub fn retention(&self, images: bool) -> Retention {
        let rule = if images { self.image_retention } else { self.note_retention };
        rule.unwrap_or(Retention { days: self.retention_days, threshold: 0 })
    }
    pub fn set_retention(&mut self, images: bool, rule: Retention) {
        if images {
            self.image_retention = Some(rule)
        } else {
            self.note_retention = Some(rule)
        }
        if self.image_retention.is_some() && self.note_retention.is_some() {
            self.retention_days = 0
        }
    }
    /// 规则预览与定时整理使用相同的总数和时间边界。保护所有场景的挂件、锁定项、收藏和置顶文字。
    pub fn expired_for(&self, at: u64, images: bool, proposed: Option<Retention>) -> Vec<Item> {
        let rule = proposed.unwrap_or_else(|| self.retention(images));
        let total = if images { self.images.len() } else { self.texts.len() };
        let Some(cutoff) = rule.cutoff(total, at) else { return Vec::new() };
        let protected: HashSet<_> = self
            .scenes
            .iter()
            .flat_map(|s| {
                s.rods.iter().flat_map(|r| &r.items).chain(&s.locked).chain(s.bindings.values().filter_map(|b| {
                    if let crate::launcher::Binding::Item(it) = b {
                        Some(it)
                    } else {
                        None
                    }
                }))
            })
            .chain(&self.favorites)
            .collect();
        if images {
            self.images
                .iter()
                .filter_map(|path| {
                    let added = if proposed.is_none() && self.image_retention.is_none() {
                        self.capture_time(path)?
                    } else {
                        *self.image_added.get(path)?
                    };
                    (added > 0 && added < cutoff).then(|| Item::Image(path.clone()))
                })
                .filter(|it| !protected.contains(it) && !self.annotations.contains_key(it.path()))
                .collect()
        } else {
            self.texts
                .iter()
                .filter(|n| {
                    !n.pinned
                        && n.attachments.is_empty()
                        && n.activity() > 0
                        && n.activity() < cutoff
                        && !self.stickies.iter().any(|p| p.id == n.id)
                })
                .map(|n| Item::Note(n.id.clone()))
                .filter(|it| !protected.contains(it))
                .collect()
        }
    }
    pub fn expired(&self, at: u64) -> Vec<Item> {
        let mut list = self.expired_for(at, false, None);
        list.extend(self.expired_for(at, true, None));
        list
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
            && !self.texts.iter().any(|n| n.attachments.iter().any(|p| p.eq_ignore_ascii_case(s)))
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
        !self.presenting
            && (drag || self.trigger && !self.focused())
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
            for it in scene
                .rods
                .iter_mut()
                .flat_map(|r| r.items.iter_mut())
                .chain(scene.bundles.iter_mut().flatten())
                .chain(scene.covers.iter_mut().map(|v| &mut v.item))
                .chain(scene.locked.iter_mut())
                .chain(scene.temporary.iter_mut().map(|t| &mut t.item))
                .chain(scene.bindings.values_mut().filter_map(|b| {
                    if let crate::launcher::Binding::Item(it) = b {
                        Some(it)
                    } else {
                        None
                    }
                }))
            {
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
            if let Some(added) = self.image_added.remove(p) {
                self.image_added.insert(new.path().into(), added);
            }
        }
        if changed {
            for path in self
                .texts
                .iter_mut()
                .flat_map(|n| &mut n.attachments)
                .chain(&mut self.recent_files)
                .chain(&mut self.file_clips)
            {
                if path == old.path() {
                    *path = new.path().to_owned()
                }
            }
            if let Some(v) = self.origins.remove(old.path()) {
                self.origins.insert(new.path().to_owned(), v);
            }
            if let Some(at) = self.mounted_at.remove(old.path()) {
                self.mounted_at.insert(new.path().to_owned(), at);
            }
            if let Some(a) = self.annotations.remove(old.path()) {
                self.annotations.insert(new.path().to_owned(), a);
            }
            if let Some(tags) = self.tags.remove(old.path()) {
                self.tags.insert(new.path().to_owned(), tags);
            }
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
        self.displays.retain(|id, v| {
            !id.is_empty()
                && id.len() <= 128
                && (0..=160).contains(&v.top)
                && v.anchor <= 4
                && (30..=95).contains(&v.percent)
        });
        self.meeting_apps.retain(|s| !s.is_empty() && !s.chars().any(char::is_control) && s.len() <= 260);
        self.meeting_apps.truncate(16);
        if self.rack().view.is_none() {
            self.shared_view = None;
        }
        if let Some(shared) = self.shared_view.as_mut() {
            shared.clean();
        }
        for scene in &mut self.scenes {
            if let Some(view) = scene.view.as_mut() {
                view.clean();
            }
            if !scene.capture_folder.is_empty()
                && (!Path::new(&scene.capture_folder).is_absolute() || scene.capture_folder.contains('\0'))
            {
                scene.capture_folder.clear()
            }
        }
        self.schedule.clean();
        self.kit.check()?;
        self.ambient = self.ambient.min(2);
        for list in [&mut self.star_themes, &mut self.recent_themes] {
            let mut seen = HashSet::new();
            list.retain(|&id| id < MATERIALS.len() && seen.insert(id))
        }
        self.recent_themes.truncate(12);
        self.refresh_theme(now());
        let mut tools = HashSet::new();
        self.favorite_tools.retain(|&i| i < crate::tools::CARDS.len() && tools.insert(i));
        tools.clear();
        self.recent_tools.retain(|&i| i < crate::tools::CARDS.len() && tools.insert(i));
        self.recent_tools.truncate(12);
        self.recipes.retain(|(n, r)| {
            n.chars().count() <= 36 && !n.contains(['\0', '\r', '\n']) && r.len() <= 12000 && !r.contains('\0')
        });
        self.recipes.truncate(40);
        self.searches.retain(|v| {
            !v.name.trim().is_empty()
                && v.name.chars().count() <= 32
                && !v.name.chars().any(char::is_control)
                && !v.query.contains('\0')
                && v.query.len() <= 4096
                && v.kind <= 4
                && v.days <= 6
        });
        self.searches.truncate(32);
        self.item_actions
            .retain(|&kind, items| kind < 4 && items.len() <= 64 && items.iter().all(|id| (-128..=128).contains(id)));
        if self.annotations.values().any(|a| a.mark > 4 || a.text.len() > 64000 || a.text.contains('\0')) {
            return Err(io::Error::other("挂件附注无效或超过 64 KB"));
        }
        self.tool_zoom = self.tool_zoom.clamp(12, 32);
        self.tool_theme = self.tool_theme.min(2);
        self.tool_modes.retain(|&id, m| id < crate::tools::CARDS.len() && *m < 16);
        self.tool_numbers.retain(|&id, v| {
            matches!(id, 2 | 49 | 52 | 59 | 83 | 93 | 100 | 105 | 107 | 117)
                && v.len() <= 6
                && v.bytes().all(|b| b.is_ascii_digit())
        });
        tools.clear();
        self.common_tools.retain(|&id| id < crate::tools::CARDS.len() && tools.insert(id));
        self.common_tools.truncate(12);
        self.tool_home = self.tool_home.min(8);
        self.setting_favorites.retain(|l| l.len() < 120);
        self.setting_favorites.truncate(32);
        self.setting_recent.retain(|s| s.len() <= 120 && !s.chars().any(char::is_control));
        self.setting_recent.truncate(12);
        self.file_clips.retain(|s| s.len() <= 32767 && !s.contains(['\0', '\r', '\n']) && Path::new(s).is_absolute());
        self.file_clips.truncate(50);
        if [&self.index_roots, &self.index_skip].iter().any(|dirs| {
            dirs.len() > 16
                || dirs.iter().any(|p| !Path::new(p).is_absolute() || p.len() > 32767 || p.contains(['\0', '\r', '\n']))
        }) {
            return Err(io::Error::other("本地搜索范围无效"));
        }
        self.origins
            .retain(|k, v| self.clip_source && k.len() <= 32767 && v.len() <= 260 && !v.chars().any(char::is_control));
        self.redact_rules.retain(|r| !r.is_empty() && r.len() <= 300);
        self.redact_rules.truncate(12);
        if !matches!(self.expire_secret, 0 | 15 | 30 | 60 | 120 | 300) {
            self.expire_secret = 0
        }
        tools.clear();
        if !self.shot_actions.iter().all(|&a| (a as usize) < crate::shot::ACTIONS.len() && tools.insert(a as usize)) {
            self.shot_actions = [1, 2, 3];
        }
        self.font_scale = self.font_scale.clamp(90, 115);
        if !matches!(self.trash_days, 0 | 1 | 7 | 14 | 30) {
            self.trash_days = 0;
        }
        if self.disk_limit_mb > 1_000_000 {
            self.disk_limit_mb = 0
        }
        if !crate::desk::ACCENTS.iter().any(|&(_, c)| c == self.accent) {
            self.accent = 0
        }
        for w in &mut self.pen_widths {
            *w = (*w).clamp(1, 48)
        }
        self.mark_presets.retain(|(v, (_, n, t, _))| !v.is_empty() && v.len() <= 120 && *t < 3 && (1..=48).contains(n));
        self.mark_presets.truncate(12);
        self.pen_color = self.pen_color.min(5);
        self.badge_size = self.badge_size.clamp(9, 48);
        self.pick_format = self.pick_format.min(3);
        self.pen_custom = self.pen_custom.map(|c| c | 0xff000000);
        self.stroke_style = self.stroke_style.min(2);
        self.recent_colors.truncate(6);
        for c in &mut self.recent_colors {
            *c |= 0xff000000;
        }
        if self.ignore_phrases.len() > 100
            || self.ignore_phrases.iter().any(|p| p.trim().is_empty() || p.len() > 512)
            || self.merge_separator.len() > 256
        {
            return Err(io::Error::other("文字过滤或分隔符超出限制"));
        }
        self.language = self.language.min(1);
        let mut visited = HashSet::new();
        if self.home_actions.iter().any(|&i| i >= crate::desk::HOME.len() || !visited.insert(i)) {
            self.home_actions = [0, 1, 2]
        }
        self.rod_gap = self.rod_gap.clamp(26, 64);
        self.line_color |= 0xff000000;
        self.line_width = self.line_width.clamp(2, 16);
        self.line_curve = self.line_curve.clamp(-45, 65);
        if self.line_clip > 3 {
            self.line_clip = 0
        }
        self.motion_speed = self.motion_speed.clamp(50, 200);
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
        for rule in [&mut self.note_retention, &mut self.image_retention].into_iter().flatten() {
            if rule.days == 0 || rule.days > Retention::MAX_DAYS || rule.threshold > Retention::MAX_COUNT {
                *rule = Retention::default();
            }
        }
        if !self.image_added.is_empty() {
            let known: HashSet<_> = self.images.iter().collect();
            self.image_added.retain(|path, time| known.contains(path) && *time != 0);
        }
        self.basket_filter = self.basket_filter.min(2);
        self.basket_days = self.basket_days.min(6);
        self.basket_view = self.basket_view.min(crate::desk::VIEW_SIZES.len() - 1);
        self.basket_page = self.basket_page.min(self.images.len());
        self.screenshots.extend(self.owned.iter().cloned());
        for note in &mut self.texts {
            if note.attachments.len() > 16
                || note
                    .attachments
                    .iter()
                    .any(|p| !Path::new(p).is_absolute() || p.len() > 32767 || p.contains(['\0', '\r', '\n', '"']))
            {
                return Err(io::Error::other("便签附件列表无效"));
            }
        }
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
            if scene.rods.len() > MAX_ROPES
                || scene.default >= scene.rods.len()
                || scene.bundles.len() > MAX_ROPES * CAPACITY / 2
                || scene.bundles.iter().any(|b| b.len() > CAPACITY)
            {
                return Err(io::Error::other("无效的杆布局"));
            }
            scene.bindings.retain(|k, b| crate::launcher::valid_key(*k) && b.valid(&note_ids));
            if !matches!(scene.key_prefix, 0 | 3 | 5 | 6 | 7) {
                scene.key_prefix = 0
            }
            scene.key_style.retain(|k, (title, icon)| {
                crate::launcher::valid_key(*k)
                    && title.len() <= 128
                    && (icon.is_empty() || Path::new(icon).is_absolute() && !icon.contains('\0'))
            });
            let mut tools = HashSet::new();
            scene.tool_dock.retain(|id| crate::tools::DOCK_TOOLS.contains(id) && tools.insert(*id));
            scene.tool_dock.truncate(5);
            if scene.smart_lane > 5 {
                scene.smart_lane = 0
            }
            if scene.screen_rule.len() > 260 || scene.clock_rule.is_some_and(|(a, b)| a >= 1440 || b >= 1440 || a == b)
            {
                return Err(io::Error::other("场景时间或显示器无效"));
            }
            let ws = &mut scene.workspace;
            ws.paths.retain(|p| p.len() <= 32767 && Path::new(p).is_absolute() && !p.contains(['\0', '\n', '\r']));
            ws.paths.truncate(12);
            ws.notes.retain(|n| note_ids.contains(&n.id));
            ws.notes.truncate(24);
            for note in &mut ws.notes {
                note.normalize()
            }
            ws.tool = ws.tool.filter(|&id| id < crate::tools::CARDS.len());
            if ws.search.len() > 512 {
                ws.search.clear()
            }
            if scene.foreground.len() > 260
                || scene.foreground.chars().any(char::is_control)
                || scene.trigger_key.0 > 254
                || scene.trigger_key.1 > 15
                || (scene.trigger_key.1 == 0 && !matches!(scene.trigger_key.0, 0 | 44 | 112..=135))
            {
                return Err(io::Error::other("场景切换配置无效"));
            }
            let mut temporary = HashSet::new();
            scene.temporary.retain(|t| {
                scene.rods.iter().any(|r| r.items.contains(&t.item))
                    && !scene.locked.contains(&t.item)
                    && temporary.insert(t.item.clone())
            });
            for row in &scene.rods {
                if row.rule.len() > 8192
                    || row.items.len() > CAPACITY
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
        self.shot_seconds = self.shot_seconds.clamp(1, 60);
        self.preview_anchor = self.preview_anchor.min(4);
        self.hover_delay = self.hover_delay.clamp(0, 3000);
        self.hide_delay = self.hide_delay.clamp(250, 10000);
        for (i, v) in self.drag_actions.iter_mut().enumerate() {
            if *v > 3 {
                *v = i
            }
        }
        self.slide = self.slide.clamp(0, 100);
        self.edge_band = self.edge_band.clamp(1, 16);
        self.corner_ms = self.corner_ms.clamp(150, 2000);
        if !matches!(self.idle_secs, 2 | 10 | 60) {
            self.idle_secs = 10
        }
        self.explorer_hide.retain(|i| matches!(i, 113 | 6 | 201 | 83 | 2 | 3 | 109 | 79 | 128));
        for slot in &mut self.corners {
            if *slot > SHORTCUTS.len() {
                *slot = 0
            }
        }
        if self.silenced.len() > 48
            || self.silenced.keys().any(|p| p.len() > 260 || p.chars().any(char::is_control))
            || self.corner_skip.len() > 64
        {
            return Err(io::Error::other("自动化规则数量或应用名无效"));
        }
        self.recent_files.retain(|p| Path::new(p).is_absolute() && !p.contains('\0'));
        self.recent_files.truncate(32);
        self.recent_apps
            .retain(|p| self.suggest_apps && Path::new(p).is_absolute() && !p.contains('\0') && p.len() <= 32767);
        self.recent_apps.truncate(12);
        self.prune_labels();
        Ok(())
    }
    /// 外部备份不能自行授予剪贴板、屏幕和自动收集权限，也不接管本机显示器及自启。
    pub fn keep_local(&mut self, prior: &State) {
        // JSON 与迁移包使用同一边界，外部资料不能指定本机截图路径或自动触发提醒。
        self.recent_files.clear();
        self.suggest_apps = prior.suggest_apps;
        self.recent_apps.clone_from(&prior.recent_apps);
        for note in &mut self.texts {
            note.attachments.clear()
        }
        self.origins.clear();
        self.local_index = prior.local_index;
        self.explorer_hide.clone_from(&prior.explorer_hide);
        self.index_roots.clone_from(&prior.index_roots);
        self.index_skip.clone_from(&prior.index_skip);
        self.clip_source = prior.clip_source;
        self.drop_text = prior.drop_text;
        self.silenced.clone_from(&prior.silenced);
        self.corners = prior.corners;
        self.corner_skip.clone_from(&prior.corner_skip);
        self.corner_ms = prior.corner_ms;
        self.quiet_fullscreen = prior.quiet_fullscreen;
        self.suspend_rules = prior.suspend_rules;
        for scene in &mut self.scenes {
            scene.bindings.clear();
            scene.key_style.clear();
            scene.key_prefix = 0;
            scene.workspace = Workspace::default();
            scene.screen_rule.clear();
            scene.clock_rule = None;
            scene.smart_lane = 0;
            scene.capture_folder.clear();
        }
        for note in self.annotations.values_mut() {
            note.alarm = 0;
        }
        self.setting_recent.clone_from(&prior.setting_recent);
        self.displays.clone_from(&prior.displays);
        self.share_guard = prior.share_guard;
        self.meeting_apps.clone_from(&prior.meeting_apps);
        self.preview_files = prior.preview_files;
        self.daily_backup = prior.daily_backup;
        self.trash_days = prior.trash_days;
        self.disk_limit_mb = prior.disk_limit_mb;
        self.tool_recovery = prior.tool_recovery;
        self.recent_tools.clone_from(&prior.recent_tools);
        self.draft_enabled = prior.draft_enabled;
        self.ocr_cache = prior.ocr_cache;
        self.home_images = prior.home_images;
        self.home_notes = prior.home_notes;
        self.folded = prior.folded;
        self.panel_zoom = prior.panel_zoom;
        self.tool_window = prior.tool_window;
        self.file_clips.clone_from(&prior.file_clips);
        self.suggest_shot = prior.suggest_shot;
        self.smart_clip = prior.smart_clip;
        self.expire_secret = prior.expire_secret;
        self.redact_rules.clone_from(&prior.redact_rules);
        self.preferred_display.clone_from(&prior.preferred_display);
        self.disabled_displays.clone_from(&prior.disabled_displays);
        self.watch = prior.watch;
        self.collect_image = prior.collect_image;
        self.collect_text = prior.collect_text;
        self.filter_sensitive = prior.filter_sensitive;
        self.focus_until = prior.focus_until;
        self.clip_pause_until = prior.clip_pause_until;
        self.ignore_phrases.clone_from(&prior.ignore_phrases);
        self.clip_exclusions.clone_from(&prior.clip_exclusions);
    }
    pub fn read(path: &Path, import: bool) -> io::Result<Self> {
        if fs::metadata(path)?.len() > 64 * 1024 * 1024 {
            return Err(io::Error::other("配置文件过大"));
        }
        let body = fs::read_to_string(path)?;
        let json: serde_json::Value = serde_json::from_str(body.trim_start_matches('\u{feff}'))?;
        let legacy_keys = json.get("quick_note_key").is_none();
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
                    || restored.toolbar.iter().copied().eq(original.iter().copied().filter(|&i| i < 32))
                    || [30, 31].iter().any(|&omitted| {
                        restored.toolbar.iter().copied().eq(original.iter().copied().filter(|&i| i != omitted))
                            || restored
                                .toolbar
                                .iter()
                                .copied()
                                .eq(original.iter().copied().filter(|&i| i < 32 && i != omitted))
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
            state.tool_recovery = false;
            state.trash_days = 0;
            state.disk_limit_mb = 0;
            state.share_guard = false;
            state.displays.clear();
            state.meeting_apps.clear();
            for scene in &mut state.scenes {
                scene.capture_folder.clear();
                scene.bindings.clear();
                scene.key_style.clear();
                scene.key_prefix = 0;
                scene.workspace = Workspace::default();
                scene.screen_rule.clear();
                scene.clock_rule = None;
                scene.smart_lane = 0;
            }
            state.preview_files = false;
            state.recent_tools.clear();
            state.tool_window = None;
            state.stickies.clear();
            state.file_clips.clear();
            for note in &mut state.texts {
                note.attachments.clear()
            }
            state.clip_source = false;
            state.silenced.clear();
            state.corners = [0; 4];
            state.corner_skip.clear();
            state.recent_files.clear();
            state.recent_apps.clear();
            state.suggest_apps = false;
            state.quiet_fullscreen = false;
            state.drop_text = false;
            state.origins.clear();
            state.local_index = false;
            state.index_roots.clear();
            state.index_skip.clear();
            state.smart_clip = false;
            state.expire_secret = 0;
            state.suggest_shot = false;
            for a in state.annotations.values_mut() {
                a.alarm = 0;
            }
            state.redact_rules.clear();
            state.note_retention = None;
            state.image_retention = None;
            state.image_added.clear();
            // 未完成截图的保存授权只在本机生效，不能由备份开启。
            state.draft_enabled = false;
            state.ocr_cache = false;
            state.home_images = false;
            state.home_notes = false;
            state.screenshots.extend(state.owned.drain());
            let base = now();
            state.stamp_images(base);
            for (i, scene) in state.scenes.iter_mut().enumerate() {
                scene.id = base + i as u64
            }
        }
        if legacy_keys {
            state.reserve_note_key();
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
        s.theme = MATERIALS.iter().position(|style| Some(style.key) == v["Theme"].as_str()).unwrap_or(0);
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
                edited: None,
                template_number: None,
                last_collected: None,
                title: String::new(),
                category: String::new(),
                pinned: false,
                attachments: vec![],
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
                scene.rods.push(Rod {
                    marker: None,
                    rule: String::new(),
                    name: string(&r["Name"]),
                    items,
                    pull_locked: false,
                    collapsed: false,
                });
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
            old.stamp_images(now());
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
        merged.texts.sort_by_key(|t| std::cmp::Reverse(t.activity()));
        let mut images: HashSet<_> = self.images.iter().cloned().collect();
        for p in old.images {
            if images.insert(p.clone()) {
                merged.images.push(p)
            }
        }
        merged.screenshots.extend(old.screenshots);
        merged.stamp_images(now());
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
        if !self.stickies.is_empty() {
            let mut ids = HashSet::new();
            self.stickies.truncate(24);
            self.stickies.retain_mut(|p| {
                p.normalize();
                ids.insert(p.id.clone())
                    && self
                        .texts
                        .iter()
                        .any(|n| n.id == p.id && n.content.len() <= 64000 && n.content.lines().count() <= 3000)
            });
        }
        for scene in &mut self.scenes {
            scene.prune_bundles()
        }
        if !self.tags.is_empty() {
            let paths: HashSet<_> = self.images.iter().collect();
            self.tags
                .retain(|path, t| paths.contains(path) && t.chars().count() <= 30 && !t.chars().any(char::is_control));
        }
        if self.labels.is_empty() && self.annotations.is_empty() && self.mounted_at.is_empty() {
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
        self.annotations.retain(|path, a| paths.contains(path.as_str()) && a.active());
        self.mounted_at.retain(|path, at| paths.contains(path.as_str()) && *at > 0);
        self.labels.retain(|path, name| {
            paths.contains(path.as_str())
                && !name.trim().is_empty()
                && name.chars().count() <= 40
                && !name.chars().any(char::is_control)
        });
    }

    /// 仅用明确列举的显示、手势、按键和编辑偏好。收藏、路径、收集授权等字段不会进入便携偏好。
    pub fn preferences(&self) -> serde_json::Value {
        let mut map = serde_json::Map::new();
        map.insert("format".into(), serde_json::json!("ClothesRack.Preferences.1"));
        macro_rules! keep{
        ($($key:ident),*)=>{$(map.insert(stringify!($key).into(),serde_json::json!(self.$key));)*}
    }
        keep!(
            theme,
            follow_seasons,
            appearance,
            glass,
            toolbar,
            toolbar_customized,
            pen_widths,
            pen_color,
            badge_size,
            text_bold,
            rod_gap,
            line_color,
            line_width,
            line_curve,
            line_clip,
            line_braid,
            reduce_motion,
            clear_sparks,
            motion_speed,
            rack_opacity,
            crosshair,
            lens,
            shot_preview,
            shot_seconds,
            shot_outside,
            preview_anchor,
            hover_delay,
            hide_delay,
            drag_actions,
            instant_copy,
            pin_auto_hide,
            pin_snap,
            scroll_speed,
            edge_slide,
            edge_band,
            basket_view,
            long_press,
            image_feedback,
            text_feedback,
            hover,
            zoom,
            preview,
            outside,
            trigger,
            slide,
            min,
            max,
            basket,
            envelope,
            toolbox,
            favorite_tools,
            click_copy,
            click_open,
            double_open,
            shortcuts,
            drag_out,
            shortcut_key,
            capture_key,
            shortcut_mod,
            capture_mod,
            extra_keys,
            quick_text_key,
            plain_key,
            sequence_key,
            find_key,
            toolbox_key,
            shot_actions,
            tool_zoom,
            tool_theme,
            remember_tools,
            common_tools,
            tool_home,
            minimal_rack,
            setting_favorites,
            launcher_key,
            flow_key,
            recording_key,
            quick_note_key,
            deck_key,
            clipboard_key,
            clip_horizontal,
            clip_near,
            drop_bar,
            use_file_date,
            accent,
            theme_link,
            star_themes,
            schedule,
            ambient,
            font_scale,
            compact_panel,
            rack_focus,
            compact_tools,
            pen_custom,
            mark_presets,
            stroke_style,
            pick_format,
            folded,
            panel_zoom,
            home_actions,
            language
        );
        serde_json::Value::Object(map)
    }
    /// 按导出白名单过滤输入，拒绝伪装为偏好的历史文件。只有整份配置验证通过后才写盘。
    pub fn with_preferences(&self, value: serde_json::Value) -> io::Result<Self> {
        let input = value.as_object().ok_or_else(|| io::Error::other("请选择偏好文件"))?;
        let keys = Self::default().preferences();
        if input.get("format") != keys.get("format") || input.keys().any(|k| keys.get(k).is_none()) {
            return Err(io::Error::other("偏好格式不正确或包含非偏好字段"));
        }
        let mut config = serde_json::to_value(self)?;
        // 旧版导出的主题都是手选，不能被本机上次的自动换季覆盖。
        if input.contains_key("theme") && !input.contains_key("follow_seasons") {
            config["follow_seasons"] = false.into();
        }
        for (key, v) in input {
            if key != "format" {
                config[key] = v.clone()
            }
        }
        let mut next: Self = serde_json::from_value(config)?;
        if input.contains_key("theme") && !input.contains_key("schedule") {
            next.schedule = Default::default()
        }
        if !input.contains_key("quick_note_key") && next.quick_note_key == (78, 3) {
            next.reserve_note_key();
        }
        next.validate()?;
        let mut assigned = HashSet::new();
        for i in 0..SHORTCUTS.len() {
            let (key, mods) = next.hotkey(i);
            if key == 0 {
                continue;
            }
            if mods > 15
                || key > 254
                || mods == 0 && !matches!(key, 44 | 112..=135)
                || !assigned.insert((key, mods))
                || next.scenes.iter().any(|s| s.trigger_key == (key, mods))
            {
                return Err(io::Error::other("偏好中有冲突或无效的快捷键，未覆盖当前配置"));
            }
        }
        Ok(next)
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
pub fn height(theme: usize, row: usize, x: f32, anchor: f32, pull: f32, (gap, curve): (i32, i32)) -> f32 {
    let x = x.clamp(0., 1.);
    let y = row as f32 * gap as f32;
    let base = match theme {
        5 | 6 | 8..=10 => y + 35.,
        11 if curve < 0 => y + 51. + curve as f32 * 4. * x * (1. - x),
        11 => 4. * (y + curve as f32) * x * (1. - x) + (12. - curve as f32).max(0.),
        7 => y + 51. - 142. * x * (1. - x),
        _ => 4. * (y + 40.) * x * (1. - x),
    };
    let anchor = anchor.clamp(0.01, 0.99);
    let t = if x <= anchor { x / anchor } else { (1. - x) / (1. - anchor) };
    base + match theme {
        5 | 6 | 8..=10 => pull * (0.6 + 0.4 * x),
        _ => pull * (t * std::f32::consts::FRAC_PI_2).sin(),
    }
}
pub fn stretch(theme: usize, dy: f32) -> f32 {
    let limit = match theme {
        5 | 10 => 12.,
        6 => 6.,
        8 => 8.,
        9 => 11.,
        0 | 4 => 48.,
        12 => 105.,
        13 => 155.,
        14 => 180.,
        15 => 130.,
        SPRING..=31 => 150.,
        32..=55 | 92..=95 => 136.,
        72..=79 | PIXEL_TRAIL | 115 => 114.,
        100 | 102 | 111 | 117 => 28.,
        97 | 104 | 108 | 110 | 118 => 145.,
        84..=87 => 88.,
        _ => 200.,
    };
    limit * (1. - (-dy.max(0.) / 220.).exp())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shortcut_note_cleanup_and_import_remain_local() {
        use crate::launcher::Binding;
        let mut state = State::default();
        let id = state.add_text("不会随备份启用的入口".into()).unwrap();
        state.retention_days = 1;
        state.texts[0].created = 42;
        let note = Item::Note(id);
        state.rack_mut().bindings.insert(b'X', Binding::Item(note.clone()));
        assert!(state.expired(90 * 86400000).is_empty());
        state.texts[0].attachments.push(r"C:\sample.png".into());
        state.rack_mut().workspace.paths.push(r"C:\sample.png".into());
        state.rack_mut().key_prefix = 7;
        state.local_index = true;
        state.clip_source = true;
        state.corners = [22; 4];
        let mut imported = state.clone();
        imported.keep_local(&State::default());
        assert!(!imported.clip_source && !imported.local_index && imported.corners == [0; 4]);
        assert!(
            imported.rack().workspace.paths.is_empty()
                && imported.rack().bindings.is_empty()
                && imported.texts[0].attachments.is_empty()
        );
        let old = Item::Image(r"C:\sample.png".into());
        let new = Item::Image(r"C:\changed.png".into());
        state.rack_mut().bindings.insert(b'Y', Binding::Item(old.clone()));
        state.collect(old.path().into(), false, false);
        assert!(state.relink(&old, new.clone()));
        assert_eq!(&state.rack().bindings[&b'Y'], &Binding::Item(new.clone()));
        assert_eq!(state.texts[0].attachments[0], new.path());
        state.forget(&[new, note]);
        assert!(state.rack().bindings.values().all(|v| *v == Binding::Empty));
    }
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
    fn retention_is_independent_and_uses_strict_count_and_age() {
        let mut s = State::default();
        let day = 86_400_000;
        let time = day * 100;
        let rule = Retention { days: 7, threshold: 2 };
        s.set_retention(true, rule);
        s.set_retention(false, Retention { days: 2, threshold: 1 });
        let id = s.add_text("过期".into()).unwrap();
        s.texts[0].created = 1;
        for (path, stamp) in [(r"D:\手动.png", 1), (r"D:\系统.png", time - day * 7)] {
            s.collect(path.into(), false, false);
            s.image_added.insert(path.into(), stamp);
        }
        assert!(s.expired(time).is_empty());
        s.collect(r"D:\新导入_20000101.png".into(), false, false);
        let image = Item::Image(r"D:\手动.png".into());
        assert_eq!(s.expired(time).as_slice(), std::slice::from_ref(&image));
        s.screenshots.insert(r"D:\系统.png".into());
        assert_eq!(s.expired(time + 1).len(), 2);
        s.add_text("近期".into());
        s.texts[0].created = time - day * 2;
        assert_eq!(s.expired(time), [Item::Note(id), image.clone()]);
        s.set_retention(true, Retention::default());
        assert_eq!(s.expired(time).len(), 1);
        s.set_retention(false, Retention { days: 1, threshold: 0 });
        s.texts[0].pinned = true;
        s.add_text("过期".into());
        assert!(s.expired(time).is_empty());
        assert!(s.relink(&image, Item::Image(r"D:\移动.png".into())));
        assert_eq!(s.image_added.get(r"D:\移动.png"), Some(&1));
        assert!(!s.image_added.contains_key(image.path()));
        s.set_retention(true, rule);
        let expired = s.expired(time);
        s.forget(&expired);
        assert_eq!(s.image_added.len(), 2);
        assert!(s.images.iter().all(|path| s.image_added.contains_key(path)));
    }
    #[test]
    fn retention_migrates_without_expanding_old_permission_or_trusting_filenames() {
        let mut s = State { retention_days: 30, ..State::default() };
        let at = 90 * 86_400_000;
        let owned = r"D:\Captures\截图_1200.png".to_owned();
        let external = r"D:\手动\截图_1200.png".to_owned();
        s.images = vec![owned.clone(), external.clone()];
        s.owned.insert(owned.clone());
        s.validate().unwrap();
        assert_eq!(s.stamp_images(at), 2);
        assert_eq!(s.stamp_images(at + 10), 0);
        assert_eq!(s.image_added[&owned], 1200);
        assert_eq!(s.image_added[&external], at);
        let future = at * 2;
        assert_eq!(s.expired(future), [Item::Image(owned.clone())]);
        s.set_retention(false, Retention::default());
        assert_eq!(s.retention(true).days, 30);
        let next = Retention { days: 1, threshold: 0 };
        assert_eq!(s.expired_for(future, true, Some(next)).len(), 2);
        s.set_retention(true, next);
        assert_eq!(s.retention_days, 0);
        assert_eq!(s.expired(future).len(), 2);
        s.favorites.insert(Item::Image(owned));
        s.rack_mut().place(Item::Image(external), 0, 0);
        assert!(s.expired(future).is_empty());
        assert!(s.preferences().get("image_added").is_none());
        assert!(s.preferences().get("image_retention").is_none());
        s.note_retention = Some(Retention { days: Retention::MAX_DAYS + 1, threshold: 0 });
        s.image_retention = Some(Retention { days: 1, threshold: Retention::MAX_COUNT + 1 });
        s.validate().unwrap();
        assert_eq!(s.retention(false), Retention::default());
        assert_eq!(s.retention(true), Retention::default());
    }
    #[test]
    fn group_move_capacity_and_import_privacy() {
        let mut s = State {
            trash_days: 14,
            tool_recovery: true,
            draft_enabled: true,
            disk_limit_mb: 500,
            ..Default::default()
        };
        assert!(!State::default().tool_recovery && State::default().trash_days == 0 && !State::default().draft_enabled);
        let a = Item::Note(s.add_text("组员一".into()).unwrap());
        let b = Item::Note(s.add_text("组员二".into()).unwrap());
        s.rack_mut().rods[0].items = vec![a.clone(), b.clone()];
        s.rack_mut().bundles.push(vec![a.clone(), b.clone()]);
        let mut rod = s.rack().rods[0].clone();
        rod.items = (0..CAPACITY - 1).map(|i| Item::Link(format!("https://example.invalid/{i}"))).collect();
        rod.collapsed = true;
        s.rack_mut().rods.push(rod);
        let items = [a.clone(), b.clone()];
        let before = s.rack().clone();
        assert!(!s.rack_mut().move_set(&items, 1, 1));
        assert_eq!(&before, s.rack());
        s.rack_mut().rods[1].items.pop();
        assert!(s.rack_mut().move_set(&items, 1, 1));
        s.validate().unwrap();
        assert_eq!(&s.rack().rods[1].items[1..3], &items);
        assert!(!s.rack().rods[1].collapsed);
        let file = std::env::temp_dir().join(format!("rack-import-{}-{}.json", std::process::id(), now()));
        s.save(&file).unwrap();
        let imported = State::read(&file, true).unwrap();
        assert!(
            !imported.draft_enabled
                && !imported.tool_recovery
                && imported.trash_days == 0
                && imported.disk_limit_mb == 0
        );
        assert_eq!(imported.rack().bundles[0], items);
        s.forget(&[a]);
        assert!(s.rack().bundles.is_empty() && s.rack().locate(&b).is_some());
        fs::remove_file(file).unwrap()
    }
    #[test]
    fn quick_note_key_keeps_legacy_bindings_and_explicit_clear() {
        let mut s = State::default();
        assert_eq!(SHORTCUTS[24], ("随手记", 24));
        assert_eq!(SHORTCUTS[25..], [("键位直达", 25), ("剪贴板浮窗", 26)]);
        assert_eq!(s.hotkey(24), (78, 3));
        let mut old = s.preferences();
        old.as_object_mut().unwrap().remove("quick_note_key");
        old["find_key"] = serde_json::json!([78, 3]);
        let restored = s.with_preferences(old).unwrap();
        assert_eq!(restored.hotkey(19), (78, 3));
        assert_eq!(restored.hotkey(24), (0, 0));
        s.set_hotkey(24, (0, 0));
        let cleared = State::default().with_preferences(s.preferences()).unwrap();
        assert_eq!(cleared.hotkey(24), (0, 0));
        s.rack_mut().trigger_key = (78, 3);
        let mut previous = serde_json::to_value(&s).unwrap();
        previous.as_object_mut().unwrap().remove("quick_note_key");
        let file = std::env::temp_dir().join(format!("ClothesRack-old-keys-{}-{}.json", std::process::id(), now()));
        fs::write(&file, serde_json::to_vec(&previous).unwrap()).unwrap();
        let restored = State::read(&file, false).unwrap();
        fs::remove_file(file).unwrap();
        assert_eq!(restored.rack().trigger_key, (78, 3));
        assert_eq!(restored.hotkey(24), (0, 0));
        let mut conflict = s.preferences();
        conflict["quick_note_key"] = serde_json::json!([78, 3]);
        assert!(s.with_preferences(conflict).is_err());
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
    fn shot_quick_actions_keep_old_ids_and_accept_translate_and_review() {
        let mut config = State { shot_actions: [7, 8, 6], ..State::default() };
        config.validate().unwrap();
        assert_eq!(config.shot_actions, [7, 8, 6]);
        let names = config.shot_actions.map(|n| crate::shot::ACTIONS[n as usize].1);
        assert_eq!(names, ["翻译", "脱敏", "转表格"]);
        config.shot_actions = [8, 8, 0];
        config.validate().unwrap();
        assert_eq!(config.shot_actions, [1, 2, 3]);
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
    fn custom_rope_style_roundtrips_and_invalid_clip_resets() {
        let custom = State { theme: 11, line_clip: 3, line_braid: true, ..Default::default() };
        let next = State::default().with_preferences(custom.preferences()).unwrap();
        assert!(next.line_braid && next.line_clip == 3);
        let mut old = custom.preferences();
        old["line_clip"] = 99.into();
        assert_eq!(custom.with_preferences(old).unwrap().line_clip, 0);
    }
    #[test]
    fn preferences_omit_text_paths_and_local_permissions() {
        let mut old = State {
            line_curve: -25,
            shot_seconds: 17,
            home_notes: true,
            daily_backup: true,
            ignore_phrases: vec!["私有字词".into()],
            ..State::default()
        };
        old.add_text("私有正文".into());
        old.images.push(r"D:\私有路径\图片.png".into());
        let mut pref = old.preferences();
        assert!(!pref.to_string().contains("私有"));
        assert!(
            pref.get("scenes").is_none()
                && pref.get("texts").is_none()
                && pref.get("home_notes").is_none()
                && pref.get("daily_backup").is_none()
        );
        let restored = State::default().with_preferences(pref.clone()).unwrap();
        assert!(!restored.home_notes && !restored.daily_backup);
        assert_eq!((restored.line_curve, restored.shot_seconds), (-25, 17));
        pref["collect_text"] = true.into();
        assert!(old.with_preferences(pref).is_err());
    }
    #[test]
    fn toolbox_placement_is_local_and_independent_of_recovery() {
        let mut state = State::default();
        let old = serde_json::to_value(&state).unwrap();
        assert!(old.get("tool_window").is_none());
        assert_eq!(serde_json::from_value::<State>(old).unwrap().tool_window, None);
        state.tool_window = Some(([-1500, 100, -240, 980], true));
        let json = serde_json::to_string(&state).unwrap();
        let restored = serde_json::from_str::<State>(&json).unwrap();
        assert_eq!(restored.tool_window, state.tool_window);
        assert!(!restored.tool_recovery && restored.preferences().get("tool_window").is_none());
        let mut other = State::default();
        other.keep_local(&restored);
        assert_eq!(other.tool_window, state.tool_window);
    }
    #[test]
    fn old_rack_preferences_enable_the_toolbox_without_losing_choices() {
        let mut old = State { theme: 14, basket: false, envelope: true, drag_actions: [1, 2], ..State::default() };
        let mut json = serde_json::to_value(&old).unwrap();
        for key in ["toolbox", "favorite_tools"] {
            json.as_object_mut().unwrap().remove(key);
        }
        let mut upgraded: State = serde_json::from_value(json).unwrap();
        upgraded.validate().unwrap();
        assert!(upgraded.toolbox && upgraded.favorite_tools.is_empty());
        assert_eq!(
            (upgraded.theme, upgraded.basket, upgraded.envelope, upgraded.drag_actions),
            (14, false, true, [1, 2])
        );
        old.toolbox = false;
        old.favorite_tools = vec![18, 24, 18, usize::MAX, 60];
        let settings = upgraded.with_preferences(old.preferences()).unwrap();
        assert!(!settings.toolbox);
        assert_eq!(settings.favorite_tools, [18, 24, 60]);
    }
    #[test]
    fn spring_theme_preserves_prior_selections_and_preference_round_trip() {
        for theme in 0..MATERIALS.len() {
            let mut s = State { theme, ..State::default() };
            s.validate().unwrap();
            let imported = State::default().with_preferences(s.preferences()).unwrap();
            assert_eq!(imported.theme, theme);
        }
        assert_eq!((MATERIALS[SPRING].key, MATERIALS[SPRING].name), ("spring", "新春纳福"));
        assert_eq!(State::default().theme, 0);
        let mut invalid = State { theme: MATERIALS.len(), ..State::default() };
        assert!(invalid.validate().is_err());
    }
    #[test]
    fn linked_palette_keeps_manual_accents_and_survives_migration() {
        let mut old: State = serde_json::from_str(r#"{"theme":16}"#).unwrap();
        assert!(old.linked());
        assert_eq!(old.panel_ink(SPRING), MATERIALS[SPRING].ink);
        old.accent = crate::desk::ACCENTS[1].1;
        assert!(!old.linked(), "旧版手选强调色应继续有效");
        old.theme_link = Some(true);
        let mut imported = State::default().with_preferences(old.preferences()).unwrap();
        assert_eq!(imported.panel_ink(24), MATERIALS[24].ink);
        assert_eq!(imported.accent, old.accent);
        imported.theme_link = Some(false);
        assert_eq!(imported.panel_ink(24), old.accent);
    }

    #[test]
    fn automatic_seasons_follow_local_month_only_when_selected() {
        let mut state: State = serde_json::from_str(r#"{"theme":16}"#).unwrap();
        assert!(!state.follow_seasons);
        assert!(!state.refresh_season(6));
        assert_eq!(state.theme, SPRING);
        state.follow_seasons = true;
        for (month, expected) in [
            (1, 95),
            (2, 95),
            (3, 92),
            (4, 92),
            (5, 92),
            (6, 93),
            (7, 93),
            (8, 93),
            (9, 94),
            (10, 94),
            (11, 94),
            (12, 95),
            (1, 95),
        ] {
            let changed = state.theme != expected;
            assert_eq!(state.refresh_season(month), changed);
            assert_eq!(state.theme, expected);
            assert!(!state.refresh_season(month));
        }
        assert!(!state.refresh_season(0));
        assert!(!state.refresh_season(13));
        let saved = state.preferences();
        let mut restored = State::default().with_preferences(saved).unwrap();
        assert!(restored.follow_seasons);
        restored.refresh_season(7);
        assert_eq!(restored.theme, 93);
        let old = serde_json::json!({"format":"ClothesRack.Preferences.1", "theme":16});
        let mut fixed = restored.with_preferences(old).unwrap();
        assert!(!fixed.follow_seasons);
        assert!(!fixed.refresh_season(10));
        assert_eq!(fixed.theme, SPRING);
        assert_eq!(MATERIALS[91].key, "berry");
        assert_eq!(MATERIALS[96].key, "pixel-trail");
    }
    #[test]
    fn scene_preferences_restore_global_and_are_safe_to_import() {
        let mut s = State { theme: 104, zoom: 25, preview_files: true, share_guard: true, ..Default::default() };
        let mut next = Scene::new("个人".into());
        next.id += 45;
        s.scenes.push(next);
        s.independent_view(1, true);
        s.theme = 115;
        s.switch_view(1);
        assert_eq!(s.theme, 104);
        s.theme = 109;
        s.zoom = 7;
        s.preview_anchor = 3;
        s.rack_mut().capture_folder = r"D:\工作".into();
        s.switch_view(0);
        assert_eq!((s.theme, s.zoom), (115, 25));
        s.switch_view(1);
        assert_eq!((s.theme, s.zoom, s.preview_anchor), (109, 7, 3));
        let prefs = s.preferences();
        assert!(
            !prefs.to_string().contains("工作")
                && prefs.get("share_guard").is_none()
                && prefs.get("preview_files").is_none()
        );
        s.independent_view(1, false);
        assert_eq!(s.theme, 115);
    }
    #[test]
    fn static_theme_sample_matches_gallery_and_rejects_external_content() {
        let pack: ThemePack = serde_json::from_str(include_str!("../docs/示例/花间风铃.racktheme")).unwrap();
        pack.check().unwrap();
        assert_eq!(MATERIALS[pack.theme].name, "花间小站");
        assert_eq!(MATERIALS[pack.kit.charm.unwrap()].name, "夏祭风铃");
        let mut json = serde_json::to_value(&pack).unwrap();
        json["url"] = "https://example.org/theme".into();
        assert!(serde_json::from_value::<ThemePack>(json).is_err());
        let mut invalid = pack;
        invalid.kit.charm = None;
        invalid.kit.png = "file:///local.png".into();
        assert!(invalid.check().is_err());
    }
    #[test]
    fn calendar_rules_and_pack_validation() {
        let mut s = State { theme: 99, ..Default::default() };
        s.schedule.holiday = true;
        s.schedule.base = 99;
        for (ymd, id) in
            [((2027, 2, 6), 16), ((2027, 2, 8), 99), ((2027, 6, 9), 56), ((2027, 9, 15), 57), ((2027, 12, 25), 58)]
        {
            assert_eq!(s.scheduled_theme(ymd.0, ymd.1, ymd.2, 12), id);
        }
        s.schedule.mode = 3;
        s.schedule.day = 107;
        s.schedule.night = 110;
        assert_eq!(s.scheduled_theme(2027, 4, 3, 18), 107);
        assert_eq!(s.scheduled_theme(2027, 4, 3, 19), 110);
        s.schedule.mode = 2;
        s.star_themes = vec![97, 101, 104];
        let pick = s.scheduled_theme(2027, 4, 4, 5);
        assert!(s.star_themes.contains(&pick));
        assert_eq!(s.scheduled_theme(2027, 4, 4, 21), pick);
        s.choose_theme(115);
        let original = s.pack();
        let body = serde_json::to_value(&original).unwrap();
        let mut bad = body.clone();
        bad["kit"]["command"] = true.into();
        assert!(serde_json::from_value::<ThemePack>(bad).is_err());
        let mut restored = State::default();
        restored.apply_pack(serde_json::from_value(body).unwrap()).unwrap();
        assert_eq!(restored.pack(), original);
        let mut invalid = original.clone();
        invalid.kit.density = 0;
        assert!(restored.apply_pack(invalid).is_err());
        assert_eq!(restored.pack(), original);
    }
    #[test]
    fn motion() {
        for i in 0..MATERIALS.len() {
            let p = stretch(i, 400.);
            assert!(p > 0.);
            assert_eq!(stretch(i, -20.), 0.);
            if !matches!(i, 5 | 6 | 8..=10) {
                assert_eq!(height(i, 0, 0., 0.3, p, (29, 35)), height(i, 0, 0., 0.3, 0., (29, 35)));
            } else {
                assert!(p <= 12.)
            }
        }
    }
}
