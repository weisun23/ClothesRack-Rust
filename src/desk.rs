//! 挂架、历史与偏好。绘制和命中共用矩形，避免多杆或高缩放时指针落到相邻行。
use crate::{model::*, paint::*};
use std::{
    collections::{HashMap, HashSet},
    io,
    path::Path,
};
use windows_sys::Win32::Graphics::GdiPlus::PointF;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum Page {
    #[default]
    Hidden,
    Rack,
    Home,
    Images,
    Texts,
    Search,
    Settings,
    Themes,
    Scenes,
    Tools,
    Pins,
    Storage,
    Activity,
    Editor,
    Long,
}
impl Page {
    /// 侧栏的页面共用主面板，快速搜索由独立的显示状态区分。
    pub fn is_panel(self) -> bool {
        matches!(
            self,
            Self::Home
                | Self::Images
                | Self::Texts
                | Self::Search
                | Self::Settings
                | Self::Themes
                | Self::Scenes
                | Self::Pins
                | Self::Storage
                | Self::Activity
        )
    }
}
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum Act {
    #[default]
    None,
    Go(Page),
    Utility(usize),
    ImageTools,
    Compare(usize),
    CancelFiles,
    Presentation,
    ShareGuard,
    ClipPause,
    IgnoreWords,
    Separator,
    Template,
    Sidebar,
    ResizePanel,
    Quit,
    Close,
    Add,
    Note,
    EditNote(usize),
    NotePreview(usize),
    Backup,
    RestoreRecords,
    Activity(usize),
    QuickText,
    Sensitive,
    Range(usize),
    ResetTab,
    ResetAll,
    Diagnostics,
    Conflicts,
    ClearKey(usize),
    SettingResult(usize),
    Changes,
    Portable,
    RepairLinks,
    Language,
    HomeSetup,
    Guide,
    DismissGuide,
    RecentActions,
    OcrCache,
    Usage,
    Disk(usize),
    DiskRow(usize),
    DiskPick(usize),
    Releases,
    PreviousVersion,
    CheckSignature,
    Tour(usize),
    License,
    Format,
    RecoverDraft,
    Exclude,
    Plain,
    Sequence,
    Find,
    Launcher,
    Launch(usize),
    QuickView(usize),
    DeckKey(u8),
    QuickFilter(usize),
    DropTool(usize),
    Automate,
    Workspace(u32),
    Explorer,
    Resources,
    Lane(usize),
    LaneStep(i32),
    SendTool,
    Minimize,
    ToolRecovery,
    Trash,
    Visual,
    VisualChoice(usize),
    RackFocus,
    RackPick(usize),
    Fan(usize, usize),
    Categories,
    Ink,
    Stroke,
    Recent(usize),
    Seam,
    JoinEdit,
    ScrollDirection,
    JoinShift(i32),
    ClipboardText,
    Eyedropper,
    Link,
    File,
    Folder,
    Pin,
    Capture,
    Delay,
    Lock,
    Focus,
    Row(usize),
    Card(usize, usize),
    Clip(usize, usize),
    Remove(usize, usize),
    Theme(usize),
    Series(usize, usize),
    CurrentTheme,
    ThemeLink,
    ThemeOptions,
    Studio(usize),
    FollowSeasons,
    LineStyle,
    LineChoice(usize),
    Animation,
    Switch(usize),
    Number(usize),
    Scene(usize),
    SceneMenu(usize),
    AddScene,
    Query,
    Prev,
    Next,
    Select(usize),
    Entry(usize),
    SelectAll,
    SelectPage,
    Hang,
    Delete,
    Forget,
    Target,
    Date,
    Undo,
    Redo,
    Export,
    Import,
    Migrate,
    Root,
    Key,
    CaptureKey,
    Binding(usize),
    EnableKeys,
    ResetKeys,
    PinSelection,
    Width(i32),
    Bold,
    Preferences(usize),
    Appearance,
    Customize,
    DragAction(usize),
    ShotTime,
    ShotActions,
    MinimalRack,
    FavoriteSettings,
    SmartClip,
    Protection,
    Redact,
    FileClips,
    HoverTime,
    HideTime,
    PreviewSample,
    PreviewMode,
    Retention(bool),
    KeepDays(u32),
    KeepCount(usize),
    SaveRetention,
    CancelRetention,
    Star(usize),
    Favorites,
    Pending,
    ViewMode,
    MergeNotes,
    ClearFilters,
    SearchKind,
    SavedSearch,
    Annotate,
    Flag,
    Alarm,
    ScrollList,
    Ocr,
    Table,
    Cover,
    Review,
    Translate,
    NextRegion,
    Combine(bool),
    Qr,
    Newest,
    Auto,
    Speed,
    Collapse,
    BarDrag,
    ScrollDrag,
    Trim,
    RestoreLong,
    Toolbar,
    Copy,
    Save,
    Mark(usize),
    Color(usize),
    UndoMark,
    RedoMark,
    Scroll,
    Pause,
    Effect(usize),
    Slider,
    Apply,
    Opacity,
    Edit,
    Autostart,
    PinMenu,
    PinOp(usize),
    CheckPin(usize),
    LocatePin(usize),
    Filters,
    Print,
    Quick,
    More,
    Size,
    RotateText,
    Finish,
    Reset,
    Tool(usize),
    Display,
    Update,
    Days,
    Hide,
    Destroy,
    PinColor,
    LockPosition,
    History(i32),
}
/// 一个表同时驱动分类、搜索、悬停说明与单项重置，保留原有开关编号。
pub const DRAG_ACTIONS: [&str; 4] = ["拖给外部应用", "贴到桌面", "复制到剪贴板", "不执行"];
pub const TABS: [&str; 10] = ["常规", "挂架", "截图", "贴图", "快捷键", "存储", "关于与更新", "剪贴板", "隐私", "鼠标"];
pub const TAB_ORDER: [usize; 10] = [0, 1, 9, 2, 3, 7, 4, 5, 8, 6];
pub const SIDEBAR_FOLD: i32 = 108;
pub const VIEW_NAMES: [&str; 7] = ["小图", "标准", "大图", "列表", "瀑布流·小", "瀑布流", "瀑布流·大"];
pub const SEARCH_KINDS: [&str; 5] = ["全部类型", "图片", "文字", "文件和文件夹", "网页"];
pub const GRID_COLS: [usize; 7] = [5, 4, 3, 1, 5, 4, 3];
pub const VIEW_SIZES: [usize; 7] = [20, 12, 6, 6, 20, 12, 6];
/// 保留旧版 0～3 的日期编号。图片、便签、搜索共用一个时间筛选。
pub const PERIODS: [&str; 7] = ["全部时间", "今天", "近 7 天", "近 30 天", "昨天", "本周其他", "更早"];
pub const FLAGS: [(&str, &str, usize); 32] = [
    ("图片复制提醒", "成功复制图片时在右下角提示。", 7),
    ("文字复制提醒", "仅控制成功提醒，失败始终提示。", 7),
    ("收集剪贴板图片", "自动将新复制的图片保存到本机。", 7),
    ("收集剪贴板文字", "重复内容移到最前，专注时暂停。", 7),
    ("自动挂上新图", "将新截图挂到当前场景的默认杆。", 1),
    ("监听系统截图目录", "从 Windows 截图目录收集新增图片。", 0),
    ("悬停大图预览", "停在缩略图上看大图，文件预览需单独开启。", 1),
    ("点击外部收起", "单击挂架之外的空白区域时收起。", 1),
    ("屏幕上沿触发", "关闭后仍可通过托盘或快捷键展开。", 1),
    ("双击图片打开", "双击挂件时用默认程序打开原图。", 9),
    ("显示图片篮子", "在挂架右侧显示图片篮子。", 1),
    ("显示文字信封", "在挂架右侧显示文字信封。", 1),
    ("单击图片复制", "启用双击打开时，单击稍后复制。", 9),
    ("单击文件打开", "单击文件、文件夹或快捷方式时打开目标。", 9),
    ("导入时保存副本", "添加外部图片时在本机资料目录保留副本。", 5),
    ("开机启动", "登录 Windows 后自动在托盘运行。", 0),
    ("框选十字线", "框选时显示横向和纵向参考线。", 2),
    ("框选放大镜", "显示像素和色值，按 Alt 临时显示。", 2),
    ("截图后快捷预览", "悬停保留操作卡，可编辑或贴图。", 2),
    ("静止时隐藏工具栏", "鼠标移到贴图上即可重新显示。", 3),
    ("长按图片进入编辑", "长按图片编辑并另存，保留原图。", 9),
    ("允许外部拖出", "从挂架或图片篮子拖到其他应用。", 9),
    ("上沿横向滑动", "关闭后停靠上沿即可展开；也可将触发距离调到 0。", 1),
    ("自动检查更新", "启动后检查新版，下载与安装分别征求确认。", 6),
    ("紧凑工具栏", "基础标注常驻，其他工具见「…」。", 2),
    ("异常退出恢复", "仅暂存选区，完成或取消即清除。", 2),
    ("首页最近截图", "显示最近三张截图，专注时隐藏。", 8),
    ("首页常用文字", "显示三条收藏文字的标题或首行。", 8),
    ("贴图边缘吸附", "靠近屏幕或贴图自动对齐，Alt 暂停。", 3),
    ("点击别处关闭通知", "点击卡片以外的位置立即关闭。", 2),
    ("单击立即复制", "图片和列表生效，挂架便签单击编辑。", 9),
    ("显示工具箱", "在默认杆右侧常驻工具箱入口。", 1),
];
pub const NUMBERS: [(&str, &str); 8] = [
    ("触发距离", "按当前屏幕宽度的百分比计算，0 表示停靠触发。"),
    ("预览占屏", "挂架大图占工作区的最大比例。"),
    ("悬停放大", "鼠标移到缩略图上时的放大比例。"),
    ("最小宽度", "挂件多时缩略图允许缩小到的宽度。"),
    ("最大宽度", "挂件少时缩略图允许放大的宽度。"),
    ("杆间距", "调整相邻挂杆的垂直间隔，拖放落点同步变化。"),
    ("不透明度", "只影响挂架和挂件，不影响设置窗口。"),
    ("上沿高度", "屏幕顶部触发带的高度，按像素设置。"),
];
pub const OPTIONS: &[(usize, Act, &str, &str)] = &[
    (0, Act::Language, "界面语言", "简体中文与英文。"),
    (0, Act::HomeSetup, "首页快捷入口", "选择三项常用操作。"),
    (0, Act::Changes, "查看已改偏好", "对照默认值，点击任意一项跳转。"),
    (0, Act::Appearance, "界面外观", "浅色、深色或跟随 Windows。"),
    (0, Act::Display, "显示器与上沿响应", "选择挂架显示器，可逐屏关闭上沿响应。"),
    (0, Act::Go(Page::Themes), "外观材质", "预览全架材质，点击保存。"),
    (8, Act::Protection, "敏感内容定时清除", "只清除仍未变化的敏感文字，默认关闭。"),
    (8, Act::Redact, "截图脱敏规则", "管理本机正则，按需逐项复核。"),
    (7, Act::SmartClip, "智能分类与建议", "识别格式，自动为新收集的文字分类。"),
    (7, Act::FileClips, "文件复制收藏", "仅手动收藏当前复制的文件路径。"),
    (2, Act::ShotActions, "截图卡片操作", "选择三个常用按钮，可用翻译、脱敏或转表格。"),
    (2, Act::ShotTime, "截图通知时长", "鼠标停在卡片时暂停，移开后重新计时。"),
    (9, Act::DragAction(0), "左键拖出", "拖向外部应用、桌面贴图或复制内容。"),
    (9, Act::DragAction(1), "右键拖出", "只点右键仍打开原菜单，拖出后按落点操作。"),
    (1, Act::HoverTime, "预览延迟", "停留后显示大图，设为 0 可以立即显示。"),
    (1, Act::HideTime, "自动收起", "离开挂架和预览后等待的时间。"),
    (9, Act::Animation, "动画与速度", "减少动态效果、自定义动画速度和清空特效。"),
    (1, Act::PreviewMode, "位置与文件预览", "预览位置、文本、表格、PDF、视频与网址。"),
    (1, Act::PreviewSample, "试试预览", "用示例图演示当前大图预览效果。"),
    (2, Act::Customize, "自定义截图工具栏", "拖动图标排序，也可隐藏扩展工具。"),
    (2, Act::Speed, "自动滚动速度", "长截图自动滚动的间隔，支持慢、中、快。"),
    (2, Act::Format, "取色格式", "设置 C 和吸管复制的色值格式，Shift+C 始终复制 RGB。"),
    (2, Act::RecoverDraft, "找回未完成截图", "异常退出后打开上次保存的框选画面。"),
    (3, Act::PinMenu, "贴图管理", "排列、收纳或恢复本组贴图。"),
    (3, Act::Go(Page::Images), "从图片篮子批量钉图", "先选择多张图片，再点钉图。"),
    (5, Act::Retention(true), "图片篮子保留", "按加入时间整理全部图片记录，保留原图。"),
    (5, Act::Retention(false), "文字信封保留", "按最近收集时间清理，保留置顶和收藏文字。"),
    (5, Act::Backup, "每日备份", "默认关闭。开启后保留最近 7 份配置和记录。"),
    (5, Act::Activity(0), "操作历史", "查看本次运行的整理、导出与恢复。"),
    (5, Act::RestoreRecords, "恢复记录与备份", "仅补回缺失记录，图片原件需先从回收站还原。"),
    (5, Act::Export, "备份配置", "导出 JSON，包含文字及图片路径。"),
    (5, Act::Import, "导入备份", "从 JSON 恢复资料和偏好，导入前需要确认。"),
    (5, Act::Migrate, "迁移 1.x 资料", "从本地旧版导入资料，保留原始文件。"),
    (5, Act::Root, "数据目录", "打开本机资料所在文件夹。"),
    (5, Act::Portable, "迁移与便携偏好", "导出或导入不含记录的偏好，或复制本地原件和贴图。"),
    (5, Act::RepairLinks, "修复失效路径", "在指定目录中按同名匹配失效挂件。"),
    (5, Act::Usage, "存储管理", "查看磁盘用量、无引用截图、相似图和回收站"),
    (6, Act::Update, "检查更新", "查询正式版，可查看进度并重试。"),
    (6, Act::CheckSignature, "版本与签名", "离线检查 Windows 签名和本机文件的 SHA-256。"),
    (6, Act::PreviousVersion, "恢复旧版…", "先备份资料，再下载并校验 4.7.2 安装器。"),
    (6, Act::Releases, "发布记录", "查看版本日志、常见问题或 GitHub 发布页。"),
    (6, Act::License, "开源许可", "查看本版本随附的第三方许可。"),
    (6, Act::Diagnostics, "运行诊断", "查看运行状态，可导出不包含个人内容的报告。"),
    (0, Act::Visual, "配色、字号与密度", "设置强调色、文字大小和紧凑视图。"),
    (0, Act::Explorer, "资源管理器右键", "可按需添加晾衣架菜单和文件常用动作。"),
    (0, Act::Automate, "自动化与触发角", "工作场景、时段切换、游戏与会议、按应用暂停快捷键。"),
    (0, Act::Resources, "内存与缓存", "查看各功能缓冲区，调整空闲释放时间。"),
    (0, Act::QuickView(1), "键位直达", "将工具、文件和应用绑定到本场景的键位。"),
    (0, Act::ResetAll, "恢复默认偏好", "保留资料、收藏和登录启动。"),
    (8, Act::OcrCache, "本地文字识别索引", "重启后也能搜索已识别的图片。"),
    (8, Act::Sensitive, "敏感文字过滤", "跳过常见验证码和密码，可能漏判。"),
    (8, Act::Exclude, "排除应用", "按进程名排除自动收集，多个名字用逗号分开。"),
    (7, Act::Plain, "转为纯文本", "保留文字，移除剪贴板富文本格式。"),
    (7, Act::Find, "快速搜索", "用浮窗搜索文字、图片与挂件。"),
    (7, Act::ClipboardText, "编辑当前剪贴板", "编辑后可仅保存或保存并复制。"),
    (7, Act::QuickText, "常用文字", "从收藏中快速复制或粘贴。"),
    (7, Act::Template, "新建常用模板", "使用时填写变量，日期与时间自动替换。"),
    (7, Act::Separator, "合并复制分隔符", "支持自定义文字、换行与制表符。"),
    (7, Act::ClipPause, "暂停自动收集", "暂停后不补收期间的剪贴板内容。"),
    (8, Act::IgnoreWords, "不收集的字词", "按原文匹配，每行一个。"),
    (8, Act::ToolRecovery, "工具工作恢复", "在本机保存工具输入，关闭后清除暂存。"),
    (5, Act::Trash, "记录回收站", "可选保留期，默认关闭，不改变 Windows 回收站。"),
    (9, Act::RackFocus, "单杆专注", "只显示当前杆的挂件，其他杆保留名称。"),
    (8, Act::ShareGuard, "共享时保护", "检测系统演示状态、远程协助或自选会议应用，自动隐藏内容。"),
    (8, Act::Presentation, "演示模式", "隐藏贴图和挂架，暂停收集。从托盘退出。"),
];
pub fn switch_action(i: usize) -> Act {
    if i == 15 {
        Act::Autostart
    } else {
        Act::Switch(i)
    }
}

pub const ACCENTS: [(&str, u32); 6] =
    [("海蓝", 0), ("松绿", 0x047b69), ("鸢紫", 0x7146c7), ("胭脂", 0xb13768), ("琥珀", 0xac510e), ("石墨", 0x405369)];
pub const FONT_SCALES: [i32; 5] = [90, 95, 100, 110, 115];
pub const HOME: [(Act, &str, usize, usize); 11] = [
    (Act::Capture, "区域截图", 1, 0),
    (Act::Scroll, "滚动长截图", 4, 6),
    (Act::Pin, "剪贴板贴图", 3, 1),
    (Act::Find, "快速搜索", 19, 5),
    (Act::PinMenu, "贴图管理", 10, 1),
    (Act::QuickText, "常用文字", 16, 4),
    (Act::Go(Page::Tools), "工具箱", 99, 3),
    (Act::Go(Page::Images), "图片篮子", 99, 1),
    (Act::Utility(5), "屏幕取色", 5, 0),
    (Act::Go(Page::Texts), "文字信封", 99, 4),
    (Act::Launcher, "快捷启动", 21, 5),
];

/// 搜索结果与偏好差异列表沿用同一份值描述。排除名单和自定义分隔符只显示状态，不泄露正文。
pub fn setting_value(s: &State, startup: bool, a: Act) -> String {
    let on = |v: bool| if v { "开启" } else { "关闭" }.to_string();
    match a {
        Act::Switch(i) => on(flags(s, startup)[i]),
        Act::Autostart => on(startup),
        Act::Number(i) | Act::Range(i) => {
            format!("{} {}", s.number(i).0, if matches!(i, 0..=2 | 6) { "%" } else { "px" })
        }
        Act::Binding(i) => {
            let (k, m) = s.hotkey(i);
            key_label(k, m)
        }
        Act::SmartClip => on(s.smart_clip),
        Act::Protection => {
            if s.expire_secret == 0 {
                on(false)
            } else {
                format!("{} 秒", s.expire_secret)
            }
        }
        Act::FileClips => format!("{} 项", s.file_clips.len()),
        Act::Redact => format!("{} 条", s.redact_rules.len()),
        Act::ShotActions => {
            let names = s.shot_actions.map(|n| crate::lang::label(crate::shot::ACTIONS[n as usize].1));
            let mut value = names.join(" / ");
            if s.suggest_shot {
                value.push_str(if crate::lang::english() { " + tips" } else { " + 建议" })
            }
            value
        }
        Act::ShotTime => format!("{} 秒", s.shot_seconds),
        Act::DragAction(i) => DRAG_ACTIONS[s.drag_actions[i]].to_owned(),
        Act::HoverTime => format!("{} ms", s.hover_delay),
        Act::HideTime => format!("{} ms", s.hide_delay),
        Act::Go(Page::Themes) if s.follow_seasons => "跟随四季".into(),
        Act::Go(Page::Themes) => MATERIALS[s.theme].name.into(),
        Act::Format => ["HEX", "RGB", "HSL", "HSV"][s.pick_format].into(),
        Act::Appearance if s.glass => "磨砂".into(),
        Act::Appearance => ["浅色", "深色", "跟随系统"][s.appearance].into(),
        Act::Language => ["简体中文", "English"][s.language].into(),
        Act::Speed => ["慢", "中", "快"][s.scroll_speed].into(),
        Act::ToolRecovery => on(s.tool_recovery),
        Act::RackFocus => on(s.rack_focus),
        Act::Trash => {
            if s.trash_days == 0 {
                on(false)
            } else {
                format!("{} 天", s.trash_days)
            }
        }
        Act::Visual => {
            if s.accent == 0 && s.linked() && s.font_scale == 100 && !s.compact_panel {
                "默认".into()
            } else {
                "自定义".into()
            }
        }
        Act::Backup => on(s.daily_backup),
        Act::OcrCache => on(s.ocr_cache),
        Act::ShareGuard => on(s.share_guard),
        Act::PreviewMode => format!(
            "{} · {}",
            crate::lang::label(["居中", "指针", "下方", "侧边", "避让"][s.preview_anchor]),
            crate::lang::label(&on(s.preview_files))
        ),
        Act::Sensitive => on(s.filter_sensitive),
        Act::Exclude => format!("{} 项", s.clip_exclusions.len()),
        Act::IgnoreWords => format!("{} 条", s.ignore_phrases.len()),
        Act::ClipPause => on(s.clip_pause_until > now()),
        Act::Retention(images) => {
            let Retention { days, threshold } = s.retention(images);
            if days == 0 {
                "关闭".into()
            } else if images && s.image_retention.is_none() {
                if crate::lang::english() {
                    format!("Local · {days} d")
                } else {
                    format!("本机 · {days} 天")
                }
            } else if threshold != 0 {
                if crate::lang::english() {
                    format!(">{threshold} · {days}d")
                } else {
                    format!(">{threshold} · {days}天")
                }
            } else {
                format!("{days} 天")
            }
        }
        Act::Animation => {
            if s.reduce_motion {
                "减少动态效果".into()
            } else if crate::lang::english() {
                format!("{}% · Burst {}", s.motion_speed, if s.clear_sparks { "on" } else { "off" })
            } else {
                format!("{}% · 散开{}", s.motion_speed, on(s.clear_sparks))
            }
        }
        Act::Customize => if s.toolbar_customized { "自定义" } else { "默认" }.into(),
        Act::Automate => if s.suspend_rules { "暂停" } else { "配置" }.into(),
        Act::Resources => format!("{} 秒", s.idle_secs),
        Act::QuickView(1) => key_label(s.deck_key.0, s.deck_key.1),
        Act::HomeSetup => if s.home_actions == [0, 1, 2] { "默认" } else { "自定义" }.into(),
        Act::Display => if s.preferred_display.is_empty() && s.disabled_displays.is_empty() && s.displays.is_empty() {
            "默认"
        } else {
            "自定义"
        }
        .into(),
        Act::Separator => if s.merge_separator == "\n" { "换行" } else { "自定义" }.into(),
        _ => String::new(),
    }
}

pub fn changed(s: &State, startup: bool) -> Vec<(Act, String)> {
    let defaults = State::default();
    let mut out = Vec::new();
    for (section, a, label) in settings_matches("") {
        let old = setting_value(&defaults, false, a);
        let next = setting_value(s, startup, a);
        if !old.is_empty() && old != next && a != Act::Autostart {
            // 分别翻译标题和状态，拼成菜单后无法按完整词条匹配。
            let [tab, name, before, after] = [TABS[section], label, &old, &next].map(crate::lang::label);
            out.push((a, format!("{tab} · {name}     {before} → {after}")))
        }
    }
    out
}

fn flags(s: &State, startup: bool) -> [bool; FLAGS.len()] {
    [
        s.image_feedback,
        s.text_feedback,
        s.collect_image,
        s.collect_text,
        s.auto_hang,
        s.watch,
        s.hover,
        s.outside,
        s.trigger,
        s.double_open,
        s.basket,
        s.envelope,
        s.click_copy,
        s.click_open,
        s.copy_imports,
        startup,
        s.crosshair,
        s.lens,
        s.shot_preview,
        s.pin_auto_hide,
        s.long_press,
        s.drag_out,
        s.edge_slide,
        s.update_notice,
        s.compact_tools,
        s.draft_enabled,
        s.home_images,
        s.home_notes,
        s.pin_snap,
        s.shot_outside,
        s.instant_copy,
        s.toolbox,
    ]
}

pub fn settings_matches(q: &str) -> Vec<(usize, Act, &'static str)> {
    let q = q.trim().to_lowercase().replace("钉图", "贴图").replace("剪切板", "剪贴板");
    let mut out = Vec::new();
    let mut add = |tab: usize, act: Act, label: &'static str, hint: &str| {
        let synonyms = match act {
            Act::Portable => "迁移 偏好 备份 仅设置 原图 导入 导出 贴图",
            Act::ClipPause => "定时暂停 剪贴板",
            Act::ShotActions => "通知 按钮 自定义 扫码 智能建议 工具 截图 翻译 脱敏 表格",
            Act::ShotTime | Act::Switch(29) => "截图 通知 时间 自动关闭 右下角 弹窗 消失",
            Act::DragAction(_) => "左键 右键 拖拽 拖动 拖出 贴图 复制 取消",
            Act::Autostart => "自启 登录启动 开机自启 开机自动启动",
            Act::Appearance => "暗色 夜间模式 深色主题 日间 亮色",
            Act::Explorer => "右键 资源管理器 系统菜单 Explorer",
            Act::Resources => "缓存 占用 性能 内存 清理",
            Act::Automate => "自动化 游戏 角落 四角 手势 时间 工作场景",
            Act::QuickView(1) => "启动器 键盘 直达 快捷 应用",
            Act::Visual => "强调色 字体 大小 缩放 主题色 界面 紧凑 密度 跟随挂架",
            Act::Customize => "自定义图标 排序 截图按钮 扫码 二维码 识别 序号",
            Act::Format => "颜色 rgb hsl hsv hex 拾色 吸色",
            Act::Switch(31) => "tools toolbox 右侧 常驻 挂架 工具",
            Act::Switch(6) | Act::Number(1) => "大图 预览比例 悬浮 预览大小 悬停居中预览",
            Act::PreviewMode => {
                "智能避让 鼠标附近 挂架下方 屏幕侧边 Excel XLSX CSV 文档 文件夹 视频预览 本地文件与网址预览"
            }
            Act::Number(0) => "滑动距离 滑动百分比 边缘 触发长度",
            Act::Number(3 | 4) => "缩略图尺寸 图片大小",
            Act::Number(5) => "多杆行距 绳子间隔 紧凑",
            Act::Number(6) => "透明度",
            Act::Go(Page::Themes) => concat!(
                "绳子 晾衣杆 主题 颜色 粗细 弧度 星星 夹子 纹理 编织 光面 春节 过年 红绳 灯笼 福字 新年 lantern ",
                "生肖 节气 十二属相 设置联动 面板配色 follow theme 跟随四季 自动换季 春天 夏天 秋天 冬天 ",
                "像素冒险 金币 砖块 绿管 蘑菇远征 藤蔓 葫芦 预览 主题包 组合 配件 自动换装 seasons auto",
            ),
            Act::Switch(25) | Act::RecoverDraft => "崩溃 恢复截图 草稿 隐私",
            Act::Switch(26 | 27) => "隐藏 快捷操作 隐私 首页预览",
            Act::Exclude => "黑名单 进程 排除应用 不收集 剪贴板",
            Act::Sensitive => "密码 验证码 剪贴板",
            Act::Switch(2 | 3) => "自动采集 剪切板 历史记录 隐私",
            Act::Binding(24) => "热键 快速便签 新建便签 写便签 quick note",
            Act::Binding(_) => "热键",
            Act::Usage => "磁盘 空间 清理 缓存 上限 数据占用 统计 相似 重复",
            Act::Retention(_) => {
                "自动清理 历史 期限 天数 按日期删除 过期 数量 上限 触发 门槛 cleanup retention days limit"
            }
            Act::Switch(23) | Act::Update => "升级 新版本",
            Act::Diagnostics => "诊断报告 故障 状态 日志 卡顿 性能 内存 帧率 GDI",
            _ => "",
        };
        let mut phrase = format!(
            "{} {label} {hint} {synonyms} {} {} {}",
            TABS[tab],
            crate::lang::en(TABS[tab]),
            crate::lang::en(label),
            crate::lang::en(hint)
        )
        .to_lowercase()
        .replace("钉图", "贴图")
        .replace("剪切板", "剪贴板");
        // 按样卡上的完整名称查找，避免“暖光灯串”等词被拆开后搜不到。
        if act == Act::Go(Page::Themes) && !q.is_empty() {
            for name in MATERIALS.iter().map(|m| m.name).chain(SERIES.iter().map(|v| v.0)) {
                phrase.push(' ');
                phrase.push_str(name);
                phrase.push(' ');
                phrase.push_str(&name.replace('·', ""));
                phrase.push(' ');
                phrase.push_str(&crate::lang::en(name).to_ascii_lowercase());
            }
        }
        if q.split_whitespace().all(|word| phrase.contains(word)) {
            out.push((tab, act, label))
        }
    };
    for (i, &(title, hint, tab)) in FLAGS.iter().enumerate() {
        add(tab, switch_action(i), title, hint)
    }
    for (i, &(title, hint)) in NUMBERS.iter().enumerate() {
        add(1, Act::Number(i), title, hint)
    }
    for &(tab, a, title, hint) in OPTIONS {
        add(tab, a, title, hint)
    }
    for (i, &(title, _)) in SHORTCUTS.iter().enumerate() {
        add(4, Act::Binding(i), title, "快捷键 组合键")
    }
    out
}

pub type Hits = Vec<(Area, Act)>;
pub fn hit(hits: &Hits, x: i32, y: i32) -> Act {
    hits.iter().rev().find(|(r, _)| r.hit(x, y)).map(|p| p.1).unwrap_or_default()
}
/// 绳线、卡片和边缘滚动共用入口占位，关闭一个入口时余下图标自动靠右。
pub fn rack_margins(s: &State, w: i32) -> (i32, i32) {
    let n = s.basket as i32 + s.envelope as i32 + s.toolbox as i32;
    (if w >= 760 { 142 } else { 98 }, (n * 61 + 35).max(64))
}

/// 取消区位于最后一根杆的下方，不覆盖挂杆排序的落点。
pub fn drag_limit(s: &State, visible_height: i32) -> i32 {
    // 高缩放或多杆占满窗口时，仍须在屏幕内给松手操作留出一段距离。
    (164 + s.rack().rods.len() as i32 * s.rod_gap).min((visible_height - 60).max(48))
}

/// 杆内插入与工具投放分区。空白间隙不接收，原有的取消区始终放在左边。
fn dock_boxes(w: i32, limit: i32, n: usize, drag: bool) -> Vec<Area> {
    if n == 0 || limit < 62 {
        return Vec::new();
    }
    let left = if drag { 139 } else { 12 };
    let pitch = ((w - left - 12) / n as i32).min(122);
    let x = ((w - pitch * n as i32) / 2).max(left);
    (0..n).map(|j| rect(x + j as i32 * pitch, limit - 43, pitch - 4, 36)).collect()
}
/// 内容类型来自 OLE 格式探测或本次选中的挂件，工具只在松手时才接收实际内容。
pub(super) fn dock_tools(kind: usize) -> &'static [(usize, &'static str)] {
    match kind {
        1 => &[(200, "暂挂 1 小时"), (113, "文件中转"), (109, "压缩打包"), (79, "批量改名"), (128, "局域网发送")],
        2 => &[(200, "暂挂 1 小时"), (83, "图片压缩"), (2, "转换图片"), (3, "图片提字"), (201, "贴到桌面")],
        3 => &[(200, "暂挂 1 小时"), (202, "收藏网址"), (53, "二维码"), (121, "翻译"), (201, "贴到桌面")],
        4 => &[(200, "暂挂 1 小时"), (203, "便签"), (121, "翻译"), (18, "格式化"), (53, "二维码")],
        5 => &[(200, "暂挂 1 小时"), (113, "文件中转"), (83, "图片压缩"), (120, "转为表格"), (109, "压缩打包")],
        6 => &[(41, "文本对比"), (63, "JSON 对比"), (121, "翻译"), (18, "格式化")],
        _ => &[],
    }
}
pub(super) fn drop_kind(items: &[Item]) -> usize {
    match items {
        [Item::Link(_)] => 3,
        [Item::Note(_)] => 4,
        [Item::Image(_)] => 2,
        [] => 0,
        _ if items.iter().all(|it| matches!(it, Item::Image(_))) => 5,
        _ if items.iter().all(|it| matches!(it, Item::Image(_) | Item::File(_))) => 1,
        _ if items.len() == 2 && items.iter().all(|it| matches!(it, Item::Note(_) | Item::Link(_))) => 6,
        _ => 0,
    }
}
pub fn cancel_area(_w: i32, limit: i32) -> Area {
    rect(12, limit - 39, 119, 34)
}
pub fn button(c: &mut Canvas, hits: &mut Hits, act: Act, r: Area, label: &str, active: bool, hover: Act) {
    c.button(r, label, active, hover == act);
    hits.push((r, act))
}
/// 独立试色参数。取消和切换页面时直接丢弃，不向资料写入半成品。
#[derive(Clone, Copy)]
pub struct LineEdit {
    pub color: u32,
    pub width: i32,
    pub curve: i32,
    pub clip: usize,
    pub braid: bool,
}
impl LineEdit {
    pub fn from_state(s: &State) -> Self {
        Self { color: s.line_color, width: s.line_width, curve: s.line_curve, clip: s.line_clip, braid: s.line_braid }
    }
    fn peg(&self) -> usize {
        [11, 1, 3, 4][self.clip.min(3)]
    }
}
pub const LINE_COLORS: [u32; 8] =
    [0xff24897f, 0xff178ac0, 0xff6254bc, 0xffbe5679, 0xffdf7852, 0xffc78837, 0xff528551, 0xff35465f];
pub const LINE_WIDTHS: [i32; 5] = [2, 5, 8, 12, 16];
pub const LINE_CURVES: [i32; 5] = [-45, -20, 0, 36, 65];
#[derive(Default)]
pub struct Ui {
    pub page: Page,
    pub disk: crate::storage::Disk,
    pub recent_actions: std::collections::VecDeque<&'static str>,
    pub offline: bool,
    pub hot: Act,
    /// 只标记有未保存的草稿，不在挂架上暴露草稿正文。
    pub note_draft: bool,
    pub row: usize,
    pub offset: i32,
    pub offsets: HashMap<(u64, usize), i32>,
    pub limit: i32,
    pub preferences: usize,
    pub chosen_pins: HashSet<usize>,
    pub pin_cards: Vec<(usize, Canvas, String)>,
    pub pin_count: usize,
    pub month: String,
    pub pick_month: bool,
    pub comparison: Option<crate::files::Compare>,
    pub file_progress: Option<(usize, usize)>,
    pub setting_focus: Act,
    pub setting_baseline: HashMap<&'static str, String>,
    pub editing_number: Option<usize>,
    /// 当前规则只在点保存时生效。最后一项为按当前设置预计移除的记录数。
    pub retention_edit: Option<(bool, Retention, usize)>,
    pub visual_edit: Option<(u32, i32, bool, bool)>,
    pub line_edit: Option<LineEdit>,
    pub studio: Option<ThemePack>,
    pub tour: Option<usize>,
    pub history: Vec<String>,
    pub completed: std::collections::VecDeque<(String, Option<std::path::PathBuf>)>,
    pub can_redo: bool,
    pub ambient_phase: f32,
    custom_charm: Option<(String, Canvas)>,
    /// 浏览位置仅在本次打开时有效，切换系列不写偏好。
    pub series: usize,
    pub category: String,
    pub quick_find: bool,
    pub launcher: Option<crate::launcher::Launcher>,
    pub only_favorites: bool,
    pub anchor_item: Option<Item>,
    pub image_info: HashMap<String, (u32, u32, u64, String)>,
    pub recognized: HashMap<String, String>,
    pub ocr_progress: Option<(usize, usize)>,
    pub searching: bool,
    pub hits: Hits,
    pub query: String,
    pub list: Vec<Item>,
    pub index: usize,
    pub row_offset: usize,
    pub view_changed: bool,
    pub kind: usize,
    pub focus: usize,
    pub selected: HashSet<usize>,
    // 后台收集时列表头部会插入项目。等待日期读取期间也只记住原有项目的身份。
    pub pending_selection: HashSet<Item>,
    pub target: usize,
    pub pending: bool,
    pub filter: usize,
    pub days: usize,
    // 只缓存当前篮子会话需要的本地日期，分页和搜索不重复读取磁盘。
    pub dates: HashMap<String, String>,
    /// 常用搜索恢复个人时间条件时，不覆盖图片篮子的日期偏好。
    pub search_file_date: Option<bool>,
    pub loading_dates: bool,
    pub pull: f32,
    pub anchor: f32,
    pub lift: f32,
    pub insert_shift: HashMap<(usize, usize), f32>,
    pub swing: f32,
    pub hovered: Option<(usize, usize)>,
    pub drop: Option<(usize, i32)>,
    pub incoming: Option<(usize, i32, i32)>,
    pub motion: Option<(usize, usize, i32, i32)>,
    pub drag_right: bool,
    pub left_rack: bool,
    /// 拖动杆名时仅绘制落点，鼠标松开后再更换顺序。
    pub row_drag: Option<(usize, Option<usize>)>,
    /// 仅当前一次展开可固定，离开挂架立即清除，不影响持久化的离开延时。
    pub stay_open: bool,
    pub rack_selection: HashSet<Item>,
    pub marquee: Option<Area>,
    pub fan: Option<(Area, usize, usize)>,
    pub fan_page: usize,
    // 叠放成员共享排序中心；浮层内的缩略图不参与插入点计算。
    pub order_x: Vec<(usize, usize, i32)>,
    pub last_used: Option<(Item, std::time::Instant)>,
    pub flash: Option<String>,
    pub cache: HashMap<String, Canvas>,
    pub thumbs: usize,
    logo: Option<Canvas>,
    charms: Option<Canvas>,
    pub requests: Vec<(String, bool)>,
    pub visible_images: HashSet<String>,
    pub unreadable: HashSet<String>,
    pub burst: Vec<(Canvas, Area)>,
    pub age: f32,
    pub arrival: Option<(Item, std::time::Instant, Option<Area>)>,
    // 下拉清空时立即隐藏排队回收的截图，原记录保留到操作系统确认成功。
    pub clearing: HashSet<String>,
    pub startup: bool,
    pub startup_disabled: bool,
    pub pinning: bool,
    pub conflict: bool,
    pub conflicts: u32,
    pub scene_conflicts: u8,
    pub deck_conflicts: Vec<u8>,
    pub lane: Vec<Item>,
    pub lane_offset: usize,
    pub quiet: u32,
    pub update_status: String,
    pub update_percent: Option<u32>,
    pub checking: bool,
    pub page_size: usize,
    // 拖动期间位置不变的挂件只栅格化一次，切换状态或关闭后丢弃。
    sprites: HashMap<(usize, usize, i32, i32, usize, bool), Canvas>,
    /// 下拉时只缓存静止后排覆盖的顶部像素。随挂件缓存一起失效，不保留整屏或新窗口。
    rear_pixels: Vec<u32>,
    rear_key: (u64, usize, usize, bool, i32, i32),
    /// 仅保留最近 120 次挂架绘制和窗口提交耗时，诊断不保存截图或坐标。
    pub frame_times: std::collections::VecDeque<u32>,
    pub scale: f32,
}
/// 编号只决定升级兼容性，列表与翻页按这里的顺序展示。
pub const SERIES: &[(&str, &[usize])] = &[
    ("基础材质", &[12, 13, 14, 15, 1, 2, 3, 7, 5, 10, 6, 4, 8, 9, 0, 11]),
    ("新春特辑", &[16, 17, 18, 19]),
    ("十二生肖", &[20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31]),
    ("二十四节气", &[32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 48, 49, 50, 51, 52, 53, 54, 55]),
    ("节日庆典", &[56, 57, 58, 59]),
    ("国漫经典", &[60, 61, 62, 63]),
    ("日漫物语", &[64, 65, 66, 67]),
    ("环球动画", &[68, 69, 70, 71]),
    ("经典游戏", &[PIXEL_TRAIL, 72, 73, 74, 75]),
    ("电影光影", &[76, 77, 78, 79]),
    ("绘画风格", &[80, 81, 82, 83]),
    ("材质质感", &[84, 85, 86, 87]),
    ("经典配色", &[88, 89, 90, 91]),
    ("四季物语", &SEASONS),
    ("放学以后", &[97, 98, 99, 100, 101, 102]),
    ("东方画卷", &[103, 104, 105, 106, 107, 108]),
    ("童话剧场", &[109, 110, 111, 112, 113, 114]),
    ("幻想乐园", &[115, 116, 117, 118, 119, 120]),
];
pub const SEASON_SERIES: usize = 13;
pub const ALL_SERIES: usize = SERIES.len();
/// 二十四节气分春夏、秋冬两页，其余系列整页显示。
pub const SOLAR_TERMS: usize = 3;
const PAGE_SIZE: usize = 12;

/// 从当前主题返回对应系列和页码，原版十六个材质保持单页。
pub fn theme_location(id: usize) -> (usize, usize) {
    for (group, (_, ids)) in SERIES.iter().enumerate() {
        if let Some(index) = ids.iter().position(|&i| i == id) {
            return (group, if group == SOLAR_TERMS { index / PAGE_SIZE } else { 0 });
        }
    }
    (ALL_SERIES, 0)
}

/// 从偏好搜索直达命中的主题页，通用词只打开总览。
pub fn find_series(query: &str) -> (usize, usize) {
    let q = query.trim().to_lowercase().replace('·', "");
    if q.is_empty() || q.chars().count() < 2 && q.is_ascii() {
        return (ALL_SERIES, 0);
    }
    if matches!(
        q.as_str(),
        "跟随四季" | "自动换季" | "春天" | "夏天" | "秋天" | "冬天" | "auto seasons" | "follow seasons"
    ) {
        return (SEASON_SERIES, 0);
    }
    if matches!(q.as_str(), "砖块" | "金币" | "绿管") {
        return theme_location(PIXEL_TRAIL);
    }
    if matches!(q.as_str(), "春节" | "新年" | "灯笼" | "过年" | "红绳" | "福字") {
        return theme_location(SPRING);
    }
    let matches = |name: &str| name.replace('·', "").contains(&q) || crate::lang::en(name).to_lowercase().contains(&q);
    // 优先完全相同的样卡名，避免短英文名被更早的系列或长名称截走。
    if let Some(i) =
        MATERIALS.iter().position(|m| m.name.replace('·', "") == q || crate::lang::en(m.name).eq_ignore_ascii_case(&q))
    {
        return theme_location(i);
    }
    if let Some(i) = SERIES.iter().position(|(name, _)| matches(name)) {
        return (i, 0);
    }
    if let Some(i) = MATERIALS.iter().position(|m| matches(m.name)) {
        return theme_location(i);
    }
    (ALL_SERIES, 0)
}
const CLIPS: [u32; 6] = [0xffd9938f, 0xffedc76f, 0xff9ab997, 0xff8aaaca, 0xffc0a4ce, 0xffdea677];
const RAIN: [u32; 7] = [0xfffc637a, 0xffff965a, 0xffffd458, 0xff65cf9b, 0xff4bbdee, 0xff687aec, 0xffb38aee];
/// 首页、快捷键设置使用同一套按键名称。
pub fn key_label(k: u32, m: u32) -> String {
    if k == 0 {
        return "未设置".into();
    }
    format!(
        "{}{}{}{}{}",
        if m & 2 != 0 { "Ctrl+" } else { "" },
        if m & 1 != 0 { "Alt+" } else { "" },
        if m & 4 != 0 { "Shift+" } else { "" },
        if m & 8 != 0 { "Win+" } else { "" },
        match k {
            32 => "Space".into(),
            44 => "PrtSc".into(),
            112..=135 => format!("F{}", k - 111),
            _ => char::from_u32(k).unwrap_or('?').to_string(),
        }
    )
}
/// 搜索字段保留描边、放大镜和左对齐内容，与常规按钮区分。
fn search_box(c: &mut Canvas, hits: &mut Hits, r: Area, editing: bool, value: &str, hot: Act) {
    c.rounded(r, 8, if editing || hot == Act::Query { BLUE } else { HAIR });
    c.rounded(r.inset(1), 7, if editing { 0xfffefefe } else { WHITE });
    let x = r.x + 12;
    let y = r.y + r.h / 2;
    c.outline(rect(x, y - 7, 11, 11), true, 1.5, MUTED);
    c.stroke(&[(x + 9, y + 2), (x + 15, y + 8)], 1.6, MUTED);
    if !editing {
        c.literal(
            if value.is_empty() {
                if crate::lang::english() {
                    "Search…"
                } else {
                    "搜索…"
                }
            } else {
                value
            },
            rect(x + 22, r.y, r.w - 43, r.h),
            13,
            if value.is_empty() { MUTED } else { INK },
            false,
            false,
        );
    }
    hits.push((r, Act::Query))
}
/// 常规设置用线条和色块标示用途，与左侧导航共享色板。
fn setting_icon(c: &mut Canvas, a: Act, x: i32, y: i32, linked: bool) {
    let (ink, bg) = match a {
        _ if linked && a != Act::ResetAll => (if c.dark { 0xff92ceff } else { BLUE }, PALE),
        Act::Language | Act::Display => (if c.dark { 0xff9cccff } else { BLUE }, PALE),
        Act::Changes | Act::HomeSetup => (if c.dark { 0xff79decd } else { 0xff107664 }, 0xffd1f0ea),
        Act::ResetAll => (if c.dark { 0xffff938a } else { RED }, 0xffffefec),
        _ => (if c.dark { 0xffcbb8f8 } else { 0xff7653bf }, if c.dark { 0xff3a3250 } else { 0xfff0ebfd }),
    };
    c.rounded(rect(x, y, 29, 29), 8, bg);
    let line = |c: &mut Canvas, p: &[(i32, i32)]| {
        c.stroke(&p.iter().map(|(u, v)| (x + u, y + v)).collect::<Vec<_>>(), 1.5, ink)
    };
    match a {
        Act::Explorer => {
            line(c, &[(6, 10), (6, 8), (12, 8), (14, 11), (23, 11), (23, 21), (6, 21), (6, 10)]);
            line(c, &[(6, 13), (23, 13)]);
        }
        Act::QuickView(1) => {
            c.outline(rect(x + 5, y + 8, 19, 13), false, 1.4, ink);
            for i in 0..4 {
                c.fill(rect(x + 8 + i * 4, y + 11, 2, 3), ink)
            }
            c.fill(rect(x + 9, y + 17, 11, 1), ink);
        }
        Act::Automate => {
            for (i, j) in [(8, 8), (21, 8), (8, 21), (21, 21)] {
                c.rounded(rect(x + i - 3, y + j - 3, 6, 6), 2, ink)
            }
            line(c, &[(8, 8), (21, 8), (8, 21), (21, 21)]);
        }
        Act::Resources => {
            for (i, h) in [7, 15, 11].into_iter().enumerate() {
                c.rounded(rect(x + 6 + i as i32 * 7, y + 22 - h, 4, h), 2, ink)
            }
        }
        Act::Language => {
            c.outline(rect(x + 7, y + 7, 15, 15), true, 1.4, ink);
            c.outline(rect(x + 11, y + 7, 7, 15), true, 1.2, ink);
            line(c, &[(7, 14), (21, 14)])
        }
        Act::Display => {
            c.outline(rect(x + 6, y + 8, 17, 11), false, 1.4, ink);
            line(c, &[(14, 19), (14, 22)]);
            line(c, &[(10, 22), (18, 22)])
        }
        Act::Changes => {
            for (u, v) in [(14, 9), (19, 14), (10, 19)] {
                line(c, &[(7, v), (22, v)]);
                c.rounded(rect(x + u - 2, y + v - 2, 4, 4), 2, ink)
            }
        }
        Act::Appearance => {
            c.outline(rect(x + 8, y + 8, 13, 13), true, 1.7, ink);
            line(c, &[(14, 8), (14, 21)]);
            for d in 1..5 {
                line(c, &[(14 + d, 9 + d / 2), (14 + d, 20 - d / 2)])
            }
        }
        Act::Visual => {
            line(c, &[(7, 20), (11, 9), (15, 20)]);
            line(c, &[(9, 16), (13, 16)]);
            c.rounded(rect(x + 16, y + 9, 7, 7), 4, ink);
            line(c, &[(17, 19), (22, 19)])
        }
        Act::HomeSetup => {
            for (u, v) in [(7, 7), (16, 7), (7, 16), (16, 16)] {
                c.rounded(rect(x + u, y + v, 6, 6), 2, ink)
            }
        }
        Act::Go(Page::Themes) => {
            c.outline(rect(x + 6, y + 6, 17, 17), true, 1.4, ink);
            for (u, v) in [(11, 11), (17, 10), (16, 16)] {
                c.rounded(rect(x + u - 2, y + v - 2, 4, 4), 2, ink)
            }
        }
        _ => {
            line(c, &[(8, 12), (11, 8), (18, 8), (21, 12), (21, 17), (17, 21), (12, 21), (9, 18)]);
            line(c, &[(8, 7), (8, 13), (13, 13)])
        }
    }
}

/// 开关的滑块始终亮色，以位置和底色共同区分状态。
fn toggle(c: &mut Canvas, x: i32, y: i32, on: bool) {
    c.rounded(rect(x, y - 9, 34, 18), 9, if on { BLUE } else { 0xff8495a8 });
    c.rounded(rect(x + if on { 18 } else { 2 }, y - 7, 14, 14), 7, 0xfffefefe);
}
/// 首页线形图标直接以当前 DPI 绘制，避免依赖系统符号字体。
fn glyph(c: &mut Canvas, i: usize, x: i32, y: i32, color: u32) {
    let line = |c: &mut Canvas, points: &[(i32, i32)]| {
        let p: Vec<_> = points.iter().map(|&(u, v)| (u + x, v + y)).collect();
        c.stroke(&p, 1.85, color)
    };
    match i {
        0 => {
            line(c, &[(2, 7), (2, 2), (8, 2)]);
            line(c, &[(16, 2), (22, 2), (22, 7)]);
            line(c, &[(2, 17), (2, 22), (8, 22)]);
            line(c, &[(16, 22), (22, 22), (22, 17)]);
            c.outline(rect(x + 6, y + 7, 12, 10), false, 1.5, color);
        }
        1 => {
            line(c, &[(7, 4), (4, 4), (4, 22), (20, 22), (20, 4), (17, 4)]);
            c.outline(rect(x + 8, y + 2, 8, 5), false, 1.8, color);
            line(c, &[(8, 17), (11, 14), (14, 17), (17, 13)])
        }
        2 => {
            line(c, &[(4, 2), (14, 2), (20, 8), (20, 22), (4, 22), (4, 2)]);
            line(c, &[(14, 2), (14, 8), (20, 8)]);
            line(c, &[(8, 15), (16, 15)]);
            line(c, &[(12, 11), (12, 19)])
        }
        3 => {
            line(c, &[(2, 5), (10, 5), (13, 8), (22, 8), (22, 20), (2, 20), (2, 5)]);
            line(c, &[(2, 10), (22, 10)])
        }
        4 => {
            line(c, &[(3, 3), (21, 3), (21, 15), (15, 21), (3, 21), (3, 3)]);
            line(c, &[(15, 21), (15, 15), (21, 15)]);
            line(c, &[(7, 8), (17, 8)]);
            line(c, &[(7, 12), (12, 12)])
        }
        6 => {
            line(c, &[(3, 6), (3, 2), (21, 2), (21, 6)]);
            line(c, &[(3, 18), (3, 22), (21, 22), (21, 18)]);
            line(c, &[(12, 5), (12, 18)]);
            line(c, &[(7, 13), (12, 18), (17, 13)]);
        }
        _ => {
            c.outline(rect(x + 2, y + 2, 20, 20), true, 1.7, color);
            c.outline(rect(x + 8, y + 2, 8, 20), true, 1.5, color);
            line(c, &[(3, 9), (21, 9)]);
            line(c, &[(3, 15), (21, 15)])
        }
    }
}
fn check_badge(c: &mut Canvas, r: Area, color: u32) {
    let (x, y) = (r.x + 6, r.y + 6);
    c.rounded(rect(x - 1, y - 1, 19, 19), 10, WHITE);
    c.rounded(rect(x, y, 17, 17), 9, color);
    c.stroke(&[(x + 4, y + 8), (x + 7, y + 11), (x + 13, y + 5)], 1.9, WHITE)
}
fn tint(color: u32, alpha: u32) -> u32 {
    color & 0xffffff | alpha << 24
}

/// 编股的切口跟着绳线斜率走，斜面用浅色纤维收边。单色棉麻与双色航海绳复用同一套绞合轮廓。
fn braid(c: &mut Canvas, path: &[PointF], id: usize, size: f32, mini: bool) {
    let navy = id == 14;
    let spring = id == SPRING;
    let width = path.last().unwrap().X - path[0].X;
    let pitch = if mini {
        5.5
    } else if navy {
        12.
    } else {
        8.5
    };
    let surface = |x: f32, offset: f32| {
        let x = x.min(width);
        let u = (x / width).clamp(0., 1.) * (path.len() - 1) as f32;
        let i = (u as usize).min(path.len() - 2);
        let (a, b) = (path[i], path[i + 1]);
        PointF { X: path[0].X + x, Y: a.Y + (b.Y - a.Y) * (u - i as f32) + size * offset }
    };
    for i in 0..(width / pitch).ceil() as i32 {
        let x = i as f32 * pitch;
        let edge = |u: f32, v| surface(x + pitch * u, v);
        if spring {
            // 成对的金丝绕过朱红绳股，随绳线的实际切线变化。
            let gold = i % 4 == 0;
            let seam = [edge(0., -0.41), edge(0.12, -0.2), edge(0.38, 0.12), edge(0.76, 0.42)];
            c.strand(&seam, if mini { 0.7 } else { 1.3 }, if gold { 0xffffbf51 } else { 0x99500819 });
            if !mini {
                let shine = [edge(0.21, -0.39), edge(0.31, -0.2), edge(0.55, 0.09), edge(0.92, 0.37)];
                c.strand(&shine, 1., if gold { 0xffffeba0 } else { 0x99ff8871 });
            }
            continue;
        }
        if navy && i % 2 == 0 {
            c.polygon(
                &[
                    edge(0., -0.43),
                    edge(0.96, -0.43),
                    edge(1.24, 0.),
                    edge(1.73, 0.43),
                    edge(0.74, 0.43),
                    edge(0.25, 0.),
                ],
                0xfff9f3dc,
            );
            if !mini {
                c.strand(&[edge(0.54, -0.4), edge(0.78, -0.04), edge(1.22, 0.39)], 1.6, 0xff48aba9);
                c.strand(&[edge(0.84, 0.24), edge(1.54, 0.24)], 1.2, 0x60828c88)
            }
        }
        if mini {
            if !navy {
                c.strand(&[edge(0., -0.35), edge(0.53, 0.4)], 0.75, 0x90815932)
            }
            continue;
        }
        let seam = [edge(0., -0.44), edge(0.08, -0.2), edge(0.32, 0.08), edge(0.77, 0.44)];
        c.strand(&seam, 1.12, if navy { 0x9920334d } else { 0x78412612 });
        c.strand(&[edge(0.14, -0.42), edge(0.24, -0.21), edge(0.48, 0.06), edge(0.8, 0.31)], 1.15, 0xaffff7dc);
        c.strand(&[edge(0.42, -0.39), edge(0.54, -0.18), edge(0.79, 0.08)], 0.65, 0x68fff4d3)
    }
}

/// 灯笼和流苏共用绳上挂点，仅在大灯笼里烫印福字。
fn spring_lantern(c: &mut Canvas, x: i32, hook: i32, scale: f32, long: bool, sway: f32) {
    let px = |v: i32| (v as f32 * scale).round() as i32;
    let y = hook + px(if long { 39 } else { 33 });
    let at = |dx: i32, dy: i32, w: i32, h: i32| rect(x + px(dx), y + px(dy), px(w).max(1), px(h).max(1));
    let knot = rect(x - px(3), hook - px(4), px(6), px(9));
    c.rounded(knot, 3, 0xff8b3614);
    c.rounded(knot.inset(1), 2, 0xffffcd63);
    c.stroke(&[(x, hook + px(4)), (x, y - px(16))], 2.4 * scale, 0xff99202a);
    c.rounded(at(-3, -26, 6, 6), 3, 0xffb86a23);
    c.rounded(at(-2, -26, 4, 4), 2, 0xffffd66c);
    if scale >= 0.78 {
        // 极淡的暖光只围绕大灯笼，微缩挂件和深色桌面都不会出现一整条亮带。
        for (pad, alpha) in [(12, 7), (7, 13), (3, 25)] {
            c.rounded(at(-24 - pad, -18 - pad, 48 + pad * 2, 37 + pad * 2), px(18 + pad), tint(0xffff9327, alpha));
        }
    }
    c.rounded(at(-23, -15, 48, 37), px(18), 0x302e090d);
    // 纸皮从边缘的深朱红过渡到中心的暖光，金色弧线沿灯骨收向两端。
    c.rounded(at(-24, -18, 48, 37), px(18), 0xff981427);
    c.rounded(at(-23, -17, 46, 34), px(17), 0xffce1626);
    c.rounded(at(-19, -17, 38, 32), px(16), 0xffed2922);
    c.rounded(at(-15, -15, 30, 27), px(14), 0xffff4b26);
    c.rounded(at(-10, -12, 20, 21), px(10), 0x6bff973b);
    for side in [-1, 1] {
        let p = |u: i32, v: i32| PointF { X: (x + side * px(u)) as f32, Y: (y + px(v)) as f32 };
        for width in [12, 19] {
            c.strand(
                &[p(7, -16), p(width - 3, -12), p(width, -6), p(width, 0), p(width, 6), p(width - 3, 12), p(7, 16)],
                scale.max(0.8),
                0xb6ffbb54,
            );
        }
    }
    c.rounded(at(-14, -14, 8, 3), 2, 0x81fff5bd);
    for dy in [-21, 16] {
        c.rounded(at(-11, dy, 22, 6), 2, 0xff9e461c);
        c.rounded(at(-10, dy, 20, 4), 2, 0xffe89d31);
        c.fill(at(-8, dy, 16, 2), 0xffffe790);
    }
    if scale >= 0.78 {
        c.literal("福", at(-14, -13, 28, 27), px(17), 0xffa9191d, true, true);
        c.literal("福", at(-14, -14, 28, 27), px(17), 0xfffff1a6, true, true);
    } else {
        c.rounded(at(-3, -3, 6, 6), 2, 0xffffd566);
    }
    c.rounded(at(-3, 21, 6, 7), 3, 0xffd41a2d);
    c.rounded(at(-4, 26, 8, 4), 2, 0xffffb738);
    for i in -2i32..=2 {
        c.stroke(
            &[
                (x + px(i), y + px(31)),
                (x + px(i) + (sway * 0.28).round() as i32, y + px(37)),
                (x + px(i * 2) + sway.round() as i32, y + px(45 - i.abs())),
            ],
            (scale * 1.6).max(1.),
            if i == -1 { 0xffff7943 } else { 0xffce1b29 },
        );
    }
}

/// 用红菱和金色盘扣点缀空隙，密集布局只留窄挂坠。
fn spring_knot(c: &mut Canvas, x: i32, hook: i32, size: i32) {
    let y = hook + size * 2 + 3;
    let diamond = |c: &mut Canvas, radius: i32, color| {
        let p = |a: i32, b: i32| PointF { X: (x + a) as f32, Y: (y + b) as f32 };
        c.polygon(&[p(0, -radius), p(radius, 0), p(0, radius), p(-radius, 0)], color);
    };
    c.stroke(&[(x, hook), (x, y + size + 8)], 1.8, 0xffbb1729);
    c.rounded(rect(x - 3, hook - 3, 6, 7), 3, 0xffffc654);
    diamond(c, size + 1, 0xffb31b26);
    diamond(c, size, 0xffffc44a);
    diamond(c, size - 2, 0xffd6202b);
    if size >= 12 {
        c.literal("春", rect(x - size, y - 10, size * 2, 19), 12, 0xffffefac, true, true);
    } else {
        c.rounded(rect(x - 2, y - 2, 4, 4), 2, 0xffffe693);
    }
    c.rounded(rect(x - 2, y + size + 4, 4, 5), 2, 0xffffc14a);
    c.rounded(rect(x - 1, y + size + 8, 3, 6), 1, 0xffce1429);
}

/// 按需解码一次内置矢量图，关闭后随缩略图回收。禁止为图集读取本机字体和外部图片。
fn charm_sheet() -> io::Result<Canvas> {
    use resvg::{tiny_skia, usvg};
    let svg = include_str!("../assets/charms.svg");
    let resources = usvg::Resolvers {
        image_href: usvg::ImageHrefResolver {
            resolve_string: Box::new(|_, _, _| None),
            resolve_data: Box::new(|_, _, _, _| None),
        },
        ..Default::default()
    };
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default(), &resources)
        .map_err(|e| io::Error::other(format!("挂饰图集解析失败 {e}")))?;
    let size = tree.size();
    let (w, h) = ((size.width() * 1.5) as u32, (size.height() * 1.5) as u32);
    let mut map = tiny_skia::Pixmap::new(w, h).ok_or_else(|| io::Error::other("挂饰图集内存不足"))?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(1.5, 1.5), &mut map.as_mut());
    let mut sheet = Canvas::new(w as i32, h as i32)?;
    for (px, rgba) in sheet.data().iter_mut().zip(map.data().as_chunks::<4>().0) {
        *px = u32::from_le_bytes([rgba[2], rgba[1], rgba[0], rgba[3]]);
    }
    Ok(sheet)
}

// 每款主图搭配四种挂饰。格号按图集从左到右、从上到下计数，同一份搭配用于样卡和真实窗口。
const CHARMS: [[u8; 4]; MATERIALS.len() - SPRING - 1] = [
    [129, 25, 128, 130],  // 锦鲤迎春 · cash xiaoshu red-pocket cloud-scroll
    [142, 141, 34, 146],  // 梅开五福 · lantern-red coin-knot xiaoxue flower-pink
    [128, 129, 166, 142], // 金玉满堂 · red-pocket cash lucky-sack lantern-red
    [140, 129, 104, 166], // 子鼠探春 · rice cash bell lucky-sack
    [23, 104, 140, 15],   // 丑牛耕福 · mangzhong bell rice lichun
    [134, 170, 142, 141], // 寅虎生威 · paw drum lantern-red coin-knot
    [135, 132, 146, 168], // 卯兔望月 · crescent carrot flower-pink cookie-moon
    [130, 143, 69, 171],  // 辰龙腾云 · cloud-scroll pearl jade wave
    [172, 143, 145, 108], // 巳蛇衔珠 · jade-leaf pearl bamboo gem
    [164, 130, 104, 144], // 午马逐风 · boots cloud-scroll bell sunrise
    [109, 104, 105, 130], // 未羊如意 · daisy bell leaf cloud-scroll
    [131, 105, 166, 129], // 申猴摘桃 · peach leaf lucky-sack cash
    [144, 133, 23, 104],  // 酉鸡报晓 · sunrise plume mangzhong bell
    [134, 104, 128, 151], // 戌狗守岁 · paw bell red-pocket cookie
    [166, 129, 131, 139], // 亥猪迎喜 · lucky-sack cash peach coral-bow
    [109, 110, 105, 146], // 立春·抽芽 · daisy bee leaf flower-pink
    [147, 119, 105, 148], // 雨水·新霁 · umbrella cloud leaf rainbow-cloud
    [119, 15, 16, 110],   // 惊蛰·初雷 · cloud lichun yushui bee
    [31, 119, 146, 111],  // 春分·纸鸢 · hanlu cloud flower-pink tulip
    [16, 119, 147, 15],   // 清明·柳色 · yushui cloud umbrella lichun
    [105, 16, 15, 145],   // 谷雨·新茶 · leaf yushui lichun bamboo
    [25, 16, 146, 110],   // 立夏·青蛙 · xiaoshu yushui flower-pink bee
    [15, 16, 105, 109],   // 小满·麦青 · lichun yushui leaf daisy
    [114, 22, 15, 140],   // 芒种·金穗 · sun xiaoman lichun rice
    [110, 15, 114, 26],   // 夏至·向阳 · bee lichun sun dashu
    [136, 29, 21, 105],   // 小暑·荷风 · fish bailu lixia leaf
    [113, 114, 149, 171], // 大暑·冰瓜 · beachball sun pineapple wave
    [116, 115, 165, 114], // 立秋·梧叶 · ginkgo acorn pear sun
    [135, 105, 29, 119],  // 处暑·流萤 · crescent leaf bailu cloud
    [105, 135, 23, 119],  // 白露·凝珠 · leaf crescent mangzhong cloud
    [135, 168, 105, 116], // 秋分·桂香 · crescent cookie-moon leaf ginkgo
    [119, 116, 159, 29],  // 寒露·南雁 · cloud ginkgo mountain bailu
    [116, 34, 105, 27],   // 霜降·柿红 · ginkgo xiaoxue leaf liqiu
    [118, 115, 74, 117],  // 立冬·松果 · fir acorn berry mitten
    [117, 118, 33, 35],   // 小雪·初晶 · mitten fir lidong daxue
    [118, 34, 117, 78],   // 大雪·雪人 · fir xiaoxue mitten winter-cabin
    [142, 34, 154, 141],  // 冬至·汤圆 · lantern-red xiaoxue nori coin-knot
    [34, 117, 118, 104],  // 小寒·红莓 · xiaoxue mitten fir bell
    [34, 142, 33, 37],    // 大寒·腊梅 · xiaoxue lantern-red lidong xiaohan
    [145, 170, 171, 105], // 端午粽香 · bamboo drum wave leaf
    [168, 142, 6, 130],   // 桂月中秋 · cookie-moon lantern-red rabbit cloud-scroll
    [150, 104, 118, 152], // 雪夜圣诞 · gift bell fir candy
    [152, 135, 153, 151], // 南瓜夜游 · candy crescent torch cookie
    [130, 159, 172, 144], // 云海飞剑 · cloud-scroll mountain jade-leaf sunrise
    [25, 130, 143, 69],   // 青莲宝灯 · xiaoshu cloud-scroll pearl jade
    [146, 104, 135, 153], // 玄山灵狐 · flower-pink bell crescent torch
    [170, 128, 141, 142], // 锦绣狮舞 · drum red-pocket coin-knot lantern-red
    [136, 171, 26, 146],  // 夏祭风铃 · fish wave dashu flower-pink
    [155, 135, 144, 159], // 星轨电车 · ticket crescent sunrise mountain
    [148, 119, 105, 111], // 晴空纸鹤 · rainbow-cloud cloud leaf tulip
    [154, 136, 140, 142], // 海街拉面 · nori fish rice lantern-red
    [119, 148, 114, 159], // 浮岛气球 · cloud rainbow-cloud sun mountain
    [171, 119, 112, 136], // 鲸游云海 · wave cloud shell fish
    [138, 148, 51, 137],  // 奇妙城堡 · crown rainbow-cloud balloon heart
    [157, 156, 106, 57],  // 星港火箭 · planet capsule pixel-star starship
    [120, 125, 106, 127], // 像素街机 · pixel-coin pixel-heart pixel-star pixel-shard
    [123, 126, 129, 138], // 幻境宝箱 · pixel-key pixel-chest cash crown
    [157, 106, 54, 173],  // 星际战机 · planet pixel-star rocket pixel-cloud
    [125, 120, 106, 123], // 掌上时光 · pixel-heart pixel-coin pixel-star pixel-key
    [155, 163, 107, 60],  // 复古放映 · ticket popcorn film-strip slate
    [107, 155, 59, 163],  // 银幕开场 · film-strip ticket film popcorn
    [164, 158, 106, 169], // 落日西部 · boots sunset-palm pixel-star compass
    [147, 16, 137, 106],  // 霓虹雨巷 · umbrella yushui heart pixel-star
    [145, 159, 162, 130], // 水墨远山 · bamboo mountain feather-quill cloud-scroll
    [135, 160, 106, 161], // 油彩星夜 · crescent brush pixel-star palette
    [160, 167, 161, 111], // 水彩花束 · brush bellflower palette tulip
    [161, 108, 160, 137], // 几何拼贴 · palette gem brush heart
    [172, 171, 145, 143], // 青花瓷韵 · jade-leaf wave bamboo pearl
    [116, 110, 115, 105], // 琥珀流金 · ginkgo bee acorn leaf
    [145, 172, 143, 130], // 翡翠玉环 · bamboo jade-leaf pearl cloud-scroll
    [143, 108, 34, 106],  // 切面水晶 · pearl gem xiaoxue pixel-star
    [171, 76, 112, 169],  // 蓝白海岸 · wave summer-bay shell compass
    [129, 108, 106, 143], // 黑金典藏 · cash gem pixel-star pearl
    [105, 151, 145, 15],  // 抹茶奶绿 · leaf cookie bamboo lichun
    [137, 105, 131, 139], // 莓果撞色 · heart leaf peach coral-bow
    [146, 110, 111, 109], // 春·花间蝶 · flower-pink bee tulip daisy
    [171, 112, 114, 113], // 夏·逐浪湾 · wave shell sun beachball
    [27, 115, 116, 165],  // 秋·枫林集 · liqiu acorn ginkgo pear
    [118, 34, 35, 117],   // 冬·雪夜灯 · fir xiaoxue daxue mitten
    [120, 121, 122, 124], // 像素冒险 · pixel-coin pixel-pipe pixel-wall pixel-flag
    [174, 175, 176, 177], // 七彩葫芦 · vine
    [119, 181, 169, 144], // 云端巡航 · sky-patrol
    [109, 119, 148, 105], // 纸鸢放学 · paper-kites
    [145, 63, 172, 64],   // 少年棋社 · go-club
    [182, 106, 108, 75],  // 随身磁带 · tape
    [183, 113, 148, 109], // 积木小镇 · blocks
    [184, 15, 171, 145],  // 墨池初晴 · reed
    [44, 153, 130, 146],  // 莲火红绫 · ribbon
    [130, 133, 144, 69],  // 鹿鸣沙海 · desert
    [130, 43, 131, 129],  // 云上仙阙 · cloud-palace
    [146, 171, 0, 143],   // 海棠游鲤 · carp
    [145, 185, 172, 135], // 竹隐来信 · forest-letter
    [51, 119, 148, 186],  // 云游小屋 · flying-home
    [135, 187, 47, 106],  // 天灯夜航 · sky-lights
    [34, 70, 117, 35],    // 冰晶城 · glass-tower
    [112, 143, 136, 171], // 珊瑚来客 · reef
    [146, 47, 188, 172],  // 花间小站 · spring-train
    [135, 160, 186, 104], // 午夜邮差 · post-cat
    [180, 106, 183, 124], // 蘑菇远征 · cap-scout
    [157, 54, 156, 106],  // 星环漫游 · orbital
    [189, 169, 104, 108], // 黄铜齿轮 · brass
    [115, 185, 105, 118], // 橡果林间 · oak
    [152, 151, 139, 137], // 糖果飞艇 · sugar-boat
    [147, 168, 105, 109], // 雨巷茶铺 · rain-tea
];

/// 绘制图集里的单个挂件，拖动不裁剪或复制整张图。
fn charm(c: &mut Canvas, sheet: Option<&Canvas>, cell: usize, dst: Area) {
    if let Some(img) = sheet {
        let i = cell as i32;
        c.blit_part(img, rect(i % 10 * 96, i / 10 * 96, 96, 96), dst);
    }
}

fn mix(a: u32, b: u32, percent: u32) -> u32 {
    let channel =
        |shift: u32| ((((a >> shift) & 255) * (100 - percent) + ((b >> shift) & 255) * percent) / 100) << shift;
    0xff000000 | channel(16) | channel(8) | channel(0)
}

/// 自选图片仅接受普通 PNG。先核对来源与尺寸，再用内存画布重新编码，不转存路径及图片附加信息。
pub(super) fn read_charm_png(bytes: &[u8]) -> io::Result<Canvas> {
    if bytes.len() > 4_000_000
        || bytes.len() < 33
        || !bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || &bytes[12..16] != b"IHDR"
    {
        return Err(io::Error::other("挂饰需要静态 PNG 图片"));
    }
    let mut pos = 8;
    let mut end = false;
    while pos + 12 <= bytes.len() {
        let len = u32::from_be_bytes(bytes[pos..pos + 4].try_into().unwrap()) as usize;
        let kind = &bytes[pos + 4..pos + 8];
        pos += 12 + len;
        if kind == b"acTL" || pos > bytes.len() {
            return Err(io::Error::other("挂饰不接受动画或损坏的 PNG"));
        }
        if kind == b"IEND" {
            end = true;
            break;
        }
    }
    let dim = |i: usize| u32::from_be_bytes(bytes[i..i + 4].try_into().unwrap());
    if !end || pos != bytes.len() || !(1..=4096).contains(&dim(16)) || !(1..=4096).contains(&dim(20)) {
        return Err(io::Error::other("挂饰图像尺寸或数据不符合要求"));
    }
    Canvas::memory(bytes, 192)
}
pub(super) fn theme_picture(text: &str) -> io::Result<Canvas> {
    read_charm_png(&crate::tools::convert::decode_bytes(text)?)
}

// 葫芦依次挂出六种配色，与主图组成七色。样卡和实物共用这个序列。
const VINE_CHARMS: [usize; 6] = [174, 175, 176, 177, 178, 179];

/// 环境装饰只占绳下空隙，动画时不移动原挂点。图集外的主挂饰复用用户显式导入的静态图片。
#[derive(Clone, Copy)]
struct Decoration<'a> {
    id: usize,
    sheet: Option<&'a Canvas>,
    custom: Option<&'a Canvas>,
    scale: i32,
    density: i32,
    phase: f32,
}
impl Decoration<'_> {
    fn item(self, c: &mut Canvas, slot: usize, point: (i32, i32), size: i32, sway: i32) {
        let (x, y) = point;
        let id = self.id;
        let m = MATERIALS[id];
        let cell = id - SPRING - 1;
        let index = if slot == 0 {
            cell
        } else if id == 97 {
            VINE_CHARMS[slot - 1]
        } else {
            CHARMS[cell][slot - 1] as usize
        };
        let step = (size / 6).max(2);
        let center = x + sway;
        let float = (self.phase * 2.4 + x as f32 * 0.031).sin();
        let wave = if self.phase > 0. { (float * size as f32 * 0.048).round() as i32 } else { 0 };
        let offset = match id {
            97 | 108 | 118 => {
                if slot == 0 {
                    step
                } else {
                    (slot % 3) as i32 * step + 2
                }
            }
            98 | 99 | 109 | 110 | 119 => {
                if slot == 0 {
                    step * 2 + wave
                } else {
                    step + wave
                }
            }
            100 | 102 | 111 | 113 | 117 => 2,
            115 => {
                if slot == 0 || slot == 1 {
                    step + wave
                } else {
                    step * 2 + wave
                }
            }
            103 | 104 | 107 | 112 | 116 | 120 => step + wave + (slot % 2) as i32 * step,
            _ => step,
        };
        let area = rect(center - size / 2, y + offset, size, size);
        let pivot = area.y + size / 3;
        let custom = self.custom.filter(|_| slot == 0);
        if custom.is_some() || id >= 97 {
            match id {
                115 => {
                    // 吊桥两侧承重，角色立在木台上。像素画布保留 5/64 透明边，不让脚底悬空。
                    let half = (size * 7 / 16).max(5);
                    let base = area.y + size * 59 / 64;
                    if slot == 0 || slot == 1 {
                        for k in [-1, 1] {
                            let u = center + k * (half - 2);
                            c.stroke(&[(x + k * (half / 2), y), (u, base)], (size as f32 / 26.).max(1.), 0xff975634);
                            c.fill(rect(x + k * (half / 2) - 2, y - 2, 4, 5), m.ink);
                            c.fill(rect(x + k * (half / 2) - 1, y - 2, 2, 2), m.trim);
                        }
                        c.fill(rect(center - half, base, 2 * half, step.max(3)), 0xff382f54);
                        c.fill(rect(center - half + 1, base + 1, 2 * half - 2, (step - 3).max(1)), 0xffc25938);
                        if size >= 26 {
                            c.fill(rect(center - half + 1, base, 2 * half - 2, 2), 0xffffd976);
                            c.fill(rect(center - 2, base + 2, 2, (step - 3).max(1)), 0xff522c35);
                        }
                    } else {
                        c.stroke(&[(x, y), (center, pivot)], 2., 0xff553c56);
                        c.fill(rect(x - 3, y - 3, 6, 6), m.trim);
                    }
                }
                97 | 108 | 118 => {
                    c.stroke(
                        &[(x, y), (center + step, y + 4), (center, pivot)],
                        if size < 22 { 1.5 } else { 3. },
                        0xff456c35,
                    );
                    if size >= 26 {
                        c.stroke(&[(x, y + 1), (x - step, y + step), (x - 2 * step, y + step)], 2.1, 0xff46753a);
                        charm(c, self.sheet, 105, rect(x - step * 3, y, step * 3, step * 2));
                    }
                }
                109 | 110 | 119 | 98 | 99 => {
                    c.stroke(&[(x, y), (center, pivot)], 2., m.ink);
                    if size > 26 && slot == 0 {
                        for dx in [-step, step] {
                            c.stroke(&[(x, y), (center + dx, pivot)], 1.4, m.cord);
                        }
                    }
                    c.rounded(rect(x - 3, y - 3, 6, 6), 3, m.trim)
                }
                102 | 113 | 117 | 100 | 111 => {
                    let ww = (size * 2 / 3).max(8);
                    c.rounded(rect(center - ww / 2, y - 3, ww, step + 5), 2, m.ink);
                    c.fill(rect(center - ww / 2 + 2, y - 2, ww - 4, 3), m.trim);
                    c.stroke(&[(x, y + step), (center, area.y + size / 4)], 2., m.ink);
                }
                103 | 107 | 112 => {
                    c.stroke(&[(x, y), (center, pivot)], 1.8, tint(m.cord, 210));
                    if size >= 28 {
                        c.outline(rect(x - step * 2, y + 3, step, step), true, 1.4, m.cord);
                        c.outline(rect(x + step, y + size / 3, step, step), true, 1.6, m.trim);
                        if id == 103 {
                            c.outline(
                                rect(center - size / 2, area.y + size * 3 / 4, size, step),
                                true,
                                1.,
                                tint(m.ink, 170),
                            );
                        }
                    }
                }
                104 | 106 | 116 => {
                    c.stroke(&[(x, y), (center, pivot)], 2., m.trim);
                    if size >= 28 {
                        c.outline(area.inset(2), true, 1.5, tint(m.cord, 146));
                    }
                }
                _ => {
                    c.stroke(&[(x, y), (center, pivot)], 2., m.ink);
                    c.rounded(rect(x - 3, y - 3, 6, 6), 3, m.trim);
                }
            }
            if let Some(img) = custom {
                c.blit(img, area.fit(img.w, img.h))
            } else {
                charm(c, self.sheet, index, area)
            }
        } else {
            pendant(c, self.sheet, id, slot, (x, y), size, sway)
        }
    }
}

/// 挂饰的位置按挂点计算。拖动时只有细线和下端的吊坠侧摆，上面的扣环永远压在杆线上。
fn pendant(c: &mut Canvas, sheet: Option<&Canvas>, id: usize, which: usize, (x, y): (i32, i32), size: i32, sway: i32) {
    let m = MATERIALS[id];
    let cell = id - SPRING - 1;
    let sprite = if which == 0 { cell } else { CHARMS[cell][which - 1] as usize };
    let miniature = size < 25;
    let cx = x + sway;
    let offset = if miniature {
        6
    } else if which == 0 {
        size / 4
    } else if id == PIXEL_TRAIL {
        [0, 6, 15, 9, 13][which]
    } else {
        (size / 5).clamp(6, 9)
    };
    let y0 = y + offset;
    let k = if miniature {
        2
    } else if which == 0 {
        4
    } else {
        3
    };
    let brass = if matches!(id, 17..=31 | 56..=63 | 84..=86 | 89 | 94) { 0xffffce63 } else { m.trim };
    let end = y0 + size * 2 / 5;
    let cord = [(x, y), (cx, end)];
    c.stroke(&cord, if miniature { 1.9 } else { 3.1 }, tint(m.ink, 214));
    c.stroke(&cord, if miniature { 1. } else { 1.6 }, brass);
    let round = if id == PIXEL_TRAIL { 1 } else { k };
    c.rounded(rect(x - k, y - k, k * 2, k * 2 + 2), round, m.ink);
    c.rounded(rect(x - k + 1, y - k + 1, k * 2 - 2, k * 2), round, brass);
    c.fill(rect(x - 1, y - k + 2, 1, k), 0xdfffffff);
    if !miniature && which == 0 {
        c.rounded(rect(cx - 4, y0 - 2, 8, 8), round, m.ink);
        c.rounded(rect(cx - 3, y0 - 1, 6, 6), round, m.cord);
        c.rounded(rect(cx - 2, y0, 3, 2), 1, 0xceffffff);
    }
    if size >= 42 && id != PIXEL_TRAIL {
        // 低透明的光晕局限在挂饰周围，保留深色桌面上小图形的轮廓。
        let light = if id == SEASONS[3] && which == 0 { 0xffffcd68 } else { brass };
        let pad = size / 9;
        c.rounded(rect(cx - size / 2, y0, size, size), size / 2, tint(light, 20));
        c.rounded(rect(cx - size / 2 + pad, y0 + pad, size - pad * 2, size - pad * 2), size / 2 - pad, tint(light, 24));
    }
    charm(c, sheet, sprite, rect(cx - size / 2, y0, size, size));
}

/// 挂饰不占用点击区。每端按自己的余量安排主图和配件，边角和窄屏留出摆幅。
fn charm_row(
    c: &mut Canvas,
    decor: Decoration,
    (edge, room, dir): (i32, i32, i32),
    hang: impl Fn(i32) -> i32,
    pull: f32,
) {
    if room < 23 {
        return;
    }
    // 每个挂点至少留约 50 个逻辑像素。两端独立计算，空闲侧无需迁就拥挤侧。
    let id = decor.id;
    let stride = if id == 115 && room >= 225 { 64 } else { 54 };
    let count = (((room + 11) * decor.density) / (stride * 100)).clamp(1, (room / 24).clamp(1, 18));
    let pitch = room / count;
    for j in 0..count {
        let x = edge + dir * ((2 * j + 1) * room / (2 * count));
        let which = if id == 97 {
            if decor.custom.is_some() && j % 2 == 0 {
                0
            } else if dir > 0 {
                j as usize % 7
            } else {
                6 - j as usize % 7
            }
        } else if id == 115 {
            if dir > 0 {
                [0, 1, 2, 3, 2, 1][j as usize % 6]
            } else {
                [4, 3, 2, 1, 0, 1][j as usize % 6]
            }
        } else if id == PIXEL_TRAIL {
            // 保留左侧起点与右侧终点。短绳放不下全部道具时仍保留主角。
            if dir > 0 {
                [0, 1, 2, 3, 1, 0, 1, 3][j as usize % 8]
            } else {
                [4, 3, 1, 2, 1, 0, 1, 3][j as usize % 8]
            }
        } else if j % 2 == i32::from(count == 3) {
            0
        } else {
            let slot = j as usize / 2 % 4;
            if dir > 0 {
                [1, 3, 2, 4][slot]
            } else {
                [2, 4, 1, 3][slot]
            }
        };
        let target = match (id, which) {
            (_, 0) => 60,
            (115, 1) => 50,
            (PIXEL_TRAIL, 1) => 32,
            (PIXEL_TRAIL, _) => 45,
            (_, 1 | 2) => 38,
            _ => 33,
        };
        let target = if id == 97 {
            if j % 2 == 0 {
                56
            } else {
                46
            }
        } else {
            target
        };
        let size = (target * decor.scale / 100).clamp(14, (pitch - 4).clamp(14, 84));
        let swing = (pull * 0.08).clamp(-8., 8.) * size as f32 / 60.;
        let limit = ((pitch - size) / 2).max(0) as f32;
        let sway = -(dir as f32) * swing.clamp(-limit, limit);
        decor.item(c, which, (x, hang(x)), size, sway.round() as i32);
    }
}

/// 先缩小到各排挂件共同空出的两端，中间的小挂饰再逐个避开后排露出的卡片。
fn hanging_charms(
    c: &mut Canvas,
    w: i32,
    slots: (i32, i32, i32, i32),
    rear: &Hits,
    y: impl Fn(f32) -> i32,
    pull: f32,
    decor: Decoration,
) {
    let id = decor.id;
    let (start, pitch, n, right) = slots;
    let hang = |x: i32| y(x as f32 / w as f32);
    let left = if w < 760 { 114 } else { 148 };
    let (mut a, mut b) = if n == 0 { (w / 2 - 93, w / 2 + 93) } else { (start, start + n * pitch) };
    for &(r, act) in rear {
        if r.h > 0 && matches!(act, Act::Card(..)) {
            a = a.min(r.x - 9);
            b = b.max(r.x + r.w + 9);
        }
    }
    let right_edge = w - right.max(left);
    let space = (a - left).min(right_edge - b);
    for (edge, room, dir) in [(left, a - left, 1), (right_edge, right_edge - b, -1)] {
        if id > SPRING {
            charm_row(c, decor, (edge, room, dir), hang, pull);
            continue;
        }
        if room < 30 {
            continue;
        }
        if room < 70 {
            let x = edge + dir * room / 2;
            spring_knot(c, x, hang(x), 8);
            continue;
        }
        // 两侧都能容纳灯笼时保持成对。窄屏若只空出一侧，则可独立挂一盏。
        let width = if space >= 70 { space } else { room };
        let count = match width {
            0..=149 => 1,
            150..=235 => 2,
            236..=379 => 3,
            380..=539 => 4,
            _ => 5,
        };
        let count = ((count * decor.density + 50) / 100).clamp(1, (room / 62).max(1));
        let factor = (decor.scale as f32 / 100.).min(room as f32 / count as f32 / 60.);
        for j in 0..count {
            let x = edge + dir * (2 * j + 1) * room / (2 * count);
            if j % 2 == 1 {
                spring_knot(c, x, hang(x), 13);
            } else {
                let big = j % 4 == 0;
                // 流苏借用下拉和回弹的位移向两侧拂开，绳子静止后立即停帧。
                let sway = -(dir as f32) * (pull * 0.085).clamp(-8., 8.);
                spring_lantern(
                    c,
                    x,
                    hang(x),
                    factor * if big { 1. } else { 0.82 },
                    big,
                    sway + if decor.phase > 0. { (decor.phase * 2.5 + j as f32).sin() * 3. } else { 0. },
                );
            }
        }
    }
    // 满架时只占用挂件之间的窄缝，后排缩略图不因装饰而丢失可点击面积。
    for i in 1..n {
        let x = start + i * pitch;
        if !(left..=right_edge).contains(&x)
            || rear.iter().any(|(area, act)| {
                area.h > 0 && matches!(act, Act::Card(..)) && (area.x - 8..area.x + area.w + 8).contains(&x)
            })
        {
            continue;
        }
        if id > SPRING {
            // 两张卡之间只有 18 个逻辑像素，配件和小主图交替，避免占用缩略图本身。
            let which = if i % 2 == 0 { 0 } else { 1 + (i as usize / 2 % 4) };
            if decor.density >= 70 || i % 2 == 0 {
                decor.item(c, which, (x, hang(x)), (18 * decor.scale / 100).clamp(11, 18), 0);
            }
        } else if i % 2 == 0 {
            spring_lantern(c, x, hang(x), 0.27, false, 0.);
        } else {
            spring_knot(c, x, hang(x), 5);
        }
    }
}

/// 装饰只沿前景绳布置，预览和真实挂架共用挂点，不额外开定时器。
fn ornaments(c: &mut Canvas, id: usize, r: Area, slots: Option<(i32, i32, i32, i32)>, y: impl Fn(f32) -> i32) {
    let mini = slots.is_none();
    let inset = if mini {
        0
    } else if r.w < 760 {
        114
    } else {
        148
    };
    let right = slots.map_or(0, |p| p.3).max(inset);
    let available = r.w - inset - right;
    if available < 36 {
        return;
    }

    let interval = match id {
        12 => 74,
        13 => 98,
        _ => 86,
    };
    let count = if mini { 3 } else { (available / interval).clamp(2, 38) };
    let step = available as f32 / count as f32;
    let mut previous = -interval;
    for i in 0..count {
        let mut local = if mini { r.w * (1 + i * 3) / 8 } else { inset + (step * (i as f32 + 0.5)) as i32 };
        // 只移动装饰。夹子与卡片命中区域始终取原挂点，满架时把大挂饰收进卡片间的空隙。
        let mut tight = mini && i == 1;
        if let Some((start, pitch, n, _)) = slots {
            if n == 0 {
                if (local - r.w / 2).abs() < 92 {
                    continue;
                }
            } else if local >= start - 14 && local <= start + n * pitch + 14 {
                let slot = ((local - start + pitch / 2) / pitch).clamp(0, n);
                local = start + slot * pitch;
                tight = slot > 0 && slot < n;
                if local < inset || local > r.w - right {
                    continue;
                }
            }
            if local - previous < interval.min(pitch) / 2 {
                continue;
            }
            previous = local;
        }
        let x = r.x + local;
        let t = y(local as f32 / r.w as f32);
        match id {
            12 => {
                let drop = if mini {
                    6
                } else if tight {
                    10
                } else {
                    [12, 15, 10, 17][i as usize % 4]
                };
                let cy = t + drop;
                let bulb = if mini {
                    3
                } else if tight {
                    5
                } else {
                    6
                };
                let ring =
                    |c: &mut Canvas, rad: i32, col| c.rounded(rect(x - rad, cy - rad, rad * 2, rad * 2), rad, col);
                if !mini {
                    for (rad, alpha) in [(19, 8), (16, 12), (14, 16), (12, 25), (10, 30), (8, 48)] {
                        ring(c, rad, tint(0xffffc04b, alpha))
                    }
                    c.stroke(&[(x, t), (x, cy - 5)], 1.7, 0xff835631);
                    c.rounded(rect(x - 3, cy - 9, 6, 6), 2, 0xff88502a);
                    c.fill(rect(x - 2, cy - 8, 4, 1), 0xfff5c380)
                } else {
                    c.stroke(&[(x, t), (x, cy - 1)], 1., 0xffefb65f);
                    ring(c, 6, 0x33ffb940);
                    ring(c, 4, 0x60ffd866);
                }
                ring(c, bulb, 0xffda8836);
                ring(c, bulb - 1, 0xffffd16c);
                if !mini {
                    ring(c, 3, 0xfffff2b3)
                }
                c.rounded(rect(x - bulb / 2, cy - bulb / 2, bulb / 2 + 1, bulb / 2 + 1), 2, 0xfffffff5);
            }
            13 => {
                let side = if i % 2 == 0 { 1 } else { -1 };
                let k = if mini {
                    0.58
                } else if tight {
                    0.73
                } else {
                    1.
                };
                let point = |dx: f32, dy: f32| PointF { X: x as f32 + dx * k * side as f32, Y: t as f32 + dy * k };
                let end = if tight {
                    -1.
                } else if i % 3 == 0 {
                    7.
                } else {
                    3.
                };
                c.strand(&[point(-15., 0.), point(-7., 4.), point(1., end)], 1.6 * k, 0xff527055);
                c.polygon(
                    &[point(-11., 2.), point(-16., -4.), point(-25., -5.), point(-20., 1.), point(-16., 3.)],
                    0xff69996d,
                );
                c.polygon(
                    &[point(-7., 4.), point(-15., 5.), point(-20., 12.), point(-12., 11.), point(-8., 8.)],
                    0xff86ae76,
                );
                if !mini {
                    c.strand(&[point(-13., 1.), point(-21., -3.)], 0.85, 0xffb6d391);
                    c.strand(&[point(-8., 5.), point(-17., 10.)], 0.8, 0xffdaedac);
                    c.strand(&[point(8., 0.), point(15., -6.)], 1.3, 0xff74603e);
                    c.strand(&[point(15., -6.), point(17., -8.)], 5.5, 0xffe0879b)
                }
                let flower = point(1., end);
                for j in 0..5 {
                    let theta = j as f32 * std::f32::consts::TAU / 5.;
                    let (sn, cs) = theta.sin_cos();
                    let petal = |u: f32, v: f32| PointF {
                        X: flower.X + (u * cs + v * sn) * k,
                        Y: flower.Y + (u * sn - v * cs) * k,
                    };
                    c.strand(&[petal(0., 3.), petal(0., 6.)], 7.5 * k, 0xffd87592);
                    c.strand(
                        &[petal(0., 2.), petal(0., 6.)],
                        6.1 * k,
                        if j % 2 == 0 { 0xffffbfd0 } else { 0xffffd9e1 },
                    );
                    if !mini {
                        c.strand(&[petal(0., 2.), petal(-0.9, 5.1)], 1.1, 0xffeb8fa4)
                    }
                }
                let a = if mini { 1 } else { 2 };
                c.rounded(rect(flower.X as i32 - a, flower.Y as i32 - a, 2 * a, 2 * a), a, 0xffffc154)
            }
            15 => {
                let cy = t + if mini {
                    6
                } else if tight {
                    10
                } else {
                    [11, 16, 10, 14][i as usize % 4]
                };
                let radius = if mini {
                    if i == 0 {
                        6.
                    } else {
                        4.
                    }
                } else if tight {
                    6.
                } else if i % 3 == 0 {
                    9.
                } else {
                    7.
                };
                let point = |u: f32, v: f32| PointF { X: x as f32 + radius * u, Y: cy as f32 + radius * v };
                c.stroke(&[(x, t), (x, cy - 2)], if mini { 0.9 } else { 1.2 }, 0xff9376bf);
                if !mini {
                    c.rounded(rect(x - 12, cy - 12, 24, 24), 12, 0x254931be);
                    c.rounded(rect(x - 9, cy - 9, 18, 18), 9, 0x36ab83fb);
                    for dx in [-19, 21] {
                        let ly = y((local + dx) as f32 / r.w as f32);
                        c.rounded(rect(x + dx - 2, ly - 2, 4, 4), 2, 0xffffdda3)
                    }
                }
                if mini && i == 0 || !mini && i % 4 == 1 {
                    // 月牙由两道圆弧围成，内侧保留桌面本身的颜色。
                    let shape = std::array::from_fn::<_, 30, _>(|j| {
                        if j < 17 {
                            let a = -1.42 - j as f32 * 3.9 / 16.;
                            point(a.cos(), a.sin())
                        } else {
                            let a = 1.4 + (j - 17) as f32 * 2.77 / 12.;
                            point(0.49 + 0.93 * a.cos(), -0.23 + 0.93 * a.sin())
                        }
                    });
                    c.polygon(&shape, 0xffffd88d)
                } else {
                    let star = |scale: f32| {
                        std::array::from_fn::<_, 8, _>(|j| {
                            let (sn, cs) = (j as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                            let d = if j % 2 == 0 { scale } else { 0.37 * scale };
                            point(sn * d * 0.87, cs * d)
                        })
                    };
                    c.polygon(&star(1.1), 0xff7864a8);
                    c.polygon(&star(0.9), if i % 2 == 0 { 0xffffe2a2 } else { 0xffe3deff })
                }
            }
            _ => {}
        }
    }
}

/// 样卡与实际挂架沿用同一条中心线，碰撞、夹子和拖动回弹都以它为准。
fn material(
    c: &mut Canvas,
    r: Area,
    id: usize,
    row: usize,
    motion: Option<(f32, f32)>,
    active: bool,
    (s, trial, pinned): (&State, Option<LineEdit>, bool),
) {
    let line = trial.unwrap_or_else(|| LineEdit::from_state(s));
    let gap = (s.rod_gap, line.curve);
    let miniature = motion.is_none();
    let (anchor, pull) = motion.unwrap_or((0.5, 0.));
    let k = if miniature { 0.35 } else { 1. };
    let y = |f: f32| r.y + (height(id, row, f, anchor, pull, gap) * k).round() as i32;
    let alpha = if miniature { 246 } else { 255 };
    let rigid = matches!(id, 5 | 6 | 8..=10);
    let n = if rigid {
        1
    } else if miniature {
        30
    } else {
        84
    };
    let path: Vec<_> = (0..=n)
        .map(|i| {
            let f = i as f32 / n as f32;
            PointF { X: r.x as f32 + r.w as f32 * f, Y: r.y as f32 + height(id, row, f, anchor, pull, gap) * k }
        })
        .collect();
    let mut band = Vec::with_capacity(path.len());
    if pinned {
        // GDI+ 的像素画笔宽度不随窗口 DPI 变化，改用逻辑坐标的窄多边形保证上下各 12 像素可投放。
        band.extend(path.iter().map(|p| PointF { X: p.X, Y: p.Y - 13. }));
        band.extend(path.iter().rev().map(|p| PointF { X: p.X, Y: p.Y + 13. }));
        c.polygon(&band, 0x02000000);
    }
    let mut layer = |c: &mut Canvas, dy: f32, thickness: f32, color: u32| {
        band.clear();
        band.extend(path.iter().map(|p| PointF { X: p.X, Y: p.Y + dy * k }));
        c.strand(&band, (thickness * k).max(0.75), color)
    };
    if !miniature && s.minimal_rack && trial.is_none() {
        let ink = s.rack().rods[row].marker.unwrap_or(MATERIALS[id].ink);
        layer(c, 1., if active { 3.2 } else { 2. }, 0x47ffffff);
        layer(c, 0., if active { 2.2 } else { 1.4 }, tint(ink, if active { 230 } else { 124 }));
        return;
    }
    // 后排保留同一套几何和材质，用窄轮廓代替反复叠加高光，避免多根绳抢前景。
    if !active {
        let color = match id {
            11 => line.color,
            13 => 0xff527757,
            14 => 0xff107b90,
            15 => 0xff7761af,
            _ => MATERIALS[id].ink,
        };
        if id == 7 {
            for (i, shade) in RAIN.iter().enumerate() {
                layer(c, (i as f32 - 3.) * 1.13, 1.25, tint(*shade, 135))
            }
        } else {
            let size = if rigid {
                8.5
            } else if id == 11 {
                line.width as f32 * 0.64
            } else {
                3.8
            };
            layer(c, 0., size, tint(color, 142));
            layer(c, -size * 0.13, (size * 0.48).max(1.), if id == SPRING { 0xadffc564 } else { 0x7effffff });
            if rigid {
                for x in [r.w / 6, r.w - r.w / 6] {
                    let t = y(x as f32 / r.w as f32);
                    c.rounded(rect(x - 7, t - 6, 14, 12), 3, tint(color, 210));
                    c.rounded(rect(x - 5, t - 4, 10, 3), 1, 0xa8fcf8f4);
                    c.rounded(rect(x - 2, t, 4, 4), 2, 0xacaab4bd)
                }
            }
        }
        return;
    }
    if !miniature {
        let size = if rigid || id == 7 {
            16.
        } else if id == 11 {
            line.width as f32
        } else {
            7.
        };
        layer(c, 1.8, size + 4., 0x16102338);
        layer(c, 1.1, size + 1.7, 0x21112738);
        if s.rack().rods.len() > 1 {
            layer(c, 0., size + 6., tint(MATERIALS[id].ink, 24));
            layer(c, 0., size + 2.2, 0x6bfaffff)
        }
    }
    if matches!(id, 8 | 9) {
        let glass = id == 8;
        let edge = if glass { 0xff70abbe } else { 0xff6abdb3 };
        layer(c, 2.5, 19., 0x27203558);
        layer(c, 0., 16., tint(edge, alpha * 3 / 4));
        layer(
            c,
            0.,
            14.,
            tint(if glass { 0xffc6e6ec } else { 0xffdcf4f3 }, if glass { alpha * 4 / 5 } else { alpha / 2 }),
        );
        layer(c, -5.8, 2.2, tint(WHITE, alpha));
        layer(c, -3., 3., tint(WHITE, alpha / 3));
        layer(c, 5.6, 1.4, tint(WHITE, alpha * 3 / 4));
        if glass && !miniature {
            for x in (0..r.w).step_by(6) {
                let t = y(x as f32 / r.w as f32);
                c.fill(rect(r.x + x, t + (x * 37 % 9) - 4, 2, 1), 0x70f8ffff)
            }
        }
        for x in [r.w / 6, r.w - r.w / 6] {
            let center = y(x as f32 / r.w as f32);
            let x = r.x + x;
            if miniature {
                c.rounded(rect(x - 1, r.y - 3, 3, center - r.y + 4), 1, edge)
            }
            let half = if miniature { 3 } else { 9 };
            c.rounded(rect(x - half, center - half, half * 2, half * 2), 4, tint(edge, alpha));
            c.rounded(rect(x - half + 1, center - half + 1, half * 2 - 2, half * 2 - 2), 4, tint(WHITE, alpha * 3 / 4));
            if !miniature {
                c.rounded(rect(x - 4, center - 4, 8, 8), 4, tint(edge, alpha))
            }
        }
    } else if rigid {
        let steel = id == 6;
        let shades = if id == 10 {
            [0xff39211b, 0xff6f4230, 0xff976044, 0xffbc896a, 0xff925840, 0xff744532, 0xff623a2a, 0xff462619, 0xff2f1b16]
        } else if steel {
            [0xff51677a, 0xff94a8bb, 0xffd8e8f1, 0xfffbfdff, 0xffc2d6e3, 0xff859caf, 0xff607889, 0xff455969, 0xff8ca6ba]
        } else {
            [0xff864523, 0xffb26a36, 0xffe2a15c, 0xffffcf87, 0xffedb06c, 0xffcd8241, 0xffb36933, 0xff884725, 0xff66351e]
        };
        if !miniature {
            layer(c, 2.8, 17., 0x33182c40)
        }
        layer(c, 0., 16., tint(shades[0], alpha));
        for (i, shade) in shades.iter().enumerate() {
            layer(c, i as f32 * 1.8 - 7., 2.15, tint(*shade, alpha))
        }
        // 圆管的高光随圆截面从亮面过渡到背光面，保留细小的环境反光带。
        if steel {
            layer(c, -2.65, 0.85, tint(0xfff9feff, alpha));
            layer(c, 3.4, 0.8, tint(0xff455569, alpha / 2));
            layer(c, 6.5, 0.9, tint(0xffebf8ff, alpha * 2 / 3));
            if !miniature {
                for f in [0.095, 0.32, 0.69, 0.895] {
                    let x = r.x + (f * r.w as f32) as i32;
                    for (dx, width) in [(0, 16.), (17, 4.), (25, 2.)] {
                        c.stroke(&[(x + dx, y(f) + 4), (x + dx + 8, y(f) - 4)], width * 0.32, 0x39f6ffff);
                    }
                }
            }
        }
        // 木纹沿杆身走向延伸，拉动时跟随两端的高度插值。
        if !steel && !miniature {
            for (i, x) in (0..r.w).step_by(105).enumerate() {
                let line = |dx: i32, dy: i32| {
                    let u = (x + dx).min(r.w);
                    (r.x + u, y(u as f32 / r.w as f32) + dy)
                };
                let base = ((i * 17 + row * 11) % 5) as i32 - 2;
                let bend = if i % 2 == 0 { 1 } else { -1 };
                c.stroke(
                    &[line(0, base - 2), line(32, base - 2 + bend), line(81, base - 3), line(104, base - 2)],
                    0.75,
                    0x6bfbe2ae,
                );
                c.stroke(
                    &[line(2, base), line(35, base - 1), line(52, base + 1), line(82, base), line(103, base)],
                    0.85,
                    0x604d2c14,
                );
                c.stroke(&[line(11, base + 3), line(39, base + 2), line(67, base + 3)], 0.8, 0x79ffd196);
                if i % 3 == 1 {
                    let (u, v) = line(50, base - 1);
                    c.outline(rect(u - 7, v - 1, 14, 3), true, 0.8, 0x725f341b);
                    c.stroke(
                        &[line(43, base - 2), line(48, base - 3), line(55, base - 3), line(63, base - 1)],
                        0.7,
                        0x75f9daa0,
                    )
                }
            }
        }
        for x in [r.w / 6, r.w - r.w / 6] {
            let mid = y(x as f32 / r.w as f32);
            let x = r.x + x;
            if miniature {
                c.rounded(rect(x - 2, r.y - 5, 4, mid - r.y + 5), 2, shades[6]);
                c.rounded(rect(x - 5, r.y - 6, 10, 3), 1, shades[5]);
                c.rounded(rect(x - 3, mid - 4, 6, 8), 2, shades[5]);
            } else {
                c.rounded(rect(x - 10, mid - 11, 20, 22), 5, tint(shades[0], alpha));
                c.rounded(rect(x - 9, mid - 10, 18, 19), 4, tint(shades[5], alpha));
                c.rounded(rect(x - 7, mid - 9, 14, 5), 2, tint(shades[3], alpha));
                c.rounded(rect(x - 3, mid - 3, 6, 6), 3, tint(shades[7], alpha));
                c.rounded(rect(x - 2, mid - 2, 4, 4), 2, tint(shades[2], alpha));
                c.stroke(&[(x - 1, mid + 1), (x + 1, mid - 1)], 0.9, tint(shades[7], alpha));
            }
        }
    } else if id == 7 {
        layer(c, 2., 18., 0x27443561);
        layer(c, 0., 17.5, tint(0xfffcf4ff, alpha));
        for (i, col) in RAIN.iter().enumerate() {
            layer(c, (i as f32 - 3.) * 2.15, 2.55, tint(*col, alpha))
        }
        layer(c, -5.5, 0.85, 0x90fff5da);
        layer(c, -1.8, 2., 0x35fffef7);
        layer(c, 6.8, 0.9, 0x554947ad);
    } else {
        let (edge, base, light, size) = match id {
            12 => (0xff674125, 0xffbd8247, 0xffffce88, 4.6),
            13 => (0xff385d46, 0xff759c62, 0xffb6cc8d, 4.8),
            14 => (0xff163e57, 0xff107b90, 0xff74d6da, 8.),
            15 => (0xff2b295a, 0xff7265b5, 0xffcbbcff, 5.),
            SPRING => (0xff790d21, 0xffd7212f, 0xffff8650, 7.4),
            PIXEL_TRAIL | 115 => (0xff1a2b46, 0xff70352f, 0xffbb6e2d, 10.),
            95 => (0xff526eaa, 0xff88c1ef, 0xfff2ffff, 7.2),
            17.. => {
                let m = MATERIALS[id];
                let size = match id {
                    32..=55 | 64..=67 => 4.8,
                    72..=79 | 84..=87 => 8.,
                    _ => 6.4,
                };
                (mix(m.ink, 0xff101522, 24), m.cord, mix(m.cord, WHITE, 53), size)
            }
            11 => (
                0xff000000 | ((line.color & 0x00fefefe) >> 1),
                line.color,
                0xff7f7f7f + ((line.color & 0x00fefefe) >> 1),
                line.width as f32,
            ),
            1 => (0xff865431, 0xffd89853, 0xffffd59b, 8.2),
            2 => (0xffa69882, 0xffe5d9c4, 0xfffffdf4, 6.5),
            3 => (0xff677b96, 0xff92aed0, 0xffdffbff, 5.5),
            4 => (0xff172535, 0xff435366, 0xff9baebf, 5.5),
            _ => (0xff4f657a, 0xffa9bccb, 0xfff5fbff, 4.8),
        };
        layer(c, 0., size + 0.6, edge);
        layer(c, -0.1, size - 0.8, base);
        layer(c, -size * 0.18, size * 0.54, tint(light, 138));
        layer(c, -size * 0.29, (size * 0.15).clamp(0.65, 1.4), tint(light, 246));
        layer(c, size * 0.29, (size * 0.18).max(0.7), tint(edge, 135));
        if id > SPRING {
            let m = MATERIALS[id];
            let step = match (id, miniature) {
                (PIXEL_TRAIL | 115, true) => 7,
                (PIXEL_TRAIL | 115, false) => 15,
                (_, true) => 13,
                (92..=95, _) => 23,
                _ => 32,
            };
            let begin = if matches!(id, PIXEL_TRAIL | 115) { 0 } else { 4 };
            for (i, x) in (begin..r.w).step_by(step).enumerate() {
                let u = r.x + x;
                let v = y(x as f32 / r.w as f32);
                let half = (size * k * 0.46).round() as i32;
                match id {
                    92 | 94 | 97 | 108 | 118 => {
                        // 叶梗沿切线附近短距离生长，下拉时叶尖和枝条仍接在一起。
                        let autumn = id == 94;
                        let side = if i % 2 == 0 { 1 } else { -1 };
                        let leaf = if autumn {
                            [0xffffaf29, 0xffe74923, 0xffef872e][i % 3]
                        } else {
                            [0xff65bf5e, 0xff1d9864][i % 2]
                        };
                        if miniature {
                            c.rounded(rect(u - 2, v - 2, 6, 4), 2, if i % 3 == 1 { m.trim } else { leaf });
                        } else {
                            let pt = |dx: i32, dy: i32| PointF { X: (u + side * dx) as f32, Y: (v + dy) as f32 };
                            let tip = if i % 3 == 1 { -7 } else { 7 };
                            c.polygon(&[pt(0, 0), pt(5, tip), pt(14, tip), pt(10, tip / 3)], leaf);
                            c.strand(&[pt(0, 0), pt(10, tip * 2 / 3)], 1., 0xd9faffbd);
                            if i % 3 != 0 {
                                c.rounded(rect(u - 4, v - 3, 7, 7), 3, m.ink);
                                c.rounded(rect(u - 3, v - 3, 6, 6), 3, m.trim);
                                c.rounded(rect(u - 2, v - 2, 3, 2), 1, 0xfffffce9);
                            }
                        }
                    }
                    93 | 103 | 107 | 112 | 120 => {
                        let dx = if miniature { 3 } else { 7 };
                        let next = |n: i32| y((x + n) as f32 / r.w as f32);
                        c.stroke(
                            &[(u, v), (u + dx, next(dx) - half), (u + dx * 2, next(dx * 2))],
                            if miniature { 1. } else { 1.8 },
                            0xe9e4fcff,
                        );
                        if !miniature {
                            c.rounded(rect(u - 2, v - 5, 4, 4), 2, 0xffe7ffff);
                            c.rounded(rect(u + 3, v - 8, 3, 3), 1, 0xffaefaff);
                        }
                    }
                    95 | 111 => {
                        if miniature {
                            c.rounded(rect(u - 2, v - 1, 4, 4), 2, 0xfffaffff);
                        } else {
                            let icicle = 7 + (i % 3) as i32 * 3;
                            let apex = |dx: i32, dy: i32| PointF { X: (u + dx) as f32, Y: (v + dy) as f32 };
                            c.polygon(&[apex(-3, 0), apex(4, 0), apex(0, icicle)], 0xff73bfed);
                            c.strand(&[apex(-2, 0), apex(0, icicle - 2)], 1.6, 0xffebffff);
                            if i % 3 == 1 {
                                c.rounded(rect(u - 8, v - 7, 16, 16), 8, 0x42ffd05a);
                                c.rounded(rect(u - 4, v - 3, 8, 8), 4, 0xffffbc41);
                                c.rounded(rect(u - 2, v - 2, 4, 4), 2, WHITE);
                            }
                        }
                    }
                    PIXEL_TRAIL | 115 => {
                        // 同一条物理曲线上铺砖，连接边逐段取样，避免回弹后悬空。
                        let x1 = (x + step as i32 - 1).min(r.w);
                        let v1 = y(x1 as f32 / r.w as f32);
                        let pt = |x: i32, y: i32| PointF { X: (r.x + x) as f32, Y: y as f32 };
                        let band = |c: &mut Canvas, top: i32, bottom: i32, color| {
                            c.polygon(
                                &[pt(x, v + top), pt(x1, v1 + top), pt(x1, v1 + bottom), pt(x, v + bottom)],
                                color,
                            );
                        };
                        if miniature {
                            band(c, -2, 0, 0xff77ce4b);
                            band(c, 0, 2, 0xffdb6138);
                        } else {
                            band(c, -4, 0, if i % 2 == 0 { 0xff65cb50 } else { 0xff8dda48 });
                            band(c, -4, -3, 0xffd9ff80);
                            band(c, 0, 4, if i % 3 == 1 { 0xfff9913d } else { 0xffef6336 });
                            c.fill(rect(u + 2, v, 5, 2), 0xffffc961);
                        }
                    }
                    17..=31 | 56..=63 => {
                        let gold = if i % 3 == 1 { m.trim } else { tint(m.ink, 149) };
                        c.stroke(&[(u - half, v - half), (u + half, v + half)], if miniature { 0.9 } else { 2. }, gold);
                        if !miniature && i % 3 == 1 {
                            c.stroke(&[(u - half + 4, v - half), (u + half + 4, v + half)], 1.15, m.trim);
                        }
                    }
                    32..=55 | 64..=71 => {
                        let r = if miniature {
                            1
                        } else if i % 3 == 0 {
                            3
                        } else {
                            2
                        };
                        c.rounded(rect(u - r, v - r, 2 * r, 2 * r), r, m.trim);
                        if !miniature {
                            c.rounded(rect(u - 1, v - 2, 2, 2), 1, 0xc6ffffff);
                        }
                    }
                    102 | 100 | 113 | 117 => {
                        let w = if miniature { 4 } else { 8 };
                        let color = if id == 100 {
                            if i % 2 == 0 {
                                WHITE
                            } else {
                                0xff1e2938
                            }
                        } else if i % 2 == 0 {
                            m.trim
                        } else {
                            mix(m.cord, WHITE, 38)
                        };
                        if id == 102 || id == 113 {
                            c.rounded(rect(u - w / 2, v - w, w, w), 1, m.ink);
                            c.fill(rect(u - w / 2 + 1, v - w + 1, w - 2, w - 2), color);
                            if id == 113 {
                                c.fill(rect(u - w, v - 1, w * 2, 2), m.ink);
                            }
                        } else {
                            c.rounded(rect(u - w / 2 - 1, v - w / 2 - 1, w + 2, w + 2), w, m.ink);
                            c.rounded(rect(u - w / 2, v - w / 2, w, w), w, color);
                            c.fill(rect(u - 1, v - 2, 2, 2), WHITE);
                        }
                    }
                    98 | 99 | 101 | 104..=106 | 109 | 110 | 114 | 116 | 119 => {
                        let size = if miniature { 2 } else { 4 };
                        if id == 104 || id == 106 {
                            c.stroke(
                                &[(u - size * 2, v - size), (u, v + size), (u + size * 2, v - size)],
                                1.45,
                                m.trim,
                            );
                        } else if id == 116 {
                            c.outline(rect(u - 2 * size, v - size, 4 * size, 2 * size), true, 1.3, m.trim);
                        } else {
                            c.rounded(rect(u - size * 2, v - size * 2, 4 * size, 4 * size), size * 2, tint(m.trim, 58));
                            c.rounded(rect(u - size, v - size, 2 * size, 2 * size), size, m.trim);
                            c.rounded(rect(u - 1, v - 1, 2, 2), 1, WHITE)
                        }
                    }
                    72..=79 => {
                        let r = if miniature { 1 } else { 2 };
                        for dx in [0, 3 * r] {
                            c.fill(rect(u + dx, v - r, r * 2, r * 2), m.trim);
                        }
                    }
                    80..=87 => {
                        let n = if miniature { 2 } else { 6 };
                        c.stroke(&[(u - n, v - half), (u, v + half), (u + n, v - half)], 1.4, tint(m.trim, 212));
                    }
                    _ => {
                        let end = (x + step as i32 / 2).min(r.w);
                        c.stroke(&[(u, v), (r.x + end, y(end as f32 / r.w as f32))], (size * k * 0.69).max(1.), m.trim);
                    }
                }
            }
        } else if matches!(id, 1 | 2 | 14 | SPRING) || id == 11 && line.braid {
            braid(c, &path, id, size * k, miniature);
            if miniature && trial.is_none() && id == SPRING {
                let large = r.h > 90;
                for (i, dx) in [0.13, 0.32, 0.5, 0.68, 0.87].into_iter().enumerate() {
                    let x = r.x + (r.w as f32 * dx) as i32;
                    if i % 2 == 0 {
                        let scale = if r.h < 50 {
                            0.32
                        } else if large {
                            if i == 2 {
                                1.12
                            } else {
                                0.87
                            }
                        } else if i == 2 {
                            0.47
                        } else {
                            0.58
                        };
                        spring_lantern(c, x, y(dx), scale, large, 0.);
                    } else {
                        spring_knot(
                            c,
                            x,
                            y(dx),
                            if large {
                                13
                            } else if r.h < 50 {
                                4
                            } else {
                                7
                            },
                        );
                    }
                }
            }
        } else if id == 3 {
            let stride = if miniature { 9 } else { 17 };
            for (i, x) in (0..r.w - 4).step_by(stride).enumerate() {
                let end = (x + stride as i32 * 2 / 3).min(r.w);
                c.stroke(
                    &[(r.x + x, y(x as f32 / r.w as f32)), (r.x + end, y(end as f32 / r.w as f32))],
                    size * k * 0.87,
                    CLIPS[i % 6],
                )
            }
        } else if miniature && trial.is_none() && matches!(id, 12 | 13 | 15) {
            ornaments(c, id, r, None, y)
        }
    }
}
/// 正面木夹、金属夹共用一个夹口，弹簧在横绳下方，窄夹仍压住照片上边。
fn clip(c: &mut Canvas, id: usize, index: usize, x: i32, y: i32, small: bool, emblem: Option<&Canvas>) {
    let (edge, body, light) = match id {
        1 | 5 => (0xff87502c, 0xffe09952, 0xffffd99b),
        2 => (0xffa18d72, 0xffe7dac1, 0xfffdf7e9),
        3 | 7 => (0xff756987, CLIPS[index % 6], 0xfffff1da),
        4 => (0xff263242, 0xff465a70, 0xffadbecc),
        8 | 9 | 11 => (0xff437e88, 0xff9fcecf, 0xfff4fffd),
        10 => (0xff512d20, 0xff955835, 0xffdb9a65),
        12 => (0xff79401c, 0xffc9772f, 0xffffdb8c),
        13 => (0xffa34360, 0xffe9889e, 0xffffd6df),
        14 => (0xff164861, 0xff207d89, 0xff9ee9df),
        15 => (0xff433375, 0xff7862b0, 0xffdfd5ff),
        SPRING => (0xff870e1e, 0xffdb2731, 0xffffbc73),
        17.. => {
            let m = MATERIALS[id];
            (m.ink, if index % 3 == 1 { mix(m.cord, m.trim, 62) } else { m.cord }, mix(m.trim, WHITE, 52))
        }
        _ => (0xff485d70, 0xffa7bdce, 0xfff8fcff),
    };
    let (w, h) = if small {
        (10, 22)
    } else if id == SPRING {
        (14, 29)
    } else {
        (13, 29)
    };
    let top = y - if matches!(id, 5..=11) { 10 } else { 7 };
    let r = rect(x - w / 2, top, w, h);
    c.rounded(r.shifted(2, 3).inset(-1), 4, 0x19202236);
    c.rounded(r.shifted(1, 2), 3, 0x4d2b2130);
    c.rounded(r, 3, edge);
    c.rounded(r.inset(1), 2, body);
    c.rounded(rect(r.x + 1, top + 1, w - 3, 3), 2, tint(light, 193));
    c.rounded(rect(r.x + 2, top + 2, 2, h - 4), 1, tint(light, 197));
    c.rounded(rect(r.x + w - 3, top + 2, 2, h - 4), 1, tint(edge, 96));
    let mid = top + if small { 10 } else { 13 };
    if !small && matches!(id, 1 | 5 | 10 | 12) {
        c.stroke(&[(x - 1, top + 4), (x, mid - 3), (x - 1, top + h - 4)], 0.7, tint(edge, 98));
        c.stroke(&[(x + 2, top + 6), (x + 1, mid + 3), (x + 2, top + h - 6)], 0.85, tint(light, 176))
    }
    let metal = if matches!(id, 1 | 5 | 10 | 12 | 15 | SPRING) { 0xff976538 } else { 0xff536274 };
    let glint = if matches!(id, 1 | 5 | 10 | 12 | 15 | SPRING) { 0xffffebbf } else { 0xffdceaf0 };
    for dx in [r.x - 1, r.x + w - 2] {
        c.rounded(rect(dx, mid - 3, 3, 7), 1, metal);
        c.fill(rect(dx + 1, mid - 2, 1, 4), glint)
    }
    c.rounded(rect(r.x, mid - 1, w, 3), 1, metal);
    c.fill(rect(r.x + 1, mid - 1, w - 2, 1), glint);
    if id == SPRING {
        c.rounded(rect(x - 4, mid - 3, 8, 8), 4, 0xffa55a1c);
        c.rounded(rect(x - 3, mid - 3, 6, 6), 3, 0xffffdb73);
        c.fill(rect(x - 1, mid - 1, 2, 2), 0xffb12022);
        c.rounded(rect(r.x + 2, top + h - 5, w - 4, 2), 1, 0xffffd479);
        return;
    }
    if id > SPRING {
        if let Some(sheet) = emblem {
            // 满架时借用夹口的上半部显示主图，底边止于原夹子内，不扩展命中框。
            let badge = rect(x - 10, top - 3, 20, 20);
            c.rounded(badge, 10, edge);
            c.rounded(badge.inset(1), 9, 0xfffff8ed);
            charm(c, Some(sheet), id - SPRING - 1, badge);
        } else {
            c.rounded(rect(x - 3, mid - 3, 7, 7), 3, edge);
            c.rounded(rect(x - 2, mid - 2, 5, 5), 2, MATERIALS[id].trim);
            c.fill(rect(x - 1, mid - 2, 2, 1), 0xebffffff);
        }
        c.rounded(rect(r.x + 2, top + h - 5, w - 4, 2), 1, MATERIALS[id].trim);
        return;
    }
    c.rounded(rect(r.x + 3, r.y + h - 4, w - 6, 2), 1, tint(edge, 135));
    c.fill(rect(r.x + 3, r.y + h - 2, w - 6, 1), tint(light, 185));
    if !small {
        c.rounded(rect(x - 2, mid - 2, 5, 5), 2, metal);
        c.rounded(rect(x - 1, mid - 1, 3, 3), 2, glint);
        c.fill(rect(x, mid, 1, 1), edge);
    }
}
/// 完整短语才识别为条件。前置等号保留逐字查询，避免吞掉项目名中的「今天」等字眼。
fn smart_search(q: &str) -> (&str, usize, usize, u8) {
    if let Some(text) = q.strip_prefix('=') {
        return (text, 0, 0, 0);
    }
    let (mut body, mut period) = (q, 0);
    for (word, n) in [("今天", 1), ("昨天", 4), ("上周", 7), ("最近7天", 2), ("近7天", 2), ("近30天", 3)] {
        if let Some(rest) = body.strip_prefix(word) {
            body = rest.trim_start_matches('的').trim();
            period = n;
            break;
        }
    }
    let mut flag = 0;
    for (word, n) in [
        ("待处理", 1),
        ("未处理", 1),
        ("重要", 2),
        ("稍后查看", 3),
        ("已处理", 4),
        ("有附注", 5),
        ("有提醒", 6),
        ("到期", 7),
        ("最近修改", 8),
    ] {
        if let Some(rest) = body.strip_prefix(word) {
            body = rest.trim_start_matches('的').trim();
            flag = n;
            break;
        }
    }
    if body == "复制的链接" {
        body = "链接"
    }
    let mut kind = 0;
    for (word, n) in [
        ("截图", 5),
        ("图片", 1),
        ("便签", 2),
        ("文字", 2),
        ("文件", 3),
        ("链接", 4),
        ("网址", 4),
        ("excel", 6),
        ("表格", 6),
    ] {
        if body == word && (period != 0 || flag != 0 || n == 6) {
            body = "";
            kind = n;
            break;
        }
        if let Some(term) =
            body.strip_suffix(word).and_then(|s| s.strip_suffix('的')).and_then(|s| s.strip_prefix("包含"))
        {
            body = term.trim();
            kind = n;
            break;
        }
    }
    if kind == 0 && !body.is_empty() {
        return (q, 0, 0, 0);
    }
    (body, period, kind, flag)
}

impl Ui {
    pub fn reset_sprites(&mut self) {
        self.sprites.clear();
        self.rear_pixels = Vec::new();
    }
    pub fn change_view(&mut self, view: usize) {
        let start = self.visible_start();
        self.page_size = VIEW_SIZES[view];
        self.index = start / self.page_size;
        self.row_offset = start % self.page_size / GRID_COLS[view] * GRID_COLS[view];
        self.focus = self.visible_start();
        self.hot = Act::None
    }
    pub fn remember_selection(&mut self) {
        if !self.loading_dates {
            self.pending_selection = self.selected.iter().filter_map(|i| self.list.get(*i).cloned()).collect();
        }
    }
    /// 智能挂杆是只读查询，临时结果不参加保存、排序、清空或保留规则。
    fn smart_lane(&mut self, s: &State) {
        self.lane.clear();
        let mode = s.rack().smart_lane;
        if self.page != Page::Rack || s.focused() || mode == 0 {
            return;
        }
        let now = now();
        let today = crate::native::date(now);
        if mode == 2 {
            self.lane.extend(s.recent_files.iter().cloned().map(Item::File));
        } else if mode == 5 {
            self.lane.extend(
                s.texts
                    .iter()
                    .filter(|n| n.activity() >= now.saturating_sub(7 * 86400000))
                    .take(50)
                    .map(|n| Item::Note(n.id.clone())),
            );
        } else if mode == 1 {
            self.lane.extend(
                s.images
                    .iter()
                    .filter(|p| {
                        s.screenshots.contains(*p)
                            && s.image_added.get(*p).is_some_and(|ts| crate::native::date(*ts) == today)
                    })
                    .take(50)
                    .cloned()
                    .map(Item::Image),
            );
        } else {
            let mut seen = HashSet::new();
            self.lane.extend(
                s.rack()
                    .rods
                    .iter()
                    .flat_map(|r| r.items.iter().cloned())
                    .chain(s.images.iter().cloned().map(Item::Image))
                    .chain(s.texts.iter().map(|n| Item::Note(n.id.clone())))
                    .filter(|it| {
                        let include = if mode == 3 {
                            s.annotations.get(it.path()).is_some_and(|a| a.mark == 1)
                        } else {
                            s.favorites.contains(it)
                        };
                        include && seen.insert(it.clone())
                    })
                    .take(50),
            )
        }
        self.lane_offset = self.lane_offset.min(self.lane.len().saturating_sub(1));
    }
    pub fn refresh(&mut self, state: &State) {
        self.smart_lane(state);
        if self.page == Page::Search && matches!(self.hot, Act::Entry(_)) {
            self.hot = Act::None;
        }
        let focused = self.list.get(self.focus).filter(|_| self.page == Page::Texts).cloned();
        self.rack_selection.retain(|it| state.rack().locate(it).is_some());
        self.row = self.row.min(state.rack().rods.len() - 1);
        self.target = self.target.min(state.rack().rods.len() - 1);
        self.list.clear();
        self.loading_dates = false;
        if self.page == Page::Home && !state.focused() {
            if state.home_images {
                self.list.extend(
                    state.images.iter().filter(|p| state.screenshots.contains(*p)).take(3).cloned().map(Item::Image),
                )
            }
            if state.home_notes {
                self.list.extend(
                    state
                        .texts
                        .iter()
                        .filter(|n| state.favorites.contains(&Item::Note(n.id.clone())))
                        .take(3)
                        .map(|n| Item::Note(n.id.clone())),
                )
            }
        }
        if self.query.is_empty() || self.launcher.as_ref().is_some_and(|p| p.mode != 0 || matches!(p.filter, 1 | 2 | 4))
        {
            if let Some(panel) = self.launcher.as_mut() {
                panel.search(&self.query, &[], state);
                self.selected.clear();
                return;
            }
        }
        if !matches!(self.page, Page::Images | Page::Texts | Page::Search) {
            return;
        }
        let lower = self.query.to_lowercase();
        let (q, period, kind, flag) = if self.page == Page::Search && self.launcher.is_none() && !lower.is_empty() {
            smart_search(lower.trim())
        } else {
            (lower.as_str(), 0, 0, 0)
        };
        let period = if period > 0 { period } else { self.days };
        let tag = q.trim().strip_prefix('#').map(str::trim);
        let words: Vec<_> = if tag.is_some() { vec![] } else { q.split_whitespace().collect() };
        // 每个词都可命中不同字段。同一挂件在不同场景出现时仍只显示一次。
        let matches = |fields: &[&str]| {
            if words.is_empty() {
                return true;
            }
            let mut matched = vec![false; words.len()];
            for field in fields.iter().filter(|f| !f.is_empty()) {
                let lower = if field.chars().any(char::is_uppercase) {
                    std::borrow::Cow::Owned(field.to_lowercase())
                } else {
                    std::borrow::Cow::Borrowed(*field)
                };
                for (i, word) in words.iter().enumerate() {
                    if !matched[i]
                        && (lower.contains(word)
                            || (self.quick_find || self.page == Page::Search) && crate::launcher::phonetic(field, word))
                    {
                        matched[i] = true;
                    }
                }
                if matched.iter().all(|v| *v) {
                    return true;
                }
            }
            false
        };
        let mut places: HashMap<&str, String> = HashMap::new();
        if self.page == Page::Search && !words.is_empty() {
            for scene in &state.scenes {
                for rod in &scene.rods {
                    for it in &rod.items {
                        let location = places.entry(it.path()).or_default();
                        location.push(' ');
                        location.push_str(&scene.name);
                        location.push(' ');
                        location.push_str(&rod.name);
                        if let Some(cover) = scene.bundles.iter().find(|g| g.contains(it)).and_then(|g| scene.cover(g))
                        {
                            location.push(' ');
                            location.push_str(&cover.name);
                        }
                    }
                }
            }
        }
        let place = |p: &str| places.get(p).map_or("", String::as_str);
        let at = now();
        let today = crate::native::date(at);
        let yesterday = crate::native::date(at.saturating_sub(86400000));
        let week = crate::native::week_start();
        let since = crate::native::date(at.saturating_sub((if period == 2 { 6 } else { 29 }) * 86400000));
        let last_week = crate::native::date(
            at.saturating_sub((7 + u64::from((crate::native::local_time(at).wDayOfWeek + 6) % 7)) * 86400000),
        );
        let in_period = |day: &str| match period {
            7 => day >= last_week.as_str() && day < week.as_str(),
            1 => day == today,
            2 | 3 => day >= since.as_str() && day <= today.as_str(),
            4 => day == yesterday,
            5 => day >= week.as_str() && day < yesterday.as_str(),
            6 => !day.is_empty() && day < week.as_str() && day < yesterday.as_str(),
            _ => true,
        };
        let annotation = |p: &str| state.annotations.get(p).map_or("", |a| a.text.as_str());
        let marked = |p: &str| match flag {
            0 => true,
            5 => !annotation(p).is_empty(),
            6 => state.annotations.get(p).is_some_and(|v| v.alarm != 0),
            7 => state.annotations.get(p).is_some_and(|v| v.alarm > 0 && v.alarm <= at),
            _ => state.annotations.get(p).is_some_and(|v| v.mark == flag),
        };
        let mounted: HashSet<_> = if self.pending && self.page == Page::Images {
            state
                .rack()
                .rods
                .iter()
                .flat_map(|r| r.items.iter())
                .filter_map(|it| if let Item::Image(s) = it { Some(s) } else { None })
                .collect()
        } else {
            HashSet::new()
        };
        if self.page == Page::Images || self.page == Page::Search && matches!(self.kind, 0 | 1) {
            for path in &state.images {
                if !matches!(kind, 0 | 1 | 5) || kind == 5 && !state.screenshots.contains(path) || !marked(path) {
                    continue;
                }
                if self.page == Page::Images
                    && (mounted.contains(path)
                        || !self.category.is_empty()
                            && !state.tags.get(path).is_some_and(|t| t.split_whitespace().any(|s| s == self.category))
                        || self.filter == 1 && !state.screenshots.contains(path)
                        || self.filter == 2 && state.screenshots.contains(path))
                {
                    continue;
                }
                if !matches(&[
                    path,
                    state.tags.get(path).map_or("", String::as_str),
                    state.labels.get(path).map_or("", String::as_str),
                    self.recognized.get(path).map_or("", String::as_str),
                    annotation(path),
                    place(path),
                ]) {
                    continue;
                }
                if period != 0 || !self.month.is_empty() {
                    if let Some(day) = self.dates.get(path) {
                        if !day.starts_with(&self.month) || !in_period(day) {
                            continue;
                        }
                    } else {
                        self.loading_dates = true;
                        continue;
                    }
                }
                self.list.push(Item::Image(path.clone()))
            }
        }
        if self.page == Page::Texts || self.page == Page::Search && matches!(self.kind, 0 | 2) {
            self.list.extend(
                state
                    .texts
                    .iter()
                    .filter(|t| {
                        let link = web(t.content.trim());
                        (matches!(kind, 0 | 2) || kind == 4 && link)
                            && matches!(flag, 0 | 8)
                            && (flag != 8 || t.edited.is_some_and(|when| when >= at.saturating_sub(30 * 86_400_000)))
                            && (matches(&[&t.content, &t.title, &t.category, place(&t.id)])
                                || t.attachments.iter().any(|p| {
                                    matches(&[Path::new(p).file_name().and_then(|v| v.to_str()).unwrap_or_default()])
                                }))
                            && (self.category.is_empty() || t.category == self.category)
                            && (period == 0
                                || in_period(&crate::native::date(if flag == 8 {
                                    t.edited.unwrap_or_default()
                                } else {
                                    t.activity()
                                })))
                    })
                    .map(|t| Item::Note(t.id.clone())),
            );
        }
        if self.page == Page::Search {
            let mut found = HashSet::new();
            for item in state.scenes.iter().flat_map(|scene| &scene.rods).flat_map(|rod| &rod.items) {
                let category = match item {
                    Item::File(_) => 3,
                    Item::Link(_) => 4,
                    _ => continue,
                };
                if (kind == 0
                    || kind == category
                    || kind == 6
                        && category == 3
                        && Path::new(item.path()).extension().is_some_and(|e| {
                            matches!(
                                e.to_string_lossy().to_lowercase().as_str(),
                                "xls" | "xlsx" | "xlsm" | "xlsb" | "ods" | "csv"
                            )
                        }))
                    && marked(item.path())
                    && (self.kind == 0 || self.kind == category)
                    && (period == 0
                        || state.mounted_at.get(item.path()).is_some_and(|&t| in_period(&crate::native::date(t))))
                    && found.insert(item)
                    && matches(&[item.path(), item.label(state), annotation(item.path()), place(item.path())])
                {
                    self.list.push(item.clone())
                }
            }
        }
        if let Some(tag) = tag {
            let notes: HashSet<_> = state
                .texts
                .iter()
                .filter(|n| !n.category.is_empty() && n.category.to_lowercase().contains(tag))
                .map(|n| n.id.as_str())
                .collect();
            self.list.retain(|it| match it {
                Item::Image(path) => state
                    .tags
                    .get(path)
                    .is_some_and(|tags| tags.to_lowercase().split_whitespace().any(|part| part.contains(tag))),
                Item::Note(id) => notes.contains(id.as_str()),
                _ => false,
            });
        }
        if flag == 8 {
            let edited =
                state.texts.iter().filter_map(|t| t.edited.map(|ts| (t.id.as_str(), ts))).collect::<HashMap<_, _>>();
            self.list.sort_by_key(|it| std::cmp::Reverse(edited.get(it.path()).copied().unwrap_or_default()));
        }
        if self.only_favorites {
            self.list.retain(|it| state.favorites.contains(it))
        }
        if !state.favorites.is_empty() {
            self.list.sort_by_key(|it| !state.favorites.contains(it))
        }
        if self.page != Page::Images {
            let pinned: HashSet<_> = state.texts.iter().filter(|n| n.pinned).map(|n| n.id.as_str()).collect();
            if !pinned.is_empty() {
                self.list.sort_by_key(|it| !matches!(it,Item::Note(id) if pinned.contains(id.as_str())))
            }
        }
        if let Some(launcher) = &mut self.launcher {
            launcher.search(&self.query, &self.list, state);
        }
        // 日期索引未完成时不接受选择，避免用户按全选时漏掉未返回的结果。
        if self.loading_dates {
            self.list.clear();
            self.selected.clear();
            return;
        }
        self.index = self.index.min(self.list.len().saturating_sub(1) / self.page_size.max(1));
        if self.index * self.page_size + self.row_offset >= self.list.len() {
            self.row_offset = 0
        }
        if let Some(i) = focused.and_then(|it| self.list.iter().position(|v| v == &it)) {
            self.focus = i;
            if i < self.visible_start() || i >= self.visible_start() + self.page_size {
                self.index = i / self.page_size.max(1);
                self.row_offset = 0
            }
        } else {
            self.focus = self.visible_start()
        }
        self.selected.clear();
        if !self.pending_selection.is_empty() {
            for (i, item) in self.list.iter().enumerate() {
                if self.pending_selection.contains(item) {
                    self.selected.insert(i);
                }
            }
            self.pending_selection.clear();
        }
    }
    /// 日期清理和当前列表使用同一份筛选结果。勾选时仅处理选中条目，覆盖已选的其他页。
    pub fn notes_through(&self, state: &State, end: &str) -> Vec<Item> {
        if self.page != Page::Texts {
            return vec![];
        }
        let ids: HashSet<_> = self
            .list
            .iter()
            .enumerate()
            .filter(|(i, _)| self.selected.is_empty() || self.selected.contains(i))
            .filter_map(|(_, item)| if let Item::Note(id) = item { Some(id.as_str()) } else { None })
            .collect();
        state
            .texts
            .iter()
            .filter(|n| {
                ids.contains(n.id.as_str()) && n.activity() > 0 && crate::native::date(n.activity()).as_str() <= end
            })
            .map(|n| Item::Note(n.id.clone()))
            .collect()
    }
    /// 按项目记录锚点，列表更新和翻页后 Shift 选择也不会选错位置。
    pub fn select_item(&mut self, i: usize, extend: bool) {
        let Some(it) = self.list.get(i) else { return };
        self.focus = i;
        if let Some(start) =
            self.anchor_item.as_ref().filter(|_| extend).and_then(|a| self.list.iter().position(|v| v == a))
        {
            self.selected.extend(start.min(i)..=start.max(i));
        } else {
            self.anchor_item = Some(it.clone());
            if !self.selected.insert(i) {
                self.selected.remove(&i);
            }
        }
    }
    pub fn row_at(&self, s: &State, x: i32, y: i32, w: i32) -> Option<usize> {
        // 左侧杆名与右侧入口覆盖着穿过其后的多条曲线，悬停和点击必须指向同一目标。
        let target = hit(&self.hits, x, y);
        match target {
            Act::Row(i) | Act::Remove(i, _) => return Some(i),
            Act::Go(_)
            | Act::Add
            | Act::Note
            | Act::Newest
            | Act::Focus
            | Act::File
            | Act::RackPick(_)
            | Act::Lane(_)
            | Act::LaneStep(_)
            | Act::DropTool(_)
            | Act::Fan(..) => return None,
            _ => {}
        }
        let f = x as f32 / w.max(1) as f32;
        let near = (0..s.rack().rods.len())
            .map(|i| (i, (height(s.theme, i, f, 0.5, 0., s.spacing()) - y as f32).abs() as i32))
            .min_by_key(|p| p.1);
        if let Some((i, 0..=11)) = near {
            return Some(i);
        }
        match target {
            Act::Card(r, _) | Act::Clip(r, _) => Some(r),
            _ => None,
        }
    }
    pub fn slot(&self, row: usize, x: i32, except: Option<(usize, usize)>) -> usize {
        self.order_x.iter().filter(|&&(r, i, center)| r == row && Some((r, i)) != except && center < x).count()
    }
    pub fn clear_thumbs(&mut self) {
        self.cache.clear();
        self.charms = None;
        self.custom_charm = None;
        self.thumbs = 0;
        self.reset_sprites();
    }
    /// 路径可能被新截图复用，缩略图、解码状态和日期索引一起失效。
    pub fn remove_thumb(&mut self, path: &str) {
        if let Some(pic) = self.cache.remove(path) {
            self.thumbs = self.thumbs.saturating_sub(pic.pixels().len() * 4);
        }
        self.unreadable.remove(path);
        self.dates.remove(path);
        self.image_info.remove(path);
        self.recognized.remove(path);
    }
    /// 优先回收当前页面之外的缩略图。超宽屏下可见图片数也有上限，避免循环解码。
    pub fn cache_thumb(&mut self, path: String, image: Canvas) {
        if let Some(old) = self.cache.remove(&path) {
            self.thumbs = self.thumbs.saturating_sub(old.pixels().len() * 4);
        }
        self.thumbs += image.pixels().len() * 4;
        if self.thumbs > 28_000_000 {
            self.cache.retain(|k, _| self.visible_images.contains(k) || k.starts_with("asset"));
            self.thumbs = self.cache.values().map(|c| c.pixels().len() * 4).sum::<usize>() + image.pixels().len() * 4;
        }
        self.cache.insert(path, image);
    }
    pub(super) fn thumb(&mut self, c: &mut Canvas, it: &Item, r: Area, s: &State) {
        match it {
            Item::Link(url) => {
                let host = website(url);
                let name = it.label(s);
                // 用站点首字母绘制本地图标，不向网站请求图标或显示网址凭据。
                let initial = host.chars().next().unwrap_or('网').to_uppercase().to_string();
                let colors = [0xff2e65a3, 0xff147969, 0xff7156a4, 0xff99632e, 0xff7e4e69];
                let color = colors[host.bytes().map(usize::from).sum::<usize>() % colors.len()];
                c.rounded(r, 6, PALE);
                if r.h >= 54 {
                    let mark = rect(r.x + r.w / 2 - 12, r.y + 10, 24, 24);
                    c.rounded(mark, 7, color);
                    c.text(&initial, mark, 15, WHITE, true, true);
                    c.literal(name, rect(r.x + 3, r.y + 35, r.w - 6, r.h - 36), 13, INK, true, true);
                } else {
                    let tag = if name == host { host.split('.').next().unwrap_or(host) } else { name };
                    c.rounded(rect(r.x + 2, r.y + r.h - 4, r.w - 4, 3), 1, color);
                    c.literal(tag, rect(r.x + 1, r.y + 6, r.w - 2, r.h - 10), 11, INK, true, true)
                }
            }
            Item::Note(id) => {
                let text = it.label(s);
                if r.w >= 60 && r.h >= 48 && self.page == Page::Rack {
                    if let Some(path) =
                        s.texts.iter().find(|n| n.id == *id).and_then(|n| n.attachments.iter().find(|p| is_image(p)))
                    {
                        // 自动封面仅走已有缩略图队列。附件目录边界由后台解码前的本机检查保证。
                        let key = format!("note-cover:{path}");
                        self.visible_images.insert(key.clone());
                        if let Some(image) = self.cache.get(&key) {
                            c.rounded(r, 7, PALE);
                            c.blit(image, rect(r.x + 3, r.y + 2, r.w - 6, r.h - 23).fit(image.w, image.h));
                            c.literal(
                                text.lines().next().unwrap_or("").trim_start_matches('#').trim(),
                                rect(r.x + 4, r.y + r.h - 22, r.w - 8, 20),
                                11,
                                INK,
                                true,
                                true,
                            );
                            return;
                        }
                        if !self.unreadable.contains(&key)
                            && self.requests.len() < 4
                            && !self.requests.iter().any(|(p, _)| p == &key)
                        {
                            self.requests.push((key, false))
                        }
                    }
                }
                let kind = note_kind(it.name(s));
                c.rounded(r, 6, if kind == "代码" { 0xffe6f1fe } else { 0xfffff3cf });
                if r.h > 45 {
                    c.text(
                        if kind == "文字" { "便签" } else { kind },
                        rect(r.x + 7, r.y + 4, r.w - 14, 19),
                        12,
                        0xff956219,
                        true,
                        false,
                    )
                }
                // 便签有别名时仍只展示别名。两行短文给「最近」和倒计时留出底部空间。
                let mut lines = text.lines();
                let first = lines.next().unwrap_or("");
                if let Some(second) = lines.next().filter(|_| self.page == Page::Rack && r.h >= 77 && r.w >= 90) {
                    let top = r.y + 23 + (r.h - 77) / 2;
                    c.literal(first, rect(r.x + 8, top, r.w - 16, 17), 13, INK, true, false);
                    c.literal(second, rect(r.x + 8, top + 18, r.w - 16, 17), 12, INK, false, false);
                } else {
                    c.literal(first, r.inset(4).shifted(0, if r.h > 45 { 9 } else { 3 }), 13, INK, false, true)
                }
            }
            Item::File(p) | Item::Image(p) => {
                let file = matches!(it, Item::File(_));
                self.visible_images.insert(p.clone());
                if !self.cache.contains_key(p)
                    && !self.unreadable.contains(p)
                    && self.requests.len() < 4
                    && !self.requests.iter().any(|(path, _)| p == path)
                {
                    self.requests.push((p.clone(), file))
                }
                if let Some(img) = self.cache.get(p) {
                    let dst = if file && r.h > 48 { rect(r.x, r.y + 3, r.w, r.h - 28) } else { r };
                    // 长截图先显示上端可读区域，悬停与复制始终处理完整原图。
                    if !file && self.page.is_panel() && img.h > img.w * 3 {
                        let w = dst.w.min(dst.h * 2);
                        c.clipped(
                            img,
                            rect(dst.x + (dst.w - w) / 2, dst.y, w, (img.h * w / img.w.max(1)).max(dst.h)),
                            dst,
                        )
                    } else {
                        c.blit(img, dst.fit(img.w, img.h))
                    }
                    if file && r.h > 48 {
                        c.literal(it.label(s), rect(r.x + 2, r.y + r.h - 24, r.w - 4, 21), 12, INK, false, true)
                    }
                } else {
                    if self.unreadable.contains(p) {
                        c.text("无法读取", r, 12, RED, false, true)
                    } else {
                        c.rounded(r, 5, 0xffe9eff6)
                    }
                }
            }
        }
        if let Some(a) = s.annotations.get(it.path()).filter(|_| r.w >= 34 && r.h >= 25) {
            let wide = r.w >= 90 && r.h >= 54;
            let tag = rect(r.x + 2, r.y + 2, if wide { 54 } else { 17 }, 17);
            c.rounded(tag, 6, a.color());
            if wide {
                c.text(a.label(), tag, 10, WHITE, true, true)
            } else {
                c.stroke(&[(tag.x + 5, tag.y + 8), (tag.x + 8, tag.y + 11), (tag.x + 12, tag.y + 5)], 1.7, WHITE);
            }
        }
    }

    /// 在组的缩略图下方横向展开，浮层与组封面共享悬停区域，移向下一张时不会合起。
    fn bundle_strip(&mut self, c: &mut Canvas, s: &State, width: i32, height: i32, accent: u32) {
        let Some((row, index)) = self.hovered else { return };
        let scene = s.rack();
        let Some(rod) = scene.rods.get(row).filter(|r| !r.collapsed) else { return };
        let Some(it) = rod.items.get(index) else { return };
        let Some(group) = scene.bundles.iter().find(|g| g.contains(it)) else { return };
        let Some(first) = rod.items.iter().position(|v| v == &group[0]) else { return };
        let Some((card, _)) = self.hits.iter().find(|(r, a)| *a == Act::Card(row, first) && r.h > 0) else { return };
        let columns = group.len().min(((width - 40) / 94) as usize).clamp(1, 10);
        let count = group.len().div_ceil(columns);
        self.fan_page = self.fan_page.min(count - 1);
        let w = columns as i32 * 94 + 12;
        let max_y = height - if self.rack_selection.is_empty() { 98 } else { 140 };
        let r = rect((card.x + card.w / 2 - w / 2).clamp(6, width - w - 6), (card.y + card.h + 4).min(max_y), w, 90);
        self.fan = Some((r, row, first));
        c.shadow(r, 13);
        c.rounded(r, 13, 0xf9f3f7ff);
        self.hits.push((rect(r.x, r.y - 9, r.w, r.h + 9), Act::Fan(row, first)));
        for (j, item) in group.iter().skip(self.fan_page * columns).take(columns).enumerate() {
            let Some(i) = rod.items.iter().position(|v| v == item) else { continue };
            let tile = rect(r.x + 10 + j as i32 * 94, r.y + 8, 86, 55);
            let selected = self.rack_selection.contains(item);
            c.rounded(tile.inset(-2), 9, if selected || index == i { accent } else { HAIR });
            c.rounded(tile, 7, WHITE);
            self.thumb(c, item, tile.inset(3), s);
            self.hits.push((tile, Act::Card(row, i)));
            if selected {
                check_badge(c, tile, accent)
            }
        }
        let text = if let Some(v) = scene.cover(group).filter(|v| !v.name.is_empty()) {
            if count > 1 {
                format!("{} · {} 项  {}/{}", v.name, group.len(), self.fan_page + 1, count)
            } else {
                format!("{} · {} 项", v.name, group.len())
            }
        } else if count > 1 {
            format!("{} 项   ·   滚轮翻页   {}/{}", group.len(), self.fan_page + 1, count)
        } else {
            format!("{} 项   ·   Ctrl 单击多选", group.len())
        };
        c.literal(&text, rect(r.x + 7, r.y + 65, r.w - 14, 21), 11, MUTED, false, true);
    }
    fn rack_selection_bar(&mut self, c: &mut Canvas, s: &State, w: i32, h: i32, accent: u32) {
        if let Some(box_) = self.marquee {
            c.fill(box_, tint(accent, 38));
            c.outline(box_, false, 1.6, tint(accent, 238))
        }
        if let Some((done, total)) = self.file_progress {
            let b = rect((w - 256) / 2, h - 46, 256, 38);
            c.rounded(b, 11, INK);
            c.text(&format!("正在处理   {done} / {total}"), rect(b.x + 4, b.y, 175, 38), 13, WHITE, true, true);
            let cancel = rect(b.x + 180, b.y + 4, 70, 30);
            c.rounded(cancel, 7, 0x33ffffff);
            c.text("取消", cancel, 13, WHITE, false, true);
            self.hits.push((cancel, Act::CancelFiles));
            return;
        }
        if self.rack_selection.is_empty() || self.motion.is_some() {
            return;
        }
        let width = (w - 18).min(558);
        let bottom = self
            .hits
            .iter()
            .filter(|(r, a)| {
                matches!(a, Act::Card(..))
                    && r.h > 0
                    && !self.fan.is_some_and(|(b, _, _)| b.hit(r.x + r.w / 2, r.y + r.h / 2))
            })
            .map(|(r, _)| r.y + r.h)
            .max()
            .unwrap_or(95);
        // 叠放组的浮层在挂件下方。给工具条预留空间，指针移过间隙时仍能命中命令。
        let extra = if s.rack().bundles.is_empty() { 0 } else { 83 };
        let y = (bottom + 12 + extra).max(115).min(h - 45);
        let r = rect((w - width) / 2, y, width, 40);
        c.shadow(r, 11);
        c.rounded(r, 11, 0xfa152942);
        c.text(&format!("已选 {}", self.rack_selection.len()), rect(r.x + 4, y, 71, 40), 13, WHITE, true, true);
        let step = (width - 78) / 7;
        for (j, (id, name)) in
            [(1, "复制"), (2, "移动"), (3, "叠放"), (8, "导出"), (5, "工具"), (4, "取下"), (6, "取消")]
                .into_iter()
                .enumerate()
        {
            let a = Act::RackPick(id);
            let b = rect(r.x + 74 + j as i32 * step, y + 5, step - 2, 30);
            if self.hot == a {
                c.rounded(b, 7, 0x3affffff)
            }
            c.text(name, b, 13, WHITE, false, true);
            self.hits.push((b, a));
        }
    }
    /// 面板和置顶预览取同一临时值。鼠标离开后恢复已保存的材质。
    pub fn shown_theme(&self, s: &State) -> usize {
        match (self.page, self.hot) {
            (Page::Themes, _) if self.studio.is_some() => self.studio.as_ref().unwrap().theme,
            (Page::Themes, _) if self.line_edit.is_some() => 11,
            (Page::Themes, Act::Theme(i)) if i < MATERIALS.len() => i,
            _ => s.theme,
        }
    }

    fn cache_custom(&mut self, s: &State) -> io::Result<()> {
        let png = &self.studio.as_ref().map_or(&s.kit, |v| &v.kit).png;
        if png.is_empty() {
            self.custom_charm = None;
        } else if self.custom_charm.as_ref().is_none_or(|(key, _)| key != png) {
            self.custom_charm = Some((png.clone(), theme_picture(png)?));
        }
        Ok(())
    }

    /// 展开时才加载选中主题需要的挂饰，解码失败上报给当前窗口。
    pub fn rack(&mut self, c: &mut Canvas, s: &State, w: i32, h: i32) -> io::Result<()> {
        let id = self.shown_theme(s);
        let rack = s.rack();
        self.cache_custom(s)?;
        // 悬停内置样卡展示该款原貌，不能被上一套自选图片遮住。
        let reset = ThemeKit::default();
        let kit = if self.page == Page::Themes
            && self.studio.is_none()
            && (matches!(self.hot, Act::Theme(_)) || self.line_edit.is_some())
        {
            &reset
        } else {
            self.studio.as_ref().map_or(&s.kit, |p| &p.kit)
        };
        let (basket, envelope, tools, size, density) = (kit.basket, kit.envelope, kit.tools, kit.size, kit.density);
        let has_custom = !kit.png.is_empty();
        let custom = self
            .studio
            .as_ref()
            .map(|p| LineEdit {
                color: 0xff000000 | p.line[0] as u32,
                width: p.line[1],
                curve: p.line[2],
                clip: p.line[3] as usize,
                braid: p.braid,
            })
            .or(self.line_edit)
            .unwrap_or_else(|| LineEdit::from_state(s));
        let spacing = (s.rod_gap, custom.curve);
        let peg = kit.peg.unwrap_or_else(|| if id == 11 { custom.peg() } else { id });
        let minimal = s.minimal_rack && self.line_edit.is_none() && self.studio.is_none();
        let accent = MATERIALS[id].ink;
        let ornament = kit.charm.unwrap_or(if !kit.png.is_empty() && id <= SPRING { 97 } else { id });
        if (ornament > SPRING || id > SPRING) && !minimal && self.charms.is_none() {
            self.charms = Some(charm_sheet()?);
        }
        let active = self.row.min(rack.rods.len() - 1);
        self.order_x.clear();
        self.fan = None;
        self.limit = 0;
        self.hits.clear();
        if self.pull == 0.
            && self.motion.is_none()
            && self.drop.is_none()
            && self.insert_shift.is_empty()
            && self.arrival.is_none()
            && self.burst.is_empty()
        {
            self.reset_sprites()
        }
        // 普通展开保留框选区。临时固定时空白处要能点击下层窗口，只有杆线和挂件接收操作。
        let pinned = self.stay_open && self.page == Page::Rack;
        let visible = h.min(190 + rack.rods.len() as i32 * s.rod_gap);
        let first = (visible as f32 * c.h as f32 / h.max(1) as f32) as usize * c.w as usize;
        // 只有单根柔性杆在动时，后排才能整层复用。刚性杆顶部支架会随拉动伸长，仍需重绘。
        let band = (rack.rods.len() as i32 - 1) * s.rod_gap + 150;
        let len = first.min((band as f32 * self.scale).ceil() as usize * c.w as usize);
        let cache = self.pull != 0.
            && self.scale > 0.
            && !s.rack_focus
            && self.page == Page::Rack
            && rack.rods.len() > 1
            && !matches!(id, 5 | 6 | 8..=10)
            && len <= 2 * 1024 * 1024
            && self.motion.is_none()
            && self.arrival.is_none()
            && self.insert_shift.is_empty()
            && self.drop.is_none()
            && self.rack_selection.is_empty()
            && self.clearing.is_empty()
            && rack.temporary.is_empty()
            && self.hovered.is_none_or(|(row, _)| row == active);
        let key = (rack.id, active, id, pinned, c.w, c.h);
        if !cache || self.rear_key != key || self.rear_pixels.len() != len {
            self.rear_pixels = Vec::new();
        }
        let reused = !self.rear_pixels.is_empty();
        let (upper, lower) = c.data().split_at_mut(first);
        let (rear, blank) = upper.split_at_mut(self.rear_pixels.len());
        rear.copy_from_slice(&self.rear_pixels);
        blank.fill(if pinned { 0 } else { 0x01000000 });
        lower.fill(0);
        if !minimal && matches!(id, 5 | 6 | 8..=10) {
            let colors = if id == 10 {
                [0xff43291f, 0xff83503b, 0xffbe8b69, 0xff36211b]
            } else if matches!(id, 8 | 9) {
                [0xaa6e9fab, 0x99b7d5da, 0xddf3ffff, 0x808eb7c4]
            } else if id == 5 {
                [0xff854422, 0xffc7854c, 0xffffc986, 0xff985329]
            } else {
                [0xff516576, 0xff9fb5c9, 0xfff6fcff, 0xff6d869a]
            };
            let bottom = 35
                + (rack.rods.len() as i32 - 1) * s.rod_gap
                + if active == rack.rods.len() - 1 { self.pull.max(0.) as i32 } else { 0 };
            for x in [w / 6, w - w / 6] {
                c.rounded(rect(x - 6, -3, 12, bottom + 4), 4, colors[0]);
                c.rounded(rect(x - 5, -3, 10, bottom + 2), 3, colors[1]);
                c.fill(rect(x - 4, 0, 3, bottom), colors[2]);
                c.fill(rect(x + 3, 0, 2, bottom), colors[3]);
                c.rounded(rect(x - 19, -3, 38, 12), 5, colors[0]);
                c.rounded(rect(x - 17, -2, 34, 9), 4, colors[1]);
                c.fill(rect(x - 14, 1, 28, 2), colors[2]);
                for dx in [-12, 12] {
                    c.rounded(rect(x + dx - 1, 3, 3, 3), 2, colors[3])
                }
            }
        }
        let order = (0..rack.rods.len()).filter(|&i| i != active).chain([active]);
        let (left, right) = rack_margins(s, w);
        let space = (w - left - right).max(70);
        for ri in order.clone() {
            let row = &rack.rods[ri];
            let compact = ri != active;
            // 一杆一层，前景绳和装饰一起压在后排缩略图上。杆名最后绘制，避免下拉时被绳线穿过。
            let pull = if compact { 0. } else { self.pull };
            if !compact
                && cache
                && !reused
                && self.requests.is_empty()
                && self.rear_pixels.try_reserve_exact(len).is_ok()
            {
                self.rear_pixels.extend_from_slice(&c.pixels()[..len]);
                self.rear_key = key;
            }
            if !compact || !reused {
                // 极简状态只画窄线，搭配预览仍按实际材质绘制。
                material(
                    c,
                    rect(0, 0, w, h),
                    id,
                    ri,
                    Some((self.anchor, pull)),
                    !compact,
                    (s, (!minimal).then_some(custom), pinned),
                );
            }
            // 环境粒子在卡片之前绘制，不登记命中区；挂架静止后立即停帧。
            if !compact && !minimal && self.ambient_phase > 0. && id >= SPRING {
                let t = self.ambient_phase;
                let m = MATERIALS[id];
                let count = if s.ambient == 1 { 10 } else { 24 };
                for i in 0..count {
                    let f = (t * 0.34 + i as f32 * 0.413).fract();
                    let opacity = ((std::f32::consts::PI * f).sin() * 196.) as u32;
                    let px = left
                        + ((i * 153 + 37) % (w - left - right).max(1))
                        + (t * 1.6 + i as f32).sin().mul_add(7., 0.) as i32;
                    let py = height(id, ri, px as f32 / w as f32, self.anchor, pull, spacing) as i32;
                    let y = py + (f * 82.) as i32;
                    let col = tint(if i % 2 == 0 { m.trim } else { m.cord }, opacity);
                    match id {
                        93 | 103 | 107 | 112 | 14 => {
                            c.outline(rect(px, py + 82 - (f * 78.) as i32, 6 + i % 5, 6 + i % 5), true, 1.25, col);
                        }
                        15 | 116 | 110 | 108 | 118 | 109 | 98 => {
                            let y = py + 12 + (18. * (t * 1.7 + i as f32).cos()) as i32;
                            c.rounded(rect(px - 6, y - 6, 13, 13), 6, tint(m.trim, opacity / 5));
                            c.rounded(rect(px - 2, y - 2, 5, 5), 2, tint(0xffffdd72, opacity));
                            if id == 116 && i % 5 == 0 {
                                c.stroke(&[(px - 15, y - 6), (px, y)], 1.5, col);
                            }
                        }
                        34..=38 | 95 | 111 => {
                            c.rounded(rect(px, y, 5, 5), 2, tint(0xffb5eaff, opacity));
                            c.stroke(&[(px - 1, y + 2), (px + 6, y + 2)], 1., tint(WHITE, opacity));
                        }
                        96 | 115 | 102 => c.fill(rect(px, y, 4, 4), col),
                        _ => {
                            c.stroke(&[(px, y), (px + ((f * std::f32::consts::TAU).cos() * 5.) as i32, y + 4)], 3., col)
                        }
                    }
                }
            }
            if row.collapsed || s.rack_focus && compact {
                continue;
            }
            let mut owner = [0usize; CAPACITY];
            let mut counts = [0usize; CAPACITY];
            for (i, member) in row.items.iter().enumerate() {
                owner[i] = i;
                if let Some(bundle) = rack.bundles.iter().find(|g| g.contains(member)) {
                    if let Some(first) = row.items.iter().position(|it| Some(it) == bundle.first()) {
                        owner[i] = first;
                        counts[first] = bundle.len()
                    }
                }
            }
            let visible: Vec<_> = (0..row.items.len()).filter(|&i| owner[i] == i).collect();
            let n = visible.len() as i32;
            let width = (space / n.max(1) - 18).clamp(s.min, s.max).min(space - 18);
            // 每排错开半个夹子间距，切换前景时同一个挂点不会左右跳动。
            let pitch = width + 18;
            let room = (space - pitch * n).max(0);
            let stagger = [0, -1, 1][ri % 3] * (pitch / 2).min(room / 2);
            let limit = (pitch * n - space).max(0);
            if !compact {
                self.limit = limit;
                self.offset = self.offset.min(limit);
                self.offsets.insert((rack.id, ri), self.offset);
            }
            let offset = if compact { self.offsets.get(&(rack.id, ri)).copied().unwrap_or(0) } else { self.offset };
            // 挂件少时尽量保持桌面居中，满架时再让出右侧入口。
            let balance = ((right - left) / 2).clamp(-room / 2 - stagger, room / 2 - stagger);
            let start = left + room / 2 + stagger + balance - limit.min(offset);
            if !minimal && !compact && matches!(ornament, 12 | 13 | 15..) {
                let y = |f: f32| height(id, ri, f, self.anchor, self.pull, spacing).round() as i32;
                let slots = (start, pitch, n, right);
                if ornament >= SPRING {
                    let motion = if s.reduce_motion { 0. } else { self.pull };
                    let decor = Decoration {
                        id: ornament,
                        sheet: self.charms.as_ref(),
                        custom: self.custom_charm.as_ref().filter(|_| has_custom).map(|(_, img)| img),
                        scale: size,
                        density,
                        phase: self.ambient_phase,
                    };
                    hanging_charms(c, w, slots, &self.hits, y, motion, decor);
                } else {
                    ornaments(c, id, rect(0, 0, w, h), Some(slots), y);
                }
            }
            let hover = self.hovered.filter(|&(r, i)| r == ri && i < row.items.len()).map(|(_, i)| owner[i]);
            let hovered_x = hover.and_then(|i| visible.iter().position(|&it| it == i));
            let mut pos_by_owner = [0; CAPACITY];
            for (idx, &i) in visible.iter().enumerate() {
                pos_by_owner[i] = start + idx as i32 * pitch + pitch / 2
            }
            self.order_x.extend(row.items.iter().enumerate().map(|(i, _)| (ri, i, pos_by_owner[owner[i]])));
            let entries = visible.iter().copied().enumerate();
            for (pos, i) in
                entries.clone().filter(|&(_, i)| Some(i) != hover).chain(entries.filter(|&(_, i)| Some(i) == hover))
            {
                let member = &row.items[i];
                let cover = if counts[i] > 1 {
                    rack.bundles.iter().find(|g| g.first() == Some(member)).and_then(|g| rack.cover(g))
                } else {
                    None
                };
                let it = cover.map_or(member, |v| &v.item);
                if self.clearing.contains(it.path()) {
                    continue;
                }
                let x = start + pos as i32 * pitch + pitch / 2;
                let y = height(id, ri, x as f32 / w as f32, self.anchor, pull, spacing) as i32;
                // 仅改变绘制宽度，挂点和排序中心不动。靠近焦点的两侧轻微放大，最外层仍留出点击空间。
                let weight = if compact || hover.is_none() {
                    0.
                } else if hover == Some(i) {
                    1.
                } else if !s.reduce_motion && self.motion.is_none() && self.rack_selection.is_empty() {
                    match hovered_x.map(|p| p.abs_diff(pos)) {
                        Some(1) => 0.32,
                        Some(2) => 0.11,
                        _ => 0.,
                    }
                } else {
                    0.
                };
                let mult = 1. + self.lift * s.zoom as f32 / 100. * weight;
                // 滚动时边缘挂点会进入半张卡的宽度内。挂点保持不动，给右侧工具、信封和篮子留出点击区。
                let clearance = (x - left).min(w - right - x).max(0) + 20;
                let enlarged = (width as f32 * mult).round() as i32;
                let cw = if compact {
                    width.min(64)
                } else if weight < 1. {
                    enlarged.min(width + 14)
                } else {
                    enlarged
                }
                .min(2 * clearance);
                let ch = if compact { 40 } else { (cw * 2 / 3).clamp(42, 184) };
                let r = rect(x - cw / 2, y + 8, cw, ch);
                if x < left || x > w - right {
                    // 离屏卡片保留排序中心，零高度禁止点中。
                    self.hits.push((rect(r.x, r.y, r.w, 0), Act::Card(ri, i)));
                    continue;
                }
                self.hits.push((r, Act::Card(ri, i)));
                let selected = self.rack_selection.contains(member);
                if self.motion.is_some_and(|p| {
                    p.0 == ri && p.1 == i
                        || selected
                            && !self.rack_selection.is_empty()
                            && rack
                                .rods
                                .get(p.0)
                                .and_then(|r| r.items.get(p.1))
                                .is_some_and(|it| self.rack_selection.contains(it))
                }) {
                    continue;
                }
                if let Item::Image(path) | Item::File(path) = it {
                    self.visible_images.insert(path.clone());
                }
                // 始终保留命中区、排序坐标和可见路径，只跳过已合成的背景像素。
                if compact && reused {
                    continue;
                }
                if counts[i] > 1 {
                    for n in (1..=2).rev() {
                        let back = r.shifted(n * 3, n * 4);
                        c.rounded(back.inset(-1), 10, tint(accent, 154));
                        c.rounded(back, 9, if n == 2 { 0xffd6e6f6 } else { 0xffeef4fb });
                    }
                }
                // 只有照片占满时才使用徽章，避免空闲位置已有大型挂饰时重复。
                let stamp = !compact && id > SPRING && room < 125 && i % 3 == 0;
                let arriving =
                    self.arrival.as_ref().filter(|(item, ..)| item == it).map(|(_, at, source)| (*at, *source));
                if self.pull != 0.
                    || self.arrival.is_some()
                    || self.motion.is_some()
                    || self.drop.is_some()
                    || !self.insert_shift.is_empty()
                    || !self.burst.is_empty()
                {
                    let k = self.scale.max(0.1);
                    let key = (ri, i, cw, ch, id, compact);
                    if !self.sprites.contains_key(&key) {
                        if let Ok(mut tile) =
                            Canvas::new(((cw + 18) as f32 * k).ceil() as i32, ((ch + 30) as f32 * k).ceil() as i32)
                        {
                            tile.scale(k);
                            let card = rect(9, 20, cw, ch);
                            tile.card(card);
                            self.thumb(&mut tile, it, card.inset(4), s);
                            if minimal {
                                tile.rounded(rect(cw / 2 + 6, 9, 6, 15), 3, accent)
                            } else {
                                let emblem = self.charms.as_ref().filter(|_| stamp);
                                clip(&mut tile, peg, i, cw / 2 + 9, 12, compact, emblem);
                            }
                            self.sprites.insert(key, tile);
                        }
                    }
                    if let Some(tile) = self.sprites.get(&key) {
                        // 随手记缩小到实际挂点，最后轻摆一下。邻项与排序命中区不跟着移动。
                        if let Some((at, Some(origin))) = arriving {
                            let t = (at.elapsed().as_secs_f32() * s.motion_speed as f32 / 38.).min(1.);
                            let left = (1. - t).powi(3);
                            let width = (cw + 18) as f32;
                            let size = 1. + (origin.w as f32 / width - 1.).clamp(0., 0.70) * left;
                            let tw = (width * size).round() as i32;
                            let th = ((ch + 30) as f32 * size).round() as i32;
                            let start = (origin.x + origin.w / 2).clamp(0, w);
                            let dx = (start - x) as f32 * left + 5. * (t * 10.).sin() * (1. - t);
                            let dy = ((origin.y + origin.h / 2 - y) as f32).clamp(-110., 142.) * left
                                - 16. * (t * 9.).sin() * (1. - t);
                            let tx = (x + dx.round() as i32 - tw / 2).clamp(0, (w - tw).max(0));
                            let ty = (r.y - 20 + dy.round() as i32).min(h - th);
                            c.blit(tile, rect(tx, ty, tw, th));
                        } else {
                            let (dx, dy) = if let Some((at, _)) = arriving {
                                let t = (at.elapsed().as_secs_f32() * s.motion_speed as f32 / 38.).min(1.);
                                let left = (1. - t).powi(3);
                                ((w as f32 * 0.42 - x as f32) * left, 128. * left - 15. * (t * 9.).sin() * (1. - t))
                            } else {
                                (0., 0.)
                            };
                            c.overlay(
                                tile,
                                (((r.x - 9) as f32 + dx + self.insert_shift.get(&(ri, i)).copied().unwrap_or_default())
                                    * k)
                                    .round() as i32,
                                (((r.y - 20) as f32 + dy) * k).round() as i32,
                            )
                        }
                    }
                } else {
                    let hot = !compact && hover == Some(i);
                    if hot {
                        c.rounded(r.inset(-6).shifted(0, 3), 17, tint(accent, 57));
                        c.rounded(r.inset(-3), 14, tint(accent, 214));
                        c.rounded(r.inset(-2), 13, 0xe8ffffff);
                    }
                    c.card(r);
                    self.thumb(c, it, r.inset(4), s);
                    let tilt = if hot {
                        ((self.swing * std::f32::consts::TAU).sin() * self.swing * 5.).round() as i32
                    } else {
                        0
                    };
                    if minimal {
                        c.rounded(rect(x - 3, y - 3, 6, 15), 3, row.marker.unwrap_or(accent));
                    } else {
                        let lift = if hot { (self.lift * 2.).round() as i32 } else { 0 };
                        let emblem = self.charms.as_ref().filter(|_| stamp);
                        clip(c, peg, i, x + tilt / 2, y - lift, compact, emblem);
                    }
                }
                if compact {
                    c.rounded(r.inset(2), 8, 0x61f0f3f8)
                }
                if let Some(t) = rack.temporary.iter().find(|t| t.item == *it) {
                    let (u, v) = (r.x + 11, r.y + r.h - 11);
                    c.rounded(rect(u - 9, v - 9, 18, 18), 9, 0xec173652);
                    if t.until == 0 {
                        c.text("1", rect(u - 8, v - 8, 16, 16), 12, WHITE, true, true)
                    } else {
                        let ratio = (t.until.saturating_sub(now()) as f32
                            / t.until.saturating_sub(t.start).max(1) as f32)
                            .clamp(0., 1.);
                        let points: Vec<_> = (0..=(ratio * 36.).max(1.) as i32)
                            .map(|j| {
                                let angle = j as f32 * std::f32::consts::TAU / 36.;
                                (u + (6. * angle.sin()).round() as i32, v - (6. * angle.cos()).round() as i32)
                            })
                            .collect();
                        c.stroke(&points, 2., 0xff84e5db)
                    }
                }
                if counts[i] > 1 {
                    if let Some(v) = cover.filter(|_| r.w > 70 && !compact) {
                        let strip = rect(r.x + 3, r.y + r.h - 22, r.w - 6, 19);
                        c.rounded(strip, 6, v.color);
                        c.literal(&v.name, rect(strip.x + 3, strip.y, strip.w - 30, 19), 11, WHITE, true, false);
                    }
                    let label = rect(r.x + r.w - 30, r.y + r.h - 21, 28, 18);
                    c.rounded(label, 7, cover.map_or(0xef152942, |v| v.color));
                    c.text(&counts[i].to_string(), label, 11, WHITE, true, true)
                }
                if selected {
                    c.outline(r.inset(-1), false, 2.2, accent);
                    check_badge(c, r, accent)
                }
                if !compact
                    && counts[i] < 2
                    && !matches!(arriving, Some((_, Some(_))))
                    && !rack.temporary.iter().any(|t| t.item == *it)
                    && self.last_used.as_ref().is_some_and(|(last, at)| it == last && at.elapsed().as_secs() < 180)
                {
                    let b = rect(r.x + 3, r.y + r.h - 19, 35, 17);
                    c.rounded(b, 7, 0xee08785e);
                    c.text("最近", b, 10, WHITE, true, true);
                }
                if rack.locked.contains(it) && !selected {
                    c.rounded(rect(r.x + 4, r.y + 4, 9, 9), 5, BLUE);
                }
                if !compact {
                    self.hits.push((rect(x - 10, y - 8, 20, 31), Act::Clip(ri, i)));
                    if self.hovered == Some((ri, i))
                        && self.rack_selection.is_empty()
                        && counts[i] < 2
                        && self.marquee.is_none()
                    {
                        let close = rect(r.x + r.w - 15, r.y - 6, 21, 21);
                        c.rounded(close, 10, WHITE);
                        c.text("×", close, 17, RED, true, true);
                        self.hits.push((close, Act::Remove(ri, i)));
                    }
                }
            }
        }
        for ri in order {
            let row = &rack.rods[ri];
            let ry = ri as i32 * s.rod_gap + 5;
            let label = rect(10, ry, left - 42, 24);
            let accent = row.marker.unwrap_or(accent);
            let color = if ri == active { WHITE } else { INK };
            c.rounded(label.shifted(0, 1), 9, 0x26121d32);
            c.rounded(label, 9, if ri == active { tint(accent, 249) } else { 0xe5f9fbff });
            if id >= SPRING && !minimal && ri == active {
                c.rounded(label.inset(2), 7, if id == SPRING { 0x99ffcc66 } else { tint(MATERIALS[id].trim, 147) });
                c.rounded(label.inset(3), 6, accent);
            }
            if ri == active && rack.rods.len() > 1 && !row.pull_locked && self.hot != Act::Row(ri) {
                c.rounded(rect(label.x + 7, label.y + 10, 4, 4), 2, 0xcaffffff)
            }
            let mut name = label.inset(2);
            if row.collapsed {
                c.stroke(&[(label.x + 7, ry + 8), (label.x + 11, ry + 12), (label.x + 7, ry + 16)], 1.6, color);
                name.x += 13;
                name.w -= 13;
            } else if row.pull_locked {
                c.outline(rect(label.x + 8, ry + 5, 6, 9), true, 1.4, color);
                c.rounded(rect(label.x + 6, ry + 10, 10, 8), 2, color);
                name.x += 16;
                name.w -= 16;
            } else if self.hot == Act::Row(ri) && rack.rods.len() > 1 {
                for dx in [7, 11] {
                    for dy in [7, 11, 15] {
                        c.rounded(rect(label.x + dx, ry + dy, 2, 2), 1, color)
                    }
                }
                name.x += 14;
                name.w -= 14;
            }
            if let Some(ink) = row.marker.filter(|_| ri != active) {
                c.rounded(rect(label.x + label.w - 11, ry + 8, 7, 7), 3, ink);
                name.w -= 11;
            }
            if !row.rule.is_empty() {
                c.rounded(rect(name.x + name.w - 8, name.y + 7, 6, 6), 3, 0xff23c499);
                name.w -= 10;
            }
            c.literal(
                if row.name == "默认绳子" && crate::lang::english() { "Main rod" } else { &row.name },
                name,
                12,
                color,
                ri == active,
                true,
            );
            if let Some((source, Some(to))) = self.row_drag {
                if to == ri && to != source {
                    let line = if to > source { ry + 24 } else { ry - 2 };
                    c.rounded(rect(10, line, left - 42, 2), 1, 0xff55b8ff);
                    c.rounded(rect(7, line - 2, 6, 6), 3, 0xff55b8ff);
                }
            }
            self.hits.push((label, Act::Row(ri)));
        }
        if rack.rods.len() < MAX_ROPES {
            let r = rect(left - 27, 5 + (rack.default as i32) * s.rod_gap, 24, 24);
            c.rounded(r.inset(-1), 13, tint(accent, 76));
            c.rounded(r, 12, if self.hot == Act::Add { accent } else { WHITE });
            let color = if self.hot == Act::Add { WHITE } else { accent };
            c.stroke(&[(r.x + 7, r.y + 12), (r.x + 17, r.y + 12)], 2., color);
            c.stroke(&[(r.x + 12, r.y + 7), (r.x + 12, r.y + 17)], 2., color);
            self.hits.push((r, Act::Add))
        }
        if rack.rods[active].items.is_empty() && !rack.rods[active].collapsed && self.burst.is_empty() {
            let r = rect(w / 2 - 82, (height(id, active, 0.5, self.anchor, self.pull, spacing) + 15.) as i32, 164, 43);
            c.card(r);
            c.text("＋  添加挂件", r, 15, accent, true, true);
            self.hits.push((r, Act::File));
        }
        let mut pencil = None;
        let mut dock_x = w - 37;
        for (n, (on, count, act)) in [
            (s.basket, s.images.len(), Act::Go(Page::Images)),
            (s.envelope, s.texts.len(), Act::Go(Page::Texts)),
            (s.toolbox, 0, Act::Go(Page::Tools)),
        ]
        .into_iter()
        .enumerate()
        {
            if !on {
                continue;
            }
            let x = dock_x;
            dock_x -= 61;
            let y = height(
                id,
                rack.default,
                x as f32 / w as f32,
                self.anchor,
                if rack.default == active { self.pull } else { 0. },
                spacing,
            ) as i32;
            if n == 1 && self.page == Page::Rack {
                // 与文字信封共用一个槽位，按钮不随信封悬停偏移，也不遮住下方计数。
                pencil = Some(rect(x + 6, (y - 7).max(2), 24, 24));
            }
            if minimal {
                let ink = rack.rods[rack.default].marker.unwrap_or(accent);
                let hot = self.hot == act;
                let tile = rect(x - 21, y + 6, 42, 37);
                c.rounded(rect(x - 2, y - 2, 4, 12), 2, ink);
                c.rounded(tile.shifted(0, 2), 10, 0x23132236);
                c.rounded(tile, 10, if hot { ink } else { WHITE });
                let color = if hot { WHITE } else { ink };
                let yy = tile.y + 10;
                c.outline(rect(x - 10, yy, 20, 16), false, 1.6, color);
                match n {
                    0 => {
                        c.stroke(
                            &[(x - 9, yy + 14), (x - 3, yy + 7), (x + 2, yy + 12), (x + 6, yy + 9), (x + 9, yy + 13)],
                            1.3,
                            color,
                        );
                        c.rounded(rect(x + 2, yy + 3, 4, 4), 2, color)
                    }
                    1 => c.stroke(&[(x - 9, yy + 2), (x, yy + 9), (x + 9, yy + 2)], 1.6, color),
                    _ => {
                        c.stroke(&[(x - 5, yy), (x - 5, yy - 4), (x + 5, yy - 4), (x + 5, yy)], 1.6, color);
                        c.stroke(&[(x - 9, yy + 6), (x + 9, yy + 6)], 1.4, color)
                    }
                }
                if count > 0 {
                    c.rounded(rect(x - 15, y + 40, 31, 15), 7, ink);
                    c.text(
                        &if count > 999 { "999+".to_owned() } else { count.to_string() },
                        rect(x - 15, y + 39, 31, 16),
                        11,
                        WHITE,
                        true,
                        true,
                    );
                }
                self.hits.push((rect(x - 23, y - 3, 46, 59), act));
                continue;
            }
            if n == 2 {
                let accent = tools.map_or(accent, |tool| MATERIALS[tool].ink);
                // 金属提手挂在默认杆上，工具箱开合与图片篮子相互独立。
                let hover = self.hot == act;
                let t = y + if hover { 10 } else { 13 };
                let area = rect(x - 28, y - 6, 56, if hover { 78 } else { 60 });
                if hover {
                    c.rounded(area, 13, tint(accent, 69));
                }
                c.stroke(&[(x - 9, t + 2), (x - 9, t - 6), (x + 9, t - 6), (x + 9, t + 2)], 4.5, 0xff374355);
                c.stroke(&[(x - 8, t), (x - 8, t - 6), (x + 8, t - 6), (x + 8, t)], 1.9, 0xffe5e5d9);
                c.rounded(rect(x - 5, y - 4, 10, 14), 4, 0xff6a492e);
                c.rounded(rect(x - 4, y - 3, 8, 12), 3, 0xffedb361);
                c.fill(rect(x - 2, y - 2, 2, 9), 0xffffe6b5);
                c.rounded(rect(x - 23, t + 3, 49, 34), 7, 0x4a142535);
                c.rounded(rect(x - 23, t, 46, 33), 6, 0xff24344a);
                c.rounded(rect(x - 22, t + 1, 44, 30), 5, accent);
                c.rounded(rect(x - 22, t + 2, 44, 27), 4, if hover { 0x58ffffff } else { 0x38ffffff });
                c.rounded(rect(x - 24, t, 48, 15), 5, accent);
                c.rounded(rect(x - 22, t + 1, 44, 12), 4, 0x55ffffff);
                c.rounded(rect(x - 20, t + 2, 40, 2), 1, 0x99ffffff);
                c.fill(rect(x - 22, t + 13, 44, 2), 0x8015293b);
                for dx in [-14, 10] {
                    c.rounded(rect(x + dx - 1, t + 10, 6, 9), 2, 0xbd1e3044);
                    c.rounded(rect(x + dx, t + 10, 4, 7), 1, 0xffffcf77);
                    c.fill(rect(x + dx, t + 11, 4, 2), 0xfffff8d2);
                }
                c.stroke(&[(x - 4, t + 19), (x + 4, t + 26)], 2.2, 0xfffff8dc);
                c.stroke(&[(x + 3, t + 19), (x - 4, t + 26)], 2.1, WHITE);
                c.stroke(&[(x + 2, t + 17), (x + 2, t + 20), (x + 5, t + 20)], 2., WHITE);
                if hover {
                    c.rounded(rect(x - 27, t + 39, 54, 21), 7, accent);
                    c.text("工具箱", rect(x - 27, t + 38, 54, 22), 12, WHITE, true, true);
                }
                self.hits.push((area, act));
                continue;
            }
            // 共用原有五套图标资源，同一配色仅解码一次。计数始终随默认杆移动。
            let idx = match id {
                5 | 10 | 12 | SPRING => 1,
                8 | 9 | 13 => 2,
                7 | 11 | 14 => 3,
                15 => 4,
                6 => 0,
                0..=4 => id,
                17..=31 | 60..=63 | 76..=79 => 1,
                32..=55 | 64..=67 | 84..=87 => 2,
                72..=75 | 89 => 4,
                _ => 3,
            };
            let idx = if n == 0 { basket.unwrap_or(idx) } else { envelope.unwrap_or(idx) };
            let key = format!("asset{n}-{idx}");
            if !self.cache.contains_key(&key) {
                let bytes: &[u8] = match (n, idx) {
                    (0, 1) => include_bytes!("../assets/basket-linen.png"),
                    (0, 2) => include_bytes!("../assets/basket-porcelain.png"),
                    (0, 3) => include_bytes!("../assets/basket-color.png"),
                    (0, 4) => include_bytes!("../assets/basket-graphite.png"),
                    (0, _) => include_bytes!("../assets/basket-classic.png"),
                    (_, 1) => include_bytes!("../assets/envelope-linen.png"),
                    (_, 2) => include_bytes!("../assets/envelope-porcelain.png"),
                    (_, 3) => include_bytes!("../assets/envelope-color.png"),
                    (_, 4) => include_bytes!("../assets/envelope-graphite.png"),
                    _ => include_bytes!("../assets/envelope-classic.png"),
                };
                if let Ok(img) = Canvas::memory(bytes, 124) {
                    self.cache_thumb(key.clone(), img);
                }
            }
            let hot = self.hot == act
                || self
                    .arrival
                    .as_ref()
                    .is_some_and(|(item, ..)| matches!((n, item), (0, Item::Image(_)) | (1, Item::Note(_))));
            let r = if hot { rect(x - 31, y - 7, 62, 75) } else { rect(x - 29, y - 7, 58, 70) };
            c.rounded(rect(x - 21, y + 16, 44, 33), 8, 0x19263548);
            if hot {
                c.rounded(r.inset(-2), 14, tint(accent, 55));
            }
            if let Some(img) = self.cache.get(&key) {
                // 顶部透明边距因图片而异，按素材的 512 像素原始尺寸把挂钩压在中心线上。
                let d = r.fit(img.w, img.h);
                let inset = if n == 0 { [39, 47, 46, 50, 42] } else { [33, 49, 83, 40, 33] };
                let top = y - (d.h * inset[idx] + 256) / 512 + if n == 0 { -2 } else { 3 };
                c.blit(img, rect(d.x, top, d.w, d.h));
            }
            if n == 1 {
                if id == SPRING {
                    // 在原有信纸下绘制红色封套，保留信封轮廓和原来的挂点。
                    let fold = if hot { 2 } else { 0 };
                    let p = |u: i32, v: i32| PointF { X: (x + u) as f32, Y: (y + v + fold) as f32 };
                    let side = 23 + fold;
                    c.rounded(rect(x - side, y + 23 + fold, side * 2, 26 + fold), 3, 0xffa91229);
                    c.polygon(&[p(-side, 21), p(0, 35), p(side, 21), p(side, 45), p(-side, 45)], 0xffd7202e);
                    c.polygon(&[p(-side, 47), p(0, 31), p(side, 47)], 0xfff53e33);
                    c.strand(&[p(-side, 21), p(0, 35), p(side, 21)], 1.5, 0xffffc659);
                    c.rounded(rect(x - 6, y + 29 + fold, 12, 12), 6, 0xff9b2515);
                    c.rounded(rect(x - 5, y + 29 + fold, 10, 10), 5, 0xffffd569);
                    c.fill(rect(x - 2, y + 32 + fold, 4, 4), 0xffc12921);
                }
                clip(c, peg, 1, x, y, true, None)
            } else if id == SPRING {
                // 篮沿绕一圈红绸，避开上方露出的相片。
                let dy = y + if hot { 31 } else { 29 };
                let band = [(x - 25, dy), (x - 17, dy + 2), (x, dy + 3), (x + 17, dy + 2), (x + 25, dy)];
                c.stroke(&band, 5., 0xffffd579);
                c.stroke(&band, 3.3, 0xffd5252e);
                c.rounded(rect(x - 4, dy - 1, 8, 8), 4, 0xffba1629);
                c.rounded(rect(x - 2, dy + 1, 4, 4), 2, 0xffffdf8b);
            }
            if ornament > SPRING {
                let id = ornament;
                let m = MATERIALS[id];
                let dy = y + if hot { 31 } else { 29 };
                if n == 0 {
                    let band = [(x - 24, dy), (x, dy + 3), (x + 24, dy)];
                    c.stroke(&band, 4.8, m.ink);
                    c.stroke(&band, 2.8, m.cord);
                }
                // 用同款主图作封蜡，满杆、窄屏下也能认出当前主题。
                let primary = id - SPRING - 1;
                let (cell, size) = if n == 0 { (usize::from(CHARMS[primary][0]), 17) } else { (primary, 21) };
                c.rounded(rect(x - 8, dy - 4, 16, 16), 8, 0xecfff9ed);
                let dest = rect(x - size / 2, dy + 4 - size / 2, size, size);
                if let Some((_, img)) = self.custom_charm.as_ref().filter(|_| has_custom) {
                    c.blit(img, dest.fit(img.w, img.h))
                } else {
                    charm(c, self.charms.as_ref(), cell, dest);
                }
            }
            if count > 0 {
                let label = if count > 99999 { "99999+".to_owned() } else { count.to_string() };
                let width = (label.len() as i32 * 7 + 12).max(25);
                let badge = rect(x - width / 2, y + if hot { 49 } else { 45 }, width, 16);
                c.rounded(badge.inset(-1), 9, if id == SPRING { 0xffffd586 } else { 0xf8ffffff });
                c.rounded(badge, 8, accent);
                c.text(&label, badge, 11, WHITE, true, true)
            }
            self.hits.push((r, act));
        }
        if let Some(b) = pencil {
            let hot = self.hot == Act::Note;
            let (x, y) = (b.x, b.y);
            let pen = if hot { WHITE } else { accent };
            c.rounded(b.shifted(0, 2), 12, 0x30203547);
            c.rounded(b, 12, WHITE);
            c.rounded(b.inset(1), 11, if hot { accent } else { tint(accent, 21) });
            c.stroke(
                &[
                    (x + 6, y + 17),
                    (x + 7, y + 13),
                    (x + 15, y + 5),
                    (x + 18, y + 8),
                    (x + 10, y + 16),
                    (x + 6, y + 17),
                ],
                1.65,
                pen,
            );
            c.stroke(&[(x + 13, y + 7), (x + 16, y + 10)], 1.5, pen);
            c.stroke(&[(x + 13, y + 18), (x + 18, y + 18)], 1.6, pen);
            if self.note_draft {
                c.rounded(rect(x + 16, y - 1, 9, 9), 5, WHITE);
                c.rounded(rect(x + 17, y, 7, 7), 4, 0xffe98b20);
            }
            self.hits.push((b, Act::Note));
            if hot && self.motion.is_none() && self.pull == 0. {
                let mut label =
                    crate::lang::label(if self.note_draft { "随手记 · 有草稿" } else { "随手记" }).into_owned();
                if s.shortcuts && s.quick_note_key.0 != 0 && self.conflicts & (1 << 24) == 0 {
                    label.push_str("   ");
                    label.push_str(&key_label(s.quick_note_key.0, s.quick_note_key.1));
                }
                let width = (label.chars().map(|c| if c.is_ascii() { 7 } else { 13 }).sum::<i32>() + 22).clamp(77, 238);
                let hint = rect((x + 12 - width / 2).min(w - width - 8), y + 77, width, 25);
                c.rounded(hint, 7, INK);
                c.literal(&label, hint, 12, WHITE, true, true);
            }
        }
        if self.limit > 0 {
            let y = height(id, active, 0.5, self.anchor, self.pull, spacing) as i32 + 34;
            for (edge, dir, visible) in [(left, -1, self.offset > 0), (w - right, 1, self.offset < self.limit)] {
                if visible {
                    for i in 0..15 {
                        let alpha = ((15 - i) * 9) as u32;
                        c.fill(
                            rect(if dir < 0 { edge + i * 2 } else { edge - i * 2 }, y - 40, 2, 125),
                            alpha << 24 | 0x193450,
                        )
                    }
                    let x = edge + dir * 13;
                    c.rounded(rect(x - 10, y - 10, 20, 20), 9, INK);
                    c.stroke(&[(x - dir * 2, y - 4), (x + dir * 2, y), (x - dir * 2, y + 4)], 1.8, WHITE)
                }
            }
            let latest = rect(12, rack.rods.len() as i32 * s.rod_gap + if s.focused() { 70 } else { 40 }, 108, 26);
            c.rounded(latest, 8, tint(accent, 244));
            c.text("最新截图  →", latest, 12, WHITE, true, true);
            self.hits.push((latest, Act::Newest));
        }
        let pin_width = if self.page == Page::Rack { 30 } else { 0 };
        let home = rect(10, rack.rods.len() as i32 * s.rod_gap + 10, left - 18 - pin_width, 25);
        c.rounded(home.inset(-1), 9, tint(accent, 42));
        c.rounded(home, 8, if self.hot == Act::Go(Page::Home) { 0xfff0f5ff } else { 0xfaffffff });
        c.text(
            &format!(
                "☰  {}",
                if rack.name == "默认场景" && crate::lang::english() { "Default scene" } else { &rack.name }
            ),
            home.inset(2),
            12,
            INK,
            true,
            true,
        );
        self.hits.push((home, Act::Go(Page::Home)));
        if self.page == Page::Rack {
            let act = Act::RackPick(9);
            let p = rect(home.x + home.w + 4, home.y, 26, 25);
            let (x, y) = (p.x + 13, p.y + 12);
            let active = self.stay_open || self.hot == act;
            let color = if active { WHITE } else { accent };
            c.rounded(p.inset(-1), 8, tint(accent, 50));
            c.rounded(p, 7, if active { accent } else { WHITE });
            c.stroke(&[(x - 5, y - 6), (x + 5, y - 6)], 1.8, color);
            c.stroke(
                &[(x - 3, y - 6), (x - 3, y - 1), (x - 6, y + 2), (x + 6, y + 2), (x + 3, y - 1), (x + 3, y - 6)],
                1.55,
                color,
            );
            c.stroke(&[(x, y + 2), (x, y + 8)], 1.8, color);
            if self.stay_open {
                c.fill(rect(x - 2, y - 5, 5, 6), color)
            }
            self.hits.push((p, act));
            if self.hot == act {
                let hint = rect(10, p.y + 30, 128, 24);
                c.rounded(hint, 7, INK);
                c.text(
                    if self.stay_open { "解除固定  ·  Esc 收起" } else { "固定本次展开" },
                    hint,
                    12,
                    WHITE,
                    true,
                    true,
                )
            }
        }
        if s.focused() && self.hot != Act::RackPick(9) {
            let tip = home.shifted(0, 29);
            c.rounded(tip, 8, 0xee123f6a);
            c.text(&s.focus_label(), tip, 12, WHITE, true, true);
            self.hits.push((tip, Act::Focus));
        }
        if self.motion.is_none() && self.pull == 0. && self.marquee.is_none() && self.page == Page::Rack {
            self.bundle_strip(c, s, w, h, accent)
        }
        if self.fan.is_none() {
            self.fan_page = 0
        }
        if self.motion.is_none() && self.pull == 0. && self.fan.is_none() && self.rack_selection.is_empty() {
            if let Some((row, index)) = self.hovered.filter(|(row, _)| *row == active) {
                if let Some(it) = rack.rods[row].items.get(index).filter(|item| !matches!(item, Item::Image(_))) {
                    if let Some((r, _)) = self.hits.iter().find(|(r, a)| *a == Act::Card(row, index) && r.h > 0) {
                        let name = if matches!(it, Item::Note(_)) && self.hot == Act::Card(row, index) {
                            if crate::lang::english() {
                                "Click to edit · Right-click for options"
                            } else {
                                "单击编辑 · 右键可复制"
                            }
                        } else {
                            it.label(s).lines().next().unwrap_or("")
                        };
                        let width = (name.chars().take(42).map(|c| if c.is_ascii() { 7 } else { 13 }).sum::<i32>()
                            + 20)
                            .clamp(102, 326);
                        let tip = rect(
                            (r.x + r.w / 2 - width / 2).clamp(4, (w - width - 4).max(4)),
                            r.y + r.h + 4,
                            width,
                            24,
                        );
                        c.rounded(tip, 7, 0xf01a3045);
                        c.literal(name, tip.inset(2), 12, WHITE, false, true);
                    }
                }
            }
        }
        if self.page == Page::Rack {
            self.rack_selection_bar(c, s, w, h, accent)
        }
        if let Some((row, x)) = self.drop {
            let y = height(id, row, x as f32 / w as f32, self.anchor, 0., s.spacing()) as i32;
            c.rounded(rect(x - 2, y - 9, 5, 95), 3, BLUE)
        }
        if let Some((r, i, x, y)) = self.motion {
            let limit = drag_limit(s, h);
            let cancel = cancel_area(w, limit);
            let over = cancel.hit(x, y);
            c.rounded(cancel, 10, if over { 0xffb73746 } else { 0xf027394e });
            c.text(
                if self.left_rack && y < limit { "松开取消" } else { "×   取消  ·  Esc" },
                cancel,
                13,
                WHITE,
                true,
                true,
            );
            if !over && y < limit && !self.left_rack {
                if let Some(it) = rack.rods.get(r).and_then(|v| v.items.get(i)) {
                    let a = rect(x - 56, y - 34, 112, 68);
                    let selected = self.rack_selection.contains(it);
                    let count = if selected { self.rack_selection.len() } else { 1 };
                    if count > 1 {
                        c.rounded(a.shifted(6, 6), 10, tint(accent, 215))
                    }
                    c.card(a);
                    self.thumb(c, it, a.inset(4), s);
                    if count > 1 {
                        let label = rect(x + 36, y - 42, 31, 20);
                        c.rounded(label, 10, accent);
                        c.literal(&count.to_string(), label, 12, WHITE, true, true)
                    }
                    if let Act::Go(page @ (Page::Images | Page::Texts | Page::Tools)) = hit(&self.hits, x, y) {
                        let label = rect((x - 64).clamp(4, w - 136), y + 40, 128, 28);
                        c.rounded(label, 9, 0xf0162541);
                        c.text(
                            match page {
                                Page::Images => "放回图片篮子",
                                Page::Texts => "放回文字信封",
                                _ => "发送到工具",
                            },
                            label,
                            12,
                            WHITE,
                            true,
                            true,
                        )
                    }
                }
            }
        }
        if !self.burst.is_empty() {
            let burst = &self.burst;
            let t = self.age;
            for (i, (tile, a)) in burst.iter().enumerate() {
                let spread = match id {
                    5 | 10 => 210.,
                    8 => 250.,
                    9 => 275.,
                    6 => 360.,
                    7 => 310.,
                    12 => 250.,
                    13 => 270.,
                    14 => 320.,
                    15 => 340.,
                    SPRING => 355.,
                    _ => 290.,
                };
                let vx = (i as f32 * 2.4 + 1.).cos() * spread;
                let vy = 140. + (i % 4) as f32 * 37.;
                let bw = (a.w as f32 * (1. - t * 1.65)).max(0.) as i32;
                let bh = bw * 2 / 3;
                let r = rect(a.x + a.w / 2 + (vx * t) as i32 - bw / 2, a.y + (610. * t * t - vy * t) as i32, bw, bh);
                if bw > 12 {
                    c.rounded(r, 6, WHITE);
                    c.blit(tile, r.inset(2))
                }
                for j in 0..9 {
                    let ang = j as f32 * 0.698 + i as f32;
                    let p = 110. * (1. - (-5. * t).exp());
                    let px = r.x + r.w / 2 + (p * ang.cos()) as i32;
                    let py = r.y + r.h / 2 + (p * ang.sin()) as i32;
                    let col = match id {
                        10 => [0xffba774b, 0xff75442c, 0xffcda284][j % 3],
                        8 | 9 => [0xffc9f8ff, WHITE, 0xffa6e1de][j % 3],
                        11 => s.line_color,
                        5 => [0xffb4743a, 0xffffbd66, 0xffe89251][j % 3],
                        6 => [WHITE, 0xff75d7ff, 0xff86a8d9][j % 3],
                        7 => RAIN[j % 7],
                        12 => [0xffffb538, 0xffffe9a7, 0xfffff4df][j % 3],
                        13 => [0xffef799e, 0xffffc7dd, 0xff78ac80][j % 3],
                        14 => [0xff198291, 0xff57bfc3, 0xfff1dabc][j % 3],
                        15 => [0xffffda88, 0xffaaa7ff, 0xffdacaff][j % 3],
                        SPRING => [0xffffd568, 0xffeb2532, 0xffff8c38, 0xffffec9e][(i + j) % 4],
                        17.. => {
                            let m = MATERIALS[id];
                            [m.cord, m.trim, mix(m.cord, WHITE, 58)][(i + j) % 3]
                        }
                        _ => CLIPS[j % 6],
                    };
                    let color = tint(col, (255. * (1. - t / 0.6)).max(0.) as u32);
                    if matches!(id, PIXEL_TRAIL | 115 | 102) {
                        let step = if j % 2 == 0 { 3 } else { 2 };
                        c.fill(rect(px - step, py - step, 2 * step, 2 * step), color);
                        c.fill(rect(px, py, step, step), tint(0xffffefa8, color >> 24));
                    } else if matches!(id, 103 | 107 | 112 | 116 | 120) {
                        c.outline(rect(px - 4, py - 4, 8, 8), true, 1.65, color);
                        c.fill(rect(px - 2, py - 2, 2, 2), color);
                    } else if matches!(id, SPRING..=31 | 56..=59 | 72..=79 | 97..=101|104..=106|109|110|117|119) {
                        // 红纸和金箔沿已有爆发轨迹翻转、淡出，不启动额外动画时钟。
                        let phase = ang + 12. * t;
                        let (sin, cos) = phase.sin_cos();
                        let point = |a: f32, b: f32| PointF {
                            X: px as f32 + a * cos - b * sin,
                            Y: py as f32 + a * sin + b * cos,
                        };
                        let half = 1. + 1.8 * (phase * 1.7).cos().abs();
                        c.polygon(&[point(-half, -4.), point(half, -4.), point(half, 4.), point(-half, 4.)], color);
                        if j % 3 == 0 {
                            c.strand(&[point(-5., 0.), point(5., 0.)], 1.4, color);
                        }
                    } else if id == 12 {
                        c.rounded(rect(px - 5, py - 5, 10, 10), 5, tint(col, (color >> 24) / 3));
                        c.rounded(rect(px - 2, py - 2, 4, 4), 2, color);
                    } else if matches!(id, 13 | 92 | 94) {
                        c.strand(
                            &[
                                PointF { X: px as f32, Y: py as f32 },
                                PointF { X: px as f32 + 4. * ang.cos(), Y: py as f32 + 5. * ang.sin() },
                            ],
                            4.,
                            color,
                        );
                    } else if matches!(id, 15 | 95) {
                        c.stroke(&[(px, py - 4), (px, py + 4)], 1.5, color);
                        c.stroke(&[(px - 3, py), (px + 3, py)], 1.5, color);
                    } else if matches!(id, 8 | 9 | 14 | 93) {
                        c.outline(rect(px, py, 6, 6), true, 1.3, color)
                    } else if id == 6 {
                        c.stroke(&[(px, py), (px + (ang.cos() * 9.) as i32, py + (ang.sin() * 9.) as i32)], 1.4, color)
                    } else {
                        c.rounded(rect(px, py, if matches!(id, 5 | 10) { 8 } else { 4 }, 5), 2, color)
                    }
                }
            }
        }
        if self.page == Page::Rack && self.pull == 0. && self.marquee.is_none() && !self.drag_right && !self.left_rack {
            let limit = drag_limit(s, h);
            let pointer = self.incoming.map(|(_, x, y)| (x, y)).or(self.motion.map(|(_, _, x, y)| (x, y)));
            let kind = if let Some((kind, _, _)) = self.incoming {
                kind
            } else if let Some(it) = self.motion.and_then(|(row, i, _, _)| rack.rods.get(row)?.items.get(i)) {
                if self.rack_selection.len() > 1 && self.rack_selection.contains(it) {
                    drop_kind(&self.rack_selection.iter().cloned().collect::<Vec<_>>())
                } else {
                    drop_kind(std::slice::from_ref(it))
                }
            } else {
                0
            };
            let actions = if s.drop_bar { dock_tools(kind) } else { &[] };
            let dock = &s.rack().tool_dock;
            if !actions.is_empty() || !dock.is_empty() && self.rack_selection.is_empty() && self.fan.is_none() {
                let quick = !actions.is_empty();
                let mut options = if quick { actions.to_vec() } else { Vec::new() };
                // 固定工具在接力拖动时仍可用，优先显示与当前内容兼容的项。
                for &id in dock.iter().rev() {
                    let compatible = match id {
                        2..=4 => kind == 2,
                        18 | 53 => matches!(kind, 3 | 4 | 6),
                        41 | 63 => kind == 6,
                        83 | 120 => matches!(kind, 2 | 5),
                        121 => matches!(kind, 2..=4),
                        _ => matches!(kind, 1 | 2 | 5),
                    };
                    if !quick || compatible {
                        options.retain(|(i, _)| *i != id);
                        options.insert(0, (id, crate::tools::CARDS[id].2));
                    }
                }
                options.truncate(6);
                let boxes = dock_boxes(w, limit, options.len(), pointer.is_some());
                for ((id, title), r) in options.iter().zip(boxes) {
                    let a = Act::DropTool(*id);
                    let on = pointer.is_some_and(|(x, y)| r.hit(x, y)) || self.hot == a;
                    c.rounded(r, 10, if on { accent } else { 0xf7213047 });
                    let compact = r.w < 94;
                    if !compact {
                        let icon = rect(r.x + 7, r.y + 5, 25, 25);
                        if *id < crate::tools::CARDS.len() {
                            crate::tools::icons::icon(c, *id, icon, WHITE)
                        } else {
                            c.text(
                                match id {
                                    200 => "◷",
                                    201 => "▣",
                                    202 => "★",
                                    _ => "✎",
                                },
                                icon,
                                17,
                                WHITE,
                                true,
                                true,
                            )
                        }
                    }
                    let pad = if compact { 0 } else { 30 };
                    c.text(
                        title,
                        rect(r.x + pad, r.y, r.w - pad, r.h),
                        if r.w < 78 { 10 } else { 12 },
                        WHITE,
                        true,
                        true,
                    );
                    self.hits.push((r, a))
                }
            }
        }
        if self.page == Page::Rack
            && rack.smart_lane != 0
            && !s.focused()
            && self.motion.is_none()
            && self.incoming.is_none()
            && self.pull == 0.
            && self.fan.is_none()
            && self.rack_selection.is_empty()
            && self.burst.is_empty()
            && self.marquee.is_none()
        {
            let y = drag_limit(s, h) + 5;
            let width = (w - 24).min(936);
            let left = (w - width) / 2;
            if y + 51 <= h {
                let bg = rect(left, y, width, 51);
                c.rounded(bg, 13, 0xf71c2d43);
                c.text(
                    ["", "今天的截图", "最近文件", "待处理", "我的收藏", "七天便签"][rack.smart_lane],
                    rect(left + 10, y + 4, 92, 23),
                    13,
                    WHITE,
                    true,
                    true,
                );
                c.text(
                    &format!("{} 项", self.lane.len()),
                    rect(left + 10, y + 25, 92, 21),
                    11,
                    0xffc4d6e9,
                    false,
                    true,
                );
                let count = ((width - 158) / 124).max(1) as usize;
                self.lane_offset = self.lane_offset.min(self.lane.len().saturating_sub(count));
                if self.lane.is_empty() {
                    c.text("暂无符合条件的内容", rect(left + 110, y, width - 130, 50), 13, WHITE, false, true)
                }
                for (j, i) in (self.lane_offset..self.lane.len()).take(count).enumerate() {
                    let it = self.lane[i].clone();
                    let a = Act::Lane(i);
                    let r = rect(left + 127 + 124 * j as i32, y + 5, 119, 41);
                    c.rounded(r, 9, if self.hot == a { accent } else { 0xff334963 });
                    self.thumb(c, &it, rect(r.x + 5, r.y + 5, 31, 31), s);
                    c.literal(
                        it.label(s).lines().next().unwrap_or_default(),
                        rect(r.x + 41, r.y, 74, r.h),
                        12,
                        WHITE,
                        false,
                        false,
                    );
                    self.hits.push((r, a));
                }
                for (d, x, label, enable) in [
                    (-1, left + 101, "‹", self.lane_offset > 0),
                    (1, left + width - 27, "›", self.lane_offset + count < self.lane.len()),
                ] {
                    if enable {
                        let r = rect(x, y + 5, 24, 40);
                        c.text(label, r, 19, WHITE, true, true);
                        self.hits.push((r, Act::LaneStep(d)))
                    }
                }
            }
        }
        if let Some(text) = &self.flash {
            let r = rect(w / 2 - 114, h.min(230) - 43, 228, 33);
            c.rounded(r, 13, 0xf01a3045);
            c.text(text, r, 14, WHITE, false, true)
        }
        Ok(())
    }
    /// 首页只从已授权的会话列表读取内容。关闭预览时保留常用操作，绝不请求私有图片。
    fn home(&mut self, c: &mut Canvas, s: &State, undo: bool) {
        let hot = self.hot;
        let key = |n| {
            if n >= SHORTCUTS.len() {
                return "点击打开".to_owned();
            }
            let (key, mods) = s.hotkey(n);
            if !s.shortcuts {
                "快捷键已关闭".to_owned()
            } else if self.conflicts & (1 << n) != 0 {
                "快捷键冲突".to_owned()
            } else if key == 0 {
                "未设置快捷键".to_owned()
            } else {
                key_label(key, mods)
            }
        };
        for (i, (a, title, id, icon)) in s.home_actions.map(|i| HOME[i]).into_iter().enumerate() {
            let r = rect(205 + i as i32 * 200, 100, 189, 88);
            let active = i == 0;
            let bg = match (active, a == hot) {
                (true, true) => 0xff1459ab,
                (true, false) => BLUE,
                (false, true) => PALE,
                _ => 0xfff3f7fb,
            };
            c.rounded(r.shifted(0, 2), 15, if c.dark { 0xff122132 } else { 0xffe2eaf3 });
            c.rounded(r, 15, bg);
            let x = r.x + 16;
            let tint = if active {
                0xfffefefe
            } else if c.dark {
                0xff89c7ff
            } else {
                BLUE
            };
            glyph(c, icon, x, r.y + 20, tint);
            c.text(title, rect(x + 34, r.y + 16, 135, 32), 16, if active { WHITE } else { INK }, true, false);
            c.text(&key(id), rect(x, r.y + 51, 160, 22), 12, if active { WHITE } else { MUTED }, false, false);
            self.hits.push((r, a));
        }
        for (i, (a, label, icon)) in [
            (Act::File, "添加文件", 2),
            (Act::Folder, "文件夹", 3),
            (Act::Note, "新建便签", 4),
            (Act::Link, "挂载网址", 5),
        ]
        .into_iter()
        .enumerate()
        {
            let r = rect(205 + i as i32 * 149, 200, 142, 43);
            if hot == a {
                c.rounded(r, 9, PALE)
            }
            if i > 0 {
                c.fill(rect(r.x - 4, r.y + 10, 1, 23), HAIR)
            }
            glyph(c, icon, r.x + 15, r.y + 9, if c.dark { 0xff99c9fa } else { 0xff38668e });
            c.text(label, rect(r.x + 48, r.y, 94, r.h), 14, if hot == a { BLUE } else { INK }, false, false);
            self.hits.push((r, a));
        }
        c.fill(rect(205, 255, 589, 1), HAIR);
        let images = self.list.iter().take_while(|it| matches!(it, Item::Image(_))).count();
        for (j, (heading, on, target)) in
            [("最近截图", s.home_images, Page::Images), ("常用文字", s.home_notes, Page::Texts)].into_iter().enumerate()
        {
            let x = 205 + j as i32 * 301;

            if !on || s.focused() {
                let group = rect(x, 268, 288, 134);
                c.rounded(group, 12, if j == 0 { 0xffedf5ff } else { 0xfff6f9fc });
                let guide = s.guide_version != env!("CARGO_PKG_VERSION");
                let (heading, desc, link, action) = if j == 0 && s.focused() {
                    ("已暂停自动收集", "专注期间隐藏首页内容。", "专注设置", Act::Focus)
                } else if j == 0 && self.conflict {
                    ("快捷键被占用", "打开快捷键设置修改红色按键。", "查看冲突", Act::Key)
                } else if j == 0 && self.offline {
                    ("截图目录暂时不可用", "恢复后会自动继续收集。", "运行诊断", Act::Diagnostics)
                } else if j == 0 && guide && !s.hover {
                    ("悬停大图当前关闭", "旧版的显示选择已保留。", "查看预览设置", Act::Guide)
                } else if j == 0 && guide {
                    ("欢迎使用晾衣架 5.1", "试试键位直达、智能挂杆和图文便签。", "开始引导 →", Act::Tour(0))
                } else if j == 0 {
                    ("本机工具箱", "图片、表格、代码与日常工具。", "打开工具箱", Act::Go(Page::Tools))
                } else if !s.focused() && !self.recent_actions.is_empty() {
                    ("本次使用", self.recent_actions.front().copied().unwrap_or(""), "查看最近操作", Act::RecentActions)
                } else {
                    ("保护屏幕内容", "截图和文字预览可分别设置。", "设置首页预览", Act::Preferences(8))
                };
                c.text(heading, rect(x + 16, 281, 250, 29), 15, INK, true, false);
                c.text(desc, rect(x + 16, 313, 258, 27), 13, MUTED, false, false);
                let area = rect(x + 14, 352, 168, 32);
                c.text(link, area, 13, BLUE, true, false);
                self.hits.push((group, action));
                if hot == action {
                    c.fill(rect(x + 14, 382, 78, 1), BLUE)
                }
                if guide && j == 0 && matches!(action, Act::Guide | Act::Tour(0)) {
                    let done = rect(x + 197, 352, 77, 32);
                    c.text("知道了", done, 12, MUTED, false, true);
                    self.hits.push((done, Act::DismissGuide));
                }
                continue;
            }
            let jump = Act::Go(target);
            c.text(heading, rect(x, 268, 132, 29), 15, INK, true, false);
            let all = rect(x + 205, 268, 80, 29);
            if hot == jump {
                c.rounded(all, 6, PALE)
            }
            c.text("查看全部  ›", all, 12, BLUE, false, true);
            self.hits.push((all, jump));
            let area = rect(x, 304, 288, 99);
            let toggle = Act::Switch(26 + j);
            if on && !s.focused() {
                let hide = rect(x + 147, 268, 53, 29);
                if hot == toggle {
                    c.rounded(hide, 6, PALE)
                }
                c.text("隐藏", hide, 12, MUTED, false, true);
                self.hits.push((hide, toggle));
            }
            let empty = if j == 0 { images == 0 } else { self.list.len() == images };
            if empty {
                c.rounded(area, 10, 0xfff6f9fc);
                c.text(
                    if j == 0 { "还没有截图" } else { "还没有收藏的文字" },
                    rect(x + 12, 318, 264, 26),
                    14,
                    MUTED,
                    false,
                    true,
                );
                let (a, caption) =
                    if j == 0 { (Act::Capture, "截取第一张") } else { (jump, "去文字信封加星标") };
                c.text(caption, rect(x + 12, 349, 264, 30), 13, BLUE, true, true);
                self.hits.push((rect(x + 51, 345, 186, 39), a));
            } else if j == 0 {
                for i in 0..images {
                    let a = Act::Entry(i);
                    let r = rect(x + i as i32 * 98, 305, 91, 97);
                    c.rounded(r, 8, if hot == a { BLUE } else { HAIR });
                    c.rounded(r.inset(1), 7, 0xfff6f9fc);
                    let it = self.list[i].clone();
                    self.thumb(c, &it, rect(r.x + 5, r.y + 5, 81, 62), s);
                    let label = self
                        .image_info
                        .get(it.path())
                        .map_or_else(|| "截图".to_string(), |v| format!("{} × {}", v.0, v.1));
                    c.text(&label, rect(r.x + 3, r.y + 68, 85, 23), 11, MUTED, false, true);
                    self.hits.push((r, a));
                }
            } else {
                for i in images..self.list.len() {
                    let a = Act::Entry(i);
                    let r = rect(x, 304 + (i - images) as i32 * 34, 287, 32);
                    if hot == a {
                        c.rounded(r, 7, PALE)
                    }
                    let it = &self.list[i];
                    let name = s
                        .texts
                        .iter()
                        .find(|n| n.id == it.path() && !n.title.is_empty())
                        .map_or_else(|| it.name(s), |n| n.title.as_str());
                    c.text("★", rect(x, r.y, 22, 32), 14, 0xffbd7920, false, true);
                    c.literal(name.lines().next().unwrap_or(""), rect(x + 28, r.y, 207, 32), 13, INK, false, false);
                    c.text("复制", rect(x + 238, r.y, 46, 32), 12, BLUE, false, true);
                    self.hits.push((r, a));
                }
            }
        }
        for (i, (a, label)) in [
            (Act::Delay, "延时截图"),
            (Act::PinMenu, "管理贴图"),
            (Act::Display, "显示器"),
            (Act::Root, "数据目录"),
            (if undo { Act::Undo } else { Act::Quit }, if undo { "撤销整理" } else { "退出" }),
        ]
        .into_iter()
        .enumerate()
        {
            let r = rect(205 + i as i32 * 120, 426, 108, 33);
            button(c, &mut self.hits, a, r, label, false, hot);
        }
        c.fill(rect(205, 478, 589, 1), HAIR);
        for (i, (a, label, on)) in [
            (Act::Switch(2), "收集图片", s.collect_image),
            (Act::Switch(3), "收集文字", s.collect_text),
            (Act::Focus, "专注模式", s.focused()),
        ]
        .into_iter()
        .enumerate()
        {
            let r = rect(204 + i as i32 * 149, 495, 139, 36);
            if hot == a {
                c.rounded(r, 7, PALE)
            }
            c.text(label, rect(r.x + 4, r.y, 80, r.h), 13, INK, false, false);
            toggle(c, r.x + 85, r.y + 18, on);
            self.hits.push((r, a))
        }
        let r = rect(655, 495, 138, 36);
        if hot == Act::Key {
            c.rounded(r, 8, PALE)
        }
        c.text(
            if self.conflict {
                "快捷键冲突  ›"
            } else if !s.shortcuts {
                "快捷键已停用  ›"
            } else {
                "快捷键设置  ›"
            },
            r,
            13,
            if self.conflict { RED } else { BLUE },
            true,
            true,
        );
        self.hits.push((r, Act::Key));
    }
    /// 仅绘制可视区内的项目。滚轮按行移动，翻页、跨页勾选和大清单导入沿用已有索引。
    pub fn visible_start(&self) -> usize {
        (self.index * self.page_size + self.row_offset).min(self.list.len())
    }
    /// 滑块位置按行数计算，鼠标按在滑块中间时保留抓取点。
    pub fn scroll_thumb(&self, columns: usize) -> Area {
        let rows = self.list.len().div_ceil(columns);
        let visible = self.page_size / columns;
        let height = (301 * visible / rows.max(1)).clamp(22, 301);
        let last = rows.saturating_sub(visible).max(1);
        let offset = ((301 - height) * (self.visible_start() / columns).min(last) + last / 2) / last;
        rect(797, 151 + offset as i32, 4, height as i32)
    }
    pub fn scroll_list(&mut self, delta: i32, columns: usize) {
        let step = columns.max(1);
        let last = self.list.len().div_ceil(step).saturating_sub(self.page_size / step) * step;
        let current = self.visible_start();
        if delta >= 0 && current >= last {
            return;
        }
        let next = current.saturating_add_signed(delta as isize * step as isize).min(current.max(last));
        self.index = next / self.page_size;
        self.row_offset = next % self.page_size;
        self.focus = next;
        self.hot = Act::None;
    }

    /// 每列独立按图片宽高分配高度，首行和行内索引保持稳定。解码后的尺寸只改变本列，不移动其他列。
    fn flow_cards(&self, start: usize, end: usize, cols: usize) -> Vec<Area> {
        let mut cards = vec![Area::default(); end - start];
        let cell = 596 / cols as i32;
        for column in 0..cols {
            let mut items = Vec::new();
            for i in (start + column..end).step_by(cols) {
                let aspect = self
                    .image_info
                    .get(self.list[i].path())
                    .map_or(0.68, |(w, h, _, _)| *h as f32 / (*w).max(1) as f32);
                let height = ((cell - 19) as f32 * aspect.clamp(0.35, 1.8)) as i32 + 27;
                items.push((i, height));
            }
            if items.is_empty() {
                continue;
            }
            let count = items.len() as i32;
            let min = 52;
            let usable = 312 - 9 * count - min * count;
            let weight = items.iter().map(|p| (p.1 - min).max(1)).sum::<i32>();
            let mut y = 149;
            let mut sum = 0;
            for (i, h) in items {
                let prev = sum * usable / weight;
                sum += (h - min).max(1);
                let height = (min + sum * usable / weight - prev).min(h.max(66));
                cards[i - start] = rect(205 + column as i32 * cell, y, cell - 9, height);
                y += height + 9
            }
        }
        cards
    }
    fn collection(&mut self, c: &mut Canvas, s: &State, undo: bool, progress: Option<(usize, usize)>) {
        let p = self.page;
        let hot = self.hot;
        let img = p == Page::Images;
        let text = p == Page::Texts;
        let n = self.page_size;
        let selected = self.selected.len();
        let total = self.list.len();
        let start = self.visible_start();
        let end = (start + n).min(total);
        let active = if c.dark { 0xff92ceff } else { BLUE };
        let grid = img && s.basket_view != 3;
        let cols = if grid { GRID_COLS[s.basket_view] as i32 } else { 1 };
        let rows = n as i32 / cols;
        let has_filters = !self.query.is_empty()
            || self.days != 0
            || self.only_favorites
            || img && (self.filter != 0 || self.pending || !self.month.is_empty() || !self.category.is_empty())
            || text && !self.category.is_empty();
        // 筛选和搜索始终留在顶部，选中后只替换底部操作。
        let mut btn = |c: &mut Canvas, a, r, label: &str, on| button(c, &mut self.hits, a, r, label, on, hot);
        btn(
            c,
            Act::Days,
            rect(340, 29, 101, 34),
            if self.month.is_empty() { PERIODS[self.days] } else { &self.month },
            self.days != 0 || !self.month.is_empty(),
        );
        btn(c, Act::Favorites, rect(448, 29, 92, 34), "★ 收藏", self.only_favorites);
        if text {
            btn(c, Act::QuickText, rect(547, 29, 100, 34), "常用文字", false)
        } else {
            let ocr = self.ocr_progress.map_or_else(|| "图片识别".into(), |(done, total)| format!("{done}/{total}"));
            btn(c, Act::Ocr, rect(547, 29, 100, 34), &ocr, self.ocr_progress.is_some());
        }
        if !undo {
            if img {
                btn(c, Act::ViewMode, rect(654, 29, 97, 34), VIEW_NAMES[s.basket_view], false)
            } else if text || selected > 0 {
                btn(c, Act::Sequence, rect(654, 29, 97, 34), "连续粘贴", false)
            } else if has_filters {
                btn(c, Act::ClearFilters, rect(654, 29, 97, 34), "重置筛选", false)
            }
        }
        if text {
            btn(c, Act::ClipboardText, rect(480, 99, 154, 34), "编辑当前剪贴板", false);
            btn(
                c,
                Act::Categories,
                rect(386, 99, 86, 34),
                if self.category.is_empty() { "全部分类" } else { &self.category },
                !self.category.is_empty(),
            );
            btn(c, Act::Note, rect(644, 99, 148, 34), "＋ 新建便签", true);
        } else if img {
            btn(
                c,
                Act::Filters,
                rect(411, 99, 111, 34),
                ["全部来源", "自动截图", "手动图片"][self.filter],
                self.filter != 0,
            );
            btn(c, Act::Pending, rect(530, 99, 104, 34), "仅看待挂", self.pending);
            btn(c, Act::File, rect(644, 99, 148, 34), "＋ 添加文件", true);
        } else {
            btn(c, Act::SavedSearch, rect(533, 99, 109, 34), "常用搜索", false);
            btn(c, Act::SearchKind, rect(651, 99, 141, 34), SEARCH_KINDS[self.kind], self.kind != 0);
        }
        let q = rect(
            205,
            99,
            if img {
                198
            } else if text {
                173
            } else {
                320
            },
            34,
        );
        search_box(c, &mut self.hits, q, self.searching, &self.query, hot);
        if total == 0 {
            let (title, hint) = if self.loading_dates {
                ("正在按日期筛选…", "正在读取图片的本地日期")
            } else if has_filters || self.kind != 0 {
                ("没有符合条件的记录", "试试其他关键词，或清除当前筛选")
            } else if img {
                ("图片篮子还是空的", "截一张图，或将图片文件拖到这里")
            } else if text {
                ("还没有文字", "新建便签，或从剪贴板编辑并保存")
            } else {
                ("还没有可搜索的内容", "查找图片、文字及所有场景的文件和网址")
            };
            if s.linked() && s.theme > SPRING && !self.loading_dates {
                charm(c, self.charms.as_ref(), s.theme - SPRING - 1, rect(465, 166, 64, 64))
            }
            c.text(title, rect(205, 237, 584, 39), 19, INK, true, true);
            c.text(hint, rect(205, 279, 584, 28), 13, MUTED, false, true);
            if !self.loading_dates && (has_filters || self.kind != 0) {
                button(c, &mut self.hits, Act::ClearFilters, rect(431, 327, 132, 34), "清除筛选", false, hot)
            }
        }
        let cell = 596 / cols;
        let step = 312 / rows;
        let flow = (grid && s.basket_view >= 4).then(|| self.flow_cards(start, end, cols as usize));
        let dense = rows > 6 && !grid;
        let term = self.query.split_whitespace().next().unwrap_or("").to_owned();
        let icon_size = if c.dark { 0xff92ceff } else { 0xff2469ae };
        for i in start..end {
            let j = (i - start) as i32;
            let r = if let Some(positions) = &flow {
                positions[j as usize]
            } else if grid {
                rect(205 + j % cols * cell, 149 + j / cols * step, cell - 9, step - 9)
            } else {
                rect(205, 147 + j * step, 586, step - 4)
            };
            let current = self.list[i].clone();
            let checked = self.selected.contains(&i);
            let focused =
                if p == Page::Search && matches!(hot, Act::Entry(_)) { hot == Act::Entry(i) } else { i == self.focus };
            let hover = matches!(hot, Act::Entry(k) | Act::Star(k) | Act::Select(k) | Act::EditNote(k) | Act::NotePreview(k) if k == i);
            let fav = s.favorites.contains(&current);
            let title = current.label(s);
            let mounted = s.rack().locate(&current).map(|(row, _)| row);
            self.hits.push((r, Act::Entry(i)));
            if grid {
                c.rounded(r, 9, if checked || hover || focused { active } else { HAIR });
                c.rounded(r.inset(if checked { 2 } else { 1 }), 8, if checked { PALE } else { 0xfff7f9fc });
                let content = rect(r.x + 5, r.y + 5, r.w - 10, r.h - 27);
                self.thumb(c, &current, content, s);
                if let Some((w, h, bytes, day)) = self.image_info.get(current.path()) {
                    let long = u64::from(*h) > u64::from(*w) * 3;
                    if long {
                        let b = rect(r.x + r.w - 41, r.y + 5, 36, 18);
                        c.rounded(b, 6, 0xe51b3955);
                        c.text("长图", b, 11, WHITE, true, true);
                    }
                    let caption = if hover {
                        format!("{w} × {h}  {} KB", bytes.div_ceil(1024))
                    } else if let Some(name) = s.labels.get(current.path()) {
                        name.clone()
                    } else if let Some(row) = mounted {
                        if crate::lang::english() {
                            format!("On · {}", s.rack().rods[row].name)
                        } else {
                            format!("已挂 · {}", s.rack().rods[row].name)
                        }
                    } else {
                        image_day_label(s, current.path(), day)
                    };
                    c.literal(
                        &caption,
                        rect(r.x + 7, r.y + r.h - 23, r.w - 32, 20),
                        11,
                        if mounted.is_some() && !hover { BLUE } else { MUTED },
                        false,
                        false,
                    );
                }
            } else {
                let note = if let Item::Note(id) = &current { s.texts.iter().find(|n| &n.id == id) } else { None };
                let can_edit = note.is_some();
                if checked || focused || hover {
                    c.rounded(
                        r,
                        8,
                        if checked {
                            PALE
                        } else if hover {
                            0xffedf5ff
                        } else {
                            0xfff4f7fb
                        },
                    );
                    if focused {
                        c.rounded(rect(r.x + 1, r.y + 8, 3, r.h - 16), 1, active)
                    }
                } else if j > 0 {
                    c.fill(rect(r.x + 38, r.y - 2, r.w - 44, 1), 0xffe2eaf2)
                }
                let mut left = r.x + 38;
                if !text {
                    let icon = rect(left, r.y + 4, 44, (r.h - 8).min(38));
                    if matches!(&current, Item::Image(_) | Item::File(_)) {
                        self.thumb(c, &current, icon, s)
                    } else {
                        glyph(c, if can_edit { 4 } else { 5 }, icon.x + 10, icon.y + 7, icon_size)
                    }
                    left += 55;
                }
                let line = |v: &str| v.lines().next().unwrap_or("").chars().take(140).collect::<String>();
                let detail = match &current {
                    Item::Image(path) => {
                        let label = if let Some((w, h, _, day)) = self.image_info.get(path) {
                            let where_ = mounted.map_or_else(
                                || "待挂".to_owned(),
                                |row| {
                                    if crate::lang::english() {
                                        format!("On · {}", s.rack().rods[row].name)
                                    } else {
                                        format!("已挂 · {}", s.rack().rods[row].name)
                                    }
                                },
                            );
                            format!("{}   ·   {w} × {h}   ·   {where_}", image_day_label(s, path, day))
                        } else {
                            "图片".to_owned()
                        };
                        self.recognized
                            .get(path)
                            .and_then(|txt| {
                                txt.lines()
                                    .find(|v| !term.is_empty() && v.to_lowercase().contains(&term.to_lowercase()))
                            })
                            .map_or(label, line)
                    }
                    Item::Note(_) => {
                        let Some(t) = note else { continue };
                        let body = if t.title.is_empty() { t.content.lines().nth(1).unwrap_or("") } else { &t.content };
                        let preview = line(body);
                        let meta = format!(
                            "{}{}{} · {} · {} 字",
                            if t.pinned { "置顶 · " } else { "" },
                            if t.category.is_empty() { String::new() } else { format!("{} · ", t.category) },
                            crate::native::local_stamp(t.activity()),
                            note_kind(&t.content),
                            t.content.chars().count()
                        );
                        if preview.trim().is_empty() {
                            meta
                        } else {
                            format!("{meta}    {preview}")
                        }
                    }
                    Item::Link(url) => format!("网页 · {}", website(url)),
                    Item::File(path) => format!("文件 · {}", path),
                };
                let detail = if let Some(a) = s.annotations.get(current.path()) { a.summary() } else { detail };
                let detail = if p == Page::Search {
                    let spots = s
                        .scenes
                        .iter()
                        .filter_map(|scene| {
                            scene.locate(&current).map(|(row, _)| format!("{} / {}", scene.name, scene.rods[row].name))
                        })
                        .collect::<Vec<_>>();
                    if spots.is_empty() {
                        detail
                    } else {
                        format!("{}    ·    {detail}", spots.join("、"))
                    }
                } else {
                    detail
                };
                let width = r.x + (if can_edit { 426 } else { 543 }) - left;
                let line = if dense { rect(left, r.y, width, r.h) } else { rect(left, r.y + 1, width, 25) };
                let match_line = note
                    .filter(|_| !term.is_empty())
                    .and_then(|t| t.content.lines().find(|v| v.to_lowercase().contains(&term.to_lowercase())));
                let primary = if !term.is_empty() && !title.to_lowercase().contains(&term.to_lowercase()) {
                    match_line.unwrap_or(title)
                } else {
                    title
                };
                let first = primary.lines().next().unwrap_or("");
                if term.is_empty() && note.is_some_and(|t| t.title.is_empty() && note_kind(&t.content) == "代码") {
                    code_line(c, first, line)
                } else {
                    c.highlight(first, &term, line);
                }
                if !dense {
                    c.text(&detail, rect(left, r.y + 24, width, 21), 11, MUTED, false, false);
                }
                if can_edit {
                    let b = rect(r.x + 490, r.y + (r.h - 32) / 2, 54, 32);
                    let preview = b.shifted(-55, 0);
                    if hot == Act::NotePreview(i) {
                        c.rounded(preview, 7, PALE)
                    }
                    c.text("预览", preview, 13, BLUE, false, true);
                    self.hits.push((preview, Act::NotePreview(i)));
                    if hot == Act::EditNote(i) {
                        c.rounded(b, 7, PALE)
                    }
                    c.text("编辑", b, 13, BLUE, false, true);
                    self.hits.push((b, Act::EditNote(i)));
                }
            }
            let star = if grid {
                rect(r.x + r.w - 25, r.y + r.h - 25, 24, 24)
            } else {
                rect(r.x + r.w - 35, r.y + (r.h - 33) / 2, 30, 33)
            };
            if !grid || hover || fav {
                c.text(
                    if fav { "★" } else { "☆" },
                    star,
                    17,
                    if fav || hot == Act::Star(i) { 0xffce861b } else { MUTED },
                    false,
                    true,
                );
                self.hits.push((star, Act::Star(i)));
            }
            let check = rect(r.x + 7, r.y + if grid { 5 } else { (r.h - 20) / 2 }, 20, 20);
            if !grid || hover || checked || selected > 0 {
                c.rounded(check, 5, if checked { BLUE } else { 0xff9baec3 });
                if checked {
                    c.text("✓", check, 14, WHITE, true, true)
                } else {
                    c.rounded(check.inset(2), 4, WHITE)
                }
                self.hits.push((check, Act::Select(i)));
            }
        }
        if self.loading_dates {
            return;
        }
        if total > n {
            c.rounded(rect(797, 151, 4, 301), 2, HAIR);
            c.rounded(self.scroll_thumb(cols as usize), 2, active);
            self.hits.push((rect(792, 148, 14, 307), Act::ScrollList));
        }
        let pages = total.div_ceil(n).max(1);
        // 混合搜索只支持批量挂载。回收数量和图片来源仅在图片篮子计算，防止把文字也算成截图。
        let mut count = 0;
        let mut owned = 0;
        if img {
            for item in self.selected.iter().filter_map(|&i| self.list.get(i)) {
                count += usize::from(s.screenshots.contains(item.path()));
                owned += usize::from(s.owned.contains(item.path()));
            }
        }
        let status = if img && undo && selected > 0 {
            format!("已选 {selected} 张")
        } else if img && !self.category.is_empty() && selected == 0 {
            format!("标签 · {} ({total})", self.category)
        } else if img && selected > 0 {
            format!("已选 {selected} 张    截图 {count} · 手动 {}", selected - count)
        } else if selected > 0 {
            format!("共 {total} 项  ·  已选 {selected} 项")
        } else if total > n {
            format!("{}–{end} / {total} 项", start + 1)
        } else {
            format!("共 {total} 项")
        };
        c.text(
            &status,
            rect(
                205,
                462,
                if img {
                    if undo {
                        119
                    } else {
                        213
                    }
                } else if undo || selected > 0 {
                    207
                } else {
                    305
                },
                31,
            ),
            13,
            MUTED,
            false,
            false,
        );
        if let Some((done, total)) = progress.filter(|_| img) {
            self.hits.retain(|(_, a)| matches!(a, Act::Go(_) | Act::Close));
            c.rounded(rect(205, 509, 310, 10), 5, HAIR);
            c.rounded(rect(205, 509, (310 * done / total).max(1) as i32, 10), 5, BLUE);
            c.text(
                &format!("{}  {done} / {total}    关闭可停止", if self.pinning { "正在钉图" } else { "正在回收" }),
                rect(528, 497, 270, 34),
                14,
                INK,
                false,
                true,
            );
            return;
        }
        let mut btn = |a, r, t: &str| button(c, &mut self.hits, a, r, t, a == Act::Hang, hot);
        if img {
            btn(Act::ImageTools, rect(if undo { 331 } else { 425 }, 462, 95, 30), "图片工具");
        }
        if img && undo {
            btn(Act::ViewMode, rect(433, 462, 92, 30), VIEW_NAMES[s.basket_view]);
        }
        if text && undo {
            btn(Act::Sequence, rect(415, 462, 110, 30), "连续粘贴");
        }
        if selected > 0 && !img && !(text && undo) {
            btn(Act::SendTool, rect(415, 462, 110, 30), "发送到工具");
        }
        if pages > 1 {
            let all = (start..end).all(|i| self.selected.contains(&i));
            btn(Act::SelectPage, rect(531, 462, 98, 30), if all { "取消本屏" } else { "本屏全选" });
            if start > 0 {
                btn(Act::Prev, rect(638, 462, 72, 30), "上一屏")
            }
            if end < total {
                btn(Act::Next, rect(719, 462, 72, 30), "下一屏")
            }
        }
        if selected == 0 && (img || text) {
            btn(Act::Retention(img), rect(if img { 667 } else { 511 }, 505, 124, 34), "保留规则");
        }
        if total == 0 {
            return;
        }
        let all = selected == total;
        btn(Act::SelectAll, rect(205, 505, 80, 34), if all { "取消全选" } else { "全选" });
        if selected == 0 {
            if text {
                btn(Act::Date, rect(645, 505, 146, 34), "按日期清空…")
            }
            if has_filters || self.kind != 0 {
                btn(Act::ClearFilters, rect(303, 505, 115, 34), "清除筛选");
            } else {
                let hint = if img {
                    "方向键浏览 · Ctrl + 滚轮缩放 · Q 识别二维码"
                } else if text {
                    "勾选多条可合并复制、连续粘贴"
                } else {
                    "↑ ↓ 选择 · Enter 使用 · 中键固定"
                };
                c.text(
                    hint,
                    rect(
                        301,
                        505,
                        if text {
                            203
                        } else if img {
                            361
                        } else {
                            487
                        },
                        34,
                    ),
                    12,
                    MUTED,
                    false,
                    false,
                );
            }
            return;
        }
        btn(Act::Target, rect(294, 505, 116, 34), &format!("{}  ▾", s.rack().rods[self.target].name));
        btn(Act::Hang, rect(418, 505, 86, 34), &format!("挂上 {selected}"));
        if img {
            btn(Act::PinSelection, rect(513, 505, 74, 34), "钉图");
            btn(Act::Forget, rect(596, 505, 93, 34), "仅清记录");
        } else if text {
            btn(Act::MergeNotes, rect(513, 505, 84, 34), "合并复制");
            btn(Act::Date, rect(606, 505, 87, 34), "按日期…");
        }
        if text || img && owned > 0 {
            let label = if img { format!("回收 {owned} 张") } else { format!("删除 {selected} 条") };
            let b = rect(701, 505, 91, 34);
            c.rounded(b, 8, if hot == Act::Delete { 0xffffdad5 } else { 0xffffefec });
            c.text(&label, b, 13, RED, true, true);
            self.hits.push((b, Act::Delete));
        }
    }
    /// 系列封面、主题卡片和当前材质横幅共用真正的绳线与挂饰。
    fn sample_line(&self, c: &mut Canvas, s: &State, i: usize, area: Area) {
        let dark = c.dark;
        let m = MATERIALS[i];
        let accent = if i == 11 { s.line_color } else { m.ink };
        let paper = match i {
            PIXEL_TRAIL => {
                if dark {
                    0xff15294d
                } else {
                    0xffd2efff
                }
            }
            12 => {
                if dark {
                    0xff48383c
                } else {
                    0xff403540
                }
            }
            15 => {
                if dark {
                    0xff30365b
                } else {
                    0xff25294d
                }
            }
            SPRING => {
                if dark {
                    0xff4d2030
                } else {
                    0xffffedda
                }
            }
            17.. => {
                if dark {
                    mix(0xff18202f, m.ink, 40)
                } else {
                    mix(WHITE, m.cord, 12)
                }
            }
            _ if dark => 0xff273749,
            1 | 5 | 10 => 0xfffaf1e4,
            2 | 8 | 9 => 0xffdce9f0,
            3 | 7 => 0xfff4edf9,
            13 => 0xffffedf0,
            14 => 0xffe3f2ef,
            _ => 0xffe8eff5,
        };
        c.dark = false;
        c.style(0, 100);
        c.rounded(area, 8, paper);
        if i == PIXEL_TRAIL && area.w > 400 {
            // 像素远景局限于样卡，实际挂架仍为可透出桌面的线条和挂坠。
            let base = area.y + area.h - 4;
            for (x, height) in [(72, 12), (89, 18), (205, 12), (391, 16), (428, 11), (509, 9)] {
                for j in 0..height / 3 {
                    let half = (height - j * 3) * 2;
                    c.fill(
                        rect(area.x + x - half, base - (j + 1) * 3, half * 2, 3),
                        if dark { 0xff264965 } else { 0xff8bd4be },
                    );
                }
            }
            // 云朵对准两条吊线的空隙，避免与金币、水管的轮廓重合。
            for slot in [2, 5, 7, 8] {
                let x = area.x + 5 + slot * (area.w - 10) / 10;
                let cloud = rect(x - 12, area.y + if slot == 5 { 31 } else { 14 }, 24, 24);
                charm(c, self.charms.as_ref(), 173, cloud);
            }
            c.fill(rect(area.x + 8, base - 3, area.w - 16, 3), if dark { 0xff387257 } else { 0xff63b183 });
        }
        let large = area.h > 90;
        let top = if i == PIXEL_TRAIL && area.w > 400 {
            5
        } else if large {
            10
        } else if area.w > 185 {
            7
        } else {
            4
        };
        let line = rect(area.x + 5, area.y + top, area.w - 10, area.h);
        material(c, line, i, 0, None, true, (s, None, false));
        if i > SPRING {
            let decor =
                Decoration { id: i, sheet: self.charms.as_ref(), custom: None, scale: 100, density: 100, phase: 0. };
            let y = |f| line.y + (height(i, 0, f, 0.5, 0., s.spacing()) * 0.35).round() as i32;
            let side = ((area.h - top - 15) * 4 / 5).clamp(18, 72);
            let wide = large || line.w >= 190;
            // 窄样卡突出主图和两件配饰。像素冒险横卡使用绳线两端的完整布局。
            if i == PIXEL_TRAIL && line.w > 400 {
                for (edge, dir) in [(line.x, 1), (line.x + line.w, -1)] {
                    charm_row(c, decor, (edge, line.w / 2, dir), |x| y((x - line.x) as f32 / line.w as f32), 0.);
                }
            } else {
                let sizes = if large { [35, 43, side, 43, 35] } else { [21, 25, side, 25, 21] };
                let which = if i == PIXEL_TRAIL { [3, 2, 0, 1, 4] } else { [3, 1, 0, 2, 4] };
                for (slot, f) in [0.09, 0.27, 0.5, 0.73, 0.91].into_iter().enumerate() {
                    if !wide && matches!(slot, 0 | 4) {
                        continue;
                    }
                    let f = if wide { f } else { [0., 0.15, 0.5, 0.85, 0.][slot] };
                    let x = line.x + (line.w as f32 * f) as i32;
                    decor.item(c, which[slot], (x, y(f)), sizes[slot].min(if large { side } else { side.min(39) }), 0);
                }
            }
        } else if i < SPRING {
            let center = line.w / 2;
            for (k, dx) in [center - 17, center + 17].into_iter().enumerate() {
                let x = line.x + dx;
                let y = line.y + (height(i, 0, dx as f32 / line.w as f32, 0.5, 0., s.spacing()) * 0.35).round() as i32;
                let pic = rect(x - 13, y + 4, 26, 18);
                c.rounded(pic.shifted(0, 2), 3, 0x33465c72);
                c.rounded(pic, 3, WHITE);
                c.rounded(pic.inset(2), 2, if k == 0 { 0xff81b7cc } else { 0xffffe4bc });
                if k == 0 {
                    c.stroke(
                        &[
                            (pic.x + 4, pic.y + 13),
                            (pic.x + 10, pic.y + 8),
                            (pic.x + 15, pic.y + 12),
                            (pic.x + 18, pic.y + 10),
                            (pic.x + 22, pic.y + 13),
                        ],
                        1.35,
                        WHITE,
                    );
                    c.rounded(rect(pic.x + 17, pic.y + 5, 3, 3), 2, 0xffffedb4)
                } else {
                    for n in 0..2 {
                        c.rounded(rect(pic.x + 5, pic.y + 8 + n * 3, 16 - n * 4, 1), 1, 0xffb58b5a)
                    }
                }
                let peg = match (i, s.line_clip) {
                    (3 | 7, _) | (11, 2) => CLIPS[k],
                    (11, 1) => 0xffc58142,
                    (11, 3) => 0xff435366,
                    (11, _) => 0xff59898c,
                    _ => accent,
                };
                c.rounded(rect(x - 2, y - 3, 5, 10), 2, peg);
                c.fill(rect(x - 1, y - 2, 1, 8), 0x92ffffff);
            }
        }
        c.dark = dark;
        c.style(s.panel_ink(self.shown_theme(s)), s.font_scale);
    }

    /// 在内存里展示可撤销步骤及不可撤销的导出和清理摘要。
    fn activity_panel(&mut self, c: &mut Canvas) {
        let hot = self.hot;
        c.text("操作历史", rect(204, 24, 198, 44), 22, INK, true, false);
        button(c, &mut self.hits, Act::RestoreRecords, rect(425, 28, 108, 34), "备份与恢复", false, hot);
        button(c, &mut self.hits, Act::Trash, rect(540, 28, 104, 34), "记录回收站", false, hot);
        button(c, &mut self.hits, Act::Activity(23), rect(651, 28, 101, 34), "系统回收站", false, hot);
        c.text("可撤销的整理", rect(205, 101, 207, 30), 16, INK, true, false);
        c.text("已完成的操作", rect(504, 101, 204, 30), 16, INK, true, false);
        if self.can_redo {
            button(c, &mut self.hits, Act::Redo, rect(418, 100, 69, 31), "重做", true, hot);
        }
        if !self.completed.is_empty() {
            button(c, &mut self.hits, Act::Activity(22), rect(718, 100, 73, 31), "清空", false, hot);
        }
        let pages = self.history.len().max(self.completed.len()).div_ceil(6).max(1);
        self.index = self.index.min(pages - 1);
        for col in 0..2 {
            let x = 205 + col * 299;
            let total = if col == 0 { self.history.len() } else { self.completed.len() };
            if total == 0 {
                c.rounded(rect(x, 148, 287, 124), 10, PALE);
                c.text(
                    if col == 0 { "暂无可撤销的整理" } else { "导出和清理完成后会显示在这里" },
                    rect(x + 7, 188, 273, 43),
                    13,
                    MUTED,
                    false,
                    true,
                );
            }
            for row in 0..6 {
                let idx = self.index * 6 + row;
                if idx >= total {
                    break;
                }
                let (label, act, tip) = if col == 0 {
                    (&self.history[idx], Act::Activity(idx + 1), "撤到此步")
                } else {
                    let (s, dir) = &self.completed[idx];
                    if dir.is_some() {
                        (s, Act::Activity(100 + idx), "打开输出目录")
                    } else {
                        (s, Act::None, "仅记录 · 不可撤销")
                    }
                };
                let area = rect(x, 145 + row as i32 * 53, 287, 48);
                let over = act != Act::None && hot == act;
                c.rounded(area, 9, if over { BLUE } else { HAIR });
                c.rounded(area.inset(1), 8, if over { PALE } else { WHITE });
                c.rounded(rect(area.x + 9, area.y + 11, 3, 25), 1, if col == 0 { BLUE } else { 0xff42a583 });
                c.text(label, rect(x + 19, area.y + 2, 258, 24), 13, INK, true, false);
                c.text(
                    tip,
                    rect(x + 19, area.y + 24, 258, 20),
                    11,
                    if act == Act::None { MUTED } else { BLUE },
                    false,
                    false,
                );
                if act != Act::None {
                    self.hits.push((area, act))
                }
            }
        }
        c.fill(rect(205, 470, 585, 1), HAIR);
        c.text("仅本次运行 · 清理原件后请查系统回收站", rect(205, 482, 320, 42), 12, MUTED, false, false);
        if pages > 1 {
            c.literal(&format!("{}/{}", self.index + 1, pages), rect(545, 483, 60, 36), 12, MUTED, false, true);
            if self.index > 0 {
                button(c, &mut self.hits, Act::Activity(20), rect(611, 485, 83, 32), "上一页", false, hot)
            }
            if self.index + 1 < pages {
                button(c, &mut self.hits, Act::Activity(21), rect(703, 485, 84, 32), "下一页", false, hot)
            }
        }
    }

    /// 引导仅用合成图标。每步可进入实际功能，也可跳过，不改变用户隐私设置。
    fn guide_panel(&mut self, c: &mut Canvas, s: &State, step: usize) {
        self.hits.clear();
        let shift = if s.folded { SIDEBAR_FOLD } else { 0 };
        let at = |x, y, w, h| rect(140 + shift / 2 + x, 93 + y, w, h);
        let hot = self.hot;
        let (title, desc, action, name, key) = match step {
            0 => (
                "从屏幕上沿开始",
                "拖一张图片或文件到杆上。按住 Ctrl 点选多件，再按 Ctrl+G 叠放。",
                Act::Go(Page::Rack),
                "展开挂架",
                0,
            ),
            1 => ("写下下一步", "单击便签继续编辑。长文可拖动窗口边角，按 Ctrl+Enter 挂上。", Act::Note, "写便签", 24),
            2 => (
                "给截图加一条线索",
                "右键截图添加附注。打开常用搜索，可筛选未处理的截图。",
                Act::Go(Page::Search),
                "打开搜索",
                19,
            ),
            _ => (
                "让挂架适合你",
                "在主题管理里搭配挂饰和夹子。隐私设置可控制预览和演示保护。",
                Act::Go(Page::Themes),
                "选择主题",
                12,
            ),
        };
        c.rounded(rect(9 + shift, 9, 812 - shift, 549), 12, 0x8c14233a);
        c.card(at(0, 0, 550, 382));
        c.text("快速上手", at(28, 16, 135, 28), 14, BLUE, true, false);
        c.literal(&format!("0{}   /   04", step + 1), at(382, 16, 135, 28), 14, MUTED, true, true);
        let area = at(26, 53, 498, 122);
        self.sample_line(c, s, [97, 109, 115, 110][step], area);
        for i in 0..4 {
            let hit = at(26 + i as i32 * 40, 177, 39, 23);
            c.rounded(rect(hit.x + 2, hit.y + 9, 33, 4), 2, if i == step { BLUE } else { HAIR });
            self.hits.push((hit, Act::Tour(i)));
        }
        c.text(title, at(28, 205, 335, 34), 21, INK, true, false);
        let shortcut = s.hotkey(key);
        if s.shortcuts && shortcut.0 != 0 && step < 3 {
            c.literal(&key_label(shortcut.0, shortcut.1), at(365, 206, 156, 30), 13, MUTED, true, true)
        }
        c.text(desc, at(28, 242, 500, 50), 13, MUTED, false, false);
        c.fill(at(25, 300, 500, 1), HAIR);
        button(c, &mut self.hits, Act::DismissGuide, at(28, 322, 84, 36), "跳过", false, hot);
        if step > 0 {
            button(c, &mut self.hits, Act::Tour(step - 1), at(126, 322, 92, 36), "上一步", false, hot)
        }
        button(c, &mut self.hits, action, at(275, 322, 119, 36), name, false, hot);
        button(
            c,
            &mut self.hits,
            if step == 3 { Act::DismissGuide } else { Act::Tour(step + 1) },
            at(404, 322, 116, 36),
            if step == 3 { "完成" } else { "下一步" },
            true,
            hot,
        )
    }

    fn studio_dialog(&mut self, c: &mut Canvas, s: &State) {
        self.hits.clear();
        let p = self.studio.as_ref().unwrap();
        let kit = &p.kit;
        let shift = if s.folded { SIDEBAR_FOLD } else { 0 };
        let at = |x, y, w, h| rect(100 + shift / 2 + x, 32 + y, w, h);
        let m = MATERIALS[p.theme];
        c.rounded(rect(9 + shift, 9, 812 - shift, 549), 12, 0x87182442);
        c.card(at(0, 0, 630, 500));
        c.style(if p.ink == 0 { m.ink } else { p.ink }, 100);
        c.text("自由搭配", at(23, 13, 160, 33), 20, INK, true, false);
        c.text("仅预览 · 确认后应用", at(333, 16, 272, 26), 12, MUTED, false, true);
        let dest = at(23, 58, 584, 121);
        let dark = c.dark;
        c.dark = false;
        c.style(0, 100);
        c.rounded(dest, 12, if dark { mix(0xff192337, m.cord, 22) } else { mix(WHITE, m.cord, 12) });
        let line = LineEdit {
            color: 0xff000000 | p.line[0] as u32,
            width: p.line[1],
            curve: p.line[2],
            clip: p.line[3] as usize,
            braid: p.braid,
        };
        let bounds = dest.inset(8);
        material(c, bounds, p.theme, 0, None, true, (s, Some(line), false));
        let ornament = kit.charm.unwrap_or(if !kit.png.is_empty() && p.theme <= SPRING { 97 } else { p.theme });
        let center = |x| {
            bounds.y + (height(p.theme, 0, x as f32 / bounds.w as f32, 0.5, 0., (s.rod_gap, line.curve)) * 0.35) as i32
        };
        if ornament > SPRING {
            let decor = Decoration {
                id: ornament,
                sheet: self.charms.as_ref(),
                custom: self.custom_charm.as_ref().map(|v| &v.1),
                scale: kit.size.min(126),
                density: kit.density,
                phase: 0.,
            };
            for (edge, dir) in [(bounds.x, 1), (bounds.x + bounds.w, -1)] {
                charm_row(c, decor, (edge, bounds.w / 2 - 69, dir), |x| center(x - bounds.x), 0.);
            }
        } else if ornament == SPRING {
            // 两端各放一盏灯，中央留给照片。改成别的挂饰时不要再叠画原灯笼。
            for dx in [bounds.w / 5, bounds.w * 4 / 5] {
                spring_lantern(c, bounds.x + dx, center(dx), (kit.size as f32 / 120.).min(0.92), true, 0.);
            }
        } else if matches!(ornament, 12 | 13 | 15) {
            ornaments(c, ornament, bounds, None, |u| center((u * bounds.w as f32) as i32))
        }
        let x = bounds.x + bounds.w / 2;
        let y = center(bounds.w / 2);
        c.rounded(rect(x - 50, y + 13, 102, 64), 9, 0x2c172848);
        c.rounded(rect(x - 51, y + 10, 102, 64), 9, WHITE);
        c.rounded(rect(x - 46, y + 15, 92, 54), 6, mix(WHITE, m.cord, 22));
        c.stroke(&[(x - 41, y + 62), (x - 17, y + 33), (x + 1, y + 52), (x + 17, y + 38), (x + 40, y + 62)], 4., m.ink);
        c.rounded(rect(x + 14, y + 21, 12, 12), 6, m.trim);
        clip(c, kit.peg.unwrap_or_else(|| if p.theme == 11 { line.peg() } else { p.theme }), 1, x, y, false, None);
        c.dark = dark;
        c.style(if p.ink == 0 { m.ink } else { p.ink }, 100);
        let dock =
            |index: Option<usize>| index.map_or("跟随材质", |id| ["原色", "亚麻", "青瓷", "彩色", "石墨"][id]);
        let auto = |index: Option<usize>| index.map_or("跟随材质", |id| MATERIALS[id].name);
        let value =
            if p.ink == 0 { crate::lang::label("跟随材质").into_owned() } else { format!("#{:06X}", p.ink) };
        let size = format!("{}%", kit.size);
        let density = format!("{}%", kit.density);
        for (i, (label, value)) in [
            ("绳线", m.name),
            ("挂饰", if kit.png.is_empty() { auto(kit.charm) } else { "自选 PNG" }),
            ("夹子", auto(kit.peg)),
            ("篮子", dock(kit.basket)),
            ("信封", dock(kit.envelope)),
            ("工具箱", auto(kit.tools)),
            ("纹理", ["跟随材质", "简洁", "星点", "细格", "叶影"][kit.pattern]),
            ("配色", value.as_str()),
            ("大小", size.as_str()),
            ("密度", density.as_str()),
        ]
        .into_iter()
        .enumerate()
        {
            let action = Act::Studio(i + 1);
            let r = at(23 + (i as i32 % 2) * 297, 193 + (i as i32 / 2) * 45, 287, 38);
            let hot = self.hot == action;
            c.rounded(r, 8, if hot { BLUE } else { HAIR });
            c.rounded(r.inset(1), 7, if hot { PALE } else { WHITE });
            c.text(label, rect(r.x + 13, r.y, 92, r.h), 13, MUTED, false, false);
            c.text(value, rect(r.x + 104, r.y, 150, r.h), 13, INK, true, false);
            c.text("›", rect(r.x + r.w - 29, r.y, 21, r.h), 16, MUTED, true, true);
            self.hits.push((r, action));
        }
        c.fill(at(23, 426, 584, 1), HAIR);
        for (id, x, w, title) in [
            (14, 23, 84, "导入…"),
            (12, 113, 84, "导出…"),
            (11, 204, 91, "重置搭配"),
            (0, 398, 92, "取消"),
            (13, 498, 109, "应用主题"),
        ] {
            button(c, &mut self.hits, Act::Studio(id), at(x, 444, w, 36), title, id == 13, self.hot);
        }
        c.style(s.panel_ink(s.theme), s.font_scale)
    }

    /// 总览保留当前材质的入口，系列页只为可见卡片生成命中框。
    fn theme_gallery(&mut self, c: &mut Canvas, s: &State) {
        let hot = self.hot;
        let en = crate::lang::english();
        let active = if c.dark { 0xff92ceff } else { BLUE };
        let ink = if c.dark { 0xffeef3fb } else { INK };
        let shown = self.shown_theme(s);
        let overview = self.series == ALL_SERIES;
        let (current, selected_page) = theme_location(s.theme);
        button(
            c,
            &mut self.hits,
            Act::MinimalRack,
            rect(336, 28, 88, 35),
            if s.minimal_rack { "✓ 极简" } else { "极简模式" },
            s.minimal_rack,
            hot,
        );
        button(c, &mut self.hits, Act::LineStyle, rect(431, 28, 103, 35), "自定义绳线…", false, hot);
        button(c, &mut self.hits, Act::Animation, rect(540, 28, 88, 35), "动画设置…", false, hot);
        button(c, &mut self.hits, Act::ThemeOptions, rect(634, 28, 114, 35), "主题管理…", true, hot);
        let link = if overview { rect(505, 174, 137, 33) } else { rect(657, 93, 136, 36) };
        if hot == Act::ThemeLink {
            c.rounded(link, 9, PALE);
        }
        c.text("设置联动", rect(link.x, link.y, 91, link.h), if en { 12 } else { 14 }, ink, true, true);
        toggle(c, link.x + 94, link.y + link.h / 2, s.linked());
        self.hits.push((link, Act::ThemeLink));

        if overview {
            let jump = Act::CurrentTheme;
            let featured = rect(204, 94, 290, 73);
            let m = MATERIALS[s.theme];
            let paper = if c.dark { mix(0xff172334, m.ink, 40) } else { mix(WHITE, m.cord, 10) };
            c.rounded(featured, 11, if hot == jump { active } else { paper });
            c.rounded(featured.inset(2), 9, paper);
            let status = if s.schedule.holiday {
                "节日自动换装"
            } else if s.follow_seasons {
                "已应用 · 跟随四季"
            } else {
                ["已应用", "每日轮换", "收藏轮换", "日夜切换"][s.schedule.mode]
            };
            c.text(status, rect(216, 101, 150, 21), 12, active, true, false);
            c.text(m.name, rect(215, 121, 141, 34), if en { 13 } else { 16 }, ink, true, false);
            self.sample_line(c, s, s.theme, rect(354, 100, 130, 61));
            self.hits.push((featured, jump));

            // 四季入口不挤占旧系列的位置，挂点和样卡均沿用原来的四列布局。
            let seasons = Act::Series(SEASON_SERIES, 0);
            let tile = rect(504, 94, 290, 73);
            let focus = current == SEASON_SERIES;
            c.rounded(tile, 11, if focus || hot == seasons { active } else { HAIR });
            c.rounded(
                tile.inset(if focus || hot == seasons { 2 } else { 1 }),
                10,
                if c.dark { 0xff24384a } else { 0xfffff6e6 },
            );
            c.text(SERIES[SEASON_SERIES].0, rect(517, 101, 100, 30), 16, INK, true, false);
            c.text(
                if s.follow_seasons { "自动换季中" } else { "四季可选" },
                rect(517, 131, 102, 24),
                12,
                MUTED,
                false,
                false,
            );
            c.stroke(&[(614, 106), (655, 113), (698, 115), (744, 112), (783, 106)], 1.7, 0xffc78c4b);
            for (i, id) in SEASONS.into_iter().enumerate() {
                let x = 636 + i as i32 * 42;
                let y = if i == 0 || i == 3 { 110 } else { 114 };
                pendant(c, self.charms.as_ref(), id, 0, (x, y), 37, 0);
            }
            self.hits.push((tile, seasons));
            c.text("系列精选", rect(205, 174, 115, 33), 16, INK, true, false);
            if !s.minimal_rack {
                button(c, &mut self.hits, Act::Studio(15), rect(344, 175, 134, 30), "自由搭配", false, hot);
            }
            if s.minimal_rack {
                c.text("已隐藏挂饰", rect(328, 174, 172, 33), 12, MUTED, false, true);
            }
            let link = rect(648, 175, 146, 31);
            let basics = Act::Series(0, 0);
            if hot == basics {
                c.rounded(link, 8, PALE);
            }
            c.text("基础材质  16  ›", link, 13, active, true, true);
            self.hits.push((link, basics));
            for (slot, (group, &(name, ids))) in
                SERIES.iter().enumerate().skip(1).filter(|(i, _)| *i != SEASON_SERIES).enumerate()
            {
                let r = rect(204 + (slot % 4) as i32 * 150, 212 + (slot / 4) as i32 * 84, 140, 78);
                let focus = current == group;
                let act = Act::Series(group, if focus { selected_page } else { 0 });
                let over = hot == act;
                c.rounded(r, 11, if over || focus { active } else { HAIR });
                c.rounded(r.inset(if over || focus { 2 } else { 1 }), 10, if over { PALE } else { WHITE });
                // 封面优先用当前选择，其余展示该系列有辨识度的代表款。
                let cover = match group {
                    2 => 2,
                    3 => 10,
                    4 | 9 | 10 | 12 => 1,
                    5 => 3,
                    _ => 0,
                };
                let id = if focus { s.theme } else { ids[if group >= 14 { 0 } else { cover }] };
                self.sample_line(c, s, id, rect(r.x + 5, r.y + 4, 130, 44));
                c.text(
                    name,
                    rect(r.x + 9, r.y + 47, 100, 30),
                    if en && s.font_scale > 105 {
                        11
                    } else if en {
                        12
                    } else {
                        14
                    },
                    if focus { active } else { INK },
                    true,
                    false,
                );
                let count = rect(r.x + 104, r.y + 52, 27, 20);
                c.rounded(count, 7, if focus { BLUE } else { 0xfff0f4f8 });
                c.text(&ids.len().to_string(), count, 12, if focus { WHITE } else { MUTED }, true, true);
                self.hits.push((r, act));
            }
            return;
        }
        let (name, ids) = SERIES[self.series];
        let back = Act::Series(ALL_SERIES, 0);
        let previous = rect(204, 94, 110, 33);
        c.rounded(previous, 8, if hot == back { PALE } else { 0xfff0f4f8 });
        c.stroke(&[(220, 105), (215, 110), (220, 115)], 1.8, active);
        c.text("全部系列", previous.shifted(7, 0), 13, active, true, true);
        self.hits.push((previous, back));
        // 节气标签以右侧分季按钮的真实起点为边界，中文最大字号仍可完整显示五个字。
        let title_end = if self.series == SEASON_SERIES {
            464
        } else if self.series != SOLAR_TERMS {
            link.x
        } else if en {
            431
        } else {
            456
        };
        c.text(name, rect(324, 91, title_end - 324, 38), if en { 15 } else { 17 }, INK, true, false);
        let per_page = if self.series == SOLAR_TERMS { PAGE_SIZE } else { ids.len() };
        if ids.len() > per_page {
            for (page, title) in ["春夏", "秋冬"].into_iter().enumerate() {
                let a = Act::Series(self.series, page);
                let r = if en {
                    if page == 0 {
                        rect(431, 94, 126, 33)
                    } else {
                        rect(562, 94, 93, 33)
                    }
                } else {
                    rect(456 + page as i32 * 92, 94, 87, 33)
                };
                c.rounded(
                    r,
                    8,
                    if page == self.index {
                        BLUE
                    } else if hot == a {
                        PALE
                    } else {
                        0xfff0f4f8
                    },
                );
                let px = if en && s.font_scale > 105 {
                    10
                } else if en {
                    11
                } else {
                    13
                };
                c.text(title, r, px, if page == self.index { WHITE } else { INK }, true, true);
                self.hits.push((r, a));
            }
        }
        if self.series == SEASON_SERIES {
            let r = rect(464, 93, 181, 36);
            if hot == Act::FollowSeasons {
                c.rounded(r, 8, PALE);
            }
            c.text("跟随四季", rect(r.x, r.y, 132, 36), 13, INK, true, true);
            toggle(c, r.x + 136, r.y + 18, s.follow_seasons);
            self.hits.push((r, Act::FollowSeasons));
        }
        let hint = if s.minimal_rack {
            "极简模式已隐藏挂饰"
        } else if self.series == SEASON_SERIES {
            "按本机月份，3、6、9、12 月换季"
        } else {
            "悬停预览，点击应用"
        };
        c.text(hint, rect(205, 132, 340, 26), 13, MUTED, false, false);
        let status = if shown == s.theme { "已应用" } else { "预览中" };
        let value = format!("{}  ·  {}", crate::lang::label(status), crate::lang::label(MATERIALS[shown].name));
        c.literal(&value, rect(548, 132, 245, 26), 12, active, true, true);
        let arcade = ids.first() == Some(&PIXEL_TRAIL);
        let big = ids.len() == 4 || ids.len() == 6 || arcade;
        // 四款系列保留大图，生肖和节气按四列等宽展示。
        let (cols, dx, dy) = if arcade {
            (2, 300, 130)
        } else if ids.len() == 6 {
            (2, 300, 129)
        } else if big {
            (2, 300, 194)
        } else if self.series == 0 {
            (4, 150, 96)
        } else {
            (4, 150, 128)
        };
        for (slot, &i) in ids.iter().skip(self.index * per_page).take(per_page).enumerate() {
            let slot = slot as i32;
            let r = if arcade && slot == 0 {
                rect(204, 165, 590, 119)
            } else if arcade {
                rect(204 + (slot - 1) % 2 * dx, 293 + (slot - 1) / 2 * dy, dx - 10, dy - 9)
            } else {
                rect(204 + slot % cols * dx, 165 + slot / cols * dy, dx - 10, dy - 9)
            };
            let a = Act::Theme(i);
            let selected = s.theme == i;
            let over = a == hot;
            c.rounded(r, 11, if selected || over { active } else { HAIR });
            c.rounded(r.inset(if selected || over { 2 } else { 1 }), 10, if selected { PALE } else { WHITE });
            let caption = if arcade || ids.len() == 6 {
                34
            } else if big {
                51
            } else {
                31
            };
            let area = rect(r.x + 5, r.y + 5, r.w - 10, r.h - caption - 6);
            self.sample_line(c, s, i, area);
            if s.star_themes.contains(&i) {
                let place = rect(area.x + area.w - 23, area.y + 3, 20, 20);
                c.rounded(place, 9, 0xff59340b);
                c.literal("★", place, 13, 0xffffdd76, true, true);
            }
            let m = MATERIALS[i];
            let cy = area.y + area.h + caption / 2;
            c.text(
                m.name,
                rect(
                    r.x + if big { 16 } else { 9 },
                    cy - 14,
                    if big {
                        156
                    } else if selected {
                        105
                    } else {
                        124
                    },
                    28,
                ),
                if en && big {
                    14
                } else if big {
                    17
                } else if en || s.font_scale > 105 {
                    12
                } else {
                    13
                },
                if selected { active } else { INK },
                true,
                false,
            );
            if big {
                for (k, color) in [m.ink, m.cord, m.trim].into_iter().enumerate() {
                    c.rounded(rect(r.x + r.w - 112 + k as i32 * 21, cy - 7, 14, 14), 7, color);
                }
            }
            if selected {
                let x = r.x + r.w - 19;
                c.rounded(rect(x - 9, cy - 9, 18, 18), 9, BLUE);
                c.stroke(&[(x - 4, cy), (x - 1, cy + 3), (x + 4, cy - 3)], 1.8, 0xfffefeff);
            } else if over {
                c.rounded(rect(r.x + 12, r.y + r.h - 4, 23, 2), 1, active);
            }
            self.hits.push((r, a))
        }
    }

    fn line_dialog(&mut self, c: &mut Canvas, s: &State, trial: LineEdit) {
        self.hits.clear();
        let shift = if s.folded { SIDEBAR_FOLD } else { 0 };
        let at = |x, y, w, h| rect(111 + shift / 2 + x, 38 + y, w, h);
        c.rounded(rect(9 + shift, 9, 812 - shift, 549), 12, 0x7621354c);
        c.card(at(0, 0, 608, 490));
        c.text("自定义绳线", at(26, 12, 246, 38), 21, INK, true, false);
        c.text("实时预览  ·  应用到全部挂杆", at(349, 16, 234, 30), 13, MUTED, false, true);
        let dark = c.dark;
        c.dark = false;
        c.rounded(at(24, 56, 560, 109), 12, if dark { 0xff283950 } else { 0xffedf3f8 });
        let r = at(34, 74, 540, 80);
        material(c, r, 11, 0, None, true, (s, Some(trial), false));
        for (i, u) in [151, 222, 293, 364].into_iter().enumerate() {
            let x = r.x + u;
            let y =
                r.y + (0.35 * height(11, 0, u as f32 / r.w as f32, 0.5, 0., (s.rod_gap, trial.curve))).round() as i32;
            let pic = rect(x - 28, y + 8, 56, 40);
            c.rounded(pic.shifted(1, 3), 6, 0x40445c74);
            c.rounded(pic, 6, WHITE);
            c.rounded(pic.inset(3), 4, [0xffaacde7, 0xffffe3ae, 0xffb7e5db, 0xffd5cdf6][i]);
            if i % 2 == 0 {
                c.stroke(
                    &[(x - 19, y + 38), (x - 9, y + 26), (x + 1, y + 33), (x + 10, y + 24), (x + 20, y + 38)],
                    2.,
                    WHITE,
                );
                c.rounded(rect(x - 17, y + 16, 6, 6), 3, WHITE)
            } else {
                for j in 0..3 {
                    c.rounded(rect(x - 16, y + 20 + 7 * j, 35 - j * 5, 3), 1, 0xadffffff)
                }
            }
            clip(c, trial.peg(), i, x, y, true, None);
        }
        c.dark = dark;
        let hot = self.hot;
        c.text("绳线颜色", at(27, 179, 94, 42), 14, INK, true, false);
        for (i, &col) in LINE_COLORS.iter().enumerate() {
            let slot = at(130 + i as i32 * 42, 179, 37, 40);
            let action = Act::LineChoice(i);
            if hot == action || trial.color == col {
                c.rounded(slot, 9, PALE)
            }
            c.dark = false;
            c.rounded(slot.inset(5), 13, col);
            if col == trial.color {
                let (x, y) = (slot.x + 18, slot.y + 20);
                c.stroke(&[(x - 6, y), (x - 1, y + 5), (x + 7, y - 5)], 2.4, WHITE)
            }
            c.dark = dark;
            self.hits.push((slot, action))
        }
        button(
            c,
            &mut self.hits,
            Act::LineChoice(8),
            at(480, 181, 102, 36),
            &format!("#{:06X}", trial.color & 0xffffff),
            false,
            hot,
        );
        for (row, (label, choices, current)) in
            [("线径", LINE_WIDTHS, trial.width), ("弧度", LINE_CURVES, trial.curve)].into_iter().enumerate()
        {
            let y = 232 + row as i32 * 50;
            c.text(label, at(27, y, 91, 36), 14, INK, true, false);
            for (i, n) in choices.into_iter().enumerate() {
                let title = if row == 0 {
                    format!("{n} px")
                } else {
                    ["上拱", "微拱", "平直", "微垂", "下垂"][i].to_owned()
                };
                button(
                    c,
                    &mut self.hits,
                    Act::LineChoice((row + 1) * 10 + i),
                    at(130 + i as i32 * 69, y, 63, 36),
                    &title,
                    n == current,
                    hot,
                )
            }
            button(
                c,
                &mut self.hits,
                Act::LineChoice((row + 1) * 10 + 5),
                at(480, y, 102, 36),
                &format!("精调 {current}"),
                false,
                hot,
            )
        }
        c.text("夹子", at(27, 332, 91, 36), 14, INK, true, false);
        for (i, label) in ["青瓷", "原木", "柔彩", "石墨"].iter().enumerate() {
            button(
                c,
                &mut self.hits,
                Act::LineChoice(30 + i),
                at(130 + i as i32 * 114, 332, 108, 36),
                label,
                i == trial.clip,
                hot,
            )
        }
        c.text("纹理", at(27, 382, 91, 36), 14, INK, true, false);
        for (i, label) in ["编织", "光面"].iter().enumerate() {
            button(
                c,
                &mut self.hits,
                Act::LineChoice(40 + i),
                at(130 + i as i32 * 114, 382, 108, 36),
                label,
                trial.braid == (i == 0),
                hot,
            )
        }
        if s.minimal_rack {
            c.text("应用后退出极简模式", at(366, 382, 214, 36), 12, MUTED, false, true)
        }
        c.fill(at(24, 432, 560, 1), HAIR);
        for (n, x, name) in [(50, 24, "恢复默认"), (51, 362, "取消"), (52, 476, "应用绳线")] {
            button(c, &mut self.hits, Act::LineChoice(n), at(x, 444, 106, 34), name, n == 52, hot);
        }
    }
    /// 面板内预览使用正在试选的配色与字体，保存前不修改常用偏好。
    fn visual_dialog(&mut self, c: &mut Canvas, s: &State, trial: (u32, i32, bool, bool)) {
        self.hits.clear();
        let shift = if s.folded { SIDEBAR_FOLD } else { 0 };
        let at = |x, y, w, h| rect(142 + shift / 2 + x, 75 + y, w, h);
        c.rounded(rect(9 + shift, 9, 812 - shift, 549), 12, 0x5821354c);
        c.card(at(0, 0, 546, 416));
        c.text("配色、字号与密度", at(26, 13, 434, 41), 20, INK, true, false);
        c.text("主面板与工具箱共用，截图和贴图保持原样", at(27, 53, 485, 26), 13, MUTED, false, false);
        let hot = self.hot;
        let (color, font, compact, linked) = trial;
        let link = at(346, 14, 172, 36);
        if hot == Act::VisualChoice(6) {
            c.rounded(link, 9, PALE);
        }
        c.text("跟随挂架", at(349, 14, 119, 36), 13, INK, true, true);
        toggle(c, link.x + 129, link.y + 18, linked);
        self.hits.push((link, Act::VisualChoice(6)));
        c.text("强调色", at(28, 86, 88, 52), 14, INK, true, false);
        for (i, &(name, ink)) in ACCENTS.iter().enumerate() {
            let a = Act::VisualChoice(i);
            let selected = !linked && ink == color;
            let b = at(116 + i as i32 * 68, 84, 64, 72);
            if selected || hot == a {
                c.rounded(b, 9, if selected { PALE } else { 0xfff0f4f8 })
            }
            let (x, y) = (b.x + 32, b.y + 23);
            c.rounded(rect(x - 14, y - 14, 28, 28), 14, if i == 0 { 0xff1667bf } else { ink | 0xff000000 });
            if selected {
                c.stroke(&[(x - 6, y), (x - 2, y + 5), (x + 7, y - 5)], 2.3, 0xfffefefe)
            }
            c.text(name, rect(b.x, b.y + 40, b.w, 26), 12, if selected { BLUE } else { MUTED }, selected, true);
            self.hits.push((b, a));
        }
        c.text("文字大小", at(28, 170, 88, 38), 14, INK, true, false);
        for (i, v) in FONT_SCALES.iter().enumerate() {
            button(
                c,
                &mut self.hits,
                Act::VisualChoice(10 + i),
                at(116 + i as i32 * 82, 170, 75, 36),
                &format!("{v}%"),
                *v == font,
                hot,
            )
        }
        c.text("显示密度", at(28, 221, 88, 38), 14, INK, true, false);
        for (i, name) in ["舒适", "紧凑"].iter().enumerate() {
            button(
                c,
                &mut self.hits,
                Act::VisualChoice(20 + i),
                at(116 + i as i32 * 125, 221, 118, 36),
                name,
                compact == (i == 1),
                hot,
            )
        }
        c.style(if linked { s.theme_ink(s.theme) } else { color }, font);
        c.rounded(at(26, 275, 495, 73), 11, 0xfff2f6fb);
        let y = if compact { 284 } else { 278 };
        c.text("预览效果", at(42, y, 220, 35), 15, INK, true, false);
        c.text("今天的截图与文字", at(42, y + if compact { 25 } else { 32 }, 280, 29), 13, MUTED, false, false);
        c.rounded(at(399, 294, 105, 35), 9, BLUE);
        c.text("打开", at(399, 294, 105, 35), 14, WHITE, true, true);
        c.style(s.panel_ink(s.theme), s.font_scale);
        button(c, &mut self.hits, Act::VisualChoice(30), at(26, 363, 116, 36), "恢复默认", false, hot);
        button(c, &mut self.hits, Act::VisualChoice(31), at(307, 363, 100, 36), "取消", false, hot);
        button(c, &mut self.hits, Act::VisualChoice(32), at(418, 363, 102, 36), "应用", true, hot);
    }
    /// 信封、篮子和设置使用同一张规则卡，编辑时不让鼠标命中下层删除或挂载操作。
    fn retention_dialog(&mut self, c: &mut Canvas, s: &State, images: bool, rule: Retention, count: usize) {
        let shift = if s.folded { SIDEBAR_FOLD } else { 0 };
        self.hits.clear();
        let en = crate::lang::english();
        let (left, top) = (130 + shift / 2, 62);
        let at = |x, y, w, h| rect(left + x, top + y, w, h);
        c.rounded(rect(9 + shift, 9, 812 - shift, 549), 12, 0x56233955);
        c.card(at(0, 0, 570, 444));
        let total = if images { s.images.len() } else { s.texts.len() };
        let title = if images { "图片篮子 · 保留规则" } else { "文字信封 · 保留规则" };
        c.text(title, at(26, 13, 420, 40), 19, INK, true, false);
        let close = at(512, 15, 36, 33);
        let hot = self.hot;
        if hot == Act::CancelRetention {
            c.rounded(close, 8, PALE);
        }
        c.text("×", close, 20, MUTED, false, true);
        self.hits.push((close, Act::CancelRetention));
        let source = if images {
            "包含手动图片、系统截图和本机截图，按加入时间计算。"
        } else {
            "按最近收集时间计算，重复收集同一条文字会重新计时。"
        };
        c.text(source, at(26, 52, 522, 24), 13, MUTED, false, false);
        c.fill(at(26, 89, 518, 1), HAIR);
        c.text("保留最近", at(26, 100, 140, 28), 14, INK, true, false);
        let days = [0, 1, 3, 7, 30, 90, 180];
        for (i, n) in days.into_iter().chain([u32::MAX]).enumerate() {
            let custom = n == u32::MAX;
            let selected = if custom { !days.contains(&rule.days) } else { rule.days == n };
            let label = match n {
                0 => crate::lang::label("关闭").into_owned(),
                u32::MAX if !selected => if en { "Custom" } else { "自定义" }.to_owned(),
                _ => format!("{}{}", if custom { rule.days } else { n }, if en { "d" } else { " 天" }),
            };
            button(
                c,
                &mut self.hits,
                Act::KeepDays(n),
                at(26 + i as i32 * 62, 134, if custom { 84 } else { 56 }, 34),
                &label,
                selected,
                hot,
            );
        }
        c.text("何时清理", at(26, 183, 136, 28), 14, INK, true, false);
        c.text("按各自总数判断，仅移除超过保留期的记录。", at(132, 183, 414, 28), 12, MUTED, false, false);
        let limits = [0, 100, 500, 1000];
        for (i, n) in limits.into_iter().chain([usize::MAX]).enumerate() {
            let custom = n == usize::MAX;
            let selected = if custom { !limits.contains(&rule.threshold) } else { rule.threshold == n };
            let label = match n {
                0 => if en { "By age" } else { "只按天数" }.to_owned(),
                usize::MAX if !selected => if en { "Custom" } else { "自定义" }.to_owned(),
                _ => {
                    let value = if custom { rule.threshold } else { n };
                    if en {
                        format!("Over {value}")
                    } else {
                        format!("超过 {value}")
                    }
                }
            };
            let slot = at(26 + i as i32 * 99, 217, if custom { 122 } else { 92 }, 34);
            if rule.days == 0 {
                c.rounded(slot, 8, 0xfff2f6fb);
                c.text(&label, slot, 13, MUTED, false, true);
            } else {
                button(c, &mut self.hits, Act::KeepCount(n), slot, &label, selected, hot);
            }
        }
        c.rounded(at(26, 271, 518, 69), 10, PALE);
        let status = if en {
            format!("{total} records    ·    {count} eligible for cleanup")
        } else {
            format!(
                "当前共 {total} {}    ·    按此规则预计清理 {count} {}",
                if images { "张" } else { "条" },
                if images { "张" } else { "条" }
            )
        };
        c.literal(&status, at(40, 278, 490, 24), 14, INK, true, false);
        let detail = if rule.days == 0 {
            "自动清理已关闭，所有记录都会保留。"
        } else if total <= rule.threshold {
            "尚未超过数量门槛，当前不会清理。"
        } else if !images {
            "窗口收起后定期清理过期文字，可从最近移除中找回。"
        } else {
            "保存后在窗口收起时定期检查，原始图片文件不会删除。"
        };
        c.text(detail, at(40, 305, 490, 24), 12, MUTED, false, false);
        c.text("保留收藏、附注图片、已挂载、置顶和固定贴图。", at(26, 346, 518, 25), 12, MUTED, false, false);
        c.fill(at(26, 381, 518, 1), HAIR);
        button(c, &mut self.hits, Act::CancelRetention, at(329, 394, 92, 34), "取消", false, hot);
        button(c, &mut self.hits, Act::SaveRetention, at(430, 394, 114, 34), "保存规则", true, hot);
    }
    /// 主题总览使用整张图集，其他面板仅在联动挂饰可见时解码。
    pub fn panel(&mut self, c: &mut Canvas, s: &State, undo: bool, progress: Option<(usize, usize)>) -> io::Result<()> {
        let id = self.shown_theme(s);
        c.style(s.panel_ink(id), s.font_scale);
        if self.quick_find {
            self.draw_panel(c, s, undo, progress);
            return Ok(());
        }
        if self.charms.is_none() && (self.page == Page::Themes || self.tour.is_some() || s.linked() && id > SPRING) {
            self.charms = Some(charm_sheet()?);
        }
        let shift = if s.folded { SIDEBAR_FOLD } else { 0 };
        // 绘图变换、命中和原生输入框共用折叠偏移。右侧沿用同一份布局。
        c.shift_x(-shift);
        self.draw_panel(c, s, undo, progress);
        if let Some(step) = self.tour {
            self.guide_panel(c, s, step);
        }
        if self.studio.is_some() {
            self.cache_custom(s)?;
            self.studio_dialog(c, s);
        }
        if let Some(trial) = self.line_edit {
            self.line_dialog(c, s, trial)
        }
        if let Some(trial) = self.visual_edit {
            self.visual_dialog(c, s, trial)
        }
        if let Some((images, rule, count)) = self.retention_edit {
            self.retention_dialog(c, s, images, rule, count);
        }
        if shift > 0 {
            for (area, _) in &mut self.hits {
                area.x -= shift;
            }
        }
        c.scale(self.scale);
        if self.retention_edit.is_some()
            || self.visual_edit.is_some()
            || self.line_edit.is_some()
            || self.studio.is_some()
            || self.tour.is_some()
        {
            return Ok(());
        }
        let corner = rect(795 - shift, 531, 23, 23);
        for i in 0..3 {
            for j in 0..3 - i {
                c.rounded(
                    rect(811 - shift - i * 4, 547 - j * 4, 2, 2),
                    1,
                    if self.hot == Act::ResizePanel { BLUE } else { MUTED },
                )
            }
        }
        self.hits.push((corner, Act::ResizePanel));
        Ok(())
    }
    fn draw_panel(&mut self, c: &mut Canvas, s: &State, undo: bool, progress: Option<(usize, usize)>) {
        self.hits.clear();
        c.clear(0);
        if self.quick_find {
            if let Some(panel) = self.launcher.take() {
                panel.draw(c, s, self);
                self.launcher = Some(panel);
                return;
            }
            c.card(rect(8, 8, 528, 346));
            button(
                c,
                &mut self.hits,
                Act::Query,
                rect(18, 16, 470, 36),
                if self.searching {
                    ""
                } else if self.query.is_empty() {
                    "搜索文字、图片、文件…"
                } else {
                    &self.query
                },
                false,
                self.hot,
            );
            button(c, &mut self.hits, Act::Close, rect(495, 16, 32, 36), "×", false, self.hot);
            for i in self.index * 6..((self.index + 1) * 6).min(self.list.len()) {
                let it = &self.list[i];
                let r = rect(19, 60 + (i % 6) as i32 * 41, 507, 38);
                let selected = if let Act::Entry(index) = self.hot { i == index } else { i == self.focus };
                c.rounded(r, 7, if selected { PALE } else { 0xfff6f9fc });
                let kind = match it {
                    Item::Note(_) => "文字",
                    Item::Image(_) => "图片",
                    Item::File(_) => "文件",
                    Item::Link(_) => "链接",
                };
                c.text(kind, rect(28, r.y, 51, 38), 13, BLUE, true, true);
                let title = it.label(s);
                c.literal(title.lines().next().unwrap_or(""), rect(90, r.y, 422, 38), 14, INK, false, false);
                self.hits.push((r, Act::Entry(i)));
            }
            if self.list.is_empty() {
                c.text("没有匹配的记录", rect(20, 141, 500, 60), 16, MUTED, false, true)
            }
            c.text(
                &format!("{} 项     ↑ ↓ 选择     Enter 使用     Esc 关闭", self.list.len()),
                rect(20, 312, 500, 28),
                12,
                MUTED,
                false,
                true,
            );
            return;
        }
        let shift = if s.folded { SIDEBAR_FOLD } else { 0 };
        let p = self.page;
        let hot = self.hot;
        let active = if c.dark { 0xff92ceff } else { BLUE };
        c.card(rect(9 + shift, 9, 812 - shift, 549));
        if s.glass {
            c.frost(rect(9 + shift, 9, 812 - shift, 549))
        }
        c.rounded(rect(10 + shift, 10, 167 - shift, 547), 12, 0xfff2f6fb);
        c.fill(rect(166, 10, 11, 547), 0xfff2f6fb);
        c.fill(rect(177, 11, 1, 545), 0xffe2eaf2);
        if s.glass {
            c.frost(rect(10 + shift, 10, 167 - shift, 547))
        }
        // 主面板使用与 README 相同的高清原稿，避免系统按小图标尺寸选帧。
        if self.logo.is_none() {
            self.logo = Canvas::memory(include_bytes!("../assets/ClothesRack.png"), 160).ok();
        }
        if let Some(icon) = &self.logo {
            if !s.folded {
                c.blit(icon, if crate::lang::english() { rect(19, 28, 34, 34) } else { rect(21, 26, 42, 42) });
            }
        }
        if !s.folded {
            if crate::lang::english() {
                c.text("ClothesRack", rect(55, 25, 87, 26), if s.font_scale > 105 { 11 } else { 13 }, INK, true, false);
                c.text(concat!("v", env!("CARGO_PKG_VERSION")), rect(55, 49, 82, 18), 11, MUTED, false, false)
            } else {
                c.text("晾衣架", rect(68, 24, 75, 29), 18, INK, true, false);
                c.text(concat!("v", env!("CARGO_PKG_VERSION")), rect(69, 51, 82, 18), 11, MUTED, false, false);
            }
        }
        let fold = rect(if s.folded { 129 } else { 137 }, 30, 32, 32);
        if hot == Act::Sidebar {
            c.rounded(fold, 7, PALE)
        }
        let x = fold.x + 7;
        c.outline(rect(x, 39, 17, 14), false, 1.45, MUTED);
        c.stroke(&[(x + 6, 39), (x + 6, 53)], 1.4, MUTED);
        let (u, v) = if s.folded { (x + 10, x + 13) } else { (x + 13, x + 10) };
        c.stroke(&[(u, 43), (v, 46), (u, 49)], 1.6, MUTED);
        self.hits.push((fold, Act::Sidebar));
        let linked = s.linked();
        let style_id = self.shown_theme(s);
        let m = MATERIALS[style_id];
        if linked && !s.folded {
            let pattern = if s.kit.pattern == 0 {
                match style_id {
                    92 | 94 | 97 | 108 | 118 => 4,
                    16..=31 | 70 | 72 | 95 | 96 | 110..=116 => 2,
                    100..=102 | 117 => 3,
                    _ => 1,
                }
            } else {
                s.kit.pattern
            };
            for j in 0..7 {
                let x = 23 + j * 22;
                let y = 421 + (j * 13) % 34;
                let color = tint(m.cord, 74);
                match pattern {
                    2 => {
                        c.stroke(&[(x - 3, y), (x + 3, y)], 1.2, color);
                        c.stroke(&[(x, y - 3), (x, y + 3)], 1.2, color);
                    }
                    3 => {
                        c.stroke(&[(x, 424), (x, 461)], 0.75, color);
                        c.stroke(&[(20, 424 + j * 6), (159, 424 + j * 6)], 0.65, color);
                    }
                    4 => {
                        c.stroke(&[(x - 4, y + 5), (x + 4, y - 3)], 4., color);
                        c.stroke(&[(x - 2, y + 6), (x + 9, y + 4)], 2., color);
                    }
                    _ => (),
                }
            }
            // 品牌图标不换色。用一段弧线和挂扣把侧栏与上方绳线连起来。
            let cord = if style_id == 11 { s.line_color } else { m.cord };
            c.stroke(&[(22, 76), (56, 81), (92, 83), (129, 81), (166, 76)], 2., tint(cord, 177));
            for (x, y) in [(55, 81), (129, 81)] {
                c.rounded(rect(x - 3, y - 3, 6, 6), 3, m.ink);
                c.rounded(rect(x - 2, y - 2, 4, 4), 2, m.trim);
            }
        } else {
            c.fill(rect(25 + shift, 83, 137 - shift, 1), HAIR);
        }
        let mut tip = "";

        for (i, (page, name)) in [
            (Page::Home, "快捷操作"),
            (Page::Images, "图片篮子"),
            (Page::Texts, "文字信封"),
            (Page::Search, "搜索全部"),
            (Page::Scenes, "工作场景"),
            (Page::Themes, "外观材质"),
            (Page::Tools, "工具箱"),
            (Page::Settings, "偏好设置"),
        ]
        .into_iter()
        .enumerate()
        {
            let r = rect(
                if s.folded { 125 } else { 21 },
                93 + i as i32 * if s.compact_panel { 37 } else { 42 },
                if s.folded { 44 } else { 145 },
                if s.compact_panel { 34 } else { 38 },
            );
            if p == Page::Pins && page == Page::Tools {
                c.text("贴图管理", rect(201, 29, 200, 38), 22, INK, true, false)
            }
            if p == page {
                c.text(name, rect(201, 29, 394, 38), 22, INK, true, false)
            }
            if page == p || hot == Act::Go(page) {
                c.rounded(
                    r,
                    9,
                    if page != p {
                        WHITE
                    } else if linked {
                        BLUE
                    } else {
                        0xffdbeafe
                    },
                );
                if page == p && !linked {
                    c.rounded(rect(r.x + 2, r.y + 9, 3, 20), 1, active)
                }
            }
            let color = if page != p {
                MUTED
            } else if linked {
                0xfffefefe
            } else {
                active
            };
            let x = r.x + 14;
            let y = r.y + 11;
            let line = |c: &mut Canvas, coords: &[(i32, i32)]| {
                let pts: Vec<_> = coords.iter().map(|(a, b)| (x + a, y + b)).collect();
                c.stroke(&pts, 1.6, color);
            };
            match page {
                Page::Home => {
                    for (u, v) in [(0, 0), (10, 0), (0, 10), (10, 10)] {
                        c.rounded(rect(x + u, y + v, 7, 7), 2, color);
                    }
                }
                Page::Images => {
                    c.outline(rect(x, y + 1, 17, 15), false, 1.6, color);
                    line(c, &[(1, 13), (6, 8), (9, 11), (12, 8), (17, 13)]);
                    c.rounded(rect(x + 10, y + 4, 3, 3), 1, color);
                }
                Page::Texts => {
                    c.outline(rect(x, y + 2, 17, 13), false, 1.6, color);
                    line(c, &[(0, 3), (8, 10), (17, 3)]);
                }
                Page::Search => {
                    c.outline(rect(x, y, 13, 13), true, 1.7, color);
                    line(c, &[(11, 11), (17, 17)]);
                }
                Page::Scenes => {
                    line(c, &[(0, 5), (8, 1), (17, 5), (8, 9), (0, 5)]);
                    line(c, &[(0, 9), (8, 13), (17, 9)]);
                    line(c, &[(0, 13), (8, 17), (17, 13)]);
                }
                Page::Tools => {
                    line(c, &[(5, 4), (5, 1), (12, 1), (12, 4)]);
                    c.outline(rect(x, y + 4, 17, 12), false, 1.5, color);
                    line(c, &[(0, 9), (17, 9)]);
                    c.rounded(rect(x + 7, y + 8, 4, 4), 1, color)
                }
                Page::Themes if linked && style_id >= SPRING => {
                    if style_id == SPRING {
                        spring_lantern(c, x + 8, y - 8, 0.43, false, 0.);
                    } else {
                        charm(c, self.charms.as_ref(), style_id - SPRING - 1, rect(x - 6, y - 6, 29, 29));
                    }
                }
                Page::Themes => {
                    c.outline(rect(x, y, 17, 17), true, 1.6, color);
                    c.rounded(rect(x + 3, y + 5, 5, 5), 2, color);
                    c.rounded(rect(x + 9, y + 3, 4, 4), 2, color);
                    c.rounded(rect(x + 10, y + 9, 4, 4), 2, color);
                }
                _ => {
                    for (v, u) in [(2, 4), (8, 12), (14, 6)] {
                        line(c, &[(0, v), (17, v)]);
                        c.rounded(rect(x + u - 2, y + v - 2, 5, 5), 2, color);
                    }
                }
            }
            if !s.folded {
                c.text(name, rect(r.x + 44, r.y, 101, r.h), 14, if page == p { color } else { INK }, page == p, false);
                if page == Page::Tools {
                    // 独立工具窗口使用外开箭头，整行仍是同一个点击目标。
                    let (x, y) = (r.x + r.w - 23, r.y + r.h / 2 - 5);
                    let ink = if hot == Act::Go(page) { BLUE } else { MUTED };
                    c.stroke(&[(x, y + 10), (x + 10, y)], 1.6, ink);
                    c.stroke(&[(x + 2, y), (x + 10, y), (x + 10, y + 8)], 1.6, ink);
                }
            } else if hot == Act::Go(page) {
                tip = name
            }
            self.hits.push((r, Act::Go(page)));
        }
        c.fill(rect(26 + shift, 434, 134 - shift, 1), HAIR);
        if !s.folded {
            c.text("当前场景", rect(28, 443, 123, 21), 11, MUTED, false, false);
            c.literal(
                if s.rack().name == "默认场景" && crate::lang::english() {
                    "Default scene"
                } else {
                    &s.rack().name
                },
                rect(28, 462, 126, 26),
                14,
                INK,
                true,
                false,
            );
            self.hits.push((rect(24, 439, 140, 51), Act::Go(Page::Scenes)));
        } else if let Some(icon) = &self.logo {
            c.blit(icon, rect(128, 445, 38, 38))
        }

        if s.folded {
            button(c, &mut self.hits, Act::Go(Page::Rack), rect(126, 496, 42, 40), "", true, hot);
            c.stroke(&[(134, 510), (146, 515), (160, 510)], 1.9, 0xfffefefe);
            c.outline(rect(141, 515, 11, 10), false, 1.6, 0xfffefefe);
            if hot == Act::Go(Page::Rack) {
                tip = "展开挂架"
            }
        } else {
            button(c, &mut self.hits, Act::Go(Page::Rack), rect(24, 497, 139, 39), "展开挂架", true, hot);
        }
        let close = rect(761, 29, 37, 34);
        if hot == Act::Close {
            c.rounded(close, 8, 0xffffefec)
        }
        let close_color = if hot == Act::Close { RED } else { MUTED };
        c.stroke(&[(775, 41), (785, 51)], 1.7, close_color);
        c.stroke(&[(775, 51), (785, 41)], 1.7, close_color);
        self.hits.push((close, Act::Close));
        if p == Page::Settings {
            let query = if self.searching {
                ""
            } else if self.query.is_empty() {
                "搜索设置    Ctrl+F"
            } else {
                self.query.as_str()
            };
            let fav = rect(307, 29, 34, 34);
            c.rounded(fav, 9, if hot == Act::FavoriteSettings { PALE } else { 0xfff2f6fb });
            c.literal(if s.setting_favorites.is_empty() { "☆" } else { "★" }, fav, 20, active, true, true);
            self.hits.push((fav, Act::FavoriteSettings));
            let search = rect(348, 27, 242, 38);
            let minimize = rect(722, 29, 36, 34);
            if hot == Act::Minimize {
                c.rounded(minimize, 8, PALE)
            }
            c.stroke(&[(734, 46), (746, 46)], 1.6, MUTED);
            self.hits.push((minimize, Act::Minimize));
            c.rounded(search, 10, if self.searching || hot == Act::Query { active } else { HAIR });
            c.rounded(search.inset(1), 9, if self.searching { 0xfffefefe } else { WHITE });
            c.outline(rect(362, 39, 12, 12), true, 1.6, MUTED);
            c.stroke(&[(372, 49), (377, 54)], 1.6, MUTED);
            if self.query.is_empty() && !self.searching {
                c.text("搜索设置", rect(386, 27, 140, 38), 14, MUTED, false, false);
                c.rounded(rect(522, 35, 57, 22), 6, 0xffecf1f7);
                c.text("Ctrl+F", rect(522, 34, 57, 23), 12, MUTED, false, true)
            } else {
                c.literal(query, rect(386, 27, 164, 38), 14, INK, false, false)
            }
            self.hits.push((search, Act::Query));
            if !self.query.is_empty() {
                let a = Act::Preferences(self.preferences);
                c.text("×", rect(556, 27, 33, 38), 16, MUTED, false, true);
                self.hits.push((rect(556, 27, 33, 38), a));
            }
            let key = rect(599, 27, 112, 38);
            c.rounded(key, 10, if hot == Act::CaptureKey { PALE } else { 0xfff2f6fb });
            c.outline(rect(613, 40, 18, 12), false, 1.4, active);
            for x in [616, 620, 624, 628] {
                c.fill(rect(x, 43, 2, 2), active);
            }
            c.fill(rect(617, 48, 10, 1), active);
            c.text("截图键", rect(635, 27, 69, 38), 13, BLUE, true, true);
            self.hits.push((key, Act::CaptureKey));
        } else if undo && self.comparison.is_none() && matches!(p, Page::Images | Page::Texts | Page::Search) {
            button(c, &mut self.hits, Act::Undo, rect(656, 29, 94, 34), "撤销", false, hot);
        } else if p == Page::Home {
            button(c, &mut self.hits, Act::Launcher, rect(322, 28, 136, 37), "快捷启动  Ctrl+K", true, hot);
            button(c, &mut self.hits, Act::QuickView(1), rect(465, 28, 90, 37), "键位直达", false, hot);
            button(c, &mut self.hits, Act::QuickView(2), rect(562, 28, 77, 37), "剪贴板", false, hot);
            button(c, &mut self.hits, Act::HomeSetup, rect(645, 28, 68, 37), "自定义", false, hot);
            let search = rect(718, 28, 37, 37);
            c.rounded(search, 9, if hot == Act::Find { PALE } else { 0xfff3f7fb });
            c.outline(rect(728, 39, 12, 12), true, 1.5, MUTED);
            c.stroke(&[(739, 50), (744, 55)], 1.6, MUTED);
            self.hits.push((search, Act::Find));
        }
        c.fill(rect(204, 83, 592, 1), HAIR);
        if linked {
            c.rounded(rect(204, 82, 48, 3), 1, active);
            c.rounded(rect(255, 82, 13, 3), 1, m.trim);
        }
        match p {
            Page::Home => self.home(c, s, undo),
            Page::Pins => self.pin_panel(c, s),
            Page::Storage => self.draw_storage(c, s),
            Page::Activity => self.activity_panel(c),
            Page::Themes => self.theme_gallery(c, s),
            Page::Settings => {
                let tab = self.preferences.min(TABS.len() - 1);
                // 顶部分段导航固定在同一行，切换时不改变窗口几何。
                c.rounded(rect(202, 89, 593, 40), 11, 0xfff2f6fb);
                let mut x = 205;
                for i in TAB_ORDER {
                    let w = if crate::lang::english() {
                        [52, 48, 66, 45, 48, 45, 53, 75, 65, 57][i]
                    } else {
                        match i {
                            6 => 82,
                            4 | 7 => 66,
                            _ => 52,
                        }
                    };
                    let a = Act::Preferences(i);
                    let r = rect(x, 92, w, 34);
                    if i == tab {
                        c.rounded(r.shifted(0, 1), 9, 0x1a346ca2);
                        c.rounded(r, 9, if c.dark && !linked { 0xff2b4966 } else { WHITE });
                    } else if hot == a {
                        c.rounded(r, 8, PALE)
                    }
                    c.text(
                        TABS[i],
                        r,
                        if crate::lang::english() { 12 } else { 13 },
                        if i == tab { BLUE } else { MUTED },
                        i == tab,
                        true,
                    );
                    self.hits.push((r, a));
                    x += w + 1;
                }
                if !self.query.trim().is_empty() {
                    let rows = settings_matches(&self.query);
                    let count = rows.len();
                    c.text(&format!("找到 {count} 项"), rect(206, 137, 300, 30), 13, MUTED, false, false);
                    if count == 0 {
                        c.text("没有匹配项，试试“取色”或“开机”", rect(205, 220, 586, 66), 16, MUTED, false, true);
                    }
                    let page = self.index.min(count.saturating_sub(1) / 7);
                    for (j, &(section, target, label)) in rows.iter().skip(page * 7).take(7).enumerate() {
                        let r = rect(205, 172 + j as i32 * 44, 588, 40);
                        let a = Act::SettingResult(page * 7 + j);
                        c.rounded(r, 8, if hot == a || self.focus == page * 7 + j { PALE } else { 0xfff5f8fc });
                        c.text(label, rect(220, r.y, 251, 40), 14, INK, true, false);
                        let val = setting_value(s, self.startup && !self.startup_disabled, target);
                        c.text(&val, rect(474, r.y, 165, 40), 13, MUTED, false, true);
                        let tab = crate::lang::label(TABS[section]);
                        c.text(&format!("{tab}   ›"), rect(643, r.y, 140, 40), 13, BLUE, false, true);
                        self.hits.push((r, a));
                    }
                    c.text("Enter 定位设置   ·   Esc 清空搜索", rect(207, 493, 357, 36), 13, MUTED, false, false);
                    if page > 0 {
                        button(c, &mut self.hits, Act::Prev, rect(595, 493, 91, 34), "上一页", false, hot)
                    }
                    if (page + 1) * 7 < count {
                        button(c, &mut self.hits, Act::Next, rect(697, 493, 92, 34), "下一页", false, hot)
                    }
                    return;
                }
                let mut hint = match tab {
                    0 => "按 Tab 选择，Enter 打开，左右键切换分类。",
                    1 => "拖动滑块预览，点数值精确输入。右键可单项重置。",
                    2 => "画笔颜色、字号和粗细会自动记忆。",
                    3 => "滚轮缩放，Ctrl + 滚轮调整透明度。",
                    4 => "点击录入，× 清除，右键恢复默认。红色表示冲突。",
                    5 => "完整迁移包含私人内容，请保存在可信目录。",
                    6 => "更新通过 GitHub 发布，安装前核对文件摘要。",
                    8 => "首页预览只影响显示，不改变自动收集设置。",
                    9 => "只点右键仍打开原菜单，拖出后按落点操作。",
                    _ => "自动收集仅保存在本机，专注期间暂停。",
                };
                if hot == Act::FavoriteSettings {
                    hint = "星标里有常用、收藏和最近修改。右键设置项可重置。"
                }
                let is_hot = |a: Act| hot == a || self.setting_focus == a;
                let flags = flags(s, self.startup && !self.startup_disabled);
                let mut defaults = State::default();
                let (mut y, mut count) = (141, 0);
                let dy = if s.compact_panel && tab != 1 && tab != 6 {
                    41
                } else {
                    match tab {
                        1 => 28,
                        0 => 58,
                        9 => 51,
                        2 => 51,
                        7 => 51,
                        6 => 42,
                        5 => 50,
                        _ => 56,
                    }
                };
                if tab == 6 {
                    c.rounded(rect(204, 145, 588, 107), 14, 0xffedf5ff);
                    if let Some(logo) = &self.logo {
                        c.blit(logo, rect(225, 164, 66, 66))
                    }
                    c.text(
                        concat!("晾衣架   ", env!("CARGO_PKG_VERSION")),
                        rect(308, 158, 451, 42),
                        21,
                        INK,
                        true,
                        false,
                    );
                    c.text("Windows x64   ·   Rust   ·   MIT", rect(309, 201, 442, 30), 13, MUTED, false, false);
                    y = 262;
                }
                for (i, &(label, info, section)) in FLAGS.iter().enumerate() {
                    if tab != section {
                        continue;
                    }
                    let a = switch_action(i);
                    let r = rect(204 + count % 2 * 298, y + count / 2 * dy, 290, dy - 3);
                    let on = flags[i];
                    if tab == 1 {
                        c.rounded(r, 7, if is_hot(a) { PALE } else { 0xfff6f9fc });
                    } else {
                        c.rounded(r, 10, if is_hot(a) { active } else { HAIR });
                        c.rounded(
                            r.inset(1),
                            9,
                            if is_hot(a) {
                                PALE
                            } else if on {
                                0xfff5f8fc
                            } else {
                                WHITE
                            },
                        );
                        if on {
                            c.rounded(rect(r.x + 1, r.y + 11, 3, r.h - 22), 2, active)
                        }
                    }
                    if tab == 1 || tab == 6 || s.compact_panel {
                        c.text(label, rect(r.x + 9, r.y, 218, r.h), 13, INK, false, false);
                    } else {
                        let row = r.y + (r.h - 42) / 2;
                        c.text(label, rect(r.x + 14, row, 216, 22), 14, INK, true, false);
                        c.text(info, rect(r.x + 14, row + 22, 222, 19), 11, MUTED, false, false);
                    }
                    if i != 15 && on != *defaults.flag(i) {
                        c.rounded(rect(r.x + 225, r.y + r.h / 2 - 3, 6, 6), 3, BLUE)
                    }
                    let x = r.x + 241;
                    let middle = r.y + r.h / 2;
                    toggle(c, x, middle, on);
                    if hot == a || hot == Act::None && is_hot(a) {
                        hint = info
                    }
                    self.hits.push((r, a));
                    count += 1
                }
                y += ((count + 1) / 2) * dy + if count == 0 { 0 } else { 9 };
                if tab == 1 {
                    c.fill(rect(205, y - 6, 585, 1), HAIR);
                    y += 2;
                    for (j, i) in [1, 2, 0, 7, 3, 4, 5, 6].into_iter().enumerate() {
                        let (label, info) = NUMBERS[i];
                        let x = 206 + (j % 2) as i32 * 298;
                        let top = y + (j / 2) as i32 * 36;
                        let (val, min, max) = s.number(i);
                        let a = Act::Number(i);
                        if val != defaults.number(i).0 {
                            c.rounded(rect(x + 73, top + 14, 6, 6), 3, BLUE)
                        }
                        let track = rect(x + 85, top + 2, 119, 30);
                        let mid = track.y + 15;
                        let len = (val - min) * track.w / (max - min).max(1);
                        c.text(label, rect(x, top, 85, 34), 13, INK, false, false);
                        c.rounded(rect(track.x, mid - 2, track.w, 4), 2, HAIR);
                        if len > 0 {
                            c.rounded(rect(track.x, mid - 2, len, 4), 2, BLUE)
                        }
                        c.rounded(rect(track.x + len - 7, mid - 6, 14, 14), 7, 0x26446598);
                        c.rounded(rect(track.x + len - 7, mid - 7, 14, 14), 7, BLUE);
                        c.rounded(rect(track.x + len - 4, mid - 4, 8, 8), 4, 0xfffefefe);
                        self.hits.push((track.inset(-4), Act::Range(i)));
                        let unit = if matches!(i, 0..=2 | 6) { "%" } else { "px" };
                        let editing = self.editing_number == Some(i);
                        let num = rect(x + 215, top + 2, 70, 30);
                        c.rounded(num, 7, if editing || is_hot(a) { active } else { HAIR });
                        c.rounded(num.inset(1), 6, if editing { 0xfffefefe } else { WHITE });
                        if !editing {
                            c.text(&format!("{val} {unit}"), num, 13, INK, false, true)
                        }
                        self.hits.push((num, a));
                        if hot == a || hot == Act::Range(i) {
                            hint = info
                        }
                    }
                    for (j, (a, label)) in [
                        (Act::HoverTime, format!("预览延迟  {} ms", s.hover_delay)),
                        (Act::HideTime, format!("自动收起  {} ms", s.hide_delay)),
                        (Act::PreviewMode, "位置与文件".to_owned()),
                        (Act::PreviewSample, "试试预览".to_owned()),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        button(c, &mut self.hits, a, rect(205 + j as i32 * 148, 436, 143, 34), &label, is_hot(a), hot)
                    }
                } else if tab == 4 {
                    button(
                        c,
                        &mut self.hits,
                        Act::EnableKeys,
                        rect(205, 138, 239, 31),
                        if s.shortcuts { "全局快捷键    已启用" } else { "全局快捷键    已关闭" },
                        s.shortcuts,
                        hot,
                    );
                    button(c, &mut self.hits, Act::ResetKeys, rect(672, 138, 117, 31), "恢复默认", false, hot);
                    if self.conflicts != 0 {
                        button(
                            c,
                            &mut self.hits,
                            Act::Conflicts,
                            rect(470, 138, 176, 31),
                            &if crate::lang::english() {
                                format!("Conflicts ({})", self.conflicts.count_ones())
                            } else {
                                format!("定位冲突  ·  {} 项", self.conflicts.count_ones())
                            },
                            false,
                            hot,
                        );
                    }
                    for (i, &(name, _)) in SHORTCUTS.iter().enumerate() {
                        let x = 205 + (i % 2) as i32 * 298;
                        let y = 173 + (i / 2) as i32 * 22;
                        let (key, mods) = s.hotkey(i);
                        let a = Act::Binding(i);
                        let bad = self.conflicts & (1 << i) != 0;
                        let r = rect(x + 103, y, 156, 20);
                        c.text(name, rect(x, y, 100, 20), 12, if bad { RED } else { INK }, false, false);
                        c.rounded(
                            r,
                            6,
                            if bad {
                                0xffffefec
                            } else if is_hot(a) {
                                PALE
                            } else {
                                0xfff0f5fa
                            },
                        );
                        let label = if self.quiet & (1 << i) != 0 { "已让出".into() } else { key_label(key, mods) };
                        c.text(
                            &label,
                            r,
                            12,
                            if bad {
                                RED
                            } else if key == 0 {
                                MUTED
                            } else {
                                BLUE
                            },
                            true,
                            true,
                        );
                        self.hits.push((r, a));
                        if key != 0 {
                            let clear = Act::ClearKey(i);
                            let b = rect(x + 261, y, 26, 20);
                            c.text("×", b, 16, if hot == clear { RED } else { MUTED }, false, true);
                            self.hits.push((b, clear));
                            if hot == clear {
                                hint = "清除这一组快捷键，不影响其他操作。"
                            }
                        }
                        if hot == a && bad {
                            hint = "此按键已被占用，点击换一个组合。"
                        }
                    }
                } else {
                    let mut j = 0;
                    let pitch = if s.compact_panel {
                        39
                    } else {
                        match tab {
                            0 => 39,
                            3 => 61,
                            8 => 40,
                            5 => 40,
                            7 => 36,
                            _ => 48,
                        }
                    };
                    for &(section, a, label, info) in OPTIONS {
                        if section != tab {
                            continue;
                        }
                        let r = rect(204 + j % 2 * 298, y + j / 2 * pitch, 290, pitch - 7);
                        let val = match a {
                            Act::Changes => changed(s, self.startup).len().to_string(),
                            Act::ClipPause if s.clip_pause_until > now() => {
                                format!("{} min", s.clip_pause_until.saturating_sub(now()).div_ceil(60000))
                            }
                            Act::ClipPause
                            | Act::HomeSetup
                            | Act::Display
                            | Act::Customize
                            | Act::Separator
                            | Act::Animation => String::new(),
                            _ => setting_value(s, self.startup, a),
                        };
                        if a == Act::Update {
                            let title = if self.checking {
                                if self.update_percent.is_some() {
                                    "取消下载"
                                } else {
                                    "取消检查"
                                }
                            } else {
                                label
                            };
                            button(c, &mut self.hits, a, r, title, true, hot)
                        } else {
                            let hot_row = is_hot(a);
                            let danger = a == Act::ResetAll;
                            let ink = if danger { RED } else { INK };
                            c.rounded(r, 9, if hot_row { active } else { HAIR });
                            c.rounded(r.inset(1), 8, if hot_row { PALE } else { WHITE });
                            let mut x = r.x + 13;
                            let line = if pitch >= 60 { r.y + 5 } else { r.y };
                            let line_h = if pitch >= 60 { 22 } else { r.h };
                            if tab == 0 {
                                setting_icon(c, a, r.x + 10, r.y + (r.h - 29) / 2, linked);
                                x += 35;
                            }
                            let badge = if val.is_empty() {
                                0
                            } else {
                                let width = (crate::lang::label(&val)
                                    .chars()
                                    .map(|ch| if ch.is_ascii() { 7 } else { 12 })
                                    .sum::<i32>()
                                    + 15)
                                    .clamp(34, 116);
                                let badge = rect(r.x + r.w - 32 - width, line + (line_h - 22) / 2, width, 22);
                                c.rounded(badge, 7, if hot_row { WHITE } else { 0xfff2f6fb });
                                c.text(&val, badge, 12, BLUE, true, true);
                                width + 4
                            };
                            c.text(
                                label,
                                rect(x, line, r.x + r.w - 33 - x - badge, line_h),
                                13,
                                ink,
                                tab == 0 || pitch >= 60,
                                false,
                            );
                            if pitch >= 60 {
                                c.text(info, rect(r.x + 13, r.y + 27, 249, 20), 11, MUTED, false, false)
                            }
                            let (u, v) = (r.x + r.w - 20, r.y + r.h / 2);
                            c.stroke(
                                &[(u - 3, v - 4), (u + 1, v), (u - 3, v + 4)],
                                1.45,
                                if is_hot(a) { active } else { MUTED },
                            );
                            self.hits.push((r, a));
                        }
                        if hot == a {
                            hint = info
                        }
                        j += 1
                    }
                    let explain = match tab {
                        0 => {
                            if self.startup_disabled {
                                "Windows 已禁用登录启动，点击开机启动查看系统设置。"
                            } else {
                                "拖动窗口右下角调整大小，双击该处恢复系统缩放。"
                            }
                        }
                        9 => "拖到取消区或按 Esc 可取消。文件贴到桌面时显示路径。",
                        2 => "拖动图标可排序。C 取色，Shift+C 复制 RGB，N 标序号，Q 识别二维码。",
                        3 => "双击切换原大和适应，L 锁定位置。按住 Alt 拖动可忽略吸附。",
                        7 => "可在「隐私」设置敏感文字过滤和排除应用。",
                        8 => "排除名单只影响自动收集。手动复制和粘贴仍可使用。",
                        6 => {
                            if self.update_status.is_empty() {
                                "点击检查更新获取最新正式版"
                            } else {
                                self.update_status.as_str()
                            }
                        }
                        _ => "恢复记录会保留当前编辑。原图缺失时请先从回收站还原。",
                    };
                    let top = (y + ((j + 1) / 2) * pitch + 2).min(441);
                    c.text(
                        explain,
                        rect(211, top, 573, 36),
                        13,
                        if tab == 0 && self.startup_disabled { RED } else { MUTED },
                        false,
                        false,
                    );
                    if tab == 6 {
                        if let Some(n) = self.update_percent {
                            c.rounded(rect(211, top + 39, 565, 6), 3, HAIR);
                            if n > 0 {
                                c.rounded(rect(211, top + 39, (565 * n.min(100) / 100) as i32, 6), 3, BLUE)
                            }
                        }
                    }
                }
                c.fill(rect(204, 480, 590, 1), HAIR);
                c.rounded(rect(205, 501, 18, 18), 9, PALE);
                c.text("i", rect(205, 500, 18, 19), 12, BLUE, true, true);
                c.text(hint, rect(231, 490, if tab == 4 { 558 } else { 431 }, 41), 12, MUTED, false, false);
                if let Some((r, _)) = self.hits.iter().find(|(_, a)| *a == self.setting_focus && *a != Act::None) {
                    c.outline(r.inset(1), false, 1.6, BLUE)
                }
                if tab != 4 {
                    button(c, &mut self.hits, Act::ResetTab, rect(670, 492, 120, 34), "重置本页", false, hot);
                }
            }
            Page::Scenes => {
                button(
                    c,
                    &mut self.hits,
                    Act::Automate,
                    rect(486, 29, 120, 35),
                    if s.suspend_rules { "自动化已暂停" } else { "自动化设置" },
                    false,
                    hot,
                );
                button(c, &mut self.hits, Act::AddScene, rect(617, 29, 134, 35), "＋ 新建场景", true, hot);
                c.text(
                    "切换场景会同时切换挂架和贴图组。图片篮子、文字信封在各场景间共享。",
                    rect(204, 94, 592, 31),
                    13,
                    MUTED,
                    false,
                    false,
                );
                for (i, scene) in s.scenes.iter().enumerate() {
                    let current = i == s.scene;
                    let a = Act::Scene(i);
                    let menu = Act::SceneMenu(i);
                    let r = rect(205 + (i % 2) as i32 * 300, 139 + (i / 2) as i32 * 101, 286, 88);
                    let hover = hot == a || hot == menu;
                    c.rounded(r, 11, if current || hover { active } else { HAIR });
                    c.rounded(
                        r.inset(if current { 2 } else { 1 }),
                        10,
                        if current {
                            PALE
                        } else if hover {
                            0xfff3f7fb
                        } else {
                            WHITE
                        },
                    );
                    let x = r.x + 12;
                    let y = r.y + 9;
                    let stats = scene.rods.iter().map(|rod| rod.items.len()).sum::<usize>();
                    c.literal(
                        if scene.name == "默认场景" && crate::lang::english() {
                            "Default scene"
                        } else {
                            &scene.name
                        },
                        rect(x, y, 172, 30),
                        16,
                        INK,
                        true,
                        false,
                    );
                    if current {
                        c.text("使用中", rect(r.x + 183, y, 53, 30), 12, active, true, true)
                    }
                    let button = rect(r.x + 242, y, 32, 28);
                    if hot == menu {
                        c.rounded(button, 7, if current { WHITE } else { PALE })
                    }
                    for j in 0..3 {
                        c.rounded(rect(button.x + 8 + j * 6, y + 13, 3, 3), 1, MUTED)
                    }
                    let (k, m) = scene.trigger_key;
                    let detail = if scene.clock_rule.is_some() || !scene.screen_rule.is_empty() {
                        let hours = scene
                            .clock_rule
                            .map(|(a, b)| format!("{:02}:{:02} – {:02}:{:02}", a / 60, a % 60, b / 60, b % 60))
                            .unwrap_or_default();
                        format!(
                            "{hours}  {}   {} {}",
                            scene.foreground,
                            if crate::lang::english() { "Priority" } else { "优先级" },
                            scene.priority
                        )
                    } else if k != 0 || !scene.foreground.is_empty() {
                        let key = if k == 0 {
                            String::new()
                        } else if self.scene_conflicts & (1 << i) != 0 {
                            "快捷键冲突".into()
                        } else {
                            key_label(k, m)
                        };
                        format!("{key}   {}", scene.foreground)
                    } else {
                        format!(
                            "{} 根杆    ·    {} 个挂件    ·    {} 个贴图组",
                            scene.rods.len(),
                            stats,
                            scene.groups.len()
                        )
                    };
                    c.text(&detail, rect(x, y + 34, 262, 29), 13, MUTED, false, false);
                    self.hits.extend([(r, a), (button, menu)]);
                }
                if s.scenes.len() == 1 {
                    let r = rect(505, 139, 286, 88);
                    c.rounded(r, 11, if hot == Act::AddScene { PALE } else { 0xfff6f9fc });
                    c.outline(rect(526, 163, 36, 36), true, 1.5, BLUE);
                    c.stroke(&[(535, 181), (553, 181)], 1.8, BLUE);
                    c.stroke(&[(544, 172), (544, 190)], 1.8, BLUE);
                    c.text("创建另一个场景", rect(578, 150, 198, 32), 15, INK, true, false);
                    c.text("工作与生活分开整理", rect(578, 181, 200, 27), 12, MUTED, false, false);
                    self.hits.push((r, Act::AddScene));
                }
                if s.scenes.len() <= 4 {
                    let y = if s.scenes.len() <= 2 { 263 } else { 363 };
                    c.text("当前场景", rect(207, y, 96, 27), 14, INK, true, false);
                    c.literal(
                        if crate::lang::english() && s.rack().name == "默认场景" {
                            "Default scene"
                        } else {
                            &s.rack().name
                        },
                        rect(307, y, 450, 27),
                        13,
                        MUTED,
                        false,
                        false,
                    );
                    for (j, (item, title, detail)) in [
                        (7, "智能挂杆", "自动列出常用内容"),
                        (11, "设置工作区", "记住贴图和常用项目"),
                        (12, "恢复工作区", "手动打开已保存的项目"),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let a = Act::Workspace(item);
                        let b = rect(205 + j as i32 * 199, y + 39, 188, 94);
                        c.rounded(b, 12, if hot == a { PALE } else { 0xfff4f7fb });
                        let ink = if c.dark { 0xff8fc7fb } else { BLUE };
                        let icon = rect(b.x + 11, b.y + 13, 28, 28);
                        crate::tools::icons::icon(c, [113, 115, 88][j], icon, ink);
                        c.text(title, rect(b.x + 43, b.y + 12, 136, 31), 14, INK, true, false);
                        c.text(detail, rect(b.x + 14, b.y + 49, 163, 29), 12, MUTED, false, false);
                        self.hits.push((b, a));
                    }
                }
            }
            Page::Images if self.comparison.is_some() => self.compare_panel(c),
            Page::Images | Page::Texts | Page::Search => self.collection(c, s, undo, progress),
            _ => {}
        }
        if let Some((n, total)) = self.file_progress {
            self.hits.retain(|(_, a)| matches!(a, Act::Go(_) | Act::Close));
            c.rounded(rect(307, 20, 451, 55), 12, WHITE);
            c.rounded(rect(323, 59, 295, 5), 2, HAIR);
            c.rounded(rect(323, 59, (295 * n / total.max(1)).max(4) as i32, 5), 2, BLUE);
            c.text(&format!("正在处理    {n} / {total}   切换页面停止"), rect(326, 26, 300, 28), 13, INK, true, false);
            button(c, &mut self.hits, Act::CancelFiles, rect(649, 28, 97, 36), "取消", false, hot)
        }
        if hot == Act::Sidebar {
            tip = if s.folded { "展开侧栏" } else { "收起侧栏" }
        }
        if !tip.is_empty() {
            if let Some((r, _)) = self.hits.iter().find(|(_, a)| *a == hot) {
                let r = rect(178, r.y + 3, 88, 31);
                c.rounded(r, 7, 0xff19314c);
                c.text(tip, r, 12, WHITE, false, true)
            }
        }
        if let Some(text) = &self.flash {
            let r = rect(364, 22, 384, 46);
            c.rounded(r, 12, INK);
            c.text(text, r.inset(3), 13, WHITE, false, true)
        }
    }
}
/// 只为可见代码行着色，避免解析、执行或保存额外副本。
fn code_line(c: &mut Canvas, s: &str, r: Area) {
    let s = s.trim_start();
    let token = s.split_whitespace().next().unwrap_or("");
    if matches!(
        token,
        "fn" | "const" | "let" | "pub" | "def" | "class" | "function" | "import" | "SELECT" | "return" | "var"
    ) {
        let w = token.len() as i32 * 9 + 8;
        c.text(token, rect(r.x, r.y, w, r.h), 13, BLUE, true, false);
        c.literal(&s[token.len()..], rect(r.x + w, r.y, r.w - w, r.h), 13, INK, false, false)
    } else {
        c.literal(s, r, 13, if s.starts_with("//") || s.starts_with('#') { 0xff107664 } else { BLUE }, false, false)
    }
}
pub fn color_value(s: &str) -> Option<u32> {
    let s = s.trim();
    if let Some(hex) = s.strip_prefix('#') {
        if hex.len() == 6 {
            return u32::from_str_radix(hex, 16).ok();
        }
        if hex.len() == 3 && hex.is_ascii() {
            return u32::from_str_radix(&hex.chars().flat_map(|c| [c, c]).collect::<String>(), 16).ok();
        }
    }
    let text = s.to_ascii_lowercase();
    let inner = text.strip_prefix("rgb(")?.strip_suffix(')')?;
    let values: Vec<_> = inner.split(',').map(|p| p.trim().parse::<u8>()).collect::<Result<_, _>>().ok()?;
    (values.len() == 3).then(|| u32::from_be_bytes([0, values[0], values[1], values[2]]))
}
fn image_day_label(state: &State, path: &str, modified: &str) -> String {
    if !state.use_file_date {
        if let Some(&added) = state.image_added.get(path) {
            return day_label(&crate::native::date(added));
        }
    }
    day_label(modified)
}
fn day_label(day: &str) -> String {
    let now = now();
    let days = |n: u64| crate::native::date(now.saturating_sub(n * 86400000));
    if day.is_empty() {
        return "日期未知".into();
    }
    if day == days(0) {
        "今天".into()
    } else if day == days(1) {
        "昨天".into()
    } else if day >= crate::native::week_start().as_str() {
        format!("本周  {}", day.get(5..).unwrap_or(day))
    } else {
        format!("更早  {}", day.get(5..).unwrap_or(day))
    }
}
pub fn text_pin(s: &str) -> io::Result<Canvas> {
    let parsed = color_value(s);
    let mut c =
        Canvas::new(440, if parsed.is_some() { 280 } else { (s.lines().count().min(20) as i32 * 27 + 65).max(114) })?;
    c.clear(WHITE);
    let w = c.w;
    if let Some(rgb) = parsed {
        c.rounded(rect(16, 16, 408, 190), 14, 0xff000000 | rgb);
        c.text(&format!("#{rgb:06X}"), rect(17, 210, 400, 36), 22, INK, true, false);
        c.text(
            &format!("RGB   {}   {}   {}", rgb >> 16, (rgb >> 8) & 255, rgb & 255),
            rect(17, 245, 400, 26),
            16,
            MUTED,
            false,
            false,
        );
        return Ok(c);
    }
    for (i, line) in s.lines().take(20).enumerate() {
        c.literal(line, rect(22, 20 + i as i32 * 27, w - 44, 28), 18, INK, false, false)
    }
    Ok(c)
}
/// 外部拖入只看杆线的实际坐标。避开相邻杆之间的空隙，不让前排大图抢走下一杆的落点。
pub fn drop_row(width: i32, dpi: f32, theme: usize, count: usize, x: i32, y: i32, gap: (i32, i32)) -> Option<usize> {
    if x < 0 || x >= width || y < 0 || dpi <= 0. {
        return None;
    }
    let t = x as f32 / width as f32;
    let dip = y as f32 / dpi;
    (0..count)
        .map(|r| (r, (height(theme, r, t, 0.5, 0., gap) - dip).abs()))
        .filter(|(_, distance)| *distance <= 12.)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|v| v.0)
}
pub fn is_local(p: &str) -> bool {
    Path::new(p).is_absolute() && Path::new(p).exists()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn annotated_items_and_dynamic_queries() {
        let mut state = State::default();
        let shot = Item::Image(r"C:\samples\screen.png".into());
        state.collect(shot.path().into(), true, true);
        state
            .annotations
            .insert(shot.path().into(), Annotation { text: "接口错误 订单号 52".into(), mark: 1, alarm: 0 });
        let old = state.add_text("first".into()).unwrap();
        state.write_note(Some(&old), "changed".into()).unwrap();
        let link = state.add_text("https://example.invalid/report".into()).unwrap();
        state.texts[0].created = now() - 86_400_000;
        let mut ui = Ui { page: Page::Search, page_size: 7, ..Ui::default() };
        ui.dates.insert(shot.path().into(), crate::native::date(now()));
        for query in ["今天的截图", "未处理的图片", "包含订单号的截图", "接口 错误", "有附注"]
        {
            ui.query = query.into();
            ui.refresh(&state);
            assert_eq!(&ui.list, std::slice::from_ref(&shot), "{query}");
        }
        ui.query = "最近修改的便签".into();
        ui.refresh(&state);
        assert_eq!(ui.list, [Item::Note(old)]);
        ui.query = "昨天复制的链接".into();
        ui.refresh(&state);
        assert_eq!(ui.list, [Item::Note(link)]);
        assert_eq!(smart_search("上周的excel"), ("", 7, 6, 0));
        assert_eq!(smart_search("今天的会议纪要"), ("今天的会议纪要", 0, 0, 0));
        assert_eq!(smart_search("=重要"), ("重要", 0, 0, 0));
    }
    #[test]
    fn named_cover_and_annotation_follow_relink_and_expiration() {
        let mut s = State::default();
        let a = Item::Image(r"C:\samples\alpha.png".into());
        let b = Item::File(r"C:\samples\file.xls".into());
        let c = Item::Image(r"C:\samples\new.png".into());
        s.collect(a.path().into(), true, true);
        s.rack_mut().place(b.clone(), 0, 1);
        s.rack_mut().bundles.push(vec![a.clone(), b.clone()]);
        s.rack_mut().covers.push(BundleCover { item: a.clone(), name: "评审资料".into(), color: 0xff30669c });
        s.annotations.insert(a.path().into(), Annotation { mark: 2, ..Annotation::default() });
        assert!(s.relink(&a, c.clone()));
        s.validate().unwrap();
        assert_eq!(s.rack().covers[0].item, c);
        let mut ui = Ui { query: "评审资料".into(), page: Page::Search, page_size: 9, ..Ui::default() };
        ui.refresh(&s);
        assert_eq!(ui.list.len(), 2);
        s.rack_mut().remove(&c);
        s.prune_labels();
        assert!(s.rack().covers.is_empty() && s.annotations.contains_key(c.path()));
        s.image_added.insert(c.path().into(), 1);
        s.set_retention(true, Retention { days: 1, threshold: 0 });
        assert!(s.expired(now()).is_empty());
        s.forget(&[c]);
        assert!(s.annotations.is_empty());
    }

    #[test]
    fn words_across_fields_and_scenes() {
        let mut state = State { retention_days: 7, ..State::default() };
        let id = state.add_text("更新周报".into()).unwrap();
        state.texts[0].created = now() - 31 * 86400000;
        state.texts[0].title = "项目甲".into();
        state.texts[0].category = "财务".into();
        state.add_text("其他文字".into());
        state.add_text("更新周报".into());
        assert!(!state.expired(now()).contains(&Item::Note(id.clone())));
        let mut ui =
            Ui { page: Page::Texts, page_size: 6, days: 1, query: "项目甲 财务 周报".into(), ..Ui::default() };
        ui.refresh(&state);
        assert_eq!(ui.list, [Item::Note(id)]);
        assert!(ui.notes_through(&state, &crate::native::date(now() - 86400000)).is_empty());
        let link = Item::Link("https://example.invalid/road".into());
        let mut scene = Scene::new("场景乙".into());
        scene.place(link.clone(), 0, 0);
        state.scenes.push(scene);
        ui.page = Page::Search;
        ui.days = 0;
        ui.query = "场景乙 ROAD".into();
        ui.refresh(&state);
        assert_eq!(ui.list.as_slice(), std::slice::from_ref(&link));
        state.rack_mut().place(link, 0, 0);
        ui.refresh(&state);
        assert_eq!(ui.list.len(), 1);
        let path = r"D:\demo.png".to_string();
        state.labels.insert(path.clone(), "季度资料".into());
        state.images.push(path.clone());
        ui.recognized.insert(path, "复盘".into());
        ui.query = "季度 复盘".into();
        ui.refresh(&state);
        assert!(matches!(ui.list.as_slice(), [Item::Image(_)]));
    }
    #[test]
    fn date_groups_and_shift_keep_exact_items() {
        let mut state = State::default();
        let mut ui = Ui { page: Page::Texts, page_size: 6, ..Default::default() };
        for (i, days) in [14, 1, 0].into_iter().enumerate() {
            state.add_text(format!("内容 {i}"));
            state.texts[0].created = now() - days * 86400000u64;
        }
        for (days, expected) in [(1, "内容 2"), (4, "内容 1"), (6, "内容 0")] {
            ui.days = days;
            ui.refresh(&state);
            assert_eq!(ui.list.len(), 1);
            assert_eq!(ui.list[0].name(&state), expected)
        }
        ui.days = 0;
        ui.refresh(&state);
        ui.select_item(2, false);
        ui.select_item(0, true);
        assert_eq!(ui.selected.len(), 3);
    }
    #[test]
    fn date_cleanup_obeys_category_query_and_selected_pages() {
        let mut s = State::default();
        let mut ui = Ui { page: Page::Texts, page_size: 2, ..Default::default() };
        for i in 0..9 {
            s.add_text(format!("报告 {i}"));
            s.texts[0].category = if i % 2 == 0 { "工作" } else { "家庭" }.into();
            s.texts[0].created = now() - (i as u64 * 86400000);
        }
        ui.category = "工作".into();
        ui.refresh(&s);
        assert_eq!(ui.list.len(), 5);
        let end = crate::native::date(now() - 2 * 86400000);
        let filtered = ui.notes_through(&s, &end);
        assert_eq!(filtered.iter().map(|it| it.name(&s)).collect::<Vec<_>>(), ["报告 8", "报告 6", "报告 4", "报告 2"]);
        assert!(filtered.iter().all(|i| ui.list.contains(i)));
        ui.selected.extend([0, 3]);
        assert_eq!(ui.notes_through(&s, &end), vec![ui.list[0].clone(), ui.list[3].clone()]);
        ui.query = "报告 4".into();
        ui.refresh(&s);
        assert_eq!(ui.notes_through(&s, &end), ui.list);
        ui.days = 1;
        ui.refresh(&s);
        assert!(ui.notes_through(&s, &end).is_empty());
    }
    #[test]
    fn static_rows_during_pull_keep_pixels_and_targets() {
        let _rt = Runtime::start().unwrap();
        let mut state = State { rod_gap: 42, theme: 7, ..Default::default() };
        for row in 0..3 {
            if row > 0 {
                let mut rod = state.rack().rods[0].clone();
                rod.items.clear();
                state.rack_mut().rods.push(rod);
            }
            for item in 0..3 {
                state.rack_mut().place(Item::Link(format!("https://example.invalid/{row}/{item}")), row, item);
            }
        }
        for (w, h, scale) in [(960, 540, 1.), (960, 540, 1.25), (960, 540, 1.5), (960, 540, 2.), (2500, 540, 2.)] {
            state.theme = 7;
            let (x, y) = ((w as f32 * scale) as i32, (h as f32 * scale) as i32);
            let mut frame = Canvas::new(x, y).unwrap();
            frame.scale(scale);
            let mut ui = Ui { page: Page::Rack, scale, anchor: 0.3, pull: 35., ..Default::default() };
            ui.rack(&mut frame, &state, w, h).unwrap();
            // 同次下拉后排已成为静止画面。失效重画时才需要逐个重建后排小图。
            ui.sprites.retain(|key, _| !key.5);
            ui.pull = 91.;
            ui.rack(&mut frame, &state, w, h).unwrap();
            if x == 5000 {
                assert_eq!(ui.rear_pixels.capacity(), 0, "超过 8 MiB 的超宽屏不应额外分配背景");
            } else {
                assert!(ui.sprites.keys().all(|key| !key.5), "后排静止时仍重新生成挂件");
            }
            let mut direct = Canvas::new(x, y).unwrap();
            direct.scale(scale);
            for (row, theme, pinned) in [
                (0, 7, false),
                (1, 7, false),
                (1, 14, false),
                (2, 1, true),
                (0, 6, false),
                (1, 24, false),
                (2, 48, true),
                (1, 95, false),
                (0, PIXEL_TRAIL, true),
            ] {
                let mut clean = Ui {
                    page: Page::Rack,
                    scale,
                    anchor: 0.3,
                    pull: 91.,
                    row,
                    stay_open: pinned,
                    ..Default::default()
                };
                ui.row = row;
                ui.stay_open = pinned;
                state.theme = theme;
                clean.rack(&mut direct, &state, w, h).unwrap();
                ui.rack(&mut frame, &state, w, h).unwrap();
                assert!(frame.pixels() == direct.pixels(), "后排画面不一致 {row} {theme}");
                assert_eq!(ui.hits, clean.hits);
                assert_eq!(ui.order_x, clean.order_x);
            }
            state.theme = 7;
            ui.reset_sprites();
            ui.rack(&mut frame, &state, w, h).unwrap();
            if x != 5000 {
                assert!(!ui.rear_pixels.is_empty());
            }
            ui.pull = 0.;
            ui.rack(&mut frame, &state, w, h).unwrap();
            assert!(ui.sprites.is_empty() && ui.rear_pixels.capacity() == 0);
        }
    }
    #[test]
    fn hover_expands_neighbors_without_moving_centers_and_respects_motion_setting() {
        let _rt = Runtime::start().unwrap();
        let mut state = State { min: 88, max: 125, zoom: 32, ..Default::default() };
        for i in 0..5 {
            state.rack_mut().place(Item::Link(format!("https://example.org/{i}")), 0, i);
        }
        let mut ui = Ui { page: Page::Rack, scale: 1., ..Default::default() };
        let mut frame = Canvas::new(1400, 345).unwrap();
        let mut read = |ui: &mut Ui, state: &State| {
            ui.rack(&mut frame, state, 1400, 345).unwrap();
            (0..5).map(|i| ui.hits.iter().find(|(_, a)| *a == Act::Card(0, i)).unwrap().0).collect::<Vec<_>>()
        };
        let normal = read(&mut ui, &state);
        ui.hovered = Some((0, 2));
        ui.lift = 1.;
        let active = read(&mut ui, &state);
        assert!(active[1].w > normal[1].w && active[1].w < active[2].w);
        for (before, after) in normal.iter().zip(active.iter()) {
            assert_eq!((before.x + before.w / 2, before.y), (after.x + after.w / 2, after.y));
        }
        state.reduce_motion = true;
        assert_eq!(read(&mut ui, &state)[1], normal[1]);
    }
    #[test]
    fn clipped_cards_do_not_receive_clicks_and_offsets_stay_independent() {
        let _rt = Runtime::start().unwrap();
        let mut state = State::default();
        let mut ui = Ui { page: Page::Rack, scale: 1., offset: 650, ..Default::default() };
        for i in 0..30 {
            state.rack_mut().place(Item::Link(format!("https://example.org/{i}")), 0, i);
        }
        let mut frame = Canvas::new(1100, 360).unwrap();
        ui.rack(&mut frame, &state, 1100, 360).unwrap();
        assert_eq!(ui.offsets[&(state.rack().id, 0)], 650);
        assert!(ui.hits.iter().any(|(r, a)| matches!(a, Act::Card(0, _)) && r.h == 0));
        assert!(ui.hits.iter().any(|(_, a)| *a == Act::Newest));
        for (r, a) in &ui.hits {
            if matches!(a, Act::Card(0, _)) && r.h == 0 {
                assert_ne!(hit(&ui.hits, r.x, r.y), *a);
            }
        }
    }
    #[test]
    fn incoming_items_never_change_selection_identity() {
        let mut ui = Ui { page: Page::Images, page_size: 12, ..Default::default() };
        let mut state = State::default();
        state.collect("原图".into(), true, false);
        ui.refresh(&state);
        ui.selected.insert(0);
        ui.remember_selection();
        state.collect("新图".into(), true, false);
        ui.days = 2;
        ui.refresh(&state);
        assert!(ui.selected.is_empty() && ui.loading_dates);
        ui.remember_selection();
        ui.dates = state.images.iter().map(|p| (p.clone(), crate::native::date(now()))).collect();
        ui.refresh(&state);
        assert_eq!(ui.selected, HashSet::from([1]));
        assert_eq!(ui.list[1].path(), "原图");
        ui.refresh(&state);
        assert!(ui.selected.is_empty());
        ui.page = Page::Texts;
        let id = state.add_text("原便签".into()).unwrap();
        ui.refresh(&state);
        ui.selected.insert(0);
        ui.remember_selection();
        state.add_text("新便签".into());
        ui.refresh(&state);
        assert_eq!(ui.selected, HashSet::from([1]));
        assert_eq!(ui.list[1], Item::Note(id));
    }
    #[test]
    fn large_history_preserves_page() {
        let mut ui = Ui { page: Page::Images, days: 2, page_size: 12, index: 8, ..Default::default() };
        let mut state = State::default();
        for n in 0..10000 {
            state.images.push(format!(r"D:\示例\图片-{n}.png"))
        }
        ui.refresh(&state);
        assert!(ui.loading_dates && ui.list.is_empty());
        assert_eq!(ui.index, 8);
        let today = crate::native::date(now());
        ui.dates = state.images.iter().map(|p| (p.clone(), today.clone())).collect();
        ui.refresh(&state);
        assert_eq!(ui.index, 8);
        assert_eq!(ui.list.len(), 10000);
        ui.query = "图片-4 png".into();
        ui.refresh(&state);
        assert_eq!(ui.list.len(), 1111);
        assert_eq!(ui.cache.len(), 0);
        assert_eq!(state.images.len(), 10000);
    }
    #[test]
    fn cancel_target_stays_visible_on_a_short_display() {
        let mut s = State { rod_gap: 64, ..State::default() };
        let rod = s.rack().rods[0].clone();
        s.rack_mut().rods.resize(MAX_ROPES, rod);
        for h in [384, 480, 640, 740] {
            let limit = drag_limit(&s, h);
            let cancel = cancel_area(800, limit);
            assert!(cancel.y >= 0 && cancel.y + cancel.h < limit && limit + 55 <= h)
        }
    }

    #[test]
    fn quick_actions_and_status_are_searchable_without_leaking_paths() {
        let mut c = State { shot_actions: [7, 8, 6], ..Default::default() };
        assert_eq!(setting_value(&c, false, Act::ShotActions), "翻译 / 脱敏 / 转表格");
        assert!(changed(&c, false).iter().any(|(a, _)| *a == Act::ShotActions));
        assert!(settings_matches("翻译 脱敏").iter().any(|(_, a, _)| *a == Act::ShotActions));
        assert!(settings_matches("卡顿").iter().any(|(_, a, _)| *a == Act::Diagnostics));
        assert!(settings_matches("编织").iter().any(|(_, a, _)| *a == Act::Go(Page::Themes)));
        c.shot_actions = [1, 2, 3];
        assert!(!changed(&c, false).iter().any(|(a, _)| *a == Act::ShotActions));
        for (_, _, name, _, _) in crate::tools::CARDS {
            assert!(crate::lang::en(name).chars().all(|c| !('\u{4e00}'..='\u{9fff}').contains(&c)), "{name}")
        }
    }
    #[test]
    fn materials_are_searchable_by_display_name() {
        for (id, m) in MATERIALS.iter().enumerate() {
            for query in [m.name, crate::lang::en(m.name)] {
                assert_eq!(find_series(query), theme_location(id), "主题定位错误 {query}");
            }
        }
        for label in MATERIALS.iter().map(|m| m.name).chain(SERIES.iter().map(|v| v.0)) {
            for query in [label, crate::lang::en(label)] {
                let found = settings_matches(query);
                assert!(found.iter().any(|(_, a, _)| *a == Act::Go(Page::Themes)), "{query}");
            }
        }
    }

    #[test]
    fn theme_catalog_preserves_existing_ids_and_fits_window() {
        let previous = [
            "classic",
            "linen",
            "porcelain",
            "color",
            "graphite",
            "wood",
            "steel",
            "rainbow",
            "frost",
            "acrylic",
            "walnut",
            "custom",
        ];
        assert!(MATERIALS.iter().take(previous.len()).map(|v| v.key).eq(previous));
        assert!(MATERIALS.iter().skip(previous.len()).take(5).map(|v| v.key).eq([
            "lantern",
            "sakura",
            "marine",
            "starlight",
            "spring"
        ]));
        let mut ids = HashSet::new();
        let mut keys = HashSet::new();
        assert_eq!(SERIES.len(), 18);
        for (group, &(name, themes)) in SERIES.iter().enumerate() {
            assert_eq!(
                themes.len(),
                match group {
                    0 => 16,
                    2 => 12,
                    3 => 24,
                    8 => 5,
                    14..=17 => 6,
                    _ => 4,
                },
                "{name}"
            );
            assert!(crate::lang::en(name).is_ascii());
            for &id in themes {
                assert!(ids.insert(id) && keys.insert(MATERIALS[id].key), "重复主题 {id}");
                assert_eq!(theme_location(id).0, group);
            }
        }
        assert_eq!(ids.len(), MATERIALS.len());
        let _runtime = Runtime::start().unwrap();
        for folded in [false, true] {
            for dark in [false, true] {
                let mut ui = Ui { page: Page::Themes, series: ALL_SERIES, scale: 1., ..Default::default() };
                let state = State { folded, ..Default::default() };
                let mut canvas = Canvas::new(if folded { 830 - SIDEBAR_FOLD } else { 830 }, 568).unwrap();
                canvas.dark = dark;
                ui.panel(&mut canvas, &state, false, None).unwrap();
                for group in 0..SERIES.len() {
                    assert!(ui.hits.iter().any(|(_, a)| *a == Act::Series(group, 0)));
                }
                let mut samples = HashSet::new();
                let mut cards: Vec<Area> = Vec::new();
                for (i, label) in MATERIALS.iter().map(|m| &m.name).enumerate() {
                    let (group, page) = theme_location(i);
                    if (ui.series, ui.index) != (group, page) {
                        (ui.series, ui.index) = (group, page);
                        ui.panel(&mut canvas, &state, false, None).unwrap();
                        cards.clear();
                    }
                    let a = Act::Theme(i);
                    let r = ui.hits.iter().find(|(_, v)| *v == a).unwrap().0;
                    assert!(r.y >= 112 && r.y + r.h <= 548 && r.x + r.w < canvas.w - 20, "{label}");
                    assert!(
                        cards
                            .iter()
                            .all(|b| b.x >= r.x + r.w || r.x >= b.x + b.w || b.y >= r.y + r.h || r.y >= b.y + b.h),
                        "样卡重叠 {label}"
                    );
                    cards.push(r);
                    assert_eq!(ui.hits.iter().filter(|(_, v)| *v == a).count(), 1);
                    assert_eq!(hit(&ui.hits, r.x + r.w / 2, r.y + r.h / 2), a);
                    let sample = canvas.crop(rect(r.x + 6, r.y + 6, r.w - 12, r.h - 39)).unwrap();
                    assert!(samples.insert(crate::records::fingerprint(&sample)), "主题样卡没有区分度 {label}");
                    assert_ne!(crate::lang::en(label), *label);
                }
            }
        }
    }

    #[test]
    fn solar_terms_title_is_visible_at_largest_font() {
        let _runtime = Runtime::start().unwrap();
        let mut ui = Ui { page: Page::Themes, series: SOLAR_TERMS, scale: 1., ..Default::default() };
        let state = State { font_scale: 115, ..Default::default() };
        let mut page = Canvas::new(830, 568).unwrap();
        let mut reference = Canvas::new(830, 568).unwrap();
        // 与同坐标的宽标签比较像素，截成“二十四…”时即使命中区正常也不能通过。
        for dark in [false, true] {
            page.dark = dark;
            ui.panel(&mut page, &state, false, None).unwrap();
            reference.dark = dark;
            reference.style(state.panel_ink(state.theme), state.font_scale);
            let title = rect(324, 91, 129, 38);
            // 参考底色延伸到裁剪区外，避免矩形边缘抗锯齿被误判成文本差异。
            reference.fill(title.inset(-3), WHITE);
            reference.text("二十四节气", rect(324, 91, 260, 38), 17, INK, true, false);
            assert!(page.crop(title).unwrap().pixels() == reference.crop(title).unwrap().pixels(), "节气标题显示不全");
        }
    }

    #[test]
    fn charm_sheet_covers_each_added_theme_without_bleeding() {
        let _runtime = Runtime::start().unwrap();
        let sheet = charm_sheet().unwrap();
        let mut stamps = HashSet::new();
        // SVG 的填色和图案共享标识空间。重复标识会令渐变悄悄变成透明。
        let svg = include_str!("../assets/charms.svg");
        let mut ids = HashSet::new();
        for id in svg.split(" id=\"").skip(1).filter_map(|s| s.split('"').next()) {
            assert!(ids.insert(id), "挂饰标识重复 {id}");
        }
        // 每款通过素材名和编号双重校对，避免图集重排后预览显示了相邻属相。
        let names: Vec<_> = svg
            .lines()
            .filter_map(|line| line.trim_start().strip_prefix("<g id=\"").and_then(|v| v.split('"').next()))
            .collect();
        assert_eq!(names.len(), 190);
        assert_eq!((sheet.w, sheet.h), (960, 1824));
        assert_eq!(&names[104..109], &["bell", "leaf", "pixel-star", "film-strip", "gem"]);
        let mut used = HashSet::new();
        for (index, parts) in CHARMS.iter().enumerate() {
            let mut unique = HashSet::from([index]);
            for &part in parts {
                assert!(
                    (part as usize) < names.len() && unique.insert(part as usize),
                    "挂饰无效或重复 {}",
                    names[index]
                );
                used.insert(part as usize);
            }
        }
        used.extend(VINE_CHARMS);
        assert!((CHARMS.len()..names.len()).all(|k| used.contains(&k)), "有配件未参与主题");
        for (offset, name) in names.into_iter().enumerate() {
            let mut preview = Canvas::new(96, 96).unwrap();
            let i = SPRING + 1 + offset;
            if let Some(material) = MATERIALS.get(i) {
                assert_eq!(name, material.key);
                charm(&mut preview, Some(&sheet), offset, rect(0, 0, 96, 96));
            } else {
                let cell = offset as i32;
                preview = sheet.crop(rect(cell % 10 * 96, cell / 10 * 96, 96, 96)).unwrap();
            }
            let opaque = preview.pixels().iter().filter(|&&px| px >> 24 > 100).count();
            assert!(opaque > 1250, "{name} 的挂饰不完整 {opaque}");
            assert!(stamps.insert(crate::records::fingerprint(&preview)), "重复图案 {name}");
            assert!(
                preview
                    .pixels()
                    .iter()
                    .enumerate()
                    .all(|(i, &p)| { (1..95).contains(&(i % 96)) && (1..95).contains(&(i / 96)) || p == 0 }),
                "图形越过相邻格 {name}"
            );
        }
    }

    #[test]
    fn searches_land_on_the_right_page_and_ink_keeps_contrast() {
        assert_eq!(find_series("春节"), (1, 0));
        assert_eq!(find_series("跟随四季"), (13, 0));
        assert_eq!(find_series("像素冒险"), (8, 0));
        for word in ["超级马里奥", "super mario"] {
            assert_eq!(find_series(word), (ALL_SERIES, 0));
        }
        assert_eq!(find_series("蘑菇远征"), theme_location(115));
        for word in ["金币", "绿管", "砖块"] {
            assert!(settings_matches(word).iter().any(|(_, a, _)| *a == Act::Go(Page::Themes)));
            assert_eq!(find_series(word), theme_location(PIXEL_TRAIL));
        }
        assert_eq!(find_series("十二生肖"), (2, 0));
        assert_eq!(find_series("大雪"), (3, 1));
        assert_eq!(find_series("春分纸鸢"), (3, 0));
        assert_eq!(find_series("Snowman"), (3, 1));
        assert_eq!(find_series("光面"), (ALL_SERIES, 0));
        assert_eq!(theme_location(SPRING), (1, 0));
        let _runtime = Runtime::start().unwrap();
        let mut sample = Canvas::new(12, 12).unwrap();
        for m in MATERIALS {
            for dark in [false, true] {
                sample.dark = dark;
                sample.style(m.ink, 100);
                sample.fill(rect(0, 0, 12, 12), BLUE);
                let surface = sample.pixels()[78];
                let l = |shift: u32| {
                    let x = ((surface >> shift) & 255) as f32 / 255.;
                    if x <= 0.04045 {
                        x / 12.92
                    } else {
                        ((x + 0.055) / 1.055).powf(2.4)
                    }
                };
                let contrast = 1.05 / (0.05 + l(16) * 0.2126 + l(8) * 0.7152 + l(0) * 0.0722);
                assert!(contrast >= 4.5, "{} 深色={dark} 白字对比度 {contrast}", m.name);
            }
        }
    }

    #[test]
    fn minimal_cord_has_a_single_ink_and_no_material_highlights() {
        let _runtime = Runtime::start().unwrap();
        let mut s = State { theme: SPRING, minimal_rack: true, ..Default::default() };
        let mut ui = Ui { page: Page::Rack, scale: 1., ..Default::default() };
        let mut frame = Canvas::new(1280, 320).unwrap();
        for id in [SPRING, 7, 6, 115] {
            s.theme = id;
            ui.rack(&mut frame, &s, 1280, 320).unwrap();
            let thickness = frame.pixels().as_chunks::<1280>().0.iter().filter(|row| row[260] >> 24 > 48).count();
            assert!((1..=6).contains(&thickness), "极简绳线出现额外装饰 {id} {thickness}");
        }
        assert!(settings_matches("悬停居中预览").iter().any(|v| v.1 == Act::Switch(6)));
        assert!(settings_matches("文件预览").iter().any(|v| v.1 == Act::PreviewMode));
    }

    #[test]
    fn spring_cord_decorates_free_space_and_preserves_drop_targets() {
        let _runtime = Runtime::start().unwrap();
        let mut s = State::default();
        for query in ["春节", "新春", "灯笼", "福字", "lunar new year"] {
            assert!(settings_matches(query).iter().any(|(_, a, _)| *a == Act::Go(Page::Themes)), "{query}");
        }
        for i in 0..CAPACITY {
            let item = Item::Link(format!("https://example.invalid/{i}"));
            s.rack_mut().place(item, 0, i);
        }
        let all = s.rack().rods[0].items.clone();
        let mut ui = Ui { page: Page::Rack, scale: 1., ..Default::default() };
        for (w, n) in [(460, 0), (560, 2), (960, 12), (1280, 2), (1920, 0), (1920, CAPACITY)] {
            s.rack_mut().rods[0].items = all[..n].to_vec();
            let mut frame = Canvas::new(w, 350).unwrap();
            s.theme = 1;
            ui.rack(&mut frame, &s, w, 350).unwrap();
            let standard = ui.hits.clone();
            let slots = ui.order_x.clone();
            for id in [18, 20, 24, 32, 55, 65, 72, 87, 91, 92, 93, 94, 95, PIXEL_TRAIL, SPRING] {
                s.theme = id;
                ui.rack(&mut frame, &s, w, 350).unwrap();
                assert_eq!(ui.hits, standard, "装饰改变了点击区 {w} {n} {id}");
                assert_eq!(ui.order_x, slots, "装饰改变了排序位置");
            }
            if n == 2 && w == 1280 {
                let red = |p: u32| p >> 24 > 200 && (p >> 16) & 255 > 175 && (p >> 8) & 255 < 90 && p & 255 < 90;
                let count = |frame: &Canvas| {
                    frame
                        .pixels()
                        .chunks_exact(w as usize)
                        .skip(54)
                        .take(65)
                        .map(|line| line[154..400].iter().filter(|&&p| red(p)).count())
                        .sum::<usize>()
                };
                assert!(count(&frame) > 150, "空位应展示红色挂饰");
                s.minimal_rack = true;
                ui.rack(&mut frame, &s, w, 350).unwrap();
                assert_eq!(count(&frame), 0, "极简模式不显示灯笼");
                s.minimal_rack = false;
            }
        }
    }

    #[test]
    fn themed_rack_uses_main_and_companion_art_on_both_open_and_crowded_rods() {
        let _runtime = Runtime::start().unwrap();
        let mut ui = Ui { page: Page::Rack, scale: 1., ..Default::default() };
        let mut s = State::default();
        let (w, h) = (1280, 360);
        let mut frame = Canvas::new(w, h).unwrap();
        for i in 0..4 {
            s.rack_mut().place(Item::Link(format!("https://example.invalid/{i}")), 0, i);
        }
        ui.rack(&mut frame, &s, w, h).unwrap();
        let hits = ui.hits.clone();
        let order = ui.order_x.clone();
        let mut prints = HashSet::new();
        for (id, material) in MATERIALS.iter().enumerate().skip(SPRING + 1) {
            s.theme = id;
            ui.rack(&mut frame, &s, w, h).unwrap();
            assert_eq!(ui.hits, hits);
            assert_eq!(ui.order_x, order);
            // 跨过绳线底部，只统计吊坠实体。四挂件时左端至少有三组独立图形。
            let part = frame.crop(rect(148, 41, 172, 75)).unwrap();
            let mut active = false;
            let mut groups = 0;
            let pixels = part.pixels();
            for x in 0..part.w as usize {
                let filled = pixels.chunks_exact(part.w as usize).filter(|line| line[x] >> 24 > 100).count() >= 4;
                if filled && !active {
                    groups += 1;
                }
                active = filled;
            }
            assert!(groups >= 3, "空闲端挂饰不足 {} {groups}", material.name);
            assert!(prints.insert(crate::records::fingerprint(&part)), "主题图形重复 {}", material.name);
        }
        for i in 4..16 {
            s.rack_mut().place(Item::Link(format!("https://example.invalid/{i}")), 0, i);
        }
        s.theme = SEASONS[2];
        ui.rack(&mut frame, &s, w, h).unwrap();
        let cards = ui.hits.clone();
        let x = ui.order_x[0].2;
        let y = height(s.theme, 0, x as f32 / w as f32, 0.5, 0., s.spacing()) as i32;
        let badge = rect(x - 10, y - 9, 20, 17);
        let count = |pic: &Canvas| pic.pixels().iter().filter(|&&px| px >> 24 > 170).count();
        assert!(count(&frame.crop(badge).unwrap()) > 240, "满架夹口应保留主题图案");
        let between = (x + ui.order_x[1].2) / 2;
        let gap = rect(between - 8, y + 9, 16, 24);
        assert!(count(&frame.crop(gap).unwrap()) >= 40, "两卡之间应保留配件");
        s.minimal_rack = true;
        ui.rack(&mut frame, &s, w, h).unwrap();
        assert_eq!(
            ui.hits.iter().filter(|(_, a)| matches!(a, Act::Card(..))).count(),
            cards.iter().filter(|(_, a)| matches!(a, Act::Card(..))).count()
        );
        assert_eq!(count(&frame.crop(gap).unwrap()), 0, "极简模式不能残留配件");
    }

    #[test]
    fn spring_does_not_cover_the_visible_part_of_rear_cards() {
        let _runtime = Runtime::start().unwrap();
        let mut s = State { theme: SPRING, ..Default::default() };
        let first = s.rack().rods[0].clone();
        s.rack_mut().rods.resize(3, first);
        for row in 0..3 {
            for i in 0..3 {
                s.rack_mut().place(Item::Link(format!("https://example.invalid/{row}/{i}")), row, i);
            }
        }
        let mut ui = Ui { page: Page::Rack, row: 1, scale: 1., ..Default::default() };
        let mut frame = Canvas::new(1280, 360).unwrap();
        ui.rack(&mut frame, &s, 1280, 360).unwrap();
        let mut checked = 0;
        let pixels = frame.pixels();
        // 只检查露出的缩略图内部。三排交错后，后排最后一张会出现在前排右端以外。
        for &(reg, action) in &ui.hits {
            if !matches!(action, Act::Card(2, _)) {
                continue;
            }
            for y in reg.y + 6..reg.y + reg.h - 5 {
                for x in reg.x + 6..reg.x + reg.w - 5 {
                    if hit(&ui.hits, x, y) != action {
                        continue;
                    }
                    let pixel = pixels[(1280 * y + x) as usize];
                    assert!(
                        !((pixel >> 16) & 255 > 180 && (pixel >> 8) & 255 < 96 && pixel & 255 < 90),
                        "红灯笼遮住后排 {x} {y}"
                    );
                    checked += 1;
                }
            }
        }
        assert!(checked > 200);
    }

    #[test]
    fn decorated_cords_share_fixed_anchors_and_drop_geometry() {
        let _runtime = Runtime::start().unwrap();
        let mut s = State::default();
        for n in 0..2 {
            s.rack_mut().rods.push(Rod {
                marker: None,
                name: format!("样本{n}"),
                rule: String::new(),
                items: vec![],
                pull_locked: false,
                collapsed: false,
            })
        }
        for row in 0..3 {
            let it = Item::Note(s.add_text(format!("合成便签{row}")).unwrap());
            s.rack_mut().place(it, row, 0);
        }
        let mut ui = Ui { page: Page::Rack, scale: 1., ..Default::default() };
        let mut canvas = Canvas::new(1220, 356).unwrap();
        for id in [1, 12, 13, 14, 15, SPRING, 19, 20, 31, 32, 50, 63, 70, 74, 78, 86, 91] {
            s.theme = id;
            s.validate().unwrap();
            let mut first = Vec::new();
            for active in 0..3 {
                ui.row = active;
                ui.rack(&mut canvas, &s, 1220, 356).unwrap();
                let anchors: Vec<_> = (0..3)
                    .map(|n| {
                        let r = ui.hits.iter().find(|(_, a)| *a == Act::Card(n, 0)).unwrap().0;
                        (r.x + r.w / 2, r.y - 8)
                    })
                    .collect();
                if active == 0 {
                    first = anchors.clone()
                } else {
                    assert_eq!(anchors, first)
                }
                for (i, &(x, y)) in anchors.iter().enumerate() {
                    assert_eq!(drop_row(1220, 1., id, 3, x, y, s.spacing()), Some(i));
                }
                for action in [Act::Go(Page::Images), Act::Go(Page::Texts), Act::Go(Page::Tools)] {
                    let r = ui.hits.iter().find(|(_, a)| *a == action).unwrap().0;
                    let x = r.x + r.w / 2;
                    let y = height(id, s.rack().default, x as f32 / 1220., 0.5, 0., s.spacing()).round() as i32;
                    assert!(r.hit(x, y), "挂钩与杆线错位");
                }
            }
        }
    }

    #[test]
    fn rack_dock_stays_clear_of_cards_with_every_visibility_combination() {
        let _rt = Runtime::start().unwrap();
        let mut s = State { min: 126, max: 180, zoom: 50, ..Default::default() };
        for n in 0..18 {
            s.rack_mut().place(Item::Link(format!("https://example.invalid/{n}")), 0, n);
        }
        let mut ui = Ui { page: Page::Rack, scale: 1., lift: 1., ..Default::default() };
        let mut frame = Canvas::new(1280, 330).unwrap();
        for w in [460, 640, 760, 1280] {
            for mask in 0..8 {
                s.basket = mask & 1 != 0;
                s.envelope = mask & 2 != 0;
                s.toolbox = mask & 4 != 0;
                for offset in [0, 58, 127, 365, 10000] {
                    ui.offset = offset;
                    ui.hovered = Some((0, 3));
                    ui.rack(&mut frame, &s, w, 330).unwrap();
                    let pencil = ui.hits.iter().find(|(_, act)| *act == Act::Note);
                    assert_eq!(pencil.is_some(), s.envelope);
                    if let Some(&(b, _)) = pencil {
                        assert!(b.x >= 0 && b.x + b.w <= w && b.y >= 0);
                        let (x, y) = (b.x + b.w / 2, b.y + b.h / 2);
                        assert_eq!(hit(&ui.hits, x, y), Act::Note);
                        assert_eq!(ui.row_at(&s, x, y, w), None);
                    }
                    for (on, page) in [(s.basket, Page::Images), (s.envelope, Page::Texts), (s.toolbox, Page::Tools)] {
                        let a = Act::Go(page);
                        let icons: Vec<_> = ui.hits.iter().filter(|(_, act)| *act == a).collect();
                        assert_eq!(icons.len(), on as usize);
                        if let Some((r, _)) = icons.first() {
                            assert!(r.x >= 0 && r.x + r.w <= w);
                            assert_eq!(hit(&ui.hits, r.x + r.w / 2, r.y + r.h / 2), a);
                            for (b, item) in &ui.hits {
                                if b.h > 0 && matches!(item, Act::Card(..)) {
                                    assert!(
                                        b.x + b.w <= r.x,
                                        "宽 {w} 组合 {mask} 偏移 {offset} 挂件 {b:?} 遮挡 {a:?} {r:?}"
                                    );
                                }
                            }
                        }
                    }
                    assert!(
                        ui.hits.iter().any(|(r, a)| r.h > 0 && matches!(a, Act::Card(..))),
                        "窗口过窄时没有可见挂件"
                    );
                }
            }
        }
    }

    #[test]
    fn drop_position_is_physical() {
        for (x, dpi) in [(640, 1.), (960, 1.5), (1280, 2.)] {
            let w = x * 2;
            for theme in 0..MATERIALS.len() {
                let y = height(theme, 1, 0.5, 0.5, 0., (29, 36));
                for offset in [-10., 0., 10.] {
                    assert_eq!(drop_row(w, dpi, theme, 3, x, ((y + offset) * dpi).round() as i32, (29, 36)), Some(1))
                }
                assert_eq!(drop_row(w, dpi, theme, 3, x, ((y + 14.) * dpi).round() as i32, (29, 36)), None);
                assert_eq!(drop_row(w, dpi, theme, 3, -1, 0, (29, 36)), None);
                assert_eq!(drop_row(w, dpi, theme, 3, w, 0, (29, 36)), None)
            }
        }
    }
}
