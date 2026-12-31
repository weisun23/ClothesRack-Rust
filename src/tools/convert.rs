//! 工具箱的本机转换。工作线程只接收本次用户明确提供的输入，不碰应用窗口、剪贴板和历史记录。
use super::*;
use regex::RegexBuilder;
mod extra;
pub(crate) use extra::decode_file;
mod formats;
pub(crate) use formats::sheet_preview;
mod graphics;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashSet},
    fmt::Write as _,
    sync::atomic::AtomicUsize,
};
use windows_sys::Win32::Security::Cryptography::*;

const LIMIT: usize = 4_000_000;
fn invalid(reason: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, reason.into())
}

/// 仅传回文字和可以跨线程移动的像素，绘制资源由窗口线程持有。
#[derive(Default)]
pub(super) struct Output {
    pub text: String,
    pub translation: Option<super::translate::PageData>,
    pub sheet: Option<Box<super::sheet::Sheet>>,
    pub image: Option<(i32, i32, Vec<u32>)>,
    pub color: Option<u32>,
    pub preview: Grid,
    pub workbook: Option<Vec<u8>>,
    pub exported: Option<PathBuf>,
}

fn repeat(s: &str, max: usize) -> io::Result<usize> {
    s.trim()
        .parse::<usize>()
        .ok()
        .filter(|n| (1..=max).contains(n))
        .ok_or_else(|| invalid(format!("请输入 1 到 {max} 之间的整数")))
}

pub(super) fn quality(s: &str) -> io::Result<u32> {
    s.trim().parse::<u32>().ok().filter(|v| (1..=100).contains(v)).ok_or_else(|| invalid("JPEG 质量应在 1～100 之间"))
}

/// 截图选区沿用图片调整流程，只在内存保留用户确认过的裁剪结果。
pub(super) fn picture(path: &str, png: Option<&[u8]>, m: usize, a: &str, b: &str) -> io::Result<Output> {
    let mut out = Output::default();
    let side = a
        .trim()
        .parse::<i32>()
        .ok()
        .filter(|x| (0..=16383).contains(x))
        .ok_or_else(|| invalid("长边应在 0～16383 之间"))?;
    quality(b)?;

    let limit = if side == 0 { 32768 } else { side };
    let (img, w, h) = if let Some(data) = png {
        let w = u32::from_be_bytes(data.get(16..20).ok_or_else(|| invalid("选区图片尺寸无效"))?.try_into().unwrap());
        let h = u32::from_be_bytes(data.get(20..24).ok_or_else(|| invalid("选区图片尺寸无效"))?.try_into().unwrap());
        if u64::from(w) * u64::from(h) > 24_000_000 {
            return Err(invalid("请缩小到 2400 万像素以内"));
        }
        (Canvas::memory(data, limit)?, w, h)
    } else {
        Canvas::load_size(path, limit, 24_000_000)?
    };
    let img = if m == 0 { img } else { img.rotate((m - 1) as u8)? };
    out.text = format!("{w} × {h} px    →    {} × {} px", img.w, img.h);
    out.image = Some((img.w, img.h, img.pixels().to_vec()));
    Ok(out)
}
pub(super) fn png_data(bytes: &[u8], m: usize) -> io::Result<Output> {
    if bytes.len() > 2_950_000 {
        return Err(invalid("选区超过 2.95 MB，请缩小后再试"));
    }
    let code = encode_bytes(bytes)?;
    Ok(Output { text: if m == 0 { format!("data:image/png;base64,{code}") } else { code }, ..Default::default() })
}

/// 只对明确选择的文件读盘，防止把用户粘贴的普通文本解读成路径。
pub(super) fn process(id: usize, m: usize, v: &str, a: &str, b: &str, stop: &AtomicUsize) -> io::Result<Output> {
    let mut out = Output::default();
    let s = v.trim();
    if v.len() > 1_000_000 || a.len() > 1_000_000 || b.len() > 65536 {
        return Err(invalid("单项文字不能超过 1 MB"));
    }
    if v.is_empty() && !matches!(id, 41 | 31 | 63 | 73) && !(id == 75 && m == 1) {
        return Err(invalid("请先填写输入内容"));
    }
    if v.contains('\0') || a.contains('\0') || b.contains('\0') {
        return Err(invalid("输入含空字符，请使用纯文本"));
    }
    out.text = match id {
        2 => return picture(v, None, m, a, b),
        3 => {
            let page = super::translate::read_image(Some(v.into()), None)?;
            out.text = page.source.clone();
            out.translation = Some(page);
            return Ok(out);
        }
        4 => {
            let img = Canvas::load(v, 2560).map_err(|_| invalid("无法解码图片，请检查图片格式和尺寸"))?;
            let text = paint::read_qr(img.qr_pixels()).join("\n\n");
            if text.trim().is_empty() {
                return Err(invalid("未发现二维码，请选择完整、清晰的图片"));
            }
            out.image = Some((img.w, img.h, img.pixels().to_vec()));
            text
        }
        12 => match m {
            0 => v.to_owned(),
            3 => json_layout(v, 0)?,
            _ => tidy_note(v, if m == 4 { 3 } else { m as u32 }).map_err(invalid)?.replace("\r\n", "\n"),
        },
        13 if m != 0 => {
            let mut known = HashSet::new();
            let mut repeated = HashSet::new();
            v.lines()
                .filter(|line| {
                    let key = match m {
                        1 => line.to_lowercase(),
                        2 => line.trim().to_owned(),
                        _ => line.to_string(),
                    };
                    if m == 3 {
                        !known.insert(key) && repeated.insert(*line)
                    } else {
                        known.insert(key)
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
        14 if m == 1 => {
            let mut blank = false;
            v.lines()
                .filter(|l| {
                    let was = blank;
                    blank = l.trim().is_empty();
                    !blank || !was
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
        15 if m != 0 => v
            .lines()
            .map(|line| match m {
                1 => line.trim_start().to_owned(),
                2 => line.trim_end().to_owned(),
                _ => line.split_whitespace().collect::<Vec<_>>().join(" "),
            })
            .collect::<Vec<_>>()
            .join("\n"),
        16 if m == 2 => v.split_inclusive(char::is_whitespace).map(capitalize).collect::<String>(),
        13..=16 => tidy_note(
            v,
            match id {
                13 => 2,
                14 => 1,
                15 => 3,
                _ => 4 + m as u32,
            },
        )
        .map_err(invalid)?
        .replace("\r\n", "\n"),
        17 => {
            let count = |ok: fn(char) -> bool| v.chars().filter(|&c| ok(c)).count();
            let words = v.split(|c: char| !c.is_ascii_alphabetic()).filter(|w| !w.is_empty()).count();
            let chars = v.chars().count();
            let nonblank = count(|c| !c.is_whitespace());
            let han = count(|c| matches!(c,'\u{3400}'..='\u{9fff}'|'\u{20000}'..='\u{323af}'));
            let digits = count(|c| c.is_ascii_digit());
            let lines = v.split('\n').count();
            let filled = v.lines().filter(|l| !l.trim().is_empty()).count();
            format!(
                "总字符数    {chars}\n不含空白    {nonblank}\n汉字        {han}\n英文单词    {words}\n数字        {digits}\n行数        {lines}\n非空行      {filled}\nUTF-8       {} B\nUTF-16      {} B",
                v.len(), v.encode_utf16().count()*2
            )
        }
        18 => json_layout(v, m)?,
        19 => table(v, m, &mut out.preview)?,
        20 => {
            let mut lines: Vec<_> = v.lines().collect();
            if m < 2 {
                lines.sort()
            } else {
                if lines.iter().any(|l| !l.trim().parse::<f64>().is_ok_and(f64::is_finite)) {
                    return Err(invalid("数值排序需要每行一个有限数值"));
                }
                lines.sort_by(|a, b| a.trim().parse::<f64>().unwrap().total_cmp(&b.trim().parse().unwrap()))
            }
            if m % 2 == 1 {
                lines.reverse()
            }
            lines.join("\n")
        }
        21 => match m {
            2 => url(v, false)?.replace("%20", "+"),
            3 => url(&v.replace('+', " "), true)?,
            _ => url(v, m == 1)?,
        },
        22 => match m {
            2 => base64(v, false)?.trim_end_matches('=').replace('+', "-").replace('/', "_"),
            3 => {
                let mut val = s.replace('-', "+").replace('_', "/");
                while !val.len().is_multiple_of(4) {
                    val.push('=')
                }
                base64(&val, true)?
            }
            _ => base64(v, m == 1)?,
        },
        24 => timestamp(s, m)?,
        25 => {
            let n = color(s)?;
            out.color = Some(n);
            (0..4).map(|k| editor::color_value(n, k)).collect::<Vec<_>>().join("\n")
        }
        26 | 29 => units(s, id == 29)?,
        27 | 59 => {
            let mut result = String::new();
            for _ in 0..repeat(s, 1000)? {
                let line = if id == 27 {
                    let id = uuid()?;
                    match m {
                        1 => id.to_ascii_uppercase(),
                        2 => id.replace('-', ""),
                        _ => id,
                    }
                } else {
                    let alphabet = match m {
                        1 => "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789!?*#%_-.+",
                        2 => "0123456789",
                        3 => "ABCDEFGHJKMNPQRSTUVWXYZabcdefghjkmnpqrstuvwxyz23456789",
                        _ => "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789",
                    };
                    let mut line = String::new();
                    for _ in 0..repeat(a, 256)? {
                        line.push(alphabet.as_bytes()[random_index(alphabet.len())?] as char)
                    }
                    line
                };
                if !result.is_empty() {
                    result.push('\n')
                }
                result.push_str(&line);
            }
            result
        }
        28 => {
            let value = s.to_ascii_lowercase();
            let (sign, val) = if let Some(v) = value.strip_prefix('-') { ("-", v) } else { ("", value.as_str()) };
            let (prefix, n) =
                [("0x", 16), ("0b", 2), ("0o", 8)].into_iter().find(|p| val.starts_with(p.0)).unwrap_or(("", 10));
            let base = if m == 0 { n } else { [0, 2, 8, 10, 16][m] };
            let val = if base == n { val.strip_prefix(prefix).unwrap_or(val) } else { val };
            let num =
                u128::from_str_radix(val, base).map_err(|_| invalid("请输入所选进制内的整数，绝对值最多 128 位"))?;
            format!("{sign}{num}\n{sign}0x{num:X}\n{sign}0o{num:o}\n{sign}0b{num:b}")
        }
        30 => {
            let h = files::checksum(v, stop)?;
            if a.trim().is_empty() {
                h
            } else {
                let expected = a.trim();
                if expected.len() != 64 || !expected.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(invalid("SHA-256 应为 64 个十六进制字符"));
                }
                format!("{h}\n\n{}", if h.eq_ignore_ascii_case(expected) { "校验一致" } else { "校验不一致" })
            }
        }
        31 => update::digest(if m == 1 { v.trim_end_matches(['\r', '\n']) } else { v }.as_bytes())?,
        36 => json_path(s, a.trim())?,
        37 | 60 => {
            let root: Value = serde_json::from_str(s).map_err(|e| json_error(&e, s))?;
            let name = a.trim();
            if !name.starts_with(|c: char| c == '_' || c.is_ascii_alphabetic())
                || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                return Err(invalid("请输入由英文字母、数字、下划线组成的类型名，首位不能是数字"));
            }
            if id == 60 {
                return java_bean(&root, name, m).map(|text| Output { text, ..Default::default() });
            }
            let mut budget = LIMIT;
            format!("export type {name} = {};", ts_type(&root, 0, &mut budget)?)
        }
        38 => {
            if v.len() > 64 * 1024 {
                return Err(invalid("SQL 最多支持 64 KiB"));
            }
            let o = sqlformat::FormatOptions {
                uppercase: match m {
                    1 => Some(true),
                    2 => Some(false),
                    _ => None,
                },
                ..Default::default()
            };
            sqlformat::format(s, &sqlformat::QueryParams::None, &o)
        }
        39 => xml(s, m == 1)?,
        40 | 42 => matching(id, v, a, b, m, stop)?,
        41 => difference(v, a, m)?,
        43 => v.lines().map(|line| naming(line, m)).collect::<Vec<_>>().join("\n"),
        44 => unicode_text(v, m)?,
        45 if m == 0 => v.as_bytes().iter().map(|n| format!("{n:02X}")).collect::<Vec<_>>().join(" "),
        45 => {
            let hex: String = v.chars().filter(|c| !c.is_whitespace()).collect();
            if !hex.len().is_multiple_of(2) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(invalid("每个字节需要两位十六进制数字"));
            }
            let bytes =
                (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or_default()).collect();
            String::from_utf8(bytes).map_err(|_| invalid("字节序列不是 UTF-8 文本"))?
        }
        46 if m == 0 => serde_json::to_string(v)?,
        46 => serde_json::from_str::<String>(s).map_err(|e| {
            invalid(format!("请输入带双引号的 JSON 字符串，第 {} 行第 {} 列有误", e.line(), e.column()))
        })?,
        47 => parse_url(s)?,
        48 => calendar(s, a.trim(), m)?,
        49 if m == 0 => {
            let start = repeat(a, 1_000_000)?;
            v.lines().enumerate().map(|(i, line)| format!("{}. {line}", start + i)).collect::<Vec<_>>().join("\n")
        }
        49 => regex::Regex::new(r"(?m)^[ \t]*[0-9]+[.):、．][ \t]*").unwrap().replace_all(v, "").into_owned(),
        50 => frequency(v, m)?,
        51 => {
            let mail = regex::Regex::new(r"(?i)([a-z0-9])[a-z0-9._%+\-]*(@[a-z0-9.\-]+\.[a-z]+)").unwrap();
            let mobile = regex::Regex::new(r"(?-u:\b)(1[3-9][0-9])[0-9]{4}([0-9]{4})(?-u:\b)").unwrap();
            let card = regex::Regex::new(r"(?-u:\b)([0-9]{4})[0-9]{10}([0-9]{3}[0-9xX])(?-u:\b)").unwrap();
            let first = mail.replace_all(v, "$1***$2");
            let second = mobile.replace_all(&first, "$1****$2");
            card.replace_all(&second, "$1**********$2").into_owned()
        }
        52 => {
            let mut list: Vec<_> = v.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
            if list.is_empty() {
                return Err(invalid("请每行输入一项"));
            }
            let count = if m == 0 { repeat(a, list.len())? } else { list.len() };
            for i in 0..count {
                let j = i + random_index(list.len() - i)?;
                list.swap(i, j)
            }
            list[..count].join("\n")
        }
        53 => {
            let code = qrcode::QrCode::with_error_correction_level(
                v.as_bytes(),
                if m == 0 { qrcode::EcLevel::M } else { qrcode::EcLevel::H },
            )
            .map_err(|_| invalid("二维码容量不足，请缩短文字或降低容错"))?;
            let n = code.width();
            let k = 1024 / (n + 8);
            let w = (n + 8) * k;
            let mut pixels = vec![WHITE; w * w];
            for y in 0..n {
                for x in 0..n {
                    if code[(x, y)] == qrcode::Color::Dark {
                        for row in 0..k {
                            let start = ((4 + y) * k + row) * w + (x + 4) * k;
                            pixels[start..start + k].fill(0xff0c1726)
                        }
                    }
                }
            }
            out.image = Some((w as i32, w as i32, pixels));
            format!("{w} × {w} px")
        }
        105..=107 => return graphics::convert_image(id, m, v, a, stop),
        91..=104 | 115..=118 => extra::run(id, m, v, a, b, stop)?,
        61 => launcher::calculate(s)?,
        129 => transcribe(v, stop)?,
        62..=77 | 89 => formats::run(id, m, v, a, b, &mut out, stop)?,
        54 => aspect(s, a, m)?,
        57 => money(s, m)?,
        58 if m == 0 => quick_xml::escape::escape(v).into_owned(),
        58 => quick_xml::escape::unescape(v)
            .map_err(|_| invalid("实体格式有误，支持 amp、lt、gt、quot、apos 与数字实体"))?
            .into_owned(),
        _ => return Err(invalid("未知工具")),
    };
    if out.text.contains('\0') || out.text.len() > LIMIT {
        return Err(invalid("结果超过 4 MB 或含空字符，请缩小范围"));
    }
    Ok(out)
}

/// 系统识别器在独立进程中只读本机 WAV。一旦取消就终止本次子进程，不接触默认麦克风。
fn transcribe(path: &str, stop: &AtomicUsize) -> io::Result<String> {
    use std::{
        io::Read,
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };
    let file = Path::new(path);
    let meta = files::local_entry(file)?;
    if !meta.is_file()
        || file.extension().is_none_or(|v| !v.eq_ignore_ascii_case("wav"))
        || meta.len() > 128 * 1024 * 1024
    {
        return Err(invalid("请选择本地 WAV 录音，最大 128 MiB"));
    }
    let mut header = [0u8; 12];
    fs::File::open(file)?.read_exact(&mut header)?;
    if &header[..4] != b"RIFF" || &header[8..] != b"WAVE" {
        return Err(invalid("文件不是标准 WAV 录音"));
    }
    if stop.load(Ordering::Relaxed) != 0 {
        return Err(invalid("转写已取消"));
    }
    let system = std::env::var_os("SystemRoot").ok_or_else(|| invalid("无法定位 Windows 系统目录"))?;
    let mut child = Command::new(PathBuf::from(system).join("System32/WindowsPowerShell/v1.0/powershell.exe"))
        .args(["-NoProfile", "-NonInteractive", "-Command", include_str!("../../tools/transcribe.ps1")])
        .env("CLOTHESRACK_WAVE", file)
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let stdout = child.stdout.take().unwrap();
    let pipe = std::thread::spawn(move || {
        let mut out = String::new();
        stdout.take(1_000_001).read_to_string(&mut out).map(|_| out)
    });
    let begin = Instant::now();
    let status = loop {
        if stop.load(Ordering::Relaxed) != 0 || begin.elapsed() > Duration::from_secs(600) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = pipe.join();
            return Err(invalid("转写已取消或超时"));
        }
        if let Some(code) = child.try_wait()? {
            break code;
        }
        std::thread::sleep(Duration::from_millis(60))
    };
    let text = pipe.join().map_err(|_| invalid("读取转写进程失败"))??;
    if status.code() == Some(3) {
        return Err(invalid("请先在 Windows 中安装桌面语音识别语言包"));
    }
    if !status.success() {
        return Err(invalid("本机听写不可用，请检查语言包并使用 PCM WAV 文件"));
    }
    if text.len() > 1_000_000 {
        return Err(invalid("转写结果超过限制，请分段处理"));
    }
    if text.trim().is_empty() {
        return Err(invalid("未听清录音，请核对音量和系统识别语言"));
    }
    Ok(text.trim().to_owned())
}
fn uuid() -> io::Result<String> {
    let mut g = unsafe { zeroed() };
    if unsafe { windows_sys::Win32::System::Com::CoCreateGuid(&mut g) } != 0 {
        return Err(io::Error::other("无法生成 UUID"));
    }
    let [a, b, c, d, e, f, h, k] = g.data4;
    Ok(format!(
        "{:08x}-{:04x}-{:04x}-{a:02x}{b:02x}-{c:02x}{d:02x}{e:02x}{f:02x}{h:02x}{k:02x}",
        g.data1, g.data2, g.data3
    ))
}

pub(crate) fn encode_bytes(bytes: &[u8]) -> io::Result<String> {
    let mut len = 0;
    let call = |p, n| unsafe {
        CryptBinaryToStringW(bytes.as_ptr(), bytes.len() as u32, CRYPT_STRING_BASE64 | CRYPT_STRING_NOCRLF, p, n)
    };
    if call(null_mut(), &mut len) != 0 {
        let mut buf = vec![0u16; len as usize];
        if call(buf.as_mut_ptr(), &mut len) != 0 {
            return Ok(String::from_utf16_lossy(&buf[..len as usize]));
        }
    }
    Err(invalid("无法进行 Base64 编码"))
}
pub(crate) fn decode_bytes(s: &str) -> io::Result<Vec<u8>> {
    let mut len = 0;
    unsafe {
        let src = wide(s);
        let call = |p, n| {
            CryptStringToBinaryW(
                src.as_ptr(),
                (src.len() - 1) as u32,
                CRYPT_STRING_BASE64 | CRYPT_STRING_STRICT,
                p,
                n,
                null_mut(),
                null_mut(),
            )
        };
        if call(null_mut(), &mut len) != 0 {
            let mut buf = vec![0u8; len as usize];
            if call(buf.as_mut_ptr(), &mut len) != 0 {
                buf.truncate(len as usize);
                return Ok(buf);
            }
        }
    }
    Err(io::Error::other("请检查 Base64 格式"))
}
fn base64(s: &str, inverse: bool) -> io::Result<String> {
    if inverse {
        String::from_utf8(decode_bytes(s)?).map_err(|_| io::Error::other("解码结果不是 UTF-8 文本"))
    } else {
        encode_bytes(s.as_bytes())
    }
}

fn url(s: &str, inverse: bool) -> io::Result<String> {
    let mut out = Vec::new();
    let mut bytes = s.bytes();
    while let Some(b) = bytes.next() {
        if inverse && b == b'%' {
            let mut next = || {
                bytes
                    .next()
                    .and_then(|v| char::from(v).to_digit(16))
                    .ok_or_else(|| io::Error::other("无效的百分号编码"))
            };
            out.push((next()? * 16 + next()?) as u8)
        } else if inverse || b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b)
        } else {
            out.extend(format!("%{b:02X}").as_bytes())
        }
    }
    String::from_utf8(out).map_err(|_| io::Error::other("字段不是 UTF-8 文本"))
}

/// 使用系统随机源和拒绝采样，避免选项总数不能整除随机区间时出现偏差。
fn random_index(n: usize) -> io::Result<usize> {
    let cap = u32::MAX - (u32::MAX % n as u32);
    loop {
        let mut buf = [0u8; 4];
        if unsafe { BCryptGenRandom(null_mut(), buf.as_mut_ptr(), 4, BCRYPT_USE_SYSTEM_PREFERRED_RNG) } != 0 {
            return Err(invalid("系统随机源不可用"));
        }
        let value = u32::from_le_bytes(buf);
        if value < cap {
            return Ok(value as usize % n);
        }
    }
}

fn capitalize(v: &str) -> String {
    let mut it = v.chars();
    match it.next() {
        Some(first) => first.to_uppercase().collect::<String>() + &it.as_str().to_lowercase(),
        None => String::new(),
    }
}

fn naming(line: &str, m: usize) -> String {
    let chars: Vec<_> = line.chars().collect();
    let mut split = String::with_capacity(line.len());
    for (i, c) in chars.iter().enumerate() {
        let prev = i.checked_sub(1).and_then(|j| chars.get(j));
        if !c.is_alphanumeric() {
            split.push(' ');
            continue;
        }
        if c.is_uppercase()
            && prev.is_some_and(|p| {
                p.is_lowercase()
                    || p.is_ascii_digit()
                    || p.is_uppercase() && chars.get(i + 1).is_some_and(|n| n.is_lowercase())
            })
        {
            split.push(' ')
        }
        split.extend(c.to_lowercase())
    }
    let words: Vec<_> = split.split_whitespace().collect();
    match m {
        2 => words.join("_"),
        3 => words.join("-"),
        4 => words.join("_").to_uppercase(),
        _ => words
            .into_iter()
            .enumerate()
            .map(|(i, w)| if m == 0 && i == 0 { w.to_string() } else { capitalize(w) })
            .collect(),
    }
}

fn json_error(e: &serde_json::Error, input: &str) -> io::Error {
    // serde_json 按 UTF-8 字节报告列号，界面按用户看到的 Unicode 字符显示。
    let line = input.split('\n').nth(e.line().saturating_sub(1)).unwrap_or("");
    let col = line.char_indices().take_while(|(i, _)| *i < e.column().saturating_sub(1)).count() + 1;
    let reason = e.to_string();
    let detail = reason.split(" at line ").next().unwrap_or("");
    let msg = match detail {
        "expected value" => "缺少有效的值",
        "key must be a string" => "字段名需要双引号",
        "expected `:`" => "字段名后缺少冒号",
        "trailing comma" => "末尾有多余的逗号",
        "trailing characters" => "根节点之后还有其他内容",
        _ if e.is_eof() => "内容不完整，请检查括号和引号",
        _ => detail,
    };
    invalid(format!("第 {} 行，第 {col} 列 · {msg}", e.line()))
}

/// 格式化与压缩只修改字符串之外的空白，避免中转 Value 改写字段和大整数。
fn json_layout(v: &str, m: usize) -> io::Result<String> {
    serde_json::from_str::<serde::de::IgnoredAny>(v).map_err(|e| json_error(&e, v))?;
    match m {
        0 | 3 => {
            let mut value = tidy_note(v, 6).map_err(invalid)?.replace("\r\n", "\n");
            if m == 3 {
                let mut out = String::new();
                for line in value.lines() {
                    if !out.is_empty() {
                        out.push('\n')
                    }
                    out.push_str(&line[..line.len() - line.trim_start().len()]);
                    out.push_str(line);
                    if out.len() > LIMIT {
                        return Err(invalid("缩进后超过 4 MB，请改用两格缩进或压缩"));
                    }
                }
                value = out;
            }
            Ok(value)
        }
        1 => {
            let (mut quote, mut slash) = (false, false);
            Ok(v.chars()
                .filter(|c| {
                    if !quote && c.is_ascii_whitespace() {
                        return false;
                    }
                    if slash {
                        slash = false
                    } else if *c == '\\' {
                        slash = true
                    } else if *c == '"' {
                        quote = !quote
                    }
                    true
                })
                .collect())
        }
        _ => Ok(format!("JSON 格式有效\n\n行数      {}\n字节数    {}", v.lines().count(), v.len())),
    }
}

/// 沿路径对原始片段逐层取值，避免以浮点数重写大整数，数组通配符按原序输出。
fn json_path(input: &str, query: &str) -> io::Result<String> {
    use serde_json::value::RawValue;
    let root: &RawValue = serde_json::from_str(input).map_err(|e| json_error(&e, input))?;
    let mut parts = Vec::new();
    let pointer = query.starts_with('/');
    if pointer {
        for part in query[1..].split('/') {
            parts.push((part.replace("~1", "/").replace("~0", "~"), false));
        }
    } else {
        let mut s = query.strip_prefix('$').ok_or_else(|| invalid("请输入 $.字段[索引] 或 /字段/索引，根节点为 $"))?;
        while !s.is_empty() {
            if let Some(next) = s.strip_prefix('.') {
                let k = next.find(['.', '[']).unwrap_or(next.len());
                if k == 0 {
                    return Err(invalid("点号之后需要字段名"));
                }
                parts.push((next[..k].to_owned(), false));
                s = &next[k..]
            } else if let Some(next) = s.strip_prefix('[') {
                let (index, rest) = next.split_once(']').ok_or_else(|| invalid("数组下标缺少 ]"))?;
                parts.push((index.into(), true));
                s = rest
            } else {
                return Err(invalid("路径支持 .字段、[下标]、[*] 和 JSON Pointer"));
            }
        }
    }
    if parts.len() > 128 {
        return Err(invalid("路径不能超过 128 层"));
    }
    let mut values = vec![root];
    let mut many = false;
    for (part, array) in parts {
        let mut next = Vec::new();
        for val in values {
            let raw = val.get();
            if array || pointer && raw.starts_with('[') {
                let list: Vec<&RawValue> = serde_json::from_str(raw).map_err(|_| invalid("该节点不是数组"))?;
                if part == "*" && !pointer {
                    many = true;
                    next.extend(list)
                } else {
                    if part.is_empty()
                        || !part.bytes().all(|c| c.is_ascii_digit())
                        || part.starts_with('0') && part.len() > 1
                    {
                        return Err(invalid("下标应为非负整数或 *"));
                    }
                    let i = part.parse::<usize>().map_err(|_| invalid("下标超出范围"))?;
                    next.push(*list.get(i).ok_or_else(|| invalid("数组下标越界"))?);
                }
            } else {
                let fields: JsonRow<'_> =
                    serde_json::from_str(raw).map_err(|_| invalid("该节点不是对象，或字段重复、过多"))?;
                let (_, value) =
                    fields.0.into_iter().find(|p| p.0 == part).ok_or_else(|| invalid("路径中的字段不存在"))?;
                next.push(value)
            }
        }
        if next.len() > 50000 {
            return Err(invalid("一次最多提取 5 万项"));
        }
        values = next;
    }
    if many {
        json_layout(&serde_json::to_string(&values)?, 0)
    } else {
        json_layout(values[0].get(), 0)
    }
}

/// 只生成源码，不编译或执行用户输入。根数组包装成 items，遇到异构记录时取所有字段的并集。
fn java_bean(value: &Value, root: &str, mode: usize) -> io::Result<String> {
    fn reserved(s: &str) -> bool {
        matches!(
            s,
            "abstract"
                | "assert"
                | "boolean"
                | "break"
                | "byte"
                | "case"
                | "catch"
                | "char"
                | "class"
                | "const"
                | "continue"
                | "default"
                | "do"
                | "double"
                | "else"
                | "enum"
                | "extends"
                | "final"
                | "finally"
                | "float"
                | "for"
                | "goto"
                | "if"
                | "implements"
                | "import"
                | "instanceof"
                | "int"
                | "interface"
                | "long"
                | "native"
                | "new"
                | "package"
                | "private"
                | "protected"
                | "public"
                | "return"
                | "short"
                | "static"
                | "strictfp"
                | "super"
                | "switch"
                | "synchronized"
                | "this"
                | "throw"
                | "throws"
                | "transient"
                | "try"
                | "void"
                | "volatile"
                | "while"
                | "true"
                | "false"
                | "null"
                | "_"
                | "record"
                | "sealed"
                | "var"
                | "yield"
                | "permits"
                | "java"
                | "com"
        )
    }
    fn identifier(key: &str, n: usize) -> String {
        let mut name = naming(key, 0);
        if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric()) {
            name = format!("field{n}")
        }
        if !name.starts_with(char::is_alphabetic) || reserved(&name) {
            name.insert(0, '_')
        }
        name
    }
    fn java_type(
        values: &[&Value],
        name: &str,
        mode: usize,
        budget: &mut usize,
        classes: &mut Vec<String>,
        known: &mut HashSet<String>,
        depth: usize,
    ) -> io::Result<String> {
        if depth > 24 {
            return Err(invalid("JSON 样本层级过深或字段过多"));
        }
        let present = values.iter().copied().filter(|v| !v.is_null()).collect::<Vec<_>>();
        let all = |check: fn(&Value) -> bool| !present.is_empty() && present.iter().copied().all(check);
        if all(Value::is_array) {
            let items = present.iter().flat_map(|v| v.as_array().unwrap()).collect::<Vec<_>>();
            let inner = java_type(&items, name, mode, budget, classes, known, depth + 1)?;
            return Ok(format!("java.util.List<{inner}>"));
        }
        if all(Value::is_object) {
            let mut class = name.to_owned();
            if depth > 0 {
                let mut suffix = 2;
                while !known.insert(class.clone()) {
                    class = format!("{name}{suffix}");
                    suffix += 1;
                }
            }
            let mut fields: BTreeMap<&str, Vec<&Value>> = BTreeMap::new();
            for obj in present {
                for (key, item) in obj.as_object().unwrap() {
                    fields.entry(key).or_default().push(item);
                }
            }
            if fields.len() > *budget {
                return Err(invalid("单次最多生成 1000 个字段"));
            }
            *budget -= fields.len();
            let mut used = HashSet::new();
            let mut body = String::new();
            let mut methods = String::new();
            let indent = if depth == 0 { "    " } else { "        " };
            for (n, (key, items)) in fields.into_iter().enumerate() {
                if key.len() > 256 {
                    return Err(invalid("字段名超过 256 字节，请简化样本"));
                }
                let base = identifier(key, n + 1);
                let mut field = base.clone();
                let mut j = 2;
                while !used.insert(field.clone()) {
                    field = format!("{base}{j}");
                    j += 1
                }
                let upper = field.chars().next().unwrap().to_uppercase().collect::<String>()
                    + &field[field.chars().next().unwrap().len_utf8()..];
                let ty = java_type(&items, &format!("{upper}Data"), mode, budget, classes, known, depth + 1)?;
                if mode == 1 {
                    let _ = writeln!(
                        body,
                        "{indent}@com.fasterxml.jackson.annotation.JsonProperty({})",
                        serde_json::to_string(key)?
                    );
                }
                let _ = writeln!(body, "{indent}private {ty} {field};");
                let _ = writeln!(methods, "\n{indent}public {ty} get{upper}() {{ return this.{field}; }}");
                let _ = writeln!(methods, "{indent}public void set{upper}({ty} {field}) {{ this.{field} = {field}; }}");
            }
            if depth == 0 {
                return Ok(format!("public class {class} {{\n{body}{methods}{}\n}}", classes.join("")));
            }
            classes.push(format!("\n    public static class {class} {{\n{body}{methods}    }}\n"));
            return Ok(class);
        }
        Ok(if all(Value::is_boolean) {
            "java.lang.Boolean"
        } else if all(Value::is_string) {
            "java.lang.String"
        } else if all(Value::is_i64) {
            "java.lang.Long"
        } else if all(Value::is_number) {
            "java.math.BigDecimal"
        } else {
            "java.lang.Object"
        }
        .into())
    }
    if root.len() > 120 || reserved(root) {
        return Err(invalid("请输入合法的 Java 类名"));
    }
    let wrapper;
    let item = if value.is_array() {
        wrapper = serde_json::json!({"items":value});
        &wrapper
    } else {
        value
    };
    if !item.is_object() {
        return Err(invalid("请输入 JSON 对象或数组"));
    }
    let mut budget = 1000;
    java_type(&[item], root, mode, &mut budget, &mut vec![], &mut HashSet::from([root.to_string()]), 0)
}

fn ts_type(v: &Value, level: usize, budget: &mut usize) -> io::Result<String> {
    if level > 32 || *budget == 0 {
        return Err(invalid("结构过深或过大，请减小 JSON 样本"));
    }
    let result = match v {
        Value::Object(obj) => {
            let pad = "  ".repeat(level);
            let mut result = String::from("{\n");
            for (k, item) in obj {
                let part = ts_type(item, level + 1, budget)?;
                let _ = writeln!(result, "{pad}  {}: {part};", serde_json::to_string(k)?);
                if result.len() > LIMIT {
                    return Err(invalid("生成的类型过长"));
                }
            }
            format!("{result}{pad}}}")
        }
        Value::Array(items) => {
            let mut types = std::collections::BTreeSet::new();
            for item in items {
                types.insert(ts_type(item, level + 1, budget)?);
            }
            if types.is_empty() {
                "unknown[]".to_owned()
            } else {
                format!("Array<{}>", types.into_iter().collect::<Vec<_>>().join(" | "))
            }
        }
        Value::String(_) => "string".into(),
        Value::Number(_) => "number".into(),
        Value::Bool(_) => "boolean".into(),
        Value::Null => "null".into(),
    };
    *budget = budget.saturating_sub(result.len());
    Ok(result)
}

/// 只在解析时截取少量预览单元格。实际复制、保存结果不受预览行列限制。
#[derive(Default)]
pub(super) struct Grid {
    pub rows: usize,
    pub columns: usize,
    pub sample: Vec<Vec<String>>,
}
impl Grid {
    fn add<'a>(&mut self, row: impl Iterator<Item = &'a str>) {
        self.rows += 1;
        if self.sample.len() < 6 {
            let values =
                row.take(6).map(|v| v.chars().take(90).collect::<String>().replace(['\r', '\n'], " ")).collect();
            self.sample.push(values)
        }
    }
}

/// 只对表格记录按原始键顺序反序列化。使用 RawValue 保留超长整数，重复的列名显式报错。
struct JsonRow<'a>(Vec<(String, &'a serde_json::value::RawValue)>);
impl<'de> serde::Deserialize<'de> for JsonRow<'de> {
    fn deserialize<D: serde::Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        struct RowReader;
        impl<'de> serde::de::Visitor<'de> for RowReader {
            type Value = JsonRow<'de>;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("JSON 对象")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut fields = Vec::new();
                let mut seen = HashSet::new();
                while let Some((k, val)) = map.next_entry::<String, &'de serde_json::value::RawValue>()? {
                    if k.trim().is_empty() || !seen.insert(k.clone()) {
                        return Err(serde::de::Error::custom("字段为空或重复"));
                    }
                    fields.push((k, val));
                    if fields.len() > 2048 {
                        return Err(serde::de::Error::custom("字段数超过 2048"));
                    }
                }
                Ok(JsonRow(fields))
            }
        }
        de.deserialize_map(RowReader)
    }
}

/// 表格软件可能把公式前缀作为可执行单元格，只有导向表格的结果才加保护字符。
fn table(v: &str, m: usize, preview: &mut Grid) -> io::Result<String> {
    if v.is_empty() {
        return Err(invalid("表格内容为空"));
    }
    let safe = |s: &str| if s.trim_start().starts_with(['=', '+', '-', '@']) { format!("'{s}") } else { s.to_owned() };
    let mut w = csv::WriterBuilder::new().from_writer(Vec::new());
    if m == 2 {
        let rows: Vec<JsonRow<'_>> =
            serde_json::from_str(v).map_err(|_| invalid("请输入由对象组成的 JSON 数组，字段名不能为空或重复"))?;
        let mut index = HashMap::new();
        let mut columns = Vec::new();
        for (k, _) in rows.iter().flat_map(|row| &row.0) {
            if !index.contains_key(k) {
                index.insert(k, columns.len());
                columns.push(k.as_str());
            }
        }
        if columns.is_empty() || columns.len() > 2048 || columns.len() * rows.len() > 300_000 {
            return Err(invalid("需要非空表格，最多 2048 列、30 万个单元格"));
        }
        preview.columns = columns.len();
        preview.add(columns.iter().copied());
        w.write_record(columns.iter().map(|k| safe(k)))?;
        for row in &rows {
            let mut values = vec![String::new(); columns.len()];
            for (key, raw) in &row.0 {
                let raw = raw.get();
                values[index[key]] = if raw == "null" {
                    String::new()
                } else if raw.starts_with('"') {
                    safe(&serde_json::from_str::<String>(raw)?)
                } else {
                    raw.to_string()
                }
            }
            preview.add(values.iter().map(|v| v.as_str()));
            w.write_record(values)?;
        }
    } else {
        let input = v.trim_start_matches('\u{feff}');
        let delimiter = if m == 4 { b'\t' } else { b',' };
        let mut open = false;
        let mut start = true;
        let mut chars = input.bytes().peekable();
        while let Some(c) = chars.next() {
            if c == b'"' {
                if open && chars.peek() == Some(&b'"') {
                    chars.next();
                    continue;
                }
                if !open && !start {
                    return Err(invalid("双引号必须从单元格首位开始"));
                }
                open = !open;
                if !open && chars.peek().is_some_and(|&c| c != delimiter && c != b'\r' && c != b'\n') {
                    return Err(invalid("引号结束后应为分隔符或换行"));
                }
            }
            start = !open && (c == delimiter || c == b'\n' || c == b'\r');
        }
        if open {
            return Err(invalid("CSV 引号没有闭合"));
        }
        let mut reader =
            csv::ReaderBuilder::new().has_headers(false).delimiter(delimiter).from_reader(input.as_bytes());
        let mut keys = csv::StringRecord::new();
        let mut out = String::new();
        let mut json = String::new();
        let mut cells = 0;
        for (i, row) in reader.records().enumerate() {
            let row = row.map_err(|_| invalid(format!("第 {} 条记录列数与首行不一致", i + 1)))?;
            cells += row.len();
            preview.columns = row.len();
            preview.add(row.iter());
            if row.len() > 2048 || cells > 300_000 {
                return Err(invalid("最多支持 2048 列、30 万个单元格"));
            }
            match m {
                1 if i == 0 => {
                    let mut seen = HashSet::new();
                    if row.iter().any(|k| k.trim().is_empty() || !seen.insert(k)) {
                        return Err(invalid("表头必须非空且不能重名"));
                    }
                    keys = row;
                }
                1 => {
                    if (keys.as_slice().len() + keys.len() * 8).saturating_mul(i) > LIMIT {
                        return Err(invalid("JSON 重复表头后超过限制，请减少行数"));
                    }
                    json.push_str(if i == 1 { "[\n  {\n" } else { ",\n  {\n" });
                    for (j, (key, value)) in keys.iter().zip(row.iter()).enumerate() {
                        if j != 0 {
                            json.push_str(",\n")
                        }
                        let _ = write!(json, "    {}: {}", serde_json::to_string(key)?, serde_json::to_string(value)?);
                    }
                    json.push_str("\n  }");
                    if json.len() > LIMIT {
                        return Err(invalid("JSON 输出过长，请减少行数"));
                    }
                }
                3 => {
                    let _ = writeln!(
                        out,
                        "| {} |",
                        row.iter()
                            .map(|c| c.replace('|', "\\|").replace("\r\n", "\n").replace(['\r', '\n'], "<br>"))
                            .collect::<Vec<_>>()
                            .join(" | ")
                    );
                    if i == 0 {
                        let _ = writeln!(out, "|{}", " --- |".repeat(row.len()));
                    }
                }
                4 => w.write_record(row.iter().map(safe))?,
                _ => {
                    if i > 0 {
                        out.push('\n')
                    }
                    out.push_str(
                        &row.iter()
                            .map(|c| safe(&c.replace("\r\n", " ").replace(['\t', '\r', '\n'], " ")))
                            .collect::<Vec<_>>()
                            .join("\t"),
                    )
                }
            }
            if out.len() > LIMIT {
                return Err(invalid("表格输出过长"));
            }
        }
        if m == 1 {
            return Ok(if json.is_empty() { "[]".into() } else { json + "\n]" });
        }
        if m != 4 {
            return Ok(out);
        }
    }
    let bytes = w.into_inner().map_err(|_| invalid("导出 CSV 失败"))?;
    String::from_utf8(bytes).map_err(|_| invalid("表格不是 UTF-8"))
}

fn xml(s: &str, check: bool) -> io::Result<String> {
    use quick_xml::{events::Event, Reader, Writer};
    let mut r = Reader::from_str(s);
    r.config_mut().check_comments = true;
    let mut out = Writer::new(Vec::new());
    let (mut depth, mut roots) = (0usize, 0);
    let mut previous_open = false;
    let mut mixed = vec![false];
    let mut explicit_space = false;
    // 元素与正文混排时，不能往段落内插入换行。遇到混合内容保留原始间隔。
    let mut children = vec![false];
    loop {
        let event = r.read_event().map_err(|_| invalid(format!("XML 结构错误，字节位置 {}", r.error_position())))?;
        if matches!(event, Event::Eof) {
            break;
        }
        let mut newline = true;
        match &event {
            Event::Start(t) | Event::Empty(t) => {
                if depth == 0 {
                    roots += 1
                }
                if roots > 1 || t.name().as_ref().is_empty() || depth > 128 {
                    return Err(invalid("XML 需要唯一的根元素，嵌套不超过 128 层"));
                }
                for attr in t.attributes() {
                    let a = attr.map_err(|_| invalid("XML 属性重复或格式错误"))?;
                    a.unescape_value().map_err(|_| invalid("XML 属性中的实体无效"))?;
                    if a.key.as_ref() == b"xml:space" && a.value.as_ref() == b"preserve" {
                        explicit_space = true
                    }
                }
                explicit_space |= mixed[depth];
                children[depth] = true;
                newline = !mixed[depth];
            }
            Event::End(_) => {
                if depth == 0 {
                    return Err(invalid("结束标签没有对应的开始标签"));
                }
                newline = !mixed[depth] && !previous_open;
                depth -= 1;
                mixed.pop();
                children.pop();
            }
            Event::Text(t) => {
                if t.iter().all(u8::is_ascii_whitespace) && !mixed[depth] {
                    if depth > 0
                        && previous_open
                        && s.as_bytes().get(r.buffer_position() as usize..).is_some_and(|v| v.starts_with(b"</"))
                    {
                        explicit_space = true;
                    }
                    continue;
                }
                explicit_space |= children[depth];
                if depth == 0 {
                    return Err(invalid("根元素外不能包含正文"));
                }
                mixed[depth] = true;
                newline = false
            }
            Event::GeneralRef(_) | Event::CData(_) => {
                explicit_space |= children[depth];
                if let Event::GeneralRef(name) = &event {
                    let key = std::str::from_utf8(name.as_ref()).map_err(|_| invalid("XML 实体名无效"))?;
                    quick_xml::escape::unescape(&format!("&{key};")).map_err(|_| invalid("XML 实体无效或未定义"))?;
                }
                if depth == 0 {
                    return Err(invalid("根元素外不能包含文本或实体"));
                }
                mixed[depth] = true;
                newline = false
            }
            Event::DocType(_) => return Err(invalid("不支持 DTD 或外部实体")),
            Event::Decl(_) if !out.get_ref().is_empty() => return Err(invalid("XML 声明只能位于开头")),
            _ => {}
        }
        if !check && !out.get_ref().is_empty() && newline {
            out.get_mut().push(b'\n');
            out.get_mut().extend(std::iter::repeat_n(b' ', depth * 2))
        }
        previous_open = matches!(event, Event::Start(_));
        if previous_open {
            depth += 1;
            children.push(false);
            mixed.push(false)
        }
        out.write_event(event)?;
        if out.get_ref().len() > LIMIT {
            return Err(invalid("XML 排版后超过 4 MB"));
        }
    }
    if roots != 1 || depth != 0 {
        return Err(invalid("XML 缺少根元素或结束标签"));
    }
    if check {
        return Ok("XML 标签与属性检查通过".to_owned());
    }
    if explicit_space {
        return Ok(s.to_owned());
    }
    String::from_utf8(out.into_inner()).map_err(|_| invalid("XML 文本编码无效"))
}

/// 按匹配逐段写入，限制编译空间和结果大小，避免短正则产生过长的替换结果。
fn matching(id: usize, v: &str, a: &str, b: &str, m: usize, stop: &AtomicUsize) -> io::Result<String> {
    if a.is_empty() || a.len() > 4096 {
        return Err(invalid("请输入 1 到 4096 字节的查找条件"));
    }
    let pattern = if id == 42 { regex::escape(a) } else { a.to_string() };
    let re = RegexBuilder::new(&pattern)
        .size_limit(3_000_000)
        .dfa_size_limit(2_000_000)
        .case_insensitive(matches!((id, m), (42, 2) | (40, 3)))
        .multi_line(true)
        .build()
        .map_err(|e| {
            invalid(e.to_string().lines().last().unwrap_or("正则表达式无效").trim_start_matches("error: ").to_string())
        })?;
    let mut result = String::new();
    let mut last = 0;
    let started = Instant::now();
    let mut n = 0;
    for cap in re.captures_iter(v) {
        n += 1;
        if stop.load(Ordering::Relaxed) == usize::MAX {
            return Err(invalid("已取消匹配"));
        }
        if n > 50000 || started.elapsed() > Duration::from_secs(4) {
            return Err(invalid("匹配过多或耗时过长，请缩小范围"));
        }
        let hit = cap.get(0).unwrap();
        if id == 42 || m == 2 {
            result.push_str(&v[last..hit.start()]);
            if id == 42 {
                result.push_str(b)
            } else {
                if b.len() > 4096 || b.matches('$').count().saturating_mul(hit.len()) > LIMIT {
                    return Err(invalid("单次替换结果过长"));
                }
                cap.expand(b, &mut result)
            }
            last = hit.end();
            if id == 42 && m == 1 {
                break;
            }
        } else if m == 1 {
            if n > 1 {
                result.push('\n')
            }
            result.push_str(hit.as_str())
        } else {
            let _ = writeln!(result, "#{n}    字节 {}–{}    {}", hit.start(), hit.end(), hit.as_str());
            for (i, part) in cap.iter().enumerate().skip(1) {
                if let Some(x) = part {
                    let _ = writeln!(result, "    分组 {i}  {}", x.as_str());
                }
                if result.len() > LIMIT {
                    return Err(invalid("匹配结果超过 4 MB"));
                }
            }
        }
        if result.len() > LIMIT {
            return Err(invalid("匹配结果超过 4 MB"));
        }
    }
    if id == 42 || m == 2 {
        result.push_str(&v[last..])
    }
    if n == 0 && id == 40 && m != 2 {
        return Err(invalid("未找到匹配内容"));
    }
    Ok(result)
}

fn difference(v: &str, other: &str, m: usize) -> io::Result<String> {
    use similar::{ChangeTag, TextDiff};
    if m == 1 && (v.len() + other.len() > 120000) {
        return Err(invalid("逐字对比两侧合计最多 120 KB，大文件请使用逐行对比"));
    }
    if v.lines().count() + other.lines().count() > 100000 {
        return Err(invalid("对比两侧合计最多 10 万行"));
    }
    let normalize = |v: &str| match m {
        2 => v.lines().map(|line| line.split_whitespace().collect::<String>()).collect::<Vec<_>>().join("\n"),
        3 => v.to_lowercase(),
        _ => v.to_owned(),
    };
    // 行尾有无换行只需在两侧不同时标注，避免相同末行被拆成新增和删除。
    let (left, right) = (normalize(v), normalize(other));
    if left == right {
        return Ok("两段内容一致".into());
    }
    let (lhs, rhs) = (v.lines().collect::<Vec<_>>(), other.lines().collect::<Vec<_>>());
    let mut setup = TextDiff::configure();
    setup.timeout(Duration::from_millis(650));
    let diff = if m == 1 { setup.diff_chars(&left, &right) } else { setup.diff_lines(&left, &right) };
    let mut text = String::new();
    let (mut minus, mut plus) = (0, 0);
    for line in diff.iter_all_changes() {
        let prefix = match line.tag() {
            ChangeTag::Delete => {
                minus += 1;
                "−"
            }
            ChangeTag::Insert => {
                plus += 1;
                "+"
            }
            _ => " ",
        };
        if m == 1 {
            if prefix == " " {
                text.push_str(line.value())
            } else {
                let _ = write!(text, "[{prefix}{}]", line.value());
            }
        } else {
            let col = |n: Option<usize>| n.map(|v| (v + 1).to_string()).unwrap_or_default();
            let value = line
                .old_index()
                .and_then(|i| lhs.get(i))
                .or_else(|| line.new_index().and_then(|i| rhs.get(i)))
                .copied()
                .unwrap_or(line.value());
            let _ = writeln!(
                text,
                "{prefix} {:>4} {:>4}   {}{}",
                col(line.old_index()),
                col(line.new_index()),
                value,
                if line.missing_newline() && v.ends_with('\n') != other.ends_with('\n') {
                    "  ↵ 缺少换行"
                } else {
                    ""
                }
            );
        }
        if text.len() > LIMIT {
            return Err(invalid("差异文本过长，请分段对比"));
        }
    }
    Ok(format!("+ 新增 {plus}    − 删除 {minus}\n\n{text}"))
}

fn unicode_text(v: &str, m: usize) -> io::Result<String> {
    match m {
        0 => {
            let mut out = String::new();
            for c in v.encode_utf16() {
                let _ = write!(out, "\\u{c:04X}");
                if out.len() > LIMIT {
                    return Err(invalid("Unicode 结果过长"));
                }
            }
            Ok(out)
        }
        1 => {
            let mut seq = Vec::new();
            let mut iter = v.encode_utf16().peekable();
            while let Some(c) = iter.next() {
                if c == 92 && iter.peek() == Some(&117) {
                    iter.next();
                    let mut unit = 0;
                    for _ in 0..4 {
                        let hex = iter
                            .next()
                            .and_then(|c| char::from_u32(c as u32))
                            .and_then(|c| c.to_digit(16))
                            .ok_or_else(|| invalid(r"转义需要 \u 加四位十六进制数"))?;
                        unit = unit * 16 + hex as u16;
                    }
                    seq.push(unit)
                } else {
                    seq.push(c)
                }
            }
            String::from_utf16(&seq).map_err(|_| invalid("UTF-16 代理对不完整"))
        }
        2 => Ok(v.chars().map(|c| format!("U+{:04X}", c as u32)).collect::<Vec<_>>().join(" ")),
        _ => v
            .split_whitespace()
            .map(|p| {
                u32::from_str_radix(p.trim_start_matches("U+").trim_start_matches("u+"), 16)
                    .ok()
                    .and_then(char::from_u32)
                    .ok_or_else(|| invalid("请输入空格分隔的 Unicode 码点"))
            })
            .collect(),
    }
}

fn parse_url(s: &str) -> io::Result<String> {
    let (scheme, tail) = s.split_once("://").ok_or_else(|| invalid("请输入含协议的完整网址"))?;
    if !scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        || !scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
        || s.contains(char::is_whitespace)
    {
        return Err(invalid("协议无效或网址含空白字符"));
    }
    let pos = tail.find(['/', '?', '#']).unwrap_or(tail.len());
    let authority = &tail[..pos];
    let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    if host.is_empty() {
        return Err(invalid("缺少主机名"));
    }
    let (name, port) = if host.ends_with(']') {
        (host, "")
    } else if let Some((host, p)) = host.rsplit_once(':') {
        if p.parse::<u16>().is_err() {
            return Err(invalid("端口必须在 0 到 65535 之间"));
        }
        (host, p)
    } else {
        (host, "")
    };
    if name.is_empty()
        || name.contains(['[', ']', ':'])
            && (!name.starts_with('[')
                || !name.ends_with(']')
                || name[1..name.len() - 1].parse::<std::net::Ipv6Addr>().is_err())
    {
        return Err(invalid("主机名无效"));
    }
    let (path, fragment) = tail[pos..].split_once('#').unwrap_or((&tail[pos..], ""));
    let (path, q) = path.split_once('?').unwrap_or((path, ""));
    let mut result = format!("协议    {scheme}\n主机    {name}\n端口    {port}\n路径    {path}\n片段    {fragment}");
    if !q.is_empty() {
        result.push_str("\n\n查询参数\n");
        for pair in q.split('&') {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            let decode = |v: &str| url(&v.replace('+', " "), true);
            let _ = writeln!(result, "{}    {}", decode(key)?, decode(value)?);
            if result.len() > LIMIT {
                return Err(invalid("参数过多"));
            }
        }
    }
    Ok(result)
}

fn frequency(v: &str, m: usize) -> io::Result<String> {
    let mut counts = BTreeMap::new();
    let text = if m == 2 { v.to_lowercase() } else { v.to_owned() };
    let mut total = 0usize;
    if m == 0 {
        for c in text.chars().filter(|c| !c.is_whitespace()) {
            *counts.entry(c.to_string()).or_insert(0usize) += 1;
            total += 1
        }
    } else {
        for w in text.split(|c: char| !c.is_alphanumeric() && c != '_').filter(|w| !w.is_empty()) {
            *counts.entry(w.to_string()).or_insert(0) += 1;
            total += 1
        }
    }
    if counts.len() > 80_000 {
        return Err(invalid("不同词条超过 8 万，请分段统计"));
    }
    let mut rows: Vec<_> = counts.into_iter().collect();
    rows.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    Ok(rows
        .into_iter()
        .map(|(s, n)| format!("{n:>6}   {:>6.2}%    {s}", 100. * n as f64 / total as f64))
        .collect::<Vec<_>>()
        .join("\n"))
}

/// 与截图取色器共用输出格式。HSL、HSV 的饱和度和亮度用百分数输入，色相按整圈归一化。
fn color(s: &str) -> io::Result<u32> {
    let text = s.trim().to_lowercase();
    if let Some(n) = desk::color_value(&text).or_else(|| desk::color_value(&format!("#{text}"))) {
        return Ok(n);
    }
    let Some((kind, args)) = text.split_once('(').filter(|(s, _)| matches!(*s, "hsl" | "hsv")) else {
        return Err(invalid("请输入 HEX、rgb、hsl 或 hsv 色值"));
    };
    let args = args.strip_suffix(')').ok_or_else(|| invalid("缺少颜色右括号"))?;
    let mut it = args.split(',').map(str::trim);
    let num = |v: &str| v.parse::<f64>().ok().filter(|n| n.is_finite()).ok_or_else(|| invalid("颜色分量需要有限数值"));
    let hue = num(it.next().unwrap_or_default().trim_end_matches('°'))?.rem_euclid(360.) / 60.;
    let mut percent = || -> io::Result<f64> {
        let raw = it.next().and_then(|s| s.strip_suffix('%')).ok_or_else(|| invalid("饱和度和亮度需要百分号"))?;
        let value = num(raw)? / 100.;
        if !(0.0..=1.).contains(&value) {
            return Err(invalid("颜色百分数超出 0～100"));
        }
        Ok(value)
    };
    let (s, t) = (percent()?, percent()?);
    if it.next().is_some() {
        return Err(invalid("只需三个颜色分量"));
    }
    let (c, m) = if kind == "hsl" {
        let c = (1. - (2. * t - 1.).abs()) * s;
        (c, t - c / 2.)
    } else {
        (t * s, t * (1. - s))
    };
    let x = c * (1. - (hue.rem_euclid(2.) - 1.).abs());
    let rgb = match hue as i32 {
        0 => [c, x, 0.],
        1 => [x, c, 0.],
        2 => [0., c, x],
        3 => [0., x, c],
        4 => [x, 0., c],
        _ => [c, 0., x],
    };
    Ok(rgb.iter().fold(0u32, |n, v| (n << 8) | ((v + m) * 255.).round().clamp(0., 255.) as u32))
}

fn units(s: &str, storage: bool) -> io::Result<String> {
    let p = s.find(|c: char| c.is_alphabetic() || c == '°').unwrap_or(s.len());
    let num = s[..p]
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|x| x.is_finite() && x.abs() <= 1e24)
        .ok_or_else(|| invalid("请输入数字和单位，如 100 cm"))?;
    let key = s[p..].trim().trim_start_matches('°').replace('²', "2").replace('³', "3").to_ascii_lowercase();
    let fmt = |n: f64| {
        if n.abs() >= 1e18 || n != 0. && n.abs() < 1e-9 {
            format!("{n:.8e}")
        } else {
            format!("{n:.10}").trim_end_matches('0').trim_end_matches('.').to_string()
        }
    };
    if !storage && matches!(key.as_str(), "c" | "f" | "k" | "摄氏度" | "华氏度") {
        let c = match key.as_str() {
            "f" | "华氏度" => (num - 32.) / 1.8,
            "k" => num - 273.15,
            _ => num,
        };
        if c < -273.1500001 {
            return Err(invalid("温度低于绝对零度"));
        }
        return Ok(format!("{c:.2} °C\n{:.2} °F\n{:.2} K", c * 1.8 + 32., c + 273.15));
    }
    let groups: &[&[(&str, f64)]] = &[
        &[
            ("mm", 0.001),
            ("cm", 0.01),
            ("m", 1.),
            ("km", 1000.),
            ("in", 0.0254),
            ("ft", 0.3048),
            ("yd", 0.9144),
            ("mi", 1609.344),
        ],
        &[
            ("mg", 0.000001),
            ("g", 0.001),
            ("kg", 1.),
            ("t", 1000.),
            ("lb", 0.45359237),
            ("oz", 0.028349523125),
            ("斤", 0.5),
        ],
        &[("mm2", 1e-6), ("cm2", 1e-4), ("m2", 1.), ("km2", 1e6), ("ha", 10000.), ("亩", 2000. / 3.)],
        &[("mL", 0.001), ("L", 1.), ("m3", 1000.), ("cm3", 0.001)],
        &[("ms", 0.001), ("s", 1.), ("min", 60.), ("h", 3600.), ("d", 86400.), ("周", 604800.)],
    ];
    let sizes: &[(&str, f64)] = &[
        ("B", 1.),
        ("KB", 1e3),
        ("MB", 1e6),
        ("GB", 1e9),
        ("TB", 1e12),
        ("KiB", 1024.),
        ("MiB", 1048576.),
        ("GiB", 1073741824.),
        ("TiB", 1099511627776.),
    ];
    let storage_group = [sizes];
    let groups = if storage { &storage_group[..] } else { groups };
    for g in groups {
        if let Some((_, factor)) = g.iter().find(|(k, _)| k.eq_ignore_ascii_case(&key)) {
            return Ok(g
                .iter()
                .map(|(name, scale)| format!("{} {name}", fmt(num * factor / scale)))
                .collect::<Vec<_>>()
                .join("\n"));
        }
    }
    Err(invalid(if storage {
        "请输入 B、KB、KiB、MB、MiB、GB、GiB、TB 或 TiB"
    } else {
        "请带上单位，如 100 cm、65 kg、25 °C、10 m²、1 L 或 60 min"
    }))
}

fn aspect(s: &str, a: &str, m: usize) -> io::Result<String> {
    let (w, h) = s.split_once(['x', 'X', '×', ':', '：', '/']).ok_or_else(|| invalid("请输入 1920 × 1080 或 16:9"))?;
    let (w, h) = (repeat(w, 1_000_000)? as u64, repeat(h, 1_000_000)? as u64);
    let (mut x, mut y) = (w, h);
    while y > 0 {
        (x, y) = (y, x % y)
    }
    let target = repeat(a, 1_000_000)? as u64;
    let (nw, nh) = if m == 0 { (target, (target * h + w / 2) / w) } else { ((target * w + h / 2) / h, target) };
    if nw == 0 || nh == 0 {
        return Err(invalid("目标尺寸太小"));
    }
    Ok(format!(
        "比例    {} : {}\n目标    {nw} × {nh} px\n缩放    {:.2}%",
        w / x,
        h / x,
        if m == 0 { nw as f64 / w as f64 } else { nh as f64 / h as f64 } * 100.
    ))
}

fn money(s: &str, m: usize) -> io::Result<String> {
    let neg = s.starts_with('-');
    let s = s.strip_prefix('-').unwrap_or(s);
    let (integer, frac) = s.split_once('.').unwrap_or((s, ""));
    if integer.is_empty()
        || !integer.bytes().chain(frac.bytes()).all(|b| b.is_ascii_digit())
        || integer.len() > 16
        || frac.len() > if m == 1 { 2 } else { 16 }
    {
        return Err(invalid("请输入最多 16 位整数，人民币大写最多两位小数"));
    }
    let integer = integer.trim_start_matches('0');
    let integer = if integer.is_empty() { "0" } else { integer };
    let sign = neg && (integer != "0" || frac.contains(|c| c != '0'));
    if m == 0 {
        let mut out = if sign { "-".to_owned() } else { String::new() };
        for (i, c) in integer.chars().enumerate() {
            if i != 0 && (integer.len() - i) % 3 == 0 {
                out.push(',')
            }
            out.push(c)
        }
        if !frac.is_empty() {
            out.push('.');
            out.push_str(frac)
        }
        return Ok(out);
    }
    let names = ['零', '壹', '贰', '叁', '肆', '伍', '陆', '柒', '捌', '玖'];
    let mut out = String::new();
    let mut zero = false;
    for (group, part) in integer.as_bytes().rchunks(4).enumerate().rev() {
        let mut nonzero = false;
        for (i, d) in part.iter().enumerate() {
            if *d == b'0' {
                zero = !out.is_empty();
                continue;
            }
            if zero {
                out.push('零');
                zero = false
            }
            out.push(names[(d - b'0') as usize]);
            out.push_str(["", "拾", "佰", "仟"][part.len() - i - 1]);
            nonzero = true;
        }
        if nonzero {
            out.push_str(["", "万", "亿", "万亿"][group])
        }
    }
    if out.is_empty() {
        out.push('零')
    }
    out.push('元');
    let mut cents = frac.bytes().map(|d| (d - b'0') as usize);
    let (j, f) = (cents.next().unwrap_or(0), cents.next().unwrap_or(0));
    if j == 0 && f == 0 {
        out.push('整')
    } else {
        if j > 0 {
            out.push(names[j]);
            out.push('角')
        } else if integer != "0" {
            out.push('零')
        }
        if f > 0 {
            out.push(names[f]);
            out.push('分')
        }
    }
    if sign {
        out.insert(0, '负')
    }
    Ok(out)
}

const EPOCH: i64 = 11644473600000;
use windows_sys::Win32::System::Time::{
    FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime, TzSpecificLocalTimeToSystemTime,
};

pub(crate) fn date_ms(s: &str, local: bool) -> io::Result<i64> {
    let re=regex::Regex::new(r"^([0-9]{4})[-/]([0-9]{1,2})[-/]([0-9]{1,2})(?:[ T]([0-9]{1,2}):([0-9]{1,2})(?::([0-9]{1,2})(?:\.([0-9]{1,3}))?)?)?(Z)?$").unwrap();
    let cap = re.captures(s).ok_or_else(|| invalid("请输入 yyyy-MM-dd 或 yyyy-MM-dd HH:mm:ss.SSS"))?;
    let part = |i: usize| cap.get(i).map_or(0, |s| s.as_str().parse::<u16>().unwrap_or_default());
    let milli = cap.get(7).map_or(0, |s| part(7) * 10u16.pow((3 - s.len()) as u32));
    let mut dt = SYSTEMTIME {
        wYear: part(1),
        wMonth: part(2),
        wDay: part(3),
        wHour: part(4),
        wMinute: part(5),
        wSecond: part(6),
        wMilliseconds: milli,
        wDayOfWeek: 0,
    };
    let mut file: FILETIME = unsafe { zeroed() };
    if unsafe { SystemTimeToFileTime(&dt, &mut file) } == 0 {
        return Err(invalid("无效的日期或时间"));
    }
    if local && cap.get(8).is_none() {
        let src = dt;
        if unsafe { TzSpecificLocalTimeToSystemTime(null(), &src, &mut dt) } == 0
            || unsafe { SystemTimeToFileTime(&dt, &mut file) } == 0
        {
            return Err(invalid("本地日期时间无法转换"));
        }
    }
    Ok((((file.dwHighDateTime as u64) << 32 | file.dwLowDateTime as u64) / 10000) as i64 - EPOCH)
}

fn date_from_ms(ms: i64, local: bool) -> io::Result<String> {
    if !(-EPOCH..=253402300799999).contains(&ms) {
        return Err(invalid("日期超出 1601 到 9999 年的范围"));
    }
    let ticks = (ms + EPOCH) as u64 * 10000;
    let file = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let mut dt: SYSTEMTIME = unsafe { zeroed() };
    if unsafe { FileTimeToSystemTime(&file, &mut dt) } == 0 {
        return Err(invalid("时间戳超出范围"));
    }
    if local {
        let utc = dt;
        if unsafe { SystemTimeToTzSpecificLocalTime(null(), &utc, &mut dt) } == 0 {
            return Err(invalid("本地时区转换失败"));
        }
    }
    Ok(format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
        dt.wYear, dt.wMonth, dt.wDay, dt.wHour, dt.wMinute, dt.wSecond, dt.wMilliseconds
    ))
}

fn timestamp(s: &str, m: usize) -> io::Result<String> {
    let ms = if m > 2 || m == 0 && s.contains(['/', ':']) || m == 0 && s.trim_start_matches('-').contains('-') {
        date_ms(s, m != 4)?
    } else {
        let n = s.parse::<i64>().map_err(|_| invalid("请输入 Unix 秒、毫秒整数或日期时间"))?;
        if m == 1 || m == 0 && s.trim_start_matches('-').len() <= 10 {
            n.checked_mul(1000).ok_or_else(|| invalid("超出时间范围"))?
        } else {
            n
        }
    };
    Ok(format!(
        "本地时间    {}\nUTC         {}\n\n秒          {}\n毫秒        {ms}",
        date_from_ms(ms, true)?,
        date_from_ms(ms, false)?,
        ms.div_euclid(1000)
    ))
}

/// 日期差按日历日计算，避开夏令时切换日不足或超过 24 小时的问题。
pub(super) fn shift_date(s: &str, days: i32) -> io::Result<String> {
    let ms = date_ms(s, false)? + i64::from(days) * 86400000;
    Ok(date_from_ms(ms, false)?[..10].to_string())
}

fn calendar(s: &str, a: &str, m: usize) -> io::Result<String> {
    let day = 86400000;
    if s.contains(['T', ':', 'Z']) || m == 0 && a.contains(['T', ':', 'Z']) {
        return Err(invalid("只需填写日期 yyyy-MM-dd"));
    }
    let start = date_ms(s, false)?;
    let n = if m == 0 {
        (date_ms(a, false)? - start) / day
    } else {
        a.parse::<i64>().ok().filter(|d| d.abs_diff(0) <= 4_000_000).ok_or_else(|| invalid("请输入合理的整数天数"))?
    };
    let end = date_from_ms(start + n * day, false)?;
    Ok(format!(
        "目标日期    {}\n相差        {} 天\n含首尾      {} 天\n方向        {}",
        &end[..10],
        n.abs(),
        n.abs() + 1,
        if n == 0 {
            "同一天"
        } else if n < 0 {
            "向前"
        } else {
            "向后"
        }
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn run(id: usize, mode: usize, v: &str, a: &str, b: &str) -> io::Result<String> {
        process(id, mode, v, a, b, &AtomicUsize::new(0)).map(|o| o.text)
    }

    #[test]
    fn local_transforms() {
        let table = |s: &str, m| super::table(s, m, &mut Grid::default());
        for k in [21, 22, 44, 45, 46, 58] {
            let s = "A+b / 你好?🚀\n\"<id>&";
            assert_eq!(run(k, 1, &run(k, 0, s, "", "").unwrap(), "", "").unwrap(), s);
        }
        assert_eq!(table("号,\"a,b\",1\r\n=SUM(A1),\"a\"\"b\",c", 0).unwrap(), "号\ta,b\t1\n'=SUM(A1)\ta\"b\tc");
        let src = "z,城市,备注\n001,上海,\"逗号,换行\n第二行\"\n002,杭州,";
        assert_eq!(table(&table(src, 1).unwrap(), 2).unwrap().trim_end_matches('\n'), src);
        assert_eq!(
            table(r#"[{"z":123456789012345678901234567890,"a":null}]"#, 2).unwrap(),
            "z,a\n123456789012345678901234567890,\n"
        );
        assert!(table(r#"[{"z":"x","z":"y"}]"#, 2).is_err());
        assert!(table("\"unclosed", 0).is_err());
        assert!(table("a,a\nb,c", 1).is_err());
        assert!(table("a,b\n1", 1).is_err());
        assert!(run(21, 1, "%00", "", "").is_err());
        assert!(run(21, 1, "%zz", "", "").is_err());
        assert!(run(22, 1, "!!!!", "", "").is_err());
        assert!(run(28, 0, "0b1111", "", "").unwrap().contains("0xF"));
        assert!(run(26, 0, "0 °C", "", "").unwrap().contains("32.00 °F"));
        assert!(run(29, 0, "1 MiB", "", "").unwrap().contains("1048576 B"));
        assert!(run(25, 0, "#345", "", "").unwrap().contains("rgb(51, 68, 85)"));
        assert!(run(44, 1, r"\uD800", "", "").is_err());
        assert!(run(45, 1, "8F0", "", "").is_err());
        assert!(run(24, 2, "-1", "", "").unwrap().contains("1969-12-31 23:59:59.999"));
    }
    #[test]
    fn development_and_daily_boundaries() {
        assert_eq!(color("hsl(120,100%,50%)").unwrap(), 0x00ff00);
        assert_eq!(color("hsv(-60,100%,100%)").unwrap(), 0xff00ff);
        assert_eq!(color("rgb(255,255,255)").unwrap(), 0xffffff);
        assert!(color("hsl(NaN,20%,70%)").is_err());
        assert!(color("hsv(181,200%,20%)").is_err());
        assert!(run(18, 0, "{\n\"错误\":}", "", "").unwrap_err().to_string().contains("第 6 列"));
        let json = r#"{ "a": 123456789012345678901234, "a" : "a b", "z":[] }"#;
        let expected = r#"{"a":123456789012345678901234,"a":"a b","z":[]}"#;
        assert_eq!(json_layout(&json_layout(json, 0).unwrap(), 1).unwrap(), expected);
        assert!(json_layout("{\n bad}", 0).unwrap_err().to_string().contains("第 2 行"));
        assert_eq!(run(36, 0, r#"{"a":[{"v":1}]}"#, "$.a[0].v", "").unwrap(), "1");
        assert_eq!(run(36, 0, r#"{"a/b":{"v":1}}"#, "/a~1b/v", "").unwrap(), "1");
        assert!(run(36, 0, "[]", "$[5]", "").is_err());
        let many = run(36, 0, r#"{"a":[{"n":12345678901234567890123456789},{"n":7}]}"#, "$.a[*].n", "").unwrap();
        assert_eq!(json_layout(&many, 1).unwrap(), "[12345678901234567890123456789,7]");
        assert!(run(36, 0, "[]", "$[bad]", "").is_err());
        assert!(difference("Hello\nTEST\n", "hello\nProd\n", 3).unwrap().contains("Prod"));
        assert!(xml("<a><b></a>", true).is_err());
        assert!(xml("<a/><b/>", true).is_err());
        assert!(xml("<a>&missing;</a>", true).is_err());
        for raw in ["<p><b>字</b> 词</p>", "<p>行内 <b>标记</b>保留</p>", "<x> </x>"] {
            assert_eq!(xml(raw, false).unwrap(), raw);
        }
        assert!(xml("<!DOCTYPE a><a/>", true).is_err());
        assert!(xml("<a><b k=\"1\"/></a>", false).unwrap().contains("\n  <b"));
        let matching = |id, v: &str, a: &str, b: &str, m| super::matching(id, v, a, b, m, &AtomicUsize::new(0));
        assert!(matching(40, "abc", "(", "", 0).is_err());
        assert_eq!(matching(40, "Hello 2026", r"(\d+)", "year=$1", 2).unwrap(), "Hello year=2026");
        assert_eq!(matching(42, "a$1a", "a", "$1", 0).unwrap(), "$1$1$1");
        let bean = run(60, 0, r#"[{"the_id":1,"class":"A"},{"other":true,"amount":0.01}]"#, "Root", "").unwrap();
        assert!(
            bean.contains("getTheId()")
                && bean.contains("BigDecimal amount")
                && bean.contains("getOther()")
                && bean.contains("static class ItemsData")
        );
        assert!(run(60, 0, "{}", "class", "").is_err());
        assert_eq!(naming("parseJSONFile", 2), "parse_json_file");
        assert_eq!(run(51, 0, "电话13800000000请回电", "", "").unwrap(), "电话138****0000请回电");
        assert!(difference("甲\n乙", "甲\n丙", 0).unwrap().contains("新增 1"));
        assert!(parse_url("https://example.invalid/?a=1&a=2").unwrap().contains("a    1\na    2"));
        assert_eq!(money("100010001.05", 1).unwrap(), "壹亿零壹万零壹元零伍分");
        assert_eq!(money("1234567.09", 0).unwrap(), "1,234,567.09");
        assert!(calendar("2024-02-28", "2024-03-01", 0).unwrap().contains("2 天"));
        assert!(calendar("2023-02-29", "1", 1).is_err());
        assert!(calendar("2024-01-01", "-1", 1).unwrap().contains("2023-12-31"));
        assert!(timestamp("1970-01-01 00:00:01.001", 4).unwrap().ends_with("1001"));
        assert!(aspect("1920 × 1080", "1280", 0).unwrap().contains("1280 × 720"));
        assert!(run(52, 0, "甲\n乙", "3", "").is_err());
        assert_eq!(run(27, 2, "12", "", "").unwrap().lines().collect::<HashSet<_>>().len(), 12);
    }

    #[test]
    fn each_offline_tool_runs_with_its_sample() {
        let _rt = paint::Runtime::start().unwrap();
        for id in 0..super::super::CARDS.len() {
            if super::super::shortcut(id) || super::super::from_file(id) || matches!(id, 55 | 56) {
                continue;
            }
            for m in 0..super::super::modes(id).len().max(1) {
                let (v, a, b) = super::super::sample(id, m);
                let stop = AtomicUsize::new(0);
                let value = match id {
                    114 => {
                        assert_eq!(super::super::clock_input("25:00").unwrap().as_secs(), 1500);
                        continue;
                    }
                    121 => {
                        assert!(!super::super::translate::offline(v, m == 1, "").unwrap().is_empty());
                        continue;
                    }
                    119 => super::super::flow::run(v.into(), a, None, &stop),
                    120 => {
                        let sheet = super::super::sheet::Sheet::read(v).unwrap();
                        assert_eq!(sheet.cells[1][1], "230");
                        continue;
                    }
                    _ => process(id, m, v, a, b, &stop),
                }
                .unwrap_or_else(|e| panic!("{id}/{m} {e}"));
                if id == 53 {
                    let (w, h, data) = value.image.unwrap();
                    let mut c = Canvas::new(w, h).unwrap();
                    c.data().copy_from_slice(&data);
                    assert_eq!(paint::read_qr(c.qr_pixels()), vec![v]);
                } else if (id, m) != (13, 3) {
                    assert!(!value.text.is_empty(), "{id}/{m}")
                }
            }
        }
    }
}
