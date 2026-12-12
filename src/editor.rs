//! 截图标注在原始像素坐标中完成。保留操作记录而不为每步保存整张屏幕。
use crate::native::{self, HWND};
use crate::{
    desk::{button, Act, Hits},
    paint::*,
};
use std::{io, rc::Rc};
pub const TOOLS: [&str; 14] = [
    "选区",
    "矩形",
    "椭圆",
    "直线",
    "箭头",
    "画笔",
    "高亮",
    "文字",
    "马赛克",
    "模糊",
    "白板",
    "折线",
    "橡皮擦",
    "多边形",
];
const COLORS: [u32; 6] = [0xffe74d44, 0xff2973db, 0xff219563, 0xffedb12c, WHITE, 0xff202e3d];
#[derive(Clone)]
struct Mark {
    kind: usize,
    ink: u32,
    points: Vec<(i32, i32)>,
    size: i32,
    label: String,
    turn: i32,
    image: Option<Rc<Canvas>>,
}
impl Mark {
    fn bounds(&self) -> Area {
        let (x, y) = self.points[0];
        if self.kind == 7 {
            let size = 16 + self.size * 2;
            let (w, h) =
                (self.label.chars().count().min(500) as i32 * size, (size + 4) * self.label.lines().count() as i32);
            return match self.turn {
                90 => rect(x - h, y, h, w),
                180 => rect(x - w, y - h, w, h),
                270 => rect(x, y - w, h, w),
                _ => rect(x, y, w, h),
            };
        }
        let (mut l, mut t, mut r, mut b) = (x, y, x, y);
        for &(a, v) in &self.points {
            l = l.min(a);
            t = t.min(v);
            r = r.max(a);
            b = b.max(v)
        }
        rect(l, t, (r - l).max(1), (b - t).max(1))
    }
    fn contains(&self, x: i32, y: i32) -> bool {
        if !self.bounds().inset(-6).hit(x, y) {
            return false;
        }
        if !matches!(self.kind, 3..=6 | 11) {
            return true;
        }
        self.points.windows(2).any(|p| {
            let (a, b) = p[0];
            let (u, v) = ((p[1].0 - a) as f64, (p[1].1 - b) as f64);
            let (dx, dy) = ((x - a) as f64, (y - b) as f64);
            let t = ((dx * u + dy * v) / (u * u + v * v).max(1.)).clamp(0., 1.);
            (dx - u * t).hypot(dy - v * t) < (5 + self.size * if self.kind == 6 { 3 } else { 1 }) as f64
        })
    }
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
            5 | 11 => {
                if self.points.len() > 1 {
                    c.stroke(&self.points, thick, self.ink)
                }
            }
            13 => {
                if self.points.len() > 1 {
                    let mut points = self.points.clone();
                    points.push(a);
                    c.stroke(&points, thick, self.ink)
                }
            }
            14 => {
                if let Some(img) = &self.image {
                    c.blit(img, r)
                }
            }
            6 => c.stroke(&self.points, thick * 5., (self.ink & 0xffffff) | 0x68000000),
            7 => {
                if self.turn != 0 {
                    c.rotate_text(self.turn, a.0, a.1)
                }
                for (i, line) in self.label.lines().enumerate() {
                    let sz = 16 + self.size * 2;
                    let (x, y) = if self.turn != 0 { (0, 0) } else { a };
                    c.text(line, rect(x, y + i as i32 * (sz + 4), c.w.max(c.h), sz + 4), sz, self.ink, true, false)
                }
                if self.turn != 0 {
                    c.rotate_text(0, 0, 0)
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
                            let mut sums = [0i32; 4];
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
                                    p[start + j as usize * step] = ((sums[3] / n) as u32) << 24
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
    undo: Vec<Vec<Mark>>,
    redo: Vec<Vec<Mark>>,
    selected: Option<usize>,
    moving: Option<(usize, Mark)>,
    pub lens: bool,
    pub pick_only: bool,
    pub elements: bool,
    pub screen: Area,
    pub parents: Vec<HWND>,
    pub pointer_image: Option<(Area, Canvas)>,
    pub show_pointer: bool,
    pub history_label: String,
    pub file_mode: bool,
    changed: bool,
    // 位图操作会重建预览。单独保留首次框选的屏幕坐标，防止误认成历史图片。
    capture_region: Option<[i32; 4]>,
    previous: Vec<Canvas>,
    forward: Vec<Canvas>,
    pristine: Option<Canvas>,
    pub comparing: bool,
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
            redo: vec![],
            selected: None,
            moving: None,
            lens: false,
            pick_only: false,
            elements: false,
            screen: Area::default(),
            parents: vec![],
            pointer_image: None,
            show_pointer: false,
            history_label: String::new(),
            file_mode: false,
            changed: false,
            capture_region: None,
            previous: vec![],
            forward: vec![],
            pristine: None,
            comparing: false,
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
        let Some((i, &parent)) = self.candidates.iter().enumerate().find(|(_, a)| a.hit(p.0, p.1)) else {
            return Area::default();
        };
        if self.elements {
            if let Some(&h) = self.parents.get(i) {
                return native::child_bounds(h, self.screen, p, parent);
            }
        }
        parent
    }
    /// 返回原始截图的物理像素位置。文件、历史记录和贴图不会改变显示器的选区记忆。
    pub fn region(&self) -> Option<[i32; 4]> {
        let r = self.area;
        self.capture_region.or_else(|| (!self.editing).then_some([r.x, r.y, r.w, r.h]))
    }
    /// 方向键移动已选标注或选区，Ctrl 和 Shift 分别向外、向内移动相应的边。
    pub fn nudge(&mut self, dx: i32, dy: i32, ctrl: bool, shift: bool, alt: bool) {
        if alt || self.area.w == 0 || self.area.h == 0 {
            self.pointer =
                ((self.pointer.0 + dx).clamp(0, self.source.w - 1), (self.pointer.1 + dy).clamp(0, self.source.h - 1));
            self.lens = true;
        } else if ctrl != shift {
            let step = if ctrl { 1 } else { -1 };
            let a = self.area;
            let b = self.bounds();
            let x = (a.x + dx.min(0) * step).clamp(b.x, a.x + a.w - 1);
            let y = (a.y + dy.min(0) * step).clamp(b.y, a.y + a.h - 1);
            let right = (a.x + a.w + dx.max(0) * step).clamp(x + 1, b.x + b.w);
            let bottom = (a.y + a.h + dy.max(0) * step).clamp(y + 1, b.y + b.h);
            self.area = rect(x, y, right - x, bottom - y)
        } else if let Some(i) = self.selected {
            self.start = Some((0, 0));
            self.moving = Some((i, self.marks[i].clone()));
            self.end((dx, dy))
        } else {
            self.adjust(dx, dy)
        }
    }
    fn adjust(&mut self, dx: i32, dy: i32) {
        let b = self.bounds();
        if self.area.w == 0 || self.area.h == 0 {
            return;
        }
        let a = &mut self.area;
        a.x = (a.x + dx).clamp(b.x, b.x + b.w - a.w);
        a.y = (a.y + dy).clamp(b.y, b.y + b.h - a.h);
    }
    pub fn drawn(&self) -> bool {
        self.white || !self.marks.is_empty() || self.pending.is_some() || self.changed
    }
    pub fn recall(&mut self, previous: Option<[i32; 4]>) {
        let Some([x, y, w, h]) = previous else {
            self.flash = "此屏幕还没有完成过截图".into();
            return;
        };
        if x >= 0
            && y >= 0
            && w > 0
            && h > 0
            && x.saturating_add(w) <= self.source.w
            && y.saturating_add(h) <= self.source.h
        {
            self.area = rect(x, y, w, h);
            self.guide = true;
            self.flash.clear()
        } else {
            self.flash = "显示范围已变化，请重新框选".into()
        }
    }
    fn remember(&mut self) {
        if self.undo.len() >= 48 {
            self.undo.remove(0);
        }
        self.undo.push(self.marks.clone());
        self.redo.clear();
        self.forward.clear()
    }
    pub fn undo(&mut self) {
        self.selected = None;
        self.moving = None;
        if self.pending.take().is_some() {
            self.start = None;
            return;
        }
        if let Some(v) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.marks, v))
        }
    }
    pub fn redo(&mut self) {
        self.selected = None;
        if let Some(v) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.marks, v))
        }
    }
    pub fn finish_line(&mut self) -> bool {
        if !self.pending.as_ref().is_some_and(|m| matches!(m.kind, 11 | 13)) {
            return false;
        }
        let m = self.pending.take().unwrap();
        self.start = None;
        if m.points.len() >= if m.kind == 13 { 3 } else { 2 } {
            self.remember();
            self.marks.push(m)
        }
        true
    }
    pub fn choose(&mut self, tool: usize) {
        self.finish_line();
        self.selected = None;
        self.tool = tool;
        self.flash.clear();
        if matches!(tool, 11 | 13) {
            self.flash = "单击添加顶点，双击或 Enter 完成".into()
        }
    }
    pub fn recolor(&mut self, color: usize) {
        self.color = color;
        if let Some(i) = self.selected {
            self.remember();
            self.marks[i].ink = COLORS[color]
        }
    }
    pub fn remove_selected(&mut self) -> bool {
        if let Some(i) = self.selected.take() {
            self.remember();
            self.marks.remove(i);
            return true;
        }
        false
    }
    pub fn deselect(&mut self) -> bool {
        self.finish_line() || self.selected.take().is_some()
    }
    pub fn rotate_label(&mut self) {
        if let Some(i) = self.selected.filter(|&i| self.marks[i].kind == 7) {
            self.remember();
            self.marks[i].turn = (self.marks[i].turn + 90) % 360
        } else {
            self.flash = "请用选区工具选中文字".into()
        }
    }
    pub fn insert(&mut self, img: Canvas) {
        let r = self.area.inset(4);
        if r.w <= 0 || r.h <= 0 {
            return;
        }
        let box_ = rect(0, 0, r.w.min(img.w), r.h.min(img.h)).fit(img.w, img.h);
        let x = r.x + (r.w - box_.w) / 2;
        let y = r.y + (r.h - box_.h) / 2;
        self.remember();
        self.marks.push(Mark {
            kind: 14,
            ink: 0,
            size: 1,
            points: vec![(x, y), (x + box_.w, y + box_.h)],
            label: String::new(),
            turn: 0,
            image: Some(Rc::new(img)),
        });
        self.tool = 0;
        self.selected = Some(self.marks.len() - 1)
    }
    pub fn preset(&mut self, w: i32, h: i32) {
        let b = self.bounds();
        if w < 1 || h < 1 || w > b.w || h > b.h {
            self.flash = "所选尺寸超出当前画面".into();
            return;
        }
        self.area = rect(self.area.x.clamp(b.x, b.x + b.w - w), self.area.y.clamp(b.y, b.y + b.h - h), w, h);
        self.guide = true;
        self.flash.clear()
    }
    pub fn busy(&self) -> bool {
        self.start.is_some()
    }
    pub fn cancel_drag(&mut self) {
        if let Some((i, m)) = self.moving.take() {
            self.marks[i] = m
        }
        self.start = None;
        self.pending = None;
        self.guide = true;
    }
    pub fn begin(&mut self, pos: (i32, i32), label: String) {
        if !self.bounds().hit(pos.0, pos.1) {
            return;
        }
        self.flash.clear();
        self.selected = None;
        if matches!(self.tool, 0 | 12) && self.area.hit(pos.0, pos.1) {
            if let Some(i) = self.marks.iter().rposition(|m| m.contains(pos.0, pos.1)) {
                if self.tool == 12 {
                    self.selected = Some(i);
                    self.remove_selected();
                    return;
                }
                self.start = Some(pos);
                self.moving = Some((i, self.marks[i].clone()));
                self.selected = Some(i);
                return;
            }
        }
        if self.tool == 12 {
            return;
        }
        if matches!(self.tool, 11 | 13) && self.area.hit(pos.0, pos.1) {
            let m = self.pending.get_or_insert_with(|| Mark {
                kind: self.tool,
                ink: COLORS[self.color],
                size: self.size,
                points: vec![],
                label: String::new(),
                turn: 0,
                image: None,
            });
            if m.points.last() != Some(&pos) {
                m.points.push(pos)
            }
            return;
        }
        self.finish_line();
        self.start = Some(pos);
        if self.tool == 0 || !self.area.hit(pos.0, pos.1) {
            self.tool = 0;
            self.area = Area::default();
            self.guide = false;
            return;
        }
        self.pending = Some(Mark {
            kind: self.tool,
            ink: COLORS[self.color],
            points: vec![pos],
            size: self.size,
            label,
            turn: 0,
            image: None,
        });
        if self.tool == 7 {
            self.end(pos)
        }
    }
    pub fn drag(&mut self, (x, y): (i32, i32)) {
        let Some(a) = self.start else { return };
        if let Some((i, original)) = &self.moving {
            let b = original.bounds();
            let r = self.bounds();
            let dx = (x - a.0).clamp((r.x - b.x).min(0), (r.x + r.w - b.x - b.w).max(0));
            let dy = (y - a.1).clamp((r.y - b.y).min(0), (r.y + r.h - b.y - b.h).max(0));
            self.marks[*i].points = original.points.iter().map(|&(px, py)| (px + dx, py + dy)).collect();
            return;
        }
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
        if self.start.is_none() {
            return;
        }
        self.drag(p);
        if let Some((i, old)) = self.moving.take() {
            if self.marks[i].points != old.points {
                let new = std::mem::replace(&mut self.marks[i], old);
                self.remember();
                self.marks[i] = new;
            }
            self.start = None;
            return;
        }
        if self.start.is_some() && self.pending.is_none() && self.area.w < 3 && self.area.h < 3 && !self.editing {
            self.area = self.suggested(p);
        }
        self.start = None;
        self.guide = true;
        if let Some(m) = self.pending.take() {
            if m.points.len() > 1 || !m.label.is_empty() {
                self.remember();
                self.marks.push(m);
                self.selected = Some(self.marks.len() - 1)
            }
        }
    }
    pub fn dirty(&self) -> bool {
        self.drawn() || self.editing && self.area != self.bounds()
    }
    pub fn current_size(&self) -> (i32, i32) {
        let r = self.area;
        if let Some((src, view)) = &self.original {
            let pixel = |a: i32, n: i32, b: i32, m: i32| ((a - b) as f64 * n as f64 / m as f64).round() as i32;
            (
                pixel(r.x + r.w, src.w, view.x, view.w) - pixel(r.x, src.w, view.x, view.w),
                pixel(r.y + r.h, src.h, view.y, view.h) - pixel(r.y, src.h, view.y, view.h),
            )
        } else {
            (r.w, r.h)
        }
    }
    /// 普通标注用矢量记录，改变图像尺寸或像素时才保留位图快照，并限制总内存。
    fn replace(&mut self, output: Canvas) -> io::Result<()> {
        let mut next = Self::existing(output, self.source.w, self.source.h)?;
        next.previous = std::mem::take(&mut self.previous);
        next.forward = std::mem::take(&mut self.forward);
        next.pristine = self.pristine.take();
        next.pin_edit = self.pin_edit;
        next.file_mode = self.file_mode;
        next.capture_region = self.region();
        next.changed = next.pristine.as_ref().is_none_or(|before| {
            let after = &next.original.as_ref().unwrap().0;
            before.area() != after.area() || before.pixels() != after.pixels()
        });
        next.history_label = std::mem::take(&mut self.history_label);
        *self = next;
        Ok(())
    }
    pub fn bitmap_undo(&mut self, redo: bool) -> io::Result<()> {
        if redo && !self.redo.is_empty() {
            self.redo();
            return Ok(());
        }
        if !redo && (!self.undo.is_empty() || self.pending.is_some()) {
            self.undo();
            return Ok(());
        }
        let stack = if redo { &mut self.forward } else { &mut self.previous };
        if let Some(prev) = stack.pop() {
            let now = self.export()?;
            if redo {
                self.previous.push(now)
            } else {
                self.forward.push(now)
            }
            self.replace(prev)?;
        }
        Ok(())
    }
    pub fn transform(&mut self, mode: usize, a: i32, b: i32) -> io::Result<()> {
        self.finish_line();
        let input = self.export()?;
        let out = match mode {
            0..=3 => input.rotate(mode as u8)?,
            4 => {
                if a <= 0 || b <= 0 || a as u64 * b as u64 > 24_000_000 {
                    return Err(io::Error::other("尺寸超过 2400 万像素"));
                }
                let mut target = Canvas::new(a, b)?;
                target.smoothing(true);
                target.blit(&input, target.area());
                target
            }
            5..=13 => {
                let mut target = input.crop(input.area())?;
                if mode == 13 {
                    let m = Mark {
                        points: vec![(0, 0), (input.w, input.h)],
                        ink: 0,
                        label: String::new(),
                        size: a.clamp(1, 20),
                        kind: 9,
                        turn: 0,
                        image: None,
                    };
                    m.draw(&mut target);
                } else {
                    for p in target.data() {
                        let alpha = *p >> 24;
                        if alpha == 0 {
                            continue;
                        }
                        let [r, g, b] = [16, 8, 0].map(|k| ((*p >> k) & 255) as f32 * 255. / alpha as f32);
                        let y = r * 0.299 + g * 0.587 + b * 0.114;
                        let apply = |v: f32| match mode {
                            5 => v + 2.55 * a as f32,
                            6 => (v - 127.5) * (1. + a as f32 / 100.) + 127.5,
                            7 => y + (v - y) * (1. + a as f32 / 100.),
                            8 => y,
                            9 => 255. - v,
                            10 => {
                                if y > 128. {
                                    255.
                                } else {
                                    0.
                                }
                            }
                            _ => v,
                        };
                        let rgb = match mode {
                            11 => [
                                r * 0.393 + g * 0.769 + b * 0.189,
                                r * 0.349 + g * 0.686 + b * 0.168,
                                r * 0.272 + g * 0.534 + b * 0.131,
                            ],
                            12 => [r + 18., g + 4., b - 14.],
                            _ => [r, g, b].map(apply),
                        };
                        let [r, g, b] = rgb.map(|v| (v.clamp(0., 255.) * alpha as f32 / 255.).round() as u32);
                        *p = (alpha << 24) | (r << 16) | (g << 8) | b;
                    }
                }
                target
            }
            14 => {
                let Some(src) = self.pristine.as_ref().or_else(|| self.original.as_ref().map(|v| &v.0)) else {
                    return Ok(());
                };
                src.crop(src.area())?
            }
            _ => return Ok(()),
        };
        if self.pristine.is_none() {
            self.pristine = Some(if let Some((original, _)) = &self.original {
                original.crop(original.area())?
            } else {
                self.source.crop(self.area)?
            })
        }
        self.forward.clear();
        self.previous.push(input);
        while self.previous.len() > 1 && self.previous.iter().map(|v| v.w as u64 * v.h as u64).sum::<u64>() > 24_000_000
        {
            self.previous.remove(0);
        }
        self.replace(out)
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
            if self.marks.is_empty() && !self.white {
                return src.crop(crop);
            }
            let mut canvas = src.crop(src.area())?;
            if self.white {
                canvas.fill(crop, WHITE)
            }
            for mark in &self.marks {
                let mut m = mark.clone();
                m.points = mark.points.iter().copied().map(point).collect();
                // 字号包含固定的 16 像素基数，导出时基数也要按原图放大。
                let base = if mark.kind == 7 { 8 } else { 0 };
                m.size = (((mark.size + base) as f64 * rx).round() as i32 - base).max(1);
                m.draw(&mut canvas);
            }
            return canvas.crop(crop);
        }
        if !self.drawn() && !self.show_pointer {
            return self.source.crop(self.area);
        }
        let mut c = self.source.crop(self.source.area())?;
        self.apply(&mut c);
        c.crop(self.area)
    }
    fn apply(&self, c: &mut Canvas) {
        if self.show_pointer {
            if let Some((r, img)) = &self.pointer_image {
                c.blit(img, *r)
            }
        }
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
        if self.comparing {
            if let Some(img) = self.pristine.as_ref().or_else(|| self.original.as_ref().map(|v| &v.0)) {
                c.clear(INK);
                c.blit(img, c.area().inset(20).fit(img.w, img.h));
            }
            return;
        }
        self.apply(c);
        let (w, h) = (c.w, c.h);
        if let Some(i) = self.selected {
            c.outline(self.marks[i].bounds().inset(-3), false, 1., 0xff388ad7)
        }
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
            let msg = if !self.flash.is_empty() {
                self.flash.as_str()
            } else if self.elements {
                "控件识别    Tab 切换窗口    拖动框选    Esc 取消"
            } else {
                "单击窗口    Tab 选控件    拖动框选    C 取色    Esc 取消"
            };
            c.text(msg, hint, 16, WHITE, true, true);
            if self.lens {
                draw_lens(c, &self.source, self.pointer);
                return;
            }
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
        if self.lens {
            draw_lens(c, &self.source, self.pointer)
        }
        c.outline(r, false, 2., 0xff419bff);
        let badge = rect(r.x.min(w - 163), (r.y - 34).max(3), 160, 28);
        let (rw, rh) = self.current_size();
        c.rounded(badge, 7, INK);
        c.text(&format!("{rw} × {rh}"), badge, 14, WHITE, true, true);
        if !self.guide || self.start.is_some() {
            return;
        }
        let bw = 960.min(w - 14);
        let x = (r.x + r.w - bw).clamp(7, (w - 7 - bw).max(7));
        let y = if r.y + r.h + 106 <= h {
            r.y + r.h + 6
        } else if r.y > 103 {
            r.y - 101
        } else {
            h - 101
        };
        c.card(rect(x, y, bw, 94));
        let step = (bw - 14) / TOOLS.len() as i32;
        for (i, name) in TOOLS.iter().enumerate() {
            button(
                c,
                hits,
                Act::Mark(i),
                rect(x + 8 + i as i32 * step, y + 8, step - 3, 36),
                name,
                i == self.tool || i == 10 && self.white,
                hot,
            )
        }
        for (i, col) in COLORS.iter().enumerate() {
            let r = rect(x + 13 + i as i32 * 26, y + 57, 20, 20);
            c.rounded(r, 10, if i == self.color { BLUE } else { HAIR });
            c.rounded(r.inset(3), 8, *col);
            hits.push((r, Act::Color(i)));
        }
        let step = (bw - 184) / 10;
        for (i, (act, name)) in [
            (Act::UndoMark, "撤销"),
            (Act::RedoMark, "重做"),
            (Act::Size, "尺寸"),
            (Act::More, "更多"),
            (Act::Tool(1), "调色"),
            (Act::Save, "另存"),
            (Act::Scroll, "长截图"),
            (Act::Pin, "贴图"),
            (Act::Close, "取消"),
            (Act::Copy, "复制"),
        ]
        .into_iter()
        .enumerate()
        {
            let (act, name) = if self.editing && act == Act::Scroll { (Act::Tool(2), "滤镜") } else { (act, name) };
            let (act, name) = if self.file_mode && act == Act::Copy { (Act::Finish, "完成") } else { (act, name) };
            let name = if self.pin_edit && act == Act::Copy { "应用" } else { name };
            button(
                c,
                hits,
                act,
                rect(x + 174 + i as i32 * step, y + 50, step - 3, 36),
                name,
                matches!(act, Act::Copy | Act::Finish),
                hot,
            )
        }
        if !self.flash.is_empty() || !self.history_label.is_empty() {
            let a = rect(x, if y >= 40 { y - 36 } else { y + 95 }, bw, 31);
            c.rounded(a, 8, INK);
            c.text(if self.flash.is_empty() { &self.history_label } else { &self.flash }, a, 14, WHITE, false, true)
        }
    }
}
pub fn draw_lens(c: &mut Canvas, source: &Canvas, (x, y): (i32, i32)) {
    if !source.area().hit(x, y) {
        return;
    }
    let a = rect(
        if x + 180 < c.w { x + 17 } else { (x - 172).max(0) },
        if y + 207 < c.h { y + 17 } else { (y - 204).max(0) },
        155,
        187,
    );
    c.rounded(a, 9, INK);
    let pixels = source.pixels();
    for j in -6..=6 {
        for i in -6..=6 {
            let k = (y + j).clamp(0, source.h - 1) * source.w + (x + i).clamp(0, source.w - 1);
            c.fill(rect(a.x + 6 + (i + 6) * 11, a.y + 6 + (j + 6) * 11, 10, 10), pixels[k as usize])
        }
    }
    c.outline(rect(a.x + 71, a.y + 71, 12, 12), false, 2., 0xffed5656);
    let col = pixels[(y * source.w + x) as usize] & 0xffffff;
    c.text(&format!("#{col:06X} · {x}, {y}"), rect(a.x + 1, a.y + 149, 153, 33), 12, WHITE, true, true)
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
        ed.adjust(-200, -400);
        assert_eq!(ed.area, rect(0, 0, 100, 200));
        ed.nudge(1000, 600, true, false, false);
        assert_eq!(ed.area, ed.bounds());
        ed.nudge(900, 600, false, true, false);
        assert_eq!(ed.area, rect(0, 0, 1, 1));
    }
    #[test]
    fn region_and_filter_undo() {
        let _g = Runtime::start().unwrap();
        let mut img = Canvas::new(480, 300).unwrap();
        img.clear(WHITE);
        let mut e = Editor::new(img, false);
        e.area = rect(12, 20, 120, 80);
        e.nudge(-1, 0, true, false, false);
        e.nudge(0, 1, false, true, false);
        assert_eq!(e.area, rect(11, 20, 121, 79));
        e.nudge(0, 1, false, false, true);
        assert_eq!(e.pointer, (0, 1));
        e.transform(0, 0, 0).unwrap();
        assert_eq!(e.region(), Some([11, 20, 121, 79]));
        assert_eq!(e.current_size(), (79, 121));
        e.bitmap_undo(false).unwrap();
        assert_eq!(e.current_size(), (121, 79));
        assert!(!e.dirty());
        e.bitmap_undo(true).unwrap();
        assert!(e.dirty());
        assert!(e.transform(4, 6400, 6400).is_err());
        assert_eq!(e.current_size(), (79, 121));
    }
    #[test]
    fn transparent_effects_and_reset() {
        let _g = Runtime::start().unwrap();
        let mut img = Canvas::new(48, 32).unwrap();
        img.data().fill(0x80204060);
        let mut e = Editor::existing(img, 640, 400).unwrap();
        for mode in 5..=13 {
            e.transform(mode, 8, 0).unwrap();
            assert!(e.export().unwrap().pixels().iter().all(|p| p >> 24 == 128));
        }
        e.transform(14, 0, 0).unwrap();
        assert!(!e.dirty());
        assert_eq!(e.export().unwrap().pixels()[0], 0x80204060);
        assert_eq!(e.region(), None)
    }
    #[test]
    fn annotations_and_eraser() {
        let _g = Runtime::start().unwrap();
        let mut e = Editor::existing(Canvas::new(240, 160).unwrap(), 640, 480).unwrap();
        let x = e.area.x + 10;
        let y = e.area.y + 10;
        e.choose(11);
        for p in [(x, y), (x + 50, y), (x + 50, y + 40)] {
            e.begin(p, String::new());
            e.end(p)
        }
        assert!(e.finish_line());
        assert_eq!(e.marks[0].points.len(), 3);
        e.choose(12);
        e.begin((x + 8, y), String::new());
        assert!(!e.drawn());
        e.undo();
        assert!(e.drawn());
        e.choose(7);
        e.begin((x + 80, y + 40), "校对".into());
        e.rotate_label();
        e.recolor(2);
        e.nudge(1, 0, false, false, false);
        assert_eq!(e.marks[1].points[0], (x + 81, y + 40));
        assert_eq!(e.marks[1].turn, 90);
        assert_eq!(e.marks[1].ink, COLORS[2]);
        let mut pic = Canvas::new(20, 20).unwrap();
        pic.clear(0xff00ff00);
        e.insert(pic);
        assert_eq!(e.export().unwrap().pixels()[80 * 240 + 120], 0xff00ff00);
        assert!(e.remove_selected());
        e.undo();
        assert_eq!(e.marks.len(), 3);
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
