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
check|verify)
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
    if ((failed==0)) && [[ "$mode" == check ]]; then
        cargo check --locked --no-default-features --bin ClothesRack --tests || failed=1
    fi
    if ((failed==0)) && [[ "$mode" == verify ]]; then
        # 本轮运行完整开发版并记录异常栈，不构建分发包。共用 Cargo 构建树，不用远程缓存。
        export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 RUST_BACKTRACE=1
        common=(--locked --no-default-features --bin ClothesRack)
        cargo build "${common[@]}"
        cargo test "${common[@]}" -- --test-threads=1 || failed=1
        dest="$(mktemp -d "${TMPDIR:-/tmp}/rack-verify-XXXXXXXX")"
        python3 macos/verify.py "$PWD/target/debug/ClothesRack" "$dest" || failed=1
    fi
    exit "$failed"
    ;;
package)
    bash macos/package.sh
    ;;
*) echo '用法 macos/build.sh [check|verify|package]' >&2; exit 2 ;;
esac
