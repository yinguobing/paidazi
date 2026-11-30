#!/usr/bin/env bash
# 录一条镜头：引擎出帧 → ffmpeg，牌局默认**冻住**。
#
#   tools/rec.sh footage/cut/act1-wall.mp4 tools/cam/act1-wall.json
#   tools/rec.sh out.mp4 path.json "MJ3D_SHOW_ALL_FACES=1"       # 额外环境变量
#   LIVE=1 tools/rec.sh out.mp4 path.json                        # 让牌局真的在打
#
# 为什么要冻结
# ------------
# 镜 1、镜 2 拍的是"开局的样子"：牌墙齐整、手牌刚立起来。可只要 AI 还在走，
# 牌墙就会一张张被摸走 —— 录到一半墙就空了（2026-11-30 踩过好几次）。
# 所以默认把 `MJ3D_AI_DELAY_MS` 拉到很大，等于一局永远停在第一手。
#
# 注意两个前提：
#   - `MJ3D_AUTOSTART=1` 不等于开打：庄家是玩家时，牌局会一直等输入。
#     要它自己走完必须再加 `MJ3D_AUTOPLAY=1`（LIVE=1 时才加）。
#   - 冻结之后发牌动画仍然会演，所以 `--wait` 要留给它演完（默认 8 秒）。
set -euo pipefail
export PATH="$HOME/.cargo/bin:$PATH"

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

OUT="${1:?输出 mp4}"
PATH_JSON="${2:?相机路径 json}"
EXTRA="${3:-}"
WAIT="${WAIT:-8}"
SECS="${SECS:-5}"
FPS="${FPS:-60}"

FRAMES=$(( (${WAIT%.*} + ${SECS%.*} + 2) * FPS ))

LIVE_ENVS="MJ3D_AUTOPLAY=1 MJ3D_AI_DELAY_MS=${AI_DELAY:-900}"
FROZEN_ENVS="MJ3D_AI_DELAY_MS=600000"
ENVS="$FROZEN_ENVS"
[[ "${LIVE:-0}" == "1" ]] && ENVS="$LIVE_ENVS"

DIR="$(mktemp -d)"
echo "==> $OUT  （$([[ $ENVS == *600000* ]] && echo 冻结 || echo 实时)，等待 ${WAIT}s + 运动 ${SECS}s）"
env XDG_CONFIG_HOME="$DIR" \
    MJ3D_REC=1 MJ3D_SEED="${SEED:-49}" MJ3D_AUTOSTART=1 \
    $ENVS $EXTRA \
    MJ3D_WINDOW="${WIN:-1920x1080}" MJ3D_FPS_CAP="$FPS" \
    MJ3D_CINE=1 MJ3D_CAM_PATH="$PATH_JSON" MJ3D_CAM_WAIT="$WAIT" \
    MJ3D_DOF_STOP="${FSTOP:-5.6}" MJ3D_HAND_LAYER=0 \
    MJ3D_FELT_DIR="${FELT_DIR:-$ROOT/footage/tex}" \
    MJ3D_PIPE="$ROOT/$OUT" MJ3D_PIPE_FRAMES="$FRAMES" \
    ./target/release/paidazi 2>&1 | grep -E "录制管道：发出|panic" || true

ffprobe -v error -show_entries format=duration -of csv=p=0 "$ROOT/$OUT" 2>/dev/null \
    | xargs -I{} echo "    {} 秒 → $OUT"
