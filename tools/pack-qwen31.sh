#!/usr/bin/env bash
# 把 `tools/bake-qwen31.py` 烘出来的 WAV 打包成游戏用的 OGG。
#
#   tools/pack-qwen31.sh
#
# 两件事：
#   1. 念牌音 → assets/voice/<音色>/<t00..t33,pong,kong,hu,zimo,ting>.ogg
#   2. 台词   → assets/talk/<座位>-<键>-<序号>.ogg + 重写 talk_manifest.rs
#
# 旧音色目录（tide/stella/eric/vivian）会被删掉 —— 2026-11-24 之后全部换成
# 阿里云 qwen-audio-3.1-tts-flash 的四把嗓子。
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
CALLOUTS="${1:-/tmp/mj3d-qwen31-callouts}"
TALK="${2:-/tmp/mj3d-qwen31-talk}"
VOICE_DIRS=(wenhuaiqing xunanchuan yeqinghe huozhuoshi)

[ -d "$CALLOUTS" ] || { echo "没有 $CALLOUTS，先跑 bake-qwen31.py"; exit 1; }
[ -d "$TALK" ] || { echo "没有 $TALK，先跑 bake-qwen31.py"; exit 1; }

# 旧音色整套退役
for old in tide stella eric vivian tide-slow; do
  [ -d "$ROOT/assets/voice/$old" ] && rm -rf "$ROOT/assets/voice/$old"
done

for dir in "${VOICE_DIRS[@]}"; do
  mkdir -p "$ROOT/assets/voice/$dir"
  n=0
  for wav in "$CALLOUTS/$dir"/*.wav; do
    base="$(basename "$wav" .wav)"
    sox "$wav" "$ROOT/assets/voice/$dir/$base.ogg" rate -v 24000
    n=$((n + 1))
  done
  echo "念牌音 $dir：$n 条"
done

# 台词：复用 bake-talk.sh 的转换+清单那一段
MJ3D_TALK_TMP="$TALK" "$ROOT/tools/bake-talk.sh" --skip-bake

echo "别忘了：uv run --with fonttools python tools/asset-manifest.py"
