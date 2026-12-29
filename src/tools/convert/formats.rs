//! 开发和日常工具复用现有文字工作区，文件读取、解析和生成仅在工具工作线程执行。
use super::*;
use chrono::{DateTime, NaiveDate, NaiveDateTime, TimeZone, Timelike, Utc};
use chrono_tz::Tz;
use std::str::FromStr;

pub(super) fn run(
    id: usize,
    mode: usize,
    input: &str,
    a: &str,
    b: &str,
    out: &mut Output,
    stop: &AtomicUsize,
) -> io::Result<String> {
    let s = input.trim();
    match id {
        62 if mode == 2 => json_path(s, a.trim()),
        62 => tree(s, if mode == 1 { a.trim() } else { "" }),
        63 => diff_json(s, a.trim(), mode),
        64 => java(s, mode == 1),
        65 => yaml(s, mode == 0),
        66 => cron(s, mode, a.trim(), b.trim()),
        67 => sql_rows(s, mode, a.trim()),
        68 => xlsx_read(input, a.trim(), &mut out.preview, stop),
        69 => xlsx_write(s, a.trim(), out, stop),
        70 if mode == 3 => Ok(input.to_owned()),
        70 => markdown(input, mode),
        71 => md_grid(input, mode, &mut out.preview),
        72 => chinese(input, mode == 0),
        73 => replace_rules(input, a, mode),
        74 => image_data(input, mode),
        75 => timezone(s, mode, a.trim(), b.trim()),
        76 => countdown(s, if mode == 1 { a.trim() } else { "" }),
        77 => {
            if mode == 3 {
                return Ok(input.into());
            }
            let lines: Vec<_> = input
                .lines()
                .filter(|s| !s.trim().is_empty())
                .filter_map(|line| {
                    let t = line.trim_start().strip_prefix("- ").unwrap_or(line.trim_start());
                    let done = t.starts_with("[x]") || t.starts_with("[X]") || t.starts_with('☑');
                    if mode == 1 && done || mode == 2 && !done {
                        return None;
                    }
                    let body = ["[ ]", "[x]", "[X]", "☐", "☑"]
                        .iter()
                        .find_map(|s| t.strip_prefix(s))
                        .unwrap_or(t)
                        .trim_start();
                    Some(format!("{} {body}", if done { "☑" } else { "☐" }))
                })
                .collect();
            Ok(lines.join("\n"))
        }
        89 => templates(input, a, mode),
        _ => Err(invalid("未找到对应操作")),
    }
}

fn json(text: &str) -> io::Result<Value> {
    serde_json::from_str(text).map_err(|e| json_error(&e, text))
}

fn tree(raw: &str, needle: &str) -> io::Result<String> {
    fn walk(value: &Value, key: &str, path: &str, depth: usize, q: &str, result: &mut String) -> io::Result<()> {
        let summary = match value {
            Value::Object(fields) => format!("{{ {} 个字段 }}", fields.len()),
            Value::Array(items) => format!("[ {} 项 ]", items.len()),
            _ => value.to_string(),
        };
        if q.is_empty() || key.to_lowercase().contains(q) || summary.to_lowercase().contains(q) {
            if q.is_empty() {
                let pad = "  ".repeat(depth);
                let mark = if value.is_array() || value.is_object() { "▾" } else { "·" };
                let key = if key.contains(['\r', '\n', '\t']) { serde_json::to_string(key)? } else { key.to_owned() };
                writeln!(result, "{pad}{mark} {key}    {summary}").unwrap();
            } else {
                writeln!(result, "{}    {summary}", if path.is_empty() { "$" } else { path }).unwrap();
            }
        }
        if result.len() > LIMIT || path.len() > 8192 {
            return Err(invalid("JSON 层级或输出过长"));
        }
        if let Value::Array(list) = value {
            for (i, v) in list.iter().enumerate() {
                walk(v, &format!("[{i}]"), &format!("{path}/{i}"), depth + 1, q, result)?
            }
        } else if let Value::Object(fields) = value {
            for (k, v) in fields {
                let name = k.replace('~', "~0").replace('/', "~1");
                walk(v, k, &format!("{path}/{name}"), depth + 1, q, result)?;
            }
        }
        Ok(())
    }
    let mut result = String::new();
    walk(&json(raw)?, "$", "", 0, &needle.to_lowercase(), &mut result)?;
    Ok(if result.is_empty() { "未找到匹配节点".into() } else { result })
}

fn diff_json(left: &str, right: &str, mode: usize) -> io::Result<String> {
    fn compare(a: Option<&Value>, b: Option<&Value>, path: &str, mode: usize, out: &mut String) -> io::Result<()> {
        if path.len() > 8192 || out.len() > LIMIT {
            return Err(invalid("差异过多，请缩小范围"));
        }
        match (a, b) {
            (Some(Value::Object(l)), Some(Value::Object(r))) => {
                for key in l.keys().chain(r.keys().filter(|k| !l.contains_key(*k))) {
                    let name = key.replace('~', "~0").replace('/', "~1");
                    compare(l.get(key), r.get(key), &format!("{path}/{name}"), mode, out)?;
                }
            }
            (Some(Value::Array(l)), Some(Value::Array(r))) => {
                for i in 0..l.len().max(r.len()) {
                    compare(l.get(i), r.get(i), &format!("{path}/{i}"), mode, out)?;
                }
            }
            (None, Some(v)) if matches!(mode, 0 | 1) => writeln!(out, "+ {path}    {v}").unwrap(),
            (Some(v), None) if matches!(mode, 0 | 2) => writeln!(out, "− {path}    {v}").unwrap(),
            (Some(x), Some(y)) if x != y && matches!(mode, 0 | 3) => writeln!(out, "~ {path}    {x} → {y}").unwrap(),
            _ => {}
        }
        Ok(())
    }
    let mut out = String::new();
    compare(Some(&json(left)?), Some(&json(right)?), "$", mode, &mut out)?;
    Ok(if out.is_empty() { "当前范围内没有差异".to_owned() } else { out })
}

/// 只分析字段声明，不加载类、执行构造方法或求值初始表达式。
fn java(s: &str, typescript: bool) -> io::Result<String> {
    if s.len() > 256_000 {
        return Err(invalid("类声明请控制在 256 KB 内"));
    }
    let re = |p: &str| regex::Regex::new(p).unwrap();
    let clean = re(r"(?s)/\*.*?\*/|//[^\n]*").replace_all(s, " ");
    let class = re(r"\bclass\s+([A-Za-z_]\w*)\s*(?:extends\s+[^\{]*)?\{");
    let name = class.captures(&clean).and_then(|m| m.get(1)).map_or("Root", |m| m.as_str());
    let mut defs = HashMap::<String, Vec<(String, String)>>::new();
    let field = re(
        r"^(?:(?:private|protected|public|final|volatile|transient)\s+)*([\w.]+(?:\s*<[\w.<>, ?]+>)?(?:\[\])?)\s+(\w+)\s*(?:=.+)?$",
    );
    let rename = re(r#"@JsonProperty\s*\(\s*"(.*?)"\s*\)"#);
    let annotation = re(r"@\w+(?:\([^)]*\))?");
    let mut current = name.to_owned();
    let mut depth = 0usize;
    let mut scope: Vec<(String, usize)> = vec![];
    for part in clean.split_inclusive([';', '{', '}']) {
        if part.ends_with('{') {
            depth += 1;
            if let Some(found) = class.captures(part) {
                scope.push((current, depth));
                current = found[1].to_string();
            }
        } else if part.ends_with('}') {
            if scope.last().is_some_and(|(_, level)| *level == depth) {
                current = scope.pop().unwrap().0
            }
            depth = depth.saturating_sub(1);
        } else if depth == scope.last().map_or(0, |v| v.1)
            && !part.split_whitespace().any(|v| v == "static" || v == "import" || v == "package")
        {
            let line = annotation.replace_all(part, "");
            let Some(fields) = field.captures(line.trim_end_matches(';').trim()) else { continue };
            let key = rename.captures(part).map_or_else(|| fields[2].to_owned(), |v| v[1].to_owned());
            let ty = fields[1].replace(' ', "");
            let group = defs.entry(current.clone()).or_default();
            if group.iter().any(|(k, _)| k == &key) {
                return Err(invalid("Java 字段重复"));
            }
            group.push((key, ty));
        }
    }
    fn value(
        ty: &str,
        d: &HashMap<String, Vec<(String, String)>>,
        depth: usize,
        remaining: &mut usize,
    ) -> io::Result<Value> {
        if depth > 10 {
            return Ok(Value::Null);
        }
        if *remaining == 0 {
            return Err(invalid("嵌套类型过多"));
        }
        *remaining -= 1;
        let base = ty.split('<').next().unwrap_or(ty).rsplit('.').next().unwrap_or(ty);
        if let Some(t) = ty.strip_suffix("[]").or_else(|| {
            if matches!(base, "List" | "ArrayList" | "Set" | "Collection" | "HashSet") {
                ty.split_once('<')?.1.strip_suffix('>')
            } else {
                None
            }
        }) {
            return Ok(Value::Array(vec![value(t, d, depth + 1, remaining)?]));
        }
        if let Some(fields) = d.get(base) {
            let mut obj = serde_json::Map::new();
            for (key, t) in fields {
                obj.insert(key.clone(), value(t, d, depth + 1, remaining)?);
            }
            return Ok(Value::Object(obj));
        }
        Ok(match base {
            "boolean" | "Boolean" => Value::Bool(false),
            "Integer" | "int" | "Long" | "long" | "Short" | "short" | "Double" | "double" | "float" | "Float"
            | "byte" | "BigDecimal" | "BigInteger" => Value::from(0),
            "Map" | "HashMap" | "Object" => serde_json::json!({}),
            _ => Value::String(String::new()),
        })
    }
    if !defs.contains_key(name) {
        return Err(invalid("没有解析到实体字段，请提供带分号的 Java 字段声明"));
    }
    let root = value(name, &defs, 0, &mut 10000)?;
    if typescript {
        let mut budget = LIMIT;
        Ok(format!("export type {name} = {};", ts_type(&root, 0, &mut budget)?))
    } else {
        Ok(serde_json::to_string_pretty(&root)?)
    }
}

fn yaml(s: &str, read: bool) -> io::Result<String> {
    if s.len() > 262144 {
        return Err(invalid("YAML 互转单次最多 256 KiB"));
    }
    if read {
        if regex::Regex::new(r"(?m)(?:^|[\s\[\{,])(?:[&*][^\s,\]}]+|![^\s]+)").unwrap().is_match(s) {
            return Err(invalid("仅接受普通 YAML 数据，不支持锚点、别名或自定义标签"));
        }
        let value: Value = yaml_serde::from_str(s).map_err(|e| invalid(format!("YAML 格式错误 {e}")))?;
        Ok(serde_json::to_string_pretty(&value)?)
    } else {
        yaml_serde::to_string(&json(s)?).map_err(|e| invalid(format!("YAML 转换失败 {e}")))
    }
}
fn zone(s: &str) -> io::Result<Tz> {
    let name = match s.trim() {
        "" | "北京" | "上海" | "中国" => "Asia/Shanghai",
        "香港" => "Asia/Hong_Kong",
        "台北" => "Asia/Taipei",
        "东京" => "Asia/Tokyo",
        "新加坡" => "Asia/Singapore",
        "纽约" => "America/New_York",
        "伦敦" => "Europe/London",
        "悉尼" => "Australia/Sydney",
        "巴黎" => "Europe/Paris",
        "洛杉矶" => "America/Los_Angeles",
        "柏林" => "Europe/Berlin",
        "芝加哥" => "America/Chicago",
        "首尔" => "Asia/Seoul",
        v => v,
    };
    chrono_tz::TZ_VARIANTS
        .iter()
        .copied()
        .find(|tz| tz.name().eq_ignore_ascii_case(name))
        .ok_or_else(|| invalid("未知时区，请填写城市或 IANA 名称，如 Europe/London"))
}
fn instant() -> io::Result<DateTime<Utc>> {
    DateTime::from_timestamp_millis(now() as i64).ok_or_else(|| invalid("系统时间超出范围"))
}
fn timezone(s: &str, mode: usize, from: &str, to: &str) -> io::Result<String> {
    let input = zone(from)?;
    let t = if mode == 1 {
        instant()?.with_timezone(&input)
    } else {
        let local = NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S")
            .or_else(|_| NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M"))
            .map_err(|_| invalid("时间格式为 YYYY-MM-DD HH:mm 或 HH:mm:ss"))?;
        input.from_local_datetime(&local).single().ok_or_else(|| invalid("该时间不存在或落在夏令时重复时段，请调整"))?
    };
    let mut lines = vec![format!("{}    {}", input, t.format("%F %T %:z"))];
    for region in to.split([',', '，', ';']).filter(|q| !q.trim().is_empty()).take(32) {
        let target = zone(region)?;
        lines.push(format!("{}    {}", target, t.with_timezone(&target).format("%F %T %:z")));
    }
    if lines.len() < 2 {
        return Err(invalid("请填写目标时区，多个时区用逗号分开"));
    }
    Ok(lines.join("\n"))
}
fn cron(s: &str, m: usize, arg: &str, tz: &str) -> io::Result<String> {
    if s.len() > 300 {
        return Err(invalid("Cron 表达式过长"));
    }
    let z = zone(if matches!(m, 3 | 4) { tz } else { arg })?;
    let pattern = if m == 0 {
        s.to_owned()
    } else if m == 5 {
        format!("0 */{} * * * *", repeat(s, 59)?)
    } else {
        let time = chrono::NaiveTime::parse_from_str(s, "%H:%M")
            .or_else(|_| chrono::NaiveTime::parse_from_str(s, "%H:%M:%S"))
            .map_err(|_| invalid("请输入 HH:mm 或 HH:mm:ss"))?;
        let day = match m {
            1 => "* * *".to_string(),
            2 => "* * MON-FRI".into(),
            3 => format!(
                "* * {}",
                arg.parse::<u8>().ok().filter(|n| *n <= 6).ok_or_else(|| invalid("星期输入 0～6，周日为 0"))?
            ),
            _ => format!("{} * *", repeat(arg, 31)?),
        };
        format!("{} {} {} {day}", time.second(), time.minute(), time.hour())
    };
    let sched = croner::Cron::from_str(&pattern).map_err(|e| invalid(format!("无效的 Cron 表达式 {e}")))?;
    let mut output = format!("{pattern}\n\n{}\n\n接下来 5 次    {z}", sched.describe());
    let mut t = instant()?.with_timezone(&z);
    for _ in 0..5 {
        match sched.find_next_occurrence(&t, false) {
            Ok(next) => {
                t = next;
                write!(output, "\n{}", t.format("%F %T %:z")).unwrap();
            }
            Err(_) => {
                output.push_str("\n无后续执行时间");
                break;
            }
        }
    }
    Ok(output)
}
fn countdown(s: &str, base: &str) -> io::Result<String> {
    let parse = |v: &str| NaiveDate::parse_from_str(v, "%Y-%m-%d").map_err(|_| invalid("每行填写「名称 YYYY-MM-DD」"));
    let today = date(now());
    let from = parse(if base.is_empty() { &today } else { base })?;
    let mut result = vec![];
    for line in s.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let (name, d) = line.rsplit_once(char::is_whitespace).unwrap_or((line, line));
        let days = (parse(d)? - from).num_days();
        result.push((
            days,
            format!(
                "{name}    {d}    {}",
                match days.cmp(&0) {
                    std::cmp::Ordering::Less => format!("已过 {} 天", days.abs()),
                    std::cmp::Ordering::Equal => "就是今天".into(),
                    _ => format!("还有 {days} 天"),
                }
            ),
        ));
        if result.len() > 5000 {
            return Err(invalid("最多 5000 个日期"));
        }
    }
    result.sort_by_key(|a| (a.0 < 0, a.0.abs()));
    Ok(result.into_iter().map(|v| v.1).collect::<Vec<_>>().join("\n"))
}

fn sql_rows(input: &str, mode: usize, table_name: &str) -> io::Result<String> {
    let quote = |id: &str| -> io::Result<String> {
        let id = id.trim();
        if id.len() > 256 || id.is_empty() || !id.chars().all(|c| c == '_' || c.is_alphanumeric()) {
            return Err(invalid("表名和列名只支持中文、字母、数字及下划线"));
        }
        Ok(format!("\"{id}\""))
    };
    let table_name = table_name.split('.').map(quote).collect::<io::Result<Vec<_>>>()?.join(".");
    let literal = |s: &str| format!("'{}'", s.replace('\'', "''"));
    let mut result = String::new();
    let (columns, rows) = if mode == 2 {
        let values: Vec<JsonRow<'_>> =
            serde_json::from_str(input).map_err(|_| invalid("请填写 JSON 对象数组，字段名不能重复"))?;
        let first = values.first().ok_or_else(|| invalid("没有数据"))?;
        let cols = first.0.iter().map(|p| p.0.clone()).collect::<Vec<_>>();
        let mut rows = vec![];
        for row in values {
            if row.0.len() != cols.len() {
                return Err(invalid("每行字段必须一致"));
            }
            let map = row.0.into_iter().collect::<HashMap<_, _>>();
            let mut vals = vec![];
            for c in &cols {
                let v = map.get(c).ok_or_else(|| invalid("每行字段必须一致"))?.get();
                vals.push(match v {
                    "null" => "NULL".into(),
                    "true" | "false" => v.to_uppercase(),
                    _ if v.starts_with('"') => literal(&serde_json::from_str::<String>(v)?),
                    _ if v.starts_with(['{', '[']) => literal(v),
                    _ => v.into(),
                });
            }
            rows.push(vals);
        }
        (cols, rows)
    } else {
        let mut r =
            csv::ReaderBuilder::new().delimiter(if mode == 1 { b'\t' } else { b',' }).from_reader(input.as_bytes());
        let cols = r.headers()?.iter().map(String::from).collect::<Vec<_>>();
        let mut rows = vec![];
        for row in r.records() {
            let cells = row?;
            rows.push(cells.iter().map(literal).collect::<Vec<_>>());
            if rows.len().saturating_mul(cols.len()) > 300_000 {
                return Err(invalid("最多 30 万个单元格"));
            }
        }
        (cols, rows)
    };
    let names = columns.iter().map(|v| quote(v)).collect::<io::Result<Vec<_>>>()?;
    if rows.is_empty() || names.is_empty() || names.iter().collect::<HashSet<_>>().len() != names.len() {
        return Err(invalid("需要唯一表头和至少一条记录"));
    }
    let prefix = format!("INSERT INTO {table_name} ({}) VALUES (", names.join(", "));
    for row in rows {
        writeln!(result, "{prefix}{});", row.join(", ")).unwrap();
        if result.len() > LIMIT {
            return Err(invalid("生成语句过多，建议分批转换"));
        }
    }
    Ok(result)
}
fn active(stop: &AtomicUsize) -> io::Result<()> {
    if stop.load(Ordering::Relaxed) == usize::MAX {
        Err(io::Error::new(io::ErrorKind::Interrupted, "已取消"))
    } else {
        Ok(())
    }
}

/// 悬停与工具箱共用解压上限和工作簿打开校验，预览只走顺序读取，不构造整个矩形表格。
fn open_xlsx(path: &str, stop: &AtomicUsize) -> io::Result<calamine::Xlsx<std::io::BufReader<fs::File>>> {
    use calamine::{Reader, Xlsx};
    let f = fs::File::open(path)?;
    if !f.metadata()?.is_file() || f.metadata()?.len() > 32 * 1024 * 1024 {
        return Err(invalid("请选择 32 MB 以内的 XLSX 文件"));
    }
    let mut z = zip::ZipArchive::new(std::io::BufReader::new(f)).map_err(|_| invalid("请选择普通 XLSX 工作簿"))?;
    if z.len() > 4000 {
        return Err(invalid("工作簿的内部文件数量过多"));
    }
    let mut size = 0u64;
    for i in 0..z.len() {
        active(stop)?;
        size = size.saturating_add(z.by_index_raw(i)?.size());
        if size > 96 * 1024 * 1024 {
            return Err(invalid("工作簿展开后过大，请拆分工作表"));
        }
    }
    Xlsx::new(z.into_inner()).map_err(|_| invalid("无法读取工作簿"))
}
pub(crate) fn sheet_preview(path: &str) -> io::Result<Vec<Vec<String>>> {
    use calamine::{Data, Reader};
    let mut book = open_xlsx(path, &AtomicUsize::new(0))?;
    let name = book.sheet_names().into_iter().next().ok_or_else(|| invalid("缺少工作表"))?;
    let mut cells = book.worksheet_cells_reader(&name).map_err(|_| invalid("无法读取工作表"))?;
    let mut rows = Vec::new();
    for _ in 0..4096 {
        let Some(cell) = cells.next_cell().map_err(|_| invalid("读取工作表失败"))? else { break };
        let (y, x) = cell.get_position();
        if y >= 120 {
            break;
        }
        if x >= 8 {
            continue;
        }
        rows.resize_with(rows.len().max(y as usize + 1), Vec::new);
        let row = &mut rows[y as usize];
        row.resize(row.len().max(x as usize + 1), String::new());
        row[x as usize] = Data::from(cell.get_value().clone()).to_string().chars().take(80).collect();
    }
    Ok(rows)
}
/// 只读本地 XLSX 的单个工作表。逐个单元格处理，稀疏表不会按声明的最大行列分配内存。
fn xlsx_read(path: &str, sheet: &str, grid: &mut Grid, stop: &AtomicUsize) -> io::Result<String> {
    use calamine::{Data, Reader};
    let mut book = open_xlsx(path, stop)?;
    let names = book.sheet_names();
    let sheet =
        if sheet.is_empty() { names.first().ok_or_else(|| invalid("工作簿没有可读的表"))? } else { sheet };
    if !names.iter().any(|s| s == sheet) {
        return Err(invalid(format!("可用工作表 {}", names.join("、"))));
    }
    let mut r = book.worksheet_cells_reader(sheet).map_err(|e| invalid(format!("工作表读取失败 {e}")))?;
    let mut data = BTreeMap::<u32, BTreeMap<u32, Value>>::new();
    let mut n = 0;
    let mut input_bytes = 0usize;
    while let Some(cell) = r.next_cell().map_err(|e| invalid(e.to_string()))? {
        active(stop)?;
        let (y, x) = cell.get_position();
        let v = match Data::from(cell.get_value().clone()) {
            Data::Empty => continue,
            Data::Int(n) => Value::from(n),
            Data::Bool(b) => Value::from(b),
            Data::Float(num) if num.fract() == 0. && num.abs() <= 9_007_199_254_740_991. => Value::from(num as i64),
            Data::Float(num) => Value::from(num),
            other => Value::String(other.to_string()),
        };
        n += 1;
        input_bytes = input_bytes.saturating_add(v.as_str().map_or(16, str::len));
        if n > 300_000 || input_bytes > 8_000_000 || x >= 2048 {
            return Err(invalid("超出表格读取范围，请缩小工作表"));
        }
        data.entry(y).or_default().insert(x, v);
    }
    let (_, head) = data.pop_first().ok_or_else(|| invalid("表格没有内容"))?;
    let mut keys = BTreeMap::new();
    let mut uniq = HashSet::new();
    for (i, v) in head {
        let name = v.as_str().map_or_else(|| v.to_string(), |s| s.trim().to_owned());
        if name.is_empty() || !uniq.insert(name.clone()) {
            return Err(invalid("Excel 表头不能重复或留空"));
        }
        keys.insert(i, name);
    }
    if data.len().saturating_mul(keys.len()) > 300_000 {
        return Err(invalid("最多 30 万个单元格"));
    }
    grid.columns = keys.len();
    grid.add(keys.values().map(String::as_str));
    let mut text = "[".to_owned();
    for (_, row) in data {
        active(stop)?;
        if row.keys().any(|k| !keys.contains_key(k)) {
            return Err(invalid("存在无对应表头的数据列"));
        }
        let mut object = serde_json::Map::new();
        let mut values = vec![];
        for (i, key) in &keys {
            let v = row.get(i).cloned().unwrap_or_default();
            values.push(v.as_str().map_or_else(|| v.to_string(), str::to_owned));
            object.insert(key.clone(), v);
        }
        grid.add(values.iter().map(String::as_str));
        if text.len() > 1 {
            text.push(',')
        }
        text.push('\n');
        text.push_str(&serde_json::to_string_pretty(&object)?);
        if text.len() > LIMIT {
            return Err(invalid("转换输出超过 4 MB"));
        }
    }
    text.push_str("\n]");
    Ok(text)
}
fn xlsx_write(input: &str, sheet: &str, out: &mut Output, stop: &AtomicUsize) -> io::Result<String> {
    use rust_xlsxwriter::{Color, Format, Workbook};
    let rows: Vec<JsonRow<'_>> =
        serde_json::from_str(input).map_err(|_| invalid("需要 JSON 对象数组，字段名不能为空或重复"))?;
    let mut keys = Vec::<&str>::new();
    let mut columns = HashMap::new();
    for (key, _) in rows.iter().flat_map(|r| &r.0) {
        if !columns.contains_key(key.as_str()) {
            columns.insert(key.as_str(), keys.len() as u16);
            keys.push(key);
        }
        if keys.len() > 2048 || rows.len() * keys.len() > 300000 {
            return Err(invalid("最多 2048 列，30 万个单元格"));
        }
    }
    if keys.is_empty() {
        return Err(invalid("请至少添加一个字段"));
    }
    let mut book = Workbook::new();
    let ws = book.add_worksheet();
    let err = |e: rust_xlsxwriter::XlsxError| invalid(e.to_string());
    ws.set_name(if sheet.is_empty() { "Sheet1" } else { sheet }).map_err(err)?;
    let fmt = Format::new().set_bold().set_font_color(Color::White).set_background_color(Color::RGB(0x226ad5));
    out.preview.columns = keys.len();
    out.preview.add(keys.iter().copied());
    ws.set_freeze_panes(1, 0).map_err(err)?;
    for (i, key) in keys.iter().enumerate() {
        ws.set_column_width(i as u16, 22).map_err(err)?;
        ws.write_string_with_format(0, i as u16, *key, &fmt).map_err(err)?;
    }
    let mut sample = String::new();
    for (i, row) in rows.iter().enumerate() {
        active(stop)?;
        let mut values = vec![String::new(); keys.len()];
        for (key, v) in &row.0 {
            let x = columns[key.as_str()];
            let y = i as u32 + 1;
            let raw = v.get();
            values[x as usize] = match raw {
                "true" | "false" => {
                    ws.write_boolean(y, x, raw == "true").map_err(err)?;
                    raw.into()
                }
                "null" => String::new(),
                _ if raw.starts_with('"') => {
                    let text = serde_json::from_str::<String>(raw)?;
                    // 对以等号等字符开头的单元格显式使用文本格式，保留编号和前导零。
                    ws.write_string(y, x, &text).map_err(err)?;
                    text
                }
                _ if raw.len() <= 15 && raw.parse::<f64>().is_ok_and(f64::is_finite) => {
                    ws.write_number(y, x, raw.parse::<f64>().unwrap()).map_err(err)?;
                    raw.into()
                }
                _ => {
                    ws.write_string(y, x, raw).map_err(err)?;
                    raw.into()
                }
            }
        }
        out.preview.add(values.iter().map(String::as_str));
        if i < 100 {
            writeln!(sample, "{}", values.join("\t")).unwrap()
        }
    }
    ws.autofilter(0, 0, rows.len() as u32, keys.len() as u16 - 1).map_err(err)?;
    out.workbook = Some(book.save_to_buffer().map_err(err)?);
    Ok(format!(
        "共 {} 条记录，{} 列。点另存导出完整 XLSX，预览最多 100 行。\n\n{}\n{sample}",
        rows.len(),
        keys.len(),
        keys.join("\t")
    ))
}
#[cfg(windows)]
fn chinese(text: &str, traditional: bool) -> io::Result<String> {
    use windows_sys::Win32::Globalization::*;
    let input = text.encode_utf16().collect::<Vec<_>>();
    let flag = if traditional { LCMAP_TRADITIONAL_CHINESE } else { LCMAP_SIMPLIFIED_CHINESE };
    let map = |p, n| unsafe { LCMapStringW(0x0804, flag, input.as_ptr(), input.len() as i32, p, n) };
    let size = map(null_mut(), 0);
    if size <= 0 {
        return Err(io::Error::last_os_error());
    }
    let mut buf = vec![0u16; size as usize];
    if map(buf.as_mut_ptr(), size) != size {
        return Err(io::Error::last_os_error());
    }
    Ok(String::from_utf16_lossy(&buf))
}
#[cfg(target_os = "macos")]
fn chinese(text: &str, traditional: bool) -> io::Result<String> {
    crate::macos::chinese(text, traditional)
}
fn replace_rules(text: &str, rules: &str, m: usize) -> io::Result<String> {
    let mut v = text.to_string();
    let mut report = String::new();
    if rules.trim().is_empty() || rules.len() > 65536 || rules.lines().count() > 256 {
        return Err(invalid("每行填写 原文 => 新文，最多 256 组"));
    }
    for (i, line) in rules.lines().enumerate().filter(|(_, l)| !l.trim().is_empty()) {
        let (from, to) = line.split_once("=>").ok_or_else(|| invalid(format!("第 {} 条缺少 =>", i + 1)))?;
        let from = from.trim();
        let to = to.trim().replace("\\n", "\n").replace("\\t", "\t");
        if from.is_empty() || from.len() > 1024 {
            return Err(invalid("原文不能为空或超过 1 KB"));
        }
        let reg = RegexBuilder::new(&regex::escape(from))
            .case_insensitive(m == 1)
            .build()
            .map_err(|e| invalid(e.to_string()))?;
        let n = reg.find_iter(&v).count();
        if v.len().saturating_add(n.saturating_mul(to.len())) > LIMIT {
            return Err(invalid("替换结果过长，已停止"));
        }
        writeln!(report, "{}   {from}    × {n}", i + 1).unwrap();
        v = reg.replace_all(&v, regex::NoExpand(&to)).into_owned();
    }
    Ok(if m == 2 { report } else { v })
}
fn image_data(path: &str, m: usize) -> io::Result<String> {
    if fs::metadata(path)?.len() > 2_950_000 {
        return Err(invalid("图片超过 2.95 MB，请先压缩"));
    }
    let data = fs::read(path)?;
    let ext = if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        "png"
    } else if data.starts_with(&[255, 216, 255]) {
        "jpeg"
    } else if data.starts_with(b"GIF8") {
        "gif"
    } else if data.starts_with(b"BM") {
        "bmp"
    } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        "webp"
    } else {
        return Err(invalid("支持 PNG、JPEG、GIF、BMP 和 WebP"));
    };
    let code = encode_bytes(&data)?;
    Ok(if m == 0 { format!("data:image/{ext};base64,{code}") } else { code })
}

fn markdown(s: &str, m: usize) -> io::Result<String> {
    use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
    let mut result = String::new();
    let mut heading = false;
    let mut ordered = Vec::new();
    let mut quote = 0;
    for event in Parser::new_ext(s, Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_STRIKETHROUGH)
    {
        if m == 2 && !heading && !matches!(event, Event::Start(Tag::Heading { .. })) {
            continue;
        }
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                heading = true;
                if m != 1 {
                    write!(result, "{}▌ ", "  ".repeat(level as usize - 1)).unwrap()
                }
            }
            Event::End(TagEnd::Heading(_)) => {
                heading = false;
                result.push_str(if m == 2 { "\n" } else { "\n\n" });
            }
            Event::Start(Tag::List(index)) => ordered.push(index),
            Event::End(TagEnd::List(_)) => {
                ordered.pop();
                result.push('\n');
            }
            Event::Start(Tag::Item) => {
                result.push_str(&"  ".repeat(ordered.len().saturating_sub(1).min(24)));
                if let Some(Some(n)) = ordered.last_mut() {
                    write!(result, "{n}. ").unwrap();
                    *n = n.saturating_add(1)
                } else {
                    result.push_str("• ")
                }
            }
            Event::Start(Tag::BlockQuote(_)) => quote += 1,
            Event::End(TagEnd::BlockQuote(_)) => quote -= 1,
            Event::Start(Tag::Paragraph) if quote > 0 => result.push_str("│  "),
            Event::Start(Tag::CodeBlock(_)) if m == 0 => result.push_str("┌─ 代码 ──────────────\n"),
            Event::End(TagEnd::CodeBlock) if m == 0 => result.push_str("└─────────────────\n"),
            Event::TaskListMarker(checked) => result.push_str(if checked { "☑ " } else { "☐ " }),
            Event::Text(text) | Event::Code(text) => result.push_str(&text),
            Event::Rule => result.push_str("────────────────────────\n"),
            Event::SoftBreak | Event::HardBreak | Event::End(TagEnd::Item | TagEnd::TableRow | TagEnd::TableHead) => {
                if !result.ends_with('\n') {
                    result.push('\n')
                }
            }
            Event::End(TagEnd::Paragraph) => result.push_str("\n\n"),
            Event::End(TagEnd::TableCell) => result.push('\t'),
            _ => {}
        }
        if result.len() > LIMIT {
            return Err(invalid("Markdown 内容过长"));
        }
    }
    if m == 2 && result.is_empty() {
        return Ok("没有标题".into());
    }
    Ok(result.trim().into())
}

fn md_grid(text: &str, m: usize, grid: &mut Grid) -> io::Result<String> {
    let mut align = vec![];
    let mut rows = vec![];
    if m <= 1 {
        let mut reader = csv::ReaderBuilder::new()
            .delimiter(if m == 0 { b'\t' } else { b',' })
            .has_headers(false)
            .from_reader(text.as_bytes());
        for row in reader.records() {
            let values = row?.iter().map(str::to_string).collect::<Vec<_>>();
            rows.push(values);
        }
    } else {
        let cell = |line: &str| {
            let mut cells = vec![];
            let mut v = String::new();
            let mut escape = false;
            for ch in line.trim().trim_start_matches('|').trim_end_matches('|').chars() {
                if escape {
                    if ch != '|' && ch != '\\' {
                        v.push('\\')
                    }
                    v.push(ch);
                    escape = false
                } else if ch == '\\' {
                    escape = true
                } else if ch == '|' {
                    cells.push(v.trim().to_string());
                    v.clear()
                } else {
                    v.push(ch)
                }
            }
            if escape {
                v.push('\\')
            }
            cells.push(v.trim().to_string());
            cells
        };
        for (i, line) in text.lines().filter(|s| !s.trim().is_empty()).enumerate() {
            if i == 1 {
                align = cell(line);
                if align.iter().any(|s| s.trim_matches(':').len() < 3 || !s.trim_matches(':').chars().all(|c| c == '-'))
                {
                    return Err(invalid("第二行应为 Markdown 表格分隔线"));
                }
            } else {
                rows.push(cell(line))
            }
        }
    }
    let cols = rows.first().map_or(0, Vec::len);
    if cols == 0
        || cols > 256
        || rows.iter().any(|row| row.len() != cols)
        || rows.len() * cols > 100000
        || m > 1 && align.len() != cols
    {
        return Err(invalid("请检查列数、表头和分隔线，最多 256 列、10 万个单元格"));
    }
    grid.columns = cols;
    for row in &rows {
        grid.add(row.iter().map(String::as_str))
    }
    if m == 2 {
        let mut w = csv::WriterBuilder::new().delimiter(b'\t').from_writer(Vec::new());
        for row in rows {
            w.write_record(row.iter().map(|v| {
                if v.trim_start().starts_with(['=', '+', '-', '@']) {
                    format!("'{v}")
                } else {
                    v.clone()
                }
            }))?
        }
        return String::from_utf8(w.into_inner().map_err(|_| invalid("无法写入表格"))?)
            .map_err(|_| invalid("无效的表格文字"));
    }
    let width = |s: &str| s.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum::<usize>();
    let widths =
        (0..cols).map(|i| rows.iter().map(|r| width(&r[i])).max().unwrap_or(0).clamp(4, 48)).collect::<Vec<_>>();
    let mut out = String::new();
    for (n, row) in rows.iter().enumerate() {
        out.push('|');
        for (k, v) in row.iter().enumerate() {
            let v = v.replace('\\', "\\\\").replace('|', r"\|").replace("\r\n", "<br>").replace('\n', "<br>");
            write!(out, " {v}{} |", " ".repeat(widths[k].saturating_sub(width(&v)))).unwrap();
        }
        out.push('\n');
        if n == 0 {
            out.push('|');
            for (i, &width) in widths.iter().enumerate() {
                let a = align.get(i).is_some_and(|x| x.starts_with(':'));
                let b = align.get(i).is_some_and(|x| x.ends_with(':'));
                write!(
                    out,
                    " {}{}{} |",
                    if a { ":" } else { "" },
                    "-".repeat((width - a as usize - b as usize).max(3)),
                    if b { ":" } else { "" }
                )
                .unwrap();
            }
            out.push('\n');
        }
        if out.len() > LIMIT {
            return Err(invalid("表格预览过长"));
        }
    }
    Ok(out)
}
fn templates(text: &str, vars: &str, mode: usize) -> io::Result<String> {
    let pattern = regex::Regex::new(r"\{\{\s*([^{}\n]+?)\s*\}\}").unwrap();
    if mode == 1 {
        let set = pattern.captures_iter(text).map(|c| c[1].to_string()).collect::<std::collections::BTreeSet<_>>();
        return Ok(set.into_iter().collect::<Vec<_>>().join("\n"));
    }
    let vars = json(if vars.trim().is_empty() { "{}" } else { vars })?;
    let rows = vars.as_array().map_or_else(|| std::slice::from_ref(&vars), Vec::as_slice);
    if rows.len() > 1000 || rows.is_empty() || rows.len().saturating_mul(text.len()) > LIMIT {
        return Err(invalid("模板最多 1000 组，结果最多 4 MB"));
    }
    let text = organize::expand_template(text);
    let mut out = String::new();
    for (i, row) in rows.iter().enumerate() {
        let fields = row.as_object().ok_or_else(|| invalid("变量应为对象或对象数组"))?;
        let mut offset = 0;
        for cap in pattern.captures_iter(&text) {
            let p = cap.get(0).unwrap();
            out.push_str(&text[offset..p.start()]);
            match &cap[1] {
                "序号" | "index" => out.push_str(&(i + 1).to_string()),
                key => match fields.get(key) {
                    Some(Value::String(v)) => out.push_str(v),
                    Some(v) => out.push_str(&v.to_string()),
                    None => out.push_str(p.as_str()),
                },
            }
            if out.len() > LIMIT {
                return Err(invalid("生成内容过长"));
            }
            offset = p.end();
        }
        out.push_str(&text[offset..]);
        if i + 1 < rows.len() {
            out.push('\n')
        }
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn structured_data_and_unicode() {
        assert!(tree(r#"{"a":[{"ab":"one"}]}"#, "ab").unwrap().contains("/a/0/ab"));
        assert!(diff_json(r#"{"b":1,"a":true}"#, r#"{"a":true,"b":1}"#, 0).unwrap().contains("没有差异"));
        assert!(diff_json("[1,2]", "[1,4,5]", 0).unwrap().contains("$/"));
        assert!(sql_rows("id,name\n1,X'Y", 0, "app.demo").unwrap().contains("'X''Y'"));
        assert!(sql_rows("id\n1", 0, "a;b").is_err());
        assert_eq!(chinese("漢語", false).unwrap(), "汉语");
        assert!(yaml("a: [1, 2]", true).unwrap().contains("\"a\""));
        assert!(yaml("x: &x [*x]", true).is_err());
        assert!(java("class A { private List<B> items; static class B { private boolean flag; }}", false)
            .unwrap()
            .contains("\"flag\""));
        assert!(markdown("# 报告\n\n- [x] 检查\n", 0).unwrap().contains('☑'));
        assert_eq!(templates("{{name}}-{{序号}}", r#"[{"name":"甲"},{"name":"乙"}]"#, 0).unwrap(), "甲-1\n乙-2");
    }
    #[test]
    fn files_and_dates() {
        let stop = AtomicUsize::new(0);
        let mut out = Output::default();
        let raw = r#"[{"ID":"001","列":"=1+2","数":123,"开":true}]"#;
        xlsx_write(raw, "表一", &mut out, &stop).unwrap();
        let path = std::env::temp_dir().join(format!("rack-sheet-{}-{}.xlsx", std::process::id(), now()));
        fs::write(&path, out.workbook.unwrap()).unwrap();
        let back = xlsx_read(&path.to_string_lossy(), "表一", &mut Grid::default(), &stop).unwrap();
        assert_eq!(json(raw).unwrap(), json(&back).unwrap());
        fs::remove_file(path).unwrap();
        assert_eq!(countdown("闰日 2024-02-29", "2024-02-28").unwrap(), "闰日    2024-02-29    还有 1 天");
        assert!(timezone("2026-03-08 02:30", 0, "纽约", "上海").is_err());
        assert!(timezone("2026-01-01 00:00", 0, "UTC", "北京").unwrap().contains("08:00:00"));
        assert!(cron("08:30", 2, "上海", "").unwrap().contains("MON-FRI"));
        assert!(cron("0", 5, "", "").is_err());
    }
}
