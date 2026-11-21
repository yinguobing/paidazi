#!/usr/bin/env bash
# 把整屏录制裁成"只要游戏画面"，输出 4:3 的 mp4 到 footage/final/。
#
#   tools/crop-takes.sh [素材目录，默认 footage]
#
# 不烧字幕、不拼接 —— 剪辑台的事。
set -euo pipefail
export PATH="$HOME/.cargo/bin:$PATH"
cd "$(dirname "$0")/.."

SRC="${1:-footage}"
OUT="$SRC/final"
mkdir -p "$OUT"

shopt -s nullglob
files=("$SRC"/[0-9][0-9]-*.mkv)
[[ ${#files[@]} -gt 0 ]] || { echo "没找到 $SRC/NN-*.mkv" >&2; exit 1; }

for f in "${files[@]}"; do
  base=$(basename "$f" .mkv)
  dur=$(ffprobe -v error -show_entries format=duration -of default=nw=1:nk=1 "$f" | head -1)
  # 一帧可能还是黑的（开头/加载），试几个时间点，取第一个认出台呢的
  geom=""
  for frac in 0.35 0.5 0.65 0.2 0.8; do
    at=$(awk -v d="${dur:-3}" -v f="$frac" 'BEGIN{printf "%.2f", d*f}')
    tmp=$(mktemp --suffix=.png)
    ffmpeg -y -v error -ss "$at" -i "$f" -frames:v 1 "$tmp" || { rm -f "$tmp"; continue; }
    g=$(uv run --with pillow --with numpy python tools/table-bbox.py "$tmp")
    rm -f "$tmp"
    # 检测成功时窗口宽度 >= 1280；退化的 0 0 1920 1440 是"没找到"
    set -- $g
    if [[ "$3" -ge 1280 && "$1" -ne 0 || "$3" -ge 1280 ]]; then geom="$g"; break; fi
  done
  [[ -n "$geom" ]] || { echo "✗ $base 认不出台呢，跳过"; continue; }
  read -r cx cy cw ch <<<"$geom"
  ffmpeg -y -hide_banner -v error -i "$f" -vf "crop=${cw}:${ch}:${cx}:${cy}" \
    -c:v libx264 -preset medium -crf 16 -c:a copy -movflags +faststart "$OUT/$base.mp4"
  echo "  $base → $OUT/$base.mp4（${cw}x${ch} @ ${cx},${cy}）"
  rm -f "$tmp"
done

echo
echo "体检：tools/check-footage.sh $OUT/*.mp4"
