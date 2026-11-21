#!/usr/bin/env python3
"""在一帧里找台呢的范围，输出 `x y w h`（4:3、以台呢为中心、带木框边距）。

用途：OBS 在 Wayland 上只能整屏采集，游戏窗口在画面中间某处。与其猜窗口坐标，
不如认台呢 —— 台呢一定在游戏画面里，而且是我们真正要拍的东西。
"""
from __future__ import annotations

import sys

import numpy as np
from PIL import Image


def main() -> None:
    im = np.asarray(Image.open(sys.argv[1]).convert("RGB")).astype(int)
    h, w, _ = im.shape
    # 台呢绿：绿明显高于红蓝
    m = (im[..., 1] > 60) & (im[..., 1] > im[..., 0] + 25) & (im[..., 1] > im[..., 2] + 15)
    ys, xs = np.nonzero(m)
    if len(xs) < 100:
        print(0, 0, 1920, 1440)
        return
    cw = int(min(w, max(1280, (xs.max() - xs.min()) * 1.25)))
    ch = int(min(h, cw * 3 / 4))
    cx = int(max(0, min(w - cw, (xs.min() + xs.max()) // 2 - cw // 2)))
    cy = int(max(0, min(h - ch, (ys.min() + ys.max()) // 2 - ch // 2)))
    print(cx, cy, cw, ch)


if __name__ == "__main__":
    main()
