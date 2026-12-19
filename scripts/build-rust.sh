#!/usr/bin/env bash
# 构建 poxian Rust 核心为各平台动态库。用法：
#   scripts/build-rust.sh                 # 当前主机默认 target
#   scripts/build-rust.sh android         # aarch64-linux-android（Termux/手机）
#   scripts/build-rust.sh linux           # x86_64-unknown-linux-gnu
#   scripts/build-rust.sh windows         # x86_64-pc-windows-msvc -> poxian_ffi.dll
#
# 产物名：libpoxian_ffi.so / poxian_ffi.dll。构建后复制到插件根目录替换旧库，
# 再让 poxian.hooks.rust.mjs 的搜索列表命中它（Windows 需把 poxian_ffi.dll 加进候选）。
set -euo pipefail
cd "$(dirname "$0")/.."   # -> 仓库根
cd rust

case "${1:-native}" in
  android)
    target=aarch64-linux-android
    rustup target add "$target" >/dev/null 2>&1 || true
    cargo build --release -p poxian-ffi --target "$target"
    out="target/$target/release/libpoxian_ffi.so"
    ;;
  linux)
    target=x86_64-unknown-linux-gnu
    rustup target add "$target" >/dev/null 2>&1 || true
    cargo build --release -p poxian-ffi --target "$target"
    out="target/$target/release/libpoxian_ffi.so"
    ;;
  windows)
    target=x86_64-pc-windows-msvc
    rustup target add "$target" >/dev/null 2>&1 || true
    cargo build --release -p poxian-ffi --target "$target"
    out="target/$target/release/poxian_ffi.dll"
    ;;
  native|*)
    cargo build --release -p poxian-ffi
    out="target/release/libpoxian_ffi.so"
    [ -f "$out" ] || out="target/release/poxian_ffi.dll"
    ;;
esac

echo "== 回归测试 =="
cargo test -p poxian-core

if [ -f "$out" ]; then
  cp -f "$out" "../$(basename "$out")"
  echo "OK  $out -> ../$(basename "$out")  ($(wc -c < "$out") bytes)"
else
  echo "MISS 未找到产物: $out" >&2; exit 1
fi
