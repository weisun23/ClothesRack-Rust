//! 演示使用临时置顶图层，不保存桌面或笔迹。退出时统一释放鼠标与临时热键。
use super::*;
const DRAW: u32 = 124;
const LIGHT: u32 = 123;
const ZOOM: u32 = 125;

type Stroke = (u32, i32, Vec<(i32, i32)>);
pub(super) struct Overlay {
    h: HWND,
    screen: Area,
    mode: u32,
    k: f32,
    size: i32,
    color: u32,
    width: i32,
    scale: i32,
    lines: Vec<Stroke>,
    drawing: bool,
    last: (i32, i32),
    bar: Vec<(Area, u32)>,
}
impl Drop for Overlay {
    fn drop(&mut self) {
        unsafe {
            if GetCapture() == self.h {
                ReleaseCapture();
            }
            KillTimer(self.h, 1);
            DestroyWindow(self.h);
        }
    }
}

impl Overlay {
    fn new(mode: u32) -> io::Result<Self> {
        let (screen, k) = monitor(false);
        let h = window("晾衣架 · 演示辅助", 0)?;
        if mode == ZOOM && unsafe { SetWindowDisplayAffinity(h, WDA_EXCLUDEFROMCAPTURE) } == 0 {
            unsafe {
                DestroyWindow(h);
            }
            return Err(io::Error::other("当前桌面不支持排除放大镜自身，请使用 Windows 放大镜"));
        }
        Ok(Self {
            h,
            mode,
            k,
            screen,
            size: (126. * k) as i32,
            color: 0xfff76050,
            width: 5,
            scale: 2,
            lines: vec![],
            drawing: false,
            last: (i32::MIN, i32::MIN),
            bar: vec![],
        })
    }
    pub fn owns(&self, h: HWND) -> bool {
        self.h == h
    }
    fn paint(&mut self, point: (i32, i32), sample: Option<&Path>, fixture: Option<&Canvas>) -> io::Result<()> {
        let (x, y) = (point.0.clamp(0, self.screen.w - 1), point.1.clamp(0, self.screen.h - 1));
        self.last = (x, y);
        let bounds = self.screen;
        let k = self.k.min(bounds.w as f32 / 684.);
        let mut c = Canvas::new(bounds.w, bounds.h)?;
        // 透明度为 1 的演示层只负责鼠标命中，不让绘制误操作到底下的应用。
        c.clear(0x01000000);
        if self.mode == LIGHT {
            c.clear(0xac060e1a);
            let r = self.size;
            for row in (y - r).max(0)..(y + r).min(bounds.h) {
                let distance = ((r * r - (row - y) * (row - y)) as f32).sqrt() as i32;
                let l = row * bounds.w + (x - distance).max(0);
                let end = row * bounds.w + (x + distance).min(bounds.w);
                if l < end {
                    c.data()[l as usize..end as usize].fill(0x01000000)
                }
            }
            c.outline(rect(x - r, y - r, r * 2, r * 2), true, 2., 0xc98deaf8)
        } else if self.mode == ZOOM {
            let w = (self.size * 3).min(bounds.w - 8);
            let h = (self.size * 2).min(bounds.h - 8);
            let region = rect((x - w / 2).clamp(3, bounds.w - w - 3), (y - h / 2).clamp(3, bounds.h - h - 3), w, h);
            let a = w / self.scale;
            let b = h / self.scale;
            let src = rect((x - a / 2).clamp(0, bounds.w - a), (y - b / 2).clamp(0, bounds.h - b), a, b);
            let pic = if let Some(view) = fixture {
                view.crop(src)?
            } else {
                Canvas::capture(src.shifted(bounds.x, bounds.y))?
            };
            c.smoothing(false);
            c.blit(&pic, region);
            c.outline(region, false, 4., 0xff3bbfb7);
            let b = rect(region.x + 10, region.y + 10, 60, 26);
            c.rounded(b, 8, 0xe41b2a42);
            c.text(&format!("{}×", self.scale), b, 14, WHITE, true, true);
        }
        for (color, width, points) in &self.lines {
            if points.len() == 1 {
                c.rounded(rect(points[0].0 - width / 2, points[0].1 - width / 2, *width, *width), *width / 2, *color)
            } else {
                c.stroke(points, *width as f32, *color)
            }
        }
        self.bar.clear();
        let left = (bounds.w as f32 / k) as i32 / 2 - 327;
        let top = (bounds.h as f32 / k) as i32 - 82;
        c.scale(k);
        c.rounded(rect(left, top, 654, 55), 15, 0xf41b2b43);
        for (i, (id, label)) in [
            (123, "聚光灯"),
            (124, "画笔"),
            (125, "放大镜"),
            (1, "撤销"),
            (2, "清屏"),
            (3, "颜色"),
            (4, "−"),
            (5, "＋"),
            (6, "退出 Esc"),
        ]
        .into_iter()
        .enumerate()
        {
            let b = rect(left + 9 + i as i32 * 71, top + 9, 67, 37);
            if self.mode == id {
                c.rounded(b, 9, 0xff1465ba)
            }
            if id == 3 {
                c.rounded(rect(b.x + 3, b.y + 14, 10, 10), 5, self.color)
            }
            c.text(label, b, 13, WHITE, id == self.mode, true);
            self.bar.push((
                rect(
                    (b.x as f32 * k) as i32,
                    (b.y as f32 * k) as i32,
                    (b.w as f32 * k) as i32,
                    (b.h as f32 * k) as i32,
                ),
                id,
            ))
        }
        if let Some(path) = sample {
            c.save(path)?
        }
        c.present(self.h, bounds.x, bounds.y, 255)
    }
    fn adjust(&mut self, delta: i32) {
        match self.mode {
            DRAW => self.width = (self.width + delta * 2).clamp(2, 35),
            LIGHT => self.size = (self.size + delta * 20).clamp(45, 520),
            _ => self.scale = (self.scale + delta).clamp(2, 8),
        }
    }
    fn handle(&mut self, m: &MSG) -> io::Result<bool> {
        let (x, y) = signed(m.lParam);
        let mut pt = if self.last.0 == i32::MIN { (self.screen.w / 2, self.screen.h / 2) } else { self.last };
        let mut action = 0;
        match m.message {
            SHUT | CHANGE => return Ok(true),
            WM_KEYDOWN => match m.wParam {
                27 => return Ok(true),
                90 if pressed(17) => action = 1,
                46 => action = 2,
                49..=51 => action = m.wParam as u32 + 74,
                107 | 187 => action = 5,
                109 | 189 => action = 4,
                _ => return Ok(false),
            },
            WM_RBUTTONUP if self.mode != DRAW => return Ok(true),
            WM_RBUTTONUP => action = 1,
            WM_MOUSEWHEEL => self.adjust(if (m.wParam >> 16) as i16 > 0 { 1 } else { -1 }),
            WM_LBUTTONDOWN => {
                if let Some((_, id)) = self.bar.iter().find(|v| v.0.hit(x, y)) {
                    action = *id
                } else if self.mode == DRAW {
                    if self.lines.len() >= 200 {
                        self.lines.remove(0);
                    }
                    self.lines.push((self.color, self.width, vec![(x, y)]));
                    self.drawing = true;
                    unsafe {
                        SetCapture(self.h);
                    }
                } else {
                    return Ok(false);
                }
            }
            WM_LBUTTONUP | CANCEL_DRAG => {
                if self.drawing {
                    self.drawing = false;
                    release_mouse();
                }
                return Ok(false);
            }
            WM_MOUSEMOVE => {
                pt = (x, y);
                if self.drawing {
                    let Some((_, _, line)) = self.lines.last_mut() else { return Ok(false) };
                    if line.len() < 12000 && line.last() != Some(&pt) {
                        line.push(pt)
                    }
                } else if self.mode == DRAW || pt == self.last {
                    return Ok(false);
                }
            }
            WM_TIMER if self.mode == ZOOM => {}
            _ => return Ok(false),
        }
        match action {
            1 => {
                self.lines.pop();
            }
            2 => self.lines.clear(),
            3 => {
                let colors = [0xfff76050, 0xff19b397, 0xff408bf2, 0xffffcb33, 0xffffffff, 0xff142844];
                let idx = colors.iter().position(|v| *v == self.color).unwrap_or_default();
                self.color = colors[(idx + 1) % colors.len()];
                self.mode = DRAW;
            }
            4 | 5 => self.adjust(if action == 4 { -1 } else { 1 }),
            6 => return Ok(true),
            LIGHT | DRAW | ZOOM => self.mode = action,
            _ => {}
        }
        if action != 0 {
            unsafe {
                KillTimer(self.h, 1);
                if self.mode == ZOOM {
                    if SetWindowDisplayAffinity(self.h, WDA_EXCLUDEFROMCAPTURE) == 0 {
                        return Err(io::Error::other("此桌面不支持局部放大"));
                    }
                    SetTimer(self.h, 1, 60, None);
                } else {
                    SetWindowDisplayAffinity(self.h, WDA_NONE);
                }
            }
        }
        self.paint(pt, None, None)?;
        Ok(false)
    }
}

impl App {
    pub(super) fn demo(&mut self, mode: u32) -> io::Result<()> {
        if self.captured || self.s.presenting || self.recorder.as_ref().is_some_and(record::Panel::busy) {
            return Err(io::Error::other("请先完成当前截图、录屏或隐私演示"));
        }
        self.close();
        self.dismiss_shot();
        self.overlay = None;
        let mut view = Overlay::new(mode)?;
        let (x, y) = cursor();
        view.paint((x - view.screen.x, y - view.screen.y), None, None)?;
        show(view.h, true);
        if mode == ZOOM {
            unsafe {
                SetTimer(view.h, 1, 60, None);
            }
        }
        self.overlay = Some(view);
        records::log(&self.root, &format!("演示辅助模式={mode}"));
        Ok(())
    }
    pub(super) fn demo_event(&mut self, m: &MSG) -> io::Result<bool> {
        let Some(view) = self.overlay.as_mut() else { return Ok(false) };
        let close = view.handle(m);
        if !matches!(close, Ok(false)) {
            self.overlay = None
        }
        close.map(|_| true)
    }
}
pub(super) fn verify(root: &Path) -> io::Result<()> {
    let mut view = Overlay::new(DRAW)?;
    let mut stage = Canvas::new(860, 490)?;
    stage.clear(0xffe6ebf7);
    stage.literal("使用滚轮调整放大倍数", rect(260, 123, 360, 84), 23, INK, true, true);
    view.screen = stage.area();
    view.k = 1.;
    view.lines.push((0xff1573dc, 6, vec![(272, 212), (355, 207), (577, 215)]));
    for (mode, title) in [(DRAW, "演示画笔"), (LIGHT, "演示聚光灯"), (ZOOM, "演示放大镜")] {
        view.mode = mode;
        view.paint((418, 168), Some(&root.join(format!("{title}.png"))), Some(&stage))?
    }
    Ok(())
}
