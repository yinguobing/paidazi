#!/usr/bin/env bash
# 清掉构建目录里**会越攒越多**的部分。
#
# 坑：`majiang-app` 的 build script 每次构建都往 `target/*/build/majiang-app/*` 里
# 写一套字体子集和素材清单，cargo 不会自动删旧的 —— 跑几十次之后光是它就十几 G
# （2026-11-24 实测：debug 28G + release 12G，盘直接满了）。
#
#   tools/clean.sh          # 清构建缓存（下次构建约 40 秒）
#   tools/clean.sh --all    # 连 target 一起删（下次全量编译）
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

if [ "${1:-}" = "--all" ]; then
  rm -rf target
  echo "已删 target/"
  exit 0
fi

rm -rf target/debug
rm -rf target/dist
rm -rf target/release/build/majiang-app
echo "已清：target/debug、target/dist、target/release/build/majiang-app"
du -sh target 2>/dev/null || true
