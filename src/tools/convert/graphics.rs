//! 离线图形转换。SVG 禁止读取外部文件和网络图片，背景剔除只遍历从边缘连通的像素。
use super::*;

fn svg(path: &str, edge: &str, mode: usize) -> io::Result<Canvas> {
    use resvg::{tiny_skia, usvg};
    let side = repeat(edge, 4096)? as u32;
    if crate::files::ordinary(Path::new(path))?.len() > 4_000_000 {
        return Err(invalid("SVG 超过 4 MB"));
    }
    let data = fs::read_to_string(path)?;
    if data.len() > 4_000_000 || data.contains("<!DOCTYPE") || data.contains("<!ENTITY") {
        return Err(invalid("SVG 不允许文档类型或外部实体"));
    }
    let fonts = usvg::FontdbResolver::system();
    let resolvers = usvg::Resolvers {
        font: &fonts,
        image_href: usvg::ImageHrefResolver {
            resolve_string: Box::new(|_, _, _| None),
            resolve_data: Box::new(|_, _, _, _| None),
        },
    };
    let opt = usvg::Options { font_family: "Microsoft YaHei".to_string(), ..Default::default() };
    let tree = usvg::Tree::from_str(&data, &opt, &resolvers).map_err(|_| invalid("SVG 结构无效或包含不支持的图形"))?;
    let size = tree.size();
    let factor = side as f32 / size.width().max(size.height());
    let w = ((size.width() * factor).round() as u32).clamp(1, side);
    let h = ((size.height() * factor).round() as u32).clamp(1, side);
    let mut map = tiny_skia::Pixmap::new(w, h).ok_or_else(|| invalid("SVG 画布太大"))?;
    match mode {
        1 => map.fill(tiny_skia::Color::WHITE),
        2 => map.fill(tiny_skia::Color::from_rgba8(28, 40, 61, 255)),
        _ => {}
    }
    resvg::render(&tree, tiny_skia::Transform::from_scale(factor, factor), &mut map.as_mut());
    let mut canvas = Canvas::new(w as i32, h as i32)?;
    for (p, chunk) in canvas.data().iter_mut().zip(map.data().as_chunks::<4>().0) {
        *p = u32::from_le_bytes([chunk[2], chunk[1], chunk[0], chunk[3]]);
    }
    Ok(canvas)
}

fn ico(pic: &Canvas, mode: usize) -> io::Result<Vec<u8>> {
    let sizes: &[i32] = match mode {
        1 => &[32, 48, 64, 128, 256],
        2 => &[16, 32, 48],
        _ => &[16, 20, 24, 32, 48, 64, 128, 256],
    };
    let mut out = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut images = vec![];
    for &side in sizes {
        let mut c = Canvas::new(side, side)?;
        c.clear(0);
        c.smoothing(true);
        c.blit(pic, c.area().fit(pic.w, pic.h));
        let img = c.png()?;
        out.extend([side as u8, side as u8, 0, 0, 1, 0, 32, 0]);
        out.extend((img.len() as u32).to_le_bytes());
        out.extend(((6 + 16 * sizes.len() + images.len()) as u32).to_le_bytes());
        images.extend(img)
    }
    out.extend(images);
    Ok(out)
}
fn remove_bg(pic: &mut Canvas, tolerance: u32, mode: usize, stop: &AtomicUsize) -> io::Result<usize> {
    let w = pic.w as usize;
    let h = pic.h as usize;
    let data = pic.data();
    let reference = match mode {
        2 => 0xffffffff,
        1 => data[0],
        _ => {
            let mut bins = HashMap::<u32, (usize, u32)>::new();
            for idx in (0..w).flat_map(|x| [x, x + w * (h - 1)]).chain((0..h).flat_map(|y| [y * w, y * w + w - 1])) {
                let c = data[idx];
                bins.entry(c & 0xfff0f0f0).or_insert((0, c)).0 += 1;
            }
            bins.values().max().unwrap().1
        }
    };
    let near = |c: u32| {
        [0, 8, 16, 24].into_iter().all(|k| ((c >> k) & 255u32).abs_diff((reference >> k) & 255u32) <= tolerance)
    };
    let mut seen = vec![false; data.len()];
    let mut stack = vec![];
    if mode == 1 {
        stack.push(0)
    } else {
        for x in 0..w {
            stack.extend([x, x + w * (h - 1)])
        }
        for y in 0..h {
            stack.extend([y * w, y * w + w - 1])
        }
    }
    let mut removed = 0;
    while let Some(i) = stack.pop() {
        if seen[i] {
            continue;
        }
        seen[i] = true;
        if !near(data[i]) {
            continue;
        }
        if removed % 4096 == 0 && stop.load(Ordering::Relaxed) == usize::MAX {
            return Err(invalid("已取消"));
        }
        if data[i] >> 24 != 0 {
            removed += 1
        }
        data[i] = 0;
        if i % w != 0 {
            stack.push(i - 1)
        }
        if i % w < w - 1 {
            stack.push(i + 1)
        }
        if i >= w {
            stack.push(i - w)
        }
        if i + w < data.len() {
            stack.push(i + w)
        }
    }
    Ok(removed)
}
pub(super) fn convert_image(id: usize, mode: usize, path: &str, arg: &str, stop: &AtomicUsize) -> io::Result<Output> {
    let mut pic = if id == 105 {
        svg(path, arg, mode)?
    } else {
        Canvas::load_size(path, if id == 106 { 1024 } else { 16383 }, 16_000_000)?.0
    };
    let mut out = Output::default();
    let status = match id {
        105 => "矢量图已渲染 · 外部图片和脚本不会加载 · 点另存导出 PNG".to_owned(),
        106 => {
            out.workbook = Some(ico(&pic, mode)?);
            format!(
                "Windows 图标 · {} px\n点另存导出 ICO",
                match mode {
                    1 => "32 / 48 / 64 / 128 / 256",
                    2 => "16 / 32 / 48",
                    _ => "16 / 20 / 24 / 32 / 48 / 64 / 128 / 256",
                }
            )
        }
        _ => {
            let t = arg
                .trim()
                .parse::<u32>()
                .ok()
                .filter(|n| *n <= 255)
                .ok_or_else(|| invalid("请输入 0 至 255 的容差"))?;
            let removed = remove_bg(&mut pic, t, mode, stop)?;
            format!("已移除 {removed} 个连通背景像素。\n适合纯色和近色背景。另存 PNG 可保留透明。")
        }
    };
    out.text = format!("{} × {} px\n{status}", pic.w, pic.h);
    out.image = Some((pic.w, pic.h, pic.pixels().to_vec()));
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transparent_ico_and_svg() {
        let _rt = paint::Runtime::start().unwrap();
        // 直接构造边界，避免系统抗锯齿额外混合一圈边缘像素。
        let mut c = Canvas::new(32, 24).unwrap();
        c.clear(0xffffffff);
        for y in 4..16 {
            c.data()[y * 32 + 3..y * 32 + 15].fill(0xff00aa22)
        }
        for y in 6..8 {
            c.data()[y * 32 + 6..y * 32 + 8].fill(0xffffffff)
        }
        let removed = remove_bg(&mut c, 12, 0, &AtomicUsize::new(0)).unwrap();
        assert_eq!(removed, 32 * 24 - 144);
        assert_eq!(c.pixels()[0], 0);
        assert_eq!(c.pixels()[6 * 32 + 6], 0xffffffff);
        let icon = ico(&c, 0).unwrap();
        assert_eq!(icon[..6], [0, 0, 1, 0, 8, 0]);
        assert_eq!(&icon[134..142], b"\x89PNG\r\n\x1a\n");
        let path = std::env::temp_dir().join(format!("rack-vector-{}.svg", std::process::id()));
        fs::write(&path,r#"<svg xmlns="http://www.w3.org/2000/svg" width="30" height="15"><rect x="0" y="0" width="15" height="15" fill="red"/></svg>"#).unwrap();
        let pic = svg(path.to_str().unwrap(), "40", 0).unwrap();
        assert_eq!((pic.w, pic.h), (40, 20));
        assert_eq!(pic.pixels()[5], 0xffff0000);
        fs::remove_file(path).unwrap();
    }
}
