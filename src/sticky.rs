//! 桌面便签复用文字信封原记录。窗口设置只存编号、外观和提醒，关闭窗口不会删除正文。
use super::*;
use serde::{Deserialize, Serialize};
const PAPER: [(u32, u32, &str); 5] = [
    (0xfffff4cc, 0xff936827, "暖黄"),
    (0xffddf4ea, 0xff267c67, "青柠"),
    (0xffe3efff, 0xff386fa7, "雾蓝"),
    (0xffffe7eb, 0xffa1526a, "樱粉"),
    (0xffede8fe, 0xff6753a0, "淡紫"),
];
const ALARM: usize = 39;

/// 桌面便签和附注用同一组相对时间和本地日历校验，取消时不改原提醒。
pub(super) fn pick_alarm(h: HWND, current: u64) -> io::Result<Option<u64>> {
    let t = match popup(
        h,
        &[
            (1, "5 分钟后", false),
            (2, "30 分钟后", false),
            (3, "1 小时后", false),
            (4, "指定日期与时间…", current > 0),
            (5, "取消提醒", false),
        ],
    ) {
        n @ 1..=3 => now() + [5, 30, 60][n as usize - 1] * 60000,
        4 => {
            let at = if current > now() { current } else { now() + 3600000 };
            let s = local_time(at);
            let value = format!("{} {:02}:{:02}", date(at), s.wHour, s.wMinute);
            let Some(text) = input("提醒时间 · 本机时间 yyyy-MM-dd HH:mm", &value, false) else {
                return Ok(None);
            };
            let time = tools::convert::date_ms(text.trim(), true)?;
            if time <= now() as i64 {
                return Err(io::Error::other("请设置未来的时间"));
            }
            time as u64
        }
        5 => 0,
        _ => return Ok(None),
    };
    Ok(Some(t))
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Layout {
    pub id: String,
    position: [i32; 2],
    paper: usize,
    font: i32,
    alpha: u8,
    folded: bool,
    alarm: u64,
    due: bool,
}
impl Layout {
    pub(super) fn restore_layout(&mut self, saved: &Self) {
        self.position = saved.position;
        self.paper = saved.paper;
        self.font = saved.font;
        self.alpha = saved.alpha;
        self.folded = saved.folded;
    }
    pub(super) fn reminder(&self) -> u64 {
        if self.due {
            1
        } else {
            self.alarm
        }
    }
    pub(super) fn disarm(&mut self) {
        self.alarm = 0;
        self.due = false
    }
    pub fn normalize(&mut self) {
        self.paper = self.paper.min(PAPER.len() - 1);
        self.font = self.font.clamp(13, 28);
        self.alpha = self.alpha.max(95);
        for pos in &mut self.position {
            *pos = (*pos).clamp(-100_000, 100_000)
        }
        if self.alarm > 253402300799999 {
            self.alarm = 0
        }
    }
}
pub(super) struct Window {
    hwnd: HWND,
    id: String,
    grip: Option<(i32, i32)>,
    offset: usize,
    limit: usize,
    rows: Vec<(Area, usize)>,
    k: f32,
}
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }
}
fn task_line(s: &str) -> Option<bool> {
    let t = s.trim_start();
    let t = t.strip_prefix("- ").unwrap_or(t);
    if t.starts_with("[ ]") || t.starts_with('☐') {
        Some(false)
    } else if t.starts_with("[x]") || t.starts_with("[X]") || t.starts_with('☑') {
        Some(true)
    } else {
        None
    }
}
fn label(s: &str) -> String {
    let mut label = String::new();
    for ev in pulldown_cmark::Parser::new(s) {
        if let pulldown_cmark::Event::Text(t) | pulldown_cmark::Event::Code(t) = ev {
            label.push_str(&t)
        }
    }
    if label.is_empty() {
        s.to_string()
    } else {
        label
    }
}
impl Window {
    fn new(id: String) -> io::Result<Self> {
        let hwnd = window("晾衣架 · 桌面便签", 0)?;
        Ok(Self { hwnd, id, grip: None, offset: 0, limit: 0, rows: vec![], k: 1. })
    }
    fn draw(&mut self, item: &Layout, note: &model::Note, sample: Option<&Path>) -> io::Result<()> {
        let (work, k) = screen(item.position[0], item.position[1], true);
        self.k = k.min(work.w as f32 / 352.).min(work.h as f32 / 380.);
        let k = self.k;
        let (bg, ink, _) = PAPER[item.paper];
        let font = item.font;
        let lh = font + 11;
        let mut lines = vec![];
        let mut count = 0;
        let mut completed = 0;
        let mut in_code = false;
        for (idx, s) in note.content.lines().enumerate().take(3000) {
            let trim = s.trim_start();
            if trim.starts_with("```") {
                in_code = !in_code;
                continue;
            }
            let heading = trim.starts_with('#') && !in_code;
            let todo = if in_code { None } else { task_line(s) };
            if let Some(done) = todo {
                count += 1;
                if done {
                    completed += 1
                }
            }
            let content = if todo.is_some() {
                let text = trim.strip_prefix("- ").unwrap_or(trim);
                text.get(3..).unwrap_or("").trim()
            } else {
                s
            };
            let raw = if in_code { content.to_owned() } else { label(content) };
            let mut row = String::new();
            let mut width = 0;
            let mut head = true;
            let max = if todo.is_some() { 275 } else { 302 };
            for ch in raw.chars() {
                let w = if ch.is_ascii() { font * 3 / 5 + 1 } else { font + 1 };
                if width + w > max {
                    lines.push((idx, row, if head { todo } else { None }, heading, in_code));
                    head = false;
                    row = String::new();
                    width = 0
                }
                row.push(ch);
                width += w;
            }
            lines.push((idx, row, if head { todo } else { None }, heading, in_code));
        }
        let visible = (260 / lh).max(3) as usize;
        self.limit = lines.len().saturating_sub(visible);
        self.offset = self.offset.min(self.limit);
        let height = if item.folded { 55 } else { 106 + lh * lines.len().clamp(4, visible) as i32 };
        let mut c = Canvas::new((352. * k).round() as i32, (height as f32 * k).round() as i32)?;
        c.clear(0);
        c.scale(k);
        let card = rect(5, 5, 342, height - 10);
        c.shadow(card, 13);
        c.rounded(card, 13, bg);
        c.rounded(rect(18, 20, 10, 10), 5, if item.due { paint::RED } else { ink });
        let title = if item.due {
            "提醒到期 · 点击下方确认"
        } else if !note.title.is_empty() {
            note.title.as_str()
        } else if item.folded {
            note.content.lines().next().unwrap_or("便签")
        } else {
            "桌面便签"
        };
        c.literal(title, rect(35, 9, 202, 33), 14, ink, true, false);
        for (i, v) in ["•••", if item.folded { "＋" } else { "−" }, "×"].into_iter().enumerate() {
            c.text(v, rect(239 + i as i32 * 34, 10, 33, 34), 16, ink, true, true)
        }
        self.rows.clear();
        if !item.folded {
            c.fill(rect(18, 46, 316, 1), 0x1b182738);
            for (i, (idx, body, todo, heading, code)) in lines.iter().skip(self.offset).take(visible).enumerate() {
                let row = rect(21, 53 + i as i32 * lh, 306, lh);
                let mut text = row;
                if let Some(done) = todo {
                    let b = rect(row.x + 2, row.y + (lh - 17) / 2, 17, 17);
                    if *done {
                        c.rounded(b, 4, ink);
                        c.text("✓", b, 14, WHITE, true, true)
                    } else {
                        c.outline(b, false, 1.5, ink)
                    }
                    self.rows.push((row, *idx));
                    text.x += 29;
                    text.w -= 29
                } else if *code {
                    c.rounded(row, 5, 0x14152b41);
                    text.x += 4
                }
                c.literal(
                    body,
                    text,
                    font + if *heading { 2 } else { 0 },
                    if *todo == Some(true) { 0xff738175 } else { INK },
                    *heading,
                    false,
                )
            }
            let avail = lh * visible as i32;
            if let Some(offset) = ((avail - 32) as usize * self.offset).checked_div(self.limit) {
                let y = 55 + offset as i32;
                c.rounded(rect(336, y, 4, 32), 2, ink);
            }
            let y = height - 45;
            c.fill(rect(18, y - 4, 316, 1), 0x1b182738);
            let meta = if count > 0 { format!("已完成 {completed} / {count}") } else { "双击编辑".into() };
            c.text(&meta, rect(20, y, 121, 34), 13, ink, false, false);
            let status = if item.due {
                "知道了".into()
            } else if item.alarm > 0 {
                local_stamp(item.alarm)
            } else {
                "添加提醒".into()
            };
            c.text(&status, rect(146, y, 116, 34), 13, if item.due { paint::RED } else { ink }, true, true);
            c.text("编辑", rect(268, y, 64, 34), 14, ink, true, true)
        }
        let x = item.position[0].clamp(work.x, (work.x + work.w - c.w).max(work.x));
        let y = item.position[1].clamp(work.y, (work.y + work.h - c.h).max(work.y));
        if let Some(path) = sample {
            c.save(path)?
        }
        c.present(self.hwnd, x, y, item.alpha)
    }
}
impl App {
    /// 仅在用户明确贴出后保存布局，进入隐私演示时立即隐藏。
    pub(super) fn sync_sticky(&mut self) -> io::Result<()> {
        self.stickies.retain(|p| self.s.stickies.iter().any(|v| v.id == p.id));
        let hidden = self.s.presenting;
        for layout in &self.s.stickies {
            let Some(note) = self.s.texts.iter().find(|n| n.id == layout.id) else { continue };
            let i = if let Some(i) = self.stickies.iter().position(|p| p.id == layout.id) {
                i
            } else {
                self.stickies.push(Window::new(layout.id.clone())?);
                self.stickies.len() - 1
            };
            let win = &mut self.stickies[i];
            if hidden {
                hide(win.hwnd)
            } else {
                win.draw(layout, note, None)?;
                if unsafe { IsWindowVisible(win.hwnd) } == 0 {
                    show(win.hwnd, false)
                }
            }
        }
        self.timer(ALARM, if self.s.stickies.iter().any(|v| v.alarm != 0) { 1000 } else { 0 });
        Ok(())
    }
    pub(super) fn sticky_timer(&mut self, id: usize) -> io::Result<bool> {
        if id != ALARM {
            return Ok(false);
        }
        if self.s.presenting
            || self.captured
            || self.overlay.is_some()
            || self.recorder.as_ref().is_some_and(record::Panel::busy)
        {
            return Ok(true);
        }
        let mut count = 0;
        for note in &mut self.s.stickies {
            if note.alarm > 0 && note.alarm <= now() {
                note.alarm = 0;
                note.folded = false;
                note.due = true;
                count += 1
            }
        }
        if count > 0 {
            self.save()?;
            self.flash(&format!("有 {count} 条桌面便签到期"));
            records::log(&self.root, &format!("便签提醒 数量={count}"))
        }
        Ok(true)
    }
    pub(super) fn desktop_note(&mut self, id: Option<String>) -> io::Result<()> {
        if self.s.presenting {
            return Ok(());
        }
        let id = if let Some(id) = id {
            id
        } else {
            if !self.s.stickies.is_empty() {
                let mut menu = vec![(1, "新建桌面便签", false), (2, "打开文字信封", false), (0, "", false)];
                let labels = self
                    .s
                    .stickies
                    .iter()
                    .map(|st| {
                        self.s
                            .texts
                            .iter()
                            .find(|n| n.id == st.id)
                            .map(|n| n.content.chars().take(32).collect::<String>())
                            .unwrap_or_default()
                    })
                    .collect::<Vec<_>>();
                menu.extend(labels.iter().enumerate().map(|(i, n)| (10 + i as u32, n.as_str(), false)));
                match content_menu(self.h, &menu) {
                    1 => {}
                    2 => return self.open(Page::Texts),
                    n if n >= 10 => return self.desktop_note(Some(self.s.stickies[n as usize - 10].id.clone())),
                    _ => return Ok(()),
                }
            }
            if self.s.stickies.len() >= 24 {
                return Err(io::Error::other("最多同时显示 24 条便签"));
            }
            let Some(body) = input("新建便签 · 支持 Markdown 和 - [ ] 待办，保存在文字信封", "", true)
            else {
                return Ok(());
            };
            if body.len() > 64000 || body.lines().count() > 3000 || body.trim().is_empty() {
                return Err(io::Error::other("便签不能为空或超过 64 KB"));
            }
            self.s.add_text(body).ok_or_else(|| io::Error::other("无法新建便签"))?
        };
        if let Some(w) = self.stickies.iter().find(|p| p.id == id) {
            show(w.hwnd, true);
            return Ok(());
        }
        let Some(note) = self.s.texts.iter().find(|n| n.id == id) else {
            return Err(io::Error::other("找不到这条文字"));
        };
        if self.s.stickies.len() >= 24 || note.content.len() > 64000 || note.content.lines().count() > 3000 {
            return Err(io::Error::other("桌面最多 24 条，每条最多 64 KB、3000 行"));
        }
        let (work, k) = monitor(true);
        let i = self.s.stickies.len();
        self.s.stickies.push(Layout {
            id,
            position: [work.x + work.w - (390. * k) as i32 - (i % 4) as i32 * 42, work.y + 65 + (i % 7) as i32 * 38],
            paper: i % PAPER.len(),
            font: 17,
            alpha: 255,
            folded: false,
            alarm: 0,
            due: false,
        });
        self.invalidate_undo();
        self.change()?;
        records::log(&self.root, &format!("贴出桌面便签 数量={}", self.stickies.len()));
        Ok(())
    }
    fn sticky_action(&mut self, id: &str, cmd: u32) -> io::Result<()> {
        let Some(index) = self.s.stickies.iter().position(|s| s.id == id) else { return Ok(()) };
        let view = &mut self.s.stickies[index];
        match cmd {
            1 => return self.edit_note(&Item::Note(id.into())),
            2 => view.folded = !view.folded,
            3 => {
                self.s.stickies.remove(index);
            }
            4 => {
                if view.due {
                    view.due = false
                } else if let Some(value) = pick_alarm(self.h, view.alarm)? {
                    view.alarm = value;
                } else {
                    return Ok(());
                }
            }
            5 => return self.desktop_note(None),
            6 => return self.open(Page::Texts),
            7 => {
                let text = self.s.texts.iter().find(|v| v.id == id).unwrap().content.clone();
                let Some(todo) = input("添加待办", "", false) else { return Ok(()) };
                if todo.trim().is_empty() {
                    return Ok(());
                }
                return self.save_text(Some(id), format!("{text}\r\n- [ ] {}", todo.trim()), false);
            }
            10..=14 => view.paper = cmd as usize - 10,
            15 => view.font = (view.font + 2).min(28),
            16 => view.font = (view.font - 2).max(13),
            20..=23 => view.alpha = [255, 224, 178, 128][cmd as usize - 20],
            _ => return Ok(()),
        }
        self.invalidate_undo();
        self.change()
    }
    fn merge_sticky(&mut self, src: &str, dst: &str) -> io::Result<()> {
        let content = |id: &str| {
            self.s
                .texts
                .iter()
                .find(|n| n.id == id)
                .map(|n| n.content.as_str())
                .ok_or_else(|| io::Error::other("便签已被移除"))
        };
        let text = format!("{}\r\n\r\n{}", content(dst)?, content(src)?);
        if text.len() > 64000 || text.lines().count() > 3000 {
            return Err(io::Error::other("合并内容过长，请分开保留"));
        }
        let before = self.s.clone();
        self.s.write_note(Some(dst), text)?;
        self.s.stickies.retain(|v| v.id != src);
        if let Some(v) = self.s.stickies.iter_mut().find(|v| v.id == dst) {
            v.folded = false
        }
        self.remember(before);
        self.change()?;
        records::log(&self.root, "合并桌面便签，保留来源记录");
        Ok(())
    }
    pub(super) fn sticky_event(&mut self, m: &MSG) -> io::Result<bool> {
        let Some(i) = self.stickies.iter().position(|p| p.hwnd == m.hwnd) else { return Ok(false) };
        let win = &mut self.stickies[i];
        let id = win.id.clone();
        let Some(layout) = self.s.stickies.iter().find(|s| s.id == id) else { return Ok(false) };
        let (x, y) = signed(m.lParam);
        let (u, v) = ((x as f32 / win.k) as i32, (y as f32 / win.k) as i32);
        let height = (pos(m.hwnd).h as f32 / win.k) as i32;
        let cmd = match m.message {
            WM_MOUSEWHEEL => {
                win.offset =
                    win.offset.saturating_add_signed(if (m.wParam >> 16) as i16 > 0 { -2 } else { 2 }).min(win.limit);
                return self.sync_sticky().map(|_| true);
            }
            WM_LBUTTONDOWN if v < 46 && u < 239 => {
                win.grip = Some((x, y));
                unsafe {
                    SetCapture(m.hwnd);
                }
                return Ok(true);
            }
            WM_MOUSEMOVE if win.grip.is_some() => {
                let (dx, dy) = win.grip.unwrap();
                let (mx, my) = cursor();
                move_to(m.hwnd, mx - dx, my - dy);
                return Ok(true);
            }
            CANCEL_DRAG => {
                win.grip = None;
                return Ok(true);
            }
            WM_LBUTTONUP if win.grip.take().is_some() => {
                release_mouse();
                let (mx, my) = cursor();
                let p = pos(m.hwnd);
                if let Some(dst) = self.stickies.iter().rev().find(|s| s.id != id && pos(s.hwnd).hit(mx, my)) {
                    if confirm("将这条便签追加到目标便签？来源正文仍在文字信封，来源窗口和提醒将关闭。")
                    {
                        return self.merge_sticky(&id, &dst.id.clone()).map(|_| true);
                    }
                }
                self.s.stickies.iter_mut().find(|s| s.id == id).unwrap().position = [p.x, p.y];
                return self.save().map(|_| true);
            }
            WM_RBUTTONUP | WM_LBUTTONUP if m.message == WM_RBUTTONUP || v < 46 && (239..273).contains(&u) => {
                let mut entries = vec![
                    (1, "编辑 Markdown…", false),
                    (7, "添加待办…", false),
                    (4, "提醒时间…", layout.alarm > 0),
                    (0, "", false),
                ];
                entries.extend(PAPER.iter().enumerate().map(|(i, t)| (10 + i as u32, t.2, layout.paper == i)));
                entries.extend([(15, "调大字号", false), (16, "调小字号", false), (0, "", false)]);
                for (i, (name, alpha)) in
                    [("不透明", 255), ("透明度 12%", 224), ("透明度 30%", 178), ("透明度 50%", 128)]
                        .into_iter()
                        .enumerate()
                {
                    entries.push((20 + i as u32, name, layout.alpha == alpha))
                }
                entries.extend([
                    (0, "", false),
                    (5, "便签管理…", false),
                    (6, "文字信封", false),
                    (3, "关闭便签 · 保留正文", false),
                ]);
                popup(m.hwnd, &entries)
            }
            WM_LBUTTONUP if v < 46 && u >= 307 => 3,
            WM_LBUTTONUP if v < 46 && u >= 273 => 2,
            WM_LBUTTONUP if v >= height - 49 && u >= 268 && !layout.folded => 1,
            WM_LBUTTONUP if v >= height - 49 && u >= 140 && !layout.folded => 4,
            WM_LBUTTONUP => {
                if let Some((_, idx)) = win.rows.iter().find(|v1| v1.0.hit(u, v)) {
                    let note = &self.s.texts.iter().find(|t| t.id == id).unwrap().content;
                    let mut lines = note.lines().map(str::to_string).collect::<Vec<_>>();
                    let line = &mut lines[*idx];
                    let prefix = if line.trim_start().starts_with("- ") { "- " } else { "" };
                    *line = format!(
                        "{}{}{}",
                        &line[..line.len() - line.trim_start().len()],
                        prefix,
                        tools::session::toggle_todo(line)
                    );
                    let text = lines.join(if note.contains("\r\n") { "\r\n" } else { "\n" });
                    self.save_text(Some(&id), text, false)?;
                }
                return Ok(true);
            }
            WM_LBUTTONDBLCLK if v < 46 => 2,
            WM_LBUTTONDBLCLK if !win.rows.iter().any(|r| r.0.hit(u, v)) => 1,
            WM_KEYDOWN if m.wParam == 13 => 1,
            WM_KEYDOWN if m.wParam == 27 => 2,
            SHUT => 3,
            _ => return Ok(false),
        };
        if cmd == 3 && (layout.due || layout.alarm > 0) && !confirm("关闭便签并取消提醒？文字信封保留原文。")
        {
            return Ok(true);
        }
        self.sticky_action(&id, cmd)?;
        Ok(true)
    }
}

/// 草稿只归当前进程。保留原文用于并发修改核对，挂点不依赖文字信封排序。
#[derive(Clone, Default)]
pub(super) struct NoteDraft {
    id: Option<String>,
    original: String,
    // 独立于下拉框选择，便签收起后可能被用户手动移到其他杆。
    source_row: Option<usize>,
    text: String,
    scene: u64,
    row: usize,
    rod: String,
    selection: (u32, u32),
    paths: Vec<String>,
    pictures: Vec<std::rc::Rc<Vec<u8>>>,
    category: String,
    reminder: Option<u64>,
    extra: bool,
}

/// 相同文字已挂在另一杆或原文已变化时，普通回车不能代替用户的明确决定。
#[derive(PartialEq)]
enum Pending {
    Move(String, usize),
    Separate,
}

/// 金额按分累计，不对普通说明行、日期和待办内容猜测数值。格式错误会明确指出行号。
fn money_total(input: &str) -> io::Result<String> {
    let mut total = 0i64;
    let mut count = 0;
    for (i, row) in input.lines().enumerate() {
        let row = row.trim();
        if row.is_empty() || row.starts_with(['#', '>']) || row.starts_with("合计") || task_line(row).is_some() {
            continue;
        }
        let bad = || io::Error::other(format!("第 {} 行请输入金额或单价 × 件数", i + 1));
        let (source, units) = if let Some((left, right)) = row.rsplit_once(['*', '×']) {
            (left, right.trim().parse::<i64>().ok().filter(|i| *i > 0).ok_or_else(bad)?)
        } else {
            (row, 1)
        };
        let literal = source.split_whitespace().next_back().ok_or_else(bad)?.trim_start_matches(['¥', '￥']);
        let negative = literal.starts_with('-');
        let value = literal.strip_prefix(['-', '+']).unwrap_or(literal);
        let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
        if whole.is_empty() || fraction.len() > 2 || !whole.bytes().chain(fraction.bytes()).all(|v| v.is_ascii_digit())
        {
            return Err(bad());
        }
        let minor = format!("{whole}{fraction:0<2}").parse::<i64>().map_err(|_| bad())?;
        let amount = minor.checked_mul(units).ok_or_else(bad)?;
        total = total.checked_add(if negative { -amount } else { amount }).ok_or_else(bad)?;
        count += 1;
    }
    if count == 0 {
        return Err(io::Error::other("例：咖啡 12.50 × 3，每项一行"));
    }
    let val = total.unsigned_abs();
    Ok(format!("{}{}.{:02}", if total < 0 { "-" } else { "" }, val / 100, val % 100))
}

/// 用户确认且原生正文编辑器仍有焦点时才调用系统语音键入。不记录输入音频。
fn voice(hwnd: HWND, edit: HWND) -> io::Result<()> {
    if !confirm("将打开 Windows 语音键入（Win+H），需要麦克风和网络，语音由微软在线识别。现在打开吗？")
    {
        return Ok(());
    }
    unsafe {
        SetForegroundWindow(hwnd);
        SetFocus(edit);
        if GetForegroundWindow() != hwnd
            || GetFocus() != edit
            || pressed(17)
            || pressed(18)
            || pressed(16)
            || pressed(91)
            || pressed(92)
        {
            return Err(io::Error::other("请在正文放置光标并按 Win+H"));
        }
        let keys =
            [(VK_LWIN, 0), (72, 0), (72, KEYEVENTF_KEYUP), (VK_LWIN, KEYEVENTF_KEYUP)].map(|(key, flags)| INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: key, dwFlags: flags, ..zeroed() } },
            });
        if SendInput(keys.len() as u32, keys.as_ptr(), std::mem::size_of::<INPUT>() as i32) != 4 {
            return Err(io::Error::other("无法启动系统语音键入，请在正文按 Win+H"));
        }
    }
    Ok(())
}
/// 随手记独立于设置面板及桌面便签，共用现有窗口位置表。
const NOTE_POSITION: &str = "quick_note";
/// 使用与位置相同的本机配置表。尺寸为逻辑像素，高度为零表示只拉宽、仍随正文增高。
const NOTE_SIZE: &str = "quick_note_size";
const NOTE_WIDTH: i32 = 412;
const MIN_NOTE_WIDTH: i32 = 320;
const MIN_NOTE_HEIGHT: i32 = 240;

/// 一次缩放始终从按下时的矩形计算，避免拖左边和上边时把位移累加两次。
struct NoteResize {
    edge: u32,
    start: Area,
    pointer: (i32, i32),
    preview: Area,
    /// 以字偏移定位阅读段落。每帧重新取首行会在自动换行时不断向段首漂移。
    reading: Option<usize>,
}

impl NoteResize {
    fn bounds(&self, work: Area, k: f32, x: i32, y: i32) -> Area {
        let b = self.start;
        // 轻点或双击时容忍小幅抖动，尤其避免横向拖动误关自动高度。
        let delta = |n: i32| if n.abs() < (3. * k).round() as i32 { 0 } else { n };
        let (dx, dy) = (delta(x - self.pointer.0), delta(y - self.pointer.1));
        let min_w = ((MIN_NOTE_WIDTH as f32 * k).round() as i32).min(b.w);
        let min_h = ((MIN_NOTE_HEIGHT as f32 * k).round() as i32).min(b.h);
        let (mut left, mut right, mut top, mut bottom) = (b.x, b.x + b.w, b.y, b.y + b.h);
        // 预览与保存都以整逻辑像素落点。分数倍缩放下，从左、上拉也能保持对边不动。
        let snap = |n: i32, min: i32, max: i32| {
            let v = n.clamp(min, max) as f32 / k;
            let pixels = (v.round() * k).round() as i32;
            if pixels > max {
                (v.floor() * k).round() as i32
            } else {
                pixels.max(min)
            }
        };
        match self.edge {
            HTLEFT | HTTOPLEFT | HTBOTTOMLEFT => left = right - snap(b.w - dx, min_w, right - work.x),
            HTRIGHT | HTTOPRIGHT | HTBOTTOMRIGHT => right = left + snap(b.w + dx, min_w, work.x + work.w - left),
            _ => (),
        }
        match self.edge {
            HTTOP | HTTOPLEFT | HTTOPRIGHT => top = bottom - snap(b.h - dy, min_h, bottom - work.y),
            HTBOTTOM | HTBOTTOMLEFT | HTBOTTOMRIGHT => bottom = top + snap(b.h + dy, min_h, work.y + work.h - top),
            _ => (),
        }
        rect(left, top, right - left, bottom - top)
    }
}

/// 窗口使用自绘圆角。四个角沿边扩大命中范围，右下角留出看得见的手柄。
fn note_edge(w: i32, h: i32, x: i32, y: i32) -> u32 {
    if !rect(0, 0, w, h).hit(x, y) {
        return HTCLIENT;
    }
    let (right, bottom) = (w - 1 - x, h - 1 - y);
    if right < 22 && bottom < 22 {
        return HTBOTTOMRIGHT;
    }
    if x < 15 && y < 15 {
        return HTTOPLEFT;
    }
    if right < 15 && y < 15 {
        return HTTOPRIGHT;
    }
    if x < 15 && bottom < 15 {
        return HTBOTTOMLEFT;
    }
    if x < 6 {
        HTLEFT
    } else if right < 6 {
        HTRIGHT
    } else if y < 6 {
        HTTOP
    } else if bottom < 6 {
        HTBOTTOM
    } else {
        HTCLIENT
    }
}

fn resize_cursor(edge: u32) {
    let icon = match edge {
        HTLEFT | HTRIGHT => IDC_SIZEWE,
        HTTOP | HTBOTTOM => IDC_SIZENS,
        HTTOPLEFT | HTBOTTOMRIGHT => IDC_SIZENWSE,
        HTTOPRIGHT | HTBOTTOMLEFT => IDC_SIZENESW,
        _ => return,
    };
    unsafe {
        SetCursor(LoadCursorW(null_mut(), icon));
    }
}

/// 按窗口的实际宽高居中，手动定位时只在超出工作区的方向回收位置。
fn note_bounds(work: Area, w: i32, h: i32, point: Option<[i32; 2]>) -> Area {
    let [x, y] = point.unwrap_or([work.x + (work.w - w) / 2, work.y + (work.h - h) / 2]);
    rect(x.clamp(work.x, work.x + (work.w - w).max(0)), y.clamp(work.y, work.y + (work.h - h).max(0)), w, h)
}

/// 挂架随手记使用原生多行控件，让 Windows 处理中文输入、选区、撤销和滚动。
pub(super) struct QuickNote {
    pub(super) h: HWND,
    pub(super) edit: HWND,
    font: HFONT,
    pub(super) frame: Option<Canvas>,
    pub(super) hits: desk::Hits,
    hot: Act,
    down: Act,
    pub(super) k: f32,
    work: Area,
    /// 输入长文改变高度时保持标题栏稳定，拖动过程中不写配置。
    origin: Option<[i32; 2]>,
    /// 拖动中仅预览几何变化。松手前保留原位置、宽高和是否随内容自动增高。
    resize: Option<NoteResize>,
    manual_size: Option<[i32; 2]>,
    grip: Option<(i32, i32)>,
    dragging: bool,
    draft: NoteDraft,
    warning: String,
    confirm: Option<Pending>,
    body_height: i32,
    line_height: i32,
    empty: bool,
    changed: bool,
    previous: HWND,
    has_drafts: bool,
    cover_pic: Option<Canvas>,
    preview: bool,
    preview_offset: usize,
}

impl Drop for QuickNote {
    fn drop(&mut self) {
        unsafe {
            RemovePropW(self.h, tools::SURFACE);
            RemovePropW(self.h, tools::DARK);
            DestroyWindow(self.h);
            DeleteObject(self.font);
        }
    }
}

impl QuickNote {
    fn new(icon: HICON, s: &State, display: (Area, f32)) -> io::Result<Self> {
        // 上次拖到的显示器已移除时，按本次入口所在屏幕居中。
        let saved = s.positions.get(NOTE_POSITION).copied().filter(|&[x, y]| screen(x, y, false).0.hit(x, y));
        let (work, dpi) = saved.map_or(display, |[x, y]| screen(x, y, true));
        let k = Self::scale(work, dpi);
        let instance = tools::register_editor(icon)?;
        unsafe {
            let previous = GetForegroundWindow();
            let h = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                tools::WINDOW,
                wide(&lang::label("随手记")).as_ptr(),
                WS_POPUP | WS_CLIPCHILDREN,
                work.x,
                work.y,
                1,
                1,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            if h.is_null() {
                return Err(io::Error::last_os_error());
            }
            let mut note = Self {
                h,
                edit: null_mut(),
                font: null_mut(),
                frame: None,
                hits: Vec::new(),
                hot: Act::None,
                down: Act::None,
                k,
                work,
                origin: saved,
                resize: None,
                manual_size: s.positions.get(NOTE_SIZE).copied(),
                grip: None,
                dragging: false,
                draft: NoteDraft::default(),
                warning: String::new(),
                confirm: None,
                body_height: 0,
                line_height: 0,
                empty: true,
                changed: false,
                previous,
                has_drafts: false,
                cover_pic: None,
                preview: false,
                preview_offset: 0,
            };
            let edit = CreateWindowExW(
                0,
                w!("EDIT"),
                null(),
                WS_CHILD
                    | WS_VISIBLE
                    | WS_TABSTOP
                    | WS_VSCROLL
                    | (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN | ES_NOHIDESEL) as u32,
                0,
                0,
                ((NOTE_WIDTH - 37) as f32 * k) as i32,
                (104. * k) as i32,
                h,
                1 as HMENU,
                instance,
                null(),
            );
            if edit.is_null() {
                return Err(io::Error::last_os_error());
            }
            note.edit = edit;
            windows_sys::Win32::UI::Shell::DragAcceptFiles(h, 1);
            note.apply_scale(s, k)?;
            SendMessageW(edit, 0xc5, 4_000_000, 0);
            SendMessageW(edit, 0xd3, 3, 0);
            Ok(note)
        }
    }

    fn scale(work: Area, dpi: f32) -> f32 {
        dpi.min(work.w as f32 / 424.).min(work.h as f32 / 292.)
    }

    /// 跨屏落下时按新屏幕重算字号和换行，不销毁正在输入的控件及其选区。
    fn apply_scale(&mut self, s: &State, k: f32) -> io::Result<()> {
        let size = (17. * k * s.font_scale as f32 / 100.).round() as i32;
        unsafe {
            let dc = GetDC(self.edit);
            if dc.is_null() {
                return Err(io::Error::last_os_error());
            }
            let font = CreateFontW(-size, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, w!("Microsoft YaHei UI"));
            if font.is_null() {
                let error = io::Error::last_os_error();
                ReleaseDC(self.edit, dc);
                return Err(error);
            }
            let old = SelectObject(dc, font);
            let mut metrics: TEXTMETRICW = zeroed();
            GetTextMetricsW(dc, &mut metrics);
            SelectObject(dc, old);
            ReleaseDC(self.edit, dc);
            SendMessageW(self.edit, WM_SETFONT, font as usize, 0);
            if !self.font.is_null() {
                DeleteObject(self.font);
            }
            self.font = font;
            self.line_height = metrics.tmHeight.max(size);
            self.k = k;
        }
        Ok(())
    }

    /// 插入 Markdown 时使用 EDIT 自带的撤销栈。选中文字时只替换当前选区。
    fn decorate(&mut self, action: usize) {
        use windows_sys::Win32::UI::Controls::EM_GETSEL;
        let (mut a, mut b) = (0u32, 0u32);
        unsafe {
            SendMessageW(self.edit, EM_GETSEL, (&mut a as *mut u32) as usize, (&mut b as *mut u32) as isize);
        }
        let mut buf = vec![0u16; unsafe { GetWindowTextLengthW(self.edit) } as usize + 1];
        let len = unsafe { GetWindowTextW(self.edit, buf.as_mut_ptr(), buf.len() as i32) } as usize;
        let content = String::from_utf16_lossy(&buf[..len]);
        let selection = String::from_utf16_lossy(buf.get(a as usize..b as usize).unwrap_or_default());
        let v = match action {
            1 => format!("# {selection}"),
            2 => format!("**{selection}**"),
            3 => format!("*{selection}*"),
            4 => format!("> {selection}"),
            5 => format!("~~~\r\n{selection}\r\n~~~"),
            6 => format!("- [ ] {selection}"),
            7 => date(now()),
            8 => match money_total(if selection.is_empty() { &content } else { &selection }) {
                Ok(value) => {
                    unsafe {
                        SendMessageW(self.edit, 0xb1, len, len as isize);
                    }
                    format!("\r\n合计  ￥{value}")
                }
                Err(e) => {
                    self.warning = e.to_string();
                    return;
                }
            },
            _ => return,
        };
        unsafe {
            SendMessageW(self.edit, 0xc2, 1, wide(&v).as_ptr() as isize);
            if selection.is_empty() && matches!(action, 2 | 3 | 5) {
                let pos = a + match action {
                    5 => 5,
                    2 => 2,
                    _ => 1,
                };
                SendMessageW(self.edit, 0xb1, pos as usize, pos as isize);
            }
        }
    }

    fn add_attachments(&mut self, paths: Vec<String>) -> io::Result<()> {
        let mut next = self.draft.paths.clone();
        for path in paths {
            if !files::local_entry(Path::new(&path))?.is_file() {
                return Err(io::Error::other("附件只接受本机文件"));
            }
            if !next.iter().any(|p| p.eq_ignore_ascii_case(&path)) {
                next.push(path)
            }
        }
        if next.len() + self.draft.pictures.len() > 16 {
            return Err(io::Error::other("每条便签最多 16 个附件"));
        }
        self.draft.paths = next;
        self.cover();
        self.draft.extra = true;
        Ok(())
    }

    /// 图片先留在本次草稿内，取消、退出或清空草稿不会在用户目录留下 PNG。
    fn add_picture(&mut self, pic: &Canvas) -> io::Result<()> {
        if self.draft.pictures.len() + self.draft.paths.len() >= 16 || pic.pixels().len() > 16_000_000 {
            return Err(io::Error::other("每条最多 16 个附件，单张粘贴图片最多 1600 万像素"));
        }
        let data = pic.png()?;
        if data.len() + self.draft.pictures.iter().map(|v| v.len()).sum::<usize>() > 24 * 1024 * 1024 {
            return Err(io::Error::other("本条待保存图片超过 24 MiB，请改用文件附件"));
        }
        self.draft.pictures.push(std::rc::Rc::new(data));
        if self.cover_pic.is_none() {
            self.cover()
        }
        self.draft.extra = true;
        Ok(())
    }
    fn cover(&mut self) {
        self.cover_pic = self
            .draft
            .paths
            .iter()
            .find(|p| model::is_image(p))
            .filter(|p| files::local_entry(Path::new(p)).is_ok())
            .and_then(|p| Canvas::load_size(p, 96, 24_000_000).ok().map(|v| v.0))
            .or_else(|| self.draft.pictures.first().and_then(|b| Canvas::memory(b, 96).ok()));
    }
    fn paste_picture(&mut self) -> io::Result<()> {
        let Some(Clip::Image(pic)) = read_clip(false, true, false) else {
            return Err(io::Error::other("剪贴板没有可读取的图片"));
        };
        self.add_picture(&pic)
    }
    /// 只在用户主动导出时写出本机附件链接。正文和附件的外部原件不会被覆盖。
    fn export_markdown(&self) -> io::Result<()> {
        if !self.draft.pictures.is_empty() {
            return Err(io::Error::other("请先保存粘贴的图片，再导出 Markdown"));
        }
        let Some(path) = choose(true, "md") else { return Ok(()) };
        if Path::new(&path).extension().is_none_or(|e| !e.eq_ignore_ascii_case("md")) {
            return Err(io::Error::other("请选择 .md 文件名"));
        }
        let mut body = tools::get_text(self.edit);
        if !self.draft.paths.is_empty() && confirm("是否在文末附加本机文件链接？链接会包含完整路径，选择否仅导出正文。")
        {
            for (i, path) in self.draft.paths.iter().enumerate() {
                let dest = path
                    .replace('\\', "/")
                    .replace('%', "%25")
                    .replace(' ', "%20")
                    .replace('#', "%23")
                    .replace('(', "%28")
                    .replace(')', "%29");
                let prefix = if model::is_image(path) { "!" } else { "" };
                body.push_str(&format!("\n\n{prefix}[附件 {}](file:///{dest})", i + 1))
            }
        }
        use std::io::Write;
        fs::File::create_new(path)?.write_all(body.as_bytes())
    }
    fn extra(&mut self, action: usize, s: &State) -> io::Result<()> {
        let n = if action == 0 {
            let mut list = vec![
                (1, "标题", false),
                (2, "加粗    Ctrl+B", false),
                (3, "斜体    Ctrl+I", false),
                (4, "引用", false),
                (5, "代码块", false),
                (6, "待办清单", false),
                (7, "今天的日期", false),
                (8, "合计金额 · 每行末尾金额或单价 × 数量", false),
                (0, "", false),
                (9, "附加本机文件…", false),
                (10, "粘贴剪贴板图片", false),
                (11, "关联篮子中的截图…", false),
                (12, "设置便签分组…", !self.draft.category.is_empty()),
                (13, "提醒时间…", self.draft.reminder.is_some_and(|t| t != 0)),
                (14, "导出 Markdown…", false),
                (15, "语音输入…", false),
                (16, "预览图文…", false),
            ];
            let paths = self
                .draft
                .paths
                .iter()
                .map(|p| Path::new(p).file_name().unwrap_or_default().to_string_lossy().to_string())
                .chain((0..self.draft.pictures.len()).map(|i| format!("待保存图片 {}", i + 1)))
                .collect::<Vec<_>>();
            if !paths.is_empty() {
                list.push((0, "", false))
            }
            list.extend(paths.iter().enumerate().map(|(i, v)| (100 + i as u32, v.as_str(), false)));
            popup(self.h, &list) as usize
        } else {
            action
        };
        match n {
            1..=8 => self.decorate(n),
            9 => self.add_attachments(choose_many(false)?)?,
            10 => self.paste_picture()?,
            11 => {
                let names = s
                    .images
                    .iter()
                    .filter(|p| s.screenshots.contains(*p))
                    .take(24)
                    .map(|p| (Path::new(p).file_name().unwrap_or_default().to_string_lossy(), p))
                    .collect::<Vec<_>>();
                if names.is_empty() {
                    return Err(io::Error::other("图片篮子中没有截图"));
                }
                let rows = names
                    .iter()
                    .enumerate()
                    .map(|(i, (name, _))| (i as u32 + 1, name.as_ref(), false))
                    .collect::<Vec<_>>();
                let id = content_menu(self.h, &rows);
                if id > 0 {
                    self.add_attachments(vec![names[id as usize - 1].1.clone()])?
                }
            }
            12 => {
                if let Some(v) = input("便签分组 · 留空取消", &self.draft.category, false) {
                    if v.trim().chars().count() > 40 {
                        return Err(io::Error::other("分组名最多 40 个字符"));
                    }
                    self.draft.category = v.trim().to_owned();
                    self.draft.extra = true
                }
            }
            13 => {
                if let Some(t) = pick_alarm(self.h, self.draft.reminder.unwrap_or(0))? {
                    self.draft.reminder = Some(t);
                    self.draft.extra = true
                }
            }
            14 => self.export_markdown()?,
            15 => voice(self.h, self.edit)?,
            16 => return self.preview(s),
            i if i >= 100 => {
                let i = i - 100;
                let path = self.draft.paths.get(i);
                let mut items = vec![(1, "移除附件 · 保留原件", false)];
                if path.is_some_and(|p| model::is_image(p)) {
                    items.push((2, "设为封面", i == 0))
                }
                if path.is_some() {
                    items.push((3, "打开所在位置", false))
                }
                match popup(self.h, &items) {
                    1 => {
                        if path.is_some() {
                            self.draft.paths.remove(i);
                        } else {
                            self.draft.pictures.remove(i - self.draft.paths.len());
                        }
                    }
                    2 => self.draft.paths.swap(0, i),
                    3 => {
                        if let Some(p) = path {
                            shell("explorer.exe", Some(&format!("/select,\"{p}\"")));
                        }
                        return Ok(());
                    }
                    _ => return Ok(()),
                }
                self.cover();
                self.draft.extra = true
            }
            _ => return Ok(()),
        }
        self.resize_text(s);
        self.draw(s)
    }

    fn preview(&mut self, s: &State) -> io::Result<()> {
        let edit_visible = !self.preview;
        self.preview = edit_visible;
        unsafe {
            ShowWindow(self.edit, if self.preview { SW_HIDE } else { SW_SHOW });
            SetFocus(if self.preview { self.h } else { self.edit });
        }
        self.draw(s)
    }
    fn dirty(&self) -> bool {
        let text = tools::get_text(self.edit);
        if self.draft.extra {
            return true;
        }
        if self.draft.id.is_none() {
            !text.trim().is_empty()
        } else {
            text != self.draft.original
        }
    }

    fn target(&mut self, s: &State, row: usize) {
        self.draft.scene = s.rack().id;
        self.draft.row = row;
        self.draft.rod.clone_from(&s.rack().rods[row].name);
        self.confirm = None;
        self.warning.clear();
    }

    /// 失焦后不保留原生控件和位图，正文与光标位置只存在内存里。
    fn into_draft(mut self) -> NoteDraft {
        use windows_sys::Win32::UI::Controls::EM_GETSEL;
        self.draft.text = tools::get_text(self.edit);
        let (a, b) = &mut self.draft.selection;
        unsafe {
            SendMessageW(self.edit, EM_GETSEL, a as *mut u32 as usize, b as *mut u32 as isize);
        }
        std::mem::take(&mut self.draft)
    }

    /// 输入法仍在组词时，把 Enter 与 Esc 还给输入法处理。
    fn composing(&self) -> bool {
        use windows_sys::Win32::UI::Input::Ime::*;
        unsafe {
            let context = ImmGetContext(self.edit);
            if context.is_null() {
                return false;
            }
            let active = ImmGetCompositionStringW(context, GCS_COMPSTR, null_mut(), 0) > 0;
            ImmReleaseContext(self.edit, context);
            active
        }
    }

    /// 逻辑尺寸跨屏缩放时保持比例。小工作区只临时收窄，不改写用户记住的尺寸。
    fn size(&self) -> [i32; 2] {
        let [w, h] = self.manual_size.unwrap_or([NOTE_WIDTH, 0]);
        let width = w.clamp(MIN_NOTE_WIDTH, (self.work.w as f32 / self.k).floor() as i32);
        let height = if h == 0 { 0 } else { h.clamp(MIN_NOTE_HEIGHT, (self.work.h as f32 / self.k).floor() as i32) };
        [width, height]
    }

    /// 用户已滚离插入点时保留正在读的段落，否则缩小窗口后继续让光标可见。
    fn reading_anchor(&self) -> Option<usize> {
        use windows_sys::Win32::UI::Controls::{EM_GETFIRSTVISIBLELINE, EM_LINEFROMCHAR, EM_LINEINDEX};
        unsafe {
            let first = SendMessageW(self.edit, EM_GETFIRSTVISIBLELINE, 0, 0);
            let caret = SendMessageW(self.edit, EM_LINEFROMCHAR, usize::MAX, 0);
            let rows = (pos(self.edit).h / self.line_height.max(1)).max(1) as isize;
            if (first..first + rows).contains(&caret) {
                return None;
            }
            SendMessageW(self.edit, EM_LINEINDEX, first as usize, 0).try_into().ok()
        }
    }

    fn resize_text(&mut self, s: &State) -> bool {
        use windows_sys::Win32::UI::Controls::{EM_GETLINECOUNT, EM_GETMODIFY};
        let lines = unsafe { SendMessageW(self.edit, EM_GETLINECOUNT, 0, 0) as i32 };
        let empty = unsafe { GetWindowTextLengthW(self.edit) == 0 }
            && self.draft.paths.is_empty()
            && self.draft.pictures.is_empty();
        let changed = self.draft.extra || unsafe { SendMessageW(self.edit, EM_GETMODIFY, 0, 0) != 0 };
        let max = (self.work.h as f32 / self.k) as i32 - 182;
        let height = ((lines.clamp(4, 16) * self.line_height) as f32 / self.k).ceil() as i32 + 12;
        let fixed = self.size()[1];
        let height = if fixed == 0 { height.clamp(s.font_scale.min(max), max.min(318)) } else { fixed - 170 };
        let over = lines.saturating_mul(self.line_height)
            > ((height - if self.warning.is_empty() { 4 } else { 30 }) as f32 * self.k).round() as i32;
        let shown = unsafe { GetWindowLongW(self.edit, GWL_STYLE) as u32 & WS_VSCROLL != 0 };
        let repaint = over != shown || (height, empty, changed) != (self.body_height, self.empty, self.changed);
        (self.body_height, self.empty, self.changed) = (height, empty, changed);
        repaint
    }

    /// 原生 EDIT 的自动换行取决于新宽度。复核排版后的行数，再固定标题栏，避免输入时逐行挪动。
    pub(super) fn place(&mut self, s: &State, work: Area, dpi: f32, origin: Option<[i32; 2]>) -> io::Result<[i32; 2]> {
        let scale = Self::scale(work, dpi);
        if self.k != scale {
            self.apply_scale(s, scale)?;
        }
        self.work = work;
        self.origin = origin;
        self.resize_text(s);
        self.draw(s)?;
        if self.resize_text(s) {
            self.draw(s)?;
        }
        let area = pos(self.h);
        let actual = [area.x, area.y];
        self.origin = Some(actual);
        Ok(actual)
    }

    /// 同一组逻辑矩形负责绘制与点击，按工作区限制窗口尺寸和位置。
    fn draw(&mut self, s: &State) -> io::Result<()> {
        use paint::{BLUE, HAIR, MUTED, PALE, RED};
        let row = self.draft.row;
        let rod = s.rack().rods.get(row);
        let editing = self.draft.id.is_some();
        let full = rod.is_some_and(|r| {
            r.items.len() >= CAPACITY
                && !r.items.iter().any(|item| matches!(item, Item::Note(id) if Some(id) == self.draft.id.as_ref()))
        });
        let warning = if !self.warning.is_empty() {
            self.warning.as_str()
        } else if full {
            "目标杆已满，请换一根杆。正文会保留。"
        } else {
            ""
        };
        let k = self.k;
        let px = |n: i32| (n as f32 * k).round() as i32;
        let area = if let Some(drag) = &self.resize {
            drag.preview
        } else {
            note_bounds(self.work, px(self.size()[0]), px(self.body_height + 170), self.origin)
        };
        let (w_px, h_px) = (area.w, area.h);
        let (w, h) = ((w_px as f32 / k).round() as i32, (h_px as f32 / k).round() as i32);
        let y = h - 106;
        let resized = self.frame.as_ref().is_none_or(|c| (c.w, c.h) != (w_px, h_px));
        if resized {
            let next = Canvas::new(w_px, h_px)?;
            unsafe {
                RemovePropW(self.h, tools::SURFACE);
            }
            self.frame = Some(next);
        }
        let c = self.frame.as_mut().unwrap();
        c.scale(k);
        c.dark = dark_mode(s.appearance);
        c.style(s.panel_ink(s.theme), s.font_scale);
        c.clear(if c.dark { 0xff3c5066 } else { HAIR });
        c.rounded(rect(1, 1, w - 2, h - 2), 14, WHITE);
        c.rounded(rect(17, 13, 28, 28), 8, PALE);
        let glyph = if c.dark { 0xffadcdff } else { BLUE };
        c.stroke(&[(24, 20), (38, 20), (38, 29), (33, 34), (24, 34), (24, 20)], 1.6, glyph);
        c.stroke(&[(33, 34), (33, 29), (38, 29)], 1.6, glyph);
        c.stroke(&[(27, 24), (34, 24)], 1.4, glyph);
        c.text(if editing { "编辑便签" } else { "写便签" }, rect(54, 11, (w - 200).min(164), 32), 16, INK, true, false);
        // 按钮后登记，优先于标题栏；正文由独立的 EDIT 接收鼠标选区。
        self.hits.clear();
        self.hits.push((rect(0, 0, w, 49), Act::BarDrag));
        let compact = w < 400;
        if self.has_drafts {
            let drafts = rect(if compact { w - 139 } else { w - 234 }, 13, 80, 28);
            c.rounded(drafts, 8, if self.hot == Act::More { PALE } else { 0xfff2f6fb });
            c.text("草稿 ▾", drafts, 12, INK, true, true);
            self.hits.push((drafts, Act::More));
        }
        let moving = self.hot == Act::BarDrag || self.grip.is_some();
        if !self.has_drafts && w >= 374 {
            for x in [w / 2 - 7, w / 2 - 1, w / 2 + 5] {
                for y in [23, 29] {
                    c.rounded(rect(x, y, 3, 3), 1, if moving { glyph } else { HAIR });
                }
            }
        }
        if !compact || !self.has_drafts {
            let tip = if self.hot == Act::ResizePanel {
                "双击恢复大小"
            } else if moving {
                "双击居中"
            } else {
                "Esc 收起"
            };
            c.text(
                tip,
                rect(w - 153, 11, 102, 32),
                12,
                if moving || self.hot == Act::ResizePanel { glyph } else { MUTED },
                false,
                true,
            );
        }
        let close = rect(w - 49, 10, 34, 32);
        if self.hot == Act::Close {
            c.rounded(close, 7, PALE)
        }
        c.stroke(&[(w - 37, 21), (w - 27, 31)], 1.7, MUTED);
        c.stroke(&[(w - 37, 31), (w - 27, 21)], 1.7, MUTED);
        self.hits.push((close, Act::Close));
        c.fill(rect(18, 49, w - 36, 1), HAIR);
        if s.linked() && s.theme >= model::SPRING && !s.minimal_rack {
            let m = MATERIALS[s.theme];
            c.rounded(rect(18, 48, 44, 3), 1, m.cord);
            c.rounded(rect(66, 48, 13, 3), 1, m.trim);
            c.rounded(rect(83, 48, 4, 3), 1, m.cord);
        }
        let dest = rect(65, y, (w - 195).min(252), 32);
        c.text("挂到", rect(20, y, 43, 32), 13, MUTED, false, false);
        c.rounded(dest, 8, if self.hot == Act::Target { PALE } else { 0xfff2f6fb });
        if let Some(r) = rod {
            let name = if lang::english() && r.name == "默认绳子" { "Main rod" } else { &r.name };
            c.literal(name, rect(77, y, dest.w - 37, 32), 13, INK, true, false);
            if s.rack().rods.len() > 1 {
                let arrow = dest.x + dest.w - 17;
                c.stroke(&[(arrow - 5, y + 14), (arrow, y + 19), (arrow + 5, y + 14)], 1.5, MUTED);
                self.hits.push((dest, Act::Target));
            }
        }
        let total = self.draft.paths.len() + self.draft.pictures.len();
        let more = rect(w - 121, y, 102, 32);
        c.rounded(more, 8, if self.hot == Act::File { PALE } else { 0xfff2f6fb });
        let menu_label = if self.preview {
            "返回编辑".to_string()
        } else if total > 0 {
            format!("附件 {total}  ▾")
        } else {
            "图文工具  ▾".to_owned()
        };
        let gap = if let Some(pic) = &self.cover_pic {
            c.blit(pic, rect(more.x + 4, y + 4, 24, 24).fit(pic.w, pic.h));
            26
        } else {
            0
        };
        c.text(&menu_label, rect(more.x + gap, y, more.w - gap, more.h), 12, BLUE, true, true);
        self.hits.push((more, Act::File));
        if self.preview {
            let picture = &self.cover_pic;
            let ww = if picture.is_some() { ((w - 42) / 3).clamp(70, 202) } else { 0 };
            if let Some(pic) = picture {
                c.blit(pic, rect(18, 60, ww, (y - 70).max(24)).fit(pic.w, pic.h));
            }
            let label_width = (w - 48 - ww).max(96);
            let text = tools::get_text(self.edit);
            let mut pen = 57;
            for line in text.lines().skip(self.preview_offset) {
                let heading = line.starts_with('#');
                let bold = line.contains("**");
                let mut body = self::label(line);
                if task_line(line).is_some() {
                    body = if task_line(line) == Some(true) {
                        format!("☑  {}", body.trim_start_matches("[x]"))
                    } else {
                        format!("☐  {}", body.trim_start_matches("[ ]"))
                    }
                }
                if body.is_empty() {
                    pen += 10;
                    continue;
                }
                let n = (label_width / (if heading { 17 } else { 14 })).max(2) as usize;
                for part in body.chars().collect::<Vec<_>>().chunks(n) {
                    if pen + 23 > y - 6 {
                        break;
                    }
                    c.literal(
                        &part.iter().collect::<String>(),
                        rect(25 + ww, pen, label_width, 23),
                        if heading { 16 } else { 13 },
                        if heading { BLUE } else { INK },
                        heading || bold,
                        false,
                    );
                    pen += 23;
                }
                if pen + 23 > y - 6 {
                    break;
                }
            }
        }
        c.fill(rect(1, y + 43, w - 2, 1), HAIR);
        let cancel = rect(12, y + 56, 123, 35);
        let sw = (w - 171).min(218);
        let save = rect(w - sw - 23, y + 56, sw, 35);
        let label = if self.confirm == Some(Pending::Separate) {
            "另存为新便签"
        } else if self.confirm.is_some() {
            "移到所选杆"
        } else if editing && self.draft.source_row.is_some_and(|r| r != row) {
            "保存并移动"
        } else if editing {
            "保存"
        } else {
            "挂上去"
        };
        if self.hot == Act::Forget {
            c.rounded(cancel, 8, PALE)
        }
        let dismiss = if self.changed {
            if editing {
                "放弃修改"
            } else {
                "放弃草稿"
            }
        } else {
            "取消"
        };
        c.text(dismiss, cancel, 13, MUTED, false, true);
        self.hits.push((cancel, Act::Forget));
        let enabled = !self.empty && rod.is_some();
        let fill = if !enabled {
            0xffe2eaf2
        } else if self.hot == Act::Save {
            0xff1356c1
        } else {
            BLUE
        };
        c.rounded(save, 8, fill);
        let ink = if enabled { WHITE } else { MUTED };
        if self.confirm.is_none() && !compact {
            c.text(label, rect(save.x + 3, y + 56, 109, 35), 14, ink, true, true);
            c.text("Ctrl + Enter", rect(save.x + 112, y + 56, 101, 35), 12, ink, false, true);
        } else {
            c.text(label, save, 14, ink, true, true)
        }
        if enabled {
            self.hits.push((save, Act::Save))
        }
        if !warning.is_empty() {
            c.rounded(rect(13, y - 29, w - 26, 26), 6, 0xffffefec);
            c.text(warning, rect(19, y - 29, w - 38, 26), 12, RED, false, true);
        }
        // 沿用主面板的点阵手柄，按钮右侧与底边各留出独立的触控区域。
        let grip = if self.hot == Act::ResizePanel { glyph } else { MUTED };
        for i in 0..3 {
            for j in 0..3 - i {
                c.rounded(rect(w - 11 - i * 4, h - 11 - j * 4, 2, 2), 1, grip);
            }
        }
        self.hits.push((rect(w - 22, h - 22, 22, 22), Act::ResizePanel));
        unsafe {
            if c.dark {
                SetPropW(self.h, tools::DARK, 1usize as HANDLE);
            } else {
                RemovePropW(self.h, tools::DARK);
            }
            if SetPropW(self.h, tools::SURFACE, c.screen_dc()) == 0 {
                return Err(io::Error::last_os_error());
            }
            if self.grip.is_none() && (resized || pos(self.h) != area) {
                if SetWindowPos(self.h, HWND_TOPMOST, area.x, area.y, area.w, area.h, SWP_NOACTIVATE) == 0 {
                    return Err(io::Error::last_os_error());
                }
                let region = CreateRoundRectRgn(0, 0, w_px + 1, h_px + 1, px(28), px(28));
                if !region.is_null() && SetWindowRgn(self.h, region, 1) == 0 {
                    DeleteObject(region);
                }
            }
            let body = rect(px(20), px(60), w_px - px(37), h_px - px(if warning.is_empty() { 174 } else { 200 }));
            use windows_sys::Win32::UI::Controls::{
                EM_GETFIRSTVISIBLELINE, EM_LINEFROMCHAR, EM_LINESCROLL, EM_SCROLLCARET,
            };
            let moved = pos(self.edit) != body.shifted(area.x, area.y);
            let anchor = if moved {
                let reading = self.resize.as_ref().map_or_else(|| self.reading_anchor(), |drag| drag.reading);
                if MoveWindow(self.edit, body.x, body.y, body.w, body.h, 1) == 0 {
                    return Err(io::Error::last_os_error());
                }
                reading
            } else {
                None
            };
            // 文本短时不占用滚动条，超过可视高度后再交给原生控件滚动。
            let lines = SendMessageW(self.edit, windows_sys::Win32::UI::Controls::EM_GETLINECOUNT, 0, 0) as i32;
            let overflow = lines.saturating_mul(self.line_height) > body.h;
            let shown = GetWindowLongW(self.edit, GWL_STYLE) as u32 & WS_VSCROLL != 0;
            if shown != overflow {
                windows_sys::Win32::UI::Controls::ShowScrollBar(self.edit, SB_VERT, overflow as i32);
            }
            if let Some(index) = anchor {
                let line = SendMessageW(self.edit, EM_LINEFROMCHAR, index, 0);
                let first = SendMessageW(self.edit, EM_GETFIRSTVISIBLELINE, 0, 0);
                if line != first {
                    SendMessageW(self.edit, EM_LINESCROLL, 0, line - first);
                }
            } else if moved {
                SendMessageW(self.edit, EM_SCROLLCARET, 0, 0);
            }
            InvalidateRect(self.h, null(), 0);
        }
        Ok(())
    }
}

impl App {
    /// 快捷键、文字信封与挂架共用入口。新建和各条已有记录分别接续内存草稿。
    pub(super) fn quick_note(&mut self, id: Option<String>, row: usize) -> io::Result<()> {
        if self.captured
            || self.s.presenting
            || self.recorder.as_ref().is_some_and(record::Panel::active)
            || self.down.is_some()
            || self.ui.file_progress.is_some()
            || self.pin_batch.is_some()
        {
            return Ok(());
        }
        if let Some(q) = &self.composer {
            if q.draft.id == id {
                show(q.h, true);
                unsafe {
                    SetFocus(q.edit);
                }
                return Ok(());
            }
        }
        self.fold_note(true, false);
        if self.pending_copy.is_some() {
            self.cancel_copy()
        }
        self.stop_hover();
        self.end_search();
        let row = row.min(self.s.rack().rods.len() - 1);
        let pending = self.note_drafts.iter().position(|draft| draft.id == id);
        let original = if let Some(key) = id.as_ref().filter(|_| pending.is_none()) {
            let Some(note) = self.s.texts.iter().find(|n| n.id == *key) else {
                self.flash("原便签已不存在");
                return Ok(());
            };
            if note.content.contains('\0') {
                return Err(io::Error::other("正文含有空字符，无法安全编辑"));
            }
            note.content.replace("\r\n", "\n").replace('\r', "\n")
        } else {
            String::new()
        };
        let place = id.as_ref().and_then(|key| self.s.rack().locate(&Item::Note(key.clone())));
        let row = place.map_or(row, |p| p.0);
        let display = if self.ui.page == Page::Rack {
            self.ui.row = row;
            self.ui.target = row;
            self.ui.hot = Act::None;
            self.ui.hovered = None;
            self.away = None;
            self.slide = None;
            self.paint()?;
            screen(self.area.x + self.area.w / 2, self.area.y + self.area.h / 2, true)
        } else {
            monitor(true)
        };
        let mut q = QuickNote::new(self.ico, &self.s, display)?;
        q.has_drafts = self.note_drafts.len() > usize::from(pending.is_some());
        q.target(&self.s, row);
        q.draft.id = id;
        q.draft.original = original;
        if let Some(note) = self.s.texts.iter().find(|n| Some(&n.id) == q.draft.id.as_ref()) {
            q.draft.paths.clone_from(&note.attachments);
            q.draft.category.clone_from(&note.category);
        }
        if let Some(i) = pending {
            q.draft = self.note_drafts[i].clone();
            // 杆名可能已变或场景已经切换。显示实际目标，让用户决定是否提交。
            if q.draft.scene != self.s.rack().id
                || q.draft.source_row != place.map(|p| p.0)
                || self.s.rack().rods.get(q.draft.row).is_none_or(|r| r.name != q.draft.rod)
            {
                q.target(&self.s, row);
                q.warning = "已恢复草稿，挂杆有变化，请核对目标".into();
            }
            if q.draft.id.as_ref().is_some_and(|key| !self.s.texts.iter().any(|n| n.id == *key)) {
                q.warning = "原文已改变或已删除，可将草稿另存为新便签".into();
                q.confirm = Some(Pending::Separate);
            }
        } else {
            q.draft.text.clone_from(&q.draft.original);
            let len = q.draft.text.encode_utf16().count() as u32 + q.draft.text.matches('\n').count() as u32;
            q.draft.selection = (len, len);
        }
        q.cover();
        q.draft.source_row = place.map(|p| p.0);
        tools::set_text(q.edit, &q.draft.text);
        if tools::get_text(q.edit) != q.draft.text {
            return Err(io::Error::other("正文未能完整载入，原记录已保留"));
        }
        unsafe {
            SendMessageW(q.edit, 0xb9, pending.is_some() as usize, 0);
        }
        q.place(&self.s, q.work, q.k, q.origin)?;
        show(q.h, true);
        unsafe {
            SetFocus(q.edit);
            SendMessageW(q.edit, 0xb1, q.draft.selection.0 as usize, q.draft.selection.1 as isize);
            SendMessageW(q.edit, 0xb7, 0, 0);
        }
        if let Some(i) = pending {
            self.note_drafts.swap_remove(i);
        }
        q.draft.text = String::new();
        self.ui.note_draft = !self.note_drafts.is_empty();
        records::log(
            &self.root,
            &format!("随手记打开 编辑={} 恢复={} 目标杆={}", q.draft.id.is_some(), pending.is_some(), q.draft.row),
        );
        self.composer = Some(q);
        Ok(())
    }

    /// 退出与安装器接管都要检查收起的草稿，避免静默关闭后丢失输入。
    pub(super) fn unsaved_notes(&self) -> bool {
        !self.note_drafts.is_empty() || self.composer.as_ref().is_some_and(QuickNote::dirty)
    }

    /// 主动保存或收起时才把焦点交回原应用，不能抢走刚被用户点中的窗口。
    pub(super) fn fold_note(&mut self, retain: bool, restore: bool) {
        let Some(q) = self.composer.take() else { return };
        let previous = q.previous;
        let give_back =
            restore && unsafe { GetForegroundWindow() == q.h && !previous.is_null() && IsWindowVisible(previous) != 0 };
        let dirty = retain && q.dirty();
        if dirty {
            self.note_drafts.push(q.into_draft());
        } else {
            drop(q);
        }
        self.ui.note_draft = !self.note_drafts.is_empty();
        self.away = None;
        if give_back {
            unsafe {
                SetForegroundWindow(previous);
            }
        }
        records::log(&self.root, &format!("随手记收起 保留草稿={dirty}"));
    }

    /// 写盘前重新按编号查找。首次确认同文跨杆时只提示，不重复创建、不静默移走原挂件。
    fn commit_note(&mut self, clicked: bool) -> io::Result<()> {
        let Some(q) = &mut self.composer else { return Ok(()) };
        let mut text = tools::get_text(q.edit);
        if text.trim().is_empty() && (!q.draft.paths.is_empty() || !q.draft.pictures.is_empty()) {
            let label = q.draft.paths.first().and_then(|p| Path::new(p).file_name()?.to_str()).unwrap_or("插图");
            text = format!("{} · {label}", local_stamp(now()));
        }
        let row = q.draft.row;
        let rack = self.s.rack();
        if rack.id != q.draft.scene || rack.rods.get(row).is_none_or(|r| r.name != q.draft.rod) {
            q.target(&self.s, rack.default);
            q.warning = "已恢复草稿，挂杆有变化，请核对目标".into();
            return q.draw(&self.s);
        }
        // 仅规范化编辑框的换行。避免扫描大段剪贴板记录时为每条分配正文副本。
        let same = |a: &str, b: &str| {
            a == b
                || a.len() >= b.len()
                    && a.len() <= b.len() * 2
                    && a.contains('\r')
                    && a.replace("\r\n", "\n").replace('\r', "\n") == b
        };
        let mut id = q.draft.id.clone();
        let mut separate = false;
        if let Some(original) = &id {
            let current = self.s.texts.iter().find(|n| n.id == *original);
            if !current.is_some_and(|n| same(&n.content, &q.draft.original) || same(&n.content, &text)) {
                if !clicked || q.confirm != Some(Pending::Separate) {
                    q.confirm = Some(Pending::Separate);
                    q.warning = "原文已改变或已删除，可将草稿另存为新便签".into();
                    return q.draw(&self.s);
                }
                separate = true;
                id = None;
            }
        }
        let editing = id.is_some();
        if text.trim().is_empty() || text.len() > 4_000_000 {
            q.warning = if text.trim().is_empty() {
                "请先输入便签内容"
            } else {
                "正文超过 400 万字节，请精简后再保存"
            }
            .into();
            return q.draw(&self.s);
        }
        if !editing {
            id = self
                .s
                .texts
                .iter()
                .filter(|n| same(&n.content, &text))
                .min_by_key(|n| {
                    // 多条历史可有相同正文，优先定位当前杆已经挂出的那条。
                    rack.locate(&Item::Note(n.id.clone())).map_or(2, |p| u8::from(p.0 != row))
                })
                .map(|n| n.id.clone());
        }
        if separate && id.is_some() {
            q.confirm = None;
            q.warning = "已有同文便签，请修改正文后另存".into();
            return q.draw(&self.s);
        }
        if !editing && id.is_some() && q.draft.extra {
            q.warning = "已有同文记录，请修改标题后保存新附件或分组".into();
            return q.draw(&self.s);
        }
        if q.draft.reminder.is_some_and(|v| v != 0)
            && (text.len() > 64000
                || text.lines().count() > 3000
                || self.s.stickies.len() >= 24 && !self.s.stickies.iter().any(|n| Some(&n.id) == id.as_ref()))
        {
            q.warning = "提醒需要桌面便签位置和 64 KB 以内的正文".into();
            return q.draw(&self.s);
        }
        let current = id.as_ref().and_then(|id| rack.locate(&Item::Note(id.clone())));
        if editing && current.map(|p| p.0) != q.draft.source_row {
            q.draft.source_row = current.map(|p| p.0);
            q.target(&self.s, q.draft.source_row.unwrap_or(rack.default));
            q.warning = "挂杆已变动，请核对后再保存".into();
            return q.draw(&self.s);
        }
        let place = current.is_none_or(|p| p.0 != row);
        if place && rack.rods[row].items.len() >= CAPACITY {
            q.warning = "目标杆已满，请换一根杆。正文会保留。".into();
            return q.draw(&self.s);
        }
        if let (Some(key), Some((from, _))) = (&id, current.filter(|_| place && !editing)) {
            let pending = Pending::Move(key.clone(), from);
            if !clicked || q.confirm.as_ref() != Some(&pending) {
                q.confirm = Some(pending);
                let name = &rack.rods[from].name;
                q.warning = if lang::english() {
                    format!("Already on {name}. Click Move to confirm.")
                } else {
                    format!("同文已在「{name}」，点击下方按钮才会移动")
                };
                return q.draw(&self.s);
            }
        }
        let changed = editing && text != q.draft.original;
        let extra = q.draft.extra;
        let alarm = q.draft.reminder;
        if !q.draft.pictures.is_empty() {
            // 仅在所有输入和挂点通过校验后写入。保存配置失败时复用已写文件，避免再次生成。
            let dir = self.root.join("NoteImages");
            fs::create_dir_all(&dir)?;
            files::local_entry(&dir)?;
            while let Some(png) = q.draft.pictures.first() {
                let file = records::store_png_in(&dir, png)?;
                q.draft.paths.push(file);
                q.draft.pictures.remove(0);
            }
        }
        let expanded = rack.rods[row].collapsed;
        let origin = pos(q.h);
        let id = match id {
            Some(key) if !changed => key,
            other => match self.s.write_note(other.as_deref(), text) {
                Ok(key) => key,
                Err(e) => {
                    q.warning = e.to_string();
                    return q.draw(&self.s);
                }
            },
        };
        if extra {
            let note =
                self.s.texts.iter_mut().find(|n| n.id == id).ok_or_else(|| io::Error::other("未找到待保存的便签"))?;
            note.attachments.clone_from(&q.draft.paths);
            note.category.clone_from(&q.draft.category);
            note.edited = Some(now());
            records::log(&self.root, &format!("随手记附件 数量={}", note.attachments.len()));
        }
        if let Some(at) = alarm {
            if let Some(n) = self.s.stickies.iter_mut().find(|n| n.id == id) {
                n.alarm = at;
                n.due = false;
            } else if at != 0 {
                let (work, k) = monitor(true);
                self.s.stickies.push(Layout {
                    id: id.clone(),
                    position: [work.x + work.w - (390. * k) as i32, work.y + 65],
                    paper: 0,
                    font: 17,
                    alpha: 255,
                    folded: false,
                    alarm: at,
                    due: false,
                });
            }
        }
        let item = Item::Note(id);
        // 先核对容量再写正文；同杆编辑不调用 place，避免更新后跑到末尾。
        if place && !self.s.rack_mut().place(item.clone(), row, usize::MAX) {
            self.s = records::load(&self.root)?;
            return Err(io::Error::other("挂载失败，草稿已保留"));
        }
        self.s.rack_mut().rods[row].collapsed = false;
        if changed || extra || place || expanded {
            self.ui.remember_selection();
            self.invalidate_undo();
            if let Err(e) = self.save() {
                records::log(&self.root, &format!("随手记写入失败 类型={:?}", e.kind()));
                if let Some(q) = &mut self.composer {
                    q.warning = "保存失败，请检查数据目录。草稿已保留。".into();
                    q.draw(&self.s)?;
                }
                return Ok(());
            }
        }
        self.fold_note(false, true);
        self.ui.row = row;
        self.ui.target = row;
        self.ui.hot = Act::None;
        self.ui.hovered = None;
        self.ui.rack_selection.clear();
        if self.ui.page != Page::Rack {
            self.open(Page::Rack)?;
        } else {
            self.ui.offset = self.ui.offsets.get(&(self.s.rack().id, row)).copied().unwrap_or(0);
        }
        self.ui.last_used = Some((item.clone(), Instant::now()));
        // 滚动只为露出不可见的目标挂点。新挂件从输入位置飞入，普通编辑保持视口。
        if place {
            self.ui.offset = CAPACITY as i32 * (self.s.max + 18);
            if !self.s.reduce_motion && animations() {
                let logical = |n: i32| (n as f32 / self.dpi).round() as i32;
                let source = rect(
                    logical(origin.x - self.area.x),
                    logical(origin.y - self.area.y),
                    logical(origin.w),
                    logical(origin.h),
                );
                self.ui.arrival = Some((item, Instant::now(), Some(source)));
                self.animate();
            }
        }
        self.paint()?;
        if !place {
            let width = (self.area.w as f32 / self.dpi) as i32;
            let (left, right) = desk::rack_margins(&self.s, width);
            if let Some((_, _, x)) = self.ui.order_x.iter().find(|&&(r, i, _)| Some((r, i)) == current) {
                if *x < left || *x > width - right {
                    self.ui.offset = (self.ui.offset + *x - width / 2).clamp(0, self.ui.limit);
                    self.paint()?;
                }
            }
        }
        records::log(&self.root, &format!("随手记完成 编辑={editing} 更新正文={changed} 挂载={place} 目标杆={row}"));
        Ok(())
    }

    /// 松手或双击才保存。位置和尺寸一次写入，正文仍在原生控件中，失败时撤回本次配置变动。
    fn position_note(&mut self, point: Option<[i32; 2]>, display: (Area, f32)) -> io::Result<()> {
        let q = self.composer.as_mut().unwrap();
        let actual = q.place(&self.s, display.0, display.1, point)?;
        let position = point.map(|_| actual);
        let old = [self.s.positions.get(NOTE_POSITION).copied(), self.s.positions.get(NOTE_SIZE).copied()];
        if old == [position, q.manual_size] {
            return Ok(());
        }
        let set = |s: &mut State, values| {
            for (key, value) in [NOTE_POSITION, NOTE_SIZE].into_iter().zip(values) {
                if let Some(pair) = value {
                    s.positions.insert(key.into(), pair);
                } else {
                    s.positions.remove(key);
                }
            }
        };
        set(&mut self.s, [position, q.manual_size]);
        if let Err(e) = records::save(&self.root, &self.s) {
            set(&mut self.s, old);
            records::log(&self.root, &format!("随手记布局保存失败 类型={:?}", e.kind()));
            q.manual_size = old[1];
            q.place(&self.s, q.work, q.k, old[0])?;
            self.flash("便签布局未保存，正文未受影响");
        } else {
            records::log(
                &self.root,
                &format!("随手记布局 居中={} 自定义尺寸={}", position.is_none(), q.manual_size.is_some()),
            );
        }
        Ok(())
    }

    /// 随手记不接管文字信封的列表按键。只有小窗本身或它的编辑框在这里消费消息。
    pub(super) fn note_event(&mut self, m: &MSG) -> io::Result<bool> {
        let q = self.composer.as_mut().unwrap();
        let edit = m.hwnd == q.edit;
        let mut action = Act::None;
        let (px, py) = signed(m.lParam);
        let at = hit(&q.hits, (px as f32 / q.k) as i32, (py as f32 / q.k) as i32);
        // 始终按按下时的矩形和屏幕坐标算位移，实时预览不写配置，取消后恢复原布局。
        if let Some(drag) = &mut q.resize {
            match m.message {
                WM_MOUSEMOVE | WM_LBUTTONUP if !edit && unsafe { GetCapture() == q.h } => {
                    let next = drag.bounds(q.work, q.k, m.pt.x, m.pt.y);
                    if m.message == WM_MOUSEMOVE {
                        resize_cursor(drag.edge);
                        if drag.preview != next {
                            drag.preview = next;
                            q.draw(&self.s)?;
                        }
                    } else {
                        let start = drag.start;
                        q.resize = None;
                        release_mouse();
                        if next != start {
                            // 只更新实际拖动的方向，避免小屏幕上的临时限制覆盖另一方向的偏好。
                            let mut size = q.manual_size.unwrap_or([NOTE_WIDTH, 0]);
                            if next.w != start.w {
                                size[0] = (next.w as f32 / q.k).round() as i32;
                            }
                            if next.h != start.h {
                                size[1] = (next.h as f32 / q.k).round() as i32;
                            }
                            q.manual_size = Some(size);
                            let display = (q.work, q.k);
                            self.position_note(Some([next.x, next.y]), display)?;
                        } else {
                            q.draw(&self.s)?;
                        }
                    }
                    return Ok(true);
                }
                WM_KEYDOWN if m.wParam == 27 => {
                    q.resize = None;
                    release_mouse();
                    q.draw(&self.s)?;
                    return Ok(true);
                }
                CANCEL_DRAG if unsafe { GetCapture() != q.h } => {
                    q.resize = None;
                    q.draw(&self.s)?;
                    return Ok(true);
                }
                tools::REDRAW | windows_sys::Win32::UI::Controls::WM_MOUSELEAVE => return Ok(true),
                _ => (),
            }
        }
        if !edit && q.grip.is_none() && matches!(m.message, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_MOUSEMOVE) {
            let here = pos(q.h);
            let logical = |v: i32| (v as f32 / q.k).floor() as i32;
            let edge = note_edge(logical(here.w - 1) + 1, logical(here.h - 1) + 1, logical(px), logical(py));
            if edge != HTCLIENT && q.down == Act::None {
                resize_cursor(edge);
                if m.message == WM_LBUTTONDBLCLK && edge == HTBOTTOMRIGHT {
                    let point = self.s.positions.get(NOTE_POSITION).copied();
                    q.hot = Act::None;
                    q.manual_size = None;
                    let display = (q.work, q.k);
                    self.position_note(point, display)?;
                } else if m.message == WM_LBUTTONDOWN {
                    unsafe {
                        SetFocus(q.edit);
                        SetCapture(q.h);
                        if GetCapture() == q.h {
                            q.resize = Some(NoteResize {
                                edge,
                                start: here,
                                pointer: (m.pt.x, m.pt.y),
                                preview: here,
                                reading: q.reading_anchor(),
                            });
                        }
                    }
                } else if m.message == WM_MOUSEMOVE {
                    let hot = if edge == HTBOTTOMRIGHT { Act::ResizePanel } else { Act::None };
                    if q.hot != hot {
                        q.hot = hot;
                        track_leave(q.h);
                        q.draw(&self.s)?;
                    }
                }
                return Ok(true);
            }
        }
        // 标题栏按下后使用消息中的屏幕坐标，重绘和鼠标移动不能重复叠加位移。
        if let Some((dx, dy)) = q.grip {
            match m.message {
                WM_MOUSEMOVE | WM_LBUTTONUP if !edit && unsafe { GetCapture() == q.h } => {
                    if !q.dragging {
                        let dpi = unsafe { GetDpiForWindow(q.h) }.max(96);
                        let threshold = |axis| unsafe { GetSystemMetricsForDpi(axis, dpi).max(2) };
                        q.dragging = (px - dx).abs() >= threshold(SM_CXDRAG) || (py - dy).abs() >= threshold(SM_CYDRAG);
                    }
                    if m.message == WM_MOUSEMOVE {
                        unsafe {
                            SetCursor(LoadCursorW(null_mut(), IDC_SIZEALL));
                        }
                        if q.dragging {
                            move_to(q.h, m.pt.x - dx, m.pt.y - dy);
                        }
                    } else {
                        q.grip = None;
                        release_mouse();
                        if std::mem::take(&mut q.dragging) {
                            let display = screen(m.pt.x, m.pt.y, true);
                            let scale = QuickNote::scale(display.0, display.1) / q.k;
                            let point = [
                                m.pt.x - (dx as f32 * scale).round() as i32,
                                m.pt.y - (dy as f32 * scale).round() as i32,
                            ];
                            self.position_note(Some(point), display)?;
                        }
                    }
                    return Ok(true);
                }
                WM_KEYDOWN if m.wParam == 27 => {
                    q.grip = None;
                    q.dragging = false;
                    release_mouse();
                    q.draw(&self.s)?;
                    return Ok(true);
                }
                CANCEL_DRAG if unsafe { GetCapture() != q.h } => {
                    q.grip = None;
                    q.dragging = false;
                    q.draw(&self.s)?;
                    return Ok(true);
                }
                tools::REDRAW | windows_sys::Win32::UI::Controls::WM_MOUSELEAVE => return Ok(true),
                _ => (),
            }
        }
        match m.message {
            WM_KEYDOWN if q.preview && m.wParam == 27 => {
                q.preview(&self.s)?;
            }
            WM_KEYDOWN if m.wParam == 27 || m.wParam == 13 && unsafe { GetKeyState(17) < 0 } => {
                if q.composing() {
                    return Ok(false);
                }
                if m.wParam == 27 {
                    action = Act::Close
                } else if m.lParam & (1 << 30) == 0 {
                    action = Act::Save
                }
            }
            DROP => {
                let (_, paths) = drop_files(m.wParam);
                q.add_attachments(paths)?;
                q.resize_text(&self.s);
                q.draw(&self.s)?;
            }
            WM_KEYDOWN if edit && pressed(17) && matches!(m.wParam, 66 | 73) && !q.composing() => {
                q.extra(if m.wParam == 66 { 2 } else { 3 }, &self.s)?;
            }
            WM_KEYDOWN if edit && pressed(17) && m.wParam == 86 && !q.composing() => {
                let text =
                    unsafe { IsClipboardFormatAvailable(windows_sys::Win32::System::Ole::CF_UNICODETEXT as u32) != 0 };
                if ((!text && native::image_offer(&[]).is_some()) || pressed(16)) && !q.preview {
                    q.extra(10, &self.s)?
                } else {
                    return Ok(false);
                }
            }
            WM_MOUSEWHEEL if q.preview => {
                let n = tools::get_text(q.edit).lines().count();
                q.preview_offset = q
                    .preview_offset
                    .saturating_add_signed(if (m.wParam >> 16) as i16 > 0 { -1 } else { 1 })
                    .min(n.saturating_sub(1));
                q.draw(&self.s)?;
            }
            WM_KEYDOWN if edit && m.wParam == 65 && unsafe { GetKeyState(17) < 0 } => unsafe {
                SendMessageW(q.edit, 0xb1, 0, -1);
            },
            WM_KEYDOWN if edit && m.wParam == 9 && !q.composing() => {
                if self.s.rack().rods.len() > 1 {
                    let count = self.s.rack().rods.len();
                    let delta = if unsafe { GetKeyState(16) < 0 } { count - 1 } else { 1 };
                    q.target(&self.s, (q.draft.row + delta) % count);
                    q.draw(&self.s)?;
                }
            }
            _ if edit => return Ok(false),
            tools::EDITED => {
                if !q.warning.is_empty() || q.confirm.is_some() {
                    q.confirm = None;
                    q.warning.clear();
                    q.resize_text(&self.s);
                    q.draw(&self.s)?;
                } else if q.resize_text(&self.s) {
                    q.draw(&self.s)?
                }
            }
            tools::REDRAW if matches!(m.wParam as u32, WM_DPICHANGED | WM_SETTINGCHANGE) => {
                // 工作区或缩放变化只影响当前可见位置，保留下次打开时的手动选择。
                let area = pos(q.h);
                let (work, dpi) = screen(area.x + area.w / 2, area.y + area.h / 2, true);
                let scale = QuickNote::scale(work, dpi);
                let point = self.s.positions.get(NOTE_POSITION).and(q.origin);
                if work != q.work || scale != q.k {
                    q.place(&self.s, work, dpi, point)?;
                } else {
                    q.draw(&self.s)?;
                }
            }
            tools::REDRAW => q.draw(&self.s)?,
            PANEL_DEACTIVATED if unsafe { GetActiveWindow() != q.h } => {
                self.fold_note(true, false);
                self.paint()?;
            }
            tools::CLOSE => action = Act::Close,
            WM_LBUTTONDBLCLK if at == Act::BarDrag => {
                let here = pos(q.h);
                q.down = Act::None;
                return self.position_note(None, screen(here.x + here.w / 2, here.y + here.h / 2, true)).map(|_| true);
            }
            WM_LBUTTONDOWN if at == Act::BarDrag => {
                q.down = Act::None;
                if q.hot != Act::BarDrag {
                    q.hot = Act::BarDrag;
                    track_leave(q.h);
                    q.draw(&self.s)?;
                }
                unsafe {
                    SetFocus(q.edit);
                    SetCapture(q.h);
                    if GetCapture() == q.h {
                        q.grip = Some((px, py));
                        q.dragging = false;
                    }
                }
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                q.down = at;
                if at != Act::None {
                    unsafe {
                        SetCapture(q.h);
                    }
                } else {
                    unsafe {
                        SetFocus(q.edit);
                    }
                }
            }
            WM_LBUTTONUP => {
                if std::mem::take(&mut q.down) == at {
                    action = at
                }
                release_mouse();
            }
            CANCEL_DRAG => {
                if unsafe { GetCapture() != q.h } {
                    q.down = Act::None
                }
            }
            WM_MOUSEMOVE => {
                if at == Act::BarDrag {
                    unsafe {
                        SetCursor(LoadCursorW(null_mut(), IDC_SIZEALL));
                    }
                }
                if q.hot != at {
                    q.hot = at;
                    track_leave(q.h);
                    q.draw(&self.s)?;
                }
            }
            windows_sys::Win32::UI::Controls::WM_MOUSELEAVE => {
                if q.hot != Act::None {
                    q.hot = Act::None;
                    q.draw(&self.s)?
                }
            }
            _ => return Ok(false),
        }
        match action {
            Act::Close | Act::Forget => {
                self.fold_note(action == Act::Close, true);
                self.paint()?;
            }
            Act::More => {
                // 草稿可能指向已取下或删除的便签，仍可在本次运行中找回。仅主动展开时显示首行。
                let titles: Vec<_> = self
                    .note_drafts
                    .iter()
                    .map(|d| {
                        d.text.trim().chars().map(|c| if c.is_control() { ' ' } else { c }).take(36).collect::<String>()
                    })
                    .collect();
                let entries: Vec<_> =
                    titles.iter().enumerate().map(|(i, s)| (i as u32 + 1, s.as_str(), false)).collect();
                let q = self.composer.as_ref().unwrap();
                let choice = content_menu(q.h, &entries);
                if let Some(d) = choice.checked_sub(1).and_then(|i| self.note_drafts.get(i as usize)) {
                    return self.quick_note(d.id.clone(), self.s.rack().default).map(|_| true);
                }
                unsafe {
                    SetFocus(q.edit);
                }
            }
            Act::Target => {
                let q = self.composer.as_mut().unwrap();
                let opts: Vec<_> = self
                    .s
                    .rack()
                    .rods
                    .iter()
                    .enumerate()
                    .map(|(i, r)| (i as u32 + 1, r.name.as_str(), i == q.draft.row))
                    .collect();
                let picked = content_menu(q.h, &opts);
                records::log(&self.root, &format!("随手记选择挂杆 菜单项={picked}"));
                if let Some(i) = picked.checked_sub(1) {
                    q.target(&self.s, i as usize);
                    q.draw(&self.s)?;
                }
                unsafe {
                    SetFocus(q.edit);
                }
            }
            Act::File => {
                let Some(q) = self.composer.as_mut() else { return Ok(true) };
                if q.preview {
                    q.preview(&self.s)?
                } else {
                    q.extra(0, &self.s)?;
                }
                if !q.preview {
                    unsafe {
                        SetFocus(q.edit);
                    }
                }
            }
            Act::Save => self.commit_note(m.message == WM_LBUTTONUP)?,
            _ => (),
        }
        Ok(true)
    }
}

/// 验收从实际便签窗口命中待办，关闭后复查记录，不读取用户剪贴板。
pub(super) fn verify(app: &mut App, root: &Path) -> io::Result<()> {
    use crate::verify::assert_ok;
    let sample =
        "# 本周计划\n- [x] 清点资料\n- [ ] 复核接口文档\n- [ ] 把完成的截图发给小组\n\n**提示**   双击可以编辑";
    let id = app.s.add_text(sample.into()).unwrap();
    app.desktop_note(Some(id.clone()))?;
    let layout = app.s.stickies[0].clone();
    let w = &mut app.stickies[0];
    w.draw(&layout, &app.s.texts[0], Some(&root.join("桌面便签.png")))?;
    let row = w.rows[1].0;
    let pt = (((row.x + 6) as f32 * w.k) as i32 | ((((row.y + 6) as f32 * w.k) as i32) << 16)) as isize;
    let hwnd = w.hwnd;
    app.event(&MSG { hwnd, message: WM_LBUTTONUP, lParam: pt, ..unsafe { zeroed() } })?;
    assert_ok(app.s.texts[0].content.contains("- [x] 复核接口文档"), "待办未保存回原记录")?;
    app.sticky_action(&id, 11)?;
    app.sticky_action(&id, 15)?;
    app.sticky_action(&id, 22)?;
    app.sticky_action(&id, 2)?;
    app.stickies.clear();
    app.s = records::load(root)?;
    app.sync_sticky()?;
    let layout = app.s.stickies[0].clone();
    assert_ok(
        layout.font == 19 && layout.folded && layout.paper == 1 && layout.alpha == 178,
        "便签样式或窗口恢复失败",
    )?;
    app.s.stickies[0].alarm = now() - 1;
    app.sticky_timer(ALARM)?;
    let layout = &app.s.stickies[0];
    assert_ok(layout.alarm == 0 && layout.due && !layout.folded, "到期提示未展开")?;
    app.stickies[0].draw(layout, &app.s.texts[0], Some(&root.join("便签提醒.png")))?;
    app.sticky_action(&id, 4)?;
    let other = app.s.add_text("下午复盘".into()).unwrap();
    app.desktop_note(Some(other.clone()))?;
    app.merge_sticky(&other, &id)?;
    assert_ok(
        app.stickies.len() == 1 && app.s.texts.len() == 2 && app.s.texts.iter().all(|n| n.content.contains("下午复盘")),
        "合并时未保留原文",
    )?;
    app.restore_edit(false)?;
    assert_ok(
        app.stickies.len() == 2 && app.s.texts.iter().any(|n| !n.content.contains("下午复盘")),
        "便签合并撤销失败",
    )?;
    app.present_mode()?;
    assert_ok(app.stickies.iter().all(|p| unsafe { IsWindowVisible(p.hwnd) == 0 }), "隐私演示未隐藏桌面便签")?;
    app.present_mode()?;
    app.sticky_action(&id, 3)?;
    app.sticky_action(&other, 3)?;
    assert_ok(app.stickies.is_empty() && app.s.texts.len() == 2, "关闭便签删除了正文")
}

#[cfg(test)]
mod note_position_tests {
    use super::*;

    #[test]
    fn resize_handles_leave_title_and_footer_buttons_clickable() {
        for w in [MIN_NOTE_WIDTH, NOTE_WIDTH, 720] {
            let h = MIN_NOTE_HEIGHT;
            for (x, y, edge) in [
                (3, 7, HTTOPLEFT),
                (w - 9, 9, HTTOPRIGHT),
                (8, h - 9, HTBOTTOMLEFT),
                (w - 18, h - 18, HTBOTTOMRIGHT),
                (3, 70, HTLEFT),
                (w - 2, 70, HTRIGHT),
                (60, 1, HTTOP),
                (60, h - 1, HTBOTTOM),
                (w - 32, 24, HTCLIENT),
                (w - 24, h - 17, HTCLIENT),
                (80, 20, HTCLIENT),
            ] {
                assert_eq!(note_edge(w, h, x, y), edge);
            }
        }
    }

    #[test]
    fn snap_resized_note_to_negative_work_area_and_dpi() {
        let work = rect(-1919, -864, 1891, 1183);
        for k in [1., 1.25, 1.5, 1.75, 2.] {
            let px = |v: i32| (v as f32 * k).round() as i32;
            let b = rect(-1400, -680, px(NOTE_WIDTH), px(280));
            let mut d = NoteResize { edge: HTTOPLEFT, start: b, pointer: (0, 0), preview: b, reading: None };
            assert_eq!(d.bounds(work, k, 1, -1), b);
            for n in [-8000, -33, -5, 0, 11, 29, 5000] {
                let v = d.bounds(work, k, n, n);
                assert_eq!((v.x + v.w, v.y + v.h), (b.x + b.w, b.y + b.h));
                assert!(work.hit(v.x, v.y) && v.w >= px(MIN_NOTE_WIDTH) && v.h >= px(MIN_NOTE_HEIGHT));
                for size in [v.w, v.h] {
                    assert_eq!(px((size as f32 / k).round() as i32), size);
                }
            }
            d.edge = HTBOTTOMRIGHT;
            let small = d.bounds(work, k, -5000, -5000);
            assert_eq!(small, rect(b.x, b.y, px(MIN_NOTE_WIDTH), px(MIN_NOTE_HEIGHT)));
            let large = d.bounds(work, k, 9999, 9999);
            assert!(work.hit(large.x + large.w - 1, large.y + large.h - 1));
            assert!(large.x + large.w >= work.x + work.w - 2 && large.y + large.h >= work.y + work.h - 2);
        }
    }

    #[test]
    fn center_and_fit_work_area_at_each_scale() {
        for work in
            [rect(0, 0, 1920, 1040), rect(-1680, -423, 1640, 988), rect(2080, 48, 900, 1432), rect(20, 20, 360, 250)]
        {
            for dpi in [1., 1.25, 1.5, 2., 3.] {
                let k = QuickNote::scale(work, dpi);
                let w = (412. * k).round() as i32;
                let h = (280. * k).round() as i32;
                let view = note_bounds(work, w, h, None);
                assert_eq!(view.x, work.x + (work.w - w) / 2);
                assert_eq!(view.y, work.y + (work.h - h) / 2);
                assert_eq!(note_bounds(work, w, h, Some([view.x, view.y])), view);
                for point in [[i32::MIN, i32::MIN], [i32::MAX, i32::MAX], [work.x - 15, work.y + work.h - 4]] {
                    let b = note_bounds(work, w, h, Some(point));
                    assert!(work.hit(b.x, b.y) && work.hit(b.x + b.w - 1, b.y + b.h - 1));
                }
            }
        }
    }
}

#[cfg(test)]
mod rich_tests {
    use super::*;
    #[test]
    fn money_checked_and_excludes_todos() {
        assert_eq!(money_total("饮品 ￥15.90 × 2\n[ ] 买牛奶\n# 记账\n车费 7.7\n退还 -5.20").unwrap(), "34.30");
        assert_eq!(money_total("0.10\n0.20").unwrap(), "0.30");
        assert!(money_total("价款 5.569").is_err());
        assert!(money_total("未知 2x4").is_err());
        assert!(money_total("9223372036854775800 * 100").is_err())
    }
}

pub(super) fn verify_rich(app: &mut App, root: &Path) -> io::Result<()> {
    use crate::verify::assert_ok;
    let img = root.join("蓝色示例.png");
    let mut c = Canvas::new(320, 170)?;
    c.clear(0xff5b83b4);
    c.text("SPRING", rect(20, 45, 280, 70), 28, WHITE, true, true);
    app.quick_note(None, 0)?;
    let q = app.composer.as_mut().unwrap();
    tools::set_text(q.edit, "# 周末采购\n咖啡 12.50 × 3\n- [ ] 带上帆布袋");
    q.add_attachments(vec![img.to_string_lossy().to_string()])?;
    q.add_picture(&c)?;
    q.draft.category = "本地样例".into();
    q.resize_text(&app.s);
    q.draw(&app.s)?;
    q.preview(&app.s)?;
    q.frame.as_ref().unwrap().save(&root.join("随手记图文.png"))?;
    assert_ok(!root.join("NoteImages").exists(), "保存前生成了图片副本")?;
    app.fold_note(true, false);
    assert_ok(app.unsaved_notes(), "有附件的未完成草稿丢失")?;
    app.quick_note(None, 0)?;
    app.commit_note(true)?;
    let s = records::load(root)?;
    let note = &s.texts[0];
    assert_ok(
        note.category == "本地样例"
            && note.attachments.len() == 2
            && note.attachments.iter().all(|p| Path::new(p).exists()),
        "附件或便签分组未写回",
    )?;
    let id = note.id.clone();
    app.quick_note(Some(id.clone()), 0)?;
    assert_ok(app.composer.as_ref().unwrap().cover_pic.is_some(), "重新打开未加载封面")?;
    app.fold_note(false, false);
    app.s.rack_mut().smart_lane = 5;
    app.open(Page::Rack)?;
    app.slide = None;
    app.timer(PULSE, 0);
    app.paint()?;
    crate::verify::settle_thumbs(app)?;
    assert_ok(app.ui.lane.contains(&Item::Note(id)), "智能挂杆丢失最近便签")?;
    app.frame.as_ref().unwrap().save(&root.join("智能挂杆.png"))?;
    let original = app.s.rack().rods[0].items.clone();
    app.s.rack_mut().workspace.search = "样例".into();
    app.s.searches.push(model::SavedSearch {
        name: "样例".into(),
        query: "咖啡".into(),
        kind: 0,
        days: 0,
        stars: false,
        file_date: false,
    });
    app.restore_workspace(0)?;
    assert_ok(
        app.ui.query == "咖啡" && app.ui.page == Page::Search && app.s.rack().rods[0].items == original,
        "工作区恢复未还原筛选或改写了手动挂件",
    )?;
    app.close();
    Ok(())
}
