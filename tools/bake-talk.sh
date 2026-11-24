#!/usr/bin/env bash
# 烘「牌搭子」的预录台词：调 DeepSeek TTS → WAV → ogg → 清单。
#
#   tools/bake-talk.sh                 # 全流程（要 DEEPSEEK_API_KEY）
#   tools/bake-talk.sh --skip-bake     # 只重转 ogg + 重写清单（/tmp/mj3d-talk 还有 wav）
#
# 为什么要烘：家里那台电脑不会有 API key，也可能没网。每类节拍留两句现成的、
# 跟联网时同一个音色的台词，出厂就有声音。台词本身在
# `crates/majiang-talk/src/persona.rs` 的 `SEATS[*].lines` 里 —— 这里不重复一遍。
#
# 产物：
#   assets/talk/<座位>-<节拍>-<序号>.ogg
#   crates/majiang-app/src/talk_manifest.rs（座位/节拍/路径/时长）
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TMP="${MJ3D_TALK_TMP:-/tmp/mj3d-talk}"
OUT="$ROOT/assets/talk"
MAN="$ROOT/crates/majiang-app/src/talk_manifest.rs"
SKIP_BAKE="${1:-}"

if [ "$SKIP_BAKE" != "--skip-bake" ]; then
  : "${DEEPSEEK_API_KEY:?要么给 DEEPSEEK_API_KEY，要么加 --skip-bake（复用 /tmp 里的 wav）}"
  rm -rf "$TMP"
  ( cd "$ROOT" && cargo run --release -q -p majiang-talk --example bake -- "$TMP" )
fi

mkdir -p "$OUT"
rm -f "$OUT"/*.ogg
# 每条都要：去首尾静音 → 陈老师那份放慢 10% → ogg。
# 去静音是必须的：DeepSeek 每条前后各带 ~0.15 s 空白，留着节奏会被撑开。
# 放慢也在这一步做掉，运行时就不用 `with_speed` 了（三把嗓子都按原速播）。
for wav in "$TMP"/*.wav; do
  base="$(basename "$wav" .wav)"
  seat="$(echo "$base" | cut -d- -f1)"
  trimmed="/tmp/talk-trim.wav"
  # **分三步**：整条链里 `apad` 后面接 `areverse` 会把整段变成静音（实测 peak=0）。
  # 1) 剪首尾静音  2) 补前后留白  3) 淡入淡出
  ffmpeg -y -v error -i "$wav" \
    -af "silenceremove=start_periods=1:start_threshold=-40dB,areverse,silenceremove=start_periods=1:start_threshold=-40dB,areverse" \
    -ar 24000 -ac 1 /tmp/talk-t1.wav
  ffmpeg -y -v error -i /tmp/talk-t1.wav \
    -af "adelay=35|35,apad=pad_dur=0.10" -ar 24000 -ac 1 /tmp/talk-t2.wav
  ffmpeg -y -v error -i /tmp/talk-t2.wav \
    -af "afade=t=in:d=0.006,areverse,afade=t=in:d=0.006,areverse" -ar 24000 -ac 1 "$trimmed"
  # 1 = 老炮（tide 原声）、2 = 苏苏（stella 原声）：都不变调不变速。
  # 3 = 陈老师不在这条流程里 —— 他的短评是 qwen3 烘的（tools/bake-talk-chen.py）。
  sox "$trimmed" "$OUT/$base.ogg" rate -v 24000
done

{
  echo '//! 预录台词清单：座位 / 节拍 / 文件 / 时长。'
  echo '//!'
  echo '//! **别手改**：生成工具是 `tools/bake-talk.sh`（台词在'
  echo '//! `majiang-talk/src/persona.rs` 的 `SEATS[*].lines`）。'
  echo '//!'
  echo '//! 时长是**原始**时长；老陈的 0.9 倍速在播放时再折，别在这里预先除。'
  echo ''
  echo 'pub struct Take {'
  echo '    pub seat: usize,'
  echo '    pub kind: &'\''static str,'
  echo '    pub file: &'\''static str,'
  echo '    pub seconds: f32,'
  echo '}'
  echo ''
  # 一条一行、由脚本对齐；rustfmt 会把它拆成几百行，跳过这个文件
  echo '#[rustfmt::skip]'
  echo 'pub const TAKES: &[Take] = &['
  for wav in $(ls "$TMP"/*.wav | sort -t/ -k2 -V); do
    base="$(basename "$wav" .wav)"
    seat="$(echo "$base" | cut -d- -f1)"
    kind="$(echo "$base" | cut -d- -f2)"
    secs="$(ffprobe -v error -show_entries format=duration -of csv=p=0 "$OUT/$base.ogg")"
    # 两位小数：CLIPPY 会拦 `1.880000`（float has excessive precision）
    secs="$(printf '%.2f' "$secs")"
    printf '    Take { seat: %s, kind: "%s", file: "talk/%s.ogg", seconds: %s },\n' \
      "$seat" "$kind" "$base" "$secs"
  done
  echo '];'
} > "$MAN"

echo "→ $OUT（$(ls "$OUT"/*.ogg | wc -l) 条，$(du -sh "$OUT" | cut -f1)）"
echo "→ $MAN（$(grep -c 'Take {' "$MAN") 行）"
