//! 文件和批量图片工具复用工具箱标签、工作线程、原生文件对话框和结果面板。
//! 拖入只预览。写入由用户手动触发，默认每批单独建目录。
use super::*;
pub(crate) mod collection;
use crate::files::{checksum, ordinary, verified_copy};
#[cfg(target_os = "macos")]
use crate::macos::MetadataExt;
use serde::{Deserialize, Serialize};
#[cfg(windows)]
use std::os::windows::fs::MetadataExt;
use std::{
    collections::{BTreeMap, HashSet},
    io::{Read, Write},
};

fn checked(stop: &AtomicUsize) -> io::Result<()> {
    if stop.load(Ordering::Relaxed) == usize::MAX {
        return Err(io::Error::new(io::ErrorKind::Interrupted, "已取消"));
    }
    Ok(())
}
fn next(stop: &AtomicUsize) -> io::Result<()> {
    stop.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
        .map_err(|_| io::Error::other("已取消"))?;
    Ok(())
}
fn problem(reason: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, reason)
}
pub(super) fn safe_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").trim_end().to_uppercase();
    !name.is_empty()
        && !name.ends_with([' ', '.'])
        && name.encode_utf16().count() <= 255
        && !name.contains(['<', '>', ':', '"', '/', '\\', '|', '?', '*'])
        && !name.chars().any(char::is_control)
        && !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        && !(stem.chars().count() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.ends_with(['0', '1', '2', '3', '4', '5', '6', '7', '8', '9', '¹', '²', '³']))
}

impl App {
    pub(crate) fn picture_export(&mut self, id: usize, paths: Vec<String>) -> io::Result<()> {
        let origin = paths
            .first()
            .map(|s| Item::Image(s.clone()))
            .filter(|it| self.s.rack().locate(it).is_some())
            .map(|it| (self.s.rack().id, it));
        self.direct_tool(id)?;
        if let Some(t) = &mut self.toolbox {
            if !paths.is_empty() {
                t.batch_paths(id, paths)?;
                t.draft.source_item = origin;
            }
            t.render()?
        }
        Ok(())
    }
}
impl Toolbox {
    /// 上方提供操作和参数，下面两个等高区域用于核对文件与处理结果。
    pub(super) fn batch_page(&mut self, c: &mut Canvas, id: usize, area: Area, fields: &mut [Area; COUNT]) {
        let (x, w, h) = (area.x, area.w, area.h);
        let file_count = self.draft.fields[0].lines().count();
        let busy = self.busy();
        let mode = self.draft.mode;
        let choices = modes(id);
        let mut left = x;
        for (i, title) in choices.iter().enumerate() {
            let width = if id == 84 || id >= 109 { 88.min((w - 278) / choices.len() as i32) } else { 108 };
            self.button(c, rect(left, 105, width - 6, 32), title, Action::Mode(i), mode == i);
            left += width;
        }
        if choices.is_empty() {
            c.text(CARDS[id].3, rect(left, 105, w - 315, 32), 13, MUTED, false, false)
        }
        if id != 80 && !matches!(id, 110..=112) {
            self.button(c, rect(x + w - 265, 103, 104, 37), "刷新预览", Action::Run, false);
        }
        let label = match id {
            79 if mode == 1 => "确认原地改名",
            80 => "开始对比",
            81 => "拆分到…",
            82 => "合并到…",
            83 if mode == 1 => "压缩并打包到…",
            90 => "打开批注编辑器",
            108 => "导出全部帧…",
            109 if mode == 0 => "压缩到…",
            109 => "解压到…",
            110..=112 => "开始分析",
            113 if mode == 2 => "打包到…",
            113 => "复制到…",
            _ => "另存到…",
        };
        self.button(
            c,
            rect(x + w - 151, 103, 151, 37),
            if busy { "取消处理" } else { label },
            if busy {
                Action::Cancel
            } else if id == 80 || matches!(id, 110..=112) {
                Action::Run
            } else {
                Action::ExportBatch
            },
            true,
        );
        let info = match id {
            108 => "预览显示首帧和各帧时长，导出合成后的逐帧 PNG。",
            109 => "打包前核对文件列表，解压前检查路径。输出不会覆盖已有文件。",
            110 => "按大小筛选后比较文件摘要，不移动或删除任何文件。",
            111 => "按子目录、文件类型或体积排列，最多统计十万项。",
            112 => "选择文件或目录，文字结果可复制或另存。",
            113 if mode == 3 => "支持 {文件名}、{序号} 和 {日期}，原件保留。",
            113 => "多次拖入会追加，保留原件。按住「拖出」拖到其他程序。",
            79 => "支持 {序号}、{文件名}、{日期}  ·  自动保留扩展名",
            80 => "按相对路径对比，跳过目录联接和符号链接。内容模式会读取两侧文件。",
            81 => "单位 MB，取值 1 到 4096。与分片一同保留 .rackparts 清单。",
            82 => "选择要合并的 .rackparts 清单，所有分片应与清单放在同一目录。",
            83 if mode == 1 => "导出 JPEG 副本及 ZIP，点挂回可把压缩包放在原件旁。",
            83 => "单位 KB，透明处为白色。先调 JPEG 质量，必要时缩小尺寸。",
            84 => "可插入 {文件名}、{日期} 和 {序号}  ·  仅输出 PNG 副本",
            85 => "按从左到右、从上到下的顺序导出，余数像素保留。",
            _ => "在第一张图片上标注，按 Ctrl+Enter 批量另存，保留所有原件。",
        };
        let param = match id {
            113 if mode == 3 => "命名规则",
            79 => "命名规则",
            81 => "分片 MB",
            83 => "上限 KB",
            84 => "水印文字",
            _ => "",
        };
        let pad = if param.is_empty() {
            0
        } else {
            let a = if matches!(id, 81 | 83) { 195 } else { (w * 39 / 100).min(400) };
            c.rounded(rect(x, 155, a, 39), 8, HAIR);
            c.rounded(rect(x + 1, 156, a - 2, 37), 7, WHITE);
            c.text(param, rect(x + 12, 155, 83, 39), 13, MUTED, false, false);
            fields[ARG] = rect(x + 94, 164, a - 106, 23);
            a + 14
        };
        c.text(info, rect(x + pad, 152, w - pad, 43), 13, MUTED, false, false);
        let y = 208;
        let rows = (h - y - 61).max(200);
        let l = if matches!(id, 83..=85 | 90) { w * 38 / 100 } else { w * 42 / 100 };
        let r = x + l + 14;
        let rw = w - l - 14;
        for b in [rect(x, y, l, rows), rect(r, y, rw, rows)] {
            c.rounded(b, 13, HAIR);
            c.rounded(b.inset(1), 12, WHITE);
            c.fill(rect(b.x + 1, y + 51, b.w - 2, 1), HAIR)
        }
        let caption = match id {
            80 => "比较目录",
            81 => "源文件",
            82 => "分片清单",
            83..=85 | 90 | 108 => "源图片",
            109..=113 => local("已选", "Files"),
            _ => "源文件",
        };
        c.text(&format!("{caption}  {file_count}"), rect(x + 14, y + 9, l - 145, 32), 15, INK, true, false);
        if matches!(id, 109..=113) && !(id == 109 && mode == 1) {
            self.link(c, rect(x + l - 189, y + 11, 51, 30), "清空", Action::Clear);
            self.link(c, rect(x + l - 134, y + 11, 64, 30), "文件夹", Action::OpenOther);
            self.button(c, rect(x + l - 67, y + 11, 57, 30), "文件", Action::Open, false)
        } else if id == 80 {
            self.button(c, rect(x + l - 138, y + 11, 58, 30), "左侧", Action::Open, false);
            self.button(c, rect(x + l - 72, y + 11, 58, 30), "右侧", Action::OpenOther, false)
        } else {
            self.link(c, rect(x + l - 147, y + 11, 53, 30), "清空", Action::Clear);
            self.button(c, rect(x + l - 91, y + 11, 78, 30), "选择文件", Action::Open, false)
        }
        if file_count == 0 {
            let box_ = rect(x + 20, y + rows / 2 - 30, l - 40, 92);
            c.rounded(box_, 12, PALE);
            c.text(
                if id == 80 {
                    "拖入两个文件夹"
                } else if matches!(id, 81 | 82) {
                    "拖入一个文件"
                } else {
                    "拖入一个或多个文件"
                },
                rect(box_.x, box_.y + 9, box_.w, 38),
                15,
                BLUE,
                true,
                true,
            );
            c.text("仅在本机处理", rect(box_.x, box_.y + 46, box_.w, 32), 13, MUTED, false, true);
            self.hits.push((box_, Action::Open))
        } else {
            // 多选列表使用系统只读编辑框，路径可选中复制且支持滚动。
            fields[SOURCE] = rect(x + 13, y + 65, l - 26, rows - 80);
        }
        c.text(
            if id == 80 {
                "差异报告"
            } else if self.draft.exported.is_some() {
                "处理结果"
            } else {
                "结果预览"
            },
            rect(r + 15, y + 9, rw - 204, 33),
            15,
            INK,
            true,
            false,
        );
        self.link(c, rect(r + rw - 130, y + 11, 58, 30), "复制", Action::Copy);
        self.link(c, rect(r + rw - 72, y + 11, 61, 30), "保存", Action::Save);
        let mut top = y + 63;
        if let Some(img) = &self.image {
            let hh = ((rows - 90) * 3 / 5).max(80);
            let slot = rect(r + 12, top, rw - 24, hh);
            c.rounded(slot, 8, 0xffeef3fa);
            let dst = slot.inset(8).fit(img.w, img.h);
            c.blit(img, dst);
            if id == 85 {
                for n in 1..3 {
                    let x = dst.x + (img.w * n / 3) * dst.w / img.w;
                    let y = dst.y + (img.h * n / 3) * dst.h / img.h;
                    c.fill(rect(x, dst.y, 2, dst.h), WHITE);
                    c.fill(rect(dst.x, y, dst.w, 2), WHITE)
                }
            }
            top += hh + 10;
        }
        if !self.draft.result.is_empty() {
            fields[OUTPUT] = rect(r + 12, top, rw - 24, y + rows - top - 12)
        } else {
            c.text(
                if busy {
                    "处理中…"
                } else if id == 80 {
                    "选好两侧目录后点击开始对比"
                } else {
                    "选择或拖入文件，先核对处理效果"
                },
                rect(r + 12, top, rw - 24, y + rows - top - 14),
                14,
                MUTED,
                false,
                true,
            )
        }
        let folder = self.draft.exported.as_ref().is_some_and(|path| !path.as_os_str().is_empty());
        if folder {
            self.button(c, rect(x + w - 142, h - 47, 142, 33), "打开输出文件夹", Action::OpenFolder, false)
        }
        if id == 113 && file_count > 0 {
            self.button(c, rect(x, h - 47, 78, 33), "拖出", Action::DragFiles, false);
            self.link(c, rect(x + 82, h - 47, 102, 33), "移除当前行", Action::RemoveFile);
            self.link(c, rect(x + 186, h - 47, 91, 33), "复制文件", Action::CopyFiles);
            self.link(c, rect(x + 280, h - 47, 91, 33), "局域网发送", Action::Lan(5));
        }
        let padding = if id == 113 && file_count > 0 { 375 } else { 0 };
        let status = if self.draft.status.is_empty() {
            "切换工具继续处理 · 橙点进行中，绿点可查看结果"
        } else {
            &self.draft.status
        };
        c.text(
            status,
            rect(x + 2 + padding, h - 49, w - padding - if folder { 155 } else { 8 }, 37),
            13,
            if self.draft.invalid { paint::RED } else { MUTED },
            false,
            false,
        );
    }
    pub(super) fn batch_paths(&mut self, id: usize, mut paths: Vec<String>) -> io::Result<()> {
        if paths.is_empty() {
            return Ok(());
        }
        if matches!(id, 109..=113) && !(id == 109 && self.draft.mode == 1) {
            let mut seen = HashSet::new();
            paths = self.draft.fields[0]
                .lines()
                .map(str::to_owned)
                .chain(paths)
                .filter(|p| seen.insert(p.to_lowercase()))
                .collect()
        }
        if (id == 108 || id == 109 && self.draft.mode == 1) && paths.len() != 1 {
            return Err(problem("请一次选择一个文件"));
        }
        if paths.len() > 1000 || paths.iter().map(String::len).sum::<usize>() > 950_000 {
            return Err(problem("最多一次处理 1000 个文件，请分批操作"));
        }
        if paths.iter().any(|p| p.contains(['\n', '\r', '\0']) || !Path::new(p).is_absolute()) {
            return Err(problem("请选择本地绝对路径"));
        }
        if matches!(id, 81 | 82 | 100) && paths.len() != 1 {
            return Err(problem("请一次选择一个文件"));
        }
        if matches!(id, 83..=85 | 90) && !paths.iter().all(|p| model::is_image(p)) {
            return Err(problem("请选择图片文件"));
        }
        if id == 80 {
            if paths.len() == 1 && self.draft.fields[0].lines().count() == 1 {
                paths.insert(0, self.draft.fields[0].clone())
            }
            if paths.len() > 2 {
                return Err(problem("只能比较两个目录"));
            }
        }
        self.replace_source(paths.join("\n"));
        if !matches!(id, 110..=111) && (id != 80 || self.draft.fields[0].lines().count() == 2) {
            self.start()?
        }
        Ok(())
    }
    pub(super) fn batch_action(&mut self, id: usize, a: Action) -> io::Result<()> {
        if a == Action::OpenFolder {
            if let Some(path) = self.draft.exported.as_ref().filter(|p| p.is_dir()) {
                if !shell(&path.to_string_lossy(), None) {
                    return Err(problem("无法打开结果目录"));
                }
            }
            return Ok(());
        }
        if matches!(a, Action::Open | Action::OpenOther) {
            let paths = match id {
                80 => {
                    let right = a == Action::OpenOther;
                    let Some(path) = select_directory(if right { "选择右侧目录" } else { "选择左侧目录" })
                    else {
                        return Ok(());
                    };
                    let mut pair: Vec<_> = self.draft.fields[0].split('\n').map(String::from).collect();
                    pair.resize(2, String::new());
                    pair[usize::from(right)] = path;
                    self.replace_source(pair.join("\n"));
                    return Ok(());
                }
                81 | 82 => choose(false, if id == 81 { "" } else { "rackparts" }).into_iter().collect(),
                109 if self.draft.mode == 1 => choose(false, "zip").into_iter().collect(),
                108 => choose(false, "gif").into_iter().collect(),
                109..=113 if a == Action::OpenOther => select_directory("添加文件夹").into_iter().collect(),
                _ => choose_many(id != 79 && id < 109)?,
            };
            return self.batch_paths(id, paths);
        }
        if self.busy() || self.job.is_some() {
            return Err(problem("请等预览完成"));
        }
        if self.draft.fields[0].is_empty() {
            return Err(problem("请先选择文件"));
        }
        if self.draft.invalid || self.draft.result.is_empty() {
            return self.start();
        }
        if self.draft.exported.as_ref().is_some_and(|d| d.as_os_str().is_empty()) {
            return Err(problem("本批改名已完成，请重新选择源文件"));
        }
        if id == 79 && self.draft.mode == 1 {
            if !confirm("将按预览直接修改所选文件的名称，其他程序引用的路径可能失效。确认原地改名？")
            {
                return Ok(());
            }
            return self.launch_job(Some(PathBuf::new()));
        }
        if matches!(id, 83..=85)
            && self.draft.fields[0].lines().any(is_multi)
            && !confirm("动图或多页图片将仅取第一帧，确认生成静态图片副本吗？")
        {
            return Ok(());
        }
        if let Some(dir) = select_directory("选择输出位置，将新建一个独立子目录") {
            self.launch_job(Some(dir.into()))?
        }
        Ok(())
    }
}
pub(super) fn is_multi(path: &str) -> bool {
    Path::new(path)
        .extension()
        .is_some_and(|e| ["gif", "webp", "tif", "tiff"].iter().any(|ext| e.eq_ignore_ascii_case(ext)))
}
fn num(s: &str, min: u64, max: u64) -> io::Result<u64> {
    s.trim()
        .parse::<u64>()
        .ok()
        .filter(|v| (min..=max).contains(v))
        .ok_or_else(|| io::Error::other(format!("请输入 {min} 到 {max} 之间的整数")))
}
fn pattern(rule: &str, path: &Path, i: usize) -> String {
    let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    rule.replace("{序号}", &format!("{:03}", i + 1)).replace("{日期}", &date(now())).replace("{文件名}", name)
}
fn plan(paths: &[&str], rule: &str, in_place: bool) -> io::Result<Vec<String>> {
    if rule.trim().is_empty() || rule.len() > 512 {
        return Err(problem("请填写命名规则"));
    }
    let mut taken = HashSet::new();
    let mut names = vec![];
    for (i, s) in paths.iter().enumerate() {
        let path = Path::new(s);
        if !ordinary(path)?.is_file() {
            return Err(problem("仅支持普通文件"));
        }
        let mut name = pattern(rule.trim(), path, i);
        if let Some(ext) = path.extension() {
            name.push('.');
            name.push_str(&ext.to_string_lossy())
        }
        if !safe_name(&name) {
            return Err(problem("新文件名为空、含非法字符或过长"));
        }
        let target = if in_place { path.with_file_name(&name) } else { PathBuf::from(&name) };
        if !taken.insert(target.to_string_lossy().to_lowercase())
            || in_place && target != path && target.try_exists()?
        {
            return Err(problem("有同名文件，请在规则中加入 {序号} 或更换名称"));
        }
        names.push(name)
    }
    Ok(names)
}
/// MoveFileW 不替换已有文件。中途取消或失败时，按相反顺序恢复已完成的改名。
#[cfg(windows)]
pub(super) fn move_new(source: &str, dest: &str) -> io::Result<()> {
    if unsafe { windows_sys::Win32::Storage::FileSystem::MoveFileW(wide(source).as_ptr(), wide(dest).as_ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
#[cfg(target_os = "macos")]
pub(super) fn move_new(source: &str, dest: &str) -> io::Result<()> {
    crate::macos::move_new(Path::new(source), Path::new(dest))
}
fn rename(paths: &[&str], names: &[String], dir: Option<&Path>, stop: &AtomicUsize) -> io::Result<String> {
    let mut text = String::new();
    let mut changed: Vec<(String, String)> = vec![];
    for (i, (s, name)) in paths.iter().zip(names).enumerate() {
        let old = Path::new(s);
        let from = old.file_name().unwrap_or_default().to_string_lossy();
        text.push_str(&format!("{:03}   {from}   →   {name}\n", i + 1));
        if let Some(dest) = dir {
            if dest.as_os_str().is_empty() {
                let to = old.with_file_name(name).to_string_lossy().into_owned();
                let res = checked(stop).and_then(|_| if *s != to { move_new(s, &to) } else { Ok(()) });
                if let Err(e) = res {
                    let mut failed = 0;
                    for (a, b) in changed.iter().rev() {
                        if move_new(b, a).is_err() {
                            failed += 1
                        }
                    }
                    if failed != 0 {
                        return Err(io::Error::other(format!("已中断，{failed} 项被占用，未能还原，请核对目录")));
                    }
                    return Err(e);
                }
                if to != *s {
                    changed.push((s.to_string(), to))
                }
                stop.fetch_max(i + 1, Ordering::Relaxed);
            } else {
                verified_copy(old, &dest.join(name), None, stop)?;
                next(stop)?
            }
        }
    }
    Ok(text)
}

fn compare(pair: &[&str], mode: usize, stop: &AtomicUsize) -> io::Result<String> {
    if pair.len() != 2 || pair.contains(&"") {
        return Err(problem("请分别选择左右目录"));
    }
    let mut all = BTreeMap::<PathBuf, [Option<u64>; 2]>::new();
    let mut skipped = 0;
    let mut count = 0;
    for (i, s) in pair.iter().enumerate() {
        let root = Path::new(s);
        if !ordinary(root)?.is_dir() {
            return Err(problem("请选择两个普通文件夹"));
        }
        let mut pending = vec![root.to_path_buf()];
        while let Some(folder) = pending.pop() {
            for entry in fs::read_dir(&folder)? {
                checked(stop)?;
                let node = entry?;
                count += 1;
                if count > 100_000 {
                    return Err(problem("文件和子目录超过 10 万项，请选择较小的范围"));
                }
                let info = node.metadata()?;
                if info.file_attributes() & 0x400 != 0 {
                    skipped += 1;
                    continue;
                }
                let path = node.path();
                if info.is_dir() {
                    pending.push(path);
                    continue;
                }
                if !info.is_file() {
                    skipped += 1;
                    continue;
                }
                let rel = path.strip_prefix(root).map_err(io::Error::other)?;
                all.entry(rel.to_path_buf()).or_default()[i] = Some(info.len());
            }
        }
    }
    let mut totals = [0; 4];
    let mut body = String::new();
    let mut clipped = false;
    for (name, [l, r]) in all {
        checked(stop)?;
        let kind = match (l, r) {
            (None, _) => 1,
            (_, None) => 0,
            (Some(a), Some(b)) if a != b => 2,
            _ if mode == 0 => {
                let digest = |base: &str| checksum(&Path::new(base).join(&name).to_string_lossy(), stop);
                if digest(pair[0])? != digest(pair[1])? {
                    2
                } else {
                    3
                }
            }
            _ => 3,
        };
        totals[kind] += 1;
        if kind != 3 {
            if body.len() < 3_500_000 {
                body.push_str(&format!("{}    {}\n", ["仅左侧", "仅右侧", "差异"][kind], name.display()))
            } else {
                clipped = true
            }
        }
        next(stop)?
    }
    Ok(format!(
        "仅左侧 {}  ·  仅右侧 {}  ·  差异 {}  ·  {} {}  ·  跳过 {}\n\n{body}{}",
        totals[0],
        totals[1],
        totals[2],
        if mode == 0 { "内容相同" } else { "大小相同" },
        totals[3],
        skipped,
        if clipped { "\n差异过多，明细已截断" } else { "" }
    ))
}
#[derive(Serialize, Deserialize)]
struct Manifest {
    name: String,
    size: u64,
    chunk: u64,
    sha256: String,
    parts: Vec<String>,
}
fn chunk_name(i: usize) -> String {
    format!("片段-{:05}.part", i + 1)
}
/// 从 UTF-8 原件流式写入分段文件。保留每个字符、BOM 和换行，按文件名顺序拼回即为原文。
fn split_utf8(source: &Path, dir: &Path, mode: usize, arg: &str, stop: &AtomicUsize) -> io::Result<usize> {
    use std::io::{BufReader, BufWriter};
    let size = if mode == 2 { 1 } else { num(arg, 1, 1_000_000)? as usize };
    let info = ordinary(source)?;
    if !info.is_file() || info.len() == 0 {
        return Err(problem("请选非空 UTF-8 文本文件"));
    }
    let mut stream = BufReader::with_capacity(65536, fs::File::open(source)?);
    let mut created = Vec::new();
    let result = (|| {
        let mut block = vec![0u8; 65540];
        let mut carry = 0;
        let mut file: Option<BufWriter<fs::File>> = None;
        let (mut count, mut blank, mut any) = (0, true, false);
        loop {
            checked(stop)?;
            let n = stream.read(&mut block[carry..])?;
            if n == 0 {
                if carry != 0 {
                    return Err(problem("末尾不是完整的 UTF-8 字符"));
                }
                break;
            }
            let len = n + carry;
            let bytes = &block[..len];
            let valid = match std::str::from_utf8(bytes) {
                Ok(v) => v,
                Err(e) if e.error_len().is_none() => std::str::from_utf8(&bytes[..e.valid_up_to()]).unwrap(),
                Err(_) => return Err(problem("请选择 UTF-8 文件，可通过文件编码工具另存后再分割")),
            };
            let mut start = 0;
            for (idx, ch) in valid.char_indices() {
                if ch == '\0' {
                    return Err(problem("文件含空字符，请检查编码"));
                }
                if file.is_none() {
                    if created.len() >= 10000 {
                        return Err(problem("分段数量不能超过一万，请增大每段数量"));
                    }
                    let path = dir.join(format!("段落-{:05}.txt", created.len() + 1));
                    file = Some(BufWriter::new(fs::File::create_new(&path)?));
                    created.push(path);
                    next(stop)?;
                }
                let split = match mode {
                    0 => {
                        if ch == '\n' {
                            count += 1
                        }
                        count == size
                    }
                    1 => {
                        count += 1;
                        count == size
                    }
                    _ => {
                        let boundary = ch == '\n' && blank && any;
                        if ch == '\n' {
                            blank = true
                        } else if !ch.is_whitespace() {
                            blank = false;
                            any = true
                        }
                        if boundary {
                            any = false
                        }
                        boundary
                    }
                };
                if split {
                    let end = idx + ch.len_utf8();
                    let mut writer = file.take().unwrap();
                    writer.write_all(&bytes[start..end])?;
                    writer.flush()?;
                    start = end;
                    count = 0
                }
            }
            if let Some(w) = file.as_mut() {
                w.write_all(&bytes[start..valid.len()])?
            }
            let length = valid.len();
            carry = len - length;
            block.copy_within(length..len, 0);
        }
        if let Some(mut w) = file {
            w.flush()?
        }
        let current = stream.get_ref().metadata()?;
        if current.len() != info.len() || current.modified().ok() != info.modified().ok() {
            return Err(problem("分割时源文件发生变化，请重试"));
        }
        checked(stop)?;
        Ok(created.len())
    })();
    if result.is_err() {
        for path in created {
            let _ = fs::remove_file(path);
        }
    }
    result
}

/// 固定的分片名取代清单中的路径，仅从用户选定目录读取。清单最后写，取消时不会误报可合并。
fn split(source: &Path, size: u64, dir: Option<&Path>, stop: &AtomicUsize) -> io::Result<String> {
    let meta = ordinary(source)?;
    let count = meta.len().div_ceil(size);
    if !meta.is_file() || count == 0 || count > 10000 {
        return Err(problem("只能拆分非空文件，分片最多一万份，请调大分片体积"));
    }
    let name =
        source.file_name().and_then(|s| s.to_str()).filter(|s| safe_name(s)).ok_or_else(|| problem("文件名不支持"))?;
    let mut text =
        format!("{name}\n{} 字节  →  {count} 份\n最后一份 {} 字节\n", meta.len(), meta.len() - (count - 1) * size);
    if let Some(dir) = dir {
        let mut parts = Vec::with_capacity(count as usize);
        let sha256 = checksum(&source.to_string_lossy(), stop)?;
        let mut input = fs::File::open(source)?;
        for i in 0..count {
            checked(stop)?;
            let path = dir.join(chunk_name(i as usize));
            let mut file = fs::File::create_new(&path)?;
            copy_exact(&mut input, &mut file, (meta.len() - size * i).min(size), stop)?;
            file.sync_all()?;
            drop(file);
            parts.push(checksum(&path.to_string_lossy(), stop)?);
            next(stop)?
        }
        let current = input.metadata()?;
        if current.len() != meta.len() || current.modified().ok() != meta.modified().ok() {
            return Err(problem("拆分时原文件已变化，请重试"));
        }
        let value = Manifest { name: name.to_owned(), size: meta.len(), chunk: size, sha256, parts };
        let mut file = fs::File::create_new(dir.join("清单.rackparts"))?;
        file.write_all(&serde_json::to_vec_pretty(&value)?)?;
        file.sync_all()?;
        text.push_str(&format!("SHA-256  {}\n保留清单和全部分片，再使用「文件合并」。", value.sha256))
    }
    Ok(text)
}
fn copy_exact(input: &mut fs::File, out: &mut fs::File, mut len: u64, stop: &AtomicUsize) -> io::Result<()> {
    let mut buf = vec![0u8; 256 * 1024];
    while len > 0 {
        checked(stop)?;
        let sz = len.min(buf.len() as u64) as usize;
        input.read_exact(&mut buf[..sz])?;
        out.write_all(&buf[..sz])?;
        len -= sz as u64;
    }
    Ok(())
}
fn merge(list: &Path, dir: Option<&Path>, stop: &AtomicUsize) -> io::Result<String> {
    let meta = ordinary(list)?;
    if !meta.is_file() || meta.len() > 1024 * 1024 {
        return Err(problem("请选择有效分片清单"));
    }
    let root = list.parent().ok_or_else(|| problem("清单目录无效"))?;
    let f = fs::File::open(list)?.take(1024 * 1024 + 1);
    let manifest: Manifest = serde_json::from_reader(io::BufReader::new(f)).map_err(|_| problem("无法识别分片清单"))?;
    if !safe_name(&manifest.name)
        || manifest.parts.is_empty()
        || manifest.parts.len() > 10000
        || manifest.chunk == 0
        || manifest.chunk > 4096 * 1024 * 1024
        || manifest.size.div_ceil(manifest.chunk) != manifest.parts.len() as u64
        || manifest.sha256.len() != 64
    {
        return Err(problem("清单中的文件名、长度或分片数无效"));
    }
    let mut text = format!(
        "{}\n{} 字节  ·  {} 份\nSHA-256  {}\n",
        manifest.name,
        manifest.size,
        manifest.parts.len(),
        manifest.sha256
    );
    let tmp = dir.map(|d| d.join(".joining.racktmp"));
    let mut out = tmp.as_deref().map(fs::File::create_new).transpose()?;
    let result = (|| {
        for (i, hash) in manifest.parts.iter().enumerate() {
            checked(stop)?;
            let path = records::legacy_file(root, &chunk_name(i))
                .map_err(|_| io::Error::other(format!("第 {} 片缺失或不是普通文件", i + 1)))?;
            let size = (manifest.size - manifest.chunk * i as u64).min(manifest.chunk);
            if ordinary(&path)?.len() != size || &checksum(&path.to_string_lossy(), stop)? != hash {
                return Err(io::Error::other(format!("第 {} 片大小或校验值不一致", i + 1)));
            }
            if let Some(sink) = &mut out {
                copy_exact(&mut fs::File::open(&path)?, sink, size, stop)?
            }
            next(stop)?
        }
        if let (Some(file), Some(tmp), Some(dir)) = (out.take(), tmp.as_ref(), dir) {
            file.sync_all()?;
            drop(file);
            if checksum(&tmp.to_string_lossy(), stop)? != manifest.sha256 {
                return Err(problem("合并后与原件校验不一致"));
            }
            move_new(&tmp.to_string_lossy(), &dir.join(&manifest.name).to_string_lossy())?;
            text.push_str("合并完成，整份文件校验一致。")
        } else {
            text.push_str("全部分片校验通过，可以合并。")
        }
        Ok(text)
    })();
    drop(out);
    if let Some(path) = tmp.filter(|_| result.is_err()) {
        let _ = fs::remove_file(path);
    }
    result
}

/// 同一张图先找满足大小的最高质量，质量过低时按面积比缩小，再确认实际输出字节数。
pub(super) fn compress(pic: &Canvas, limit: u64, stop: &AtomicUsize) -> io::Result<(Vec<u8>, u32, i32, i32)> {
    let mut scaled = None;
    for _ in 0..16 {
        let image = scaled.as_ref().unwrap_or(pic);
        let (mut low, mut high) = (38u32, 97u32);
        let mut best = None;
        let mut last = 0;
        while low <= high {
            checked(stop)?;
            let q = (low + high) / 2;
            let bytes = image.jpeg(q)?;
            last = bytes.len() as u64;
            if last <= limit {
                best = Some((bytes, q, image.w, image.h));
                low = q + 1
            } else {
                high = q - 1
            }
        }
        if let Some(good) = best {
            return Ok(good);
        }
        if image.w == 1 && image.h == 1 {
            break;
        }
        let f = ((limit as f64 / last as f64).sqrt() * 0.91).clamp(0.12, 0.90);
        let mut next = Canvas::new(((image.w as f64 * f) as i32).max(1), ((image.h as f64 * f) as i32).max(1))?;
        next.smoothing(true);
        next.blit(pic, next.area());
        scaled = Some(next)
    }
    Err(problem("图片无法压到目标大小，请提高上限"))
}
fn tiles(image: &Canvas, base: &Path, stop: &AtomicUsize) -> io::Result<()> {
    if image.w < 3 || image.h < 3 {
        return Err(problem("九宫格要求图片宽高至少为 3 像素"));
    }
    fs::create_dir(base)?;
    for j in 0..3 {
        for i in 0..3 {
            checked(stop)?;
            let (x, y) = (image.w * i / 3, image.h * j / 3);
            let cut = rect(x, y, (i + 1) * image.w / 3 - x, (j + 1) * image.h / 3 - y);
            image.crop(cut)?.save_copy(&base.join(format!("{:02}.png", j * 3 + i + 1)), None)?;
        }
    }
    Ok(())
}
fn output_name(source: &Path, index: usize) -> String {
    let base = source.file_stem().unwrap_or_default().to_string_lossy().chars().take(75).collect::<String>();
    format!("{:03}-{base}", index + 1)
}
fn render_images(
    id: usize,
    mode: usize,
    paths: &[&str],
    arg: &str,
    dir: Option<&Path>,
    stop: &AtomicUsize,
) -> io::Result<convert::Output> {
    let mut out = convert::Output::default();
    if id == 90 && dir.is_some() {
        return Err(problem("请进入图片编辑器添加批注"));
    }
    if id == 83 {
        num(arg, 2, 102400)?;
    }
    for (i, path) in paths.iter().enumerate() {
        checked(stop)?;
        let source = Path::new(path);
        if !model::is_image(path) || !ordinary(source)?.is_file() {
            return Err(problem("仅支持普通图片文件"));
        }
        let name = output_name(source, i);
        if dir.is_none() && i > 0 {
            out.text.push_str(&format!("\n另有 {} 张，预览仅显示第一张。", paths.len() - 1));
            break;
        }
        let (mut pic, w, h) = Canvas::load_size(path, 32768, 40_000_000)?;
        let mut result = format!("{name}    {w} × {h}");
        match id {
            83 => {
                let (bytes, q, x, y) = compress(&pic, num(arg, 2, 102400)? * 1024, stop)?;
                result.push_str(&format!("  →  {x} × {y}    {:.2} KB    JPEG {q}", bytes.len() as f64 / 1024.));
                if let Some(d) = dir {
                    let mut file = fs::File::create_new(d.join(format!("{name}.jpg")))?;
                    file.write_all(&bytes)?;
                    file.sync_all()?
                } else {
                    pic = Canvas::memory(&bytes, 1400)?
                }
            }
            84 => {
                editor::watermark(&mut pic, &pattern(arg, source, i), mode)?;
                if let Some(d) = dir {
                    pic.save_copy(&d.join(format!("{name}.png")), Some(path))?
                }
            }
            85 => {
                if w < 3 || h < 3 {
                    return Err(problem("图片宽高至少需要 3 像素"));
                }
                if let Some(d) = dir {
                    tiles(&pic, &d.join(&name), stop)?
                }
                result.push_str("  →  9 张 PNG")
            }
            _ => {}
        }
        if i == 0 && dir.is_none() {
            let bounds = rect(0, 0, pic.w.min(1440), pic.h.min(1000));
            let thumb = Canvas::thumbnail(pic.pixels(), pic.w as usize, pic.area(), bounds)?;
            out.image = Some((thumb.w, thumb.h, thumb.pixels().to_vec()))
        }
        out.text.push_str(&result);
        out.text.push('\n');
        next(stop)?
    }
    Ok(out)
}
pub(super) fn process(
    id: usize,
    mode: usize,
    fields: [String; 3],
    dest: Option<PathBuf>,
    stop: &AtomicUsize,
) -> io::Result<convert::Output> {
    let [values, arg, _] = fields;
    let paths = values.lines().collect::<Vec<_>>();
    if paths.is_empty() || paths.len() > 1000 || paths.iter().any(|p| !Path::new(p).is_absolute()) {
        return Err(problem("请先选择所需文件或文件夹"));
    }
    if matches!(id, 81 | 82) && paths.len() != 1 {
        return Err(problem("请选择一个文件"));
    }
    let mut out = convert::Output::default();
    let dir = if let Some(parent) = dest {
        if parent.as_os_str().is_empty() {
            if id != 79 || mode != 1 {
                return Err(problem("需要指定输出位置"));
            }
            Some(parent)
        } else {
            if !ordinary(&parent)?.is_dir() {
                return Err(problem("输出位置无效"));
            }
            let dir = parent.join(format!("晾衣架-{}-{}", CARDS[id].2, now()));
            fs::create_dir(&dir)?;
            Some(dir)
        }
    } else {
        None
    };
    let target = dir.as_deref();
    let result = (|| -> io::Result<()> {
        checked(stop)?;
        out.text = match id {
            79 => rename(&paths, &plan(&paths, &arg, mode == 1)?, target, stop)?,
            80 => compare(&paths, mode, stop)?,
            100 => {
                let dir = target.ok_or_else(|| problem("请选择输出位置"))?;
                let count = split_utf8(Path::new(paths[0]), dir, mode, &arg, stop)?;
                format!("已写入 {count} 个 UTF-8 文件。保留原件、换行和全部文字。")
            }
            108 => {
                if paths.len() != 1 {
                    return Err(problem("一次只能拆分一张 GIF"));
                }
                let mut gif =
                    paint::Gif::read(paths[0]).ok_or_else(|| problem("请提供多帧 GIF，最多 64 MB、8000 帧"))?;
                let mut pic = Canvas::load_size(paths[0], 32768, 24000000)?.0;
                let n = gif.frames();
                let mut body = format!("{} × {} · 共 {n} 帧\n", pic.w, pic.h);
                let thumb = Canvas::thumbnail(pic.pixels(), pic.w as usize, pic.area(), rect(0, 0, 800, 540))?;
                out.image = Some((thumb.w, thumb.h, thumb.pixels().to_vec()));
                if target.is_some() && pic.pixels().len().saturating_mul(n) > 1_200_000_000 {
                    return Err(problem("展开后过大，请先裁剪 GIF"));
                }
                let mut total = 0u64;
                for i in 0..n {
                    checked(stop)?;
                    let delay = gif.delay();
                    total += delay as u64;
                    body.push_str(&format!("帧 {:04}    {} ms\n", i + 1, delay));
                    if let Some(dir) = target {
                        pic.save_copy(&dir.join(format!("frame-{:04}-{delay}ms.png", i + 1)), None)?;
                    }
                    if i + 1 < n {
                        pic = gif.step(false)?;
                    }
                    next(stop)?;
                }
                format!("总时长 {:.2} 秒 · {body}", total as f64 / 1000.)
            }
            109..=113 => collection::run(id, mode, &paths, &arg, target, stop)?,
            81 => split(Path::new(paths[0]), num(&arg, 1, 4096)? * 1024 * 1024, target, stop)?,
            82 => merge(Path::new(paths[0]), target, stop)?,
            83..=85 | 90 => {
                out = render_images(id, mode, &paths, &arg, target, stop)?;
                // 包内仅使用本次按序生成的文件，外部程序临时放入的文件不能混入。
                if let Some(dir) = target.filter(|_| id == 83 && mode == 1) {
                    let generated = paths
                        .iter()
                        .enumerate()
                        .map(|(i, source)| dir.join(format!("{}.jpg", output_name(Path::new(source), i))))
                        .collect::<Vec<_>>();
                    let generated = generated
                        .iter()
                        .map(|v| v.to_str().ok_or_else(|| problem("输出路径无效")))
                        .collect::<io::Result<Vec<_>>>()?;
                    collection::run(109, 0, &generated, "", Some(dir), stop)?;
                    out.text.push_str("\n已生成中转文件.zip · 点挂回可选目标杆");
                }
                return Ok(());
            }
            _ => return Err(problem("请选择文件工具")),
        };
        Ok(())
    })();
    if let Err(e) = result {
        if let Some(d) = target.filter(|p| !p.as_os_str().is_empty()) {
            let _ = fs::remove_dir(d);
        }
        return Err(e);
    }
    if let Some(d) = target {
        out.text = if d.as_os_str().is_empty() {
            format!("原地改名完成\n\n{}", out.text)
        } else {
            format!("输出目录   {}\n\n{}", d.display(), out.text)
        }
    }
    out.exported = dir;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn streaming_text_roundtrip_across_utf8_boundary() {
        let root = std::env::temp_dir().join(format!("rack-split-{}-{}", std::process::id(), now()));
        fs::create_dir(&root).unwrap();
        let file = root.join("原文.txt");
        let data = format!("{}我爱中文\r\nTest\r\n\r\n文件末尾\n", "z".repeat(65535));
        fs::write(&file, data.as_bytes()).unwrap();
        for (mode, n) in ["2", "30000", "1"].into_iter().enumerate() {
            let dir = root.join(mode.to_string());
            fs::create_dir(&dir).unwrap();
            let count = split_utf8(&file, &dir, mode, n, &AtomicUsize::new(0)).unwrap();
            assert_eq!(count, [2, 3, 2][mode]);
            let back = (1..=count)
                .map(|i| fs::read_to_string(dir.join(format!("段落-{i:05}.txt"))).unwrap())
                .collect::<String>();
            assert_eq!(back, data)
        }
        assert!(split_utf8(&file, &root, 0, "1", &AtomicUsize::new(usize::MAX)).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), data);
        fs::remove_dir_all(root).unwrap()
    }
    #[test]
    fn new_names_reject_collisions_and_protect_sources() {
        let root = std::env::temp_dir().join(format!("rack-names-{}-{}", std::process::id(), now()));
        fs::create_dir_all(root.join("out")).unwrap();
        let paths = ["A.txt", "B.txt"].map(|v| root.join(v).to_string_lossy().into_owned());
        for p in &paths {
            fs::write(p, p.as_bytes()).unwrap()
        }
        let sources = paths.iter().map(String::as_str).collect::<Vec<_>>();
        for invalid in ["CON", "../A", "X", "LPT2", "a:b", "A"] {
            assert!(plan(&sources, invalid, true).is_err())
        }
        let names = plan(&sources, "{序号}-{文件名}", false).unwrap();
        assert_eq!(names, ["001-A.txt", "002-B.txt"]);
        let stop = AtomicUsize::new(0);
        rename(&sources, &names, Some(&root.join("out")), &stop).unwrap();
        assert_eq!(fs::read_to_string(root.join("A.txt")).unwrap(), paths[0]);
        assert_eq!(fs::read_to_string(root.join("out/002-B.txt")).unwrap(), paths[1]);
        let occupied = root.join(&names[1]);
        fs::write(&occupied, "keep").unwrap();
        assert!(rename(&sources, &names, Some(Path::new("")), &stop).is_err());
        assert!(!root.join(&names[0]).exists() && root.join("A.txt").exists());
        assert_eq!(fs::read_to_string(occupied).unwrap(), "keep");
        for n in &names {
            fs::remove_file(root.join("out").join(n)).unwrap()
        }
        for p in &paths {
            fs::copy(p, root.join("out").join(Path::new(p).file_name().unwrap())).unwrap();
        }
        let dest = root.join("out");
        let dirs = [root.to_str().unwrap(), dest.to_str().unwrap()];
        fs::write(dest.join("B.txt"), "x".repeat(paths[1].len())).unwrap();
        let content = compare(&dirs, 0, &stop).unwrap();
        assert!(content.contains("差异    B.txt"));
        assert!(!compare(&dirs, 1, &stop).unwrap().contains("差异    B.txt"));
        fs::remove_dir_all(root).unwrap()
    }
    #[test]
    fn split_merge_checks_corruption_missing_parts_and_cancellation() {
        let root = std::env::temp_dir().join(format!("rack-chunks-{}-{}", std::process::id(), now()));
        let dir = root.join("parts");
        let out = root.join("output");
        fs::create_dir_all(&dir).unwrap();
        fs::create_dir(&out).unwrap();
        let file = root.join("test.bin");
        let data = (0..980071).map(|x| (x % 191) as u8).collect::<Vec<_>>();
        fs::write(&file, &data).unwrap();
        let stop = AtomicUsize::new(0);
        split(&file, 400000, Some(&dir), &stop).unwrap();
        let list = dir.join("清单.rackparts");
        merge(&list, Some(&out), &stop).unwrap();
        assert_eq!(fs::read(out.join("test.bin")).unwrap(), data);
        stop.store(usize::MAX, Ordering::Relaxed);
        assert!(merge(&list, None, &stop).is_err());
        stop.store(0, Ordering::Relaxed);
        assert!(merge(&list, Some(&out), &stop).is_err());
        assert_eq!(fs::read(out.join("test.bin")).unwrap(), data);
        fs::write(dir.join(chunk_name(0)), [0x33; 400000]).unwrap();
        assert!(merge(&list, Some(&out), &stop).is_err());
        assert!(!out.join(".joining.racktmp").exists());
        fs::remove_file(dir.join(chunk_name(0))).unwrap();
        assert!(merge(&list, None, &stop).is_err());
        let mut bad: Manifest = serde_json::from_slice(&fs::read(&list).unwrap()).unwrap();
        bad.name = "../outside.bin".into();
        fs::write(&list, serde_json::to_vec(&bad).unwrap()).unwrap();
        assert!(merge(&list, Some(&out), &stop).is_err() && !root.join("outside.bin").exists());
        fs::remove_dir_all(root).unwrap()
    }
    #[test]
    fn grid_preserves_all_pixels_and_compression_meets_actual_limit() {
        let _rt = paint::Runtime::start().unwrap();
        let root = std::env::temp_dir().join(format!("rack-tiles-{}-{}", std::process::id(), now()));
        let mut img = Canvas::new(513, 347).unwrap();
        for (i, p) in img.data().iter_mut().enumerate() {
            *p = 0xff000000 | (i as u32).wrapping_mul(8240263)
        }
        let stop = AtomicUsize::new(0);
        tiles(&img, &root, &stop).unwrap();
        let mut total = 0;
        for j in 0..3 {
            for i in 0..3 {
                let r = Canvas::load(&root.join(format!("{:02}.png", j * 3 + i + 1)).to_string_lossy(), 1024).unwrap();
                let (x, y) = (img.w * i / 3, img.h * j / 3);
                let original = img.crop(rect(x, y, r.w, r.h)).unwrap();
                assert_eq!(r.pixels(), original.pixels());
                total += r.w * r.h;
            }
        }
        assert_eq!(total, img.w * img.h);
        let (data, _, w, h) = compress(&img, 8192, &stop).unwrap();
        assert!(data.len() <= 8192 && data.starts_with(&[255, 216]) && data.ends_with(&[255, 217]));
        assert_eq!(Canvas::memory(&data, 1024).unwrap().area(), rect(0, 0, w, h));
        let before = img.pixels().to_vec();
        for style in 0..4 {
            let mut new = img.crop(img.area()).unwrap();
            editor::watermark(&mut new, "本地样例", style).unwrap();
            assert_ne!(new.pixels(), before)
        }
        fs::remove_dir_all(root).unwrap()
    }
}
