#!/usr/bin/env python3
"""把**拖长**的念牌音压回统一时长，音高不动。

为什么需要（2026-11-26 用户："苏苏的念牌音也有问题，一万拖的很长"）：
念牌音用的是同一句短词，但不同音色/不同牌面，模型给的长度差很多 —— 实测
说话时长（去掉头尾静音）中位 0.42~0.59 秒，**最长的到 1.19 秒**（苏苏的某些牌）。
这不是"漂移"，是每个词的语气；提示词层面的 instruction 压不住（同一个词换措辞
能短 0.25 秒，换个词又长回去了）。

所以放到后处理：**超过 0.7 秒的，用 atempo 压到 0.7**（atempo 是保音高的时长
伸缩，不是重采样）。顺便重新归一化到 -18 dB。

用法：python3 tools/even-callouts.py [--limit 0.7] [--max-tempo 1.35]
"""
from __future__ import annotations

import argparse
import glob
import io
import os
import re
import subprocess
import wave

import numpy as np


def speech_seconds(path: str) -> float:
    """有效说话时长（去掉头尾静音）。带 0.135 秒的引子/尾巴不影响这个数。"""
    out = subprocess.run(
        ["ffmpeg", "-hide_banner", "-loglevel", "error", "-i", path,
         "-ar", "24000", "-ac", "1", "-f", "wav", "-"],
        capture_output=True,
    ).stdout
    with wave.open(io.BytesIO(out)) as w:
        sr = w.getframerate()
        x = np.frombuffer(w.readframes(w.getnframes()), dtype=np.int16).astype(np.float32) / 32768
    if len(x) == 0:
        return 0.0
    idx = np.where(np.abs(x) > np.abs(x).max() * 0.08)[0]
    return (idx[-1] - idx[0]) / sr if len(idx) else 0.0


def levels(path: str) -> tuple[float, float]:
    err = subprocess.run(
        ["ffmpeg", "-hide_banner", "-i", path, "-af", "volumedetect", "-f", "null", "/dev/null"],
        capture_output=True, text=True,
    ).stderr
    mean = float(re.search(r"mean_volume: (-?[\d.]+)", err).group(1))
    peak = float(re.search(r"max_volume: (-?[\d.]+)", err).group(1))
    return mean, peak


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--limit", type=float, default=0.7, help="超过这个说话时长就压")
    ap.add_argument("--max-tempo", type=float, default=1.35, help="atempo 上限")
    ap.add_argument("--target", type=float, default=-18.0)
    args = ap.parse_args()

    files = sorted(glob.glob("assets/voice/*/*.ogg"))
    squeezed = 0
    for f in files:
        dur = speech_seconds(f)
        tempo = min(dur / args.limit, args.max_tempo) if dur > args.limit else 1.0
        mean, peak = levels(f)
        gain = min(args.target - mean, -1.5 - peak)
        tmp = f + ".tmp.ogg"
        filt = f"volume={gain:.2f}dB,alimiter=limit=0.84:level=false"
        if tempo > 1.001:
            filt = f"atempo={tempo:.3f}," + filt
        subprocess.run(
            ["ffmpeg", "-hide_banner", "-loglevel", "error", "-y", "-i", f,
             "-af", filt, "-c:a", "libvorbis", "-q:a", "6", tmp],
            check=True,
        )
        os.replace(tmp, f)
        if tempo > 1.001:
            squeezed += 1
            print(f"  {os.path.basename(os.path.dirname(f))}/{os.path.basename(f)} "
                  f"{dur:.2f}s → x{tempo:.2f}")
    print(f"压了 {squeezed} / {len(files)} 条")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
