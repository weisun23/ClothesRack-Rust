/// 只改变 JSON 的空白，不重排键、合并重名字段或把长整数转成浮点。
fn tidy_json(source: &str) -> Result<String, &'static str> {
    serde_json::from_str::<serde::de::IgnoredAny>(source).map_err(|_| "不是有效的 JSON，原文已保留")?;
    let mut out = String::with_capacity(source.len());
    let (mut quoted, mut escaped, mut depth) = (false, false, 0usize);
    let mut last = ' ';
    for ch in source.chars() {
        if out.len() > 4_000_000 || depth > 128 {
            return Err("整理后内容太长或嵌套过深，原文已保留");
        }
        if quoted {
            out.push(ch);
            if escaped {
                escaped = false
            } else if ch == '\\' {
                escaped = true
            } else if ch == '"' {
                quoted = false
            }
            continue;
        }
        if ch.is_whitespace() {
            continue;
        }
        let closed = matches!(ch, ']' | '}');
        let opened = matches!(last, '[' | '{');
        if closed {
            depth = depth.saturating_sub(1)
        }
        if last == ',' || closed != opened {
            out.push_str("\r\n");
            for _ in 0..depth {
                out.push_str("  ")
            }
        }
        out.push(ch);
        match ch {
            '[' | '{' => depth += 1,
            ':' => out.push(' '),
            '"' => quoted = true,
            _ => {}
        }
        last = ch;
    }
    Ok(out)
}
/// 整理后的文字留在原生编辑框，使用可撤销替换，只有用户确认后才交给保存流程。
pub fn tidy_note(source: &str, choice: u32) -> Result<String, &'static str> {
    let value = match choice {
        1 => source.lines().filter(|l| !l.trim().is_empty()).collect::<Vec<_>>().join("\r\n"),
        2 => {
            let mut seen = std::collections::HashSet::new();
            source.lines().filter(|line| seen.insert(*line)).collect::<Vec<_>>().join("\r\n")
        }
        3 => source.lines().map(str::trim).collect::<Vec<_>>().join("\r\n"),
        4 => source.to_uppercase(),
        5 => source.to_lowercase(),
        6 => tidy_json(source)?,
        _ => return Err("未知文字操作"),
    };
    if value.len() > 4_000_000 || value.trim().is_empty() {
        return Err("整理后为空或超过 400 万字节，原文已保留");
    }
    Ok(value)
}
