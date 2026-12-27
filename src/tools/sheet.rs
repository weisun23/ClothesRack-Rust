//! 截图表格直接保留单元格文字。合并仅改变视图，拆分后还能看到原值；所有导出均写副本。
use super::*;
use rust_xlsxwriter::{Color, Format, Workbook};

#[derive(Default, Clone)]
pub(super) struct Sheet {
    pub cells: Vec<Vec<String>>,
    anchor: (usize, usize),
    cursor: (usize, usize),
    pub merges: Vec<(usize, usize, usize, usize)>,
    top: usize,
    left: usize,
}

fn safe_value(s: &str) -> String {
    if s.trim_start().starts_with(['=', '+', '-', '@']) && s.trim().parse::<f64>().is_err() {
        format!("'{s}")
    } else {
        s.to_owned()
    }
}
impl Sheet {
    pub(super) fn read(text: &str) -> io::Result<Self> {
        if text.len() > 4_000_000 {
            return Err(io::Error::other("表格超过 4 MB，请分批校对"));
        }
        let mut cells = vec![];
        let mut width = 0;
        for line in text.lines() {
            let row = line.split('\t').map(str::to_string).collect::<Vec<_>>();
            width = width.max(row.len());
            if width > 512 || (cells.len() + 1) * width > 100000 {
                return Err(io::Error::other("表格最多 512 列和十万个单元格"));
            }
            cells.push(row);
        }
        for row in &mut cells {
            row.resize(width, String::new())
        }
        Ok(Self { cells, ..Default::default() })
    }
    fn size(&self) -> (usize, usize) {
        (self.cells.len(), self.cells.first().map_or(0, Vec::len))
    }
    fn bounds(&self) -> (usize, usize, usize, usize) {
        let (r, c) = self.anchor;
        let (y, x) = self.cursor;
        (r.min(y), c.min(x), r.max(y), c.max(x))
    }
    fn range(&self, y: usize, x: usize) -> Option<(usize, usize, usize, usize)> {
        self.merges.iter().copied().find(|&(a, b, c, d)| y >= a && y <= c && x >= b && x <= d)
    }
    fn value(&self, y: usize, x: usize) -> String {
        match self.range(y, x) {
            Some((a, b, c, d)) if (y, x) == (a, b) => (a..=c)
                .flat_map(|k| self.cells[k][b..=d].iter())
                .filter(|s| !s.is_empty())
                .cloned()
                .collect::<Vec<_>>()
                .join(" "),
            Some(_) => String::new(),
            None => self.cells[y][x].clone(),
        }
    }
    fn combine(&mut self, split: bool) -> io::Result<()> {
        let (a, b, c, d) = self.bounds();
        let overlap = |&(y, x, r, s): &(usize, usize, usize, usize)| !(r < a || s < b || y > c || x > d);
        if split {
            self.merges.retain(|v| !overlap(v));
            return Ok(());
        }
        if a == c && b == d {
            return Err(io::Error::other("按住 Shift 点击另一个单元格选择区域"));
        }
        if self.merges.len() >= 256 || self.merges.iter().any(overlap) {
            return Err(io::Error::other("选中区域含已合并单元格，请先拆分"));
        }
        self.merges.push((a, b, c, d));
        Ok(())
    }
    fn delimited(&self, comma: bool) -> io::Result<String> {
        let (h, w) = self.size();
        let mut csv = csv::WriterBuilder::new().delimiter(if comma { b',' } else { b'\t' }).from_writer(Vec::new());
        for y in 0..h {
            csv.write_record((0..w).map(|x| safe_value(&self.value(y, x))))?
        }
        let bytes = csv.into_inner().map_err(io::Error::other)?;
        String::from_utf8(bytes).map_err(io::Error::other)
    }
    fn xlsx(&self) -> io::Result<Vec<u8>> {
        let (h, w) = self.size();
        let mut book = Workbook::new();
        let ws = book.add_worksheet();
        let header = Format::new().set_bold().set_font_color(Color::White).set_background_color(Color::RGB(0x226ad5));
        let normal = Format::new().set_text_wrap();
        for col in 0..w {
            let len = self
                .cells
                .iter()
                .take(300)
                .map(|row| row[col].chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum::<usize>())
                .max()
                .unwrap_or(10);
            ws.set_column_width(col as u16, (len + 4).clamp(12, 54) as f64).map_err(io::Error::other)?;
        }
        for y in 0..h {
            for x in 0..w {
                let fmt = if y == 0 { &header } else { &normal };
                match self.range(y, x) {
                    Some((a, b, c, d)) if (a, b) == (y, x) => {
                        ws.merge_range(y as u32, x as u16, c as u32, d as u16, &self.value(y, x), fmt)
                            .map_err(io::Error::other)?;
                    }
                    None => {
                        ws.write_string_with_format(y as u32, x as u16, &self.cells[y][x], fmt)
                            .map_err(io::Error::other)?;
                    }
                    _ => {}
                }
            }
        }
        ws.set_freeze_panes(1, 0).map_err(io::Error::other)?;
        book.save_to_buffer().map_err(io::Error::other)
    }
}

/// 多图按选择顺序追加，同名表头只保留一次。原图像素只在当前工作线程使用。
pub(super) fn recognize(files: &[String], png: Option<&[u8]>, stop: &AtomicUsize) -> io::Result<convert::Output> {
    if files.len() > 30 {
        return Err(io::Error::other("一次最多识别 30 张表格"));
    }
    let mut result = convert::Output::default();
    let mut output = String::new();
    for (i, file) in files.iter().enumerate() {
        if stop.load(Ordering::Relaxed) == usize::MAX {
            return Err(io::Error::other("已停止识别"));
        }
        let pic = if let Some(bytes) = png {
            Canvas::memory(bytes, 4096)?
        } else {
            Canvas::load_size(file, 4096, 40_000_000)?.0
        };
        let table = records::recognize_selection(pic.pixels().to_vec(), pic.w, pic.h, true)?.text;
        if table.trim().is_empty() {
            return Err(io::Error::other(format!("第 {} 张没有识别到文字，请检查图片", i + 1)));
        }
        let header = output.lines().next();
        let skip = usize::from(table.lines().count() > 1 && header.is_some() && table.lines().next() == header);
        for line in table.lines().skip(skip) {
            output.push_str(line);
            output.push('\n');
        }
        if output.len() > 4_000_000 {
            return Err(io::Error::other("识别内容过多，请分批处理"));
        }
        if i == 0 {
            let preview = Canvas::thumbnail(pic.pixels(), pic.w as usize, pic.area(), rect(0, 0, 1560, 720))?;
            result.image = Some((preview.w, preview.h, preview.pixels().to_vec()));
        }
    }
    result.text = output;
    Ok(result)
}
impl Toolbox {
    pub(crate) fn identify_table(&mut self, files: Vec<String>, png: Option<Arc<[u8]>>) -> io::Result<()> {
        if files.is_empty() {
            return Ok(());
        }
        if self.job.is_some() {
            return Err(io::Error::other("正在处理，请稍后重试"));
        }
        if !self.draft.sheet.cells.is_empty()
            && self.draft.dirty
            && !confirm("重新识别会替换当前表格。已另存需要保留的内容吗？")
        {
            return Ok(());
        }
        let stop = Arc::new(AtomicUsize::new(0));
        let cancel = stop.clone();
        let worker = std::thread::Builder::new()
            .name("sheet-ocr".into())
            .spawn(move || recognize(&files, png.as_deref(), &cancel))?;
        self.job = Some(Job { worker, stop, tag: self.tag });
        self.timer(DONE, 40);
        self.info("正在本机识别表格，请稍候", false);
        self.render()
    }

    pub(super) fn sheet_page(&mut self, c: &mut Canvas, area: Area) {
        let (x, w, h) = (area.x, area.w, area.h);
        let busy = self.busy();
        let (rows, cols) = self.draft.sheet.size();
        self.button(
            c,
            rect(x, 101, 110, 35),
            if busy { "停止识别" } else { "选择图片" },
            if busy { Action::Cancel } else { Action::Open },
            true,
        );
        self.link(c, rect(x + 113, 101, 87, 35), "粘贴表格", Action::Paste);
        self.link(c, rect(x + 201, 101, 68, 35), "示例", Action::Sample);
        if rows > 0 {
            self.link(c, rect(x + 275, 101, 82, 35), "编辑单元", Action::CellEdit);
            self.link(c, rect(x + 357, 101, 86, 35), "行列操作", Action::TableOps);
            self.link(c, rect(x + w - 226, 101, 79, 35), "复制", Action::Copy);
            self.button(c, rect(x + w - 143, 101, 143, 35), "导出 Excel / CSV", Action::Save, true);
        }
        let mut top = 151;
        if let Some(pic) = self.image.as_ref() {
            let slot = rect(x, top, w, ((h - 305) / 3).clamp(68, 185));
            c.rounded(slot, 9, HAIR);
            c.blit(pic, slot.inset(6).fit(pic.w, pic.h));
            top += slot.h + 10;
        }
        let bottom = h - 87;
        let stage = rect(x, top, w, bottom - top);
        c.rounded(stage, 12, HAIR);
        c.rounded(stage.inset(1), 11, WHITE);
        if rows == 0 {
            c.text("把表格截图拖到这里", rect(x, (top + bottom) / 2 - 55, w, 44), 23, INK, true, true);
            c.text(
                "多张图片按顺序拼接，也可以直接粘贴 Excel 表格",
                rect(x, (top + bottom) / 2 - 5, w, 33),
                14,
                MUTED,
                false,
                true,
            );
            self.hits.push((stage, Action::Open))
        } else {
            let wide = ((w - 48) / 134).max(2) as usize;
            let per = ((stage.h - 38) / 32).max(1) as usize;
            let n = cols.min(wide);
            let cw = (w - 49) / n as i32;
            let sheet = &mut self.draft.sheet;
            sheet.top = sheet.top.min(rows.saturating_sub(per));
            sheet.left = sheet.left.min(cols.saturating_sub(n));
            let (a, b, d, e) = sheet.bounds();
            c.rounded(rect(x + 1, top + 1, w - 2, 32), 8, PALE);
            for j in 0..n {
                let xx = x + 47 + cw * j as i32;
                c.text(&format!("列 {}", sheet.left + j + 1), rect(xx, top, cw, 32), 13, BLUE, true, true);
            }
            for (i, y) in (sheet.top..rows).take(per).enumerate() {
                let yy = top + 34 + i as i32 * 32;
                c.text(&(y + 1).to_string(), rect(x, yy, 46, 32), 12, MUTED, false, true);
                for j in 0..n {
                    let col = sheet.left + j;
                    let cell = rect(x + 47 + j as i32 * cw, yy, cw, 32);
                    let sel = (a..=d).contains(&y) && (b..=e).contains(&col);
                    let merged = sheet.range(y, col).is_some();
                    let active = sheet.cursor == (y, col);
                    if sel || merged || self.hot == Action::Cell(y, col) {
                        c.fill(cell.inset(1), if merged { 0xffd8f2e6 } else { PALE })
                    }
                    c.fill(rect(cell.x, yy, 1, 32), HAIR);
                    c.fill(rect(cell.x, yy + 31, cw, 1), HAIR);
                    c.literal(
                        &sheet.value(y, col),
                        rect(cell.x + 7, yy, cw - 13, 31),
                        13,
                        if active { BLUE } else { INK },
                        active,
                        false,
                    );
                    if active {
                        c.outline(cell.inset(1), false, 1.5, BLUE)
                    }
                    self.hits.push((cell, Action::Cell(y, col)));
                }
            }
            c.text(
                &format!("{rows} 行 × {cols} 列   ·   滚轮翻行，Shift 多选，双击编辑"),
                rect(x, h - 83, w - 260, 35),
                12,
                MUTED,
                false,
                false,
            );
            for (i, label) in ["←", "→", "↑", "↓"].iter().enumerate() {
                self.link(c, rect(x + w - 225 + i as i32 * 55, h - 81, 49, 29), label, Action::TableScroll(i))
            }
        }
        c.text(
            &self.draft.status,
            rect(x, h - 47, w, 39),
            13,
            if self.draft.invalid { paint::RED } else { MUTED },
            false,
            false,
        );
    }

    pub(super) fn table_action(&mut self, a: Action) -> io::Result<()> {
        if self.busy() && !matches!(a, Action::Cancel | Action::TableScroll(_)) {
            return Err(io::Error::other("请等待识别完成或取消"));
        }
        let grid = &mut self.draft.sheet;
        let (h, w) = grid.size();
        match a {
            Action::Open => return self.identify_table(choose_many(true)?, None),
            Action::Cancel => {
                self.cancel();
                self.info("已停止识别", false);
            }
            Action::Sample | Action::Paste => {
                let text = if a == Action::Sample {
                    "日期\t部门\t项目\t数量\n12-01\t研发\t窗口优化\t8\n12-02\t产品\t需求核对\t12\n12-03\t研发\t表格识别\t6\n12-04\t测试\t回归验收\t28".into()
                } else {
                    plain_text().ok_or_else(|| io::Error::other("没有可用表格文字"))?
                };
                if self.draft.dirty && !confirm("替换正在校对的表格吗？") {
                    return Ok(());
                }
                *grid = Sheet::read(&text)?;
                self.image = None;
                self.draft.dirty = true;
                self.info("可直接双击单元格进行校对", false)
            }
            Action::Cell(y, x) if y < h && x < w => {
                if !pressed(16) {
                    grid.anchor = (y, x)
                }
                grid.cursor = (y, x)
            }
            Action::CellEdit if h > 0 => {
                let (y, x) = grid.cursor;
                if grid.range(y, x).is_some() {
                    return Err(io::Error::other("请先拆分合并单元格再编辑原文"));
                }
                if let Some(value) = input(&format!("第 {} 行 · 第 {} 列", y + 1, x + 1), &grid.cells[y][x], false)
                {
                    if value.len() > 32767 {
                        return Err(io::Error::other("单元格文字过长"));
                    }
                    grid.cells[y][x] = value;
                    self.draft.dirty = true;
                }
            }
            Action::TableScroll(n) => match n {
                0 => grid.left = grid.left.saturating_sub(1),
                1 => grid.left += 1,
                2 => grid.top = grid.top.saturating_sub(3),
                _ => grid.top += 3,
            },
            Action::TableOps if h > 0 => {
                let (y, x) = grid.cursor;
                let n = popup(
                    self.h,
                    &[
                        (1, "合并所选区域", false),
                        (2, "拆分合并单元格", false),
                        (3, "按分隔符拆列", false),
                        (4, "下方新增行", false),
                        (5, "右侧新增列", false),
                        (6, "删除当前行", false),
                        (7, "删除当前列", false),
                    ],
                );
                if n == 0 {
                    return Ok(());
                }
                if n >= 3 && !grid.merges.is_empty() {
                    return Err(io::Error::other("请先拆分已合并单元格，再调整行列"));
                }
                if n == 4 && (h + 1) * w > 100000 || n == 5 && h * (w + 1) > 100000 {
                    return Err(io::Error::other("单元格过多，请缩小范围"));
                }
                match n {
                    1 | 2 => grid.combine(n == 2)?,
                    3 => {
                        let Some(sep) = input("分隔符（拆分当前列所有行）", ",", false).filter(|s| !s.is_empty())
                        else {
                            return Ok(());
                        };
                        let count = grid.cells.iter().map(|r| r[x].matches(&sep).count() + 1).max().unwrap_or(1);
                        if w + count > 513 || h * (w + count - 1) > 100000 {
                            return Err(io::Error::other("拆分后的表格过大"));
                        }
                        for r in &mut grid.cells {
                            let mut cells = r[x].split(&sep).map(str::to_owned).collect::<Vec<_>>();
                            cells.resize(count, String::new());
                            r.splice(x..=x, cells);
                        }
                    }
                    4 => grid.cells.insert(y + 1, vec![String::new(); w]),
                    5 if w < 512 => {
                        for r in &mut grid.cells {
                            r.insert(x + 1, String::new())
                        }
                    }
                    6 if h > 1 => {
                        grid.cells.remove(y);
                    }
                    7 if w > 1 => {
                        for r in &mut grid.cells {
                            r.remove(x);
                        }
                    }
                    _ => return Err(io::Error::other("至少保留一行一列，最多 512 列")),
                }
                let (nh, nw) = grid.size();
                grid.cursor = (y.min(nh - 1), x.min(nw - 1));
                grid.anchor = grid.cursor;
                self.draft.dirty = true;
                self.info("已更新表格 · 导出前请核对", false)
            }
            Action::Copy if h > 0 => {
                let tsv = grid.delimited(false)?.replace('\n', "\r\n");
                if !copy_text(self.h, &tsv) {
                    return Err(io::Error::other("复制表格失败"));
                }
                self.info("已复制，可直接粘贴到 Excel", false)
            }
            Action::Save if h > 0 => {
                let n = popup(self.h, &[(1, "Excel 工作簿", false), (2, "CSV 表格", false), (3, "制表符文本", false)]);
                if n == 0 {
                    return Ok(());
                }
                if let Some(file) = choose(true, ["", "xlsx", "csv", "tsv"][n as usize]) {
                    let data =
                        if n == 1 { grid.xlsx()? } else { format!("\u{feff}{}", grid.delimited(n == 2)?).into_bytes() };
                    save_bytes(Path::new(&file), &data)?;
                    self.draft.dirty = false;
                    self.info("表格已另存", false);
                }
            }
            _ => return Ok(()),
        }
        self.render()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn merge_split_xlsx() {
        let mut sheet = Sheet::read("城市\t部门\t数量\n北京\t研发\t31\n上海\t产品\t=39").unwrap();
        sheet.cursor = (0, 1);
        sheet.combine(false).unwrap();
        assert_eq!(sheet.value(0, 0), "城市 部门");
        assert!(sheet.delimited(true).unwrap().contains("'=39"));
        let file = sheet.xlsx().unwrap();
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(file)).unwrap();
        let mut xml = String::new();
        std::io::Read::read_to_string(&mut zip.by_name("xl/worksheets/sheet1.xml").unwrap(), &mut xml).unwrap();
        assert!(xml.contains("A1:B1") && !xml.contains("<f>"));
        sheet.combine(true).unwrap();
        assert_eq!(sheet.value(0, 1), "部门");
    }
}
