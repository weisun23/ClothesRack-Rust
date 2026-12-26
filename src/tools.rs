//! 工具箱复用主面板和现有截图入口。仅在用户点选后读取文件或剪贴板，不保留输入、结果或最近路径。
use super::*;
use paint::{BLUE, HAIR, MUTED, PALE};
use windows_sys::Win32::Security::Cryptography::*;

const CARDS: [[(&str, &str, &str); 12]; 3] = [
    [
        ("▣", "区域截图", "框选、标注与固定"),
        ("↕", "滚动长图", "在选区内滚动"),
        ("◩", "图片工具", "拼图、转换与对比"),
        ("T", "图片提字", "本机文字识别"),
        ("▦", "识别二维码", "只显示扫码结果"),
        ("＃", "屏幕取色", "拾取像素色值"),
        ("◇", "贴出剪贴板", "图片或文字贴图"),
        ("▤", "管理贴图", "分组与批量操作"),
        ("＋", "白板", "在空白画布上标注"),
        ("◷", "延时截图", "3 秒后开始"),
        ("↺", "上次选区", "重复相同区域"),
        ("▨", "全屏截图", "截取当前屏幕"),
    ],
    [
        ("¶", "编辑剪贴板", "编辑后选择保存方式"),
        ("≠", "去重", "保留每行首次出现"),
        ("↵", "去空行", "清理空白段落"),
        ("↔", "修剪空格", "逐行去除首尾空格"),
        ("Aa", "转换大小写", "英文大写或小写"),
        ("∑", "字数统计", "字符、行与字节"),
        ("{ }", "格式化 JSON", "校验并缩进"),
        ("≡", "CSV 转表格", "转为制表符分隔"),
        ("⇅", "文本排序", "按行升序或降序"),
        ("％", "网址编码", "编码与还原字段"),
        ("64", "Base64", "UTF-8 编码与还原"),
        ("T", "常用文字", "快速插入模板"),
    ],
    [
        ("◷", "时间戳", "秒或毫秒转本地时间"),
        ("＃", "颜色转换", "HEX 与 RGB"),
        ("↔", "单位换算", "长度、重量、温度"),
        ("ID", "生成 UUID", "随机标识符"),
        ("16", "进制转换", "二、八、十、十六进制"),
        ("B", "容量换算", "字节与二进制单位"),
        ("∑", "文件摘要", "SHA-256 校验值"),
        ("∑", "文字摘要", "UTF-8 的 SHA-256"),
        ("％", "计算器", "打开系统计算器"),
        ("＋", "放大镜", "打开系统放大镜"),
        ("▤", "记事本", "打开系统记事本"),
        ("Ω", "字符映射", "查看特殊字符"),
    ],
];

impl Ui {
    /// 分类固定在工具箱顶部，折叠侧栏时仍沿用同一套逻辑坐标。
    pub(super) fn tools(&mut self, c: &mut Canvas) {
        let tab = self.tools_tab.min(CARDS.len() - 1);
        for (i, label) in ["图像与屏幕", "文字与编码", "换算与系统"].iter().enumerate() {
            desk::button(
                c,
                &mut self.hits,
                Act::ToolTab(i),
                rect(365 + i as i32 * 128, 28, 118, 35),
                label,
                i == tab,
                self.hot,
            )
        }
        c.text(
            [
                "图片处理在本机完成，批量操作请先在图片篮子中勾选。",
                "手动输入或粘贴内容，确认结果后才复制。",
                "按需调用本机工具，关闭窗口后不记录输入。",
            ][tab],
            rect(205, 91, 581, 32),
            13,
            MUTED,
            false,
            false,
        );
        for (i, &(glyph, title, desc)) in CARDS[tab].iter().enumerate() {
            let (x, y) = (204 + i as i32 % 3 * 199, 132 + i as i32 / 3 * 104);
            let a = Act::Utility(tab * 12 + i);
            let r = rect(x, y, 189, 92);
            let hot = self.hot == a;
            c.rounded(r, 12, if hot { BLUE } else { HAIR });
            c.rounded(r.inset(1), 11, if hot { PALE } else { WHITE });
            let tint = [0xff1767bb, 0xff14776d, 0xff6756bb][tab];
            c.rounded(rect(x + 14, y + 14, 34, 34), 9, [0xffe4efff, 0xffdcf5ee, 0xfff0ebff][tab]);
            c.text(glyph, rect(x + 14, y + 13, 34, 35), 16, tint, true, true);
            c.text(title, rect(x + 57, y + 12, 127, 37), 15, INK, true, false);
            c.text(desc, rect(x + 15, y + 52, 168, 27), 12, MUTED, false, false);
            self.hits.push((r, a));
        }
    }
}

impl App {
    pub(super) fn utility(&mut self, i: usize) -> io::Result<()> {
        let Some(&(_, title, _)) = CARDS.get(i / 12).map(|cards| &cards[i % 12]) else { return Ok(()) };
        records::log(&self.root, &format!("打开工具 编号={i}"));
        let a = match i {
            0 => Act::Capture,
            1 => Act::Scroll,
            2 => Act::Go(Page::Images),
            3 | 4 => {
                let Some(path) = choose(false, "png") else { return Ok(()) };
                return if i == 3 { self.extract_text(path) } else { self.qr_file(path) };
            }
            5 => return self.command(5),
            6 => Act::Pin,
            7 => Act::PinMenu,
            8 => return self.command(4),
            9 => Act::Delay,
            10 => return self.command(3),
            11 => return self.command(2),
            12 => Act::ClipboardText,
            23 => Act::QuickText,
            32..=35 => {
                let file = ["calc.exe", "Magnify.exe", "notepad.exe", "charmap.exe"][i - 32];
                let mut dir = [0u16; 32768];
                let n = unsafe {
                    windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW(
                        dir.as_mut_ptr(),
                        dir.len() as u32,
                    )
                } as usize;
                if n == 0
                    || n >= dir.len()
                    || !shell(&format!(r"{}\{}", String::from_utf16_lossy(&dir[..n]), file), None)
                {
                    return Err(io::Error::other("无法打开该 Windows 组件"));
                }
                return Ok(());
            }
            _ => Act::None,
        };
        if a != Act::None {
            return self.action(a);
        }
        let output = if i == 27 {
            let mut g = unsafe { zeroed() };
            if unsafe { windows_sys::Win32::System::Com::CoCreateGuid(&mut g) } != 0 {
                return Err(io::Error::other("无法生成 UUID"));
            }
            let [a, b, c, d, e, f, h, k] = g.data4;
            format!(
                "{:08x}-{:04x}-{:04x}-{a:02x}{b:02x}-{c:02x}{d:02x}{e:02x}{f:02x}{h:02x}{k:02x}",
                g.data1, g.data2, g.data3
            )
        } else if i == 30 {
            let Some(path) = choose(false, "") else { return Ok(()) };
            return self.start_files(vec![path], files::Task::Digest);
        } else {
            let opt = match i {
                16 => Some(("转换为大写", "转换为小写")),
                20 => Some(("按行升序", "按行降序")),
                21 | 22 => Some(("编码", "解码")),
                _ => None,
            };
            let mut inverse = false;
            if let Some((a, b)) = opt {
                match popup(self.h, &[(1, a, false), (2, b, false)]) {
                    1 => {}
                    2 => inverse = true,
                    _ => return Ok(()),
                }
            }
            let def = match i {
                24 => now().to_string(),
                25 => "#246BCE".into(),
                26 => "100 cm".into(),
                28 => "0xFF".into(),
                29 => "1 MiB".into(),
                _ => String::new(),
            };
            let hint = match i {
                26 => "单位换算 · mm cm m km in ft g kg lb C F",
                28 => "整数 · 前缀 0b / 0o / 0x 或十进制",
                29 => "容量 · B KiB MiB GiB TiB",
                _ => title,
            };
            let Some(v) = input(hint, &def, !(24..=29).contains(&i)) else { return Ok(()) };
            transform(i, &v, inverse)?
        };
        self.tool_result(title, &output);
        Ok(())
    }
    pub(super) fn tool_result(&mut self, title: &str, result: &str) {
        if let Some(body) = input(&format!("{title} · 确定复制，Esc 取消"), result, true) {
            if body.is_empty() {
                return;
            }
            let ok = copy_text(self.h, &body);
            if ok {
                self.notified = unsafe { GetClipboardSequenceNumber() }
            }
            self.flash(if ok { "已复制结果" } else { "剪贴板忙，复制失败" })
        }
    }
}

/// 保护表格软件。CSV 的引号、嵌入换行和制表符按单元格解析，外部文本不作为公式运行。
fn csv(source: &str) -> io::Result<String> {
    let mut out = String::new();
    let mut field = String::new();
    let mut quotes = false;
    let mut iter = source.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = iter.next() {
        match c {
            '"' if quotes && iter.peek() == Some(&'"') => {
                field.push('"');
                iter.next();
            }
            '"' if quotes || field.is_empty() => quotes = !quotes,
            ',' | '\r' | '\n' if !quotes => {
                if field.trim_start().starts_with(['=', '+', '-', '@']) {
                    out.push('\'')
                }
                out.push_str(&field);
                field.clear();
                if c == '\r' && iter.peek() == Some(&'\n') {
                    iter.next();
                }
                out.push(if c == ',' { '\t' } else { '\n' })
            }
            '\n' | '\r' | '\t' => {
                if c == '\r' && iter.peek() == Some(&'\n') {
                    iter.next();
                }
                field.push(' ')
            }
            _ => field.push(c),
        }
    }
    if quotes {
        return Err(io::Error::other("CSV 引号没有闭合"));
    }
    if field.trim_start().starts_with(['=', '+', '-', '@']) {
        out.push('\'')
    }
    out.push_str(&field);
    Ok(out)
}

fn base64(s: &str, inverse: bool) -> io::Result<String> {
    let mut len = 0;
    unsafe {
        if inverse {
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
                    return String::from_utf8(buf).map_err(|_| io::Error::other("解码结果不是 UTF-8 文本"));
                }
            }
        } else {
            let call = |p, n| {
                CryptBinaryToStringW(s.as_ptr(), s.len() as u32, CRYPT_STRING_BASE64 | CRYPT_STRING_NOCRLF, p, n)
            };
            if call(null_mut(), &mut len) != 0 {
                let mut buf = vec![0u16; len as usize];
                if call(buf.as_mut_ptr(), &mut len) != 0 {
                    return Ok(String::from_utf16_lossy(&buf[..len as usize]));
                }
            }
        }
    }
    Err(io::Error::other("请检查 Base64 格式"))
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

fn units(s: &str, storage: bool) -> io::Result<String> {
    let k = s.find(|c: char| c.is_alphabetic() || c == '°').unwrap_or(s.len());
    let value = s[..k]
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && n.abs() < 1e25)
        .ok_or_else(|| io::Error::other("请输入数字和单位"))?;
    let key = s[k..].trim().trim_start_matches('°').to_ascii_lowercase();
    if !storage && matches!(key.as_str(), "c" | "f") {
        let degrees = if key == "c" { value } else { (value - 32.) / 1.8 };
        return Ok(format!("{degrees:.2} °C\n{:.2} °F", degrees * 1.8 + 32.));
    }
    let choices: &[(&str, f64)] = if storage {
        &[("B", 1.), ("KiB", 1024.), ("MiB", 1048576.), ("GiB", 1073741824.), ("TiB", 1099511627776.)]
    } else if matches!(key.as_str(), "g" | "kg" | "lb") {
        &[("g", 0.001), ("kg", 1.), ("lb", 0.45359237)]
    } else {
        &[("mm", 0.001), ("cm", 0.01), ("m", 1.), ("km", 1000.), ("in", 0.0254), ("ft", 0.3048)]
    };
    let factor = choices
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(&key))
        .ok_or_else(|| io::Error::other("请使用标题中列出的单位"))?
        .1;
    Ok(choices.iter().map(|(k, v)| format!("{} {k}", value * factor / v)).collect::<Vec<_>>().join("\n"))
}

fn transform(i: usize, v: &str, inverse: bool) -> io::Result<String> {
    let trimmed = v.trim();
    if v.is_empty() || v.len() > 1_000_000 {
        return Err(io::Error::other("请输入 1 MB 以内的文字"));
    }
    let value = match i {
        13..=16 | 18 => tidy_note(
            v,
            match i {
                13 => 2,
                14 => 1,
                15 => 3,
                16 => 4 + u32::from(inverse),
                _ => 6,
            },
        )
        .map_err(io::Error::other)?,
        17 => format!(
            "字符数  {}\n非空白字符  {}\n行数  {}\nUTF-8 字节  {}",
            v.chars().count(),
            v.chars().filter(|c| !c.is_whitespace()).count(),
            v.lines().count(),
            v.len()
        ),
        19 => csv(v)?,
        20 => {
            let mut lines: Vec<_> = v.lines().collect();
            lines.sort();
            if inverse {
                lines.reverse()
            }
            lines.join("\n")
        }
        21 => url(v, inverse)?,
        22 => base64(v, inverse)?,
        24 => {
            let t = trimmed
                .parse::<u64>()
                .ok()
                .filter(|t| *t <= 253402300799999)
                .ok_or_else(|| io::Error::other("时间戳超出范围"))?;
            let ms = if trimmed.len() <= 10 { t * 1000 } else { t };
            let d = local_time(ms);
            format!(
                "{} {:02}:{:02}:{:02}.{:03}\n秒  {}\n毫秒  {ms}",
                date(ms),
                d.wHour,
                d.wMinute,
                d.wSecond,
                d.wMilliseconds,
                ms / 1000
            )
        }
        25 => {
            let n = desk::color_value(trimmed).ok_or_else(|| io::Error::other("请输入 #RRGGBB 或 rgb(r,g,b)"))?;
            format!("#{n:06X}\nrgb({}, {}, {})", n >> 16, (n >> 8) & 255, n & 255)
        }
        26 | 29 => units(trimmed, i == 29)?,
        28 => {
            let s = trimmed.to_ascii_lowercase();
            let (digits, base) = [("0x", 16), ("0b", 2), ("0o", 8)]
                .into_iter()
                .find_map(|(p, b)| s.strip_prefix(p).map(|v| (v, b)))
                .unwrap_or((&s, 10));
            let n = u64::from_str_radix(digits, base).map_err(|_| io::Error::other("请输入 64 位以内的非负整数"))?;
            format!("{n}\n0x{n:X}\n0o{n:o}\n0b{n:b}")
        }
        31 => update::digest(v.as_bytes())?,
        _ => return Err(io::Error::other("未知工具")),
    };
    if value.contains('\0') || value.len() > 4_000_000 || value.is_empty() {
        return Err(io::Error::other("结果为空、过长或含空字符，请检查输入"));
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_transforms() {
        for k in [21, 22] {
            let s = "A+b / 你好?🚀";
            assert_eq!(transform(k, &transform(k, s, false).unwrap(), true).unwrap(), s)
        }
        assert_eq!(csv("号,\"a,b\",1\r\n=SUM(A1),\"a\"\"b\",c").unwrap(), "号\ta,b\t1\n'=SUM(A1)\ta\"b\tc");
        assert!(csv("\"unclosed").is_err());
        assert!(transform(21, "%00", true).is_err());
        assert!(transform(21, "%zz", true).is_err());
        assert!(transform(22, "!!!!", true).is_err());
        assert!(transform(28, "0b1111", false).unwrap().contains("0xF"));
        assert!(transform(26, "0 °C", false).unwrap().contains("32.00 °F"));
        assert!(transform(29, "1 MiB", false).unwrap().contains("1048576 B"));
        assert!(transform(25, "#345", false).unwrap().contains("rgb(51, 68, 85)"));
    }
}
