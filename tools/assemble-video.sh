#!/usr/bin/env bash
# 把录好的素材剪成 48 秒竖屏母片（顺带出落地页那支 6 秒循环）。
#
#   tools/assemble-video.sh footage/            # 出 footage/out/majiang-48s.mp4
#   tools/assemble-video.sh footage/ --loop     # 只出 6 秒循环
#
# 依赖：ffmpeg（带 libass、libx264）、系统里的思源/Noto CJK 字体。
#
# 目录约定（帧号/时长都写在下面的时间线里）：
#   footage/01-loading.mkv   加载界面 8 秒
#   footage/02-entry.mkv     入席 + 发牌 12 秒（一条素材两个镜头）
#   footage/04-plates.mkv    桌心机关 6 秒
#   footage/05-declare.mkv   报听 6 秒
#   footage/06-kong.mkv      杠近景 6 秒
#   footage/07-win.mkv       胡牌/结算 20 秒
#   footage/08-plates.png    名牌静帧（MJ3D_SHOT 抓的）
#
# 画布：1080x1920；画面区 1080x1350（4:5）贴在上面，下面 510 px 留给字幕。
set -euo pipefail

DIR="${1:?用法：tools/assemble-video.sh footage/ [--loop]}"
LOOP_ONLY=0
[[ "${2:-}" == "--loop" ]] && LOOP_ONLY=1
mkdir -p "$DIR/out"
OUT="$(cd "$DIR/out" && pwd)"   # concat 列表里要绝对路径，否则会按列表所在目录再拼一次

W=1080
H=1920
PLATE_H=1350          # 画面区高度（4:5）
FONT_NAME="Noto Sans CJK SC"
FONT_DIR="/usr/share/fonts/opentype/noto"
BG="0x12211a"         # 跟台呢一个色系，垫在画面四周
SUB_SIZE=52

need() { [[ -f "$1" ]] || { echo "缺素材：$1" >&2; return 1; }; }

# 一段素材 → 1080x1350 的画面（按 shot 决定怎么裁）
#   crop=center|left|square   center: 4:5 中心裁；left: 4:5 左边对齐（保住左上角 HUD）；
#                             square: 1:1 中心裁（特写）
plate() {
  local src="$1" start="$2" dur="$3" crop="$4" out="$5"
  # 素材不够长就当场告诉人（录短了是常事，别等拼接完才发现少 10 秒）
  local avail
  avail=$(ffprobe -v error -show_entries format=duration -of default=nw=1:nk=1 "$src" 2>/dev/null | head -1)
  local need
  need=$(awk -v s="$start" -v d="$dur" 'BEGIN{printf "%.2f", s + d}')
  if awk -v a="${avail:-0}" -v n="$need" 'BEGIN{exit !(a + 0.05 < n)}'; then
    echo "    ⚠ $(basename "$src") 只有 ${avail}s，要取到 ${need}s —— 这一段会短" >&2
    dur=$(awk -v a="${avail:-0}" -v s="$start" 'BEGIN{d = a - s; printf "%.2f", (d > 0.1 ? d : 0.1)}')
  fi
  local filter
  case "$crop" in
    left)   filter="crop=iw*0.78:ih*0.78:0:0" ;;
    square) filter="crop=ih*1:ih*1:(iw-ih)/2:0" ;;
    *)      filter="crop=iw*0.8:ih:iw*0.1:0" ;;
  esac
  ffmpeg -y -hide_banner -v error -ss "$start" -t "$dur" -i "$src" \
    -vf "${filter},scale=${W}:${PLATE_H}:flags=lanczos,fps=30,setsar=1" \
    -an -c:v libx264 -crf 15 -preset medium -pix_fmt yuv420p "$out"
  # 同一段的声音：没有音轨就垫静音，保证每段音频时长跟画面一致
  local aout="${out%.mp4}.m4a"
  local has_audio
  has_audio=$(ffprobe -v error -select_streams a -show_entries stream=index -of csv=p=0 "$src" | wc -l)
  if [[ "$has_audio" -gt 0 ]]; then
    ffmpeg -y -hide_banner -v error -ss "$start" -t "$dur" -i "$src" \
      -vn -af "apad" -t "$dur" -c:a aac -b:a 192k "$aout"
  else
    ffmpeg -y -hide_banner -v error -f lavfi -i "anullsrc=r=48000:cl=stereo" -t "$dur" \
      -c:a aac -b:a 192k "$aout"
  fi
}

# 拼装：每段都是 1080x1350 的无声画面，统一 pad 到 1080x1920
concat_all() {
  local list="$1"
  ffmpeg -y -hide_banner -v error -f concat -safe 0 -i "$list" \
    -vf "pad=${W}:${H}:0:60:color=${BG},fps=30" \
    -c:v libx264 -crf 16 -preset medium -pix_fmt yuv420p "$OUT/_silent.mp4"
}

if [[ $LOOP_ONLY -eq 0 ]]; then
  need "$DIR/02-entry.mkv"
  echo "==> 6 秒循环（落地页）"
  plate "$DIR/02-entry.mkv" 0.6 6 center "$OUT/_loop.mp4"
  ffmpeg -y -hide_banner -v error -i "$OUT/_loop.mp4" -an \
    -c:v libx264 -crf 20 -preset slow -pix_fmt yuv420p -movflags +faststart "$OUT/loop-6s.mp4"
  echo "    $OUT/loop-6s.mp4（$(du -h "$OUT/loop-6s.mp4" | cut -f1)）"

  echo "==> 母片分段"
  need "$DIR/01-loading.mkv"; plate "$DIR/01-loading.mkv" 4.0 4 square "$OUT/p01.mp4"
  need "$DIR/02-entry.mkv"
  plate "$DIR/02-entry.mkv" 0.6 5 center "$OUT/p02.mp4"     # 入席
  plate "$DIR/02-entry.mkv" 5.6 4 center "$OUT/p03.mp4"     # 发牌
  need "$DIR/04-plates.mkv";  plate "$DIR/04-plates.mkv" 0.5 6 square "$OUT/p04.mp4"
  need "$DIR/05-declare.mkv"; plate "$DIR/05-declare.mkv" 0.5 5 left  "$OUT/p05.mp4"
  need "$DIR/06-kong.mkv";    plate "$DIR/06-kong.mkv"  0.4 5 square "$OUT/p06.mp4"
  need "$DIR/07-win.mkv";     plate "$DIR/07-win.mkv"  12.0 6 center "$OUT/p07.mp4"
  # 08：静帧做三次 1.5 秒局部推拉（zoompan）
  if [[ -f "$DIR/08-plates.png" ]]; then
    ffmpeg -y -hide_banner -v error -loop 1 -t 6.5 -i "$DIR/08-plates.png" \
      -vf "crop=iw*0.55:ih*0.55,scale=${W}:${PLATE_H},fps=30,zoompan=z='1.02+0.02*sin(on/30)':d=1:s=${W}x${PLATE_H},fps=30" \
      -r 30 -an -c:v libx264 -crf 16 -preset medium -pix_fmt yuv420p "$OUT/p08.mp4"
  else
    echo "    （没有 08-plates.png，跳过名牌段）"
    ffmpeg -y -hide_banner -v error -f lavfi -i "color=c=${BG}:s=${W}x${PLATE_H}:d=6" \
      -c:v libx264 -crf 16 -preset medium -pix_fmt yuv420p "$OUT/p08.mp4"
  fi
  # 09–10：黑底字卡
  ffmpeg -y -hide_banner -v error -f lavfi -i "color=c=black:s=${W}x${PLATE_H}:r=30:d=7" \
    -r 30 -c:v libx264 -crf 16 -preset medium -pix_fmt yuv420p "$OUT/p09.mp4"

  : > "$OUT/_list.txt"
  for p in p01 p02 p03 p04 p05 p06 p07 p08 p09; do
    echo "file '$OUT/$p.mp4'" >> "$OUT/_list.txt"
  done
  echo "==> 拼接"
  concat_all "$OUT/_list.txt"

  # 字幕：时间轴跟上面每段的时长对齐（单位秒）
  SRT="$OUT/subtitles.srt"
  if [[ ! -f "$SRT" ]]; then
    cat > "$SRT" <<'SRT'
1
00:00:00,600 --> 00:00:04,000
一个人，七天

2
00:00:04,500 --> 00:00:09,000
一张能坐下来的牌桌

3
00:00:09,200 --> 00:00:13,000
牌是真发的

4
00:00:13,500 --> 00:00:19,000
台呢开了一扇窗

5
00:00:19,500 --> 00:00:24,000
报听之后，摸什么打什么

6
00:00:29,500 --> 00:00:35,000
胡了，把牌推倒给你看

7
00:00:35,500 --> 00:00:37,000
老炮：见碰就碰，报听最早

8
00:00:37,000 --> 00:00:38,500
老陈：不碰不杠，能卡就卡

9
00:00:38,500 --> 00:00:40,000
苏苏：算得最清，嘴上装弱

10
00:00:41,500 --> 00:00:45,000
规则引擎 563 手回归，一个字节都不能差

11
00:00:45,500 --> 00:00:48,000
要个包，加微信
SRT
  fi

  echo "==> 混音（每段素材自己的声音，按同样时间线对齐）"
  : > "$OUT/_alist.txt"
  for p in p01 p02 p03 p04 p05 p06 p07 p08 p09; do
    [[ -f "$OUT/$p.m4a" ]] && echo "file '$OUT/$p.m4a'" >> "$OUT/_alist.txt"
    [[ -f "$OUT/$p.m4a" ]] || echo "file '$OUT/$p.m4a'" >> "$OUT/_alist.txt"
  done
  # 缺音频的段用静音补（p08/p09 是静帧/字卡，本来就没声音）
  for p in p01 p02 p03 p04 p05 p06 p07 p08 p09; do
    [[ -f "$OUT/$p.m4a" ]] && continue
    d=$(ffprobe -v error -show_entries format=duration -of default=nw=1:nk=1 "$OUT/$p.mp4" | head -1)
    ffmpeg -y -hide_banner -v error -f lavfi -i "anullsrc=r=48000:cl=stereo" -t "${d:-1}" \
      -c:a aac -b:a 192k "$OUT/$p.m4a"
  done
  : > "$OUT/_alist.txt"
  for p in p01 p02 p03 p04 p05 p06 p07 p08 p09; do
    echo "file '$OUT/$p.m4a'" >> "$OUT/_alist.txt"
  done
  ffmpeg -y -hide_banner -v error -f concat -safe 0 -i "$OUT/_alist.txt" -c:a aac -b:a 192k "$OUT/_audio.m4a"

  echo "==> 烧字幕"
  ffmpeg -y -hide_banner -v error -i "$OUT/_silent.mp4" \
    -vf "subtitles=${SRT}:fontsdir=${FONT_DIR}:force_style='FontName=${FONT_NAME},FontSize=${SUB_SIZE},PrimaryColour=&H00F5F0E6,OutlineColour=&H00121A16,BorderStyle=1,Outline=2,Shadow=0,Alignment=2,MarginV=90'" \
    -c:v libx264 -crf 16 -preset medium -pix_fmt yuv420p -movflags +faststart "$OUT/majiang-48s-silent.mp4"

  echo "==> 合成（画面 + 声音）"
  ffmpeg -y -hide_banner -v error -i "$OUT/majiang-48s-silent.mp4" -i "$OUT/_audio.m4a" \
    -c:v copy -c:a aac -b:a 192k -shortest -movflags +faststart "$OUT/majiang-48s.mp4"

  echo
  echo "==> 完成"
  ffprobe -v error -show_entries format=duration -of default=nw=1:nk=1 "$OUT/majiang-48s-silent.mp4" \
    | awk '{printf "   majiang-48s-silent.mp4  %.1f 秒\n", $1}'
  echo "   无声母片 majiang-48s-silent.mp4 / 有声母片 majiang-48s.mp4（每段素材自己的声音）"
  echo "   字幕文本在 $OUT/subtitles.srt，改文字不用重剪画面：重跑本脚本即可"
fi
