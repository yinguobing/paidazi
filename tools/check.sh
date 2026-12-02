#!/usr/bin/env bash
# 本地闸门：跟 .github/workflows/ci.yml 同一套（外加 release 编译的一套）。
#
# 为什么要有这个：本地跑的和 CI 跑的不一样，就会出现"我这儿绿、CI 红"。
# 这个脚本就是"我在 CI 里会过"的唯一凭据。
#
# 用法：tools/check.sh            # 全套（含 release 编译/测试/clippy）
#       tools/check.sh --fast     # 只跑格式 + debug 编译 + clippy + 测试
set -euo pipefail

export PATH="$HOME/.cargo/bin:$PATH"
cd "$(dirname "$0")/.."

fast=0
[[ "${1:-}" == "--fast" ]] && fast=1

step() { printf '\n=== %s ===\n' "$1"; }

step "格式（cargo fmt --check）"
cargo fmt --all -- --check

# 跟 CI 第 5 步同一件事：环境变量清单没过期、注释里没有悬空的名字
step "环境变量清单（env-audit --check）"
python3 tools/env-audit.py --check

if [[ $fast -eq 1 ]]; then
    step "编译（debug, 全部目标）"
    cargo check --workspace --all-targets
    step "静态检查（debug, lib/bins/tests）"
    cargo clippy --workspace --lib --bins --tests -- -D warnings
    step "测试（debug）"
    cargo test --workspace
else
    # 发布配置：这是我们实际出包的配置，LTO/opt 级别不同，问题只在这里现形
    step "编译（release）"
    cargo build --release --workspace
    step "静态检查（release, 全部目标）"
    cargo clippy --release --workspace --all-targets -- -D warnings
    step "测试（release）"
    cargo test --release --workspace
fi

printf '\n全部通过 ✅\n'
