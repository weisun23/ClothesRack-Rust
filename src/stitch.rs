//! 长截图只比较相邻视口。匹配证据不足时保留已经拼好的内容，允许用户回滚后继续。
use crate::paint::{rect, Area, Canvas};
use std::{collections::HashMap, io};
// 接缝历史只留两帧被替换的重叠像素和上一帧签名，避免复制完整长图。
struct Seam {
    offset: usize,
    tail: Vec<u32>,
    // 补回自动匹配丢弃的上半段，重调时不重新采集桌面。
    head: Vec<u32>,
    rows: Vec<[u64; 4]>,
}
pub struct Stitch {
    /// 0 下、1 上、2 右、3 左。已有接缝时保持轴向，防止误滚打乱像素。
    pub direction: usize,
    seams: Vec<Seam>,
    pub paused: bool,
    w: usize,
    h: usize,
    rows: Vec<[u64; 4]>,
    pixels: Vec<u32>,
    pub frames: usize,
    /// 仅保留最近未匹配的视口。调整期间冻结，直到用户明确采用或放弃。
    pending: Option<Canvas>,
    pub manual: Option<usize>,
    candidate: usize,
    pub stopped: bool,
    pub unmatched: bool,
    pub status: &'static str,
}
/// 按四列分别取样。任一小块的固定悬浮按钮或滚动条不会使整行失去匹配证据。
fn lines(img: &Canvas) -> Vec<[u64; 4]> {
    let w = img.w as usize;
    let skip = (w / 12).min(20);
    let width = w - 2 * skip;
    img.pixels()
        .chunks_exact(w)
        .map(|row| {
            std::array::from_fn(|i| {
                let part = &row[skip + width * i / 4..skip + width * (i + 1) / 4];
                let Some(&first) = part.first() else { return 0 };
                if part.iter().all(|p| *p == first) {
                    return 0;
                }
                // 固定步长抽样可能恰好跳过窄字形、细网格和单像素分隔线，整段哈希后再做遮挡容错。
                use std::hash::{Hash, Hasher};
                let mut hasher = std::hash::DefaultHasher::new();
                part.hash(&mut hasher);
                hasher.finish() | 1
            })
        })
        .collect()
}
/// 空白不投票。只有一个非空块时要求精确一致，多块时允许一处遮挡。
fn aligned(a: &[u64; 4], b: &[u64; 4]) -> bool {
    let mut same = 0;
    let mut different = 0;
    for (&x, &y) in a.iter().zip(b) {
        if x != y {
            different += 1
        } else if x != 0 {
            same += 1
        }
    }
    (same > 0 && different == 0) || (same >= 2 && different == 1)
}
impl Stitch {
    pub fn start(img: &Canvas) -> Self {
        Self {
            w: img.w as usize,
            h: img.h as usize,
            direction: 0,
            rows: lines(img),
            pixels: img.pixels().to_vec(),
            frames: 1,
            pending: None,
            manual: None,
            candidate: 0,
            seams: Vec::new(),
            paused: false,
            stopped: false,
            unmatched: false,
            status: "在框内向下滚动",
        }
    }

    /// 转到向下拼接的内部坐标。横向与反向只转换视口，长图在最终输出时还原一次。
    pub fn orient(&self, frame: Canvas) -> io::Result<Canvas> {
        match self.direction {
            1 => frame.rotate(3),
            2 => frame.rotate(0),
            3 => frame.rotate(1),
            _ => Ok(frame),
        }
    }
    pub fn horizontal(&self) -> bool {
        self.direction >= 2
    }
    pub fn reverse(&self) -> bool {
        matches!(self.direction, 1 | 3)
    }
    pub fn size(&self) -> (usize, usize) {
        if self.horizontal() {
            (self.height(), self.w)
        } else {
            (self.w, self.height())
        }
    }
    pub fn at_start(&self) -> bool {
        self.frames == 1 && !self.stopped && self.manual.is_none()
    }
    pub fn set_direction(&mut self, dir: usize) -> io::Result<()> {
        if dir > 3 || !self.at_start() {
            return Err(io::Error::other("开始拼接后请先退回首帧再换方向"));
        }
        if dir == self.direction {
            return Ok(());
        }
        let image = self.output()?;
        if dir >= 2 && image.w < 64 {
            return Err(io::Error::other("横向拼接的选区宽度至少需要 64 像素"));
        }
        let oriented = match dir {
            1 => image.rotate(3)?,
            2 => image.rotate(0)?,
            3 => image.rotate(1)?,
            _ => image,
        };
        let mut next = Self::start(&oriented);
        next.direction = dir;
        next.status = next.prompt();
        *self = next;
        Ok(())
    }
    fn prompt(&self) -> &'static str {
        ["在框内向下滚动", "在框内向上滚动", "在框内向右滚动", "在框内向左滚动"][self.direction]
    }
    fn oriented_preview(&self, data: &[u32], w: usize, full: Area, bounds: Area) -> io::Result<Canvas> {
        let bounds = if self.horizontal() { rect(0, 0, bounds.h, bounds.w) } else { bounds };
        let view = Canvas::thumbnail(data, w, full, bounds)?;
        match self.direction {
            1 => view.rotate(3),
            2 => view.rotate(1),
            3 => view.rotate(0),
            _ => Ok(view),
        }
    }
    pub fn height(&self) -> usize {
        self.pixels.len() / self.w
    }
    /// 预览和实际导出复用同一份已匹配内容。回退后视口跟随最后一段。
    pub fn preview(&self, bounds: Area) -> io::Result<Canvas> {
        let full = rect(0, 0, self.w as i32, self.height() as i32);
        self.oriented_preview(&self.pixels, self.w, full, bounds)
    }
    /// 直接截取顶部和底部，避免裁剪时生成原尺寸临时图。裁剪结束后不再继续拼接。
    pub fn trim(&mut self, top: usize, bottom: usize) -> bool {
        let h = self.height();
        if top >= h || bottom >= h - top || top + bottom == 0 {
            return false;
        }
        let (top, bottom) = if self.reverse() { (bottom, top) } else { (top, bottom) };
        self.pixels.copy_within(top * self.w..(h - bottom) * self.w, 0);
        self.pixels.truncate((h - top - bottom) * self.w);
        self.cancel_adjustment();
        self.seams.clear();
        self.pixels.shrink_to_fit();
        self.paused = true;
        self.stopped = true;
        self.unmatched = false;
        self.status = "已裁剪 · 可标注或保存";
        true
    }
    pub fn output(&self) -> io::Result<Canvas> {
        let (width, height) = self.size();
        let mut c = Canvas::new(width as i32, height as i32)?;
        let out = c.data();
        match self.direction {
            0 => out.copy_from_slice(&self.pixels),
            1 => {
                for (a, b) in out.chunks_exact_mut(width).zip(self.pixels.rchunks_exact(width)) {
                    a.copy_from_slice(b)
                }
            }
            dir => {
                for (i, row) in self.pixels.chunks_exact(self.w).enumerate() {
                    for (j, &v) in row.iter().enumerate() {
                        let idx = if dir == 2 { (height - 1 - j) * width + i } else { j * width + width - 1 - i };
                        out[idx] = v;
                    }
                }
            }
        }
        Ok(c)
    }
    pub fn can_adjust(&self) -> bool {
        !self.stopped && (self.pending.is_some() || self.can_revisit())
    }
    pub fn can_revisit(&self) -> bool {
        self.paused && !self.stopped && !self.unmatched && self.pending.is_none() && self.h > 2 && self.can_back()
    }
    pub fn remember_mismatch(&mut self, frame: Canvas) {
        if self.unmatched && !self.stopped && frame.w as usize == self.w && frame.h as usize == self.h && self.h > 2 {
            self.pending = Some(frame);
        } else {
            self.pending = None
        }
    }
    pub fn adjust(&mut self, step: i32) {
        if !self.can_adjust() {
            return;
        }
        self.paused = true;
        let initial = if self.can_revisit() {
            let old = self.seams.last().unwrap();
            self.height() - (old.offset + old.tail.len()) / self.w
        } else if self.candidate == 0 {
            self.h / 3
        } else {
            self.candidate
        };
        let dy = (self.manual.unwrap_or(initial) as i32 + step).clamp(1, self.h as i32 - 1);
        self.manual = Some(dy as usize);
        self.status = "检查接缝 · 选择采用或放弃";
    }
    pub fn cancel_adjustment(&mut self) {
        self.manual = None;
        self.pending = None;
        self.status = "已暂停 · 可回滚后继续";
    }
    /// 选择重叠区中线作为接缝。预览和应用共用相同的像素行，点采用前不动历史。
    pub fn join_preview(&self, bounds: Area) -> io::Result<Canvas> {
        let previous = if self.can_revisit() { self.seams.last() } else { None };
        let dy = self.manual.ok_or_else(|| io::Error::other("尚未进入接缝调整"))?;
        let cut = (self.h - dy) / 2;
        let half = (self.h / 2).min(88);
        let width = self.w.min(440);
        let x = (self.w - width) / 2;
        let mut c = Canvas::new(width as i32, (half * 2) as i32)?;
        let pixels = c.data();
        let prev_h = previous.map_or(self.height(), |item| (item.offset + item.tail.len()) / self.w);
        let start = prev_h - self.h + dy + cut - half;
        for i in 0..half {
            let old = (start + i) * self.w + x;
            let new = (cut + i) * self.w + x;
            let (before, after) = if let Some(p) = previous {
                let before = if old >= p.offset { &p.tail[old - p.offset..] } else { &self.pixels[old..] };
                let after =
                    if new < p.head.len() { &p.head[new..] } else { &self.pixels[p.offset + new - p.head.len()..] };
                (before, after)
            } else {
                let next = self.pending.as_ref().ok_or_else(|| io::Error::other("没有待拼接的画面"))?;
                (&self.pixels[old..], &next.pixels()[new..])
            };
            pixels[i * width..(i + 1) * width].copy_from_slice(&before[..width]);
            pixels[(i + half) * width..(i + half + 1) * width].copy_from_slice(&after[..width]);
        }
        self.oriented_preview(c.pixels(), width, c.area(), bounds)
    }
    pub fn apply_adjustment(&mut self) -> bool {
        let Some(dy) = self.manual.take() else { return false };
        let img = if let Some(img) = self.pending.take() {
            img
        } else if self.can_revisit() {
            let seam = self.seams.last().unwrap();
            let old_h = (seam.offset + seam.tail.len()) / self.w;
            if old_h + dy == self.height() {
                self.status = "已保留原接缝";
                return true;
            }
            let target = (old_h + dy) * self.w;
            // 在退回上次拼接之前先保证有空间接入新画面，失败时保留原图和回退记录。
            if old_h + dy > 32000
                || target > 24_000_000
                || self.pixels.try_reserve_exact(target.saturating_sub(self.pixels.len())).is_err()
            {
                self.status = "超过长度或空间限制，保留原图";
                return false;
            }
            let Ok(mut next) = Canvas::new(self.w as i32, self.h as i32) else {
                self.status = "空间不足，保留原图";
                return false;
            };
            next.data()[..seam.head.len()].copy_from_slice(&seam.head);
            next.data()[seam.head.len()..].copy_from_slice(&self.pixels[seam.offset..]);
            self.back();
            next
        } else {
            return false;
        };
        let ok = self.append(&img, lines(&img), dy, (self.h - dy) / 2);
        if ok {
            self.status = "已手动拼接 · 可回退或继续"
        }
        ok
    }
    pub fn can_back(&self) -> bool {
        !self.seams.is_empty()
    }
    pub fn pause(&mut self) {
        if self.stopped {
            return;
        }
        self.paused = !self.paused;
        self.status = if self.paused { "已暂停 · 可调整页面或保存" } else { self.prompt() }
    }
    pub fn back(&mut self) -> bool {
        let Some(seam) = self.seams.pop() else { return false };
        self.cancel_adjustment();
        self.pixels.truncate(seam.offset);
        self.pixels.extend_from_slice(&seam.tail);
        self.rows = seam.rows;
        self.frames -= 1;
        self.unmatched = false;
        self.paused = true;
        self.status =
            if self.stopped { "已退回，可保存当前结果" } else { "已退回 · 调整页面后继续" };
        true
    }
    pub fn stop(&mut self, message: &'static str) {
        self.cancel_adjustment();
        self.stopped = true;
        self.unmatched = true;
        self.status = message;
    }
    /// 下次自动滚动给大步长或慢渲染页面预留更多稳定时间，始终尊重用户速度档位。
    pub fn delay(&self, speed: usize, elapsed: std::time::Duration) -> u32 {
        let base = [820u32, 560, 360][speed.min(2)];
        let extra = if self.candidate * 2 >= self.h {
            base / 2
        } else if self.candidate * 4 >= self.h {
            base / 5
        } else {
            0
        };
        (base + extra).max((elapsed.as_millis().min(600) as u32) * 3).min(1800)
    }
    pub fn push(&mut self, img: &Canvas) -> bool {
        if self.stopped || self.paused {
            return false;
        }
        self.unmatched = true;
        self.pending = None;
        self.candidate = 0;
        if img.w as usize != self.w || img.h as usize != self.h {
            self.status = "选区变化，请重新框选";
            return false;
        }
        let next = lines(img);
        let old = &self.rows;
        let Some(first) = (0..self.h).find(|&y| old[y] != next[y]) else {
            self.status = self.prompt();
            self.unmatched = false;
            return false;
        };
        let end = (first..self.h).rfind(|&y| old[y] != next[y]).unwrap() + 1;
        let limit = (end - first).saturating_sub(16.max(self.h / 6));
        self.status = "未对齐，请稍向上滚动";
        if limit == 0 {
            return false;
        }
        let mut index: HashMap<(usize, u64), Vec<usize>> = HashMap::new();
        for (y, row) in old.iter().enumerate().take(end).skip(first) {
            for (col, &sig) in row.iter().enumerate() {
                if sig == 0 {
                    continue;
                }
                let bucket = index.entry((col, sig)).or_default();
                if bucket.len() <= 12 {
                    bucket.push(y)
                }
            }
        }
        let mut votes = vec![0u32; limit + 1];
        let mut seen = vec![0; limit + 1];
        for (y, row) in next.iter().enumerate().take(end).skip(first) {
            for (col, &sig) in row.iter().enumerate() {
                if sig == 0 {
                    continue;
                }
                if let Some(candidates) = index.get(&(col, sig)).filter(|v| v.len() <= 12) {
                    for &prior in candidates {
                        let d = prior.saturating_sub(y);
                        if (1..=limit).contains(&d) && seen[d] != y + 1 && aligned(&old[prior], row) {
                            seen[d] = y + 1;
                            votes[d] += 1
                        }
                    }
                }
            }
        }
        let dy = (1..=limit).max_by_key(|&n| votes[n]).unwrap();
        if votes[dy] > 0 {
            self.candidate = dy;
        }
        if votes[dy] < 5 {
            return false;
        }
        let mut seam = None;
        for d in (1..=limit).filter(|&d| votes[d] >= 5) {
            if d != dy && votes[d] * 100 >= votes[dy] * 86 {
                return false;
            }
            let (mut evidence, mut matched) = (0, 0);
            let mid = (first + end - d) / 2;
            let mut best = None;
            for y in first..end - d {
                if old[y + d] == [0; 4] && next[y] == [0; 4] {
                    continue;
                }
                evidence += 1;
                if aligned(&old[y + d], &next[y]) {
                    matched += 1;
                    if best.is_none_or(|p: usize| p.abs_diff(mid) > y.abs_diff(mid)) {
                        best = Some(y)
                    }
                }
            }
            if matched >= 5 && matched * 100 >= evidence * 88 {
                if d != dy {
                    return false;
                }
                seam = best;
            }
        }
        let Some(mid) = seam else { return false };
        // 已确认位移后优先在接缝两侧完全相同的行切换，避开浮标或动画造成的断笔。
        let base = self.height() - self.h;
        let cut = (mid.saturating_sub(40).max(first)..(mid + 41).min(end - dy))
            .filter(|&y| old[y + dy] == next[y])
            .min_by_key(|&y| {
                let start = y.saturating_sub(2);
                let stop = (y + 3).min(end - dy);
                let prior = &self.pixels[(base + start + dy) * self.w..(base + stop + dy) * self.w];
                let after = &img.pixels()[start * self.w..stop * self.w];
                (prior.iter().zip(after).step_by(3).filter(|(a, b)| a != b).count(), y.abs_diff(mid))
            })
            .unwrap_or(mid);
        self.append(img, next, dy, cut)
    }
    fn append(&mut self, img: &Canvas, next: Vec<[u64; 4]>, dy: usize, cut: usize) -> bool {
        let new_h = self.height() + dy;
        if new_h > 32000 || new_h * self.w > 24_000_000 {
            self.stop("已到长度上限 · F8 完成");
            return false;
        }
        // 留出下次更新的容量，同时不让 Vec 倍增到像素上限以上。
        let target = new_h * self.w;
        if target > self.pixels.capacity() {
            let reserve = (target + (self.w * self.h).min(2_000_000)).min(24_000_000).min(self.w * 32000);
            if self.pixels.try_reserve_exact(reserve - self.pixels.len()).is_err() {
                self.stop("内存不足，按 F8 保存已有部分");
                return false;
            }
        }
        let offset = (new_h - self.h + cut) * self.w;
        let old_rows = std::mem::replace(&mut self.rows, next);
        self.seams.push(Seam {
            offset,
            head: img.pixels()[..cut * self.w].to_vec(),
            tail: self.pixels[offset..].to_vec(),
            rows: old_rows,
        });
        // 最多八步，常规历史上限为八百万像素。极大视口至少保留最近一步。
        while self.seams.len() > 1
            && (self.seams.len() > 8
                || self.seams.iter().map(|s| s.tail.len() + s.head.len()).sum::<usize>()
                    > 8_000_000.min(28_000_000 - target))
        {
            self.seams.remove(0);
        }
        self.pixels.truncate(offset);
        self.pixels.extend_from_slice(&img.pixels()[cut * self.w..]);
        self.frames += 1;
        self.unmatched = false;
        self.status =
            ["已拼接 · 继续向下滚动", "已拼接 · 继续向上滚动", "已拼接 · 继续向右滚动", "已拼接 · 继续向左滚动"]
                [self.direction];
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// 构造带固定页眉页脚、稀疏段落、重复背景的视口，不从桌面采样。
    fn view(offset: usize, h: usize, period: usize, fixed: usize, thin: bool) -> Canvas {
        let mut c = Canvas::new(352, h as i32).unwrap();
        for (y, row) in c.data().as_chunks_mut::<352>().0.iter_mut().enumerate() {
            let line = if y < fixed {
                y + 40000
            } else if y >= h - fixed {
                h - y + 50000
            } else {
                (offset + y) % period
            };
            row.fill(0xffffffff);
            if thin && line % 23 > 8 {
                continue;
            }
            for (x, p) in row.iter_mut().enumerate() {
                if thin && (!(75..246).contains(&x) || (x + line) % 9 < 4) {
                    continue;
                }
                *p = 0xff000000 | ((line * 46817 + x * 173 + line * x * 13) as u32 & 0xffffff)
            }
        }
        c
    }
    #[test]
    fn manual_join_preview_cancel_and_undo() {
        let _rt = crate::paint::Runtime::start().unwrap();
        let first = view(0, 210, 16, 0, false);
        let mut s = Stitch::start(&first);
        let second = view(67, 210, 16, 0, false);
        assert!(!s.push(&second));
        s.remember_mismatch(second);
        s.adjust(-999);
        s.adjust(66);
        let preview = s.join_preview(rect(0, 0, 352, 176)).unwrap();
        assert_eq!(preview.pixels(), view(67 + 71 - 88, 176, 16, 0, false).pixels());
        assert_eq!(s.pixels, first.pixels());
        s.cancel_adjustment();
        assert!(!s.can_adjust());
        s.remember_mismatch(view(67, 210, 16, 0, false));
        s.adjust(-999);
        s.adjust(66);
        assert!(s.apply_adjustment());
        assert_eq!(s.pixels, view(0, 277, 16, 0, false).pixels());
        assert!(s.back());
        assert_eq!(s.pixels, first.pixels());
    }
    #[test]
    fn revisit_accepted_join_then_cancel_or_correct() {
        let _rt = crate::paint::Runtime::start().unwrap();
        let first = view(0, 210, 10000, 0, false);
        let mut s = Stitch::start(&first);
        assert!(s.push(&view(67, 210, 10000, 0, false)));
        s.pause();
        let accepted = s.pixels.clone();
        assert!(s.can_adjust(), "暂停后不能重调已经拼接的最后一段");
        s.adjust(0);
        assert_eq!(s.manual, Some(67));
        s.adjust(7);
        assert_eq!(s.pixels, accepted);
        s.cancel_adjustment();
        assert_eq!((s.frames, s.height()), (2, 277));
        assert_eq!(s.pixels, accepted);
        s.adjust(0);
        s.adjust(-1);
        assert!(s.apply_adjustment());
        assert_eq!((s.frames, s.height()), (2, 276));
        s.adjust(1);
        assert!(s.apply_adjustment());
        assert_eq!(s.pixels, accepted);
        assert!(s.back());
        assert_eq!(s.pixels, first.pixels());
    }
    #[test]
    fn rejects_ambiguous_and_reverse() {
        let _rt = crate::paint::Runtime::start().unwrap();
        for (period, delta) in [(16, 5), (200, 250)] {
            let first = view(0, 600, period, 0, false);
            let mut s = Stitch::start(&first);
            assert!(!s.push(&view(delta, 600, period, 0, false)), "周期 {period} 对应多个滚动距离");
            assert_eq!(s.pixels, first.pixels());
        }
        let mut s = Stitch::start(&view(0, 196, 10000, 0, false));
        assert!(s.push(&view(79, 196, 10000, 0, false)));
        for f in [view(12, 196, 10000, 0, false), view(502, 196, 10000, 0, false), view(119, 195, 10000, 0, false)] {
            assert!(!s.push(&f));
            assert_eq!(s.frames, 2)
        }
        assert!(s.push(&view(119, 196, 10000, 0, false)));
        assert_eq!(s.pixels, view(0, 315, 10000, 0, false).pixels())
    }
    #[test]
    fn fixed_bars_sparse_and_dynamic_edge() {
        let _rt = crate::paint::Runtime::start().unwrap();
        for thin in [true, false] {
            let mut s = Stitch::start(&view(0, 428, 10000, 29, thin));
            for step in [1, 12, 183, 307, 450] {
                let f = view(step, 428, 10000, 29, thin);
                assert!(s.push(&f), "稀疏={thin} 偏移={step}");
                assert!(!s.push(&f));
            }
            assert_eq!(s.pixels, view(0, 878, 10000, 29, thin).pixels());
        }
        let mut s = Stitch::start(&view(0, 320, 10000, 0, false));
        let mut f = view(70, 320, 10000, 0, false);
        for row in f.data().as_chunks_mut::<352>().0 {
            row[290..300].fill(0xffaabbcc)
        }
        assert!(s.push(&f), "小面积固定浮标不应破坏整行的匹配");
        for (got, want) in
            s.pixels.as_chunks::<352>().0.iter().zip(view(0, 390, 10000, 0, false).pixels().as_chunks::<352>().0)
        {
            assert_eq!(&got[..290], &want[..290])
        }
    }
    #[test]
    fn pause_back_and_resume_preserve_seams() {
        let _rt = crate::paint::Runtime::start().unwrap();
        let frame = |y| view(y, 258, 10000, 25, false);
        let mut s = Stitch::start(&frame(0));
        assert!(!s.back());
        for y in [54, 113, 160] {
            assert!(s.push(&frame(y)))
        }
        s.pause();
        assert!(!s.push(&frame(210)));
        assert!(s.back());
        assert!(s.paused);
        assert_eq!(s.height(), 371);
        assert_eq!(s.output().unwrap().pixels(), view(0, 371, 10000, 25, false).pixels());
        assert!(s.back());
        assert_eq!(s.frames, 2);
        assert!(!s.push(&frame(160)));
        s.pause();
        assert!(s.push(&frame(141)));
        assert_eq!(s.pixels, view(0, 399, 10000, 25, false).pixels());
        s.stop("停止");
        assert!(s.back());
        assert!(s.stopped);
        assert!(!s.push(&frame(113)));
    }
    #[test]
    fn bounded_steps() {
        let _rt = crate::paint::Runtime::start().unwrap();
        let mut s = Stitch::start(&view(0, 160, 10000, 0, false));
        for n in 1..=16 {
            assert!(s.push(&view(n * 50, 160, 10000, 0, false)))
        }
        assert_eq!(s.seams.len(), 8);
        for _ in 0..8 {
            assert!(s.back())
        }
        assert!(!s.back());
        assert_eq!(s.pixels, view(0, 560, 10000, 0, false).pixels())
    }
    #[test]
    fn keeps_pixels_when_stopped() {
        let _rt = crate::paint::Runtime::start().unwrap();
        let mut s = Stitch::start(&view(0, 320, 10000, 0, false));
        assert!(s.push(&view(80, 320, 10000, 0, false)));
        let prior = s.output().unwrap();
        s.stop("显示参数已变化");
        assert!(!s.push(&view(160, 320, 10000, 0, false)));
        assert!(s.stopped && s.unmatched);
        assert_eq!(s.pixels, prior.pixels());
    }
    #[test]
    fn crop_is_exact_and_rejects_empty_range() {
        let _runtime = crate::paint::Runtime::start().unwrap();
        let source = view(0, 340, 800, 0, false);
        let mut s = Stitch::start(&source);
        assert!(!s.trim(183, 157));
        assert!(!s.trim(usize::MAX, 1));
        assert!(s.trim(12, 30));
        assert!(s.stopped && s.paused && !s.can_back());
        assert_eq!(s.output().unwrap().pixels(), source.crop(rect(0, 12, 352, 298)).unwrap().pixels());
    }
    #[test]
    fn live_preview_tracks_tail_and_undo_without_writing_over_the_source() {
        let _rt = crate::paint::Runtime::start().unwrap();
        let first = view(0, 260, 4096, 0, false);
        let mut s = Stitch::start(&first);
        let slot = rect(0, 0, 120, 390);
        let initial = s.preview(slot).unwrap();
        assert!(s.push(&view(92, 260, 4096, 0, false)));
        let next = s.preview(slot).unwrap();
        assert!(next.h > initial.h);
        let output = s.output().unwrap();
        assert_eq!(output.h, 352);
        assert!(s.back());
        assert_eq!(s.preview(slot).unwrap().pixels(), initial.pixels());
        assert_eq!(s.output().unwrap().pixels(), first.pixels())
    }
    #[test]
    fn directional_export_and_trim_match_original_pixels() {
        let _runtime = crate::paint::Runtime::start().unwrap();
        let full = view(0, 620, 2048, 0, false);
        for dir in 0..4 {
            let map = |img: Canvas| match dir {
                1 => img.rotate(3).unwrap(),
                2 => img.rotate(1).unwrap(),
                3 => img.rotate(0).unwrap(),
                _ => img,
            };
            let mut s = Stitch::start(&map(view(0, 240, 2048, 0, false)));
            s.set_direction(dir).unwrap();
            for offset in [80, 170, 250, 330, 380] {
                let piece = s.orient(map(view(offset, 240, 2048, 0, false))).unwrap();
                assert!(s.push(&piece), "方向 {dir} 位移 {offset}");
            }
            let expect = map(full.crop(full.area()).unwrap());
            let actual = s.output().unwrap();
            assert_eq!((actual.w, actual.h), (expect.w, expect.h));
            assert_eq!(actual.pixels(), expect.pixels());
            assert!(s.set_direction((dir + 1) % 4).is_err());
            let thumb = s.preview(rect(0, 0, 100, 100)).unwrap();
            assert_eq!(thumb.w > thumb.h, dir >= 2);
            assert!(s.trim(11, 20));
            let crop =
                if dir < 2 { rect(0, 11, expect.w, expect.h - 31) } else { rect(11, 0, expect.w - 31, expect.h) };
            assert_eq!(s.output().unwrap().pixels(), expect.crop(crop).unwrap().pixels());
        }
    }
    #[test]
    fn scroll() {
        let _rt = crate::paint::Runtime::start().unwrap();
        let mut img = Canvas::new(256, 720).unwrap();
        for (n, p) in img.data().iter_mut().enumerate() {
            *p = 0xff000000 | ((n as u32).wrapping_mul(7919) & 0xffffff)
        }
        let frame = |y| img.crop(crate::paint::rect(0, y, 256, 240)).unwrap();
        let mut s = Stitch::start(&frame(0));
        assert!(!s.push(&frame(0)));
        for y in [80, 160, 250, 315, 390, 480] {
            assert!(s.push(&frame(y)))
        }
        assert_eq!(s.output().unwrap().pixels(), img.pixels());
        let mut flat = Canvas::new(256, 240).unwrap();
        flat.clear(0xfffefefe);
        assert!(!s.push(&flat));
        assert_eq!(s.height(), 720);
    }
}
