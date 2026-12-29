//! 原生桥只在 macOS 编译。本地跨目标 cargo check 不需要苹果 SDK，不参与 Windows 安装包构建。
#[cfg(target_os = "macos")]
fn main() {
    use std::{env, fs, path::PathBuf, process::Command};
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        Ok("x86_64") => "x86_64",
        _ => panic!("仅支持 Apple Silicon 和 Intel 64 位"),
    };
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let base = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let files = fs::read_dir("macos/native").expect("找不到 macOS 原生模块");
    let mut objects = Vec::new();
    println!("cargo:rerun-if-changed=macos/native");
    for file in files {
        let src = file.unwrap().path();
        if !src.extension().is_some_and(|ext| ext == "m") {
            continue;
        }
        let obj = out.join(src.file_name().unwrap()).with_extension("o");
        let ok = Command::new("xcrun")
            .args([
                "--sdk",
                "macosx",
                "clang",
                "-arch",
                arch,
                if src.ends_with("Pools.m") { "-fno-objc-arc" } else { "-fobjc-arc" },
                "-fblocks",
                "-O2",
                "-Wall",
                "-mmacosx-version-min=14.0",
                "-Werror=implicit-function-declaration",
                "-Werror=return-type",
                "-Werror=incompatible-pointer-types",
            ])
            .arg(format!("-ffile-prefix-map={}=/source", base.display()))
            .arg("-c")
            .arg(src)
            .arg("-o")
            .arg(&obj)
            .status()
            .unwrap();
        assert!(ok.success(), "编译 macOS 组件失败");
        objects.push(obj);
    }
    objects.sort();
    assert!(!objects.is_empty());
    let ok = Command::new("xcrun")
        .args(["libtool", "-static", "-o"])
        .arg(out.join("libRackNative.a"))
        .args(objects)
        .status()
        .unwrap();
    assert!(ok.success(), "原生组件合并失败");
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=RackNative");
    for name in [
        "AppKit",
        "ApplicationServices",
        "CoreGraphics",
        "CoreText",
        "ImageIO",
        "QuartzCore",
        "UniformTypeIdentifiers",
        "Carbon",
        "Security",
        "ServiceManagement",
        "ScreenCaptureKit",
        "CoreMedia",
        "CoreVideo",
        "CoreAudio",
        "AudioToolbox",
        "AVFoundation",
        "Vision",
        "IOKit",
        "Foundation",
        "CoreFoundation",
        "CoreServices",
        "CoreImage",
        "SystemConfiguration",
    ] {
        println!("cargo:rustc-link-lib=framework={name}");
    }
    println!("cargo:rustc-link-lib=objc");
}

#[cfg(not(target_os = "macos"))]
fn main() {}
