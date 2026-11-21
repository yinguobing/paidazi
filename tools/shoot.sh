#!/usr/bin/env bash
# 一条命令拍一个镜头：起录 → 启动游戏 → 到时间停机。
#
#   tools/shoot.sh 01 02 04 05 06 07     # 拍指定的几段
#   tools/shoot.sh all                   # 全拍
#
# 需要 wf-recorder（`sudo apt install wf-recorder`）。它录的是**屏幕区域**，
# 所以游戏每次重启都不会打断录制（OBS 的窗口抓取在重启后要重新选窗口）。
# 声音必须显式给 monitor 源，否则录出来是哑的 —— 这是最容易翻车的一处。
#
# 为什么要"我起录"：每段的开关量都在环境变量里（加载时长、报听手牌、杠、重放），
# 这些只能通过重新启动进程生效，所以录制必须跟着启动一起开始。
set -euo pipefail
export PATH="$HOME/.cargo/bin:$PATH"

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
BIN="./target/release/majiang-app"
OUT="${SHOOT_DIR:-footage}"
SINK="${SHOOT_SINK:-$(pactl get-default-sink 2>/dev/null)}"
# 窗口：4:3、逻辑 1440x1080 → 物理 1920x1440（2560x1440 的屏幕上正好放下）
WIN_LOGICAL="${SHOOT_WIN:-1440x1080}"
WIN_POS="${SHOOT_POS:-0,0}"
WIN_PHYS="${SHOOT_PHYS:-1920x1440}"

mkdir -p "$OUT"

[[ -x "$BIN" ]] || { echo "先 cargo build --release -p majiang-app" >&2; exit 1; }
if ! command -v wf-recorder >/dev/null; then
  echo "没装 wf-recorder。装一下：sudo apt install wf-recorder" >&2
  echo "或者自己用 OBS 录，命令我打印在下面。" >&2
  NO_REC=1
else
  NO_REC=0
fi

# 每段的开关量与时长（秒）
shot_env() {
  case "$1" in
    01) echo "MJ3D_LOAD_HOLD=8"; echo 9 ;;                                   # 加载（含淡入）
    02) echo "MJ3D_MENU_CLICK=start"; echo 14 ;;                             # 入席 + 发牌
    04) echo "MJ3D_UI_DEMO=1 MJ3D_AUTOSTART=1 MJ3D_NO_DEAL=1 MJ3D_ANIM_SCALE=0.5"; echo 7 ;;
    05) echo "MJ3D_HAND=tenpai MJ3D_AUTOSTART=1"; echo 7 ;;
    06) echo "MJ3D_KONG_AT_START=1 MJ3D_AUTOSTART=1 MJ3D_ANIM_SCALE=0.6"; echo 7 ;;
    07) echo "MJ3D_AUTOSTART=1 MJ3D_REPLAY=${REPLAY:-footage/win.json} MJ3D_AI_DELAY_MS=0"; echo 22 ;;
    08) echo "MJ3D_AUTOSTART=1"; echo 3 ;;                                   # 只用来抓静帧
    *) echo ""; echo 0 ;;
  esac
}

shoot_one() {
  local id="$1"
  local envs dur
  envs=$(shot_env "$id" | sed -n 1p)
  dur=$(shot_env "$id" | sed -n 2p)
  [[ "$dur" == "0" ]] && { echo "跳过未知镜头 $id"; return; }

  local file="$OUT/$id-shot.mkv"
  local xdg
  xdg=$(mktemp -d)   # 每条 take 干净的音量/提示档位

  echo "==> $id（${dur}s）$( [[ -n "$envs" ]] && echo "· $envs" )"
  if [[ $NO_REC -eq 1 ]]; then
    echo "    wf-recorder -f $file -r 60 -a ${SINK}.monitor -g ${WIN_POS%%,*},${WIN_POS##*,} ${WIN_PHYS}"
    echo "    XDG_CONFIG_HOME=$xdg MJ3D_REC=1 MJ3D_WINDOW=$WIN_LOGICAL MJ3D_WINDOW_POS=$WIN_POS $envs $BIN"
    return
  fi

  set +e
  wf-recorder -f "$file" -r 60 -a "${SINK}.monitor" -g "${WIN_POS%%,*},${WIN_POS##*,} ${WIN_PHYS}" &
  local rec_pid=$!
  sleep 1                       # 让录制先跑起来（不然会漏掉开局的近景）
  env XDG_CONFIG_HOME="$xdg" MJ3D_REC=1 MJ3D_WINDOW="$WIN_LOGICAL" MJ3D_WINDOW_POS="$WIN_POS" \
      MJ3D_FPS_CAP=60 $envs "$BIN" >/dev/null 2>&1
  sleep 1                       # 多录一秒尾巴，剪的时候好对齐
  kill -INT "$rec_pid" 2>/dev/null
  wait "$rec_pid" 2>/dev/null
  set -e
  echo "    $file（$(du -h "$file" | cut -f1)）"
}

ids=("$@")
[[ "${1:-}" == "all" ]] && ids=(01 02 04 05 06 07 08)
for id in "${ids[@]}"; do shoot_one "$id"; done

echo
echo "拍完记得体检：tools/check-footage.sh $OUT/*-shot.mkv"
