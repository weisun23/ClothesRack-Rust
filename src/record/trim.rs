//! 裁剪只在预览图上拖动，导出时使用原分辨率。解码线程仅返回首帧或松开滑块后的目标画面。
use super::*;
pub(super) const LOADING: usize = 52;
const TRACK: Area = Area { x: 44, y: 438, w: 712, h: 30 };
pub(crate) struct View {
    pub at: i64,
    pub size: (i32, i32),
    pub duration: i64,
    pub pixels: Vec<u32>,
    pub w: i32,
    pub h: i32,
}
/// 每个区间都在原片时间轴上，按顺序输出，裁剪和遮挡同步作用于所有保留段。
#[derive(Clone, Default, PartialEq)]
pub(super) struct Plan {
    pub ranges: Vec<(i64, i64)>,
    pub crop: Option<Area>,
    pub masks: Vec<Area>,
}

impl Plan {
    /// 将每一帧或音频缓冲与保留区间求交，位置以导出时间轴为准，避免移除区间留下静音空洞。
    pub fn pieces(&self, at: i64, duration: i64) -> impl Iterator<Item = (i64, i64, i64)> + '_ {
        let mut offset = 0;
        self.ranges.iter().filter_map(move |&(start, end)| {
            let a = at.max(start);
            let b = at.saturating_add(duration).min(end);
            let time = offset + (a - start);
            offset += end - start;
            (a < b).then_some((a, b, time))
        })
    }
    pub fn cover(&self, image: &mut Canvas, crop: Area) {
        for m in &self.masks {
            let left = (m.x - crop.x).max(0);
            let right = (m.x + m.w - crop.x).min(image.w);
            let top = (m.y - crop.y).max(0);
            let bottom = (m.y + m.h - crop.y).min(image.h);
            let w = image.w as usize;
            if left < right && top < bottom {
                // 逐像素全不透明，遮挡边缘不参与抗锯齿混色。
                for y in top..bottom {
                    let x = y as usize * w;
                    image.data()[x + left as usize..x + right as usize].fill(0xff000000)
                }
            }
        }
    }
}

fn intervals(
    mut kept: Vec<(i64, i64)>,
    (start, end): (i64, i64),
    total: i64,
    remove: bool,
) -> io::Result<Vec<(i64, i64)>> {
    if start < 0 || end <= start || end > total {
        return Err(fail("时段超出录像范围"));
    }
    let mut next: Vec<(i64, i64)> = Vec::new();
    if remove {
        if kept.is_empty() {
            kept.push((0, total))
        }
        for (a, b) in kept {
            if a < start {
                next.push((a, b.min(start)))
            }
            if b > end {
                next.push((a.max(end), b))
            }
        }
    } else {
        kept.push((start, end));
        kept.sort_unstable();
        for (a, b) in kept {
            if let Some(last) = next.last_mut().filter(|r| r.1 >= a) {
                last.1 = last.1.max(b)
            } else {
                next.push((a, b))
            }
        }
    }
    if next.is_empty() {
        return Err(fail("至少要保留一个时段，请缩小删除范围"));
    }
    if next.len() > 32 {
        return Err(fail("最多保留 32 段，请先合并或删减"));
    }
    Ok(next)
}
#[derive(Clone, PartialEq)]
struct Cut {
    begin: i64,
    end: i64,
    area: Option<Area>,
    ranges: Vec<(i64, i64)>,
    masks: Vec<Area>,
}

#[derive(Clone, Copy)]
enum Motion {
    Begin,
    End,
    Preview(i64),
    Rect(i32, i32),
    Adjust(i32, i32, (i32, i32)),
}
pub(super) struct Edit {
    pub path: PathBuf,
    stamp: (u64, std::time::SystemTime),
    pub begin: i64,
    pub end: i64,
    pub area: Option<Area>,
    ranges: Vec<(i64, i64)>,
    masks: Vec<Area>,
    masking: bool,
    drawing_mask: Option<Area>,
    total: i64,
    size: (i32, i32),
    still: Option<Canvas>,
    job: Option<std::thread::JoinHandle<io::Result<View>>>,
    motion: Option<Motion>,
    before: Option<Cut>,
    history: Vec<Cut>,
    wanted: Option<i64>,
    current: i64,
}
impl Drop for Edit {
    fn drop(&mut self) {
        if let Some(job) = self.job.take() {
            let _ = job.join();
        }
    }
}
/// 文件选择框和转码都可能等待很久，提交新文件前重新核对原片。
pub(super) fn check_stamp(path: &Path, stamp: (u64, std::time::SystemTime)) -> io::Result<()> {
    let m = crate::files::ordinary(path)?;
    if (m.len(), m.modified()?) != stamp {
        return Err(fail("源文件已变化，请重新打开录像"));
    }
    Ok(())
}
impl Edit {
    pub fn open(path: PathBuf) -> io::Result<Self> {
        let meta = crate::files::ordinary(&path)?;
        let mut edit = Self {
            stamp: (meta.len(), meta.modified()?),
            path,
            begin: 0,
            end: 0,
            total: 0,
            size: (0, 0),
            still: None,
            area: None,
            ranges: vec![],
            masks: vec![],
            masking: false,
            drawing_mask: None,
            job: None,
            motion: None,
            before: None,
            history: Vec::new(),
            wanted: None,
            current: 0,
        };
        edit.seek(0)?;
        Ok(edit)
    }
    /// 防止预览后同路径文件被替换，导致导出错误的画面。
    pub fn check_source(&self) -> io::Result<(u64, std::time::SystemTime)> {
        check_stamp(&self.path, self.stamp)?;
        if self.job.is_some() {
            return Err(fail("请等预览加载完成后再导出"));
        }
        Ok(self.stamp)
    }
    fn seek(&mut self, at: i64) -> io::Result<()> {
        if self.job.is_some() {
            self.wanted = Some(at);
            return Ok(());
        }
        let path = self.path.clone();
        self.job =
            Some(std::thread::Builder::new().name("trim-preview".into()).spawn(move || media::still(&path, at))?);
        self.wanted = Some(at);
        Ok(())
    }
    fn refresh(&mut self) -> io::Result<bool> {
        if !self.job.as_ref().is_some_and(|job| job.is_finished()) {
            return Ok(false);
        }
        // 快速连按时只解码最后一次定位，失败则保留当前可见帧和对应的封面时间。
        let wanted = self.wanted.take();
        let next = self.job.take().unwrap().join().map_err(|_| fail("画面解码中断"))??;
        if self.total == 0 {
            self.total = next.duration;
            self.end = self.total;
            self.size = next.size
        }
        if next.duration != self.total || next.size != self.size {
            return Err(fail("录像已变化，请重新打开"));
        }
        if let Some(at) = wanted.filter(|&at| at != next.at) {
            self.seek(at)?;
            return Ok(false);
        }
        let mut pic = Canvas::new(next.w, next.h)?;
        pic.data().copy_from_slice(&next.pixels);
        self.current = next.at;
        self.still = Some(pic);
        Ok(true)
    }
    pub fn plan(&self) -> io::Result<Plan> {
        let ranges = if self.ranges.is_empty() { vec![(self.begin, self.end)] } else { self.ranges.clone() };
        if ranges.is_empty() || ranges.iter().any(|&(a, b)| a >= b || b > self.total || a < 0) {
            return Err(fail("请选择有效片段"));
        }
        Ok(Plan { ranges, crop: self.area, masks: self.masks.clone() })
    }
    fn cut(&self) -> Cut {
        Cut {
            begin: self.begin,
            end: self.end,
            area: self.area,
            ranges: self.ranges.clone(),
            masks: self.masks.clone(),
        }
    }
    fn restore(&mut self, cut: Cut) {
        self.begin = cut.begin;
        self.end = cut.end;
        self.area = cut.area;
        self.ranges = cut.ranges;
        self.masks = cut.masks;
        self.drawing_mask = None;
    }
    /// 只在松手时记录一次，回拖和丢失鼠标捕获时仍可恢复原范围。
    fn remember(&mut self, old: Cut) {
        if old != self.cut() {
            if self.history.len() == 40 {
                self.history.remove(0);
            }
            self.history.push(old)
        }
    }
    fn projected(&self, area: Area) -> Area {
        let s = self.stage();
        let (w, h) = self.size;
        rect(s.x + area.x * s.w / w, s.y + area.y * s.h / h, (area.w * s.w / w).max(1), (area.h * s.h / h).max(1))
    }
    fn stage(&self) -> Area {
        rect(31, 65, 738, 343).fit(self.size.0, self.size.1)
    }
    fn grip(&self, t: i64) -> i32 {
        TRACK.x + (t * TRACK.w as i64 / self.total.max(1)) as i32
    }
    fn position(&self) -> i64 {
        match self.motion {
            Some(Motion::Preview(at)) => at,
            _ => self.wanted.unwrap_or(self.current),
        }
    }
    fn render(&self, c: &mut Canvas) {
        c.text("裁剪录像", rect(33, 15, 180, 42), 21, INK, true, false);
        c.rounded(rect(25, 60, 750, 353), 12, 0xff192a3e);
        let Some(pic) = &self.still else {
            c.text(
                if self.job.is_some() { "正在读取画面…" } else { "无法预览此文件" },
                rect(38, 106, 720, 243),
                16,
                WHITE,
                true,
                true,
            );
            return;
        };
        let stage = self.stage();
        c.blit(pic, stage);
        let (w, h) = self.size;
        if let Some(area) = self.area {
            let r = self.projected(area);
            let (x, y) = (r.x, r.y);
            for b in [
                rect(stage.x, stage.y, stage.w, y - stage.y),
                rect(stage.x, y, x - stage.x, r.h),
                rect(x + r.w, y, stage.x + stage.w - x - r.w, r.h),
                rect(stage.x, y + r.h, stage.w, stage.y + stage.h - y - r.h),
            ] {
                if b.w > 0 && b.h > 0 {
                    c.fill(b, 0x98122030)
                }
            }
            c.outline(r, false, 2., 0xff54e4c4);
            for u in [x, x + r.w / 2, x + r.w] {
                for v in [y, y + r.h / 2, y + r.h] {
                    if u != x + r.w / 2 || v != y + r.h / 2 {
                        c.rounded(rect(u - 4, v - 4, 8, 8), 3, WHITE)
                    }
                }
            }
        }
        for &area in self.masks.iter().chain(self.drawing_mask.iter()) {
            let m = self.projected(area);
            c.fill(m, 0xff000000);
            c.outline(m, false, 1., 0xffe98c54)
        }
        let dims = self.area.unwrap_or(rect(0, 0, w & !1, h & !1));
        c.text(
            &format!(
                "{} × {}  ·  {}",
                dims.w,
                dims.h,
                crate::lang::label(if self.area.is_some() { "拖动边框缩放" } else { "框选裁剪画面" })
            ),
            rect(188, 19, 285, 34),
            14,
            paint::MUTED,
            false,
            false,
        );
        c.text(
            &format!("预览  {:.2} s", self.position() as f64 / SECOND as f64),
            rect(503, 19, 231, 34),
            14,
            paint::BLUE,
            true,
            true,
        );
        let a = self.grip(self.begin);
        let b = self.grip(self.end);
        c.rounded(rect(TRACK.x, 450, TRACK.w, 6), 3, paint::HAIR);
        c.rounded(rect(a, 449, (b - a).max(1), 8), 4, paint::BLUE);
        for &(start, end) in &self.ranges {
            let x = self.grip(start);
            c.rounded(rect(x, 418, (self.grip(end) - x).max(2), 8), 3, 0xff0b967b);
        }
        for x in [a, b] {
            c.rounded(rect(x - 8, 436, 16, 34), 7, paint::BLUE);
            c.rounded(rect(x - 1, 445, 2, 16), 1, WHITE);
        }
        let marker = self.grip(self.position());
        c.rounded(rect(marker - 2, 435, 4, 36), 2, 0xffff9d37);
        c.rounded(rect(marker - 5, 430, 10, 9), 4, 0xffff9d37);
        for (i, (title, t)) in [
            ("开始", self.begin),
            (if self.ranges.is_empty() { "保留" } else { "蓝色选区" }, self.end - self.begin),
            ("结束", self.end),
        ]
        .into_iter()
        .enumerate()
        {
            c.text(
                &format!("{title}  {:.3} s", t as f64 / SECOND as f64),
                rect(18 + i as i32 * 270, 473, 222, 29),
                14,
                if i == 1 { paint::BLUE } else { INK },
                i == 1,
                true,
            )
        }
    }
    fn move_to(&mut self, x: i32, y: i32) {
        let t = i64::from((x - TRACK.x).clamp(0, TRACK.w)) * self.total / i64::from(TRACK.w);
        let gap = (SECOND / 50).min(self.end - self.begin).max(1);
        match self.motion {
            Some(Motion::Preview(_)) => self.motion = Some(Motion::Preview(t.min(self.total - 1))),
            Some(Motion::Begin) => self.begin = t.min(self.end - gap),
            Some(Motion::End) => self.end = t.max(self.begin + gap),
            Some(Motion::Rect(px, py)) => {
                let stage = self.stage();
                let point = |x: i32, y: i32| {
                    (
                        (x - stage.x).clamp(0, stage.w) * self.size.0 / stage.w,
                        (y - stage.y).clamp(0, stage.h) * self.size.1 / stage.h,
                    )
                };
                let mut area = Area::between(point(px, py), point(x, y));
                if self.masking {
                    self.drawing_mask = (area.w >= 2 && area.h >= 2).then_some(area);
                    return;
                }
                area.w &= !1;
                area.h &= !1;
                self.area = if (x - px).abs() >= 3 && (y - py).abs() >= 3 && area.w >= 32 && area.h >= 32 {
                    Some(area)
                } else {
                    self.before.as_ref().and_then(|c| c.area)
                }
            }
            Some(Motion::Adjust(px, py, side)) => {
                let Some(old) = self.before.as_ref().and_then(|c| c.area) else { return };
                let stage = self.stage();
                let (w, h) = self.size;
                let (dx, dy) = ((x - px) * w / stage.w, (y - py) * h / stage.h);
                self.area = Some(if side == (0, 0) {
                    rect((old.x + dx).clamp(0, w - old.w), (old.y + dy).clamp(0, h - old.h), old.w, old.h)
                } else {
                    let mut a = Editor::resized(old, rect(0, 0, w, h), side, dx, dy);
                    a.w = (a.w & !1).max(32);
                    a.h = (a.h & !1).max(32);
                    if side.0 < 0 {
                        a.x = old.x + old.w - a.w
                    }
                    if side.1 < 0 {
                        a.y = old.y + old.h - a.h
                    }
                    a
                });
            }
            None => {}
        }
    }
}
impl Panel {
    pub(super) fn trim_action(&mut self, key: u8) -> io::Result<bool> {
        let edit = self.trim.as_mut().unwrap();
        let old = edit.cut();
        if key == 99 {
            self.trim = None;
            unsafe {
                KillTimer(self.hwnd, LOADING);
            }
            self.down = None;
            self.info.clear();
            self.draw(None)?;
            return Ok(false);
        }
        match key {
            40 if edit.total > 0 => {
                let initial =
                    format!("{:.3} {:.3}", edit.begin as f64 / SECOND as f64, edit.end as f64 / SECOND as f64);
                let Some(time) = input("起止秒数 · 空格分隔，留空结束时间则裁剪至末尾", &initial, false)
                else {
                    return Ok(false);
                };
                let (a, b) = time_range(&time)?;
                if a >= edit.total {
                    return Err(fail("起始时间不能超过视频长度"));
                }
                edit.begin = a;
                edit.end = b.min(edit.total);
                edit.seek(a)?;
                unsafe {
                    SetTimer(self.hwnd, LOADING, 45, None);
                }
            }
            41 if edit.total > 0 => {
                let current = edit.area.map_or(String::new(), |r| format!("{} {} {} {}", r.x, r.y, r.w, r.h));
                let Some(area) = input("左 上 宽 高（像素）· 留空保留全图", &current, false) else {
                    return Ok(false);
                };
                let chosen = crop_area(&area)?;
                media::verify_crop(edit.size.0, edit.size.1, chosen)?;
                edit.area = chosen
            }
            42 => {
                edit.area = None;
                edit.masks.clear();
                edit.ranges.clear();
                edit.masking = false;
                edit.begin = 0;
                edit.end = edit.total;
                edit.seek(0)?;
                unsafe {
                    SetTimer(self.hwnd, LOADING, 45, None);
                }
            }
            44 => {
                if let Some(previous) = edit.history.pop() {
                    let seek = edit.begin != previous.begin || edit.end != previous.end;
                    edit.restore(previous);
                    if seek {
                        edit.seek(edit.begin)?;
                        unsafe {
                            SetTimer(self.hwnd, LOADING, 45, None);
                        }
                    }
                    self.info.clear();
                }
            }
            45 | 46 if edit.total > 0 => {
                edit.ranges = intervals(edit.ranges.clone(), (edit.begin, edit.end), edit.total, key == 46)?;
                edit.masking = false;
            }
            47 if edit.total > 0 => {
                edit.masking = !edit.masking;
                self.info.clear();
            }
            48 if edit.total > 0 => {
                edit.check_source()?;
                let Some(path) = choose(true, "png") else { return Ok(false) };
                let stamp = edit.check_source()?;
                let target = Path::new(&path);
                let src = edit.path.clone();
                let plan = edit.plan()?;
                let at = edit.current;
                let out = OutputFile::new(target, "png")?;
                let state = Arc::new(Progress::default());
                let progress = state.clone();
                if unsafe { SetTimer(self.hwnd, HEARTBEAT, 160, None) } == 0 {
                    return Err(fail("无法启动封面进度显示"));
                }
                let worker = std::thread::Builder::new()
                    .name("record-cover".into())
                    .spawn(move || {
                        media::save_cover(&src, &out.temp, at, &plan)?;
                        if progress.control.load(Ordering::Acquire) == ABORT {
                            return Ok(None);
                        }
                        check_stamp(&src, stamp)?;
                        Ok(Some(Complete { path: out.commit()?, status: "封面已保存" }))
                    })
                    .inspect_err(|_| unsafe {
                        KillTimer(self.hwnd, HEARTBEAT);
                    })?;
                self.task = Some(Task { worker: Some(worker), state, cutting: true });
                self.saving_cover = true;
                self.started = Instant::now();
                self.draw(None)?;
                return Ok(false);
            }
            49 if !edit.ranges.is_empty() => {
                let mut labels = edit
                    .ranges
                    .iter()
                    .enumerate()
                    .map(|(i, (a, b))| {
                        format!(
                            "第 {} 段    {:.3} — {:.3} 秒",
                            i + 1,
                            *a as f64 / SECOND as f64,
                            *b as f64 / SECOND as f64
                        )
                    })
                    .collect::<Vec<_>>();
                labels.push("清除片段清单，恢复单段模式".into());
                let items =
                    labels.iter().enumerate().map(|(i, t)| (i as u32 + 1, t.as_str(), false)).collect::<Vec<_>>();
                let n = popup(self.hwnd, &items) as usize;
                if n == 0 {
                    return Ok(false);
                }
                if n == labels.len() {
                    edit.ranges.clear()
                } else {
                    (edit.begin, edit.end) = edit.ranges[n - 1];
                    edit.seek(edit.begin)?;
                    unsafe {
                        SetTimer(self.hwnd, LOADING, 45, None);
                    }
                }
            }
            43 if edit.total > 0 => {
                self.save_cut()?;
                return Ok(false);
            }
            _ => {}
        }
        if matches!(key, 40..=42 | 45 | 46 | 49) {
            edit.remember(old);
            self.info.clear()
        }
        self.draw(None)?;
        Ok(false)
    }
    pub(super) fn draw_trim(&mut self, c: &mut Canvas) {
        let edit = self.trim.as_ref().unwrap();
        let ready = edit.total > 0;
        let loading = edit.job.is_some();
        let undo = !edit.history.is_empty();
        edit.render(c);
        let masking = edit.masking;
        let clips = edit.ranges.len();
        let total = edit.ranges.iter().map(|&(a, b)| b - a).sum::<i64>();
        let count = edit.masks.len();
        let seconds = total as f64 / SECOND as f64;
        let summary = if crate::lang::english() {
            format!(
                "Export {clips} green ranges · {seconds:.2} s · Trim with blue handles. Click the timeline to preview."
            )
        } else {
            format!("导出绿色 {clips} 段，共 {seconds:.2} 秒 · 蓝色手柄剪辑，点击时间轴或按 ← → 选封面")
        };
        let hint = if loading {
            "正在载入所选时刻的画面…"
        } else if !self.info.is_empty() {
            &self.info
        } else if masking {
            "在画面上拖框添加全程黑色遮挡，仅覆盖图像。Esc 返回裁剪，Ctrl+Z 撤销。"
        } else if clips > 0 {
            &summary
        } else {
            "拖蓝色手柄剪辑，点击时间轴预览封面，← → 微调 0.1 秒。框内移动，边框缩放。"
        };
        c.text(
            hint,
            rect(27, 499, 746, 29),
            13,
            if self.info.is_empty() {
                paint::MUTED
            } else if self.info.starts_with("封面已保存") {
                paint::BLUE
            } else {
                paint::RED
            },
            false,
            true,
        );
        self.button(c, rect(742, 18, 35, 34), 99, "×", false);
        self.button(c, rect(30, 584, 86, 37), 99, "返回", false);
        if ready {
            let mask = if masking { format!("退出遮挡 ({count})") } else { format!("遮挡 ({count})") };
            let stages = format!("片段清单 ({clips})");
            for (i, (id, label)) in
                [(45, "保留此段"), (46, "删除此段"), (49, stages.as_str()), (47, mask.as_str()), (48, "另存封面")]
                    .into_iter()
                    .enumerate()
            {
                if id != 49 || clips > 0 {
                    self.button(c, rect(30 + i as i32 * 150, 535, 140, 35), id, label, id == 47 && masking)
                } else {
                    c.text("单段模式", rect(330, 535, 140, 35), 13, paint::MUTED, false, true);
                }
            }
            if undo {
                self.button(c, rect(125, 584, 91, 37), 44, "撤销", false)
            }
            for (i, label) in ["准确时间", "画面范围", "重置", "导出副本"].into_iter().enumerate() {
                self.button(c, rect(227 + i as i32 * 139, 584, 128, 37), 40 + i as u8, label, i == 3)
            }
        }
    }
    pub(super) fn trim_event(&mut self, msg: &MSG, x: i32, y: i32) -> io::Result<bool> {
        let Some(edit) = self.trim.as_mut() else { return Ok(false) };
        if self.task.is_some() {
            return Ok(false);
        }
        if msg.message == WM_TIMER && msg.wParam == LOADING {
            let refreshed = edit.refresh();
            if edit.job.is_none() {
                unsafe {
                    KillTimer(self.hwnd, LOADING);
                }
            }
            match refreshed {
                Ok(false) => return Ok(true),
                Err(err) => self.info = err.to_string(),
                _ => {}
            }
            self.draw(None)?;
            return Ok(true);
        }
        if edit.total == 0 {
            return Ok(false);
        }
        if msg.message == WM_KEYDOWN && msg.wParam == 27 && edit.masking && edit.motion.is_none() {
            edit.masking = false;
            self.draw(None)?;
            return Ok(true);
        }
        if msg.message == WM_KEYDOWN && msg.wParam == 90 && pressed(17) && edit.motion.is_none() {
            self.trim_action(44)?;
            return Ok(true);
        }
        if msg.message == WM_KEYDOWN && matches!(msg.wParam, 37 | 39) && edit.motion.is_none() {
            let step = if pressed(16) { SECOND } else { SECOND / 10 };
            let at = edit.position() + if msg.wParam == 37 { -step } else { step };
            edit.seek(at.clamp(0, edit.total - 1))?;
            self.info.clear();
            unsafe {
                SetTimer(self.hwnd, LOADING, 45, None);
            }
            self.draw(None)?;
            return Ok(true);
        }
        match msg.message {
            WM_LBUTTONDOWN if edit.motion.is_none() => {
                edit.motion = if TRACK.inset(-10).hit(x, y) || rect(TRACK.x, 415, TRACK.w, 15).hit(x, y) {
                    let left = x - edit.grip(edit.begin);
                    let right = x - edit.grip(edit.end);
                    if y < 432 || left.abs().min(right.abs()) > 12 {
                        Some(Motion::Preview(edit.current))
                    } else if left.abs() < right.abs() || left.abs() == right.abs() && left <= 0 {
                        Some(Motion::Begin)
                    } else {
                        Some(Motion::End)
                    }
                } else if edit.stage().hit(x, y) {
                    let hit = edit.area.filter(|_| !edit.masking).and_then(|a| {
                        let view = edit.projected(a);
                        Editor::edge(view, (x, y)).or_else(|| view.hit(x, y).then_some((0, 0)))
                    });
                    Some(hit.map_or(Motion::Rect(x, y), |side| Motion::Adjust(x, y, side)))
                } else {
                    None
                };
                if edit.motion.is_none() {
                    return Ok(false);
                }
                edit.before = Some(edit.cut());
                self.info.clear();
                unsafe {
                    SetCapture(self.hwnd);
                }
            }
            WM_MOUSEMOVE | WM_LBUTTONUP if edit.motion.is_some() => {}
            CANCEL_DRAG | WM_KEYDOWN if edit.motion.is_some() && (msg.message == CANCEL_DRAG || msg.wParam == 27) => {
                edit.motion = None;
                if let Some(cut) = edit.before.take() {
                    edit.restore(cut)
                }
                if unsafe { GetCapture() } == self.hwnd {
                    release_mouse()
                }
                self.draw(None)?;
                return Ok(true);
            }
            _ => return Ok(false),
        }
        edit.move_to(x, y);
        if msg.message == WM_LBUTTONUP {
            let action = edit.motion.take();
            if let Some(mask) = edit.drawing_mask.take() {
                if edit.masks.len() < 32 {
                    edit.masks.push(mask)
                } else {
                    self.info = "至多添加 32 个遮挡区域".into()
                }
            }
            if let Some(old) = edit.before.take() {
                edit.remember(old)
            }
            release_mouse();
            if matches!(action, Some(Motion::Begin | Motion::End | Motion::Preview(_))) {
                let at = match action {
                    Some(Motion::Preview(at)) => at,
                    Some(Motion::Begin) => edit.begin,
                    _ => edit.end.saturating_sub(SECOND / 20).max(edit.begin),
                };
                edit.seek(at)?;
                unsafe {
                    SetTimer(self.hwnd, LOADING, 45, None);
                }
            }
        }
        self.draw(None)?;
        Ok(true)
    }
}

#[cfg(windows)]
pub(super) fn verify(root: &Path, p: &mut Panel) -> io::Result<()> {
    use crate::verify::assert_ok;
    for ext in ["mp4", "gif"] {
        let input = root.join(format!("合成画面.{ext}"));
        let mut edit = Edit::open(input)?;
        let wait = |edit: &mut Edit| -> io::Result<()> {
            let start = Instant::now();
            while edit.job.is_some() && start.elapsed() < Duration::from_secs(8) {
                edit.refresh()?;
                std::thread::sleep(Duration::from_millis(4))
            }
            assert_ok(edit.still.is_some() && edit.job.is_none(), "裁剪预览没有就绪")
        };
        wait(&mut edit)?;
        assert_ok(edit.total > SECOND && edit.size == (320, 192), "视频时长或尺寸错误")?;
        edit.motion = Some(Motion::Begin);
        edit.move_to(207, 445);
        edit.motion = Some(Motion::End);
        edit.move_to(627, 445);
        let r = edit.stage();
        edit.motion = Some(Motion::Rect(r.x + 31, r.y + 26));
        edit.move_to(r.x + r.w - 50, r.y + r.h - 32);
        edit.motion = None;
        edit.seek(edit.begin)?;
        wait(&mut edit)?;
        assert_ok(edit.begin > 0 && edit.end < edit.total && edit.area.is_some(), "裁剪滑块或选区不正确")?;
        let crop = edit.area;
        p.trim = Some(edit);
        let pointer = |panel: &mut Panel, message, x, y| -> io::Result<()> {
            let event = MSG { hwnd: panel.hwnd, message, wParam: 27, ..unsafe { zeroed() } };
            panel.trim_event(&event, r.x + x, r.y + y)?;
            Ok(())
        };
        for (msg, x, y) in [(WM_LBUTTONDOWN, 2, 2), (WM_LBUTTONUP, 3, 4)] {
            pointer(p, msg, x, y)?;
        }
        assert_ok(p.trim.as_ref().unwrap().area == crop, "误点预览丢失了已有裁剪范围")?;
        for (msg, x, y) in
            [(WM_LBUTTONDOWN, 2, 2), (WM_MOUSEMOVE, 108, 105), (WM_MOUSEMOVE, 3, 3), (WM_LBUTTONUP, 3, 3)]
        {
            pointer(p, msg, x, y)?;
        }
        assert_ok(p.trim.as_ref().unwrap().area == crop, "回拖应保留上次选区")?;
        for stop in [WM_KEYDOWN, CANCEL_DRAG] {
            pointer(p, WM_LBUTTONDOWN, 100, 122)?;
            pointer(p, WM_MOUSEMOVE, 168, 194)?;
            pointer(p, stop, 168, 194)?;
            assert_ok(p.trim.as_ref().unwrap().area == crop, "取消拖动未还原选区")?;
        }
        for msg in [WM_LBUTTONDOWN, WM_LBUTTONUP] {
            pointer(p, msg, if msg == WM_LBUTTONDOWN { 110 } else { 124 }, 132)?;
        }
        let moved = p.trim.as_ref().unwrap().area.unwrap_or_default();
        let original = crop.unwrap();
        assert_ok(moved.w == original.w && moved.h == original.h && moved.x > original.x, "裁剪框移动改变尺寸")?;
        p.trim_action(44)?;
        assert_ok(p.trim.as_ref().unwrap().area == crop, "撤销未恢复选区")?;
        let right = (original.x + original.w) * r.w / 320;
        for msg in [WM_LBUTTONDOWN, WM_LBUTTONUP] {
            pointer(p, msg, if msg == WM_LBUTTONDOWN { right } else { right - 60 }, 125)?;
        }
        let shrunk = p.trim.as_ref().unwrap().area.unwrap_or_default();
        assert_ok(shrunk.w < original.w && shrunk.x == original.x && shrunk.h == original.h, "边缘缩放错误")?;
        p.trim_action(44)?;
        p.draw(Some(&root.join(format!("裁剪预览-{ext}.png"))))?;
        p.trim_action(46)?;
        assert_ok(p.trim.as_ref().unwrap().plan()?.ranges.len() == 2, "删除中段没有留下前后两段")?;
        p.trim_action(47)?;
        pointer(p, WM_LBUTTONDOWN, 84, 65)?;
        pointer(p, WM_LBUTTONUP, 244, 143)?;
        let plan = p.trim.as_ref().unwrap().plan()?;
        // 定位封面不可移动裁剪点、改变片段或占用一次撤销。
        let cut = p.trim.as_ref().unwrap().cut();
        let count = p.trim.as_ref().unwrap().history.len();
        let px = TRACK.x + TRACK.w / 2 - r.x;
        for msg in [WM_LBUTTONDOWN, WM_LBUTTONUP] {
            pointer(p, msg, px, 451 - r.y)?;
        }
        let edit = p.trim.as_mut().unwrap();
        wait(edit)?;
        assert_ok(
            edit.current == edit.total / 2 && edit.cut() == cut && edit.history.len() == count,
            "预览定位改变了剪辑时段",
        )?;
        let event = MSG { hwnd: p.hwnd, message: WM_KEYDOWN, wParam: 39, ..unsafe { zeroed() } };
        p.trim_event(&event, 0, 0)?;
        let edit = p.trim.as_mut().unwrap();
        wait(edit)?;
        assert_ok(edit.current == edit.total / 2 + SECOND / 10 && edit.cut() == cut, "方向键没有独立微调封面")?;
        assert_ok(plan.masks.len() == 1 && plan.crop == crop && plan.ranges.len() == 2, "遮挡错误修改了原裁剪范围")?;
        p.draw(Some(&root.join(format!("多段编辑-{ext}.png"))))?;
        p.trim_action(44)?;
        assert_ok(p.trim.as_ref().unwrap().plan()?.masks.is_empty(), "撤销遮挡失败")?;
        p.trim_action(44)?;
        p.trim_action(45)?;
        p.trim_action(45)?;
        let plan = p.trim.as_ref().unwrap().plan()?;
        assert_ok(plan.ranges.len() == 1 && plan.ranges[0].0 > 0, "重复片段没有合并")?;
        p.trim = None;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edited_timeline_cuts_audio_and_video_on_same_clock() {
        let mut ranges = intervals(vec![], (15, 30), 70, true).unwrap();
        assert_eq!(ranges, [(0, 15), (30, 70)]);
        ranges = intervals(ranges, (50, 60), 70, true).unwrap();
        let plan = Plan { ranges, ..Default::default() };
        assert_eq!(plan.pieces(8, 56).collect::<Vec<_>>(), [(8, 15, 8), (30, 50, 15), (60, 64, 35)]);
        assert_eq!(plan.pieces(15, 15).count(), 0);
        assert_eq!(intervals(plan.ranges, (15, 60), 70, false).unwrap(), [(0, 70)]);
        assert!(intervals(vec![], (0, 70), 70, true).is_err());
    }
    #[test]
    fn cover_uses_original_coordinates_without_blending() {
        let _rt = paint::Runtime::start().unwrap();
        let mut pic = Canvas::new(60, 32).unwrap();
        pic.clear(WHITE);
        let plan =
            Plan { masks: vec![rect(2, 2, 28, 10), rect(79, 39, 20, 50), rect(0, 80, 12, 10)], ..Default::default() };
        plan.cover(&mut pic, rect(20, 8, 60, 32));
        assert_eq!(pic.pixels().iter().filter(|&&p| p == 0xff000000).count(), 41);
        assert_eq!(pic.pixels()[3 * 60 + 9], 0xff000000);
        assert_eq!(pic.pixels()[3 * 60 + 10], WHITE);
    }
}
