//! 使用预乘透明度位图。分层窗口、缩略图、选区与导出共用像素格式，绘制完才交换画面。
use crate::model::wide;
use std::result::Result::Ok;
use std::{
    collections::HashMap,
    ffi::c_void,
    fs, io,
    mem::{size_of, zeroed},
    path::Path,
    ptr::{null, null_mut},
};
use windows_sys::{
    core::GUID,
    Win32::{
        Foundation::*,
        Graphics::{Gdi::*, GdiPlus::*},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
};

include!("paint_common.rs");
#[cfg(test)]
mod gif_test {
    use super::*;

    #[test]
    fn drawing_reuses_resources_without_changing_color_or_dash_style() {
        let _rt = Runtime::start().unwrap();
        let mut c = Canvas::new(110, 55).unwrap();
        c.clear(WHITE);
        let line = [(10, 15), (99, 15)];
        c.pen_stroke(&line, 2., 0xff42aa10, 1);
        let dashed = c.pixels().to_vec();
        c.clear(WHITE);
        c.stroke(&line, 2., 0xff42aa10);
        assert_ne!(c.pixels(), dashed.as_slice());
        let full = c.pixels().to_vec();
        let pen = c.pen;
        c.rounded(rect(3, 10, 48, 30), 8, 0xffad2312);
        let path = c.round_path;
        let fill = c.brush;
        for k in 0..50 {
            c.rounded(rect(3 + k, 10, 47, 34), 11, 0xffad23a1);
            c.fill(rect(0, 0, 5, 5), BLUE);
            c.pen_stroke(&line, 3., 0xff567891, 2);
        }
        c.clear(WHITE);
        c.stroke(&line, 2., 0xff42aa10);
        assert_eq!(full, c.pixels());
        assert!(!fill.is_null() && !path.is_null() && !pen.is_null());
        assert_eq!((fill, path, pen), (c.brush, c.round_path, c.pen));
    }
    #[test]
    fn encoded_copies_and_source_protection() {
        let _rt = Runtime::start().unwrap();
        let dir = std::env::temp_dir().join(format!("Rack-export-{}-{}", std::process::id(), crate::model::now()));
        fs::create_dir(&dir).unwrap();
        let mut img = Canvas::new(48, 32).unwrap();
        img.clear(0);
        img.fill(rect(18, 12, 12, 8), 0xff336699);
        let original = dir.join("原件.png");
        img.save(&original).unwrap();
        let bytes = fs::read(&original).unwrap();
        for (ext, magic) in [
            ("png", &b"\x89PNG"[..]),
            ("jpg", &b"\xff\xd8"[..]),
            ("jpeg", &b"\xff\xd8"[..]),
            ("bmp", &b"BM"[..]),
            ("webp", &b"RIFF"[..]),
        ] {
            let path = dir.join(format!("副本.{ext}"));
            fs::write(&path, b"fixture").unwrap();
            img.save_copy(&path, original.to_str()).unwrap();
            assert!(fs::read(&path).unwrap().starts_with(magic));
            let decoded = Canvas::load(&path.to_string_lossy(), 32768).unwrap();
            assert_eq!(decoded.area(), img.area());
            if matches!(ext, "png" | "webp") {
                assert_eq!(decoded.pixels(), img.pixels())
            } else {
                assert_eq!(decoded.pixels()[0], WHITE)
            }
        }
        assert!(img.save_copy(&original, original.to_str()).is_err());
        assert!(img.save_copy(&dir.join("错误.gif"), None).is_err());
        let occupied = dir.join("占用.png");
        fs::create_dir(&occupied).unwrap();
        assert!(img.save_copy(&occupied, None).is_err());
        assert!(!fs::read_dir(&dir).unwrap().flatten().any(|f| f.path().extension().is_some_and(|ext| ext == "tmp")));
        assert_eq!(fs::read(original).unwrap(), bytes)
    }
    #[test]
    fn two_frames() {
        let _g = Runtime::start().unwrap();
        // 两个 1×1 帧，独立验收播放顺序、帧间延时和解码后的文件释放。
        let data=b"GIF89a\x01\x00\x01\x00\x80\x00\x00\xff\x00\x00\x00\xff\x00\x21\xf9\x04\x00\x0a\x00\x00\x00\x2c\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02\x44\x01\x00\x21\xf9\x04\x00\x14\x00\x00\x00\x2c\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02\x4c\x01\x00\x3b";
        let path = std::env::temp_dir().join(format!("rack-test-{}-{}.gif", std::process::id(), crate::model::now()));
        std::fs::write(&path, data).unwrap();
        let mut gif = Gif::read(&path.to_string_lossy()).unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(gif.delay(), 100);
        let green = gif.step(false).unwrap().pixels()[0];
        assert_eq!(gif.delay(), 200);
        let red = gif.step(true).unwrap().pixels()[0];
        assert_ne!(green, red);
    }
}
/// 动图保留压缩流和当前帧，按需取帧，避免一次性展开所有帧或长期锁住原文件。
pub struct Gif {
    stream: *mut c_void,
    image: *mut GpBitmap,
    delays: Vec<u32>,
    frame: usize,
    pub paused: bool,
    pub speed: f32,
}
impl Drop for Gif {
    fn drop(&mut self) {
        unsafe {
            if !self.image.is_null() {
                GdipDisposeImage(self.image.cast());
            }
            let release: unsafe extern "system" fn(*mut c_void) -> u32 =
                std::mem::transmute(*(*(self.stream as *mut *mut usize)).add(2));
            release(self.stream);
        }
    }
}
impl Gif {
    pub fn read(path: &str) -> Option<Self> {
        if !path.to_ascii_lowercase().ends_with(".gif") || std::fs::metadata(path).ok()?.len() > 64 * 1024 * 1024 {
            return None;
        }
        let data = std::fs::read(path).ok()?;
        unsafe {
            let stream = SHCreateMemStream(data.as_ptr(), data.len() as u32);
            if stream.is_null() {
                return None;
            }
            let mut gif = Self { stream, image: null_mut(), delays: vec![], frame: 0, paused: false, speed: 1. };
            if GdipCreateBitmapFromStream(stream, &mut gif.image) != 0 {
                return None;
            }
            let image = gif.image.cast();
            let mut count = 0;
            if GdipImageGetFrameCount(image, &FrameDimensionTime, &mut count) != 0 || !(2..=8000).contains(&count) {
                return None;
            }
            gif.delays = vec![100; count as usize];
            let mut size = 0;
            if GdipGetPropertyItemSize(image, PropertyTagFrameDelay, &mut size) == 0
                && (size_of::<PropertyItem>() as u32..=131072).contains(&size)
            {
                let mut buf = vec![0usize; (size as usize).div_ceil(size_of::<usize>())];
                let prop = buf.as_mut_ptr().cast::<PropertyItem>();
                if GdipGetPropertyItem(image, PropertyTagFrameDelay, size, prop) == 0
                    && !(*prop).value.is_null()
                    && (*prop).length >= count * 4
                {
                    for (i, d) in gif.delays.iter_mut().enumerate() {
                        let delay = (*prop).value.cast::<u32>().add(i).read_unaligned();
                        if delay != 0 {
                            *d = delay.saturating_mul(10).clamp(20, 60000)
                        }
                    }
                }
            }
            Some(gif)
        }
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
        unsafe {
            check(GdipImageSelectActiveFrame(self.image.cast(), &FrameDimensionTime, self.frame as u32) == 0)?;
        }
        Ok((Canvas::decoded(self.image, 32768)?, elapsed))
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
        unsafe {
            check(GdipImageSelectActiveFrame(self.image.cast(), &FrameDimensionTime, self.frame as u32) == 0)?;
        }
        Canvas::decoded(self.image, 32768)
    }
}

const PARGB: i32 = 0xe200b;
const JPEG: GUID = GUID::from_u128(0x557cf401_1a04_11d3_9a73_0000f81ef32e);
const BMP: GUID = GUID::from_u128(0x557cf400_1a04_11d3_9a73_0000f81ef32e);
const PNG: GUID = GUID::from_u128(0x557cf406_1a04_11d3_9a73_0000f81ef32e);

pub struct Runtime(usize);
impl Runtime {
    pub fn start() -> io::Result<Self> {
        unsafe {
            let mut id = 0;
            let input = GdiplusStartupInput { GdiplusVersion: 1, SuppressExternalCodecs: 1, ..zeroed() };
            if GdiplusStartup(&mut id, &input, null_mut()) != 0 {
                return Err(io::Error::other("Windows 图形组件无法启动"));
            }
            Ok(Self(id))
        }
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        unsafe { GdiplusShutdown(self.0) }
    }
}


/// 每个画布拥有独立 DIB，像素内存由 Windows 释放，位图和绘图上下文必须先释放。
pub struct Canvas {
    // 仅界面层切换颜色，源图像、标注、像素读取和文件输出不参与变色。
    pub dark: bool,
    accent: u32,
    font_scale: i32,
    pub w: i32,
    pub h: i32,
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    raw: *mut u32,
    image: *mut GpBitmap,
    g: *mut GpGraphics,
    family: *mut GpFontFamily,
    fonts: HashMap<(i32, bool), *mut GpFont>,
    fmt: *mut GpStringFormat,
    // 画布只在所属线程使用，重复绘制同一帧内的线、按钮与阴影时复用 GDI+ 资源。
    brush: *mut GpSolidFill,
    pen: *mut GpPen,
    round_path: *mut GpPath,
}
impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            if !self.brush.is_null() {
                GdipDeleteBrush(self.brush.cast());
            }
            if !self.pen.is_null() {
                GdipDeletePen(self.pen);
            }
            if !self.round_path.is_null() {
                GdipDeletePath(self.round_path);
            }
            for f in self.fonts.values() {
                GdipDeleteFont(*f);
            }
            if !self.family.is_null() {
                GdipDeleteFontFamily(self.family);
            }
            if !self.fmt.is_null() {
                GdipDeleteStringFormat(self.fmt);
            }
            if !self.g.is_null() {
                GdipDeleteGraphics(self.g);
            }
            if !self.image.is_null() {
                GdipDisposeImage(self.image.cast());
            }
            if !self.old.is_null() {
                SelectObject(self.dc, self.old);
            }
            if !self.bmp.is_null() {
                DeleteObject(self.bmp);
            }
            if !self.dc.is_null() {
                DeleteDC(self.dc);
            }
        }
    }
}
impl Canvas {
    pub fn scale(&mut self, ratio: f32) {
        unsafe {
            GdipResetWorldTransform(self.g);
            GdipScaleWorldTransform(self.g, ratio, ratio, MatrixOrderAppend);
        }
    }
    /// 侧栏收起时先平移逻辑坐标，再应用当前显示器的缩放。
    pub fn shift_x(&mut self, x: i32) {
        unsafe {
            GdipTranslateWorldTransform(self.g, x as f32, 0., MatrixOrderPrepend);
        }
    }
    pub fn new(w: i32, h: i32) -> io::Result<Self> {
        unsafe {
            check(w > 0 && h > 0 && w <= 32768 && h <= 32768 && (w as i64 * h as i64) <= 80_000_000)?;
            let mut info: BITMAPINFO = zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..zeroed()
            };
            let dc = CreateCompatibleDC(null_mut());
            let mut c = Self {
                dark: false,
                accent: 0,
                font_scale: 100,
                w,
                h,
                dc,
                bmp: null_mut(),
                old: null_mut(),
                raw: null_mut(),
                image: null_mut(),
                g: null_mut(),
                family: null_mut(),
                fonts: HashMap::new(),
                fmt: null_mut(),
                brush: null_mut(),
                pen: null_mut(),
                round_path: null_mut(),
            };
            check(!dc.is_null())?;
            let mut raw = null_mut();
            c.bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut raw, null_mut(), 0);
            check(!c.bmp.is_null() && !raw.is_null())?;
            c.raw = raw.cast();
            c.old = SelectObject(dc, c.bmp);
            check(GdipCreateBitmapFromScan0(w, h, w * 4, PARGB, c.raw.cast(), &mut c.image) == 0)?;
            check(GdipGetImageGraphicsContext(c.image.cast(), &mut c.g) == 0)?;
            GdipSetSmoothingMode(c.g, SmoothingModeAntiAlias);
            GdipSetTextRenderingHint(c.g, TextRenderingHintAntiAliasGridFit);
            GdipSetInterpolationMode(c.g, InterpolationModeBilinear);
            Ok(c)
        }
    }
    pub fn pixels(&self) -> &[u32] {
        unsafe {
            GdipFlush(self.g, FlushIntentionSync);
            std::slice::from_raw_parts(self.raw, (self.w * self.h) as usize)
        }
    }
    pub fn data(&mut self) -> &mut [u32] {
        unsafe {
            GdipFlush(self.g, FlushIntentionSync);
            std::slice::from_raw_parts_mut(self.raw, (self.w * self.h) as usize)
        }
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        unsafe {
            GdipFlush(self.g, FlushIntentionSync);
            if GdipSaveImageToFile(self.image.cast(), wide(&path.to_string_lossy()).as_ptr(), &PNG, null()) != 0 {
                return Err(io::Error::other("PNG 写入失败"));
            }
            Ok(())
        }
    }
    /// 用户另存与内部 PNG 快照分开处理，先在目标目录完成编码，再原子替换，失败时保留原文件。
    pub fn save_copy(&self, path: &Path, source: Option<&str>) -> io::Result<()> {
        self.save_quality(path, source, 94)
    }
    /// 压缩只影响有损 JPG。WebP 使用内置无损编码，保留透明通道。
    pub fn save_quality(&self, path: &Path, source: Option<&str>, mut quality: u32) -> io::Result<()> {
        let ext = path.extension().and_then(|s| s.to_str()).unwrap_or_default().to_ascii_lowercase();
        let encoder = match ext.as_str() {
            "png" => &PNG,
            "jpg" | "jpeg" => &JPEG,
            "bmp" => &BMP,
            "webp" => &PNG,
            _ => return Err(io::Error::other("请选择 PNG、JPEG、BMP 或 WebP")),
        };
        if let Some(file) = source {
            let same = Path::new(file)
                .canonicalize()
                .ok()
                .zip(path.canonicalize().ok())
                .is_some_and(|(a, b)| a == b || a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy()));
            if same || file.eq_ignore_ascii_case(&path.to_string_lossy()) {
                return Err(io::Error::other("另存不能覆盖来源图片，请换一个文件名"));
            }
        }
        let dir = path.parent().ok_or_else(|| io::Error::other("目标目录无效"))?;
        let temp = dir.join(format!(".clothesrack-{}-{}.tmp", std::process::id(), crate::model::now()));
        fs::File::create_new(&temp)?;
        let result = (|| {
            if ext == "webp" {
                check(self.w <= 16383 && self.h <= 16383)?;
                let mut bytes = Vec::with_capacity(self.pixels().len() * 4);
                for &p in self.pixels() {
                    let a = p >> 24;
                    let channel = |shift: u32| {
                        (((p >> shift) & 255) * 255 + a / 2).checked_div(a).unwrap_or_default().min(255) as u8
                    };
                    bytes.extend([channel(16), channel(8), channel(0), a as u8]);
                }
                let file = fs::OpenOptions::new().write(true).truncate(true).open(&temp)?;
                image_webp::WebPEncoder::new(&file)
                    .encode(&bytes, self.w as u32, self.h as u32, image_webp::ColorType::Rgba8)
                    .map_err(io::Error::other)?;
                file.sync_all()?;
                drop(file);
                return fs::rename(&temp, path);
            }
            let mut flat;
            // JPEG 和普通 BMP 没有可靠的透明通道，按白色背景合成，避免透明像素变黑。
            let output = if ext == "png" {
                self
            } else {
                flat = Self::new(self.w, self.h)?;
                flat.clear(WHITE);
                flat.overlay(self, 0, 0);
                &flat
            };
            quality = quality.clamp(1, 100);
            let params = EncoderParameters {
                Count: 1,
                Parameter: [EncoderParameter {
                    Guid: EncoderQuality,
                    NumberOfValues: 1,
                    Type: EncoderParameterValueTypeLong as u32,
                    Value: (&mut quality as *mut u32).cast(),
                }],
            };
            let options = if matches!(ext.as_str(), "jpeg" | "jpg") { &params as *const _ } else { null() };
            unsafe {
                GdipFlush(output.g, FlushIntentionSync);
                if GdipSaveImageToFile(output.image.cast(), wide(&temp.to_string_lossy()).as_ptr(), encoder, options)
                    != 0
                {
                    return Err(io::Error::other("图片编码失败，已保留原文件"));
                }
            }
            fs::rename(&temp, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result
    }
    fn decoded(bitmap: *mut GpBitmap, limit: i32) -> io::Result<Self> {
        unsafe {
            let (mut w, mut h) = (0, 0);
            check(
                !bitmap.is_null()
                    && GdipGetImageWidth(bitmap.cast(), &mut w) == 0
                    && GdipGetImageHeight(bitmap.cast(), &mut h) == 0,
            )?;
            check(w > 0 && h > 0 && w <= 32768 && h <= 32768 && u64::from(w) * u64::from(h) <= 80_000_000)?;
            let target = rect(0, 0, limit.min(w as i32), limit.min(h as i32)).fit(w as i32, h as i32);
            let out = Self::new(target.w, target.h)?;
            GdipSetInterpolationMode(out.g, InterpolationModeHighQualityBicubic);
            check(GdipDrawImageRectI(out.g, bitmap.cast(), 0, 0, out.w, out.h) == 0)?;
            GdipFlush(out.g, FlushIntentionSync);
            Ok(out)
        }
    }
    pub fn load(path: &str, limit: i32) -> io::Result<Self> {
        Self::load_size(path, limit, 80_000_000).map(|v| v.0)
    }
    /// 同一次解码读取原始尺寸，避免鼠标悬停时重新打开原件。
    pub fn load_size(path: &str, limit: i32, max_pixels: u64) -> io::Result<(Self, u32, u32)> {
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
        unsafe {
            let mut b = null_mut();
            if GdipCreateBitmapFromFile(wide(path).as_ptr(), &mut b) != 0 {
                return Err(io::Error::other("无法读取图片"));
            }
            let (mut w, mut h) = (0, 0);
            GdipGetImageWidth(b.cast(), &mut w);
            GdipGetImageHeight(b.cast(), &mut h);
            // 钉图和固定预览会复用同一份原图，必须在分配位图前限制峰值，不以低清副本覆盖原图。
            let v = if u64::from(w) * u64::from(h) > max_pixels {
                Err(io::Error::other("图片超过贴图上限，请打开原图"))
            } else {
                Self::decoded(b, limit).map(|img| (img, w, h))
            };
            GdipDisposeImage(b.cast());
            v
        }
    }
    pub fn memory(bytes: &[u8], limit: i32) -> io::Result<Self> {
        unsafe {
            let stream = SHCreateMemStream(bytes.as_ptr(), bytes.len() as u32);
            check(!stream.is_null())?;
            let mut bitmap = null_mut();
            let v = if GdipCreateBitmapFromStream(stream, &mut bitmap) == 0 {
                let image = Self::decoded(bitmap, limit);
                GdipDisposeImage(bitmap.cast());
                image
            } else {
                Err(io::Error::other("格式无法解码"))
            };
            // IStream 继承 IUnknown，位图销毁后释放内存流。
            let release: unsafe extern "system" fn(*mut c_void) -> u32 =
                std::mem::transmute(*(*(stream as *mut *mut usize)).add(2));
            release(stream);
            v
        }
    }
    pub fn file_icon(path: &str) -> io::Result<Self> {
        unsafe {
            let mut info: SHFILEINFOW = zeroed();
            check(
                SHGetFileInfoW(
                    wide(path).as_ptr(),
                    0,
                    &mut info,
                    size_of::<SHFILEINFOW>() as u32,
                    SHGFI_ICON | SHGFI_LARGEICON,
                ) != 0,
            )?;
            let mut b = null_mut();
            let ok = GdipCreateBitmapFromHICON(info.hIcon, &mut b);
            DestroyIcon(info.hIcon);
            check(ok == 0)?;
            let v = Self::decoded(b, 80);
            GdipDisposeImage(b.cast());
            v
        }
    }
    pub fn from_bitmap(handle: HBITMAP) -> io::Result<Self> {
        unsafe {
            let mut b = null_mut();
            check(GdipCreateBitmapFromHBITMAP(handle, null_mut(), &mut b) == 0)?;
            let v = Self::decoded(b, 32768);
            GdipDisposeImage(b.cast());
            v
        }
    }
    /// 原始 PNG 和系统位图一起复制，透明区域不经过白底扁平化。
    pub fn png(&self) -> io::Result<Vec<u8>> {
        self.encode(&PNG, null())
    }
    /// 在内存试算 JPEG 体积。对透明区域先填白，与正常另存图片的结果保持一致。
    pub fn jpeg(&self, mut quality: u32) -> io::Result<Vec<u8>> {
        let mut flat = Self::new(self.w, self.h)?;
        flat.clear(WHITE);
        flat.overlay(self, 0, 0);
        quality = quality.clamp(1, 100);
        let settings = EncoderParameters {
            Count: 1,
            Parameter: [EncoderParameter {
                Guid: EncoderQuality,
                NumberOfValues: 1,
                Type: EncoderParameterValueTypeLong as u32,
                Value: (&mut quality as *mut u32).cast(),
            }],
        };
        flat.encode(&JPEG, &settings)
    }
    fn encode(&self, encoder: &GUID, params: *const EncoderParameters) -> io::Result<Vec<u8>> {
        unsafe {
            use windows_sys::Win32::System::{Com::StructuredStorage::*, Memory::*};
            let mut stream = null_mut();
            check(CreateStreamOnHGlobal(null_mut(), 1, &mut stream) >= 0)?;
            let result = (|| {
                let mut handle = null_mut();
                GdipFlush(self.g, FlushIntentionSync);
                check(
                    GdipSaveImageToStream(self.image.cast(), stream, encoder, params) == 0
                        && GetHGlobalFromStream(stream, &mut handle) >= 0,
                )?;
                // GlobalSize 是对齐后的容量，可能包含流末尾未写入的字节。
                let mut len = 0;
                check(IStream_Size(stream, &mut len) >= 0)?;
                let size = len as usize;
                check(size > 0 && size <= 64 * 1024 * 1024 && size <= GlobalSize(handle))?;
                let p = GlobalLock(handle);
                check(!p.is_null())?;
                let bytes = std::slice::from_raw_parts(p.cast::<u8>(), size).to_vec();
                GlobalUnlock(handle);
                Ok(bytes)
            })();
            let release: unsafe extern "system" fn(*mut c_void) -> u32 =
                std::mem::transmute(*(*(stream as *mut *mut usize)).add(2));
            release(stream);
            result
        }
    }
    pub fn bitmap(&self) -> HBITMAP {
        unsafe {
            let mut b = null_mut();
            GdipCreateHBITMAPFromBitmap(self.image.cast(), &mut b, WHITE);
            b
        }
    }
    /// 只有用户在系统对话框确认后才建立打印任务，按可打印区域等比居中。
    pub fn print(&self, owner: HWND) -> io::Result<()> {
        unsafe {
            use windows_sys::{
                core::w,
                Win32::{Storage::Xps::*, UI::Controls::Dialogs::*},
            };
            let mut dialog = PRINTDLGW {
                lStructSize: size_of::<PRINTDLGW>() as u32,
                hwndOwner: owner,
                nCopies: 1,
                Flags: PD_RETURNDC
                    | PD_NOSELECTION
                    | PD_NOPAGENUMS
                    | PD_HIDEPRINTTOFILE
                    | PD_USEDEVMODECOPIESANDCOLLATE,
                ..zeroed()
            };
            let accepted = PrintDlgW(&mut dialog) != 0;
            if !dialog.hDevMode.is_null() {
                GlobalFree(dialog.hDevMode);
            }
            if !dialog.hDevNames.is_null() {
                GlobalFree(dialog.hDevNames);
            }
            if !accepted {
                return Ok(());
            }
            let dc = dialog.hDC;
            let page =
                rect(0, 0, GetDeviceCaps(dc, HORZRES as i32), GetDeviceCaps(dc, VERTRES as i32)).fit(self.w, self.h);
            let doc = DOCINFOW { cbSize: size_of::<DOCINFOW>() as i32, lpszDocName: w!("晾衣架图片"), ..zeroed() };
            SetStretchBltMode(dc, HALFTONE);
            let opened = StartDocW(dc, &doc) > 0;
            let ok = opened
                && StartPage(dc) > 0
                && StretchBlt(dc, page.x, page.y, page.w, page.h, self.dc, 0, 0, self.w, self.h, SRCCOPY) != 0
                && EndPage(dc) > 0
                && EndDoc(dc) > 0;
            if opened && !ok {
                AbortDoc(dc);
            }
            DeleteDC(dc);
            if ok {
                Ok(())
            } else {
                Err(io::Error::other("打印失败，请检查打印机"))
            }
        }
    }
    /// 截图开始时保留指针实际形状及热点，只备份光标所覆盖的有限像素。
    pub fn pointer(&self, area: Area) -> Option<(Area, Canvas)> {
        unsafe {
            let mut ci = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..zeroed() };
            if GetCursorInfo(&mut ci) == 0 || ci.flags != CURSOR_SHOWING {
                return None;
            }
            let mut icon = zeroed();
            if GetIconInfo(ci.hCursor, &mut icon) == 0 {
                return None;
            }
            let x = ci.ptScreenPos.x - icon.xHotspot as i32 - area.x;
            let y = ci.ptScreenPos.y - icon.yHotspot as i32 - area.y;
            let w = GetSystemMetrics(SM_CXCURSOR).max(1);
            let h = GetSystemMetrics(SM_CYCURSOR).max(1);
            if !icon.hbmMask.is_null() {
                DeleteObject(icon.hbmMask);
            }
            if !icon.hbmColor.is_null() {
                DeleteObject(icon.hbmColor);
            }
            let r = rect(x.max(0), y.max(0), (x + w).min(self.w) - x.max(0), (y + h).min(self.h) - y.max(0));
            let before = self.crop(r).ok()?;
            let mut after = before.crop(before.area()).ok()?;
            if DrawIconEx(after.dc, x - r.x, y - r.y, ci.hCursor, w, h, 0, null_mut(), DI_NORMAL) == 0 {
                return None;
            }
            GdiFlush();
            for p in after.data() {
                *p |= 0xff000000;
            }
            Some((r, after))
        }
    }
    pub fn smoothing(&mut self, on: bool) {
        unsafe {
            GdipSetInterpolationMode(
                self.g,
                if on { InterpolationModeHighQualityBicubic } else { InterpolationModeNearestNeighbor },
            );
        }
    }
    pub fn rotate_text(&mut self, angle: i32, x: i32, y: i32) {
        unsafe {
            GdipResetWorldTransform(self.g);
            if angle != 0 {
                GdipRotateWorldTransform(self.g, angle as f32, MatrixOrderAppend);
                GdipTranslateWorldTransform(self.g, x as f32, y as f32, MatrixOrderAppend);
            }
        }
    }
    pub fn capture(area: Area) -> io::Result<Self> {
        unsafe {
            let mut c = Self::new(area.w, area.h)?;
            let dc = GetDC(null_mut());
            check(!dc.is_null())?;
            let ok = BitBlt(c.dc, 0, 0, area.w, area.h, dc, area.x, area.y, SRCCOPY | CAPTUREBLT);
            ReleaseDC(null_mut(), dc);
            check(ok != 0)?;
            GdiFlush();
            for p in c.data() {
                *p |= 0xff000000;
            }
            Ok(c)
        }
    }

    /// 固定阅读只绘制视口内像素，缩放后不为整张放大图分配窗口缓冲区。
    pub fn clipped(&mut self, img: &Self, dst: Area, view: Area) {
        unsafe {
            GdipSetClipRectI(self.g, view.x, view.y, view.w, view.h, CombineModeReplace);
            GdipDrawImageRectI(self.g, img.image.cast(), dst.x, dst.y, dst.w, dst.h);
            GdipResetClip(self.g);
        }
    }
    /// 从预乘透明图集中直接绘制指定像素矩形，保留窗口的当前缩放。
    pub fn blit_part(&mut self, img: &Self, src: Area, dst: Area) {
        unsafe {
            GdipDrawImageRectRectI(
                self.g,
                img.image.cast(),
                dst.x,
                dst.y,
                dst.w,
                dst.h,
                src.x,
                src.y,
                src.w,
                src.h,
                UnitPixel,
                null(),
                0,
                null_mut(),
            );
        }
    }
    pub fn blit(&mut self, img: &Self, r: Area) {
        unsafe {
            if r.w == img.w && r.h == img.h && r.x == 0 && r.y == 0 && self.w == r.w && self.h == r.h {
                self.data().copy_from_slice(img.pixels());
                return;
            }
            GdipDrawImageRectI(self.g, img.image.cast(), r.x, r.y, r.w, r.h);
        }
    }
    /// 普通工具窗在 WM_PAINT 中从这块已完成的 DIB 拷贝，不持有画布所有权。
    pub fn screen_dc(&self) -> HDC {
        unsafe {
            GdipFlush(self.g, FlushIntentionSync);
        }
        self.dc
    }
    pub fn present(&self, hwnd: HWND, x: i32, y: i32, alpha: u8) -> io::Result<()> {
        unsafe {
            GdipFlush(self.g, FlushIntentionSync);
            let b = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: alpha,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            if UpdateLayeredWindow(
                hwnd,
                null_mut(),
                &POINT { x, y },
                &SIZE { cx: self.w, cy: self.h },
                self.dc,
                &POINT { x: 0, y: 0 },
                0,
                &b,
                ULW_ALPHA,
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        }
    }
    fn solid(&mut self, color: u32) -> Option<*mut GpBrush> {
        unsafe {
            let status = if self.brush.is_null() {
                GdipCreateSolidFill(color, &mut self.brush)
            } else {
                GdipSetSolidFillColor(self.brush, color)
            };
            (status == 0).then_some(self.brush.cast())
        }
    }
    fn line_pen(&mut self, width: f32, col: u32, style: usize) -> Option<*mut GpPen> {
        unsafe {
            let col = self.ui_color(col);
            if self.pen.is_null() {
                if GdipCreatePen1(col, width, UnitPixel, &mut self.pen) != 0 {
                    return None;
                }
                GdipSetPenStartCap(self.pen, LineCapRound);
                GdipSetPenEndCap(self.pen, LineCapRound);
                GdipSetPenLineJoin(self.pen, LineJoinRound);
            } else if GdipSetPenColor(self.pen, col) != 0 || GdipSetPenWidth(self.pen, width) != 0 {
                return None;
            }
            let dash = match style {
                0 => DashStyleSolid,
                1 => DashStyleDash,
                _ => DashStyleDot,
            };
            (GdipSetPenDashStyle(self.pen, dash) == 0).then_some(self.pen)
        }
    }
    pub fn fill(&mut self, r: Area, col: u32) {
        unsafe {
            if r.w <= 0 || r.h <= 0 {
                return;
            }
            if let Some(b) = self.solid(self.ui_color(col)) {
                GdipFillRectangleI(self.g, b, r.x, r.y, r.w, r.h);
            }
        }
    }
    /// 细小挂饰使用浮点轮廓。保留曲线采样精度，避免缩放后的绳结和花瓣边缘错开。
    pub fn polygon(&mut self, points: &[PointF], col: u32) {
        if points.len() < 3 {
            return;
        }
        unsafe {
            if let Some(brush) = self.solid(self.ui_color(col)) {
                GdipFillPolygon(self.g, brush, points.as_ptr(), points.len() as i32, FillModeWinding);
            }
        }
    }
    pub fn rounded(&mut self, r: Area, radius: i32, col: u32) {
        unsafe {
            if r.w <= 0 || r.h <= 0 {
                return;
            }
            let d = (radius * 2).min(r.w).min(r.h);
            if d <= 1 {
                self.fill(r, col);
                return;
            }
            let Some(b) = self.solid(self.ui_color(col)) else { return };
            if self.round_path.is_null() {
                if GdipCreatePath(FillModeAlternate, &mut self.round_path) != 0 {
                    return;
                }
            } else if GdipResetPath(self.round_path) != 0 {
                return;
            }
            let p = self.round_path;
            for (x, y, a) in [
                (r.x, r.y, 180.),
                (r.x + r.w - d, r.y, 270.),
                (r.x + r.w - d, r.y + r.h - d, 0.),
                (r.x, r.y + r.h - d, 90.),
            ] {
                GdipAddPathArcI(p, x, y, d, d, a, 90.);
            }
            GdipClosePathFigure(p);
            GdipFillPath(self.g, b, p);
        }
    }
    /// 材质各层使用亚像素坐标，避免先取整再缩放造成彩虹边缘和金属高光跳动。
    pub fn strand(&mut self, points: &[PointF], width: f32, col: u32) {
        unsafe {
            if let Some(pen) = self.line_pen(width, col, 0) {
                GdipDrawLines(self.g, pen, points.as_ptr(), points.len() as i32);
            }
        }
    }

    /// 标注支持实线、虚线和点线，界面图标仍使用实线。
    pub fn pen_stroke(&mut self, points: &[(i32, i32)], width: f32, col: u32, style: usize) {
        unsafe {
            let Some(pen) = self.line_pen(width, col, style) else { return };
            if let [a, b] = points {
                GdipDrawLineI(self.g, pen, a.0, a.1, b.0, b.1);
            } else {
                let v: Vec<Point> = points.iter().map(|&(x, y)| Point { X: x, Y: y }).collect();
                GdipDrawLinesI(self.g, pen, v.as_ptr(), v.len() as i32);
            }
        }
    }
    pub fn outline(&mut self, r: Area, ellipse: bool, width: f32, col: u32) {
        unsafe {
            let mut pen = null_mut();
            GdipCreatePen1(self.ui_color(col), width, UnitPixel, &mut pen);
            if ellipse {
                GdipDrawEllipseI(self.g, pen, r.x, r.y, r.w, r.h);
            } else {
                GdipDrawRectangleI(self.g, pen, r.x, r.y, r.w, r.h);
            }
            GdipDeletePen(pen);
        }
    }

    /// 用户原文和标注使用独立入口，语言切换不会改变文字内容、字号或导出像素。
    pub fn literal(&mut self, text: &str, r: Area, px: i32, color: u32, bold: bool, center: bool) {
        unsafe {
            if text.is_empty() || r.w <= 0 || r.h <= 0 {
                return;
            }
            if self.family.is_null() {
                for face in ["Microsoft YaHei UI", "Segoe UI"] {
                    if GdipCreateFontFamilyFromName(wide(face).as_ptr(), null_mut(), &mut self.family) == 0 {
                        break;
                    }
                }
                if self.family.is_null() {
                    return;
                }
                GdipCreateStringFormat(StringFormatFlagsNoWrap, 0, &mut self.fmt);
                GdipSetStringFormatLineAlign(self.fmt, StringAlignmentCenter);
                GdipSetStringFormatTrimming(self.fmt, StringTrimmingEllipsisCharacter);
            }
            let px = if self.font_scale != 100 {
                ((px * self.font_scale + 50) / 100).min((r.h * 4 / 5).max(10)).max(9)
            } else {
                px
            };
            let f = *self.fonts.entry((px, bold)).or_insert_with(|| {
                let mut f = null_mut();
                GdipCreateFont(self.family, px as f32, bold as i32, UnitPixel, &mut f);
                f
            });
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
            let Some(b) = self.solid(color) else { return };
            let label = wide(text);
            GdipSetStringFormatAlign(self.fmt, if center { StringAlignmentCenter } else { StringAlignmentNear });
            let box_ = RectF { X: r.x as f32, Y: r.y as f32, Width: r.w as f32, Height: r.h as f32 };
            GdipDrawString(self.g, label.as_ptr(), (label.len() - 1) as i32, f, &box_, self.fmt, b);
        }
    }
}
