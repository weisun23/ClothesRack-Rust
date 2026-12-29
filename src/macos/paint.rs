//! macOS 使用与 Windows 一致的预乘 BGRA 画布。Core Graphics 在 Rust 分配的画布上直接绘制。
use crate::macos::{cstr, Bytes};
use crate::native::{HDC, HWND};
use std::{
    ffi::{c_char, c_void},
    fs, io,
    path::Path,
};
use windows_sys::Win32::Graphics::GdiPlus::PointF;
include!("../paint_common.rs");

type Context = *mut c_void;
extern "C" {
    fn cr_context(src: *mut u32, w: i32, h: i32) -> Context;
    fn cr_release_context(ctx: Context);
    fn cr_transform(ctx: Context, scale: f32, shift: i32, angle: i32, x: i32, y: i32);
    fn cr_smooth(ctx: Context, on: bool);
    fn cr_shape(ctx: Context, kind: i32, r: Area, rad: f32, color: u32);
    fn cr_line(ctx: Context, pts: *const PointF, n: usize, width: f32, c: u32, style: usize, fill: bool);
    fn cr_text(ctx: Context, label: *const c_char, rect: Area, size: i32, c: u32, bold: bool, center: bool);
    fn cr_blit(ctx: Context, src: Context, part: Area, dst: Area, clip: Area);
    fn cr_present(win: HWND, ctx: Context, r: Area, alpha: u8) -> bool;
    fn cr_decode(p: *const u8, n: usize, max: u64, max_side: i32, r: *mut Area, frame: usize) -> Bytes;
    fn cr_gif(p: *const u8, n: usize) -> Bytes;
    fn cr_encode(ctx: Context, kind: i32, quality: u32) -> Bytes;
    fn cr_icon(path: *const c_char) -> Bytes;
    fn cr_print(win: HWND, ctx: Context) -> bool;
    fn cr_snapshot_region(area: Area, p: *mut u32) -> bool;
    fn cr_cursor(x: *mut i32, y: *mut i32) -> Bytes;
}

pub struct Runtime;
impl Runtime {
    pub fn start() -> io::Result<Self> {
        Ok(Self)
    }
}

pub struct Gif {
    bytes: Vec<u8>,
    delays: Vec<u32>,
    frame: usize,
    pub paused: bool,
    pub speed: f32,
}
impl Gif {
    pub fn read(path: &str) -> Option<Self> {
        if !Path::new(path).is_absolute()
            || !path.to_ascii_lowercase().ends_with(".gif")
            || fs::metadata(path).ok()?.len() > 64 * 1024 * 1024
        {
            return None;
        }
        let bytes = fs::read(path).ok()?;
        let delays = unsafe { cr_gif(bytes.as_ptr(), bytes.len()) }.take()?;
        let delays: Vec<u32> =
            delays.as_chunks::<4>().0.iter().map(|p| u32::from_ne_bytes(*p).clamp(20, 60000)).collect();
        if !(2..=8000).contains(&delays.len()) {
            return None;
        }
        Some(Self { bytes, delays, frame: 0, paused: false, speed: 1. })
    }
    fn render(&self) -> io::Result<Canvas> {
        Canvas::decode(&self.bytes, 32768, 80_000_000, self.frame).map(|t| t.0)
    }
    /// 按动画自身的各帧延时定位，避免拖动预览时从头逐帧解码。
    pub fn at_time(&mut self, at: i64) -> io::Result<(Canvas, i64)> {
        let mut elapsed = 0i64;
        let mut index = None;
        for (i, delay) in self.delays.iter().enumerate() {
            elapsed += i64::from(*delay);
            if elapsed > at && index.is_none() {
                index = Some(i)
            }
        }
        self.frame = index.unwrap_or(self.delays.len() - 1);
        Ok((self.render()?, elapsed))
    }
    pub fn frames(&self) -> usize {
        self.delays.len()
    }
    pub fn delay(&self) -> u32 {
        (self.delays[self.frame] as f32 / self.speed).max(15.) as u32
    }
    pub fn step(&mut self, back: bool) -> io::Result<Canvas> {
        let n = self.delays.len();
        self.frame = (self.frame + if back { n - 1 } else { 1 }) % n;
        self.render()
    }
}

/// ctx 使用 pixels 的稳定堆地址。释放 CGContext 后才允许释放底层像素。
pub struct Canvas {
    pub w: i32,
    pub h: i32,
    pub dark: bool,
    font_scale: i32,
    accent: u32,
    ctx: Context,
    scale: f32,
    shift: i32,
    pixels: Vec<u32>,
}
impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe { cr_release_context(self.ctx) }
    }
}
impl Canvas {
    pub fn new(w: i32, h: i32) -> io::Result<Self> {
        check(w > 0 && h > 0 && w <= 32768 && h <= 32768 && i64::from(w) * i64::from(h) <= 80_000_000)?;
        let mut data = vec![0; (w * h) as usize];
        let ctx = unsafe { cr_context(data.as_mut_ptr(), w, h) };
        check(!ctx.is_null())?;
        Ok(Self { w, h, dark: false, font_scale: 100, accent: 0, ctx, scale: 1., shift: 0, pixels: data })
    }
    pub fn pixels(&self) -> &[u32] {
        &self.pixels
    }
    pub fn data(&mut self) -> &mut [u32] {
        &mut self.pixels
    }
    pub fn scale(&mut self, ratio: f32) {
        self.scale = ratio;
        self.shift = 0;
        unsafe { cr_transform(self.ctx, ratio, 0, 0, 0, 0) }
    }
    pub fn shift_x(&mut self, x: i32) {
        self.shift = x;
        unsafe { cr_transform(self.ctx, self.scale, x, 0, 0, 0) }
    }
    pub fn rotate_text(&mut self, angle: i32, x: i32, y: i32) {
        unsafe { cr_transform(self.ctx, self.scale, self.shift, angle, x, y) }
    }
    pub fn smoothing(&mut self, on: bool) {
        unsafe { cr_smooth(self.ctx, on) }
    }
    pub fn screen_dc(&self) -> HDC {
        self.ctx
    }

    pub fn present(&self, window: HWND, x: i32, y: i32, alpha: u8) -> io::Result<()> {
        check(unsafe { cr_present(window, self.ctx, rect(x, y, self.w, self.h), alpha) })
    }
    pub fn capture(area: Area) -> io::Result<Self> {
        let mut pic = Self::new(area.w, area.h)?;
        if unsafe { cr_snapshot_region(area, pic.pixels.as_mut_ptr()) } {
            Ok(pic)
        } else {
            Err(io::Error::other("无法采集屏幕，请在系统设置 → 隐私与安全性 → 录屏与系统录音中允许晾衣架"))
        }
    }
    pub fn pointer(&self, area: Area) -> Option<(Area, Canvas)> {
        let (mut x, mut y) = (0, 0);
        let data = unsafe { cr_cursor(&mut x, &mut y) }.take()?;
        let icon = Self::memory(&data, 192).ok()?;
        x -= area.x;
        y -= area.y;
        let r = rect(x.max(0), y.max(0), (x + icon.w).min(self.w) - x.max(0), (y + icon.h).min(self.h) - y.max(0));
        let mut piece = self.crop(r).ok()?;
        piece.overlay(&icon, x - r.x, y - r.y);
        Some((r, piece))
    }
    pub fn file_icon(path: &str) -> io::Result<Self> {
        let data =
            unsafe { cr_icon(cstr(path).as_ptr()) }.take().ok_or_else(|| io::Error::other("无法读取文件图标"))?;
        Self::memory(&data, 256)
    }
    /// 返回的宽高是原始尺寸，便于固定预览时按原图重读。
    fn decode(data: &[u8], limit: i32, max: u64, frame: usize) -> io::Result<(Self, u32, u32)> {
        check(!data.is_empty() && limit > 0)?;
        let mut r = Area::default();
        let bytes = unsafe { cr_decode(data.as_ptr(), data.len(), max.min(80_000_000), limit, &mut r, frame) }
            .take()
            .ok_or_else(|| io::Error::other("图片损坏、尺寸超限或格式不支持"))?;
        let mut pic = Self::new(r.w, r.h)?;
        check(bytes.len() == pic.pixels.len() * 4)?;
        for (p, v) in pic.pixels.iter_mut().zip(bytes.as_chunks::<4>().0) {
            *p = u32::from_le_bytes(*v);
        }
        Ok((pic, r.x as u32, r.y as u32))
    }
    pub fn memory(data: &[u8], limit: i32) -> io::Result<Self> {
        Self::decode(data, limit, 80_000_000, 0).map(|v| v.0)
    }
    pub fn load(path: &str, limit: i32) -> io::Result<Self> {
        Self::load_size(path, limit, 80_000_000).map(|v| v.0)
    }
    /// 同一次解码读取原始尺寸，避免鼠标悬停时重新打开原件。
    pub fn load_size(path: &str, limit: i32, max_pixels: u64) -> io::Result<(Self, u32, u32)> {
        if !Path::new(path).is_absolute() {
            return Err(io::Error::other("原图片路径需要在本机重新关联"));
        }
        if Path::new(path).extension().is_some_and(|e| e.eq_ignore_ascii_case("webp")) {
            let mut decoder =
                image_webp::WebPDecoder::new(io::BufReader::new(fs::File::open(path)?)).map_err(io::Error::other)?;
            let (w, h) = decoder.dimensions();
            if w == 0 || h == 0 || u64::from(w) * u64::from(h) > max_pixels.min(80_000_000) || limit <= 0 {
                return Err(io::Error::other("WebP 图片尺寸超限"));
            }
            decoder.set_memory_limit(384 * 1024 * 1024);
            let size = decoder.output_buffer_size().ok_or_else(|| io::Error::other("WebP 尺寸无效"))?;
            let mut buf = vec![0u8; size];
            decoder.read_image(&mut buf).map_err(io::Error::other)?;
            let n = if decoder.has_alpha() { 4 } else { 3 };
            let fit = rect(0, 0, limit.min(w as i32), limit.min(h as i32)).fit(w as i32, h as i32);
            let mut result = Self::new(fit.w, fit.h)?;
            let dst = result.data();
            for (i, p) in dst.iter_mut().enumerate() {
                let x = (i % fit.w as usize * 2 + 1) * w as usize / (fit.w as usize * 2);
                let y = (i / fit.w as usize * 2 + 1) * h as usize / (fit.h as usize * 2);
                let pixel = &buf[(y * w as usize + x) * n..];
                let alpha = if n == 4 { u32::from(pixel[3]) } else { 255 };
                let col = |k: usize| (u32::from(pixel[k]) * alpha + 127) / 255;
                *p = alpha << 24 | col(0) << 16 | col(1) << 8 | col(2);
            }
            return Ok((result, w, h));
        }
        let file = Path::new(path);
        let meta = fs::metadata(file)?;
        check(meta.is_file() && meta.len() <= 384 * 1024 * 1024)?;
        Self::decode(&fs::read(file)?, limit, max_pixels, 0)
    }
    fn bytes(&self, format: i32, quality: u32) -> io::Result<Vec<u8>> {
        unsafe { cr_encode(self.ctx, format, quality.clamp(1, 100)) }
            .take()
            .ok_or_else(|| io::Error::other("图片编码失败"))
    }
    pub fn png(&self) -> io::Result<Vec<u8>> {
        self.bytes(0, 100)
    }
    pub fn jpeg(&self, q: u32) -> io::Result<Vec<u8>> {
        self.bytes(1, q)
    }
    pub fn save(&self, path: &Path) -> io::Result<()> {
        crate::tools::save_bytes(path, &self.png()?)
    }
    pub fn save_copy(&self, path: &Path, source: Option<&str>) -> io::Result<()> {
        self.save_quality(path, source, 94)
    }
    pub fn save_quality(&self, path: &Path, source: Option<&str>, quality: u32) -> io::Result<()> {
        if source.is_some_and(|p| {
            Path::new(p) == path
                || std::fs::canonicalize(p).ok().zip(path.canonicalize().ok()).is_some_and(|(a, b)| a == b)
        }) {
            return Err(io::Error::other("另存不能覆盖来源图片，请换一个文件名"));
        }
        let ext = path.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
        let bytes = match ext.as_str() {
            "png" => self.png()?,
            "jpg" | "jpeg" | "bmp" => {
                let mut flat = Self::new(self.w, self.h)?;
                flat.clear(WHITE);
                flat.overlay(self, 0, 0);
                flat.bytes(if ext == "bmp" { 2 } else { 1 }, quality)?
            }
            "webp" => {
                check(self.w <= 16383 && self.h <= 16383)?;
                let mut bytes = Vec::with_capacity(self.pixels().len() * 4);
                for &p in self.pixels() {
                    let a = p >> 24;
                    let channel = |shift: u32| {
                        (((p >> shift) & 255) * 255 + a / 2).checked_div(a).unwrap_or_default().min(255) as u8
                    };
                    bytes.extend([channel(16), channel(8), channel(0), a as u8]);
                }
                let mut encoded = Vec::new();
                image_webp::WebPEncoder::new(&mut encoded)
                    .encode(&bytes, self.w as u32, self.h as u32, image_webp::ColorType::Rgba8)
                    .map_err(io::Error::other)?;
                encoded
            }
            _ => return Err(io::Error::other("请选择 PNG、JPEG、BMP 或 WebP")),
        };
        crate::tools::save_bytes(path, &bytes)
    }
    pub fn print(&self, owner: HWND) -> io::Result<()> {
        check(unsafe { cr_print(owner, self.ctx) })
    }
    pub fn fill(&mut self, r: Area, col: u32) {
        unsafe { cr_shape(self.ctx, 0, r, 0., self.ui_color(col)) }
    }
    pub fn rounded(&mut self, r: Area, radius: i32, col: u32) {
        unsafe { cr_shape(self.ctx, 1, r, radius as f32, self.ui_color(col)) }
    }
    pub fn outline(&mut self, r: Area, ellipse: bool, width: f32, col: u32) {
        unsafe { cr_shape(self.ctx, if ellipse { 3 } else { 2 }, r, width, self.ui_color(col)) }
    }
    pub fn polygon(&mut self, v: &[PointF], c: u32) {
        unsafe { cr_line(self.ctx, v.as_ptr(), v.len(), 0., self.ui_color(c), 0, true) }
    }
    pub fn strand(&mut self, v: &[PointF], w: f32, c: u32) {
        unsafe { cr_line(self.ctx, v.as_ptr(), v.len(), w, self.ui_color(c), 0, false) }
    }
    pub fn pen_stroke(&mut self, points: &[(i32, i32)], width: f32, col: u32, style: usize) {
        let v = points.iter().map(|&(x, y)| PointF { X: x as f32, Y: y as f32 }).collect::<Vec<_>>();
        unsafe { cr_line(self.ctx, v.as_ptr(), v.len(), width, self.ui_color(col), style, false) }
    }
    pub fn blit(&mut self, img: &Self, dst: Area) {
        self.blit_part(img, img.area(), dst)
    }
    pub fn blit_part(&mut self, img: &Self, src: Area, dst: Area) {
        unsafe { cr_blit(self.ctx, img.ctx, src, dst, dst) }
    }
    pub fn clipped(&mut self, img: &Self, dst: Area, view: Area) {
        unsafe { cr_blit(self.ctx, img.ctx, img.area(), dst, view) }
    }
    pub fn literal(&mut self, text: &str, r: Area, px: i32, color: u32, bold: bool, center: bool) {
        if text.is_empty() || r.w <= 0 || r.h <= 0 {
            return;
        }
        let px = if self.font_scale != 100 {
            ((px * self.font_scale + 50) / 100).min((r.h * 4 / 5).max(10)).max(9)
        } else {
            px
        };
        let color = if self.dark {
            match color {
                WHITE => WHITE,
                BLUE => self.ui_color(0xff86c3ff),
                RED => 0xffff938a,
                0xff078469 => 0xff65d4bb,
                0xff966318 | 0xffb25627 => 0xffffbc75,
                0xff8b9bad => 0xff99acbf,
                _ => self.ui_color(color),
            }
        } else {
            self.ui_color(color)
        };
        unsafe { cr_text(self.ctx, cstr(text).as_ptr(), r, px, color, bold, center) }
    }
}

#[cfg(test)]
#[path = "../paint_tests.rs"]
mod gif_test;
