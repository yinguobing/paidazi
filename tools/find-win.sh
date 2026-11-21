#!/usr/bin/env bash
# 挑一局"自摸 + 有副露"的牌谱，给 07 胡牌镜头重放用。
#
#   tools/find-win.sh 8          # 最多试 8 个种子
#
# 为什么需要它：胡牌靠运气，自播几十局才有一次好看的自摸；而重放需要**确定性**，
# 所以必须先录成牌谱、之后每次都重放同一局，不能指望现场再摸出来。
set -euo pipefail
export PATH="$HOME/.cargo/bin:$PATH"
cd "$(dirname "$0")/.."
[[ -x ./target/release/majiang-app ]] || { echo "先 cargo build --release -p majiang-app" >&2; exit 1; }

N="${1:-8}"
mkdir -p footage
for i in $(seq 1 "$N"); do
  seed=$((i * 13 + 7))
  out="footage/win-$seed.json"
  log=$(mktemp)
  d=$(mktemp -d)
  XDG_CONFIG_HOME="$d" timeout 45 env MJ3D_SEED="$seed" MJ3D_AUTOSTART=1 MJ3D_AUTOPLAY=1 \
    MJ3D_AI_DELAY_MS=0 MJ3D_RECORD="$out" ./target/release/majiang-app >"$log" 2>&1 || true
  line=$(grep -oE "胡牌：座位 [0-9]+ (自摸|点炮)" "$log" | head -1 || true)
  melds=$(grep -oE "副露 [0-9]+" "$log" | head -1 || true)
  echo "种子 $seed：${line:-没打完}$([[ -n "$melds" ]] && echo " · $melds")"
  if [[ "$line" == *自摸* && -f "$out" ]]; then
    echo
    echo "选定：$out（重放用 MJ3D_REPLAY=$out）"
    exit 0
  fi
  rm -f "$out"
done
echo
echo "这 $N 次里没有自摸，加次数或换一批种子。" >&2
exit 1
