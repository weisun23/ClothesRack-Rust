#!/usr/bin/env bash
# 先在宿主 Mac 运行测试与窗口验收，全部通过后才构建另一架构和磁盘映像。
set -euo pipefail
export COPYFILE_DISABLE=1
cd "$(dirname "$0")/.."
root="$PWD"
output="$root/macos/out"
if [[ -e "$output" ]]; then
    echo "请先将上次的 macos/out 移到其他位置，防止旧产物混入本次验收" >&2
    exit 1
fi
mkdir -p "$root/macos/.build"
work="$(mktemp -d "$root/macos/.build/package-XXXXXXXX")"
# 只清理本脚本创建的目录。挂载仍存在时不得递归删除。
cleanup() {
    if [[ -n "$mounted" ]]; then hdiutil detach "$mounted" || return 1; fi
    case "$work" in "$root"/macos/.build/package-*) rm -rf -- "$work" ;; esac
}
mounted=''
trap cleanup EXIT
export MACOSX_DEPLOYMENT_TARGET=14.0 CARGO_INCREMENTAL=0 RUST_TEST_THREADS=1
export CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=8 CARGO_PROFILE_RELEASE_OPT_LEVEL=2
export CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0
bash macos/build.sh check
export CARGO_TARGET_DIR="$root/target"
export RUSTFLAGS="--remap-path-prefix=$HOME=/home --remap-path-prefix=$root=/source"
export RUST_BACKTRACE=1
host="$(rustc -vV | awk '/^host: /{print $2}')"
case "$host" in
    aarch64-apple-darwin) other=x86_64-apple-darwin ;;
    x86_64-apple-darwin) other=aarch64-apple-darwin ;;
    *) echo "未知 macOS 目标 $host"; exit 2 ;;
esac
common=(--locked --no-default-features --bin ClothesRack)
stage="$work/stage"
app="$stage/ClothesRack.app"
contents="$app/Contents"
bin="$contents/MacOS/ClothesRack"
res="$contents/Resources"
icons="$work/ClothesRack.iconset"
mkdir -p "$contents/MacOS" "$res" "$icons" "$work/out"
version="$(sed -nE 's/^version = "([0-9]+\.[0-9]+\.[0-9]+)"/\1/p' Cargo.toml | head -1)"
[[ -n "$version" ]]
cp macos/Info.plist "$contents/Info.plist"
plutil -replace CFBundleShortVersionString -string "$version" "$contents/Info.plist"
plutil -replace CFBundleVersion -string "$version" "$contents/Info.plist"
plutil -lint "$contents/Info.plist"
for size in 16 32 128 256 512; do
    sips -z "$size" "$size" assets/ClothesRack.png --out "$icons/icon_${size}x${size}.png" >/dev/null
    sips -z "$((size*2))" "$((size*2))" assets/ClothesRack.png --out "$icons/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$icons" -o "$res/ClothesRack.icns"
cp macos/测试说明.md "$res/测试说明.md"
cp macos/测试说明.md "$stage/安装与测试.txt"
ln -s /Applications "$stage/Applications"
python3 macos/licenses.py "$res/LICENSE.txt"
echo "运行原生单元测试 $host"
failed=0
cargo test "${common[@]}" -- --test-threads=1 2>&1 | tee "$work/test.log" || failed=1
# 运行失败仍检查独立的图形与媒体模块，本轮有任何失败都不得上传。
cargo build --release "${common[@]}"
cp target/release/ClothesRack "$bin"
codesign --force --sign - --timestamp=none "$app"
codesign --verify --strict --verbose=2 "$app"
python3 macos/verify.py "$bin" "$work/out" || failed=1
if ((failed)); then echo "验收未通过，停止打包" >&2; exit 1; fi
if ! rustup target list --installed | grep -Fxq "$other"; then rustup target add "$other"; fi
cargo build --release --target "$other" "${common[@]}"
lipo -create target/release/ClothesRack "target/$other/release/ClothesRack" -output "$bin"
lipo "$bin" -verify_arch arm64 x86_64
chmod 755 "$bin"
codesign --force --sign - --timestamp=none "$app"
codesign --verify --strict --all-architectures --verbose=2 "$app"
{
    echo "晾衣架 $version · macOS 14.0+ · 测试包"
    echo "原生验收平台 $host"
    git rev-parse HEAD
    sw_vers
    xcodebuild -version
    rustc -V
    lipo -info "$bin" | sed -E 's/.*ClothesRack are: /架构 /'
    grep '^test result:' "$work/test.log"
    echo '应用使用本机临时签名，没有 Developer ID 签名或 Apple 公证。'
    (cd "$contents/MacOS" && shasum -a 256 ClothesRack)
} | tee "$work/out/构建验证.txt"
dmg="$work/out/ClothesRack-macOS.dmg"
hdiutil create -volname "ClothesRack $version" -srcfolder "$stage" -fs HFS+ -format UDZO "$dmg"
hdiutil verify "$dmg"
mkdir "$work/update-test"
(cd "$work/update-test"; "$bin" --verify --image-test "$dmg"; cat check-*/results.txt >>"$work/out/构建验证.txt")
mount="$work/mount"
mkdir "$mount"
hdiutil attach -readonly -nobrowse -noautoopen -mountpoint "$mount" "$dmg"
mounted="$mount"
installed="$mount/ClothesRack.app"
codesign --verify --strict --all-architectures --verbose=2 "$installed"
cmp "$bin" "$installed/Contents/MacOS/ClothesRack"
cmp "$res/LICENSE.txt" "$installed/Contents/Resources/LICENSE.txt"
[[ "$(readlink "$mount/Applications")" == /Applications ]]
# 直接从最终只读映像启动，核对签名后的运行与测试目录隔离。
python3 macos/verify.py "$installed/Contents/MacOS/ClothesRack" "$work/out"
hdiutil detach "$mount"
mounted=''
(cd "$work/out"; shasum -a 256 ClothesRack-macOS.dmg >ClothesRack-macOS.dmg.sha256; shasum -a 256 -c ClothesRack-macOS.dmg.sha256)
mv "$work/out" "$output"
echo "通过 磁盘映像只读挂载、通用二进制、签名完整性、许可和窗口复测"
