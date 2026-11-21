#!/usr/bin/env python3
"""在整屏录制的某一帧里找"游戏窗口"的范围，输出 `x y w h`。

认的是**深红地毯**：游戏画面四周全铺着它（红远高于绿蓝），而桌面上没有大块这种红。
"""
from __future__ import annotations

import sys

import numpy as np
from PIL import Image


def main() -> None:
    im = np.asarray(Image.open(sys.argv[1]).convert("RGB")).astype(int)
    h, w, _ = im.shape
    r, g, b = im[..., 0], im[..., 1], im[..., 2]
    red = (r > 70) & (r > g * 1.8) & (r > b * 1.8)
    # 只保留最大的一块：按列/行密度切出主区域，避免桌面图标/浏览器里的红点
    cols = np.nonzero(red.sum(0) > red.sum(0).max() * 0.08)[0]
    rows = np.nonzero(red.sum(1) > red.sum(1).max() * 0.08)[0]
    if len(cols) == 0 or len(rows) == 0:
        print(0, 0, w, h)
        return
    x0, x1 = int(cols.min()), int(cols.max())
    y0, y1 = int(rows.min()), int(rows.max())
    # 窗口等比 4:3：以检测到的中心为准，补足到 3/4 的比例
    cw = x1 - x0
    ch = y1 - y0
    target = min(w, int(max(cw, ch * 4 / 3) * 1.02))
    th = int(target * 3 / 4)
    cx = (x0 + x1) // 2 - target // 2
    cy = (y0 + y1) // 2 - th // 2
    cx = max(0, min(w - target, cx))
    cy = max(0, min(h - th, cy))
    print(cx, cy, target, th)


if __name__ == "__main__":
    main()
