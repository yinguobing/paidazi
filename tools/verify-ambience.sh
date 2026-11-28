#!/usr/bin/env bash
# 环境声的端到端验收：把游戏的声音**录下来**，比较"开环境声"和"关环境声"。
#
# 为什么不能只看日志：日志能证明"我算出了这个增益"，证明不了"箱子真的响了"。
#
# 做法：起一个 null sink，把**这个进程**的音频流搬过去再录 ——
# 不碰用户当前的输出设备，也不会杀掉用户手里那个已经开着的游戏。
# 认流靠 `application.process.id`，不靠名字（同名进程可能有俩）。
set -euo pipefail

# 仓库根目录：跟着脚本自己的位置走，别写死某个人的家目录
# （2026-11-28 仓库公开，写死 /home/robin 的脚本别人跑不了）
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN=${BIN:-$ROOT/target/debug/paidazi}
OUT=${1:-/tmp/amb}
# 发牌要演 2~3 s、环境声还要 3.2 s 淡入：等够再去录，录到的才是"空场"
REC_SECS=${REC_SECS:-8}
WAIT_SECS=${WAIT_SECS:-13}
mkdir -p "$OUT"

# PID → 脉冲音频的 client 号 → sink-input 号
sink_input_of() {
  local pid=$1 client input
  client=$(pactl list clients | awk -v pid="$pid" '
    /^Client #[0-9]+/ { c = $2; sub("#", "", c) }
    $0 ~ ("application\\.process\\.id = \"" pid "\"") { print c; exit }')
  [ -z "$client" ] && return 1
  input=$(pactl list sink-inputs | awk -v c="$client" '
    /^Sink Input #[0-9]+/ { i = $3; sub("#", "", i) }
    $0 ~ ("Client: " c "$") { print i; exit }')
  [ -z "$input" ] && return 1
  echo "$input"
}

MODULE=$(pactl load-module module-null-sink sink_name=amb_test \
  sink_properties=device.description=amb_test)
cleanup() {
  pactl unload-module "$MODULE" 2>/dev/null || true
}
trap cleanup EXIT

run_one() {
  local name=$1 env_extra=$2
  env $env_extra MJ3D_FPS_CAP=30 MJ3D_TRACE=1 "$BIN" >"$OUT/$name.log" 2>&1 &
  local pid=$!
  local input=""
  for _ in $(seq 1 60); do
    input=$(sink_input_of "$pid" || true)
    [ -n "$input" ] && break
    sleep 0.1
  done
  if [ -z "$input" ]; then echo "$name：找不到这个进程的音频流" >&2; kill "$pid"; return 1; fi
  pactl move-sink-input "$input" amb_test
  # 等发牌演完（洗牌声 + 53 张牌），环境声 3.2 s 淡入也早该完成
  sleep "$WAIT_SECS"
  parec --device=amb_test.monitor --format=float32le --rate=44100 --channels=2 \
    >"$OUT/$name.raw" 2>/dev/null &
  local rec=$!
  sleep "$REC_SECS"
  kill -INT "$rec" 2>/dev/null || true
  wait "$rec" 2>/dev/null || true
  kill "$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
  sleep 0.5
}

# `ON_ENV="MJ3D_AMB_LAYERS=insects,stream"` 可以量"去掉某一层"之后的声音
run_one amb_on "${ON_ENV:-}"
run_one amb_off "MJ3D_NO_AMBIENCE=1"
