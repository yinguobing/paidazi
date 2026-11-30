#!/usr/bin/env bash
# 出一帧看机位：眼睛/看向/视角/f 值 → PNG。
#
#   tools/peek.sh out.png "-0.25,0.070,0.275" "0.25,0.050,0.300" 40 8
#
# 跟 tools/look.sh 的区别：这条**不留窗口**，渲完自己退出，只给一张图 ——
# 调机位时看的是构图，窗口反而碍事（而且这台机器上 Wayland 的截屏是锁着的，
# 与其去要权限，不如让引擎自己出图）。
set -euo pipefail
export PATH="$HOME/.cargo/bin:$PATH"

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

OUT="${1:?输出 PNG 路径}"
EYE="${2:?眼睛坐标}"
LOOK="${3:?看向坐标}"
FOV="${4:-40}"
FSTOP="${5:-8}"
FRAMES="${FRAMES:-600}"
# `MJ3D_FAST=1` 会连 AI 的思考一起跳过 —— 牌局在开拍前就打完了，牌墙被摸空。
# 定机位时人不动更好看，所以默认把 AI 的基准时长拉到很大（等于冻住），
# 要拍"真的在打"的镜头就 AI=600 tools/peek.sh ...

json() { echo "$1" | tr ',' ' ' | awk '{printf "[%.4f, %.4f, %.4f]", $1, $2, $3}'; }

CAT=/tmp/peek-cam.json
cat >"$CAT" <<EOF
{
  "keys": [
    { "t": 0.0, "eye": $(json "$EYE"), "look": $(json "$LOOK"), "fov": $FOV },
    { "t": 1.0, "eye": $(json "$EYE"), "look": $(json "$LOOK"), "fov": $FOV }
  ]
}
EOF

DIR="$(mktemp -d)"
env XDG_CONFIG_HOME="$DIR" \
    MJ3D_REC=1 MJ3D_SEED=49 MJ3D_AUTOSTART=1 MJ3D_AI_DELAY_MS=${AI:-600000} \
    MJ3D_WINDOW=1920x1080 MJ3D_FPS_CAP=60 \
    MJ3D_CINE=1 MJ3D_CAM_PATH="$CAT" MJ3D_CAM_AT=0 \
    MJ3D_DOF_STOP="$FSTOP" MJ3D_HAND_LAYER=0 \
    ${FELT_DIR:+MJ3D_FELT_DIR="$FELT_DIR"} \
    MJ3D_SHOT="$OUT" MJ3D_SHOT_FRAMES="$FRAMES" \
    ./target/release/paidazi >/tmp/peek.log 2>&1

echo "$OUT"
