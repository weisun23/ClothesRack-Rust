//! 工具标签、临时窗口与可选的文字会话恢复。只记文本输入，不从恢复文件打开本地路径。
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Session {
    tabs: Vec<(usize, usize, [String; 3])>,
    current: Option<usize>,
    documents: Vec<(usize, [String; 3])>,
    doc: usize,
}
const SESSION: &str = "tool-session.json";
pub(super) fn eligible(id: usize) -> bool {
    id < CARDS.len() && !shortcut(id) && !from_file(id) && !matches!(id, 12 | 55 | 56 | 91 | 114 | 119..=121)
}
fn accept(id: usize, mode: usize, fields: &[String; 3]) -> bool {
    eligible(id)
        && mode < modes(id).len().max(1)
        && fields[2].len() <= 65536
        && fields.iter().all(|v| v.len() <= 1_000_000 && !v.contains('\0'))
}
impl Toolbox {
    pub(super) fn restore_session(&mut self, root: &Path) -> io::Result<()> {
        let path = root.join(SESSION);
        if !path.try_exists()? {
            return Ok(());
        }
        let path = records::legacy_file(root, SESSION)?;
        if fs::metadata(&path)?.len() > 12 * 1024 * 1024 {
            return Err(io::Error::other("工具恢复文件过大"));
        }
        let saved: Session = serde_json::from_slice(&fs::read(path)?)?;
        if saved.tabs.len() > CARDS.len()
            || saved.documents.len() > 6
            || !saved.tabs.iter().all(|(id, m, f)| accept(*id, *m, f))
            || !saved.documents.iter().all(|(m, f)| accept(18, *m, f))
        {
            return Err(io::Error::other("工具恢复格式有误，已跳过"));
        }
        for (id, mode, fields) in saved.tabs {
            if !self.tabs.contains(&id) {
                self.tabs.push(id);
                self.drafts.insert(id, Draft { mode, fields, dirty: true, ..Default::default() });
            }
        }
        if self.tabs.contains(&18) && !saved.documents.is_empty() && saved.doc < saved.documents.len() {
            self.docs = saved
                .documents
                .into_iter()
                .map(|(mode, fields)| Draft { mode, fields, dirty: true, ..Default::default() })
                .collect();
            self.doc = saved.doc;
            self.docs[self.doc] = Draft::default();
        }
        if let Some(id) = saved.current.filter(|v| self.tabs.contains(v)) {
            self.select(Some(id));
        }
        self.render()
    }
    pub(super) fn tab_bar(&mut self, c: &mut Canvas, id: usize, x: i32, available: i32) {
        if self.tabs.len() < 2 {
            c.text(CARDS[id].3, rect(x + 1, 62, available, 26), 13, MUTED, false, false);
            return;
        }
        let pitch = if lang::english() { 155 } else { 114 };
        let cap = ((available - 38) / pitch).clamp(2, 8) as usize;
        let active = self.tabs.iter().position(|&v| v == id).unwrap_or_default();
        let start = active.saturating_sub(cap - 1);
        let width = (available - 36) / cap as i32;
        for (j, &i) in self.tabs.iter().skip(start).take(cap).enumerate() {
            let r = rect(x + j as i32 * width, 59, width - 5, 30);
            let act = Action::Tab(i);
            c.rounded(
                r,
                7,
                if i == id {
                    PALE
                } else if self.hot == act {
                    HAIR
                } else {
                    WHITE
                },
            );
            if let Some(color) = self.background_color(i) {
                c.rounded(rect(r.x + r.w - 12, r.y + 5, 8, 8), 4, color)
            }
            c.text(
                CARDS[i].2,
                rect(r.x + 8, r.y, r.w - if i == id { 34 } else { 14 }, 30),
                12,
                if id == i { BLUE } else { INK },
                i == id,
                false,
            );
            self.hits.push((r, act));
            if id == i {
                let b = rect(r.x + r.w - 25, 61, 24, 26);
                c.text("×", b, 15, MUTED, false, true);
                self.hits.push((b, Action::CloseTab));
            }
        }
        self.link(c, rect(x + available - 34, 58, 31, 31), "⌄", Action::Tabs);
    }
    pub(super) fn session_menu(&mut self, action: Action) -> io::Result<()> {
        let Some(id) = self.selected else { return Ok(()) };
        match action {
            Action::Tabs => {
                let menu = self.tabs.iter().map(|i| (*i as u32 + 1, CARDS[*i].2, id == *i)).collect::<Vec<_>>();
                let key = popup(self.h, &menu);
                if key != 0 {
                    self.select(Some(key as usize - 1));
                }
            }
            Action::Tab(i) => self.select(Some(i)),
            Action::CloseTab => {
                if id == 128 {
                    if self.lan.active() && !confirm("关闭工具并停止局域网传输？") {
                        return Ok(());
                    }
                    self.lan = Default::default();
                    self.timer(lan::TIMER, 0);
                }
                let active = self.job.as_ref().is_some_and(|j| j.tag == self.tag);
                if (active || self.draft.dirty || id == 18 && self.docs.iter().any(|v| v.dirty))
                    && !confirm(if active {
                        "关闭此标签并停止该任务吗？"
                    } else {
                        "关闭此工具标签并放弃其中未保存的输入吗？"
                    })
                {
                    return Ok(());
                }
                if active {
                    self.cancel();
                }
                self.tabs.retain(|t| *t != id);
                self.select(self.tabs.last().copied());
                self.drafts.remove(&id);
                if id == 18 {
                    self.docs = vec![Draft::default()];
                    self.doc = 0
                }
            }
            Action::History => {
                if self.calculations.is_empty() {
                    self.info("还没有计算记录", false);
                } else {
                    let labels: Vec<_> =
                        self.calculations.iter().map(|v| v.chars().take(114).collect::<String>()).collect();
                    let mut menu =
                        labels.iter().enumerate().map(|(i, l)| (i as u32 + 1, l.as_str(), false)).collect::<Vec<_>>();
                    menu.push((0, "", false));
                    menu.push((100, "清除本次记录", false));
                    match popup(self.h, &menu) {
                        100 => self.calculations.clear(),
                        n if n > 0 => {
                            if let Some((_, v)) = self.calculations[n as usize - 1].rsplit_once("  =  ") {
                                self.replace_source(v.to_owned())
                            }
                        }
                        _ => {}
                    }
                }
            }
            Action::ToggleTodo => {
                let mut pos = 0u32;
                unsafe {
                    SendMessageW(self.edit[SOURCE], 0xb0, (&mut pos as *mut u32) as usize, 0);
                }
                let mut total = 0;
                let mut lines = self.draft.fields[0].split('\n').map(str::to_owned).collect::<Vec<_>>();
                for line in &mut lines {
                    let end = total + line.encode_utf16().count() as u32;
                    if pos <= end {
                        *line = toggle_todo(line);
                        break;
                    }
                    total = end + 2;
                }
                self.replace_source(lines.join("\n"));
                unsafe {
                    SetFocus(self.edit[SOURCE]);
                    SendMessageW(self.edit[SOURCE], EM_SEL, total as usize, total as isize);
                }
            }
            _ => {}
        }
        self.render()
    }
}
pub(crate) fn toggle_todo(line: &str) -> String {
    let trimmed = line.trim_start();
    let body = trimmed.strip_prefix("- ").unwrap_or(trimmed);
    let checked = body.starts_with("[x]") || body.starts_with("[X]") || body.starts_with('☑');
    let plain = ["[x]", "[X]", "[ ]", "☑", "☐"].iter().find_map(|tag| body.strip_prefix(tag)).unwrap_or(body);
    format!("{} {}", if checked { "[ ]" } else { "[x]" }, plain.trim_start())
}
impl App {
    pub(crate) fn clear_session(&self) -> io::Result<()> {
        let file = self.root.join(SESSION);
        if file.try_exists()? {
            fs::remove_file(records::legacy_file(&self.root, SESSION)?)?
        }
        Ok(())
    }
    /// 同时校验当前页和未激活的文档。任何一份无法恢复时都保留原窗口和上一次有效的副本。
    pub(crate) fn persist_tools(&mut self) -> io::Result<()> {
        let Some(t) = self.toolbox.as_ref().filter(|t| !t.separate) else { return Ok(()) };
        // 主窗口状态独立于输入恢复。工具箱关闭和托盘退出共用这里，拖动时不写盘。
        let p = window_placement(t.h)?;
        let r = p.rcNormalPosition;
        let bounds = [r.left, r.top, r.right, r.bottom];
        let maximized = unsafe {
            if IsIconic(t.h) != 0 {
                GetWindowLongPtrW(t.h, GWLP_USERDATA) != 0
            } else {
                IsZoomed(t.h) != 0
            }
        };
        if self.s.tool_window != Some((bounds, maximized))
            && (self.s.tool_window.is_some() || maximized || bounds != t.initial_bounds)
        {
            let prior = self.s.tool_window.replace((bounds, maximized));
            if let Err(e) = records::save(&self.root, &self.s) {
                self.s.tool_window = prior;
                return Err(e);
            }
            self.recent_changed = false;
            records::log(&self.root, &format!("工具箱窗口状态已保存 最大化={maximized}"));
        }
        if !self.s.tool_recovery {
            return Ok(());
        }
        let mut saved = Session { tabs: vec![], current: t.selected, documents: vec![], doc: t.doc };
        let warning =
            local("超出恢复范围，请先另存或缩短内容", "is too large to restore. Save a copy or shorten the input.");
        for &id in t.tabs.iter().filter(|&&id| eligible(id)) {
            let draft = if t.selected == Some(id) { Some(&t.draft) } else { t.drafts.get(&id) };
            if let Some(d) = draft {
                if !accept(id, d.mode, &d.fields) {
                    return Err(io::Error::other(format!("{} {warning}", lang::label(CARDS[id].2))));
                }
                saved.tabs.push((id, d.mode, d.fields.clone()));
            }
        }
        if saved.tabs.is_empty() {
            return self.clear_session();
        }
        if t.tabs.contains(&18) {
            for (index, d) in t.docs.iter().enumerate() {
                if !accept(18, d.mode, &d.fields) {
                    return Err(io::Error::other(format!("JSON {} {} {warning}", local("文档", "Doc"), index + 1)));
                }
                saved.documents.push((d.mode, d.fields.clone()));
            }
        }
        let bytes = serde_json::to_vec(&saved)?;
        if bytes.len() > 12 * 1024 * 1024 {
            return Err(io::Error::other(local(
                "工具输入总量超过 12 MiB，请先另存或关闭不需要的标签",
                "Inputs exceed 12 MiB. Save a copy or close unused tabs.",
            )));
        }
        save_bytes(&self.root.join(SESSION), &bytes)
    }
    pub(super) fn restore_tools(&mut self) -> io::Result<()> {
        if self.s.tool_recovery {
            if let Some(t) = &mut self.toolbox {
                if let Err(e) = t.restore_session(&self.root) {
                    records::log(&self.root, &format!("跳过工具恢复 类型={:?}", e.kind()));
                    self.flash("无法恢复上次工具输入，请检查恢复文件");
                }
            }
        }
        Ok(())
    }
    pub(super) fn pop_out(&mut self, action: Action) -> io::Result<()> {
        if self.detached.len() >= 6 {
            return Err(io::Error::other("最多同时保留 6 个独立工具窗口"));
        }
        let Some(t) = self.toolbox.as_ref() else { return Ok(()) };
        let Some(id) = t.selected else { return Ok(()) };
        if matches!(id, 55 | 56 | 114) && t.clocks[if id == 114 { 2 } else { id - 55 }].start.is_some() {
            return Err(io::Error::other("请先暂停正在运行的计时"));
        }
        if id == 128 && t.lan.active() {
            return Err(io::Error::other("连接只保留在当前窗口，请先结束传输"));
        }
        let mut win = Toolbox::new(self.ico, &self.s, true)?;
        // 对比译文只进临时独立窗口，既保留原有对比稿，也不把翻译内容写入会话恢复文件。
        let (id, draft) = if id == 121 && action == Action::Translate(9) {
            let fields = [t.draft.translation.previous.clone(), t.draft.result.clone(), String::new()];
            (41, Draft { fields, ..Default::default() })
        } else {
            let draft = Draft {
                fields: t.draft.fields.clone(),
                mode: t.draft.mode,
                dirty: t.draft.dirty,
                selection: t.draft.selection.clone(),
                sheet: t.draft.sheet.clone(),
                translation: t.draft.translation.clone(),
                result: if matches!(id, 3 | 121) { t.draft.result.clone() } else { String::new() },
                ..Default::default()
            };
            (id, draft)
        };
        win.drafts.insert(id, draft);
        win.clipboard_seq = t.clipboard_seq;
        win.collapsed = true;
        win.select(Some(id));
        if id == 128 {
            win.lan_files(t.lan.pending_files())?;
        }
        win.render()?;
        win.focus(SOURCE);
        unsafe {
            SetWindowTextW(win.h, wide(&format!("{} · {}", lang::label(CARDS[id].2), lang::label("工具箱"))).as_ptr());
        }
        self.detached.push(win);
        records::log(&self.root, &format!("新开独立窗口 工具={id}"));
        Ok(())
    }
    /// 各原生窗口维护各自的编辑控件与工作线程。仅在分派本条消息时交换活动窗口。
    pub(crate) fn detached_event(&mut self, m: &MSG) -> io::Result<bool> {
        let Some(i) = self.detached.iter().position(|w| w.owns(m.hwnd)) else { return Ok(false) };
        let detached = self.detached.remove(i);
        let primary = self.toolbox.replace(detached);
        let result = self.tool_event(m);
        let finished = std::mem::replace(&mut self.toolbox, primary);
        if let Some(window) = finished {
            self.detached.insert(i, window)
        }
        result
    }
    pub(super) fn order_favorite(&mut self, id: usize) -> io::Result<()> {
        let Some(t) = self.toolbox.as_ref() else { return Ok(()) };
        let prior = t.favorites.iter().position(|v| *v == id);
        let mut options = vec![(4, if prior.is_some() { "取消收藏" } else { "收藏工具" }, false)];
        if prior.is_some() {
            options.extend([(1, "移到最前", false), (2, "上移", false), (3, "下移", false)])
        }
        if id != 88 {
            options.push((5, "绑定到键位…", false))
        }
        if DOCK_TOOLS.contains(&id) {
            options.push((6, "固定为本场景工具挂件", self.s.rack().tool_dock.contains(&id)))
        }
        let k = popup(t.h, &options);
        if k == 5 {
            return self.binding_target(launcher::Binding::Tool(id));
        }
        if k == 6 {
            let dock = &mut self.s.rack_mut().tool_dock;
            if dock.contains(&id) {
                dock.retain(|v| *v != id)
            } else if dock.len() < 5 {
                dock.push(id)
            } else {
                return Err(io::Error::other("每个场景最多固定五个工具"));
            }
            return self.change();
        }
        let Some(i) = prior else { return if k == 4 { self.tools_action(Action::Star(id)) } else { Ok(()) } };
        if k == 4 {
            return self.tools_action(Action::Star(id));
        }
        let j = match k {
            1 => 0,
            2 => i.saturating_sub(1),
            3 => (i + 1).min(t.favorites.len() - 1),
            _ => return Ok(()),
        };
        if i != j {
            let v = self.s.favorite_tools.remove(i);
            self.s.favorite_tools.insert(j, v);
            if let Err(e) = records::save(&self.root, &self.s) {
                self.s.favorite_tools = t.favorites.clone();
                return Err(e);
            }
            self.paint()?;
        }
        Ok(())
    }
}
