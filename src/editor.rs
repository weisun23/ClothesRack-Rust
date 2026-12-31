//! 截图标注在原始像素坐标中完成。保留操作记录而不为每步保存整张屏幕。
mod project;
use crate::native::{self, HWND};
use crate::{
    desk::{button, Act, Hits},
    paint::*,
};
pub(crate) use project::{watermark, Stamp};
use std::{io, rc::Rc};
const COLORS: [u32; 6] = [0xffe74d44, 0xff2973db, 0xff219563, 0xffedb12c, WHITE, 0xff202e3d];
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Mark {
    kind: usize,
    ink: u32,
    points: Vec<(i32, i32)>,
    size: i32,
    label: String,
    bold: bool,
    stroke: usize,
    turn: i32,
    #[serde(default)]
    group: u32,
    #[serde(skip)]
    image: Option<Rc<Canvas>>,
}
impl Mark {
    fn bounds(&self) -> Area {
        let (x, y) = self.points[0];
        if self.kind == 15 {
            let d = 2 * self.size;
            return rect(x - self.size, y - self.size, d, d);
        }
        if self.kind == 7 {
            let size = 16 + self.size * 2;
            let (w, h) = (
                self.label
                    .lines()
                    .map(|l| l.chars().take(500).map(|c| if c.is_ascii() { size * 3 / 5 } else { size }).sum())
                    .max()
                    .unwrap_or(size),
                (size + 4) * self.label.lines().count().min(256) as i32,
            );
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
            17..=19 => self.focus(c, r),
            16 => {
                // 直接覆写全部像素，避免抗锯齿和透明边缘使被遮挡的内容残留。
                let stride = c.w as usize;
                let (left, right) = (r.x.clamp(0, c.w) as usize, (r.x + r.w).clamp(0, c.w) as usize);
                let rows = r.y.clamp(0, c.h)..(r.y + r.h).clamp(0, c.h);
                let pixels = c.data();
                for y in rows {
                    let n = y as usize * stride;
                    pixels[n + left..n + right].fill(0xff192030)
                }
            }
            15 => {
                let circle = self.bounds();
                let radius = self.size;
                let rgb = self.ink;
                let light = ((rgb >> 16) & 255) * 299 + ((rgb >> 8) & 255) * 587 + (rgb & 255) * 114 > 152000;
                c.rounded(circle.inset(-1), radius + 1, if light { INK } else { WHITE });
                c.rounded(circle, radius, rgb);
                let font = (radius * 2 / (self.label.len() as i32).max(2)).max(6);
                c.text(&self.label, circle, font, if light { INK } else { WHITE }, true, true);
            }
            1 | 2 => c.outline(r, self.kind == 2, thick, self.ink),
            3 | 4 => {
                c.pen_stroke(&[a, b], thick, self.ink, self.stroke);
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
                    c.pen_stroke(&self.points, thick, self.ink, self.stroke)
                }
            }
            13 => {
                if self.points.len() > 1 {
                    let mut points = self.points.clone();
                    points.push(a);
                    c.pen_stroke(&points, thick, self.ink, self.stroke)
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
                    c.literal(
                        line,
                        rect(x, y + i as i32 * (sz + 4), c.w.max(c.h), sz + 4),
                        sz,
                        self.ink,
                        self.bold,
                        false,
                    )
                }
                if self.turn != 0 {
                    c.rotate_text(0, 0, 0)
                }
            }
            8 | 9 => {
                // 裁剪后部分遮挡笔迹可能落在画布外，只处理交集内的像素。
                let left = r.x.clamp(0, c.w);
                let top = r.y.clamp(0, c.h);
                let r = rect(left, top, (r.x + r.w).clamp(left, c.w) - left, (r.y + r.h).clamp(top, c.h) - top);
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
/// 相邻标注共用不可变的底图。撤销只替换引用，避免每画一笔都复制全屏像素。
struct Step {
    source: Rc<Canvas>,
    original: Option<(Rc<Canvas>, Area)>,
    area: Area,
    marks: Vec<Mark>,
    white: bool,
    selected: Option<usize>,
    picked_marks: Vec<usize>,
    changed: bool,
    capture_region: Option<[i32; 4]>,
    show_pointer: bool,
}
/// 预览基于当前选区的缩略图。始终从相同底图计算，避免反复拖动导致颜色漂移。
struct Preview {
    mode: usize,
    value: i32,
    base: Canvas,
    result: Canvas,
}
const EFFECTS: [&str; 9] = ["亮度", "对比度", "饱和度", "黑白", "反相", "高对比", "复古", "暖色", "模糊"];
pub const BAR_NAMES: [&str; 33] = [
    "选区",
    "矩形",
    "椭圆",
    "箭头",
    "画笔",
    "文字",
    "马赛克",
    "更多",
    "撤销",
    "重做",
    "长截图 / 调色",
    "钉图",
    "另存为",
    "直线",
    "高亮",
    "模糊",
    "折线",
    "多边形",
    "橡皮擦",
    "白板",
    "选区尺寸",
    "调色 / 滤镜",
    "插入图片",
    "旋转",
    "翻转",
    "调整输出尺寸",
    "快速保存",
    "打印",
    "恢复原图",
    "滤镜",
    "吸管取色",
    "自动序号",
    "选区提字",
];
/// 原有工具编号保持不变，绘制和折叠菜单统一按此映射，防止排序后点错工具。
pub fn bar_action(id: usize, editing: bool) -> Act {
    match id {
        0..=6 => Act::Mark([0, 1, 2, 4, 5, 7, 8][id]),
        7 => Act::More,
        8 => Act::UndoMark,
        9 => Act::RedoMark,
        10 => {
            if editing {
                Act::Tool(1)
            } else {
                Act::Scroll
            }
        }
        11 => Act::Pin,
        12 => Act::Save,
        13..=19 => Act::Mark([3, 6, 9, 11, 13, 12, 10][id - 13]),
        20 => Act::Size,
        21 => {
            if editing {
                Act::Tool(2)
            } else {
                Act::Tool(1)
            }
        }
        22 => Act::Tool(4),
        23 => Act::Tool(5),
        24 => Act::Tool(7),
        25 => Act::Tool(3),
        26 => Act::Quick,
        27 => Act::Print,
        28 => Act::Reset,
        29 => Act::Tool(2),
        30 => Act::Eyedropper,
        31 => Act::Mark(15),
        32 => Act::Ocr,
        _ => Act::None,
    }
}
/// 按用户偏好生成剪贴板文字，灰阶像素使用 0 度色相。
pub fn color_value(col: u32, format: usize) -> String {
    let (red, green, blue) = ((col >> 16) & 255, (col >> 8) & 255, col & 255);
    if format == 0 {
        return format!("#{:06X}", col & 0xffffff);
    }
    if format == 1 {
        return format!("rgb({red}, {green}, {blue})");
    }
    let (r, g, b) = (red as f32 / 255., green as f32 / 255., blue as f32 / 255.);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let hue = if d == 0. {
        0.
    } else if max == r {
        ((g - b) / d).rem_euclid(6.)
    } else if max == g {
        (b - r) / d + 2.
    } else {
        (r - g) / d + 4.
    };
    let h = (hue * 60.).round() as i32 % 360;
    let light = (max + min) / 2.;
    let sat = if d == 0. {
        0.
    } else if format == 2 {
        d / (1. - (2. * light - 1.).abs())
    } else {
        d / max
    };
    format!(
        "{}({h}, {:.1}%, {:.1}%)",
        if format == 2 { "hsl" } else { "hsv" },
        100. * sat,
        100. * if format == 2 { light } else { max }
    )
}
pub struct Editor {
    pub compact: bool,
    pub format: usize,
    pub custom: Option<u32>,
    pub recent: Vec<u32>,
    pub bar_order: Vec<usize>,
    pub bar_position: Option<(i32, i32)>,
    pub bar_drag: Option<(i32, i32)>,
    /// 拖动中的工具编号和候选落点，松手前不改工具顺序。
    pub tool_drag: Option<(usize, Option<usize>)>,
    pub crosshair: bool,
    pub magnify: bool,
    pub dark: bool,
    preview: Option<Preview>,
    pub source: Rc<Canvas>,
    pub area: Area,
    pub tool: usize,
    pub color: usize,
    pub size: i32,
    bold: bool,
    stroke: usize,
    // 各类工具分别保留本次编辑的宽度，调大文字不影响下一次画线。
    widths: [i32; 14],
    badge_size: i32,
    pub white: bool,
    pub editing: bool,
    pub guide: bool,
    start: Option<(i32, i32)>,
    marks: Vec<Mark>,
    undo: Vec<Step>,
    redo: Vec<Step>,
    // 边缘为 -1 或 1，零表示保持该轴不动。两轴均为零时整体移动。
    region_drag: Option<(Area, i32, i32)>,
    mark_resize: Option<(i32, i32)>,
    selected: Option<usize>,
    picked_marks: Vec<usize>,
    moving: Option<(usize, Mark)>,
    companions: Vec<(usize, Mark)>,
    band: Option<(i32, i32)>,
    pub temporary_tool: Option<usize>,
    pub lens: bool,
    pub pick_only: bool,
    pub ruler: bool,
    pub measuring: Option<((i32, i32), (i32, i32))>,
    /// 吸管在现有选区内取色一次，保留选区和当前标注工具。
    pub eyedropper: bool,
    /// 取色反馈单独绘制，不受文字提醒开关影响，也不进入导出图。
    pub picked: Option<(u32, String, bool)>,
    /// 从长截图入口开始时，首次有效框选后直接切换到滚动采集。
    pub scroll_pick: bool,
    pub elements: bool,
    pub regions: Vec<Area>,
    pub region_at: Option<(i32, i32)>,
    pub region_index: usize,
    cell: Option<Area>,
    // 繁忙的辅助功能提供程序可能延迟返回。只允许一个任务，像素识别独立工作。
    probe: Option<std::thread::JoinHandle<Vec<Area>>>,
    probe_at: (i32, i32),
    probe_ticks: u8,
    pub screen: Area,
    pub parents: Vec<HWND>,
    pub pointer_image: Option<(Area, Canvas)>,
    pub show_pointer: bool,
    pub history_label: String,
    pub history_path: Option<String>,
    pub file_mode: bool,
    /// 仅批注模式使用。工程文件和恢复草稿均不包含待处理的本地路径。
    pub batch: Vec<String>,
    pub long_mode: bool,
    changed: bool,
    // 位图操作会重建预览。单独保留首次框选的屏幕坐标，防止误认成历史图片。
    capture_region: Option<[i32; 4]>,
    pristine: Option<Rc<Canvas>>,
    pub comparing: bool,
    pending: Option<Mark>,
    pub pointer: (i32, i32),
    pub flash: String,
    pub parts: Vec<Canvas>,
    original: Option<(Rc<Canvas>, Area)>,
    pub pin_edit: bool,
    pub candidates: Vec<Area>,
}
impl Editor {
    pub fn new(source: Canvas, editing: bool) -> Self {
        let area = if editing { source.area() } else { Area::default() };
        Self {
            bar_order: crate::model::default_toolbar(),
            bar_position: None,
            bar_drag: None,
            tool_drag: None,
            crosshair: true,
            magnify: true,
            dark: false,
            preview: None,
            source: Rc::new(source),
            region_drag: None,
            mark_resize: None,
            area,
            tool: if editing { 1 } else { 0 },
            color: 0,
            compact: false,
            format: 0,
            custom: None,
            recent: vec![],
            size: 3,
            bold: true,
            stroke: 0,
            widths: [3; 14],
            badge_size: 16,
            editing,
            white: false,
            guide: true,
            start: None,
            marks: vec![],
            undo: vec![],
            redo: vec![],
            selected: None,
            moving: None,
            picked_marks: vec![],
            companions: vec![],
            band: None,
            temporary_tool: None,
            lens: false,
            pick_only: false,
            ruler: false,
            measuring: None,
            eyedropper: false,
            picked: None,
            scroll_pick: false,
            elements: false,
            regions: vec![],
            region_at: None,
            region_index: 0,
            cell: None,
            probe: None,
            probe_at: (0, 0),
            probe_ticks: 0,
            screen: Area::default(),
            parents: vec![],
            pointer_image: None,
            show_pointer: false,
            history_label: String::new(),
            history_path: None,
            file_mode: false,
            batch: Vec::new(),
            long_mode: false,
            changed: false,
            capture_region: None,
            pristine: None,
            comparing: false,
            pending: None,
            pointer: (0, 0),
            flash: String::new(),
            parts: Vec::new(),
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
        ed.original = Some((Rc::new(original), view));
        Ok(ed)
    }
    pub fn configure(&mut self, state: &crate::model::State) {
        self.dark = native::dark_mode(state.appearance);
        self.crosshair = state.crosshair;
        self.magnify = state.lens;
        self.bar_order = state.toolbar.clone();
        self.compact = state.compact_tools;
        self.format = state.pick_format;
        self.custom = state.pen_custom;
        self.recent = state.recent_colors.clone();
        self.widths = state.pen_widths;
        self.badge_size = state.badge_size;
        self.size = self.widths.get(self.tool).copied().unwrap_or(self.badge_size);
        self.bold = state.text_bold;
        self.stroke = state.stroke_style;
        self.color = state.pen_color.min(COLORS.len() - 1);
    }
    pub fn save_style(&self, state: &mut crate::model::State) -> bool {
        if state.toolbar == self.bar_order
            && state.pen_widths == self.widths
            && state.badge_size == self.badge_size
            && state.pen_color == self.color
            && state.text_bold == self.bold
            && state.stroke_style == self.stroke
            && state.pen_custom == self.custom
            && state.recent_colors == self.recent
        {
            return false;
        }
        if state.toolbar != self.bar_order {
            state.toolbar.clone_from(&self.bar_order);
            state.toolbar_customized = state.toolbar != crate::model::default_toolbar();
        }
        state.pen_widths = self.widths;
        state.badge_size = self.badge_size;
        state.pen_color = self.color;
        state.text_bold = self.bold;
        state.stroke_style = self.stroke;
        state.pen_custom = self.custom;
        state.recent_colors = self.recent.clone();
        true
    }
    pub fn bounds(&self) -> Area {
        self.original.as_ref().map_or_else(|| self.source.area(), |(_, v)| *v)
    }
    /// 原生窗口先给出候选，停留后补入表格线和辅助功能边界。旧位置的结果绝不参与新点击。
    /// 返回是否重绘、是否继续等待。每 40 毫秒检查一次，最多等待 800 毫秒。
    pub fn refine(&mut self) -> io::Result<(bool, bool)> {
        if self.editing || self.pick_only || !self.elements || self.scroll_pick || self.busy() || self.area.w != 0 {
            return Ok((false, false));
        }
        let point = self.pointer;
        if self.probe.as_ref().is_some_and(|job| job.is_finished()) {
            let regions = self.probe.take().unwrap().join().map_err(|_| io::Error::other("窗口识别线程异常"))?;
            if self.probe_at == point && self.region_at == Some(point) {
                let chosen = self.regions.get(self.region_index).copied().filter(|_| self.region_index > 0);
                for r in regions {
                    if !self.regions.contains(&r) {
                        self.regions.push(r)
                    }
                }
                // 优先选格子，避免指针落在文字上时只框选金额。尊重等待期间手动滚轮选择。
                self.regions.sort_by_key(|r| (self.cell != Some(*r), r.w * r.h));
                if let Some(r) = chosen {
                    self.region_index = self.regions.iter().position(|item| *item == r).unwrap_or_default();
                }
                return Ok((true, false));
            }
        }
        if self.region_at == Some(point) && self.probe.is_some() {
            self.probe_ticks = self.probe_ticks.saturating_add(1);
            return Ok((false, self.probe_ticks < 20));
        }
        if self.region_at == Some(point) && self.probe_at == point {
            return Ok((false, false));
        }
        self.regions.clear();
        self.region_index = 0;
        self.region_at = Some(point);
        self.probe_ticks = 0;
        let Some((i, &parent)) = self.candidates.iter().enumerate().find(|(_, r)| r.hit(point.0, point.1)) else {
            return Ok((false, false));
        };
        self.cell = bordered_region(&self.source, parent, point);
        // 对有分隔线但无竖框的网页表格，补充行与整表候选，保留控件和整窗。
        for region in table_ranges(&self.source, parent, point, self.cell) {
            if !self.regions.contains(&region) {
                self.regions.push(region)
            }
        }
        if self.cell.is_none() && self.regions.is_empty() {
            self.regions.extend(spaced_text(&self.source, parent, point));
        }
        if let Some(r) = self.cell {
            if !self.regions.contains(&r) {
                self.regions.push(r);
            }
        }
        if let Some(&h) = self.parents.get(i) {
            let child = native::child_bounds(h, self.screen, point, parent, false);
            if child != parent && !self.regions.contains(&child) {
                self.regions.push(child);
            }
            if !h.is_null() && self.probe.is_none() {
                self.probe_at = point;
                let hwnd = h as usize;
                let screen = self.screen;
                self.probe = Some(
                    std::thread::Builder::new()
                        .name("snap-bounds".into())
                        .spawn(move || native::accessible_regions(hwnd, screen, point, parent))?,
                );
            }
        }
        if !self.regions.contains(&parent) {
            self.regions.push(parent);
        }
        self.regions.sort_by_key(|r| (self.cell != Some(*r), r.w * r.h));
        Ok((true, self.probe.is_some()))
    }
    pub fn suggested(&self, p: (i32, i32)) -> Area {
        let Some((i, &parent)) = self.candidates.iter().enumerate().find(|(_, a)| a.hit(p.0, p.1)) else {
            return Area::default();
        };
        if self.elements && self.region_at == Some(p) {
            if let Some(&r) = self.regions.get(self.region_index).filter(|r| r.hit(p.0, p.1)) {
                return r;
            }
        }
        if self.elements || self.scroll_pick {
            if let Some(&h) = self.parents.get(i) {
                return native::child_bounds(h, self.screen, p, parent, self.scroll_pick && !self.elements);
            }
        }
        parent
    }
    /// 长图标注沿用最初的屏幕选区，返回时继续拼接。
    pub fn set_capture_region(&mut self, region: [i32; 4]) {
        self.capture_region = Some(region);
        self.long_mode = true;
        self.flash = "长截图标注 · Enter 保存并复制，F3 贴图，Esc 返回拼接".into()
    }
    /// 文件、历史记录和贴图不会改变显示器的选区记忆。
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
            let changed = rect(x, y, right - x, bottom - y);
            if self.area != changed {
                self.remember();
                self.area = changed
            }
        } else if let Some(i) = self.selected {
            self.start = Some((0, 0));
            self.start_moving(i);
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
        let mut a = self.area;
        a.x = (a.x + dx).clamp(b.x, b.x + b.w - a.w);
        a.y = (a.y + dy).clamp(b.y, b.y + b.h - a.h);
        if self.area != a {
            self.remember();
            self.area = a
        }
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
    fn step(&self) -> Step {
        Step {
            source: self.source.clone(),
            original: self.original.clone(),
            area: self.area,
            marks: self.marks.clone(),
            white: self.white,
            selected: self.selected,
            picked_marks: self.picked_marks.clone(),
            changed: self.changed,
            capture_region: self.capture_region,
            show_pointer: self.show_pointer,
        }
    }
    fn remember(&mut self) {
        self.undo.push(self.step());
        self.redo.clear();
        // 每段共用图像只计一次。保留最近一步，大图也能撤销。
        let mut bytes = 0usize;
        let mut seen = std::collections::HashSet::new();
        let mut keep = 0;
        for state in self.undo.iter().rev().take(48) {
            for img in std::iter::once(&state.source)
                .chain(state.original.as_ref().map(|p| &p.0))
                .chain(state.marks.iter().filter_map(|m| m.image.as_ref()))
            {
                if seen.insert(Rc::as_ptr(img)) {
                    bytes += img.w as usize * img.h as usize * 4
                }
            }
            if keep > 0 && bytes > 96 * 1024 * 1024 {
                break;
            }
            keep += 1;
        }
        self.undo.drain(..self.undo.len() - keep);
    }
    fn restore(&mut self, v: Step) {
        self.source = v.source;
        self.original = v.original;
        self.editing = self.original.is_some();
        self.area = v.area;
        self.marks = v.marks;
        self.white = v.white;
        self.selected = v.selected.filter(|&i| i < self.marks.len());
        self.picked_marks = v.picked_marks;
        self.companions.clear();
        self.band = None;
        self.capture_region = v.capture_region;
        self.show_pointer = v.show_pointer;
        self.changed = v.changed;
        self.start = None;
        self.moving = None;
        self.region_drag = None;
        self.pending = None;
        self.mark_resize = None;
        self.guide = true;
        self.flash.clear()
    }
    pub fn undo(&mut self) {
        if let Some(pending) = self.pending.as_mut().filter(|m| matches!(m.kind, 11 | 13) && m.points.len() > 1) {
            pending.points.pop();
            return;
        }
        if self.pending.take().is_some() {
            self.start = None;
            return;
        }
        if let Some(v) = self.undo.pop() {
            self.redo.push(self.step());
            self.restore(v)
        }
    }
    pub fn redo(&mut self) {
        if let Some(v) = self.redo.pop() {
            self.undo.push(self.step());
            self.restore(v)
        }
    }
    pub fn whiteboard(&mut self) {
        self.remember();
        self.white = !self.white
    }
    pub fn select_all(&mut self) {
        if self.area != self.bounds() {
            if self.area.w > 0 {
                self.remember()
            }
            self.area = self.bounds()
        }
        self.guide = true;
        self.selected = None;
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
    /// 返回底图重选，允许 Ctrl+Z 恢复上次框选和标注。
    pub fn reselect(&mut self) -> bool {
        if self.editing || self.busy() || self.area.w == 0 || self.previewing() {
            return false;
        }
        self.remember();
        self.area = Area::default();
        self.picked_marks.clear();
        self.marks.clear();
        self.tool = 0;
        self.white = false;
        self.selected = None;
        self.pending = None;
        self.guide = true;
        self.flash = "重新框选    Ctrl+Z 恢复上次选区    Esc 退出".into();
        true
    }

    /// 多选只保存成员下标。编组编号随标注和历史快照保存，框选和对齐不改变底图。
    fn members(&self) -> Vec<usize> {
        let Some(i) = self.selected.filter(|i| *i < self.marks.len()) else { return vec![] };
        let group = self.marks[i].group;
        self.marks
            .iter()
            .enumerate()
            .filter_map(|(j, m)| {
                (i == j || group != 0 && group == m.group || self.picked_marks.contains(&j)).then_some(j)
            })
            .collect()
    }
    pub fn multi(&self) -> bool {
        self.members().len() > 1
    }
    pub fn begin_pick(&mut self, pos: (i32, i32)) {
        self.finish_line();
        self.tool = 0;
        self.start = Some(pos);
        self.band = Some(pos);
        self.guide = true;
    }
    fn finish_pick(&mut self, from: (i32, i32), to: (i32, i32)) {
        let r = Area::between(from, to);
        let mut picked_marks = self.members();
        if r.w < 4 && r.h < 4 {
            if let Some(i) = self.marks.iter().rposition(|m| m.contains(to.0, to.1)) {
                let group = self.marks[i].group;
                let remove = picked_marks.contains(&i);
                for (n, m) in self.marks.iter().enumerate() {
                    if n == i || group != 0 && group == m.group {
                        if remove {
                            picked_marks.retain(|&j| j != n)
                        } else if !picked_marks.contains(&n) {
                            picked_marks.push(n)
                        }
                    }
                }
            }
        } else {
            picked_marks.clear();
            let mut groups = std::collections::HashSet::new();
            for (i, m) in self.marks.iter().enumerate() {
                let b = m.bounds();
                if b.x >= r.x && b.y >= r.y && b.x + b.w <= r.x + r.w && b.y + b.h <= r.y + r.h {
                    picked_marks.push(i);
                    if m.group != 0 {
                        groups.insert(m.group);
                    }
                }
            }
            for (i, m) in self.marks.iter().enumerate() {
                if groups.contains(&m.group) && !picked_marks.contains(&i) {
                    picked_marks.push(i)
                }
            }
        }
        picked_marks.sort_unstable();
        self.selected = picked_marks.last().copied();
        self.picked_marks = picked_marks;
        self.flash = if self.multi() {
            format!("已选 {} 项 · 右键对齐，Ctrl+G 编组", self.picked_marks.len())
        } else {
            String::new()
        };
    }
    /// 保持组内相对顺序。上下移遇到顶端或底端时不越过同组选中项。
    pub fn layers(&mut self, op: usize) {
        let indices = self.members();
        if indices.is_empty() || self.busy() {
            return;
        }
        let mut active = vec![false; self.marks.len()];
        for &i in &indices {
            active[i] = true
        }
        if op < 4 {
            let mut order: Vec<_> = (0..self.marks.len()).collect();
            match op {
                0 => {
                    for j in (1..order.len()).rev() {
                        if active[order[j - 1]] && !active[order[j]] {
                            order.swap(j - 1, j)
                        }
                    }
                }
                1 => {
                    for j in 1..order.len() {
                        if !active[order[j - 1]] && active[order[j]] {
                            order.swap(j - 1, j)
                        }
                    }
                }
                _ => order.sort_by_key(|&i| active[i] ^ (op == 3)),
            }
            if order.iter().copied().eq(0..order.len()) {
                return;
            }
            self.remember();
            self.picked_marks = order.iter().enumerate().filter_map(|(i, &j)| active[j].then_some(i)).collect();
            self.selected = self.picked_marks.last().copied();
            let mut marks: Vec<_> = std::mem::take(&mut self.marks).into_iter().map(Some).collect();
            self.marks = order.into_iter().map(|j| marks[j].take().unwrap()).collect();
        } else if op == 4 || op == 5 {
            if indices.len() < 2 && op == 4 {
                return;
            }
            let group = if op == 5 {
                0
            } else {
                let used: std::collections::HashSet<_> = self.marks.iter().map(|m| m.group).collect();
                (1..=self.marks.len() as u32 + 1).find(|v| !used.contains(v)).unwrap()
            };
            self.remember();
            for &i in &indices {
                self.marks[i].group = group
            }
            self.picked_marks.clear();
            self.flash = if group == 0 { "已取消编组" } else { "已编组 · 可整体拖动" }.into();
        } else if indices.len() > 1 && matches!(op, 6..=11) {
            let bounds = indices.iter().map(|&i| self.marks[i].bounds()).collect::<Vec<_>>();
            let (l, t) = (bounds.iter().map(|b| b.x).min().unwrap(), bounds.iter().map(|b| b.y).min().unwrap());
            let (r, bottom) =
                (bounds.iter().map(|b| b.x + b.w).max().unwrap(), bounds.iter().map(|b| b.y + b.h).max().unwrap());
            self.remember();
            for (&i, b) in indices.iter().zip(bounds) {
                let (dx, dy) = match op {
                    6 => (l - b.x, 0),
                    7 => (r - b.w - b.x, 0),
                    8 => (0, t - b.y),
                    9 => (0, bottom - b.h - b.y),
                    10 => ((l + r - b.w) / 2 - b.x, 0),
                    _ => (0, (t + bottom - b.h) / 2 - b.y),
                };
                for (x, y) in &mut self.marks[i].points {
                    *x += dx;
                    *y += dy
                }
            }
        }
        self.guide = true;
    }
    fn start_moving(&mut self, i: usize) {
        self.moving = Some((i, self.marks[i].clone()));
        self.companions = self.members().into_iter().filter(|&v| v != i).map(|v| (v, self.marks[v].clone())).collect()
    }
    /// 保存当前画笔的外观，不把图像、文字或选区写进配置。
    pub fn style_preset(&self) -> (u32, i32, usize, bool) {
        if let Some(m) = self.selected.and_then(|i| self.marks.get(i)) {
            (m.ink, m.size.clamp(1, 48), m.stroke, m.bold)
        } else {
            (self.ink(), self.size, self.stroke, self.bold)
        }
    }
    pub fn apply_preset(&mut self, (ink, size, stroke, bold): (u32, i32, usize, bool)) {
        let target = self.selected.map_or(self.tool, |i| self.marks[i].kind);
        let size = match target {
            15 => size.clamp(9, 48),
            17 | 18 => size.clamp(2, 8),
            19 => size.clamp(1, 9),
            _ => size.clamp(1, 48),
        };
        if let Some(i) = self.selected {
            self.remember();
            let m = &mut self.marks[i];
            m.ink = ink;
            m.size = size;
            m.stroke = stroke;
            m.bold = bold;
        }
        self.custom = Some(ink);
        self.stroke = stroke;
        self.bold = bold;
        self.size = size;
        if let Some(v) = self.widths.get_mut(target) {
            *v = size
        }
        if target == 15 {
            self.badge_size = size
        }
    }
    pub fn select_at(&mut self, point: (i32, i32)) -> bool {
        if self.busy() || self.pending.is_some() {
            return false;
        }
        if let Some(i) = self.marks.iter().rposition(|m| m.contains(point.0, point.1)) {
            self.tool = 0;
            if !self.members().contains(&i) {
                self.picked_marks.clear()
            }
            self.selected = Some(i);
            self.guide = true;
            return true;
        }
        false
    }
    fn guides(&self, c: &mut Canvas, dpi: f32, avoid: Area, sample: &[u32; 187]) {
        let (x, y) = self.pointer;
        if self.crosshair && !self.editing && (self.area.w == 0 || self.start.is_some()) {
            for (a, b, dx, dy) in [((0, y), (c.w - 1, y), 0, 1), ((x, 0), (x, c.h - 1), 1, 0)] {
                c.stroke(&[(a.0 + dx, a.1 + dy), (b.0 + dx, b.1 + dy)], 1., 0xaaffffff);
                c.stroke(&[a, b], 1., 0xcf1674d4);
            }
        }
        if self.magnify || self.lens || self.pick_only || self.eyedropper {
            draw_lens(c, sample, self.pointer, dpi, avoid, self.format)
        }
    }
    pub fn choose(&mut self, tool: usize) {
        self.finish_line();
        if tool != 0 {
            self.selected = None
        }
        self.tool = tool;
        if tool == 15 {
            self.size = self.badge_size;
        }
        if let Some(width) = self.widths.get(tool) {
            self.size = *width;
        }
        self.flash.clear();
        if matches!(tool, 17..=19) {
            self.size = if tool == 19 { 6 } else { 2 };
            self.flash = if tool == 19 {
                "拖动框出高亮区域，− / ＋ 调整暗度"
            } else {
                "拖动画出放大区域，− / ＋ 调整倍率"
            }
            .into()
        }
        if matches!(tool, 11 | 13) {
            self.flash = "单击添加顶点，双击或 Enter 完成".into()
        }
    }
    pub fn recolor(&mut self, color: usize) {
        self.custom = None;
        self.color = color;
        if let Some(i) = self.selected {
            self.remember();
            self.marks[i].ink = COLORS[color]
        }
    }
    pub fn custom_color(&mut self, color: u32) {
        let ink = color | 0xff000000;
        self.custom = Some(ink);
        self.recent.retain(|&v| v != ink);
        self.recent.insert(0, ink);
        self.recent.truncate(6);
        if let Some(i) = self.selected {
            self.remember();
            self.marks[i].ink = ink;
        }
    }
    pub fn ink(&self) -> u32 {
        self.custom.unwrap_or(COLORS[self.color])
    }
    pub fn remove_selected(&mut self) -> bool {
        if self.selected.is_some() {
            self.remember();
            for i in self.members().into_iter().rev() {
                self.marks.remove(i);
            }
            self.picked_marks.clear();
            self.selected = None;
            return true;
        }
        false
    }
    pub fn deselect(&mut self) -> bool {
        self.picked_marks.clear();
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
            bold: self.bold,
            stroke: self.stroke,
            turn: 0,
            group: 0,
            image: Some(Rc::new(img)),
        });
        self.tool = 0;
        self.selected = Some(self.marks.len() - 1)
    }

    /// 将检测框从 OCR 缩略图投回编辑器坐标，遮挡按一笔撤销，导出再投影至原图。
    pub fn cover_lines(&mut self, areas: &[Area], w: i32, h: i32) {
        if areas.is_empty() || w <= 0 || h <= 0 {
            return;
        }
        self.remember();
        self.selected = None;
        self.tool = 0;
        let r = self.area;
        for v in areas {
            let x = r.x + (v.x * r.w / w - 2).max(0);
            let y = r.y + (v.y * r.h / h - 2).max(0);
            let right = r.x + (((v.x + v.w) * r.w + w - 1) / w + 2).min(r.w);
            let bottom = r.y + (((v.y + v.h) * r.h + h - 1) / h + 2).min(r.h);
            self.marks.push(Mark {
                kind: 16,
                ink: 0xff192030,
                points: vec![(x, y), (right, bottom)],
                size: 1,
                label: String::new(),
                bold: false,
                stroke: 0,
                turn: 0,
                group: 0,
                image: None,
            });
        }
    }
    pub fn aspect(&mut self, w: i32, h: i32) {
        let k = (self.area.w / w).min(self.area.h / h);
        if k == 0 {
            self.flash = "选区过小，请重新框选".into();
            return;
        }
        let (width, height) = (k * w, k * h);
        let area = self.area;
        self.preset(width, height);
        self.area.x += (area.w - width) / 2;
        self.area.y += (area.h - height) / 2;
    }
    /// 多区域仅在当前冻结画面中保留已选像素，不截取中间间隔。合并后仍可标注与撤销。
    pub fn next_region(&mut self) -> io::Result<()> {
        if self.editing || self.area.w <= 0 || self.area.h <= 0 || self.parts.len() >= 15 {
            return Err(io::Error::other("多区截图仅支持同一屏幕最多 16 个区域"));
        }
        let size = self.parts.iter().map(|v| v.w * v.h).sum::<i32>() + self.area.w * self.area.h;
        if size > 24_000_000 {
            return Err(io::Error::other("区域合计不能超过 2400 万像素"));
        }
        self.parts.push(self.export()?);
        self.area = Area::default();
        self.picked_marks.clear();
        self.marks.clear();
        self.undo.clear();
        self.redo.clear();
        self.pending = None;
        self.selected = None;
        self.tool = 0;
        self.white = false;
        self.guide = true;
        self.flash = format!("已留存 {} 个选区。继续框选，U 合并，Esc 返回。", self.parts.len());
        Ok(())
    }
    pub fn combine(&mut self, vertical: bool) -> io::Result<()> {
        if self.parts.is_empty() || self.area.w <= 0 || self.area.h <= 0 {
            return Err(io::Error::other("请先保留选区并框选下一块"));
        }
        let last = self.export()?;
        let (mut w, mut h) = (last.w, last.h);
        for v in &self.parts {
            if vertical {
                w = w.max(v.w);
                h += v.h
            } else {
                w += v.w;
                h = h.max(v.h)
            }
        }
        if i64::from(w) * i64::from(h) > 24_000_000 || w.max(h) > 32768 {
            return Err(io::Error::other("合并尺寸过大，请换一个方向或减少选区"));
        }
        let mut all = Canvas::new(w, h)?;
        all.clear(WHITE);
        let mut offset = 0;
        for part in self.parts.iter().chain(std::iter::once(&last)) {
            if vertical {
                all.overlay(part, (w - part.w) / 2, offset);
                offset += part.h
            } else {
                all.overlay(part, offset, (h - part.h) / 2);
                offset += part.w
            }
        }
        let next = Self::existing(all, self.source.w, self.source.h)?;
        self.capture_region = self.region();
        self.source = next.source;
        self.original = next.original;
        self.pristine = None;
        self.area = next.area;
        self.parts.clear();
        self.picked_marks.clear();
        self.marks.clear();
        self.undo.clear();
        self.redo.clear();
        self.selected = None;
        self.tool = 0;
        self.white = false;
        self.editing = true;
        self.guide = true;
        self.show_pointer = false;
        self.flash = "已合并选区，可继续标注、复制或贴图".into();
        Ok(())
    }

    pub fn preset(&mut self, w: i32, h: i32) {
        let b = self.bounds();
        if w < 1 || h < 1 || w > b.w || h > b.h {
            self.flash = "所选尺寸超出当前画面".into();
            return;
        }
        if self.area.w > 0 {
            self.remember()
        }
        self.area = rect(self.area.x.clamp(b.x, b.x + b.w - w), self.area.y.clamp(b.y, b.y + b.h - h), w, h);
        self.guide = true;
        self.flash.clear()
    }
    pub fn busy(&self) -> bool {
        self.start.is_some()
    }
    pub fn selected_text(&self) -> Option<&str> {
        self.selected.and_then(|i| self.marks.get(i)).filter(|m| m.kind == 7).map(|m| m.label.as_str())
    }
    /// Ctrl+D 以小偏移复制当前标注，插图仍共享原始像素。
    pub fn duplicate(&mut self) {
        let Some(i) = self.selected else { return };
        let mut copy = self.marks[i].clone();
        copy.group = 0;
        self.picked_marks.clear();
        if copy.kind == 15 {
            copy.label = self.next_step().to_string()
        }
        let b = copy.bounds();
        let a = self.area;
        let dx = (a.x + a.w - b.x - b.w).clamp(0, 16);
        let dy = (a.y + a.h - b.y - b.h).clamp(0, 16);
        self.remember();
        for p in &mut copy.points {
            p.0 += dx;
            p.1 += dy
        }
        self.marks.push(copy);
        self.selected = Some(self.marks.len() - 1);
        self.tool = 0
    }
    pub fn edit_label(&mut self, value: String) {
        if let Some(i) = self.selected.filter(|&i| self.marks[i].kind == 7) {
            if !value.trim().is_empty() && self.marks[i].label != value {
                self.remember();
                self.marks[i].label = value
            }
        }
    }
    /// 按当前选中的标注调整，否则只改变接下来新建的笔画。
    pub fn width(&mut self, delta: i32) {
        let kind = self.selected.map_or(self.tool, |i| self.marks[i].kind);
        if !matches!(kind, 1..=9 | 11 | 13 | 15 | 17..=19) {
            return;
        }
        let current = self.selected.map_or(self.size, |i| self.marks[i].size);
        let (lo, hi) = match kind {
            15 => (9, 48),
            17 | 18 => (2, 8),
            19 => (1, 9),
            _ => (1, 48),
        };
        let size = (current + delta).clamp(lo, hi);
        if let Some(i) = self.selected.filter(|_| size != current) {
            self.remember();
            self.marks[i].size = size;
        }
        if kind == 15 {
            self.badge_size = size
        } else if let Some(value) = self.widths.get_mut(kind) {
            *value = size
        }
        if self.tool == kind {
            self.size = size
        }
        if let Some(m) = &mut self.pending {
            m.size = size
        }
    }
    /// 笔型同时作用于在画的折线或选中的线条，已有标注可单独撤销。
    pub fn cycle_stroke(&mut self) {
        if let Some(i) = self.selected {
            self.remember();
            self.stroke = (self.marks[i].stroke + 1) % 3;
            self.marks[i].stroke = self.stroke;
        } else {
            self.stroke = (self.stroke + 1) % 3
        }
        if let Some(m) = &mut self.pending {
            m.stroke = self.stroke;
        }
    }
    pub fn toggle_bold(&mut self) {
        if let Some(i) = self.selected.filter(|&i| self.marks[i].kind == 7) {
            self.remember();
            self.marks[i].bold = !self.marks[i].bold;
            self.bold = self.marks[i].bold;
        } else {
            self.bold = !self.bold
        }
    }
    /// 命中四角和四边。使用拖动起点计算每帧位置，避免来回移动造成累计舍入误差。
    pub(crate) fn edge(r: Area, (x, y): (i32, i32)) -> Option<(i32, i32)> {
        if r.w <= 0 || r.h <= 0 || !r.inset(-6).hit(x, y) {
            return None;
        }
        let side = |p: i32, lo: i32, hi: i32| {
            if (p - lo).abs() <= 5 && (p - lo).abs() <= (p - hi).abs() {
                -1
            } else if (p - hi).abs() <= 5 {
                1
            } else {
                0
            }
        };
        let h = side(x, r.x, r.x + r.w);
        let v = side(y, r.y, r.y + r.h);
        (h != 0 || v != 0).then_some((h, v))
    }
    pub(crate) fn resized(r: Area, b: Area, (sx, sy): (i32, i32), dx: i32, dy: i32) -> Area {
        let x = if sx < 0 { (r.x + dx).clamp(b.x, (r.x + r.w - 1).max(b.x)) } else { r.x };
        let y = if sy < 0 { (r.y + dy).clamp(b.y, (r.y + r.h - 1).max(b.y)) } else { r.y };
        let right = if sx > 0 { (r.x + r.w + dx).clamp(x + 1, (b.x + b.w).max(x + 1)) } else { r.x + r.w };
        let bottom = if sy > 0 { (r.y + r.h + dy).clamp(y + 1, (b.y + b.h).max(y + 1)) } else { r.y + r.h };
        rect(x, y, right - x, bottom - y)
    }
    pub fn cancel_drag(&mut self) {
        self.tool_drag = None;
        self.band = None;
        for (i, m) in self.companions.drain(..) {
            self.marks[i] = m
        }
        if let Some((r, _, _)) = self.region_drag.take() {
            self.area = r
        }
        self.mark_resize = None;
        if let Some((i, m)) = self.moving.take() {
            self.marks[i] = m
        }
        self.start = None;
        self.pending = None;
        self.guide = true;
    }
    /// 编号取当前画布最大值的下一位，撤销重做和复制标注无需另存计数器。
    fn next_step(&self) -> usize {
        self.marks.iter().filter(|m| m.kind == 15).filter_map(|m| m.label.parse::<usize>().ok()).max().unwrap_or(0) + 1
    }
    pub fn begin(&mut self, pos: (i32, i32), label: String) {
        self.flash.clear();
        if !self.pick_only {
            self.lens = false;
        }
        let old_members = self.members();
        self.picked_marks.clear();
        let old_selected = self.selected.take();
        if self.tool == 0 {
            if let Some(i) = old_selected
                .filter(|&i| old_members.len() <= 1 && matches!(self.marks[i].kind, 1 | 2 | 8 | 9 | 14 | 16..=19))
            {
                let b = self.marks[i].bounds();
                if let Some(side) = Self::edge(b, pos) {
                    self.selected = Some(i);
                    self.start = Some(pos);
                    self.moving = Some((i, self.marks[i].clone()));
                    self.mark_resize = Some(side);
                    return;
                }
            }
            if let Some((sx, sy)) = Self::edge(self.area, pos) {
                self.start = Some(pos);
                self.region_drag = Some((self.area, sx, sy));
                return;
            }
        }
        if !self.bounds().hit(pos.0, pos.1) {
            return;
        }
        if matches!(self.tool, 0 | 12) && self.area.hit(pos.0, pos.1) {
            if let Some(i) = self.marks.iter().rposition(|m| m.contains(pos.0, pos.1)) {
                if self.tool == 12 {
                    self.selected = Some(i);
                    self.remove_selected();
                    return;
                }
                self.start = Some(pos);
                self.selected = Some(i);
                if old_members.contains(&i) {
                    self.picked_marks = old_members;
                }
                self.start_moving(i);
                return;
            }
        }
        if self.tool == 12 {
            return;
        }
        if self.tool == 0 && self.area.hit(pos.0, pos.1) {
            self.start = Some(pos);
            // 原图全选时在空白处仍允许直接拉出裁剪区域。单击或取消保留原范围。
            let side = if self.area == self.bounds() { 2 } else { 0 };
            self.region_drag = Some((self.area, side, side));
            return;
        }
        if matches!(self.tool, 11 | 13) && self.area.hit(pos.0, pos.1) {
            let ink = self.ink();
            let m = self.pending.get_or_insert_with(|| Mark {
                kind: self.tool,
                ink,
                size: self.size,
                points: vec![],
                label: String::new(),
                bold: self.bold,
                stroke: self.stroke,
                turn: 0,
                group: 0,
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
            if self.area.w > 0 {
                self.region_drag = Some((self.area, 2, 2))
            }
            self.area = Area::default();
            self.guide = false;
            return;
        }
        let label = if self.tool == 15 { self.next_step().to_string() } else { label };
        self.pending = Some(Mark {
            kind: self.tool,
            ink: self.ink(),
            points: vec![pos],
            size: self.size,
            label,
            bold: self.bold,
            stroke: self.stroke,
            turn: 0,
            group: 0,
            image: None,
        });
        if matches!(self.tool, 7 | 15) {
            self.end(pos)
        }
    }
    pub fn drag(&mut self, (x, y): (i32, i32)) {
        let Some(a) = self.start else { return };
        if self.band.is_some() {
            self.band = Some((x, y));
            return;
        }
        if let Some((old, sx, sy)) = self.region_drag {
            let b = self.bounds();
            self.area = match (sx, sy) {
                (0, 0) => rect(
                    (old.x + x - a.0).clamp(b.x, b.x + b.w - old.w),
                    (old.y + y - a.1).clamp(b.y, b.y + b.h - old.h),
                    old.w,
                    old.h,
                ),
                (2, 2) => Area::between(a, (x.clamp(b.x, b.x + b.w), y.clamp(b.y, b.y + b.h))),
                pair => Self::resized(old, b, pair, x - a.0, y - a.1),
            };
            return;
        }
        if let Some((i, original)) = &self.moving {
            if let Some(side) = self.mark_resize {
                let r = Self::resized(original.bounds(), self.bounds(), side, x - a.0, y - a.1);
                self.marks[*i].points = vec![(r.x, r.y), (r.x + r.w, r.y + r.h)];
                return;
            }
            let mut b = original.bounds();
            for (_, other) in &self.companions {
                let a = other.bounds();
                let (l, t) = (b.x.min(a.x), b.y.min(a.y));
                b = rect(l, t, (b.x + b.w).max(a.x + a.w) - l, (b.y + b.h).max(a.y + a.h) - t);
            }
            let r = self.bounds();
            let dx = (x - a.0).clamp((r.x - b.x).min(0), (r.x + r.w - b.x - b.w).max(0));
            let dy = (y - a.1).clamp((r.y - b.y).min(0), (r.y + r.h - b.y - b.h).max(0));
            for (i, mark) in std::iter::once((*i, original)).chain(self.companions.iter().map(|(i, m)| (*i, m))) {
                for (pt, &(ox, oy)) in self.marks[i].points.iter_mut().zip(&mark.points) {
                    *pt = (ox + dx, oy + dy);
                }
            }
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
        let Some(origin) = self.start else { return };
        if self.band.take().is_some() {
            self.start = None;
            self.finish_pick(origin, p);
            return;
        }
        self.drag(p);
        if let Some((before, _, _)) = self.region_drag.take() {
            let after = self.area;
            self.area = before;
            if after.w > 0 && after.h > 0 && after != before {
                self.remember();
                self.area = after
            }
            self.start = None;
            self.guide = true;
            return;
        }
        self.mark_resize = None;
        if let Some((i, old)) = self.moving.take() {
            if self.marks[i].points != old.points {
                let mut all = std::mem::take(&mut self.companions);
                all.push((i, old));
                for (i, m) in &mut all {
                    std::mem::swap(&mut self.marks[*i], m)
                }
                self.remember();
                for (i, m) in all {
                    self.marks[i] = m
                }
            } else {
                self.companions.clear()
            }
            self.start = None;
            return;
        }
        if self.pending.is_none() && self.area.w < 3 && self.area.h < 3 && !self.editing {
            // 单击时允许一两个像素的手抖，保持按下时看到的吸附范围。
            self.area = self.suggested(origin);
            if self.area.w == 0 {
                self.flash = "未识别到窗口，请拖动框选".into()
            }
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
    /// 仅裁出待处理的底图，选中的文字、形状和插图保持独立，以便再次编辑。
    fn background(&self) -> io::Result<Canvas> {
        if let Some((src, view)) = &self.original {
            let r = self.area;
            let (w, h) = self.current_size();
            let x = ((r.x - view.x) as f64 * src.w as f64 / view.w as f64).round() as i32;
            let y = ((r.y - view.y) as f64 * src.h as f64 / view.h as f64).round() as i32;
            return src.crop(rect(x, y, w, h));
        }
        let mut base = self.source.crop(self.area)?;
        if let Some((r, icon)) = self.pointer_image.as_ref().filter(|_| self.show_pointer) {
            base.blit(icon, r.shifted(-self.area.x, -self.area.y))
        }
        Ok(base)
    }
    fn effect(target: &mut Canvas, mode: usize, a: i32) {
        if a == 0 && ((5..=7).contains(&mode) || mode == 13) {
            return;
        }
        if mode == 13 {
            let m = Mark {
                points: vec![(0, 0), (target.w, target.h)],
                ink: 0,
                label: String::new(),
                size: a.clamp(1, 20),
                kind: 9,
                bold: false,
                stroke: 0,
                turn: 0,
                group: 0,
                image: None,
            };
            m.draw(target);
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
    }
    pub fn previewing(&self) -> bool {
        self.preview.is_some()
    }
    pub fn preview_effect(&mut self, mode: usize) -> io::Result<()> {
        if self.area.w < 1 || self.area.h < 1 {
            return Ok(());
        }
        if self.preview.is_none() {
            self.guide = true;
            let r = self.area;
            let bounds = rect(0, 0, r.w.min(1000), r.h.min(740)).fit(r.w, r.h);
            let mut base = Canvas::new(bounds.w, bounds.h)?;
            if let Some((image, view)) = &self.original {
                let pos = |v: i32, n: i32, m: i32| (v as f64 * n as f64 / m as f64).round() as i32;
                base.blit(
                    image,
                    rect(
                        pos(view.x - r.x, base.w, r.w),
                        pos(view.y - r.y, base.h, r.h),
                        pos(view.w, base.w, r.w),
                        pos(view.h, base.h, r.h),
                    ),
                );
            } else {
                let k = base.w as f32 / r.w as f32;
                let j = base.h as f32 / r.h as f32;
                base.blit(
                    &self.source,
                    rect(
                        (-r.x as f32 * k).round() as i32,
                        (-r.y as f32 * j).round() as i32,
                        (self.source.w as f32 * k).round() as i32,
                        (self.source.h as f32 * j).round() as i32,
                    ),
                )
            }
            let result = base.crop(base.area())?;
            self.preview = Some(Preview { base, result, mode, value: 0 });
        }
        let p = self.preview.as_mut().unwrap();
        p.mode = mode;
        self.preview_value(if mode == 13 { 3 } else { 0 });
        Ok(())
    }
    fn preview_value(&mut self, value: i32) {
        if let Some(p) = &mut self.preview {
            p.value = if p.mode == 13 { value.clamp(0, 20) } else { value.clamp(-100, 100) };
            p.result.data().copy_from_slice(p.base.pixels());
            Self::effect(&mut p.result, p.mode, p.value)
        }
    }
    pub fn slide(&mut self, x: i32, track: Area) {
        if let Some(p) = &self.preview {
            let t = (x - track.x).clamp(0, track.w) as f32 / track.w.max(1) as f32;
            let value = if p.mode == 13 { (t * 20.).round() as i32 } else { (t * 200.).round() as i32 - 100 };
            if p.value != value {
                self.preview_value(value)
            }
        }
    }
    pub fn adjust_preview(&mut self, delta: i32) {
        if let Some(p) = &self.preview {
            if p.mode <= 7 || p.mode == 13 {
                self.preview_value(if delta == 0 { 0 } else { p.value + delta })
            }
        }
    }
    pub fn finish_preview(&mut self, apply: bool) -> io::Result<()> {
        let Some(p) = self.preview.take() else { return Ok(()) };
        self.comparing = false;
        if apply && (p.value != 0 || (8..=12).contains(&p.mode)) {
            self.transform(p.mode, p.value, 0)?
        }
        Ok(())
    }
    pub fn transform(&mut self, mode: usize, a: i32, b: i32) -> io::Result<()> {
        self.finish_line();
        if self.area.w <= 0 || self.area.h <= 0 {
            self.flash = "请先选择区域".into();
            return Ok(());
        }
        if mode == 14 && !self.editing {
            self.remember();
            self.picked_marks.clear();
            self.marks.clear();
            self.white = false;
            self.selected = None;
            self.show_pointer = false;
            return Ok(());
        }
        let input = self.background()?;
        if matches!(mode, 5..=7 | 13) && a == 0 {
            return Ok(());
        }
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
                Self::effect(&mut target, mode, a);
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
        let from = self.area;
        let next = Self::existing(out, self.source.w, self.source.h)?;
        let to = next.area;
        let mut marks = self.marks.clone();
        if mode == 14 {
            marks.clear()
        } else {
            for mark in &mut marks {
                let old = mark.bounds();
                let map = |(x, y): (i32, i32)| {
                    let u = (x - from.x) as f64 / from.w as f64;
                    let v = (y - from.y) as f64 / from.h as f64;
                    let (u, v) = match mode {
                        0 => (1. - v, u),
                        1 => (v, 1. - u),
                        2 => (1. - u, v),
                        3 => (u, 1. - v),
                        _ => (u, v),
                    };
                    (to.x + (u * to.w as f64).round() as i32, to.y + (v * to.h as f64).round() as i32)
                };
                for pt in &mut mark.points {
                    *pt = map(*pt)
                }
                if mark.kind == 7 {
                    match mode {
                        0 => mark.turn = (mark.turn + 90) % 360,
                        1 => mark.turn = (mark.turn + 270) % 360,
                        2 | 3 => {
                            // 镜像后文字依然正向可读，调整锚点使标注仍位于目标位置。
                            let new = mark.bounds();
                            let corner = map((
                                old.x + if mode == 2 { old.w } else { 0 },
                                old.y + if mode == 3 { old.h } else { 0 },
                            ));
                            mark.points[0].0 += corner.0 - new.x;
                            mark.points[0].1 += corner.1 - new.y
                        }
                        _ => {}
                    }
                }
                if mode <= 3 {
                    if let Some(picture) = &mark.image {
                        mark.image = Some(Rc::new(picture.rotate(mode as u8)?))
                    }
                }
                let ratio = if mode < 2 { to.h as f32 / from.w as f32 } else { to.w as f32 / from.w as f32 };
                let base = if mark.kind == 7 { 8 } else { 0 };
                if !matches!(mark.kind, 17..=19) {
                    mark.size = (((mark.size + base) as f32 * ratio).round() as i32 - base).clamp(1, 256);
                }
            }
        }
        if self.pristine.is_none() || !self.editing {
            self.pristine = Some(if let Some((src, _)) = &self.original { src.clone() } else { Rc::new(input) })
        }
        self.remember();
        self.capture_region = self.region();
        self.source = next.source;
        self.original = next.original;
        self.area = to;
        self.editing = true;
        self.show_pointer = false;
        self.guide = true;
        self.marks = marks;
        if mode == 14 {
            self.white = false;
            self.selected = None
        }
        let before = self.pristine.as_ref().unwrap();
        let after = &self.original.as_ref().unwrap().0;
        self.changed = before.area() != after.area() || before.pixels() != after.pixels();
        self.flash.clear();
        Ok(())
    }
    /// 先裁出原始像素再做取样类标注，防止放大镜或模糊笔刷带入框选以外的画面。
    pub fn export(&self) -> io::Result<Canvas> {
        let mut out = self.background()?;
        if self.white {
            out.clear(WHITE)
        }
        if !self.marks.is_empty() || self.pending.is_some() {
            let marks: Vec<_> =
                self.marks.iter().chain(self.pending.iter()).map(|mark| mark.project(self.area, out.area())).collect();
            project::draw_layers(&mut out, &marks, None)
        }
        Ok(out)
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
        project::draw_layers(c, &self.marks, self.pending.as_ref())
    }
    pub fn sampled_color(&self, rgb: bool) -> Option<(u32, String)> {
        let (x, y) = self.pointer;
        if !self.source.area().hit(x, y) {
            return None;
        }
        let col = if self.drawn() || self.show_pointer {
            let mut content = self.source.crop(self.source.area()).ok()?;
            self.apply(&mut content);
            content.pixels()[(y * self.source.w + x) as usize]
        } else {
            self.source.pixels()[(y * self.source.w + x) as usize]
        };
        let v = color_value(col, if rgb { 1 } else { self.format });
        Some((col, v))
    }
    pub fn draw(&self, c: &mut Canvas, hits: &mut Hits, hot: Act, dpi: f32) {
        self.draw_content(c, hits, hot, dpi);
        if let Some((color, value, ok)) = &self.picked {
            let k = dpi.min(c.w as f32 / 400.).max(0.1);
            c.scale(k);
            let w = (c.w as f32 / k) as i32;
            let h = (c.h as f32 / k) as i32;
            let y = if self.pointer.1 as f32 > c.h as f32 * 0.72 { 74 } else { h - 73 };
            let r = rect((w - 380) / 2, y, 380, 48);
            c.rounded(r, 12, 0xfa172c42);
            c.rounded(rect(r.x + 12, r.y + 10, 28, 28), 7, WHITE);
            c.rounded(rect(r.x + 14, r.y + 12, 24, 24), 5, color | 0xff000000);
            let status = if *ok { "已复制到剪贴板" } else { "复制失败，请重试" };
            c.text(&format!("{status}    {value}"), rect(r.x + 48, r.y, 327, 48), 15, WHITE, true, true);
            c.scale(1.);
        }
    }
    fn draw_content(&self, c: &mut Canvas, hits: &mut Hits, hot: Act, dpi: f32) {
        hits.clear();
        c.blit(&self.source, c.area());
        if self.ruler {
            self.draw_ruler(c, dpi);
            return;
        }
        if let Some(p) = &self.preview {
            if !self.comparing {
                c.fill(self.area, INK);
                c.blit(&p.result, self.area)
            }
        } else if self.comparing {
            if let Some(img) = self.pristine.as_ref().or_else(|| self.original.as_ref().map(|v| &v.0)) {
                c.clear(INK);
                let b = self.bounds();
                c.blit(img, b.fit(img.w, img.h));
            }
            return;
        }
        self.apply(c);
        let (w, h) = (c.w, c.h);
        let r = self.area;
        // 只缓存放大镜附近的 187 个像素，取样先于选框、蒙层及工具栏。
        let mut sample = [0u32; 187];
        if self.lens || self.eyedropper || self.pick_only || self.magnify && (r.w == 0 || self.start.is_some()) {
            let pixels = c.pixels();
            let (x, y) = self.pointer;
            for j in -5..=5 {
                for i in -8..=8 {
                    if c.area().hit(x + i, y + j) {
                        sample[((j + 5) * 17 + i + 8) as usize] = pixels[((y + j) * w + x + i) as usize];
                    }
                }
            }
        }
        // 从画好的内容取样，选框、放大镜、工具栏均不进入预览或导出图。
        let preview =
            if !self.editing && self.guide && !self.busy() && r.w > 0 && r.h > 0 && !self.lens && !self.eyedropper {
                let k = dpi.min(2.);
                let (pw, ph) = ((180. * k) as i32, (142. * k) as i32);
                let x = if r.x + r.w + pw + 28 <= w { r.x + r.w + 14 } else { r.x - pw - 14 };
                let y = r.y.clamp(8, (h - ph - 8).max(8));
                // 右侧的缩略卡与工具条分居选区两侧；左侧时给向左展开的工具条留出高度。
                if x >= 8 && y + ph + 6 <= h && (x > r.x || y + ph <= r.y + r.h) && !self.previewing() {
                    let slot = rect(x + 9, y + 9, pw - 18, ph - 9 - (31. * k) as i32);
                    Canvas::thumbnail(c.pixels(), w as usize, r, slot).ok().map(|pic| (pic, slot, rect(x, y, pw, ph)))
                } else {
                    None
                }
            } else {
                None
            };
        if let (Some(a), Some(b)) = (self.start, self.band) {
            let band = Area::between(a, b);
            c.fill(band, 0x262470db);
            c.outline(band, false, 1., BLUE);
        }
        if let Some(i) = self.selected.filter(|_| self.guide && !self.busy() && !self.previewing()) {
            for j in self.members().into_iter().filter(|&j| j != i) {
                c.outline(self.marks[j].bounds().inset(-3), false, 1., BLUE);
            }
            let m = &self.marks[i];
            c.outline(m.bounds().inset(-3), false, 1., BLUE);
            if self.tool == 0 && !self.multi() && matches!(m.kind, 1 | 2 | 8 | 9 | 14 | 16..=19) {
                handles(c, m.bounds())
            }
        }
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
                c.outline(suggested.inset(1), false, 3., 0xff2791ff);
                let name = if self.elements && self.region_at == Some(self.pointer) && self.regions.len() > 1 {
                    "智能吸附"
                } else if self.elements {
                    "控件"
                } else if self.scroll_pick {
                    "滚动区"
                } else {
                    "窗口"
                };
                let badge = rect(
                    suggested.x.clamp(0, (w - 196).max(0)),
                    if suggested.y >= 40 { suggested.y - 36 } else { suggested.y + 7 },
                    190,
                    30,
                );
                c.rounded(badge, 7, BLUE);
                c.text(&format!("{name}   {} × {}", suggested.w, suggested.h), badge, 14, WHITE, true, true);
            }
            let hint = rect(w / 2 - 253, 32, 506, 43);
            c.rounded(hint, 14, 0xe5182a40);
            let msg = if !self.parts.is_empty() && self.flash.is_empty() {
                "继续选择区域，按 U 合并，Esc 退出"
            } else if !self.flash.is_empty() {
                self.flash.as_str()
            } else if self.pick_only {
                "单击或 C 复制色值    Shift+C 复制 RGB    Esc 取消"
            } else if self.scroll_pick {
                "长截图    单击选取滚动区或拖动框选    Esc 取消"
            } else if self.elements {
                "智能吸附   滚轮切换范围   Tab 整窗   拖动框选   C 复制色值"
            } else {
                "单击窗口    Tab 选控件    拖动框选    C 复制色值    Esc 取消"
            };
            c.text(msg, hint, 16, WHITE, true, true);
            self.guides(c, dpi, suggested, &sample);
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
        if let Some((pic, slot, card)) = preview {
            c.card(card);
            c.rounded(slot, 5, 0xffeaf0f7);
            c.blit(&pic, slot.fit(pic.w, pic.h));
            c.text(
                "选区预览",
                rect(card.x, slot.y + slot.h, card.w, card.y + card.h - slot.y - slot.h),
                (12. * dpi.min(2.)) as i32,
                MUTED,
                true,
                true,
            );
        }
        c.outline(r, false, 2., 0xff419bff);
        if self.tool == 0 && self.guide && !self.busy() && !self.previewing() {
            handles(c, r)
        }
        if !self.parts.is_empty() {
            let title = format!("已选 {} 区   J 继续   U 合并", self.parts.len() + 1);
            let b = rect((w - 276) / 2, 6, 276, 31);
            c.rounded(b, 7, INK);
            c.text(&title, b, 14, WHITE, true, true);
        }
        let badge = rect(r.x.min(w - 163), (r.y - 34).max(3), 160, 28);
        let (rw, rh) = self.current_size();
        c.rounded(badge, 7, INK);
        c.text(&format!("{rw} × {rh}"), badge, 14, WHITE, true, true);
        if self.eyedropper
            || self.lens
            || !self.editing && self.start.is_some() && self.tool == 0 && self.moving.is_none()
        {
            self.guides(c, dpi, r, &sample);
        }
        if !self.guide || self.start.is_some() {
            return;
        }
        // 图片、指针和选区始终使用物理像素，只对工具条应用系统缩放。
        let k = self.toolbar_scale(w, h, dpi);
        c.scale(k);
        c.dark = self.dark;
        self.toolbar(c, hits, hot, k);
        c.dark = false;
        c.scale(1.);
        for (r, _) in hits {
            *r = rect(
                (r.x as f32 * k).round() as i32,
                (r.y as f32 * k).round() as i32,
                (r.w as f32 * k).round() as i32,
                (r.h as f32 * k).round() as i32,
            )
        }
    }
    // 优先收紧图标间距，在 150% 缩放的全高清屏幕上保留整排工具。
    fn tool_step(&self, width: i32) -> i32 {
        if width < (self.bar_order.len() as i32 + 2) * 34 + 100 && width >= 1200 {
            33
        } else if width < (self.bar_order.len() as i32 + 2) * 35 + 100 {
            34
        } else {
            35
        }
    }
    /// 先收起靠后的扩展工具，保留基本标注、更多和输出入口的原始顺序。
    pub fn visible_tools(&self, width: i32, dpi: f32) -> Vec<usize> {
        let available = (width as f32 / dpi).round() as i32;
        let cap = ((available - 100) / self.tool_step(available) - 2).max(14) as usize;
        let mut order = self.bar_order.clone();
        if self.compact {
            order.retain(|&v| v <= 12 || matches!(v, 30..=32));
        }
        if self.editing && order.contains(&21) {
            order.retain(|&id| id != 29)
        }
        if let Some(temp) = self.temporary_tool.filter(|&t| !order.contains(&t) && t < BAR_NAMES.len()) {
            order.insert(order.iter().position(|&i| i == 7).unwrap_or(1).min(order.len()), temp);
        }
        while order.len() > cap {
            if let Some(i) = order
                .iter()
                .rposition(|&id| Some(id) != self.temporary_tool && ((13..30).contains(&id) || id == 31))
                .or_else(|| order.iter().position(|id| *id == 32))
            {
                order.remove(i);
            } else {
                break;
            }
        }
        order
    }
    pub fn toolbar_scale(&self, w: i32, h: i32, dpi: f32) -> f32 {
        let min_w = if self.previewing() { 842. } else { 664. };
        dpi.min(w as f32 / min_w).min(h as f32 / 210.).max(0.1)
    }
    fn toolbar(&self, c: &mut Canvas, hits: &mut Hits, hot: Act, k: f32) {
        let unit = |x: i32| (x as f32 / k).round() as i32;
        let (w, h) = (unit(c.w), unit(c.h));
        let selected = self.selected.map(|i| &self.marks[i]);
        let aux = selected.is_some()
            || !matches!(self.tool, 0 | 12)
            || !self.flash.is_empty()
            || !self.history_label.is_empty();
        let visible = self.visible_tools(c.w, k);
        let pitch = self.tool_step(w);
        let bw = if self.previewing() {
            1012.min(w - 14)
        } else {
            let separators = visible.iter().skip(1).filter(|&&id| matches!(id, 30 | 20 | 8 | 10)).count() as i32 + 1;
            (visible.len() as i32 + 2) * pitch + 30 + separators * 11
        };
        let bh = if self.previewing() { 94 } else { 48 };
        let mut x = (unit(self.area.x + self.area.w) - bw).clamp(7, (w - 7 - bw).max(7));
        let bottom = unit(self.area.y + self.area.h);
        let top = unit(self.area.y);
        let space = bh + if aux && !self.previewing() { 50 } else { 0 } + 16;
        let below = bottom + space <= h || (top < space && h - bottom > top);
        let mut y = if below {
            (bottom + 10).min(h - space + 8)
        } else if top >= space {
            top - bh - 10
        } else {
            h - bh - 9
        };
        // 高而窄的选区上下无余量时，优先把工具条摆在有空间的一侧。
        if bottom + space > h && top < space && !self.previewing() {
            let (left, right) = (unit(self.area.x), unit(self.area.x + self.area.w));
            if w - right >= bw + 18 || left >= bw + 18 {
                x = if w - right >= bw + 18 { right + 10 } else { left - bw - 10 };
                y = (h / 2 - bh / 2).clamp(7, (h - bh - 7).max(7));
            }
        }
        if let Some((bx, by)) = self.bar_position.filter(|_| !self.previewing()) {
            x = unit(bx).clamp(7, (w - 7 - bw).max(7));
            y = unit(by).clamp(7, (h - 7 - bh).max(7));
        }
        let below = if self.bar_position.is_some() { y + bh + 53 < h } else { below };
        c.card(rect(x, y, bw, bh));
        // 工具条留白与禁用按钮不能被当成新的框选起点。
        hits.push((rect(x, y, bw, bh), Act::Toolbar));
        if let Some(p) = &self.preview {
            let step = (bw - 14) / EFFECTS.len() as i32;
            for (i, label) in EFFECTS.iter().enumerate() {
                button(
                    c,
                    hits,
                    Act::Effect(i + 5),
                    rect(x + 8 + i as i32 * step, y + 8, step - 4, 34),
                    label,
                    p.mode == i + 5,
                    hot,
                )
            }
            if p.mode <= 7 || p.mode == 13 {
                let track = rect(x + 97, y + 51, (bw - 414).max(60), 34);
                let t = if p.mode == 13 { p.value as f32 / 20. } else { (p.value + 100) as f32 / 200. };
                let value = if p.mode == 13 { format!("{}", p.value) } else { format!("{:+}%", p.value) };
                c.text(&value, rect(x + 8, y + 49, 76, 36), 15, INK, true, true);
                c.rounded(rect(track.x, y + 65, track.w, 6), 3, HAIR);
                let marker = track.x + (track.w as f32 * t).round() as i32;
                c.rounded(rect(track.x, y + 65, (marker - track.x).max(1), 6), 3, BLUE);
                c.rounded(rect(marker - 9, y + 59, 18, 18), 9, BLUE);
                c.rounded(rect(marker - 5, y + 63, 10, 10), 5, WHITE);
                hits.push((track, Act::Slider));
                button(c, hits, Act::Reset, rect(x + bw - 290, y + 49, 72, 36), "归零", false, hot);
            } else {
                c.text("按住空格对比调整前的画面", rect(x + 18, y + 49, bw - 238, 36), 14, MUTED, false, false)
            }
            button(c, hits, Act::Close, rect(x + bw - 201, y + 49, 91, 36), "取消", false, hot);
            button(c, hits, Act::Apply, rect(x + bw - 102, y + 49, 91, 36), "应用", true, hot);
            return;
        }
        let output = if self.file_mode { Act::Finish } else { Act::Copy };
        let title = if self.pin_edit {
            "应用到贴图"
        } else if self.file_mode || self.long_mode {
            "完成"
        } else {
            "复制截图"
        };
        let mut hint = None;
        let mut left = x + 22;
        hits.push((rect(x, y, 21, bh), Act::BarDrag));
        for dx in [8, 13] {
            for dy in [17, 23, 29] {
                c.rounded(rect(x + dx, y + dy, 3, 3), 1, MUTED)
            }
        }
        // 末尾取消和完成不计入可排序工具编号。
        const CANCEL: usize = BAR_NAMES.len();
        const OUTPUT: usize = CANCEL + 1;
        for id in visible.iter().copied().chain([CANCEL, OUTPUT]) {
            let a = match id {
                CANCEL => Act::Close,
                OUTPUT => output,
                _ => bar_action(id, self.editing),
            };
            let label = match id {
                0 => "选区  V",
                1 => "矩形  F",
                2 => "椭圆  O",
                3 => "箭头  A",
                4 => "画笔  B",
                5 => "文字  T",
                6 => "马赛克  M",
                8 => "撤销  Ctrl+Z",
                9 => "重做  Ctrl+Y",
                10 if self.editing => "调色",
                10 => "滚动长截图  L",
                11 => "钉到桌面  F3",
                12 => "另存为  Ctrl+S",
                13 => "直线  I",
                14 => "高亮  H",
                15 => "局部模糊  G",
                16 => "折线  P",
                18 => "橡皮擦  E",
                19 => "白板  W",
                21 if self.editing => "滤镜",
                21 => "调色",
                22 => "插入图片  Ctrl+O",
                23 => "顺时针旋转 90°",
                24 => "水平翻转",
                26 => "快速保存  Ctrl+Shift+S",
                27 => "打印  Ctrl+P",
                30 => "吸管取色   C / Shift+C",
                31 => "自动序号  N",
                32 => "选区提字  Y · 表格  Shift+Y",
                CANCEL if self.long_mode => "返回  Esc",
                CANCEL => "取消  Esc",
                OUTPUT => title,
                _ => BAR_NAMES[id],
            };
            if (matches!(id, 30 | 20 | 8 | 10) || a == Act::Close) && left > x + 22 {
                c.fill(rect(left + 4, y + 13, 1, 22), HAIR);
                left += 11;
            }
            let r = rect(left, y + 7, 34.min(pitch - 1), 34);
            let active = a == Act::Eyedropper && self.eyedropper
                || a == Act::Mark(self.tool) && !self.eyedropper
                || a == Act::Mark(10) && self.white
                || a == Act::More && !visible.iter().any(|&j| bar_action(j, self.editing) == Act::Mark(self.tool));
            let enabled = match a {
                Act::UndoMark => !self.undo.is_empty() || self.pending.is_some(),
                Act::RedoMark => !self.redo.is_empty(),
                _ => true,
            };
            icon_button(c, hits, r, a, hot, active, enabled);
            if let Some((source, target)) = self.tool_drag {
                if source == id {
                    c.rounded(r.inset(1), 7, 0x442069cf)
                }
                if target == Some(id) && source != id {
                    let from = visible.iter().position(|v| *v == source);
                    let to = visible.iter().position(|v| *v == id);
                    let dx = if from < to { r.w - 1 } else { -1 };
                    c.rounded(rect(r.x + dx, r.y + 2, 3, r.h - 4), 1, BLUE)
                }
            } else if hot == a && enabled {
                hint = Some((r, if a == Act::Scroll && self.drawn() { "撤销标注后可截长图" } else { label }));
            }
            left += pitch;
        }
        let bar_y = if below { y + bh + 6 } else { y - 46 };
        let x = x.min(w - 611).max(7);
        let bw = bw.max(535).min(w - x - 7);
        let kind = selected.map_or(self.tool, |v| v.kind);
        let colors = matches!(kind, 1..=7 | 11 | 13 | 15 | 17 | 18);
        let adjustable = colors || matches!(kind, 8 | 9 | 19);
        let line = matches!(kind, 3..=5 | 11 | 13);
        if selected.is_some() || adjustable {
            let actions = [
                (Act::Edit, "修改文字  F2"),
                (Act::RotateText, "旋转文字  Ctrl+R"),
                (Act::Tool(11), "复制标注  Ctrl+D"),
                (Act::Delete, "删除  Del"),
                (Act::Tool(12), "取消选择"),
            ];
            let n = if selected.is_none() {
                0
            } else if kind == 7 {
                5
            } else {
                3
            };
            let width = 16
                + if colors { 221 } else { 0 }
                + if adjustable { 148 } else { 0 }
                + if kind == 7 {
                    36
                } else if line {
                    56
                } else {
                    0
                }
                + n * 34;
            let mut bx = x + 8;
            c.card(rect(x, bar_y, width, 40));
            hits.push((rect(x, bar_y, width, 40), Act::Toolbar));
            if colors {
                let ink = selected.map_or(self.ink(), |m| m.ink);
                for (i, &col) in COLORS.iter().enumerate() {
                    let r = rect(bx, bar_y + 9, 22, 22);
                    c.rounded(r, 11, if ink == col || hot == Act::Color(i) { BLUE } else { HAIR });
                    c.rounded(r.inset(2), 9, WHITE);
                    c.rounded(r.inset(3), 8, if col == WHITE { 0xfffefefe } else { col });
                    hits.push((r, Act::Color(i)));
                    bx += 25
                }
                let custom = rect(bx, bar_y + 6, 30, 28);
                c.rounded(custom, 7, self.custom.unwrap_or(PALE));
                c.text("+", custom, 18, if self.custom.is_some() { WHITE } else { BLUE }, true, true);
                hits.push((custom, Act::Ink));
                if hot == Act::Ink {
                    hint = Some((custom, "自定义画笔颜色"))
                }
                let history = rect(bx + 32, bar_y + 6, 32, 28);
                button(c, hits, Act::Recent(0), history, "…", false, hot);
                if hot == Act::Recent(0) {
                    hint = Some((history, "最近的颜色"))
                }
                bx += 71;
            }
            if adjustable {
                let amount = selected.map_or(self.size, |m| m.size);
                let value = match kind {
                    7 => format!("字号 {}", 16 + amount * 2),
                    8 | 9 => format!("强度 {amount}"),
                    6 => format!("{} px", amount * 5),
                    15 => format!("直径 {}", amount * 2),
                    17 | 18 => format!("放大 {amount}×"),
                    19 => format!("暗度 {}%", amount * 10),
                    _ => format!("{} px", amount),
                };
                c.fill(rect(bx, bar_y + 8, 1, 24), HAIR);
                bx += 6;
                button(c, hits, Act::Width(-1), rect(bx, bar_y + 5, 31, 30), "−", false, hot);
                c.text(&value, rect(bx + 31, bar_y, 72, 40), 13, INK, true, true);
                button(c, hits, Act::Width(1), rect(bx + 103, bar_y + 5, 31, 30), "＋", false, hot);
                bx += 142;
                if kind == 7 {
                    button(
                        c,
                        hits,
                        Act::Bold,
                        rect(bx, bar_y + 5, 31, 30),
                        "B",
                        selected.map_or(self.bold, |m| m.bold),
                        hot,
                    );
                    if hot == Act::Bold {
                        hint = Some((rect(bx, bar_y + 5, 31, 30), "文字加粗"))
                    }
                    bx += 36;
                }
            }
            if line {
                let b = rect(bx, bar_y + 5, 50, 30);
                let style = selected.map_or(self.stroke, |m| m.stroke);
                button(c, hits, Act::Stroke, b, ["实线", "虚线", "点线"][style], style != 0, hot);
                if hot == Act::Stroke {
                    hint = Some((b, "切换实线、虚线或点线"))
                }
                bx += 56;
            }
            for &(a, label) in actions.iter().skip((5 - n) as usize) {
                let r = rect(bx, bar_y + 4, 32, 32);
                icon_button(c, hits, r, a, hot, false, true);
                if hot == a {
                    hint = Some((r, label))
                }
                bx += 34
            }
        }
        if let Some((r, label)) = hint {
            let width = 24 + label.chars().map(|v| if v.is_ascii() { 8 } else { 14 }).sum::<i32>();
            let tx = (r.x + r.w / 2 - width / 2).clamp(5, w - width - 5);
            let ty = if r.y < y {
                (r.y - 40).max(4)
            } else if r.y > y + bh {
                (r.y + 39).min(h - 35)
            } else if below && y > 42 || y + bh + 40 > h {
                y - 37
            } else {
                y + bh + 6
            };
            let r = rect(tx, ty, width, 31);
            c.rounded(r, 7, INK);
            c.text(label, r, 13, WHITE, false, true)
        } else if !self.flash.is_empty() || !self.history_label.is_empty() {
            let a = if selected.is_some() || adjustable {
                rect(x, if below { (y - 41).max(5) } else { (y + bh + 6).min(h - 41) }, bw, 36)
            } else {
                rect(x, bar_y, bw, 36)
            };
            c.rounded(a, 8, INK);
            c.text(if self.flash.is_empty() { &self.history_label } else { &self.flash }, a, 13, WHITE, false, true)
        }
    }
}
/// 用逻辑像素绘制工具图形，避免系统符号字体差异。禁用态不参与命中。
pub fn icon_button(c: &mut Canvas, hits: &mut Hits, r: Area, a: Act, hot: Act, active: bool, enabled: bool) {
    let primary = matches!(a, Act::Copy | Act::Finish);
    let danger = matches!(a, Act::Close | Act::Delete);
    let color = if !enabled {
        0xffb2becc
    } else if primary {
        0xfffefefe
    } else if active || hot == a || a == Act::Scroll {
        if danger {
            RED
        } else {
            BLUE
        }
    } else {
        INK
    };
    if enabled {
        hits.push((r, a));
        if primary || active || hot == a {
            let bg = if primary {
                if hot == a {
                    0xff105399
                } else {
                    BLUE
                }
            } else if danger {
                0xffffebe9
            } else if active {
                0xffdbeafe
            } else {
                PALE
            };
            c.rounded(r, 8, bg);
        }
    }
    let (x, y) = (r.x + r.w / 2 - 10, r.y + r.h / 2 - 10);
    let line = |c: &mut Canvas, p: &[(i32, i32)]| {
        let points: Vec<_> = p.iter().map(|(u, v)| (x + u, y + v)).collect();
        c.stroke(&points, 1.85, color);
    };
    match a {
        Act::Ocr => {
            for (u, v, l, t) in [(1, 1, 6, 6), (19, 1, -6, 6), (1, 19, 6, -6), (19, 19, -6, -6)] {
                line(c, &[(u + l, v), (u, v), (u, v + t)])
            }
            line(c, &[(6, 6), (14, 6)]);
            line(c, &[(10, 6), (10, 15)]);
            line(c, &[(8, 15), (12, 15)])
        }
        Act::Mark(15) => {
            c.outline(rect(x + 1, y + 1, 18, 18), true, 1.6, color);
            line(c, &[(8, 8), (11, 6), (11, 15)]);
            line(c, &[(8, 15), (14, 15)])
        }
        Act::Mark(0) => {
            line(c, &[(2, 3), (8, 18), (10, 11), (18, 9), (2, 3)]);
            line(c, &[(11, 11), (17, 18)])
        }
        Act::Mark(1) | Act::Mark(2) => c.outline(rect(x + 2, y + 3, 16, 14), a == Act::Mark(2), 1.9, color),
        Act::Mark(3) => {
            line(c, &[(3, 17), (17, 3)]);
            for (a, b) in [(1, 15), (15, 1)] {
                c.rounded(rect(x + a, y + b, 4, 4), 2, color)
            }
        }
        Act::Mark(6) => {
            line(c, &[(4, 12), (14, 2), (18, 6), (8, 16), (4, 12), (2, 16), (6, 16)]);
            c.fill(rect(x + 1, y + 18, 18, 2), 0xffe8aa1b);
        }
        Act::Mark(9) => {
            line(c, &[(10, 1), (4, 9), (3, 13), (5, 17), (10, 19), (15, 17), (17, 13), (16, 9), (10, 1)]);
            for i in 0..3 {
                c.rounded(rect(x + 6 + i * 3, y + 10 + i, 2, 3), 1, color);
            }
        }
        Act::Mark(11) | Act::Mark(13) => {
            let points = if a == Act::Mark(11) {
                [(2, 16), (7, 6), (12, 13), (18, 3)]
            } else {
                [(2, 8), (10, 2), (18, 9), (12, 17)]
            };
            line(c, &points);
            if a == Act::Mark(13) {
                line(c, &[points[3], points[0]])
            }
            for (u, v) in points {
                c.rounded(rect(x + u - 2, y + v - 2, 4, 4), 2, color)
            }
        }
        Act::Mark(12) => {
            line(c, &[(2, 13), (12, 3), (18, 9), (9, 18), (7, 18), (2, 13)]);
            line(c, &[(6, 9), (12, 15)]);
            line(c, &[(7, 18), (18, 18)])
        }
        Act::Mark(10) => {
            c.outline(rect(x + 1, y + 2, 18, 12), false, 1.8, color);
            line(c, &[(10, 14), (10, 18)]);
            line(c, &[(6, 18), (14, 18)]);
        }
        Act::Size => {
            line(c, &[(1, 6), (14, 6), (14, 19)]);
            line(c, &[(6, 1), (6, 14), (19, 14)]);
        }
        Act::Eyedropper => {
            line(c, &[(4, 13), (12, 5), (15, 8), (7, 16), (3, 17), (4, 13)]);
            line(c, &[(9, 4), (16, 11)]);
            line(c, &[(12, 6), (16, 2), (18, 4), (14, 8)]);
            c.rounded(rect(x + 13, y + 14, 5, 5), 2, BLUE);
        }
        Act::Tool(2) => {
            // 三色滤镜的交叠轮廓在深色与浅色背景下都能直接区分。
            for (u, v, ink) in [(5, 1, 0xffe27580), (1, 8, 0xff1aaf90), (9, 8, 0xff498be5)] {
                c.outline(rect(x + u, y + v, 10, 10), true, 1.85, if enabled { ink } else { color })
            }
        }
        Act::Tool(3) => {
            c.outline(rect(x + 2, y + 2, 16, 16), false, 1.5, color);
            line(c, &[(6, 14), (14, 6), (9, 6)]);
            line(c, &[(14, 6), (14, 11)])
        }
        Act::Tool(4) => {
            c.outline(rect(x + 1, y + 2, 18, 16), false, 1.6, color);
            line(c, &[(2, 15), (7, 9), (11, 13), (14, 10), (18, 15)]);
            c.rounded(rect(x + 12, y + 5, 3, 3), 2, color)
        }
        Act::Tool(5) => {
            // 旋转使用方框和直角转向箭头，和逆向的恢复原图分开。
            c.outline(rect(x + 2, y + 9, 9, 9), false, 1.8, color);
            line(c, &[(4, 5), (6, 3), (10, 2), (14, 3), (17, 6), (18, 10)]);
            line(c, &[(14, 8), (18, 12), (20, 7)]);
        }
        Act::Reset => {
            line(
                c,
                &[(2, 8), (4, 5), (7, 3), (11, 2), (15, 4), (18, 8), (18, 12), (16, 16), (12, 18), (8, 18), (4, 16)],
            );
            line(c, &[(2, 2), (2, 8), (8, 8)]);
            line(c, &[(10, 7), (10, 11), (13, 13)]);
        }
        Act::Tool(7) => {
            line(c, &[(2, 16), (7, 5), (7, 16), (2, 16)]);
            line(c, &[(18, 16), (13, 5), (13, 16), (18, 16)]);
            for v in [1, 7, 13] {
                line(c, &[(10, v), (10, v + 4)])
            }
        }
        Act::Quick => {
            line(c, &[(2, 2), (15, 2), (18, 5), (18, 18), (2, 18), (2, 2)]);
            c.outline(rect(x + 6, y + 10, 8, 8), false, 1.6, color);
            line(c, &[(6, 2), (6, 6), (13, 6), (13, 2)]);
        }
        Act::Print => {
            line(c, &[(5, 14), (1, 14), (1, 7), (19, 7), (19, 14), (15, 14)]);
            c.outline(rect(x + 5, y + 11, 10, 8), false, 1.6, color);
            line(c, &[(5, 7), (5, 1), (15, 1), (15, 7)])
        }
        Act::Mark(4) => {
            line(c, &[(3, 17), (17, 3)]);
            line(c, &[(7, 3), (17, 3), (17, 13)]);
        }
        Act::Mark(5) | Act::Edit => {
            line(c, &[(2, 18), (4, 12), (14, 2), (18, 6), (8, 16), (2, 18)]);
            line(c, &[(11, 5), (15, 9)]);
        }
        Act::Mark(7) => {
            line(c, &[(3, 6), (3, 3), (17, 3), (17, 6)]);
            line(c, &[(10, 3), (10, 17)]);
            line(c, &[(7, 17), (13, 17)]);
        }
        Act::Mark(8) => {
            for j in 0..3 {
                for i in 0..3 {
                    c.rounded(
                        rect(x + 2 + i * 6, y + 2 + j * 6, 5, 5),
                        1,
                        if (i + j) % 2 == 0 { color } else { 0xffa0b7cd },
                    )
                }
            }
        }
        Act::Qr => {
            for (dx, dy) in [(1, 1), (12, 1), (1, 12)] {
                c.outline(rect(x + dx, y + dy, 7, 7), false, 1.6, color);
                c.fill(rect(x + dx + 2, y + dy + 2, 3, 3), color)
            }
            line(c, &[(12, 12), (16, 12), (16, 16), (19, 16)]);
            line(c, &[(12, 16), (12, 19), (16, 19)])
        }
        Act::Translate => {
            line(c, &[(1, 5), (12, 5)]);
            line(c, &[(6, 1), (7, 5)]);
            line(c, &[(10, 5), (8, 10), (5, 13), (1, 15)]);
            line(c, &[(3, 8), (6, 11), (10, 13)]);
            line(c, &[(10, 19), (15, 8), (19, 19)]);
            line(c, &[(12, 16), (18, 16)])
        }
        Act::Annotate => {
            line(c, &[(2, 2), (18, 2), (18, 13), (13, 18), (2, 18), (2, 2)]);
            line(c, &[(13, 18), (13, 13), (18, 13)]);
            line(c, &[(6, 7), (14, 7)]);
            line(c, &[(6, 11), (9, 11)])
        }
        Act::Flag => line(c, &[(4, 19), (4, 2), (18, 2), (14, 7), (18, 12), (4, 12)]),
        Act::Alarm => {
            c.outline(rect(x + 2, y + 3, 16, 16), true, 1.6, color);
            line(c, &[(10, 6), (10, 11), (14, 13)]);
            line(c, &[(1, 4), (5, 1)]);
            line(c, &[(15, 1), (19, 4)])
        }
        Act::Review => {
            line(c, &[(10, 1), (18, 4), (18, 10), (16, 14), (10, 19), (4, 14), (2, 10), (2, 4), (10, 1)]);
            c.rounded(rect(x + 5, y + 7, 10, 5), 2, color)
        }
        Act::Table => {
            c.outline(rect(x + 1, y + 2, 18, 16), false, 1.6, color);
            line(c, &[(1, 8), (19, 8)]);
            line(c, &[(9, 8), (9, 18)])
        }
        Act::More => {
            for i in [1, 8, 15] {
                c.rounded(rect(x + i, y + 8, 4, 4), 2, color)
            }
        }
        Act::UndoMark | Act::RedoMark | Act::RotateText => {
            let rev = a != Act::UndoMark;
            let points =
                |p: &[(i32, i32)]| p.iter().map(|&(u, v)| (if rev { 20 - u } else { u }, v)).collect::<Vec<_>>();
            line(c, &points(&[(7, 3), (2, 8), (7, 13)]));
            line(c, &points(&[(2, 8), (12, 8), (15, 9), (17, 11), (18, 14), (18, 17)]));
            if a == Act::RotateText {
                line(c, &[(7, 16), (14, 16)])
            }
        }
        Act::Scroll => {
            line(c, &[(7, 2), (2, 2), (2, 18), (7, 18)]);
            line(c, &[(13, 2), (18, 2), (18, 18), (13, 18)]);
            line(c, &[(10, 3), (10, 15)]);
            line(c, &[(7, 12), (10, 15), (13, 12)]);
        }
        Act::Tool(1) => {
            for (v, u) in [(4, 12), (10, 6), (16, 13)] {
                line(c, &[(2, v), (18, v)]);
                c.rounded(rect(x + u - 2, y + v - 2, 5, 5), 2, color)
            }
        }
        Act::Pin => {
            line(c, &[(10, 1), (19, 10), (16, 10), (12, 14), (12, 18), (2, 8), (6, 8), (10, 4), (10, 1)]);
            line(c, &[(7, 13), (2, 18)])
        }
        Act::Save => {
            line(c, &[(10, 1), (10, 13)]);
            line(c, &[(5, 8), (10, 13), (15, 8)]);
            line(c, &[(2, 13), (2, 18), (18, 18), (18, 13)]);
        }
        Act::Close | Act::Tool(12) => {
            line(c, &[(4, 4), (16, 16)]);
            line(c, &[(4, 16), (16, 4)])
        }
        Act::Copy | Act::Finish => line(c, &[(2, 10), (8, 16), (18, 4)]),
        Act::Tool(11) => {
            c.outline(rect(x + 6, y + 6, 12, 12), false, 1.7, color);
            line(c, &[(13, 3), (13, 1), (2, 1), (2, 13), (3, 13)])
        }
        Act::Delete => {
            line(c, &[(2, 5), (18, 5)]);
            line(c, &[(4, 5), (5, 18), (15, 18), (16, 5)]);
            line(c, &[(7, 2), (13, 2)]);
            for u in [8, 12] {
                line(c, &[(u, 8), (u, 15)])
            }
        }
        Act::Pause if active => line(c, &[(5, 2), (18, 10), (5, 18), (5, 2)]),
        Act::Pause => {
            for u in [5, 12] {
                c.rounded(rect(x + u, y + 2, 3, 16), 1, color)
            }
        }
        _ => {}
    }
}
/// 用重复的行距和列留白判断无边框区域。局部取样避免整屏扫描，照片、纹理和孤立文字不参与吸附。
fn spaced_text(src: &Canvas, parent: Area, (px, py): (i32, i32)) -> Vec<Area> {
    if !parent.hit(px, py) || parent.x < 0 || parent.y < 0 || parent.x + parent.w > src.w || parent.y + parent.h > src.h
    {
        return vec![];
    }
    let x0 = (px - 700).max(parent.x);
    let x1 = (px + 700).min(parent.x + parent.w);
    let y0 = (py - 280).max(parent.y);
    let y1 = (py + 280).min(parent.y + parent.h);
    if x1 - x0 < 100 || y1 - y0 < 48 {
        return vec![];
    }
    let pixels = src.pixels();
    let get = |x: i32, y: i32| pixels[(y * src.w + x) as usize];
    // 指针可能位于字形上，取周边颜色中位数作为底色。
    let mut colors = [0u32; 49];
    for (i, c) in colors.iter_mut().enumerate() {
        *c = get((px + (i % 7) as i32 * 6 - 18).clamp(x0, x1 - 1), (py + (i / 7) as i32 * 5 - 15).clamp(y0, y1 - 1))
    }
    colors.sort_unstable();
    let bg = colors[24];
    let ink = |x, y| {
        let p = get(x, y);
        ((p >> 8) & 255).abs_diff((bg >> 8) & 255) > 32
            || (p & 255).abs_diff(bg & 255) > 42
            || ((p >> 16) & 255).abs_diff((bg >> 16) & 255) > 42
    };
    let spans = |axis: std::ops::Range<i32>, gap: i32, active: &dyn Fn(i32) -> bool| {
        let mut groups: Vec<(i32, i32)> = vec![];
        for i in axis.filter(|&i| active(i)) {
            if let Some(last) = groups.last_mut().filter(|a| i - a.1 < gap) {
                last.1 = i + 1
            } else {
                groups.push((i, i + 1))
            }
        }
        groups
    };
    let rows = spans(y0..y1, 3, &|y| (x0..x1).step_by(3).filter(|&x| ink(x, y)).take(3).count() >= 3);
    let rows = rows.into_iter().filter(|&(a, b)| (5..=47).contains(&(b - a))).collect::<Vec<_>>();
    let mid = |(a, b): (i32, i32)| (a + b) / 2;
    let Some((idx, &row)) = rows.iter().enumerate().min_by_key(|&(_, &r)| mid(r).abs_diff(py)) else { return vec![] };
    let pitch = rows
        .windows(2)
        .enumerate()
        .filter(|(i, _)| i.abs_diff(idx) < 3)
        .map(|(_, p)| mid(p[1]) - mid(p[0]))
        .filter(|s| (12..=90).contains(s))
        .min()
        .unwrap_or(0);
    if pitch == 0 || (py - mid(row)).abs() > pitch / 2 {
        return vec![];
    }
    let aligned = |a, b| ((mid(a) - mid(b)).abs() - pitch).abs() <= 4.max(pitch / 5);
    let (mut top, mut end) = (idx, idx);
    while top > 0 && aligned(rows[top - 1], rows[top]) {
        top -= 1
    }
    while end + 1 < rows.len() && aligned(rows[end], rows[end + 1]) {
        end += 1
    }
    if end - top < 2 {
        return vec![];
    }
    let lines = &rows[top..=end];
    let enough = (lines.len() * 2).div_ceil(3);
    let columns = spans(x0..x1, 18, &|x| lines.iter().any(|&(a, b)| (a..b).any(|y| ink(x, y))));
    let columns = columns
        .into_iter()
        .filter(|&(l, r)| {
            r - l >= 8 && lines.iter().filter(|&&(a, b)| (l..r).any(|x| (a..b).any(|y| ink(x, y)))).count() >= enough
        })
        .collect::<Vec<_>>();
    let Some(&(first, _)) = columns.first() else { return vec![] };
    let last = columns.last().unwrap().1;
    if last - first < 60 || first == x0 && last == x1 {
        return vec![];
    }
    let l = (first - 10).max(x0);
    let r = (last + 10).min(x1);
    let t = (mid(rows[top]) - pitch / 2).min(rows[top].0 - 2).max(y0);
    let b = (mid(rows[end]) + pitch / 2).max(rows[end].1 + 2).min(y1);
    let a = (mid(row) - pitch / 2).max(t);
    let z = (a + pitch).min(b);
    let all = rect(l, t, r - l, b - t);
    if !all.hit(px, py) {
        return vec![];
    }
    // 单个文本块只推荐整段，避免在 IDE 中吸附单个标点。
    if columns.len() == 1 {
        return if lines.len() >= 4 { vec![all] } else { vec![] };
    }
    let mut found = vec![all];
    if py >= a && py < z {
        found.push(rect(l, a, r - l, z - a));
        for (i, &(left, right)) in columns.iter().enumerate() {
            let x = if i == 0 { l } else { (columns[i - 1].1 + left) / 2 };
            let x2 = columns.get(i + 1).map_or(r, |v| (v.0 + right) / 2);
            if px >= x && px < x2 {
                found.push(rect(x, a, x2 - x, z - a));
                found.push(rect(x, t, x2 - x, b - t));
                break;
            }
        }
    }
    found
}
/// 按多条连续横线识别表格行和整表。允许间隔短线穿过竖向边框。
fn table_ranges(source: &Canvas, parent: Area, (px, py): (i32, i32), cell: Option<Area>) -> Vec<Area> {
    let mut out = vec![];
    if !parent.hit(px, py)
        || parent.x < 0
        || parent.y < 0
        || parent.x + parent.w > source.w
        || parent.y + parent.h > source.h
    {
        return out;
    }
    let pixels = source.pixels();
    let edge = |x: i32, y: i32| {
        let p = (y * source.w + x) as usize;
        let a = pixels[p];
        let b = pixels[p - source.w as usize];
        [0, 8, 16].iter().any(|&s| ((a >> s) & 255u32).abs_diff((b >> s) & 255u32) >= 8)
    };
    let mut lines = Vec::new();
    for y in (py - 900).max(parent.y + 1)..=(py + 900).min(parent.y + parent.h - 1) {
        if !edge(px, y) {
            continue;
        }
        let mut l = px;
        let mut r = px;
        for dir in [-1, 1] {
            let mut missing = 0;
            let mut x = px + dir;
            while x >= parent.x && x < parent.x + parent.w {
                if edge(x, y) {
                    if dir < 0 {
                        l = x
                    } else {
                        r = x
                    }
                    missing = 0
                } else {
                    missing += 1;
                    if missing > 3 {
                        break;
                    }
                }
                x += dir;
            }
        }
        if r - l >= 90 && lines.last().is_none_or(|&(_, last, _)| y - last > 2) {
            lines.push((l, y, r))
        }
    }
    let Some(i) = lines.iter().rposition(|&(_, y, _)| y <= py) else { return out };
    let Some(&(_, bottom, _)) = lines.get(i + 1) else { return out };
    let (left, top, right) = lines[i];
    let similar = |(l, y, r): (i32, i32, i32)| l.abs_diff(left) < 8 && r.abs_diff(right) < 8 && y >= parent.y;
    if !(12..=175).contains(&(bottom - top)) || !similar(lines[i + 1]) {
        return out;
    }
    let (mut start, mut end) = (i, i + 1);
    while start > 0 && similar(lines[start - 1]) && (12..=175).contains(&(lines[start].1 - lines[start - 1].1)) {
        start -= 1
    }
    while end + 1 < lines.len() && similar(lines[end + 1]) && (12..=175).contains(&(lines[end + 1].1 - lines[end].1)) {
        end += 1
    }
    if end - start < 2 && cell.is_none() {
        return out;
    }
    // 横竖边同色时，交点本身与上方没有色差，补回两端相连的外框。
    let line = &pixels[(top * source.w) as usize..((top + 1) * source.w) as usize];
    let left = if left > parent.x && line[left as usize] == line[left as usize - 1] { left - 1 } else { left };
    let right = if right + 1 < parent.x + parent.w && line[right as usize] == line[right as usize + 1] {
        right + 1
    } else {
        right
    };
    out.push(rect(left, top, right - left + 1, bottom - top + 1));
    if end - start >= 2 {
        out.push(rect(left, lines[start].1, right - left + 1, lines[end].1 - lines[start].1 + 1));
        // 有水平分隔线的网页只给行与整表；竖线贯穿相邻行时，再把单元格拓展成列。
        if let Some(c) =
            cell.filter(|c| c.y.abs_diff(top) <= 2 && (c.y + c.h - 1).abs_diff(bottom) <= 2 && c.w < right - left)
        {
            let y0 = lines[start].1;
            let y1 = lines[end].1;
            let vertical = |x: i32, step: i32| {
                let n = (y1 - y0).min(64);
                (0..n)
                    .filter(|i| {
                        let y = y0 + 1 + i * (y1 - y0 - 1) / n;
                        let p = (y * source.w + x) as usize;
                        let a = pixels[p];
                        let b = pixels[(p as i32 + step) as usize];
                        [0, 8, 16].iter().any(|&s| ((a >> s) & 255u32).abs_diff((b >> s) & 255u32) >= 8)
                    })
                    .count() as i32
                    * 10
                    >= n * 8
            };
            if vertical(c.x, 1) && vertical(c.x + c.w - 1, -1) {
                out.push(rect(c.x, y0, c.w, y1 - y0 + 1))
            }
        }
    }
    out
}
pub fn bordered_region(source: &Canvas, bounds: Area, (px, py): (i32, i32)) -> Option<Area> {
    if !bounds.hit(px, py)
        || bounds.w < 18
        || bounds.h < 12
        || bounds.x < 0
        || bounds.y < 0
        || bounds.x + bounds.w > source.w
        || bounds.y + bounds.h > source.h
    {
        return None;
    }
    let pixels = source.pixels();
    let at = |x: i32, y: i32| pixels[(y * source.w + x) as usize];
    let contrast =
        |a: u32, b: u32| [0, 8, 16].iter().any(|shift| ((a >> *shift) & 255u32).abs_diff((b >> *shift) & 255u32) >= 8);
    let mut edges = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    for (dir, edge) in edges.iter_mut().enumerate() {
        let horizontal = dir >= 2;
        let (o, limit, center, low, high) = if horizontal {
            (py, if dir == 2 { bounds.y } else { bounds.y + bounds.h - 1 }, px, bounds.x, bounds.x + bounds.w - 1)
        } else {
            (px, if dir == 0 { bounds.x } else { bounds.x + bounds.w - 1 }, py, bounds.y, bounds.y + bounds.h - 1)
        };
        let sign = if dir % 2 == 0 { -1 } else { 1 };
        let start = (center - 8).max(low);
        let end = (center + 8).min(high);
        for d in 1..=(limit - o).abs().min(if horizontal { 750 } else { 1200 }) {
            let a = o + d * sign;
            let mut n = 0;
            for b in start..=end {
                let (p, q) = if horizontal { (at(b, a), at(b, a - sign)) } else { (at(a, b), at(a - sign, b)) };
                if contrast(p, q) {
                    n += 1
                }
                if b - start + 1 - n > (end - start + 1) / 3 {
                    break;
                }
            }
            if n * 3 >= (end - start + 1) * 2 && edge.last().is_none_or(|last: &i32| last.abs_diff(a) > 2) {
                edge.push(a);
                if edge.len() == 4 {
                    break;
                }
            }
        }
        if edge.is_empty() {
            return None;
        }
    }
    let continuous = |line: i32, start: i32, end: i32, horizontal: bool, sign: i32| {
        let span = end - start - 1;
        if span < 6 {
            return false;
        }
        let n = span.min(48);
        let mut found = 0;
        for i in 0..n {
            let p = start + 1 + i * span / n;
            if if horizontal {
                contrast(at(p, line), at(p, line + sign))
            } else {
                contrast(at(line, p), at(line + sign, p))
            } {
                found += 1
            }
        }
        found * 10 >= n * 8
    };
    let mut best = None;
    for &l in &edges[0] {
        for &r in &edges[1] {
            if r - l < 18 {
                continue;
            }
            for &t in &edges[2] {
                for &b in &edges[3] {
                    if b - t < 12 || best.is_some_and(|a: Area| a.w * a.h <= (r - l + 1) * (b - t + 1)) {
                        continue;
                    }
                    if continuous(l, t, b, false, 1)
                        && continuous(r, t, b, false, -1)
                        && continuous(t, l, r, true, 1)
                        && continuous(b, l, r, true, -1)
                    {
                        best = Some(rect(l, t, r - l + 1, b - t + 1))
                    }
                }
            }
        }
    }
    best
}
fn handles(c: &mut Canvas, r: Area) {
    for x in [r.x, r.x + r.w / 2, r.x + r.w] {
        for y in [r.y, r.y + r.h / 2, r.y + r.h] {
            if x == r.x + r.w / 2 && y == r.y + r.h / 2 {
                continue;
            }
            c.rounded(rect(x - 4, y - 4, 9, 9), 3, WHITE);
            c.rounded(rect(x - 3, y - 3, 7, 7), 2, BLUE)
        }
    }
}
/// 框选前、拖动中默认显示原始像素。靠近边缘时在光标另一侧显示，导出只读底图。
fn draw_lens(c: &mut Canvas, pixels: &[u32; 187], (x, y): (i32, i32), dpi: f32, avoid: Area, format: usize) {
    if !c.area().hit(x, y) {
        return;
    }
    let k = dpi.min(c.w as f32 / 214.).min(c.h as f32 / 196.).max(0.1);
    let (w, h) = ((c.w as f32 / k) as i32, (c.h as f32 / k) as i32);
    let (mx, my) = ((x as f32 / k) as i32, (y as f32 / k) as i32);
    let (left, top) = [(mx + 19, my + 21), (mx - 203, my + 21), (mx + 19, my - 184), (mx - 203, my - 184)]
        .into_iter()
        .filter(|(u, v)| *u >= 4 && *v >= 4 && u + 188 <= w && v + 164 <= h)
        .min_by_key(|(u, v)| {
            let dx = (avoid.x + avoid.w).min(((u + 184) as f32 * k) as i32) - avoid.x.max((*u as f32 * k) as i32);
            let dy = (avoid.y + avoid.h).min(((v + 160) as f32 * k) as i32) - avoid.y.max((*v as f32 * k) as i32);
            dx.max(0) * dy.max(0)
        })
        .unwrap_or(((mx + 19).clamp(2, (w - 186).max(2)), (my + 21).clamp(2, (h - 162).max(2))));
    c.scale(k);
    let a = rect(left, top, 184, 160);
    c.shadow(a, 11);
    c.rounded(a, 11, 0xff16283c);
    let col = pixels[93] & 0xffffff;
    let (cx, cy) = (left + 92, top + 63);
    let grid = rect(cx - 85, cy - 55, 170, 110);
    // 采样 17 × 11 邻域，边界外留暗色，不重复边缘像素。
    for j in -5..=5 {
        for i in -8..=8 {
            if c.area().hit(x + i, y + j) {
                let sample = pixels[((j + 5) * 17 + i + 8) as usize];
                c.fill(rect(cx + i * 10 - 5, cy + j * 10 - 5, 10, 10), sample)
            }
        }
    }
    for i in 1..17 {
        c.fill(rect(grid.x + i * 10, grid.y, 1, grid.h), 0x44354050)
    }
    for j in 1..11 {
        c.fill(rect(grid.x, grid.y + j * 10, grid.w, 1), 0x44354050)
    }
    c.outline(rect(cx - 6, cy - 6, 12, 12), false, 3., WHITE);
    c.outline(rect(cx - 6, cy - 6, 12, 12), false, 1.7, BLUE);
    c.rounded(rect(left + 9, top + 129, 20, 20), 5, WHITE);
    c.rounded(rect(left + 10, top + 130, 18, 18), 4, col | 0xff000000);
    if format == 0 {
        c.text(&format!("#{col:06X}"), rect(left + 33, top + 121, 73, 36), 12, WHITE, true, false);
        c.text(&format!("{x}, {y}"), rect(left + 102, top + 121, 78, 36), 11, 0xffc9d9e9, false, true);
    } else {
        c.text(&color_value(col, format), rect(left + 32, top + 121, 149, 21), 11, WHITE, true, true);
        c.text(&format!("{x}, {y}"), rect(left + 32, top + 139, 149, 17), 10, 0xffc9d9e9, false, true);
    }
    c.scale(1.);
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn color_models_and_recent_slots() {
        assert_eq!(color_value(0xffff0000, 2), "hsl(0, 100.0%, 50.0%)");
        assert_eq!(color_value(0xff00ff00, 3), "hsv(120, 100.0%, 100.0%)");
        assert_eq!(color_value(0xff000000, 2), "hsl(0, 0.0%, 0.0%)");
        let _rt = Runtime::start().unwrap();
        let mut ed = Editor::new(Canvas::new(200, 160).unwrap(), false);
        for i in 0..8 {
            ed.custom_color(0xff123400 + i)
        }
        ed.custom_color(0xff123406);
        assert_eq!(ed.recent.len(), 6);
        assert_eq!(ed.recent[0], 0xff123406);
        assert_eq!(ed.ink(), 0xff123406);
        ed.compact = true;
        assert_eq!(ed.visible_tools(1920, 1.), [0, 1, 2, 3, 5, 4, 31, 6, 30, 32, 7, 8, 9, 10, 11, 12]);
        assert_eq!(bar_action(32, false), Act::Ocr);
        assert_eq!(ed.visible_tools(800, 1.25), [0, 1, 2, 3, 5, 4, 6, 30, 7, 8, 9, 10, 11, 12]);
    }
    #[test]
    fn faint_grid_cell_row_column_and_table() {
        let _rt = Runtime::start().unwrap();
        let mut src = Canvas::new(600, 300).unwrap();
        src.clear(WHITE);
        // 直接填真实位图，避免 GDI+ 把 1px 分隔线混合到邻行。
        for x in [80, 180, 280, 380] {
            for y in 30..=150 {
                src.data()[y * 600 + x] = 0xfff6f6f6
            }
        }
        for y in [30, 60, 90, 120, 150] {
            src.data()[y * 600 + 80..=y * 600 + 380].fill(0xfff6f6f6)
        }
        let p = (231, 78);
        let cell = bordered_region(&src, src.area(), p);
        assert_eq!(cell, Some(rect(180, 60, 101, 31)));
        let ranges = table_ranges(&src, src.area(), p, cell);
        assert_eq!(ranges, [rect(80, 60, 301, 31), rect(80, 30, 301, 121), rect(180, 30, 101, 121)]);
        for y in 91..150 {
            src.data()[y * 600 + 180] = WHITE
        }
        assert!(!table_ranges(&src, src.area(), p, cell).contains(&rect(180, 30, 101, 121)));
    }
    #[test]
    fn borderless_repeats_on_light_and_dark_but_ignores_decorations() {
        let _rt = Runtime::start().unwrap();
        for (bg, fg) in [(WHITE, 0xff302e26), (0xff282c3a, 0xffdeddee)] {
            let mut c = Canvas::new(570, 310).unwrap();
            c.clear(bg);
            for y in [43, 73, 103, 133] {
                for x in [42, 200, 360] {
                    c.fill(rect(x, y, 96, 13), fg)
                }
            }
            let regions = spaced_text(&c, c.area(), (208, 108));
            assert_eq!(regions.len(), 4);
            assert!(regions.iter().all(|r| r.hit(208, 108)));
            assert!(regions.iter().any(|r| r.w < 200 && r.h == 30));
            assert!(spaced_text(&c, c.area(), (41, 240)).is_empty());
            c.clear(bg);
            for y in [30, 53, 76, 99] {
                c.fill(rect(65, y, 208, 10), fg)
            }
            assert_eq!(spaced_text(&c, c.area(), (99, 80)).len(), 1);
            c.clear(bg);
            c.fill(rect(40, 50, 160, 30), fg);
            assert!(spaced_text(&c, c.area(), (43, 57)).is_empty())
        }
    }
    #[test]
    fn table_row_and_full_table_without_vertical_lines() {
        let _rt = Runtime::start().unwrap();
        let mut source = Canvas::new(640, 480).unwrap();
        source.clear(WHITE);
        for y in [100, 140, 180, 220] {
            source.data()[y * 640 + 50..y * 640 + 550].fill(0xfff1f1f1);
        }
        let ranges = table_ranges(&source, source.area(), (170, 166), None);
        assert_eq!(ranges, [rect(50, 140, 500, 41), rect(50, 100, 500, 121)]);
        assert!(table_ranges(&source, source.area(), (100, 470), None).is_empty());
    }
    #[test]
    fn snap_grid_respects_drag_and_toolbar_capacity() {
        let _rt = Runtime::start().unwrap();
        let mut src = Canvas::new(1280, 720).unwrap();
        src.clear(WHITE);
        assert_eq!(bordered_region(&src, src.area(), (110, 60)), None);
        for x in [32, 142, 252] {
            src.fill(rect(x, 41, 1, 65), 0xffd8dce0)
        }
        for y in [41, 73, 105] {
            src.fill(rect(32, y, 221, 1), 0xffd8dce0)
        }
        // GDI+ 抗锯齿会把一条线分布在相邻像素，允许视觉边界偏一像素。
        let soft = bordered_region(&src, src.area(), (110, 60)).unwrap();
        assert!(
            soft.x.abs_diff(32) <= 1
                && soft.y.abs_diff(41) <= 1
                && soft.w.abs_diff(111) <= 1
                && soft.h.abs_diff(33) <= 1
        );
        // 精确的单像素网格则要求四边与源像素完全重合。
        src.clear(WHITE);
        let pixels = src.data();
        for y in 41..=105 {
            for x in 32..=252 {
                if [32, 142, 252].contains(&x) || [41, 73, 105].contains(&y) {
                    pixels[y * 1280 + x] = 0xffd8dce0;
                }
            }
        }
        let mut ed = Editor::new(src, false);
        ed.candidates = vec![ed.bounds()];
        ed.elements = true;
        let (tx, rx) = std::sync::mpsc::channel();
        ed.probe_at = (74, 85);
        ed.probe = Some(std::thread::spawn(move || {
            rx.recv().unwrap();
            vec![rect(100, 45, 30, 25)]
        }));
        ed.pointer = (110, 60);
        assert_eq!(ed.refine().unwrap(), (true, true));
        assert_eq!(ed.suggested(ed.pointer), rect(32, 41, 111, 33));
        assert_eq!(ed.refine().unwrap(), (false, true));
        tx.send(()).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while !ed.probe.as_ref().unwrap().is_finished() {
            assert!(std::time::Instant::now() < deadline);
            std::thread::yield_now();
        }
        assert_eq!(ed.refine().unwrap(), (true, false));
        assert!(!ed.regions.contains(&rect(100, 45, 30, 25)));
        ed.begin(ed.pointer, String::new());
        ed.end((111, 61));
        assert_eq!(ed.area, rect(32, 41, 111, 33));
        ed.area = Area::default();
        ed.begin(ed.pointer, String::new());
        ed.end((213, 165));
        assert_eq!(ed.area, rect(110, 60, 103, 105));
        assert_eq!(ed.visible_tools(1920, 1.5).len(), BAR_NAMES.len());
        let narrow = ed.visible_tools(800, 1.25);
        assert!((0..13).all(|id| narrow.contains(&id)) && narrow.len() < BAR_NAMES.len());
    }
    #[test]
    fn stroke_style_undo_and_persist() {
        let _rt = Runtime::start().unwrap();
        let mut ed = Editor::new(Canvas::new(800, 400).unwrap(), true);
        ed.choose(3);
        ed.begin((24, 60), String::new());
        ed.end((670, 60));
        let original = ed.export().unwrap();
        ed.cycle_stroke();
        let dashed = ed.export().unwrap();
        assert_ne!(original.pixels(), dashed.pixels());
        ed.cycle_stroke();
        assert_ne!(ed.export().unwrap().pixels(), dashed.pixels());
        let mut s = crate::model::State::default();
        assert!(ed.save_style(&mut s));
        assert_eq!(s.stroke_style, 2);
        ed.undo();
        assert_eq!(ed.export().unwrap().pixels(), dashed.pixels());
    }
    #[test]
    fn sequential_badges_undo_redo_and_export() {
        let _rt = Runtime::start().unwrap();
        let mut ed = Editor::new(Canvas::new(900, 500).unwrap(), true);
        let original = ed.export().unwrap();
        ed.choose(15);
        for x in [100, 180, 260] {
            ed.begin((x, 140), String::new());
        }
        assert_eq!(ed.marks.iter().map(|m| m.label.as_str()).collect::<Vec<_>>(), ["1", "2", "3"]);
        ed.undo();
        assert_eq!(ed.next_step(), 3);
        ed.redo();
        assert_eq!(ed.next_step(), 4);
        ed.duplicate();
        assert_eq!(ed.marks.last().unwrap().label, "4");
        ed.width(4);
        ed.undo();
        assert_eq!(ed.marks.last().unwrap().size, 16);
        let stamped = ed.export().unwrap();
        assert_eq!(original.area(), stamped.area());
        assert_ne!(original.pixels(), stamped.pixels());
        let mut s = crate::model::State::default();
        ed.save_style(&mut s);
        assert_eq!(s.badge_size, 20);
    }

    #[test]
    fn group_layer_order_and_cancel_preserve_geometry() {
        let _rt = Runtime::start().unwrap();
        let mut ed = Editor::new(Canvas::new(600, 400).unwrap(), true);
        for n in 0..3 {
            ed.choose(1);
            ed.recolor(n as usize);
            ed.begin((60 + n * 110, 50 + n * 30), String::new());
            ed.end((140 + n * 110, 120 + n * 30));
        }
        ed.choose(0);
        ed.begin_pick((20, 25));
        ed.end((265, 165));
        assert_eq!(ed.members(), [0, 1]);
        ed.layers(6);
        assert_eq!(ed.marks[0].bounds().x, ed.marks[1].bounds().x);
        ed.undo();
        assert_eq!(ed.marks[1].bounds().x, 170);
        ed.layers(4);
        ed.layers(2);
        assert_eq!(ed.members(), [1, 2]);
        assert_eq!(ed.marks[0].ink, COLORS[2]);
        ed.begin((80, 80), String::new());
        ed.drag((96, 94));
        ed.cancel_drag();
        assert_eq!(ed.marks[2].bounds().x, 170);
        ed.begin((80, 80), String::new());
        ed.end((96, 94));
        assert_eq!(ed.marks[1].bounds().x, 76);
        assert_eq!(ed.marks[2].bounds().x, 186);
        ed.undo();
        assert_eq!(ed.marks[2].bounds().x, 170);
        ed.layers(5);
        assert!(!ed.multi());
        ed.remove_selected();
        assert_eq!(ed.marks.len(), 2);
    }
    #[test]
    fn widths_are_independent_and_editable() {
        let _rt = Runtime::start().unwrap();
        let mut ed = Editor::new(Canvas::new(800, 400).unwrap(), true);
        ed.choose(5);
        ed.width(3);
        ed.choose(4);
        assert_eq!(ed.size, 3);
        ed.width(5);
        ed.begin((140, 80), String::new());
        ed.end((326, 142));
        ed.width(2);
        assert_eq!(ed.marks[0].size, 10);
        ed.undo();
        assert_eq!(ed.marks[0].size, 8);
        ed.choose(5);
        assert_eq!(ed.size, 6);
        ed.choose(7);
        ed.width(4);
        ed.toggle_bold();
        ed.begin((200, 265), "文字".into());
        ed.end((200, 265));
        assert_eq!(ed.marks[1].size, 7);
        assert!(!ed.marks[1].bold);
        ed.toggle_bold();
        assert!(ed.marks[1].bold);
        ed.width(80);
        assert_eq!(ed.marks[1].size, 48);
    }
    #[test]
    fn guides_and_dark_toolbar_do_not_modify_the_export() {
        let _rt = Runtime::start().unwrap();
        let mut src = Canvas::new(1024, 720).unwrap();
        src.clear(WHITE);
        let mut ed = Editor::new(src, false);
        ed.area = rect(130, 100, 600, 430);
        ed.bar_order = vec![0, 7, 3];
        ed.dark = true;
        let mut out = Canvas::new(1024, 720).unwrap();
        let mut hits = vec![];
        ed.draw(&mut out, &mut hits, Act::None, 1.5);
        assert!(hits.iter().any(|(_, a)| *a == Act::Mark(4)));
        assert!(!hits.iter().any(|(_, a)| *a == Act::Mark(1)));
        assert!(ed.export().unwrap().pixels().iter().all(|&p| p == WHITE));
        ed.choose(1);
        ed.begin((190, 180), String::new());
        ed.end((300, 250));
        let before = ed.export().unwrap();
        assert!(ed.reselect());
        ed.undo();
        assert_eq!(ed.export().unwrap().pixels(), before.pixels());
    }
    #[test]
    fn suggested_window_tracks_pointer_and_drag_takes_priority() {
        let _rt = Runtime::start().unwrap();
        let mut ed = Editor::new(Canvas::new(900, 600).unwrap(), false);
        let front = rect(200, 85, 425, 270);
        let behind = rect(32, 55, 608, 429);
        ed.candidates = vec![front, behind];
        assert_eq!(ed.suggested((38, 123)), behind);
        assert_eq!(ed.suggested((271, 122)), front);
        assert_eq!(ed.suggested((823, 254)), Area::default());
        ed.begin((270, 121), String::new());
        ed.end((271, 122));
        assert_eq!(ed.area, front);
        ed.begin((70, 112), String::new());
        ed.end((500, 360));
        assert_eq!(ed.area, rect(70, 112, 430, 248));
    }
    #[test]
    fn window_and_bounds() {
        let _rt = Runtime::start().unwrap();
        let mut ed = Editor::new(Canvas::new(640, 400).unwrap(), false);
        let picked_marks = rect(10, 20, 100, 200);
        ed.candidates = vec![picked_marks, ed.bounds()];
        ed.begin((44, 55), String::new());
        ed.end((44, 55));
        assert_eq!(ed.area, picked_marks);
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
        e.undo();
        assert_eq!(e.current_size(), (121, 79));
        assert!(!e.dirty());
        e.redo();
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
    fn toolbar_scale_preserves_export_and_hits() {
        let _rt = Runtime::start().unwrap();
        let mut photo = Canvas::new(600, 350).unwrap();
        photo.clear(0xff245abc);
        for (w, h, dpi) in [(1920, 1200, 1.5), (1366, 768, 1.25), (800, 600, 2.), (540, 960, 1.5)] {
            let mut ed = Editor::existing(photo.crop(photo.area()).unwrap(), w, h).unwrap();
            ed.choose(7);
            ed.begin((ed.area.x + 18, ed.area.y + 18), "中文".into());
            let mut target = Canvas::new(w, h).unwrap();
            for preview in [false, true] {
                if preview {
                    ed.preview_effect(6).unwrap()
                }
                let mut hits = vec![];
                ed.draw(&mut target, &mut hits, Act::None, dpi);
                for (r, a) in &hits {
                    assert!(
                        target.area().hit(r.x, r.y) && target.area().hit(r.x + r.w - 1, r.y + r.h - 1),
                        "{w} × {h} {a:?} {r:?}"
                    );
                    if *a != Act::Toolbar {
                        assert_eq!(crate::desk::hit(&hits, r.x + r.w / 2, r.y + r.h / 2), *a)
                    }
                }
                assert_eq!(ed.export().unwrap().area(), photo.area())
            }
        }
    }
    #[test]
    fn effects_preview_is_transactional() {
        let _rt = Runtime::start().unwrap();
        let mut original = Canvas::new(640, 480).unwrap();
        original.clear(0xff554433);
        let mut e = Editor::existing(original, 1280, 760).unwrap();
        e.preview_effect(5).unwrap();
        let track = rect(20, 0, 200, 30);
        e.slide(200, track);
        let first = e.preview.as_ref().unwrap().result.pixels()[0];
        e.slide(30, track);
        e.slide(200, track);
        assert_eq!(first, e.preview.as_ref().unwrap().result.pixels()[0]);
        assert!(e.undo.is_empty());
        e.finish_preview(false).unwrap();
        assert!(!e.dirty());
        e.preview_effect(5).unwrap();
        e.slide(200, track);
        e.finish_preview(true).unwrap();
        assert_eq!(e.export().unwrap().pixels()[0], first);
        assert_eq!(e.undo.len(), 1);
        e.undo();
        assert!(!e.dirty())
    }
    #[test]
    fn editable_text_and_insertion() {
        let _rt = Runtime::start().unwrap();
        let mut e = Editor::existing(Canvas::new(240, 130).unwrap(), 900, 640).unwrap();
        let p = (e.area.x + 20, e.area.y + 20);
        e.choose(7);
        e.begin(p, "初稿".into());
        e.edit_label("修订\n正文".into());
        e.width(1);
        e.duplicate();
        assert_eq!(e.marks.len(), 2);
        assert_eq!(e.selected_text(), Some("修订\n正文"));
        assert_eq!(e.marks[1].size, 4);
        e.undo();
        e.undo();
        e.undo();
        assert_eq!(e.selected_text(), Some("初稿"));
        e.insert(Canvas::new(40, 40).unwrap());
        let b = e.marks[1].bounds();
        e.begin((b.x + b.w, b.y + b.h), String::new());
        e.end((b.x + 75, b.y + 48));
        assert_eq!(e.marks[1].bounds(), rect(b.x, b.y, 75, 48));
        e.undo();
        assert_eq!(e.marks[1].bounds(), b);
        e.whiteboard();
        e.undo();
        assert!(!e.white)
    }
    #[test]
    fn drag_inside_and_resize_without_losing_selection() {
        let _rt = Runtime::start().unwrap();
        let mut e = Editor::new(Canvas::new(480, 300).unwrap(), false);
        e.area = rect(20, 40, 120, 80);
        e.begin((70, 60), String::new());
        e.end((95, 90));
        assert_eq!(e.area, rect(45, 70, 120, 80));
        e.begin((165, 150), String::new());
        e.end((220, 180));
        assert_eq!(e.area, rect(45, 70, 175, 110));
        e.begin((45, 70), String::new());
        e.drag((320, 240));
        e.cancel_drag();
        assert_eq!(e.area, rect(45, 70, 175, 110));
        e.begin((75, 100), String::new());
        e.end((75, 100));
        assert_eq!(e.area, rect(45, 70, 175, 110));
    }
    #[test]
    fn filter_keeps_annotations_and_history() {
        let _rt = Runtime::start().unwrap();
        let mut img = Canvas::new(320, 160).unwrap();
        img.clear(0xff2255aa);
        let mut e = Editor::existing(img, 840, 600).unwrap();
        let (x, y) = (e.area.x + 12, e.area.y + 20);
        e.choose(1);
        e.begin((x, y), String::new());
        e.end((x + 39, y + 29));
        let annotated = e.export().unwrap();
        e.transform(8, 0, 0).unwrap();
        assert_eq!(e.marks.len(), 1, "滤镜不应合并矩形标注");
        let filtered = e.export().unwrap();
        e.recolor(2);
        assert_ne!(e.export().unwrap().pixels(), filtered.pixels());
        e.undo();
        assert_eq!(e.export().unwrap().pixels(), filtered.pixels());
        e.undo();
        assert_eq!(e.export().unwrap().pixels(), annotated.pixels());
        e.undo();
        assert!(!e.dirty());
        e.redo();
        e.redo();
        assert_eq!(e.export().unwrap().pixels(), filtered.pixels());
        e.transform(0, 0, 0).unwrap();
        e.undo();
        assert_eq!(e.marks.len(), 1);
    }
    #[test]
    fn multi_selection_and_opaque_redaction() {
        let _rt = Runtime::start().unwrap();
        let mut source = Canvas::new(720, 640).unwrap();
        source.clear(0xff112233);
        let mut ed = Editor::new(source, false);
        ed.area = rect(10, 18, 120, 94);
        ed.aspect(16, 9);
        assert_eq!(ed.area.w * 9, ed.area.h * 16);
        ed.cover_lines(&[rect(10, 10, 10, 10)], 112, 63);
        assert_eq!(ed.export().unwrap().pixels()[12 * 112 + 10], 0xff192030);
        ed.undo();
        assert!(ed.export().unwrap().pixels().iter().all(|v| *v == 0xff112233));
        ed.next_region().unwrap();
        ed.area = rect(20, 150, 30, 45);
        ed.combine(true).unwrap();
        let pixels = ed.export().unwrap();
        assert_eq!((pixels.w, pixels.h), (112, 108));
        assert_eq!(pixels.pixels()[107 * 112], WHITE);
        assert_eq!(pixels.pixels()[107 * 112 + 53], 0xff112233)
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
