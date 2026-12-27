//! 裁剪只在预览图上拖动，导出时使用原分辨率。解码线程仅返回首帧或松开滑块后的目标画面。
use super::*;
pub(super) const LOADING: usize = 52;
const TRACK: Area = Area { x: 44, y: 438, w: 712, h: 30 };
pub(super) struct View {
    pub size: (i32, i32),
    pub duration: i64,
    pub pixels: Vec<u32>,
    pub w: i32,
    pub h: i32,
}
enum Motion {
    Begin,
    End,
    Rect(i32, i32),
}
pub(super) struct Edit {
    pub path: PathBuf,
    stamp: (u64, std::time::SystemTime),
    pub begin: i64,
    pub end: i64,
    pub area: Option<Area>,
    total: i64,
    size: (i32, i32),
    still: Option<Canvas>,
    job: Option<std::thread::JoinHandle<io::Result<View>>>,
    motion: Option<Motion>,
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
            job: None,
            motion: None,
            wanted: None,
            current: 0,
        };
        edit.seek(0)?;
        Ok(edit)
    }
    /// 防止预览后同路径文件被替换，导致导出错误的画面。
    pub fn check_source(&self) -> io::Result<()> {
        let m = crate::files::ordinary(&self.path)?;
        if (m.len(), m.modified()?) != self.stamp {
            return Err(fail("源文件已变化，请重新打开录像"));
        }
        if self.job.is_some() {
            return Err(fail("请等预览加载完成后再导出"));
        }
        Ok(())
    }
    fn seek(&mut self, at: i64) -> io::Result<()> {
        if self.job.is_some() {
            self.wanted = Some(at);
            return Ok(());
        }
        let path = self.path.clone();
        self.current = at;
        self.job =
            Some(std::thread::Builder::new().name("trim-preview".into()).spawn(move || media::still(&path, at))?);
        Ok(())
    }
    fn refresh(&mut self) -> io::Result<bool> {
        if !self.job.as_ref().is_some_and(|job| job.is_finished()) {
            return Ok(false);
        }
        let next = self.job.take().unwrap().join().map_err(|_| fail("画面解码中断"))??;
        if self.total == 0 {
            self.total = next.duration;
            self.end = self.total;
            self.size = next.size
        }
        if next.duration != self.total || next.size != self.size {
            return Err(fail("录像已变化，请重新打开"));
        }
        if let Some(at) = self.wanted.take() {
            self.seek(at)?;
            return Ok(false);
        }
        let mut pic = Canvas::new(next.w, next.h)?;
        pic.data().copy_from_slice(&next.pixels);
        self.still = Some(pic);
        Ok(true)
    }
    fn stage(&self) -> Area {
        rect(31, 65, 738, 343).fit(self.size.0, self.size.1)
    }
    fn grip(&self, t: i64) -> i32 {
        TRACK.x + (t * TRACK.w as i64 / self.total.max(1)) as i32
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
            let x = stage.x + area.x * stage.w / w;
            let y = stage.y + area.y * stage.h / h;
            let r = rect(x, y, (area.w * stage.w / w).max(1), (area.h * stage.h / h).max(1));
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
            c.outline(r, false, 2., 0xff54e4c4)
        }
        let dims = self.area.unwrap_or(rect(0, 0, w & !1, h & !1));
        c.text(
            &format!("{} × {}  ·  拖动画面裁剪", dims.w, dims.h),
            rect(188, 19, 285, 34),
            14,
            paint::MUTED,
            false,
            false,
        );
        c.text(
            &format!("预览  {:.2} s", self.current as f64 / SECOND as f64),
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
        for x in [a, b] {
            c.rounded(rect(x - 8, 436, 16, 34), 7, paint::BLUE);
            c.rounded(rect(x - 1, 445, 2, 16), 1, WHITE);
        }
        for (i, (title, t)) in
            [("开始", self.begin), ("保留", self.end - self.begin), ("结束", self.end)].into_iter().enumerate()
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
                area.w &= !1;
                area.h &= !1;
                self.area = (area.w >= 32 && area.h >= 32).then_some(area)
            }
            None => {}
        }
    }
}
impl Panel {
    pub(super) fn trim_action(&mut self, key: u8) -> io::Result<bool> {
        let edit = self.trim.as_mut().unwrap();
        match key {
            99 => {
                self.trim = None;
                unsafe {
                    KillTimer(self.hwnd, LOADING);
                }
                self.down = None;
                self.info.clear()
            }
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
                edit.begin = 0;
                edit.end = edit.total;
                edit.seek(0)?;
                unsafe {
                    SetTimer(self.hwnd, LOADING, 45, None);
                }
            }
            43 if edit.total > 0 => {
                self.save_cut()?;
                return Ok(false);
            }
            _ => {}
        }
        self.draw(None)?;
        Ok(false)
    }
    pub(super) fn draw_trim(&mut self, c: &mut Canvas) {
        let edit = self.trim.as_ref().unwrap();
        let ready = edit.total > 0;
        let loading = edit.job.is_some();
        edit.render(c);
        let hint = if loading {
            "正在载入所选时刻的画面…"
        } else if self.info.is_empty() {
            "拖动下方两端调整时段，松手更新预览。导出为新文件。"
        } else {
            &self.info
        };
        c.text(
            hint,
            rect(30, 501, 740, 30),
            13,
            if self.info.is_empty() { paint::MUTED } else { paint::RED },
            false,
            true,
        );
        self.button(c, rect(742, 18, 35, 34), 99, "×", false);
        self.button(c, rect(30, 543, 86, 39), 99, "返回", false);
        if ready {
            for (i, label) in ["准确时间", "画面范围", "重置", "导出副本"].into_iter().enumerate() {
                self.button(c, rect(227 + i as i32 * 139, 543, 128, 39), 40 + i as u8, label, i == 3)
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
        match msg.message {
            WM_LBUTTONDOWN => {
                edit.motion = if TRACK.inset(-10).hit(x, y) {
                    if (x - edit.grip(edit.begin)).abs() < (x - edit.grip(edit.end)).abs() {
                        Some(Motion::Begin)
                    } else {
                        Some(Motion::End)
                    }
                } else if edit.stage().hit(x, y) {
                    Some(Motion::Rect(x, y))
                } else {
                    None
                };
                if edit.motion.is_none() {
                    return Ok(false);
                }
                self.info.clear();
                unsafe {
                    SetCapture(self.hwnd);
                }
            }
            WM_MOUSEMOVE | WM_LBUTTONUP if edit.motion.is_some() => {}
            CANCEL_DRAG => {
                edit.motion = None;
                return Ok(false);
            }
            _ => return Ok(false),
        }
        edit.move_to(x, y);
        if msg.message == WM_LBUTTONUP {
            let action = edit.motion.take();
            release_mouse();
            if matches!(action, Some(Motion::Begin | Motion::End)) {
                let at = if matches!(action, Some(Motion::Begin)) {
                    edit.begin
                } else {
                    edit.end.saturating_sub(SECOND / 20).max(edit.begin)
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
        p.trim = Some(edit);
        p.draw(Some(&root.join(format!("裁剪预览-{ext}.png"))))?;
        p.trim = None;
    }
    Ok(())
}
