//! 工程仅保存裁出的底图、当前可见的标注及独立插图，不包含屏幕、文件路径或撤销缓存。
use super::*;
use std::io::Read;
use std::path::Path;

const MAGIC: &[u8] = b"RACKSHOT\x01";
const MAX_FILE: usize = 192 * 1024 * 1024;
const MAX_MARKS: usize = 4 * 1024 * 1024;
const MAX_PIXELS: u64 = 80_000_000;
fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "工程不完整、版本不支持或尺寸超限")
}

impl Mark {
    /// 屏幕、工程和批量输出共用坐标变换。倍率和暗度没有像素单位。
    pub(super) fn project(&self, from: Area, to: Area) -> Self {
        let mut mark = self.clone();
        let sx = to.w as f64 / from.w.max(1) as f64;
        let sy = to.h as f64 / from.h.max(1) as f64;
        for p in &mut mark.points {
            *p =
                (to.x + ((p.0 - from.x) as f64 * sx).round() as i32, to.y + ((p.1 - from.y) as f64 * sy).round() as i32)
        }
        if !matches!(mark.kind, 17..=19) {
            let base = if mark.kind == 7 { 8 } else { 0 };
            mark.size = (((mark.size + base) as f64 * sx.min(sy)).round() as i32 - base).clamp(1, 1024);
        }
        mark
    }
    pub(super) fn focus(&self, c: &mut Canvas, r: Area) {
        let (l, t) = (r.x.clamp(0, c.w), r.y.clamp(0, c.h));
        let (right, bottom) = ((r.x + r.w).clamp(l, c.w), (r.y + r.h).clamp(t, c.h));
        if right <= l || bottom <= t {
            return;
        }
        if self.kind == 19 {
            let shade = ((self.size.clamp(1, 9) * 255 / 10) as u32) << 24 | 0x091225;
            for band in [
                rect(0, 0, c.w, t),
                rect(0, bottom, c.w, c.h - bottom),
                rect(0, t, l, bottom - t),
                rect(right, t, c.w - right, bottom - t),
            ] {
                c.fill(band, shade)
            }
            c.outline(r, false, 1.5, 0xecffffff);
            return;
        }
        let zoom = self.size.clamp(2, 8);
        let (cx, cy) = (r.x + r.w / 2, r.y + r.h / 2);
        let ellipse = self.kind == 18;
        let width = c.w;
        let height = c.h;
        let stride = width as usize;
        let pixels = c.data();
        // 从轮廓向中心遍历，读取位置总比写入位置更接近中心，无需重复分配整张屏幕。
        let order = |a: i32, b: i32, center: i32| (a..center.clamp(a, b)).chain((center.clamp(a, b)..b).rev());
        for y in order(t, bottom, cy) {
            let source = cy + (y - cy) / zoom;
            if !(0..height).contains(&source) {
                continue;
            }
            let span = if ellipse {
                let v = (2 * (y - r.y) + 1 - r.h) as f64 / r.h as f64;
                ((1. - v * v).max(0.).sqrt() * r.w as f64 / 2.).round() as i32
            } else {
                r.w
            };
            let (x0, x1) = ((cx - span).max(l), (cx + span + 1).min(right));
            if x0 >= x1 {
                continue;
            }
            for x in order(x0, x1, cx) {
                let sx = cx + (x - cx) / zoom;
                if (0..width).contains(&sx) {
                    pixels[y as usize * stride + x as usize] = pixels[source as usize * stride + sx as usize]
                }
            }
        }
        c.outline(r, ellipse, 5., 0xd9ffffff);
        c.outline(r, ellipse, 2.5, self.ink)
    }
}
/// 先遮挡再取样，最后补一次实色遮挡，放大、滤镜和插图都不能重新露出敏感像素。
pub(super) fn draw_layers(c: &mut Canvas, marks: &[Mark], pending: Option<&Mark>) {
    let all = marks.iter().chain(pending);
    for m in all.clone().filter(|m| m.kind == 16) {
        m.draw(c)
    }
    for m in all.clone().filter(|m| m.kind != 16) {
        m.draw(c)
    }
    for m in all.filter(|m| m.kind == 16) {
        m.draw(c)
    }
}

fn put(out: &mut Vec<u8>, data: &[u8]) -> io::Result<()> {
    if data.is_empty() || data.len() > MAX_FILE || out.len() + data.len() + 4 > MAX_FILE {
        return Err(invalid());
    }
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(data);
    Ok(())
}
fn take<'a>(input: &mut &'a [u8], limit: usize) -> io::Result<&'a [u8]> {
    let size = u32::from_le_bytes(input.get(..4).ok_or_else(invalid)?.try_into().unwrap()) as usize;
    if size == 0 || size > limit || size + 4 > input.len() {
        return Err(invalid());
    }
    let data = &input[4..4 + size];
    *input = &input[4 + size..];
    Ok(data)
}
fn decode_png(input: &mut &[u8], remaining: &mut u64) -> io::Result<Canvas> {
    let png = take(input, MAX_FILE)?;
    if png.len() < 33 || !png.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") {
        return Err(invalid());
    }
    let width = u32::from_be_bytes(png[16..20].try_into().unwrap());
    let height = u32::from_be_bytes(png[20..24].try_into().unwrap());
    if !(1..=32768).contains(&width) || !(1..=32768).contains(&height) {
        return Err(invalid());
    }
    *remaining = remaining.checked_sub(width as u64 * height as u64).ok_or_else(invalid)?;
    let pic = Canvas::memory(png, 32768)?;
    if (pic.w, pic.h) != (width as i32, height as i32) {
        return Err(invalid());
    }
    Ok(pic)
}
/// 工作线程只接收纯字节。Rc 和 GDI+ 图像始终在创建它们的线程释放。
pub(crate) struct Stamp(Vec<u8>);
impl Stamp {
    fn encode(marks: &[Mark], area: Area, white: bool, mut remaining: u64) -> io::Result<Self> {
        let mut out = Vec::new();
        if marks.len() > 512 || marks.iter().map(|m| m.points.len()).sum::<usize>() > 160_000 {
            return Err(invalid());
        }
        if marks.iter().any(|m| m.label.len() > 65536 || m.label.lines().count() > 256) {
            return Err(io::Error::other("单条标注过长，请拆成几条后再保存"));
        }
        let meta = serde_json::to_vec(&(area.w, area.h, white, marks))?;
        if meta.len() > MAX_MARKS {
            return Err(invalid());
        }
        put(&mut out, &meta)?;
        for m in marks {
            if let Some(img) = &m.image {
                remaining = remaining.checked_sub(img.w as u64 * img.h as u64).ok_or_else(invalid)?;
                put(&mut out, &img.png()?)?
            }
        }
        Ok(Self(out))
    }
    fn decode(mut input: &[u8], mut remaining: u64) -> io::Result<(Area, bool, Vec<Mark>)> {
        let (w, h, white, mut marks): (i32, i32, bool, Vec<Mark>) =
            serde_json::from_slice(take(&mut input, MAX_MARKS)?).map_err(|_| invalid())?;
        if !(1..=32768).contains(&w) || !(1..=32768).contains(&h) || marks.len() > 512 {
            return Err(invalid());
        }
        let mut points = 0;
        for m in &mut marks {
            points += m.points.len();
            if !matches!(m.kind,1..=9|11|13..=19)
                || m.points.is_empty()
                || points > 160_000
                || m.points.iter().any(|(x, y)| !(0..=w).contains(x) || !(0..=h).contains(y))
                || !(1..=1024).contains(&m.size)
                || m.stroke > 2
                || !matches!(m.turn, 0 | 90 | 180 | 270)
                || m.label.len() > 65536
                || m.label.lines().count() > 256
                || (m.kind == 15 && (m.label.len() > 12 || !m.label.bytes().all(|n| n.is_ascii_digit())))
                || (matches!(m.kind, 17 | 18) && !(2..=8).contains(&m.size))
                || (m.kind == 19 && m.size > 9)
                || (m.kind != 7 && m.kind != 15 && !m.label.is_empty())
            {
                return Err(invalid());
            }
            if m.kind == 14 {
                m.image = Some(Rc::new(decode_png(&mut input, &mut remaining)?))
            }
        }
        if !input.is_empty() {
            return Err(invalid());
        }
        Ok((rect(0, 0, w, h), white, marks))
    }
    pub(crate) fn apply(&self, out: &mut Canvas) -> io::Result<()> {
        let (area, _, marks) = Self::decode(&self.0, MAX_PIXELS)?;
        let marks: Vec<_> = marks.iter().map(|m| m.project(area, out.area())).collect();
        draw_layers(out, &marks, None);
        Ok(())
    }
}
impl Editor {
    fn visible_marks(&self, to: Area) -> io::Result<Vec<Mark>> {
        let r = self.area;
        if r.w < 1 || r.h < 1 {
            return Err(io::Error::other("请先框选画面"));
        }
        let mut marks = Vec::new();
        for m in &self.marks {
            let b = m.bounds();
            if b.x >= r.x + r.w || b.y >= r.y + r.h || b.x + b.w <= r.x || b.y + b.h <= r.y {
                continue;
            }
            if m.points.iter().any(|p| p.0 < r.x || p.0 > r.x + r.w || p.1 < r.y || p.1 > r.y + r.h) {
                return Err(io::Error::other("标注跨出选区，请调整选区或移除越界标注后再保存工程"));
            }
            marks.push(m.project(r, to))
        }
        Ok(marks)
    }
    pub fn stamp(&self) -> io::Result<Stamp> {
        if !self.batch.is_empty() && (self.area != self.bounds() || self.changed || self.white) {
            return Err(io::Error::other("批注基于完整原图，请先撤销裁剪、滤镜或背景调整"));
        }
        let area = rect(0, 0, self.area.w, self.area.h);
        let marks = self.visible_marks(area)?;
        if marks.is_empty() {
            return Err(io::Error::other("请在样图上添加标注后再批量输出"));
        }
        Stamp::encode(&marks, area, false, MAX_PIXELS)
    }
    pub fn project_bytes(&self) -> io::Result<Vec<u8>> {
        if self.busy() || self.pending.is_some() || !self.parts.is_empty() {
            return Err(io::Error::other("请先完成标注并合并多个选区"));
        }
        let mut base = self.background()?;
        // 白板模式没有必要留下被覆盖的桌面。
        if self.white {
            base.clear(WHITE)
        }
        let stamp = Stamp::encode(
            &self.visible_marks(base.area())?,
            base.area(),
            self.white,
            MAX_PIXELS - base.w as u64 * base.h as u64,
        )?;
        let mut data = MAGIC.to_vec();
        put(&mut data, &base.png()?)?;
        if data.len() + stamp.0.len() > MAX_FILE {
            return Err(invalid());
        }
        data.extend_from_slice(&stamp.0);
        Ok(data)
    }
    fn from_project(data: &[u8], w: i32, h: i32) -> io::Result<Self> {
        let mut input = data.strip_prefix(MAGIC).ok_or_else(invalid)?;
        let mut remaining = MAX_PIXELS;
        let base = decode_png(&mut input, &mut remaining)?;
        let (area, white, marks) = Stamp::decode(input, remaining)?;
        if area != base.area() {
            return Err(invalid());
        }
        let mut ed = Self::existing(base, w, h)?;
        ed.white = white;
        // 只为最近的可见图层重建逐步撤销，复杂路径按点数限制快照内存。
        let steps = 48.min(1_000_000 / marks.iter().map(|m| m.points.len() + m.label.len() / 8).sum::<usize>().max(1));
        let first = marks.len().saturating_sub(steps);
        for (i, m) in marks.into_iter().enumerate() {
            if i >= first {
                ed.remember()
            }
            ed.marks.push(m.project(area, ed.area));
        }
        ed.choose(0);
        ed.history_label = "可编辑工程 · 双击文字修改，Ctrl+Shift+E 另存工程".into();
        Ok(ed)
    }
    pub fn open_project(path: &Path, w: i32, h: i32) -> io::Result<Self> {
        let f = std::fs::File::open(path)?;
        if f.metadata()?.len() > MAX_FILE as u64 {
            return Err(invalid());
        }
        let mut bytes = Vec::new();
        f.take(MAX_FILE as u64 + 1).read_to_end(&mut bytes)?;
        if bytes.len() > MAX_FILE {
            return Err(invalid());
        }
        Self::from_project(&bytes, w, h)
    }
    pub fn timeline(&mut self, owner: HWND) {
        let current = self.undo.len();
        let labels: Vec<_> = self
            .undo
            .iter()
            .map(|s| s.marks.len())
            .chain(std::iter::once(self.marks.len()))
            .chain(self.redo.iter().rev().map(|s| s.marks.len()))
            .enumerate()
            .map(|(i, n)| format!("步骤 {i:02}    ·    {n} 个标注"))
            .collect();
        let rows: Vec<_> = labels.iter().enumerate().map(|(i, s)| (i as u32 + 1, s.as_str(), i == current)).collect();
        if let Some(target) = native::popup(owner, &rows).checked_sub(1) {
            self.jump(target as usize)
        }
    }
    fn jump(&mut self, target: usize) {
        let before = self.undo.len();
        for _ in target..before {
            self.undo()
        }
        for _ in before..target.min(before + self.redo.len()) {
            self.redo()
        }
    }
}

/// 原图细节不缩放，四角按圆角裁切，渐变与投影只绘制在新增的画布上。
fn framed(input: &Canvas, style: usize) -> io::Result<(Canvas, i32)> {
    let (from, to) =
        [(0xffd5eaffu32, 0xffa8b4efu32), (0xffffebd7, 0xfff6aea2), (0xff364664, 0xff10192e), (0xfff8fafc, 0xffe5ecf4)]
            [style.min(3)];
    let pad = (input.w.min(input.h) / 13).clamp(12, 112);
    let (w, h) = (input.w + pad * 2, input.h + pad * 2);
    let mut out = Canvas::new(w, h)?;
    let blend = |a: u32, b: u32, v: u32| {
        let mix = |offset: u32| ((((a >> offset) & 255) * (1024 - v) + ((b >> offset) & 255) * v) >> 10) << offset;
        0xff000000 | mix(0) | mix(8) | mix(16)
    };
    for (y, line) in out.data().chunks_exact_mut(w as usize).enumerate() {
        for (x, dst) in line.iter_mut().enumerate() {
            *dst = blend(from, to, x as u32 * 384 / w as u32 + y as u32 * 640 / h as u32)
        }
    }
    let box_ = rect(pad, pad, input.w, input.h);
    let radius = (pad / 3).clamp(4, 24).min(input.w / 2).min(input.h / 2);
    for n in (1..=12).rev() {
        let d = pad * n / 25;
        out.rounded(box_.inset(-d).shifted(0, pad / 6), radius + d, 0x07152944)
    }
    out.rounded(box_.inset(-1), radius + 1, 0xebffffff);
    // 一行只绘制两个边界像素的渐变，内部直接保留原始图像的清晰度。
    for y in 0..input.h {
        let depth = (radius - y.min(input.h - 1 - y)).max(0);
        let edge = if depth > 0 {
            radius as f32 - ((radius * radius) as f32 - (depth as f32 - 0.5).powi(2)).sqrt()
        } else {
            0.
        };
        let left = edge.floor() as i32;
        let off = ((pad + y) * w + pad + left) as usize;
        let src = (y * input.w + left) as usize;
        let len = (input.w - 2 * left) as usize;
        let row = &mut out.data()[off..off + len];
        for (i, (px, bg)) in input.pixels()[src..src + len].iter().zip(row.iter_mut()).enumerate() {
            let alpha = px >> 24;
            let border = if i == 0 || i + 1 == len { edge.fract() } else { 0. };
            if alpha == 255 && border == 0. {
                *bg = *px
            } else if alpha > 0 {
                let c = |offset: u32| (((px >> offset) & 255) * 255 / alpha).min(255) << offset;
                *bg = blend(*bg, c(0) | c(8) | c(16), ((1. - border) * alpha as f32 * 1024. / 255.) as u32)
            }
        }
    }
    Ok((out, pad))
}
fn signature(area: Area, text: &str, style: usize) -> io::Result<Mark> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > 80 || text.contains(['\r', '\n']) {
        return Err(io::Error::other("水印请使用 1 到 80 个单行字符"));
    }
    let sz = (area.w.min(area.h) / 28).clamp(18, 72);
    let mut mark = Mark {
        kind: 7,
        ink: if style == 1 { 0x99213149 } else { 0xbaffffff },
        points: vec![(0, 0)],
        size: (sz - 16) / 2,
        label: text.into(),
        bold: true,
        stroke: 0,
        turn: 0,
        group: 0,
        image: None,
    };
    let b = mark.bounds();
    let margin = (sz * 2 / 3).min(area.w / 20).min(area.h / 20);
    let (x, y) = if style == 2 {
        ((area.w - b.w) / 2, (area.h - b.h) / 2)
    } else {
        (area.w - b.w - margin, area.h - b.h - margin)
    };
    mark.points[0] = (area.x + x.max(0), area.y + y.max(0));
    Ok(mark)
}
pub(crate) fn watermark(pic: &mut Canvas, text: &str, style: usize) -> io::Result<()> {
    let mut mark = signature(pic.area(), text, style)?;
    if style == 3 {
        mark.ink = 0x61ffffff;
        let b = mark.bounds();
        let dx = (b.w + b.h * 2).max(pic.w / 8);
        let dy = (b.h * 4).max(pic.h / 16);
        for (row, y) in (dy / 3..pic.h).step_by(dy as usize).enumerate() {
            for x in (if row % 2 == 0 { dx / 5 } else { -dx / 4 }..pic.w).step_by(dx as usize) {
                mark.points[0] = (x, y);
                mark.draw(pic);
            }
        }
    } else {
        mark.draw(pic)
    }
    Ok(())
}
impl Editor {
    /// 给批注留出移动空间，换背景后仍然可以继续编辑每个标注。
    pub fn beautify(&mut self, style: usize) -> io::Result<()> {
        let base = self.background()?;
        let (out, pad) = framed(&base, style)?;
        let (w, h) = (out.w, out.h);
        let next = Self::existing(out, self.source.w, self.source.h)?;
        let a = next.area;
        let dx = (pad as f64 * a.w as f64 / w as f64).round() as i32;
        let dy = (pad as f64 * a.h as f64 / h as f64).round() as i32;
        let inset = rect(a.x + dx, a.y + dy, (a.w - dx * 2).max(1), (a.h - dy * 2).max(1));
        let marks = self.marks.iter().map(|m| m.project(self.area, inset)).collect();
        self.remember();
        if self.pristine.is_none() {
            self.pristine = Some(Rc::new(base))
        }
        self.capture_region = self.region();
        self.original = next.original;
        self.source = next.source;
        self.area = a;
        self.marks = marks;
        self.selected = None;
        self.show_pointer = false;
        self.editing = true;
        self.guide = true;
        self.changed = true;
        self.choose(0);
        Ok(())
    }
    pub fn signature(&mut self, text: &str, style: usize) -> io::Result<()> {
        let mark = signature(self.area, text, style)?;
        self.remember();
        self.marks.push(mark);
        self.choose(0);
        self.selected = Some(self.marks.len() - 1);
        Ok(())
    }
}

impl Editor {
    pub fn measure_label(&self) -> String {
        let (a, b) = self.measuring.unwrap_or((self.pointer, self.pointer));
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = (dx as f64).hypot(dy as f64);
        let angle = (-(dy as f64)).atan2(dx as f64).to_degrees();
        format!("{} × {} px    ·    {len:.1} px    ·    {angle:.1}°", dx.abs(), dy.abs())
    }
    /// 冻结屏幕只存在当前画布中，角度以向右为零，逆时针为正。
    pub(super) fn draw_ruler(&self, c: &mut Canvas, dpi: f32) {
        let (x, y) = self.pointer;
        let k = dpi.clamp(1., 2.);
        let px = |n: i32| (n as f32 * k).round() as i32;
        c.fill(rect(0, 0, c.w, px(24)), 0xd9132034);
        c.fill(rect(0, px(24), px(24), c.h), 0xd9132034);
        for axis in 0..2 {
            let n = if axis == 0 { c.w } else { c.h };
            for i in (0..n).step_by(10) {
                let line = if i % 100 == 0 {
                    13
                } else if i % 50 == 0 {
                    8
                } else {
                    4
                };
                let mark =
                    if axis == 0 { rect(i, px(24 - line), 1, px(line)) } else { rect(px(24 - line), i, px(line), 1) };
                c.fill(mark, 0x9affffff);
                if i > 0 && i % 100 == 0 {
                    if axis == 1 {
                        c.rotate_text(270, 1, i - 2)
                    }
                    let a = if axis == 0 { rect(i + 3, 0, px(62), px(17)) } else { rect(0, 0, px(62), px(17)) };
                    c.literal(&i.to_string(), a, px(11), WHITE, false, false);
                    if axis == 1 {
                        c.rotate_text(0, 0, 0)
                    }
                }
            }
        }
        c.fill(rect(x, 0, 1, c.h), 0xbaff555c);
        c.fill(rect(0, y, c.w, 1), 0xbaff555c);
        if let Some((a, b)) = self.measuring {
            let r = Area::between(a, b);
            c.fill(r, 0x251b90ff);
            c.pen_stroke(&[a, (b.0, a.1), b, (a.0, b.1), a], 1.5, 0xff4295fd, 1);
            c.stroke(&[a, b], 2.5, 0xfffa654a);
            for p in [a, b] {
                c.rounded(rect(p.0 - 5, p.1 - 5, 10, 10), 5, WHITE);
                c.rounded(rect(p.0 - 3, p.1 - 3, 6, 6), 3, 0xfffd553e);
            }
        }
        let w = px(376).min(c.w - 16);
        let h = px(69);
        let r =
            rect((x + px(18)).min(c.w - w - 6), if y + h + px(24) > c.h { y - h - px(12) } else { y + px(18) }, w, h);
        c.rounded(r, px(12), 0xf316253d);
        let title = if self.measuring.is_some() {
            self.measure_label()
        } else {
            format!("X {x}    Y {y}    ·    拖动测量像素距离")
        };
        c.text(&title, rect(r.x, r.y + px(3), w, px(34)), px(17), WHITE, true, true);
        c.text(
            "宽 × 高  ·  长度  ·  角度       Ctrl+C 复制     Esc 退出",
            rect(r.x, r.y + px(33), w, px(28)),
            px(12),
            0xffbdd3ec,
            false,
            true,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn editable_crop_is_private_and_reopens_with_steps() {
        let _rt = Runtime::start().unwrap();
        let mut screen = Canvas::new(620, 440).unwrap();
        screen.clear(0xff11ee00);
        let area = rect(51, 28, 282, 203);
        // 用像素块构造边界，避免 GDI+ 在测试底图的四边产生半透明混色。
        for y in area.y..area.y + area.h {
            let n = (y * screen.w + area.x) as usize;
            screen.data()[n..n + area.w as usize].fill(0xffc4d7ec);
        }
        let mut ed = Editor::new(screen, false);
        ed.area = area;
        ed.choose(1);
        ed.begin((62, 46), String::new());
        ed.end((143, 88));
        ed.signature("内部样图", 1).unwrap();
        let mut insert = Canvas::new(32, 20).unwrap();
        insert.clear(0xffcc8844);
        ed.insert(insert);
        let bytes = ed.project_bytes().unwrap();
        let mut loaded = Editor::from_project(&bytes, 860, 520).unwrap();
        assert_eq!(loaded.current_size(), (282, 203));
        assert_eq!(loaded.export().unwrap().pixels(), ed.export().unwrap().pixels());
        loaded.jump(0);
        assert!(loaded.marks.is_empty());
        assert!(loaded.export().unwrap().pixels().iter().all(|n| *n == 0xffc4d7ec));
        loaded.jump(3);
        assert_eq!(loaded.export().unwrap().pixels(), ed.export().unwrap().pixels());
        assert!(Editor::from_project(&bytes[..bytes.len() - 10], 600, 400).is_err());
        assert!(Editor::from_project(&[0xff; 40], 600, 400).is_err());
        let mut oversized = bytes.clone();
        let i = MAGIC.len() + 4 + 16;
        oversized[i..i + 4].fill(0xff);
        assert!(Editor::from_project(&oversized, 600, 400).is_err());
        loaded.beautify(0).unwrap();
        assert!(loaded.current_size().0 > 282 && loaded.marks.len() == 3);
        loaded.undo();
        assert_eq!(loaded.export().unwrap().pixels(), ed.export().unwrap().pixels())
    }
    #[test]
    fn zoom_and_spot_keep_redactions_and_scale_for_batches() {
        let _rt = Runtime::start().unwrap();
        let mut source = Canvas::new(240, 160).unwrap();
        source.clear(WHITE);
        source.fill(rect(109, 69, 2, 2), 0xffcc3311);
        let mut e = Editor::new(source, false);
        e.area = rect(0, 0, 240, 160);
        e.choose(18);
        e.begin((80, 40), String::new());
        e.end((140, 100));
        e.width(1);
        let here = e.export().unwrap();
        assert_eq!(here.pixels()[68 * 240 + 108], 0xffcc3311);
        assert_eq!(here.pixels()[41 * 240 + 81], WHITE);
        e.cover_lines(&[rect(108, 68, 6, 6)], 240, 160);
        e.choose(19);
        e.begin((40, 20), String::new());
        e.end((170, 120));
        let img = e.export().unwrap();
        assert_ne!(img.pixels()[0], WHITE);
        assert_eq!(img.pixels()[69 * 240 + 109], 0xff192030);
        assert!(img.pixels().iter().all(|p| *p != 0xffcc3311));
        let mut other = Canvas::new(480, 320).unwrap();
        other.clear(WHITE);
        e.stamp().unwrap().apply(&mut other).unwrap();
        assert_eq!(other.pixels()[138 * 480 + 218], 0xff192030);
        assert_ne!(other.pixels()[2], WHITE);
    }
}
