//! 存储页仅统计当前应用的资料目录。清理原件前重新核对来源、引用和文件身份。
use super::*;
use crate::paint::{BLUE, MUTED, PALE, RED};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    sync::atomic::{AtomicUsize, Ordering},
};

const BIN: &str = "removed-records.json";
const GROUPS: [&str; 6] = ["截图原件", "导入副本", "贴图快照", "每日备份", "更新缓存", "其他数据"];
const COLORS: [u32; 6] = [0xff276ad3, 0xff1d968a, 0xff7a56d4, 0xffdc842d, 0xffbd5579, 0xff607388];

#[derive(Clone, Serialize, Deserialize)]
struct Removed {
    at: u64,
    item: Item,
    note: Option<model::Note>,
    title: Option<String>,
    tags: Option<String>,
    #[serde(default)]
    annotation: Option<model::Annotation>,
    star: bool,
    screenshot: bool,
}
fn load_bin(root: &Path, days: u32) -> io::Result<Vec<Removed>> {
    let file = root.join(BIN);
    if !file.try_exists()? {
        return Ok(vec![]);
    }
    let file = records::legacy_file(root, BIN)?;
    if fs::metadata(&file)?.len() > 32 * 1024 * 1024 {
        return Err(io::Error::other("回收站文件过大，请先备份后检查"));
    }
    let mut rows: Vec<Removed> = serde_json::from_slice(&fs::read(file)?)?;
    let len = rows.len();
    let cutoff = now().saturating_sub(u64::from(days) * 86400000);
    rows.retain(|r| days > 0 && r.at > cutoff);
    if rows.len() != len {
        write_bin(root, &rows)?
    }
    Ok(rows)
}
fn write_bin(root: &Path, rows: &[Removed]) -> io::Result<()> {
    let path = root.join(BIN);
    if rows.is_empty() {
        if path.try_exists()? {
            fs::remove_file(records::legacy_file(root, BIN)?)?
        }
    } else {
        let data = serde_json::to_vec(rows)?;
        if data.len() > 32 * 1024 * 1024 {
            return Err(io::Error::other("记录回收站超过 32 MiB，请先整理或清空回收站"));
        }
        tools::save_bytes(&path, &data)?;
    }
    Ok(())
}
/// 只备份将要移除的记录，不复制图片像素和无关场景。未明确开启时不写文件。
pub(crate) fn remember_removed(root: &Path, s: &State, items: &[Item]) -> io::Result<()> {
    if s.trash_days == 0 || items.is_empty() {
        return Ok(());
    }
    let mut rows = load_bin(root, s.trash_days)?;
    let notes: HashMap<_, _> = s.texts.iter().map(|n| (&n.id, n)).collect();
    let chosen: HashSet<_> = items.iter().collect();
    rows.retain(|r| !chosen.contains(&r.item));
    let at = now();
    for item in items {
        let note = match item {
            Item::Note(id) => notes.get(id).map(|n| (*n).clone()),
            Item::Image(_) => None,
            _ => continue,
        };
        rows.push(Removed {
            at,
            item: item.clone(),
            note,
            title: s.labels.get(item.path()).cloned(),
            tags: s.tags.get(item.path()).cloned(),
            annotation: s.annotations.get(item.path()).cloned(),
            star: s.favorites.contains(item),
            screenshot: s.screenshots.contains(item.path()),
        });
    }
    write_bin(root, &rows)
}

#[derive(Default)]
pub(crate) struct Disk {
    sizes: [u64; 6],
    rows: Vec<Row>,
    order: Vec<usize>,
    mode: usize,
    pub offset: usize,
    pub scanning: bool,
    pub descending: bool,
    checked: HashSet<usize>,
    skipped: usize,
    compared: bool,
}
#[derive(Default)]
struct Row {
    path: String,
    size: u64,
    modified: Option<std::time::SystemTime>,
    added: u64,
    item: Option<Item>,
    group: usize,
    orphan: bool,
    similar: Option<String>,
    duplicate: bool,
}

fn key(s: &str) -> String {
    // 同一受管文件可能来自旧版导入记录或 Win32 长路径。只比较路径，不在界面线程访问外部磁盘。
    let path = s.replace('/', "\\");
    let path = path.strip_prefix(r"\\?\").unwrap_or(&path);
    let mut clean = PathBuf::new();
    for part in Path::new(path).components() {
        if part == std::path::Component::ParentDir {
            clean.pop();
        } else if part != std::path::Component::CurDir {
            clean.push(part)
        }
    }
    clean.to_string_lossy().to_lowercase()
}
fn capture(path: &Path) -> bool {
    path.file_name()
        .and_then(|v| v.to_str())
        .and_then(|s| s.strip_prefix("截图_")?.strip_suffix(".png"))
        .is_some_and(|n| n.len() == 13 && n.bytes().all(|c| c.is_ascii_digit()))
}
pub(super) fn pixels(path: &str) -> io::Result<(u64, u32, u32)> {
    let (c, w, h) = Canvas::load_size(path, 96, 40_000_000)?;
    let mut tiny = Canvas::new(9, 8)?;
    tiny.clear(WHITE);
    tiny.blit(&c, tiny.area());
    let light = |p: u32| ((p >> 16 & 255) * 3 + (p >> 8 & 255) * 6 + (p & 255)) / 10;
    let mut hash = 0;
    let mut average = 0;
    for row in tiny.pixels().chunks(9) {
        for p in row.windows(2) {
            hash = (hash << 1) | u64::from(light(p[0]) > light(p[1]));
            average += light(p[0])
        }
    }
    Ok((hash, 100 * w / h.max(1), average / 64))
}
/// 为避免大目录的两两全量比较，只比较长宽比相近、亮度相近的候选，供人工核对。
pub(crate) fn scan(
    root: &Path,
    refs: &HashSet<String>,
    mode: usize,
    compare: bool,
    done: &AtomicUsize,
) -> io::Result<Disk> {
    let mut disk = Disk { mode, descending: true, compared: compare, ..Default::default() };
    let mut signatures: HashMap<_, Vec<(u64, u32, u32, usize)>> = HashMap::new();
    let mut exact = HashMap::<String, String>::new();
    disk.sizes = records::visit_data(root, |group, path, meta| {
        if done.load(Ordering::Relaxed) == usize::MAX {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "已取消"));
        }
        let Some(p) = path.to_str() else {
            disk.skipped += 1;
            return Ok(());
        };
        let mut row = Row {
            path: p.to_owned(),
            size: meta.len(),
            modified: meta.modified().ok(),
            group,
            orphan: group == 0
                && path.parent() == Some(root.join("Captures").as_path())
                && capture(path)
                && !refs.contains(&key(p)),
            ..Default::default()
        };
        if compare && group <= 1 && model::is_image(p) {
            match files::checksum(p, done) {
                Ok(digest) => {
                    if let Some(first) = exact.get(&digest) {
                        row.similar = Some(first.clone());
                        row.duplicate = true;
                    } else {
                        exact.insert(digest, p.to_owned());
                        if let Ok((hash, aspect, avg)) = pixels(p) {
                            for k in 0..4 {
                                let bucket = signatures.entry((k, (hash >> (k * 16)) as u16)).or_default();
                                if let Some((_, _, _, other)) = bucket.iter().rev().take(96).find(|(h, w, b, _)| {
                                    (hash ^ h).count_ones() <= 4 && aspect.abs_diff(*w) < 8 && avg.abs_diff(*b) < 15
                                }) {
                                    row.similar = Some(disk.rows[*other].path.clone());
                                    break;
                                }
                                bucket.push((hash, aspect, avg, disk.rows.len()));
                            }
                        } else {
                            disk.skipped += 1
                        }
                    }
                }
                Err(_) => disk.skipped += 1,
            }
        }
        disk.rows.push(row);
        Ok(())
    })?;
    disk.filter(mode);
    Ok(disk)
}
fn size(n: u64) -> String {
    if n < 1024 {
        format!("{n} B")
    } else if n < 1024 * 1024 {
        format!("{:.1} KB", n as f64 / 1024.)
    } else if n < 1024 * 1024 * 1024 {
        format!("{:.1} MB", n as f64 / 1048576.)
    } else {
        format!("{:.2} GB", n as f64 / 1073741824.)
    }
}
impl Disk {
    fn filter(&mut self, mode: usize) {
        self.mode = mode;
        self.checked.clear();
        self.offset = 0;
        self.order = self
            .rows
            .iter()
            .enumerate()
            .filter_map(|(i, row)| match mode {
                0 => Some(i),
                1 if row.orphan => Some(i),
                2 if row.duplicate => Some(i),
                3 if row.similar.is_some() && !row.duplicate => Some(i),
                4..=8 if row.group == mode - 4 => Some(i),
                10 if row.group == 5 => Some(i),
                _ => None,
            })
            .collect();
        self.order.sort_by_key(|&i| self.rows[i].size);
        if self.descending {
            self.order.reverse()
        }
    }
    fn trash(root: &Path, days: u32) -> io::Result<Self> {
        let mut disk = Self { mode: 9, ..Default::default() };
        for v in load_bin(root, days)?.into_iter().rev() {
            let path = v.note.as_ref().map_or_else(
                || Path::new(v.item.path()).file_name().unwrap_or_default().to_string_lossy().into_owned(),
                |n| n.content.lines().next().unwrap_or("").to_owned(),
            );
            disk.order.push(disk.rows.len());
            disk.rows.push(Row {
                added: v.at,
                item: Some(v.item),
                group: if v.note.is_some() { 0 } else { 1 },
                size: path.len() as u64,
                path,
                ..Default::default()
            });
        }
        Ok(disk)
    }
}
impl Ui {
    pub(crate) fn draw_storage(&mut self, c: &mut Canvas, s: &State) {
        let hot = self.hot;
        let d = &self.disk;
        let en = lang::english();
        let total = d.sizes.iter().sum::<u64>();
        c.text(if d.mode == 9 { "记录回收站" } else { "存储管理" }, rect(201, 25, 205, 45), 22, INK, true, false);
        let mut btn =
            |x, w, t: &str, op| desk::button(c, &mut self.hits, Act::Disk(op), rect(x, 29, w, 34), t, false, hot);
        if d.mode == 9 {
            let status = if s.trash_days == 0 { "关闭".into() } else { format!("{} 天", s.trash_days) };
            btn(450, 96, &status, 60);
            btn(554, 96, "清空", 61);
            btn(658, 94, "存储管理", 0);
            c.text(
                "只恢复历史记录。已回收的原图请先从 Windows 回收站还原。",
                rect(204, 94, 594, 35),
                13,
                MUTED,
                false,
                false,
            );
        } else {
            btn(404, 108, "记录回收站", 9);
            btn(520, 112, "容量上限", 62);
            btn(640, 110, if d.scanning { "取消扫描" } else { "重新扫描" }, 63);
            c.rounded(rect(204, 95, 588, 105), 12, PALE);
            let limit = s.disk_limit_mb * 1048576;
            let used = if limit == 0 { size(total) } else { format!("{} / {}", size(total), size(limit)) };
            c.literal(
                &used,
                rect(218, 101, 276, 29),
                16,
                if limit > 0 && total > limit { RED } else { INK },
                true,
                false,
            );
            let label = if d.scanning {
                "正在分析…"
            } else if limit > 0 && total > limit {
                "已超过提醒上限，原件仍保留"
            } else {
                "仅统计应用目录 · 点击分类查看"
            };
            c.text(label, rect(474, 101, 306, 29), 12, MUTED, false, true);
            let mut x = 220;
            for (i, &n) in d.sizes.iter().enumerate() {
                let w = (n as f64 / total.max(1) as f64 * 554.).round() as i32;
                c.fill(rect(x, 137, w, 7), COLORS[i]);
                x += w;
                let slot = rect(211 + i as i32 * 96, 151, 94, 42);
                let code = if i == 5 { 10 } else { i + 4 };
                let a = Act::Disk(code);
                if d.mode == code || hot == a {
                    c.rounded(slot, 7, WHITE)
                }
                c.rounded(rect(slot.x + 5, slot.y + 8, 7, 7), 4, COLORS[i]);
                c.text(GROUPS[i], rect(slot.x + 15, slot.y, 78, 21), 11, INK, true, false);
                c.literal(&size(n), rect(slot.x + 15, slot.y + 20, 78, 21), 11, MUTED, false, false);
                self.hits.push((slot, a))
            }
            for (i, (label, w)) in
                [("全部文件", 95), ("无引用截图", 116), ("重复副本", 102), ("相似图片", 102)].into_iter().enumerate()
            {
                let left = [205, 306, 428, 536][i];
                desk::button(c, &mut self.hits, Act::Disk(i), rect(left, 212, w, 32), label, d.mode == i, hot)
            }
            desk::button(
                c,
                &mut self.hits,
                Act::Disk(64),
                rect(648, 212, 143, 32),
                if d.descending { "大小 ↓" } else { "大小 ↑" },
                false,
                hot,
            );
        }
        let rows = if d.mode == 9 { 7 } else { 4 };
        let y = if d.mode == 9 { 137 } else { 253 };
        for (j, &i) in d.order.iter().skip(d.offset).take(rows).enumerate() {
            let row = &d.rows[i];
            let r = rect(204, y + j as i32 * 48, 588, 44);
            let a = Act::DiskRow(i);
            c.rounded(r, 8, if d.checked.contains(&i) || hot == a { PALE } else { 0xfff6f9fc });
            let label = if d.mode == 9 {
                if row.group == 0 {
                    "文字"
                } else {
                    "图片"
                }
            } else if row.orphan {
                "无引用"
            } else {
                GROUPS[row.group]
            };
            c.text(label, rect(r.x + 8, r.y, 76, 44), 12, if row.orphan { RED } else { BLUE }, true, true);
            let title = if d.mode == 9 {
                row.path.as_str()
            } else {
                Path::new(&row.path).file_name().and_then(|n| n.to_str()).unwrap_or("")
            };
            c.literal(title, rect(r.x + 96, r.y, 302, 44), 13, INK, false, false);
            let value = if d.mode == 9 { local_stamp(row.added) } else { size(row.size) };
            c.literal(&value, rect(r.x + 402, r.y, 100, 44), 12, MUTED, false, true);
            self.hits.push((r, a));
            let action = if d.mode == 9 {
                "恢复"
            } else if row.similar.is_some() && matches!(d.mode, 2 | 3) {
                "对比"
            } else if row.orphan {
                if d.checked.contains(&i) {
                    "已选"
                } else {
                    "选择"
                }
            } else {
                "定位"
            };
            desk::button(
                c,
                &mut self.hits,
                Act::DiskPick(i),
                rect(r.x + 514, r.y + 6, 62, 32),
                action,
                d.checked.contains(&i),
                hot,
            );
        }
        if d.order.is_empty() {
            let label = if d.scanning {
                "正在分析…"
            } else if d.mode == 9 && s.trash_days == 0 {
                "记录回收站默认关闭，可点上方按钮开启"
            } else {
                "当前分类没有记录"
            };
            c.text(label, rect(216, 290, 565, 46), 15, MUTED, false, true);
        }
        let n = d.order.len();
        let status = if d.scanning {
            String::new()
        } else if en {
            format!("{n} items · Page {} · {} skipped", d.offset / rows + 1, d.skipped)
        } else {
            format!("共 {n} 项    第 {} 页    跳过 {}", d.offset / rows + 1, d.skipped)
        };
        c.literal(&status, rect(205, 493, 233, 37), 12, MUTED, false, false);
        for (j, title) in ["上一页", "下一页"].iter().enumerate() {
            if j == 0 && d.offset > 0 || j == 1 && d.offset + rows < n {
                desk::button(
                    c,
                    &mut self.hits,
                    Act::Disk(65 + j),
                    rect(449 + j as i32 * 78, 495, 72, 34),
                    title,
                    false,
                    hot,
                )
            }
        }
        if d.mode != 9 {
            let sum = d.checked.iter().map(|i| d.rows[*i].size).sum::<u64>();
            let label = if d.checked.is_empty() {
                lang::label("清理过期缓存").into_owned()
            } else {
                format!("{} {}", if en { "Review" } else { "确认回收" }, size(sum))
            };
            desk::button(c, &mut self.hits, Act::Disk(67), rect(610, 495, 182, 34), &label, true, hot);
        }
    }
}

impl App {
    fn disk_refs(&self) -> io::Result<HashSet<String>> {
        let mut refs = HashSet::new();
        for state in std::iter::once(&self.s).chain(&self.undo).chain(&self.redo) {
            refs.extend(state.images.iter().map(|v| key(v)));
            for item in state
                .scenes
                .iter()
                .flat_map(|s| s.rods.iter().flat_map(|r| &r.items).chain(&s.locked))
                .chain(&state.favorites)
            {
                if matches!(item, Item::Image(_) | Item::File(_)) {
                    refs.insert(key(item.path()));
                }
            }
        }
        for item in self
            .pins
            .iter()
            .filter_map(|p| p.item.as_ref())
            .chain(self.deferred_pins.iter().filter_map(|p| p.source.as_ref()))
        {
            refs.insert(key(item.path()));
        }
        if self.s.trash_days > 0 {
            for row in load_bin(&self.root, self.s.trash_days)? {
                refs.insert(key(row.item.path()));
            }
        }
        if let Some(card) = &self.shot {
            refs.insert(key(&card.path));
        }
        Ok(refs)
    }
    pub(super) fn purge_bin(&self) -> io::Result<()> {
        write_bin(&self.root, &[])
    }
    pub(super) fn maintain_bin(&self) -> io::Result<()> {
        if self.s.trash_days != 0 {
            load_bin(&self.root, self.s.trash_days)?;
        }
        Ok(())
    }
    fn restore_row(&mut self, i: usize) -> io::Result<()> {
        let mut rows = load_bin(&self.root, self.s.trash_days)?;
        let Some(k) = rows.len().checked_sub(i + 1) else {
            return Err(io::Error::other("记录已过期，请刷新"));
        };
        let entry = rows.remove(k);
        if self.ui.disk.rows.get(i).is_none_or(|row| row.added != entry.at || row.item.as_ref() != Some(&entry.item)) {
            return Err(io::Error::other("清单已变化，请重新打开"));
        }
        let mut s = self.s.clone();
        match &entry.item {
            Item::Note(id) => {
                let Some(mut note) = entry.note.filter(|n| &n.id == id && !n.content.is_empty()) else {
                    return Err(io::Error::other("便签内容不完整"));
                };
                if s.texts.iter().any(|v| v.id == *id || v.content == note.content) {
                    return Err(io::Error::other("相同便签已存在，未覆盖"));
                }
                note.last_collected = Some(now());
                s.texts.insert(0, note);
            }
            Item::Image(path) => {
                if s.images.contains(path) {
                    return Err(io::Error::other("图片记录已存在"));
                }
                if !Path::new(path).is_file() || !model::is_image(path) {
                    return Err(io::Error::other("请先从 Windows 回收站还原原图"));
                }
                s.collect(path.clone(), false, false);
                if entry.screenshot {
                    s.screenshots.insert(path.clone());
                }
                if let Some(v) = entry.title {
                    s.labels.insert(path.clone(), v);
                }
                if let Some(mut a) = entry.annotation {
                    a.alarm = 0;
                    if a.active() {
                        s.annotations.insert(path.clone(), a);
                    }
                }
                if let Some(v) = entry.tags {
                    s.tags.insert(path.clone(), v);
                }
            }
            _ => return Err(io::Error::other("不支持此类记录")),
        }
        if entry.star {
            s.favorites.insert(entry.item);
        }
        s.validate()?;
        let prev = std::mem::replace(&mut self.s, s);
        self.remember(prev);
        self.save()?;
        write_bin(&self.root, &rows)?;
        records::log(&self.root, &format!("恢复回收站记录 剩余={}", rows.len()));
        self.ui.disk = Disk::trash(&self.root, self.s.trash_days)?;
        self.paint()
    }
    pub(super) fn scan_disk(&mut self, mode: usize) -> io::Result<()> {
        if self.file_job.is_some() {
            self.flash("请等待当前文件任务结束");
            return Ok(());
        }
        if self.ui.page != Page::Storage {
            self.open(Page::Storage)?
        }
        if mode == 9 {
            self.ui.disk = Disk::trash(&self.root, self.s.trash_days)?;
            return self.paint();
        }
        let refs = self.disk_refs()?;
        self.ui.disk = Disk { mode, scanning: true, ..Default::default() };
        self.start_files(vec![], files::Task::Scan(self.root.clone(), refs, mode, matches!(mode, 2 | 3)))
    }
    pub(super) fn disk_action(&mut self, a: Act) -> io::Result<()> {
        if self.ui.disk.scanning && a != Act::Disk(63) {
            return Ok(());
        }
        match a {
            Act::Disk(9) => return self.scan_disk(9),
            Act::Disk(n @ (0..=8 | 10)) => {
                if self.ui.disk.mode == 9 || matches!(n, 2 | 3) && !self.ui.disk.compared {
                    return self.scan_disk(n);
                }
                self.ui.disk.filter(n);
            }
            Act::Disk(60) => {
                let days = self.s.trash_days;
                let choice = popup(
                    self.h,
                    &[
                        (1, "关闭", days == 0),
                        (2, "保留 1 天", days == 1),
                        (3, "保留 7 天", days == 7),
                        (4, "保留 14 天", days == 14),
                        (5, "保留 30 天", days == 30),
                    ],
                );
                if choice == 0 {
                    return Ok(());
                }
                let next = [0, 1, 7, 14, 30][choice as usize - 1];
                if next == days {
                    return Ok(());
                }
                let prompt = if next == 0 {
                    "关闭并清空本机记录回收站？原始图片文件不会改变。"
                } else if next < days {
                    "缩短保留期限会清除超期的回收记录，继续吗？"
                } else {
                    "开启本机记录回收站？它会保留移除的便签正文和图片路径，不复制原始图片。"
                };
                if !confirm(prompt) {
                    return Ok(());
                }
                self.s.trash_days = next;
                self.save()?;
                self.timer(CLEAN, 60000);
                records::log(&self.root, &format!("回收站期限 天数={next}"));
                return self.scan_disk(9);
            }
            Act::Disk(61) => {
                if confirm("清空本机记录回收站？不能撤销，不影响 Windows 回收站或原件。") {
                    self.purge_bin()?;
                    return self.scan_disk(9);
                }
            }
            Act::Disk(62) => {
                if let Some(n) =
                    ask_number("本机磁盘用量提醒上限 · MB，0 关闭", self.s.disk_limit_mb as i32, 0, 1_000_000)
                {
                    self.s.disk_limit_mb = n as u64;
                    records::log(&self.root, &format!("设置磁盘提醒上限 MB={n}"));
                    self.timer(QUOTA, if n > 0 { 60000 } else { 0 });
                    self.save()?;
                }
            }
            Act::Disk(63) if self.ui.disk.scanning => {
                if let Some(job) = &self.file_job {
                    job.stop()
                }
            }
            Act::Disk(63) => return self.scan_disk(self.ui.disk.mode),
            Act::Disk(64) => {
                self.ui.disk.descending = !self.ui.disk.descending;
                self.ui.disk.order.reverse();
                self.ui.disk.offset = 0;
            }
            Act::Disk(n @ (65 | 66)) => {
                let d = &mut self.ui.disk;
                let step = if d.mode == 9 { 7 } else { 4 };
                if n == 65 {
                    d.offset = d.offset.saturating_sub(step)
                } else if d.offset + step < d.order.len() {
                    d.offset += step
                }
            }
            Act::Disk(67) if self.ui.disk.checked.is_empty() => {
                if self.updates.is_some() || self.pending_update.is_some() {
                    self.flash("更新进行中，稍后再试");
                    return Ok(());
                }
                if confirm("清理过期更新文件和可重新生成的内存缩略图？截图、文字、贴图与备份保留。")
                {
                    let n = update::cleanup(&self.root)?;
                    self.ui.clear_thumbs();
                    records::log(&self.root, &format!("清理更新缓存 数量={n}"));
                    return self.scan_disk(self.ui.disk.mode);
                }
            }
            Act::Disk(67) => {
                let d = &self.ui.disk;
                let paths = d.checked.iter().filter_map(|&i| d.rows.get(i)).collect::<Vec<_>>();
                let total = paths.iter().map(|r| r.size).sum::<u64>();
                if paths.is_empty() {
                    return Ok(());
                }
                let files = paths.iter().take(6).map(|r| format!("{}\n", r.path)).collect::<String>();
                if !confirm(&format!(
                    "确认将选中的 {} 个无引用截图移入 Windows 回收站？共 {}。此前备份可能仍需这些文件。\n\n{files}",
                    paths.len(),
                    size(total)
                )) {
                    return Ok(());
                }
                let refs = self.disk_refs()?;
                let mut count = 0;
                let mut skipped = 0;
                for row in paths {
                    let p = Path::new(&row.path);
                    if !row.orphan || !safe_orphan(&self.root, row, &refs) || !capture(p) || !native::recycle(&row.path)
                    {
                        skipped += 1
                    } else {
                        count += 1
                    }
                }
                records::log(&self.root, &format!("回收无引用截图 已回收={count} 跳过={skipped}"));
                self.flash(&format!("已回收 {count} 张，跳过 {skipped} 张"));
                return self.scan_disk(1);
            }
            Act::DiskRow(i) | Act::DiskPick(i) => {
                let Some(row) = self.ui.disk.rows.get(i) else { return Ok(()) };
                if self.ui.disk.mode == 9 {
                    if matches!(a, Act::DiskPick(_)) {
                        return self.restore_row(i);
                    }
                    let rows = load_bin(&self.root, self.s.trash_days)?;
                    if let Some(entry) = rows.iter().rev().nth(i) {
                        let body = entry.note.as_ref().map_or(entry.item.path(), |v| &v.content);
                        edit_dialog("回收记录 · 只读", body, true, false, false, true);
                    }
                } else if matches!(a, Act::DiskPick(_)) && matches!(self.ui.disk.mode, 2 | 3) && row.similar.is_some() {
                    let paths = vec![row.similar.clone().unwrap(), row.path.clone()];
                    self.open(Page::Images)?;
                    return self.start_files(paths, files::Task::Compare);
                } else if matches!(a, Act::DiskPick(_)) && row.orphan {
                    if !self.ui.disk.checked.insert(i) {
                        self.ui.disk.checked.remove(&i);
                    }
                } else if matches!(a, Act::DiskRow(_)) && model::is_image(&row.path) {
                    let path = row.path.clone();
                    return self.request_photo(&path, true, None);
                } else {
                    shell("explorer.exe", Some(&format!("/select,\"{}\"", row.path)));
                }
            }
            _ => {}
        }
        self.paint()
    }

    /// 只提醒超限，不因磁盘紧张自动移除任何原件。后台统计不阻塞截图。
    pub(super) fn check_quota(&mut self) -> io::Result<()> {
        if self.s.disk_limit_mb == 0 || self.s.presenting || self.captured || self.quota_job.is_some() {
            return Ok(());
        }
        let root = self.root.clone();
        self.quota_job =
            Some(std::thread::Builder::new().name("storage-size".into()).spawn(move || records::usage(&root))?);
        self.timer(QUOTA_DONE, 250);
        Ok(())
    }
    pub(super) fn quota_done(&mut self) -> io::Result<()> {
        if self.quota_job.as_ref().is_some_and(|j| !j.is_finished()) {
            return Ok(());
        }
        self.timer(QUOTA_DONE, 0);
        self.timer(QUOTA, if self.s.disk_limit_mb == 0 { 0 } else { 3600000 });
        let Some(job) = self.quota_job.take() else { return Ok(()) };
        match job.join().map_err(|_| io::Error::other("磁盘统计线程异常"))? {
            Ok(sizes) => {
                let total = sizes.iter().sum::<u64>();
                if self.s.disk_limit_mb > 0
                    && total > self.s.disk_limit_mb * 1048576
                    && !self.s.focused()
                    && !self.captured
                    && !self.s.presenting
                {
                    self.flash(&format!("本地资料已占 {} · 可打开存储管理", size(total)));
                }
            }
            Err(e) => records::log(&self.root, &format!("磁盘统计失败 类型={:?}", e.kind())),
        }
        Ok(())
    }
}

fn safe_orphan(root: &Path, row: &Row, refs: &HashSet<String>) -> bool {
    let path = Path::new(&row.path);
    let dir = root.join("Captures");
    if path.parent() != Some(dir.as_path())
        || !capture(path)
        || refs.contains(&key(&row.path))
        || row.modified.is_none()
    {
        return false;
    }
    let Some(name) = path.file_name().and_then(|s| s.to_str()) else { return false };
    if records::legacy_file(&dir, name).as_deref().ok() != Some(path) {
        return false;
    }
    let Ok(base) = root.canonicalize() else { return false };
    if !path.canonicalize().is_ok_and(|p| p.parent() == Some(base.join("Captures").as_path())) {
        return false;
    }
    fs::metadata(path).is_ok_and(|m| m.len() == row.size && m.modified().ok() == row.modified)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scan_bin_and_orphan_boundaries() {
        let root = std::env::temp_dir().join(format!("rack-storage-{}-{}", std::process::id(), now()));
        let dir = root.join("Captures");
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join("截图_1750000000000.png");
        fs::write(&p, b"test").unwrap();
        let mut state = State::default();
        let note = Item::Note(state.add_text("示例内容".into()).unwrap());
        remember_removed(&root, &state, std::slice::from_ref(&note)).unwrap();
        assert!(!root.join(BIN).exists());
        state.trash_days = 7;
        remember_removed(&root, &state, std::slice::from_ref(&note)).unwrap();
        assert_eq!(load_bin(&root, 7).unwrap().len(), 1);
        assert!(load_bin(&root, 0).unwrap().is_empty() && !root.join(BIN).exists());
        let mut refs = HashSet::new();
        let disk = scan(&root, &refs, 1, false, &AtomicUsize::new(0)).unwrap();
        let row = &disk.rows[disk.order[0]];
        assert!(row.orphan && safe_orphan(&root, row, &refs));
        refs.insert(key(&row.path.to_uppercase().replace('\\', "/")));
        assert!(!safe_orphan(&root, row, &refs));
        refs.clear();
        fs::write(&p, b"changed size").unwrap();
        assert!(!safe_orphan(&root, row, &refs));
        assert!(!capture(Path::new("custom.png")));
        fs::remove_dir_all(&root).unwrap();
    }
}
