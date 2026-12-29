//! 截图表格直接保留单元格文字。合并仅改变视图，拆分后还能看到原值；所有导出均写副本。
use super::*;
use rust_xlsxwriter::{Color, Format, Workbook};

#[derive(Default, Clone)]
pub(super) struct Sheet {
    pub cells: Vec<Vec<String>>,
    // 标记来源页及其首行。切换标签、独立窗口和撤销共用只读压缩缩略图。
    origins: Vec<(usize, bool)>,
    images: Vec<Arc<[u8]>>,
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
    /// 所有页都保留首行，只把与第一页完全相同的页首标成候选。
    fn repeated(&self) -> Vec<usize> {
        self.origins
            .iter()
            .enumerate()
            .filter_map(|(i, &(page, first))| {
                (page > 0
                    && first
                    && i > 0
                    && self.origins.first() == Some(&(0, true))
                    && self.cells[i] == self.cells[0])
                    .then_some(i)
            })
            .collect()
    }
    fn remove_headers(&mut self) -> io::Result<()> {
        let candidates = self.repeated();
        if !self.merges.is_empty() || candidates.is_empty() {
            return Err(io::Error::other("请先拆分合并区域并核对相同页首"));
        }
        for i in candidates.into_iter().rev() {
            self.cells.remove(i);
            self.origins.remove(i);
            if self.cursor.0 > i {
                self.cursor.0 -= 1
            }
        }
        self.cursor.0 = self.cursor.0.min(self.cells.len() - 1);
        self.anchor = self.cursor;
        Ok(())
    }
    fn fill_cells(&mut self, text: &str) -> io::Result<()> {
        let (a, b, d, e) = self.bounds();
        if text.len() > 32767 || self.merges.iter().any(|&(y, x, r, s)| !(r < a || s < b || y > d || x > e)) {
            return Err(io::Error::other("单元格最长 32767 字节，请先拆分选区内的合并单元格"));
        }
        let total = self
            .cells
            .iter()
            .enumerate()
            .map(|(y, row)| {
                row.iter()
                    .enumerate()
                    .map(|(x, v)| if (a..=d).contains(&y) && (b..=e).contains(&x) { text.len() } else { v.len() })
                    .sum::<usize>()
            })
            .sum::<usize>();
        if total > 4_000_000 {
            return Err(io::Error::other("填充后表格超过 4 MB"));
        }
        for row in &mut self.cells[a..=d] {
            for cell in &mut row[b..=e] {
                text.clone_into(cell)
            }
        }
        Ok(())
    }
    fn page(&self) -> usize {
        self.origins.get(self.cursor.0).map_or(0, |v| v.0)
    }
    /// 删除一整页或批量移除重复表头后，翻页只指向仍有行的原图。
    fn neighbors(&self) -> (Option<usize>, Option<usize>) {
        let page = self.page();
        let before = self.origins.partition_point(|&(i, _)| i < page);
        let after = self.origins.partition_point(|&(i, _)| i <= page);
        (self.origins[..before].last().map(|v| v.0), self.origins.get(after).map(|v| v.0))
    }
    pub(super) fn preview(&self) -> io::Result<Option<Canvas>> {
        self.images.get(self.page()).map(|data| Canvas::memory(data, 1560)).transpose()
    }
    pub(super) fn hint(&self) -> String {
        let count = self.repeated().len();
        let pages = self.images.len();
        if lang::english() {
            return match (count, pages) {
                (0, 0) => "Shift selects a range. Fill and undo are supported.".into(),
                (0, _) => format!("Image {} of {pages} · Select a cell to see its source", self.page() + 1),
                _ => format!(
                    "Image {} of {pages} · {count} matching first rows kept. Check orange rows before removal.",
                    self.page() + 1
                ),
            };
        }
        match (count, pages) {
            (0, 0) => "Shift 选择区域 · 支持批量填充和撤销".into(),
            (0, _) => format!("第 {} 张 / {pages} 张 · 选择单元格查看对应原图", self.page() + 1),
            _ => format!(
                "第 {} 张 / {pages} 张 · {count} 行与首行相同，橙色行已保留，可在行列操作中去除",
                self.page() + 1
            ),
        }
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
    pub(super) fn delimited(&self, comma: bool) -> io::Result<String> {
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

/// 多图按选择顺序追加。相同首行可能是有效记录，保留后交给用户确认。
pub(super) fn recognize(files: &[String], png: Option<&[u8]>, stop: &AtomicUsize) -> io::Result<convert::Output> {
    if files.len() > 30 {
        return Err(io::Error::other("一次最多识别 30 张表格"));
    }
    let mut result = convert::Output::default();
    let mut output = String::new();
    let mut origins = Vec::new();
    let mut images = Vec::new();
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
        for (n, line) in table.lines().enumerate() {
            origins.push((i, n == 0));
            output.push_str(line);
            output.push('\n');
        }
        if output.len() > 4_000_000 {
            return Err(io::Error::other("识别内容过多，请分批处理"));
        }
        // 每一页只保留缩略图，总像素量随页数收紧，不将原图写入工作恢复文件。
        let width = (1560.0 * (4.0 / files.len() as f64).sqrt()).clamp(540.0, 1560.0) as i32;
        let preview = Canvas::thumbnail(pic.pixels(), pic.w as usize, pic.area(), rect(0, 0, width, width * 6 / 13))?;
        images.push(Arc::from(preview.png()?));
    }
    let mut sheet = Sheet::read(&output)?;
    sheet.images = images;
    sheet.origins = origins;
    result.sheet = Some(Box::new(sheet));
    Ok(result)
}
impl Toolbox {
    pub(crate) fn identify_table(&mut self, files: Vec<String>, png: Option<Arc<[u8]>>) -> io::Result<()> {
        if files.is_empty() {
            return Ok(());
        }
        self.check_capacity()?;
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
        self.job = Some(Job { worker, stop, tag: self.tag, resumed: false, writing: false });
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
            let pages = self.draft.sheet.images.len();
            let page = self.draft.sheet.page();
            if pages > 1 {
                let y = top + (slot.h - 34) / 2;
                c.blit(pic, rect(x + 107, top + 6, w - 214, slot.h - 12).fit(pic.w, pic.h));
                c.text(&format!("{}/{}", page + 1, pages), rect(x + 6, top + 3, 84, 20), 12, MUTED, true, true);
                let (before, after) = self.draft.sheet.neighbors();
                if let Some(i) = before {
                    self.link(c, rect(x + 5, y + 5, 91, 29), "‹ 上一张", Action::TablePage(i))
                }
                if let Some(i) = after {
                    self.link(c, rect(x + w - 96, y, 91, 33), "下一张 ›", Action::TablePage(i))
                }
            } else {
                c.blit(pic, slot.inset(6).fit(pic.w, pic.h))
            }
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
            let same = sheet.repeated();
            c.rounded(rect(x + 1, top + 1, w - 2, 32), 8, PALE);
            for j in 0..n {
                let xx = x + 47 + cw * j as i32;
                c.text(
                    &format!("{} {}", local("列", "Column"), sheet.left + j + 1),
                    rect(xx, top, cw, 32),
                    13,
                    BLUE,
                    true,
                    true,
                );
            }
            for (i, y) in (sheet.top..rows).take(per).enumerate() {
                let yy = top + 34 + i as i32 * 32;
                let warn = same.contains(&y);
                if warn {
                    c.rounded(rect(x + 4, yy + 3, 39, 26), 6, 0xffffebcc)
                }
                c.text(
                    &(y + 1).to_string(),
                    rect(x, yy, 46, 32),
                    12,
                    if warn { 0xff994700 } else { MUTED },
                    warn,
                    true,
                );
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
                &if lang::english() {
                    format!("{rows} × {cols}   ·   Arrows to move · Shift to select · Enter to edit · Ctrl+C to copy")
                } else {
                    format!("{rows} 行 × {cols} 列   ·   方向键移动 · Shift 多选 · Enter 编辑 · Ctrl+C 复制选区")
                },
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
        if self.draft.prior_sheet.is_some() {
            self.link(c, rect(x + w - 98, h - 44, 96, 31), "撤销 / 还原", Action::TableUndo)
        }
        c.text(
            &self.draft.status,
            rect(x, h - 47, w - 106, 39),
            13,
            if self.draft.invalid { paint::RED } else { MUTED },
            false,
            false,
        );
    }

    /// 仅表格本身有焦点时响应方向键，保留搜索输入框原生的光标操作。
    pub(super) fn table_key(&self, key: usize) -> Action {
        let grid = &self.draft.sheet;
        let (rows, cols) = grid.size();
        if rows == 0 || cols == 0 {
            return Action::None;
        }
        let (y, x) = grid.cursor;
        match key {
            37 => Action::Cell(y, x.saturating_sub(1)),
            38 => Action::Cell(y.saturating_sub(1), x),
            39 => Action::Cell(y, (x + 1).min(cols - 1)),
            40 => Action::Cell((y + 1).min(rows - 1), x),
            33 => grid.neighbors().0.map_or(Action::None, Action::TablePage),
            34 => grid.neighbors().1.map_or(Action::None, Action::TablePage),
            _ => Action::None,
        }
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
                self.draft.prior_sheet = None;
                self.image = None;
                self.draft.dirty = true;
                self.info("可直接双击单元格进行校对", false)
            }
            Action::Cell(y, x) if y < h && x < w => {
                if !pressed(16) {
                    grid.anchor = (y, x)
                }
                let last = grid.page();
                if let Some((bottom, right)) = self.hits.iter().rev().find_map(|(_, a)| match *a {
                    Action::Cell(row, col) => Some((row, col)),
                    _ => None,
                }) {
                    grid.top = grid.top.min(y) + y.saturating_sub(bottom);
                    grid.left = grid.left.min(x) + x.saturating_sub(right);
                }
                grid.cursor = (y, x);
                if last != grid.page() || self.image.is_none() {
                    self.image = grid.preview()?;
                }
                let msg = grid.hint();
                self.info(&msg, false);
            }
            Action::TablePage(page) => {
                let Some(row) = grid.origins.iter().position(|v| v.0 == page) else {
                    return Err(io::Error::other("该页行已删除，仍可撤销最近一次编辑"));
                };
                grid.anchor = (row, 0);
                grid.cursor = grid.anchor;
                grid.left = 0;
                grid.top = row;
                self.image = grid.preview()?;
                let msg = grid.hint();
                self.info(&msg, false)
            }
            Action::TableUndo => {
                if let Some(old) = &mut self.draft.prior_sheet {
                    std::mem::swap(grid, old);
                    self.image = grid.preview()?;
                    self.draft.dirty = true;
                    let msg = grid.hint();
                    self.info(&msg, false)
                }
            }
            Action::CellEdit if h > 0 => {
                let (y, x) = grid.cursor;
                if grid.range(y, x).is_some() {
                    return Err(io::Error::other("请先拆分合并单元格再编辑原文"));
                }
                if let Some(value) = input(&format!("第 {} 行 · 第 {} 列", y + 1, x + 1), &grid.cells[y][x], false)
                {
                    let mut next = grid.clone();
                    next.anchor = next.cursor;
                    next.fill_cells(&value)?;
                    self.draft.prior_sheet = Some(Box::new(std::mem::replace(grid, next)));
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
                        (8, "将所选区域填充为同一内容…", false),
                        (9, "去除橙色标记的重复表头…", false),
                        (10, "只复制所选区域", false),
                    ],
                );
                if n == 0 {
                    return Ok(());
                }
                if n == 10 {
                    // 和键盘复制共用同一条选区导出路径。
                    return self.table_action(Action::TableCopy);
                }
                if n >= 3 && !grid.merges.is_empty() {
                    return Err(io::Error::other("请先拆分已合并单元格，再调整行列"));
                }
                if n == 4 && (h + 1) * w > 100000 || n == 5 && h * (w + 1) > 100000 {
                    return Err(io::Error::other("单元格过多，请缩小范围"));
                }
                let old = grid.clone();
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
                    4 => {
                        grid.cells.insert(y + 1, vec![String::new(); w]);
                        if !grid.origins.is_empty() {
                            grid.origins.insert(y + 1, (grid.page(), false))
                        }
                    }
                    5 if w < 512 => {
                        for r in &mut grid.cells {
                            r.insert(x + 1, String::new())
                        }
                    }
                    6 if h > 1 => {
                        grid.cells.remove(y);
                        if !grid.origins.is_empty() {
                            grid.origins.remove(y);
                        }
                    }
                    7 if w > 1 => {
                        for r in &mut grid.cells {
                            r.remove(x);
                        }
                    }
                    8 => {
                        let Some(value) = input("填充整个选区 · 留空可清除", &grid.cells[y][x], false)
                        else {
                            return Ok(());
                        };
                        grid.fill_cells(&value)?;
                    }
                    9 => {
                        let n = grid.repeated().len();
                        if n == 0 {
                            return Err(io::Error::other("没有与第一页首行相同的页首"));
                        }
                        if !confirm(&format!("仅去除橙色标记的 {n} 行页首？请先核对是否为真实数据。"))
                        {
                            return Ok(());
                        }
                        grid.remove_headers()?;
                    }
                    _ => return Err(io::Error::other("至少保留一行一列，最多 512 列")),
                }
                let (nh, nw) = grid.size();
                if n != 9 {
                    grid.cursor = (y.min(nh - 1), x.min(nw - 1));
                }
                if n != 8 {
                    grid.anchor = grid.cursor;
                }
                self.draft.prior_sheet = Some(Box::new(old));
                self.image = grid.preview()?;
                self.draft.dirty = true;
                self.info("已更新表格 · 导出前请核对", false)
            }
            Action::TableCopy if h > 0 => {
                let (a, b, d, e) = grid.bounds();
                let part = Sheet {
                    cells: (a..=d).map(|y| (b..=e).map(|x| grid.value(y, x)).collect()).collect(),
                    ..Sheet::default()
                };
                let text = part.delimited(false)?;
                if !copy_text(self.h, &text.strip_suffix('\n').unwrap_or(&text).replace('\n', "\r\n")) {
                    return Err(io::Error::other("复制选区失败"));
                }
                self.info("已复制表格选区", false)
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
    fn page_controls_skip_removed_images() {
        let mut s = Sheet::read("列\n列\n数据").unwrap();
        s.origins = vec![(0, true), (1, true), (2, true)];
        s.remove_headers().unwrap();
        assert_eq!(s.origins, [(0, true), (2, true)]);
        assert_eq!(s.neighbors(), (None, Some(2)));
        s.cursor = (1, 0);
        assert_eq!(s.neighbors(), (Some(0), None));
    }
    #[test]
    fn review_only_matching_page_starts_and_bound_bulk_values() {
        let mut s = Sheet::read("名称\t件数\n名称\t件数\n名称\t件数\n梨\t3\n名称\t件数").unwrap();
        s.origins = vec![(0, true), (0, false), (1, true), (1, false), (2, true)];
        assert_eq!(s.repeated(), vec![2, 4]);
        s.cells[4][1] = "重量".into();
        s.remove_headers().unwrap();
        assert_eq!(s.cells.len(), 4);
        assert_eq!(s.cells[1], s.cells[0]);
        assert_eq!(s.cells[2][0], "梨");
        assert_eq!(s.origins[2], (1, false));
        s.anchor = (1, 1);
        s.cursor = (3, 1);
        s.fill_cells("报名").unwrap();
        assert_eq!(s.cells[0][1], "件数");
        assert_eq!(s.cells[3][1], "报名");
        let mut many = Sheet::read(&"x\n".repeat(1000)).unwrap();
        many.cursor = (999, 0);
        assert!(many.fill_cells(&"z".repeat(4096)).is_err());
        assert_eq!(many.cells[0][0], "x");
    }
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
