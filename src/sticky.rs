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
                } else {
                    match popup(
                        self.h,
                        &[
                            (1, "5 分钟后", false),
                            (2, "30 分钟后", false),
                            (3, "1 小时后", false),
                            (4, "指定日期与时间…", false),
                            (5, "取消提醒", false),
                        ],
                    ) {
                        n @ 1..=3 => view.alarm = now() + [5, 30, 60][n as usize - 1] * 60_000,
                        4 => {
                            let at = now() + 3600000;
                            let s = local_time(at);
                            let value = format!("{} {:02}:{:02}", date(at), s.wHour, s.wMinute);
                            let Some(text) = input("提醒时间 · 本机时间 yyyy-MM-dd HH:mm", &value, false)
                            else {
                                return Ok(());
                            };
                            let time = tools::convert::date_ms(text.trim(), true)?;
                            if time <= now() as i64 {
                                return Err(io::Error::other("请设置未来的时间"));
                            }
                            view.alarm = time as u64
                        }
                        5 => view.alarm = 0,
                        _ => return Ok(()),
                    }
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
        self.s.texts.iter_mut().find(|n| n.id == dst).unwrap().content = text;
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
