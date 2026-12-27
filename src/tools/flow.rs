//! 可保存的本机处理步骤。规则只调用白名单工具，禁止执行命令和从输入文字打开文件。
use super::*;
const PRESETS: [(&str, &str); 7] = [
    ("文字清理", "修剪\n去空行\n去重"),
    ("图片提字清理", "提字\n修剪\n去空行\n去重\n复制"),
    ("JSON 转工作簿", "JSON格式化\n提取 $.items\nExcel 明细"),
    ("图片压缩加水印", "长边 1600\n水印 内部资料\n压缩 200"),
    ("接口响应解码", "Base64解码\nJSON格式化"),
    ("多行数据转表格", "CSV转JSON\nExcel 导出数据"),
    ("日志清理与脱敏", "修剪\n去空行\n脱敏\n去重"),
];
const ACTIONS: [(&str, &str); 33] = [
    ("修剪", ""),
    ("去空行", ""),
    ("去重", ""),
    ("排序", ""),
    ("大写", ""),
    ("小写", ""),
    ("简体", ""),
    ("繁体", ""),
    ("JSON格式化", ""),
    ("JSON压缩", ""),
    ("提取", "$.items"),
    ("Excel", "明细"),
    ("CSV转JSON", ""),
    ("脱敏", ""),
    ("提字", ""),
    ("长边", "1600"),
    ("水印", "内部资料"),
    ("压缩", "200"),
    ("复制", ""),
    ("过滤", "关键词"),
    ("拼音", ""),
    ("列", "1,2"),
    ("URL编码", ""),
    ("URL解码", ""),
    ("Base64编码", ""),
    ("Base64解码", ""),
    ("JSON转CSV", ""),
    ("YAML转JSON", ""),
    ("JSON转YAML", ""),
    ("SQL格式化", ""),
    ("XML格式化", ""),
    ("清理堆栈", ""),
    ("日志统计", ""),
];
fn steps(recipe: &str) -> io::Result<Vec<(&str, &str)>> {
    let mut out = Vec::new();
    for (k, line) in recipe.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let (op, arg) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        if !ACTIONS.iter().any(|(name, _)| *name == op) {
            return Err(io::Error::other(format!("第 {} 行步骤不支持，请用「加步骤」选择", k + 1)));
        }
        if matches!(
            op,
            "URL编码"
                | "URL解码"
                | "Base64编码"
                | "Base64解码"
                | "JSON转CSV"
                | "YAML转JSON"
                | "JSON转YAML"
                | "SQL格式化"
                | "XML格式化"
                | "清理堆栈"
                | "日志统计"
        ) && !arg.trim().is_empty()
        {
            return Err(io::Error::other(format!("第 {} 行「{op}」不需要参数", k + 1)));
        }
        if out.len() >= 20 || arg.len() > 500 {
            return Err(io::Error::other("最多 20 步，每项参数最多 500 字节"));
        }
        if out.last().is_some_and(|&(prev, _)| matches!(prev, "复制" | "Excel" | "压缩")) {
            return Err(io::Error::other("复制、Excel 或压缩必须放在最后"));
        }
        out.push((op, arg.trim()))
    }
    if out.is_empty() {
        return Err(io::Error::other("请先添加步骤"));
    }
    Ok(out)
}
pub(super) fn run(value: String, recipe: &str, png: Option<&[u8]>, stop: &AtomicUsize) -> io::Result<convert::Output> {
    let mut img = png.map(|bytes| Canvas::memory(bytes, 16383)).transpose()?;
    let mut text = value;
    let mut result = convert::Output::default();
    for (i, (op, arg)) in steps(recipe)?.into_iter().enumerate() {
        if stop.load(Ordering::Relaxed) == usize::MAX {
            return Err(io::Error::other("已停止处理"));
        }
        if op == "复制" {
            continue;
        }
        let err = || io::Error::other(format!("第 {} 步「{op}」需要图片，请选择一张图片或发送截图选区", i + 1));
        match op {
            "提字" => {
                let c = img.take().ok_or_else(err)?;
                let limit = rect(0, 0, c.w.min(4096), c.h.min(4096));
                let small = Canvas::thumbnail(c.pixels(), c.w as usize, c.area(), limit)?;
                text = records::recognize_selection(small.pixels().to_vec(), small.w, small.h, false)?.text;
                if text.trim().is_empty() {
                    return Err(io::Error::other("图片中未发现文字"));
                }
            }
            "长边" => {
                let c = img.as_ref().ok_or_else(err)?;
                let side = arg
                    .parse::<i32>()
                    .ok()
                    .filter(|a| (1..=16383).contains(a))
                    .ok_or_else(|| io::Error::other("长边参数应为 1 至 16383"))?;
                if c.w.max(c.h) > side {
                    let a = rect(0, 0, side, side).fit(c.w, c.h);
                    let mut out = Canvas::new(a.w, a.h)?;
                    out.smoothing(true);
                    out.blit(c, out.area());
                    img = Some(out);
                }
            }
            "水印" => {
                editor::watermark(img.as_mut().ok_or_else(err)?, arg, 0)?;
            }
            "压缩" => {
                let kb = arg
                    .trim_end_matches("KB")
                    .trim()
                    .parse::<u64>()
                    .ok()
                    .filter(|n| (1..=65536).contains(n))
                    .ok_or_else(|| io::Error::other("压缩上限为 1 至 65536 KB"))?;
                let (bytes, q, w, h) = batch::compress(img.as_ref().ok_or_else(err)?, kb * 1024, stop)?;
                text = format!("{w} × {h}   ·   JPEG 质量 {q}   ·   {} 字节", bytes.len());
                img = Some(Canvas::memory(&bytes, 16383)?);
                result.workbook = Some(bytes)
            }
            _ => {
                if img.is_some() {
                    return Err(io::Error::other("文字步骤之前请先加「提字」"));
                }
                let (id, mode) = match op {
                    "修剪" => (15, 0),
                    "去空行" => (14, 0),
                    "去重" => (13, 0),
                    "排序" => (20, 0),
                    "大写" => (16, 0),
                    "小写" => (16, 1),
                    "简体" => (72, 1),
                    "繁体" => (72, 0),
                    "JSON格式化" => (18, 0),
                    "JSON压缩" => (18, 1),
                    "提取" => (36, 0),
                    "Excel" => (69, 0),
                    "CSV转JSON" => (19, 1),
                    "脱敏" => (51, 0),
                    "过滤" => (102, 0),
                    "拼音" => (103, 0),
                    "列" => (101, 0),
                    "URL编码" => (21, 0),
                    "URL解码" => (21, 1),
                    "Base64编码" => (22, 0),
                    "Base64解码" => (22, 1),
                    "JSON转CSV" => (19, 2),
                    "YAML转JSON" => (65, 0),
                    "JSON转YAML" => (65, 1),
                    "SQL格式化" => (38, 0),
                    "XML格式化" => (39, 0),
                    "清理堆栈" => (94, 0),
                    "日志统计" => (95, 0),
                    _ => return Err(io::Error::other("未知步骤")),
                };
                let converted = convert::process(id, mode, &text, arg, "", stop)
                    .map_err(|e| io::Error::other(format!("第 {} 步「{op}」 {e}", i + 1)))?;
                text = converted.text;
                result.workbook = converted.workbook;
            }
        }
    }
    if let Some(c) = img {
        if result.workbook.is_none() {
            text = format!("{} × {} px   ·   点另存保存图片", c.w, c.h)
        }
        result.image = Some((c.w, c.h, c.pixels().to_vec()));
    }
    result.text = text;
    Ok(result)
}
impl Toolbox {
    pub(super) fn flow_page(&mut self, c: &mut Canvas, area: Area, fields: &mut [Area; COUNT]) {
        let (x, w, h) = (area.x, area.w, area.h);
        let busy = self.busy();
        for (i, label) in ["组合库", "加步骤", "保存组合", "选择图片", "填入示例"].iter().enumerate()
        {
            self.link(c, rect(x + 90 * i as i32, 101, 86, 35), label, Action::Flow(i))
        }
        self.button(
            c,
            rect(x + w - 251, 100, 92, 37),
            if self.draft.flow_cards { "编辑文本" } else { "步骤视图" },
            Action::Flow(5),
            false,
        );
        self.button(
            c,
            rect(x + w - 151, 100, 150, 37),
            if busy { "停止" } else { "运行  Ctrl+Enter" },
            if busy { Action::Cancel } else { Action::Run },
            true,
        );
        let l = if self.draft.flow_cards { (w * 29 / 100).clamp(222, 340) } else { (w * 25 / 100).clamp(178, 285) };
        let mid = (w - l - 24) / 2;
        for (i, (label, field)) in
            [("步骤 · 每行一项", OTHER), ("输入", SOURCE), ("结果", OUTPUT)].into_iter().enumerate()
        {
            let left = if i == 0 { x } else { x + l + 12 + (i as i32 - 1) * (mid + 12) };
            let width = if i == 0 { l } else { mid };
            let stage = rect(left, 154, width, h - 219);
            c.rounded(stage, 12, HAIR);
            c.rounded(stage.inset(1), 11, WHITE);
            c.text(
                if i == 0 && self.draft.flow_cards { "执行顺序" } else { label },
                rect(left + 12, 157, width - 21, 41),
                14,
                INK,
                true,
                false,
            );
            c.fill(rect(left + 1, 201, width - 2, 1), HAIR);
            if i == 1 {
                self.link(c, rect(left + width - 127, 164, 55, 30), "粘贴", Action::Paste);
                self.link(c, rect(left + width - 69, 164, 59, 30), "清空", Action::Clear);
            } else if i == 2 {
                self.link(c, rect(left + width - 135, 164, 59, 30), "另存", Action::Save);
                self.button(c, rect(left + width - 72, 164, 63, 30), "复制", Action::Copy, true);
            }
            let r = rect(left + 12, 214, width - 24, h - 295);
            if i == 0 && self.draft.flow_cards {
                let lines =
                    self.draft.fields[1].lines().map(str::trim).filter(|v| !v.is_empty()).take(21).collect::<Vec<_>>();
                let per = ((r.h - 88) / 47).clamp(1, 20) as usize;
                self.draft.flow_step = self.draft.flow_step.min(lines.len().saturating_sub(1));
                self.draft.flow_scroll = self.draft.flow_scroll.min(lines.len().saturating_sub(per));
                if lines.is_empty() {
                    c.text("点击上方添加步骤", rect(r.x, r.y, r.w, 47), 13, MUTED, false, true)
                }
                for (j, line) in lines.iter().enumerate().skip(self.draft.flow_scroll).take(per) {
                    let row = rect(r.x, r.y + (j - self.draft.flow_scroll) as i32 * 47, r.w, 41);
                    let hit = Action::FlowLine(j);
                    let active = j == self.draft.flow_step;
                    c.rounded(
                        row,
                        9,
                        if active {
                            PALE
                        } else if self.hot == hit {
                            HAIR
                        } else {
                            0xfff4f7fb
                        },
                    );
                    c.rounded(rect(row.x + 8, row.y + 9, 24, 24), 12, if active { BLUE } else { WHITE });
                    c.text(
                        &(j + 1).to_string(),
                        rect(row.x + 8, row.y + 9, 24, 24),
                        12,
                        if active { WHITE } else { MUTED },
                        true,
                        true,
                    );
                    c.literal(
                        line,
                        rect(row.x + 40, row.y, row.w - 46, row.h),
                        13,
                        if active { BLUE } else { INK },
                        active,
                        false,
                    );
                    self.hits.push((row, hit))
                }
                let n = lines.len();
                let controls = if n == 0 { 0 } else { (r.w - 12) / 3 };
                if n > per {
                    self.link(c, rect(left + width - 91, 160, 38, 33), "↑", Action::Flow(12));
                    self.link(c, rect(left + width - 49, 160, 38, 33), "↓", Action::Flow(13))
                }
                if n != 0 {
                    for (j, label) in ["上移", "下移", "删除"].iter().enumerate() {
                        self.button(
                            c,
                            rect(r.x + j as i32 * (controls + 6), h - 163, controls, 32),
                            label,
                            Action::Flow(6 + j),
                            false,
                        )
                    }
                    self.button(c, rect(r.x, h - 121, r.w - 58, 35), "试跑到此步", Action::Flow(9), true);
                }
                if self.draft.previous_rule.is_some() {
                    self.link(c, rect(r.x + r.w - 55, h - 121, 55, 35), "撤销", Action::Flow(11))
                }
            } else if i == 1 && self.draft.selection.is_some() {
                c.text("已载入图片", r, 15, BLUE, true, true);
            } else if let Some(img) = self.image.as_ref().filter(|_| i == 2) {
                c.blit(img, rect(r.x, r.y, r.w, r.h - 45).fit(img.w, img.h));
                c.literal(&self.draft.result, rect(r.x, h - 116, r.w, 38), 12, MUTED, false, true)
            } else {
                fields[field] = r
            }
        }
        let help = if self.draft.status.is_empty() {
            "选择组合或逐行添加步骤。只保存步骤和参数，输入与结果不写入组合。"
        } else {
            &self.draft.status
        };
        c.text(help, rect(x, h - 55, w - 8, 50), 13, if self.draft.invalid { paint::RED } else { MUTED }, false, false)
    }
    pub(super) fn set_flow(&mut self, rule: &str) {
        if self.draft.fields[1] != rule {
            self.draft.previous_rule = Some(std::mem::replace(&mut self.draft.fields[1], rule.into()));
            self.draft.dirty = true;
        }
        self.write_fields();
        self.changed();
    }
    pub(super) fn flow_image(&mut self, path: &str) -> io::Result<()> {
        let image = Canvas::load_size(path, 16383, 24_000_000)?.0;
        self.draft.selection = Some(image.png()?.into());
        self.draft.fields[0].clear();
        if !self.draft.fields[1]
            .lines()
            .next()
            .is_some_and(|l| matches!(l.split_whitespace().next(), Some("提字" | "长边" | "水印" | "压缩")))
        {
            self.draft.fields[1] = PRESETS[1].1.into()
        }
        self.write_fields();
        self.changed();
        Ok(())
    }
}
impl App {
    pub(crate) fn flow_menu(&mut self) -> io::Result<()> {
        let mut choices = vec![(1, "编辑工具组合", false)];
        for (i, (name, _)) in self.s.recipes.iter().enumerate() {
            choices.push((i as u32 + 10, name.as_str(), false))
        }
        let chosen = popup(self.h, &choices);
        if chosen == 0 {
            return Ok(());
        }
        self.direct_tool(119)?;
        if chosen >= 10 {
            let rule = self.s.recipes[(chosen - 10) as usize].1.clone();
            let t = self.toolbox.as_mut().unwrap();
            t.set_flow(&rule);
            if matches!(steps(&rule)?.first(), Some(("提字" | "长边" | "压缩" | "水印", _))) {
                if let Some(file) = choose(false, "png") {
                    t.flow_image(&file)?
                } else {
                    return t.render();
                }
            } else if let Some(value) = plain_text().filter(|t| !t.is_empty() && t.len() <= 1_000_000) {
                t.replace_source(value);
            } else {
                return t.render();
            }
            t.start()?;
            t.render()?;
        }
        Ok(())
    }
    pub(super) fn flow_action(&mut self, i: usize) -> io::Result<()> {
        let t = self.toolbox.as_mut().unwrap();
        match i {
            0 => {
                let mut menu =
                    PRESETS.iter().enumerate().map(|(i, (n, _))| (i as u32 + 1, *n, false)).collect::<Vec<_>>();
                for (i, (n, _)) in self.s.recipes.iter().enumerate() {
                    menu.push((10 + i as u32, n.as_str(), false))
                }
                if !self.s.recipes.is_empty() {
                    menu.push((90, "删除保存的组合…", false))
                }
                let n = popup(t.h, &menu);
                match n {
                    1..=7 => t.set_flow(PRESETS[n as usize - 1].1),
                    90 => {
                        let opts = self
                            .s
                            .recipes
                            .iter()
                            .enumerate()
                            .map(|(i, (title, _))| (i as u32 + 1, title.as_str(), false))
                            .collect::<Vec<_>>();
                        let id = popup(t.h, &opts);
                        if id > 0 && confirm("删除选定的工具组合吗？") {
                            self.s.recipes.remove(id as usize - 1);
                            records::save(&self.root, &self.s)?
                        }
                    }
                    10.. => t.set_flow(&self.s.recipes[n as usize - 10].1),
                    _ => {}
                }
            }
            1 => {
                let opts =
                    ACTIONS.iter().enumerate().map(|(i, (op, _))| (i as u32 + 1, *op, false)).collect::<Vec<_>>();
                let n = popup(t.h, &opts);
                if n > 0 {
                    let (op, arg) = ACTIONS[n as usize - 1];
                    let param = if arg.is_empty() {
                        String::new()
                    } else {
                        let Some(s) = input(&format!("{op} · 参数"), arg, false) else { return Ok(()) };
                        format!(" {s}")
                    };
                    let line = format!("{}\n{op}{param}", t.draft.fields[1].trim());
                    t.draft.flow_step = steps(&line)?.len() - 1;
                    t.draft.flow_scroll = t.draft.flow_step.saturating_sub(2);
                    t.set_flow(line.trim());
                }
            }
            2 => {
                let rule = t.draft.fields[1].trim().to_owned();
                if rule.len() > 12000 {
                    return Err(io::Error::other("组合内容过长，最多 12000 字节"));
                }
                steps(&rule)?;
                let Some(name) = input("组合名称 · 参数会在本机保存，请勿填写密钥", "", false)
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                else {
                    return Ok(());
                };
                if name.chars().count() > 36
                    || self.s.recipes.len() >= 40 && !self.s.recipes.iter().any(|r| r.0 == name)
                {
                    return Err(io::Error::other("名称最多 36 字，组合最多 40 份"));
                }
                if let Some(k) = self.s.recipes.iter().position(|r| r.0 == name) {
                    if !confirm("已存在同名组合，替换之前的步骤吗？") {
                        return Ok(());
                    }
                    self.s.recipes.remove(k);
                }
                self.s.recipes.push((name, rule));
                records::save(&self.root, &self.s)?;
                t.info("已保存，右键挂架工具箱可直接调用", false)
            }
            3 => {
                if let Some(path) = choose(false, "png") {
                    t.flow_image(&path)?
                }
            }
            4 => {
                t.draft.selection = None;
                t.draft.fields[0] = if t.draft.fields[1].contains("Excel") {
                    r#"{"items":[{"城市":"杭州","数量":12},{"城市":"北京","数量":9}]}"#.into()
                } else {
                    "第一行\n\n第二行\n  第一行\n第三行 ".into()
                };
                t.write_fields();
                t.changed()
            }
            5 => {
                if !t.draft.flow_cards && t.draft.fields[1].lines().filter(|v| !v.trim().is_empty()).count() > 20 {
                    return Err(io::Error::other("步骤超过 20 项，请先精简"));
                }
                t.draft.flow_cards = !t.draft.flow_cards;
            }
            6..=9 if t.draft.flow_cards => {
                if t.job.is_some() {
                    return Err(io::Error::other("请先停止当前组合"));
                }
                let mut lines = t.draft.fields[1].lines().map(str::trim).filter(|v| !v.is_empty()).collect::<Vec<_>>();
                let at = t.draft.flow_step;
                if at >= lines.len() {
                    return Ok(());
                }
                if i == 9 {
                    t.draft.flow_preview = true;
                    t.start()?;
                    return t.render();
                }
                let selected = match i {
                    6 if at > 0 => {
                        lines.swap(at, at - 1);
                        at - 1
                    }
                    7 if at + 1 < lines.len() => {
                        lines.swap(at, at + 1);
                        at + 1
                    }
                    8 => {
                        lines.remove(at);
                        at.min(lines.len().saturating_sub(1))
                    }
                    _ => return Ok(()),
                };
                let rule = lines.join("\n");
                t.set_flow(&rule);
                t.draft.flow_step = selected;
                let per = t.hits.iter().filter(|(_, a)| matches!(a, Action::FlowLine(_))).count().max(1);
                t.draft.flow_scroll = t.draft.flow_scroll.clamp((selected + 1).saturating_sub(per), selected)
            }
            11 => {
                if let Some(rule) = t.draft.previous_rule.take() {
                    t.set_flow(&rule)
                }
            }
            12 => t.draft.flow_scroll = t.draft.flow_scroll.saturating_sub(1),
            13 => t.draft.flow_scroll += 1,
            _ => {}
        }
        t.render()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn previews_and_developer_recipes_are_offline() {
        let stop = AtomicUsize::new(0);
        let prepared = run("  aa bb   ".into(), "修剪\nURL编码\n大写", None, &stop).unwrap();
        assert_eq!(prepared.text, "AA%20BB");
        let table = run("name,count\nalpha,12\nbeta,3".into(), "CSV转JSON\nJSON转CSV", None, &stop).unwrap();
        assert!(table.text.contains("alpha,12") && table.text.contains("beta,3"));
        let json = run("eyJ4IjoxfQ==".into(), "Base64解码\nJSON格式化\n提取 $.x", None, &stop).unwrap();
        assert_eq!(json.text, "1");
        assert!(steps("修剪\nURL编码 随意参数").is_err());
        assert!(steps("去重\n复制\n修剪").is_err());
        let error = run("not a number".into(), "修剪\nJSON格式化", None, &stop).err().unwrap();
        assert!(error.to_string().contains("第 2 步"));
    }
    #[test]
    fn local_steps_and_spreadsheet() {
        let flag = AtomicUsize::new(0);
        let t = run(" x\n\nx\ny".into(), PRESETS[0].1, None, &flag).unwrap();
        assert_eq!(t.text, "x\ny");
        let v = run(r#"{"items":[{"name":"明细"}]}"#.into(), PRESETS[2].1, None, &flag).unwrap();
        assert!(v.workbook.unwrap().starts_with(b"PK"));
        assert!(run("x".into(), "打开文件 a", None, &flag).is_err());
        assert!(steps("复制\n去重").is_err());
        let _runtime = paint::Runtime::start().unwrap();
        let mut c = Canvas::new(500, 250).unwrap();
        c.clear(0xff4488bb);
        let v = run(String::new(), PRESETS[3].1, Some(&c.png().unwrap()), &flag).unwrap();
        assert!(v.workbook.unwrap().len() <= 200 * 1024);
    }
}
