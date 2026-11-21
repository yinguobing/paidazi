#!/usr/bin/env bash
# 检查录回来的素材：分辨率、帧率、时长、**有没有声音**、有没有闪黑。
#
#   tools/check-footage.sh footage/*.mkv
#
# 为什么要有这个小工具：录制最容易翻车的三件事都不是"内容好不好"——
# 1. wf-recorder 默认不录声音（OBS 也常忘了勾桌面音频）→ 文件是哑的；
# 2. 窗口被缩放/换了分辨率 → 裁切坐标全废；
# 3. 材质重建偶尔闪一帧黑/白 → 剪的时候才发现。
set -euo pipefail

[[ $# -gt 0 ]] || { echo "用法：tools/check-footage.sh [--allow-silent] 素材1 [素材2 ...]" >&2; exit 1; }

# 落地页循环是**故意静音**的（浏览器自动播放也不给声音），检查时放它一马
ALLOW_SILENT=0
[[ "${1:-}" == "--allow-silent" ]] && { ALLOW_SILENT=1; shift; }

fail=0
RENDERED=""
for f in "$@"; do
  if [[ ! -f "$f" ]]; then
    echo "✗ 找不到 $f"
    fail=1
    continue
  fi
  vinfo=$(ffprobe -v error -select_streams v:0 \
    -show_entries stream=width,height,avg_frame_rate -of default=nw=1:nk=1 "$f")
  w=$(echo "$vinfo" | sed -n 1p)
  h=$(echo "$vinfo" | sed -n 2p)
  rawfps=$(echo "$vinfo" | sed -n 3p)
  fps=$(awk -v r="${rawfps:-0/1}" 'BEGIN { split(r, a, "/"); printf "%.2f", (a[2] > 0 ? a[1] / a[2] : 0) }')
  dur=$(ffprobe -v error -show_entries format=duration -of default=nw=1:nk=1 "$f" 2>/dev/null | head -1)
  # 有时 ffprobe 读不出时长（文件还没收尾）——别让 printf 炸掉，当成 0 报出来
  case "${dur:-}" in
    ""|N/A|nan) dur="0" ; echo "    ⚠ $(basename "$f") 读不出时长（文件可能没收尾）" >&2 ;;
  esac
  dur=$(printf '%.2f' "$dur" 2>/dev/null || echo 0)
  audio=$(ffprobe -v error -select_streams a -show_entries stream=index -of csv=p=0 "$f" | wc -l)

  # 音频电平：-inf 就是"有音轨但全是静音"，跟"没音轨"一样废
  level="—"
  if [[ "$audio" -gt 0 ]]; then
    level=$(ffmpeg -hide_banner -i "$f" -af volumedetect -f null - 2>&1 \
      | awk -F': ' '/mean_volume/{printf "%.1f dB", $2}' | head -1)
    [[ -n "$level" ]] || level="?"
  fi

  # 闪黑：>0.03 秒的全黑（一帧 = 0.016 秒，0.03 只抓"看得见的黑"）
  black=0
  if [[ "$(awk -v d="$dur" 'BEGIN{print (d > 0.05) ? 1 : 0}')" -eq 1 ]]; then
    black=$(ffmpeg -hide_banner -v info -i "$f" -vf blackdetect=d=0.03:pix_th=0.06 -f null - 2>&1 \
      | grep -c black_start || true)
  fi

  status="OK"
  if [[ "$audio" -eq 0 ]]; then
    [[ $ALLOW_SILENT -eq 1 ]] && status="OK · 静音（允许）" || status="✗ 没声音"
  fi
  if [[ "$audio" -gt 0 && "$level" == "-91.0 dB" ]]; then
    [[ $ALLOW_SILENT -eq 1 ]] && status="OK · 静音（允许）" || status="✗ 音轨静音"
  fi
  if [[ "$w" -lt 1080 ]]; then status="$status · 分辨率偏低"; fi
  if [[ "$black" -gt 0 ]]; then
    [[ "$status" == "OK" ]] && status="⚠"
    status="$status 闪黑 ${black} 处"
  fi
  # 只有 ✗ 才算失败（"OK · 静音（允许）"这类是提示）
  if [[ "$status" == ✗* ]]; then fail=1; fi

  line=$(printf '%-26s %sx%s @%sfps %6ss 音轨:%s(%s)  %s' \
    "$(basename "$f")" "$w" "$h" "$fps" "$dur" "$audio" "$level" "$status")
  echo "$line"
  RENDERED+="$line"$'\n' 
done

echo
if [[ $fail -ne 0 ]]; then
  echo "有问题，先别剪（上面带 ✗ 的）" >&2
  exit 1
fi
if grep -q "⚠" <<<"$RENDERED"; then
  echo "基本可用，但上面带 ⚠ 的几处要人眼过一遍。"
else
  echo "全部通过：分辨率、声音、无闪黑。"
fi
