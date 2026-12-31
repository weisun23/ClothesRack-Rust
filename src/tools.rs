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

pub(crate) mod batch;
pub(crate) mod convert;
mod flow;
pub(super) mod icons;
mod lan;
pub(crate) mod session;
mod sheet;
mod translate;

const GROUPS: [&str; 8] =
    ["常用工具", "我的收藏", "开发工具", "文本处理", "编码转换", "日常工具", "图像与屏幕", "系统工具"];
pub(super) const DOCK_TOOLS: &[usize] = &[2, 3, 4, 18, 41, 53, 63, 79, 83, 109, 113, 120, 121, 128];
const PICKS: [usize; 12] = [18, 40, 41, 24, 22, 53, 19, 38, 27, 13, 25, 26];
/// 顺序用于保存收藏。图标、名称、用途和搜索别名同时供目录与工作区使用。
pub(super) const CARDS: [(usize, &str, &str, &str, &str); 139] = [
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
    (5, "=", "计算与历史", "四则、括号、幂和余数，保留本次窗口历史", "calc calculator 算式"),
    (2, "{}", "JSON 树", "展开层级、筛选节点并提取字段", "tree pointer filter 查找"),
    (2, "±", "JSON 结构对比", "按字段路径查看增删和修改，忽略对象键顺序", "diff json compare"),
    (2, "J", "Java 转 JSON", "从 Java 实体字段生成示例，可继续转 TS", "java bean dto model"),
    (2, "Y", "YAML 与 JSON", "本机双向转换，缩进与类型校验", "yaml yml json"),
    (2, "◷", "Cron 表达式", "解析计划并预览执行时间，也可按周期生成", "crontab cron 定时"),
    (2, "SQL", "批量生成 SQL", "从 CSV、TSV 或 JSON 生成插入语句", "insert table excel"),
    (2, "X", "Excel 转 JSON", "本地读取 XLSX，指定表名或默认首张", "xlsx excel import"),
    (2, "X", "JSON 转 Excel", "预览表格，另存为 XLSX，公式按文字写入", "xlsx excel export"),
    (3, "M", "Markdown 预览", "本机排版、任务列表、代码块与纯文本", "md markdown"),
    (3, "▤", "Markdown 表格", "TSV、CSV 和 Markdown 表格互转与对齐", "md table"),
    (3, "繁", "简繁转换", "使用 Windows 本地字表转换简体和繁体", "zh chinese 繁体"),
    (3, "ab", "批量替换", "依次应用多组替换，支持变更预览", "replace batch"),
    (6, "64", "图片转 Base64", "识别图片格式，生成 Data URL 和纯编码", "data uri base64"),
    (5, "◷", "跨时区换算", "输入城市与当地时间，自动处理夏令时", "timezone utc tz"),
    (5, "D", "倒数日", "按日期查看还有多久或已过去几天", "countdown days"),
    (5, "✓", "便签与待办", "快速记录、勾选待办，主动保存到文字信封", "todo note 任务"),
    (6, "↔", "屏幕尺子", "透明桌面标尺，拖动测量像素与距离", "ruler pixel"),
    (7, "Aa", "批量重命名", "先看新旧名称，冲突时保留原件", "rename batch"),
    (7, "±", "文件夹对比", "按相对路径、大小和内容比较两个目录", "compare directory folder"),
    (7, "↔", "大文件拆分", "按指定大小生成分片和校验清单", "split chunk"),
    (7, "↵", "文件合并", "按清单核对分片并生成新文件", "merge parts join"),
    (6, "KB", "定量压缩", "指定最大 KB 数，自动调整质量与长边", "jpeg size compress"),
    (6, "W", "批量水印", "在图片副本上添加文字、日期或文件名", "watermark"),
    (6, "▦", "九宫格切图", "按原始像素划分九张有序 PNG", "crop grid"),
    (6, "◫", "截图工程", "继续编辑保存的选区与标注，回看历史步骤", "project history 继续编辑"),
    (7, "▤", "存储管理", "查看磁盘用量、无引用截图、相似图和回收站", "disk storage 清理"),
    (7, "⌕", "快捷启动", "快速查找工具、标签、记录和计算结果", "launcher search 搜索"),
    (3, "T", "文字模板", "用变量生成多份文本，也能复用常用模板", "variables template"),
    (6, "✎", "多图标注", "将第一张的标注等比应用到多张副本", "annotate batch"),
    (2, "JWT", "JWT 查看", "读取头部、载荷和到期时间，不验证签名", "claims exp token"),
    (2, "{}", "JSON Schema", "按 Schema 校验数据或从样例生成 Schema", "schema validate 数据结构"),
    (2, "{…}", "JSON 模拟数据", "按字段规则批量生成测试数据", "mock 模板 随机"),
    (2, "≡", "堆栈整理", "还原转义换行，提取调用链和异常原因", "java stacktrace exception"),
    (2, "LOG", "日志分析", "按级别统计、筛选日志和聚合重复错误", "log level error"),
    (2, "J", "SQL 转 Java", "解析建表语句并生成实体、字段和注释", "sql ddl bean"),
    (2, "DDL", "建表语句解析", "查看列名、类型、主键和允许空值", "table create sql"),
    (2, "?", "SQL 参数填充", "预览位置或命名参数替换，不执行 SQL", "sql jdbc params prepared"),
    (2, "M", "MyBatis 转 SQL", "读取映射、展开条件和集合，输出 SQL", "mapper xml sql"),
    (3, "↕", "大文本分割", "按行、字符或空行分组，支持大文件导出", "split lines chunks"),
    (3, "Ⅱ", "按列提取", "按列号或标题提取，支持换序及引号", "columns csv tsv"),
    (3, "≋", "文本过滤", "按关键词或正则保留或排除行", "filter grep"),
    (3, "拼", "中文转拼音", "转换全拼或首字母，保留非中文内容", "pinyin chinese"),
    (4, "Aa", "文件编码", "检测常见文本编码，预览和转换编码", "encoding charset GBK UTF-8"),
    (6, "SVG", "SVG 预览", "离线绘制矢量图并导出透明 PNG", "svg png vector"),
    (6, "ICO", "生成图标", "一张图片生成 Windows 多尺寸图标", "icon ico favicon"),
    (6, "◩", "图片去背景", "从边缘或角点移除相近背景色", "透明 抠图 background"),
    (6, "GIF", "GIF 拆帧", "查看帧时长和画面，导出合成后的透明 PNG", "gif frames"),
    (7, "ZIP", "ZIP 压缩解压", "选择文件和目录打包或解压到新目录", "archive zip"),
    (7, "≡", "重复文件查找", "按大小和内容查重，只列出相同文件", "duplicate checksum"),
    (7, "Σ", "文件夹统计", "查看文件数、目录大小与类型分布", "file size directory"),
    (7, "Aa", "文件名提取", "提取名称、路径或扩展名，批量复制", "file name list"),
    (7, "↗", "文件中转站", "汇总多处文件，分类复制、打包或拖出", "file collect staging"),
    (5, "25", "番茄钟", "专注与休息交替，支持暂停和跳过", "pomodoro timer"),
    (5, "月", "日历", "查看月份、星期和年内序号", "calendar 月历"),
    (5, "日", "工作日计算", "计算周一至周五，支持自定义补班和放假", "weekday business"),
    (5, "组", "随机分组", "均衡随机分队或按每队人数分组", "random teams"),
    (5, "¥", "简易记账", "输入收支明细，按月或分类合计", "expense ledger"),
    (2, "→", "工具组合", "串联文本、表格、提字和图片任务", "pipeline workflow 流程"),
    (6, "表", "截图转表格", "识别表格、校对行列并导出 Excel", "table ocr xlsx"),
    (6, "译", "截图翻译", "本机词库或自定义翻译服务，对照和覆盖", "translate OCR"),
    (6, "REC", "屏幕录制", "区域、窗口或全屏录制，保存 MP4 或 GIF", "record recorder video"),
    (6, "光", "演示聚光灯", "突出显示指针附近区域，滚轮调整", "spotlight"),
    (6, "笔", "演示画笔", "在屏幕上绘制、擦除和撤销", "pen draw"),
    (6, "＋", "局部放大镜", "跟随鼠标放大局部内容，滚轮缩放", "magnifier"),
    (5, "贴", "桌面便签", "待办、提醒、颜色和 Markdown", "sticky note"),
    (6, "剪", "录屏裁剪", "调整录制片段起止时间和画面范围", "trim mp4 gif"),
    (7, "⇄", "局域网传输", "双方配对后发送文件，手动开启接收", "LAN WiFi 互传 接收 发送"),
    (3, "声", "录音转文字", "选择 WAV 文件，使用 Windows 本机听写", "audio wav voice speech 语音 转写"),
    (7, "键", "键位直达", "按场景绑定常用工具、应用和挂件", "keys launch 热键 启动"),
    (7, "贴", "剪贴板浮窗", "搜索、管理、连续取用最近的内容", "clipboard clips 粘贴"),
    (5, "日", "提醒与待办", "查看便签待办、日历和挂件提醒", "agenda clock 日程"),
    (7, "时", "临时防休眠", "仅在指定时段内保持系统唤醒", "awake keep awake 电源"),
    (3, "记", "随手记", "写图文便签，也可选择系统语音输入", "memo speech 笔记 语音"),
    (7, "字", "实时字幕", "打开 Windows 实时字幕，首次使用可能需要语言包", "caption audio 字幕翻译"),
    (7, "☷", "智能挂杆", "配置当前场景的动态内容", "smart shelf 今天 收藏"),
    (7, "⌁", "自动化与触发角", "选择应用、时间和显示器规则", "automation corners"),
    (7, "◎", "内存与缓存", "查看内存占用并回收空闲缓存", "memory performance"),
];

/// 相同工具的处理方向放在编辑区上方切换，操作编号与工具箱中的顺序无关。
fn modes(id: usize) -> &'static [&'static str] {
    match id {
        121 => &["译为中文", "译为英语"],
        91 => &["载荷", "头部", "全部"],
        92 => &["校验", "生成结构"],
        93 => &["对象数组", "逐行 JSON"],
        94 => &["格式化", "根因", "调用帧"],
        95 => &["概览", "筛选", "聚类"],
        96 => &["实体类", "record", "MyBatis"],
        97 => &["字段表", "JSON", "Markdown"],
        98 => &["位置参数", "命名参数"],
        99 => &["预览 SQL", "占位符"],
        100 => &["按行", "按字符", "空行分段"],
        101 => &["制表符", "CSV", "空白"],
        102 => &["包含", "排除", "正则", "排除正则"],
        103 => &["全拼", "首字母", "大写首字母", "带声调"],
        104 => &["自动识别", "UTF-8", "GB18030", "UTF-16LE", "Big5"],
        105 => &["原色", "白底", "深色"],
        106 => &["多尺寸", "桌面", "网站"],
        107 => &["边缘", "左上角", "白底"],
        109 => &["压缩", "解压"],
        111 => &["按子目录", "按类型", "按大小"],
        112 => &["完整名称", "无扩展名", "完整路径", "扩展名"],
        113 => &["原名复制", "分类复制", "ZIP 打包", "批量改名"],
        115 => &["月历", "日期信息"],
        116 => &["区间工作日", "推算日期"],
        117 => &["按组数", "按人数"],
        118 => &["分类汇总", "月度汇总", "流水", "CSV"],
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
        62 => &["树形查看", "搜索节点", "字段提取"],
        63 => &["全部变化", "仅新增", "仅删除", "仅修改"],
        64 => &["JSON 样例", "转 TypeScript"],
        65 => &["YAML → JSON", "JSON → YAML"],
        66 => &["解析", "每天", "工作日", "每周", "每月", "每隔几分钟"],
        67 => &["CSV", "TSV", "JSON"],
        70 => &["预览", "纯文本", "大纲", "代码高亮"],
        71 => &["TSV → MD", "CSV → MD", "MD → TSV", "格式对齐"],
        72 => &["简转繁", "繁转简"],
        73 => &["按顺序替换", "忽略大小写", "仅统计"],
        74 => &["Data URL", "Base64"],
        75 => &["本地时间", "当前时刻"],
        76 => &["距今天", "指定起点"],
        77 => &["全部待办", "未完成", "已完成", "便签原文"],
        79 => &["另存副本", "原地改名"],
        80 => &["按内容", "仅大小"],
        83 => &["仅图片", "图片和 ZIP"],
        84 => &["右下白色", "右下深色", "居中", "平铺"],
        89 => &["展开模板", "变量清单"],
        _ => &[],
    }
}

fn options(id: usize, mode: usize) -> (&'static str, &'static str) {
    match id {
        93 => ("条数", ""),
        95 => ("关键词（可选）", ""),
        96 => ("类名（可选）", ""),
        100 if mode == 2 => ("", ""),
        100 => (if mode == 1 { "每段字符" } else { "每段行数" }, ""),
        101 => ("列号或标题", ""),
        102 => ("关键词或正则", ""),
        103 => ("分隔符（可选）", ""),
        105 => ("长边像素", ""),
        107 => ("容差 0～255", ""),
        113 => ("命名规则", ""),
        116 => ("结束日期或天数", "放假日期和 +补班日期"),
        117 => ("数量", ""),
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
        62 if mode != 0 => (if mode == 1 { "字段或值" } else { "路径" }, ""),
        66 => (
            if mode == 3 {
                "星期 0～6"
            } else if mode == 4 {
                "几号"
            } else {
                "预览时区"
            },
            if mode == 3 || mode == 4 { "预览时区" } else { "" },
        ),
        67 => ("目标表名", ""),
        68 | 69 => ("工作表名", ""),
        75 => ("来源时区", "目标时区"),
        76 if mode == 1 => ("起始日期", ""),
        89 if mode == 0 => ("变量 JSON", ""),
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
        66 | 75 => ("", "Asia/Shanghai"),
        67 => ("", "orders"),
        93 => ("", "5"),
        100 => ("", "100"),
        101 => ("", "1"),
        103 => ("", " "),
        105 => ("", "1024"),
        107 => ("", "35"),
        113 => ("", "{文件名}-{序号}"),
        117 => ("", "2"),
        69 => ("", "Sheet1"),
        79 => ("", "{文件名}-{序号}"),
        81 => ("", "100"),
        83 => ("", "300"),
        84 => ("", "{日期}"),
        89 => ("", "{}"),
        _ => ("", ""),
    }
}

/// 示例仅在明确点击后填入，不在窗口创建时查看剪贴板。
fn sample(id: usize, m: usize) -> (&'static str, &'static str, &'static str) {
    match id {
        12 if m==3=>(r#"{"hello":"文字"}"#,"",""),
        20 if m>=2=>("100\n2.5\n-8\n16\n0","", ""),
        13..=17 | 20 | 49 | 50 => ("上海\nClothesRack\n\n  日常工具  \nShanghai\n上海\n日常工具\nclothesrack","1",""),
        18 | 36 | 37 | 60 => (concat!(r#"{"project":"晾衣架","version":""#, env!("CARGO_PKG_VERSION"), r#"","offline":true,"tools":[{"name":"JSON","category":"开发","favorite":true},{"name":"二维码","category":"日常","favorite":false}],"count":2}"#),if id==36 {"$.tools[0].name"} else {"Root"},""),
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
        61 => ("(156+84) * 0.85","",""),
        62 => (r#"{"service":{"name":"晾衣架","port":8080},"items":[{"name":"图片"},{"name":"文字"}]}"#,if m==2 {"$.items[*].name"}else if m==1 {"name"}else{""},""),
        63 => (r#"{"name":"v1","timeout":60,"old":true}"#,r#"{"name":"v2","timeout":60,"new":true}"#,""),
        64 => ("public class Sample {\n    private String name;\n    private Long id;\n    private List<String> tags;\n}","",""),
        65 if m==0 => ("service:\n  name: 晾衣架\n  enabled: true\n  ports: [8000, 8001]","",""),
        65 => (r#"{"service":{"name":"晾衣架","enabled":true}}"#,"",""),
        66 => (match m {0=>"0 30 9 * * MON-FRI",5=>"15",_=>"09:30"},if matches!(m,3|4) {"1"}else{"Asia/Shanghai"},"Asia/Shanghai"),
        67 => (match m {0=>"id,name\n1,Shanghai\n2,O'Brien",1=>"id\tname\n1\t上海",_=>r#"[{"id":1,"name":"上海"},{"id":2,"name":"杭州"}]"#},"orders",""),
        69 => (r#"[{"城市":"上海","销量":128,"在售":true},{"城市":"杭州","销量":95,"在售":false}]"#,"城市",""),
        70 => ("# 版本检查\n\n**本周** 的准备工作\n\n- [x] 完成开发\n- [ ] 整理发布说明\n\n## 说明\n\n> 仅在本机预览\n\n```rust\nlet ok = true;\n```","",""),
        71 => (match m {0=>"名称\t数量\n图片\t18\n文字\t52",1=>"名称,数量\n图片,18\n文字,52",_=>"| 名称 | 数量 |\n| --- | ---: |\n| 图片 | 18 |\n| 文字 | 52 |"},"",""),
        72 => (if m==0 {"简体中文与繁体转换测试"}else{"簡體中文與繁體轉換測試"},"",""),
        73 => ("北京、上海、北京","北京 => 杭州\n上海 => 成都",""),
        75 => ("2026-12-26 09:30","Asia/Shanghai","Europe/London, America/New_York, Asia/Tokyo"),
        76 => ("元旦 2027-01-01\n发布日 2027-01-15","2026-12-26",""),
        77 => ("[ ] 整理今日截图\n[x] 完成报表\n[ ] 写下明天的计划","",""),
        89 => ("{{日期}}，{{姓名}}，请确认第 {{序号}} 份记录。",r#"[{"姓名":"小林"},{"姓名":"小高"}]"#,""),
        91=>("eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJkZW1vIiwiZXhwIjoxODkzNDU2MDAwfQ.ZGVtbw","",""),
        92=>("{\"title\":\"晾衣架\",\"count\":4}","{\"type\":\"object\",\"required\":[\"title\"],\"properties\":{\"title\":{\"type\":\"string\"},\"count\":{\"type\":\"integer\",\"minimum\":0}}}",""),
        93=>("{\"id\":\"@序号\",\"城市\":\"@选择(杭州|北京|上海)\",\"名称\":\"用户{{序号}}\",\"数量\":\"@整数(1,100)\",\"有效\":\"@布尔\",\"编号\":\"@UUID\"}","5",""),
        94=>("java.lang.IllegalStateException: failure\\n at example.Handler.open(Handler.java:23)\\nCaused by: java.io.IOException: timeout\\n at example.Loader.run(Loader.java:8)","",""),
        95=>("08:21:00 INFO 服务就绪\n08:21:05 WARN 等待响应 328 ms\n08:22:30 ERROR 连接失败 404\n08:23:09 ERROR 连接失败 502","ERROR",""),
        96=>("CREATE TABLE order_line (\n  id BIGINT PRIMARY KEY,\n  product_name VARCHAR(80) NOT NULL COMMENT '商品名',\n  created_at DATETIME,\n  amount DECIMAL(12,2)\n);","OrderLine",""),
        97=>("CREATE TABLE sample (id INT NOT NULL, note varchar(120), amount DECIMAL(13,2), PRIMARY KEY (id));","",""),
        98 if m==1=>("SELECT * FROM orders WHERE id = :id AND city = :city",r#"{"id":27,"city":"西安"}"#,""),
        98=>("SELECT * FROM orders WHERE id = ? AND city = ? AND missing IS NULL","[27, \"西安\"]",""),
        99=>("<select id=\"byId\">\n SELECT * FROM product\n <where>\n <if test=\"name != null\"> AND name = #{name} </if>\n AND id IN <foreach item=\"id\" collection=\"ids\" open=\"(\" close=\")\" separator=\",\">#{id}</foreach>\n </where>\n</select>","{\"name\":\"样品\",\"ids\":[2,5,7]}",""),
        100=>("第一行\n第二行\n第三行\n第四行\n\n下一段","2",""),
        101 if m==1=>("城市,人数,分类\n武汉,42,研发\n上海,38,设计","分类,城市",""),
        101=>("城市\t人数\t分类\n武汉\t42\t研发\n上海\t38\t设计","分类,城市",""),
        102=>("北京 研发\n广州 设计\n上海 研发","研发",""),
        103=>("晾衣架 · 上海 2027"," ",""),
        115=>("2026-12-27","",""),
        116 if m==1=>("2026-12-21","5","2026-12-25,+2026-12-26"),
        116=>("2026-12-21","2026-12-31","2026-12-25,+2026-12-26"),
        117=>("小林\n小周\n小许\n小陈\n小李\n小王","3",""),
        119=>("  上海  \n 北京\n 上海","修剪\n去重",""),
        120=>("城市\t金额\n武汉\t230","", ""),
        121=>("Settings\nOpen file","", ""),
        118=>("2026-12-01\t工资\t8000\t月初\n2026-12-04\t餐饮\t-29.80\t午餐\n2026-12-04\t交通\t-6\t地铁\n2026-12-10\t餐饮\t-55.20\t晚餐","",""),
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
            78 => return self.capture(78),
            86 => return self.open_project(),
            87 => Act::Usage,
            88 => Act::Launcher,
            122 | 127 => return self.open_recorder(i == 127),
            123..=125 => return self.demo(i as u32),
            126 => return self.desktop_note(None),
            130 => return self.quick_view(1),
            131 => return self.quick_view(2),
            132 => return self.agenda(),
            133 => return self.awake_menu(),
            134 => return self.command(24),
            136 => return self.workspace_menu(self.s.scene, 7),
            137 => return self.automate(),
            138 => return self.resources_menu(),
            32..=35 | 135 => {
                let file = if i == 135 {
                    "LiveCaptions.exe"
                } else {
                    ["calc.exe", "Magnify.exe", "notepad.exe", "charmap.exe"][i - 32]
                };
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
                    return Err(io::Error::other(if i == 135 {
                        "未找到实时字幕，请检查 Windows 版本和语言包，或按 Win+Ctrl+L"
                    } else {
                        "无法打开该 Windows 组件"
                    }));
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
pub(super) const REDRAW: u32 = WM_APP + 101;
pub(super) const EDITED: u32 = WM_APP + 102;
pub(super) const CLOSE: u32 = WM_APP + 103;
const RUN: usize = 101;
const DONE: usize = 102;
const TICK: usize = 103;
const BACKGROUND: usize = 104;
const SEARCH_BOX: usize = 0;
const SOURCE: usize = 1;
const OTHER: usize = 2;
const OUTPUT: usize = 3;
const ARG: usize = 4;
const REPLACE: usize = 5;
const FIND: usize = 6;
const NUMBER: usize = 7;
const COUNT: usize = 8;
pub(super) const SURFACE: *const u16 = w!("ClothesRack.Tools.Bitmap");
pub(super) const DARK: *const u16 = w!("ClothesRack.Tools.Dark");
pub(super) const WINDOW: *const u16 = w!("ClothesRack.Tools.Native");
const WM_PRINTCLIENT_LOCAL: u32 = 0x0318;
const EM_SEL: u32 = 0xb1;
const EM_LIMIT: u32 = 0xc5;
const EM_CUE: u32 = 0x1501;

unsafe extern "system" fn procedure(h: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    match msg {
        // 随手记与工具箱共用普通窗口的绘制和原生输入，只有随手记在失焦时收起。
        WM_ACTIVATE
            if wp as u16 == WA_INACTIVE as u16 && GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0 =>
        {
            PostMessageW(h, PANEL_DEACTIVATED, 0, lp);
            DefWindowProcW(h, msg, wp, lp)
        }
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
            // 最小化后系统只报告最小化状态，单独保留最近一次正常大小或最大化。
            if msg == WM_SIZE && matches!(wp as u32, SIZE_RESTORED | SIZE_MAXIMIZED) {
                SetWindowLongPtrW(h, GWLP_USERDATA, (wp as u32 == SIZE_MAXIMIZED) as isize);
            }
            PostMessageW(h, REDRAW, msg as usize, 0);
            0
        }
        WM_GETMINMAXINFO if GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_THICKFRAME != 0 => {
            let min = &mut *(lp as *mut MINMAXINFO);
            let dpi = GetDpiForWindow(h).max(96) as f32 / 96.;
            let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..zeroed() };
            if GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut info) != 0 {
                let work = info.rcWork;
                min.ptMinTrackSize = tool_minimum(work.right - work.left, work.bottom - work.top, dpi);
            }
            0
        }
        // 轻量便签由自己的标题栏拖动，松手后再按落点重排，避免系统建议矩形拉走抓取点。
        WM_DPICHANGED if GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0 => {
            PostMessageW(h, REDRAW, WM_DPICHANGED as usize, 0);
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
    Tab(usize),
    Tabs,
    CloseTab,
    Detach,
    History,
    ToggleTodo,
    Order(usize),
    SaveTask,
    HangResult,
    StartPage,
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
    ExportBatch,
    OpenFolder,
    Style,
    MoveCard(usize, usize),
    Flow(usize),
    FlowLine(usize),
    Translate(usize),
    Cell(usize, usize),
    CellEdit,
    Lan(u8),
    TableOps,
    TableUndo,
    OcrLine(usize),
    TablePage(usize),
    TableScroll(usize),
    TableCopy,
    DragFiles,
    RemoveFile,
    CopyFiles,
    ToggleNode,
    ExpandNodes,
    FocusError,
    ClearSearch,
}
#[derive(Default)]
struct Draft {
    /// 只在内存里保存实际发送来源，避免把结果放到另一场景或已挪走的槽位。
    source_item: Option<(u64, Item)>,
    // 仅在本次工具箱会话保存，退出时整体释放。
    fields: [String; 3],
    sheet: sheet::Sheet,
    prior_sheet: Option<Box<sheet::Sheet>>,
    // 仅手动生成的组合结果保留到标签关闭，切换时移动所有权，不复制图片。
    flow_image: Option<Canvas>,
    flow_bytes: Option<Vec<u8>>,
    flow_cards: bool,
    flow_step: usize,
    flow_scroll: usize,
    flow_preview: bool,
    previous_rule: Option<String>,
    translation: translate::PageData,
    mode: usize,
    result: String,
    status: String,
    invalid: bool,
    dirty: bool,
    exported: Option<PathBuf>,
    /// 截图仅保存到内存，在关闭工具标签或更换输入时释放。
    selection: Option<Arc<[u8]>>,
    restore: Option<([String; 3], usize)>,
    // 切换页面只移交任务所有权。已完成的输出留在线程中，直到回到所属标签才上屏。
    parked: Option<Job>,
}
struct Job {
    worker: std::thread::JoinHandle<io::Result<convert::Output>>,
    stop: Arc<AtomicUsize>,
    tag: u64,
    resumed: bool,
    writing: bool,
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
    /// 首次打开时未调整过默认位置和尺寸，无需为了关闭工具箱重写整个资料文件。
    initial_bounds: [i32; 4],
    rich: HMODULE,
    edit: [HWND; COUNT],
    fonts: [HFONT; 2],
    font_size: (i32, i32),
    frame: Option<Canvas>,
    ratio: f32,
    dark: bool,
    style: (u32, i32, bool),
    group: usize,
    query: String,
    list: Vec<usize>,
    favorites: Vec<usize>,
    recent: Vec<usize>,
    common: Vec<usize>,
    modes: HashMap<usize, usize>,
    numbers: HashMap<usize, String>,
    tabs: Vec<usize>,
    separate: bool,
    recover: bool,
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
    folded_nodes: std::collections::HashSet<usize>,
    drafts: HashMap<usize, Draft>,
    /// 多份 JSON 共享一对编辑控件，当前文档放在 draft，切换时交换所有权。
    docs: Vec<Draft>,
    doc: usize,
    image: Option<Canvas>,
    workbook: Option<Vec<u8>>,
    calculations: Vec<String>,
    color: Option<u32>,
    preview: convert::Grid,
    lan: lan::Panel,
    job: Option<Job>,
    tag: u64,
    pending: bool,
    find: bool,
    find_pos: usize,
    find_query: String,
    clocks: [Clock; 3],
    // 番茄计时只在工具窗口存活时推进，阶段切换不写入用户输入。
    rounds: usize,
    resting: bool,
    // 相同间隔不能重复调用 SetTimer，否则连续重绘会把到期消息一直推迟。
    clock_interval: u32,
    clipboard_seq: u32,
    lang: bool,
    // 用于提示搜索键盘选中的第一项，不触发工具。
    choice: usize,
}

impl Drop for Toolbox {
    fn drop(&mut self) {
        self.lan = Default::default();
        self.cancel();
        for job in self.drafts.values().filter_map(|d| d.parked.as_ref()) {
            job.stop.store(usize::MAX, Ordering::Relaxed);
        }
        for job in self.drafts.values_mut().filter_map(|d| d.parked.take()).chain(self.job.take()) {
            // 写文件的线程先收尾，其他线程无窗口引用，耗时网络调用不阻塞关窗。
            if job.writing || job.worker.is_finished() {
                let _ = job.worker.join();
            }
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
pub(super) fn search_tools(q: &str) -> Vec<usize> {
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
            q.split_whitespace().all(|s| search.contains(s) || launcher::phonetic(title, s)).then_some(i)
        })
        .collect()
}
/// 英文模式下目录、标签提示和模式参数应使用同一份词表，不改动输入与输出正文。
#[test]
fn toolbox_catalog_has_english_labels() {
    let missing = |s: &str| lang::en(s).chars().any(|ch| ('\u{4e00}'..='\u{9fff}').contains(&ch));
    let mut gaps = Vec::new();
    for (id, &(group, _, title, note, _)) in CARDS.iter().enumerate() {
        for word in [GROUPS[group], title, note, input_hint(id)] {
            if missing(word) {
                gaps.push(word)
            }
        }
        for i in 0..modes(id).len().max(1) {
            let (first, second) = options(id, i);
            for word in [modes(id).get(i).copied().unwrap_or_default(), first, second] {
                if missing(word) {
                    gaps.push(word)
                }
            }
        }
    }
    gaps.sort_unstable();
    gaps.dedup();
    assert!(gaps.is_empty(), "工具词表未覆盖 {} 项，首项为 {:?}", gaps.len(), gaps.first());
}

pub(super) fn workspace_tool(id: usize) -> bool {
    id < CARDS.len() && !shortcut(id) && id != 128
}
fn shortcut(id: usize) -> bool {
    matches!(id,0|1|5..=11|23|32..=35|78|86..=88|122..=127|130..=138)
}
fn from_file(id: usize) -> bool {
    matches!(id, 2..=4 | 30 | 68 | 74 | 79..=85 | 90 | 104..=113 | 128 | 129)
}
fn can_reuse(id: usize) -> bool {
    matches!(id,12..=16|18..=22|38|39|40|42..=46|49|51|58)
}
fn manual(id: usize) -> bool {
    matches!(id, 2..=4 | 27 | 30 | 52 | 53 | 55 | 56 | 59 | 61 | 68 | 74 | 79..=85 | 90 | 91..=100 | 104..=114 | 117 | 119..=121 | 128 | 129)
}

pub(super) fn get_text(h: HWND) -> String {
    unsafe {
        let mut data = vec![0u16; GetWindowTextLengthW(h).max(0) as usize + 1];
        let len = GetWindowTextW(h, data.as_mut_ptr(), data.len() as i32);
        String::from_utf16_lossy(&data[..len.max(0) as usize]).replace("\r\n", "\n").replace('\r', "\n")
    }
}
pub(super) fn set_text(h: HWND, text: &str) {
    let text = text.replace("\r\n", "\n").replace('\n', "\r\n");
    unsafe {
        SetWindowTextW(h, wide(&text).as_ptr());
    }
}

/// 普通应用窗口的还原矩形使用工作区坐标，读写都交给窗口放置 API，避免任务栏偏移反复累加。
fn window_placement(h: HWND) -> io::Result<WINDOWPLACEMENT> {
    let mut p = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..unsafe { zeroed() } };
    if unsafe { GetWindowPlacement(h, &mut p) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(p)
}

/// 小屏或高缩放时沿用客户区自动缩放，留出窗口周围可点击的桌面。
fn tool_minimum(width: i32, height: i32, dpi: f32) -> POINT {
    POINT { x: ((836. * dpi) as i32).min(width * 9 / 10), y: ((558. * dpi) as i32).min(height * 9 / 10) }
}

#[test]
fn tools_leave_room_on_small_displays() {
    for (width, height, dpi) in [(1024, 700, 1.), (1280, 700, 1.5), (1440, 860, 2.), (3840, 2100, 1.75)] {
        let min = tool_minimum(width, height, dpi);
        assert!(min.x <= width * 9 / 10 && min.y <= height * 9 / 10);
        assert!(min.x >= 800 && min.y >= 540);
    }
    assert!(saved_bounds([i32::MIN, 0, i32::MAX, 500]).is_none());
    assert!(saved_bounds([50, 50, 50, 60]).is_none());
}

/// 保留原屏幕并适应新的任务栏、缩放和分辨率。屏幕已断开时使用本次默认位置。
fn saved_bounds([left, top, right, bottom]: [i32; 4]) -> Option<RECT> {
    let (w, h) = (right.checked_sub(left)?, bottom.checked_sub(top)?);
    if w <= 0 || h <= 0 {
        return None;
    }
    let (x, y) = (left + w / 2, top + h / 2);
    let (display, dpi) = screen(x, y, false);
    if !display.hit(x, y) {
        return None;
    }
    let (work, _) = screen(x, y, true);
    let min = tool_minimum(work.w, work.h, dpi);
    let width = w.clamp(min.x, work.w);
    let height = h.clamp(min.y, work.h);
    let left = left.clamp(display.x, display.x + work.w - width);
    let top = top.clamp(display.y, display.y + work.h - height);
    Some(RECT { left, top, right: left + width, bottom: top + height })
}

/// 便签和工具窗都用这套消息过程承载多行输入框，复用字号、深色和输入事件。
pub(super) fn register_editor(icon: HICON) -> io::Result<HINSTANCE> {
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
        Ok(instance)
    }
}

impl Toolbox {
    fn new(icon: HICON, s: &State, separate: bool) -> io::Result<Self> {
        let (work, dpi) = monitor(true);
        let (width, height) = (work.w * 9 / 10, work.h * 9 / 10);
        unsafe {
            let instance = register_editor(icon)?;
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
                initial_bounds: [0; 4],
                rich: LoadLibraryExW(w!("Msftedit.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32),
                edit: [null_mut(); COUNT],
                fonts: [null_mut(); 2],
                font_size: (0, 0),
                frame: None,
                ratio: dpi,
                dark: match s.tool_theme {
                    1 => false,
                    2 => true,
                    _ => dark_mode(s.appearance),
                },
                style: (s.panel_ink(s.theme), s.font_scale, s.compact_panel),
                group: s.tool_home.min(8),
                query: String::new(),
                list: vec![],
                favorites: s.favorite_tools.clone(),
                recent: s.recent_tools.clone(),
                common: s.common_tools.clone(),
                modes: s.tool_modes.clone(),
                numbers: s.tool_numbers.clone(),
                tabs: vec![],
                separate,
                recover: s.tool_recovery,
                offset: 0,
                per_page: 1,
                selected: None,
                collapsed: false,
                zoom: s.tool_zoom,
                split: 0,
                split_area: Area::default(),
                hits: vec![],
                hot: Action::None,
                down: Action::None,
                draft: Default::default(),
                folded_nodes: Default::default(),
                drafts: Default::default(),
                docs: vec![Draft::default()],
                doc: 0,
                image: None,
                workbook: None,
                calculations: vec![],
                color: None,
                preview: Default::default(),
                lan: Default::default(),
                job: None,
                tag: 0,
                pending: false,
                find: false,
                find_pos: 0,
                find_query: String::new(),
                clocks: Default::default(),
                rounds: 0,
                resting: false,
                clock_interval: 0,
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
            // 使用工作区还原矩形显示，最大化时也保留用户拖动过的普通尺寸。
            let mut placement = window_placement(h)?;
            placement.showCmd = SW_SHOWNORMAL as u32;
            if let Some((bounds, maximized)) = s.tool_window.filter(|_| !separate) {
                if let Some(normal) = saved_bounds(bounds) {
                    placement.rcNormalPosition = normal;
                }
                if maximized {
                    placement.showCmd = SW_SHOWMAXIMIZED as u32;
                }
            }
            if SetWindowPlacement(h, &placement) == 0 {
                return Err(io::Error::last_os_error());
            }
            // 隐藏启动的托盘进程首次显示带标题栏的窗口时，系统可能仍沿用 SW_HIDE。
            if IsWindowVisible(h) == 0
                && SetWindowPos(h, null_mut(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_SHOWWINDOW) == 0
            {
                return Err(io::Error::last_os_error());
            }
            let r = window_placement(h)?.rcNormalPosition;
            this.initial_bounds = [r.left, r.top, r.right, r.bottom];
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
    /// 托盘退出和工具箱关闭共用文件任务判断，包含已经切到后台的标签。
    pub(super) fn writing_files(&self) -> bool {
        self.lan.active()
            || self
                .job
                .iter()
                .chain(self.drafts.values().filter_map(|d| d.parked.as_ref()))
                .any(|j| j.writing && !j.worker.is_finished())
    }
    pub(super) fn pixel_bytes(&self) -> usize {
        self.frame.iter().chain(&self.image).map(|pic| pic.pixels().len() * 4).sum()
    }
    pub(super) fn has_input(&self) -> bool {
        self.busy()
            || self.lan.active()
            || self.draft.dirty
            || self.drafts.values().chain(self.docs.iter()).any(|d| d.dirty || d.parked.is_some())
            || self.clocks.iter().any(|c| c.start.is_some())
    }
    pub(super) fn hide_for_presentation(&mut self) {
        hide(self.h);
        self.arm_clock()
    }
    pub(super) fn sync_preferences(&mut self, s: &State) -> io::Result<()> {
        let dark = match s.tool_theme {
            1 => false,
            2 => true,
            _ => dark_mode(s.appearance),
        };
        self.recover = s.tool_recovery;
        let style = (s.panel_ink(s.theme), s.font_scale, s.compact_panel);
        if self.dark != dark
            || self.favorites != s.favorite_tools
            || self.common != s.common_tools
            || !self.separate && self.zoom != s.tool_zoom
            || self.lang != lang::english()
            || self.style != style
        {
            self.style = style;
            self.lang = lang::english();
            self.labels();
            unsafe {
                SetWindowTextW(self.h, wide(local("工具箱  ·  晾衣架", "Tools  ·  ClothesRack")).as_ptr());
            }
            self.dark = dark;
            self.favorites.clone_from(&s.favorite_tools);
            self.common.clone_from(&s.common_tools);
            if !self.separate {
                self.zoom = s.tool_zoom;
            }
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
    fn timer(&self, id: usize, ms: u32) -> bool {
        unsafe {
            if ms == 0 {
                KillTimer(self.h, id);
                true
            } else {
                SetTimer(self.h, id, ms, None) != 0
            }
        }
    }
    fn busy(&self) -> bool {
        self.job.as_ref().is_some_and(|j| j.tag == self.tag) || self.pending
    }
    fn check_capacity(&self) -> io::Result<()> {
        if self.drafts.values().filter_map(|d| d.parked.as_ref()).filter(|j| !j.worker.is_finished()).count() >= 3 {
            return Err(io::Error::other("已有 3 个后台任务，请先等待完成或回到对应标签取消"));
        }
        Ok(())
    }
    fn background_color(&self, id: usize) -> Option<u32> {
        if id == 128 && self.lan.active() {
            return Some(0xffec9535);
        }
        self.drafts.get(&id)?.parked.as_ref().map(|job| if job.worker.is_finished() { 0xff18a379 } else { 0xffec9535 })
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
            search_tools(&q)
        } else if self.group == 0 {
            let mut items = vec![];
            for &id in self.common.iter().chain(&self.favorites).chain(&self.recent).chain(&PICKS) {
                if !items.contains(&id) {
                    items.push(id)
                }
            }
            items.truncate(12);
            items
        } else if self.group == 8 {
            self.recent.clone()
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
        if let Some(old) = self.selected {
            if matches!(old,2..=4 | 30 | 68 | 74 | 79..=85 | 90 | 100 | 104..=113 | 119..=121)
                && self.job.as_ref().is_some_and(|j| j.tag == self.tag)
            {
                self.draft.parked = self.job.take();
                self.timer(DONE, 0);
                self.timer(BACKGROUND, 240);
            }
            self.cancel();
            let mut draft = std::mem::take(&mut self.draft);
            if old == 119 {
                draft.flow_image = self.image.take();
                draft.flow_bytes = self.workbook.take();
            }
            // 随机生成、抽签和用户选择的文件结果不能在切回时悄悄重算。
            if draft.parked.is_none()
                && !matches!(old, 3 | 4 | 27 | 30 | 52 | 59 | 61 | 68 | 74 | 79..=85 | 90 | 100 | 108..=113 | 119..=121 | 128 | 129)
            {
                draft.result = String::new();
                draft.invalid = false;
                draft.status.clear();
            }
            self.drafts.insert(old, draft);
        }
        self.split = 0;
        self.selected = id;
        self.folded_nodes.clear();
        self.find = false;
        self.down = Action::None;
        self.find_pos = 0;
        self.hot = Action::None;
        self.image = None;
        self.workbook = None;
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
            if !self.tabs.contains(&id) {
                self.tabs.push(id)
            }
            self.mark(id);
            let fresh = !self.drafts.contains_key(&id);
            self.draft = self.drafts.remove(&id).unwrap_or_else(|| {
                let (v, a) = initial(id);
                Draft {
                    fields: [if id == 24 { now().to_string() } else { v.into() }, a.into(), String::new()],
                    ..Default::default()
                }
            });
            if fresh && id == 119 {
                self.draft.fields[1] = "修剪\n去空行\n去重".into();
            }
            if fresh && matches!(id, 115 | 116) {
                self.draft.fields[0] = date(now());
                if id == 116 {
                    self.draft.fields[1] = date(now());
                }
            }
            if id == 2 && fresh {
                self.draft.fields[2] = "90".into()
            }
            if id == 75 && fresh {
                self.draft.fields[2] = "Europe/London, America/New_York".into()
            }
            if fresh {
                if let Some(&m) = self.modes.get(&id).filter(|&&m| m < modes(id).len()) {
                    self.draft.mode = m;
                }
                if let Some(n) = self.numbers.get(&id) {
                    self.draft.fields[1] = n.clone()
                }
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
            if id == 119 {
                self.image = self.draft.flow_image.take();
                self.workbook = self.draft.flow_bytes.take();
            }
            if id == 120 && !self.draft.sheet.cells.is_empty() {
                match self.draft.sheet.preview() {
                    Ok(img) => {
                        self.image = img;
                        self.info(&self.draft.sheet.hint(), false);
                    }
                    Err(err) => self.info(&err.to_string(), true),
                }
            }
            if matches!(id, 3 | 121) && !self.draft.translation.png.is_empty() {
                self.image = Canvas::memory(&self.draft.translation.png, 4096).ok()
            }
            if let Some(mut job) = self.draft.parked.take() {
                job.tag = self.tag;
                job.resumed = true;
                self.job = Some(job);
                self.timer(DONE, 40);
                self.info("正在接收后台任务结果", false)
            } else if self.draft.selection.is_some() && id != 119
                || (!fresh
                    && matches!(id, 2 | 83..=85 | 90 | 105..=108)
                    && self.draft.exported.is_none()
                    && !self.draft.fields[0].is_empty())
                || (!manual(id) || id == 53 && !fresh) && !self.draft.fields[0].is_empty() && length <= 100000
            {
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
        // 文件列表与编辑区复用同一控件，文件路径只允许从选择框或拖放进入。
        unsafe {
            SendMessageW(
                self.edit[SOURCE],
                0xcf,
                usize::from(matches!(self.selected, Some(79..=85 | 90 | 108..=113))),
                0,
            );
        }
        let single = self.selected.is_some_and(|id| !presets(id).is_empty() || id == 56);
        for (i, t) in [
            (
                SOURCE,
                if single || self.selected.is_some_and(|id| from_file(id) && !matches!(id, 79..=85 | 90 | 108..=113)) {
                    ""
                } else {
                    v.as_str()
                },
            ),
            (NUMBER, if single { v } else { "" }),
            (OTHER, if matches!(self.selected, Some(41 | 63 | 73 | 92 | 98 | 99 | 119)) { a } else { "" }),
            (ARG, if matches!(self.selected, Some(41 | 63 | 73 | 92 | 98 | 99 | 119)) { "" } else { a }),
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
        self.draft.flow_preview = false;
        if self.selected == Some(3) {
            self.draft.translation = Default::default();
        }
        if self.selected == Some(121) && !self.draft.result.is_empty() {
            // 改动原文或语言不会注销手工校对；覆盖到图片前必须显式选择所需译文。
            self.info("已保留旧译文 · 原文或目标语言已变，请重新翻译或校对", false);
            return;
        }
        self.draft.result.clear();
        self.draft.exported = None;
        self.folded_nodes.clear();
        self.workbook = None;
        if self.selected != Some(121) {
            self.image = None
        }
        self.color = None;
        self.preview = Default::default();
        self.info("", false);
        self.find_pos = 0;
        if unsafe { GetWindowTextLengthW(self.edit[OUTPUT]) } != 0 {
            set_text(self.edit[OUTPUT], "");
        }
        if let Some(id) = self.selected {
            let v = &self.draft.fields[0];
            if matches!(id, 2 | 79 | 81 | 83 | 84 | 105 | 107 | 113) && !v.is_empty() {
                self.pending = true;
                self.timer(RUN, 450);
            } else if !manual(id)
                && (!v.is_empty()
                    || id == 75 && self.draft.mode == 1
                    || matches!(id, 41 | 63 | 73 | 92 | 98 | 99 | 119) && !self.draft.fields[1].is_empty())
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
            OTHER if matches!(id, 41 | 63 | 73 | 92 | 98 | 99 | 119) => 1,
            ARG if !matches!(id, 41 | 63 | 73 | 92 | 98 | 99 | 119) => 1,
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
        self.launch_job(None)
    }
    fn launch_job(&mut self, dest: Option<PathBuf>) -> io::Result<()> {
        self.timer(RUN, 0);
        let Some(id) = self.selected else { return Ok(()) };
        if self.job.is_some() {
            if dest.is_some() {
                return Err(io::Error::other("请等预览结束再操作"));
            }
            self.pending = true;
            return Ok(());
        }
        self.pending = false;
        if from_file(id) && self.draft.fields[0].is_empty() {
            self.info("请先选择文件", true);
            return Ok(());
        }
        if manual(id) {
            self.check_capacity()?;
        }
        let writing = dest.is_some();
        let [v, mut a, b] = self.draft.fields.clone();
        if id == 119 && self.draft.flow_preview {
            a = a
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .take(self.draft.flow_step + 1)
                .collect::<Vec<_>>()
                .join("\n");
        }
        let mode = self.draft.mode;
        let stop = Arc::new(AtomicUsize::new(0));
        let cancel = stop.clone();
        let selection = self.draft.selection.clone();
        if id == 119 {
            self.clipboard_seq = unsafe { GetClipboardSequenceNumber() };
        }
        let worker = std::thread::Builder::new().name("local-tools".into()).spawn(move || match (id, selection) {
            (2, Some(bytes)) => convert::picture("", Some(&bytes), mode, &a, &b),
            (74, Some(bytes)) => convert::png_data(&bytes, mode),
            (119, bytes) => flow::run(v, &a, bytes.as_deref(), &cancel),
            (79..=85 | 90 | 108..=113, _) => batch::process(id, mode, [v, a, b], dest, &cancel),
            _ => convert::process(id, mode, &v, &a, &b, &cancel),
        })?;
        self.job = Some(Job { worker, stop, tag: self.tag, resumed: false, writing });
        self.timer(DONE, 40);
        self.info("", false);
        Ok(())
    }
    fn finish(&mut self) -> io::Result<bool> {
        if !self.job.as_ref().is_some_and(|job| job.worker.is_finished()) {
            if let Some(job) = self
                .job
                .as_ref()
                .filter(|j| j.tag == self.tag && matches!(self.selected, Some(79..=85 | 90 | 100 | 108..=113)))
            {
                let progress = job.stop.load(Ordering::Relaxed);
                let status = format!("正在处理，已完成 {progress} 项");
                if self.draft.status != status {
                    self.info(&status, false);
                    return Ok(true);
                }
            }
            return Ok(false);
        }
        self.timer(DONE, 0);
        let job = self.job.take().unwrap();
        let data = job.worker.join().map_err(|_| io::Error::other("处理线程异常退出"))?;
        if job.tag == self.tag {
            // 译文和表格可手工校对，失败时必须保留同一组文字、图片和编辑状态。
            if matches!(self.selected, Some(120 | 121)) {
                if let Err(e) = &data {
                    let keep = !self.draft.result.is_empty() || !self.draft.sheet.cells.is_empty();
                    let notice = if keep { " · 已保留上次结果" } else { "" };
                    self.info(&format!("{e}{notice}"), true);
                    return Ok(true);
                }
            }
            if self.selected == Some(121)
                && !self.draft.result.is_empty()
                && data.as_ref().is_ok_and(|out| out.translation.is_none() && out.text != self.draft.result)
            {
                self.draft.translation.previous = std::mem::take(&mut self.draft.result);
            }
            self.draft.result.clear();
            self.draft.exported = None;
            self.workbook = None;
            self.image = None;
            self.color = None;
            self.preview = Default::default();
            match data {
                Ok(output) => {
                    if let Some(sheet) = output.sheet {
                        let image = sheet.preview()?;
                        self.draft.sheet = *sheet;
                        self.draft.prior_sheet = None;
                        self.draft.dirty = true;
                        self.image = image;
                        self.info(&self.draft.sheet.hint(), false);
                        return Ok(true);
                    }
                    self.draft.result = output.text.replace("\r\n", "\n");
                    self.workbook = output.workbook;
                    self.draft.exported = output.exported;
                    if self.selected == Some(61) && !self.draft.result.is_empty() {
                        let pair = format!("{}  =  {}", self.draft.fields[0].trim(), self.draft.result);
                        self.calculations.retain(|s| s != &pair);
                        self.calculations.insert(0, pair);
                        self.calculations.truncate(50);
                    }
                    self.color = output.color;
                    self.preview = output.preview;
                    if let Some((w, h, pixels)) = output.image {
                        let mut canvas = Canvas::new(w, h)?;
                        canvas.data().copy_from_slice(&pixels);
                        self.image = Some(canvas)
                    }
                    if self.selected == Some(3) {
                        if let Some(page) = output.translation {
                            self.image = Some(Canvas::memory(&page.png, 4096)?);
                            self.draft.translation = page;
                            self.info("点击原图上的文字定位结果，点击右侧文字可反查原图", false)
                        }
                    } else if self.selected == Some(121) {
                        if let Some(page) = output.translation {
                            self.draft.fields[0] = page.source.clone();
                            self.draft.translation = page;
                            self.draft.dirty = true;
                            self.write_fields();
                            self.info("本机提字完成 · 校对左侧原文后选择离线或联网翻译", false)
                        } else if self.draft.fields[0] == self.draft.result {
                            self.info("未找到匹配的译文，已保留原文。可导入词库或手动校对", false)
                        } else {
                            self.info("翻译完成 · 校对译文时请保留原文行数", false)
                        }
                        if !self.draft.translation.png.is_empty() {
                            self.image = Some(Canvas::memory(&self.draft.translation.png, 4096)?)
                        }
                    } else {
                        self.info(if self.draft.result.is_empty() { "处理完成，结果为空" } else { "处理完成" }, false);
                    }
                }
                Err(e) => self.info(&e.to_string(), true),
            }
            self.show_output();
            if self.selected == Some(119) && self.draft.flow_preview && !self.draft.invalid {
                self.info(&format!("试运行至第 {} 步，仅显示结果，未写入剪贴板", self.draft.flow_step + 1), false)
            } else if self.selected == Some(119)
                && !self.draft.invalid
                && self.draft.fields[1].trim().lines().next_back().is_some_and(|v| v.trim() == "复制")
            {
                if job.resumed {
                    self.info("组合已完成 · 跨标签保留结果，请手动复制", false)
                } else if self.clipboard_seq == unsafe { GetClipboardSequenceNumber() } {
                    self.copy()?;
                } else {
                    self.info("剪贴板已变化，结果保留在窗口", false)
                }
            }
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
        c.style(self.style.0, self.style.1);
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
            let text_scale = self.style.1 as f32 / 100.;
            let font_size = ((14. * k * text_scale).round() as i32, (self.zoom as f32 * k * text_scale).round() as i32);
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
        c.rounded(rect(20, 19, 35, 35), 10, BLUE);
        c.stroke(&[(33, 32), (33, 28), (42, 28), (42, 32)], 1.8, 0xfffefefe);
        c.rounded(rect(27, 31, 21, 15), 3, 0xfffefefe);
        c.fill(rect(27, 37, 21, 2), BLUE);
        c.rounded(rect(35, 36, 5, 5), 2, BLUE);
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
            let pitch = ((h - 172) / 9).clamp(34, 49);
            for (index, g) in [0, 1, 8, 2, 3, 4, 5, 6, 7].into_iter().enumerate() {
                let title = if g == 8 { "最近使用" } else { GROUPS[g] };
                let top = 119 + index as i32 * pitch + if g >= 2 && g != 8 { 17 } else { 0 };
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
                    8 => self.recent.len(),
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
                let (g, _, title, ..) = CARDS[id];
                let a = Action::Tool(id);
                let key_choice = !self.query.is_empty()
                    && j + self.offset == self.choice
                    && unsafe { GetFocus() == self.edit[SEARCH_BOX] };
                if selected || self.hot == a || key_choice {
                    c.rounded(r, 8, if selected || key_choice { PALE } else { 0xfff3f7fb })
                }
                let (accent, _) = palette(g, self.dark);
                icons::icon(c, id, rect(r.x + 3, r.y, 35, r.h), accent);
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
        if self.selected != Some(121) && (self.selected.is_none() || self.list.len() <= self.per_page) {
            c.rounded(rect(23, h - 31, 8, 8), 4, 0xff1abc99);
            c.text("本机处理", rect(39, h - 42, w - 45, 30), 12, MUTED, false, false);
        }
    }

    fn directory(&mut self, c: &mut Canvas, r: Area) {
        let (x, w, h) = (r.x, r.w, r.h);
        let title = if self.query.is_empty() {
            if self.group == 8 {
                "最近使用"
            } else {
                GROUPS[self.group]
            }
        } else {
            "搜索结果"
        };
        self.link(c, rect(x + w - 263, 18, 111, 34), "编辑器设置", Action::Style);
        self.link(c, rect(x + w - 364, 18, 96, 34), "首页分类", Action::StartPage);
        c.text(title, rect(x, 14, w - 370, 40), 24, INK, true, false);
        let help = if self.query.is_empty() {
            if self.group < 2 {
                local("拖动排序 · 星标收藏 · 右键绑定到键位或挂架", "Drag to sort, star to save, right-click to bind.")
            } else {
                local("点击星标收藏，右键挂架工具箱可以直接打开。", "Star tools for quick access from the rack.")
            }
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
                if self.query.is_empty() {
                    if self.group == 8 {
                        "打开一个工具后就会出现在这里"
                    } else {
                        "点工具卡片上的星标即可收藏"
                    }
                } else {
                    "试试名称、关键词或拼音首字母"
                },
                rect(x, h / 2 - 55, w, 52),
                21,
                INK,
                true,
                true,
            );
            self.button(c, rect(x + w / 2 - 80, h / 2 + 8, 160, 37), "常用工具", Action::Group(0), true);
            return;
        }
        let compact = self.style.2;
        let cols = (w / if compact { 201 } else { 230 }).clamp(3, if compact { 7 } else { 6 });
        let gap = if compact { 9 } else { 14 };
        let card_w = (w + gap) / cols - gap;
        let rows = ((h - 147) / if compact { 108 } else { 121 }).clamp(3, if compact { 8 } else { 7 });
        self.per_page = (cols * rows) as usize;
        self.offset = self.offset.min(self.list.len().saturating_sub(1) / self.per_page * self.per_page);
        let actual = self.list.len().min(self.per_page).div_ceil(cols as usize).max(1) as i32;
        let pitch = ((h - 105 - if self.list.len() > self.per_page { 44 } else { 0 }) / actual)
            .clamp(108, if compact { 135 } else { 195 });
        for j in 0..self.per_page.min(self.list.len().saturating_sub(self.offset)) {
            let id = self.list[self.offset + j];
            let (group, _, label, hint, _) = CARDS[id];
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
            icons::icon(c, id, rect(u + 16, top + 3, 39, 39), fg);
            let title_size = if lang::english() && lang::en(label).len() > 12 && card_w < 255 { 14 } else { 16 };
            c.text(label, rect(u + 66, top, card_w - 101, 44), title_size, INK, true, false);
            if let Some(col) = self.background_color(id) {
                c.rounded(rect(u + 48, top + 1, 10, 10), 5, col)
            }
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
        let (g, _, title, _, _) = CARDS[id];
        let (fg, paper) = palette(g, self.dark);
        let m = self.draft.mode;
        self.button(c, rect(x, 18, 36, 33), if self.collapsed { "»" } else { "«" }, Action::Collapse, false);
        c.rounded(rect(x + 48, 14, 43, 43), 12, paper);
        icons::icon(c, id, rect(x + 48, 14, 43, 43), fg);
        let hang = !matches!(id, 55 | 56 | 91 | 114 | 128);
        let button_offset = if hang { 84 } else { 0 };
        c.text(title, rect(x + 103, 10, w - 460 - button_offset, 44), if w < 815 { 17 } else { 20 }, INK, true, false);
        if hang {
            self.button(c, rect(x + w - 440, 18, 80, 32), "挂回…", Action::HangResult, false);
        }
        self.link(c, rect(x + w - 357, 18, 45, 32), "样式", Action::Style);
        if !self.separate {
            self.link(c, rect(x + w - 310, 18, 76, 32), "新窗口", Action::Detach)
        }
        self.star(c, x + w - 212, 34, id);
        self.link(c, rect(x + w - 187, 18, 38, 33), "A−", Action::Zoom(-1));
        self.link(c, rect(x + w - 148, 18, 38, 33), "A+", Action::Zoom(1));
        self.button(c, rect(x + w - 102, 18, 102, 33), "全部工具", Action::Back, false);
        let space = if matches!(id, 2 | 12) {
            318
        } else if id == 77 {
            273
        } else if id == 62 && m == 0 {
            224
        } else {
            116
        };
        self.tab_bar(c, id, x, w - space);
        if id == 128 {
            self.lan_page(c, area, fields);
            return;
        }
        if id == 119 {
            self.flow_page(c, area, fields);
            return;
        }
        if id == 121 {
            self.translate_page(c, area, fields);
            return;
        }
        if id == 120 {
            self.sheet_page(c, area);
            return;
        }
        if matches!(id, 79..=85 | 90 | 108..=113) {
            self.batch_page(c, id, area, fields);
            return;
        }
        if id == 2 {
            self.picture(c, area, fields);
            return;
        }
        if matches!(id, 55 | 56 | 114) {
            if id == 114 {
                self.draw_pomodoro(c, area)
            } else {
                self.draw_clock(c, id, area, fields);
            }
            return;
        }
        let modes = modes(id);
        let live = !manual(id) && self.draft.fields[0].len() + self.draft.fields[1].len() <= 100000;
        if id == 12 {
            self.button(c, rect(x + w - 302, 55, 132, 35), "仅保存到信封", Action::KeepNote(false), false);
            self.button(c, rect(x + w - 160, 55, 160, 35), "保存并复制", Action::KeepNote(true), true);
        } else if id == 77 {
            self.button(c, rect(x + w - 264, 56, 130, 33), "勾选当前行", Action::ToggleTodo, false);
            self.button(c, rect(x + w - 124, 56, 124, 33), "存到信封", Action::SaveTask, true);
        } else if id == 62 && m == 0 {
            self.link(c, rect(x + w - 215, 56, 118, 33), "折叠或展开", Action::ToggleNode);
            self.link(c, rect(x + w - 96, 56, 95, 33), "全部展开", Action::ExpandNodes);
        } else if id == 61 {
            self.button(c, rect(x + w - 110, 56, 110, 33), "计算历史", Action::History, false);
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
        if id == 100 {
            self.button(c, rect(x + w - 300, y - 2, 148, 37), "按文件分割…", Action::ExportBatch, false)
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
            } else if id == 73 {
                "批量替换"
            } else if matches!(id, 41 | 63) {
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
        let width = if matches!(id, 41 | 63 | 73 | 92 | 98 | 99 | 119) {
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
        let parts = if matches!(id, 41 | 63 | 73 | 92 | 98 | 99 | 119) { 3 } else { 2 };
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
                if id == 73 {
                    "替换结果"
                } else if matches!(id, 41 | 63) {
                    "对比结果"
                } else if id == 53 {
                    "二维码"
                } else {
                    "输出结果"
                }
            } else if matches!(id, 41 | 63 | 73 | 92 | 98 | 99 | 119) {
                if j == 0 {
                    "原文"
                } else if id == 92 {
                    "Schema"
                } else if matches!(id, 98 | 99) {
                    "参数 JSON"
                } else if id == 73 {
                    "替换规则"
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
                if matches!(id, 41 | 63 | 73 | 92 | 98 | 99 | 119) && r.w < 318 {
                    self.link(c, rect(right - 60, bottom - 35, 50, 27), "打开", Action::Open)
                } else if r.w >= 318 {
                    self.link(c, rect(right - 174, y + 8, 54, 30), "打开", Action::Open);
                }
            }
            let mut content = rect(left + 13, y + 60, r.w - 26, r.h - 104);
            if !result && matches!(id, 19 | 68 | 69 | 71) && !self.preview.sample.is_empty() && content.h > 182 {
                // 左侧试读几行，表头按真实 CSV 记录分列；上方编辑区仍然可以直接改动原文。
                let n = ((content.h - if id == 68 { 136 } else { 90 }) / 25)
                    .clamp(1, 6)
                    .min(self.preview.sample.len() as i32);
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
                if id == 3 && self.image.is_some() {
                    self.show_ocr(c, content)
                } else if let Some(ref img) = self.image {
                    c.blit(img, content.fit(img.w, img.h))
                } else if self.draft.fields[0].is_empty() {
                    c.text("点击上方选择，或拖文件到窗口", content, 13, MUTED, false, true)
                } else {
                    c.text("已选文件", rect(left + 16, y + 69, r.w - 34, 28), 13, MUTED, false, false);
                    let filename = Path::new(&self.draft.fields[0]).file_name().and_then(|s| s.to_str()).unwrap_or("");
                    c.literal(filename, rect(left + 16, y + 102, r.w - 34, 29), 14, INK, true, false)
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
            let pad = if !result && matches!(id, 41 | 63 | 73 | 92 | 98 | 99 | 119) && r.w < 318 {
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
                    rect(
                        right - if matches!(id, 41 | 63 | 73 | 92 | 98 | 99 | 119) && r.w < 318 { 121 } else { 68 },
                        bottom - 35,
                        58,
                        28,
                    ),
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
            if id == 91 {
                "仅本地解码，不验证签名，不进入工具恢复"
            } else if self.recover && !self.separate && session::eligible(id) {
                local("已开启本机工具恢复，关闭后可继续。", "Local session recovery on.")
            } else {
                local("仅在本机处理，关闭工具箱后清除输入。", "Local only. Input clears when this window closes.")
            }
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
        if self.draft.invalid && id != 18 && !from_file(id) {
            self.link(c, rect(x + w - 179, h - 39, 95, 31), "定位错误", Action::FocusError)
        } else if self.draft.restore.is_some() && !self.draft.fields[0].is_empty() {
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
        Ok(())
    }
    fn arm_clock(&mut self) {
        let visible = self.selected == Some(55) && unsafe { IsIconic(self.h) == 0 && IsWindowVisible(self.h) != 0 };
        let delay = if visible && self.clocks[0].start.is_some() {
            94
        } else if self.clocks[1].start.is_some() || self.clocks[2].start.is_some() {
            240
        } else {
            0
        };
        if self.clock_interval != delay && self.timer(TICK, delay) {
            self.clock_interval = delay;
        }
    }
    fn pomodoro(&mut self, action: Action) {
        let timer = &mut self.clocks[2];
        if action == Action::Reset {
            self.rounds = 0;
            self.resting = false;
            *timer = Clock::default();
            return;
        }
        if action == Action::Lap {
            self.resting = !self.resting;
            timer.elapsed = Duration::ZERO;
            timer.limit = Duration::ZERO;
            if timer.start.is_some() {
                timer.start = Some(Instant::now())
            }
        } else if let Some(old) = timer.start.take() {
            timer.elapsed += old.elapsed()
        } else {
            timer.start = Some(Instant::now())
        }
        timer.limit = Duration::from_secs(if self.resting {
            if self.rounds > 0 && self.rounds.is_multiple_of(4) {
                900
            } else {
                300
            }
        } else {
            1500
        });
    }
    fn draw_pomodoro(&mut self, c: &mut Canvas, r: Area) {
        let (cx, cy) = (r.x + r.w / 2, r.h / 2 + 22);
        let clock = &self.clocks[2];
        let running = clock.start.is_some();
        let label = if clock.limit.is_zero() { "00:25:00".to_string() } else { clock.display() };
        let ratio = if clock.limit.is_zero() {
            0.
        } else {
            (clock.duration().as_secs_f32() / clock.limit.as_secs_f32()).min(1.)
        };
        c.rounded(rect(r.x, 102, r.w, r.h - 148), 16, WHITE);
        let col = if self.resting { 0xff107864 } else { 0xffb94c42 };
        c.text(
            if self.resting { "休息时间" } else { "保持专注" },
            rect(cx - 170, cy - 156, 340, 41),
            21,
            col,
            true,
            true,
        );
        c.text(&label, rect(cx - 290, cy - 104, 580, 98), 77, INK, true, true);
        c.rounded(rect(cx - 220, cy + 6, 440, 7), 3, HAIR);
        c.rounded(rect(cx - 220, cy + 6, (440. * ratio) as i32, 7), 3, col);
        c.text(
            &format!("本次已完成 {} 轮   ·   专注 25 分钟，休息 5 分钟，每 4 轮长休息 15 分钟", self.rounds),
            rect(cx - 306, cy + 26, 612, 38),
            13,
            MUTED,
            false,
            true,
        );
        self.button(c, rect(cx - 197, cy + 90, 95, 41), "重置", Action::Reset, false);
        self.button(
            c,
            rect(cx - 84, cy + 90, 168, 41),
            if running { "暂停" } else { "开始 / 继续" },
            Action::Run,
            true,
        );
        self.button(c, rect(cx + 102, cy + 90, 95, 41), "跳过", Action::Lap, false);
        c.text("切换标签或最小化继续计时，关闭窗口结束计时", rect(cx - 242, r.h - 42, 484, 39), 12, MUTED, false, true);
    }
    fn clock_tick(&mut self, quiet: bool) -> bool {
        if self.clocks[2].start.is_some() && self.clocks[2].duration() >= self.clocks[2].limit {
            if !self.resting {
                self.rounds += 1
            }
            self.pomodoro(Action::Lap);
            if !quiet {
                unsafe {
                    FlashWindow(self.h, 1);
                }
            }
        }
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
        matches!(self.selected, Some(55 | 56 | 114)) && unsafe { IsWindowVisible(self.h) != 0 }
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
            if self.selected == Some(120) && i == SOURCE {
                SetFocus(self.h);
                return;
            }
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

    /// 使用解析器输出的逐行结构表示折叠，仅裁掉当前节点的子行。查找、复制和另存使用完整结果。
    fn toggle_tree(&mut self, all: bool) {
        if self.busy() || self.draft.invalid || self.draft.result.is_empty() {
            return;
        }
        if all {
            self.folded_nodes.clear()
        } else {
            let mut pos = 0u32;
            unsafe {
                SendMessageW(self.edit[OUTPUT], 0xb0, (&mut pos as *mut u32) as usize, 0);
            }
            let mut offset = 0;
            let mut selected = None;
            for (idx, line) in self.tree_lines() {
                let n = line.encode_utf16().count();
                if (pos as usize) <= offset + n {
                    if line.trim_start().starts_with('▾') {
                        selected = Some(idx)
                    }
                    break;
                }
                offset += n + if self.rich.is_null() { 2 } else { 1 }
            }
            let Some(idx) = selected else {
                self.info("先点击 ▾ 或 ▸ 所在行，再折叠或展开", false);
                return;
            };
            if !self.folded_nodes.insert(idx) {
                self.folded_nodes.remove(&idx);
            }
        }
        self.show_output();
        self.info("复制与另存仍包含完整结果", false);
    }
    fn tree_lines(&self) -> impl Iterator<Item = (usize, &str)> {
        let mut skip = None;
        self.draft.result.lines().enumerate().filter(move |(i, line)| {
            let pad = line.len() - line.trim_start().len();
            if skip.is_some_and(|n| pad > n) {
                return false;
            }
            skip = self.folded_nodes.contains(i).then_some(pad);
            true
        })
    }
    fn find_next(&mut self, back: bool) {
        if !self.folded_nodes.is_empty() {
            self.folded_nodes.clear();
            self.show_output()
        }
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
        self.draft.source_item = None;
        if self.draft.selection.take().is_some() {
            self.draft.restore = None
        } else if !self.draft.fields[0].is_empty() && text != self.draft.fields[0] {
            self.draft.restore = Some((self.draft.fields.clone(), self.draft.mode));
        }
        self.draft.fields[0] = text;
        self.draft.dirty = true;
        self.write_fields();
        self.changed();
    }
    fn open_path(&mut self, path: &str) -> io::Result<()> {
        let Some(id) = self.selected else { return Err(io::Error::other("请先选择工具")) };
        self.draft.source_item = None;
        if id == 128 {
            return self.lan_files(vec![path.to_owned()]);
        }
        if id == 121 && model::is_image(path) {
            return self.translate_image(Some(path.into()), None);
        }
        if id == 119 && model::is_image(path) {
            return self.flow_image(path);
        }
        if matches!(id, 55 | 56 | 114) {
            return Err(io::Error::other("请在文件或文字工具中拖入文件"));
        }
        if matches!(id, 79..=85 | 90 | 108..=113) {
            return self.batch_paths(id, vec![path.into()]);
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
        let ok = if matches!(self.selected, Some(2 | 53 | 105..=107))
            || self.selected == Some(119) && self.image.is_some()
        {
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
            Action::ExportBatch if id == 100 => {
                if self.job.is_some() {
                    return Err(io::Error::other("请先结束当前操作"));
                }
                self.check_capacity()?;
                let Some(src) = choose(false, "") else { return Ok(()) };
                let Some(dir) = select_directory("选择新目录的上级文件夹") else { return Ok(()) };
                let stop = Arc::new(AtomicUsize::new(0));
                let counter = stop.clone();
                let mode = self.draft.mode;
                let arg = self.draft.fields[1].clone();
                self.cancel();
                let worker = std::thread::Builder::new()
                    .name("split-utf8".into())
                    .spawn(move || batch::process(100, mode, [src, arg, String::new()], Some(dir.into()), &counter))?;
                self.job = Some(Job { worker, stop, tag: self.tag, resumed: false, writing: true });
                self.timer(DONE, 60);
                self.info("正在分割 UTF-8 文件，原件保持不变", false)
            }
            Action::Open | Action::OpenOther | Action::ExportBatch | Action::OpenFolder if matches!(id, 79..=85 | 90 | 108..=113) => {
                self.batch_action(id, a)?
            }
            Action::ToggleNode | Action::ExpandNodes if id == 62 && self.draft.mode == 0 => {
                self.toggle_tree(a == Action::ExpandNodes)
            }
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
                let right =
                    matches!(id, 92 | 98 | 99) && (self.draft.status.starts_with("Schema") || matches!(id, 98 | 99));
                let (text, field) =
                    if right { (&self.draft.fields[1], OTHER) } else { (&self.draft.fields[0], SOURCE) };
                let status = &self.draft.status;
                let position =
                    regex::Regex::new(r"(?:第\s*|line\s+)(\d+)(?:\s*行[，,]\s*第\s*|\s+column\s+)?(\d+)?").unwrap();
                let (line_no, col) = if let Some(groups) = position.captures(status) {
                    (
                        groups[1].parse::<usize>().unwrap_or(1),
                        groups.get(2).and_then(|m| m.as_str().parse().ok()).unwrap_or(1),
                    )
                } else if let Some(bytes) =
                    status.split("字节位置 ").nth(1).and_then(|v| v.split_whitespace().next()?.parse::<usize>().ok())
                {
                    let prefix = String::from_utf8_lossy(&text.as_bytes()[..bytes.min(text.len())]);
                    (
                        prefix.matches('\n').count() + 1,
                        prefix.rsplit('\n').next().unwrap_or_default().chars().count() + 1,
                    )
                } else {
                    self.focus(if !options(id, self.draft.mode).0.is_empty() { ARG } else { field });
                    return Ok(());
                };
                let mut lines = text.split('\n');
                let offset =
                    lines.by_ref().take(line_no.saturating_sub(1)).map(|s| s.encode_utf16().count() + 2).sum::<usize>();
                let line = lines.next().unwrap_or("");
                let mut chars = line.chars();
                let offset = offset + chars.by_ref().take(col.saturating_sub(1)).map(char::len_utf16).sum::<usize>();
                let end = offset + chars.next().map_or(0, char::len_utf16);
                unsafe {
                    SendMessageW(self.edit[field], EM_SEL, offset, end as isize);
                    SendMessageW(self.edit[field], 0xb7, 0, 0);
                }
                focus = Some(field)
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
                focus = Some(if matches!(i, 79 | 81 | 83 | 84) || from_file(i) && i < 79 { ARG } else { SOURCE })
            }
            Action::Collapse => self.collapsed = !self.collapsed,
            Action::Mode(mode) => {
                if id == 116
                    && self.draft.mode != mode
                    && (self.draft.fields[1] == date(now()) || self.draft.fields[1] == sample(116, self.draft.mode).1)
                {
                    self.draft.fields[1] = sample(116, mode).1.into();
                    self.write_fields();
                }
                if id == 66 && self.draft.mode != mode {
                    if matches!(mode, 3 | 4) {
                        if !matches!(self.draft.mode, 3 | 4) {
                            self.draft.fields[2] = self.draft.fields[1].clone();
                        }
                        self.draft.fields[1] = "1".into();
                    } else if matches!(self.draft.mode, 3 | 4) {
                        self.draft.fields[1] = std::mem::take(&mut self.draft.fields[2]);
                    }
                    self.write_fields();
                }
                self.draft.mode = mode;
                self.changed();
                if matches!(id, 79 | 84 | 74 | 104..=109 | 112..=113) && !self.draft.fields[0].is_empty() {
                    self.start()?
                }
            }
            Action::Zoom(by) => self.zoom = (self.zoom + by * 2).clamp(12, 32),
            Action::Run | Action::Lap | Action::Reset | Action::Sample if matches!(id, 55 | 56 | 114) => {
                if id == 114 {
                    self.pomodoro(a)
                } else {
                    self.clock_action(id, a)?
                }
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
                self.draft.restore = if self.draft.selection.take().is_none() {
                    Some((self.draft.fields.clone(), self.draft.mode))
                } else {
                    None
                };
                if id == 66 {
                    self.draft.mode = 0
                }
                let steps = self.draft.fields[1].clone();
                self.draft.fields = match id {
                    119 => [String::new(), steps, String::new()],
                    2 => [String::new(), "0".into(), "90".into()],
                    75 => [String::new(), "Asia/Shanghai".into(), "Europe/London, America/New_York".into()],
                    27
                    | 36
                    | 37
                    | 49
                    | 52
                    | 54
                    | 59
                    | 60
                    | 66
                    | 67
                    | 69
                    | 79..=85
                    | 89
                    | 90
                    | 93
                    | 100
                    | 101
                    | 103
                    | 105
                    | 107
                    | 113
                    | 117 => [String::new(), initial(id).1.into(), String::new()],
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
                if let Some(path) = choose(
                    false,
                    if id == 105 {
                        "svg"
                    } else if matches!(id, 2..=4 | 74 | 106 | 107) {
                        "png"
                    } else if id == 68 {
                        "xlsx"
                    } else {
                        ""
                    },
                ) {
                    self.open_path(&path)?
                }
            }
            Action::Save => {
                if self.draft.result.is_empty() || self.busy() {
                    return Err(io::Error::other("暂无可保存的结果"));
                }
                if id == 119 {
                    if let Some(bytes) = &self.workbook {
                        let ext = if self.image.is_some() { "jpg" } else { "xlsx" };
                        if let Some(path) = choose(true, ext) {
                            save_bytes(Path::new(&path), bytes)?;
                        }
                    } else if let Some(pic) = &self.image {
                        if let Some(path) = choose(true, "png") {
                            pic.save_copy(Path::new(&path), None)?
                        }
                    } else if let Some(path) = choose(true, "txt") {
                        save_text(Path::new(&path), &self.draft.result)?
                    }
                } else if matches!(id, 104 | 106) {
                    let (ext, body) = if id == 106 {
                        ("ico", self.workbook.as_ref().ok_or_else(|| io::Error::other("请先生成图标"))?.clone())
                    } else {
                        let val = self.draft.result.split_once("\n\n").map_or("", |v| v.1);
                        let mode = popup(
                            self.h,
                            &[
                                (1, "UTF-8", false),
                                (2, "UTF-8 BOM", false),
                                (3, "GB18030", false),
                                (4, "UTF-16 LE", false),
                                (5, "Big5", false),
                            ],
                        );
                        if mode == 0 {
                            return Ok(());
                        }
                        let body = match mode {
                            1 => val.as_bytes().to_vec(),
                            2 => [b"\xef\xbb\xbf".as_slice(), val.as_bytes()].concat(),
                            4 => {
                                [0xff, 0xfe].into_iter().chain(val.encode_utf16().flat_map(u16::to_le_bytes)).collect()
                            }
                            _ => {
                                let (bytes, _, errors) =
                                    if mode == 3 { encoding_rs::GB18030 } else { encoding_rs::BIG5 }.encode(val);
                                if errors {
                                    return Err(io::Error::other("目标编码无法无损表示正文，请选择 UTF-8"));
                                }
                                bytes.to_vec()
                            }
                        };
                        ("txt", body)
                    };
                    if let Some(dest) = choose(true, ext) {
                        if Path::new(&dest).canonicalize().is_ok_and(|dst| {
                            Path::new(&self.draft.fields[0]).canonicalize().is_ok_and(|src| src == dst)
                        }) {
                            return Err(io::Error::other("请另存副本，不要覆盖原件"));
                        }
                        save_bytes(Path::new(&dest), &body)?;
                        self.info("已保存副本", false)
                    }
                } else if id == 69 {
                    let data = self.workbook.as_ref().ok_or_else(|| io::Error::other("请重新生成工作簿"))?;
                    if let Some(dest) = choose(true, "xlsx") {
                        save_bytes(Path::new(&dest), data)?;
                        self.info("已保存 XLSX 工作簿", false);
                    }
                } else if matches!(id, 2 | 53 | 105 | 107) {
                    if let Some(img) = &self.image {
                        if let Some(path) = choose(true, "png") {
                            let source = (matches!(id, 2 | 105 | 107) && self.draft.selection.is_none())
                                .then_some(self.draft.fields[0].as_str());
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
                        (60, _) | (96, 0 | 1) => "java",
                        (96, 2) => "xml",
                        (98 | 99, _) => "sql",
                        (93, 0) | (92, 1) | (97, 1) => "json",
                        (118, 3) => "csv",
                        (38 | 67, _) => "sql",
                        (62, 2) | (64, 0) | (65, 0) | (68, _) => "json",
                        (65, _) => "yaml",
                        (71, 2) => "tsv",
                        (71, _) => "md",
                        (64, 1) => "ts",
                        (39, 0) => "xml",
                        _ => "txt",
                    };
                    if let Some(path) = choose(true, ext) {
                        if from_file(id)
                            && self.draft.selection.is_none()
                            && Path::new(&path).canonicalize().is_ok_and(|dest| {
                                self.draft.fields[0]
                                    .lines()
                                    .any(|source| Path::new(source).canonicalize().is_ok_and(|from| from == dest))
                            })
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
    save_bytes(path, text.as_bytes())
}
pub(crate) fn save_bytes(path: &Path, text: &[u8]) -> io::Result<()> {
    use std::io::Write;
    use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH};
    let temp = path.with_file_name(format!(".rack-{}-{}.tmp", std::process::id(), now()));
    let mut file = fs::File::create_new(&temp)?;
    let result = (|| {
        file.write_all(text)?;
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
        let mut items = vec![
            (1, "打开工具箱", false),
            (2, "快捷启动", false),
            (3, "运行工具组合…", false),
            (4, "文件中转站", false),
            (5, "自定义工具挂件…", !self.s.rack().tool_dock.is_empty()),
            (6, "拖动时显示智能投放区", self.s.drop_bar),
            (7, "接受从其他应用拖来的文字", self.s.drop_text),
            (8, "键位直达", false),
            (9, "剪贴板浮窗", false),
            (0, "", false),
        ];
        let list = if self.s.favorite_tools.is_empty() { &PICKS[..8] } else { &self.s.favorite_tools };
        for &i in list.iter().take(12) {
            items.push((10 + i as u32, CARDS[i].2, false))
        }
        match popup(self.h, &items) {
            1 => self.open_tools(),
            2 => self.launcher(),
            3 => self.flow_menu(),
            4 => self.direct_tool(113),
            5 => self.configure_dock(),
            n @ (6 | 7) => {
                if n == 6 {
                    self.s.drop_bar = !self.s.drop_bar
                } else {
                    self.s.drop_text = !self.s.drop_text
                }
                self.change()
            }
            8 => self.quick_view(1),
            9 => self.quick_view(2),
            n if n >= 10 => self.direct_tool(n as usize - 10),
            _ => Ok(()),
        }
    }

    /// 只改变当前场景的工具挂件。右键移除工具，不会删除用户资料或正在运行的任务。
    pub(super) fn configure_dock(&mut self) -> io::Result<()> {
        let dock = &self.s.rack().tool_dock;
        let mut menu = DOCK_TOOLS.iter().map(|&id| (id as u32, CARDS[id].2, dock.contains(&id))).collect::<Vec<_>>();
        menu.extend([(0, "", false), (201, "清空工具挂件", false)]);
        let choice = popup(self.h, &menu) as usize;
        if choice == 0 {
            return Ok(());
        }
        let dock = &mut self.s.rack_mut().tool_dock;
        if choice == 201 {
            dock.clear()
        } else if dock.contains(&choice) {
            dock.retain(|id| *id != choice)
        } else if dock.len() < 5 && DOCK_TOOLS.contains(&choice) {
            dock.push(choice)
        } else {
            self.flash("每个场景最多固定五个工具");
            return Ok(());
        }
        records::log(&self.root, &format!("自定义工具挂件 数量={}", dock.len()));
        self.change()
    }
    pub(super) fn drop_note(&mut self, text: String, row: usize, slot: usize, temp: bool) -> io::Result<()> {
        if !self.s.drop_text || text.trim().is_empty() || row >= self.s.rack().rods.len() {
            return Ok(());
        }
        if self.s.rack().rods[row].items.len() >= CAPACITY {
            return Err(io::Error::other("目标杆已满"));
        }
        if let Some(item) = self.s.texts.iter().find(|n| n.content == text).map(|n| Item::Note(n.id.clone())) {
            if self.s.rack().locate(&item).is_some() {
                self.flash("同文便签已在挂架上");
                return Ok(());
            }
        }
        let old = self.s.clone();
        let id = self.s.add_text(text).ok_or_else(|| io::Error::other("文字为空或超过上限"))?;
        let it = Item::Note(id);
        if !self.s.rack_mut().place(it.clone(), row, slot) {
            self.s = old;
            return Err(io::Error::other("目标杆已满"));
        }
        if temp {
            let start = now();
            self.s.rack_mut().temporary.push(model::Temporary { item: it, start, until: start + 3600000 });
        }
        self.remember(old);
        self.ui.row = row;
        self.change()
    }
    /// 外部拖入与架内拖动在释放时共用工具处理。预览和跨越投放区均没有写入副作用。
    pub(super) fn external_tool(&mut self, id: usize, data: transfer::Content) -> io::Result<()> {
        let row = self.ui.row.min(self.s.rack().rods.len() - 1);
        let items = match data {
            transfer::Content::Text(text) if self.s.drop_text => {
                return match id {
                    200 | 203 => self.drop_note(text, row, usize::MAX, id == 200),
                    18 | 53 | 121 => self.send_text(id, text, None),
                    _ => Err(io::Error::other("请投放到文字工具")),
                }
            }
            transfer::Content::Files(files) => files.into_iter().map(Item::from_file).collect::<Vec<_>>(),
            transfer::Content::Url(url) => vec![Item::Link(url)],
            _ => return Ok(()),
        };
        if id == 200 {
            let before =
                self.s.rack().rods.iter().flat_map(|r| &r.items).cloned().collect::<std::collections::HashSet<_>>();
            if let [it @ Item::Link(_)] = &items[..] {
                self.mount_result(it.clone())?;
            } else {
                let paths =
                    items.iter().filter(|it| !before.contains(it)).map(|it| it.path().to_owned()).collect::<Vec<_>>();
                if paths.is_empty() {
                    self.flash("项目已在挂架上，保留原计时");
                    return Ok(());
                }
                self.add_paths(paths, row, usize::MAX)?;
            }
            let added =
                self.s.rack().rods.iter().flat_map(|r| &r.items).filter(|it| !before.contains(it)).cloned().collect();
            return self.dock_items(id, added);
        }
        self.dock_items(id, items)
    }
    pub(super) fn dock_items(&mut self, id: usize, items: Vec<Item>) -> io::Result<()> {
        if items.is_empty() {
            return Ok(());
        }
        let kind = desk::drop_kind(&items);
        records::log(&self.root, &format!("挂架投放 操作={id} 类别={kind} 数量={}", items.len()));
        match id {
            200 => {
                let old = self.s.clone();
                let start = now();
                let scene = self.s.rack_mut();
                for it in items {
                    if scene.locked.contains(&it) || scene.locate(&it).is_none() {
                        continue;
                    }
                    scene.temporary.retain(|v| v.item != it);
                    scene.temporary.push(model::Temporary { item: it, start, until: start + 3600000 });
                }
                if self.s == old {
                    self.flash("已锁定或已挂载，保留原计时");
                    return self.paint();
                }
                self.remember(old);
                return self.change();
            }
            201 if items.len() == 1 => return self.pin_item(items[0].clone(), false),
            202 if kind == 3 => {
                let it = items[0].clone();
                let row = self.s.rack().default;
                if self.s.rack().locate(&it).is_none() && self.s.rack().rods[row].items.len() >= CAPACITY {
                    return Err(io::Error::other("目标杆已满"));
                }
                self.mount_result(it.clone())?;
                self.s.favorites.insert(it);
                return self.change();
            }
            203 if kind == 4 => return self.edit_note(&items[0]),
            41 | 63 if kind == 6 => {
                return self.send_text(id, items[0].name(&self.s).into(), Some(items[1].name(&self.s).into()))
            }
            18 | 53 | 121 if matches!(kind, 3 | 4 | 6) => return self.send_text(id, self.text_for(&items), None),
            2..=4 | 121 if kind == 2 => {
                self.direct_tool(id)?;
                if let Some(t) = self.toolbox.as_mut().filter(|t| t.selected == Some(id)) {
                    t.open_path(items[0].path())?;
                    t.draft.source_item = self.s.rack().locate(&items[0]).map(|_| (self.s.rack().id, items[0].clone()));
                    return t.render();
                }
            }
            83 | 120 if matches!(kind, 2 | 5) => {}
            79 | 109 | 113 | 128 if matches!(kind, 1 | 2 | 5) => {}
            _ => return Err(io::Error::other("此工具不支持当前内容，请换一个投放区")),
        }
        let paths = items.iter().map(|it| it.path().to_owned()).collect::<Vec<_>>();
        if id == 83 {
            return self.picture_export(id, paths);
        }
        self.direct_tool(id)?;
        if let Some(t) = self.toolbox.as_mut().filter(|t| t.selected == Some(id)) {
            if id == 128 {
                t.lan_files(paths)?
            } else if id == 120 {
                return t.identify_table(paths, None);
            } else {
                if id == 109 {
                    t.draft.mode = 0
                }
                t.batch_paths(id, paths)?
            }
            t.render()?;
        }
        Ok(())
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
            self.toolbox = Some(Toolbox::new(self.ico, &self.s, false)?);
            self.restore_tools()?;
            records::log(&self.root, &format!("打开独立工具箱 工具数={}", CARDS.len()))
        }
        Ok(())
    }
    /// 工具使用已合成的选区，同时剪贴板、原图、历史记录均不改变。
    pub(super) fn send_crop(&mut self, id: usize, png: Vec<u8>) -> io::Result<bool> {
        if id == 121 {
            self.direct_tool(id)?;
            if let Some(t) = self.toolbox.as_mut() {
                t.translate_image(None, Some(png.into()))?;
                return Ok(t.busy());
            }
            return Ok(false);
        }
        if id == 119 {
            self.direct_tool(id)?;
            if let Some(t) = self.toolbox.as_mut() {
                if t.draft.dirty
                    && (!t.draft.fields[0].is_empty() || t.draft.selection.is_some())
                    && !confirm("要把当前组合的输入换成截图吗？")
                {
                    return Ok(false);
                }
                t.draft.selection = Some(png.into());
                t.draft.fields[0].clear();
                t.set_flow("提字\n修剪\n去空行\n去重");
                t.render()?;
                return Ok(true);
            }
            return Ok(false);
        }
        if id == 120 {
            self.direct_tool(id)?;
            if let Some(t) = self.toolbox.as_mut() {
                t.identify_table(vec!["选区".into()], Some(png.into()))?;
                return Ok(t.busy());
            }
            return Ok(false);
        }
        if !matches!(id, 2 | 74) {
            return Err(io::Error::other("此工具无法接收截图"));
        }
        self.direct_tool(id)?;
        let Some(t) = self.toolbox.as_mut() else { return Ok(false) };
        t.draft = Draft {
            fields: ["截图选区.png".into(), initial(id).1.into(), if id == 2 { "94".into() } else { String::new() }],
            selection: Some(png.into()),
            dirty: true,
            ..Default::default()
        };
        t.write_fields();
        t.changed();
        t.start()?;
        t.render()?;
        records::log(&self.root, &format!("截图选区发送到工具 编号={id}"));
        Ok(true)
    }
    /// 在用户主动选择后将文字或文件交给目标工具，不以剪贴板作为中转。
    pub(super) fn send_text(&mut self, id: usize, text: String, other: Option<String>) -> io::Result<()> {
        if id == 121 && text.len() > 64_000 {
            return Err(io::Error::other("翻译原文请控制在 64 KB 以内"));
        }
        if text.len() > 1_000_000
            || other.as_ref().is_some_and(|v| v.len() > 1_000_000)
            || from_file(id)
            || shortcut(id)
        {
            return Err(io::Error::other("请使用支持文字输入的工具，每侧最多 1 MB"));
        }
        self.direct_tool(id)?;
        let Some(t) = self.toolbox.as_mut().filter(|t| t.selected == Some(id)) else { return Ok(()) };
        t.draft.source_item = None;
        if id == 121 {
            if !t.can_replace_translation()? {
                return Ok(());
            }
            t.draft.translation = translate::PageData::default();
            t.draft.result.clear();
            t.image = None;
        }
        if let Some(other) = other {
            t.draft.restore = Some((t.draft.fields.clone(), t.draft.mode));
            t.draft.fields = [text, other, String::new()];
            t.draft.dirty = true;
            t.write_fields();
            t.changed();
        } else {
            t.replace_source(text.replace("\r\n", "\n"));
        }
        t.render()?;
        t.focus(SOURCE);
        Ok(())
    }
    /// 预览保留原文，禁止自动运行、打开地址或加载 Markdown 外链。
    pub(super) fn preview_note(&mut self, value: String) -> io::Result<()> {
        let code = model::note_kind(&value) == "代码" && !value.trim_start().starts_with("\x60\x60\x60");
        self.send_text(70, value, None)?;
        if let Some(t) = self.toolbox.as_mut() {
            t.draft.mode = if code { 3 } else { 0 };
            t.changed();
            t.start()?;
            t.render()?;
        }
        Ok(())
    }
    pub(super) fn send_items(&mut self, items: Vec<Item>) -> io::Result<()> {
        let origin =
            items.first().filter(|it| self.s.rack().locate(it).is_some()).map(|it| (self.s.rack().id, it.clone()));
        self.send_to_tool(items, origin)
    }
    fn send_to_tool(&mut self, items: Vec<Item>, origin: Option<(u64, Item)>) -> io::Result<()> {
        self.stop_hover();
        if items.is_empty() {
            self.flash("先选择要处理的内容");
            return Ok(());
        }
        if items.iter().all(|it| matches!(it, Item::Image(_))) {
            if items.len() > 1 {
                match popup(
                    self.h,
                    &[
                        (1, "图片篮子批处理", false),
                        (4, "批量压缩并打包…", false),
                        (2, "多图识别为表格", false),
                        (3, "加入文件中转站", false),
                    ],
                ) {
                    4 => {
                        self.direct_tool(83)?;
                        if let Some(t) = self.toolbox.as_mut() {
                            t.draft.mode = 1;
                            t.batch_paths(83, items.iter().map(|v| v.path().into()).collect())?;
                            t.draft.source_item = origin;
                            t.render()?;
                        }
                        return Ok(());
                    }
                    n @ (2 | 3) => {
                        self.direct_tool(if n == 2 { 120 } else { 113 })?;
                        if let Some(t) = self.toolbox.as_mut() {
                            let paths = items.iter().map(|i| i.path().to_owned()).collect();
                            if n == 2 {
                                t.draft.source_item = origin;
                                return t.identify_table(paths, None);
                            }
                            t.batch_paths(113, paths)?;
                            t.draft.source_item = origin;
                            return t.render();
                        }
                        return Ok(());
                    }
                    0 => return Ok(()),
                    _ => {}
                }
                self.open(Page::Images)?;
                self.ui.days = 0;
                self.ui.filter = 0;
                self.ui.pending = false;
                self.ui.pending_selection = items.into_iter().collect();
                self.ui.refresh(&self.s);
                self.paint()?;
                return self.image_tools();
            }
            let ids = [2usize, 3, 4, 120, 121, 74, 83, 84, 85, 90, 106, 107, 108, 113, 119];
            let menu = ids.iter().map(|&i| (i as u32, CARDS[i].2, false)).collect::<Vec<_>>();
            let id = popup(self.h, &menu) as usize;
            if id == 0 {
                return Ok(());
            }
            if id == 120 {
                self.direct_tool(id)?;
                if let Some(t) = self.toolbox.as_mut() {
                    t.draft.source_item = origin;
                    return t.identify_table(vec![items[0].path().to_owned()], None);
                }
                return Ok(());
            }
            if matches!(id, 83..=85 | 90) {
                return self.picture_export(id, vec![items[0].path().to_owned()]);
            }
            self.direct_tool(id)?;
            let Some(t) = self.toolbox.as_mut() else { return Ok(()) };
            t.open_path(items[0].path())?;
            t.draft.source_item = origin;
            return t.render();
        }
        if let [Item::File(path)] = &items[..] {
            if Path::new(path).is_dir() {
                let items = [113, 109, 110, 111, 112, 80].map(|id| (id as u32, CARDS[id].2, false));
                let id = popup(self.h, &items) as usize;
                if id == 0 {
                    return Ok(());
                }
                self.direct_tool(id)?;
                if let Some(t) = self.toolbox.as_mut() {
                    t.batch_paths(id, vec![path.clone()])?;
                    t.render()?
                }
                return Ok(());
            }
            let id = if path.to_lowercase().ends_with(".svg") {
                105
            } else if path.to_lowercase().ends_with(".xlsx") {
                68
            } else if path.to_lowercase().ends_with(".rackparts") {
                82
            } else {
                let choice = popup(
                    self.h,
                    &[
                        (113, "加入文件中转站", false),
                        (109, "ZIP 压缩解压", false),
                        (104, "检测文件编码", false),
                        (30, "计算文件摘要", false),
                        (79, "批量重命名", false),
                        (81, "大文件拆分", false),
                    ],
                );
                if choice == 0 {
                    return Ok(());
                }
                choice as usize
            };
            self.direct_tool(id)?;
            if let Some(t) = self.toolbox.as_mut() {
                if id == 109 && path.to_ascii_lowercase().ends_with(".zip") {
                    t.draft.mode = 1
                }
                t.open_path(path)?;
                t.draft.source_item = origin;
                t.render()?
            }
            return Ok(());
        }
        if items.iter().all(|it| matches!(it, Item::File(_))) {
            let dirs = items.len() == 2 && items.iter().all(|it| Path::new(it.path()).is_dir());
            let id = if dirs {
                let chosen = popup(
                    self.h,
                    &[(80, "比较目录", false), (113, "加入文件中转站", false), (110, "重复文件查找", false)],
                );
                if chosen == 0 {
                    return Ok(());
                }
                chosen as usize
            } else {
                113
            };
            self.direct_tool(id)?;
            if let Some(t) = self.toolbox.as_mut() {
                t.batch_paths(id, items.iter().map(|it| it.path().to_owned()).collect())?;
                t.draft.source_item = origin;
                t.render()?
            }
            return Ok(());
        }
        if items.iter().all(|it| matches!(it, Item::File(_) | Item::Image(_))) {
            self.direct_tool(113)?;
            if let Some(win) = self.toolbox.as_mut() {
                win.batch_paths(113, items.iter().map(|i| i.path().to_string()).collect())?;
                win.draft.source_item = origin;
                win.render()?;
            }
            return Ok(());
        }
        if items.iter().any(|it| !matches!(it, Item::Note(_) | Item::Link(_))) {
            self.flash("请分别选择图片或文字");
            return Ok(());
        }
        let mut lines = vec![];
        let mut size = 0;
        for item in &items {
            let text = item.name(&self.s);
            size += text.len();
            if size > 2_000_000 {
                return Err(io::Error::other("所选内容过长，请分批处理"));
            }
            lines.push(text.to_owned());
        }
        let mut ids = launcher::recommendations(&lines[0]);
        if lines[0].contains("{{") && lines[0].contains("}}") && !ids.contains(&89) {
            ids.insert(0, 89)
        }
        if ids.is_empty() {
            self.flash("没有可用文字");
            return Ok(());
        }
        ids.extend([119, 121]);
        if lines.len() == 2 {
            ids.insert(0, 41);
            if lines.iter().all(|s| serde_json::from_str::<serde::de::IgnoredAny>(s).is_ok()) {
                ids.insert(0, 63)
            }
        }
        let menu = ids.iter().map(|&i| (i as u32, CARDS[i].2, false)).collect::<Vec<_>>();
        let id = popup(self.h, &menu) as usize;
        match id {
            0 => return Ok(()),
            41 | 63 if lines.len() == 2 => self.send_text(id, lines.remove(0), lines.pop()),
            _ => self.send_text(id, lines.join(&self.s.merge_separator), None),
        }?;
        if let Some(t) = self.toolbox.as_mut().filter(|t| t.selected == Some(id)) {
            t.draft.source_item = origin;
        }
        Ok(())
    }
    /// 由用户明确选择下一个工具。复用目标草稿的恢复操作，不改变系统剪贴板。
    fn forward_result(&mut self, id: usize) -> io::Result<()> {
        let Some(t) = &self.toolbox else { return Ok(()) };
        if t.busy() || t.draft.result.is_empty() || t.draft.result.len() > 1_000_000 {
            return Err(io::Error::other("结果为空、过长或尚未完成"));
        }
        let origin = t.draft.source_item.clone();
        self.send_text(id, t.draft.result.clone(), None)?;
        if let Some(t) = self.toolbox.as_mut().filter(|v| v.selected == Some(id)) {
            t.draft.source_item = origin;
        }
        Ok(())
    }
    /// 工具结果必须由用户选杆。保留原件及原顺序，不替换已挂的同文记录。
    fn hang_result(&mut self, target: Option<(usize, usize)>) -> io::Result<()> {
        use std::io::Write;
        let Some(t) = self.toolbox.as_mut() else { return Ok(()) };
        if self.s.presenting || t.busy() || t.draft.invalid || t.selected.is_none() || t.selected == Some(91) {
            return Err(io::Error::other("请先完成处理，确认结果后再挂上"));
        }
        let id = t.selected.unwrap();
        if matches!(id, 79 | 81..=85 | 90 | 108 | 109 | 113) && t.draft.exported.is_none() {
            return Err(io::Error::other("请先导出实际文件，再挂回结果，原件保持不变"));
        }
        let scene = self.s.rack();
        let origin =
            t.draft.source_item.as_ref().filter(|(key, _)| *key == scene.id).and_then(|(_, it)| scene.locate(it));
        let (to, slot) = if let Some(target) = target {
            target
        } else {
            let mut menu = Vec::new();
            if origin.is_some() {
                menu.push((90, "挂在原件右侧", true));
            }
            menu.extend(scene.rods.iter().enumerate().map(|(i, r)| (i as u32 + 1, r.name.as_str(), self.ui.row == i)));
            match popup(t.h, &menu) {
                90 => {
                    let Some((r, i)) = origin else { return Ok(()) };
                    (r, i + 1)
                }
                n if n > 0 => (n as usize - 1, usize::MAX),
                _ => return Ok(()),
            }
        };
        if scene.rods.get(to).is_none_or(|r| r.items.len() >= CAPACITY) {
            return Err(io::Error::other("目标杆已满，请换一根杆"));
        }
        let before = self.s.clone();
        let mut created = None;
        let item = if let Some(dir) = t.draft.exported.as_ref().filter(|p| !p.as_os_str().is_empty()) {
            if !dir.is_dir() {
                return Err(io::Error::other("输出目录已移走"));
            }
            let archive = dir.join("中转文件.zip");
            let zipped = matches!((id, t.draft.mode), (83, 1) | (109, 0) | (113, 2));
            let target = if zipped {
                if !archive.is_file() {
                    return Err(io::Error::other("压缩包已移走，请重新打包"));
                }
                archive
            } else {
                dir.clone()
            };
            let path = target.to_string_lossy().to_string();
            self.s.mounted_at.entry(path.clone()).or_insert_with(now);
            Item::File(path)
        } else if matches!(id, 69 | 106 | 119) && t.workbook.is_some()
            || matches!(id, 2 | 53 | 105..=107 | 119) && t.image.is_some()
        {
            let png;
            let (ext, bytes) = if let Some(data) = &t.workbook {
                (
                    if id == 106 {
                        "ico"
                    } else if t.image.is_some() {
                        "jpg"
                    } else {
                        "xlsx"
                    },
                    data.as_slice(),
                )
            } else {
                png = t.image.as_ref().unwrap().png()?;
                ("png", png.as_slice())
            };
            let folder = self.root.join("Imported");
            fs::create_dir_all(&folder)?;
            files::ordinary(&folder)?;
            let path = folder.join(format!("工具结果_{}_{}.{}", now(), id, ext));
            let mut file = fs::File::create_new(&path)?;
            if let Err(e) = file.write_all(bytes).and_then(|_| file.sync_all()) {
                drop(file);
                let _ = fs::remove_file(&path);
                return Err(e);
            }
            created = Some(path.clone());
            let item = Item::from_file(path.to_string_lossy().into_owned());
            if matches!(item, Item::Image(_)) {
                self.s.collect(item.path().to_owned(), false, false);
            } else {
                self.s.mounted_at.insert(item.path().into(), now());
            }
            item
        } else {
            let body = match id {
                120 => t.draft.sheet.delimited(false)?,
                12 if !t.draft.result.is_empty() => t.draft.result.clone(),
                12 | 77 => t.draft.fields[0].clone(),
                _ => t.draft.result.clone(),
            };
            let key = self.s.add_text(body).ok_or_else(|| io::Error::other("没有可挂上的文字或结果过长"))?;
            Item::Note(key)
        };
        if self.s.rack().locate(&item).is_some() {
            self.s = before;
            t.info("相同内容已挂在当前场景，保留原位", false);
            return t.render();
        }
        if !self.s.rack_mut().place(item, to, slot) {
            self.s = before;
            if let Some(path) = created {
                let _ = fs::remove_file(path);
            }
            return Err(io::Error::other("挂杆不可用"));
        }
        self.s.rack_mut().rods[to].collapsed = false;
        self.remember(before);
        if let Err(e) = self.save() {
            if let Some(path) = created {
                let _ = fs::remove_file(path);
            }
            return Err(e);
        }
        self.ui.row = to;
        self.ui.target = to;
        let dir = self.toolbox.as_ref().and_then(|t| t.draft.exported.clone()).filter(|p| !p.as_os_str().is_empty());
        self.log_activity(format!("{} · 已挂回", CARDS[id].2), dir);
        self.paint()?;
        let name = &self.s.rack().rods[to].name;
        if let Some(t) = self.toolbox.as_mut() {
            t.info(&format!("已挂到「{name}」"), false);
            t.render()?;
        }
        records::log(&self.root, &format!("工具结果挂回 编号={id} 目标杆={to}"));
        Ok(())
    }

    fn tools_action(&mut self, a: Action) -> io::Result<()> {
        let Some(t) = &mut self.toolbox else { return Ok(()) };
        if let Action::Tool(i) = a {
            if !self.s.focused() && self.s.recent_tools.first() != Some(&i) {
                self.s.recent_tools.retain(|&v| v != i);
                self.s.recent_tools.insert(0, i);
                self.s.recent_tools.truncate(12);
                self.recent_changed = true;
            }
        }
        match a {
            Action::HangResult => self.hang_result(None),
            Action::StartPage => {
                let rows = [0, 1, 8, 2, 3, 4, 5, 6, 7]
                    .map(|i| (i as u32 + 1, if i == 8 { "最近使用" } else { GROUPS[i] }, self.s.tool_home == i));
                let Some(n) = popup(t.h, &rows).checked_sub(1) else { return Ok(()) };
                self.s.tool_home = n as usize;
                t.act(Action::Group(n as usize))?;
                t.render()?;
                self.save()?;
                records::log(&self.root, &format!("工具箱首页 分类={n}"));
                Ok(())
            }
            Action::OcrLine(index) if matches!(t.selected, Some(3 | 121)) => t.ocr_line(index),
            Action::Lan(5) if t.selected == Some(113) => {
                let files = t.draft.fields[0].lines().map(str::to_owned).collect::<Vec<_>>();
                t.select(Some(128));
                t.lan_files(files)?;
                t.render()
            }
            Action::Lan(_)
            | Action::Open
            | Action::RemoveFile
            | Action::OpenOther
            | Action::OpenFolder
            | Action::Clear
            | Action::Run
            | Action::Cancel
                if t.selected == Some(128) =>
            {
                t.lan_action(a, &self.root)
            }
            Action::Cell(_, _)
            | Action::CellEdit
            | Action::TableOps
            | Action::TablePage(_)
            | Action::TableCopy
            | Action::TableUndo
            | Action::TableScroll(_)
            | Action::Open
            | Action::Cancel
            | Action::Sample
            | Action::Paste
            | Action::Copy
            | Action::Save
            | Action::Run
                if t.selected == Some(120) =>
            {
                t.table_action(if a == Action::Run { Action::Open } else { a })
            }
            Action::Translate(9) if t.selected == Some(121) && !t.separate => self.pop_out(a),
            Action::Translate(_)
            | Action::Open
            | Action::Run
            | Action::Save
            | Action::Sample
            | Action::Paste
            | Action::Clear
                if t.selected == Some(121) =>
            {
                let result = t.translate_action(a, &self.root);
                // 用户在凭据设置期间复制的内容不进入信封或定时清除任务。
                if a == Action::Translate(1) {
                    self.notified = unsafe { GetClipboardSequenceNumber() };
                    self.read_cancelled = true
                }
                result
            }
            Action::FlowLine(line) if t.selected == Some(119) && !t.busy() => {
                t.draft.flow_step = line;
                t.render()
            }
            Action::Flow(i) => self.flow_action(i),
            Action::Run if t.selected == Some(119) => {
                if t.busy() {
                    return Ok(());
                }
                t.draft.flow_preview = false;
                t.act(a)
            }
            Action::RemoveFile if t.selected == Some(113) => {
                let row = unsafe { SendMessageW(t.edit[SOURCE], 0xc9, usize::MAX, 0) }.max(0) as usize;
                let mut current = t.draft.fields[0].lines().collect::<Vec<_>>();
                if row < current.len() {
                    current.remove(row);
                }
                let text = current.join("\n");
                t.draft.restore = None;
                t.draft.fields[0] = text;
                t.write_fields();
                t.changed();
                if !t.draft.fields[0].is_empty() {
                    t.start()?
                }
                t.render()
            }
            Action::CopyFiles if t.selected == Some(113) => {
                let list = t.draft.fields[0].lines().collect::<Vec<_>>();
                if list.is_empty() || !copy_paths(t.h, &list) {
                    return Err(io::Error::other("无法复制所选文件"));
                }
                self.notified = unsafe { GetClipboardSequenceNumber() };
                t.info("文件已复制，可粘贴到目标目录", false);
                t.render()
            }
            Action::ExportBatch
                if t.selected == Some(79)
                    && t.draft.mode == 1
                    && t.draft.fields[0].lines().any(|p| {
                        Path::new(p).starts_with(&self.root)
                            || self.s.images.iter().any(|f| f.eq_ignore_ascii_case(p))
                            || self
                                .s
                                .scenes
                                .iter()
                                .flat_map(|s| &s.rods)
                                .flat_map(|r| &r.items)
                                .any(|item| item.path().eq_ignore_ascii_case(p))
                    }) =>
            {
                Err(io::Error::other("所选文件由晾衣架管理或引用，请使用另存副本以保留关联"))
            }
            Action::ExportBatch if t.selected == Some(90) => {
                let paths = t.draft.fields[0].lines().map(String::from).collect::<Vec<_>>();
                let Some(path) = paths.first() else { return Err(io::Error::other("请先添加图片")) };
                if self.captured || self.file_job.is_some() || t.busy() {
                    return Err(io::Error::other("请先完成当前操作"));
                }
                if paths.iter().any(|p| batch::is_multi(p))
                    && !confirm("动图或多页图片将仅取第一帧，确认生成静态图片副本吗？")
                {
                    return Ok(());
                }
                let (area, k) = monitor(false);
                let mut ed = Editor::existing(Canvas::load_size(path, 32768, 40_000_000)?.0, area.w, area.h)?;
                ed.history_label = format!("批注 {} 张图  ·  画好标注后 Ctrl+Enter 批量另存  ·  原件保留", paths.len());
                ed.batch = paths;
                unsafe {
                    ShowWindow(t.h, SW_MINIMIZE);
                }
                self.close();
                self.show_editor(ed, area, k)
            }
            Action::Style => {
                let choice = popup(
                    t.h,
                    &[
                        (1, "跟随主面板", self.s.tool_theme == 0),
                        (2, "浅色编辑器", self.s.tool_theme == 1),
                        (3, "深色编辑器", self.s.tool_theme == 2),
                        (0, "", false),
                        (4, "记住工具模式和数字参数", self.s.remember_tools),
                        (5, "恢复默认字号", false),
                        (6, "恢复常用工具顺序", false),
                        (7, "清空最近使用", false),
                    ],
                );
                match choice {
                    1..=3 => self.s.tool_theme = choice as usize - 1,
                    4 => {
                        self.s.remember_tools = !self.s.remember_tools;
                        if !self.s.remember_tools {
                            self.s.tool_modes.clear();
                            self.s.tool_numbers.clear();
                            t.modes.clear();
                            t.numbers.clear();
                        }
                    }
                    5 => {
                        self.s.tool_zoom = 16;
                        t.zoom = 16;
                    }
                    6 => self.s.common_tools.clear(),
                    7 => {
                        self.s.recent_tools.clear();
                        t.recent.clear();
                        t.filter();
                    }
                    _ => return Ok(()),
                }
                records::save(&self.root, &self.s)?;
                t.sync_preferences(&self.s)?;
                t.render()
            }
            Action::Zoom(n) if !t.separate => {
                t.act(Action::Zoom(n))?;
                self.s.tool_zoom = t.zoom;
                self.recent_changed = true;
                Ok(())
            }
            Action::MoveCard(from, to) => {
                let mut list = t.list.clone();
                if let (Some(i), Some(j)) = (list.iter().position(|v| *v == from), list.iter().position(|v| *v == to)) {
                    list.remove(i);
                    list.insert(j, from);
                    if t.group == 1 {
                        self.s.favorite_tools = list
                    } else {
                        self.s.common_tools = list
                    }
                    records::save(&self.root, &self.s)?;
                    t.sync_preferences(&self.s)?;
                }
                t.render()
            }
            Action::Detach => self.pop_out(a),
            Action::Order(id) => self.order_favorite(id),
            Action::Tab(_) | Action::Tabs | Action::CloseTab | Action::History | Action::ToggleTodo => {
                t.session_menu(a)
            }
            Action::SaveTask => {
                let value = t.draft.fields[0].trim().to_owned();
                if value.is_empty() {
                    return Err(io::Error::other("请填写便签或待办"));
                }
                self.save_text(None, value, false)?;
                if let Some(win) = &mut self.toolbox {
                    win.draft.dirty = false;
                    win.info("已保存到文字信封", false);
                    win.render()?
                }
                Ok(())
            }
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
                        || confirm("编辑期间剪贴板已经变化。是否替换为编辑后的文字？选择“取消”只保存记录。"));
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
                let mut preferred = launcher::recommendations(&t.draft.result);
                preferred.truncate(5);
                for id in [
                    18, 62, 36, 37, 60, 65, 19, 67, 69, 70, 71, 38, 39, 40, 41, 42, 13, 17, 22, 21, 31, 53, 89, 119,
                    121,
                ] {
                    if !preferred.contains(&id) {
                        preferred.push(id)
                    }
                }
                let menu: Vec<_> = preferred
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
                if !matches!(i, 32..=35 | 23 | 132 | 133 | 135..=138) {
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
        if matches!(m.message, WM_LBUTTONUP | WM_KEYUP)
            && matches!(t.selected, Some(3 | 121))
            && !t.draft.translation.boxes.is_empty()
            && (m.hwnd == t.edit[OUTPUT] || t.selected == Some(121) && m.hwnd == t.edit[SOURCE])
        {
            t.mark_ocr_line(if m.hwnd == t.edit[OUTPUT] { OUTPUT } else { SOURCE })?;
            return Ok(false);
        }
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
                if t.writing_files()
                    && !confirm("局域网连接或文件写入尚未结束。停止任务并关闭工具箱吗？已生成的文件会保留。")
                {
                    return Ok(true);
                }
                if !t.separate {
                    self.persist_tools()?;
                }
                self.toolbox = None;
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
                lan::TIMER => update = t.poll_lan(),
                BACKGROUND => {
                    let mut active = false;
                    for draft in t.drafts.values_mut() {
                        if let Some(job) = &draft.parked {
                            if job.worker.is_finished() {
                                if draft.status != "处理结束，切回查看" {
                                    draft.status = "处理结束，切回查看".into();
                                    update = true
                                }
                            } else {
                                active = true;
                            }
                        }
                    }
                    if !active {
                        t.timer(BACKGROUND, 0);
                    }
                }
                TICK => {
                    let resting = t.resting;
                    let before = t.clocks[1].ended;
                    let quiet = self.s.focused() || self.s.presenting || self.captured;
                    update = t.clock_tick(quiet);
                    if !quiet && t.resting != resting && self.down.is_none() {
                        let msg =
                            if t.resting { "专注完成，休息一下" } else { "休息结束，开始下一轮" };
                        t.render()?;
                        self.flash(msg);
                        return Ok(true);
                    }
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
                if t.selected.is_none() && !paths.is_empty() {
                    // 只读取用户实际拖入的对象，普通路径字符串不会自动打开。
                    let first = Path::new(&paths[0]);
                    let ext = first.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
                    let id = if paths.len() <= 2 && paths.iter().all(|p| Path::new(p).is_dir()) {
                        80
                    } else if paths.len() > 1 {
                        if paths.iter().all(|p| model::is_image(p)) {
                            83
                        } else {
                            113
                        }
                    } else if model::is_image(&paths[0]) {
                        2
                    } else {
                        match ext.as_str() {
                            "xlsx" => 68,
                            "svg" => 105,
                            "wav" => 129,
                            "zip" => 109,
                            "rackparts" => 82,
                            "json" => 18,
                            "yml" | "yaml" => 65,
                            "sql" => 38,
                            "xml" => 39,
                            "csv" | "tsv" => 19,
                            "md" | "markdown" => 70,
                            "java" => 64,
                            "log" => 95,
                            "txt" => 17,
                            _ => 30,
                        }
                    };
                    t.group = CARDS[id].0;
                    t.query.clear();
                    set_text(t.edit[SEARCH_BOX], "");
                    t.filter();
                    t.select(Some(id));
                    if id == 109 && ext == "zip" {
                        t.draft.mode = 1
                    }
                }
                if t.selected == Some(128) {
                    if let Err(e) = t.lan_files(paths) {
                        t.info(&e.to_string(), true)
                    } else {
                        t.info("", false)
                    }
                } else if t.selected == Some(120) {
                    if let Err(e) = t.identify_table(paths, None) {
                        t.info(&e.to_string(), true)
                    }
                } else if let Some(id @ (79..=85 | 90 | 108..=113)) = t.selected {
                    if let Err(e) = t.batch_paths(id, paths) {
                        t.info(&e.to_string(), true)
                    }
                } else if paths.len() > 1 && paths.iter().all(|path| model::is_image(path)) {
                    t.select(Some(83));
                    t.batch_paths(83, paths)?;
                } else if paths.len() != 1 {
                    t.info("每次请拖入一个文件", true)
                } else if let Err(e) = t.open_path(&paths[0]) {
                    t.info(&e.to_string(), true)
                }
                update = true;
            }
            WM_RBUTTONUP if m.hwnd == h => {
                let (x, y) = signed(m.lParam);
                let (x, y) = ((x as f32 / t.ratio) as i32, (y as f32 / t.ratio) as i32);
                if let Some((_, Action::Tool(i) | Action::Star(i) | Action::Tab(i))) =
                    t.hits.iter().rev().find(|(r, _)| r.hit(x, y))
                {
                    a = Action::Order(*i)
                }
            }
            WM_MOUSEWHEEL => {
                let (x, _) = signed(m.lParam);
                let side = (t.frame.as_ref().map_or(0, |c| c.w) as f32 / t.ratio / 6.).clamp(182., 235.) * t.ratio;
                let down = ((m.wParam >> 16) as i16) < 0;
                if t.selected == Some(119)
                    && t.draft.flow_cards
                    && !pressed(17)
                    && m.hwnd == h
                    && (t.collapsed || x >= pos(h).x + side as i32)
                {
                    t.draft.flow_scroll = t.draft.flow_scroll.saturating_add_signed(if down { 1 } else { -1 });
                    update = true
                } else if t.selected == Some(120) && !pressed(17) && (t.collapsed || x >= pos(h).x + side as i32) {
                    a = Action::TableScroll((if pressed(16) { 0 } else { 2 }) + usize::from(down))
                } else if pressed(17) {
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
                if m.message == WM_LBUTTONDOWN && matches!(target, Action::Cell(..)) {
                    unsafe {
                        SetFocus(h);
                    }
                }
                if m.message == WM_LBUTTONDBLCLK && matches!(target, Action::Cell(..)) {
                    t.table_action(target)?;
                    t.table_action(Action::CellEdit)?;
                    return Ok(true);
                }
                if m.message == WM_LBUTTONDOWN && target == Action::DragFiles && t.selected == Some(113) {
                    let list = t.draft.fields[0].lines().collect::<Vec<_>>();
                    if !list.is_empty() {
                        let sent = transfer::drag_selection(
                            &t.draft.fields[0],
                            &list,
                            false,
                            false,
                            (pos(h), Area::default()),
                        )?;
                        t.info(if sent { "已拖出副本，原件保留" } else { "已取消拖出" }, false);
                        t.render()?;
                    }
                    return Ok(true);
                }
                if t.selected.is_none() && t.group <= 1 && t.query.is_empty() && m.message == WM_LBUTTONUP {
                    if let (Action::Tool(from), Action::Tool(to)) = (t.down, target) {
                        if from != to {
                            t.down = Action::None;
                            self.tools_action(Action::MoveCard(from, to))?;
                            return Ok(true);
                        }
                    }
                }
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
            WM_LBUTTONDBLCLK if m.hwnd == t.edit[OUTPUT] && t.selected == Some(62) && t.draft.mode == 0 => {
                a = Action::ToggleNode
            }
            WM_KEYDOWN => {
                let ctrl = pressed(17);
                let field = t.edit.iter().position(|&e| e == m.hwnd);
                match m.wParam {
                    9 if ctrl && !t.tabs.is_empty() => {
                        let current = t.tabs.iter().position(|i| Some(*i) == t.selected).unwrap_or_default();
                        let step = if pressed(16) { t.tabs.len() - 1 } else { 1 };
                        a = Action::Tab(t.tabs[(current + step) % t.tabs.len()])
                    }
                    87 if ctrl && t.selected.is_some() => a = Action::CloseTab,
                    13 if ctrl && pressed(16) && t.selected.is_some() && !t.separate => a = Action::Detach,
                    75 if ctrl => {
                        t.collapsed = false;
                        t.render()?;
                        t.focus(SEARCH_BOX);
                        return Ok(true);
                    }
                    70 if ctrl => {
                        if t.selected.is_some()
                            && !matches!(t.selected, Some(2 | 53 | 55 | 56 | 79..=85 | 90 | 108..=114 | 119..=121))
                        {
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
                    90 if ctrl && t.selected == Some(120) && field != Some(SEARCH_BOX) => a = Action::TableUndo,
                    37..=40 | 33 | 34 if t.selected == Some(120) && field.is_none() && !ctrl => {
                        a = t.table_key(m.wParam);
                    }
                    13 | 113 if t.selected == Some(120) && field.is_none() && !ctrl => a = Action::CellEdit,
                    67 if ctrl && t.selected == Some(120) && field.is_none() => a = Action::TableCopy,
                    86 if ctrl && t.selected == Some(120) && field.is_none() => a = Action::Paste,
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
                    46 if t.selected == Some(128) && field == Some(OUTPUT) && !t.lan.active() => a = Action::RemoveFile,
                    27 if t.selected == Some(128) && t.lan.active() => a = Action::Cancel,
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
            if self.s.remember_tools
                && !t.separate
                && !self.s.focused()
                && matches!(
                    a,
                    Action::Mode(_) | Action::Run | Action::ExportBatch | Action::Tool(_) | Action::Back | Action::Save
                )
            {
                if let Some(id) = t.selected {
                    let m = if let Action::Mode(m) = a { m } else { t.draft.mode };
                    if !modes(id).is_empty()
                        && !matches!(id, 12 | 79 | 91 | 109 | 113)
                        && self.s.tool_modes.get(&id) != Some(&m)
                    {
                        self.s.tool_modes.insert(id, m);
                        t.modes.insert(id, m);
                        self.recent_changed = true;
                    }
                    let n = &t.draft.fields[1];
                    if matches!(id, 2 | 49 | 52 | 59 | 83 | 93 | 100 | 105 | 107 | 117)
                        && !n.is_empty()
                        && n.len() <= 6
                        && n.bytes().all(|b| b.is_ascii_digit())
                        && self.s.tool_numbers.get(&id) != Some(n)
                    {
                        self.s.tool_numbers.insert(id, n.clone());
                        t.numbers.insert(id, n.clone());
                        self.recent_changed = true;
                    }
                }
            }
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
        let shown;
        let text = if self.folded_nodes.is_empty() {
            &self.draft.result
        } else {
            shown =
                self.tree_lines()
                    .map(|(idx, line)| {
                        if self.folded_nodes.contains(&idx) {
                            line.replacen('▾', "▸", 1)
                        } else {
                            line.to_owned()
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
            &shown
        };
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
                    Some(41 | 63) => {
                        if self.selected == Some(41) && self.draft.mode == 1 {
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
                    Some(70) if self.draft.mode == 3 => {
                        let re=regex::Regex::new(r#"(?m)//[^\r\n]*|#[^\r\n]*|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|\b[0-9]+(?:\.[0-9]+)?\b|\b(?:pub|fn|let|enum|match|def|var|const|import|from|async|await|use|int|class|public|static|final|void|function|return|throw|new|if|else|try|catch|for|while|true|false|null|None|SELECT|FROM|WHERE|ORDER|BY)\b"#).unwrap();
                        for mt in re.find_iter(text).take(650) {
                            let t = mt.as_str();
                            let kind = if t.starts_with("//") || t.starts_with('#') {
                                1
                            } else if t.starts_with(['"', '\'']) {
                                2
                            } else if t.starts_with(|c: char| c.is_ascii_digit()) {
                                3
                            } else {
                                0
                            };
                            style(mt.start(), mt.end(), kind)
                        }
                    }
                    Some(70 | 77 | 62) => {
                        let mut at = 0;
                        for line in text.split_inclusive('\n') {
                            let kind = if line.trim_start().starts_with(['▌', '▾', '▸']) {
                                Some(0)
                            } else if line.contains('☑') {
                                Some(1)
                            } else if line.contains('☐') {
                                Some(2)
                            } else if line.starts_with(['│', '┌', '└']) {
                                Some(3)
                            } else {
                                None
                            };
                            if let Some(k) = kind {
                                style(at, at + line.len(), k)
                            }
                            at += line.len();
                        }
                    }
                    Some(18 | 19 | 36 | 37 | 60 | 64 | 65 | 68)
                        if self.selected != Some(19) || self.draft.mode == 1 =>
                    {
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
                    Some(38 | 39 | 67) => {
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

/// 隔离桌面直接打印客户区及原生输入框，始终不采集用户桌面。
pub(super) fn snapshot_edits(h: HWND, frame: &Canvas, fields: &[HWND], path: &Path) -> io::Result<()> {
    let mut shot = Canvas::new(frame.w, frame.h)?;
    let dc = shot.screen_dc();
    unsafe {
        SendMessageW(h, WM_PRINTCLIENT_LOCAL, dc as usize, 4);
        let mut origin = POINT { x: 0, y: 0 };
        ClientToScreen(h, &mut origin);
        for &edit in fields {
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

impl Toolbox {
    pub(super) fn snapshot(&self, path: &Path) -> io::Result<()> {
        let frame = self.frame.as_ref().ok_or_else(|| io::Error::other("工具箱尚未绘制"))?;
        snapshot_edits(self.h, frame, &self.edit, path)
    }
    pub(super) fn visible(&self) -> bool {
        unsafe { IsWindowVisible(self.h) != 0 }
    }
}

/// 用真实工具输出验证挂回时的位置和重复记录处理。
pub(super) fn verify_return(app: &mut App, root: &Path) -> io::Result<()> {
    use crate::verify::{assert_ok, pump};
    app.s.tool_home = 2;
    app.open_tools()?;
    assert_ok(app.toolbox.as_ref().is_some_and(|t| t.group == 2), "工具箱未使用偏好的首页分类")?;
    let settle = |app: &mut App| -> io::Result<()> {
        let deadline = Instant::now() + Duration::from_secs(8);
        pump(app, 60)?;
        while app.toolbox.as_ref().is_some_and(|t| t.busy() || t.job.is_some()) && Instant::now() < deadline {
            pump(app, 40)?
        }
        assert_ok(!app.toolbox.as_ref().unwrap().busy(), "挂回结果未就绪")
    };
    let src = app.s.rack().rods[0].items[0].clone();
    let bytes = fs::read(src.path())?;
    app.send_text(18, r#"{"核对":"运费","数量":3}"#.into(), None)?;
    app.tools_action(Action::Run)?;
    settle(app)?;
    let t = app.toolbox.as_ref().unwrap();
    assert_ok(!t.draft.result.is_empty() && t.hits.iter().any(|p| p.1 == Action::HangResult), "缺少结果挂回按钮")?;
    t.snapshot(&root.join("结果挂回.png"))?;
    let expected = t.draft.result.clone();
    app.hang_result(Some((0, 1)))?;
    assert_ok(
        app.s.rack().rods[0].items[1].name(&app.s) == expected && app.s.rack().rods[0].items[0] == src,
        "挂回落点错误",
    )?;
    let count = app.s.texts.len();
    app.hang_result(Some((0, 1)))?;
    assert_ok(app.s.texts.len() == count, "重复挂回创建新记录")?;
    app.send_text(53, "示例二维码 2027".into(), None)?;
    app.tools_action(Action::Run)?;
    settle(app)?;
    app.hang_result(Some((1, 0)))?;
    let img = &app.s.rack().rods[1].items[0];
    assert_ok(
        matches!(img, Item::Image(_))
            && fs::read(src.path())? == bytes
            && !app.s.owned.contains(img.path())
            && Canvas::load(img.path(), 160).is_ok(),
        "图片挂回不完整",
    )?;
    let input = app.s.images.iter().filter(|s| app.s.screenshots.contains(*s)).take(2).cloned().collect::<Vec<_>>();
    let output = batch::process(
        83,
        1,
        [input.join("\n"), "150".into(), String::new()],
        Some(root.into()),
        &AtomicUsize::new(0),
    )?;
    app.direct_tool(83)?;
    let t = app.toolbox.as_mut().unwrap();
    t.cancel();
    t.draft.mode = 1;
    t.draft.exported = output.exported;
    t.draft.result = output.text;
    t.draft.invalid = false;
    let archive = t.draft.exported.as_ref().unwrap().join("中转文件.zip");
    let zip = zip::ZipArchive::new(fs::File::open(&archive)?)?;
    assert_ok(zip.len() == 2, "图片压缩包内容数量错误")?;
    drop(zip);
    app.hang_result(Some((0, 1)))?;
    assert_ok(
        app.s.rack().rods[0].items[1].path() == archive.to_string_lossy() && fs::read(src.path())? == bytes,
        "挂回 ZIP 结果或原件有误",
    )?;
    app.toolbox.take();
    Ok(())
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
    let normal = pos(h);
    assert_ok(
        t.visible()
            && unsafe { IsZoomed(h) == 0 && GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST == 0 }
            && normal.w == display.w * 9 / 10
            && normal.h == display.h * 9 / 10
            && normal.x == display.x + (display.w - normal.w) / 2
            && normal.y == display.y + (display.h - normal.h) / 2
            && frame.w * 10 >= display.w * 8
            && frame.h * 10 >= display.h * 7,
        &format!(
            "首次工具箱状态异常 可见={} 最大化={} 位置={normal:?} 工作区={display:?}",
            t.visible(),
            unsafe { IsZoomed(h) }
        ),
    )?;
    writeln!(report, "独立工具箱客户区 {} × {}，实际编辑器与原面板位置独立", frame.w, frame.h)?;
    app.open_tools()?;
    assert_ok(app.toolbox.as_ref().unwrap().h == h, "工具窗口重复创建")?;
    app.toolbox.as_ref().unwrap().snapshot(&root.join("工具箱.png"))?;
    // 通过原生关闭事件保存，每次从文件重读，确保窗口记忆不依赖工作恢复。
    let active = |app: &App| app.toolbox.as_ref().unwrap().h;
    let close = |app: &mut App| -> io::Result<()> {
        unsafe { SendMessageW(active(app), WM_CLOSE, 0, 0) };
        pump(app, 110)?;
        assert_ok(app.toolbox.is_none(), "工具箱未响应原生关闭")?;
        app.s = records::load(root)?;
        Ok(())
    };
    let move_window = |h: HWND, area: Area| unsafe {
        SetWindowPos(h, null_mut(), area.x, area.y, area.w, area.h, SWP_NOACTIVATE | SWP_NOZORDER);
    };
    move_window(h, rect(display.x + 18, display.y + 12, display.w * 4 / 5, display.h * 4 / 5));
    pump(app, 80)?;
    let resized = pos(h);
    assert_ok(resized != normal && records::load(root)?.tool_window.is_none(), "调整无效或拖动时写入了窗口配置")?;
    writeln!(report, "工作区 {display:?}，工具箱初始 {normal:?}，移动缩放后 {resized:?}")?;
    close(app)?;
    assert_ok(!app.s.tool_recovery && !root.join("tool-session.json").exists(), "窗口记忆错误开启工作恢复")?;
    app.open_tools()?;
    let h = active(app);
    assert_ok(pos(h) == resized && unsafe { IsZoomed(h) == 0 }, "重开普通工具箱位置或尺寸错误")?;
    unsafe { ShowWindow(h, SW_MAXIMIZE) };
    pump(app, 90)?;
    close(app)?;
    app.open_tools()?;
    let h = active(app);
    assert_ok(unsafe { IsZoomed(h) != 0 && IsWindowVisible(h) != 0 }, "未恢复最大化")?;
    unsafe { ShowWindow(h, SW_MINIMIZE) };
    app.open_tools()?;
    assert_ok(active(app) == h && unsafe { IsZoomed(h) != 0 && IsIconic(h) == 0 }, "未唤回最小化前的最大化窗口")?;
    unsafe { ShowWindow(h, SW_MINIMIZE) };
    close(app)?;
    app.open_tools()?;
    let h = active(app);
    assert_ok(unsafe { IsZoomed(h) != 0 && IsIconic(h) == 0 }, "从最大化最小化关闭后未恢复最大化")?;
    unsafe { ShowWindow(h, SW_RESTORE) };
    pump(app, 90)?;
    assert_ok(pos(h) == resized, "最大化后还原位置错误")?;
    unsafe { ShowWindow(h, SW_MINIMIZE) };
    close(app)?;
    app.open_tools()?;
    let h = active(app);
    assert_ok(unsafe { IsZoomed(h) == 0 && IsIconic(h) == 0 } && pos(h) == resized, "最小化覆盖了普通位置")?;
    let saved = app.s.tool_window;
    app.direct_tool(18)?;
    click(app, Action::Detach)?;
    let extra = app.detached[0].h;
    assert_ok(unsafe { IsZoomed(extra) == 0 && IsWindowVisible(extra) != 0 }, "独立窗口意外最大化或隐藏")?;
    unsafe { ShowWindow(extra, SW_MAXIMIZE) };
    app.event(&MSG { hwnd: extra, message: CLOSE, ..unsafe { zeroed() } })?;
    assert_ok(app.detached.is_empty() && records::load(root)?.tool_window == saved, "独立工具修改了主窗口记忆")?;
    // 未关闭工具箱便退出托盘时沿用同一处保存流程。
    move_window(h, normal);
    pump(app, 70)?;
    app.persist_tools()?;
    app.toolbox = None;
    app.s = records::load(root)?;
    app.open_tools()?;
    assert_ok(pos(active(app)) == normal, "正常退出未记住最后一次调整")?;
    close(app)?;
    app.s.tool_window = Some(([700_000, 800_000, 701_000, 800_700], false));
    app.open_tools()?;
    assert_ok(pos(active(app)) == normal, "离线显示器位置没有回退到普通窗口")?;
    close(app)?;
    app.s.tool_window = None;
    app.save()?;
    app.open_tools()?;
    let h = active(app);
    writeln!(report, "通过 工具箱普通位置与大小、最大化与还原、两种最小化关闭、独立窗口隔离、退出回读和断屏回退")?;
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

    // 真实窗口、原生编辑框和后台任务联动。仅在临时目录写入显式启用的合成恢复样本。
    for (id, name) in [
        (61, "计算器"),
        (62, "JSON树"),
        (63, "结构对比"),
        (65, "YAML"),
        (66, "Cron"),
        (67, "表格转SQL"),
        (69, "Excel导出"),
        (70, "Markdown预览"),
        (71, "表格排版"),
        (73, "批量替换"),
        (75, "时区"),
        (77, "待办"),
        (89, "文字模板"),
    ] {
        app.direct_tool(id)?;
        click(app, Action::Sample)?;
        settle(app)?;
        let t = app.toolbox.as_ref().unwrap();
        assert_ok(
            !t.draft.invalid && !t.draft.result.is_empty(),
            &format!("工具示例运行失败 {id} {}", t.draft.status),
        )?;
        t.snapshot(&root.join(format!("工具-{name}.png")))?;
        if id == 61 {
            assert_ok(t.calculations.len() == 1, "计算未计入历史")?
        }
        if id == 62 {
            unsafe {
                SendMessageW(fields[OUTPUT], EM_SEL, 0, 0);
            }
            click(app, Action::ToggleNode)?;
            assert_ok(
                get_text(fields[OUTPUT]).lines().count() == 1 && get_text(fields[OUTPUT]).starts_with('▸'),
                "折叠树根节点失败",
            )?;
            click(app, Action::ExpandNodes)?;
            assert_ok(get_text(fields[OUTPUT]).lines().count() > 2, "展开 JSON 树失败")?;
        }
        if id == 69 {
            let path = root.join("示例数据.xlsx");
            let data =
                app.toolbox.as_ref().unwrap().workbook.as_ref().ok_or_else(|| io::Error::other("缺少 Excel 工作簿"))?;
            save_bytes(&path, data)?;
            app.direct_tool(68)?;
            app.toolbox.as_mut().unwrap().open_path(&path.to_string_lossy())?;
            settle(app)?;
            let t = app.toolbox.as_ref().unwrap();
            assert_ok(t.draft.result.contains("上海") && t.draft.result.contains("杭州"), "Excel 导入未还原内容")?;
            t.snapshot(&root.join("工具-Excel导入.png"))?
        }
        if id == 77 {
            let before = app.toolbox.as_ref().unwrap().draft.fields[0].clone();
            click(app, Action::ToggleTodo)?;
            settle(app)?;
            assert_ok(app.toolbox.as_ref().unwrap().draft.fields[0] != before, "待办状态未切换")?
        }
    }
    app.direct_tool(75)?;
    click(app, Action::Clear)?;
    let t = app.toolbox.as_mut().unwrap();
    t.draft.fields[1] = "Asia/Shanghai".into();
    t.draft.fields[2] = "Asia/Tokyo".into();
    t.write_fields();
    t.act(Action::Mode(1))?;
    t.act(Action::Run)?;
    settle(app)?;
    assert_ok(app.toolbox.as_ref().unwrap().draft.result.contains("Asia/Tokyo"), "取当前时刻时不应强制输入时间")?;
    app.preview_note("pub fn main() {\n    let a = 42;\n    // 仅预览\n}".into())?;
    settle(app)?;
    let t = app.toolbox.as_ref().unwrap();
    assert_ok(t.draft.mode == 3 && t.draft.result == t.draft.fields[0], "代码预览改变原文")?;
    t.snapshot(&root.join("工具-代码高亮.png"))?;
    let source = input.to_string_lossy().into_owned();
    for (id, name) in [(79, "重命名"), (83, "定量压缩"), (84, "批量水印"), (85, "切图"), (90, "多图标注")]
    {
        app.picture_export(id, vec![source.clone(), root.join("离线二维码.png").to_string_lossy().into_owned()])?;
        settle(app)?;
        let t = app.toolbox.as_ref().unwrap();
        assert_ok(
            t.draft.fields[0].lines().count() == 2 && !t.draft.invalid && !t.draft.result.is_empty(),
            &format!("文件预览错误 {id} {}", t.draft.status),
        )?;
        t.snapshot(&root.join(format!("工具-{name}.png")))?;
    }
    assert_ok(fs::read(&input)? == original, "生成预览更改原图")?;
    app.direct_tool(62)?;
    settle(app)?;
    let previous = app.toolbox.as_ref().unwrap().draft.fields.clone();
    click(app, Action::Detach)?;
    pump(app, 120)?;
    assert_ok(
        app.detached.len() == 1 && app.detached[0].draft.fields == previous && app.detached[0].h != h,
        "独立窗口未复制输入",
    )?;
    let second = app.detached[0].h;
    let other = app.detached[0].edit[SOURCE];
    // 与真实输入相同地替换选区；多行 EDIT 的 WM_SETTEXT 不会发送 EN_CHANGE。
    unsafe {
        SendMessageW(other, EM_SEL, 0, -1);
        SendMessageW(other, 0xc2, 1, wide("{}").as_ptr() as isize);
    }
    pump(app, 150)?;
    assert_ok(get_text(other) == "{}" && app.detached[0].draft.fields[0] == "{}", "独立窗口编辑框变化未同步")?;
    assert_ok(app.toolbox.as_ref().unwrap().draft.fields == previous, "独立窗口输入串入主窗口")?;
    app.event(&MSG { hwnd: second, message: CLOSE, ..unsafe { zeroed() } })?;
    assert_ok(app.detached.is_empty() && app.toolbox.as_ref().unwrap().h == h, "关闭独立窗口影响主窗口")?;
    app.tools_action(Action::Tab(70))?;
    assert_ok(app.toolbox.as_ref().unwrap().draft.mode == 3, "标签切回后丢失代码模式")?;
    let mut sample_crop = Canvas::new(140, 80)?;
    sample_crop.clear(0xff125abc);
    let png = sample_crop.png()?;
    app.send_crop(2, png.clone())?;
    settle(app)?;
    let img = app.toolbox.as_ref().unwrap().image.as_ref().ok_or_else(|| io::Error::other("选区导入未获得图片"))?;
    assert_ok(img.pixels() == sample_crop.pixels(), "选区转工具后像素发生变化")?;
    app.send_crop(74, png)?;
    settle(app)?;
    assert_ok(app.toolbox.as_ref().unwrap().draft.result.starts_with("data:image/png;base64,"), "选区转 Base64 失败")?;
    app.tools_action(Action::Tab(70))?;
    let old = app.s.tool_recovery;
    let file = root.join("tool-session.json");
    app.s.tool_recovery = false;
    app.persist_tools()?;
    assert_ok(!file.exists(), "未授权写入了工具会话")?;
    app.s.tool_recovery = true;
    app.persist_tools()?;
    let content = fs::read_to_string(&file)?;
    assert_ok(
        !content.contains("工具箱.png")
            && !content.contains("离线二维码.png")
            && !content.contains("截图选区.png")
            && !content.contains("data:image/"),
        "工具会话保存了文件路径",
    )?;
    let mut isolated = Toolbox::new(app.ico, &app.s, true)?;
    isolated.restore_session(root)?;
    assert_ok(
        isolated.selected == Some(70)
            && isolated.draft.fields[0].contains("let a = 42")
            && !isolated.tabs.iter().any(|i| from_file(*i)),
        "工具恢复丢失内容或误开文件",
    )?;
    assert_ok(isolated.docs.len() == 2 && !isolated.docs[1].fields[0].is_empty(), "多文档恢复未保留后台文档")?;
    drop(isolated);
    // 任意标签或后台 JSON 文档超限时都要保留窗口和上一份有效副本。
    for background in [false, true] {
        let t = app.toolbox.as_mut().unwrap();
        let draft = if background { &mut t.docs[1] } else { &mut t.draft };
        let saved = std::mem::replace(&mut draft.fields[0], "测".repeat(333_334));
        let close = app.event(&MSG { hwnd: h, message: CLOSE, ..unsafe { zeroed() } });
        assert_ok(
            close.is_err() && app.toolbox.is_some() && fs::read_to_string(&file)? == content,
            "工具超限时关闭了窗口或覆盖了恢复文件",
        )?;
        let t = app.toolbox.as_mut().unwrap();
        let draft = if background { &mut t.docs[1] } else { &mut t.draft };
        draft.fields[0] = saved;
    }
    writeln!(report, "通过 工具工作恢复超限时保留当前窗口、后台文档和上次有效记录")?;
    app.clear_session()?;
    app.s.tool_recovery = old;
    // 新增工作页使用真实命中区完成示例、转换、复制前校对和保存验证。
    for id in (91..=103).chain(115..=118) {
        app.direct_tool(id)?;
        click(app, Action::Sample)?;
        settle(app)?;
        let t = app.toolbox.as_ref().unwrap();
        assert_ok(!t.draft.invalid && !t.draft.result.is_empty(), &format!("新增工具示例 {id} {}", t.draft.status))?;
        if matches!(id, 92 | 96 | 99 | 115 | 118) {
            t.snapshot(&root.join(format!("新版工具-{id}.png")))?
        }
    }

    // 工具使用和导出均在隔离目录中。验证解码及批量工具真正返回结果，原件字节不变。
    let samples = root.join("示例文件");
    fs::create_dir(&samples)?;
    let text_file = samples.join("数据.txt");
    let demo_text = "合成记录\t数字\n演示内容\t2026";
    let (legacy, _, bad) = encoding_rs::GB18030.encode(demo_text);
    assert_ok(!bad, "合成文本编码失败")?;
    fs::write(&text_file, &legacy)?;
    fs::write(samples.join("对照.txt"), &legacy)?;
    let svg_file = samples.join("演示.svg");
    fs::write(
        &svg_file,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="160" height="90"><rect width="160" height="90" rx="12" fill="#116b7c"/><circle cx="80" cy="45" r="23" fill="#83deca"/></svg>"##,
    )?;
    for (id, path) in [(104, &text_file), (105, &svg_file), (106, &input), (107, &input)] {
        app.direct_tool(id)?;
        let t = app.toolbox.as_mut().unwrap();
        if id == 104 {
            t.draft.mode = 2
        }
        t.open_path(&path.to_string_lossy())?;
        settle(app)?;
        let t = app.toolbox.as_ref().unwrap();
        assert_ok(!t.draft.invalid && !t.draft.result.is_empty(), &format!("工具 {id} 处理失败 {}", t.draft.status))?;
        if id == 104 {
            assert_ok(t.draft.result.contains("演示内容"), "GB18030 回读不一致")?
        } else {
            assert_ok(t.image.is_some(), "未生成图像预览")?
        }
        if id == 106 {
            assert_ok(t.workbook.as_ref().is_some_and(|d| d.starts_with(&[0, 0, 1, 0])), "图标输出错误")?
        }
    }
    let gif_path = root.join("拆帧样本.gif");
    {
        let mut gif =
            gif::Encoder::new(fs::File::create_new(&gif_path)?, 64, 48, &[0x16, 0x44, 0x66, 0xd1, 0x55, 0x23])
                .map_err(io::Error::other)?;
        for color in [0, 1] {
            let mut frame = gif::Frame::from_indexed_pixels(64, 48, vec![color; 64 * 48], None);
            frame.delay = 10;
            gif.write_frame(&frame).map_err(io::Error::other)?;
        }
    }
    for id in 108..=113 {
        app.direct_tool(id)?;
        let path = if id == 108 { &gif_path } else { &samples };
        let t = app.toolbox.as_mut().unwrap();
        t.batch_paths(id, vec![path.to_string_lossy().into()])?;
        if matches!(id, 110 | 111) {
            t.start()?
        }
        settle(app)?;
        let t = app.toolbox.as_ref().unwrap();
        let keyword = match id {
            108 => "共 2 帧",
            110 => "重复 1 组",
            112 => "数据.txt",
            _ => "3 个文件",
        };
        assert_ok(
            !t.draft.invalid && t.draft.result.contains(keyword),
            &format!("文件工具 {id} 预览异常 {}", t.draft.status),
        )?;
        if matches!(id, 108 | 109 | 113) {
            app.toolbox.as_mut().unwrap().launch_job(Some(root.to_path_buf()))?;
            settle(app)?;
            let t = app.toolbox.as_ref().unwrap();
            let out = t
                .draft
                .exported
                .as_ref()
                .ok_or_else(|| io::Error::other(format!("文件工具 {id} 未导出 {}", t.draft.status)))?;
            let expected = match id {
                108 => "frame-0002-100ms.png",
                109 => "中转文件.zip",
                _ => "示例文件/数据.txt",
            };
            assert_ok(out.join(expected).is_file(), "批量导出缺失目标文件")?;
        }
    }
    assert_ok(fs::read(&text_file)? == legacy && fs::read(&input)? == original, "批处理修改了源文件")?;
    writeln!(report, "通过 工具页 GB18030、SVG、ICO、去背景、GIF 拆帧、ZIP、查重、统计、文件名与中转复制")?;

    app.direct_tool(114)?;
    click(app, Action::Run)?;
    click(app, Action::Lap)?;
    assert_ok(app.toolbox.as_ref().unwrap().resting, "番茄钟没有切换休息")?;
    app.toolbox.as_ref().unwrap().snapshot(&root.join("工具-番茄钟.png"))?;
    click(app, Action::Reset)?;
    app.direct_tool(119)?;
    click(app, Action::Flow(4))?;
    click(app, Action::Run)?;
    settle(app)?;
    let t = app.toolbox.as_ref().unwrap();
    assert_ok(!t.draft.invalid && t.draft.result.lines().count() == 3, "工具组合未按顺序清理")?;
    t.snapshot(&root.join("工具-工具组合.png"))?;
    let prior = t.draft.fields[1].clone();
    click(app, Action::Flow(5))?;
    click(app, Action::FlowLine(1))?;
    click(app, Action::Flow(6))?;
    assert_ok(app.toolbox.as_ref().unwrap().draft.fields[1].starts_with("去空行"), "未上移所选步骤")?;
    click(app, Action::Flow(7))?;
    assert_ok(app.toolbox.as_ref().unwrap().draft.fields[1] == prior, "下移顺序错误")?;
    click(app, Action::Flow(9))?;
    settle(app)?;
    let t = app.toolbox.as_ref().unwrap();
    assert_ok(t.draft.result.lines().count() == 4 && t.draft.status.contains("试运行"), "试运行未在所选步停止")?;
    t.snapshot(&root.join("工具-步骤预览.png"))?;
    click(app, Action::Flow(8))?;
    assert_ok(app.toolbox.as_ref().unwrap().draft.fields[1].lines().count() == 2, "删除所选步骤失败")?;
    click(app, Action::Flow(11))?;
    assert_ok(app.toolbox.as_ref().unwrap().draft.fields[1] == prior, "撤销步骤没有恢复")?;
    app.direct_tool(120)?;
    click(app, Action::Sample)?;
    let t = app.toolbox.as_ref().unwrap();
    assert_ok(t.draft.sheet.cells.len() == 5, "表格编辑示例行数错误")?;
    t.snapshot(&root.join("工具-截图转表格.png"))?;
    assert_ok(CARDS[128].2 == "局域网传输" && !session::eligible(128), "局域网传输入口或工作恢复范围错误")?;
    app.direct_tool(128)?;
    let t = app.toolbox.as_mut().unwrap();
    assert_ok(!t.lan.active() && t.hits.iter().any(|(_, a)| *a == Action::Lan(0)), "打开工具不应自动监听")?;
    t.snapshot(&root.join("工具-局域网传输.png"))?;
    t.lan_files(vec![root.join("工具-局域网传输.png").to_string_lossy().into_owned()])?;
    t.render()?;
    assert_ok(t.draft.result.contains("工具-局域网传输.png") && !t.lan.active(), "加入文件时意外联网或文件名缺失")?;
    t.snapshot(&root.join("工具-发送清单.png"))?;
    lan::verify_windows(t, root)?;
    assert_ok(!t.writing_files(), "完成后仍阻止退出")?;
    writeln!(report, "通过 独立工具窗口本机回环，两端配对、逐次确认、清单显示、两页交替和保存回读")?;
    app.pop_out(Action::Detach)?;
    assert_ok(
        app.detached.last().is_some_and(|win| !win.lan.active() && win.draft.result.contains("工具-局域网传输.png")),
        "独立窗口没有保留待发送清单",
    )?;
    app.detached.clear();
    app.direct_tool(119)?;
    let t = app.toolbox.as_mut().unwrap();
    t.set_flow("JSON格式化\nExcel 明细");
    t.replace_source(r#"[{"name":"合成资料","total":2}]"#.into());
    t.start()?;
    settle(app)?;
    let result = app.toolbox.as_ref().unwrap().workbook.clone().filter(|v| v.starts_with(b"PK"));
    assert_ok(result.is_some(), "工具组合未生成工作簿")?;
    app.direct_tool(120)?;
    app.direct_tool(119)?;
    let t = app.toolbox.as_ref().unwrap();
    assert_ok(!t.busy() && t.workbook == result && !t.draft.result.is_empty(), "切换标签后丢失已完成的组合结果")?;
    writeln!(report, "通过 开发和日常新增 17 个示例、番茄计时、组合执行与表格校对")?;
    writeln!(
        report,
        "通过 13 个新增示例和 XLSX 往返、5 款文件工具、代码预览、待办、多标签、独立窗口、会话开关和路径排除"
    )?;
    click(app, Action::Back)?;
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
    let clock = &app.toolbox.as_ref().unwrap().clocks[1];
    assert_ok(clock.start.is_some() && clock.limit == Duration::from_secs(1), "倒计时未按输入的一秒启动")?;
    // 模拟调整窗口产生的连续重绘，检查重设系统计时器不会把到期时间向后推。
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(1380) && !app.toolbox.as_ref().unwrap().clocks[1].ended {
        app.event(&MSG { hwnd: h, message: REDRAW, ..unsafe { zeroed() } })?;
        pump(app, 92)?;
    }
    let clock = &app.toolbox.as_ref().unwrap().clocks[1];
    assert_ok(
        clock.ended && clock.start.is_none() && clock.elapsed == clock.limit,
        &format!("重绘时倒计时未正常到期，已过 {:?}，目标 {:?}", clock.duration(), clock.limit),
    )?;
    writeln!(report, "通过 连续重绘中的倒计时正常结束，耗时 {} ms", start.elapsed().as_millis())?;

    // 不启动系统程序或读取交互剪贴板。编辑剪贴板在独立窗口站验收。
    let original_language = app.s.language;
    for language in 0..=1 {
        app.s.language = language;
        lang::set(language);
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
                if language == 1 && mode == 0 && matches!(id, 100 | 113 | 120 | 121 | 128) {
                    t.snapshot(&root.join(format!("en-tool-{id}.png")))?;
                }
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
        writeln!(
            report,
            "通过 {}小窗口下 {pages} 个工作页、{variants} 种模式的输入区边界、互斥和按钮中心命中",
            local("中文", "英文")
        )?;
    }
    app.s.language = original_language;
    lang::set(original_language);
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
    app.direct_tool(119)?;
    let flow = app.toolbox.as_mut().unwrap();
    flow.set_flow("修剪\n复制");
    flow.replace_source("  仅测试、不要复制  ".into());
    flow.draft.flow_cards = true;
    flow.draft.flow_step = 1;
    app.tools_action(Action::Flow(9))?;
    wait(app)?;
    assert_ok(paste() == "两行文字\r\n剪贴板编辑", "试运行写入了隔离剪贴板")?;
    app.tools_action(Action::Run)?;
    app.direct_tool(121)?;
    app.direct_tool(119)?;
    wait(app)?;
    assert_ok(paste() == "两行文字\r\n剪贴板编辑", "切换工具后后台任务改写剪贴板")?;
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
    crate::verify::assert_ok(t.draft.translation.boxes.len() >= 2, "图片提字缺少行坐标")?;
    let line =
        t.hits.iter().find(|(_, a)| *a == Action::OcrLine(1)).ok_or_else(|| io::Error::other("图片第二行不可点击"))?.0;
    let point = |v: i32| (v as f32 * t.ratio).round() as i32;
    let h = t.h;
    let lp = point(line.x + line.w / 2) | (point(line.y + line.h / 2) << 16);
    for message in [WM_LBUTTONDOWN, WM_LBUTTONUP] {
        app.event(&MSG { hwnd: h, message, lParam: lp as isize, ..unsafe { zeroed() } })?;
    }
    let t = app.toolbox.as_ref().unwrap();
    let mut start = 0u32;
    unsafe {
        SendMessageW(t.edit[OUTPUT], 0xb0, (&mut start as *mut u32) as usize, 0);
    }
    crate::verify::assert_ok(start > 0 && t.draft.translation.highlight == Some(1), "点击图片没有选中对应文字")?;
    t.snapshot(&app.root.join("工具-提字.png"))?;
    unsafe {
        SendMessageW(t.edit[OUTPUT], EM_SEL, 0, 0);
    }
    let field = t.edit[OUTPUT];
    app.event(&MSG { hwnd: field, message: WM_LBUTTONUP, ..unsafe { zeroed() } })?;
    crate::verify::assert_ok(
        app.toolbox.as_ref().unwrap().draft.translation.highlight == Some(0),
        "点击文字没有定位到原图",
    )?;
    // 临时译文对比不占用普通对比标签，不得进入输入恢复文件。
    app.send_text(41, "普通草稿".into(), Some("原对比值".into()))?;
    app.direct_tool(121)?;
    app.toolbox.as_mut().unwrap().open_path(path)?;
    let until = Instant::now() + Duration::from_secs(40);
    while app.toolbox.as_ref().unwrap().busy() && Instant::now() < until {
        crate::verify::pump(app, 50)?
    }
    let t = app.toolbox.as_mut().unwrap();
    crate::verify::assert_ok(
        t.image.is_some() && t.draft.fields[0].contains("截图") && !t.draft.translation.boxes.is_empty(),
        "翻译区域提字失败",
    )?;
    t.act(Action::Mode(1))?;
    app.tools_action(Action::Run)?;
    let until = Instant::now() + Duration::from_secs(10);
    while app.toolbox.as_ref().unwrap().busy() && Instant::now() < until {
        crate::verify::pump(app, 50)?
    }
    app.tools_action(Action::OcrLine(1))?;
    let t = app.toolbox.as_ref().unwrap();
    crate::verify::assert_ok(
        t.draft.translation.highlight == Some(1) && unsafe { SendMessageW(t.edit[SOURCE], 0xb0, 0, 0) } != 0,
        "翻译原文与图片没有联动",
    )?;
    app.tools_action(Action::Translate(5))?;
    let t = app.toolbox.as_ref().unwrap();
    crate::verify::assert_ok(
        t.draft.result.contains("Screenshot recognition") && t.image.is_some(),
        "离线译文覆盖失败",
    )?;
    t.snapshot(&app.root.join("工具-翻译.png"))?;
    let original = t.draft.result.clone();
    // 在隔离数据目录用确实损坏的词库触发工作线程失败，避免连接翻译服务。
    let pack = app.root.join("translation.tsv");
    fs::write(&pack, b"bad entry")?;
    app.tools_action(Action::Run)?;
    let until = Instant::now() + Duration::from_secs(10);
    while app.toolbox.as_ref().unwrap().busy() && Instant::now() < until {
        crate::verify::pump(app, 50)?
    }
    fs::remove_file(pack)?;
    let t = app.toolbox.as_ref().unwrap();
    crate::verify::assert_ok(
        t.draft.invalid && t.draft.result == original && t.image.is_some() && !t.draft.translation.boxes.is_empty(),
        "翻译失败后原译文或图片丢失",
    )?;
    let t = app.toolbox.as_mut().unwrap();
    t.draft.result = "手动校对内容".into();
    app.tools_action(Action::Run)?;
    let until = Instant::now() + Duration::from_secs(10);
    while app.toolbox.as_ref().unwrap().busy() && Instant::now() < until {
        crate::verify::pump(app, 50)?
    }
    app.tools_action(Action::Translate(8))?;
    crate::verify::assert_ok(app.toolbox.as_ref().unwrap().draft.result == "手动校对内容", "未保留上一版校对")?;
    app.tools_action(Action::Translate(8))?;
    crate::verify::assert_ok(app.toolbox.as_ref().unwrap().draft.result == original, "无法切回新译文")?;
    app.tools_action(Action::Translate(9))?;
    let normal = app.toolbox.as_ref().unwrap();
    crate::verify::assert_ok(
        normal.selected == Some(121)
            && normal.drafts.get(&41).is_some_and(|d| d.fields[0] == "普通草稿" && d.fields[1] == "原对比值"),
        "对比译文覆盖了普通对比草稿",
    )?;
    let compare = app.detached.last().ok_or_else(|| io::Error::other("未打开临时对比"))?;
    crate::verify::assert_ok(
        compare.separate
            && compare.selected == Some(41)
            && compare.draft.fields[0] == "手动校对内容"
            && compare.draft.fields[1] == original,
        "译文对比没有带入两个版本",
    )?;
    app.detached.clear();
    crate::verify::assert_ok(
        app.send_text(121, "a".repeat(64_001), None).is_err() && app.toolbox.as_ref().unwrap().draft.result == original,
        "过长的原文替换了翻译校对稿",
    )?;
    app.pop_out(Action::Detach)?;
    let detached = app.detached.last().unwrap();
    crate::verify::assert_ok(
        detached.image.is_some() && detached.draft.result == app.toolbox.as_ref().unwrap().draft.result,
        "翻译独立窗口丢失图片或译文",
    )?;
    app.detached.clear();
    app.toolbox = None;
    Ok(())
}

/// 真实读取多图工作网格，确认相同首行在用户决定前不会删除。
pub(super) fn check_ocr_table(app: &mut App) -> io::Result<()> {
    // 消息泵尚未交还时切换两次，保证覆盖“线程已返回但尚未接收”以及“仍在运行”两条路径。
    let token = app.toolbox.as_ref().unwrap().job.as_ref().unwrap().stop.clone();
    app.direct_tool(21)?;
    crate::verify::assert_ok(token.load(Ordering::Relaxed) != usize::MAX, "切换工具取消了进行中的表格识别")?;
    let side = app.toolbox.as_mut().unwrap();
    side.replace_source("中文 样例".into());
    side.start()?;
    let deadline = Instant::now() + Duration::from_secs(8);
    while app.toolbox.as_ref().unwrap().busy() && Instant::now() < deadline {
        crate::verify::pump(app, 40)?
    }
    crate::verify::assert_ok(
        app.toolbox.as_ref().unwrap().draft.result == "%E4%B8%AD%E6%96%87%20%E6%A0%B7%E4%BE%8B",
        "并行工具结果串页",
    )?;
    app.direct_tool(120)?;
    let until = Instant::now() + Duration::from_secs(60);
    while app.toolbox.as_ref().is_some_and(Toolbox::busy) && Instant::now() < until {
        crate::verify::pump(app, 60)?
    }
    let t = app.toolbox.as_ref().unwrap();
    let cells = &t.draft.sheet.cells;
    crate::verify::assert_ok(
        t.image.is_some()
            && cells.len() == 4
            && cells[1].get(1).is_some_and(|s| s == "3690")
            && cells[0] == cells[2]
            && cells[1] == cells[3],
        "相同首行未经确认被当成表头删除",
    )?;
    t.snapshot(&app.root.join("工具-双图校对.png"))?;
    let h = t.h;
    for key in [40, 40, 39] {
        app.event(&MSG { hwnd: h, message: WM_KEYDOWN, wParam: key, ..unsafe { zeroed() } })?;
    }
    crate::verify::assert_ok(
        app.toolbox.as_ref().unwrap().draft.status.contains("第 2 张"),
        "键盘移动表格光标没有跟随第二张图片",
    )?;
    app.tools_action(Action::Cell(3, 1))?;
    let t = app.toolbox.as_ref().unwrap();
    crate::verify::assert_ok(
        t.draft.status.contains("第 2 张") && t.draft.status.contains("1 行"),
        "选中第二张的行后未关联当前图片或标记疑似表头",
    )?;
    app.direct_tool(121)?;
    app.direct_tool(120)?;
    crate::verify::assert_ok(app.toolbox.as_ref().unwrap().image.is_some(), "切换标签后丢失表格原图")?;
    app.toolbox = None;
    Ok(())
}

pub(super) fn verify_voice(app: &mut App, path: &Path, root: &Path) -> io::Result<()> {
    if !path.starts_with(root.parent().and_then(|v| v.parent()).unwrap_or(root))
        || path.file_name().is_none_or(|s| s != "双句.wav")
    {
        return Err(io::Error::other("请使用隔离预置语音样本"));
    }
    app.direct_tool(129)?;
    let t = app.toolbox.as_mut().unwrap();
    t.open_path(path.to_str().unwrap())?;
    let deadline = Instant::now() + Duration::from_secs(45);
    while t.busy() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
        t.finish()?;
    }
    verify::assert_ok(
        t.draft.result.lines().count() >= 2 && t.draft.result.contains("开会"),
        "离线听写未覆盖两段语音",
    )?;
    t.render()?;
    t.snapshot(&root.join("录音转文字.png"))?;
    Ok(())
}
