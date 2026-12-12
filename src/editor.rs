//! 截图标注在原始像素坐标中完成。保留操作记录而不为每步保存整张屏幕。
use crate::{
    desk::{button, Act, Hits},
    paint::*,
};
use std::io;
pub const TOOLS: [&str; 10] = ["选区", "矩形", "椭圆", "直线", "箭头", "画笔", "高亮", "文字", "马赛克", "模糊"];
const COLORS: [u32; 6] = [0xffe74d44, 0xff2973db, 0xff219563, 0xffedb12c, WHITE, 0xff202e3d];
#[derive(Clone)]
struct Mark {
    kind: usize,
    ink: u32,
    points: Vec<(i32, i32)>,
    size: i32,
    label: String,
}
impl Mark {
    fn draw(&self, c: &mut Canvas) {
        let a = self.points[0];
        let b = *self.points.last().unwrap();
        let r = Area::between(a, b);
        let thick = self.size as f32;
        match self.kind {
            1 | 2 => c.outline(r, self.kind == 2, thick, self.ink),
            3 | 4 => {
                c.stroke(&[a, b], thick, self.ink);
                if self.kind == 4 {
                    let angle = ((a.1 - b.1) as f32).atan2((a.0 - b.0) as f32);
                    for t in [angle - 0.47, angle + 0.47] {
                        c.stroke(
                            &[b, (b.0 + (t.cos() * thick * 5.) as i32, b.1 + (t.sin() * thick * 5.) as i32)],
                            thick,
                            self.ink,
                        )
                    }
                }
            }
            5 => c.stroke(&self.points, thick, self.ink),
            6 => c.stroke(&self.points, thick * 5., (self.ink & 0xffffff) | 0x68000000),
            7 => {
                for (i, line) in self.label.lines().enumerate() {
                    let sz = 16 + self.size * 2;
                    c.text(line, rect(a.0, a.1 + i as i32 * (sz + 4), c.w - a.0, sz + 4), sz, self.ink, true, false)
                }
            }
            8 | 9 => {
                let w = c.w as usize;
                let size = self.size * 3 + 3;
                let p = c.data();
                if self.kind == 8 {
                    for y in (r.y..r.y + r.h).step_by(size as usize) {
                        for x in (r.x..r.x + r.w).step_by(size as usize) {
                            let col = p[y as usize * w + x as usize];
                            for j in y..(y + size).min(r.y + r.h) {
                                p[j as usize * w + x as usize..j as usize * w + (x + size).min(r.x + r.w) as usize]
                                    .fill(col)
                            }
                        }
                    }
                } else if r.w > 0 && r.h > 0 {
                    // 横纵两遍滑动均值，每个像素只进出窗口一次。
                    let mut line = vec![0u32; r.w.max(r.h) as usize];
                    for (lines, len, stride, step) in [(r.h, r.w, w, 1), (r.w, r.h, 1, w)] {
                        for i in 0..lines {
                            let start = r.y as usize * w + r.x as usize + i as usize * stride;
                            for n in 0..len as usize {
                                line[n] = p[start + n * step]
                            }
                            let mut sums = [0i32; 3];
                            for j in -size..len {
                                for (index, sign) in [(j + size, 1), (j - size - 1, -1)] {
                                    if (0..len).contains(&index) {
                                        for (k, sum) in sums.iter_mut().enumerate() {
                                            *sum += sign * ((line[index as usize] >> (k * 8)) & 255) as i32;
                                        }
                                    }
                                }
                                if j >= 0 {
                                    let n = (j + size + 1).min(len) - (j - size).max(0);
                                    p[start + j as usize * step] = 0xff000000
                                        | (sums[0] / n) as u32
                                        | (((sums[1] / n) as u32) << 8)
                                        | (((sums[2] / n) as u32) << 16);
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
}
pub struct Editor {
    pub source: Canvas,
    pub area: Area,
    pub tool: usize,
    pub color: usize,
    pub size: i32,
    pub white: bool,
    pub editing: bool,
    pub guide: bool,
    start: Option<(i32, i32)>,
    marks: Vec<Mark>,
    undo: Vec<Mark>,
    pending: Option<Mark>,
    pub pointer: (i32, i32),
    pub flash: String,
    original: Option<(Canvas, Area)>,
    pub pin_edit: bool,
    pub candidates: Vec<Area>,
}
impl Editor {
    pub fn new(source: Canvas, editing: bool) -> Self {
        let area = if editing { source.area() } else { Area::default() };
        Self {
            source,
            area,
            tool: if editing { 1 } else { 0 },
            color: 0,
            size: 3,
            editing,
            white: false,
            guide: true,
            start: None,
            marks: vec![],
            undo: vec![],
            pending: None,
            pointer: (0, 0),
            flash: String::new(),
            original: None,
            pin_edit: false,
            candidates: vec![],
        }
    }
    /// 只缩放预览，文字、遮挡和涂鸦在导出时重新投影到原图坐标，避免反复编辑损失像素。
    pub fn existing(original: Canvas, w: i32, h: i32) -> io::Result<Self> {
        let mut image = Canvas::new(w, h)?;
        image.clear(INK);
        let bound = rect(0, 0, (w - 64).max(1), (h - 154).max(1));
        let mut view = if original.w <= bound.w && original.h <= bound.h {
            rect((bound.w - original.w) / 2, (bound.h - original.h) / 2, original.w, original.h)
        } else {
            bound.fit(original.w, original.h)
        };
        view.x += 32;
        view.y += 20;
        image.blit(&original, view);
        let mut ed = Self::new(image, true);
        ed.area = view;
        ed.original = Some((original, view));
        Ok(ed)
    }
    pub fn bounds(&self) -> Area {
        self.original.as_ref().map_or_else(|| self.source.area(), |(_, v)| *v)
    }
    fn suggested(&self, p: (i32, i32)) -> Area {
        self.candidates.iter().find(|area| area.hit(p.0, p.1)).copied().unwrap_or_default()
    }
    pub fn adjust(&mut self, dx: i32, dy: i32, expand: bool) {
        let b = self.bounds();
        if self.area.w == 0 || self.area.h == 0 {
            return;
        }
        let a = &mut self.area;
        if expand {
            a.w = (a.w + dx).clamp(1, b.x + b.w - a.x);
            a.h = (a.h + dy).clamp(1, b.y + b.h - a.y);
        } else {
            a.x = (a.x + dx).clamp(b.x, b.x + b.w - a.w);
            a.y = (a.y + dy).clamp(b.y, b.y + b.h - a.h);
        }
    }
    pub fn drawn(&self) -> bool {
        self.white || !self.marks.is_empty()
    }
    pub fn undo(&mut self) {
        if let Some(m) = self.marks.pop() {
            self.undo.push(m)
        }
    }
    pub fn redo(&mut self) {
        if let Some(m) = self.undo.pop() {
            self.marks.push(m)
        }
    }
    pub fn begin(&mut self, pos: (i32, i32), label: String) {
        if !self.bounds().hit(pos.0, pos.1) {
            return;
        }
        self.flash.clear();
        self.start = Some(pos);
        if self.tool == 0 || !self.area.hit(pos.0, pos.1) {
            self.tool = 0;
            self.area = Area::default();
            self.guide = false;
            return;
        }
        self.pending =
            Some(Mark { kind: self.tool, ink: COLORS[self.color], points: vec![pos], size: self.size, label });
        if self.tool == 7 {
            self.end(pos)
        }
    }
    pub fn drag(&mut self, (x, y): (i32, i32)) {
        let Some(a) = self.start else { return };
        if let Some(m) = &mut self.pending {
            let r = self.area;
            let b = (x.clamp(r.x, r.x + r.w - 1), y.clamp(r.y, r.y + r.h - 1));
            if !matches!(self.tool, 5 | 6) {
                m.points.truncate(1)
            }
            if m.points.last() != Some(&b) {
                m.points.push(b)
            }
        } else {
            let r = self.bounds();
            self.area = Area::between(a, (x.clamp(r.x, r.x + r.w), y.clamp(r.y, r.y + r.h)))
        }
    }
    pub fn end(&mut self, p: (i32, i32)) {
        self.drag(p);
        if self.start.is_some() && self.pending.is_none() && self.area.w < 3 && self.area.h < 3 && !self.editing {
            self.area = self.suggested(p);
        }
        self.start = None;
        self.guide = true;
        if let Some(m) = self.pending.take() {
            if m.points.len() > 1 || !m.label.is_empty() {
                self.marks.push(m);
                self.undo.clear()
            }
        }
    }
    pub fn export(&self) -> io::Result<Canvas> {
        if let Some((src, view)) = &self.original {
            let rx = src.w as f64 / view.w as f64;
            let ry = src.h as f64 / view.h as f64;
            let point = |(x, y): (i32, i32)| {
                (((x - view.x) as f64 * rx).round() as i32, ((y - view.y) as f64 * ry).round() as i32)
            };
            let a = self.area;
            let crop = Area::between(point((a.x, a.y)), point((a.x + a.w, a.y + a.h)));
            if !self.drawn() {
                return src.crop(crop);
            }
            let mut canvas = src.crop(src.area())?;
            if self.white {
                canvas.fill(crop, WHITE)
            }
            for mark in &self.marks {
                let mut m = mark.clone();
                m.points = mark.points.iter().copied().map(point).collect();
                m.size = (mark.size as f64 * rx).round().max(1.) as i32;
                m.draw(&mut canvas);
            }
            return canvas.crop(crop);
        }
        if !self.drawn() {
            return self.source.crop(self.area);
        }
        let mut c = self.source.crop(self.source.area())?;
        self.apply(&mut c);
        c.crop(self.area)
    }
    fn apply(&self, c: &mut Canvas) {
        if self.white {
            c.fill(self.area, WHITE)
        }
        for mark in self.marks.iter().chain(self.pending.iter()) {
            mark.draw(c)
        }
    }
    pub fn draw(&self, c: &mut Canvas, hits: &mut Hits, hot: Act) {
        hits.clear();
        c.blit(&self.source, c.area());
        self.apply(c);
        let (w, h) = (c.w, c.h);
        let r = self.area;
        if r.w == 0 || r.h == 0 {
            let suggested = self.suggested(self.pointer);
            if suggested.w == 0 || self.start.is_some() {
                c.fill(c.area(), 0x5509121d)
            } else {
                for a in [
                    rect(0, 0, w, suggested.y),
                    rect(0, suggested.y, suggested.x, suggested.h),
                    rect(suggested.x + suggested.w, suggested.y, w - suggested.x - suggested.w, suggested.h),
                    rect(0, suggested.y + suggested.h, w, h - suggested.y - suggested.h),
                ] {
                    c.fill(a, 0x7709121d)
                }
                c.outline(suggested, false, 2., BLUE)
            }
            let hint = rect(w / 2 - 253, 32, 506, 43);
            c.rounded(hint, 14, 0xe5182a40);
            c.text("单击窗口    拖动框选    Ctrl+A 全屏    C 取色    Esc 取消", hint, 16, WHITE, true, true);
            let (x, y) = self.pointer;
            if self.source.area().hit(x, y) {
                let col = self.source.pixels()[(y * w + x) as usize];
                let tip = rect((x + 20).min(w - 174), (y + 22).min(h - 47), 165, 39);
                c.rounded(tip, 9, INK);
                c.rounded(rect(tip.x + 8, tip.y + 8, 23, 23), 6, col);
                c.text(&format!("#{:06X}", col & 0xffffff), tip.shifted(12, 0), 15, WHITE, true, true)
            }
            return;
        }
        for a in [
            rect(0, 0, w, r.y),
            rect(0, r.y, r.x, r.h),
            rect(r.x + r.w, r.y, w - r.x - r.w, r.h),
            rect(0, r.y + r.h, w, h - r.y - r.h),
        ] {
            c.fill(a, 0x770b1726)
        }
        c.outline(r, false, 2., 0xff419bff);
        let badge = rect(r.x.min(w - 163), (r.y - 34).max(3), 160, 28);
        let (rw, rh) = if let Some((src, view)) = &self.original {
            let pixel = |a: i32, n: i32, b: i32, m: i32| ((a - b) as f64 * n as f64 / m as f64).round() as i32;
            (
                pixel(r.x + r.w, src.w, view.x, view.w) - pixel(r.x, src.w, view.x, view.w),
                pixel(r.y + r.h, src.h, view.y, view.h) - pixel(r.y, src.h, view.y, view.h),
            )
        } else {
            (r.w, r.h)
        };
        c.rounded(badge, 7, INK);
        c.text(&format!("{rw} × {rh}"), badge, 14, WHITE, true, true);
        if !self.guide || self.start.is_some() {
            return;
        }
        let bw = 782.min(w - 14);
        let x = (r.x + r.w - bw).clamp(7, (w - 7 - bw).max(7));
        let y = if r.y + r.h + 106 <= h {
            r.y + r.h + 6
        } else if r.y > 103 {
            r.y - 101
        } else {
            h - 101
        };
        c.card(rect(x, y, bw, 94));
        let step = (bw - 14) / 10;
        for (i, name) in TOOLS.iter().enumerate() {
            button(c, hits, Act::Mark(i), rect(x + 8 + i as i32 * step, y + 8, step - 3, 36), name, i == self.tool, hot)
        }
        for (i, col) in COLORS.iter().enumerate() {
            let r = rect(x + 13 + i as i32 * 26, y + 57, 20, 20);
            c.rounded(r, 10, if i == self.color { BLUE } else { HAIR });
            c.rounded(r.inset(3), 8, *col);
            hits.push((r, Act::Color(i)));
        }
        let step = (bw - 184) / 8;
        for (i, (act, name)) in [
            (Act::UndoMark, "撤销"),
            (Act::RedoMark, "重做"),
            (Act::Mark(10), "白板"),
            (Act::Save, "另存"),
            (Act::Scroll, "长截图"),
            (Act::Pin, "贴图"),
            (Act::Close, "取消"),
            (Act::Copy, "复制"),
        ]
        .into_iter()
        .enumerate()
        {
            if self.editing && act == Act::Scroll {
                continue;
            }
            let name = if self.pin_edit && act == Act::Copy { "应用" } else { name };
            button(
                c,
                hits,
                act,
                rect(x + 174 + i as i32 * step, y + 50, step - 3, 36),
                name,
                act == Act::Copy || i == 2 && self.white,
                hot,
            )
        }
        if !self.flash.is_empty() {
            let a = rect(x, y - 36, bw, 31);
            c.rounded(a, 8, INK);
            c.text(&self.flash, a, 14, WHITE, false, true)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn window_and_bounds() {
        let _rt = Runtime::start().unwrap();
        let mut ed = Editor::new(Canvas::new(640, 400).unwrap(), false);
        let picked = rect(10, 20, 100, 200);
        ed.candidates = vec![picked, ed.bounds()];
        ed.begin((44, 55), String::new());
        ed.end((44, 55));
        assert_eq!(ed.area, picked);
        ed.adjust(-200, -400, false);
        assert_eq!(ed.area, rect(0, 0, 100, 200));
        ed.adjust(1000, 600, true);
        assert_eq!(ed.area, ed.bounds());
        ed.adjust(-900, -600, true);
        assert_eq!(ed.area, rect(0, 0, 1, 1));
    }
    #[test]
    fn original_pixels() {
        let _g = Runtime::start().unwrap();
        let mut image = Canvas::new(1900, 1070).unwrap();
        image.clear(0xff456789);
        image.fill(rect(735, 29, 10, 55), 0xffbbaacc);
        let mut ed = Editor::existing(image, 950, 700).unwrap();
        let out = ed.export().unwrap();
        assert_eq!((out.w, out.h), (1900, 1070));
        assert_eq!(out.pixels()[35 * 1900 + 738], 0xffbbaacc);
        ed.begin((ed.area.x + 10, ed.area.y + 10), String::new());
        ed.end((ed.area.x + 80, ed.area.y + 75));
        let edited = ed.export().unwrap();
        assert_eq!(edited.area(), out.area());
        assert_ne!(edited.pixels(), out.pixels());
    }
    #[test]
    fn export_and_undo() {
        let _g = Runtime::start().unwrap();
        let mut img = Canvas::new(500, 350).unwrap();
        img.clear(WHITE);
        let mut e = Editor::new(img, false);
        e.begin((40, 25), String::new());
        e.end((240, 175));
        e.tool = 1;
        e.begin((60, 50), String::new());
        e.end((200, 145));
        let pic = e.export().unwrap();
        assert_eq!((pic.w, pic.h), (200, 150));
        assert!(pic.pixels().iter().any(|&v| v != WHITE));
        e.undo();
        assert!(e.export().unwrap().pixels().iter().all(|&p| p == WHITE));
        e.redo();
        assert!(e.drawn())
    }
}
