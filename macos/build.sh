#!/usr/bin/env bash
# 构建使用 Apple 自带的工具和 Cargo.lock。磁盘映像仅在原生运行验收成功后生成。
set -euo pipefail
cd "$(dirname "$0")/.."
export MACOSX_DEPLOYMENT_TARGET=14.0
export CARGO_INCREMENTAL=0
export RUST_TEST_THREADS=1
mode="${1:-check}"
[[ "$(uname -s)" == Darwin ]] || { echo "请使用 macOS 与 Xcode 命令行工具" >&2; exit 2; }
case "$mode" in
check)
    sw_vers
    xcodebuild -version
    rustc -Vv
    failed=0
    for file in macos/native/*.m; do
        arc="-fobjc-arc"
        if [[ "$file" == */Pools.m ]]; then arc="-fno-objc-arc"; fi
        xcrun --sdk macosx clang -Wall -Werror=return-type -Werror=implicit-function-declaration \
            -Werror=incompatible-pointer-types "$arc" -fblocks -mmacosx-version-min=14.0 -fsyntax-only "$file" || failed=1
    done
    if ((failed==0)); then
        cargo check --locked --no-default-features --bin ClothesRack --tests || failed=1
    fi
    exit "$failed"
    ;;
package)
    bash macos/package.sh
    ;;
*) echo '用法 macos/build.sh [check|package]' >&2; exit 2 ;;
esac
