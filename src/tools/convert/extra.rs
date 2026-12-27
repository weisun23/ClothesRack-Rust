//! 开发、文本和日常工具共用原生输入、输出与取消流程，所有 SQL 仅作文本预览。
use super::*;
use chrono::{Datelike, Duration, NaiveDate};
use std::collections::BTreeSet;

fn parse(s: &str) -> io::Result<Value> {
    serde_json::from_str(s).map_err(|e| json_error(&e, s))
}

pub(super) fn run(id: usize, mode: usize, v: &str, a: &str, b: &str, stop: &AtomicUsize) -> io::Result<String> {
    let s = v.trim();
    match id {
        91 => jwt(s, mode),
        92 => schema(v, a, mode),
        93 => mock(s, repeat(a, 5000)?, mode, stop),
        94 => stack(v, mode),
        95 => logs(v, mode, a.trim()),
        96 | 97 => ddl(v, a, mode, id == 96),
        98 => parameters(v, &parse(a)?, mode == 1),
        99 => mybatis(v, &parse(a)?, mode == 0),
        100 => split_text(v, mode, a),
        101 => columns(v, mode, a),
        102 => filter(v, mode, a),
        103 => pinyin_text(v, mode, a),
        104 => decode_file(v, mode),
        115 => month(s, mode),
        116 => working(s, a, b, mode),
        117 => groups(v, a, mode),
        118 => ledger(v, mode),
        _ => Err(invalid("此工具需要选择文件")),
    }
}

/// JWT 只显示用户提供的 JSON 数据，不验证或生成签名，结果不能作为权限依据。
fn jwt(s: &str, m: usize) -> io::Result<String> {
    let s = s.strip_prefix("Bearer ").unwrap_or(s);
    let pieces = s.split('.').collect::<Vec<_>>();
    if pieces.len() != 3
        || pieces[..2].iter().any(|v| v.is_empty())
        || pieces.iter().any(|v| !v.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-')))
    {
        return Err(invalid("请输入三段式 JWT。此工具只读取头部和载荷。"));
    }
    let part = |raw: &str| -> io::Result<Value> {
        let mut x = raw.replace('-', "+").replace('_', "/");
        if x.len() % 4 == 1 {
            return Err(invalid("请检查 Base64URL 分段"));
        }
        while !x.len().is_multiple_of(4) {
            x.push('=')
        }
        let value = parse(&base64(&x, true)?)?;
        if !value.is_object() {
            return Err(invalid("JWT 分段应为对象"));
        }
        Ok(value)
    };
    let header = part(pieces[0])?;
    let claims = part(pieces[1])?;
    let mut result = String::from("仅本机解码 · 未验证签名\n");
    if m != 0 {
        writeln!(result, "\n[Header]\n{}", serde_json::to_string_pretty(&header)?).unwrap();
    }
    if m != 1 {
        writeln!(result, "\n[Payload]\n{}", serde_json::to_string_pretty(&claims)?).unwrap();
        for field in ["iat", "nbf", "exp"] {
            if let Some(secs) = claims[field].as_i64() {
                if let Some(dt) = chrono::DateTime::from_timestamp(secs, 0) {
                    writeln!(
                        result,
                        "{field}    {} UTC{}",
                        dt.format("%Y-%m-%d %H:%M:%S"),
                        if field == "exp" && secs <= (now() / 1000) as i64 { "（已过期）" } else { "" }
                    )
                    .unwrap()
                }
            }
        }
    }
    Ok(result)
}
fn schema(s: &str, a: &str, m: usize) -> io::Result<String> {
    use serde_json::json;
    fn infer(value: &Value) -> Value {
        match value {
            Value::Object(map) => {
                let fields = map.iter().map(|(k, v)| (k.clone(), infer(v))).collect::<serde_json::Map<_, _>>();
                json!({"type":"object","properties":fields,"required":map.keys().collect::<Vec<_>>()})
            }
            Value::Array(a) => {
                let mut kinds = Vec::new();
                for v in a.iter().take(64) {
                    let kind = infer(v);
                    if !kinds.contains(&kind) {
                        kinds.push(kind)
                    }
                }
                let item = match kinds.len() {
                    0 => json!({}),
                    1 => kinds.remove(0),
                    _ => json!({"anyOf":kinds}),
                };
                json!({"type":"array","items":item})
            }
            _ => {
                json!({"type":if value.is_number(){if value.is_f64(){"number"}else{"integer"}}else if value.is_boolean(){"boolean"}else if value.is_string(){"string"}else{"null"}})
            }
        }
    }
    if s.len() > 256000 || a.len() > 128000 {
        return Err(invalid("数据最多 256 KB，Schema 最多 128 KB"));
    }
    let data = parse(s)?;
    if m == 1 {
        let mut derived = infer(&data);
        derived["$schema"] = Value::from("https://json-schema.org/draft/2020-12/schema");
        return Ok(serde_json::to_string_pretty(&derived)?);
    }
    let doc = parse(a).map_err(|e| invalid(format!("Schema  ·  {e}")))?;
    // 禁用外部引用，使用线性时间正则引擎。
    let validator = jsonschema::options()
        .with_pattern_options(jsonschema::PatternOptions::regex())
        .build(&doc)
        .map_err(|e| invalid(format!("Schema 结构不正确：{}", e.to_string().chars().take(130).collect::<String>())))?;
    let errors = validator
        .iter_errors(&data)
        .take(101)
        .map(|e| format!("{}  {}", e.instance_path(), e.to_string().chars().take(260).collect::<String>()))
        .collect::<Vec<_>>();
    Ok(if errors.is_empty() {
        "校验通过 · 数据符合 Schema".into()
    } else {
        format!("未通过 · 最多显示前 100 处差异\n\n{}", errors.into_iter().take(100).collect::<Vec<_>>().join("\n"))
    })
}
fn mock(s: &str, n: usize, m: usize, stop: &AtomicUsize) -> io::Result<String> {
    fn fill(v: &mut Value, i: usize) -> io::Result<()> {
        match v {
            Value::Object(map) => {
                for value in map.values_mut() {
                    fill(value, i)?
                }
            }
            Value::Array(list) => {
                for value in list {
                    fill(value, i)?
                }
            }
            Value::String(t) => {
                *v = match t.as_str() {
                    "@序号" => i.into(),
                    "@UUID" => uuid()?.into(),
                    "@布尔" => Value::Bool(random_index(2)? == 1),
                    _ if t.starts_with("@选择(") && t.ends_with(')') => {
                        let values = t["@选择(".len()..t.len() - 1].split('|').collect::<Vec<_>>();
                        Value::from(values[random_index(values.len())?])
                    }
                    _ if t.starts_with("@整数(") && t.ends_with(')') => {
                        let (p, q) = t["@整数(".len()..t.len() - 1]
                            .split_once(',')
                            .ok_or_else(|| invalid("整数规则示例 @整数(1,100)"))?;
                        let lo = p.trim().parse::<i32>().map_err(|_| invalid("下界不正确"))? as i64;
                        let hi = q.trim().parse::<i32>().map_err(|_| invalid("上界不正确"))? as i64;
                        if hi < lo || hi - lo > 1_000_000_000 {
                            return Err(invalid("请检查整数范围"));
                        }
                        (lo + random_index((hi - lo + 1) as usize)? as i64).into()
                    }
                    _ => Value::from(t.replace("{{序号}}", &i.to_string())),
                };
            }
            _ => {}
        }
        Ok(())
    }
    let origin = parse(s)?;
    let mut out = String::new();
    if m == 0 {
        out.push_str("[\n")
    }
    for i in 1..=n {
        if stop.load(Ordering::Relaxed) == usize::MAX {
            return Err(invalid("已取消"));
        }
        let mut row = origin.clone();
        fill(&mut row, i)?;
        if i > 1 {
            out.push_str(if m == 0 { ",\n" } else { "\n" })
        }
        out.push_str(&serde_json::to_string(&row)?);
        if out.len() > LIMIT {
            return Err(invalid("结果超过 4 MB，请减少行数"));
        }
    }
    if m == 0 {
        out.push_str("\n]")
    }
    Ok(out)
}
fn stack(v: &str, m: usize) -> io::Result<String> {
    let decoded = v.replace("\\r\\n", "\n").replace("\\n", "\n").replace("\\t", "    ");
    let mut rows = Vec::new();
    for row in decoded.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if row.starts_with("at ") || row.starts_with("File \"") || row.starts_with("... ") {
            if m != 1 {
                rows.push(format!("    {row}"))
            }
        } else if m != 2 {
            rows.push(row.to_owned())
        }
    }
    if m == 1 {
        let cause = rows.iter().rev().find(|r| r.starts_with("Caused by:")).or_else(|| rows.last());
        return Ok(cause.cloned().unwrap_or_default());
    }
    Ok(rows.join("\n"))
}
fn logs(v: &str, m: usize, q: &str) -> io::Result<String> {
    let level = regex::Regex::new(r"(?i)\b(TRACE|DEBUG|INFO|WARN(?:ING)?|ERROR|FATAL|CRITICAL)\b").unwrap();
    let nums = regex::Regex::new(r"\d+(?:[.:-]\d+)*").unwrap();
    let mut agg = BTreeMap::<String, usize>::new();
    let mut rows = vec![];
    let lower = q.to_lowercase();
    for line in v.lines().filter(|s| !s.trim().is_empty()) {
        if m == 1 {
            if lower.is_empty() || line.to_lowercase().contains(&lower) {
                rows.push(line)
            }
            continue;
        }
        let found = level.find(line);
        let group = if m == 2 {
            let l = found.map_or(line, |f| &line[f.start()..]);
            nums.replace_all(l, "#").chars().take(180).collect()
        } else {
            found.map_or_else(|| "其他".to_owned(), |f| f.as_str().to_uppercase())
        };
        *agg.entry(group).or_default() += 1;
    }
    if m == 1 {
        return Ok(rows.join("\n"));
    }
    let mut pairs = agg.into_iter().collect::<Vec<_>>();
    pairs.sort_by_key(|(_, k)| std::cmp::Reverse(*k));
    Ok(pairs.iter().take(3000).map(|(s, n)| format!("{n:>6}    {s}")).collect::<Vec<_>>().join("\n"))
}

/// 按引号、注释和括号层次扫描，分割列声明和定位 SQL 参数时复用同一跳过逻辑。
fn skip_quoted(bytes: &[u8], i: usize) -> io::Result<usize> {
    let start = bytes[i];
    if matches!(start, b'\'' | b'"' | 96 | b'[') {
        let end = if start == b'[' { b']' } else { start };
        let mut j = i + 1;
        while j < bytes.len() {
            if bytes[j] == end {
                if bytes.get(j + 1) != Some(&end) {
                    return Ok(j + 1);
                }
                j += 2;
            } else if bytes[j] == b'\\' {
                j += 2
            } else {
                j += 1
            }
        }
        return Err(invalid("SQL 引号未闭合"));
    }
    if bytes[i..].starts_with(b"--") {
        return Ok(bytes[i..].iter().position(|v| *v == b'\n').map_or(bytes.len(), |k| i + k));
    }
    if bytes[i..].starts_with(b"/*") {
        return bytes[i + 2..]
            .windows(2)
            .position(|w| w == b"*/")
            .map(|k| i + 4 + k)
            .ok_or_else(|| invalid("SQL 注释未闭合"));
    }
    Ok(i)
}

fn ddl(v: &str, a: &str, m: usize, java: bool) -> io::Result<String> {
    let start = regex::Regex::new(
        r#"(?is)\bcreate\s+(?:(?:temporary|unlogged)\s+)?table\s+(?:if\s+not\s+exists\s+)?([\w."`\[\]]+)\s*\("#,
    )
    .unwrap();
    let found = start.captures(v).ok_or_else(|| invalid("请粘贴 CREATE TABLE 语句"))?;
    let plain = |n: &str| n.trim().trim_matches(['`', '"', '[', ']']).to_owned();
    let name = plain(found[1].rsplit('.').next().unwrap());
    let bytes = v.as_bytes();
    let mut i = found.get(0).unwrap().end();
    let mut from = i;
    let mut depth = 0;
    let mut fields = vec![];
    let mut keys = BTreeSet::new();
    let columns=regex::Regex::new(r#"(?is)^\s*(?:`([^`]+)`|"([^"]+)"|\[([^\]]+)\]|([\w$]+))\s+([a-zA-Z_0-9]+(?:\s+(?:varying|precision))?(?:\s*\([^)]*\))?(?:\s+unsigned)?)"#).unwrap();
    let primary = regex::Regex::new(r"(?is)^(?:constraint\s+\S+\s+)?primary\s+key\s*\(([^)]*)\)").unwrap();
    let comments = regex::Regex::new(r"(?is)\bcomment\s+'((?:[^']|'')*)'").unwrap();
    let lines = regex::Regex::new(r"(?m)^\s*--[^\n]*\n").unwrap();
    while i < bytes.len() {
        let j = skip_quoted(bytes, i)?;
        if j != i {
            i = j;
            continue;
        }
        match bytes[i] {
            b'(' => depth += 1,
            b')' if depth > 0 => depth -= 1,
            b',' | b')' if depth == 0 => {
                let clean = lines.replace_all(v[from..i].trim(), "");
                let spec = clean.trim();
                let lower = spec.to_ascii_lowercase();
                if let Some(pk) = primary.captures(spec) {
                    for key in pk[1].split(',') {
                        keys.insert(plain(key));
                    }
                } else if !["key ", "unique ", "foreign ", "constraint ", "check ", "index ", "fulltext "]
                    .iter()
                    .any(|k| lower.starts_with(k))
                {
                    let c = columns
                        .captures(spec)
                        .ok_or_else(|| invalid(format!("无法解析第 {} 列声明", fields.len() + 1)))?;
                    let key = (1..=4).find_map(|n| c.get(n)).unwrap().as_str().to_owned();
                    if lower.contains("primary key") {
                        keys.insert(key.clone());
                    }
                    let note = comments
                        .captures(spec)
                        .map(|v| v[1].replace("''", "'").replace(['\n', '\r'], " "))
                        .unwrap_or_default();
                    fields.push((key, c[5].trim().to_owned(), !lower.contains("not null"), note));
                }
                from = i + 1;
                if bytes[i] == b')' {
                    break;
                }
            }
            _ => {}
        }
        i += 1;
    }
    if i >= bytes.len() || fields.is_empty() || fields.len() > 4096 {
        return Err(invalid("请检查建表语句的括号和列数"));
    }
    if java {
        let mut out = String::new();
        let class = if a.trim().is_empty() { naming(&name, 1) } else { a.trim().to_owned() };
        let legal = regex::Regex::new(r"^[a-zA-Z_$\p{Han}][\w$]*$").unwrap();
        if !legal.is_match(&class) {
            return Err(invalid("请填写有效的 Java 类型名"));
        }
        let mut props = HashSet::new();
        let mut vars = vec![];
        let mut methods = vec![];
        for (n, t, _, note) in fields {
            let mut prop = naming(&n, 0);
            if prop.is_empty()
                || !legal.is_match(&prop)
                || matches!(
                    prop.as_str(),
                    "class"
                        | "public"
                        | "abstract"
                        | "default"
                        | "true"
                        | "false"
                        | "return"
                        | "short"
                        | "long"
                        | "int"
                        | "float"
                        | "double"
                        | "byte"
                        | "enum"
                        | "new"
                        | "final"
                        | "static"
                        | "switch"
                        | "boolean"
                        | "private"
                        | "this"
                        | "record"
                        | "char"
                        | "package"
                        | "null"
                )
            {
                prop = format!("field{}", naming(&n, 1))
            }
            if !props.insert(prop.clone()) {
                return Err(invalid("列转换后重名，请先修改字段名"));
            }
            let tt = t.to_ascii_lowercase();
            let ty = match tt.split(['(', ' ']).next().unwrap() {
                "int" | "integer" | "mediumint" | "smallint" | "serial" | "int4" => "Integer",
                "tinyint" if !tt.starts_with("tinyint(1)") => "Integer",
                "bigint" | "bigserial" | "int8" => "Long",
                "bool" | "boolean" | "tinyint" | "bit" => "Boolean",
                "double" | "float" | "real" => "Double",
                "decimal" | "numeric" | "money" => "java.math.BigDecimal",
                "date" => "java.time.LocalDate",
                "time" => "java.time.LocalTime",
                "timestamp" | "datetime" | "datetime2" => "java.time.LocalDateTime",
                "blob" | "varbinary" | "bytea" | "binary" => "byte[]",
                _ => "String",
            };
            if m == 2 {
                if !legal.is_match(&n) || !legal.is_match(&name) {
                    return Err(invalid("映射列名含 XML 特殊字符"));
                }
                vars.push(format!(
                    "    <{} column=\"{n}\" property=\"{prop}\" />",
                    if keys.contains(&n) { "id" } else { "result" }
                ));
            } else if m == 1 {
                vars.push(format!("{ty} {prop}"))
            } else {
                let label = if note.is_empty() { n.clone() } else { note };
                let label = label.replace("*/", "* /").replace('\\', " / ");
                vars.push(format!("    /** {label} */\n    private {ty} {prop};"));
                let cap = naming(&n, 1);
                let cap = if cap == "Class" || prop.starts_with("field") {
                    let mut it = prop.chars();
                    format!("{}{}", it.next().unwrap().to_uppercase(), it.as_str())
                } else {
                    cap
                };
                methods.push(format!("    public {ty} get{cap}() {{ return {prop}; }}\n    public void set{cap}({ty} {prop}) {{ this.{prop} = {prop}; }}"))
            }
        }
        match m {
            2 => {
                write!(out, "<resultMap id=\"{name}Map\" type=\"{class}\">\n{}\n</resultMap>", vars.join("\n")).unwrap()
            }
            1 => write!(out, "public record {class}({}) {{}}", vars.join(", ")).unwrap(),
            _ => write!(out, "public class {class} {{\n{}\n\n{}\n}}", vars.join("\n"), methods.join("\n\n")).unwrap(),
        }
        return Ok(out);
    }
    let mut rows = Vec::new();
    let mut lines = vec!["字段\t类型\t主键\t可空\t说明".to_owned()];
    for (n, ty, nullable, note) in fields {
        let key = keys.contains(&n);
        let null = nullable && !key;
        if m == 1 {
            rows.push(serde_json::json!({"name":n,"type":ty,"primary":key,"nullable":null,"comment":note}))
        } else {
            lines.push(format!(
                "{}\t{}\t{}\t{}\t{}",
                n,
                ty,
                if key { "是" } else { "否" },
                if null { "是" } else { "否" },
                note
            ))
        }
    }
    if m == 1 {
        return Ok(serde_json::to_string_pretty(&rows)?);
    }
    if m == 2 {
        lines = lines.iter().map(|l| format!("| {} |", l.replace('|', "\\|").replace('\t', " | "))).collect();
        lines.insert(1, "| --- | --- | --- | --- | --- |".into());
    }
    Ok(lines.join("\n"))
}

fn sql_literal(val: &Value) -> io::Result<String> {
    match val {
        Value::Null => Ok("NULL".into()),
        Value::Bool(v) => Ok(if *v { "TRUE" } else { "FALSE" }.into()),
        Value::Number(n) => Ok(n.to_string()),
        Value::String(s) => Ok(format!("'{}'", s.replace('\'', "''"))),
        _ => Err(invalid("SQL 参数应为字符串、数值、布尔值或 null")),
    }
}
/// 跳过 SQL 注释和字符串，避免把字面量中的问号或 PostgreSQL 类型转换当成参数。
fn parameters(sql: &str, params: &Value, named: bool) -> io::Result<String> {
    if (named && !params.is_object()) || (!named && !params.is_array()) {
        return Err(invalid("位置参数使用 JSON 数组，命名参数使用 JSON 对象"));
    }
    let mut result = String::new();
    let bytes = sql.as_bytes();
    let (mut i, mut last, mut n) = (0, 0, 0);
    while i < bytes.len() {
        let next = skip_quoted(bytes, i)?;
        if next != i {
            i = next;
            continue;
        }
        if !named && bytes[i] == b'?' {
            let arg = params.get(n).ok_or_else(|| invalid(format!("缺少第 {} 个参数", n + 1)))?;
            result.push_str(&sql[last..i]);
            result.push_str(&sql_literal(arg)?);
            n += 1;
            last = i + 1;
        } else if named && bytes[i] == b':' && (i == 0 || bytes[i - 1] != b':') {
            let mut j = i + 1;
            while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                j += 1
            }
            if j > i + 1 {
                let key = &sql[i + 1..j];
                let arg = params.get(key).ok_or_else(|| invalid(format!("缺少参数 {key}")))?;
                result.push_str(&sql[last..i]);
                result.push_str(&sql_literal(arg)?);
                i = j;
                last = i;
                if result.len() > LIMIT {
                    return Err(invalid("展开结果过大"));
                }
                continue;
            }
        }
        i += 1;
    }
    if !named && params.as_array().is_some_and(|a| a.len() != n) {
        return Err(invalid("参数数量与问号数量不符"));
    }
    result.push_str(&sql[last..]);
    Ok(result)
}

/// 只解释常用标签和简单条件，不加载外部 DTD、不调用 OGNL、数据库或用户代码。
fn mybatis(input: &str, parameters: &Value, literal: bool) -> io::Result<String> {
    use quick_xml::events::Event;
    #[derive(Default)]
    struct Node {
        kind: String,
        attrs: BTreeMap<String, String>,
        body: String,
        children: Vec<Node>,
    }
    fn get<'a>(key: &str, p: &'a Value, locals: &'a BTreeMap<String, Value>) -> Option<&'a Value> {
        let mut parts = key.split('.');
        let name = parts.next()?;
        let val = locals.get(name).or_else(|| p.get(name))?;
        parts.try_fold(val, |v, k| v.get(k))
    }
    fn condition(test: &str, p: &Value, locals: &BTreeMap<String, Value>) -> io::Result<bool> {
        let mut any = false;
        for or in test.split(" or ") {
            let mut all = true;
            for part in or.split(" and ") {
                let s = part.trim();
                let mut found = false;
                for op in ["!=", "==", ">=", "<=", ">", "<"] {
                    if let Some((key, rhs)) = s.split_once(op) {
                        let key = key.trim();
                        let (name, size) = key.strip_suffix(".size()").map_or((key, false), |v| (v, true));
                        let value = get(name, p, locals).unwrap_or(&Value::Null);
                        let n = Value::from(value.as_array().map_or(0, Vec::len));
                        let left = if size { &n } else { value };
                        let rhs = rhs.trim();
                        let right = if rhs.starts_with('\'') && rhs.ends_with('\'') && rhs.len() >= 2 {
                            Value::from(&rhs[1..rhs.len() - 1])
                        } else {
                            parse(rhs).map_err(|_| invalid("条件右侧请使用常量"))?
                        };
                        all &= match op {
                            "!=" => left != &right,
                            "==" => left == &right,
                            _ => {
                                let (Some(a), Some(b)) = (left.as_f64(), right.as_f64()) else {
                                    return Err(invalid("大小比较需要数值"));
                                };
                                match op {
                                    ">" => a > b,
                                    "<" => a < b,
                                    ">=" => a >= b,
                                    _ => a <= b,
                                }
                            }
                        };
                        found = true;
                        break;
                    }
                }
                if !found {
                    let neg = s.starts_with('!');
                    let flag = get(s.trim_start_matches('!'), p, locals)
                        .and_then(Value::as_bool)
                        .ok_or_else(|| invalid("仅支持布尔、常量比较和简单 and / or 条件"))?;
                    all &= flag != neg;
                }
            }
            any |= all;
        }
        Ok(any)
    }
    fn expand(
        n: &Node,
        p: &Value,
        locals: &mut BTreeMap<String, Value>,
        literal: bool,
        budget: &mut usize,
    ) -> io::Result<String> {
        *budget = budget.checked_sub(1).ok_or_else(|| invalid("嵌套展开次数过多"))?;
        let attr = |k: &str| n.attrs.get(k).map_or("", String::as_str);
        if n.kind == "text" {
            if n.body.contains("${") {
                return Err(invalid("动态标识符请改为明确的表名和列名"));
            }
            let mut sql = String::new();
            let mut tail = n.body.as_str();
            while let Some((left, rest)) = tail.split_once("#{") {
                let (name, next) = rest.split_once('}').ok_or_else(|| invalid("参数标记未闭合"))?;
                let name = name.split(',').next().unwrap().trim();
                sql.push_str(left);
                if literal {
                    let v = get(name, p, locals).ok_or_else(|| invalid(format!("缺少参数 {name}")))?;
                    sql.push_str(&sql_literal(v)?);
                } else {
                    sql.push('?')
                }
                tail = next;
                if sql.len() > LIMIT {
                    return Err(invalid("SQL 展开超过上限"));
                }
            }
            sql.push_str(tail);
            return Ok(sql);
        }
        if n.kind == "if" && !condition(attr("test"), p, locals)? {
            return Ok(String::new());
        }
        if n.kind == "choose" {
            for c in &n.children {
                if c.kind == "otherwise"
                    || (c.kind == "when" && condition(c.attrs.get("test").map_or("", String::as_str), p, locals)?)
                {
                    return expand(c, p, locals, literal, budget);
                }
            }
            return Ok(String::new());
        }
        let mut body = String::new();
        if n.kind == "foreach" {
            let list = get(attr("collection"), p, locals)
                .and_then(Value::as_array)
                .ok_or_else(|| invalid("foreach 的 collection 应为数组"))?;
            if list.is_empty() {
                return Ok(String::new());
            }
            if list.len() > 5000 {
                return Err(invalid("foreach 最多 5000 项"));
            }
            let list = list.clone();
            body.push_str(attr("open"));
            for (i, v) in list.into_iter().enumerate() {
                if i > 0 {
                    body.push_str(attr("separator"))
                }
                let item = if attr("item").is_empty() { "item" } else { attr("item") };
                let old = locals.insert(item.into(), v);
                let index = attr("index");
                let old_index = if !index.is_empty() { locals.insert(index.into(), i.into()) } else { None };
                for c in &n.children {
                    body.push_str(expand(c, p, locals, literal, budget)?.trim());
                    if body.len() > LIMIT {
                        return Err(invalid("SQL 展开超过上限"));
                    }
                }
                if let Some(v) = old {
                    locals.insert(item.into(), v);
                } else {
                    locals.remove(item);
                }
                if !index.is_empty() {
                    if let Some(v) = old_index {
                        locals.insert(index.into(), v);
                    } else {
                        locals.remove(index);
                    }
                }
            }
            body.push_str(attr("close"));
            return Ok(format!(" {body} "));
        }
        for c in &n.children {
            body.push_str(&expand(c, p, locals, literal, budget)?);
            if body.len() > LIMIT {
                return Err(invalid("SQL 展开超过上限"));
            }
        }
        let mut t = body.trim();
        if t.is_empty() {
            return Ok(String::new());
        }
        match n.kind.as_str() {
            "where" | "trim" | "set" => {
                let (prefix, suffix, leading, trailing) = match n.kind.as_str() {
                    "where" => ("WHERE", "", "AND |OR ", ""),
                    "set" => ("SET", "", "", ","),
                    _ => (attr("prefix"), attr("suffix"), attr("prefixOverrides"), attr("suffixOverrides")),
                };
                for l in leading.split('|').filter(|s| !s.is_empty()) {
                    if t.get(..l.len()).is_some_and(|s| s.eq_ignore_ascii_case(l)) {
                        t = &t[l.len()..];
                        break;
                    }
                }
                for l in trailing.split('|').filter(|s| !s.is_empty()) {
                    if t.len() >= l.len() && t.get(t.len() - l.len()..).is_some_and(|s| s.eq_ignore_ascii_case(l)) {
                        t = &t[..t.len() - l.len()];
                        break;
                    }
                }
                Ok(format!(" {prefix} {} {suffix} ", t.trim()))
            }
            "select" | "insert" | "update" | "delete" | "script" | "if" | "when" | "otherwise" | "mapper" | "" => {
                Ok(format!(" {t} "))
            }
            _ => Err(invalid(format!("暂不支持节点 {}", n.kind))),
        }
    }
    let mut parser = quick_xml::Reader::from_str(input);
    let mut stack = vec![Node::default()];
    let text = |body: String| Node { kind: "text".into(), body, ..Default::default() };
    let mut count = 0;
    loop {
        count += 1;
        if count > 30000 || stack.len() > 50 {
            return Err(invalid("映射层级或节点过多"));
        }
        match parser.read_event().map_err(|e| invalid(format!("XML 字节位置 {}  {e}", parser.error_position())))? {
            Event::Start(el) => {
                let mut n =
                    Node { kind: String::from_utf8_lossy(el.name().as_ref()).to_lowercase(), ..Default::default() };
                for attr in el.attributes() {
                    let (k, v) = attr
                        .map(|a| {
                            (
                                String::from_utf8_lossy(a.key.as_ref()).into_owned(),
                                a.unescape_value().map(|v| v.into_owned()),
                            )
                        })
                        .map_err(|_| invalid("无效 XML 属性"))?;
                    n.attrs.insert(k, v.map_err(|_| invalid("属性转义有误"))?);
                }
                stack.push(n);
            }
            Event::Text(t) => stack.last_mut().unwrap().children.push(text(String::from_utf8_lossy(&t).into_owned())),
            Event::CData(t) => stack.last_mut().unwrap().children.push(text(String::from_utf8_lossy(&t).into_owned())),
            Event::GeneralRef(r) => {
                let raw = format!("&{};", String::from_utf8_lossy(&r));
                stack
                    .last_mut()
                    .unwrap()
                    .children
                    .push(text(quick_xml::escape::unescape(&raw).map_err(|_| invalid("未知实体"))?.into_owned()));
            }
            Event::End(_) => {
                if stack.len() < 2 {
                    return Err(invalid("结束标签不匹配"));
                }
                let node = stack.pop().unwrap();
                stack.last_mut().unwrap().children.push(node);
            }
            Event::Eof => break,
            Event::DocType(_) | Event::Empty(_) => return Err(invalid("请只提供语句本身，不使用 DTD 或外部引用")),
            _ => {}
        }
    }
    if stack.len() != 1 {
        return Err(invalid("XML 标签未闭合"));
    }
    let sql = expand(&stack[0], parameters, &mut BTreeMap::new(), literal, &mut 40_000)?;
    if sql.trim().is_empty() {
        return Err(invalid("未生成 SQL，请检查条件"));
    }
    Ok(sql.trim().to_owned())
}

fn split_text(s: &str, m: usize, a: &str) -> io::Result<String> {
    let n = if m == 2 { 1 } else { repeat(a, 1_000_000)? };
    let mut blocks = Vec::new();
    if m == 0 {
        let lines = s.lines().collect::<Vec<_>>();
        if lines.len().div_ceil(n) > 10000 {
            return Err(invalid("预览最多 10000 段，请增大每段行数"));
        }
        for row in lines.chunks(n) {
            blocks.push(row.join("\n"))
        }
    } else if m == 1 {
        let mut current = String::new();
        for (i, ch) in s.chars().enumerate() {
            if i > 0 && i % n == 0 {
                blocks.push(std::mem::take(&mut current))
            }
            if blocks.len() > 10000 {
                return Err(invalid("预览最多 10000 段"));
            }
            current.push(ch)
        }
        if !current.is_empty() {
            blocks.push(current)
        }
    } else {
        let re = regex::Regex::new(r"\n[ \t]*\n+").unwrap();
        blocks = re.split(s).filter(|v| !v.is_empty()).map(str::to_owned).take(10001).collect();
    }
    if blocks.len() > 10000 {
        return Err(invalid("预览最多 10000 段"));
    }
    Ok(blocks
        .iter()
        .enumerate()
        .map(|(i, part)| format!("── 第 {} 段 ──\n{part}", i + 1))
        .collect::<Vec<_>>()
        .join("\n\n"))
}
fn columns(text: &str, m: usize, keys: &str) -> io::Result<String> {
    let delim = if m == 1 { b',' } else { b'\t' };
    let data = if m == 2 {
        text.lines().map(|line| line.split_whitespace().collect::<Vec<_>>().join("\t")).collect::<Vec<_>>().join("\n")
    } else {
        text.into()
    };
    let mut rd = csv::ReaderBuilder::new().delimiter(delim).has_headers(false).from_reader(data.as_bytes());
    let mut out = csv::WriterBuilder::new().delimiter(delim).from_writer(Vec::new());
    let mut selection = vec![];
    for record in rd.records() {
        let row = record.map_err(|e| invalid(e.to_string()))?;
        if selection.is_empty() {
            for name in keys.split([',', '，']).map(str::trim) {
                let index = if let Ok(n) = name.parse::<usize>() {
                    n.checked_sub(1)
                } else {
                    row.iter().position(|k| k == name)
                };
                let i = index
                    .filter(|k| *k < row.len())
                    .ok_or_else(|| invalid(format!("找不到列 {name}，列号从 1 开始")))?;
                if selection.len() >= 256 || selection.contains(&i) {
                    return Err(invalid("请使用不重复的列，最多 256 列"));
                }
                selection.push(i);
            }
        }
        out.write_record(selection.iter().map(|&k| &row[k]))?;
    }
    String::from_utf8(out.into_inner().map_err(|_| invalid("输出失败"))?).map_err(|_| invalid("编码无效"))
}
fn filter(s: &str, m: usize, a: &str) -> io::Result<String> {
    if a.is_empty() {
        return Err(invalid("请输入关键词或正则表达式"));
    }
    let expr = if m < 2 { regex::escape(a) } else { a.to_string() };
    let re = RegexBuilder::new(&expr).size_limit(2_000_000).build().map_err(|e| invalid(e.to_string()))?;
    Ok(s.lines().filter(|line| re.is_match(line) == m.is_multiple_of(2)).collect::<Vec<_>>().join("\n"))
}
fn pinyin_text(s: &str, m: usize, sep: &str) -> io::Result<String> {
    use pinyin::ToPinyin;
    if sep.len() > 30 {
        return Err(invalid("分隔符过长"));
    }
    let mut result = String::new();
    let mut prev = false;
    for c in s.chars() {
        if let Some(p) = c.to_pinyin() {
            if prev {
                result.push_str(sep)
            }
            match m {
                1 => result.push(p.plain().chars().next().unwrap()),
                2 => result.push(p.plain().chars().next().unwrap().to_ascii_uppercase()),
                3 => result.push_str(p.with_tone()),
                _ => result.push_str(p.plain()),
            }
            prev = true;
        } else {
            result.push(c);
            prev = false
        }
        if result.len() > LIMIT {
            return Err(invalid("拼音结果过长"));
        }
    }
    Ok(result)
}

pub(in crate::tools) fn decode_file(path: &str, m: usize) -> io::Result<String> {
    use std::io::Read;
    let file = fs::File::open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > 2_000_000 {
        return Err(invalid("请选择 2 MB 内的文本文件"));
    }
    let mut bytes = Vec::new();
    file.take(2_000_001).read_to_end(&mut bytes)?;
    let mut offset = 0;
    let encoding = match m {
        1 => encoding_rs::UTF_8,
        2 => encoding_rs::GB18030,
        3 => encoding_rs::UTF_16LE,
        4 => encoding_rs::BIG5,
        _ => {
            if let Some((enc, skip)) = encoding_rs::Encoding::for_bom(&bytes) {
                offset = skip;
                enc
            } else if std::str::from_utf8(&bytes).is_ok() {
                encoding_rs::UTF_8
            } else {
                let mut detector = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Deny);
                detector.feed(&bytes, true);
                detector.guess(Some(b"cn"), chardetng::Utf8Detection::Allow)
            }
        }
    };
    let (decoded, invalid_data) = encoding.decode_with_bom_removal(&bytes[offset..]);
    if invalid_data || decoded.contains('\0') {
        return Err(invalid("解码失败，请切换源编码或选择纯文本文件"));
    }
    Ok(format!("{}  ·  {} 字节\n\n{}", encoding.name(), bytes.len(), decoded))
}
fn date_input(s: &str) -> io::Result<NaiveDate> {
    NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").map_err(|_| invalid("请填写 YYYY-MM-DD 日期"))
}
fn month(s: &str, m: usize) -> io::Result<String> {
    let date = date_input(s)?;
    if m == 1 {
        return Ok(format!(
            "日期  {date}\n星期  {}\n年内第 {} 天\nISO 周  {}-W{:02}",
            date.weekday().number_from_monday(),
            date.ordinal(),
            date.iso_week().year(),
            date.iso_week().week()
        ));
    }
    let first = date.with_day(1).unwrap();
    let mut out = format!(
        "{} 年 {} 月    ·    [ ] 表示所选日期\n\n 一    二    三    四    五    六    日\n",
        date.year(),
        date.month()
    );
    let mut index = first.weekday().num_days_from_monday();
    out.push_str(&"     ".repeat(index as usize));
    for n in 1..=31 {
        let Some(d) = date.with_day(n) else { break };
        if d == date {
            write!(out, "[{n:02}] ").unwrap()
        } else {
            write!(out, " {n:02}  ").unwrap()
        }
        index += 1;
        if index % 7 == 0 {
            out.push('\n')
        }
    }
    Ok(out)
}
fn working(s: &str, a: &str, b: &str, m: usize) -> io::Result<String> {
    let from = date_input(s)?;
    let mut extra = BTreeMap::new();
    for date in b.split([',', '，', ' ', '\n']).filter(|v| !v.is_empty()) {
        extra.insert(date_input(date.trim_start_matches('+'))?, date.starts_with('+'));
    }
    let work = |day: NaiveDate| *extra.get(&day).unwrap_or(&(day.weekday().number_from_monday() <= 5));
    if m == 0 {
        let to = date_input(a)?;
        let count = (to - from).num_days();
        if !(0..=36600).contains(&count) {
            return Err(invalid("请校对起止日期，最大跨度 100 年"));
        }
        let business = (0..=count).filter(|&i| work(from + Duration::days(i))).count();
        return Ok(format!("工作日    {business} 天\n非工作日  {} 天\n日历天    {} 天\n\n含起止日。默认周一至周五，法定节假日与补班按自填日期。",count+1-business as i64,count+1));
    }
    let n = a.trim().parse::<i32>().map_err(|_| invalid("请填写正负工作日数"))?;
    if n.unsigned_abs() > 36600 {
        return Err(invalid("请将工作日数控制在 36600 以内"));
    }
    let mut left = n.unsigned_abs();
    let mut target = from;
    while left > 0 {
        target = target.checked_add_signed(Duration::days(n.signum() as i64)).ok_or_else(|| invalid("日期超出范围"))?;
        if work(target) {
            left -= 1
        }
    }
    Ok(format!("{target}\n不计起始日，默认周一至周五"))
}
fn groups(s: &str, a: &str, m: usize) -> io::Result<String> {
    let mut list = s.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>();
    if list.is_empty() || list.len() > 10000 {
        return Err(invalid("每人一行，最多一万人"));
    }
    let n = repeat(a, list.len())?;
    let groups = if m == 1 { list.len().div_ceil(n) } else { n };
    for i in 0..list.len() {
        let j = i + random_index(list.len() - i)?;
        list.swap(i, j)
    }
    let mut result = vec![vec![]; groups];
    for (i, name) in list.into_iter().enumerate() {
        result[i % groups].push(name)
    }
    Ok(result
        .iter()
        .enumerate()
        .map(|(i, g)| format!("第 {} 组（{} 人）\n{}", i + 1, g.len(), g.join("、")))
        .collect::<Vec<_>>()
        .join("\n\n"))
}
fn ledger(s: &str, m: usize) -> io::Result<String> {
    let mut total = (0i64, 0i64);
    let mut rows = BTreeMap::<String, i64>::new();
    let mut csv = csv::Writer::from_writer(Vec::new());
    csv.write_record(["日期", "分类", "金额", "备注"])?;
    for (i, r) in s.lines().enumerate() {
        let mut parts = r.split_whitespace();
        if r.trim().is_empty() {
            continue;
        }
        let day = date_input(parts.next().unwrap())?;
        let key = parts.next().ok_or_else(|| invalid(format!("第 {} 行缺少分类", i + 1)))?;
        let value = parts.next().ok_or_else(|| invalid(format!("第 {} 行缺少金额", i + 1)))?;
        let mut money = value.trim_start_matches(['-', '+']).split('.');
        let whole = money.next().unwrap_or_default();
        let frac = money.next().unwrap_or("");
        if whole.is_empty()
            || whole.len() > 11
            || frac.len() > 2
            || money.next().is_some()
            || !whole.bytes().chain(frac.bytes()).all(|v| v.is_ascii_digit())
            || ["--", "-+", "++", "+-"].iter().any(|p| value.starts_with(p))
        {
            return Err(invalid(format!("第 {} 行金额无效，最多两位小数", i + 1)));
        }
        let n = whole.parse::<i64>().unwrap() * 100 + format!("{frac:0<2}").parse::<i64>().unwrap();
        let cents = if value.starts_with('-') { -n } else { n };
        let sum = if cents >= 0 { &mut total.0 } else { &mut total.1 };
        *sum = sum.checked_add(cents).ok_or_else(|| invalid("金额过大"))?;
        let group = match m {
            0 => key.into(),
            1 => day.format("%Y-%m").to_string(),
            _ => day.to_string(),
        };
        *rows.entry(group).or_default() += cents;
        let safe = |s: &str| if s.starts_with(['+', '-', '@', '=']) { format!("'{s}") } else { s.to_string() };
        csv.write_record([day.to_string(), safe(key), value.to_string(), safe(&parts.collect::<Vec<_>>().join(" "))])?;
    }
    if m == 3 {
        return String::from_utf8(csv.into_inner().map_err(|_| invalid("输出失败"))?).map_err(|_| invalid("无效编码"));
    }
    let fmt =
        |v: i64| format!("{}{}.{:02}", if v < 0 { "-" } else { "" }, v.unsigned_abs() / 100, v.unsigned_abs() % 100);
    let detail = rows.iter().map(|(key, n)| format!("{key}    {}", fmt(*n))).collect::<Vec<_>>().join("\n");
    Ok(format!("收入  {}    支出  {}    结余  {}\n\n{detail}", fmt(total.0), fmt(-total.1), fmt(total.0 + total.1)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn toolbox_samples() {
        for id in (91..=103).chain(115..=118) {
            let (s, a, b) = sample(id, 0);
            let ret = run(id, 0, s, a, b, &AtomicUsize::new(0)).unwrap_or_else(|e| panic!("工具 {id} {e}"));
            assert!(!ret.is_empty(), "工具 {id}");
        }
    }
    #[test]
    fn sql_does_not_execute_or_replace_text() {
        let s = "SELECT '?' AS a, ? -- ?\n WHERE name = ?";
        let q = parameters(s, &parse(r#"[20,"O'Neil"]"#).unwrap(), false).unwrap();
        assert_eq!(q, "SELECT '?' AS a, 20 -- ?\n WHERE name = 'O''Neil'");
        assert!(parameters(s, &serde_json::json!([1]), false).is_err());
        let (xml, a, _) = sample(99, 0);
        let out = mybatis(xml, &parse(a).unwrap(), true).unwrap();
        assert!(out.contains("2,5,7") && out.contains("'样品'"));
        assert!(mybatis("<script><include refid=\"outside\"/></script>", &Value::Null, true).is_err());
        let (s, a, _) = sample(96, 0);
        assert!(ddl(s, a, 0, true).unwrap().contains("java.math.BigDecimal amount"));
        assert!(ddl(s, a, 1, false).unwrap().contains("DECIMAL(12,2)"));
    }
    #[test]
    fn schema_and_dates() {
        assert!(schema("1", r#"{"type":"string"}"#, 0).unwrap().contains("未通过"));
        assert!(schema("1", r#"{"$ref":"https://example.invalid/a"}"#, 0).is_err());
        assert!(working("2026-12-21", "2026-12-27", "+2026-12-26", 0).unwrap().contains("6 天"));
        assert!(ledger("2026-01-01 收入 0.10\n2026-01-01 收入 0.20", 0).unwrap().contains("0.30"));
        assert!(ledger("2026-01-01 收入 --5", 0).is_err());
        assert!(jwt("aa.bb.cc", 0).is_err());
    }
}
