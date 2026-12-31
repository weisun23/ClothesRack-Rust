//! 固定贴图有独立的原生窗口，移动时只改位置，缩放或换图时重绘。
use crate::{
    desk::{button, hit, Act, Hits},
    native::*,
    paint::*,
};
use std::{fs, io, path::Path};

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_preview_never_covers_the_list_or_leaves_the_monitor() {
        for work in
            [rect(0, 0, 1920, 1128), rect(-1366, 0, 1366, 720), rect(32, 48, 800, 560), rect(0, -1440, 2560, 1400)]
        {
            for dpi in [1., 1.25, 1.5, 2., 3.] {
                for saved in [None, Some([work.x, work.y]), Some([9999, 9999])] {
                    for folded in [true, false] {
                        let (a, k) = crate::panel_layout(work, dpi, saved, folded);
                        let row = rect(a.x + 80, a.y + 110, a.w - 90, (48. * k) as i32);
                        let Some(b) = side_preview(work, a, row, dpi) else {
                            assert!(work.w - a.w < 200 && work.h - a.h < 150);
                            continue;
                        };
                        assert!(work.hit(b.x, b.y) && work.hit(b.x + b.w - 1, b.y + b.h - 1));
                        assert!(a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y);
                        assert!(b.w <= work.w * 35 / 100 && b.h <= work.h * 44 / 100);
                    }
                }
            }
        }
        let work = rect(0, 0, 1680, 980);
        let row = rect(400, 235, 560, 50);
        let b = side_preview(work, rect(230, 45, 1040, 715), row, 1.25).unwrap();
        assert!(b.x >= 1270 && b.y <= 260 && b.y + b.h >= 260);
        assert!(side_preview(work, rect(620, 45, 1040, 715), row, 1.25).unwrap().x < 620);
        assert!(side_preview(work, work, row, 1.).is_none());
    }
    #[test]
    fn drag_snaps_to_nearest_overlapping_edge() {
        let work = rect(-1920, -100, 1920, 1080);
        let adjacent = rect(-1100, 10, 220, 130);
        assert_eq!(snap_position(work, rect(-1915, -93, 120, 90), std::iter::empty(), 8), (-1920, -100));
        assert_eq!(snap_position(work, rect(-876, 4, 170, 190), std::iter::once(adjacent), 8), (-880, 10));
        assert_eq!(snap_position(work, rect(-877, 600, 170, 190), std::iter::once(adjacent), 8), (-877, 600));
        assert_eq!(snap_position(work, rect(-165, 894, 170, 90), std::iter::empty(), 8), (-170, 890));
    }
}
/// 搜索结果旁的小图使用独立的尺寸上限。优先横向贴近结果，窄屏才使用上下空位，绝不移位主窗口。
pub(super) fn side_preview(work: Area, panel: Area, row: Area, dpi: f32) -> Option<Area> {
    let gap = (5. * dpi).round() as i32;
    let w = ((368. * dpi) as i32).min(work.w * 35 / 100);
    let h = ((294. * dpi) as i32).min(work.h * 44 / 100);
    let right = panel.x + panel.w + gap;
    let bottom = panel.y + panel.h + gap;
    let left_w = w.min(panel.x - work.x - gap);
    let right_w = w.min(work.x + work.w - right);
    let top_h = h.min(panel.y - work.y - gap);
    let bottom_h = h.min(work.y + work.h - bottom);
    let x = (row.x + (row.w - w) / 2).clamp(work.x, work.x + work.w - w);
    let y = (row.y + (row.h - h) / 2).clamp(work.y, work.y + work.h - h);
    let choices = [
        rect(right, y, right_w, h),
        rect(panel.x - gap - left_w, y, left_w, h),
        rect(x, bottom, w, bottom_h),
        rect(x, panel.y - gap - top_h, w, top_h),
    ];
    let mut best = None;
    let mut score = 0;
    for (index, r) in choices.into_iter().enumerate() {
        if r.w < 80 || r.h < 58 {
            continue;
        }
        // 用近似 4:3 的有效宽度比较可读空间，同等条件优先列表右侧。
        let quality = r.w.min(r.h * 4 / 3) * if index < 2 { 12 } else { 10 };
        if quality > score {
            score = quality;
            best = Some(r);
        }
    }
    best
}
pub struct Pin {
    pub hwnd: HWND,
    pub img: Canvas,
    // 第一次更改像素时才保留原图。中键仅调整视图，数字 0 可恢复本次会话的原始画面。
    original: Option<Canvas>,
    pub label: Option<String>,
    /// 附注单独画在预览边栏，不进入贴图、原图或复制像素。
    pub caption: Option<String>,
    /// 文件预览保留页码与折叠状态。视频只读取松手位置的一帧。
    pub(super) document: Option<crate::files::FilePage>,
    pub(super) seeking: Option<usize>,
    pub scale: f32,
    pub alpha: u8,
    pub through: bool,
    /// 锁定只限制窗口移动和拉伸，仍可平移放大的内容。
    pub position_locked: bool,
    pub preview: bool,
    /// 搜索页的临时预览从首次绘制就限制在该区域，避免先闪现一帧居中大图。
    pub(super) side: Option<Area>,
    pub item: Option<crate::model::Item>,
    pub drag: Option<(i32, i32)>,
    pub hits: Hits,
    pub mini: bool,
    pub group: usize,
    pub scene: u64,
    pub snapshot: Option<u64>,
    pub placement: Option<Placement>,
    pub smooth: bool,
    pub sample: Option<u32>,
    pub(super) words: Option<crate::records::Recognized>,
    pub(super) scanning: Option<std::thread::JoinHandle<io::Result<crate::records::Recognized>>>,

    pub(super) range: Option<(usize, usize)>,
    selecting: bool,
    last_double: Option<(usize, std::time::Instant)>,
    /// 原图后台就绪时按当时的指针位置重取样，避免缩略像素混色。
    pub sample_at: Option<(i32, i32)>,
    image_bounds: Area,
    viewport: Area,
    pan: (i32, i32),
    panning: Option<(i32, i32, i32, i32)>,
    pub reader: bool,
    pub tools_hidden: bool,
    pub dark: bool,
    percent: i32,
    resize: Option<(i32, i32, f32, i32, i32)>,
    pub gif: Option<Gif>,
    // 仅大图悬停保留尺寸与文件时间，固定、标注或导出前必须重新读取同一份原件。
    pub pending_size: Option<(u32, u32, std::time::SystemTime)>,
}
impl Drop for Pin {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }
}
impl Pin {
    pub fn new(
        img: Canvas,
        label: Option<String>,
        preview: bool,
        percent: i32,
        group: usize,
        side: Option<Area>,
    ) -> io::Result<Self> {
        let hwnd = window("晾衣架 · 贴图", if preview { WS_EX_NOACTIVATE } else { 0 })?;
        let (work, _) = monitor(true);
        let frac = if preview { percent as f32 / 100. } else { 0.66 };
        let scale = (work.w as f32 * frac / img.w as f32).min((work.h - 60) as f32 * frac / img.h as f32).min(1.);
        let mut pin = Self {
            hwnd,
            img,
            original: None,
            label,
            caption: None,
            document: None,
            seeking: None,
            scale,
            alpha: 255,
            through: false,
            position_locked: false,
            preview,
            side,
            item: None,
            drag: None,
            hits: vec![],
            mini: false,
            group,
            scene: 0,
            snapshot: None,
            placement: None,
            smooth: true,
            sample: None,
            words: None,
            scanning: None,
            range: None,
            selecting: false,
            last_double: None,
            sample_at: None,
            image_bounds: Area::default(),
            resize: None,
            viewport: Area::default(),
            pan: (0, 0),
            panning: None,
            reader: preview,
            tools_hidden: false,
            dark: false,
            percent,
            gif: None,
            pending_size: None,
        };
        // 临时预览由调用端在附注、工具栏与最终位置就绪后一次显示，防止先闪到屏幕中央。
        pin.draw(true)?;
        Ok(pin)
    }
    /// 隐藏组不再用定时器轮询可见性，重新显示时从当前 GIF 帧继续。
    pub fn visible(&self, visible: bool) {
        unsafe {
            if visible {
                show(self.hwnd, false);
                if let Some(g) = self.gif.as_ref().filter(|g| !g.paused) {
                    SetTimer(self.hwnd, 19, g.delay(), None);
                }
            } else {
                KillTimer(self.hwnd, 19);
                KillTimer(self.hwnd, 20);
                hide(self.hwnd)
            }
        }
    }

    /// 选字坐标始终相对原图，缩放、平移和跨屏变化只影响显示映射。
    pub(super) fn clear_words(&mut self) {
        self.words = None;
        self.scanning = None;
        self.range = None;
        self.selecting = false;
        self.last_double = None;
        unsafe {
            KillTimer(self.hwnd, 21);
        }
    }
    pub(super) fn text_active(&self) -> bool {
        self.words.is_some() || self.scanning.is_some()
    }
    pub(super) fn scan_words(&mut self) -> io::Result<()> {
        if self.text_active() {
            self.clear_words();
            return self.draw(false);
        }
        if self.gif.is_some() || self.document.is_some() || self.mini {
            return Err(io::Error::other("请在展开的静态贴图上选字"));
        }
        if self.preview {
            self.fixed()
        }
        let (w, h) = (self.img.w, self.img.h);
        let k = (4096. / w.max(h) as f32).min(1.);
        let (tw, th) = (((w as f32 * k).round() as i32).max(1), ((h as f32 * k).round() as i32).max(1));
        let pixels = if k < 1. {
            let mut scaled = Canvas::new(tw, th)?;
            scaled.blit(&self.img, scaled.area());
            scaled.pixels().to_vec()
        } else {
            self.img.pixels().to_vec()
        };
        self.scanning = Some(std::thread::Builder::new().name("pin-ocr".into()).spawn(move || {
            let mut result = crate::records::recognize_selection(pixels, tw, th, true)?;
            let scale = |n: i32, src: i32, dst: i32| ((n as i64 * dst as i64) / src as i64) as i32;
            for (b, _, _) in &mut result.words {
                *b = rect(scale(b.x, tw, w), scale(b.y, th, h), scale(b.w, tw, w), scale(b.h, th, h))
            }
            Ok(result)
        })?);
        if unsafe { SetTimer(self.hwnd, 21, 70, None) } == 0 {
            self.clear_words();
            return Err(io::Error::last_os_error());
        }
        self.draw(false)
    }
    pub(super) fn finish_words(&mut self) -> io::Result<Option<usize>> {
        if !self.scanning.as_ref().is_some_and(|t| t.is_finished()) {
            return Ok(None);
        }
        unsafe {
            KillTimer(self.hwnd, 21);
        }
        let data = self.scanning.take().unwrap().join().map_err(|_| io::Error::other("贴图提字任务异常"))?;
        match data {
            Ok(data) => {
                let n = data.words.len();
                if n > 0 {
                    self.words = Some(data)
                }
                self.draw(false)?;
                Ok(Some(n))
            }
            Err(e) => {
                self.draw(false)?;
                Err(e)
            }
        }
    }
    fn display_word(&self, r: Area) -> Area {
        let b = self.image_bounds;
        let map = |v: i32, scale: i32, total: i32| ((v as i64 * scale as i64) / total as i64) as i32;
        rect(
            b.x + map(r.x, b.w, self.img.w),
            b.y + map(r.y, b.h, self.img.h),
            map(r.w, b.w, self.img.w).max(1),
            map(r.h, b.h, self.img.h).max(1),
        )
    }
    fn word_at(&self, x: i32, y: i32, nearest: bool) -> Option<usize> {
        let data = self.words.as_ref()?;
        if !nearest && !self.viewport.hit(x, y) {
            return None;
        }
        data.words
            .iter()
            .enumerate()
            .filter_map(|(i, (b, _, _))| {
                let r = self.display_word(*b);
                let dx = (x - x.clamp(r.x, r.x + r.w)).abs();
                let dy = (y - y.clamp(r.y, r.y + r.h)).abs();
                (nearest || dx <= 2 && dy <= 2).then_some((dy * 4 + dx, i))
            })
            .min()
            .map(|v| v.1)
    }
    pub(super) fn selected_words(&self) -> Option<String> {
        let (a, b) = self.range?;
        let words = &self.words.as_ref()?.words;
        let mut text = String::new();
        let mut prev: Option<(Area, usize)> = None;
        for (r, w, line) in words.get(a.min(b)..=a.max(b))? {
            if let Some((last, n)) = prev {
                if n != *line {
                    text.push_str("\r\n")
                } else if r.x - last.x - last.w > r.h.max(8) {
                    text.push('\t')
                } else if w.is_ascii() && r.x - last.x - last.w >= r.h / 6 {
                    text.push(' ')
                }
            }
            text.push_str(w);
            prev = Some((*r, *line));
        }
        (!text.is_empty()).then_some(text)
    }
    fn draw_words(&self, c: &mut Canvas) {
        let Some(data) = &self.words else { return };
        let view = self.viewport;
        for (i, (area, _, _)) in data.words.iter().enumerate() {
            let b = self.display_word(*area);
            let x = b.x.max(view.x);
            let y = b.y.max(view.y);
            let r = rect(x, y, (b.x + b.w).min(view.x + view.w) - x, (b.y + b.h).min(view.y + view.h) - y);
            if r.w <= 0 || r.h <= 0 {
                continue;
            }
            if self.range.is_some_and(|(a, b)| (a.min(b)..=a.max(b)).contains(&i)) {
                c.fill(r, 0x66348cf4)
            } else {
                c.fill(rect(r.x, r.y + r.h - 1, r.w, 1), 0xb2328dea)
            }
        }
    }
    /// 文字以外的区域继续沿用贴图拖动。仅在双击后相同位置、系统双击时限内把第三击视为整行选择。
    pub(super) fn touch_words(&mut self, msg: u32, x: i32, y: i32) -> io::Result<bool> {
        if self.words.is_none() || self.mini || self.drag.is_some() || self.panning.is_some() || self.resize.is_some() {
            return Ok(false);
        }
        if msg == CANCEL_DRAG && unsafe { GetCapture() } != self.hwnd {
            self.selecting = false
        }
        if msg == WM_MOUSEMOVE && self.selecting {
            if let (Some((a, b)), Some(i)) = (self.range, self.word_at(x, y, true)) {
                if b != i {
                    self.range = Some((a, i));
                    self.draw(false)?
                }
            }
            return Ok(true);
        }
        if msg == WM_LBUTTONUP && self.selecting {
            self.selecting = false;
            release_mouse();
            return Ok(true);
        }
        if !matches!(msg, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_MOUSEMOVE) {
            return Ok(false);
        }
        let Some(i) = self.word_at(x, y, false) else { return Ok(false) };
        if msg == WM_MOUSEMOVE {
            unsafe {
                SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_IBEAM));
            }
            return Ok(true);
        }
        let words = &self.words.as_ref().unwrap().words;
        let triple = self
            .last_double
            .take()
            .is_some_and(|(last, t)| last == i && t.elapsed().as_millis() <= unsafe { GetDoubleClickTime() } as u128);
        if triple {
            let line = words[i].2;
            self.range = Some((
                words.iter().position(|a| a.2 == line).unwrap(),
                words.iter().rposition(|a| a.2 == line).unwrap(),
            ));
        } else {
            self.range = Some((i, i));
            if msg == WM_LBUTTONDBLCLK {
                self.last_double = Some((i, std::time::Instant::now()))
            }
        }
        self.selecting = true;
        unsafe {
            SetCapture(self.hwnd);
        }
        self.draw(false)?;
        Ok(true)
    }

    /// 用独立桌面上的真实识别框反查缩放、拖选和三击范围。
    pub(super) fn verify_words(&mut self, root: &Path) -> io::Result<()> {
        let words = &self.words.as_ref().unwrap().words;
        let i = words
            .iter()
            .position(|(_, s, _)| s.contains("2026"))
            .ok_or_else(|| io::Error::other("贴图识别示例未找到 2026"))?;
        let b = words[i].0;
        for z in [1., 0.7, 1.3] {
            self.scale = z;
            self.draw(false)?;
            let r = self.display_word(b);
            let (x, y) = (r.x + r.w / 2, r.y + r.h / 2);
            if !self.touch_words(WM_LBUTTONDOWN, x, y)? {
                return Err(io::Error::other("选字没有命中识别位置"));
            }
            self.touch_words(WM_LBUTTONUP, x, y)?;
            if !self.selected_words().is_some_and(|v| v.contains("2026")) {
                return Err(io::Error::other("选字没有命中正确文字"));
            }
        }
        let r = self.display_word(b);
        let (x, y) = (r.x + r.w / 2, r.y + r.h / 2);
        for msg in [WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_LBUTTONDOWN, WM_LBUTTONUP] {
            self.touch_words(msg, x, y)?;
        }
        let text = self.selected_words().unwrap_or_default();
        if !text.contains("2026") || text.contains("3690") || !text.contains('\t') {
            return Err(io::Error::other("三击选行范围错误"));
        }
        self.render(false, Some(&root.join("贴图直接选字.png")))?;
        let r2 = self.display_word(self.words.as_ref().unwrap().words.last().unwrap().0);
        self.touch_words(WM_LBUTTONDOWN, x, y)?;
        self.touch_words(WM_MOUSEMOVE, r2.x + 1, r2.y + 1)?;
        self.touch_words(WM_LBUTTONUP, r2.x + 1, r2.y + 1)?;
        if !self.selected_words().is_some_and(|t| t.contains("3690") && t.contains("2026")) {
            return Err(io::Error::other("跨行拖选错误"));
        }
        self.apply_image(self.img.rotate(0)?, false)?;
        if self.text_active() {
            return Err(io::Error::other("图像变化后仍保留失效识别坐标"));
        }
        Ok(())
    }
    fn actual_scale(&self) -> f32 {
        self.pending_size
            .map_or(self.scale, |(w, h, _)| self.scale * self.img.w.max(self.img.h) as f32 / w.max(h) as f32)
    }
    pub fn promote(&mut self, image: Canvas) {
        self.scale = self.actual_scale();
        self.pending_size = None;
        self.clear_words();
        self.img = image;
        self.sample = None;
    }
    pub fn retained_pixels(&self) -> usize {
        self.original.as_ref().unwrap_or(&self.img).pixels().len()
    }
    pub fn memory_pixels(&self) -> usize {
        self.img.pixels().len() + self.original.as_ref().map_or(0, |v| v.pixels().len())
    }
    /// 初始化时不额外复制像素。变换过程中仅替换当前帧，保留来源引用和最早的位图。
    pub fn apply_image(&mut self, image: Canvas, replace: bool) -> io::Result<()> {
        self.clear_words();
        let previous = std::mem::replace(&mut self.img, image);
        if replace {
            self.item = None;
            self.original = None
        } else if self.original.is_none() {
            self.original = Some(previous)
        }
        unsafe {
            KillTimer(self.hwnd, 19);
        }
        self.gif = None;
        self.snapshot = None;
        self.sample = None;
        self.pan = (0, 0);
        if replace {
            self.fit(false)
        } else {
            self.draw(false)
        }
    }
    pub fn restore_original(&mut self) -> io::Result<()> {
        self.clear_words();
        if let Some(image) = self.original.take() {
            self.img = image;
            self.snapshot = None;
            self.sample = None;
            if let Some(crate::model::Item::Image(file)) = &self.item {
                self.gif = Gif::read(file);
                if let Some(g) = &self.gif {
                    unsafe {
                        SetTimer(self.hwnd, 19, g.delay(), None);
                    }
                }
            }
        }
        self.mini = false;
        self.alpha = 255;
        self.smooth = true;
        self.pan = (0, 0);
        let a = pos(self.hwnd);
        let (work, _) = screen(a.x + a.w / 2, a.y + a.h / 2, true);
        let frac = if self.reader { self.percent as f32 / 100. } else { 0.66 };
        self.scale =
            (work.w as f32 * frac / self.img.w as f32).min((work.h - 60) as f32 * frac / self.img.h as f32).min(1.);
        self.draw(false)
    }
    /// 在同一视窗中按原始像素查看大图，保留临时预览身份。
    pub fn actual(&mut self, reset: bool) -> io::Result<()> {
        if !reset && (self.scale - 1.).abs() < 0.001 {
            return self.fit(true);
        }
        if reset {
            self.alpha = 255
        }
        self.mini = false;
        self.scale = 1.;
        self.pan = (0, 0);
        self.draw(reset)
    }
    pub fn zoom(&mut self, up: bool, opacity: bool) -> io::Result<()> {
        if opacity {
            self.alpha = if up { self.alpha.saturating_add(16) } else { self.alpha.saturating_sub(16).max(40) }
        } else {
            let max = 4096. / self.img.w.max(self.img.h) as f32;
            self.scale = (self.scale * if up { 1.1 } else { 1. / 1.1 }).clamp(0.001, max.max(0.001));
            self.mini = false
        }
        self.draw(false)
    }
    /// 按屏幕网格缩放，工具栏空间不够时收起，保留原图和纵横比。
    pub fn tile(&mut self, w: i32, h: i32, dpi: f32) -> io::Result<()> {
        self.mini = false;
        self.tools_hidden = w < (335. * dpi) as i32 + 8 || h < (100. * dpi) as i32;
        self.pan = (0, 0);
        let bar = if self.tools_hidden { 0 } else { (43. * dpi) as i32 };
        self.scale = ((w - 28) as f32 / self.img.w as f32).min((h - 28 - bar) as f32 / self.img.h as f32).min(1.);
        self.draw(false)
    }
    /// 双击小图时允许放大，手动点“适应”仍以原始像素为上限。
    pub fn fit(&mut self, enlarge: bool) -> io::Result<()> {
        let a = pos(self.hwnd);
        let (work, k) = screen(a.x + a.w / 2, a.y + a.h / 2, true);
        let frac = if self.reader { self.percent as f32 / 100. } else { 0.90 };
        self.scale = ((work.w - 20) as f32 * frac / self.img.w as f32)
            .min((work.h as f32 - 60. * k) * frac / self.img.h as f32)
            .min(if enlarge { 2.5 } else { 1. });
        self.pan = (0, 0);
        self.mini = false;
        self.draw(false)
    }
    pub fn draw(&mut self, center: bool) -> io::Result<()> {
        self.render(center, None)
    }
    /// 同一绘制入口可将验证画面写入独立测试目录，不需读取桌面。
    pub fn render(&mut self, center: bool, preview: Option<&Path>) -> io::Result<()> {
        let old = pos(self.hwnd);
        let (work, dpi) = if let Some(slot) = self.side {
            (slot, screen(slot.x + slot.w / 2, slot.y + slot.h / 2, true).1)
        } else if center {
            monitor(true)
        } else {
            screen(old.x + old.w / 2, old.y + old.h / 2, true)
        };
        let compact = self.side.is_some();
        let show_bar = !self.mini
            && !self.tools_hidden
            && (!compact || work.w >= (184. * dpi) as i32 && work.h >= (112. * dpi) as i32);
        let note = if self.preview && self.caption.is_some() && show_bar { (26. * dpi) as i32 } else { 0 };
        let bar = if show_bar { (if compact { 34. } else { 43. } * dpi) as i32 } else { 0 };
        if compact {
            self.scale = ((work.w - 20) as f32 / self.img.w as f32)
                .min((work.h - bar - note - 20) as f32 / self.img.h as f32)
                .min(1.);
        }
        let z = if self.mini { 160. / self.img.w.max(self.img.h) as f32 } else { self.scale };
        let iw = (self.img.w as f32 * z).round().max(1.) as i32;
        let ih = (self.img.h as f32 * z).round().max(1.) as i32;
        let max = if self.reader && !compact { self.percent as f32 / 100. } else { 1. };
        let vw = iw.min(((work.w as f32 * max) as i32 - 20).max(1));
        let vh = ih.min(((work.h as f32 * max) as i32 - 20 - bar - note).max(1));
        let w = if compact { work.w } else { (vw + 20).max(if show_bar { (335. * dpi) as i32 } else { 64 }) };
        let h = vh + 20 + bar + note;
        let mut c = Canvas::new(w, h)?;
        c.clear(0);
        c.dark = self.dark;
        c.card(rect(7, 7, w - 14, h - 14));
        self.viewport = rect((w - vw) / 2, 10, vw, vh);
        let dx = (iw - vw) / 2;
        let dy = (ih - vh) / 2;
        self.pan = (self.pan.0.clamp(-dx, iw - vw - dx), self.pan.1.clamp(-dy, ih - vh - dy));
        self.image_bounds = rect(self.viewport.x - dx - self.pan.0, self.viewport.y - dy - self.pan.1, iw, ih);
        c.smoothing(self.smooth);
        c.clipped(&self.img, self.image_bounds, self.viewport);
        if !self.mini {
            self.draw_words(&mut c)
        }
        self.hits.clear();
        if let Some(label) = self.caption.as_deref().filter(|_| note > 0) {
            c.scale(dpi);
            let r = rect(12, ((vh + 11) as f32 / dpi) as i32, (w as f32 / dpi) as i32 - 24, 24);
            c.rounded(r, 6, crate::paint::PALE);
            c.literal(label, r.inset(3), 12, crate::paint::INK, false, false);
        }
        if let Some(doc) = self.document.filter(|_| show_bar && self.preview) {
            c.scale(dpi);
            let width = (w as f32 / dpi) as i32;
            let y = ((h - bar) as f32 / dpi) as i32 - 3;
            let fold = if doc.json && doc.folded {
                "展开"
            } else if doc.json {
                "折叠"
            } else {
                "固定"
            };
            if width >= 208 {
                button(
                    &mut c,
                    &mut self.hits,
                    if doc.json { Act::Folder } else { Act::Lock },
                    rect(12, y, 54, 27),
                    fold,
                    true,
                    Act::None,
                );
                button(&mut c, &mut self.hits, Act::Close, rect(width - 46, y, 34, 27), "×", false, Act::None);
                if doc.video {
                    let track = rect(81, y + 2, width - 148, 23);
                    let fraction = self.seeking.unwrap_or(doc.index) as f32 / doc.pages.saturating_sub(1).max(1) as f32;
                    c.rounded(rect(track.x, y + 12, track.w, 4), 2, HAIR);
                    let len = (track.w as f32 * fraction) as i32;
                    c.rounded(rect(track.x, y + 12, len.max(2), 4), 2, BLUE);
                    c.rounded(rect(track.x + len - 6, y + 8, 12, 12), 6, BLUE);
                    self.hits.push((track.inset(-5), Act::Slider));
                    let seconds = self.seeking.unwrap_or(doc.index) / 10;
                    let value = format!(
                        "{:02}:{:02} / {:02}:{:02}",
                        seconds / 60,
                        seconds % 60,
                        doc.pages / 600,
                        doc.pages / 10 % 60
                    );
                    let badge = rect(width / 2 - 55, y - 33, 110, 24);
                    c.rounded(badge, 6, 0xe51a3045);
                    c.literal(&value, badge, 12, WHITE, true, true);
                } else if doc.pages > 1 {
                    let label = format!("{}/{}", doc.index + 1, doc.pages);
                    let mid = (width + 20) / 2;
                    let gap = ((width - 124) / 2).clamp(36, 72);
                    button(&mut c, &mut self.hits, Act::Prev, rect(mid - gap, y, 26, 27), "‹", false, Act::None);
                    c.literal(&label, rect(mid - gap + 26, y, 2 * gap - 52, 27), 11, INK, false, true);
                    button(&mut c, &mut self.hits, Act::Next, rect(mid + gap - 26, y, 26, 27), "›", false, Act::None);
                } else {
                    c.text("本机预览", rect(71, y, width - 120, 27), 12, MUTED, false, true);
                }
            } else {
                c.text("滚轮翻页", rect(8, y, width - 16, 26), 11, MUTED, false, true);
            }
        } else if show_bar && compact {
            c.scale(dpi);
            let width = (w as f32 / dpi) as i32;
            let y = ((h - bar) as f32 / dpi) as i32 - 3;
            let actions = [(Act::Lock, "固定"), (Act::Copy, "复制"), (Act::Edit, "标注"), (Act::PinMenu, "更多")];
            let n = if width >= 252 { 4 } else { 3 };
            let step = ((width - 20) / n).min(82);
            for i in 0..n {
                let (a, title) = actions[if n == 3 && i == 2 { 3 } else { i as usize }];
                let b = rect((width - n * step) / 2 + i * step + 2, y, step - 4, 27);
                button(&mut c, &mut self.hits, a, b, title, i == 0, Act::None);
            }
        } else if show_bar {
            c.scale(dpi);
            let width = (w as f32 / dpi) as i32;
            let y = ((h - bar) as f32 / dpi) as i32 - 4;
            let mut b = |a, r, t, sel| button(&mut c, &mut self.hits, a, r, t, sel, Act::None);
            b(
                if !self.preview && self.reader { Act::Tool(2) } else { Act::Lock },
                rect(12, y, 68, 31),
                if self.preview {
                    "固定"
                } else if self.reader {
                    "适应"
                } else {
                    "缩略"
                },
                self.preview,
            );
            b(Act::Copy, rect(86, y, 52, 31), "复制", false);
            b(Act::Edit, rect(144, y, 52, 31), "标注", false);
            b(
                if self.reader { Act::PinMenu } else { Act::Save },
                rect(202, y, 52, 31),
                if self.reader { "更多" } else { "另存" },
                false,
            );
            b(Act::Close, rect(width - 46, y, 36, 31), "×", false);
            if width >= 376 && self.gif.is_none() && !self.preview {
                b(
                    Act::Ocr,
                    rect(260, y, 54, 31),
                    if self.scanning.is_some() {
                        "识别中"
                    } else if self.words.is_some() {
                        "退出"
                    } else {
                        "选字"
                    },
                    self.scanning.is_some() || self.words.is_some(),
                );
            }
            if width >= 552 {
                b(Act::Tool(5), rect(width - 232, y, 34, 31), "−", false);
                b(Act::Tool(6), rect(width - 126, y, 34, 31), "＋", false);
                b(Act::Reset, rect(width - 88, y, 39, 31), "复原", false);
                c.text(
                    &format!("{}%", (self.actual_scale() * 100.).round()),
                    rect(width - 194, y, 65, 31),
                    12,
                    MUTED,
                    false,
                    true,
                );
            } else if width >= 431 {
                c.text(
                    &format!("{}%", (self.actual_scale() * 100.).round()),
                    rect(318, y, width - 368, 31),
                    13,
                    MUTED,
                    false,
                    true,
                )
            }
        }
        let (x, y) = if self.position_locked {
            (old.x, old.y)
        } else if center || compact {
            (work.x + (work.w - w) / 2, work.y + (work.h - h) / 2)
        } else {
            (old.x + (old.w - w) / 2, old.y + (old.h - h) / 2)
        };
        // 滚轮放大或切换显示器时始终保留底部操作栏。
        let x = x.clamp(work.x, (work.x + work.w - w).max(work.x));
        let y = y.clamp(work.y, (work.y + work.h - h).max(work.y));
        for (r, _) in &mut self.hits {
            *r = rect(
                (r.x as f32 * dpi) as i32,
                (r.y as f32 * dpi) as i32,
                (r.w as f32 * dpi) as i32,
                (r.h as f32 * dpi) as i32,
            )
        }
        if let Some(path) = preview {
            c.save(path)?
        }
        c.present(self.hwnd, x, y, self.alpha)
    }
    /// 窗口验证只读取图像的可视几何，不从用户桌面采集像素。
    pub fn image_area(&self) -> Area {
        self.image_bounds
    }
    pub fn fixed(&mut self) {
        self.preview = false;
        self.document = None;
        self.seeking = None;
        self.caption = None;
        self.side = None;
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
    /// 静止后只隐藏操作区，保留图片可交互。拖动、平移或缩放过程中不改变窗口尺寸。
    pub fn idle_tools(&mut self, hide: bool) -> io::Result<()> {
        if self.side.is_none()
            && self.tools_hidden != hide
            && !self.mini
            && self.drag.is_none()
            && self.resize.is_none()
            && self.panning.is_none()
        {
            let old = pos(self.hwnd);
            self.tools_hidden = hide;
            self.draw(false)?;
            let a = pos(self.hwnd);
            let (m, _) = screen(old.x + old.w / 2, old.y + old.h / 2, true);
            move_to(self.hwnd, a.x, old.y.clamp(m.y, (m.y + m.h - a.h).max(m.y)));
        }
        Ok(())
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
                    if !g.paused && IsWindowVisible(self.hwnd) != 0 {
                        SetTimer(self.hwnd, 19, g.delay(), None);
                    }
                }
                return Act::None;
            }
            match m.message {
                CANCEL_DRAG => {
                    if GetCapture() != self.hwnd {
                        self.drag = None;
                        self.resize = None;
                        self.panning = None
                    }
                }
                WM_LBUTTONDOWN if action == Act::None => {
                    if self.preview && self.side.is_some() {
                        return Act::Lock;
                    }
                    let b = pos(self.hwnd);
                    let side = if x <= 12 {
                        -1
                    } else if x >= b.w - 12 {
                        1
                    } else {
                        0
                    };
                    let top = if y <= 12 {
                        -1
                    } else if y >= b.h - 12 {
                        1
                    } else {
                        0
                    };
                    if !self.position_locked && !self.mini && (side != 0 || top != 0) {
                        let p = cursor();
                        self.resize = Some((p.0, p.1, self.scale, side, top))
                    } else if self.viewport.hit(x, y)
                        && (self.image_bounds.w > self.viewport.w || self.image_bounds.h > self.viewport.h)
                    {
                        self.panning = Some((x, y, self.pan.0, self.pan.1))
                    } else if !self.position_locked {
                        self.drag = Some((x, y))
                    } else {
                        return Act::None;
                    }
                    SetCapture(self.hwnd);
                }
                WM_MOUSEMOVE if self.panning.is_some() => {
                    let (sx, sy, px, py) = self.panning.unwrap();
                    self.pan = (px + sx - x, py + sy - y);
                    let _ = self.draw(false);
                }
                WM_MOUSEMOVE if self.resize.is_some() => {
                    let (ax, ay, s, sx, sy) = self.resize.unwrap();
                    let p = cursor();
                    let change = if sx != 0 {
                        (p.0 - ax) as f32 * sx as f32 / self.img.w as f32
                    } else {
                        (p.1 - ay) as f32 * sy as f32 / self.img.h as f32
                    };
                    self.scale = (s + change).clamp(0.001, 4096. / self.img.w.max(self.img.h) as f32);
                    let before = pos(self.hwnd);
                    if self.draw(false).is_ok() {
                        let after = pos(self.hwnd);
                        move_to(
                            self.hwnd,
                            if sx < 0 {
                                before.x + before.w - after.w
                            } else if sx > 0 {
                                before.x
                            } else {
                                after.x
                            },
                            if sy < 0 {
                                before.y + before.h - after.h
                            } else if sy > 0 {
                                before.y
                            } else {
                                after.y
                            },
                        );
                    }
                }

                WM_MOUSEMOVE => {
                    let r = self.image_bounds;
                    self.sample_at = self.viewport.hit(x, y).then_some((x, y));
                    self.sample = self.viewport.hit(x, y).then(|| {
                        let sx = (x - r.x) * self.img.w / r.w;
                        let sy = (y - r.y) * self.img.h / r.h;
                        self.img.pixels()[(sy * self.img.w + sx) as usize]
                    });
                    let b = pos(self.hwnd);
                    if !self.position_locked && !self.mini && (x < 12 || y < 12 || x >= b.w - 12 || y >= b.h - 12) {
                        SetCursor(LoadCursorW(
                            std::ptr::null_mut(),
                            if x < 12 || x >= b.w - 12 { IDC_SIZEWE } else { IDC_SIZENS },
                        ));
                    }
                }
                WM_MBUTTONUP => return Act::Tool(10),
                WM_LBUTTONUP => {
                    if self.resize.take().is_some() || self.panning.take().is_some() {
                        ReleaseCapture();
                        return Act::None;
                    }
                    let drag = self.drag.take();
                    ReleaseCapture();
                    if drag.is_none() {
                        return action;
                    }
                }
                WM_LBUTTONDBLCLK => {
                    self.drag = None;
                    ReleaseCapture();
                    if shift || self.mini {
                        return Act::Lock;
                    }
                    return if self.viewport.hit(x, y) { Act::Tool(9) } else { Act::None };
                }
                WM_RBUTTONUP => return Act::PinMenu,
                WM_MOUSEWHEEL => {
                    if self.preview {
                        self.fixed()
                    }
                    let up = (m.wParam >> 16) as i16 > 0;
                    if let Err(e) = self.zoom(up, ctrl) {
                        error(&e.to_string())
                    }
                }
                WM_KEYDOWN => {
                    return match m.wParam {
                        27 if shift => Act::Destroy,
                        27 => Act::Hide,
                        46 => Act::Close,
                        87 if ctrl => {
                            if self.item.is_some() {
                                Act::Hang
                            } else {
                                Act::Close
                            }
                        }
                        83 if ctrl && shift => Act::Quick,
                        83 if !ctrl => Act::Tool(1),
                        67 if !ctrl => Act::PinColor,
                        67 if ctrl && shift => Act::Note,
                        67 if ctrl => Act::Copy,
                        83 if ctrl => Act::Save,
                        80 if ctrl => Act::Print,
                        86 if ctrl => Act::Pin,
                        32 => Act::Edit,
                        80 => Act::Opacity,
                        49..=52 => Act::Number(m.wParam - 49),
                        97..=100 => Act::Number(m.wParam - 97),
                        48 | 96 => Act::Reset,
                        107 | 187 => Act::Tool(if ctrl { 8 } else { 6 }),
                        109 | 189 => Act::Tool(if ctrl { 7 } else { 5 }),
                        76 if !ctrl => Act::LockPosition,
                        81 if !ctrl => Act::Qr,
                        89 if !ctrl => Act::Ocr,
                        37..=40 if !self.position_locked => {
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
/// 以光标原始位置计算吸附，分别选择水平和垂直方向的最近边，避免移动时累计偏差。
pub fn snap_position(work: Area, drag: Area, others: impl Iterator<Item = Area>, distance: i32) -> (i32, i32) {
    let mut dx = distance + 1;
    let mut dy = distance + 1;
    let nearest = |best: &mut i32, delta: i32| {
        if delta.abs() < best.abs() {
            *best = delta
        }
    };
    nearest(&mut dx, work.x - drag.x);
    nearest(&mut dx, work.x + work.w - drag.x - drag.w);
    nearest(&mut dy, work.y - drag.y);
    nearest(&mut dy, work.y + work.h - drag.y - drag.h);
    for b in others {
        if b.y <= drag.y + drag.h + distance && b.y + b.h >= drag.y - distance {
            for delta in [b.x - drag.x, b.x + b.w - drag.x - drag.w, b.x + b.w - drag.x, b.x - drag.x - drag.w] {
                nearest(&mut dx, delta)
            }
        }
        if b.x <= drag.x + drag.w + distance && b.x + b.w >= drag.x - distance {
            for delta in [b.y - drag.y, b.y + b.h - drag.y - drag.h, b.y + b.h - drag.y, b.y - drag.y - drag.h] {
                nearest(&mut dy, delta)
            }
        }
    }
    (drag.x + if dx.abs() <= distance { dx } else { 0 }, drag.y + if dy.abs() <= distance { dy } else { 0 })
}
pub fn release_mouse() {
    unsafe {
        if !GetCapture().is_null() {
            ReleaseCapture();
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct SavedPin {
    pub scene: u64,
    pub group: usize,
    pub(super) snapshot: u64,
    /// 只保存与历史的关联键，便签不写正文，重启后仍能排除正在使用的记录。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) source: Option<crate::model::Item>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    placement: Option<Placement>,
    label: Option<String>,
    x: i32,
    y: i32,
    scale: f32,
    alpha: u8,
    mini: bool,
    #[serde(default)]
    position_locked: bool,
    visible: bool,
    #[serde(default)]
    reader: bool,
    #[serde(default)]
    smooth: Option<bool>,
}
/// 读取旧版独立贴图清单。组名和工作场景 ID 仅用于匹配，文件名只由校验后的 GUID 组成。
pub fn legacy_groups(source: &Path, scenes: &mut [crate::model::Scene]) -> io::Result<Vec<Pin>> {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Group {
        workspace: String,
        name: String,
        active: bool,
        pins: Vec<Snapshot>,
    }
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Snapshot {
        id: String,
        x: f64,
        y: f64,
        scale: f32,
    }
    let dir = source.join("PinGroups");
    if !dir.join("groups.json").try_exists()? {
        return Ok(vec![]);
    }
    let index = crate::records::legacy_file(&dir, "groups.json")?;
    if fs::metadata(&index)?.len() > 512 * 1024 {
        return Err(io::Error::other("旧版贴图清单过大"));
    }
    let doc = fs::read_to_string(index)?;
    let groups: Vec<Group> = serde_json::from_str(doc.trim_start_matches('\u{feff}'))?;
    let mut seen = std::collections::HashSet::new();
    let mut pixels = 0u64;
    let mut bytes = 0u64;
    let mut pins = vec![];
    for scene in scenes {
        let local: Vec<_> =
            groups.iter().filter(|g| Some(g.workspace.as_str()) == scene.legacy_id.as_deref()).collect();
        if local.is_empty() {
            continue;
        }
        if local.len() > 8 || local.iter().filter(|g| g.active).count() != 1 {
            return Err(io::Error::other("旧版活动贴图组无效"));
        }
        scene.groups.clear();
        for (i, g) in local.iter().enumerate() {
            if !scene.group_name(i, &g.name) {
                return Err(io::Error::other("旧版贴图组重名或名称无效"));
            }
            if g.active {
                scene.active_group = Some(i)
            }
            let mut group_pixels = 0u64;
            for snap in &g.pins {
                let id = snap.id.replace('-', "").to_ascii_lowercase();
                if id.len() != 32
                    || !id.bytes().all(|b| b.is_ascii_hexdigit())
                    || id.bytes().all(|b| b == b'0')
                    || !seen.insert(id.clone())
                    || seen.len() > 128
                    || snap.x.abs() > 1000000.
                    || snap.y.abs() > 1000000.
                    || !(snap.scale > 0. && snap.scale <= 65536.)
                {
                    return Err(io::Error::other("旧版贴图编号、位置或比例无效"));
                }
                let path = crate::records::legacy_file(&dir, &format!("{id}.png"))?;
                let size = fs::metadata(&path)?.len();
                bytes += size;
                if bytes > 256 * 1024 * 1024 || size > 64 * 1024 * 1024 {
                    return Err(io::Error::other("贴图文件超过迁移上限"));
                }
                let image = Canvas::load(&path.to_string_lossy(), 32768)?;
                let n = image.pixels().len() as u64;
                pixels += n;
                group_pixels += n;
                if n > 24_000_000 || group_pixels > 64_000_000 || pixels > 256 * 1024 * 1024 / 4 {
                    return Err(io::Error::other("贴图像素超过迁移上限"));
                }
                let mut pin = Pin::new(image, None, false, 80, i, None)?;
                pin.scene = scene.id;
                let (x, y) = (snap.x.round() as i32, snap.y.round() as i32);
                let (work, dpi) = screen(x, y, true);
                pin.scale = (snap.scale * dpi).clamp(0.001, 4096. / pin.img.w.max(pin.img.h) as f32);
                let width = (pin.img.w as f32 * pin.scale).min(work.w as f32) as i32;
                move_to(pin.hwnd, x - width / 2, y - (17. * dpi) as i32);
                pin.draw(false)?;
                let b = pos(pin.hwnd);
                move_to(
                    pin.hwnd,
                    (x - b.w / 2).clamp(work.x, (work.x + work.w - b.w).max(work.x)),
                    (y - (17. * dpi) as i32).clamp(work.y, (work.y + work.h - b.h).max(work.y)),
                );
                pins.push(pin);
            }
        }
    }
    Ok(pins)
}
/// 位图与位置分开保存。移动只更新小型索引，成功提交新索引后才清理旧索引里撤下的图片。
pub fn persist(root: &Path, pins: &mut [Pin], group: usize, deferred: &[SavedPin]) -> io::Result<()> {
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
            source: p
                .item
                .as_ref()
                .filter(|it| matches!(it, crate::model::Item::Image(_) | crate::model::Item::Note(_)))
                .cloned(),
            placement: p.placement,
            label: None,
            x: a.x,
            y: a.y,
            scale: p.scale,
            alpha: p.alpha,
            mini: p.mini,
            position_locked: p.position_locked,
            visible: unsafe { IsWindowVisible(p.hwnd) != 0 },
            reader: p.reader,
            smooth: Some(p.smooth),
        })
    }
    // 无法解码或暂时超过恢复预算的贴图还在索引中，不能当作用户主动关闭。
    rows.extend_from_slice(deferred);
    let file = dir.join("pins.json");
    let tmp = dir.join("pins.tmp");
    let previous = if file.exists() {
        let data = fs::read(&file)?;
        match serde_json::from_slice::<(usize, Vec<SavedPin>)>(&data) {
            Ok(v) => Some(v),
            Err(_) => {
                fs::write(dir.join(format!("pins-{}.damaged", crate::model::now())), data)?;
                None
            }
        }
    } else {
        None
    };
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
pub fn restore(
    root: &Path,
    state: &crate::model::State,
    deferred: &mut Vec<SavedPin>,
) -> io::Result<(usize, Vec<Pin>)> {
    let dir = root.join("Pins");
    let (group, rows) = read_rows(&dir, state)?;
    let mut pins = vec![];
    let mut pixels = 0u64;
    let mut bytes = 0u64;
    let mut groups = std::collections::HashMap::new();
    for row in rows {
        if pins.len() >= 128 || !state.scenes.iter().any(|s| s.id == row.scene && row.group < s.groups.len()) {
            deferred.push(row);
            continue;
        }
        let image = dir.join(format!("{}.png", row.snapshot));
        let size = fs::metadata(&image).map_or(0, |m| m.len());
        if size > 64 * 1024 * 1024 || bytes + size > 256 * 1024 * 1024 {
            crate::records::log(root, "贴图文件超过恢复上限");
            deferred.push(row);
            continue;
        }
        let Ok(img) = Canvas::load(&image.to_string_lossy(), 32768) else {
            crate::records::log(root, "贴图缓存读取失败");
            deferred.push(row);
            continue;
        };
        let n = img.w as u64 * img.h as u64;
        let count = groups.entry((row.scene, row.group)).or_insert(0u64);
        if n > 24_000_000 || *count + n > 64_000_000 || pixels + n > 256 * 1024 * 1024 / 4 {
            crate::records::log(root, "贴图像素超过恢复上限");
            deferred.push(row);
            continue;
        }
        *count += n;
        pixels += n;
        bytes += size;
        pins.push(create_pin(img, row, state, group)?)
    }
    Ok((group, pins))
}

fn read_rows(dir: &Path, state: &crate::model::State) -> io::Result<(usize, Vec<SavedPin>)> {
    let file = dir.join("pins.json");
    let (group, mut rows): (usize, Vec<SavedPin>) =
        if file.try_exists()? { serde_json::from_slice(&fs::read(file)?)? } else { (0, vec![]) };
    for row in &mut rows {
        // 旧版快照的原文不再写回，只恢复静态像素。
        row.label = None;
        row.source = row.source.take().filter(|it| match it {
            crate::model::Item::Image(path) => state.images.contains(path),
            crate::model::Item::Note(id) => state.texts.iter().any(|n| &n.id == id),
            _ => false,
        });
    }
    Ok((state.rack().active_group.unwrap_or(group).min(state.rack().groups.len() - 1), rows))
}
fn create_pin(img: Canvas, row: SavedPin, state: &crate::model::State, group: usize) -> io::Result<Pin> {
    let max = 4096. / img.w.max(img.h) as f32;
    let mut p = Pin::new(img, None, false, state.preview, row.group, None)?;
    p.item = row.source;
    p.reader = row.reader;
    p.dark = dark_mode(state.appearance);
    if state.pin_auto_hide {
        unsafe {
            SetTimer(p.hwnd, 20, 2500, None);
        }
    }
    p.smooth = row.smooth.unwrap_or(true);
    p.scene = row.scene;
    p.snapshot = Some(row.snapshot);
    p.placement = row.placement;
    p.scale = row.scale.clamp(0.001, max);
    p.alpha = row.alpha.clamp(40, 255);
    p.mini = row.mini;
    p.position_locked = row.position_locked;
    p.draw(false)?;
    let area = screen(row.x, row.y, true).0;
    let bounds = pos(p.hwnd);
    let x = row.x.clamp(area.x, (area.x + area.w - bounds.w).max(area.x));
    let y = row.y.clamp(area.y, (area.y + area.h - bounds.h).max(area.y));
    move_to(p.hwnd, x, y);
    p.visible(row.visible && p.group == group && p.scene == state.rack().id);
    Ok(p)
}

/// 解码在后台进行，只在主线程创建原生窗口。索引中未处理或损坏的快照始终留在待恢复清单。
pub(super) struct Restoring {
    ready: Option<std::sync::mpsc::Receiver<(u64, crate::Thumb)>>,
    task: Option<std::thread::JoinHandle<()>>,
}
impl Drop for Restoring {
    fn drop(&mut self) {
        self.ready = None;
        if let Some(worker) = self.task.take() {
            let _ = worker.join();
        }
    }
}
impl crate::App {
    pub(super) fn begin_restore_pins(&mut self) -> io::Result<()> {
        let dir = self.root.join("Pins");
        let (group, rows) = read_rows(&dir, &self.s)?;
        self.group = group;
        if rows.is_empty() {
            return Ok(());
        }
        let mut queue = rows
            .iter()
            .filter(|row| self.s.scenes.iter().any(|s| s.id == row.scene && row.group < s.groups.len()))
            .map(|row| (row.snapshot, row.scene == self.s.rack().id && row.group == self.group && row.visible))
            .collect::<Vec<_>>();
        queue.sort_by_key(|p| !p.1);
        self.deferred_pins = rows;
        let (tx, rx) = std::sync::mpsc::sync_channel(0);
        let worker = std::thread::Builder::new().name("restore-pins".into()).spawn(move || {
            let mut bytes = 0;
            let mut budget = 256 * 1024 * 1024 / 4;
            for (id, _) in queue.into_iter().take(128) {
                let Ok(path) = crate::records::legacy_file(&dir, &format!("{id}.png")) else { continue };
                let Ok(meta) = path.metadata() else { continue };
                if meta.len() > 64 * 1024 * 1024 || bytes + meta.len() > 256 * 1024 * 1024 {
                    continue;
                }
                let Ok(image) = crate::decode_image(path.to_string_lossy().into_owned(), 32768) else { continue };
                if image.pixels.len() > budget {
                    continue;
                }
                bytes += meta.len();
                budget -= image.pixels.len();
                if tx.send((id, image)).is_err() {
                    break;
                }
            }
        })?;
        self.restoring = Some(Restoring { ready: Some(rx), task: Some(worker) });
        self.timer(crate::RESTORE_PIN, 18);
        Ok(())
    }
    pub(super) fn restore_next_pin(&mut self) -> io::Result<()> {
        use std::sync::mpsc::TryRecvError;
        if self.captured || self.s.presenting || self.down.is_some() {
            return Ok(());
        }
        let Some(rx) = self.restoring.as_ref().and_then(|j| j.ready.as_ref()) else {
            self.timer(crate::RESTORE_PIN, 0);
            return Ok(());
        };
        let (id, data) = match rx.try_recv() {
            Ok(v) => v,
            Err(TryRecvError::Empty) => return Ok(()),
            Err(TryRecvError::Disconnected) => {
                self.timer(crate::RESTORE_PIN, 0);
                self.restoring = None;
                crate::records::log(&self.root, &format!("贴图恢复结束 保留待恢复={}", self.deferred_pins.len()));
                if !self.deferred_pins.is_empty() {
                    self.flash("部分贴图暂时无法恢复，已保留快照")
                }
                return Ok(());
            }
        };
        let Some(i) = self.deferred_pins.iter().position(|row| row.snapshot == id) else { return Ok(()) };
        let row = self.deferred_pins[i].clone();
        if !self.s.scenes.iter().any(|s| s.id == row.scene && row.group < s.groups.len()) {
            return Ok(());
        }
        let mut img = Canvas::new(data.width, data.height)?;
        img.data().copy_from_slice(&data.pixels);
        drop(data);
        if self.pin_capacity(&img, row.group, None, false).is_err() {
            return Ok(());
        }
        let pin = create_pin(img, row, &self.s, self.group)?;
        self.pins.push(pin);
        self.deferred_pins.remove(i);
        if self.ui.page == crate::Page::Pins {
            self.update_pin_panel()?;
            self.paint()?
        }
        Ok(())
    }
    pub(super) fn pending_visibility(&mut self, visible: bool) {
        let id = self.s.rack().id;
        for p in self.deferred_pins.iter_mut().filter(|p| p.scene == id && p.group == self.group) {
            p.visible = visible
        }
    }
}

// 仅保存用户主动记忆的位置，不保存原文、不复制第二份图像。贴图关闭后布局随快照一起移除。
#[derive(serde::Serialize, serde::Deserialize, Copy, Clone)]
pub struct Placement {
    x: i32,
    y: i32,
    scale: f32,
    alpha: u8,
    mini: bool,
    locked: bool,
    visible: bool,
}
impl Pin {
    pub fn remember_position(&mut self) {
        let r = pos(self.hwnd);
        self.placement = Some(Placement {
            x: r.x,
            y: r.y,
            scale: self.scale,
            alpha: self.alpha,
            mini: self.mini,
            locked: self.position_locked,
            visible: unsafe { IsWindowVisible(self.hwnd) != 0 },
        })
    }
    pub fn recall_position(&mut self) -> io::Result<()> {
        if let Some(info) = self.placement {
            let work = screen(info.x, info.y, true).0;
            move_to(self.hwnd, info.x.clamp(work.x, work.x + work.w - 1), info.y.clamp(work.y, work.y + work.h - 1));
            self.scale = info.scale.clamp(0.001, (4096. / self.img.w.max(self.img.h) as f32).max(0.001));
            self.alpha = info.alpha.max(40);
            self.mini = info.mini;
            self.position_locked = info.locked;
            self.draw(false)?;
            let r = pos(self.hwnd);
            move_to(
                self.hwnd,
                info.x.clamp(work.x, (work.x + work.w - r.w).max(work.x)),
                info.y.clamp(work.y, (work.y + work.h - r.h).max(work.y)),
            );
            self.visible(info.visible);
        }
        Ok(())
    }
}

impl crate::desk::Ui {
    pub(super) fn pin_panel(&mut self, c: &mut Canvas, s: &crate::model::State) {
        let group = s.rack().active_group.unwrap_or_default().min(s.rack().groups.len() - 1);
        let hot = self.hot;
        let mut b = |c: &mut Canvas, a, r, t: &str, active| button(c, &mut self.hits, a, r, t, active, hot);
        b(c, Act::PinOp(0), rect(420, 28, 175, 35), &format!("{}  ▾", s.rack().groups[group]), false);
        b(c, Act::PinOp(1), rect(606, 28, 144, 35), "布局与分组…", false);
        b(
            c,
            Act::PinOp(2),
            rect(205, 97, 100, 33),
            if self.pin_count > 0 && self.pin_count == self.chosen_pins.len() {
                "取消全选"
            } else {
                "全选本组"
            },
            false,
        );
        b(c, Act::PinOp(3), rect(312, 97, 111, 33), "记住布局", false);
        b(c, Act::PinOp(4), rect(430, 97, 111, 33), "恢复布局", false);
        if self.index > 0 {
            b(c, Act::PinOp(5), rect(637, 97, 71, 33), "上一页", false)
        }
        if self.index + 1 < self.pin_count.div_ceil(6) {
            b(c, Act::PinOp(6), rect(716, 97, 73, 33), "下一页", false)
        }
        c.text(&format!("共 {} 张", self.pin_count), rect(546, 97, 87, 33), 13, MUTED, false, true);
        if self.pin_count == 0 {
            c.text("当前组没有贴图", rect(204, 254, 584, 44), 18, INK, true, true);
            b(c, Act::Pin, rect(319, 319, 169, 38), "贴出剪贴板", true);
            b(c, Act::Go(crate::desk::Page::Images), rect(505, 319, 169, 38), "去图片篮子", false);
            return;
        }
        for (i, (id, t)) in
            [(7, "显示"), (8, "隐藏"), (9, "锁定"), (10, "解锁"), (11, "透明度"), (13, "缩放"), (12, "关闭…")]
                .into_iter()
                .enumerate()
        {
            b(c, Act::PinOp(id), rect(204 + i as i32 * 85, 506, 78, 34), t, id == 7 && !self.chosen_pins.is_empty())
        }
        for (j, (key, img, info)) in self.pin_cards.iter().enumerate() {
            let r = rect(205 + j as i32 % 3 * 198, 143 + j as i32 / 3 * 161, 188, 151);
            let a = Act::CheckPin(*key);
            let on = self.chosen_pins.contains(key);
            let locate = Act::LocatePin(*key);
            c.rounded(r, 11, if on || hot == a { BLUE } else { HAIR });
            c.rounded(r.inset(if on { 2 } else { 1 }), 10, if on { PALE } else { WHITE });
            c.blit(img, rect(r.x + 8, r.y + 9, r.w - 16, 101).fit(img.w, img.h));
            c.rounded(rect(r.x + 8, r.y + 8, 23, 23), 6, if on { BLUE } else { HAIR });
            if on {
                c.stroke(&[(r.x + 13, r.y + 19), (r.x + 18, r.y + 24), (r.x + 26, r.y + 14)], 2., WHITE)
            }
            c.text(info, rect(r.x + 9, r.y + 115, 116, 29), 12, INK, false, false);
            self.hits.push((r, a));
            button(c, &mut self.hits, locate, rect(r.x + 126, r.y + 114, 54, 29), "定位", false, hot)
        }
        c.text(
            &format!("已选 {} 张    ·    按住 Shift 拖动贴图，可一起移动本组未锁定的可见贴图", self.chosen_pins.len()),
            rect(205, 469, 582, 29),
            12,
            MUTED,
            false,
            false,
        )
    }
}

impl crate::App {
    /// 仅为当前组可见的一页生成小图。使用窗口句柄作为本次会话的选择标识，关闭中间一张不会选错下一张。
    pub(super) fn update_pin_panel(&mut self) -> io::Result<()> {
        let scene = self.s.rack().id;
        let rows: Vec<_> =
            self.pins.iter().filter(|p| !p.preview && p.scene == scene && p.group == self.group).collect();
        self.ui.pin_count = rows.len();
        self.ui.index = self.ui.index.min(rows.len().saturating_sub(1) / 6);
        self.ui.chosen_pins.retain(|key| rows.iter().any(|p| p.hwnd as usize == *key));
        self.ui.pin_cards.clear();
        for (i, p) in rows.iter().enumerate().skip(self.ui.index * 6).take(6) {
            let pic = Canvas::thumbnail(p.img.pixels(), p.img.w as usize, p.img.area(), rect(0, 0, 342, 204))?;
            let status = if unsafe { IsWindowVisible(p.hwnd) == 0 } {
                "隐藏"
            } else if p.position_locked {
                "锁定"
            } else {
                "可见"
            };
            let info = format!("{} · {status} · {}%", i + 1, (u16::from(p.alpha) * 100 + 127) / 255);
            self.ui.pin_cards.push((p.hwnd as usize, pic, info));
        }
        Ok(())
    }

    pub(super) fn pin_panel_action(&mut self, a: Act) -> io::Result<()> {
        let scene = self.s.rack().id;
        match a {
            Act::CheckPin(key) => {
                if !self.ui.chosen_pins.remove(&key) {
                    self.ui.chosen_pins.insert(key);
                }
                return self.paint();
            }
            Act::LocatePin(key) => {
                if let Some(p) = self
                    .pins
                    .iter_mut()
                    .find(|p| p.hwnd as usize == key && !p.preview && p.scene == scene && p.group == self.group)
                {
                    p.visible(true);
                    p.pass(false);
                    p.draw(false)?;
                    let h = p.hwnd;
                    self.close();
                    show(h, true);
                    self.dirty_pins();
                    return Ok(());
                }
            }
            Act::PinOp(0) => {
                let options: Vec<_> = self
                    .s
                    .rack()
                    .groups
                    .iter()
                    .enumerate()
                    .map(|(i, s)| (i as u32 + 1, s.as_str(), i == self.group))
                    .collect();
                let k = popup(self.h, &options);
                if k != 0 {
                    self.select_group(k as usize - 1)?;
                    self.ui.index = 0
                }
            }
            Act::PinOp(1) => self.manage_pins()?,
            Act::PinOp(2) => {
                self.ui.chosen_pins = if self.ui.chosen_pins.len() == self.ui.pin_count {
                    Default::default()
                } else {
                    self.pins
                        .iter()
                        .filter(|p| p.scene == scene && p.group == self.group && !p.preview)
                        .map(|p| p.hwnd as usize)
                        .collect()
                };
            }
            Act::PinOp(5) => self.ui.index = self.ui.index.saturating_sub(1),
            Act::PinOp(6) => self.ui.index += 1,
            Act::PinOp(13) => {
                let k = popup(
                    self.h,
                    &[
                        (14, "25%", false),
                        (15, "50%", false),
                        (16, "75%", false),
                        (17, "100% · 原图", false),
                        (18, "125%", false),
                        (19, "150%", false),
                        (20, "200%", false),
                        (21, "适应屏幕", false),
                    ],
                );
                if k != 0 {
                    return self.pin_panel_action(Act::PinOp(k as usize));
                }
            }
            Act::PinOp(n) => {
                let ids: Vec<_> = self
                    .pins
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| {
                        !p.preview
                            && p.scene == scene
                            && p.group == self.group
                            && (n == 3
                                || n == 4 && p.placement.is_some()
                                || n > 6 && self.ui.chosen_pins.contains(&(p.hwnd as usize)))
                    })
                    .map(|(i, _)| i)
                    .collect();
                if n >= 14 && !ids.is_empty() && ids.iter().all(|&i| self.pins[i].position_locked) {
                    self.flash("所选贴图已锁定，请先解锁");
                    return Ok(());
                }
                if ids.is_empty() {
                    self.flash(match n {
                        3 => "当前组没有贴图",
                        4 => "本组没有保存的布局",
                        _ => "请先勾选贴图",
                    });
                    return Ok(());
                }
                if n == 12
                    && !confirm(&format!("关闭所选 {} 张贴图？仅保留最近关闭的一张供恢复，源文件会保留。", ids.len()))
                {
                    return Ok(());
                }
                let alpha = if n == 11 {
                    let Some(v) = input("统一设置不透明度 · 16 至 100%", "85", false) else { return Ok(()) };
                    let n = v
                        .trim()
                        .trim_end_matches('%')
                        .parse::<u16>()
                        .ok()
                        .filter(|v| (16..=100).contains(v))
                        .ok_or_else(|| io::Error::other("请输入 16 至 100 的整数"))?;
                    ((n * 255 + 50) / 100) as u8
                } else {
                    255
                };
                crate::records::log(&self.root, &format!("整理贴图 操作={n} 数量={}", ids.len()));
                self.dirty_pins();
                for i in ids.into_iter().rev() {
                    let p = &mut self.pins[i];
                    match n {
                        3 => p.remember_position(),
                        4 => p.recall_position()?,
                        7 | 8 => p.visible(n == 7),
                        9 | 10 => p.position_locked = n == 9,
                        11 => {
                            p.alpha = alpha;
                            p.draw(false)?
                        }
                        12 => self.pin_action(i, Act::Close)?,
                        14..=20 if !p.position_locked => {
                            p.mini = false;
                            p.pan = (0, 0);
                            p.scale = [0.25_f32, 0.5, 0.75, 1., 1.25, 1.5, 2.][n - 14]
                                .min(4096_f32 / p.img.w.max(p.img.h) as f32);
                            p.draw(false)?;
                        }
                        21 if !p.position_locked => p.fit(false)?,
                        _ => {}
                    }
                }
                if n == 3 {
                    self.save_pins();
                    if !self.pins_dirty {
                        self.flash("已记住本组贴图布局")
                    }
                }
            }
            _ => {}
        }
        self.update_pin_panel()?;
        self.paint()
    }
}
