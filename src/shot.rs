//! 短时截图操作卡。只保留缩略图和路径，建议仅在用户启用时在本机计算。
use super::*;
pub(super) const ACTIONS: [(Act, &str); 12] = [
    (Act::Copy, "复制"),
    (Act::Pin, "贴图"),
    (Act::Edit, "编辑"),
    (Act::Ocr, "提字"),
    (Act::Qr, "扫码"),
    (Act::Save, "另存"),
    (Act::Table, "转表格"),
    (Act::Translate, "翻译"),
    (Act::Review, "脱敏"),
    (Act::Annotate, "写附注"),
    (Act::Flag, "标记"),
    (Act::Alarm, "提醒"),
];
const PREVIEW: Act = Act::Tool(199);
pub(super) struct Card {
    pub hwnd: HWND,
    pub(super) path: String,
    thumb: Canvas,
    size: (i32, i32),
    pub hits: desk::Hits,
    hot: Act,
    selected: Option<(Act, i32, i32)>,
    work: Area,
    ratio: f32,
    suggestion: Option<u8>,
    expanded: bool,
}
impl Card {
    pub(super) fn new(h: HWND, path: &str, img: &Canvas, work: Area, ratio: f32) -> io::Result<Self> {
        let thumb = Canvas::thumbnail(img.pixels(), img.w as usize, img.area(), rect(0, 0, 780, 330))?;
        Ok(Self {
            hwnd: h,
            path: path.into(),
            thumb,
            size: (img.w, img.h),
            hits: vec![],
            hot: Act::None,
            selected: None,
            work,
            ratio,
            suggestion: None,
            expanded: false,
        })
    }
    pub(super) fn draw(&mut self, s: &State, sample: Option<&Path>) -> io::Result<()> {
        let k = self.ratio;
        let height = if self.expanded { 312 } else { 202 };
        let mut c = Canvas::new((308. * k) as i32, (height as f32 * k) as i32)?;
        c.dark = dark_mode(s.appearance);
        c.style(s.panel_ink(s.theme), s.font_scale);
        c.clear(0);
        c.scale(k);
        c.card(rect(7, 7, 294, height - 14));
        self.hits.clear();
        let head = if self.hot == PREVIEW {
            "点击查看 · 拖到应用".to_owned()
        } else if self.hot == Act::More {
            "更多操作".into()
        } else if self.hot == Act::SendTool {
            "发送到工具箱".into()
        } else if let Some((_, name)) = ACTIONS.iter().find(|(a, _)| *a == self.hot) {
            name.to_string()
        } else {
            format!("已复制  {} × {}", self.size.0, self.size.1)
        };
        let shift = height - 202;
        if self.expanded {
            let mut index = 0;
            for (i, (a, name)) in ACTIONS.into_iter().enumerate() {
                if s.shot_actions.contains(&(i as u8)) {
                    continue;
                }
                desk::button(
                    &mut c,
                    &mut self.hits,
                    a,
                    rect(17 + index % 3 * 93, 14 + index / 3 * 34, 87, 29),
                    name,
                    false,
                    self.hot,
                );
                index += 1;
            }
        }
        c.rounded(rect(20, 20 + shift, 7, 7), 3, if s.linked() { MATERIALS[s.theme].ink } else { 0xff139166 });
        if s.linked() && s.theme >= model::SPRING {
            c.rounded(rect(18, 40 + shift, 42, 3), 1, MATERIALS[s.theme].cord);
            c.rounded(rect(64, 40 + shift, 11, 3), 1, MATERIALS[s.theme].trim);
        }
        c.text(&head, rect(35, 10 + shift, 184, 27), 12, INK, true, false);
        editor::icon_button(&mut c, &mut self.hits, rect(264, 9 + shift, 28, 28), Act::Close, self.hot, false, true);
        c.rounded(rect(17, 41 + shift, 274, 103), 8, paint::PALE);
        c.blit(&self.thumb, rect(21, 44 + shift, 266, 97).fit(self.thumb.w, self.thumb.h));
        self.hits.push((rect(17, 41 + shift, 274, 103), PREVIEW));
        if let Some(id) = self.suggestion {
            let (a, label) = ACTIONS[id as usize];
            desk::button(&mut c, &mut self.hits, a, rect(202, 108 + shift, 83, 29), label, true, self.hot);
        }
        for (i, id) in s.shot_actions.iter().enumerate() {
            let a = ACTIONS[*id as usize].0;
            let slot = rect(20 + i as i32 * 52, 151 + shift, 43, 34);
            let icon = if a == Act::Copy { Act::Tool(11) } else { a };
            editor::icon_button(
                &mut c,
                &mut self.hits,
                slot,
                icon,
                if self.hot == a { icon } else { Act::None },
                a == Act::Pin,
                true,
            );
            self.hits.last_mut().unwrap().1 = a;
        }
        c.fill(rect(175, 158 + shift, 1, 20), paint::HAIR);
        desk::button(&mut c, &mut self.hits, Act::SendTool, rect(188, 151 + shift, 58, 34), "工具", false, self.hot);
        editor::icon_button(
            &mut c,
            &mut self.hits,
            rect(251, 151 + shift, 39, 34),
            Act::More,
            self.hot,
            self.expanded,
            true,
        );
        if let Some(path) = sample {
            c.save(path)?
        }
        c.present(self.hwnd, self.work.x + self.work.w - c.w - 10, self.work.y + self.work.h - c.h - 10, 255)
    }
}

impl App {
    pub(super) fn card_settings(&mut self) -> io::Result<()> {
        let names = self
            .s
            .shot_actions
            .iter()
            .enumerate()
            .map(|(n, i)| format!("第 {} 个按钮   ·   {}", n + 1, ACTIONS[*i as usize].1))
            .collect::<Vec<_>>();
        let mut opts = names.iter().enumerate().map(|(i, s)| (i as u32 + 1, s.as_str(), false)).collect::<Vec<_>>();
        opts.extend([
            (0, "", false),
            (4, "本机识别并推荐提字、扫码或表格", self.s.suggest_shot),
            (5, "恢复默认操作", false),
        ]);
        let key = popup(self.h, &opts);
        match key {
            1..=3 => {
                let idx = key as usize - 1;
                let list = ACTIONS
                    .iter()
                    .enumerate()
                    .map(|(i, (_, s))| (i as u32 + 1, *s, i == self.s.shot_actions[idx] as usize))
                    .collect::<Vec<_>>();
                let Some(next) = popup(self.h, &list).checked_sub(1) else { return Ok(()) };
                if let Some(other) = self.s.shot_actions.iter().position(|n| *n == next as u8) {
                    self.s.shot_actions.swap(idx, other)
                } else {
                    self.s.shot_actions[idx] = next as u8
                }
            }
            4 => self.s.suggest_shot = !self.s.suggest_shot,
            5 => {
                self.s.shot_actions = [1, 2, 3];
                self.s.suggest_shot = false
            }
            _ => return Ok(()),
        }
        records::log(&self.root, &format!("修改截图操作卡 本机建议={}", self.s.suggest_shot));
        self.dismiss_shot();
        self.change()
    }
    pub(super) fn start_suggestion(&mut self, img: &Canvas) -> io::Result<()> {
        if !self.s.suggest_shot || self.shot_scan.is_some() {
            return Ok(());
        }
        let Some(card) = &self.shot else { return Ok(()) };
        let path = card.path.clone();
        let pic =
            Canvas::thumbnail(img.pixels(), img.w as usize, img.area(), rect(0, 0, img.w.min(1520), img.h.min(1520)))?;
        let qr = pic.qr_pixels();
        let (w, h) = (pic.w, pic.h);
        let pixels = pic.pixels().to_vec();
        self.shot_scan = Some(std::thread::Builder::new().name("shot-suggestion".into()).spawn(move || {
            let choice = if !paint::read_qr(qr).is_empty() {
                Some(4)
            } else if let Ok(scan) = records::recognize_selection(pixels, w, h, true) {
                if scan.text.lines().filter(|l| l.contains('\t')).count() >= 2 {
                    Some(6)
                } else if scan.text.trim().chars().count() > 2 {
                    Some(3)
                } else {
                    None
                }
            } else {
                None
            };
            (path, choice)
        })?);
        self.timer(SHOT_SCAN, 140);
        Ok(())
    }
    pub(super) fn poll_suggestion(&mut self) -> io::Result<()> {
        if self.shot_scan.as_ref().is_some_and(|j| !j.is_finished()) {
            return Ok(());
        }
        self.timer(SHOT_SCAN, 0);
        let Some(job) = self.shot_scan.take() else { return Ok(()) };
        let (path, choice) = job.join().map_err(|_| io::Error::other("截图建议线程中断"))?;
        if let Some(card) = self
            .shot
            .as_mut()
            .filter(|c| c.path == path && c.selected.is_none() && c.hot == Act::None && self.s.suggest_shot)
        {
            card.suggestion = choice;
            card.draw(&self.s, None)?;
        }
        Ok(())
    }
    pub(super) fn card_event(&mut self, m: &MSG, x: i32, y: i32) -> io::Result<bool> {
        let Some(card) = &mut self.shot else { return Ok(false) };
        let (h, k) = (card.hwnd, card.ratio);
        let a = hit(&card.hits, (x as f32 / k) as i32, (y as f32 / k) as i32);
        match m.message {
            WM_MOUSEMOVE => {
                if let Some((PREVIEW, sx, sy)) = card.selected {
                    if (x - sx).abs() + (y - sy).abs() > (7. * k) as i32 && m.wParam & 1 != 0 && self.s.drag_out {
                        let file = card.path.clone();
                        card.selected = None;
                        release_mouse();
                        let sent = transfer::drag_selection(&file, &[&file], false, false, (pos(h), Area::default()))?;
                        if sent {
                            self.dismiss_shot()
                        } else {
                            self.arm_shot()
                        }
                        return Ok(true);
                    }
                }
                if card.hot != a {
                    card.hot = a;
                    if a == Act::More {
                        card.expanded = true;
                    }
                    card.draw(&self.s, None)?;
                }
                if self.shot_until.is_some() && track_leave(h) {
                    self.shot_until = None;
                    self.timer(SHOT, 0)
                }
                return Ok(true);
            }
            windows_sys::Win32::UI::Controls::WM_MOUSELEAVE => {
                card.hot = Act::None;
                card.expanded = false;
                if card.selected.is_none() {
                    card.draw(&self.s, None)?;
                    self.arm_shot()
                }
                return Ok(true);
            }
            WM_LBUTTONDOWN => {
                card.selected = Some((a, x, y));
                unsafe {
                    SetCapture(h);
                }
                return Ok(true);
            }
            CANCEL_DRAG => {
                if unsafe { GetCapture() != h } {
                    card.selected = None
                }
                return Ok(true);
            }
            WM_RBUTTONUP => {
                self.arm_shot();
                self.card_settings()?;
                return Ok(true);
            }
            WM_LBUTTONUP | SHUT => {}
            _ => return Ok(true),
        }
        let mut action = if m.message == SHUT {
            Act::Close
        } else {
            let start = card.selected.take();
            release_mouse();
            if start.is_none_or(|(b, _, _)| b != a) || a == Act::None {
                self.arm_shot();
                return Ok(true);
            }
            a
        };
        if action == Act::More {
            let menu =
                ACTIONS.iter().enumerate().map(|(i, (_, label))| (i as u32 + 1, *label, false)).collect::<Vec<_>>();
            let Some(n) = popup(h, &menu).checked_sub(1) else {
                self.arm_shot();
                return Ok(true);
            };
            action = ACTIONS[n as usize].0
        }
        let path = card.path.clone();
        self.dismiss_shot();
        let item = Item::Image(path.clone());
        match action {
            Act::Annotate | Act::Flag | Act::Alarm => self.annotate(&item, action)?,
            Act::SendTool => self.send_items(vec![item])?,
            Act::Ocr => self.extract_text(path)?,
            Act::Translate => {
                self.direct_tool(121)?;
                if let Some(t) = &mut self.toolbox {
                    t.translate_image(Some(path), None)?
                }
            }
            Act::Review => self.load_photo(&path, files::Photo::Review)?,
            Act::Table => {
                self.direct_tool(120)?;
                if let Some(t) = &mut self.toolbox {
                    t.identify_table(vec![path], None)?
                }
            }
            Act::Qr => self.qr_file(path)?,
            Act::Copy => self.copy(&item)?,
            Act::Pin => self.pin_item(item, false)?,
            Act::Edit => self.load_photo(&path, files::Photo::Edit)?,
            Act::Save => {
                if let Some(dest) = choose(true, "png") {
                    Canvas::load(&path, 32768)?.save_copy(Path::new(&dest), Some(&path))?
                }
            }
            PREVIEW => self.read_image(item)?,
            _ => {}
        }
        Ok(true)
    }
}

/// 只把像素副本交给编码线程，不跨线程共享 GDI 对象。磁盘与 PNG 剪贴板格式复用一份压缩数据。
pub(super) struct Pending {
    pub img: Canvas,
    pub seq: u32,
    pub fingerprint: u64,
    pub external: bool,
    pub worker: std::thread::JoinHandle<io::Result<(String, Vec<u8>)>>,
}
impl App {
    pub(super) fn write_shot(&mut self, img: Canvas, fingerprint: u64) -> io::Result<()> {
        if self.pending_shot.is_some() {
            return Ok(());
        }
        let seq = unsafe { GetClipboardSequenceNumber() };
        let root = self.root.clone();
        let folder = self.s.rack().capture_folder.clone();
        let external = !folder.is_empty();
        let (w, h) = (img.w, img.h);
        let pixels = img.pixels().to_vec();
        let worker = std::thread::Builder::new().name("capture-save".into()).spawn(move || {
            let mut frame = Canvas::new(w, h)?;
            frame.data().copy_from_slice(&pixels);
            drop(pixels);
            let png = frame.png()?;
            drop(frame);
            let path = if external {
                // 选过的目录可能被替换或挂到网络盘，保存前再次核对。
                files::local_entry(Path::new(&folder))?;
                records::store_png_in(Path::new(&folder), &png)?
            } else {
                records::store_png(&root, &png)?
            };
            Ok((path, png))
        })?;
        self.pending_shot = Some(Pending { img, seq, fingerprint, worker, external });
        self.timer(SHOT_SAVED, 24);
        if let Some(ed) = &mut self.ed {
            ed.flash = "正在保存截图…".into()
        }
        if let Some((scroll, _, _)) = &mut self.long {
            scroll.status = "正在保存长图…";
            self.scroll_auto = false;
            self.timer(AUTO_SCROLL, 0);
            self.timer(SNIP, 0)
        }
        records::log(&self.root, &format!("开始后台保存截图 宽={w} 高={h}"));
        self.paint()
    }
    pub(super) fn finish_shot(&mut self) -> io::Result<()> {
        if self.pending_shot.as_ref().is_some_and(|p| !p.worker.is_finished()) {
            return Ok(());
        }
        self.timer(SHOT_SAVED, 0);
        let Some(p) = self.pending_shot.take() else { return Ok(()) };
        let result =
            p.worker.join().map_err(|_| io::Error::other("截图保存线程中断")).and_then(|v| v).and_then(
                |(file, png)| self.register_image(p.fingerprint, file, p.external, Some((p.img, png, p.seq))),
            );
        if let Err(e) = result {
            if let Some(ed) = &mut self.ed {
                ed.flash = "保存失败，已保留选区，可另存或重试".into()
            }
            if let Some((scroll, _, _)) = &mut self.long {
                scroll.status = "保存失败，可按 F8 重试";
                self.timer(SNIP, 175)
            }
            self.paint()?;
            return Err(e);
        }
        Ok(())
    }
}
