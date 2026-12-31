//! 快捷启动只在用户唤起时取一次剪贴板，检索和建议都在本机完成。
use super::*;
use pinyin::ToPinyin;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Target {
    Tool(usize, bool),
    Record(Item),
    Answer(String),
    App(Item),
    Indexed(Item),
    Picture(usize),
}
#[derive(Default)]
pub(crate) struct Launcher {
    pub rows: Vec<Target>,
    pub cursor: usize,
    pub clip: String,
    pub image_sequence: Option<u32>,
    pub preferred: Vec<usize>,
    pub recent: Vec<usize>,
    pub mode: usize,
    pub filter: usize,
    scope: usize,
    pub pinned: bool,
    assign: Option<u8>,
    target: Option<(HWND, HWND)>,
    pub held: Option<(Act, i32, i32)>,
    query: String,
    apps: Vec<Item>,
    found: Vec<Item>,
    failed: bool,
    due: Option<Instant>,
    task: Option<std::thread::JoinHandle<(String, Option<Vec<Item>>)>>,
}

/// 只匹配人类可读的名称、标题、标签和正文前段，避免每次按键转换整份大文档。
pub(crate) fn phonetic(text: &str, query: &str) -> bool {
    if query.len() < 2 || !query.bytes().all(|c| c.is_ascii_alphanumeric()) || text.is_ascii() {
        return false;
    }
    let (mut initials, mut full) = (String::new(), String::new());
    for ch in text.chars().take(96) {
        if let Some(py) = ch.to_pinyin() {
            let syllable = py.plain();
            initials.push(syllable.as_bytes()[0] as char);
            full.push_str(syllable);
        } else if ch.is_ascii_alphanumeric() {
            initials.push(ch.to_ascii_lowercase());
            full.push(ch.to_ascii_lowercase());
        }
    }
    initials.contains(query) || full.contains(query)
}

/// 识别只确定推荐顺序，不执行命令、访问网址或写入剪贴板。
pub(crate) fn recommendations(text: &str) -> Vec<usize> {
    let s = text.trim();
    if s.is_empty() || s.len() > 1_000_000 {
        return vec![];
    }
    let mut ids = if s.contains("{{") && s.contains("}}") && s.len() < 8192 {
        vec![89, 77]
    } else if s.starts_with(['{', '[']) && serde_json::from_str::<serde::de::IgnoredAny>(s).is_ok() {
        vec![18, 62, 60, 37, 36, 65, 69]
    } else if model::web(s) {
        vec![47, 53, 21]
    } else if (matches!(s.len(), 10 | 13) && s.bytes().all(|b| b.is_ascii_digit()))
        || (s.len() <= 25
            && s.contains(':')
            && s.as_bytes().get(4).is_some_and(|b| matches!(b, b'-' | b'/'))
            && tools::convert::date_ms(s, true).is_ok())
    {
        vec![24]
    } else if s.starts_with('#') && matches!(s.len(), 4 | 7 | 9) && s[1..].bytes().all(|c| c.is_ascii_hexdigit())
        || ["rgb(", "hsl(", "hsv("].iter().any(|p| s.get(..4).is_some_and(|v| v.eq_ignore_ascii_case(p)))
    {
        vec![25]
    } else if matches!(
        s.split_whitespace().next().unwrap_or("").to_ascii_lowercase().as_str(),
        "select" | "with" | "insert" | "delete" | "update" | "create" | "alter" | "drop" | "explain"
    ) {
        if s.contains('?') {
            vec![98, 38]
        } else if s.get(..12).is_some_and(|v| v.eq_ignore_ascii_case("create table")) {
            vec![97, 96, 38]
        } else {
            vec![38]
        }
    } else if s.starts_with('<') && s.ends_with('>') {
        if s.contains("#{") && (s.contains("<select") || s.contains("<mapper")) {
            vec![99, 39]
        } else {
            vec![39]
        }
    } else if s.contains("Caused by:")
        || s.lines().take(20).any(|v| v.trim_start().starts_with("at ") && v.contains(".java:"))
    {
        vec![94, 95]
    } else if s
        .lines()
        .take(16)
        .filter(|v| {
            v.split_whitespace()
                .take(6)
                .any(|w| matches!(w.trim_matches(['[', ']']), "INFO" | "DEBUG" | "TRACE" | "WARN" | "ERROR" | "FATAL"))
        })
        .take(2)
        .count()
        >= 2
    {
        vec![95, 94, 102]
    } else if s
        .lines()
        .take(12)
        .filter(|v| {
            v.trim_start().split_once(':').is_some_and(|(name, value)| {
                !name.is_empty()
                    && !name.contains([' ', '\t', '"', '{'])
                    && (value.is_empty() || value.starts_with(' '))
            })
        })
        .take(2)
        .count()
        >= 2
    {
        vec![65, 18]
    } else if s.contains('\n') && s.lines().next().is_some_and(|x| x.contains([',', '\t'])) {
        vec![19, 71, 67]
    } else if s.contains("class ") && s.contains('{') {
        vec![64]
    } else if s.starts_with("# ") || s.contains("](") || s.contains("**") {
        vec![70]
    } else if s.len() <= 256 && calculate(s).is_ok() && s.contains(['+', '-', '*', '/', '^', '%']) {
        vec![61]
    } else {
        vec![]
    };
    for id in [13, 42, 17, 51, 53, 22, 70, 77] {
        if !ids.contains(&id) {
            ids.push(id)
        }
    }
    ids
}

/// 智能分组与启动器共用格式判断，只应用于未手动归类的新内容。
pub fn category(v: &str) -> &'static str {
    match recommendations(v).first().copied() {
        Some(18) => "JSON",
        Some(47) => "链接",
        Some(24) => "时间戳",
        Some(25) => "颜色",
        Some(38 | 96..=99) => "SQL",
        Some(94 | 95) => "日志",
        Some(65) => "YAML",
        Some(39 | 64) => "代码",
        Some(19) => "表格",
        Some(70) => "Markdown",
        Some(89) => "模板",
        _ if v.contains("=>")
            || v.contains("fn ") && v.contains('{')
            || v.contains("function ")
            || v.contains("def ") && v.contains(':')
            || v.contains("();") =>
        {
            "代码"
        }
        _ => "",
    }
}

/// 计算器只接受十进制数字、括号及算术运算符，限制输入和嵌套深度。
pub(crate) fn calculate(text: &str) -> io::Result<String> {
    fn error() -> io::Error {
        io::Error::other("请检查算式、括号和除数")
    }
    fn expr(input: &mut &str, min: u8, depth: u8) -> io::Result<f64> {
        if depth > 40 {
            return Err(error());
        }
        *input = input.trim_start();
        let mut x = match input.as_bytes().first().copied() {
            Some(op @ (b'-' | b'+')) => {
                *input = &input[1..];
                let x = expr(input, 5, depth + 1)?;
                if op == b'-' {
                    -x
                } else {
                    x
                }
            }
            Some(b'(') => {
                *input = &input[1..];
                let v = expr(input, 0, depth + 1)?;
                *input = input.trim_start().strip_prefix(')').ok_or_else(error)?;
                v
            }
            _ => {
                let n = input.bytes().take_while(|c| c.is_ascii_digit() || *c == b'.').count();
                let x = input[..n].parse::<f64>().map_err(|_| error())?;
                *input = &input[n..];
                x
            }
        };
        loop {
            *input = input.trim_start();
            let Some(op) = input.as_bytes().first().copied() else { break };
            let (l, r) = match op {
                b'+' | b'-' => (1, 2),
                b'*' | b'/' | b'%' => (3, 4),
                b'^' => (6, 5),
                _ => break,
            };
            if l < min {
                break;
            }
            *input = &input[1..];
            let rhs = expr(input, r, depth + 1)?;
            x = match op {
                b'+' => x + rhs,
                b'-' => x - rhs,
                b'*' => x * rhs,
                b'/' => x / rhs,
                b'%' => x % rhs,
                _ => x.powf(rhs),
            };
            if !x.is_finite() {
                return Err(error());
            }
        }
        if x.is_finite() {
            Ok(x)
        } else {
            Err(error())
        }
    }
    if text.len() > 2048 {
        return Err(error());
    }
    let normalized =
        text.trim().trim_start_matches('=').replace('×', "*").replace('÷', "/").replace('（', "(").replace('）', ")");
    let mut rest = normalized.as_str();
    let v = expr(&mut rest, 0, 0)?;
    if !rest.trim().is_empty() {
        return Err(error());
    }
    Ok(if v == 0. {
        "0".into()
    } else if v.abs() < 1e-10 || v.abs() >= 1e15 {
        format!("{v}")
    } else {
        format!("{v:.12}").trim_end_matches('0').trim_end_matches('.').to_owned()
    })
}

/// 键位只接受程序已经支持的操作，不把拖入内容当成可执行参数。
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Binding {
    Empty,
    Tool(usize),
    Command(usize),
    Item(Item),
}
impl Binding {
    pub(super) fn valid(&self, notes: &std::collections::HashSet<&String>) -> bool {
        match self {
            Self::Empty => true,
            Self::Tool(i) => *i < tools::CARDS.len() && *i != 88,
            Self::Command(i) => *i < SHORTCUTS.len() && *i != 25,
            Self::Item(Item::Link(link)) => model::web(link) && link.len() <= 8192,
            Self::Item(Item::Note(id)) => notes.contains(id),
            Self::Item(it) => {
                Path::new(it.path()).is_absolute()
                    && !it.path().contains(['\0', '\r', '\n'])
                    && it.path().len() <= 32767
            }
        }
    }
}
const ROWS: [&[u8]; 4] = [b"1234567890", b"QWERTYUIOP", b"ASDFGHJKL", b"ZXCVBNM"];
pub(super) fn valid_key(key: u8) -> bool {
    key.is_ascii_uppercase() || key.is_ascii_digit()
}
fn binding(s: &State, k: u8) -> Option<Binding> {
    if let Some(value) = s.rack().bindings.get(&k) {
        return (!matches!(value, Binding::Empty)).then(|| value.clone());
    }
    let cmd = match k {
        b'S' => 1,
        b'R' => 23,
        b'T' => 20,
        b'N' => 24,
        b'C' => 26,
        b'V' => 3,
        b'F' => 21,
        b'G' => 0,
        b'J' => return Some(Binding::Tool(18)),
        b'O' => return Some(Binding::Tool(3)),
        b'Z' => return Some(Binding::Tool(113)),
        _ => return None,
    };
    Some(Binding::Command(cmd))
}
fn label(value: &Binding, s: &State) -> String {
    match value {
        Binding::Empty => String::new(),
        Binding::Tool(id) => lang::label(tools::CARDS[*id].2).into_owned(),
        Binding::Command(id) => lang::label(SHORTCUTS[*id].0).into_owned(),
        Binding::Item(it) => it.label(s).lines().next().unwrap_or("").to_string(),
    }
}
/// 查询目录和排除目录都按完整路径段匹配，排除项优先。
fn allowed(path: &str, roots: &[String], skip: &[String]) -> bool {
    let path = path.replace('/', "\\").to_lowercase();
    let p = Path::new(&path);
    let within = |dir: &String| p.starts_with(dir.replace('/', "\\").to_lowercase());
    path.as_bytes().get(1) == Some(&b':')
        && p.is_absolute()
        && !path[2..].contains(':')
        && !p.components().any(|p| matches!(p, std::path::Component::ParentDir))
        && (roots.is_empty() || roots.iter().any(within))
        && !skip.iter().any(within)
}
/// 只枚举两处开始菜单，跳过目录联接。文件搜索独立走 Windows 索引，不递归扫描用户目录。
fn apps() -> Vec<Item> {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::UI::Shell::{FOLDERID_CommonPrograms, FOLDERID_Programs};
    let mut roots: Vec<_> = [known(&FOLDERID_CommonPrograms), known(&FOLDERID_Programs)]
        .into_iter()
        .flatten()
        .filter(|p| files::local_entry(p).is_ok())
        .collect();
    let mut out = vec![];
    let mut names = std::collections::HashSet::new();
    let mut budget = 8192usize;
    while let Some(dir) = roots.pop() {
        let Ok(entries) = fs::read_dir(dir) else { continue };
        for entry in entries.flatten() {
            if budget == 0 {
                return out;
            }
            budget -= 1;
            let Ok(m) = entry.metadata() else { continue };
            if m.file_attributes() & (0x400 | 0x1000 | 0x40000 | 0x400000 | 2) != 0 {
                continue;
            }
            let path = entry.path();
            if m.is_dir() {
                roots.push(path);
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|n| n.to_str()) else { continue };
            if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) && names.insert(stem.to_lowercase()) {
                out.push(Item::File(path.to_string_lossy().into_owned()));
            }
        }
    }
    out.sort_by_cached_key(|v| v.path().to_lowercase());
    out
}
fn query_sql(query: &str) -> Option<String> {
    // 仅查询文件名。用户输入只作为文字值，拒绝 LIKE 通配符和控制符。
    if query.chars().count() < 2
        || query.chars().count() > 100
        || query.contains(['%', '[', ']', '*', '?'])
        || query.chars().any(char::is_control)
    {
        return None;
    }
    let terms: Vec<_> =
        query.split_whitespace().map(|s| format!("System.FileName LIKE '%{}%'", s.replace('\'', "''"))).collect();
    // ItemPathDisplay 在中文系统上可能使用“桌面”等本地化名字，并非可打开的物理路径。
    let predicate = terms.join(" AND ");
    (!terms.is_empty()&&terms.len()<=8).then(|| format!(
        "SELECT TOP 120 System.ItemUrl FROM SYSTEMINDEX WHERE SCOPE='file:' AND {predicate} ORDER BY System.DateModified DESC"
    ))
}
/// 后台直接通过系统 ADO 查询文件名，脚本、网络和全文解析都不参与。COM 对象在本线程释放。
fn indexed(sql: &str, roots: &[String], skip: &[String]) -> windows::core::Result<Vec<Item>> {
    use windows::{
        core::{w as wstr, BSTR, GUID, PCWSTR},
        Win32::System::{Com::*, Variant::VARIANT},
    };
    unsafe fn invoke(
        object: &IDispatch,
        name: PCWSTR,
        method: DISPATCH_FLAGS,
        args: &mut [VARIANT],
    ) -> windows::core::Result<VARIANT> {
        let mut id = 0;
        object.GetIDsOfNames(&GUID::zeroed(), &name, 1, 0, &mut id)?;
        let mut params = DISPPARAMS::default();
        if !args.is_empty() {
            params.rgvarg = args.as_mut_ptr();
            params.cArgs = args.len() as u32;
        }
        let mut result = VARIANT::default();
        object.Invoke(id, &GUID::zeroed(), 0, method, &params, Some(&mut result), None, None)?;
        Ok(result)
    }
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let result = (|| {
            let cls = CLSIDFromProgID(wstr!("ADODB.Recordset"))?;
            let rs: IDispatch = CoCreateInstance(&cls, None, CLSCTX_INPROC_SERVER)?;
            invoke(
                &rs,
                wstr!("Open"),
                DISPATCH_METHOD,
                &mut [
                    VARIANT::from("Provider=Search.CollatorDSO;Extended Properties='Application=Windows';"),
                    VARIANT::from(sql),
                ],
            )?;
            let fields = IDispatch::try_from(&invoke(&rs, wstr!("Fields"), DISPATCH_PROPERTYGET, &mut [])?)?;
            let field =
                IDispatch::try_from(&invoke(&fields, wstr!("Item"), DISPATCH_PROPERTYGET, &mut [0i32.into()])?)?;
            let mut matches = Vec::new();
            while !bool::try_from(&invoke(&rs, wstr!("EOF"), DISPATCH_PROPERTYGET, &mut [])?)? && matches.len() < 36 {
                if let Ok(p) = BSTR::try_from(&invoke(&field, wstr!("Value"), DISPATCH_PROPERTYGET, &mut [])?) {
                    let raw = p.to_string();
                    if let Some(name) = raw.strip_prefix("file:") {
                        let name = name.strip_prefix("///").unwrap_or(name).replace('/', "\\");
                        if allowed(&name, roots, skip) && files::local_entry(Path::new(&name)).is_ok() {
                            matches.push(Item::from_file(name))
                        }
                    }
                }
                invoke(&rs, wstr!("MoveNext"), DISPATCH_METHOD, &mut [])?;
            }
            Ok(matches)
        })();
        CoUninitialize();
        result
    }
}

impl Launcher {
    pub fn search(&mut self, text: &str, list: &[Item], state: &State) {
        let q = text.trim().to_lowercase();
        if q != self.query || self.scope != self.filter {
            self.query = q.clone();
            self.scope = self.filter;
            self.cursor = 0;
            self.found.clear();
            self.failed = false;
            self.due = (self.mode == 0
                && matches!(self.filter, 0 | 4)
                && state.local_index
                && !state.focused()
                && !q.starts_with(['#', '='])
                && query_sql(&q).is_some())
            .then(|| Instant::now() + Duration::from_millis(300));
        }
        self.rows.clear();
        if self.mode == 1 {
            return;
        }
        if self.mode == 2 {
            let matches = |it: &Item| {
                let name = it.label(state);
                q.is_empty()
                    || name.to_lowercase().contains(&q)
                    || phonetic(name, &q)
                    || it.name(state).to_lowercase().contains(&q)
                    || state.clip_source && state.origins.get(it.path()).is_some_and(|v| v.to_lowercase().contains(&q))
            };
            let mut clips = Vec::new();
            if matches!(self.filter, 0 | 1 | 4) {
                for n in &state.texts {
                    let it = Item::Note(n.id.clone());
                    if (self.filter != 4 || state.favorites.contains(&it))
                        && (q.is_empty()
                            || n.content.to_lowercase().contains(&q)
                            || n.title.to_lowercase().contains(&q)
                            || phonetic(&n.title, &q)
                            || state.clip_source
                                && state.origins.get(&n.id).is_some_and(|v| v.to_lowercase().contains(&q)))
                    {
                        clips.push((n.activity(), it))
                    }
                }
            }
            if matches!(self.filter, 0 | 2 | 4) {
                for p in &state.images {
                    let it = Item::Image(p.clone());
                    if (self.filter != 4 || state.favorites.contains(&it)) && matches(&it) {
                        clips.push((state.image_added.get(p).copied().unwrap_or(0), it))
                    }
                }
            }
            if matches!(self.filter, 0 | 3 | 4) {
                for p in &state.file_clips {
                    let it = Item::File(p.clone());
                    if matches(&it) {
                        clips.push((0, it))
                    }
                }
            }
            clips.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
            self.rows.extend(clips.into_iter().map(|(_, it)| Target::Record(it)));
        } else {
            let app = |it: &&Item| {
                let name = it.label(state);
                let lower = name.to_lowercase();
                q.split_whitespace().all(|v| lower.contains(v) || phonetic(name, v))
            };
            if self.filter == 1 {
                self.rows.extend(self.apps.iter().filter(app).cloned().map(Target::App));
                if state.suggest_apps && !state.focused() {
                    self.rows.sort_by_key(|v| match v {
                        Target::App(it) => state.recent_apps.iter().position(|p| p == it.path()).unwrap_or(usize::MAX),
                        _ => usize::MAX,
                    });
                }
            } else if self.filter == 2 {
                let ids: Vec<_> =
                    if q.is_empty() { (0..tools::CARDS.len()).collect() } else { tools::search_tools(&q) };
                self.rows.extend(
                    ids.into_iter()
                        .filter(|i| *i != 88)
                        .map(|i| Target::Tool(i, self.preferred.contains(&i) && !self.clip.is_empty())),
                );
            } else if self.filter == 3 {
                let mounted = state.rack().rods.iter().flat_map(|r| &r.items);
                self.rows.extend(
                    mounted
                        .filter(|it| {
                            q.is_empty()
                                || list.contains(it)
                                || it.label(state).to_lowercase().contains(&q)
                                || phonetic(it.label(state), &q)
                        })
                        .cloned()
                        .map(Target::Record),
                );
            } else if self.filter == 0 {
                self.local_matches(&q, list, state);
                if q.is_empty() && state.suggest_apps && !state.focused() {
                    let recent = state
                        .recent_apps
                        .iter()
                        .filter_map(|path| self.apps.iter().find(|it| it.path() == path))
                        .take(3)
                        .cloned()
                        .map(Target::App);
                    let spot = self.rows.len().min(3);
                    self.rows.splice(spot..spot, recent);
                }
                if !q.is_empty() && !q.starts_with(['#', '=']) {
                    let mut extra: Vec<_> = self.apps.iter().filter(app).take(28).cloned().map(Target::App).collect();
                    if self.rows.is_empty() {
                        self.rows.append(&mut extra)
                    } else {
                        self.rows.splice(1..1, extra.drain(..extra.len().min(3)));
                        self.rows.extend(extra);
                    }
                }
            }
            // 索引结果晚到时追加，已有数字和高亮位置保持不变。
            if matches!(self.filter, 0 | 4) {
                for it in &self.found {
                    if !self.rows.iter().any(
                        |v| matches!(v,Target::Record(r)|Target::App(r) if r.path().eq_ignore_ascii_case(it.path())),
                    ) {
                        self.rows.push(Target::Indexed(it.clone()))
                    }
                }
            }
        }
        self.cursor = self.cursor.min(self.rows.len().saturating_sub(1));
    }

    fn local_matches(&mut self, text: &str, list: &[Item], state: &State) {
        let q = text.trim().to_lowercase();
        if q.is_empty() {
            if self.image_sequence.is_some() {
                self.rows.extend([Target::Picture(0), Target::Picture(1), Target::Picture(2)])
            }
            for &id in self.preferred.iter().take(3) {
                self.rows.push(Target::Tool(id, true))
            }
            for &id in state.favorite_tools.iter().chain(&self.recent).chain(&[18, 0, 41, 24, 53, 25, 13, 17]) {
                if id < tools::CARDS.len()
                    && id != 88
                    && !self.rows.iter().any(|t| matches!(t, Target::Tool(i,_) if *i == id))
                {
                    self.rows.push(Target::Tool(id, false));
                }
            }
            return;
        }
        if q.starts_with('=') || q.contains(['+', '-', '*', '/', '%', '^', '×', '÷']) {
            if let Ok(value) = calculate(&q) {
                self.rows.push(Target::Answer(value))
            }
        }
        let mut ids = tools::search_tools(&q);
        ids.retain(|i| *i != 88);
        ids.sort_by_key(|&i| {
            let name = tools::CARDS[i].2.to_lowercase();
            (!name.starts_with(&q), !state.favorite_tools.contains(&i), !self.recent.contains(&i))
        });
        for id in ids.into_iter().take(4) {
            self.rows.push(Target::Tool(id, self.preferred.contains(&id) && !self.clip.is_empty()));
        }
        self.rows.extend(list.iter().take(100).cloned().map(Target::Record));
        for id in tools::search_tools(&q) {
            if id != 88 && !self.rows.iter().any(|t| matches!(t,Target::Tool(i,_) if *i==id)) {
                self.rows.push(Target::Tool(id, self.preferred.contains(&id)));
            }
        }
    }

    pub(super) fn size(&self, s: &State) -> (i32, i32) {
        match self.mode {
            1 => (798, 416),
            2 if s.clip_horizontal => (790, 309),
            _ => (626, 508),
        }
    }
    pub(super) fn page_size(&self, s: &State) -> usize {
        if self.mode == 2 && s.clip_horizontal {
            5
        } else {
            7
        }
    }
    /// 键盘、搜索结果和剪贴板共用原生搜索框。视图切换不重建应用主窗口。
    pub(super) fn draw(&self, c: &mut Canvas, s: &State, ui: &mut Ui) {
        use paint::{BLUE, MUTED, PALE};
        let (w, h) = self.size(s);
        let hover = ui.hot;
        c.card(rect(8, 8, w - 16, h - 16));
        if s.glass {
            c.frost(rect(8, 8, w - 16, h - 16))
        }
        c.rounded(rect(23, 22, 278, 36), 11, 0xfff0f5fa);
        for (i, title) in ["搜索", "键位直达", "剪贴板"].iter().enumerate() {
            let a = Act::QuickView(i);
            let r = rect(26 + i as i32 * 91, 25, 90, 30);
            if self.mode == i || hover == a {
                c.rounded(r, 9, if self.mode == i { WHITE } else { PALE })
            }
            c.text(title, r, 14, if self.mode == i { BLUE } else { MUTED }, self.mode == i, true);
            ui.hits.push((r, a));
        }
        let title = self
            .assign
            .map(|k| {
                if lang::english() {
                    format!("Bind to {}", k as char)
                } else {
                    format!("选一项绑定到 {}", k as char)
                }
            })
            .unwrap_or_else(|| {
                if lang::english() && s.rack().name == "默认场景" {
                    "Default scene".into()
                } else {
                    s.rack().name.clone()
                }
            });
        c.literal(&title, rect(317, 24, w - if self.mode == 2 { 536 } else { 465 }, 32), 13, MUTED, false, false);
        if self.mode == 2 {
            desk::button(
                c,
                &mut ui.hits,
                Act::QuickFilter(9),
                rect(w - 211, 25, 65, 30),
                if self.pinned { "已固定" } else { "固定" },
                self.pinned,
                hover,
            );
        }
        desk::button(c, &mut ui.hits, Act::QuickFilter(8), rect(w - 138, 25, 72, 30), "设置", false, hover);
        desk::button(c, &mut ui.hits, Act::Close, rect(w - 59, 25, 34, 30), "×", false, hover);
        if self.mode == 1 {
            c.text(
                "按对应键直接使用 · 拖入文件或网址进行绑定，右键可更换",
                rect(26, 65, w - 52, 25),
                13,
                MUTED,
                false,
                false,
            );
            for (i, row) in ROWS.iter().enumerate() {
                for (j, &k) in row.iter().enumerate() {
                    let x = 26 + j as i32 * 74 + [0, 0, 21, 57][i];
                    let y = 98 + i as i32 * 67;
                    let a = Act::DeckKey(k);
                    let r = rect(x, y, 68, 60);
                    let bind = binding(s, k);
                    let on = hover == a || self.held.is_some_and(|v| v.0 == a);
                    let tint = match bind {
                        Some(Binding::Command(1 | 23)) => 0xffb4405f,
                        Some(Binding::Command(24 | 26 | 3)) => 0xff107664,
                        Some(Binding::Tool(_)) => 0xff7554be,
                        _ => BLUE,
                    };
                    let tone = if c.dark { 0xffaad3ff } else { tint };
                    c.rounded(rect(x, y + 2, 68, 60), 10, if on { tone } else { paint::HAIR });
                    c.rounded(
                        r,
                        10,
                        if on {
                            PALE
                        } else if bind.is_some() {
                            if c.dark {
                                0xff243545
                            } else {
                                0xfff4f8ff
                            }
                        } else {
                            if c.dark {
                                0xff141e2b
                            } else {
                                0xfff7f9fc
                            }
                        },
                    );
                    let key = char::from(k).to_string();
                    if let Some(b) = bind {
                        c.literal(&key, rect(x + 6, y + 3, 15, 18), 12, BLUE, true, true);
                        let icon = rect(x + 21, y + 6, 27, 27);
                        let style = s.rack().key_style.get(&k);
                        if let Some(path) = style.map(|s| &s.1).filter(|p| !p.is_empty()) {
                            ui.thumb(c, &Item::Image(path.clone()), icon, s)
                        } else {
                            match &b {
                                Binding::Item(it @ (Item::Image(_) | Item::File(_))) => ui.thumb(c, it, icon, s),
                                Binding::Tool(t) => tools::icons::icon(c, *t, icon, tone),
                                _ => {
                                    let symbol = match b {
                                        Binding::Command(1) => "✂",
                                        Binding::Command(3) => "▧",
                                        Binding::Command(23) => "●",
                                        Binding::Command(24) => "✎",
                                        Binding::Command(26) => "▤",
                                        Binding::Command(0) => "⌂",
                                        Binding::Command(20) => "⊞",
                                        Binding::Command(21) => "⌕",
                                        Binding::Item(Item::Link(_)) => "↗",
                                        _ => "◆",
                                    };
                                    c.text(symbol, icon, 19, tone, true, true)
                                }
                            }
                        }
                        if ui.deck_conflicts.contains(&k) {
                            c.text("!", rect(x + 49, y + 2, 16, 19), 14, paint::RED, true, true)
                        }
                        let text = style.map(|v| v.0.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| {
                            if lang::english() {
                                match b {
                                    Binding::Command(23) => "Record".into(),
                                    Binding::Command(24) => "Note".into(),
                                    Binding::Command(26) => "Clips".into(),
                                    Binding::Command(21) => "Find".into(),
                                    Binding::Command(0) => "Rack".into(),
                                    Binding::Command(3) => "Pin".into(),
                                    Binding::Tool(3) => "OCR".into(),
                                    Binding::Tool(18) => "JSON".into(),
                                    Binding::Tool(113) => "Shelf".into(),
                                    _ => label(&b, s),
                                }
                            } else {
                                label(&b, s)
                            }
                        });
                        c.literal(&text, rect(x + 3, y + 35, 62, 21), 11, INK, true, true);
                    } else {
                        c.literal(&key, r, 18, MUTED, false, true)
                    }
                    ui.hits.push((r, a));
                }
            }
            desk::button(c, &mut ui.hits, Act::QuickView(0), rect(w - 181, 299, 152, 60), "搜索并绑定", false, hover);
            if let Act::DeckKey(k) = hover {
                if let Some(b) = binding(s, k) {
                    c.literal(
                        &format!("{}    ·    {}", k as char, label(&b, s)),
                        rect(24, h - 43, w - 48, 24),
                        13,
                        BLUE,
                        true,
                        true,
                    );
                    return;
                }
            }
            c.text(
                "拖动交换位置    ·    Tab 切换视图    ·    Esc 关闭",
                rect(24, h - 43, w - 48, 24),
                12,
                MUTED,
                false,
                true,
            );
            return;
        }
        let clip = self.mode == 2;
        let horizontal = clip && s.clip_horizontal;
        let search = rect(24, 68, w - 48, 39);
        c.rounded(search, 10, if ui.searching { BLUE } else { 0xffdfe8f2 });
        c.rounded(search.inset(1), 9, WHITE);
        c.outline(rect(37, 79, 13, 13), true, 1.8, BLUE);
        c.stroke(&[(48, 90), (54, 96)], 1.9, BLUE);
        if !ui.searching {
            if ui.query.is_empty() {
                c.text(
                    if clip {
                        "搜索历史、收藏或来源"
                    } else {
                        "应用、文件、工具、记录、#标签或算式"
                    },
                    rect(63, 68, w - 98, 39),
                    14,
                    MUTED,
                    false,
                    false,
                )
            } else {
                c.literal(&ui.query, rect(63, 68, w - 98, 39), 15, INK, false, false)
            }
        }
        ui.hits.push((search, Act::Query));
        let groups = if clip {
            ["最近", "文字", "图片", "文件", "收藏"]
        } else {
            ["综合", "应用", "工具", "挂件", "文件"]
        };
        for (i, g) in groups.iter().enumerate() {
            let a = Act::QuickFilter(i);
            let r = rect(24 + i as i32 * 72, 116, 65, 27);
            let on = self.filter == i;
            if on || hover == a {
                c.rounded(r, 8, PALE)
            }
            c.text(g, r, 13, if on { BLUE } else { MUTED }, on, true);
            ui.hits.push((r, a));
        }
        let n = self.page_size(s);
        let start = self.cursor / n * n;
        let message = if self.pending() {
            "正在查找…".into()
        } else if self.failed {
            "索引不可用".into()
        } else {
            format!(
                "{}  /  {}       {} 项",
                if self.rows.is_empty() { 0 } else { start / n + 1 },
                self.rows.len().div_ceil(n),
                self.rows.len()
            )
        };
        c.text(&message, rect(w - 194, 116, 170, 27), 12, MUTED, false, true);
        if self.rows.is_empty() {
            let prompt = if self.mode == 0 && self.filter == 4 && !s.local_index {
                "文件搜索未开启 · 点右上角设置选择范围"
            } else if self.mode == 0 && self.filter == 4 && ui.query.trim().chars().count() < 2 {
                "输入至少两个字符查询已索引文件名"
            } else if clip && self.filter == 3 {
                "可在剪贴板设置中收藏文件路径"
            } else {
                "没有匹配的记录"
            };
            c.text(prompt, rect(24, if horizontal { 181 } else { 251 }, w - 48, 58), 14, MUTED, false, true)
        }
        for (j, target) in self.rows.iter().enumerate().skip(start).take(n) {
            let pos = (j - start) as i32;
            let r = if horizontal { rect(24 + 150 * pos, 152, 142, 104) } else { rect(24, 151 + 44 * pos, w - 48, 41) };
            let active = j == self.cursor;
            if active || horizontal {
                c.rounded(r, 9, if active { PALE } else { 0xfff4f7fb })
            }
            let (kind, name, badge) = match target {
                Target::Answer(value) => ("计算", value.as_str(), "回车复制"),
                Target::Tool(id, carry) => (
                    "工具",
                    tools::CARDS[*id].2,
                    if *carry {
                        "带入剪贴板"
                    } else if s.favorite_tools.contains(id) {
                        "已收藏"
                    } else if self.recent.contains(id) {
                        "最近使用"
                    } else {
                        ""
                    },
                ),
                Target::Picture(i) => {
                    ("图片", ["贴出剪贴板图片", "编辑剪贴板图片", "识别图片二维码"][*i], "带入剪贴板")
                }
                Target::Record(it) => (
                    match it {
                        Item::Image(_) => "图片",
                        Item::Note(_) => "文字",
                        Item::Link(_) => "网页",
                        _ => "文件",
                    },
                    it.label(s),
                    "",
                ),
                Target::App(it) => (
                    "应用",
                    it.label(s),
                    if s.suggest_apps && !s.focused() && s.recent_apps.contains(&it.path().to_string()) {
                        "最近使用"
                    } else {
                        "开始菜单"
                    },
                ),
                Target::Indexed(it) => ("文件", it.label(s), "系统索引"),
            };
            let icon = if horizontal { rect(r.x + 43, r.y + 7, 56, 44) } else { rect(r.x + 36, r.y + 5, 32, 31) };
            match target {
                Target::Tool(i, _) => tools::icons::icon(c, *i, icon, BLUE),
                Target::Record(it @ (Item::Image(_) | Item::File(_))) | Target::App(it) => ui.thumb(c, it, icon, s),
                _ => {
                    c.rounded(icon, 6, if active { WHITE } else { PALE });
                    c.text(kind, icon, 12, BLUE, true, true)
                }
            }
            c.literal(
                &(pos + 1).to_string(),
                rect(r.x + 5, r.y + 5, 23, if horizontal { 20 } else { 30 }),
                12,
                MUTED,
                true,
                true,
            );
            let name_area =
                if horizontal { rect(r.x + 7, r.y + 53, r.w - 14, 22) } else { rect(r.x + 84, r.y, 310, 41) };
            let title = name.lines().next().unwrap_or_default();
            if matches!(target, Target::Tool(..) | Target::Picture(_)) {
                c.text(title, name_area, 14, INK, active, horizontal)
            } else {
                c.literal(title, name_area, 14, INK, active, horizontal)
            }
            let detail = if let Target::Record(it) = target {
                let stamp = match it {
                    Item::Note(id) => s.texts.iter().find(|v| v.id == *id).map(|n| n.activity()),
                    Item::Image(p) => s.image_added.get(p).copied(),
                    _ => None,
                };
                let source = s.origins.get(it.path()).filter(|_| s.clip_source).map_or("", String::as_str);
                format!("{}  {}", source, stamp.map(local_stamp).unwrap_or_default()).trim().to_owned()
            } else if let Target::Tool(i, _) = target {
                if badge.is_empty() {
                    lang::label(tools::CARDS[*i].3).into_owned()
                } else {
                    lang::label(badge).into_owned()
                }
            } else {
                lang::label(badge).into_owned()
            };
            let tail = if horizontal { rect(r.x + 6, r.y + 77, r.w - 12, 20) } else { rect(r.x + 401, r.y, 169, 41) };
            c.literal(&detail, tail, 11, MUTED, false, true);
            ui.hits.push((r, Act::Launch(j)));
        }
        let help = if clip {
            if self.pinned {
                "固定中 · 单击复制，空格预览，右键管理"
            } else {
                "Alt + 数字  粘贴     空格  预览     右键  管理     Esc  关闭"
            }
        } else {
            "↑ ↓  选择      Alt + 数字  使用      右键  更多操作      Tab  切换"
        };
        c.text(help, rect(15, h - 43, w - 30, 24), 12, MUTED, false, true);
    }
    fn pending(&self) -> bool {
        self.task.is_some() || self.due.is_some()
    }
}

impl App {
    /// 仅在打开面板后查本机索引，最多一个任务在途。迟到结果按查询文字核对。
    pub(super) fn poll_local_search(&mut self) -> io::Result<()> {
        let Some(p) = &mut self.ui.launcher else {
            self.timer(LOCAL_SEARCH, 0);
            return Ok(());
        };
        if p.held.is_some() {
            return Ok(());
        }
        let mut refresh = false;
        if p.task.as_ref().is_some_and(|t| t.is_finished()) {
            let (q, rows) = p.task.take().unwrap().join().map_err(|_| io::Error::other("本机检索线程异常"))?;
            if q == "\0" {
                p.apps = rows.unwrap_or_default();
                self.app_cache = Some((Instant::now(), p.apps.clone()));
            } else if q == p.query
                && p.mode == 0
                && matches!(p.filter, 0 | 4)
                && !self.s.focused()
                && self.s.local_index
            {
                p.failed = rows.is_none();
                if p.failed {
                    records::log(&self.root, "系统文件名索引不可用，保留其他搜索结果")
                }
                // 查询在后台进行，等待期间用户可能收窄了目录范围。
                p.found = rows
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|it| allowed(it.path(), &self.s.index_roots, &self.s.index_skip))
                    .collect();
            }
            refresh = true;
        }
        if p.task.is_none() && p.due.is_some_and(|at| at <= Instant::now()) {
            p.due = None;
            let q = p.query.clone();
            if let Some(sql) = query_sql(&q).filter(|_| self.s.local_index && !self.s.focused()) {
                let roots = self.s.index_roots.clone();
                let skip = self.s.index_skip.clone();
                p.task = Some(std::thread::Builder::new().spawn(move || {
                    let result = indexed(&sql, &roots, &skip).ok();
                    (q, result)
                })?);
            }
        }
        let prev = if refresh && p.mode == 0 && p.filter == 0 { p.rows.clone() } else { vec![] };
        if !p.pending() {
            self.timer(LOCAL_SEARCH, 0)
        }
        if refresh {
            self.ui.refresh(&self.s);
            if let Some(p) = &mut self.ui.launcher {
                if !prev.is_empty() && !p.query.is_empty() {
                    p.rows.sort_by_key(|v| prev.iter().position(|old| old == v).unwrap_or(usize::MAX));
                }
            }
            self.paint()?
        }
        Ok(())
    }

    pub(super) fn quick_view(&mut self, mode: usize) -> io::Result<()> {
        if self.captured || self.s.presenting {
            return Ok(());
        }
        if mode == 0 {
            if self.ui.launcher.as_ref().is_some_and(|p| p.mode == 0) {
                return self.action(Act::Query);
            }
            return self.launcher();
        }
        let prior = self.ui.launcher.as_ref();
        let target = prior.map_or_else(paste_target, |p| p.target);
        let panel = Launcher { mode, target, ..Default::default() };
        records::log(&self.root, &format!("快捷面板 视图={mode}"));
        self.open_quick(Some(panel))
    }

    pub(super) fn quick_filter(&mut self, id: usize) -> io::Result<()> {
        let Some(p) = self.ui.launcher.as_mut() else { return Ok(()) };
        let mode = p.mode;
        if id <= 4 {
            p.filter = id;
            p.cursor = 0;
        } else if id == 9 {
            p.pinned = !p.pinned;
            let pin = p.pinned;
            topmost(self.h, pin)?;
            return self.paint();
        } else if id == 8 {
            let sel = match mode {
                2 => popup(
                    self.h,
                    &[
                        (20, "横向卡片", self.s.clip_horizontal),
                        (21, "跟随鼠标", self.s.clip_near),
                        (22, "记录新内容的来源应用", self.s.clip_source),
                        (23, "剪贴板设置", false),
                        (1, "设定浮窗快捷键", false),
                    ],
                ),
                1 => popup(
                    self.h,
                    &[
                        (1, "设定键位面板快捷键", false),
                        (3, "恢复本场景预设键位", false),
                        (4, "调整全局直达组合…", false),
                    ],
                ),
                _ => popup(
                    self.h,
                    &[
                        (1, "设定快捷启动按键", false),
                        (10, "搜索 Windows 索引文件", self.s.local_index),
                        (14, "优先显示最近打开的应用", self.s.suggest_apps),
                        (11, "仅搜索指定目录…", !self.s.index_roots.is_empty()),
                        (12, "排除目录…", !self.s.index_skip.is_empty()),
                        (13, "查看范围或清空目录限制…", false),
                    ],
                ),
            };
            match sel {
                1 => return self.action(Act::Binding([21, 25, 26][mode])),
                3 if confirm("恢复当前场景的预设键位？其他场景不受影响。") => {
                    self.s.rack_mut().bindings.clear();
                    self.s.rack_mut().key_style.clear();
                }
                4 => return self.binding_prefix(),
                10 => self.s.local_index = !self.s.local_index,
                14 => {
                    if !self.s.suggest_apps
                        && !confirm("仅记住从这里成功启动的最近 12 个应用路径，关闭后清除。启用吗？")
                    {
                        return Ok(());
                    }
                    self.s.suggest_apps = !self.s.suggest_apps;
                    if !self.s.suggest_apps {
                        self.s.recent_apps.clear();
                    }
                }
                11 | 12 => {
                    let Some(dir) = select_directory("选择本机搜索目录") else { return Ok(()) };
                    files::local_entry(Path::new(&dir))?;
                    let list = if sel == 11 { &mut self.s.index_roots } else { &mut self.s.index_skip };
                    if list.len() >= 16 {
                        return Err(io::Error::other("最多设置 16 个目录"));
                    }
                    if !list.contains(&dir) {
                        list.push(dir)
                    }
                }
                13 => {
                    let roots = if self.s.index_roots.is_empty() {
                        "系统已索引的本机目录".into()
                    } else {
                        self.s.index_roots.join("\n")
                    };
                    let skips = if self.s.index_skip.is_empty() { "无".into() } else { self.s.index_skip.join("\n") };
                    if confirm(&format!("搜索范围\n{roots}\n\n排除目录\n{skips}\n\n清空范围设置并关闭文件搜索吗？"))
                    {
                        self.s.index_roots.clear();
                        self.s.index_skip.clear();
                        self.s.local_index = false
                    } else {
                        return Ok(());
                    }
                }
                20 => self.s.clip_horizontal = !self.s.clip_horizontal,
                21 => self.s.clip_near = !self.s.clip_near,
                22 => {
                    if !self.s.clip_source
                        && !confirm(
                            "仅为之后收集的内容保留来源程序名，不记录窗口标题。关闭此项将清除这些名称。启用吗？",
                        )
                    {
                        return Ok(());
                    }
                    self.s.clip_source = !self.s.clip_source;
                    if !self.s.clip_source {
                        self.s.origins.clear();
                    }
                }
                23 => {
                    self.ui.preferences = 7;
                    return self.open(Page::Settings);
                }
                _ => return Ok(()),
            }
            p.found.clear();
            p.scope = usize::MAX;
            self.save()?;
            self.end_search();
            self.layout(None, false);
            self.sync_bindings();
            records::log(&self.root, &format!("修改快捷面板偏好 类别={mode} 操作={sel}"));
        }
        self.ui.hot = Act::None;
        self.ui.refresh(&self.s);
        self.timer(LOCAL_SEARCH, 60);
        self.paint()?;
        if mode != 1 {
            self.action(Act::Query)?
        }
        Ok(())
    }
    /// 切换场景不会改写用户在另一个场景固定的键位。
    pub(super) fn bind(&mut self, key: u8, value: Binding) -> io::Result<()> {
        if !valid_key(key) || !value.valid(&self.s.texts.iter().map(|t| &t.id).collect()) {
            return Err(io::Error::other("无法绑定这个项目"));
        }
        if let Some(old) = binding(&self.s, key) {
            if old == value {
                return Ok(());
            }
            if !confirm(&format!(
                "要替换 {} 键上的「{}」吗？",
                char::from(key),
                label(&old, &self.s).chars().take(48).collect::<String>()
            )) {
                return Ok(());
            }
        }
        self.s.rack_mut().bindings.insert(key, value);
        self.s.rack_mut().key_style.remove(&key);
        self.save()?;
        records::log(&self.root, &format!("设置场景键位 编号={key}"));
        self.sync_bindings();
        self.paint()
    }
    pub(super) fn binding_menu(&mut self, k: u8) -> io::Result<()> {
        let choice = popup(
            self.h,
            &[
                (1, "应用或文件…", false),
                (2, "文件夹…", false),
                (3, "网址…", false),
                (4, "搜索工具或挂件…", false),
                (5, "常用操作…", false),
                (6, "更改图标和标题…", false),
                (7, "清空此键", false),
                (8, "恢复预设", false),
            ],
        );
        let b = match choice {
            1 | 2 => {
                let Some(p) = (if choice == 1 { choose(false, "") } else { directory() }) else { return Ok(()) };
                Binding::Item(Item::from_file(p))
            }
            3 => {
                let Some(p) = input("绑定网址 · http 或 https", "https://", false) else { return Ok(()) };
                Binding::Item(Item::Link(p.trim().into()))
            }
            4 => {
                self.quick_view(0)?;
                if let Some(p) = &mut self.ui.launcher {
                    p.assign = Some(k);
                }
                return self.paint();
            }
            5 => {
                let items = SHORTCUTS
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| *i != 25)
                    .map(|(i, (name, _))| (i as u32 + 1, *name, false))
                    .collect::<Vec<_>>();
                let i = popup(self.h, &items);
                if i == 0 {
                    return Ok(());
                }
                Binding::Command(i as usize - 1)
            }
            6 => {
                if binding(&self.s, k).is_none() {
                    self.flash("请先绑定一个操作");
                    return Ok(());
                }
                let old = self.s.rack().key_style.get(&k).cloned().unwrap_or_default();
                let Some(title) = input("自定义键位标题 · 留空恢复", &old.0, false) else { return Ok(()) };
                let icon = match popup(
                    self.h,
                    &[(1, "选择本机图片…", false), (2, "使用默认图标", false), (3, "保留当前图标", false)],
                ) {
                    1 => {
                        let Some(p) = choose(false, "png") else { return Ok(()) };
                        files::local_entry(Path::new(&p))?;
                        Canvas::load_size(&p, 56, 24_000_000)?;
                        p
                    }
                    2 => String::new(),
                    3 => old.1,
                    _ => return Ok(()),
                };
                let title = title.trim().chars().take(18).collect::<String>();
                if title.is_empty() && icon.is_empty() {
                    self.s.rack_mut().key_style.remove(&k);
                } else {
                    self.s.rack_mut().key_style.insert(k, (title, icon));
                }
                self.save()?;
                return self.paint();
            }
            7 | 8 => {
                self.s.rack_mut().bindings.insert(k, Binding::Empty);
                if choice == 8 {
                    self.s.rack_mut().bindings.remove(&k);
                }
                self.s.rack_mut().key_style.remove(&k);
                self.save()?;
                self.sync_bindings();
                return self.paint();
            }
            _ => return Ok(()),
        };
        self.bind(k, b)
    }
    pub(super) fn use_binding(&mut self, k: u8) -> io::Result<()> {
        if self.s.presenting || self.captured {
            return Ok(());
        }
        let Some(b) = binding(&self.s, k) else { return self.binding_menu(k) };
        if matches!(b, Binding::Command(26 | 21)) && self.ui.launcher.is_some() {
            return self.quick_view(if matches!(b, Binding::Command(26)) { 2 } else { 0 });
        }
        self.close();
        match b {
            Binding::Command(i) => self.command(SHORTCUTS[i].1),
            Binding::Tool(id) => self.direct_tool(id),
            Binding::Item(it) => {
                if matches!(&it,Item::Note(id) if !self.s.texts.iter().any(|t|t.id==*id)) {
                    return Err(io::Error::other("便签已移除，请重新绑定"));
                }
                self.copy(&it)
            }
            Binding::Empty => Ok(()),
        }
    }

    pub(super) fn binding_prefix(&mut self) -> io::Result<()> {
        let current = self.s.rack().key_prefix;
        let opts = [0, 3, 6, 5, 7];
        let id = popup(
            self.h,
            &[
                (1, "只在面板内使用", current == 0),
                (2, "Ctrl + Alt + 键位", current == 3),
                (3, "Ctrl + Shift + 键位", current == 6),
                (4, "Alt + Shift + 键位", current == 5),
                (5, "Ctrl + Alt + Shift + 键位", current == 7),
            ],
        );
        if id == 0 {
            return Ok(());
        }
        self.s.rack_mut().key_prefix = opts[id as usize - 1];
        self.save()?;
        self.sync_bindings();
        self.paint()
    }
    /// 只注册显式绑定且在当前场景启用的键。常规快捷键有优先权。
    pub(super) fn sync_bindings(&mut self) {
        self.ui.deck_conflicts.clear();
        if std::env::args_os().nth(1).is_some_and(|s| s == "--verify") {
            return;
        }
        let scene = self.s.rack();
        unsafe {
            for k in self.registered_keys.drain(..) {
                UnregisterHotKey(self.h, 300 + k as i32);
            }
            if !self.s.shortcuts
                || self.s.presenting
                || self.ui.quiet & organize::QUIET_DIRECT != 0
                || scene.key_prefix == 0
            {
                return;
            }
            for (&k, b) in &scene.bindings {
                if matches!(b, Binding::Empty) || !valid_key(k) {
                    continue;
                }
                if RegisterHotKey(self.h, 300 + k as i32, scene.key_prefix | MOD_NOREPEAT, k as u32) == 0 {
                    self.ui.deck_conflicts.push(k)
                } else {
                    self.registered_keys.push(k)
                }
            }
        }
        if !self.ui.deck_conflicts.is_empty() {
            records::log(&self.root, &format!("键位直达冲突 数量={}", self.ui.deck_conflicts.len()));
            self.flash("有直达键冲突，可在键位面板查看")
        }
    }
    pub(super) fn binding_target(&mut self, b: Binding) -> io::Result<()> {
        let Some(key) = input("绑定到哪个键？输入一个英文字母或数字", "", false) else {
            return Ok(());
        };
        let key = key.trim().to_ascii_uppercase();
        if key.len() != 1 || !valid_key(key.as_bytes()[0]) {
            return Err(io::Error::other("请输入一个英文字母或数字"));
        }
        self.bind(key.as_bytes()[0], b)?;
        self.quick_view(1)
    }
    pub(super) fn result_menu(&mut self, i: usize) -> io::Result<()> {
        let Some(p) = &self.ui.launcher else { return Ok(()) };
        let Some(target) = p.rows.get(i).cloned() else { return Ok(()) };
        let clip = p.mode == 2;
        let it = match target {
            Target::Record(it) | Target::App(it) | Target::Indexed(it) => it,
            Target::Tool(t, _) => {
                let id = popup(
                    self.h,
                    &[
                        (1, "使用工具", false),
                        (2, "绑定到键位…", false),
                        (3, "收藏工具", self.s.favorite_tools.contains(&t)),
                    ],
                );
                return match id {
                    1 => self.launch_entry(i),
                    2 => self.binding_target(Binding::Tool(t)),
                    3 => {
                        if self.s.favorite_tools.contains(&t) {
                            self.s.favorite_tools.retain(|n| *n != t)
                        } else {
                            self.s.favorite_tools.push(t)
                        }
                        self.change()
                    }
                    _ => Ok(()),
                };
            }
            _ => return Ok(()),
        };
        let mut options = vec![
            (1, if clip { "复制或粘贴" } else { "使用" }, false),
            (2, "挂到当前场景", false),
            (3, "发送到工具…", false),
            (4, "绑定到键位…", false),
        ];
        if matches!(it, Item::Image(_) | Item::File(_)) {
            options.extend([(5, "打开所在位置", false), (6, "复制路径", false)]);
        }
        if matches!(it, Item::Image(_) | Item::Note(_)) {
            options.push((7, "贴到桌面", false));
            if clip {
                options.push((8, "收藏", self.s.favorites.contains(&it)))
            }
        }
        if matches!(it, Item::Image(_)) {
            options.push((9, "标注", false))
        }
        if matches!(it, Item::Note(_)) {
            options.push((10, "编辑文字…", false))
        }
        match popup(self.h, &options) {
            1 => self.launch_entry(i),
            2 => self.mount_result(it),
            3 => {
                self.close();
                self.send_items(vec![it])
            }
            4 => self.binding_target(Binding::Item(it)),
            5 => {
                self.close();
                if !shell("explorer.exe", Some(&format!("/select,\"{}\"", it.path()))) {
                    self.flash("无法定位文件")
                }
                Ok(())
            }
            6 => {
                let ok = copy_text(self.h, it.path());
                self.notice_copy(ok, false);
                Ok(())
            }
            7 => {
                self.close();
                self.pin_item(it, false)
            }
            8 => {
                if !self.s.favorites.remove(&it) {
                    self.s.favorites.insert(it);
                }
                self.change()
            }
            9 => {
                self.close();
                self.load_photo(it.path(), files::Photo::Edit)
            }
            10 => self.edit_note(&it),
            _ => Ok(()),
        }
    }
    pub(super) fn mount_result(&mut self, it: Item) -> io::Result<()> {
        let row = self.s.rack().default;
        if let Some((r, _)) = self.s.rack().locate(&it) {
            self.ui.row = r;
            return self.open(Page::Rack);
        }
        if matches!(it, Item::Image(_) | Item::File(_)) {
            return self.add_paths(vec![it.path().to_string()], row, usize::MAX);
        }
        let before = self.s.clone();
        if self.s.rack_mut().place(it.clone(), row, usize::MAX) {
            self.s.mounted_at.entry(it.path().into()).or_insert_with(now);
            self.remember(before);
            self.save()?;
            self.ui.row = row;
            self.open(Page::Rack)
        } else {
            Err(io::Error::other("目标杆已满"))
        }
    }
    /// 浮窗关闭后只向之前记录的原生可写控件粘贴。固定模式、焦点改变或不支持时保留剪贴板。
    fn paste_history(&mut self, it: Item) -> io::Result<()> {
        let Some(p) = &self.ui.launcher else { return Ok(()) };
        let pinned = p.pinned;
        let mut target = p.target;
        if !pinned {
            let ours = unsafe {
                let active = GetForegroundWindow();
                active == self.h || self.search_field.is_some_and(|(f, _)| active == f)
            };
            self.close();
            if let Some((window, _)) = target.filter(|_| ours) {
                unsafe {
                    SetForegroundWindow(window);
                }
            }
            target = target.filter(|&t| ours && paste_target() == Some(t));
        } else {
            target = None
        }
        let ok = match &it {
            Item::Note(id) => {
                let Some(n) = self.s.texts.iter().find(|n| n.id == *id) else { return Ok(()) };
                copy_text(self.h, &n.content)
            }
            Item::Image(path) => {
                return self.load_photo(path, files::Photo::History(target.and_then(|_| image_target())))
            }
            Item::File(path) => {
                target = None;
                Path::new(path).exists() && copy_paths(self.h, &[path])
            }
            Item::Link(link) => copy_text(self.h, link),
        };
        if ok {
            self.notified = unsafe { GetClipboardSequenceNumber() };
            if !target.is_some_and(paste_to) {
                self.notice_copy(true, false)
            }
        } else {
            self.notice_copy(false, false)
        }
        Ok(())
    }
    /// 数字在编辑框里仍用于输入订单号或算式。Alt 加数字只选择当前可见的行。
    pub(super) fn quick_key(&mut self, k: usize, alt: bool) -> io::Result<bool> {
        let Some(p) = self.ui.launcher.as_ref() else { return Ok(false) };
        let size = p.page_size(&self.s);
        let i = p.cursor;
        let mode = p.mode;
        if k == 9 {
            self.quick_view((mode + if pressed(16) { 2 } else { 1 }) % 3)?;
            return Ok(true);
        }
        if k == 27 {
            if self.ui.launcher.as_ref().is_some_and(|p| p.held.is_some()) {
                self.ui.launcher.as_mut().unwrap().held = None;
                release_mouse();
                self.paint()?
            } else {
                self.close()
            }
            return Ok(true);
        }
        if mode == 1 && k <= 127 && valid_key(k as u8) && !alt && !pressed(17) {
            self.use_binding(k as u8)?;
            return Ok(true);
        }
        if mode == 1 {
            return Ok(true);
        }
        if alt && (49..49 + size).contains(&k) {
            self.launch_entry(i / size * size + k - 49)?;
            return Ok(true);
        }
        if k == 32 && mode == 2 && (self.search_field.is_none() || self.ui.query.is_empty()) {
            if let Some(Target::Record(it)) = p.rows.get(i).cloned() {
                if let Item::Note(_) = it {
                    self.preview_note(it.name(&self.s).to_owned())?
                } else if matches!(it, Item::Image(_)) {
                    self.read_image(it)?
                } else {
                    self.flash(it.path())
                }
            }
            return Ok(true);
        }
        if k == 13 {
            self.launch_entry(i)?;
            return Ok(true);
        }
        if matches!(k, 33 | 34 | 38 | 40)
            || mode == 2 && self.s.clip_horizontal && matches!(k, 37 | 39) && self.ui.query.is_empty()
        {
            let by = if matches!(k, 33 | 34) { size as isize } else { 1 };
            let last = p.rows.len().saturating_sub(1);
            self.ui.launcher.as_mut().unwrap().cursor =
                i.saturating_add_signed(if matches!(k, 33 | 37 | 38) { -by } else { by }).min(last);
            self.ui.hot = Act::None;
            self.paint()?;
            return Ok(true);
        }
        Ok(false)
    }
    pub(super) fn quick_mouse(&mut self, msg: u32, a: Act, x: i32, y: i32) -> io::Result<bool> {
        let Some(p) = self.ui.launcher.as_mut() else { return Ok(false) };
        if msg == WM_LBUTTONDOWN && matches!(a, Act::DeckKey(_) | Act::Launch(_)) {
            p.held = Some((a, x, y));
            unsafe {
                SetCapture(self.h);
            }
            return Ok(true);
        }
        let Some((src, sx, sy)) = p.held else { return Ok(false) };
        if msg == WM_LBUTTONUP {
            p.held = None;
            release_mouse();
            if src == a {
                return self.action(a).map(|_| true);
            }
            if let (Act::DeckKey(from), Act::DeckKey(to)) = (src, a) {
                let old = binding(&self.s, from).unwrap_or(Binding::Empty);
                let other = binding(&self.s, to).unwrap_or(Binding::Empty);
                let scene = self.s.rack_mut();
                scene.bindings.insert(from, other);
                scene.bindings.insert(to, old);
                let from_style = scene.key_style.remove(&from);
                if let Some(style) = scene.key_style.remove(&to) {
                    scene.key_style.insert(from, style);
                }
                if let Some(style) = from_style {
                    scene.key_style.insert(to, style);
                }
                self.save()?;
                self.sync_bindings();
                self.paint()?;
            }
            return Ok(true);
        }
        if msg == WM_MOUSEMOVE && (x.abs_diff(sx) > 6 || y.abs_diff(sy) > 6) && self.s.drag_out {
            if let Act::Launch(i) = src {
                if let Some(Target::Record(it) | Target::Indexed(it) | Target::App(it)) = p.rows.get(i).cloned() {
                    p.held = None;
                    release_mouse();
                    let pinned = p.pinned;
                    let text = self.text_for(std::slice::from_ref(&it));
                    let files = if matches!(it, Item::File(_) | Item::Image(_)) { vec![it.path()] } else { vec![] };
                    let done = transfer::drag_selection(
                        &text,
                        &files,
                        matches!(it, Item::Link(_)),
                        false,
                        (self.area, rect(0, 0, 0, 0)),
                    )?;
                    if done && !pinned {
                        self.close()
                    }
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
    pub(super) fn launcher(&mut self) -> io::Result<()> {
        if self.captured || self.s.presenting {
            return Ok(());
        }
        if self.ui.launcher.as_ref().is_some_and(|p| p.mode == 0) {
            self.close();
            return Ok(());
        }
        let target = self.ui.launcher.as_ref().map_or_else(paste_target, |p| p.target);
        let mut panel = Launcher { target, recent: self.s.recent_tools.clone(), ..Default::default() };
        if !std::env::args_os().nth(1).is_some_and(|a| a == "--verify") {
            if let Some((_, items)) = self.app_cache.as_ref().filter(|(t, _)| t.elapsed() < Duration::from_secs(60)) {
                panel.apps.clone_from(items)
            } else {
                panel.task = Some(std::thread::Builder::new().spawn(|| ("\0".into(), Some(apps())))?);
            }
        }
        if !self.s.focused()
            && self.s.clip_pause_until <= now()
            && !std::env::args_os().nth(1).is_some_and(|v| v == "--verify")
        {
            panel.image_sequence = native::image_offer(&self.s.clip_exclusions);
            if panel.image_sequence.is_none() {
                if let Some(Clip::Text(value)) = native::read_clip_filtered(true, false, true, &self.s.clip_exclusions)
                {
                    if value.len() <= 1_000_000
                        && !(self.s.filter_sensitive && records::sensitive(&value))
                        && !self.s.ignore_phrases.iter().any(|word| value.contains(word))
                    {
                        panel.preferred = recommendations(&value);
                        panel.clip = value;
                    }
                }
            }
        }
        records::log(&self.root, "打开快捷启动");
        self.open_quick(Some(panel))
    }
    pub(super) fn launch_entry(&mut self, index: usize) -> io::Result<()> {
        let Some(panel) = &self.ui.launcher else { return Ok(()) };
        let Some(target) = panel.rows.get(index).cloned() else { return Ok(()) };
        if let Some(k) = panel.assign {
            let b = match target {
                Target::App(it) | Target::Record(it) | Target::Indexed(it) => Binding::Item(it),
                Target::Tool(id, _) => Binding::Tool(id),
                _ => {
                    self.flash("请选择一个工具、应用或挂件");
                    return Ok(());
                }
            };
            self.bind(k, b)?;
            return self.quick_view(1);
        }
        if panel.mode == 2 {
            if let Target::Record(it) = target {
                return self.paste_history(it);
            }
        }
        let app = matches!(target, Target::App(_));
        let sequence = panel.image_sequence;
        let input = if matches!(target, Target::Tool(_, true)) { Some(panel.clip.clone()) } else { None };
        self.close();
        match target {
            Target::Answer(answer) => {
                let ok = copy_text(self.h, &answer);
                self.notice_copy(ok, false);
                Ok(())
            }
            Target::Picture(mode) => {
                if sequence != Some(unsafe { GetClipboardSequenceNumber() }) {
                    self.flash("剪贴板内容已变化，请重新打开");
                    return Ok(());
                }
                self.paste_action(match mode {
                    1 => PasteTarget::Edit,
                    2 => PasteTarget::Qr,
                    _ => PasteTarget::New,
                })
            }
            Target::Record(it) => self.copy(&it),
            Target::App(it) | Target::Indexed(it) => {
                if !shell(it.path(), None) {
                    self.flash("无法打开文件或文件夹")
                } else {
                    if app && self.s.suggest_apps && !self.s.focused() {
                        self.s.recent_apps.retain(|p| p != it.path());
                        self.s.recent_apps.insert(0, it.path().to_string());
                        self.s.recent_apps.truncate(12);
                        self.recent_changed = true;
                    }
                    self.used(&it)?
                }
                Ok(())
            }
            Target::Tool(id, _) => {
                if let Some(value) = input {
                    self.send_text(id, value, None)
                } else {
                    self.direct_tool(id)
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn input_and_matches() {
        assert_eq!(calculate("123*456").unwrap(), "56088");
        assert_eq!(calculate("-(1-3)×2^3+0.1+0.2").unwrap(), "16.3");
        for s in ["1/0", "2..3", "1 2", "2+", "a()"] {
            assert!(calculate(s).is_err())
        }
        assert!(phonetic("图片工具", "tpgj"));
        assert!(phonetic("时间戳", "shijian"));
        assert_eq!(recommendations(r#"{"a":1}"#)[0], 18);
        assert_eq!(recommendations("SELECT * FROM demo")[0], 38);
        assert_eq!(recommendations("https://example.invalid")[0], 47);
        assert_eq!(recommendations("1660000000")[0], 24);
        assert_eq!(recommendations("#99aabb")[0], 25);
        assert_eq!(
            recommendations("2026-04-03 11:02:12 ERROR [main] java.io.IOException\n    at demo.Test.run(Test.java:4)")
                [0],
            94
        );
        assert_eq!(recommendations("2026-02-01 16:29:00 INFO ready\n2026-02-01 16:29:04 WARN queue full")[0], 95);
        assert_eq!(recommendations("id: 48\nname: '示例'\nitems:\n  - A")[0], 65);
        assert_eq!(recommendations("UPDATE demo SET done=? WHERE id=?")[0], 98);
        assert_eq!(recommendations("2026-12-27 12:00:00")[0], 24);
    }
}

#[cfg(test)]
mod panel_tests {
    use super::*;
    #[test]
    fn roots_filters_and_query_escape() {
        assert!(!allowed(r"C:\scope2\file.txt", &[r"C:\scope".into()], &[]));
        assert!(allowed(r"C:\scope\a\b.txt", &[r"C:\SCOPE".into()], &[r"C:\scope\b".into()]));
        assert!(!allowed(r"C:\scope\a\b.txt", &[], &[r"C:\scope\a".into()]));
        assert!(!allowed(r"\\server\share\file", &[], &[]));
        assert!(query_sql("b'ob").unwrap().contains("b''ob"));
        assert!(query_sql("%hello").is_none());
    }
    #[test]
    fn slots_are_local_and_mixed_history_is_ordered() {
        let mut s = State::default();
        s.rack_mut().bindings.insert(b'M', Binding::Tool(18));
        assert_eq!(binding(&s, b'M'), Some(Binding::Tool(18)));
        s.scenes.push(Scene::new("另一个".into()));
        s.switch_view(1);
        assert!(binding(&s, b'M').is_none());
        let id = s.add_text("冬日笔记".into()).unwrap();
        s.images.push(r"C:\example.png".into());
        s.image_added.insert(s.images[0].clone(), 1);
        let mut panel = Launcher { mode: 2, ..Default::default() };
        panel.search("", &[], &s);
        assert_eq!(panel.rows[0], Target::Record(Item::Note(id)));
        panel.filter = 2;
        panel.search("", &[], &s);
        assert_eq!(panel.rows.len(), 1);
        panel.mode = 0;
        panel.filter = 4;
        s.local_index = true;
        panel.search("abc", &[], &s);
        assert!(panel.due.is_some());
        panel.search("d", &[], &s);
        assert!(panel.due.is_none());
    }
    #[test]
    fn windows_catalog_probe_if_requested() {
        if std::env::var_os("RACK_CHECK_CATALOG").is_none() {
            return;
        }
        // 不记录任何系统文件名，只确认行值能通过 COM 接口及路径边界读取。
        let applications = apps();
        assert!(!applications.is_empty());
        let items = indexed(&query_sql(".lnk").unwrap(), &[], &[]).unwrap();
        assert!(!items.is_empty() && items.iter().all(|i| i.path().to_lowercase().contains(".lnk")));
        let folder = Path::new(items[0].path()).parent().unwrap().to_string_lossy().to_string();
        let filtered = indexed(&query_sql(".lnk").unwrap(), std::slice::from_ref(&folder), &[]).unwrap();
        assert!(!filtered.is_empty() && filtered.iter().all(|i| Path::new(i.path()).starts_with(&folder)));
        assert!(indexed(&query_sql(".lnk").unwrap(), std::slice::from_ref(&folder), std::slice::from_ref(&folder))
            .unwrap()
            .is_empty());
        let q = query_sql("RackSyntheticFile5733492").unwrap();
        assert!(indexed(&q, &[], &[]).unwrap().is_empty());
    }
}
