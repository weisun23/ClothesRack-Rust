//! 让原录制面板、暂停状态和时间轴复用 ScreenCaptureKit 的图像与 AVFoundation 的音视频流。
use super::*;
use crate::macos::{cpath, Bytes};
use std::{
    ffi::{c_char, c_void},
    io::Write,
};
pub(super) const SECOND: i64 = 10_000_000;
type Handle = *mut c_void;
extern "C" {
    fn cr_record_access(mic: bool, keys: bool) -> bool;
    fn cr_record_open(area: Area, key: usize, fps: u32, system: bool, mic: bool) -> bool;
    fn cr_record_close();
    fn cr_record_frame(key: usize, area: Area, pixels: *mut u32) -> bool;
    fn cr_record_audio(active: bool) -> bool;
    fn cr_movie_open(path: *const c_char, w: i32, h: i32, fps: u32, sound: bool) -> Handle;
    fn cr_movie_frame(writer: Handle, bytes: *const u32, w: i32, h: i32, at: i64, duration: i64) -> bool;
    fn cr_movie_audio(writer: Handle, until: i64) -> i32;
    fn cr_movie_close(writer: Handle, finish: bool) -> bool;
    fn cr_movie_times(file: *const c_char, video: *mut i64, audio: *mut i64) -> bool;
    fn cr_movie_still(file: *const c_char, at: i64, length: *mut i64) -> Bytes;
    fn cr_movie_trim(src: *const c_char, dest: *const c_char, plan: *const u8, n: usize, stop: *const AtomicU8) -> i32;
}
pub(super) fn access(mic: bool, keys: bool) -> io::Result<()> {
    if unsafe { cr_record_access(mic, keys) } {
        return Ok(());
    }
    Err(fail("请在系统设置的隐私与安全性中允许录屏。仅录音时需麦克风，仅按键提示需输入监控。"))
}
pub(crate) struct Recording;
impl Recording {
    pub(crate) fn begin(area: Area, key: usize, fps: u32, system: bool, mic: bool) -> io::Result<Self> {
        if unsafe { cr_record_open(area, key, fps, system, mic) } {
            Ok(Self)
        } else {
            Err(fail("无法开始录制，请检查所选窗口、录屏和麦克风权限"))
        }
    }
}
impl Drop for Recording {
    fn drop(&mut self) {
        unsafe { cr_record_close() }
    }
}
pub(crate) fn record_frame(key: usize, r: Area) -> io::Result<Canvas> {
    let mut c = Canvas::new(r.w, r.h)?;
    if unsafe { cr_record_frame(key, r, c.data().as_mut_ptr()) } {
        Ok(c)
    } else {
        Err(fail("录屏来源已关闭或不可用"))
    }
}
pub(super) struct Runtime;
impl Runtime {
    pub fn start() -> io::Result<Self> {
        Ok(Self)
    }
}

pub(super) struct Movie(Handle);
impl Movie {
    fn new(path: &Path, w: i32, h: i32, fps: u32, sound: bool) -> io::Result<Self> {
        let movie = unsafe { cr_movie_open(cpath(path)?.as_ptr(), w, h, fps, sound) };
        if movie.is_null() {
            return Err(fail("无法启动 H.264 编码器"));
        }
        Ok(Self(movie))
    }
    fn frame(&mut self, img: &Canvas, at: i64, duration: i64) -> io::Result<()> {
        if unsafe { cr_movie_frame(self.0, img.pixels().as_ptr(), img.w, img.h, at, duration) } {
            Ok(())
        } else {
            Err(fail("写入视频画面失败，请检查剩余空间"))
        }
    }
    pub fn finish(mut self) -> io::Result<()> {
        let h = std::mem::replace(&mut self.0, null_mut());
        if unsafe { cr_movie_close(h, true) } {
            Ok(())
        } else {
            Err(fail("视频编码未完成，已保留原件"))
        }
    }
}
impl Drop for Movie {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                cr_movie_close(self.0, false);
            }
        }
    }
}
pub(super) enum Writer {
    Mp4(Movie),
    Gif(Box<gif::Encoder<std::io::BufWriter<fs::File>>>),
}
impl Writer {
    pub fn create(path: &Path, w: i32, h: i32, fps: u32, sound: bool) -> io::Result<Self> {
        if is_gif(path) {
            if sound {
                return Err(fail("GIF 不含音轨，请改选 MP4"));
            }
            let f = std::io::BufWriter::new(fs::OpenOptions::new().write(true).truncate(true).open(path)?);
            let mut encoder = gif::Encoder::new(f, w as u16, h as u16, &[]).map_err(io::Error::other)?;
            encoder.set_repeat(gif::Repeat::Infinite).map_err(io::Error::other)?;
            Ok(Self::Gif(Box::new(encoder)))
        } else {
            Movie::new(path, w, h, fps, sound).map(Self::Mp4)
        }
    }
    pub fn frame(&mut self, img: &Canvas, at: i64, duration: i64) -> io::Result<()> {
        match self {
            Self::Mp4(writer) => writer.frame(img, at, duration),
            Self::Gif(enc) => {
                let mut rgb = Vec::with_capacity((img.w * img.h * 3) as usize);
                for p in img.pixels() {
                    rgb.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8])
                }
                let mut frame = gif::Frame::from_rgb_speed(img.w as u16, img.h as u16, &rgb, 20);
                frame.delay = ((duration + 50_000) / 100_000).clamp(2, 65535) as u16;
                enc.write_frame(&frame).map_err(io::Error::other)
            }
        }
    }
    pub fn finish(self) -> io::Result<()> {
        match self {
            Self::Mp4(writer) => writer.finish(),
            Self::Gif(writer) => {
                let mut out = writer.into_inner().map_err(io::Error::other)?;
                out.flush()?;
                out.get_ref().sync_all()
            }
        }
    }
}
#[derive(Default)]
pub(super) struct Mixer {
    enabled: bool,
}
#[cfg(test)]
pub(super) fn peak_percent(samples: &[i16]) -> u8 {
    let peak = samples.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
    ((u32::from(peak) * 100 + 16384) / 32768) as u8
}
impl Mixer {
    pub fn start(&mut self, mic: bool, system: bool) -> io::Result<()> {
        self.enabled = mic || system;
        if self.enabled && !unsafe { cr_record_audio(true) } {
            return Err(fail("音频输入不可用，请检查授权"));
        }
        Ok(())
    }
    pub fn pause(&mut self) {
        if self.enabled {
            unsafe {
                cr_record_audio(false);
            }
        }
    }
    pub fn pump(&mut self, writer: &Writer, until: i64, meter: &AtomicU8) -> io::Result<()> {
        if self.enabled {
            let Writer::Mp4(writer) = writer else { return Err(fail("GIF 不支持录音")) };
            let level = unsafe { cr_movie_audio(writer.0, until) };
            if level < 0 {
                return Err(fail("采集音频失败"));
            }
            meter.fetch_max(level.min(100) as u8, Ordering::Relaxed);
        }
        Ok(())
    }
}
fn decode_at(path: &Path, at: i64) -> io::Result<(Canvas, i64)> {
    if is_gif(path) {
        let mut gif = paint::Gif::read(&path.to_string_lossy()).ok_or_else(|| fail("请选择有效的 GIF 动图"))?;
        return gif.at_time(at.max(0) / 10000).map(|(c, t)| (c, t * 10000));
    }
    let mut length = 0;
    let bytes = unsafe { cr_movie_still(cpath(path)?.as_ptr(), at, &mut length) }
        .take()
        .ok_or_else(|| fail("视频解码失败，请检查媒体格式"))?;
    if length <= 0 {
        return Err(fail("没有可用的视频时长"));
    }
    Ok((Canvas::memory(&bytes, 32768)?, length))
}
#[no_mangle]
unsafe extern "C" fn cr_cut_cancelled(ptr: *const AtomicU8) -> bool {
    !ptr.is_null() && (*ptr).load(Ordering::Acquire) == ABORT
}
pub(super) fn save_cover(path: &Path, dest: &Path, at: i64, plan: &trim::Plan) -> io::Result<()> {
    let (frame, _) = decode_at(path, at)?;
    let area = verify_crop(frame.w, frame.h, plan.crop)?;
    let mut cropped = frame.crop(area)?;
    plan.cover(&mut cropped, area);
    cropped.save_copy(dest, path.to_str())
}

pub(crate) fn still(path: &Path, at: i64) -> io::Result<trim::View> {
    let (frame, duration) = decode_at(path, at)?;
    let size = (frame.w, frame.h);
    let preview = Canvas::thumbnail(frame.pixels(), frame.w as usize, frame.area(), rect(0, 0, 1200, 680))?;
    Ok(trim::View { at, duration, size, pixels: preview.pixels().to_vec(), w: preview.w, h: preview.h })
}
pub(super) fn verify_crop(w: i32, h: i32, crop: Option<Area>) -> io::Result<Area> {
    let r = crop.unwrap_or_else(|| rect(0, 0, w & !1, h & !1));
    if r.x < 0
        || r.y < 0
        || r.w < 32
        || r.h < 32
        || r.w > w
        || r.h > h
        || r.x > w - r.w
        || r.y > h - r.h
        || (r.w | r.h) & 1 != 0
    {
        return Err(fail("请在原画面内裁剪，宽高为不小于 32 的偶数"));
    }
    Ok(r)
}
/// 只保留选定时段和画面，重排时间戳后再编码。音轨的两端按采样位置切掉。
pub(super) fn trim(
    path: &Path,
    dest: &Path,
    plan: &trim::Plan,
    stop: &std::sync::atomic::AtomicU8,
) -> io::Result<usize> {
    let active =
        || if stop.load(std::sync::atomic::Ordering::Relaxed) == ABORT { Err(fail("裁剪已取消")) } else { Ok(()) };
    let Some(&(_, end)) = plan.ranges.last() else { return Err(fail("没有可导出时段")) };
    let crop = plan.crop;
    let mut frames = 0;
    if is_gif(path) {
        let mut gif =
            paint::Gif::read(&path.to_string_lossy()).ok_or_else(|| fail("请选择小于 64 MB、2 至 8000 帧的 GIF"))?;
        let mut img = Canvas::load(&path.to_string_lossy(), 32768)?;
        let area = verify_crop(img.w, img.h, crop)?;
        let mut encoder = Writer::create(dest, area.w, area.h, 10, false)?;
        let mut at = 0;
        for i in 0..gif.frames() {
            active()?;
            if at >= end {
                break;
            }
            if i > 0 {
                img = gif.step(false)?
            }
            let next = at + gif.delay() as i64 * 10000;
            for (a, b, dst) in plan.pieces(at, next - at) {
                let mut frame = img.crop(area)?;
                plan.cover(&mut frame, area);
                encoder.frame(&frame, dst, b - a)?;
                frames += 1
            }
            at = next
        }
        encoder.finish()?;
    } else {
        let rect = |r: Area| [r.x, r.y, r.w, r.h];
        let bytes = serde_json::to_vec(
            &serde_json::json!({"crop":plan.crop.map(rect),"ranges":plan.ranges,"masks":plan.masks.iter().copied().map(rect).collect::<Vec<_>>()}),
        )?;
        active()?;
        let count =
            unsafe { cr_movie_trim(cpath(path)?.as_ptr(), cpath(dest)?.as_ptr(), bytes.as_ptr(), bytes.len(), stop) };
        active()?;
        if count <= 0 {
            return Err(fail("视频裁剪或音轨导出失败，原文件未改动"));
        }
        frames = count as usize;
    }
    if frames == 0 {
        Err(fail("所选时间内没有画面，请调整起止时间"))
    } else {
        Ok(frames)
    }
}

/// 与 Windows 使用同一组合成画面和多段裁剪参数，无需真实录屏权限。
pub(super) fn verify(root: &Path) -> io::Result<()> {
    let _runtime = Runtime::start()?;
    let (w, h) = (320, 192);
    let mut img = Canvas::new(w, h)?;
    let stop = std::sync::atomic::AtomicU8::new(0);
    for ext in ["mp4", "gif"] {
        let path = root.join(format!("合成画面.{ext}"));
        let cut = root.join(format!("合成裁剪.{ext}"));
        fs::File::create_new(&path)?;
        fs::File::create_new(&cut)?;
        let mut out = Writer::create(&path, w, h, 10, ext == "mp4")?;
        for i in 0..15 {
            img.clear(0xff2654bf);
            img.fill(rect(0, 0, w, h / 2), 0xffe64435);
            img.rounded(rect(18 + i * 12, 36, 32, 38), 10, 0xff6ce4d4);
            img.literal("ClothesRack", rect(20, 110, 250, 43), 22, WHITE, true, true);
            out.frame(&img, i as i64 * SECOND / 10, SECOND / 10)?;
            if let Writer::Mp4(movie) = &out {
                if unsafe { cr_movie_audio(movie.0, (i as i64 + 1) * SECOND / 10) } != 0 {
                    return Err(fail("合成 AAC 音轨写入异常"));
                }
            }
        }
        out.finish()?;
        let joined = root.join(format!("合成多段-{ext}.{ext}"));
        fs::File::create_new(&joined)?;
        let plan = trim::Plan {
            ranges: vec![(0, SECOND * 4 / 10), (SECOND, SECOND * 14 / 10)],
            crop: Some(rect(16, 16, 256, 160)),
            masks: vec![rect(26, 26, 60, 60)],
        };
        let total = trim(&path, &joined, &plan, &stop)?;
        if !(8..=10).contains(&total) {
            return Err(fail("多段保留没有正确连接帧"));
        }
        let (still, duration) = decode_at(&joined, SECOND / 2)?;
        if (still.w, still.h) != (256, 160)
            || (duration - SECOND * 8 / 10).abs() > SECOND / 8
            || !dark_pixel(still.pixels()[32 * 256 + 32])
        {
            return Err(fail("剪辑后时长、尺寸或遮挡不正确"));
        }
        if ext == "mp4" {
            verify_tracks(&joined, SECOND * 8 / 10)?;
        }
        let cover = root.join(format!("遮挡封面-{ext}.png"));
        let target = super::OutputFile::new(&cover, "png")?;
        save_cover(&path, &target.temp, SECOND / 2, &plan)?;
        let cover = target.commit()?;
        let poster = Canvas::load(&cover.to_string_lossy(), 4096)?;
        if (poster.w, poster.h) != (256, 160) || poster.pixels()[20 * 256 + 20] != 0xff000000 {
            return Err(fail("封面没有应用遮挡和裁剪"));
        }
        let simple =
            trim::Plan { ranges: vec![(SECOND / 5, SECOND + SECOND / 5)], crop: plan.crop, ..Default::default() };
        let n = trim(&path, &cut, &simple, &stop)?;
        if !(9..=12).contains(&n) {
            return Err(io::Error::other(format!("{ext} 裁剪帧数异常 {n}")));
        }
        if ext == "mp4" {
            let (c, _) = decode_at(&path, 0)?;
            c.save(&root.join("视频回读.png"))?;
            if (c.pixels()[3210] >> 16 & 255) < 150 || (c.pixels()[170 * 320 + 10] & 255) < 140 {
                return Err(fail("MP4 方向或颜色错误"));
            }
            verify_tracks(&cut, SECOND)?;
        } else {
            let g = paint::Gif::read(&cut.to_string_lossy()).ok_or_else(|| fail("GIF 回读异常"))?;
            if g.frames() != 10 || g.delay() != 100 {
                return Err(fail("GIF 时长有误"));
            }
        }
    }
    Ok(())
}
fn verify_tracks(file: &Path, duration: i64) -> io::Result<()> {
    let (mut video, mut audio) = (0, 0);
    if !unsafe { cr_movie_times(cpath(file)?.as_ptr(), &mut video, &mut audio) }
        || (video - duration).abs() > SECOND / 8
        || (audio - duration).abs() > SECOND / 8
    {
        return Err(io::Error::other(format!("合成视频及音轨时长异常 视频={video} 音频={audio} 目标={duration}")));
    }
    Ok(())
}
