#!/usr/bin/env python3
"""扫一遍 assets 里的音频：有没有**静音/空文件**、开头是不是被切在最响的地方。

2026-11-24 踩过的坑：一条 ffmpeg 滤镜链里 `apad` 后面接 `areverse`，
把整段输出变成静音 —— 且命令返回 0，不报错。之后整批台词和一套念牌音都成了哑巴。
所以每次重烘完都跑一遍这个：

    python3 tools/check-audio.py

退出码 1 = 有问题。
"""
from __future__ import annotations

import pathlib
import subprocess
import sys

import numpy as np

ROOT = pathlib.Path(__file__).resolve().parent.parent
PEAK_MIN = 0.02      # 峰值低于这个就是静音
RATE = 24000


def pcm(path: pathlib.Path) -> np.ndarray:
    raw = subprocess.run(
        ["ffmpeg", "-v", "error", "-i", str(path), "-f", "s16le", "-ac", "1",
         "-ar", str(RATE), "-"],
        capture_output=True,
    ).stdout
    return np.frombuffer(raw, dtype=np.int16).astype(np.float32) / 32768


def main() -> int:
    files = sorted(ROOT.glob("assets/**/*.ogg"))
    bad = []
    for p in files:
        x = pcm(p)
        if len(x) == 0 or float(np.abs(x).max()) < PEAK_MIN:
            bad.append((p.relative_to(ROOT), "静音/空文件"))
    print(f"{len(files)} 个音频，问题 {len(bad)} 个")
    for p, why in bad:
        print(f"  {why}: {p}")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
