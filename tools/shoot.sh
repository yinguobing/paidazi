#!/usr/bin/env bash
# 一条命令拍一个镜头：引擎把帧直接 pipe 给 ffmpeg，声音用 parec 同步录。
#
#   tools/shoot.sh 06            # 只拍 06
#   tools/shoot.sh all           # 全拍（01 02 04 05 06 07；08 是静帧）
#
# 为什么不用录屏工具：
#   - wf-recorder 在本机不可用（compositor 不支持 wlr-screencopy）；
#   - OBS 的窗口抓取在游戏重启后要重新选窗口，而且要走一次 portal 授权；
#   - 引擎**裸读回**实测能跑满 60fps（瓶颈只是 PNG 编码，pipe 掉就没了）。
# 所以：画面从引擎里 pipe 出来（`MJ3D_PIPE`），声音用 parec 抓 monitor，
# 两边都从"第一帧写入"那一刻开始对齐。
set -euo pipefail
export PATH="$HOME/.cargo/bin:$PATH"

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
BIN="./target/release/majiang-app"
OUT="${SHOOT_DIR:-footage}"
WIN="${SHOOT_WIN:-1440x1080}"
POS="${SHOOT_POS:-0,0}"
SINK="${SHOOT_SINK:-$(pactl get-default-sink 2>/dev/null)}"

mkdir -p "$OUT"
[[ -x "$BIN" ]] || { echo "先 cargo build --release -p majiang-app" >&2; exit 1; }

# 每段：环境变量 + 秒数（帧数 = 秒 × 60）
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
  local id="$1" spec envs secs frames log dir
  spec=$(shot_spec "$id")
  envs="${spec%|*}"
  secs="${spec##*|}"
  [[ "$secs" == "0" ]] && { echo "跳过未知镜头 $id"; return; }
  frames=$((secs * 60))

  local mp4="$OUT/$id-shot.mp4" wav="$OUT/$id-shot.wav" mkv="$OUT/$id-shot.mkv"
  log=$(mktemp)
  dir=$(mktemp -d)   # 每条 take 干净的音量/提示档位

  echo "==> $id（${secs}s / ${frames} 帧）$([[ -n "$envs" ]] && echo "· $envs")"

  # 画面：引擎 pipe → ffmpeg；拍满 frames 帧后自己退出
  env XDG_CONFIG_HOME="$dir" MJ3D_REC=1 MJ3D_WINDOW="$WIN" MJ3D_WINDOW_POS="$POS" \
      MJ3D_FPS_CAP=60 MJ3D_PIPE="$mp4" MJ3D_PIPE_FRAMES="$frames" $envs \
      "$BIN" >"$log" 2>&1 &
  local app=$!

  # 等"第一帧已写入"，这时候开始录音，两边才对得齐
  local started=0
  for _ in $(seq 1 600); do
    if grep -q "录制开始：第一帧已写入" "$log" 2>/dev/null; then started=1; break; fi
    if ! kill -0 "$app" 2>/dev/null; then break; fi
    sleep 0.05
  done

  local rec=""
  if [[ $started -eq 1 && -n "$SINK" ]]; then
    parec --format=s16le --rate=48000 --channels=2 --device="${SINK}.monitor" >"$wav" 2>/dev/null &
    rec=$!
  fi

  wait "$app" 2>/dev/null || true
  [[ -n "$rec" ]] && { sleep 0.2; kill "$rec" 2>/dev/null || true; wait "$rec" 2>/dev/null || true; }

  # 画面 + 声音合成一个 mkv（声音没有就出无声的）
  if [[ -s "$wav" ]]; then
    ffmpeg -y -hide_banner -v error -i "$mp4" -f s16le -ar 48000 -ac 2 -i "$wav" \
      -c:v copy -c:a aac -b:a 192k -shortest "$mkv" && rm -f "$mp4" "$wav"
  else
    echo "    （没录到声音，出无声版本）"
    mv "$mp4" "$mkv"
  fi
  echo "    $mkv（$(du -h "$mkv" | cut -f1)）"
  grep -E "录制管道：写完" "$log" | tail -1 || true
}

ids=("$@")
[[ "${1:-}" == "all" ]] && ids=(01 02 04 05 06 07)
for id in "${ids[@]}"; do shoot_one "$id"; done

echo
echo "体检：tools/check-footage.sh $OUT/*-shot.mkv"
echo "剪片：tools/assemble-video.sh $OUT/   （会按时间线取用）"
