//! 快捷启动只在用户唤起时取一次剪贴板，检索和建议都在本机完成。
use super::*;
use pinyin::ToPinyin;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Target {
    Tool(usize, bool),
    Record(Item),
    Answer(String),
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

impl Launcher {
    pub fn search(&mut self, text: &str, list: &[Item], state: &State) {
        let q = text.trim().to_lowercase();
        self.rows.clear();
        self.cursor = 0;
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

    pub fn draw(&self, c: &mut Canvas, s: &State, hits: &mut desk::Hits) {
        use paint::{BLUE, MUTED, PALE};
        let start = self.cursor / 6 * 6;
        for (j, target) in self.rows.iter().enumerate().skip(start).take(6) {
            let r = rect(19, 60 + (j % 6) as i32 * 41, 507, 38);
            let active = j == self.cursor;
            c.rounded(r, 8, if active { PALE } else { 0xfff6f9fc });
            let (kind, name, badge) = match target {
                Target::Tool(i, clip) => (
                    "工具",
                    tools::CARDS[*i].2,
                    if *clip {
                        "带入剪贴板"
                    } else if s.favorite_tools.contains(i) {
                        "已收藏"
                    } else if self.recent.contains(i) {
                        "最近使用"
                    } else {
                        ""
                    },
                ),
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
                Target::Picture(i) => {
                    ("图片", ["贴出剪贴板图片", "编辑剪贴板图片", "识别图片二维码"][*i], "带入剪贴板")
                }
                Target::Answer(v) => ("计算", v.as_str(), "回车复制"),
            };
            c.text(kind, rect(25, r.y, 52, 38), 13, BLUE, true, true);
            if matches!(target, Target::Tool(..) | Target::Picture(_)) {
                c.text(name, rect(85, r.y, 320, 38), 14, INK, active, false);
            } else {
                c.literal(name.lines().next().unwrap_or_default(), rect(85, r.y, 320, 38), 14, INK, active, false);
            }
            c.text(badge, rect(411, r.y, 109, 38), 12, MUTED, false, true);
            hits.push((r, Act::Launch(j)))
        }
        if self.rows.is_empty() {
            c.text("没有匹配的记录", rect(30, 143, 480, 62), 15, MUTED, false, true)
        }
        let tip = if lang::english() {
            format!("{} matches    ↑ ↓  Select    Enter  Open    Esc  Close", self.rows.len())
        } else {
            format!("共 {} 项    ·    搜工具或 #标签    ·    ↑ ↓ 选择    Enter 使用", self.rows.len())
        };
        c.literal(&tip, rect(15, 311, 512, 32), 12, MUTED, false, true);
    }
}

impl App {
    pub(super) fn launcher(&mut self) -> io::Result<()> {
        if self.captured || self.s.presenting {
            return Ok(());
        }
        if self.ui.launcher.is_some() {
            self.close();
            return Ok(());
        }
        let mut panel = Launcher { recent: self.s.recent_tools.clone(), ..Default::default() };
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
