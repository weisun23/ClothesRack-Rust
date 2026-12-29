use super::*;

#[test]
fn drawing_reuses_resources_without_changing_color_or_dash_style() {
    let _rt = Runtime::start().unwrap();
    let mut c = Canvas::new(110, 55).unwrap();
    c.clear(WHITE);
    let line = [(10, 15), (99, 15)];
    c.pen_stroke(&line, 2., 0xff42aa10, 1);
    let dashed = c.pixels().to_vec();
    c.clear(WHITE);
    c.stroke(&line, 2., 0xff42aa10);
    assert_ne!(c.pixels(), dashed.as_slice());
    let full = c.pixels().to_vec();
    #[cfg(windows)]
    let pen = c.pen;
    #[cfg(target_os = "macos")]
    let context = c.screen_dc();
    c.rounded(rect(3, 10, 48, 30), 8, 0xffad2312);
    #[cfg(windows)]
    let (path, fill) = (c.round_path, c.brush);
    for k in 0..50 {
        c.rounded(rect(3 + k, 10, 47, 34), 11, 0xffad23a1);
        c.fill(rect(0, 0, 5, 5), BLUE);
        c.pen_stroke(&line, 3., 0xff567891, 2);
    }
    c.clear(WHITE);
    c.stroke(&line, 2., 0xff42aa10);
    assert_eq!(full, c.pixels());
    #[cfg(windows)]
    {
        assert!(!fill.is_null() && !path.is_null() && !pen.is_null());
        assert_eq!((fill, path, pen), (c.brush, c.round_path, c.pen));
    }
    #[cfg(target_os = "macos")]
    assert!(!context.is_null() && context == c.screen_dc());
}
#[test]
fn encoded_copies_and_source_protection() {
    let _rt = Runtime::start().unwrap();
    let dir = std::env::temp_dir().join(format!("Rack-export-{}-{}", std::process::id(), crate::model::now()));
    fs::create_dir(&dir).unwrap();
    let mut img = Canvas::new(48, 32).unwrap();
    img.clear(0);
    img.fill(rect(18, 12, 12, 8), 0xff336699);
    let original = dir.join("原件.png");
    img.save(&original).unwrap();
    let bytes = fs::read(&original).unwrap();
    for (ext, magic) in [
        ("png", &b"\x89PNG"[..]),
        ("jpg", &b"\xff\xd8"[..]),
        ("jpeg", &b"\xff\xd8"[..]),
        ("bmp", &b"BM"[..]),
        ("webp", &b"RIFF"[..]),
    ] {
        let path = dir.join(format!("副本.{ext}"));
        fs::write(&path, b"fixture").unwrap();
        img.save_copy(&path, original.to_str()).unwrap();
        assert!(fs::read(&path).unwrap().starts_with(magic));
        let decoded = Canvas::load(&path.to_string_lossy(), 32768).unwrap();
        assert_eq!(decoded.area(), img.area());
        if matches!(ext, "png" | "webp") {
            assert_eq!(decoded.pixels(), img.pixels())
        } else {
            assert_eq!(decoded.pixels()[0], WHITE)
        }
    }
    assert!(img.save_copy(&original, original.to_str()).is_err());
    assert!(img.save_copy(&dir.join("错误.gif"), None).is_err());
    let occupied = dir.join("占用.png");
    fs::create_dir(&occupied).unwrap();
    assert!(img.save_copy(&occupied, None).is_err());
    assert!(!fs::read_dir(&dir).unwrap().flatten().any(|f| f.path().extension().is_some_and(|ext| ext == "tmp")));
    assert_eq!(fs::read(original).unwrap(), bytes)
}
#[test]
fn two_frames() {
    let _g = Runtime::start().unwrap();
    // 两个 1×1 帧，独立验收播放顺序、帧间延时和解码后的文件释放。
    let data=b"GIF89a\x01\x00\x01\x00\x80\x00\x00\xff\x00\x00\x00\xff\x00\x21\xf9\x04\x00\x0a\x00\x00\x00\x2c\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02\x44\x01\x00\x21\xf9\x04\x00\x14\x00\x00\x00\x2c\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02\x4c\x01\x00\x3b";
    let path = std::env::temp_dir().join(format!("rack-test-{}-{}.gif", std::process::id(), crate::model::now()));
    std::fs::write(&path, data).unwrap();
    let mut gif = Gif::read(&path.to_string_lossy()).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(gif.delay(), 100);
    let green = gif.step(false).unwrap().pixels()[0];
    assert_eq!(gif.delay(), 200);
    let red = gif.step(true).unwrap().pixels()[0];
    assert_ne!(green, red);
}
