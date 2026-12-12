//! 固定贴图有独立的原生窗口，移动时只改位置，缩放或换图时重绘。
use crate::{
    desk::{button, hit, Act, Hits},
    native::*,
    paint::*,
};
use std::{fs, io, path::Path};

pub struct Pin {
    pub hwnd: HWND,
    pub img: Canvas,
    pub label: Option<String>,
    pub scale: f32,
    pub alpha: u8,
    pub through: bool,
    pub preview: bool,
    pub item: Option<crate::model::Item>,
    pub drag: Option<(i32, i32)>,
    pub hits: Hits,
    pub mini: bool,
    pub group: usize,
    pub scene: u64,
    pub snapshot: Option<u64>,
    pub gif: Option<Gif>,
}
impl Drop for Pin {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }
}
impl Pin {
    pub fn new(img: Canvas, label: Option<String>, preview: bool, percent: i32, group: usize) -> io::Result<Self> {
        let hwnd = window("晾衣架 · 贴图", if preview { WS_EX_NOACTIVATE } else { 0 })?;
        let (work, _) = monitor(true);
        let frac = if preview { percent as f32 / 100. } else { 0.66 };
        let scale = (work.w as f32 * frac / img.w as f32).min((work.h - 60) as f32 * frac / img.h as f32).min(1.);
        let mut pin = Self {
            hwnd,
            img,
            label,
            scale,
            alpha: 255,
            through: false,
            preview,
            item: None,
            drag: None,
            hits: vec![],
            mini: false,
            group,
            scene: 0,
            snapshot: None,
            gif: None,
        };
        pin.draw(true)?;
        show(hwnd, false);
        Ok(pin)
    }
    pub fn draw(&mut self, center: bool) -> io::Result<()> {
        let old = pos(self.hwnd);
        let (work, dpi) = if center { monitor(true) } else { screen(old.x + old.w / 2, old.y + old.h / 2, true) };
        let z = if self.mini { 160. / self.img.w.max(self.img.h) as f32 } else { self.scale };
        let iw = (self.img.w as f32 * z).round().max(1.) as i32;
        let ih = (self.img.h as f32 * z).round().max(1.) as i32;
        let bar = if self.mini { 0 } else { (43. * dpi) as i32 };
        let w = (iw + 20).max(if self.mini { 64 } else { (335. * dpi) as i32 });
        let h = ih + 20 + bar;
        let mut c = Canvas::new(w, h)?;
        c.clear(0);
        c.card(rect(7, 7, w - 14, h - 14));
        c.blit(&self.img, rect((w - iw) / 2, 10, iw, ih));
        self.hits.clear();
        if !self.mini {
            c.scale(dpi);
            let width = (w as f32 / dpi) as i32;
            let y = ((h - bar) as f32 / dpi) as i32 - 4;
            let mut b = |a, r, t, sel| button(&mut c, &mut self.hits, a, r, t, sel, Act::None);
            b(Act::Lock, rect(12, y, 68, 31), if self.preview { "固定" } else { "缩略" }, self.preview);
            b(Act::Copy, rect(86, y, 52, 31), "复制", false);
            b(Act::Edit, rect(144, y, 52, 31), "标注", false);
            b(Act::Save, rect(202, y, 52, 31), "另存", false);
            b(Act::Close, rect(width - 46, y, 36, 31), "×", false);
            if width >= 430 {
                c.text(
                    &format!("{}%", (self.scale * 100.).round()),
                    rect(261, y, width - 312, 31),
                    13,
                    MUTED,
                    false,
                    true,
                );
            }
        }
        let (x, y) = if center {
            (work.x + (work.w - w) / 2, work.y + (work.h - h) / 2)
        } else {
            (old.x + (old.w - w) / 2, old.y + (old.h - h) / 2)
        };
        for (r, _) in &mut self.hits {
            *r = rect(
                (r.x as f32 * dpi) as i32,
                (r.y as f32 * dpi) as i32,
                (r.w as f32 * dpi) as i32,
                (r.h as f32 * dpi) as i32,
            )
        }
        c.present(self.hwnd, x, y, self.alpha)
    }
    pub fn fixed(&mut self) {
        self.preview = false;
        unsafe {
            let ex = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE) as u32;
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, (ex & !WS_EX_NOACTIVATE) as isize);
            SetForegroundWindow(self.hwnd);
        }
    }
    pub fn pass(&mut self, b: bool) {
        unsafe {
            let ex = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE) as u32;
            SetWindowLongPtrW(
                self.hwnd,
                GWL_EXSTYLE,
                if b { ex | WS_EX_TRANSPARENT } else { ex & !WS_EX_TRANSPARENT } as isize,
            );
            self.through = b;
        }
    }
    pub fn action(&mut self, m: &MSG, x: i32, y: i32) -> Act {
        unsafe {
            let action = hit(&self.hits, x, y);
            let ctrl = GetKeyState(17) < 0;
            let shift = GetKeyState(16) < 0;
            if self.gif.is_some()
                && (m.message == WM_TIMER && m.wParam == 19
                    || m.message == WM_KEYDOWN && !ctrl && matches!(m.wParam, 71 | 188 | 190 | 107 | 109 | 187 | 189))
            {
                let gif = self.gif.as_mut().unwrap();
                KillTimer(self.hwnd, 19);
                let key = if m.message == WM_TIMER { 0 } else { m.wParam };
                match key {
                    71 => gif.paused = !gif.paused,
                    107 | 187 => gif.speed = (gif.speed * 1.25).min(4.),
                    109 | 189 => gif.speed = (gif.speed / 1.25).max(0.25),
                    _ if key != 0 || !gif.paused && IsWindowVisible(self.hwnd) != 0 => {
                        if key != 0 {
                            gif.paused = true
                        }
                        if let Ok(frame) = gif.step(key == 188) {
                            self.img = frame;
                            let _ = self.draw(false);
                        } else {
                            self.gif = None
                        }
                    }
                    _ => {}
                }
                if let Some(g) = &self.gif {
                    if !g.paused {
                        SetTimer(self.hwnd, 19, if IsWindowVisible(self.hwnd) == 0 { 750 } else { g.delay() }, None);
                    }
                }
                return Act::None;
            }
            match m.message {
                CANCEL_DRAG => {
                    if GetCapture() != self.hwnd {
                        self.drag = None
                    }
                }
                WM_LBUTTONDOWN if action == Act::None => {
                    if self.preview {
                        self.fixed();
                        let _ = self.draw(false);
                    }
                    self.drag = Some((x, y));
                    SetCapture(self.hwnd);
                }
                WM_MOUSEMOVE if self.drag.is_some() => {
                    let a = self.drag.unwrap();
                    let p = cursor();
                    move_to(self.hwnd, p.0 - a.0, p.1 - a.1);
                }
                WM_LBUTTONUP => {
                    let drag = self.drag.take();
                    ReleaseCapture();
                    if drag.is_none() {
                        return action;
                    }
                }
                WM_LBUTTONDBLCLK => {
                    self.drag = None;
                    ReleaseCapture();
                    return Act::Lock;
                }
                WM_RBUTTONUP => return Act::PinMenu,
                WM_MOUSEWHEEL => {
                    if self.preview {
                        self.fixed()
                    }
                    let up = (m.wParam >> 16) as i16 > 0;
                    if ctrl {
                        self.alpha =
                            if up { self.alpha.saturating_add(16) } else { self.alpha.saturating_sub(16).max(40) }
                    } else {
                        let max = 4096. / self.img.w.max(self.img.h) as f32;
                        self.scale = (self.scale * if up { 1.1 } else { 1. / 1.1 }).clamp(0.001, max.max(0.001));
                        self.mini = false
                    }
                    if let Err(e) = self.draw(false) {
                        error(&e.to_string())
                    }
                }
                WM_KEYDOWN => {
                    return match m.wParam {
                        27 | 46 => Act::Close,
                        67 if ctrl && shift => Act::Note,
                        67 if ctrl => Act::Copy,
                        83 if ctrl => Act::Save,
                        80 if ctrl => Act::Print,
                        86 if ctrl => Act::Pin,
                        32 => Act::Edit,
                        80 => Act::Opacity,
                        49..=52 => Act::Number(m.wParam - 49),
                        48 => {
                            self.scale = 1.;
                            self.mini = false;
                            let _ = self.draw(false);
                            Act::None
                        }
                        37..=40 => {
                            let a = pos(self.hwnd);
                            move_to(
                                self.hwnd,
                                a.x + (m.wParam == 39) as i32 - (m.wParam == 37) as i32,
                                a.y + (m.wParam == 40) as i32 - (m.wParam == 38) as i32,
                            );
                            Act::None
                        }
                        _ => Act::None,
                    }
                }
                SHUT => return Act::Close,
                _ => {}
            }
            Act::None
        }
    }
}
pub fn release_mouse() {
    unsafe {
        if !GetCapture().is_null() {
            ReleaseCapture();
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct SavedPin {
    scene: u64,
    group: usize,
    snapshot: u64,
    label: Option<String>,
    x: i32,
    y: i32,
    scale: f32,
    alpha: u8,
    mini: bool,
    visible: bool,
}
/// 位图与位置分开保存。移动只更新小型索引，成功提交新索引后才清理旧索引里撤下的图片。
pub fn persist(root: &Path, pins: &mut [Pin], group: usize) -> io::Result<()> {
    use crate::model::wide;
    use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH};
    let dir = root.join("Pins");
    fs::create_dir_all(&dir)?;
    let mut rows = vec![];
    let mut id = crate::model::now();
    for p in pins.iter_mut().filter(|p| !p.preview) {
        if p.snapshot.is_none() {
            while dir.join(format!("{id}.png")).exists() {
                id += 1
            }
            let tmp = dir.join(format!("{id}.tmp"));
            p.img.save(&tmp)?;
            fs::rename(tmp, dir.join(format!("{id}.png")))?;
            p.snapshot = Some(id);
            id += 1;
        }
        let a = pos(p.hwnd);
        rows.push(SavedPin {
            scene: p.scene,
            group: p.group,
            snapshot: p.snapshot.unwrap(),
            label: p.label.clone(),
            x: a.x,
            y: a.y,
            scale: p.scale,
            alpha: p.alpha,
            mini: p.mini,
            visible: unsafe { IsWindowVisible(p.hwnd) != 0 },
        })
    }
    let file = dir.join("pins.json");
    let tmp = dir.join("pins.tmp");
    let previous = fs::read(&file).ok().and_then(|v| serde_json::from_slice::<(usize, Vec<SavedPin>)>(&v).ok());
    fs::write(&tmp, serde_json::to_vec(&(group, &rows))?)?;
    if unsafe {
        MoveFileExW(
            wide(&tmp.to_string_lossy()).as_ptr(),
            wide(&file.to_string_lossy()).as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    if let Some((_, old)) = previous {
        for p in old {
            if !rows.iter().any(|v| v.snapshot == p.snapshot) {
                let _ = fs::remove_file(dir.join(format!("{}.png", p.snapshot)));
            }
        }
    }
    Ok(())
}
/// 显示器拔出后把找不到的贴图位置约束回工作区。穿透只在本次会话生效。
pub fn restore(root: &Path, state: &crate::model::State) -> io::Result<(usize, Vec<Pin>)> {
    let dir = root.join("Pins");
    let file = dir.join("pins.json");
    if !file.exists() {
        return Ok((0, vec![]));
    }
    let (group, rows): (usize, Vec<SavedPin>) = serde_json::from_slice(&fs::read(file)?)?;
    let mut pins = vec![];
    for row in rows.into_iter().take(32) {
        if !state.scenes.iter().any(|s| s.id == row.scene) {
            continue;
        }
        let image = dir.join(format!("{}.png", row.snapshot));
        let Ok(img) = Canvas::load(&image.to_string_lossy(), 32768) else {
            crate::records::log(root, "贴图缓存读取失败");
            continue;
        };
        let max = 4096. / img.w.max(img.h) as f32;
        let mut p = Pin::new(img, row.label, false, 80, row.group.min(2))?;
        p.scene = row.scene;
        p.snapshot = Some(row.snapshot);
        p.scale = row.scale.clamp(0.001, max);
        p.alpha = row.alpha.clamp(40, 255);
        p.mini = row.mini;
        p.draw(false)?;
        let area = screen(row.x, row.y, true).0;
        let bounds = pos(p.hwnd);
        let x = row.x.clamp(area.x, (area.x + area.w - bounds.w).max(area.x));
        let y = row.y.clamp(area.y, (area.y + area.h - bounds.h).max(area.y));
        move_to(p.hwnd, x, y);
        if !row.visible || p.group != group || p.scene != state.rack().id {
            hide(p.hwnd)
        }
        pins.push(p)
    }
    Ok((group.min(2), pins))
}
