#!/data/data/com.termux/files/usr/bin/sh
# poxian Rust 工具链环境（Termux）。source 本文件后 cargo/rustc 可用。
export PREFIX=/data/data/com.termux/files/usr
export HOME=/data/data/com.termux/files/home
export PATH="$PREFIX/bin:$PATH"
export LD_LIBRARY_PATH="$PREFIX/lib"
export TMPDIR="$PREFIX/tmp"
export CARGO_HOME="$HOME/.cargo"
export RUSTUP_HOME="$HOME/.rustup"
# 已验证：cargo 1.100.1 / rustc 1.100.1（由 pkg install rust 安装，2026-12-16）
# 复现命令：
#   source /sdcard/M/poxian/.plan/rust-env.sh && cargo --version
