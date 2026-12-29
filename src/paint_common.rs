// 两个平台共用逻辑坐标、配色、原始像素变换与二维码读取。原生绘图只负责栅格化。
pub const WHITE: u32 = 0xffffffff;
pub const INK: u32 = 0xff1b3045;
pub const MUTED: u32 = 0xff586e81;
pub const BLUE: u32 = 0xff1667be;
pub const PALE: u32 = 0xffe6f1fe;
pub const HAIR: u32 = 0xffdce5ef;
pub const RED: u32 = 0xffbd4036;
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
pub fn rect(x: i32, y: i32, w: i32, h: i32) -> Area {
    Area { x, y, w, h }
}
impl Area {
    pub fn hit(&self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
    pub fn inset(self, n: i32) -> Self {
        rect(self.x + n, self.y + n, self.w - 2 * n, self.h - 2 * n)
    }
    pub fn fit(self, w: i32, h: i32) -> Self {
        let k = (self.w as f32 / w.max(1) as f32).min(self.h as f32 / h.max(1) as f32);
        let (a, b) = ((w as f32 * k).round() as i32, (h as f32 * k).round() as i32);
        rect(self.x + (self.w - a) / 2, self.y + (self.h - b) / 2, a.max(1), b.max(1))
    }
    pub fn shifted(self, dx: i32, dy: i32) -> Self {
        rect(self.x + dx, self.y + dy, self.w, self.h)
    }
    pub fn between(a: (i32, i32), b: (i32, i32)) -> Self {
        rect(a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs(), (a.1 - b.1).abs())
    }
}
/// 两种极性下边缘留白都应保持白色，避免紧贴选区的定位块与黑色外框粘连。
const QR_MARGIN: usize = 12;
/// 在内存中尝试普通和反色二维码。只保留独立文本，绝不把解码内容交给系统执行。
pub fn read_qr((width, mut pixels): (usize, Vec<u8>)) -> Vec<String> {
    let mut found = Vec::new();
    if width < 21 + 2 * QR_MARGIN || pixels.len() / width < 21 + 2 * QR_MARGIN || !pixels.len().is_multiple_of(width) {
        return found;
    }
    let mut scanner = quircs::Quirc::default();
    for inverted in [false, true] {
        if inverted {
            let last = (pixels.len() / width - QR_MARGIN) * width;
            for row in pixels[width * QR_MARGIN..last].chunks_exact_mut(width) {
                for gray in &mut row[QR_MARGIN..width - QR_MARGIN] {
                    *gray = 255 - *gray
                }
            }
        }
        for code in scanner.identify(width, pixels.len() / width, &pixels).flatten() {
            let Ok(data) = code.decode() else { continue };
            let value = match std::str::from_utf8(&data.payload) {
                Ok(v) if !v.contains('\0') => v
                    .chars()
                    .map(|c| match c {
                        '\n' | '\r' | '\t' => c,
                        '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => '�',
                        c if c.is_control() => '�',
                        c => c,
                    })
                    .collect::<String>(),
                _ => format!("非 UTF-8 文本或二进制数据（{} 字节）", data.payload.len()),
            };
            if !value.trim().is_empty() && !found.contains(&value) {
                found.push(value)
            }
        }
    }
    found
}
fn check(ok: bool) -> io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(io::Error::other("图像尺寸无效、数据损坏或内存不足"))
    }
}
impl Canvas {
    /// 设置的主题色只作用于面板，原图、标注和材质样板不参与换色。
    pub fn style(&mut self, color: u32, scale: i32) {
        self.accent = color;
        self.font_scale = scale.clamp(90, 115)
    }
    fn tint_accent(&self, bg: u32, weight: u32) -> u32 {
        let channel = |n: u32| ((((self.accent >> n) & 255) * weight + ((bg >> n) & 255) * (100 - weight)) / 100) << n;
        0xff000000 | channel(16) | channel(8) | channel(0)
    }
    fn ui_color(&self, col: u32) -> u32 {
        if self.accent != 0 {
            // 联动色来自完整的挂架色板，手选强调色仍保留原来的中性背景。
            if self.accent >> 24 == 255 {
                match col {
                    // 深色主题在深底上提亮背景，白字仍需保留清晰对比。
                    BLUE | 0xff2165db if self.dark => return self.tint_accent(0xffadbbcc, 86),
                    0xfff2f6fb => {
                        return if self.dark { self.tint_accent(0xff101925, 21) } else { self.tint_accent(WHITE, 6) }
                    }
                    0xffe2eaf2 | HAIR => {
                        return if self.dark { self.tint_accent(0xff3b475b, 29) } else { self.tint_accent(WHITE, 16) }
                    }
                    0xfff0f4f8 | 0xfff3f7fb | 0xfff6f9fc | 0xfff7f9fc | 0xfff6f8fb | 0xfff4f7fb | 0xfff5f8fc
                    | 0xfff0f5fa => {
                        return if self.dark { self.tint_accent(0xff202c3b, 16) } else { self.tint_accent(WHITE, 5) }
                    }
                    _ => (),
                }
            }
            match col {
                BLUE | 0xff2165db => return 0xff000000 | self.accent,
                0xff1356c1 | 0xff1459ab => return self.tint_accent(0xff101828, 80),
                0xff92ceff | 0xff86c3ff | 0xff89c7ff if self.dark => return self.tint_accent(WHITE, 42),
                0xff2469ae | 0xff38668e => return self.tint_accent(INK, 80),
                PALE | 0xffdbeafe | 0xffdcecff | 0xffd7e9ff | 0xffedf5ff => {
                    return if self.dark { self.tint_accent(0xff152135, 33) } else { self.tint_accent(WHITE, 12) }
                }
                _ => (),
            }
        }
        if !self.dark {
            return col;
        }
        match col {
            WHITE => 0xff1a2532,
            0xfff2f6fb => 0xff141e2b,
            0xffe2eaf2 => 0xff304052,
            INK => 0xffeaf1fa,
            MUTED => 0xffaebfd1,
            HAIR | 0xffc9d5e2 => 0xff3c5066,
            PALE | 0xffdbeafe | 0xffdcecff | 0xffd7e9ff => 0xff294561,
            0xfff0f4f8 | 0xfff3f7fb | 0xfff6f9fc | 0xfff7f9fc | 0xffecf1f7 | 0xfff6f8fb | 0xfff4f7fb | 0xfff5f8fc
            | 0xfff0f5fa | 0xffe9eff6 => 0xff243545,
            0xffedf5ff => 0xff1c364e,
            0xfffff3cf => 0xff483b22,
            0xff956219 => 0xffffd584,
            0xffd1f0ea => 0xff17463f,
            0xffffefec | 0xffffdad5 | 0xffffebe9 => 0xff502930,
            0xff175ba0 => 0xff81baff,
            0xff107664 => 0xff79decd,
            _ => col,
        }
    }
    /// 仅传递灰度副本给工作线程。透明像素按白底合成，长边限制在 2560，边缘留出定位空白。
    pub fn qr_pixels(&self) -> (usize, Vec<u8>) {
        let src = self.pixels();
        let fit = rect(0, 0, self.w.min(2560), self.h.min(2560)).fit(self.w, self.h);
        let (w, h) = (fit.w as usize, fit.h as usize);
        let stride = w + 2 * QR_MARGIN;
        let mut gray = vec![255u8; stride * (h + 2 * QR_MARGIN)];
        for y in 0..h {
            let start = ((2 * y + 1) * self.h as usize / (2 * h)) * self.w as usize;
            for x in 0..w {
                let p = src[start + (2 * x + 1) * self.w as usize / (2 * w)];
                let luma = (77 * ((p >> 16) & 255) + 150 * ((p >> 8) & 255) + 29 * (p & 255) + 128) >> 8;
                gray[(y + QR_MARGIN) * stride + QR_MARGIN + x] = (luma + 255 - (p >> 24)).min(255) as u8;
            }
        }
        (stride, gray)
    }
    pub fn area(&self) -> Area {
        rect(0, 0, self.w, self.h)
    }
    pub fn clear(&mut self, color: u32) {
        self.data().fill(color)
    }
    /// 对已预乘的缓存小图做逐行合成，免去拖动每一帧都重新绘制阴影、字体和缩略图。
    pub fn overlay(&mut self, img: &Canvas, x: i32, y: i32) {
        let w = self.w as usize;
        let left = (-x).max(0);
        let end = img.w.min(self.w - x);
        if end <= left {
            return;
        }
        let bottom = img.h.min(self.h - y);
        let src = img.pixels();
        let dst = self.data();
        for j in (-y).max(0)..bottom {
            let from = (j * img.w + left) as usize;
            let to = (y + j) as usize * w + (x + left) as usize;
            let n = (end - left) as usize;
            for (&p, d) in src[from..from + n].iter().zip(&mut dst[to..to + n]) {
                let a = p >> 24;
                if a == 255 {
                    *d = p
                } else if a != 0 {
                    let inv = 256 - a;
                    let rb = (((*d & 0x00ff00ff) * inv) >> 8) & 0x00ff00ff;
                    let ga = (((*d >> 8) & 0x00ff00ff) * inv) & 0xff00ff00;
                    *d = p.wrapping_add(rb | ga)
                }
            }
        }
    }
    /// 仅读取选区内的像素，按小窗尺寸取样。长图滚动时避免反复分配整张导出位图。
    pub fn thumbnail(pixels: &[u32], stride: usize, src: Area, bounds: Area) -> io::Result<Self> {
        check(
            stride > 0
                && src.x >= 0
                && src.y >= 0
                && src.w > 0
                && src.h > 0
                && (src.x + src.w) as usize <= stride
                && (src.y + src.h) as usize <= pixels.len() / stride,
        )?;
        let fit = bounds.fit(src.w, src.h);
        let mut out = Self::new(fit.w, fit.h)?;
        let dst = out.data();
        let sample = |i: i32, size: i32, target: i32| ((i * 2 + 1) * size / (target * 2)).min(size - 1) as usize;
        for y in 0..fit.h {
            let base = (src.y as usize + sample(y, src.h, fit.h)) * stride + src.x as usize;
            for x in 0..fit.w {
                dst[(y * fit.w + x) as usize] = pixels[base + sample(x, src.w, fit.w)];
            }
        }
        Ok(out)
    }
    pub fn crop(&self, r: Area) -> io::Result<Self> {
        check(r.x >= 0 && r.y >= 0 && r.w > 0 && r.h > 0 && r.x + r.w <= self.w && r.y + r.h <= self.h)?;
        let mut c = Self::new(r.w, r.h)?;
        let src = self.pixels();
        let dst = c.data();
        for y in 0..r.h {
            let a = (r.y + y) * self.w + r.x;
            dst[(y * r.w) as usize..((y + 1) * r.w) as usize].copy_from_slice(&src[a as usize..(a + r.w) as usize]);
        }
        Ok(c)
    }
    pub fn stroke(&mut self, points: &[(i32, i32)], width: f32, col: u32) {
        self.pen_stroke(points, width, col, 0)
    }
    pub fn text(&mut self, text: &str, r: Area, px: i32, color: u32, bold: bool, center: bool) {
        let label = crate::lang::label(text);
        let size = if crate::lang::english() && label.len() > 5 { px - (px >= 13) as i32 } else { px };
        self.literal(&label, r, size, color, bold, center)
    }
    /// 用原来的字符顺序绘制关键词和相邻上下文，长行只省略远离命中的部分。
    pub fn highlight(&mut self, line: &str, word: &str, r: Area) {
        if !word.is_empty() {
            if let Some(i) = line.to_ascii_lowercase().find(&word.to_ascii_lowercase()) {
                let kw = &line[i..i + word.len()];
                let prefix = &line[..i];
                let start = prefix.char_indices().rev().nth(7).map_or(0, |(i, _)| i);
                let before = format!("{}{}", if start == 0 { "" } else { "…" }, &prefix[start..]);
                let width = |s: &str| s.chars().map(|ch| if ch.is_ascii() { 9 } else { 15 }).sum::<i32>();
                let left = if before.is_empty() { 0 } else { width(&before) + 4 };
                self.literal(&before, rect(r.x, r.y, left, r.h), 14, INK, false, false);
                let w = (width(kw) + 10).min((r.w - left).max(1));
                self.rounded(
                    rect(r.x + left, r.y + 2, w, (r.h - 4).max(1)),
                    6,
                    if self.dark { 0xff654920 } else { 0xffffedab },
                );
                self.literal(kw, rect(r.x + left, r.y, w, r.h), 14, INK, true, true);
                self.literal(
                    &line[i + word.len()..],
                    rect(r.x + left + w + 3, r.y, r.w - left - w - 3, r.h),
                    14,
                    INK,
                    false,
                    false,
                );
                return;
            }
        }
        self.literal(line, r, 14, INK, false, false)
    }
    pub fn button(&mut self, r: Area, label: &str, active: bool, hover: bool) {
        self.rounded(
            r,
            8,
            if active {
                BLUE
            } else if hover {
                0xffdcecff
            } else {
                0xfff0f4f8
            },
        );
        self.text(label, r, 14, if active { WHITE } else { INK }, active, true)
    }
    pub fn shadow(&mut self, r: Area, radius: i32) {
        for n in (1..=5).rev() {
            self.rounded(r.inset(-n).shifted(0, 2), radius + n, 0x0720364b)
        }
    }
    pub fn card(&mut self, r: Area) {
        self.shadow(r, 12);
        self.rounded(r, 12, HAIR);
        self.rounded(r.inset(1), 11, WHITE)
    }
    pub fn rotate(&self, op: u8) -> io::Result<Self> {
        let (w, h) = (self.w, self.h);
        let mut out = if op < 2 { Self::new(h, w)? } else { Self::new(w, h)? };
        let src = self.pixels();
        let dst = out.data();
        for y in 0..h {
            for x in 0..w {
                let to = match op {
                    0 => x * h + h - 1 - y,
                    1 => (w - 1 - x) * h + y,
                    2 => y * w + w - 1 - x,
                    _ => (h - 1 - y) * w + x,
                };
                dst[to as usize] = src[(y * w + x) as usize];
            }
        }
        Ok(out)
    }
}
