//! 长截图只比较相邻视口。匹配证据不足时保留已经拼好的内容，允许用户回滚后继续。
use crate::paint::Canvas;
use std::{collections::HashMap, io};
pub struct Stitch {
    w: usize,
    h: usize,
    rows: Vec<u64>,
    pixels: Vec<u32>,
    pub frames: usize,
    pub status: &'static str,
}
fn lines(img: &Canvas) -> Vec<u64> {
    let w = img.w as usize;
    let skip = (w / 12).min(20);
    img.pixels()
        .chunks_exact(w)
        .map(|line| {
            let mut hash = 14695981039346656037u64;
            let mut last = 0;
            let mut changes = 0;
            for &p in line[skip..w - skip].iter().step_by((w / 140).max(1)) {
                if p != last {
                    changes += 1;
                    last = p
                }
                hash = (hash ^ p as u64).wrapping_mul(1099511628211);
            }
            if changes < 2 {
                0
            } else {
                hash | 1
            }
        })
        .collect()
}
impl Stitch {
    pub fn start(img: &Canvas) -> Self {
        Self {
            w: img.w as usize,
            h: img.h as usize,
            rows: lines(img),
            pixels: img.pixels().to_vec(),
            frames: 1,
            status: "向下滚动 · F8 完成 · Esc 取消",
        }
    }
    pub fn height(&self) -> usize {
        self.pixels.len() / self.w
    }
    pub fn output(&self) -> io::Result<Canvas> {
        let mut c = Canvas::new(self.w as i32, self.height() as i32)?;
        c.data().copy_from_slice(&self.pixels);
        Ok(c)
    }
    pub fn push(&mut self, img: &Canvas) -> bool {
        if img.w as usize != self.w || img.h as usize != self.h {
            self.status = "选区变化，请重新框选";
            return false;
        }
        let next = lines(img);
        let old = &self.rows;
        let Some(first) = (0..self.h).find(|&y| old[y] != next[y]) else {
            self.status = "画面未变 · F8 完成";
            return false;
        };
        let end = (first..self.h).rfind(|&y| old[y] != next[y]).unwrap() + 1;
        let limit = (end - first).saturating_sub(16.max(self.h / 6));
        self.status = "未对齐，请回滚一些再慢慢下滑";
        if limit == 0 {
            return false;
        }
        let mut index: HashMap<u64, Vec<usize>> = HashMap::new();
        for (y, &key) in old.iter().enumerate().take(end).skip(first) {
            if key != 0 {
                let row = index.entry(key).or_default();
                if row.len() <= 12 {
                    row.push(y)
                }
            }
        }
        let mut votes = vec![0u32; limit + 1];
        for (y, key) in next.iter().enumerate().take(end).skip(first) {
            if let Some(rows) = index.get(key).filter(|v| v.len() <= 12) {
                for &prev in rows {
                    if prev > y && prev - y <= limit {
                        votes[prev - y] += 1
                    }
                }
            }
        }
        let dy = (1..=limit).max_by_key(|&n| votes[n]).unwrap();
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
                if old[y + d] == 0 && next[y] == 0 {
                    continue;
                }
                evidence += 1;
                if old[y + d] == next[y] {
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
        let Some(cut) = seam else { return false };
        let new_h = self.height() + dy;
        if new_h > 32000 || new_h * self.w > 15_000_000 {
            self.status = "已到长度上限 · F8 完成";
            return false;
        }
        self.pixels.truncate((new_h - self.h + cut) * self.w);
        self.pixels.extend_from_slice(&img.pixels()[cut * self.w..]);
        self.rows = next;
        self.frames += 1;
        self.status = "已拼接 · 继续滚动或按 F8";
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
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
