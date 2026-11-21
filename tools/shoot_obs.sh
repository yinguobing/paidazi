#!/usr/bin/env bash
# 用 OBS（obs-websocket）逐镜头拍摄：起录 → 启动镜头 → 停录 → 归档。
#
#   tools/shoot_obs.sh 06        # 拍一段
#   tools/shoot_obs.sh all       # 全拍
#
# 前提：OBS 开着、obs-websocket 已启用（127.0.0.1:4455），画布设成 1920x1440，
# 场景里有一个「屏幕采集(PipeWire)」覆盖游戏窗口（窗口钉在左上角，逻辑 1440x1080
# = 物理 1920x1440）。声音由 OBS 自己录（桌面音频），不需要另外配。
set -euo pipefail
export PATH="$HOME/.cargo/bin:$PATH"
cd "$(dirname "$0")/.."

OUT="${SHOOT_DIR:-footage}"
WIN="${SHOOT_WIN:-1440x1080}"
POS="${SHOOT_POS:-0,0}"
BIN="./target/release/majiang-app"
REC_DIR="/data/videos/obs-recordings"
OBS="uv run --with websockets python tools/obs_ctl.py"

mkdir -p "$OUT"
[[ -x "$BIN" ]] || { echo "先 cargo build --release -p majiang-app" >&2; exit 1; }

shot_spec() {
  case "$1" in
    01) echo "MJ3D_LOAD_HOLD=8|10" ;;
    02) echo "MJ3D_MENU_CLICK=start|14" ;;
    04) echo "MJ3D_UI_DEMO=1 MJ3D_AUTOSTART=1 MJ3D_NO_DEAL=1 MJ3D_ANIM_SCALE=0.5|7" ;;
    05) echo "MJ3D_HAND=tenpai MJ3D_AUTOSTART=1|7" ;;
    06) echo "MJ3D_KONG_AT_START=1 MJ3D_AUTOSTART=1 MJ3D_ANIM_SCALE=0.6|7" ;;
    07) echo "MJ3D_AUTOSTART=1 MJ3D_REPLAY=${REPLAY:-$OUT/win.json}|22" ;;
    *)  echo "|0" ;;
  esac
}

shoot_one() {
  local id="$1" spec envs secs dir out
  spec=$(shot_spec "$id"); envs="${spec%|*}"; secs="${spec##*|}"
  [[ "$secs" == "0" ]] && { echo "跳过未知镜头 $id"; return; }
  dir=$(mktemp -d)
  echo "==> $id（${secs}s）$([[ -n "$envs" ]] && echo "· $envs")"

  $OBS start >/dev/null
  sleep 0.6
  env XDG_CONFIG_HOME="$dir" MJ3D_REC=1 MJ3D_WINDOW="$WIN" MJ3D_WINDOW_POS="$POS" \
      MJ3D_FPS_CAP=60 $envs "$BIN" >/dev/null 2>&1 &
  local app=$!
  sleep "$secs"
  kill -9 "$app" 2>/dev/null || true
  wait "$app" 2>/dev/null || true
  sleep 0.4
  out=$($OBS stop | sed -n 's/^FILE=//p' | head -1)
  # OBS 的 StopRecord 返回时文件可能还没收尾（mkv 的 cues 没写完 → 时长读不出来、
  # 播放会"提前结束"）。等它能读出时长再搬走。
  for _ in $(seq 1 20); do
    dur=$(ffprobe -v error -show_entries format=duration -of default=nw=1:nk=1 "$out" 2>/dev/null | head -1)
    [[ "$dur" != "N/A" && -n "$dur" ]] && break
    sleep 0.3
  done
  [[ -n "$out" && -f "$out" ]] || { echo "    ✗ 没拿到录制文件" >&2; return 1; }
  mv "$out" "$OUT/$id-shot.mkv"
  echo "    $OUT/$id-shot.mkv（$(du -h "$OUT/$id-shot.mkv" | cut -f1)）"
}

ids=("$@")
[[ "${1:-}" == "all" ]] && ids=(01 02 04 05 06 07)
for id in "${ids[@]}"; do shoot_one "$id"; done

echo
echo "体检：tools/check-footage.sh $OUT/*-shot.mkv"
