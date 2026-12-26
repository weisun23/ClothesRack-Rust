//! 工具箱使用独立的普通窗口。目录、搜索和收藏共用同一组稳定编号，旧快捷入口继续复用已有命令。
use super::*;
use paint::{BLUE, HAIR, MUTED, PALE};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};

mod convert;

const GROUPS: [&str; 8] =
    ["常用工具", "我的收藏", "开发工具", "文本处理", "编码转换", "日常工具", "图像与屏幕", "系统工具"];
const PICKS: [usize; 12] = [18, 40, 41, 24, 22, 53, 19, 38, 27, 13, 25, 26];
/// 顺序用于保存收藏。图标、名称、用途和搜索别名同时供目录与工作区使用。
pub(super) const CARDS: [(usize, &str, &str, &str, &str); 61] = [
    (6, "▣", "区域截图", "框选、标注与固定", "snip"),
    (6, "↕", "滚动长图", "在选区内滚动", "scroll"),
    (6, "▧", "图片工具", "缩放、旋转、另存及批量处理", "webp jpg png"),
    (6, "T", "图片提字", "选择图片进行离线识别", "ocr"),
    (6, "▦", "识别二维码", "只显示扫码结果", "qr"),
    (6, "＃", "屏幕取色", "拾取像素色值", "color"),
    (6, "◇", "贴出剪贴板", "图片或文字贴图", "pin"),
    (6, "▤", "管理贴图", "分组与批量操作", "pin"),
    (6, "＋", "白板", "在空白画布上标注", "board"),
    (6, "◷", "延时截图", "3 秒后开始", "delay"),
    (6, "↺", "上次选区", "重复相同区域", "snip"),
    (6, "▨", "全屏截图", "截取当前屏幕", "snip"),
    (3, "¶", "编辑剪贴板", "编辑后选择保存方式", "clipboard"),
    (3, "≠", "文本去重", "按行去重，保留第一次出现的顺序", "unique"),
    (3, "↵", "去空行", "删除空白行或合并连续空行", "blank"),
    (3, "↔", "修剪空格", "逐行去除空格，保留换行", "trim"),
    (3, "Aa", "转换大小写", "英文大小写、单词首字母大写", "case"),
    (3, "∑", "字数统计", "中英文、数字、字节与行数统计", "count"),
    (2, "{ }", "JSON 工具", "格式化、压缩与校验，保留键顺序和长整数", "format validate 美化"),
    (2, "▤", "表格转换", "CSV、TSV、JSON 和 Markdown 表格", "excel"),
    (3, "⇅", "文本排序", "按行或数值排序", "sort"),
    (4, "%", "网址编码", "UTF-8 字段与表单编码", "url percent"),
    (4, "64", "Base64", "标准及 URL 安全格式的 UTF-8 文本互转", "base64url"),
    (3, "T", "常用文字", "快速插入模板", "template"),
    (5, "◷", "时间戳", "秒、毫秒和本地日期双向转换", "unix epoch"),
    (5, "＃", "颜色转换", "HEX、RGB、HSL、HSV 与颜色预览", "color"),
    (5, "↔", "单位换算", "长度、重量、温度、面积、体积与时长", "unit"),
    (2, "ID", "生成 UUID", "批量生成标准、紧凑或大写标识符", "guid"),
    (2, "16", "进制转换", "二、八、十、十六进制整数互转", "radix"),
    (5, "B", "容量换算", "十进制与二进制存储容量", "bytes size"),
    (2, "∑", "文件摘要", "逐块计算本地文件 SHA-256，核对预期值", "hash checksum"),
    (2, "∑", "文字摘要", "按 UTF-8 计算 SHA-256", "hash checksum"),
    (7, "％", "计算器", "打开系统计算器", "calc"),
    (7, "＋", "放大镜", "打开系统放大镜", "magnify"),
    (7, "▤", "记事本", "打开系统记事本", "notepad"),
    (7, "Ω", "字符映射", "查看特殊字符", "charmap"),
    (2, "$.", "JSON 路径", "支持 $.items[*].name 与 /items/0/name", "path pointer"),
    (2, "TS", "JSON 转 TS", "从 JSON 样本生成 TypeScript 类型", "typescript interface"),
    (2, "SQL", "SQL 格式化", "只调整排版与关键字大小写，不执行语句", "sql"),
    (2, "</>", "XML 排版", "校验标签与属性，保留文本内容", "xml"),
    (2, ".*", "正则表达式", "匹配、提取、分组和替换，支持多行模式", "regex regexp"),
    (3, "±", "文本对比", "按行或按字比较两段内容", "diff"),
    (3, "ab", "查找替换", "替换全部或首个匹配，可忽略大小写", "replace"),
    (2, "aB", "变量命名", "驼峰、下划线、连字符和常量命名", "camel snake kebab"),
    (4, "U+", "Unicode", "Unicode 转义、码点与原文互转", "utf16"),
    (4, "0F", "十六进制文本", "UTF-8 字节与 HEX 互转", "hex"),
    (4, "＂", "字符串转义", "JSON 字符串的引号、换行与转义", "escape"),
    (2, "://", "URL 解析", "分解链接与查询参数，保留重复字段", "query uri"),
    (5, "＋", "日期计算", "两日期相差天数或前后推算日期", "date"),
    (3, "1.", "行号工具", "按起始值添加行号或移除已有编号", "lines"),
    (3, "Aa", "词频统计", "字符或词语的频次和占比", "frequency"),
    (3, "••", "文本脱敏", "遮挡常见手机号、邮箱与证件号，分享前请复核", "mask"),
    (5, "☆", "随机抽签", "每行一个选项，无放回抽取或打乱顺序", "pick"),
    (5, "▦", "生成二维码", "从文字生成二维码，可复制或保存为图片", "qr code"),
    (5, "∶", "宽高比", "按目标宽度或高度等比例换算", "aspect ratio"),
    (5, "◷", "秒表", "计时、暂停和记录分段", "stopwatch"),
    (5, "◴", "倒计时", "输入秒数或时分秒，支持暂停与继续", "timer"),
    (5, "￥", "数字格式化", "数字分组和人民币大写", "money"),
    (4, "&", "HTML 实体", "转换常用实体与数字字符引用", "html escape"),
    (2, "R", "随机字符串", "按长度和数量生成随机字符", "random"),
    (2, "J", "JSON 转 Java", "生成嵌套 Java Bean、访问方法及可选 Jackson 注解", "pojo dto java"),
];

/// 相同工具的处理方向放在编辑区上方切换，操作编号与工具箱中的顺序无关。
fn modes(id: usize) -> &'static [&'static str] {
    match id {
        12 => &["原文", "去空行", "精确去重", "格式化 JSON", "修剪空格"],
        13 => &["精确去重", "忽略大小写", "忽略首尾空格", "仅重复项"],
        14 => &["删除空行", "合并连续空行"],
        15 => &["两端", "行首", "行尾", "合并空格"],
        16 => &["大写", "小写", "首字母大写"],
        18 => &["格式化", "压缩", "校验", "四格缩进"],
        19 => &["CSV → TSV", "CSV → JSON", "JSON → CSV", "Markdown", "TSV → CSV"],
        20 => &["升序", "降序", "数字升序", "数字降序"],
        21 => &["编码", "解码", "表单编码", "表单解码"],
        22 => &["编码", "解码", "URL 编码", "URL 解码"],
        24 => &["自动识别", "秒", "毫秒", "本地时间", "UTC"],
        27 => &["标准", "大写", "去连字符"],
        28 => &["自动识别", "二进制", "八进制", "十进制", "十六进制"],
        31 => &["原文", "去除行尾换行"],
        38 => &["保留大小写", "关键字大写", "关键字小写"],
        39 => &["格式化", "校验"],
        40 => &["匹配", "提取", "替换", "忽略大小写"],
        41 => &["逐行", "逐字", "忽略空白", "忽略大小写"],
        42 => &["全部替换", "仅首个", "忽略大小写"],
        43 => &["camelCase", "PascalCase", "snake_case", "kebab-case", "常量"],
        44 => &["转义", "还原", "码点", "码点还原"],
        45 => &["编码", "解码"],
        46 | 58 => &["转义", "还原"],
        48 => &["日期差", "加减天数"],
        49 => &["添加行号", "移除行号"],
        50 => &["字符", "词语", "忽略大小写"],
        52 => &["抽取", "随机排序"],
        53 => &["标准容错", "高容错"],
        54 => &["按宽度", "按高度"],
        57 => &["千分位", "人民币大写"],
        59 => &["字母数字", "含符号", "仅数字", "易辨认"],
        60 => &["Java Bean", "Jackson 注解"],
        _ => &[],
    }
}

fn options(id: usize, mode: usize) -> (&'static str, &'static str) {
    match id {
        30 => ("预期 SHA-256（可选）", ""),
        36 => ("路径", ""),
        37 | 60 => ("类型名", ""),
        40 => ("正则表达式", if mode == 2 { "替换为" } else { "" }),
        42 => ("查找", "替换为"),
        48 => (if mode == 0 { "结束日期" } else { "天数（可为负）" }, ""),
        49 if mode == 0 => ("起始行号", ""),
        52 if mode == 0 => ("抽取数量", ""),
        54 => (if mode == 0 { "目标宽度" } else { "目标高度" }, ""),
        59 => ("字符长度", ""),
        _ => ("", ""),
    }
}

fn initial(id: usize) -> (&'static str, &'static str) {
    match id {
        2 => ("", "0"),
        27 | 59 => ("5", if id == 59 { "16" } else { "" }),
        36 => ("", "$"),
        37 | 60 => ("", "Root"),
        49 | 52 => ("", "1"),
        54 => ("", "1920"),
        56 => ("05:00", ""),
        _ => ("", ""),
    }
}

/// 示例仅在明确点击后填入，不在窗口创建时查看剪贴板。
fn sample(id: usize, m: usize) -> (&'static str, &'static str, &'static str) {
    match id {
        12 if m==3=>(r#"{"hello":"文字"}"#,"",""),
        20 if m>=2=>("100\n2.5\n-8\n16\n0","", ""),
        13..=17 | 20 | 49 | 50 => ("上海\nClothesRack\n\n  日常工具  \nShanghai\n上海\n日常工具\nclothesrack","1",""),
        18 | 36 | 37 | 60 => (r#"{"project":"晾衣架","version":"3.2.0","offline":true,"tools":[{"name":"JSON","category":"开发","favorite":true},{"name":"二维码","category":"日常","favorite":false}],"count":2}"#,if id==36 {"$.tools[0].name"} else {"Root"},""),
        19 if m==2 => (r#"[{"城市":"上海","人数":8},{"城市":"杭州","人数":5}]"#,"",""),
        19 if m==4 => ("城市\t人数\n上海\t8\n杭州\t5","",""),
        19 => ("城市,人数,备注\n上海,8,\"研发,设计\"\n杭州,5,测试","",""),
        21 if m%2==1 => ("hello%20%E4%B8%96%E7%95%8C%21","",""),
        22 if m%2==1 => ("SGVsbG8sIOS4lueVjCE=","",""),
        24 if m>=3 => ("2026-07-15 10:30:00","",""),
        24 => (if m==2 {"1784111400000"} else {"1784111400"},"",""),
        25 => ("#226AD5","",""),
        26 => ("1.75 m","",""),
        27 => ("8","",""),
        28 => (["0xFF","1010","177","1024","FF"][m],"",""),
        29 => ("2.5 GiB","",""),
        38 => ("select city, count(*) as total from orders where status = 'paid' and amount > 0 group by city order by total desc;","",""),
        39 => (r#"<catalog><item id="1">截图</item><item id="2">贴图</item></catalog>"#,"",""),
        40 => ("上海 2026-06-01\n杭州 2026-07-12\n成都 2026-08-09",r"(\d{4})-(\d{2})-(\d{2})","$1/$2/$3"),
        41 => ("项目清单\n准备素材\n编辑截图\n校对\n导出 PNG\n发送预览","项目清单\n准备素材\n标注截图\n校对\n添加水印\n导出 PNG",""),
        42 => ("一楼 · 会议室 A\n二楼 · 会议室 B","会议室","讨论室"),
        43 => ("getUserName\nHTTPResponseCode\nimage_file_path\n新建 文档","",""),
        44 if m==1 => (r"\u4e16\u754c\ud83c\udf0d","",""),
        44 if m==3 => ("U+4E16 U+754C U+1F30D","",""),
        45 if m==1 => ("48 69 20 E4 B8 96 E7 95 8C","",""),
        46 if m==1 => (r#""Hello\n\"世界\"""#,"",""),
        47 => ("https://example.com:8443/search?q=%E8%A1%A3%E6%9E%B6&tag=rust&tag=win#top","",""),
        48 => ("2026-01-01",if m==0 {"2026-12-31"} else {"-7"},""),
        51 => ("演示用户 13800000000\n邮箱 demo@example.invalid","",""),
        52 => ("红豆\n青柠\n乌龙\n花生\n海盐\n椰子","2",""),
        53 => ("晾衣架 · 本机离线生成","",""),
        54 => ("1920 × 1080","1280",""),
        56 => ("05:00","",""),
        57 => ("1234567.89","",""),
        58 if m==1 => ("&lt;h1&gt;Hello &amp; 世界&lt;/h1&gt;","",""),
        59 => ("8","16",""),
        _ => ("Hello, 世界!","",""),
    }
}

impl App {
    /// 仅转发已有的截图、贴图与系统功能。文字和日期工具在大窗口内完成。
    pub(super) fn utility(&mut self, i: usize) -> io::Result<()> {
        records::log(&self.root, &format!("打开快捷工具 编号={i}"));
        let a = match i {
            0 => Act::Capture,
            1 => Act::Scroll,
            5 => return self.command(5),
            6 => Act::Pin,
            7 => Act::PinMenu,
            8 => return self.command(4),
            9 => Act::Delay,
            10 => return self.command(3),
            11 => return self.command(2),
            23 => Act::QuickText,
            32..=35 => {
                let file = ["calc.exe", "Magnify.exe", "notepad.exe", "charmap.exe"][i - 32];
                let mut dir = [0u16; 32768];
                let n = unsafe {
                    windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW(
                        dir.as_mut_ptr(),
                        dir.len() as u32,
                    )
                } as usize;
                if n == 0
                    || n >= dir.len()
                    || !shell(&format!(r"{}\{}", String::from_utf16_lossy(&dir[..n]), file), None)
                {
                    return Err(io::Error::other("无法打开该 Windows 组件"));
                }
                return Ok(());
            }
            _ => Act::None,
        };
        if a != Act::None {
            return self.action(a);
        }
        Ok(())
    }
}
// 独立普通窗口承载原生编辑框。窗口过程只管理绘制资源与系统消息，不直接借用 App。
const REDRAW: u32 = WM_APP + 101;
const EDITED: u32 = WM_APP + 102;
const CLOSE: u32 = WM_APP + 103;
const RUN: usize = 101;
const DONE: usize = 102;
const TICK: usize = 103;
const SEARCH_BOX: usize = 0;
const SOURCE: usize = 1;
const OTHER: usize = 2;
const OUTPUT: usize = 3;
const ARG: usize = 4;
const REPLACE: usize = 5;
const FIND: usize = 6;
const NUMBER: usize = 7;
const COUNT: usize = 8;
const SURFACE: *const u16 = w!("ClothesRack.Tools.Bitmap");
const DARK: *const u16 = w!("ClothesRack.Tools.Dark");
const WINDOW: *const u16 = w!("ClothesRack.Tools.Native");
const WM_PRINTCLIENT_LOCAL: u32 = 0x0318;
const EM_SEL: u32 = 0xb1;
const EM_LIMIT: u32 = 0xc5;
const EM_CUE: u32 = 0x1501;

unsafe extern "system" fn procedure(h: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT | WM_PRINTCLIENT_LOCAL => {
            let mut paint: PAINTSTRUCT = zeroed();
            let dc = if msg == WM_PAINT { BeginPaint(h, &mut paint) } else { wp as HDC };
            let mut r = zeroed();
            GetClientRect(h, &mut r);
            let src = GetPropW(h, SURFACE);
            if !src.is_null() {
                BitBlt(dc, 0, 0, r.right, r.bottom, src, 0, 0, SRCCOPY);
            }
            if msg == WM_PAINT {
                EndPaint(h, &paint);
            }
            0
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => {
            let dark = !GetPropW(h, DARK).is_null();
            let dc = wp as HDC;
            let bg = if dark { 0x32251a } else { 0xffffff };
            SetTextColor(dc, if dark { 0xfaf1ea } else { 0x45301b });
            SetBkColor(dc, bg);
            SetDCBrushColor(dc, bg);
            GetStockObject(DC_BRUSH) as isize
        }
        WM_COMMAND if wp >> 16 == EN_CHANGE as usize => {
            PostMessageW(h, EDITED, wp & 0xffff, 0);
            0
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => {
            PostMessageW(h, CANCEL_DRAG, 0, 0);
            0
        }
        WM_CLOSE => {
            PostMessageW(h, CLOSE, 0, 0);
            0
        }
        WM_SIZE | WM_THEMECHANGED | WM_SETTINGCHANGE => {
            PostMessageW(h, REDRAW, 0, 0);
            0
        }
        WM_GETMINMAXINFO => {
            let min = &mut *(lp as *mut MINMAXINFO);
            let dpi = GetDpiForWindow(h).max(96) as i32;
            let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..zeroed() };
            if GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut info) != 0 {
                min.ptMinTrackSize = POINT {
                    x: (836 * dpi / 96).min(info.rcWork.right - info.rcWork.left),
                    y: (558 * dpi / 96).min(info.rcWork.bottom - info.rcWork.top),
                };
            }
            0
        }
        WM_DPICHANGED => {
            let r = &*(lp as *const RECT);
            SetWindowPos(
                h,
                null_mut(),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            PostMessageW(h, REDRAW, 0, 0);
            0
        }
        WM_DROPFILES => {
            PostMessageW(h, DROP, wp, lp);
            0
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Action {
    #[default]
    None,
    Group(usize),
    Tool(usize),
    Star(usize),
    Back,
    Collapse,
    More(bool),
    Mode(usize),
    Paste,
    Open,
    Sample,
    Clear,
    Run,
    Cancel,
    Copy,
    Save,
    Use,
    SendTo,
    Swap,
    Find,
    Next,
    Prev,
    Zoom(i32),
    Restore,
    Reset,
    Lap,
    Preset(usize),
    CopyPart(usize),
    ChooseColor,
    Split,
    KeepNote(bool),
    Batch,
    Document(usize),
    NewDocument,
    CloseDocument,
    OpenOther,
    FocusError,
    ClearSearch,
}
#[derive(Default)]
struct Draft {
    // 仅在本次工具箱会话保存，退出时整体释放。
    fields: [String; 3],
    mode: usize,
    result: String,
    status: String,
    invalid: bool,
    dirty: bool,
    restore: Option<([String; 3], usize)>,
}
struct Job {
    worker: std::thread::JoinHandle<io::Result<convert::Output>>,
    stop: Arc<AtomicUsize>,
    tag: u64,
}
#[derive(Default)]
struct Clock {
    start: Option<Instant>,
    elapsed: Duration,
    limit: Duration,
    laps: Vec<String>,
    ended: bool,
}
impl Clock {
    fn duration(&self) -> Duration {
        self.elapsed + self.start.map_or(Duration::ZERO, |s| s.elapsed())
    }
    fn display(&self) -> String {
        let t = if self.limit.is_zero() { self.duration() } else { self.limit.saturating_sub(self.duration()) };
        let seconds = if self.limit.is_zero() { t.as_secs() } else { t.as_millis().div_ceil(1000) as u64 };
        let mut s = format!("{:02}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60);
        if self.limit.is_zero() {
            s.push_str(&format!(".{:02}", t.subsec_millis() / 10))
        }
        s
    }
}
fn clock_input(s: &str) -> io::Result<Duration> {
    let parts = s
        .trim()
        .split([':', '：'])
        .map(str::parse::<u64>)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| io::Error::other("请输入秒数、分:秒或时:分:秒"))?;
    let secs = match parts.as_slice() {
        [s] => *s,
        [m, s] if *m <= 1440 && *s < 60 => m * 60 + s,
        [h, m, s] if *h <= 24 && *m < 60 && *s < 60 => h * 3600 + m * 60 + s,
        _ => 0,
    };
    if !(1..=86400).contains(&secs) {
        return Err(io::Error::other("倒计时范围为 1 秒到 24 小时"));
    }
    Ok(Duration::from_secs(secs))
}

pub(super) struct Toolbox {
    h: HWND,
    rich: HMODULE,
    edit: [HWND; COUNT],
    fonts: [HFONT; 2],
    font_size: (i32, i32),
    frame: Option<Canvas>,
    ratio: f32,
    dark: bool,
    group: usize,
    query: String,
    list: Vec<usize>,
    favorites: Vec<usize>,
    recent: Vec<usize>,
    offset: usize,
    per_page: usize,
    selected: Option<usize>,
    collapsed: bool,
    zoom: i32,
    split: i32,
    split_area: Area,
    hits: Vec<(Area, Action)>,
    hot: Action,
    down: Action,
    draft: Draft,
    drafts: HashMap<usize, Draft>,
    /// 多份 JSON 共享一对编辑控件，当前文档放在 draft，切换时交换所有权。
    docs: Vec<Draft>,
    doc: usize,
    image: Option<Canvas>,
    color: Option<u32>,
    preview: convert::Grid,
    job: Option<Job>,
    tag: u64,
    pending: bool,
    find: bool,
    find_pos: usize,
    find_query: String,
    clocks: [Clock; 2],
    clipboard_seq: u32,
    lang: bool,
    // 用于提示搜索键盘选中的第一项，不触发工具。
    choice: usize,
}

impl Drop for Toolbox {
    fn drop(&mut self) {
        self.cancel();
        if let Some(job) = self.job.take() {
            let _ = job.worker.join();
        }
        unsafe {
            RemovePropW(self.h, SURFACE);
            RemovePropW(self.h, DARK);
            DestroyWindow(self.h);
            if !self.rich.is_null() {
                FreeLibrary(self.rich);
            }
            for font in self.fonts {
                if !font.is_null() {
                    DeleteObject(font);
                }
            }
        }
    }
}

fn local<'a>(cn: &'a str, en: &'a str) -> &'a str {
    if lang::english() {
        en
    } else {
        cn
    }
}
fn shortcut(id: usize) -> bool {
    matches!(id,0|1|5..=11|23|32..=35)
}
fn from_file(id: usize) -> bool {
    matches!(id, 2..=4 | 30)
}
fn can_reuse(id: usize) -> bool {
    matches!(id,12..=16|18..=22|38|39|40|42..=46|49|51|58)
}
fn manual(id: usize) -> bool {
    matches!(id, 2..=4 | 27 | 30 | 52 | 53 | 55 | 56 | 59)
}

fn get_text(h: HWND) -> String {
    unsafe {
        let mut data = vec![0u16; GetWindowTextLengthW(h).max(0) as usize + 1];
        let len = GetWindowTextW(h, data.as_mut_ptr(), data.len() as i32);
        String::from_utf16_lossy(&data[..len.max(0) as usize]).replace("\r\n", "\n").replace('\r', "\n")
    }
}
fn set_text(h: HWND, text: &str) {
    let text = text.replace("\r\n", "\n").replace('\n', "\r\n");
    unsafe {
        SetWindowTextW(h, wide(&text).as_ptr());
    }
}

impl Toolbox {
    fn new(icon: HICON, s: &State) -> io::Result<Self> {
        let (work, dpi) = monitor(true);
        let width = (work.w * 9 / 10).max((850. * dpi) as i32).min(work.w);
        let height = (work.h * 9 / 10).max((600. * dpi) as i32).min(work.h);
        unsafe {
            let instance = GetModuleHandleW(null());
            let app_icon = LoadIconW(instance, 1 as _);
            let class = WNDCLASSW {
                style: CS_DBLCLKS,
                lpfnWndProc: Some(procedure),
                hInstance: instance,
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                hIcon: if app_icon.is_null() { icon } else { app_icon },
                lpszClassName: WINDOW,
                ..zeroed()
            };
            if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return Err(io::Error::last_os_error());
            }
            let h = CreateWindowExW(
                WS_EX_APPWINDOW | WS_EX_ACCEPTFILES,
                WINDOW,
                wide(local("工具箱  ·  晾衣架", "Tools  ·  ClothesRack")).as_ptr(),
                WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                work.x + (work.w - width) / 2,
                work.y + (work.h - height) / 2,
                width,
                height,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            if h.is_null() {
                return Err(io::Error::last_os_error());
            }
            let mut this = Self {
                h,
                rich: LoadLibraryExW(w!("Msftedit.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32),
                edit: [null_mut(); COUNT],
                fonts: [null_mut(); 2],
                font_size: (0, 0),
                frame: None,
                ratio: dpi,
                dark: dark_mode(s.appearance),
                group: 0,
                query: String::new(),
                list: vec![],
                favorites: s.favorite_tools.clone(),
                recent: vec![],
                offset: 0,
                per_page: 1,
                selected: None,
                collapsed: false,
                zoom: 16,
                split: 0,
                split_area: Area::default(),
                hits: vec![],
                hot: Action::None,
                down: Action::None,
                draft: Default::default(),
                drafts: Default::default(),
                docs: vec![Draft::default()],
                doc: 0,
                image: None,
                color: None,
                preview: Default::default(),
                job: None,
                tag: 0,
                pending: false,
                find: false,
                find_pos: 0,
                find_query: String::new(),
                clocks: Default::default(),
                clipboard_seq: 0,
                lang: lang::english(),
                choice: 0,
            };
            for i in 0..COUNT {
                let multi = matches!(i, SOURCE | OTHER | OUTPUT);
                let style = if multi {
                    WS_VSCROLL | (ES_MULTILINE | ES_WANTRETURN | ES_AUTOVSCROLL | ES_NOHIDESEL) as u32
                } else {
                    ES_AUTOHSCROLL as u32
                };
                let style = style | WS_CHILD | WS_TABSTOP | if i == OUTPUT { ES_READONLY as u32 } else { 0 };
                let rich = i == OUTPUT && !this.rich.is_null();
                let ctrl = CreateWindowExW(
                    0,
                    if rich { w!("RICHEDIT50W") } else { w!("EDIT") },
                    null(),
                    style,
                    0,
                    0,
                    1,
                    1,
                    h,
                    (i + 1) as HMENU,
                    instance,
                    null(),
                );
                if ctrl.is_null() {
                    return Err(io::Error::last_os_error());
                }
                this.edit[i] = ctrl;
                if !rich {
                    SendMessageW(ctrl, 0xd3, 3, 0);
                }
                if rich {
                    SendMessageW(ctrl, WM_USER + 53, 0, 8_000_000);
                    SendMessageW(ctrl, WM_USER + 82, 0, 0);
                }
                SendMessageW(
                    ctrl,
                    EM_LIMIT,
                    match i {
                        SEARCH_BOX | FIND => 160,
                        OUTPUT => 8_000_000,
                        SOURCE | OTHER => 2_000_000,
                        _ => 65536,
                    },
                    0,
                );
            }
            this.labels();
            this.filter();
            ShowWindow(h, SW_MAXIMIZE);
            this.render()?;
            SetForegroundWindow(h);
            SetFocus(this.edit[SEARCH_BOX]);
            Ok(this)
        }
    }
    fn labels(&self) {
        unsafe {
            // 侧栏最窄时还要保留 Ctrl+K，搜索提示只用短标题。
            for (i, t) in [(SEARCH_BOX, "搜索工具"), (FIND, "查找结果")] {
                SendMessageW(self.edit[i], EM_CUE, 1, wide(&lang::label(t)).as_ptr() as isize);
            }
        }
    }
    pub(super) fn has_input(&self) -> bool {
        self.busy()
            || self.draft.dirty
            || self.drafts.values().chain(self.docs.iter()).any(|d| d.dirty)
            || self.clocks.iter().any(|c| c.start.is_some())
    }
    pub(super) fn hide_for_presentation(&self) {
        hide(self.h);
        self.arm_clock()
    }
    pub(super) fn sync_preferences(&mut self, s: &State) -> io::Result<()> {
        let dark = dark_mode(s.appearance);
        if self.dark != dark || self.favorites != s.favorite_tools || self.lang != lang::english() {
            self.lang = lang::english();
            self.labels();
            unsafe {
                SetWindowTextW(self.h, wide(local("工具箱  ·  晾衣架", "Tools  ·  ClothesRack")).as_ptr());
            }
            self.dark = dark;
            self.favorites.clone_from(&s.favorite_tools);
            self.filter();
            self.render()?;
            self.show_output();
            unsafe {
                for &edit in &self.edit {
                    InvalidateRect(edit, null(), 1);
                }
            }
        }
        Ok(())
    }
    pub(super) fn owns(&self, h: HWND) -> bool {
        !h.is_null() && (h == self.h || self.edit.contains(&h))
    }
    fn timer(&self, id: usize, ms: u32) {
        unsafe {
            if ms == 0 {
                KillTimer(self.h, id);
            } else {
                SetTimer(self.h, id, ms, None);
            }
        }
    }
    fn busy(&self) -> bool {
        self.job.as_ref().is_some_and(|j| j.tag == self.tag) || self.pending
    }
    fn cancel(&mut self) {
        self.timer(RUN, 0);
        self.tag = self.tag.wrapping_add(1);
        self.pending = false;
        if let Some(job) = &self.job {
            job.stop.store(usize::MAX, Ordering::Relaxed)
        }
    }
    fn filter(&mut self) {
        self.offset = 0;
        self.choice = 0;
        let q = self.query.trim().to_lowercase();
        self.list = if !q.is_empty() {
            CARDS
                .iter()
                .enumerate()
                .filter_map(|(i, &(group, _, title, note, keys))| {
                    let search = format!(
                        "{title} {note} {keys} {} {} {} {}",
                        lang::en(title),
                        lang::en(note),
                        GROUPS[group],
                        lang::en(GROUPS[group])
                    )
                    .to_lowercase();
                    q.split_whitespace().all(|s| search.contains(s)).then_some(i)
                })
                .collect()
        } else if self.group == 0 {
            let mut items = vec![];
            for &id in self.favorites.iter().chain(&self.recent).chain(&PICKS) {
                if !items.contains(&id) {
                    items.push(id)
                }
            }
            items.truncate(12);
            items
        } else if self.group == 1 {
            self.favorites.clone()
        } else {
            CARDS.iter().enumerate().filter(|(_, t)| t.0 == self.group).map(|(i, _)| i).collect()
        }
    }
    fn mark(&mut self, id: usize) {
        self.recent.retain(|&v| v != id);
        self.recent.insert(0, id);
        self.recent.truncate(12);
    }
    /// 只在会话内保留未完成的输入。关闭窗口后，草稿、选中内容和文件路径一并释放。
    fn select(&mut self, id: Option<usize>) {
        if self.selected == id {
            return;
        }
        self.cancel();
        if let Some(old) = self.selected {
            let mut draft = std::mem::take(&mut self.draft);
            // 随机生成、抽签和用户选择的文件结果不能在切回时悄悄重算。
            if !matches!(old, 3 | 4 | 27 | 30 | 52 | 59) {
                draft.result = String::new();
                draft.invalid = false;
                draft.status.clear();
            }
            self.drafts.insert(old, draft);
        }
        self.split = 0;
        self.selected = id;
        self.find = false;
        self.down = Action::None;
        self.find_pos = 0;
        self.hot = Action::None;
        self.image = None;
        self.color = None;
        self.preview = Default::default();
        self.offset = 0;
        if let Some(index) = id.and_then(|id| self.list.iter().position(|v| *v == id)) {
            let visible =
                self.frame.as_ref().map_or(8, |f| ((f.h as f32 / self.ratio) as i32 - 206).max(38) as usize / 38);
            self.offset = (index + 1).saturating_sub(visible);
        }
        unsafe {
            SendMessageW(self.edit[NUMBER], 0xcf, 0, 0);
        }
        if let Some(id) = id {
            self.mark(id);
            let fresh = !self.drafts.contains_key(&id);
            self.draft = self.drafts.remove(&id).unwrap_or_else(|| {
                let (v, a) = initial(id);
                Draft {
                    fields: [if id == 24 { now().to_string() } else { v.into() }, a.into(), String::new()],
                    ..Default::default()
                }
            });
            if id == 2 && fresh {
                self.draft.fields[2] = "90".into()
            }
            if id == 12 && fresh {
                // 只有点进“编辑剪贴板”才取文字。再次切回保留草稿，手动粘贴可刷新。
                self.clipboard_seq = unsafe { GetClipboardSequenceNumber() };
                if let Some(text) = plain_text() {
                    if text.len() <= 1_000_000 {
                        self.draft.fields[0] = text.replace("\r\n", "\n").replace('\r', "\n")
                    } else {
                        self.info("剪贴板文字超过 1 MB", true)
                    }
                } else {
                    self.info("剪贴板中没有可用文字", false)
                }
            }
            if id == 55 || id == 56 {
                self.draft.result = self.clocks[id - 55].laps.join("\n")
            }
            self.write_fields();
            let length = self.draft.fields[0].len() + self.draft.fields[1].len();
            if (!manual(id) || id == 53 && !fresh) && !self.draft.fields[0].is_empty() && length <= 100000 {
                self.schedule()
            } else if length > 100000 && !manual(id) {
                self.info("大文本请点击运行或按 Ctrl+Enter", false)
            }
        } else {
            if self.group == 0 {
                self.filter()
            }
            self.collapsed = false;
            self.write_fields()
        }
        set_text(self.edit[FIND], "");
    }
    fn write_fields(&self) {
        let [v, a, b] = &self.draft.fields;
        let single = self.selected.is_some_and(|id| !presets(id).is_empty() || id == 56);
        for (i, t) in [
            (SOURCE, if single || self.selected.is_some_and(from_file) { "" } else { v.as_str() }),
            (NUMBER, if single { v } else { "" }),
            (OTHER, if self.selected == Some(41) { a } else { "" }),
            (ARG, if self.selected == Some(41) { "" } else { a }),
            (REPLACE, b),
        ] {
            set_text(self.edit[i], t);
        }
        self.show_output();
    }
    fn info(&mut self, text: &str, invalid: bool) {
        self.draft.status = text.to_owned();
        self.draft.invalid = invalid;
    }
    fn changed(&mut self) {
        self.cancel();
        self.draft.result.clear();
        self.image = None;
        self.color = None;
        self.preview = Default::default();
        self.info("", false);
        self.find_pos = 0;
        if unsafe { GetWindowTextLengthW(self.edit[OUTPUT]) } != 0 {
            set_text(self.edit[OUTPUT], "");
        }
        if let Some(id) = self.selected {
            let v = &self.draft.fields[0];
            if id == 2 && !v.is_empty() {
                self.pending = true;
                self.timer(RUN, 450);
            } else if !manual(id)
                && (!v.is_empty() || id == 41 && !self.draft.fields[1].is_empty())
                && (options(id, self.draft.mode).0.is_empty() || !self.draft.fields[1].is_empty())
                && v.len() + self.draft.fields[1].len() <= 100000
            {
                self.schedule();
            } else if !manual(id) && v.len() + self.draft.fields[1].len() > 100000 {
                self.info("大文本请点击运行或按 Ctrl+Enter", false)
            }
        }
    }
    fn schedule(&mut self) {
        self.pending = true;
        self.timer(RUN, 320);
    }
    fn edited(&mut self, index: usize) -> bool {
        if index >= COUNT || index == OUTPUT {
            return false;
        }
        let value = get_text(self.edit[index]);
        if index == SEARCH_BOX {
            if self.query == value {
                return false;
            }
            self.query = value;
            self.filter();
            return true;
        }
        if index == FIND {
            // 点击箭头和按 Enter 也会同步当前编辑框，只有检索词真正变化时才回到起点。
            if self.find_query != value {
                self.find_query = value;
                self.find_pos = 0;
            }
            return false;
        }
        let Some(id) = self.selected else { return false };
        let i = match index {
            SOURCE if !from_file(id) && presets(id).is_empty() && id != 56 => 0,
            NUMBER if !presets(id).is_empty() || id == 56 => 0,
            OTHER if id == 41 => 1,
            ARG if id != 41 => 1,
            REPLACE => 2,
            _ => return false,
        };
        if self.draft.fields[i] == value.as_str() {
            return false;
        }
        self.draft.fields[i] = value;
        self.draft.dirty = true;
        self.changed();
        true
    }
    fn start(&mut self) -> io::Result<()> {
        self.timer(RUN, 0);
        let Some(id) = self.selected else { return Ok(()) };
        if self.job.is_some() {
            self.pending = true;
            return Ok(());
        }
        self.pending = false;
        if from_file(id) && self.draft.fields[0].is_empty() {
            self.info("请先选择文件", true);
            return Ok(());
        }
        let [v, a, b] = self.draft.fields.clone();
        let mode = self.draft.mode;
        let stop = Arc::new(AtomicUsize::new(0));
        let cancel = stop.clone();
        let worker = std::thread::Builder::new()
            .name("local-tools".into())
            .spawn(move || convert::process(id, mode, &v, &a, &b, &cancel))?;
        self.job = Some(Job { worker, stop, tag: self.tag });
        self.timer(DONE, 40);
        self.info("", false);
        Ok(())
    }
    fn finish(&mut self) -> io::Result<bool> {
        if !self.job.as_ref().is_some_and(|job| job.worker.is_finished()) {
            return Ok(false);
        }
        self.timer(DONE, 0);
        let job = self.job.take().unwrap();
        let data = job.worker.join().map_err(|_| io::Error::other("处理线程异常退出"))?;
        if job.tag == self.tag {
            self.draft.result.clear();
            self.image = None;
            self.color = None;
            self.preview = Default::default();
            match data {
                Ok(output) => {
                    self.draft.result = output.text.replace("\r\n", "\n");
                    self.color = output.color;
                    self.preview = output.preview;
                    if let Some((w, h, pixels)) = output.image {
                        let mut canvas = Canvas::new(w, h)?;
                        canvas.data().copy_from_slice(&pixels);
                        self.image = Some(canvas)
                    }
                    self.info(if self.draft.result.is_empty() { "处理完成，结果为空" } else { "处理完成" }, false);
                }
                Err(e) => self.info(&e.to_string(), true),
            }
            self.show_output();
            self.find_pos = 0;
        }
        if self.pending {
            self.start()?
        }
        Ok(true)
    }

    fn render(&mut self) -> io::Result<()> {
        if unsafe { IsIconic(self.h) } != 0 {
            return Ok(());
        }
        let mut bounds: RECT = unsafe { zeroed() };
        if unsafe { GetClientRect(self.h, &mut bounds) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let (pw, ph) = (bounds.right, bounds.bottom);
        if pw < 10 || ph < 10 {
            return Ok(());
        }
        let dpi = unsafe { GetDpiForWindow(self.h) }.max(96) as f32 / 96.;
        let k = dpi.min(pw as f32 / 930.).min(ph as f32 / 540.);
        let (w, h) = ((pw as f32 / k) as i32, (ph as f32 / k) as i32);
        self.ratio = k;
        let mut canvas = match self.frame.take() {
            Some(c) if (c.w, c.h) == (pw, ph) => c,
            old => {
                unsafe {
                    RemovePropW(self.h, SURFACE);
                }
                drop(old);
                Canvas::new(pw, ph)?
            }
        };
        let c = &mut canvas;
        c.dark = self.dark;
        c.scale(k);
        c.clear(if self.dark { 0xff111b29 } else { 0xfff4f7fb });
        self.hits.clear();
        let mut positions = [Area::default(); COUNT];
        let side = if self.collapsed { 0 } else { (w / 6).clamp(182, 235) };
        if side > 0 {
            self.side(c, side, h, &mut positions)
        }
        let margin = if w > 1200 { 28 } else { 18 };
        let body = rect(side + margin, 0, w - side - margin * 2, h);
        if let Some(id) = self.selected {
            self.work(c, id, body, &mut positions)
        } else {
            self.directory(c, body)
        }
        unsafe {
            if self.dark {
                SetPropW(self.h, DARK, 1usize as HANDLE);
            } else {
                RemovePropW(self.h, DARK);
            }
            SetPropW(self.h, SURFACE, c.screen_dc());
            self.frame = Some(canvas);
            let font_size = ((14. * k).round() as i32, (self.zoom as f32 * k).round() as i32);
            let size_changed = self.font_size != font_size;
            let old = self.fonts;
            if size_changed {
                self.font_size = font_size;
                self.fonts = [
                    CreateFontW(-font_size.0, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, w!("Microsoft YaHei UI")),
                    CreateFontW(-font_size.1, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, w!("Consolas")),
                ];
            }
            let px = |n: i32| (n as f32 * k).round() as i32;
            for (i, r) in positions.into_iter().enumerate() {
                let e = self.edit[i];
                if size_changed {
                    SendMessageW(
                        e,
                        WM_SETFONT,
                        self.fonts[usize::from(matches!(i, SOURCE | OTHER | OUTPUT))] as usize,
                        1,
                    );
                }
                let visible = GetWindowLongPtrW(e, GWL_STYLE) as u32 & WS_VISIBLE != 0;
                if r.w <= 0 || r.h <= 0 {
                    if visible {
                        ShowWindow(e, SW_HIDE);
                    }
                    continue;
                }
                let mut origin = POINT { x: 0, y: 0 };
                ClientToScreen(self.h, &mut origin);
                let next = rect(px(r.x), px(r.y), px(r.w), px(r.h));
                if !visible || pos(e) != next.shifted(origin.x, origin.y) {
                    SetWindowPos(
                        e,
                        null_mut(),
                        next.x,
                        next.y,
                        next.w,
                        next.h,
                        SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
            }
            if size_changed && !self.draft.result.is_empty() {
                self.show_output();
            }
            if size_changed {
                for font in old {
                    if !font.is_null() {
                        DeleteObject(font);
                    }
                }
            }
            InvalidateRect(self.h, null(), 0);
            UpdateWindow(self.h);
        }
        Ok(())
    }

    fn button(&mut self, c: &mut Canvas, r: Area, label: &str, a: Action, primary: bool) {
        let hot = self.hot == a;
        c.rounded(
            r,
            8,
            if primary {
                if hot {
                    0xff1356c1
                } else {
                    0xff2165db
                }
            } else if hot {
                PALE
            } else {
                HAIR
            },
        );
        if !primary {
            c.rounded(r.inset(1), 7, if hot { PALE } else { WHITE })
        }
        c.text(
            label,
            r.inset(2),
            13,
            if primary {
                WHITE
            } else if hot {
                BLUE
            } else {
                INK
            },
            primary || hot,
            true,
        );
        self.hits.push((r, a));
    }
    fn link(&mut self, c: &mut Canvas, r: Area, label: &str, a: Action) {
        if self.hot == a {
            c.rounded(r, 7, PALE)
        }
        c.text(label, r, 13, if self.hot == a { BLUE } else { MUTED }, false, true);
        self.hits.push((r, a));
    }
    fn star(&mut self, c: &mut Canvas, x: i32, y: i32, id: usize) {
        let a = Action::Star(id);
        let r = rect(x - 15, y - 15, 30, 30);
        let marked = self.favorites.contains(&id);
        if self.hot == a {
            c.rounded(r, 9, if self.dark { 0xff443828 } else { 0xfffff4db })
        }
        let points: Vec<_> = (0..=10)
            .map(|i| {
                let (sn, cs) = (i as f32 * std::f32::consts::TAU / 10.).sin_cos();
                let radius = if i % 2 == 0 { 9.5 } else { 4.9 };
                (x + (sn * radius).round() as i32, y - (cs * radius).round() as i32)
            })
            .collect();
        if marked {
            let path: Vec<_> = points
                .iter()
                .map(|&(x, y)| windows_sys::Win32::Graphics::GdiPlus::PointF { X: x as f32, Y: y as f32 })
                .collect();
            c.polygon(&path, 0xffffb736)
        }
        c.stroke(
            &points,
            1.35,
            if marked || self.hot == a {
                0xffe29b16
            } else if self.dark {
                0xff90a7bf
            } else {
                0xff9daec2
            },
        );
        self.hits.push((r, a));
    }
    fn side(&mut self, c: &mut Canvas, w: i32, h: i32, fields: &mut [Area; COUNT]) {
        c.fill(rect(0, 0, w, h + 1), WHITE);
        c.fill(rect(w - 1, 0, 1, h + 1), HAIR);
        let brand = rect(17, 15, w - 33, 42);
        if self.hot == Action::Back {
            c.rounded(brand, 9, PALE)
        }
        c.rounded(rect(20, 19, 35, 35), 10, 0xff2467da);
        c.stroke(&[(33, 32), (33, 28), (42, 28), (42, 32)], 1.8, 0xfffefefe);
        c.rounded(rect(27, 31, 21, 15), 3, 0xfffefefe);
        c.fill(rect(27, 37, 21, 2), 0xff2467da);
        c.rounded(rect(35, 36, 5, 5), 2, 0xff2467da);
        c.text("工具箱", rect(66, 14, w - 83, 43), 20, INK, true, false);
        self.hits.push((brand, Action::Back));
        fields[SEARCH_BOX] = rect(41, 78, w - 86, 24);
        c.rounded(
            rect(14, 70, w - 29, 39),
            9,
            if unsafe { GetFocus() } == self.edit[SEARCH_BOX] { BLUE } else { HAIR },
        );
        c.rounded(rect(15, 71, w - 31, 37), 8, WHITE);
        c.outline(rect(24, 83, 10, 10), true, 1.6, MUTED);
        c.stroke(&[(33, 92), (37, 96)], 1.6, MUTED);
        if !self.query.is_empty() {
            self.link(c, rect(w - 43, 75, 25, 28), "×", Action::ClearSearch);
        } else {
            c.literal("Ctrl+K", rect(w - 65, 75, 47, 28), 11, MUTED, false, true);
            fields[SEARCH_BOX].w -= 22;
        }
        if self.selected.is_none() {
            let pitch = ((h - 185) / 8).clamp(39, 49);
            for (g, title) in GROUPS.iter().enumerate() {
                let top = 124 + g as i32 * pitch + if g >= 2 { 28 } else { 0 };
                let r = rect(12, top, w - 25, pitch - 4);
                if g == 2 {
                    c.fill(rect(22, top - 15, w - 44, 1), HAIR)
                }
                let active = g == self.group && self.query.is_empty();
                let a = Action::Group(g);
                if active || self.hot == a {
                    c.rounded(r, 9, if active { PALE } else { 0xfff3f7fb })
                }
                let color = if active { BLUE } else { INK };
                let (x, y) = (r.x + 15, r.y + r.h / 2 - 9);
                group_icon(
                    c,
                    g,
                    x,
                    y,
                    if active {
                        if self.dark {
                            0xff88c4ff
                        } else {
                            BLUE
                        }
                    } else {
                        MUTED
                    },
                );
                c.text(title, rect(x + 29, top, r.w - 74, r.h), 14, color, active, false);
                let count = match g {
                    0 => 12,
                    1 => self.favorites.len(),
                    _ => CARDS.iter().filter(|t| t.0 == g).count(),
                };
                c.text(
                    &count.to_string(),
                    rect(w - 50, top, 31, r.h),
                    12,
                    if active { BLUE } else { MUTED },
                    false,
                    true,
                );
                self.hits.push((r, a));
            }
        } else {
            self.link(c, rect(13, 120, w - 26, 32), local("‹  全部分类", "‹  Categories"), Action::Back);
            let pitch = 38;
            self.per_page = ((h - 206) / pitch).max(1) as usize;
            self.offset = self.offset.min(self.list.len().saturating_sub(self.per_page));
            if self.list.is_empty() {
                c.text("没有匹配项", rect(14, 160, w - 28, 44), 14, MUTED, false, true)
            }
            for (j, &id) in self.list.iter().skip(self.offset).take(self.per_page).enumerate() {
                let r = rect(11, 157 + j as i32 * pitch, w - 23, 35);
                let selected = self.selected == Some(id);
                let (g, glyph, title, ..) = CARDS[id];
                let a = Action::Tool(id);
                let key_choice = !self.query.is_empty()
                    && j + self.offset == self.choice
                    && unsafe { GetFocus() == self.edit[SEARCH_BOX] };
                if selected || self.hot == a || key_choice {
                    c.rounded(r, 8, if selected || key_choice { PALE } else { 0xfff3f7fb })
                }
                let (accent, _) = palette(g, self.dark);
                c.literal(
                    glyph,
                    rect(r.x + 3, r.y, 35, r.h),
                    if glyph.len() > 2 { 12 } else { 15 },
                    accent,
                    true,
                    true,
                );
                c.text(
                    title,
                    rect(r.x + 42, r.y, r.w - 45, r.h),
                    13,
                    if selected { BLUE } else { INK },
                    selected,
                    false,
                );
                self.hits.push((r, a))
            }
            if self.list.len() > self.per_page {
                c.text(
                    &format!(
                        "{}–{} / {}",
                        self.offset + 1,
                        (self.offset + self.per_page).min(self.list.len()),
                        self.list.len()
                    ),
                    rect(15, h - 42, w - 95, 31),
                    12,
                    MUTED,
                    false,
                    true,
                );
                self.link(c, rect(w - 82, h - 42, 32, 31), "↑", Action::More(false));
                self.link(c, rect(w - 48, h - 42, 32, 31), "↓", Action::More(true));
            }
        }
        if self.selected.is_none() || self.list.len() <= self.per_page {
            c.rounded(rect(23, h - 31, 8, 8), 4, 0xff1abc99);
            c.text("本机处理", rect(39, h - 42, w - 45, 30), 12, MUTED, false, false);
        }
    }

    fn directory(&mut self, c: &mut Canvas, r: Area) {
        let (x, w, h) = (r.x, r.w, r.h);
        let title = if self.query.is_empty() { GROUPS[self.group] } else { "搜索结果" };
        c.text(title, rect(x, 14, w - 212, 40), 24, INK, true, false);
        let help = if self.query.is_empty() {
            local("点击星标收藏，右键挂架工具箱可以直接打开。", "Star tools for quick access from the rack.")
        } else {
            local("↑ ↓ 选择工具，Enter 打开，Esc 清空搜索。", "Use arrows to select, Enter to open, Esc to clear.")
        };
        c.literal(help, rect(x, 53, w - 200, 25), 13, MUTED, false, false);
        c.text(
            &format!("{}  /  {}", self.list.len(), CARDS.len()),
            rect(x + w - 144, 25, 129, 30),
            14,
            MUTED,
            true,
            true,
        );
        if self.list.is_empty() {
            c.text(
                if self.query.is_empty() { "还没有收藏的工具" } else { "没有匹配项" },
                rect(x, h / 2 - 55, w, 52),
                21,
                INK,
                true,
                true,
            );
            self.button(c, rect(x + w / 2 - 80, h / 2 + 8, 160, 37), "常用工具", Action::Group(0), true);
            return;
        }
        let cols = (w / 230).clamp(3, 6);
        let gap = 14;
        let card_w = (w + gap) / cols - gap;
        let rows = ((h - 122) / 121).clamp(3, 7);
        self.per_page = (cols * rows) as usize;
        self.offset = self.offset.min(self.list.len().saturating_sub(1) / self.per_page * self.per_page);
        let actual = self.list.len().min(self.per_page).div_ceil(cols as usize).max(1) as i32;
        let pitch = ((h - 105 - if self.list.len() > self.per_page { 44 } else { 0 }) / actual).clamp(108, 195);
        for j in 0..self.per_page.min(self.list.len().saturating_sub(self.offset)) {
            let id = self.list[self.offset + j];
            let (group, icon, label, hint, _) = CARDS[id];
            let (fg, paper) = palette(group, self.dark);
            let a = Action::Tool(id);
            let hot = self.hot == a
                || self.hot == Action::Star(id)
                || !self.query.is_empty()
                    && self.choice == j + self.offset
                    && unsafe { GetFocus() == self.edit[SEARCH_BOX] };
            let box_ = rect(x + j as i32 % cols * (card_w + gap), 95 + j as i32 / cols * pitch, card_w, pitch - gap);
            let (u, v) = (box_.x, box_.y);
            c.rounded(box_.shifted(0, 2), 14, if self.dark { 0xff122132 } else { 0xffe9eff6 });
            c.rounded(box_, 14, if hot { BLUE } else { HAIR });
            c.rounded(box_.inset(if hot { 2 } else { 1 }), 13, WHITE);
            let top = v + ((box_.h - 88) / 5).clamp(7, 16);
            c.rounded(rect(u + 16, top + 3, 39, 39), 11, paper);
            c.literal(icon, rect(u + 16, top + 2, 39, 39), if icon.len() >= 3 { 15 } else { 18 }, fg, true, true);
            c.text(label, rect(u + 66, top, card_w - 104, 44), 16, INK, true, false);
            let message = lang::label(hint);
            let mut split = message.len();
            let mut px = 0;
            for (idx, ch) in message.char_indices() {
                px += if ch.is_ascii() {
                    if ch.is_ascii_uppercase() {
                        10
                    } else {
                        7
                    }
                } else {
                    14
                };
                if px > card_w - 39 {
                    split = idx;
                    break;
                }
            }
            if split < message.len() && message.as_bytes()[split].is_ascii_alphanumeric() {
                let p = message[..split]
                    .trim_end_matches(|ch: char| ch.is_ascii_alphanumeric() || "-_.".contains(ch))
                    .len();
                if p > split / 2 {
                    split = p
                }
            }
            let (first, last) = message.split_at(split);
            let long = box_.h >= 110 && !last.is_empty();
            c.literal(
                if long { first } else { &message },
                rect(u + 17, top + 47, card_w - 29, 22),
                13,
                MUTED,
                false,
                false,
            );
            if long {
                c.literal(last.trim_start(), rect(u + 17, top + 68, card_w - 29, 22), 13, MUTED, false, false);
            }
            if box_.h > 135 || box_.h > 116 && !long {
                c.text(GROUPS[group], rect(u + 17, v + box_.h - 34, card_w - 62, 23), 12, fg, false, false);
                c.text(
                    if shortcut(id) { "↗" } else { "→" },
                    rect(u + card_w - 43, v + box_.h - 37, 31, 25),
                    16,
                    fg,
                    false,
                    true,
                )
            }
            self.hits.push((box_, a));
            self.star(c, u + card_w - 23, top + 19, id);
        }
        if self.list.len() > self.per_page {
            self.button(c, rect(x + w - 163, h - 45, 76, 31), "上一页", Action::More(false), false);
            self.button(c, rect(x + w - 78, h - 45, 76, 31), "下一页", Action::More(true), false);
            c.literal(
                &format!("{} / {}", self.offset / self.per_page + 1, self.list.len().div_ceil(self.per_page)),
                rect(x, h - 46, 110, 32),
                13,
                MUTED,
                true,
                false,
            )
        }
    }

    fn work(&mut self, c: &mut Canvas, id: usize, area: Area, fields: &mut [Area; COUNT]) {
        let (x, w, h) = (area.x, area.w, area.h);
        let (g, mark, title, desc, _) = CARDS[id];
        let (fg, paper) = palette(g, self.dark);
        let m = self.draft.mode;
        self.button(c, rect(x, 18, 36, 33), if self.collapsed { "»" } else { "«" }, Action::Collapse, false);
        c.rounded(rect(x + 48, 14, 43, 43), 12, paper);
        c.literal(mark, rect(x + 48, 13, 43, 42), 17, fg, true, true);
        c.text(title, rect(x + 103, 10, w - 373, 44), 21, INK, true, false);
        self.star(c, x + w - 212, 34, id);
        self.link(c, rect(x + w - 187, 18, 38, 33), "A−", Action::Zoom(-1));
        self.link(c, rect(x + w - 148, 18, 38, 33), "A+", Action::Zoom(1));
        self.button(c, rect(x + w - 102, 18, 102, 33), "全部工具", Action::Back, false);
        c.text(desc, rect(x + 1, 63, w - if matches!(id, 2 | 12) { 318 } else { 174 }, 26), 13, MUTED, false, false);
        if id == 2 {
            self.picture(c, area, fields);
            return;
        }
        if matches!(id, 55 | 56) {
            self.draw_clock(c, id, area, fields);
            return;
        }
        let modes = modes(id);
        let live = !manual(id) && self.draft.fields[0].len() + self.draft.fields[1].len() <= 100000;
        if id == 12 {
            self.button(c, rect(x + w - 302, 55, 132, 35), "仅保存到信封", Action::KeepNote(false), false);
            self.button(c, rect(x + w - 160, 55, 160, 35), "保存并复制", Action::KeepNote(true), true);
        } else if !manual(id) {
            let hint = if live { local("自动处理", "Live") } else { local("手动处理", "Manual") };
            c.rounded(rect(x + w - 84, 62, 83, 24), 12, if live { 0xffd1f0ea } else { HAIR });
            c.literal(hint, rect(x + w - 84, 61, 83, 25), 12, if live { 0xff107664 } else { MUTED }, true, true)
        }
        let mut y = 101;
        let mut u = x;
        for (i, label) in modes.iter().enumerate() {
            let visible = lang::label(label);
            let len = visible.chars().map(|c| if c.is_ascii() { 8 } else { 13 }).sum::<i32>();
            let width = (len + 26).clamp(62, 144).min((w - 142) / modes.len() as i32 - 5);
            let r = rect(u, y, width, 33);
            let a = Action::Mode(i);
            if i == m || self.hot == a {
                c.rounded(r, 8, if i == m { PALE } else { WHITE });
            }
            c.text(label, r, 13, if i == m { BLUE } else { MUTED }, i == m, true);
            self.hits.push((r, a));
            u += width + 5
        }
        if modes.is_empty() {
            let helper = match id {
                24..=29 | 17 | 54 => local("点击单项结果复制数值", "Click a result to copy its value"),
                30 => local("比对时可粘贴预期摘要", "Paste the expected checksum to verify"),
                36 => local("支持数组下标、[*] 与 JSON Pointer", "Indices, [*] and JSON Pointer"),
                3 | 4 => local("图片只在本机读取", "Image stays on this device"),
                _ => "",
            };
            c.literal(helper, rect(x, y, w - 150, 32), 13, MUTED, false, false);
        }
        let running = self.job.as_ref().is_some_and(|job| job.tag == self.tag);
        self.button(
            c,
            rect(x + w - 138, y - 2, 137, 37),
            if running {
                "取消"
            } else if matches!(id, 27 | 53 | 59) {
                "生成"
            } else if id == 52 {
                "开始抽取"
            } else if id == 41 {
                "开始对比"
            } else if from_file(id) {
                "开始处理"
            } else {
                "运行    Ctrl+Enter"
            },
            if running { Action::Cancel } else { Action::Run },
            true,
        );
        y += 48;
        let (one, two) = options(id, m);
        if !one.is_empty() {
            let width = if two.is_empty() { w } else { (w - 14) / 2 };
            for (j, (label, k)) in [(one, ARG), (two, REPLACE)].into_iter().enumerate() {
                if label.is_empty() {
                    continue;
                }
                let left = x + j as i32 * (width + 14);
                let pad = if id == 30 {
                    164
                } else if id == 40 || id == 48 || id == 54 || id == 59 || lang::english() {
                    118
                } else {
                    91
                };
                c.rounded(rect(left, y, width, 39), 9, HAIR);
                c.rounded(rect(left + 1, y + 1, width - 2, 37), 8, WHITE);
                c.text(label, rect(left + 13, y, pad - 16, 38), 13, MUTED, true, false);
                c.fill(rect(left + pad, y + 10, 1, 19), HAIR);
                fields[k] = rect(left + pad + 12, y + 9, width - pad - 22, 23);
            }
            y += 52;
        }
        if id == 18 {
            for i in 0..self.docs.len() {
                let r = rect(x + i as i32 * 99, y, 92, 31);
                let a = Action::Document(i);
                let label = format!("{} {}", local("文档", "Doc"), i + 1);
                c.rounded(
                    r,
                    8,
                    if self.doc == i {
                        PALE
                    } else if self.hot == a {
                        0xffe9eff6
                    } else {
                        WHITE
                    },
                );
                c.literal(
                    &label,
                    rect(r.x + 10, y, 63, 31),
                    13,
                    if self.doc == i { BLUE } else { MUTED },
                    self.doc == i,
                    false,
                );
                self.hits.push((r, a));
                if self.doc == i && self.docs.len() > 1 {
                    self.link(c, rect(r.x + 65, r.y + 2, 25, 26), "×", Action::CloseDocument)
                }
            }
            if self.docs.len() < 6 {
                self.button(c, rect(x + self.docs.len() as i32 * 99, y, 42, 31), "＋", Action::NewDocument, false)
            }
            if self.draft.invalid {
                self.button(c, rect(x + w - 97, y, 96, 31), "定位错误", Action::FocusError, false)
            }
            y += 42
        }
        let gap = 14;
        let bottom = h - 47;
        let auto = if matches!(id, 24..=29 | 49 | 52 | 54 | 57 | 59) { (w * 39 / 100).max(335) } else { (w - gap) / 2 };
        let width = if id == 41 {
            (w - 2 * gap) / 3
        } else {
            let ideal = if self.split == 0 { auto } else { (w - gap) * self.split / 1000 };
            let width = ideal.clamp(304, w - gap - 300);
            self.split_area = rect(x, y, w - gap, bottom - y);
            let bar = rect(x + width, y, gap, bottom - y);
            c.rounded(
                rect(bar.x + 5, y + (bottom - y) / 2 - 27, 4, 54),
                2,
                if self.hot == Action::Split || self.down == Action::Split { BLUE } else { 0xffb5c7d9 },
            );
            self.hits.push((bar, Action::Split));
            width
        };
        let parts = if id == 41 { 3 } else { 2 };
        for j in 0..parts {
            let left = x + j * (width + gap);
            let box_ = rect(left, y, if j == parts - 1 { x + w - left } else { width }, bottom - y);
            let result = j == parts - 1;
            let r = box_;
            let right = r.x + r.w;
            c.rounded(r.shifted(0, 2), 13, if self.dark { 0xff182331 } else { 0xffe9eff6 });
            c.rounded(r, 12, if result && self.draft.invalid { paint::RED } else { HAIR });
            c.rounded(r.inset(1), 11, WHITE);
            c.fill(rect(left + 1, y + 46, r.w - 2, 1), HAIR);
            let header = if result {
                if id == 41 {
                    "对比结果"
                } else if id == 53 {
                    "二维码"
                } else {
                    "输出结果"
                }
            } else if id == 41 {
                if j == 0 {
                    "原文"
                } else {
                    "对比文本"
                }
            } else if from_file(id) {
                "本地文件"
            } else if id == 27 || id == 59 {
                "生成数量"
            } else {
                "输入内容"
            };
            let tag = if result {
                if self.dark {
                    0xff5ad0ad
                } else {
                    0xff179276
                }
            } else {
                0xff3f80e8
            };
            c.rounded(rect(left + 14, y + 15, 4, 16), 2, tag);
            c.text(header, rect(left + 25, y, if r.w < 340 { 80 } else { 110 }, 45), 14, INK, true, false);
            if result {
                self.button(c, rect(right - 73, y + 8, 61, 30), "复制", Action::Copy, true);
                self.link(c, rect(right - 132, y + 8, 58, 30), "另存", Action::Save);
                if id != 53 && r.w >= 288 {
                    self.link(c, rect(right - 184, y + 8, 51, 30), "查找", Action::Find)
                }
                if r.w >= 382 && can_reuse(id) {
                    self.link(c, rect(right - 262, y + 8, 78, 30), "用作输入", Action::Use)
                }
            } else if j == 1 {
                self.link(c, rect(right - 61, y + 8, 52, 30), "交换", Action::Swap);
                self.link(c, rect(right - 116, y + 8, 53, 30), "打开", Action::OpenOther)
            } else if from_file(id) {
                self.button(c, rect(right - 111, y + 8, 98, 30), "选择文件", Action::Open, false)
            } else {
                self.link(c, rect(right - 60, y + 8, 51, 30), "示例", Action::Sample);
                if r.w >= 266 {
                    self.link(c, rect(right - 117, y + 8, 53, 30), "粘贴", Action::Paste);
                }
                if id == 41 && r.w < 318 {
                    self.link(c, rect(right - 60, bottom - 35, 50, 27), "打开", Action::Open)
                } else if r.w >= 318 {
                    self.link(c, rect(right - 174, y + 8, 54, 30), "打开", Action::Open);
                }
            }
            let mut content = rect(left + 13, y + 60, r.w - 26, r.h - 104);
            if !result && id == 19 && !self.preview.sample.is_empty() {
                // 左侧试读几行，表头按真实 CSV 记录分列；上方编辑区仍然可以直接改动原文。
                let n = (content.h / 50).clamp(2, 6).min(self.preview.sample.len() as i32);
                let cols = (content.w / 94).clamp(2, 6).min(self.preview.columns as i32).max(1);
                let cell = content.w / cols;
                let preview_h = n * 25 + 38;
                let start = content.y + content.h - preview_h;
                let heading = if lang::english() {
                    format!("Preview    {} rows × {} columns", self.preview.rows, self.preview.columns)
                } else {
                    format!("预览    共 {} 行 × {} 列", self.preview.rows, self.preview.columns)
                };
                c.literal(&heading, rect(content.x, start, content.w, 31), 12, MUTED, true, false);
                for (row, values) in self.preview.sample.iter().take(n as usize).enumerate() {
                    for (col, value) in values.iter().take(cols as usize).enumerate() {
                        let cell = rect(content.x + col as i32 * cell, start + 32 + row as i32 * 25, cell, 25);
                        c.fill(
                            cell,
                            if row == 0 {
                                PALE
                            } else if row % 2 == 1 {
                                0xfff6f9fc
                            } else {
                                WHITE
                            },
                        );
                        c.literal(value, cell.inset(4), 12, if row == 0 { BLUE } else { INK }, row == 0, false);
                        c.fill(rect(cell.x + cell.w - 1, cell.y, 1, cell.h), HAIR);
                    }
                }
                content.h -= preview_h + 7;
            }
            if !result && !presets(id).is_empty() {
                self.preset_panel(c, id, content, fields);
            } else if result && id == 53 {
                if let Some(ref img) = self.image {
                    let dst = content.inset(8).fit(img.w, img.h);
                    c.blit(img, dst);
                } else {
                    c.text("填写文字后点生成", content, 14, MUTED, false, true)
                }
            } else if !result && from_file(id) {
                if let Some(ref img) = self.image {
                    c.blit(img, content.fit(img.w, img.h))
                } else if self.draft.fields[0].is_empty() {
                    c.text("点击上方选择，或拖文件到窗口", content, 13, MUTED, false, true)
                } else {
                    c.text("已选文件", rect(left + 16, y + 69, r.w - 34, 28), 13, MUTED, false, false);
                    c.literal(&self.draft.fields[0], rect(left + 16, y + 102, r.w - 34, 29), 14, INK, true, false)
                }
            } else {
                if result && self.find {
                    c.rounded(rect(content.x, content.y, content.w - 83, 31), 6, HAIR);
                    c.rounded(rect(content.x + 1, content.y + 1, content.w - 85, 29), 5, WHITE);
                    fields[FIND] = rect(content.x + 8, content.y + 5, content.w - 98, 22);
                    self.link(c, rect(right - 90, content.y, 36, 31), "↑", Action::Prev);
                    self.link(c, rect(right - 51, content.y, 36, 31), "↓", Action::Next);
                    content.y += 42;
                    content.h -= 42
                }
                if result && id == 25 {
                    if let Some(col) = self.color {
                        let dark = c.dark;
                        c.dark = false;
                        c.rounded(
                            rect(content.x, content.y, content.w, (content.h / 3).clamp(30, 145)),
                            9,
                            col | 0xff000000,
                        );
                        c.dark = dark;
                        let dy = (content.h / 3).clamp(30, 145) + 16;
                        content.y += dy;
                        content.h -= dy
                    }
                }
                if !result || !self.result_rows(c, id, content) {
                    fields[if result {
                        OUTPUT
                    } else if j == 1 {
                        OTHER
                    } else {
                        SOURCE
                    }] = content;
                }
            }
            let footer = rect(left + 14, bottom - 35, r.w - 28, 28);
            c.fill(rect(left + 1, bottom - 41, r.w - 2, 1), HAIR);
            let note = if result && id == 53 {
                self.draft.result.clone()
            } else if !result && from_file(id) {
                Path::new(&self.draft.fields[0])
                    .file_name()
                    .map_or_else(String::new, |s| s.to_string_lossy().into_owned())
            } else {
                let t = if result { &self.draft.result } else { &self.draft.fields[j as usize] };
                if t.is_empty() {
                    if result {
                        local("等待处理", "Waiting").to_owned()
                    } else {
                        local("输入或粘贴内容", "Type or paste text").to_owned()
                    }
                } else {
                    format!("{} {}    ·    {} B", t.lines().count(), local("行", "lines"), t.len())
                }
            };
            let more = result && id != 53 && !self.draft.result.is_empty() && self.draft.result.len() <= 1_000_000;
            let reuse = result && can_reuse(id) && r.w < 382;
            let pad = if !result && id == 41 && r.w < 318 {
                117
            } else if more && reuse {
                154
            } else if more || reuse {
                78
            } else {
                64
            };
            c.literal(&note, rect(footer.x, footer.y, footer.w - pad, footer.h), 12, MUTED, false, false);
            if j == 0 {
                self.link(
                    c,
                    rect(right - if id == 41 && r.w < 318 { 121 } else { 68 }, bottom - 35, 58, 28),
                    if self.draft.restore.is_some() && self.draft.fields[0].is_empty() { "恢复" } else { "清空" },
                    if self.draft.restore.is_some() && self.draft.fields[0].is_empty() {
                        Action::Restore
                    } else {
                        Action::Clear
                    },
                );
            }
            if more {
                self.link(c, rect(right - if reuse { 168 } else { 92 }, bottom - 35, 76, 28), "发送到…", Action::SendTo)
            }
            if reuse {
                self.link(c, rect(right - 92, bottom - 35, 78, 28), "用作输入", Action::Use)
            }
        }
        let note = if self.hot == Action::Split {
            "按住左键拖动分隔条，双击还原"
        } else if self.busy() {
            "正在处理…"
        } else if self.draft.status.is_empty() {
            local("仅在本机处理，关闭工具箱后清除输入。", "Local only. Input clears when this window closes.")
        } else {
            &self.draft.status
        };
        c.text(
            note,
            rect(x + 3, h - 44, w - 190, 42),
            13,
            if self.draft.invalid {
                paint::RED
            } else if !self.draft.status.is_empty() {
                0xff107664
            } else {
                MUTED
            },
            false,
            false,
        );
        if self.draft.restore.is_some() && !self.draft.fields[0].is_empty() {
            self.link(c, rect(x + w - 179, h - 39, 95, 31), "恢复原文", Action::Restore)
        }
        c.text("Ctrl+K", rect(x + w - 74, h - 43, 70, 40), 12, MUTED, false, true)
    }

    fn picture(&mut self, c: &mut Canvas, r: Area, fields: &mut [Area; COUNT]) {
        let (x, w, h) = (r.x, r.w, r.h);
        self.button(c, rect(x + w - 279, 56, 135, 32), "篮子批处理", Action::Batch, false);
        self.button(c, rect(x + w - 134, 56, 134, 32), "选择图片", Action::Open, true);
        let box_ = rect(x, 103, w, h - 148);
        let left = box_.w - 260;
        c.rounded(box_, 14, HAIR);
        c.rounded(box_.inset(1), 13, WHITE);
        c.fill(rect(x + left, box_.y + 1, 1, box_.h - 2), HAIR);
        let view = rect(x + 14, box_.y + 14, left - 28, box_.h - 69);
        c.rounded(view, 10, 0xfff2f6fb);
        if let Some(img) = &self.image {
            c.blit(img, view.inset(12).fit(img.w, img.h));
            c.literal(&self.draft.result, rect(x + 18, view.y + view.h + 8, left - 28, 32), 13, INK, true, false)
        } else {
            c.text(if self.busy() { "正在处理…" } else { "拖入图片或点击选择图片" }, view, 17, MUTED, true, true)
        }
        let side = x + left + 16;
        c.text("图像调整", rect(side, 116, 225, 29), 16, INK, true, false);
        c.text("限制长边（像素，0 为原尺寸）", rect(side, 155, 226, 25), 12, MUTED, false, false);
        for (i, (label, key)) in [("限制长边", ARG), ("JPEG 质量", REPLACE)].into_iter().enumerate() {
            let y = 185 + i as i32 * 46;
            c.rounded(rect(side, y, 226, 37), 8, HAIR);
            c.rounded(rect(side + 1, y + 1, 224, 35), 7, WHITE);
            c.text(label, rect(side + 10, y, 109, 36), 13, MUTED, false, false);
            fields[key] = rect(side + 125, y + 8, 90, 23)
        }
        for (i, label) in ["原方向", "右转 90°", "左转 90°", "水平镜像", "垂直镜像"].iter().enumerate()
        {
            self.button(
                c,
                rect(side + i as i32 % 2 * 115, 280 + i as i32 / 2 * 39, 110, 33),
                label,
                Action::Mode(i),
                self.draft.mode == i,
            )
        }
        self.button(
            c,
            rect(side + 115, 358, 110, 33),
            if self.busy() { "取消" } else { "更新预览" },
            if self.busy() { Action::Cancel } else { Action::Run },
            false,
        );
        let y = h - 150;
        if y > 420 {
            c.text("PNG、JPEG、WebP、BMP", rect(side, y - 34, 230, 27), 12, MUTED, false, false)
        }
        self.button(c, rect(side, y + 9, 226, 38), "另存副本", Action::Save, true);
        self.button(c, rect(side, y + 55, 110, 32), "复制", Action::Copy, false);
        self.button(c, rect(side + 115, y + 55, 111, 32), "清空", Action::Clear, false);
        let name =
            Path::new(&self.draft.fields[0]).file_name().map_or_else(String::new, |p| p.to_string_lossy().into_owned());
        if self.draft.status.is_empty() {
            c.literal(&name, rect(x, h - 44, w, 40), 13, MUTED, false, false)
        } else {
            c.text(
                &self.draft.status,
                rect(x, h - 44, w, 40),
                13,
                if self.draft.invalid { paint::RED } else { MUTED },
                false,
                false,
            )
        }
    }

    fn draw_clock(&mut self, c: &mut Canvas, id: usize, r: Area, fields: &mut [Area; COUNT]) {
        let clock = &self.clocks[id - 55];
        let active = clock.start.is_some();
        let ended = clock.ended;
        let label = if id == 56 && clock.limit.is_zero() {
            clock_input(&self.draft.fields[0])
                .map(|d| Clock { limit: d, ..Default::default() }.display())
                .unwrap_or_else(|_| "--:--:--".into())
        } else {
            clock.display()
        };
        let box_ = rect(r.x, 105, r.w, r.h - 149);
        let mid = box_.x + box_.w / 2;
        let top = box_.y + box_.h / 2;
        c.rounded(box_, 20, HAIR);
        c.rounded(box_.inset(1), 19, WHITE);
        if id == 56 {
            c.rounded(rect(mid - 93, top - 147, 186, 40), 9, HAIR);
            c.rounded(rect(mid - 92, top - 146, 184, 38), 8, WHITE);
            fields[NUMBER] = rect(mid - 61, top - 139, 138, 25);
            unsafe {
                SendMessageW(self.edit[NUMBER], 0xcf, (!clock.limit.is_zero()) as usize, 0);
            }
            if !clock.limit.is_zero() {
                let progress = (clock.duration().as_secs_f32() / clock.limit.as_secs_f32()).min(1.);
                c.rounded(rect(mid - 234, top + 62, 468, 7), 4, HAIR);
                c.rounded(rect(mid - 234, top + 62, (468. * progress) as i32, 7), 4, BLUE);
            }
        } else {
            c.text("分段记录", rect(mid - 153, box_.y + 12, 306, 30), 13, MUTED, false, true);
            fields[OUTPUT] = rect(mid - 190, box_.y + 46, 380, ((box_.h - 294) / 2).max(41));
        }
        c.literal(
            &label,
            rect(box_.x, top - 75, box_.w, 123),
            (box_.w / 10).min(92),
            if ended { 0xff078469 } else { INK },
            true,
            true,
        );
        if ended {
            c.text("时间到", rect(mid - 90, top - 104, 180, 37), 18, 0xff078469, true, true)
        }
        self.button(
            c,
            rect(mid - 75, top + 96, 150, 44),
            if active {
                "暂停"
            } else if ended {
                "重新开始"
            } else if self.clocks[id - 55].elapsed.is_zero() {
                "开始"
            } else {
                "继续"
            },
            Action::Run,
            true,
        );
        self.button(c, rect(mid - 196, top + 96, 106, 44), "重置", Action::Reset, false);
        self.button(
            c,
            rect(mid + 90, top + 96, 106, 44),
            if id == 55 { "记录分段" } else { "5 分钟" },
            if id == 55 { Action::Lap } else { Action::Sample },
            false,
        );
        if id == 55 {
            self.link(c, rect(box_.x + box_.w - 112, box_.y + 15, 96, 29), "复制记录", Action::Copy)
        }
        c.text(
            &self.draft.status,
            rect(r.x + 3, r.h - 44, r.w - 12, 42),
            13,
            if self.draft.invalid { paint::RED } else { MUTED },
            false,
            false,
        );
    }

    fn clock_action(&mut self, id: usize, a: Action) -> io::Result<()> {
        let clock = &mut self.clocks[id - 55];
        if a == Action::Reset || a == Action::Sample {
            *clock = Default::default();
            self.draft.result.clear();
            if a == Action::Sample {
                self.draft.fields[0] = "05:00".into()
            }
            self.write_fields();
        } else if a == Action::Lap {
            if clock.laps.len() >= 500 {
                return Err(io::Error::other("已记录 500 个分段，请先复制并重置"));
            }
            clock.laps.insert(0, format!("  {:02}    {}", clock.laps.len() + 1, clock.display()));
            self.draft.result = clock.laps.join("\n");
            self.show_output();
        } else if let Some(since) = clock.start.take() {
            clock.elapsed += since.elapsed()
        } else {
            if clock.ended {
                *clock = Clock::default()
            }
            if id == 56 && clock.limit.is_zero() {
                clock.limit = clock_input(&self.draft.fields[0])?
            }
            clock.start = Some(Instant::now())
        }
        self.info("", false);
        self.arm_clock();
        Ok(())
    }
    fn arm_clock(&self) {
        let visible = self.selected == Some(55) && unsafe { IsIconic(self.h) == 0 && IsWindowVisible(self.h) != 0 };
        let delay = if visible && self.clocks[0].start.is_some() {
            94
        } else if self.clocks[1].start.is_some() {
            240
        } else {
            0
        };
        self.timer(TICK, delay)
    }
    fn clock_tick(&mut self, quiet: bool) -> bool {
        let clock = &mut self.clocks[1];
        if clock.start.is_some() && clock.duration() >= clock.limit {
            clock.elapsed = clock.limit;
            clock.start = None;
            clock.ended = true;
            if !quiet {
                unsafe {
                    FlashWindow(self.h, 1);
                }
                if self.selected != Some(56) {
                    self.info("倒计时结束", false);
                }
            }
            self.arm_clock();
            return true;
        }
        matches!(self.selected, Some(55 | 56)) && unsafe { IsWindowVisible(self.h) != 0 }
    }

    fn page(&mut self, down: bool, step: usize) {
        let total = self.list.len();
        let max = if self.selected.is_some() {
            total.saturating_sub(self.per_page)
        } else {
            total.saturating_sub(1) / self.per_page * self.per_page
        };
        self.offset = if down { (self.offset + step).min(max) } else { self.offset.saturating_sub(step) };
        self.choice = self.offset;
    }

    fn focus(&self, i: usize) {
        unsafe {
            let ctrl =
                if i == SOURCE && IsWindowVisible(self.edit[NUMBER]) != 0 { self.edit[NUMBER] } else { self.edit[i] };
            if IsWindowVisible(ctrl) != 0 {
                SetFocus(ctrl);
                if matches!(i, SEARCH_BOX | FIND) {
                    SendMessageW(ctrl, EM_SEL, 0, -1);
                }
            }
        }
    }
    fn find_next(&mut self, back: bool) {
        self.edited(FIND);
        let query = self.find_query.as_str();
        if query.is_empty() {
            return;
        }
        let v = &self.draft.result;
        let start = self.find_pos.min(v.len());
        let hit = if back {
            let pos = start.saturating_sub(query.len());
            v.get(..pos).and_then(|s| s.rfind(query)).or_else(|| v.rfind(query))
        } else {
            v.get(start..).and_then(|s| s.find(query)).map(|n| n + start).or_else(|| v.find(query))
        };
        if let Some(i) = hit {
            self.find_pos = i + query.len();
            let before =
                v[..i].encode_utf16().count() + if self.rich.is_null() { v[..i].matches('\n').count() } else { 0 };
            unsafe {
                SendMessageW(self.edit[OUTPUT], EM_SEL, before, (before + query.encode_utf16().count()) as isize);
                SendMessageW(self.edit[OUTPUT], 0xb7, 0, 0);
            }
            self.info("已选中匹配内容", false)
        } else {
            self.info("未找到匹配内容", true)
        }
    }

    fn replace_source(&mut self, text: String) {
        if !self.draft.fields[0].is_empty() && text != self.draft.fields[0] {
            self.draft.restore = Some((self.draft.fields.clone(), self.draft.mode));
        }
        self.draft.fields[0] = text;
        self.draft.dirty = true;
        self.write_fields();
        self.changed();
    }
    fn open_path(&mut self, path: &str) -> io::Result<()> {
        let Some(id) = self.selected else { return Err(io::Error::other("请先选择工具")) };
        if matches!(id, 55 | 56) {
            return Err(io::Error::other("请在文件或文字工具中拖入文件"));
        }
        if from_file(id) {
            self.replace_source(path.into());
            self.start()?;
        } else {
            let text = Self::read_source(path)?;
            if !presets(id).is_empty() && text.trim().contains('\n') {
                return Err(io::Error::other("此工具仅接受单行输入"));
            }
            self.replace_source(if presets(id).is_empty() { text } else { text.trim().to_owned() });
        }
        Ok(())
    }
    fn read_source(path: &str) -> io::Result<String> {
        use std::io::Read;
        let f = fs::File::open(path).map_err(|_| io::Error::other("打不开文件，请检查权限"))?;
        if !f.metadata()?.is_file() {
            return Err(io::Error::other("请选择普通文件"));
        }
        let mut v = Vec::new();
        f.take(1_000_001).read_to_end(&mut v)?;
        if v.len() > 1_000_000 {
            return Err(io::Error::other("文件超过 1 MB，请缩小范围"));
        }
        let v = String::from_utf8(v).map_err(|_| io::Error::other("请提供 UTF-8 文本文件"))?;
        if v.contains('\0') {
            return Err(io::Error::other("文件含二进制内容"));
        }
        Ok(v.trim_start_matches('\u{feff}').replace("\r\n", "\n").replace('\r', "\n"))
    }
    fn copy(&mut self) -> io::Result<()> {
        if self.busy() {
            return Err(io::Error::other("请等当前任务完成"));
        }
        let ok = if matches!(self.selected, Some(2 | 53)) {
            let img = self.image.as_ref().ok_or_else(|| io::Error::other("请先生成预览"))?;
            copy_image(self.h, img, None)
        } else {
            if self.draft.result.is_empty() {
                return Err(io::Error::other("没有可复制的结果"));
            }
            copy_text(self.h, &self.draft.result.replace('\n', "\r\n"))
        };
        if !ok {
            return Err(io::Error::other("剪贴板忙，复制失败"));
        }
        self.info("已复制结果", false);
        Ok(())
    }
    fn act(&mut self, a: Action) -> io::Result<()> {
        let id = self.selected.unwrap_or(usize::MAX);
        let mut focus = None;
        match a {
            Action::ClearSearch => {
                self.query.clear();
                set_text(self.edit[SEARCH_BOX], "");
                self.filter();
                focus = Some(SEARCH_BOX)
            }
            Action::NewDocument | Action::CloseDocument | Action::Document(_) if id == 18 => {
                if a == Action::CloseDocument && self.draft.dirty && !confirm("关闭这份文档并丢弃未另存的输入吗？")
                {
                    return Ok(());
                }
                let to = match a {
                    Action::NewDocument if self.docs.len() < 6 => {
                        self.docs.push(Draft::default());
                        self.docs.len() - 1
                    }
                    Action::CloseDocument if self.docs.len() > 1 => self.doc.min(self.docs.len() - 2),
                    Action::Document(n) if n < self.docs.len() => n,
                    _ => return Ok(()),
                };
                if a == Action::CloseDocument {
                    self.docs.remove(self.doc);
                } else {
                    self.draft.result = String::new();
                    self.docs[self.doc] = std::mem::take(&mut self.draft);
                }
                self.draft = std::mem::take(&mut self.docs[to]);
                self.doc = to;
                self.write_fields();
                self.changed();
                focus = Some(SOURCE);
            }
            Action::FocusError => {
                let text = &self.draft.fields[0];
                if let Err(err) = serde_json::from_str::<serde::de::IgnoredAny>(text) {
                    let mut lines = text.split('\n');
                    let offset = lines
                        .by_ref()
                        .take(err.line().saturating_sub(1))
                        .map(|s| s.encode_utf16().count() + 2)
                        .sum::<usize>();
                    let line = lines.next().unwrap_or("");
                    let mut col = err.column().saturating_sub(1).min(line.len());
                    while !line.is_char_boundary(col) {
                        col -= 1
                    }
                    let offset = offset + line[..col].encode_utf16().count();
                    let end = offset + line[col..].chars().next().map_or(0, char::len_utf16);
                    unsafe {
                        SendMessageW(self.edit[SOURCE], EM_SEL, offset, end as isize);
                        SendMessageW(self.edit[SOURCE], 0xb7, 0, 0);
                    }
                    focus = Some(SOURCE)
                }
            }
            Action::Group(g) => {
                self.group = g;
                self.query.clear();
                set_text(self.edit[SEARCH_BOX], "");
                self.select(None);
                self.filter();
            }
            Action::More(down) => self.page(down, self.per_page),
            Action::Back => {
                self.select(None);
                self.filter();
                focus = Some(SEARCH_BOX)
            }
            Action::Tool(i) => {
                self.select(Some(i));
                focus = Some(if from_file(i) { ARG } else { SOURCE })
            }
            Action::Collapse => self.collapsed = !self.collapsed,
            Action::Mode(mode) => {
                self.draft.mode = mode;
                self.changed()
            }
            Action::Zoom(by) => self.zoom = (self.zoom + by * 2).clamp(12, 32),
            Action::Run | Action::Lap | Action::Reset | Action::Sample if matches!(id, 55 | 56) => {
                self.clock_action(id, a)?
            }
            Action::Sample => {
                let (v, p, q) = sample(id, self.draft.mode);
                if !self.draft.fields[0].is_empty() && self.draft.fields[0] != v {
                    self.draft.restore = Some((self.draft.fields.clone(), self.draft.mode))
                }
                self.draft.fields = [v.into(), p.into(), q.into()];
                self.write_fields();
                self.changed();
                self.start()?;
            }
            Action::Clear => {
                self.draft.restore = Some((self.draft.fields.clone(), self.draft.mode));
                self.draft.fields = match id {
                    2 => [String::new(), "0".into(), "90".into()],
                    27 | 36 | 37 | 49 | 52 | 54 | 59 | 60 => [String::new(), initial(id).1.into(), String::new()],
                    _ => Default::default(),
                };
                self.write_fields();
                self.changed();
                focus = Some(SOURCE)
            }
            Action::Restore => {
                if let Some((fields, mode)) = self.draft.restore.take() {
                    self.draft.fields = fields;
                    self.draft.mode = mode;
                    self.write_fields();
                    self.changed();
                }
            }
            Action::Paste => {
                let text = plain_text().ok_or_else(|| io::Error::other("剪贴板中没有可用文字"))?;
                if text.len() > 1_000_000 {
                    return Err(io::Error::other("剪贴板文字超过 1 MB"));
                }
                if id == 12 {
                    self.clipboard_seq = unsafe { GetClipboardSequenceNumber() }
                }
                let text = text.replace("\r\n", "\n").replace('\r', "\n");
                if !presets(id).is_empty() && text.trim().contains('\n') {
                    return Err(io::Error::other("此工具仅接受单行输入"));
                }
                self.replace_source(if presets(id).is_empty() { text } else { text.trim().to_owned() });
                focus = Some(SOURCE)
            }
            Action::Use => {
                let t = self.draft.result.clone();
                if t.is_empty() || t.len() > 1_000_000 || self.busy() {
                    return Err(io::Error::other("结果为空、过长或尚未完成"));
                }
                self.replace_source(t);
                if matches!(id, 21 | 22 | 44 | 45 | 46 | 58) {
                    self.draft.mode ^= 1
                } else if id == 19 {
                    self.draft.mode = match self.draft.mode {
                        0 => 4,
                        1 => 2,
                        2 => 1,
                        4 => 0,
                        _ => self.draft.mode,
                    }
                }
                focus = Some(SOURCE)
            }
            Action::Swap => {
                self.draft.fields.swap(0, 1);
                self.write_fields();
                self.changed();
            }
            Action::Find => {
                self.find = !self.find;
                self.find_pos = 0;
                if self.find {
                    focus = Some(FIND)
                }
            }
            Action::Next | Action::Prev => self.find_next(a == Action::Prev),
            Action::Preset(i) => self.apply_preset(i)?,
            Action::ChooseColor => {
                if let Some(n) = pick_ink(self.h, self.color.unwrap_or(0xff226ad5), &[]) {
                    self.replace_source(format!("#{:06X}", n & 0xffffff));
                }
            }
            Action::OpenOther => {
                if let Some(path) = choose(false, "") {
                    let text = Self::read_source(&path)?;
                    self.draft.restore = Some((self.draft.fields.clone(), self.draft.mode));
                    self.draft.fields[1] = text;
                    self.draft.dirty = true;
                    self.write_fields();
                    self.changed();
                }
            }
            Action::Open => {
                if let Some(path) = choose(false, if matches!(id, 2..=4) { "png" } else { "" }) {
                    self.open_path(&path)?
                }
            }
            Action::Save => {
                if self.draft.result.is_empty() || self.busy() {
                    return Err(io::Error::other("暂无可保存的结果"));
                }
                if matches!(id, 2 | 53) {
                    if let Some(img) = &self.image {
                        if let Some(path) = choose(true, "png") {
                            let source = (id == 2).then_some(self.draft.fields[0].as_str());
                            let quality = if id == 2 { convert::quality(&self.draft.fields[2])? } else { 100 };
                            img.save_quality(Path::new(&path), source, quality)?;
                            self.info("已保存图片", false)
                        }
                    }
                } else {
                    let ext = match (id, self.draft.mode) {
                        (18, 0 | 1 | 3) | (19, 1) | (36, _) => "json",
                        (19, 0) => "tsv",
                        (19, 2 | 4) => "csv",
                        (19, 3) => "md",
                        (37, _) => "ts",
                        (60, _) => "java",
                        (38, _) => "sql",
                        (39, 0) => "xml",
                        _ => "txt",
                    };
                    if let Some(path) = choose(true, ext) {
                        if from_file(id)
                            && Path::new(&path)
                                .canonicalize()
                                .ok()
                                .zip(Path::new(&self.draft.fields[0]).canonicalize().ok())
                                .is_some_and(|(to, from)| to == from)
                        {
                            return Err(io::Error::other("另存不能覆盖原文件，请另选名称"));
                        }
                        save_text(Path::new(&path), &self.draft.result)?;
                        self.info("已保存结果", false)
                    }
                }
            }
            Action::Run => {
                if from_file(id) && self.draft.fields[0].is_empty() {
                    return self.act(Action::Open);
                }
                self.start()?;
            }
            Action::Cancel => {
                self.cancel();
                self.info("操作已取消", false)
            }
            _ => {}
        }
        self.arm_clock();
        self.render()?;
        if let Some(i) = focus {
            self.focus(i)
        }
        Ok(())
    }
}

/// 另存只在完整写入临时文件后替换用户点选的目标。失败时不截断原件。
fn save_text(path: &Path, text: &str) -> io::Result<()> {
    use std::io::Write;
    use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH};
    let temp = path.with_file_name(format!(".rack-{}-{}.tmp", std::process::id(), now()));
    let mut file = fs::File::create_new(&temp)?;
    let result = (|| {
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        drop(file);
        if unsafe {
            MoveFileExW(
                wide(&temp.to_string_lossy()).as_ptr(),
                wide(&path.to_string_lossy()).as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}
fn palette(g: usize, dark: bool) -> (u32, u32) {
    if dark {
        return [
            (0xff93c8ff, 0xff263e5a),
            (0xffffd187, 0xff483820),
            (0xff8bafff, 0xff283e63),
            (0xff76e2c8, 0xff1a4245),
            (0xffc9b3fa, 0xff382e54),
            (0xffffce91, 0xff493626),
            (0xff88d7f3, 0xff204454),
            (0xffb1bfd4, 0xff374353),
        ][g];
    }
    [
        (0xff235fc5, 0xffe5efff),
        (0xff995808, 0xfffff2d6),
        (0xff235fc5, 0xffe7efff),
        (0xff087a6a, 0xffdcf6ef),
        (0xff6945bb, 0xffefe8ff),
        (0xffa75711, 0xffffeddb),
        (0xff0876a3, 0xffdcf3fb),
        (0xff536680, 0xffe8eef5),
    ][g]
}
fn group_icon(c: &mut Canvas, g: usize, x: i32, y: i32, col: u32) {
    let line = |c: &mut Canvas, pts: &[(i32, i32)]| {
        c.stroke(&pts.iter().map(|(u, v)| (x + u, y + v)).collect::<Vec<_>>(), 1.7, col)
    };
    match g {
        0 => {
            for (u, v) in [(0, 0), (10, 0), (0, 10), (10, 10)] {
                c.rounded(rect(x + u, y + v, 7, 7), 2, col)
            }
        }
        1 => {
            line(c, &[(8, 0), (11, 6), (17, 7), (12, 11), (14, 17), (8, 14), (2, 17), (4, 11), (0, 7), (6, 6), (8, 0)])
        }
        2 => {
            line(c, &[(4, 4), (0, 9), (4, 14)]);
            line(c, &[(13, 4), (17, 9), (13, 14)]);
            line(c, &[(10, 2), (7, 16)])
        }
        3 => {
            for (v, u) in [(3, 16), (8, 16), (13, 11)] {
                line(c, &[(1, v), (u, v)])
            }
        }
        4 => {
            line(c, &[(0, 5), (16, 5), (12, 1)]);
            line(c, &[(16, 12), (0, 12), (4, 16)])
        }
        5 => {
            c.outline(rect(x, y + 1, 16, 16), true, 1.6, col);
            line(c, &[(8, 4), (8, 9), (12, 11)]);
        }
        6 => {
            c.outline(rect(x, y + 2, 17, 14), false, 1.5, col);
            line(c, &[(1, 14), (6, 9), (11, 13), (14, 10), (17, 13)])
        }
        _ => {
            c.outline(rect(x, y + 1, 17, 12), false, 1.4, col);
            line(c, &[(8, 13), (8, 17)]);
            line(c, &[(4, 17), (12, 17)])
        }
    }
}

impl App {
    /// 挂架右键优先保留个人收藏顺序。未收藏时选开发和日常高频入口，取消时保持挂架原状。
    pub(super) fn rack_tools(&mut self) -> io::Result<()> {
        let mut items = vec![(1, "打开工具箱", false), (0, "", false)];
        let list = if self.s.favorite_tools.is_empty() { &PICKS[..8] } else { &self.s.favorite_tools };
        for &i in list.iter().take(12) {
            items.push((10 + i as u32, CARDS[i].2, false))
        }
        match popup(self.h, &items) {
            1 => self.open_tools(),
            n if n >= 10 => self.direct_tool(n as usize - 10),
            _ => Ok(()),
        }
    }
    pub(super) fn direct_tool(&mut self, id: usize) -> io::Result<()> {
        if self.s.presenting || id >= CARDS.len() {
            return Ok(());
        }
        if shortcut(id) {
            self.close();
            return self.utility(id);
        }
        self.open_tools()?;
        let t = self.toolbox.as_mut().unwrap();
        t.group = CARDS[id].0;
        t.query.clear();
        set_text(t.edit[SEARCH_BOX], "");
        t.filter();
        self.tools_action(Action::Tool(id))
    }
    pub(super) fn open_tools(&mut self) -> io::Result<()> {
        if self.ui.page == Page::Rack {
            self.close()
        } else if self.search_field.is_some() {
            self.end_search();
            self.paint()?
        }
        if let Some(window) = &mut self.toolbox {
            if unsafe { IsIconic(window.h) != 0 } {
                unsafe {
                    ShowWindow(window.h, SW_RESTORE);
                }
            }
            show(window.h, true);
            window.sync_preferences(&self.s)?;
            window.arm_clock();
            window.render()?;
            window.focus(if window.selected.is_some() { SOURCE } else { SEARCH_BOX });
        } else {
            self.toolbox = Some(Toolbox::new(self.ico, &self.s)?);
            records::log(&self.root, &format!("打开独立工具箱 工具数={}", CARDS.len()))
        }
        if let Some(preview) = self.theme_rack {
            hide(preview)
        }
        Ok(())
    }
    /// 由用户明确选择下一个工具。复用目标草稿的恢复操作，不改变系统剪贴板。
    fn forward_result(&mut self, id: usize) -> io::Result<()> {
        let Some(t) = &self.toolbox else { return Ok(()) };
        if t.busy() || t.draft.result.is_empty() || t.draft.result.len() > 1_000_000 {
            return Err(io::Error::other("结果为空、过长或尚未完成"));
        }
        let text = t.draft.result.clone();
        self.direct_tool(id)?;
        let t = self.toolbox.as_mut().unwrap();
        t.replace_source(text.replace("\r\n", "\n"));
        t.render()?;
        t.focus(SOURCE);
        Ok(())
    }
    fn tools_action(&mut self, a: Action) -> io::Result<()> {
        let Some(t) = &mut self.toolbox else { return Ok(()) };
        match a {
            Action::Star(i) => {
                if let Some(n) = t.favorites.iter().position(|&v| v == i) {
                    t.favorites.remove(n);
                } else {
                    t.favorites.push(i)
                }
                let before = std::mem::replace(&mut self.s.favorite_tools, t.favorites.clone());
                if let Err(e) = records::save(&self.root, &self.s) {
                    self.s.favorite_tools = before;
                    t.favorites.clone_from(&self.s.favorite_tools);
                    records::log(&self.root, &format!("保存工具收藏失败 类型={:?}", e.kind()));
                    return Err(e);
                }
                if t.group == 1 {
                    t.filter()
                }
                t.render()
            }
            Action::Batch => {
                unsafe {
                    ShowWindow(t.h, SW_MINIMIZE);
                }
                self.open(Page::Images)
            }
            Action::KeepNote(copy) => {
                if t.busy() || t.draft.invalid || t.draft.result.trim().is_empty() {
                    return Err(io::Error::other("请先完成文字处理"));
                }
                let text = t.draft.result.replace('\n', "\r\n");
                let copy = copy
                    && (t.clipboard_seq == unsafe { GetClipboardSequenceNumber() }
                        || confirm("编辑期间剪贴板已经变化。是否替换为编辑后的文字？选择“否”只保存记录。"));
                self.save_text(None, text, copy)?;
                if let Some(t) = self.toolbox.as_mut() {
                    t.draft.dirty = false;
                    // 仅保存时仍记住原来的剪贴板序号，之后再点保存并复制也能检测期间的修改。
                    if copy && unsafe { GetClipboardOwner() == self.h } {
                        t.clipboard_seq = unsafe { GetClipboardSequenceNumber() };
                    }
                    t.info(
                        if copy && unsafe { GetClipboardOwner() == self.h } {
                            "已保存并复制"
                        } else {
                            "已保存到文字信封"
                        },
                        false,
                    );
                    t.render()?
                }
                Ok(())
            }
            Action::SendTo => {
                let menu: Vec<_> = [18, 36, 37, 60, 19, 38, 39, 40, 41, 42, 13, 17, 22, 21, 31, 53]
                    .into_iter()
                    .filter(|&id| Some(id) != t.selected)
                    .map(|id| (id as u32, CARDS[id].2, false))
                    .collect();
                let next = popup(t.h, &menu);
                if next != 0 {
                    self.forward_result(next as usize)?
                }
                Ok(())
            }
            Action::CopyPart(i) => {
                let Some(line) = t.draft.result.lines().filter(|v| !v.is_empty()).nth(i) else { return Ok(()) };
                let (_, part) = result_part(t.selected.unwrap(), line);
                if copy_text(self.h, part) {
                    self.notified = unsafe { GetClipboardSequenceNumber() };
                    t.info("已复制该值", false)
                } else {
                    t.info("剪贴板忙，复制失败", true)
                }
                t.render()
            }
            Action::Copy => {
                t.copy()?;
                self.notified = unsafe { GetClipboardSequenceNumber() };
                if t.selected == Some(12) {
                    t.clipboard_seq = self.notified
                }
                t.render()
            }
            Action::Tool(i) if shortcut(i) => {
                t.mark(i);
                if !matches!(i, 32..=35 | 23) {
                    unsafe {
                        ShowWindow(t.h, SW_MINIMIZE);
                    }
                }
                self.utility(i)
            }
            _ => {
                if let Action::Tool(i) = a {
                    records::log(&self.root, &format!("打开本地工具 编号={i}"))
                }
                t.act(a)
            }
        }
    }
    pub(super) fn tool_event(&mut self, m: &MSG) -> io::Result<bool> {
        let Some(t) = &mut self.toolbox else { return Ok(false) };
        let h = t.h;
        let mut a = Action::None;
        let mut update = false;
        // 按键/鼠标可先于排队的 EN_CHANGE 到达。使用或切换前同步焦点字段，避免复制旧结果。
        if matches!(m.message, WM_LBUTTONDOWN | WM_KEYDOWN)
            && (m.message != WM_KEYDOWN || pressed(17) || matches!(m.wParam, 13 | 27))
        {
            let focus = unsafe { GetFocus() };
            if let Some(index) = t.edit.iter().position(|&e| e == focus && e != t.edit[OUTPUT]) {
                update = t.edited(index);
            }
        }
        match m.message {
            CLOSE if m.hwnd == h => {
                self.toolbox = None;
                if self.theme_rack.is_some() {
                    self.paint()?
                }
                records::log(&self.root, "工具箱已关闭，临时内容已释放");
                return Ok(true);
            }
            CANCEL_DRAG if m.hwnd == h => {
                t.down = Action::None;
                update = true
            }
            REDRAW if m.hwnd == h => {
                let mut other: MSG = unsafe { zeroed() };
                while unsafe { PeekMessageW(&mut other, h, REDRAW, REDRAW, PM_REMOVE) } != 0 {}
                t.sync_preferences(&self.s)?;
                t.arm_clock();
                update = true
            }
            EDITED if m.hwnd == h => {
                let mut changes = [false; COUNT];
                if (1..=COUNT).contains(&m.wParam) {
                    changes[m.wParam - 1] = true
                }
                let mut next: MSG = unsafe { zeroed() };
                while unsafe { PeekMessageW(&mut next, h, EDITED, EDITED, PM_REMOVE) } != 0 {
                    if (1..=COUNT).contains(&next.wParam) {
                        changes[next.wParam - 1] = true
                    }
                }
                for (i, changed) in changes.into_iter().enumerate() {
                    if changed {
                        update |= t.edited(i)
                    }
                }
            }
            WM_TIMER if m.hwnd == h => match m.wParam {
                RUN if t.pending => {
                    t.start()?;
                    update = true
                }
                DONE => update = t.finish()?,
                TICK => {
                    let before = t.clocks[1].ended;
                    let quiet = self.s.focused() || self.s.presenting || self.captured;
                    update = t.clock_tick(quiet);
                    if !quiet && !before && t.clocks[1].ended && self.down.is_none() {
                        t.render()?;
                        self.flash("倒计时结束");
                        return Ok(true);
                    }
                }
                _ => {}
            },
            DROP if m.hwnd == h => {
                let (_, paths) = drop_files(m.wParam);
                if paths.len() != 1 {
                    t.info("每次请拖入一个文件", true)
                } else if let Err(e) = t.open_path(&paths[0]) {
                    t.info(&e.to_string(), true)
                }
                update = true;
            }
            WM_MOUSEWHEEL => {
                let (x, _) = signed(m.lParam);
                let side = (t.frame.as_ref().map_or(0, |c| c.w) as f32 / t.ratio / 6.).clamp(182., 235.) * t.ratio;
                let down = ((m.wParam >> 16) as i16) < 0;
                if pressed(17) {
                    a = Action::Zoom(if down { -1 } else { 1 })
                } else if t.selected.is_none() || !t.collapsed && x < pos(h).x + side as i32 {
                    t.page(down, if t.selected.is_some() { 3 } else { t.per_page });
                    update = true
                } else {
                    return Ok(false);
                }
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_MOUSEMOVE | WM_LBUTTONUP if m.hwnd == h => {
                let (px, py) = signed(m.lParam);
                let (x, y) = ((px as f32 / t.ratio) as i32, (py as f32 / t.ratio) as i32);
                let target = t.hits.iter().rev().find(|(rect, _)| rect.hit(x, y)).map_or(Action::None, |(_, a)| *a);
                if target == Action::Split || t.down == Action::Split {
                    unsafe {
                        SetCursor(LoadCursorW(null_mut(), IDC_SIZEWE));
                    }
                    if m.message == WM_LBUTTONDBLCLK {
                        t.split = 0;
                        t.render()?;
                        return Ok(true);
                    }
                    if m.message == WM_LBUTTONDOWN {
                        t.down = target;
                        unsafe {
                            SetCapture(h);
                        }
                        return Ok(true);
                    }
                    if t.down == Action::Split {
                        let zone = t.split_area;
                        let pos = ((x - zone.x - 7) * 1000 / zone.w.max(1)).clamp(10, 990);
                        if m.message == WM_LBUTTONUP {
                            t.down = Action::None;
                            release_mouse()
                        }
                        if pos != t.split {
                            t.split = pos;
                            t.render()?
                        }
                        return Ok(true);
                    }
                }
                if target != t.hot {
                    t.hot = target;
                    update = true;
                    let mut track = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: h,
                        dwHoverTime: 0,
                    };
                    unsafe {
                        TrackMouseEvent(&mut track);
                    }
                }
                if m.message == WM_LBUTTONDOWN {
                    t.down = target
                }
                if m.message == WM_LBUTTONUP && std::mem::take(&mut t.down) == target {
                    a = target
                }
            }
            windows_sys::Win32::UI::Controls::WM_MOUSELEAVE if m.hwnd == h => {
                if t.hot != Action::None {
                    t.hot = Action::None;
                    update = true;
                }
            }
            WM_KEYDOWN => {
                let ctrl = pressed(17);
                let field = t.edit.iter().position(|&e| e == m.hwnd);
                match m.wParam {
                    75 if ctrl => {
                        t.collapsed = false;
                        t.render()?;
                        t.focus(SEARCH_BOX);
                        return Ok(true);
                    }
                    70 if ctrl => {
                        if t.selected.is_some() && !matches!(t.selected, Some(2 | 53 | 55 | 56)) {
                            t.find = true;
                            t.render()?;
                            t.focus(FIND)
                        } else {
                            t.focus(SEARCH_BOX)
                        }
                        return Ok(true);
                    }
                    65 if ctrl && field.is_some() => {
                        unsafe {
                            SendMessageW(m.hwnd, EM_SEL, 0, -1);
                        }
                        return Ok(true);
                    }
                    78 if ctrl && t.selected == Some(18) => a = Action::NewDocument,
                    83 if ctrl && t.selected.is_some() => a = Action::Save,
                    79 if ctrl && t.selected.is_some() && !matches!(t.selected, Some(55 | 56)) => a = Action::Open,
                    187 | 107 if ctrl => a = Action::Zoom(1),
                    189 | 109 if ctrl => a = Action::Zoom(-1),
                    38 | 40 if field == Some(SEARCH_BOX) && !t.query.is_empty() => {
                        t.choice = if m.wParam == 38 {
                            t.choice.saturating_sub(1)
                        } else {
                            (t.choice + 1).min(t.list.len().saturating_sub(1))
                        };
                        if !(t.offset..t.offset + t.per_page).contains(&t.choice) {
                            t.offset = t.choice / t.per_page * t.per_page
                        }
                        update = true
                    }
                    13 if field == Some(SEARCH_BOX) => {
                        t.edited(SEARCH_BOX);
                        if let Some(id) = t.list.get(t.choice) {
                            a = Action::Tool(*id)
                        }
                    }
                    13 if field == Some(FIND) => a = if pressed(16) { Action::Prev } else { Action::Next },
                    13 if t.selected.is_some() && (ctrl || matches!(field, Some(ARG | REPLACE | NUMBER))) => {
                        if !t.busy() || t.pending {
                            a = Action::Run
                        }
                    }
                    27 if t.find => {
                        a = Action::Find;
                        t.focus(SOURCE)
                    }
                    27 if !t.query.is_empty() => {
                        set_text(t.edit[SEARCH_BOX], "");
                        t.edited(SEARCH_BOX);
                        update = true
                    }
                    27 if t.selected.is_some() => a = Action::Back,
                    27 => unsafe {
                        PostMessageW(h, CLOSE, 0, 0);
                    },
                    9 => {
                        let order = [SEARCH_BOX, ARG, REPLACE, SOURCE, NUMBER, OTHER, FIND, OUTPUT];
                        let at = order.iter().position(|i| Some(*i) == field).unwrap_or(0);
                        for step in 1..=COUNT {
                            let i = order[(at + if pressed(16) { COUNT - step } else { step }) % COUNT];
                            if unsafe { IsWindowVisible(t.edit[i]) } != 0 {
                                t.focus(i);
                                break;
                            }
                        }
                    }
                    _ => return Ok(false),
                }
            }
            _ => return Ok(false),
        }
        if a != Action::None {
            if let Err(e) = self.tools_action(a) {
                records::log(&self.root, &format!("工具操作未完成 类型={:?}", e.kind()));
                if let Some(t) = &mut self.toolbox {
                    t.info(&e.to_string(), true);
                    t.render()?
                }
            }
        } else if update {
            t.render()?
        }
        Ok(true)
    }
}

fn presets(id: usize) -> &'static [&'static str] {
    match id {
        24 => &["现在", "今天", "明天", "昨天"],
        25 => &["#226AD5", "#0E948B", "#7C55CB", "#F39B38", "#E44961", "#334155"],
        26 => &["mm", "cm", "m", "km", "in", "ft", "g", "kg", "lb", "斤", "°C", "°F", "K", "m²", "L", "mL", "min", "h"],
        27 | 59 => &["1", "5", "10", "20", "50", "100"],
        28 => &["0b1111", "0o77", "0xFF", "1024"],
        29 => &["B", "KB", "MB", "GB", "TB", "KiB", "MiB", "GiB", "TiB"],
        48 => &["今天", "明天", "昨天"],
        54 => &["16:9", "4:3", "3:2", "9:16", "1:1", "21:9"],
        57 => &["100", "1000", "10000", "1000000"],
        _ => &[],
    }
}

fn input_hint(id: usize) -> &'static str {
    match id {
        24 => "时间戳或 yyyy-MM-dd HH:mm:ss",
        25 => "输入 HEX、RGB、HSL 或 HSV",
        26 => "输入数值，再选择原单位",
        27 | 59 => "生成数量为 1～1000",
        28 => "支持正负整数，最多 128 位",
        29 => "输入数值，再选择容量单位",
        48 => "开始日期，格式为 yyyy-MM-dd",
        54 => "输入原尺寸或比例，如 1920×1080",
        57 => "输入数字，金额最多保留两位小数",
        _ => "",
    }
}
fn lines_view(id: usize) -> bool {
    matches!(id, 17 | 24..=26 | 28 | 29 | 48 | 54)
}
fn result_part(id: usize, line: &str) -> (&str, &str) {
    if matches!(id, 26 | 29) {
        if let Some((v, unit)) = line.rsplit_once(' ') {
            return (unit, v);
        }
    } else if matches!(id, 24 | 17 | 48 | 54) {
        if let Some((label, val)) = line.split_once("  ") {
            return (label, val.trim());
        }
    } else if id == 25 {
        return (
            if line.starts_with("rgb") {
                "RGB"
            } else if line.starts_with("hsl") {
                "HSL"
            } else if line.starts_with("hsv") {
                "HSV"
            } else {
                "HEX"
            },
            line,
        );
    } else if id == 28 {
        let abs = line.trim_start_matches('-');
        return (
            if abs.starts_with("0b") {
                "BIN"
            } else if abs.starts_with("0x") {
                "HEX"
            } else if abs.starts_with("0o") {
                "OCT"
            } else {
                "DEC"
            },
            line,
        );
    }
    ("", line)
}

impl Toolbox {
    fn preset_panel(&mut self, c: &mut Canvas, id: usize, r: Area, fields: &mut [Area; COUNT]) {
        let hint = input_hint(id);
        c.text(hint, rect(r.x + 4, r.y + 1, r.w - 8, 25), 13, MUTED, false, false);
        let field = rect(r.x + 3, r.y + 35, r.w - 6, 50);
        c.rounded(field, 10, if unsafe { GetFocus() } == self.edit[NUMBER] { BLUE } else { HAIR });
        c.rounded(field.inset(1), 9, WHITE);
        fields[NUMBER] = rect(field.x + 12, field.y + 12, field.w - 24, 26);
        let values = presets(id);
        let (minimum, gap) = if id == 28 {
            (76, 6)
        } else if matches!(id, 24 | 48) {
            (60, 8)
        } else {
            (44, 7)
        };
        let cols =
            ((r.w + gap - 6) / (minimum + gap)).max(1).min(if values.len() > 7 { 6 } else { values.len() as i32 });
        let cell = (r.w - 6 + gap) / cols;
        let rows = (values.len() as i32 + cols - 1) / cols;
        let pitch = ((r.h - 99) / rows).clamp(28, 46);
        for (i, label) in values.iter().enumerate() {
            let chip =
                rect(r.x + 3 + (i as i32 % cols) * cell, r.y + 99 + (i as i32 / cols) * pitch, cell - gap, pitch - 5);
            let a = Action::Preset(i);
            let selected = if matches!(id, 26 | 29) {
                self.draft.fields[0].split_whitespace().next_back() == Some(*label)
            } else {
                self.draft.fields[0] == *label
            };
            if id == 25 {
                let dark = c.dark;
                c.dark = false;
                c.rounded(chip, 8, if selected || self.hot == a { 0xff3984e4 } else { 0xffecf1f7 });
                c.rounded(chip.inset(3), 6, desk::color_value(label).unwrap_or(0) | 0xff000000);
                c.dark = dark
            } else {
                c.rounded(chip, 7, if selected || self.hot == a { PALE } else { 0xfff3f7fb });
                c.text(label, chip, 13, if selected || self.hot == a { BLUE } else { INK }, selected, true);
            }
            self.hits.push((chip, a))
        }
        if id == 25 && r.h > 220 {
            self.button(c, rect(r.x + 4, r.y + 163, r.w - 9, 39), "选择颜色…", Action::ChooseColor, false)
        }
    }
    fn apply_preset(&mut self, index: usize) -> io::Result<()> {
        let id = self.selected.unwrap();
        let label = presets(id)[index];
        let value = match id {
            26 | 29 => {
                let old = &self.draft.fields[0];
                let mut val = old.split(|c: char| c.is_alphabetic() || c == '°').next().unwrap_or("").trim();
                if val.is_empty() {
                    val = "1"
                }
                format!("{val} {label}")
            }
            24 if index == 0 => {
                self.draft.mode = 0;
                now().to_string()
            }
            24 | 48 => {
                if id == 24 {
                    self.draft.mode = 3
                }
                let today = date(now());
                let step = match label {
                    "昨天" => -1,
                    "明天" => 1,
                    _ => 0,
                };
                convert::shift_date(&today, step)?
            }
            28 => {
                self.draft.mode = 0;
                label.to_owned()
            }
            _ => label.to_owned(),
        };
        self.replace_source(value);
        Ok(())
    }
    fn result_rows(&mut self, c: &mut Canvas, id: usize, r: Area) -> bool {
        if self.find || !lines_view(id) || self.draft.result.is_empty() {
            return false;
        }
        let n = self.draft.result.lines().filter(|l| !l.is_empty()).count();
        let cols = if n > 5 && r.w >= 475 { 2 } else { 1 };
        let pitch = (r.h / n.div_ceil(cols).max(1) as i32).min(60);
        let width = (r.w + 10) / cols as i32;
        let font = self.zoom.clamp(13, 22);
        if pitch < font + 13 {
            return false;
        }
        for line in self.draft.result.lines().filter(|l| !l.is_empty()) {
            let (label, value) = result_part(id, line);
            let min = if label.chars().count() > 4 { 100 } else { 78 };
            if value.chars().map(|v| if v.is_ascii() { font * 3 / 5 } else { font }).sum::<i32>() + min + 58 > width {
                return false;
            }
        }
        for (i, line) in self.draft.result.lines().filter(|l| !l.is_empty()).enumerate() {
            let (label, value) = result_part(id, line);
            let a = Action::CopyPart(i);
            let area = rect(r.x + (i % cols) as i32 * width, r.y + (i / cols) as i32 * pitch, width - 10, pitch - 5);
            c.rounded(area, 8, if self.hot == a { PALE } else { 0xfff6f9fc });
            let pad = if label.chars().count() > 4 { 100 } else { 78 };
            c.text(label, rect(area.x + 12, area.y, pad - 14, area.h), 12, MUTED, true, false);
            c.literal(
                value,
                rect(area.x + pad, area.y, area.w - pad - 38, area.h),
                font,
                if self.hot == a { BLUE } else { INK },
                false,
                false,
            );
            let (x, y) = (area.x + area.w - 26, area.y + area.h / 2 - 7);
            let col = if self.hot == a {
                if c.dark {
                    0xff8cbcff
                } else {
                    BLUE
                }
            } else {
                MUTED
            };
            c.outline(rect(x + 4, y + 4, 10, 11), false, 1.3, col);
            c.stroke(&[(x + 1, y + 11), (x, y + 11), (x, y), (x + 10, y), (x + 10, y + 2)], 1.3, col);
            self.hits.push((area, a));
        }
        true
    }
}

/// 仅输出栏按需加载 Windows 富文本控件，输入始终使用纯文本。输出按纯文字插入，不解释 RTF 或对象。
#[repr(C)]
struct CharFormat {
    cb_size: u32,
    mask: u32,
    effect: u32,
    height: i32,
    offset: i32,
    color: u32,
    charset: u8,
    pitch: u8,
    face: [u16; 32],
}
fn text_color(h: HWND, color: u32, scope: usize) {
    let format = CharFormat {
        cb_size: std::mem::size_of::<CharFormat>() as u32,
        mask: 0x40000000,
        color: (color & 0xff00) | ((color >> 16) & 255) | ((color & 255) << 16),
        ..unsafe { zeroed() }
    };
    unsafe {
        SendMessageW(h, WM_USER + 68, scope, &format as *const _ as isize);
    }
}

impl Toolbox {
    fn show_output(&self) {
        let h = self.edit[OUTPUT];
        let text = &self.draft.result;
        if self.rich.is_null() {
            set_text(h, text);
            return;
        }
        unsafe {
            // WM_SETREDRAW 恢复绘制会附带设置 WS_VISIBLE，不能改变值列表和二维码页的隐藏状态。
            let visible = GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_VISIBLE != 0;
            if visible {
                SendMessageW(h, WM_SETREDRAW, 0, 0);
            }
            SendMessageW(h, 0xcf, 0, 0);
            SendMessageW(h, WM_USER + 67, 0, if self.dark { 0x32251a } else { 0xffffff });
            SendMessageW(h, EM_SEL, 0, -1);
            SendMessageW(h, 0xc2, 0, wide(&text.replace('\n', "\r")).as_ptr() as isize);
            text_color(h, if self.dark { 0xffe1edfc } else { INK }, 4);
            // 只为小文档着色，大文档保留原生滚动、查找与选择能力，避免每个 token 都进入窗口过程。
            if !text.is_empty() && text.len() <= 64000 {
                let mut last = 0;
                let mut offset = 0usize;
                let mut count = 0;
                let mut style = |from: usize, to: usize, kind: usize| {
                    if count >= 650 || from < last {
                        return;
                    }
                    count += 1;
                    offset += text[last..from].encode_utf16().count();
                    let end = offset + text[from..to].encode_utf16().count();
                    let colors = if self.dark {
                        [0xff8cbcff, 0xff66ddb7, 0xffffb779, 0xffceacff, 0xffff9a9b]
                    } else {
                        [0xff1658b6, 0xff087351, 0xffb14e0b, 0xff7f36bc, 0xffb42336]
                    };
                    SendMessageW(h, EM_SEL, offset, end as isize);
                    text_color(h, colors[kind], 1);
                    offset = end;
                    last = to;
                };
                match self.selected {
                    Some(41) => {
                        if self.draft.mode == 1 {
                            for mt in regex::Regex::new(r"(?s)\[[+−].\]").unwrap().find_iter(text).take(650) {
                                style(mt.start(), mt.end(), if mt.as_str().starts_with("[+") { 1 } else { 4 })
                            }
                        } else {
                            let mut p = 0;
                            for line in text.split_inclusive('\n') {
                                if line.starts_with(['+', '−']) {
                                    style(p, p + line.len(), if line.starts_with('+') { 1 } else { 4 })
                                }
                                p += line.len()
                            }
                        }
                    }
                    Some(18 | 19 | 36 | 37 | 60) if self.selected != Some(19) || self.draft.mode == 1 => {
                        let re=regex::Regex::new(r#""(?:\\.|[^"\\])*"|-?[0-9]+(?:\.[0-9]+)?(?:[Ee][+-]?[0-9]+)?|\b(?:string|number|boolean|null|true|false|export|type|Array|public|private|static|class|return|this|void|String|Boolean|Long|List|Object|BigDecimal)\b"#).unwrap();
                        for mt in re.find_iter(text).take(650) {
                            let token = mt.as_str();
                            let kind = if token.starts_with('"') {
                                if text[mt.end()..].trim_start().starts_with(':') {
                                    0
                                } else {
                                    1
                                }
                            } else if token.starts_with(|c: char| c == '-' || c.is_ascii_digit()) {
                                2
                            } else {
                                3
                            };
                            style(mt.start(), mt.end(), kind)
                        }
                    }
                    Some(38 | 39) => {
                        let pattern = if self.selected == Some(39) {
                            r#"</?[\w:.~-]+|"[^"]*"|'[^']*'"#
                        } else {
                            r"(?i)'(?:''|[^'])*'|\b(?:SELECT|GROUP|FROM|WHERE|HAVING|BY|ORDER|DESC|ASC|LIMIT|UPDATE|SET|INSERT|INTO|VALUES|LEFT|RIGHT|INNER|OUTER|JOIN|ON|AS|CASE|WHEN|THEN|ELSE|END|AND|OR|IS|NULL|NOT|IN|UNION|ALL)\b"
                        };
                        for mt in regex::Regex::new(pattern).unwrap().find_iter(text).take(650) {
                            style(mt.start(), mt.end(), if mt.as_str().starts_with(['\'', '"']) { 1 } else { 0 })
                        }
                    }
                    _ => {}
                }
            }
            SendMessageW(h, EM_SEL, 0, 0);
            SendMessageW(h, 0xb7, 0, 0);
            SendMessageW(h, 0xcd, 0, 0);
            SendMessageW(h, 0xcf, 1, 0);
            if visible {
                SendMessageW(h, WM_SETREDRAW, 1, 0);
            }
            InvalidateRect(h, null(), 1);
        }
    }
}

/// 在隔离桌面直接打印窗体和可见原生编辑框，导出的是工具箱实际客户区，未采集用户桌面。
impl Toolbox {
    pub(super) fn snapshot(&self, path: &Path) -> io::Result<()> {
        let frame = self.frame.as_ref().ok_or_else(|| io::Error::other("工具箱尚未绘制"))?;
        let mut shot = Canvas::new(frame.w, frame.h)?;
        let dc = shot.screen_dc();
        unsafe {
            SendMessageW(self.h, WM_PRINTCLIENT_LOCAL, dc as usize, 4);
            let mut origin = POINT { x: 0, y: 0 };
            ClientToScreen(self.h, &mut origin);
            for &edit in &self.edit {
                if IsWindowVisible(edit) == 0 {
                    continue;
                }
                let r = pos(edit).shifted(-origin.x, -origin.y);
                let saved = SaveDC(dc);
                IntersectClipRect(dc, r.x, r.y, r.x + r.w, r.y + r.h);
                SetViewportOrgEx(dc, r.x, r.y, null_mut());
                SendMessageW(edit, WM_PRINT, dc as usize, 2 | 4 | 8 | 16);
                RestoreDC(dc, saved);
            }
            GdiFlush();
        }
        for p in shot.data() {
            *p |= 0xff000000
        }
        shot.save(path)
    }
    pub(super) fn visible(&self) -> bool {
        unsafe { IsWindowVisible(self.h) != 0 }
    }
}

/// 验收覆盖真实点击、搜索输入、窗口缩放和工作线程的返回路径，只使用合成内容。
pub(super) fn verify(app: &mut App, root: &Path, report: &mut fs::File) -> io::Result<()> {
    use crate::verify::{assert_ok, pump};
    use std::io::Write;
    fn click(app: &mut App, a: Action) -> io::Result<()> {
        let t = app.toolbox.as_ref().unwrap();
        let &(r, _) =
            t.hits.iter().find(|(_, b)| *b == a).ok_or_else(|| io::Error::other(format!("找不到工具控件 {a:?}")))?;
        let pt = |v: i32| (v as f32 * t.ratio).round() as i32;
        let lp = (pt(r.x + r.w / 2) | (pt(r.y + r.h / 2) << 16)) as isize;
        let h = t.h;
        for message in [WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP] {
            let event = MSG { hwnd: h, message, lParam: lp, ..unsafe { zeroed() } };
            assert_ok(app.event(&event)?, "工具控件消息未处理")?;
        }
        Ok(())
    }
    fn settle(app: &mut App) -> io::Result<()> {
        let start = Instant::now();
        pump(app, 36)?;
        while app.toolbox.as_ref().is_some_and(|t| t.busy() || t.job.is_some())
            && start.elapsed() < Duration::from_secs(7)
        {
            pump(app, 40)?
        }
        assert_ok(!app.toolbox.as_ref().unwrap().busy(), "工具箱结果等待超时")
    }
    let t = app.toolbox.as_ref().unwrap();
    let h = t.h;
    let frame = t.frame.as_ref().unwrap();
    let (display, _) = screen(pos(h).x + 100, pos(h).y + 100, true);
    assert_ok(
        t.visible()
            && unsafe { IsZoomed(h) != 0 && GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST == 0 }
            && frame.w * 10 >= display.w * 9
            && frame.h * 10 >= display.h * 8,
        "工具窗口未占满工作区或意外置顶",
    )?;
    writeln!(report, "独立工具箱客户区 {} × {}，实际编辑器与原面板位置独立", frame.w, frame.h)?;
    app.open_tools()?;
    assert_ok(app.toolbox.as_ref().unwrap().h == h, "工具窗口重复创建")?;
    app.toolbox.as_ref().unwrap().snapshot(&root.join("工具箱.png"))?;
    let mut visited = std::collections::HashSet::new();
    for g in 2..GROUPS.len() {
        click(app, Action::Group(g))?;
        loop {
            let t = app.toolbox.as_ref().unwrap();
            for &(b, a) in &t.hits {
                let top = t.hits.iter().rev().find(|(r, _)| r.hit(b.x + b.w / 2, b.y + b.h / 2)).map(|p| p.1);
                assert_ok(top == Some(a), &format!("目录命中重叠 {a:?}"))?;
                if let Action::Tool(i) = a {
                    visited.insert(i);
                }
            }
            if t.offset == 0 {
                t.snapshot(&root.join(format!("工具分类-{g}.png")))?
            }
            if t.offset + t.per_page >= t.list.len() {
                break;
            }
            click(app, Action::More(true))?;
        }
    }
    assert_ok(visited.len() == CARDS.len(), "工具目录有遗漏")?;
    click(app, Action::Group(0))?;
    click(app, Action::Star(18))?;
    click(app, Action::Group(1))?;
    assert_ok(
        app.toolbox.as_ref().unwrap().list.contains(&18) && records::load(root)?.favorite_tools.contains(&18),
        "收藏工具未保存",
    )?;
    click(app, Action::Tool(18))?;
    click(app, Action::Sample)?;
    settle(app)?;
    let t = app.toolbox.as_ref().unwrap();
    assert_ok(
        t.draft.result.contains("\n  \"project\": \"晾衣架\"") && get_text(t.edit[OUTPUT]) == t.draft.result,
        "JSON 字段或编辑框结果错误",
    )?;
    t.snapshot(&root.join("工具-JSON.png"))?;
    click(app, Action::Mode(1))?;
    settle(app)?;
    assert_ok(!app.toolbox.as_ref().unwrap().draft.result.contains('\n'), "JSON 压缩失败")?;
    let fields = app.toolbox.as_ref().unwrap().edit;
    // 多行框的 WM_SETTEXT 不发送 EN_CHANGE，使用可撤销的选区替换模拟真实编辑。
    unsafe {
        SendMessageW(fields[SOURCE], EM_SEL, 0, -1);
        SendMessageW(fields[SOURCE], 0xc2, 1, wide("{\r\n\"错误\":}").as_ptr() as isize);
    }
    settle(app)?;
    let t = app.toolbox.as_ref().unwrap();
    assert_ok(
        t.draft.invalid
            && t.draft.status.contains("第 2 行")
            && get_text(fields[SOURCE]).contains("错误")
            && get_text(fields[OUTPUT]).is_empty(),
        "错误提示、输入保留或旧结果失效异常",
    )?;
    click(app, Action::FocusError)?;
    let mut sel = 0u32;
    unsafe {
        SendMessageW(fields[SOURCE], 0xb0, (&mut sel as *mut u32) as usize, 0);
    }
    assert_ok(sel >= 3, "没有跳到 JSON 错误行")?;
    app.toolbox.as_ref().unwrap().snapshot(&root.join("工具-错误定位.png"))?;
    click(app, Action::NewDocument)?;
    assert_ok(get_text(fields[SOURCE]).is_empty(), "新文档沿用了其他文档的输入")?;
    click(app, Action::Sample)?;
    settle(app)?;
    click(app, Action::Document(0))?;
    settle(app)?;
    assert_ok(
        get_text(fields[SOURCE]).contains("错误") && app.toolbox.as_ref().unwrap().draft.invalid,
        "切换 JSON 文档覆盖了原文",
    )?;
    click(app, Action::Clear)?;
    click(app, Action::Restore)?;
    assert_ok(get_text(fields[SOURCE]).contains("错误"), "清空后恢复失败")?;
    click(app, Action::Back)?;
    click(app, Action::Star(18))?;
    click(app, Action::Group(0))?;
    for (id, file) in [(40, "正则"), (41, "对比"), (53, "二维码"), (26, "换算"), (19, "表格"), (25, "颜色")]
    {
        click(app, Action::Tool(id))?;
        if id == 40 {
            click(app, Action::Mode(2))?;
        }
        if id == 19 {
            click(app, Action::Mode(1))?;
        }
        click(app, Action::Sample)?;
        settle(app)?;
        let t = app.toolbox.as_ref().unwrap();
        assert_ok(!t.draft.invalid && !t.draft.result.is_empty(), &format!("窗口工具输出异常 {id}"))?;
        t.snapshot(&root.join(format!("工具-{file}.png")))?;
        if id == 53 {
            let image = t.image.as_ref().unwrap();
            assert_ok(paint::read_qr(image.qr_pixels()) == [t.draft.fields[0].clone()], "工具箱二维码生成回读不一致")?;
            image.save(&root.join("离线二维码.png"))?;
        }
        click(app, Action::Back)?;
    }
    click(app, Action::Tool(18))?;
    assert_ok(get_text(fields[SOURCE]).contains("错误"), "切换工具后输入丢失")?;
    click(app, Action::Mode(0))?;
    click(app, Action::Sample)?;
    settle(app)?;
    app.toolbox.as_ref().unwrap().snapshot(&root.join("工具-多文档.png"))?;
    click(app, Action::Find)?;
    set_text(fields[FIND], "name");
    pump(app, 30)?;
    click(app, Action::Next)?;
    let first = app.toolbox.as_ref().unwrap().find_pos;
    click(app, Action::Next)?;
    let second = app.toolbox.as_ref().unwrap().find_pos;
    assert_ok(first > 0 && second > first, "连续查找始终停在第一个匹配项")?;
    app.event(&MSG { hwnd: fields[FIND], message: WM_KEYDOWN, wParam: 13, ..unsafe { zeroed() } })?;
    assert_ok(app.toolbox.as_ref().unwrap().find_pos == first, "回车未循环到首个匹配项")?;
    click(app, Action::Prev)?;
    assert_ok(app.toolbox.as_ref().unwrap().find_pos == second, "上一处未循环到最后一个匹配项")?;
    assert_ok(unsafe { SendMessageW(fields[OUTPUT], 0xb0, 0, 0) } != 0, "查找未选中结果")?;
    click(app, Action::Find)?;
    click(app, Action::Collapse)?;
    assert_ok(unsafe { IsWindowVisible(fields[SEARCH_BOX]) == 0 }, "专注编辑未收起目录")?;
    let look = app.s.appearance;
    app.s.appearance = 1;
    app.paint()?;
    pump(app, 80)?;
    app.toolbox.as_ref().unwrap().snapshot(&root.join("工具-深色.png"))?;
    app.s.appearance = look;
    app.paint()?;
    click(app, Action::Back)?;

    // 读入本次窗口快照，使用已有无损编码器导出，并单独回读像素与摘要。
    app.direct_tool(4)?;
    app.toolbox.as_mut().unwrap().open_path(&root.join("离线二维码.png").to_string_lossy())?;
    settle(app)?;
    assert_ok(app.toolbox.as_ref().unwrap().draft.result == sample(53, 0).0, "识别工具与生成内容不一致")?;
    let input = root.join("工具箱.png");
    let original = fs::read(&input)?;
    app.direct_tool(2)?;
    // 构造真实 HDROP，经窗口过程和消息泵完成拖入。系统接管后由 drop_files 的 DragFinish 释放。
    unsafe {
        use windows_sys::Win32::System::Memory::*;
        let data = file_list(&[&input.to_string_lossy()]);
        let drop = GlobalAlloc(GMEM_MOVEABLE, data.len());
        if drop.is_null() {
            return Err(io::Error::last_os_error());
        }
        let block = GlobalLock(drop);
        if block.is_null() {
            GlobalFree(drop);
            return Err(io::Error::last_os_error());
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), block.cast(), data.len());
        GlobalUnlock(drop);
        SendMessageW(h, WM_DROPFILES, drop as usize, 0);
    }
    settle(app)?;
    set_text(fields[ARG], "640");
    settle(app)?;
    let t = app.toolbox.as_ref().unwrap();
    t.snapshot(&root.join("工具-图片调整.png"))?;
    let img = t.image.as_ref().ok_or_else(|| io::Error::other("图片预览缺失"))?;
    assert_ok(img.w == 640 && img.w > img.h, "未按长边等比缩放")?;
    click(app, Action::Mode(1))?;
    settle(app)?;
    let t = app.toolbox.as_ref().unwrap();
    let img = t.image.as_ref().ok_or_else(|| io::Error::other("旋转后图片丢失"))?;
    let copy = root.join("图片另存.webp");
    assert_ok(
        img.h == 640 && img.save_copy(&input, Some(&input.to_string_lossy())).is_err(),
        "图片旋转或覆盖拦截异常",
    )?;
    img.save_copy(&copy, Some(&input.to_string_lossy()))?;
    let restored = Canvas::load(&copy.to_string_lossy(), 800)?;
    assert_ok(restored.pixels() == img.pixels() && fs::read(&input)? == original, "另存有损或动了源文件")?;
    app.direct_tool(30)?;
    let expect = update::digest(&original)?;
    set_text(fields[ARG], &expect);
    pump(app, 35)?;
    app.toolbox.as_mut().unwrap().open_path(&input.to_string_lossy())?;
    settle(app)?;
    assert_ok(app.toolbox.as_ref().unwrap().draft.result.ends_with("校验一致"), "文件摘要与预期不一致")?;
    let text_path = root.join("例子.txt");
    save_text(&text_path, "上海\n杭州\n成都")?;
    app.direct_tool(60)?;
    click(app, Action::Sample)?;
    settle(app)?;
    let t = app.toolbox.as_ref().unwrap();
    assert_ok(
        t.draft.result.contains("public class Root") && t.draft.result.contains("java.util.List<"),
        "Java 类推断失败",
    )?;
    save_text(&root.join("Root.java"), &t.draft.result)?;
    t.snapshot(&root.join("工具-Java.png"))?;
    let code = t.draft.result.clone();
    app.forward_result(17)?;
    settle(app)?;
    assert_ok(get_text(fields[SOURCE]) == code && !get_text(fields[OUTPUT]).is_empty(), "工具之间直接传递结果失败")?;
    writeln!(report, "通过 生成 Java 源码并直接送到字数统计，无需剪贴板")?;
    app.direct_tool(52)?;
    let t = app.toolbox.as_mut().unwrap();
    t.open_path(&text_path.to_string_lossy())?;
    t.render()?;
    click(app, Action::Run)?;
    settle(app)?;
    let chosen = app.toolbox.as_ref().unwrap().draft.result.clone();
    assert_ok(["上海", "杭州", "成都"].contains(&chosen.as_str()), "随机结果超出给定范围")?;
    app.direct_tool(22)?;
    app.direct_tool(52)?;
    assert_ok(app.toolbox.as_ref().unwrap().draft.result == chosen, "切换页面后抽签结果被重新生成")?;
    app.direct_tool(18)?;
    let t = app.toolbox.as_ref().unwrap();
    let split = t.hits.iter().find(|p| p.1 == Action::Split).unwrap().0;
    let k = t.ratio;
    let was = pos(fields[SOURCE]);
    for (message, dx) in [(WM_LBUTTONDOWN, 0), (WM_MOUSEMOVE, 70), (WM_LBUTTONUP, 70)] {
        let lp = ((((split.y + 30) as f32 * k) as i32) << 16) | (((split.x + 6 + dx) as f32 * k) as i32);
        app.event(&MSG { hwnd: h, message, lParam: lp as isize, ..unsafe { zeroed() } })?;
    }
    assert_ok(pos(fields[SOURCE]).w > was.w && pos(fields[OUTPUT]).x > was.x + was.w, "拖动分栏后编辑框未跟随")?;
    click(app, Action::Back)?;
    writeln!(
        report,
        "通过 文件读取、HDROP 拖入、限制长边、旋转、无损 WebP 回读、禁止覆盖、摘要校验、抽签结果留存和分栏拖动"
    )?;
    set_text(fields[SEARCH_BOX], "日期计算");
    pump(app, 50)?;
    assert_ok(app.toolbox.as_ref().unwrap().list == [48], "工具搜索失败")?;
    app.event(&MSG { hwnd: fields[SEARCH_BOX], message: WM_KEYDOWN, wParam: 13, ..unsafe { zeroed() } })?;
    click(app, Action::Sample)?;
    settle(app)?;
    assert_ok(app.toolbox.as_ref().unwrap().draft.result.contains("364 天"), "日历计算不准确")?;
    unsafe {
        ShowWindow(h, SW_RESTORE);
        SetWindowPos(
            h,
            null_mut(),
            display.x + 8,
            display.y + 8,
            1000.min(display.w),
            680.min(display.h),
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
    pump(app, 80)?;
    assert_ok(
        unsafe { IsWindowVisible(fields[OUTPUT]) == 0 }
            && app.toolbox.as_ref().unwrap().hits.iter().any(|p| p.1 == Action::CopyPart(0)),
        "窄窗口分行结果被隐藏编辑框遮挡",
    )?;
    app.toolbox.as_ref().unwrap().snapshot(&root.join("工具-窄窗口.png"))?;
    click(app, Action::Back)?;
    set_text(fields[SEARCH_BOX], "");
    pump(app, 50)?;
    // 搜索框有内容时显示清除按钮，空白时才显示占位提示和快捷键。
    app.toolbox.as_ref().unwrap().snapshot(&root.join("工具-窄目录.png"))?;
    click(app, Action::Group(5))?;
    if !app.toolbox.as_ref().unwrap().hits.iter().any(|(_, a)| *a == Action::Tool(55)) {
        click(app, Action::More(true))?;
    }
    click(app, Action::Tool(55))?;
    click(app, Action::Run)?;
    pump(app, 150)?;
    click(app, Action::Lap)?;
    click(app, Action::Run)?;
    let clock = &app.toolbox.as_ref().unwrap().clocks[0];
    assert_ok(clock.start.is_none() && clock.laps.len() == 1 && !clock.elapsed.is_zero(), "秒表暂停或分段失败")?;
    click(app, Action::Reset)?;
    app.direct_tool(56)?;
    set_text(fields[NUMBER], "1");
    pump(app, 40)?;
    click(app, Action::Run)?;
    pump(app, 1380)?;
    assert_ok(app.toolbox.as_ref().unwrap().clocks[1].ended, "倒计时到期后仍然运行")?;

    // 不启动系统程序或读取交互剪贴板。编辑剪贴板在独立窗口站验收。
    let mut pages = 0;
    let mut variants = 0;
    for (id, (_, _, label, _, _)) in CARDS.iter().enumerate() {
        if shortcut(id) || id == 12 {
            continue;
        }
        app.direct_tool(id)?;
        pages += 1;
        let t = app.toolbox.as_mut().unwrap();
        t.cancel();
        for mode in 0..modes(id).len().max(1) {
            t.draft.mode = mode;
            t.render()?;
            variants += 1;
            let frame = t.frame.as_ref().unwrap();
            let mut origin = POINT { x: 0, y: 0 };
            unsafe {
                ClientToScreen(h, &mut origin);
            }
            let visible = t
                .edit
                .iter()
                .filter(|&&e| unsafe { IsWindowVisible(e) != 0 })
                .map(|&e| pos(e).shifted(-origin.x, -origin.y))
                .collect::<Vec<_>>();
            for (i, e) in visible.iter().enumerate() {
                assert_ok(
                    e.x >= 0 && e.y >= 0 && e.w > 0 && e.h > 0 && e.x + e.w <= frame.w && e.y + e.h <= frame.h,
                    &format!("编辑框越界 {label} {mode} {e:?}"),
                )?;
                for other in &visible[..i] {
                    assert_ok(
                        e.x >= other.x + other.w
                            || other.x >= e.x + e.w
                            || e.y >= other.y + other.h
                            || other.y >= e.y + e.h,
                        &format!("编辑框重叠 {label} {mode}"),
                    )?;
                }
            }
            for (box_, act) in &t.hits {
                let x = box_.x + box_.w / 2;
                let y = box_.y + box_.h / 2;
                let target = t.hits.iter().rev().find(|(b, _)| b.hit(x, y)).map(|(_, a)| a);
                let dx = (x as f32 * t.ratio) as i32;
                let dy = (y as f32 * t.ratio) as i32;
                assert_ok(
                    target == Some(act) && !visible.iter().any(|r| r.hit(dx, dy)) && frame.area().hit(dx, dy),
                    &format!("控件无法操作 {label} {mode} {act:?} 目标 {target:?}"),
                )?;
            }
        }
    }
    writeln!(report, "通过 小窗口下 {pages} 个工作页、{variants} 种模式的输入区边界、互斥和按钮中心命中")?;
    app.event(&MSG { hwnd: h, message: CLOSE, ..unsafe { zeroed() } })?;
    assert_ok(
        app.toolbox.is_none() && unsafe { IsWindow(h) == 0 && IsWindow(fields[SOURCE]) == 0 },
        "工具箱关闭仍有残留编辑框",
    )?;
    writeln!(report,"通过 {} 个入口显示和命中、单实例、收藏、搜索、双栏转换、自动处理、失败清空旧结果、切换草稿、恢复、查找、二维码回读、计时器和资源释放",visited.len())
}

/// 仅由隔离窗口站验收调用，使用真实系统编辑框粘贴本次生成的合成内容。
pub(super) fn verify_clip(app: &mut App, paste: impl Fn() -> String) -> io::Result<()> {
    use crate::verify::{assert_ok, pump};
    fn wait(app: &mut App) -> io::Result<()> {
        let t = Instant::now();
        pump(app, 30)?;
        while app.toolbox.as_ref().unwrap().busy() && t.elapsed() < Duration::from_secs(9) {
            pump(app, 35)?
        }
        assert_ok(!app.toolbox.as_ref().unwrap().busy(), "处理未结束")
    }
    let sample = "临时示例\r\n临时示例\r\n第二行";
    assert_ok(copy_text(app.h, sample), "写入隔离样例失败")?;
    app.direct_tool(12)?;
    wait(app)?;
    let h = app.toolbox.as_ref().unwrap().h;
    assert_ok(
        get_text(app.toolbox.as_ref().unwrap().edit[SOURCE]) == "临时示例\n临时示例\n第二行",
        "编辑剪贴板初值不一致",
    )?;
    app.tools_action(Action::Mode(2))?;
    wait(app)?;
    app.tools_action(Action::KeepNote(false))?;
    assert_ok(
        paste() == sample && app.s.texts.iter().any(|n| n.content == "临时示例\r\n第二行"),
        "仅保存改写了剪贴板或没有存入信封",
    )?;
    app.tools_action(Action::KeepNote(true))?;
    assert_ok(paste() == "临时示例\r\n第二行", "保存并复制内容错误")?;
    app.direct_tool(22)?;
    app.tools_action(Action::Paste)?;
    wait(app)?;
    app.tools_action(Action::Use)?;
    wait(app)?;
    app.tools_action(Action::Copy)?;
    assert_ok(paste() == "临时示例\r\n第二行", "用作输入未按正确方向解码")?;
    app.direct_tool(26)?;
    app.tools_action(Action::Sample)?;
    wait(app)?;
    app.tools_action(Action::CopyPart(1))?;
    assert_ok(paste() == "175", "单行复制混入标签或错误单位")?;
    app.direct_tool(53)?;
    app.tools_action(Action::Sample)?;
    wait(app)?;
    app.tools_action(Action::Copy)?;
    assert_ok(
        unsafe {
            IsClipboardFormatAvailable(8) != 0 || IsClipboardFormatAvailable(RegisterClipboardFormatW(w!("PNG"))) != 0
        },
        "二维码未交给图片剪贴板",
    )?;
    assert_ok(copy_text(app.h, "两行文字\r\n剪贴板编辑"), "未能恢复测试站剪贴板所有者")?;
    app.event(&MSG { hwnd: h, message: CLOSE, ..unsafe { zeroed() } })?;
    Ok(())
}

/// 连续打开关闭并切换运行中的任务。输入来自合成文本，实际文件和剪贴板不参与。
pub(super) fn stress_tools(app: &mut App, report: &mut fs::File) -> io::Result<()> {
    use crate::verify::{assert_ok, memory, pump};
    use std::io::Write;
    let mut base = (0, 0, 0);
    let start = Instant::now();
    let state = fs::read(app.root.join("state.json"))?;
    for i in 0..36 {
        app.direct_tool(18)?;
        let t = app.toolbox.as_mut().unwrap();
        let h = t.h;
        t.act(Action::Sample)?;
        t.act(Action::Tool(21))?;
        t.replace_source(format!("sample {i}+中文"));
        t.act(Action::Run)?;
        let limit = Instant::now() + Duration::from_secs(7);
        loop {
            pump(app, 25)?;
            if !app.toolbox.as_ref().unwrap().busy() {
                break;
            }
            if Instant::now() >= limit {
                return Err(io::Error::other("切换工具后未返回结果"));
            }
        }
        let t = app.toolbox.as_mut().unwrap();
        assert_ok(t.draft.result == format!("sample%20{i}%2B%E4%B8%AD%E6%96%87"), "过期任务覆盖了当前输出")?;
        if i == 2 {
            let started = Instant::now();
            t.act(Action::Tool(13))?;
            t.replace_source("first test row\n测试重复行\n".repeat(18000));
            assert_ok(!t.busy() && get_text(t.edit[SOURCE]) == t.draft.fields[0], "大文本被截断或误触发自动运行")?;
            let len = t.draft.fields[0].len();
            t.act(Action::Run)?;
            let deadline = Instant::now() + Duration::from_secs(15);
            while app.toolbox.as_ref().unwrap().busy() && Instant::now() < deadline {
                pump(app, 50)?
            }
            let t = app.toolbox.as_mut().unwrap();
            assert_ok(t.draft.result == "first test row\n测试重复行", "大文本被截断或去重错误")?;
            writeln!(
                report,
                "合成文本 {len} 字节、36,000 行导入与去重共 {} ms，关闭自动处理",
                started.elapsed().as_millis()
            )?;
        }
        if i == 1 {
            let t = app.toolbox.as_mut().unwrap();
            t.act(Action::Tool(16))?;
            t.replace_source("alpha\nBeta\n测试\n".repeat(1800));
            t.act(Action::Run)?;
            let until = Instant::now() + Duration::from_secs(10);
            while app.toolbox.as_ref().unwrap().busy() && Instant::now() < until {
                pump(app, 40)?
            }
            let t = app.toolbox.as_ref().unwrap();
            assert_ok(
                get_text(t.edit[OUTPUT]) == "ALPHA\nBETA\n测试\n".repeat(1800),
                "原生编辑器返回时丢字、换行或截断",
            )?;
            writeln!(report, "通过 大结果原生编辑框 5,400 行逐字回读，包含末尾换行与中文")?;
        }
        if i == 3 {
            let t = app.toolbox.as_mut().unwrap();
            t.act(Action::Tool(18))?;
            t.act(Action::Sample)?;
            t.act(Action::Cancel)?;
            pump(app, 240)?;
            let t = app.toolbox.as_ref().unwrap();
            assert_ok(
                !t.busy() && t.draft.result.is_empty() && t.draft.status == "操作已取消",
                "取消后旧任务重新显示",
            )?;
        }
        app.event(&MSG { hwnd: h, message: CLOSE, ..unsafe { zeroed() } })?;
        pump(app, 12)?;
        if i == 3 || i == 19 || i == 35 {
            unsafe {
                let p = GetCurrentProcess();
                let mut handles = 0;
                if GetProcessHandleCount(p, &mut handles) == 0 {
                    return Err(io::Error::last_os_error());
                }
                let used = (GetGuiResources(p, GR_GDIOBJECTS), GetGuiResources(p, GR_USEROBJECTS), handles);
                if i == 3 {
                    base = used
                }
                let (ws, committed) = memory();
                writeln!(
                    report,
                    "第 {} 次关闭后 GDI、USER、进程句柄 {:?}，工作集 {ws} KiB，私有提交 {committed} KiB",
                    i + 1,
                    used
                )?;
                assert_ok(
                    used.0 > 0 && used.1 > 0 && used.0 <= base.0 + 5 && used.1 <= base.1 + 5 && used.2 <= base.2 + 8,
                    "工具箱关闭后句柄异常增长",
                )?;
            }
        }
    }
    assert_ok(fs::read(app.root.join("state.json"))? == state, "临时工具内容写入设置")?;
    writeln!(
        report,
        "通过 36 次工具箱创建和销毁、运行中切换、取消及输入不写盘，用时 {:.1} 秒",
        start.elapsed().as_secs_f32()
    )
}

/// Windows OCR 可用时由专项验收调用，不给未安装语言包的电脑增加启动依赖。
pub(super) fn verify_ocr(app: &mut App, path: &str) -> io::Result<()> {
    app.direct_tool(3)?;
    app.toolbox.as_mut().unwrap().open_path(path)?;
    let until = Instant::now() + Duration::from_secs(40);
    while app.toolbox.as_ref().unwrap().busy() && Instant::now() < until {
        crate::verify::pump(app, 50)?
    }
    let t = app.toolbox.as_ref().unwrap();
    let text = get_text(t.edit[OUTPUT]).split_whitespace().collect::<String>();
    crate::verify::assert_ok(
        t.image.is_some() && text.contains("截图") && text.contains("2026"),
        "工具箱 OCR 图片预览或文字错误",
    )?;
    t.snapshot(&app.root.join("工具-提字.png"))?;
    app.toolbox = None;
    Ok(())
}
