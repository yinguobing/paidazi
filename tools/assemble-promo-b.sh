#!/usr/bin/env bash
# 宣传片 B（20 秒竖屏拼剪）的组接：把 footage/pm/ 里的 take 拼成成片。
#
#   tools/assemble-promo-b.sh
#
# 时间线写在下面的 CUTS 里，和 footage/promo-b/spine.md 一一对应 —— 声音先定，
# 画面按表贴（声音那边改一句，这里的时间也得跟着改）。
#
# 画布 1080×1920：上半 1080×1350（4:5）是画面，下半 570 px 是字幕区。
set -euo pipefail
cd "$(dirname "$0")/.."

DIR=footage/pm
OUT=footage/promo-b/out
ABS="$(cd "$(dirname "$0")/.." && pwd)/$OUT"   # concat 表里要绝对路径
W=1080
H=1920
PLATE_H=1350
FONT="Noto Sans CJK SC"
mkdir -p "$OUT"

need() { [[ -f "$1" ]] || { echo "缺素材：$1" >&2; exit 1; }; }

# 一段 take → 1080×1350 的画面。素材不够长就**放慢**填满，不是冻一帧
# （冻帧在成片里一眼能看出来是"卡住了"）。
plate() {
  local src="$1" start="$2" dur="$3" crop="$4" out="$5"
  local avail
  avail=$(ffprobe -v error -show_entries format=duration -of default=nw=1:nk=1 "$src")
  local room
  room=$(awk -v a="$avail" -v s="$start" 'BEGIN{printf "%.3f", a - s}')
  local pts=""
  if awk -v r="$room" -v d="$dur" 'BEGIN{exit !(r < d - 0.02)}'; then
    # 慢放到正好填满（最多放到 0.35 倍，再短就只好冻住尾巴）
    local ratio
    ratio=$(awk -v d="$dur" -v r="$room" 'BEGIN{printf "%.3f", d / r}')
    if awk -v x="$ratio" 'BEGIN{exit !(x > 2.85)}'; then ratio=2.85; fi
    pts=",setpts=${ratio}*PTS"
    echo "    ⚠ $(basename "$src") 只剩 ${room}s，要 ${dur}s —— 放慢 ${ratio} 倍" >&2
  fi
  ffmpeg -y -hide_banner -v error -ss "$start" -t "$dur" -i "$src" \
    -vf "${crop}${pts},scale=${W}:${PLATE_H}:flags=lanczos,fps=30,setsar=1" \
    -an -c:v libx264 -crf 16 -preset medium -pix_fmt yuv420p "$out"
}

# 静帧做推拉（顶视那张）
still() {
  local src="$1" dur="$2" out="$3"
  ffmpeg -y -hide_banner -v error -loop 1 -t "$dur" -i "$src" \
    -vf "crop=iw*0.62:ih*0.62,scale=${W}:${PLATE_H},fps=30,\
zoompan=z='1.03+0.035*on/${dur}/30':d=1:s=${W}x${PLATE_H}:fps=30,setsar=1" \
    -an -c:v libx264 -crf 16 -preset medium -pix_fmt yuv420p "$out"
}

# —— 时间线（秒）。跟 footage/promo-b/spine.md 对齐
need $DIR/1-deal.mp4;  plate $DIR/1-deal.mp4 0.40 2.20 "crop=iw*0.6:ih:iw*0.2:0"  "$OUT/a.mp4"
need $DIR/1-deal.mp4;  plate $DIR/1-deal.mp4 3.00 2.40 "crop=iw*0.6:ih:iw*0.2:0"  "$OUT/b.mp4"
need $DIR/2-play.mp4;  plate $DIR/2-play.mp4 1.00 2.80 "crop=iw*0.6:ih:iw*0.2:0"  "$OUT/c.mp4"
need $DIR/4-fly.mp4;   plate $DIR/4-fly.mp4  0.00 2.00 "crop=iw*0.72:ih:iw*0.14:0" "$OUT/d.mp4"
need $DIR/4-fly.mp4;   plate $DIR/4-fly.mp4  1.90 4.00 "crop=iw*0.72:ih:iw*0.14:0" "$OUT/e.mp4"
need $DIR/5-win.mp4;   plate $DIR/5-win.mp4  1.20 4.00 "crop=iw*0.6:ih:iw*0.2:0"  "$OUT/f.mp4"
still footage/promo/frames/D-顶视.png 3.00 "$OUT/g1.mp4"

# 落版：黑底「牌搭子」+ 一行小字
ffmpeg -y -hide_banner -v error -f lavfi -i "color=c=0x12211a:s=${W}x${PLATE_H}:r=30:d=2.6" \
  -vf "drawtext=font='${FONT}':text='牌搭子':fontsize=96:fontcolor=0xF5F0E6:x=(w-text_w)/2:y=(h-text_h)/2-40,\
drawtext=font='${FONT}':text='三个人，等你坐下':fontsize=40:fontcolor=0xB9D8C4:x=(w-text_w)/2:y=(h-text_h)/2+90" \
  -r 30 -c:v libx264 -crf 16 -preset medium -pix_fmt yuv420p "$OUT/g2.mp4"
# 顶视那 3 秒和落版 2.6 秒都归到「17.40–20.00」这一拍：先顶视 1.4，再落版
ffmpeg -y -hide_banner -v error -ss 0 -t 1.4 -i "$OUT/g1.mp4" -c:v libx264 -crf 16 -preset medium -pix_fmt yuv420p "$OUT/g.mp4"

: > "$OUT/_list.txt"
for p in a b c d e f g g2; do echo "file '$ABS/$p.mp4'" >> "$OUT/_list.txt"; done

ffmpeg -y -hide_banner -v error -f concat -safe 0 -i "$OUT/_list.txt" \
  -vf "pad=${W}:${H}:0:60:color=0x12211a,fps=30,ass=footage/promo-b/spine.ass" \
  -c:v libx264 -crf 17 -preset medium -pix_fmt yuv420p "$OUT/_video.mp4"
ffmpeg -y -hide_banner -v error -i "$OUT/_video.mp4" -i footage/promo-b/spine.wav \
  -c:v copy -c:a aac -b:a 192k -shortest -movflags +faststart "$OUT/promo-b.mp4"

echo
ffprobe -v error -show_entries format=duration -of default=nw=1:nk=1 "$OUT/promo-b.mp4" \
  | awk '{printf "  footage/promo-b/out/promo-b.mp4  %.2f 秒\n", $1}'
