#!/usr/bin/env bash
# 把念牌音统一到同一个响度。
#
# 为什么需要：这批音是 Qwen3-TTS 逐条生成的，实测 156 条的**平均电平从 -34.7 到 -19.9 dB**
# （差 15 dB），而落桌音效是 -18 dB —— 所以有的"碰"听不见、有的又还行。
# 光在混音里调总音量解决不了这个问题：越大声的那几条越吵，越小声的越听不清。
#
# 做法：逐条量出平均电平，补到目标电平；再用 limiter 保证峰值不超过 -1.5 dB。
# 幂等：已经在这个电平上的文件补 0 dB，重新跑一遍不会有变化。
#
# 用法：tools/normalize-voice.sh [目标平均电平dB，默认 -18]
set -euo pipefail
cd "$(dirname "$0")/.."

TARGET="${1:--18}"
PEAK_LIMIT="-1.5"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

measure() { # $1=文件  $2=mean|max
    ffmpeg -hide_banner -i "$1" -af volumedetect -f null /dev/null 2>&1 |
        grep "${2}_volume" | sed "s/.*${2}_volume: //;s/ dB//"
}

count=0
for f in assets/voice/*/*.ogg; do
    mean=$(measure "$f" mean)
    peak=$(measure "$f" max)
    # 补齐到目标电平，但别把峰值顶到限制线以上
    gain=$(python3 -c "
mean=float('$mean'); peak=float('$peak'); target=float('$TARGET'); limit=float('$PEAK_LIMIT')
print(round(min(target-mean, limit-peak), 2))")
    out="$tmp/$(basename "$f")"
    ffmpeg -hide_banner -loglevel error -y -i "$f" \
        -af "volume=${gain}dB,alimiter=limit=0.84:level=false" \
        -c:a libvorbis -q:a 6 "$out"
    mv "$out" "$f"
    count=$((count+1))
done

echo "归一化完成：$count 条，目标平均电平 ${TARGET} dB（峰值限 ${PEAK_LIMIT} dB）"

# 第二遍：只压峰值。alimiter 会放过一点瞬态（ogg 编码还会再抬一点），
# 实测有个别文件峰值摸到 -0.4 dB，离削波一步之遥 —— 这里按实测峰值再削一次。
guarded=0
for f in assets/voice/*/*.ogg; do
    peak=$(measure "$f" max)
    fix=$(python3 -c "
peak=float('$peak'); limit=float('$PEAK_LIMIT')
print(round(min(0.0, limit-peak), 2))")
    if python3 -c "import sys; sys.exit(0 if float('$fix') < -0.05 else 1)"; then
        ffmpeg -hide_banner -loglevel error -y -i "$f" -af "volume=${fix}dB" \
            -c:a libvorbis -q:a 6 "$tmp/$(basename "$f")"
        mv "$tmp/$(basename "$f")" "$f"
        guarded=$((guarded+1))
    fi
done
echo "峰值保险：又压了 $guarded 条"
for f in assets/voice/*/*.ogg; do measure "$f" mean; done | python3 -c "
import sys
v=sorted(float(x) for x in sys.stdin)
print('结果分布：min=%.1f median=%.1f max=%.1f' % (v[0], v[len(v)//2], v[-1]))"
