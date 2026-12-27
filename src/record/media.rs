//! 录像流按帧写入，内存只保留当前图像和短音频缓冲。MP4 使用 Windows Media Foundation。
use super::*;
use std::{collections::VecDeque, io::Write};
use windows::{
    core::Interface,
    Win32::{
        Media::{Audio::*, MediaFoundation::*},
        System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED},
    },
};

pub(super) const SECOND: i64 = 10_000_000;
const RATE: usize = 48_000;
const AUDIO: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

/// Windows N 等精简系统可能没有媒体组件。按需从系统目录加载，确保缺少组件时仍能使用挂架及 GIF。
type Raw = *mut std::ffi::c_void;
type Hr = windows::core::HRESULT;
struct Api {
    startup: unsafe extern "system" fn(u32, u32) -> Hr,
    shutdown: unsafe extern "system" fn() -> Hr,
    media_type: unsafe extern "system" fn(*mut Raw) -> Hr,
    sample: unsafe extern "system" fn(*mut Raw) -> Hr,
    buffer: unsafe extern "system" fn(u32, *mut Raw) -> Hr,
    attributes: unsafe extern "system" fn(*mut Raw, u32) -> Hr,
    writer: unsafe extern "system" fn(*const u16, Raw, Raw, *mut Raw) -> Hr,
    reader: unsafe extern "system" fn(*const u16, Raw, *mut Raw) -> Hr,
}
impl Api {
    unsafe fn load() -> Option<Self> {
        use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
        let plat = LoadLibraryExW(w!("mfplat.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        let rw = LoadLibraryExW(w!("mfreadwrite.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        // 函数表与模块同进程生存，只初始化一次。签名对应 Windows SDK mfapi.h 和 mfreadwrite.h。
        let result = (|| {
            if plat.is_null() || rw.is_null() {
                return None;
            }
            macro_rules! function {
                ($lib:expr,$name:expr,$sig:ty) => {
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, $sig>(GetProcAddress(
                        $lib,
                        $name.as_ptr().cast(),
                    )?)
                };
            }
            Some(Self {
                startup: function!(plat, c"MFStartup", unsafe extern "system" fn(u32, u32) -> Hr),
                shutdown: function!(plat, c"MFShutdown", unsafe extern "system" fn() -> Hr),
                media_type: function!(plat, c"MFCreateMediaType", unsafe extern "system" fn(*mut Raw) -> Hr),
                sample: function!(plat, c"MFCreateSample", unsafe extern "system" fn(*mut Raw) -> Hr),
                buffer: function!(plat, c"MFCreateMemoryBuffer", unsafe extern "system" fn(u32, *mut Raw) -> Hr),
                attributes: function!(plat, c"MFCreateAttributes", unsafe extern "system" fn(*mut Raw, u32) -> Hr),
                writer: function!(
                    rw,
                    c"MFCreateSinkWriterFromURL",
                    unsafe extern "system" fn(*const u16, Raw, Raw, *mut Raw) -> Hr
                ),
                reader: function!(
                    rw,
                    c"MFCreateSourceReaderFromURL",
                    unsafe extern "system" fn(*const u16, Raw, *mut Raw) -> Hr
                ),
            })
        })();
        if result.is_none() {
            for handle in [plat, rw] {
                if !handle.is_null() {
                    FreeLibrary(handle);
                }
            }
        }
        result
    }
}
fn api() -> windows::core::Result<&'static Api> {
    static MF: std::sync::OnceLock<Option<Api>> = std::sync::OnceLock::new();
    MF.get_or_init(|| unsafe { Api::load() })
        .as_ref()
        .ok_or_else(|| windows::core::Error::from_hresult(windows::core::HRESULT(0x8007007eu32 as i32)))
}
/// 系统成功创建的 COM 接口由 windows 类型接管，后续仍使用强类型方法。
unsafe fn create<T: Interface>(init: impl FnOnce(*mut Raw) -> Hr) -> windows::core::Result<T> {
    let mut ptr = null_mut();
    init(&mut ptr).ok()?;
    if ptr.is_null() {
        return Err(windows::core::Error::from_hresult(windows::core::HRESULT(0x80004003u32 as i32)));
    }
    Ok(T::from_raw(ptr))
}
unsafe fn media_type() -> windows::core::Result<IMFMediaType> {
    let api = api()?;
    create(|out| (api.media_type)(out))
}
/// 在专用线程配对初始化，避免改变主窗口 OLE 模型。
pub(super) struct Runtime(&'static Api);
impl Runtime {
    pub fn start() -> io::Result<Self> {
        let api = api().map_err(|_| fail("系统缺少 Windows 媒体组件，请安装媒体功能包或选择 GIF"))?;
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().map_err(media)?;
            if let Err(e) = (api.startup)(MF_VERSION, MFSTARTUP_FULL).ok() {
                CoUninitialize();
                return Err(media(e));
            }
        }
        Ok(Self(api))
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        unsafe {
            let _ = (self.0.shutdown)();
            CoUninitialize()
        }
    }
}
fn media(err: windows::core::Error) -> io::Error {
    io::Error::other(format!("Windows 媒体处理失败（0x{:08X}），请检查系统媒体功能及编码支持", err.code().0))
}
fn packed(a: u32, b: u32) -> u64 {
    ((a as u64) << 32) | u64::from(b)
}

unsafe fn video_type(w: u32, h: u32, fps: u32, encoded: bool) -> windows::core::Result<IMFMediaType> {
    let t = media_type()?;
    t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
    t.SetGUID(&MF_MT_SUBTYPE, if encoded { &MFVideoFormat_H264 } else { &MFVideoFormat_RGB32 })?;
    t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
    t.SetUINT64(&MF_MT_FRAME_SIZE, packed(w, h))?;
    t.SetUINT64(&MF_MT_FRAME_RATE, packed(fps, 1))?;
    t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, packed(1, 1))?;
    if encoded {
        let bitrate = ((u64::from(w) * u64::from(h) * u64::from(fps) * 21) / 100).clamp(750_000, 32_000_000);
        t.SetUINT32(&MF_MT_AVG_BITRATE, bitrate as u32)?;
    } else {
        t.SetUINT32(&MF_MT_DEFAULT_STRIDE, (-(w as i32) * 4) as u32)?;
        t.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)?;
    }
    Ok(t)
}
unsafe fn audio_type(encoded: bool) -> windows::core::Result<IMFMediaType> {
    let t = media_type()?;
    t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
    t.SetGUID(&MF_MT_SUBTYPE, if encoded { &MFAudioFormat_AAC } else { &MFAudioFormat_PCM })?;
    t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
    t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE as u32)?;
    t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
    t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, if encoded { 20_000 } else { (RATE * 4) as u32 })?;
    t.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, if encoded { 1 } else { 4 })?;
    if encoded {
        t.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)?;
        t.SetUINT32(&MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION, 0x29)?
    } else {
        t.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)?
    }
    Ok(t)
}
/// 视频输入为底朝上的 BGRA，音频为 48 kHz 双声道有符号 PCM。锁定缓冲区仅用于复制。
unsafe fn write_sample(
    writer: &IMFSinkWriter,
    id: u32,
    data: &[u8],
    at: i64,
    duration: i64,
) -> windows::core::Result<()> {
    let len = data.len() as u32;
    let api = api()?;
    let buffer: IMFMediaBuffer = create(|out| (api.buffer)(len, out))?;
    let mut target = null_mut();
    buffer.Lock(&mut target, None, None)?;
    std::ptr::copy_nonoverlapping(data.as_ptr(), target, data.len());
    buffer.Unlock()?;
    buffer.SetCurrentLength(len)?;
    let sample: IMFSample = create(|out| (api.sample)(out))?;
    sample.AddBuffer(&buffer)?;
    sample.SetSampleTime(at)?;
    sample.SetSampleDuration(duration)?;
    writer.WriteSample(id, &sample)
}
pub(super) struct Movie {
    writer: IMFSinkWriter,
    video: u32,
    audio: Option<u32>,
    w: i32,
    h: i32,
    buf: Vec<u8>,
}
impl Movie {
    pub fn new(path: &Path, w: i32, h: i32, fps: u32, sound: bool) -> io::Result<Self> {
        if w < 32 || h < 32 || (w | h) & 1 != 0 || w > 4096 || h > 4096 || i64::from(w) * i64::from(h) > 9_000_000 {
            return Err(fail("MP4 需要 32 像素以上的偶数边长，支持至 4K"));
        }
        let name = wide(&path.to_string_lossy());
        unsafe {
            let api = api().map_err(media)?;
            let writer: IMFSinkWriter =
                create(|out| (api.writer)(name.as_ptr(), null_mut(), null_mut(), out)).map_err(media)?;
            let output = video_type(w as u32, h as u32, fps, true).map_err(media)?;
            let input = video_type(w as u32, h as u32, fps, false).map_err(media)?;
            let video = writer.AddStream(&output).map_err(media)?;
            let audio = if sound {
                let out = audio_type(true).map_err(media)?;
                Some(writer.AddStream(&out).map_err(media)?)
            } else {
                None
            };
            writer.SetInputMediaType(video, &input, None).map_err(media)?;
            if let Some(id) = audio {
                let pcm = audio_type(false).map_err(media)?;
                writer.SetInputMediaType(id, &pcm, None).map_err(media)?;
            }
            writer.BeginWriting().map_err(media)?;
            Ok(Self { writer, video, audio, w, h, buf: Vec::with_capacity((w * h * 4) as usize) })
        }
    }
    pub fn frame(&mut self, img: &Canvas, at: i64, duration: i64) -> io::Result<()> {
        if (img.w, img.h) != (self.w, self.h) {
            return Err(fail("录制尺寸发生变化"));
        }
        self.buf.clear();
        for row in img.pixels().chunks_exact(self.w as usize).rev() {
            self.buf.extend_from_slice(unsafe {
                std::slice::from_raw_parts(row.as_ptr().cast::<u8>(), std::mem::size_of_val(row))
            })
        }
        unsafe { write_sample(&self.writer, self.video, &self.buf, at, duration).map_err(media) }
    }
    pub fn sound(&self, pcm: &[i16], at: i64) -> io::Result<()> {
        let Some(id) = self.audio else { return Ok(()) };
        if pcm.len() < 2 {
            return Ok(());
        }
        let bytes = unsafe { std::slice::from_raw_parts(pcm.as_ptr().cast::<u8>(), std::mem::size_of_val(pcm)) };
        let duration = (pcm.len() / 2) as i64 * SECOND / RATE as i64;
        unsafe { write_sample(&self.writer, id, bytes, at, duration).map_err(media) }
    }
    pub fn finish(self) -> io::Result<()> {
        unsafe { self.writer.Finalize().map_err(media) }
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

/// 录制期间才按选择打开默认音频端点。设备失效时停止并告知，不静默切到其他输入。
struct Input {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    samples: VecDeque<i16>,
}
impl Input {
    fn open(loopback: bool) -> io::Result<Self> {
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(media)?;
            let device = enumerator
                .GetDefaultAudioEndpoint(if loopback { eRender } else { eCapture }, eConsole)
                .map_err(media)?;
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None).map_err(media)?;
            let format = WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_PCM as u16,
                nChannels: 2,
                nSamplesPerSec: RATE as u32,
                nAvgBytesPerSec: RATE as u32 * 4,
                nBlockAlign: 4,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY
                | if loopback { AUDCLNT_STREAMFLAGS_LOOPBACK } else { 0 };
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, SECOND / 2, 0, &format, None).map_err(media)?;
            let capture = client.GetService::<IAudioCaptureClient>().map_err(media)?;
            client.Start().map_err(media)?;
            Ok(Self { client, capture, samples: VecDeque::new() })
        }
    }
    fn read(&mut self) -> io::Result<()> {
        unsafe {
            while self.capture.GetNextPacketSize().map_err(media)? > 0 {
                let (mut data, mut count, mut flags) = (null_mut(), 0, 0);
                self.capture.GetBuffer(&mut data, &mut count, &mut flags, None, None).map_err(media)?;
                let size = count as usize * 2;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                    self.samples.resize(self.samples.len() + size, 0)
                } else {
                    let values = std::slice::from_raw_parts(data.cast::<i16>(), size);
                    self.samples.extend(values.iter().copied());
                }
                self.capture.ReleaseBuffer(count).map_err(media)?;
                if self.samples.len() > RATE * 2 {
                    self.samples.drain(..self.samples.len() - RATE * 2);
                }
            }
        }
        Ok(())
    }
}
impl Drop for Input {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
        }
    }
}
#[derive(Default)]
pub(super) struct Mixer {
    inputs: Vec<Input>,
    written: i64,
}
/// 只显示瞬时混音峰值，采样正文不进入日志或诊断。
pub(super) fn peak_percent(samples: &[i16]) -> u8 {
    let peak = samples.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
    ((u32::from(peak) * 100 + 16384) / 32768) as u8
}
impl Mixer {
    pub fn start(&mut self, mic: bool, system: bool) -> io::Result<()> {
        if mic {
            self.inputs.push(Input::open(false).map_err(|_| fail("麦克风打开失败，请检查默认设备与麦克风权限"))?)
        }
        if system {
            self.inputs.push(Input::open(true).map_err(|_| fail("系统声音不可用，请检查默认播放设备"))?)
        }
        Ok(())
    }
    pub fn pause(&mut self) {
        self.inputs.clear()
    }
    /// 以排除暂停的录制时钟为准。系统静音时仍补齐位置，避免后续声音提前。
    pub fn pump(&mut self, writer: &Writer, until: i64, meter: &AtomicU8) -> io::Result<()> {
        let Writer::Mp4(movie) = writer else { return Ok(()) };
        if self.inputs.is_empty() {
            return Ok(());
        }
        for input in &mut self.inputs {
            input.read()?;
        }
        let total = until * RATE as i64 / SECOND;
        while self.written < total {
            let count = (total - self.written).min(2048) as usize;
            let mut samples = vec![0i16; count * 2];
            for input in &mut self.inputs {
                for value in &mut samples {
                    *value = value.saturating_add(input.samples.pop_front().unwrap_or(0))
                }
            }
            meter.fetch_max(peak_percent(&samples), Ordering::Relaxed);
            movie.sound(&samples, self.written * SECOND / RATE as i64)?;
            self.written += count as i64;
        }
        Ok(())
    }
}

/// 仅打开用户选择的本地视频，先检查帧尺寸，再申请解码缓冲区。
struct Reader {
    source: IMFSourceReader,
    video: u32,
    audio: Option<u32>,
    w: i32,
    h: i32,
    stride: i32,
    fps: u32,
}
impl Reader {
    fn open(path: &Path) -> io::Result<Self> {
        if !path.is_file() || !path.is_absolute() {
            return Err(fail("请选择本地 MP4 文件"));
        }
        unsafe {
            let api = api().map_err(media)?;
            let attribs: IMFAttributes = create(|out| (api.attributes)(out, 1)).map_err(media)?;
            attribs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1).map_err(media)?;
            let name = wide(&path.to_string_lossy());
            let source: IMFSourceReader =
                create(|out| (api.reader)(name.as_ptr(), attribs.as_raw(), out)).map_err(media)?;
            let video = source.GetNativeMediaType(VIDEO, 0).map_err(media)?;
            let size = video.GetUINT64(&MF_MT_FRAME_SIZE).map_err(media)?;
            let (w, h) = ((size >> 32) as i32, size as i32);
            if !(32..=4096).contains(&w) || !(32..=4096).contains(&h) || w * h > 9_000_000 {
                return Err(fail("请使用 4K 以内的 MP4 画面"));
            }
            let rate = video.GetUINT64(&MF_MT_FRAME_RATE).unwrap_or(packed(25, 1));
            let fps = ((rate >> 32) / (rate as u32).max(1) as u64).clamp(1, 60) as u32;
            let mut first_video = None;
            let mut first_audio = None;
            for n in 0..32 {
                let Ok(info) = source.GetNativeMediaType(n, 0) else { break };
                let t = info.GetGUID(&MF_MT_MAJOR_TYPE).map_err(media)?;
                if t == MFMediaType_Video && first_video.is_none() {
                    first_video = Some(n)
                }
                if t == MFMediaType_Audio && first_audio.is_none() {
                    first_audio = Some(n)
                }
            }
            let video = first_video.ok_or_else(|| fail("未找到视频流"))?;
            source.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false).map_err(media)?;
            source.SetStreamSelection(video, true).map_err(media)?;
            let rgb = media_type().map_err(media)?;
            rgb.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(media)?;
            rgb.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32).map_err(media)?;
            source.SetCurrentMediaType(video, None, &rgb).map_err(media)?;
            let format = source.GetCurrentMediaType(video).map_err(media)?;
            let stride = format.GetUINT32(&MF_MT_DEFAULT_STRIDE).unwrap_or((-4 * w) as u32) as i32;
            if stride.unsigned_abs() < w as u32 * 4 || stride.unsigned_abs() > 65536 {
                return Err(fail("不支持此视频像素布局"));
            }
            if let Some(id) = first_audio {
                source.SetStreamSelection(id, true).map_err(media)?;
                let pcm = audio_type(false).map_err(media)?;
                source.SetCurrentMediaType(id, None, &pcm).map_err(media)?;
            }
            Ok(Self { source, video, audio: first_audio, w, h, stride, fps })
        }
    }
    fn decode(&self, sample: &IMFSample, crop: Area) -> io::Result<Canvas> {
        let raw = bytes(sample)?;
        let stride = self.stride.unsigned_abs() as usize;
        if raw.len() < stride * self.h as usize {
            return Err(fail("视频画面长度异常"));
        }
        let mut img = Canvas::new(crop.w, crop.h)?;
        for (row, dst) in img.data().chunks_exact_mut(crop.w as usize).enumerate() {
            let y = crop.y + row as i32;
            let y = if self.stride < 0 { self.h - y - 1 } else { y };
            let start = y as usize * stride + crop.x as usize * 4;
            for (p, bgra) in dst.iter_mut().zip(raw[start..].as_chunks::<4>().0) {
                *p = 0xff000000 | u32::from_le_bytes(*bgra)
            }
        }
        Ok(img)
    }
    fn read(&self, index: u32) -> io::Result<(u32, i64, Option<IMFSample>, bool)> {
        let (mut id, mut flags, mut at, mut sample) = (0, 0, 0, None);
        unsafe {
            self.source
                .ReadSample(index, 0, Some(&mut id), Some(&mut flags), Some(&mut at), Some(&mut sample))
                .map_err(media)?
        }
        if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
            return Err(fail("视频流解码错误"));
        }
        Ok((id, at, sample, flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0))
    }
}
fn bytes(sample: &IMFSample) -> io::Result<Vec<u8>> {
    unsafe {
        let buffer = sample.ConvertToContiguousBuffer().map_err(media)?;
        let len = buffer.GetCurrentLength().map_err(media)?;
        if len > 64 * 1024 * 1024 {
            return Err(fail("视频采样过大"));
        }
        let mut data = vec![0u8; len as usize];
        let mut source = null_mut();
        buffer.Lock(&mut source, None, None).map_err(media)?;
        if len > 0 {
            std::ptr::copy_nonoverlapping(source, data.as_mut_ptr(), data.len())
        }
        buffer.Unlock().map_err(media)?;
        Ok(data)
    }
}

/// 解码一帧供裁剪器查看。音轨在此阶段始终关闭，拖动过程中不逐帧解码。
fn decode_at(path: &Path, at: i64) -> io::Result<(Canvas, i64)> {
    let (frame, duration) = if is_gif(path) {
        let mut gif = paint::Gif::read(&path.to_string_lossy()).ok_or_else(|| fail("请选择 64 MB 以内的动态 GIF"))?;
        let (img, total) = gif.at_time(at / 10000)?;
        (img, total * 10000)
    } else {
        let _rt = Runtime::start()?;
        let reader = Reader::open(path)?;
        let duration = unsafe {
            let prop = reader
                .source
                .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
                .map_err(media)?;
            let dt = u64::try_from(&prop).map_err(media)?.min((86400 * SECOND) as u64) as i64;
            if let Some(id) = reader.audio {
                reader.source.SetStreamSelection(id, false).map_err(media)?
            }
            if at > 0 {
                let target = windows::Win32::System::Com::StructuredStorage::PROPVARIANT::from(at);
                reader.source.SetCurrentPosition(&windows::core::GUID::zeroed(), &target).map_err(media)?
            }
            dt
        };
        let mut last = None;
        for _ in 0..600 {
            let (_, stamp, sample, eos) = reader.read(VIDEO)?;
            if let Some(sample) = sample {
                let dt = unsafe { sample.GetSampleDuration() }.unwrap_or(SECOND / reader.fps as i64);
                last = Some(sample);
                if stamp.saturating_add(dt) > at {
                    break;
                }
            }
            if eos {
                break;
            }
        }
        let sample = last.ok_or_else(|| fail("没有可预览的画面"))?;
        (reader.decode(&sample, rect(0, 0, reader.w, reader.h))?, duration)
    };
    if duration <= 0 {
        return Err(fail("没有可裁剪的时长"));
    }
    Ok((frame, duration))
}

pub(super) fn save_cover(path: &Path, dest: &Path, at: i64, plan: &trim::Plan) -> io::Result<()> {
    let (frame, _) = decode_at(path, at)?;
    let area = verify_crop(frame.w, frame.h, plan.crop)?;
    let mut cropped = frame.crop(area)?;
    plan.cover(&mut cropped, area);
    cropped.save_copy(dest, path.to_str())
}

pub(super) fn still(path: &Path, at: i64) -> io::Result<trim::View> {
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
        let _rt = Runtime::start()?;
        let src = Reader::open(path)?;
        let area = verify_crop(src.w, src.h, crop)?;
        let mut output = Movie::new(dest, area.w, area.h, src.fps, src.audio.is_some())?;
        let mut ended = [false, src.audio.is_none()];
        while !ended[0] || !ended[1] {
            active()?;
            let idx = match ended {
                [true, false] => AUDIO,
                [false, true] => VIDEO,
                _ => MF_SOURCE_READER_ANY_STREAM.0 as u32,
            };
            let (id, at, frame, eos) = src.read(idx)?;
            let slot = usize::from(id != src.video);
            if slot == 1 && Some(id) != src.audio {
                return Err(fail("未知媒体流"));
            }
            if eos || at >= end {
                ended[slot] = true;
                continue;
            }
            let Some(sample) = frame else { continue };
            if slot == 0 {
                let duration = unsafe { sample.GetSampleDuration() }.unwrap_or(SECOND / src.fps as i64).max(1);
                for (a, b, time) in plan.pieces(at, duration) {
                    let mut img = src.decode(&sample, area)?;
                    plan.cover(&mut img, area);
                    output.frame(&img, time, b - a)?;
                    frames += 1
                }
            } else {
                let data = bytes(&sample)?;
                let offset =
                    |time: i64| (time.saturating_sub(at).clamp(0, 60 * SECOND) * RATE as i64 / SECOND) as usize;
                let sample_count = data.len() / 4;
                let length = (sample_count as i64 * SECOND + RATE as i64 - 1) / RATE as i64;
                for (from, to, time) in plan.pieces(at, length) {
                    let a = offset(from);
                    let b = offset(to).min(sample_count);
                    if b > a {
                        let samples = data[a * 4..b * 4]
                            .as_chunks::<2>()
                            .0
                            .iter()
                            .copied()
                            .map(i16::from_le_bytes)
                            .collect::<Vec<_>>();
                        output.sound(&samples, time)?
                    }
                }
            }
        }
        output.finish()?;
    }
    if frames == 0 {
        Err(fail("所选时间内没有画面，请调整起止时间"))
    } else {
        Ok(frames)
    }
}

/// 验收只生成色块和静音波形，不打开桌面、录音设备或扬声器。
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
                movie.sound(&[0; 9600], i as i64 * SECOND / 10)?;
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
            let src = Reader::open(&joined)?;
            if src.audio.is_none() {
                return Err(fail("多段剪辑丢失音轨"));
            }
            for stream in [VIDEO, AUDIO] {
                let mut total = 0;
                loop {
                    let (_, stamp, sample, eos) = src.read(stream)?;
                    if let Some(frame) = sample {
                        if stamp + SECOND / 25 < total {
                            return Err(fail("时间戳倒退"));
                        }
                        total = stamp + unsafe { frame.GetSampleDuration() }.unwrap_or(0);
                    }
                    if eos {
                        break;
                    }
                }
                if (total - SECOND * 8 / 10).abs() > SECOND / 8 {
                    return Err(fail("多段剪辑音画时间不齐"));
                }
            }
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
            let reader = Reader::open(&path)?;
            let (_, _, sample, _) = reader.read(VIDEO)?;
            let c = reader.decode(&sample.ok_or_else(|| fail("原视频没有画面"))?, img.area())?;
            c.save(&root.join("视频回读.png"))?;
            let pixel = c.pixels()[3210];
            let bottom = c.pixels()[170 * 320 + 10];
            if (pixel >> 16 & 255) < 150 || (bottom & 255) < 140 {
                return Err(io::Error::other(format!(
                    "MP4 方向或颜色异常 {pixel:x} {bottom:x} 步长={}",
                    reader.stride
                )));
            }
            let reader = Reader::open(&cut)?;
            if (reader.w, reader.h) != (256, 160) || reader.audio.is_none() {
                return Err(fail("裁剪后视频大小或音轨错误"));
            }
            let mut times = [0, 0];
            for (idx, stream) in [VIDEO, AUDIO].into_iter().enumerate() {
                loop {
                    let (_, at, sample, eos) = reader.read(stream)?;
                    if let Some(s) = sample {
                        times[idx] = at + unsafe { s.GetSampleDuration() }.unwrap_or_default()
                    }
                    if eos {
                        break;
                    }
                }
            }
            if times.iter().any(|t| (t - SECOND).abs() > SECOND / 8) {
                return Err(io::Error::other(format!("音画时长偏差 {times:?}")));
            }
        } else {
            let g = paint::Gif::read(&cut.to_string_lossy()).ok_or_else(|| fail("GIF 回读异常"))?;
            if g.frames() != 10 || g.delay() != 100 {
                return Err(fail("GIF 时长有误"));
            }
        }
    }
    Ok(())
}
