#!/usr/bin/env python3
"""牌底接触阴影贴图：一张软边的方形渐变（alpha 用），给每张牌铺在台呢上。

为什么需要假的：吊灯在桌心正上方，牌底真正的投影几乎全被牌自己挡住 ——
阴影图、SSAO、接触阴影都试过，实测整幅画平均差 0.0~0.04 级（见 PLAN §50）。
牌看起来像"印在台呢上"。所以用最老实的办法：每张牌底下摊一张软阴影，
跟着牌走，灯怎么变都不穿帮。

形状：中心实、边缘虚，四角再收一点（牌是圆角盒，硬方角会露馅）。
输出 256² 的 RGBA（RGB 恒白，只用 A）。

用法：
    python3 tools/gen-tile-shadow.py
"""
from __future__ import annotations

import pathlib

import numpy as np
from PIL import Image

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "assets/textures/tile_shadow.png"

SIZE = 256
CORE = 0.42      # 实心区占半宽的比例（牌本体约在这以内）


def main() -> None:
    # 归一化坐标：中心 0，边界 1
    y, x = np.mgrid[0:SIZE, 0:SIZE]
    nx = (x - SIZE / 2) / (SIZE / 2)
    ny = (y - SIZE / 2) / (SIZE / 2)
    # 圆角方形的距离场（超椭圆，p 越大越方）
    p = 4.0
    d = (np.abs(nx) ** p + np.abs(ny) ** p) ** (1.0 / p)
    # CORE 以内全实，往外平滑收到 0
    t = np.clip((d - CORE) / (1.0 - CORE), 0.0, 1.0)
    alpha = (1.0 - t) ** 2.0
    alpha = alpha * 0.85                     # 最深 85%
    rgba = np.zeros((SIZE, SIZE, 4), dtype=np.uint8)
    rgba[..., :3] = 255
    rgba[..., 3] = (alpha * 255).astype(np.uint8)
    Image.fromarray(rgba, "RGBA").save(OUT)
    print(f"写出 {OUT.relative_to(ROOT)}（{SIZE}²，核心 {CORE:.0%}，角部收束）")


if __name__ == "__main__":
    main()
