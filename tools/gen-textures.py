#!/usr/bin/env python3
"""生成房间用的贴图：木地板。

台呢、桌面木料、房间全景都用 Poly Haven 的 CC0 素材（见 assets/NOTICE.md）。
地板这块是程序化生成的：它要铺满 10 米见方、还要有清晰的板缝和木纹，
用现成 1k 素材拉那么大会糊，自己画反而更干净。

用法：
    python3 tools/gen-textures.py            # 写到 assets/textures/
"""
from __future__ import annotations

import pathlib

import numpy as np
from PIL import Image

OUT = pathlib.Path(__file__).resolve().parent.parent / "assets" / "textures"
RNG = np.random.default_rng(20261116)


def _value_noise(shape: tuple[int, int], cells: int, rng: np.random.Generator) -> np.ndarray:
    """低频噪声：小网格随机值 + 双线性放大，用于"大块的深浅不均"。"""
    h, w = shape
    grid = rng.random((cells + 1, cells + 1)).astype(np.float32)
    ys = np.linspace(0, cells, h, endpoint=False)
    xs = np.linspace(0, cells, w, endpoint=False)
    y0 = ys.astype(int)
    x0 = xs.astype(int)
    fy = (ys - y0)[:, None]
    fx = (xs - x0)[None, :]
    # smoothstep 让放大后没有格子边
    fy = fy * fy * (3 - 2 * fy)
    fx = fx * fx * (3 - 2 * fx)
    g00 = grid[np.ix_(y0, x0)]
    g10 = grid[np.ix_(y0, x0 + 1)]
    g01 = grid[np.ix_(y0 + 1, x0)]
    g11 = grid[np.ix_(y0 + 1, x0 + 1)]
    top = g00 * (1 - fx) + g10 * fx
    bot = g01 * (1 - fx) + g11 * fx
    return top * (1 - fy) + bot * fy


def floor_planks(size: int = 2048, meters: float = 10.0) -> None:
    """木地板：沿 x 方向铺板，板宽约 18 cm，端头错缝。

    铺满 `meters` 见方（贴图按 1:1 贴上，所以整体像素 = size/meters）。
    """
    px_per_m = size / meters
    plank_w = int(0.18 * px_per_m)  # 单块板宽（像素）
    seam = max(1, int(0.003 * px_per_m))  # 板缝宽（像素）

    base = np.array([96, 68, 48], dtype=np.float32)
    img = np.zeros((size, size, 3), dtype=np.float32)

    rows = int(np.ceil(size / plank_w))
    for row in range(rows):
        y0 = row * plank_w
        y1 = min(size, y0 + plank_w)
        if y0 >= size:
            break
        # 每块板的底色略有差异，看起来才不像塑料
        tone = RNG.normal(0.0, 7.0)
        warm = RNG.normal(0.0, 3.0)
        # 沿 x 的木纹：低频 + 细密，横向拉伸
        grain = _value_noise((y1 - y0, size), 2, RNG)
        grain = (grain - 0.5) * 22.0
        fiber = RNG.normal(0.0, 2.4, (y1 - y0, size)).astype(np.float32)
        streak = np.sin(np.arange(size) * (0.02 + RNG.random() * 0.01))[None, :] * 3.0

        block = base[None, None, :] + (grain + fiber + streak)[:, :, None]
        block[:, :, 0] += tone + warm
        block[:, :, 1] += tone - warm * 0.3
        block[:, :, 2] += tone - warm * 0.6
        img[y0:y1] = block

        # 端头缝：每块板随机错开，长度 1.2~2.4 m
        x = int(RNG.random() * size)
        while x < size:
            length = int(RNG.uniform(1.2, 2.4) * px_per_m)
            x += length
            if x >= size:
                break
            img[y0:y1, max(0, x - seam) : min(size, x)] *= 0.45
        # 长边缝（每行顶部一条）
        img[y0 : min(y1, y0 + seam)] *= 0.42

    img = np.clip(img, 0, 255).astype(np.uint8)
    Image.fromarray(img).save(OUT / "floor_planks.jpg", quality=88, optimize=True)
    print("floor_planks.jpg", size, "x", size, "(10 m)")


def table_wood(size: int = 1024) -> None:
    """桌面木料：连续的胡桃木纹理（不是拼板）。

    Poly Haven 的 veneer 贴图对比度太低，铺到 1 m 长的桌沿上被光照一压就成
    一块塑料似的棕色。这里自己画：靠"低频扰动的年轮 + 细纤维 + 几道深色筋"，
    对比度拉出来，缩到桌沿这个尺度也看得出是木头。
    """
    base = np.array([104, 72, 48], dtype=np.float32)
    yy, xx = np.mgrid[0:size, 0:size].astype(np.float32)

    # 年轮：把 y 用低频噪声扰动，再取 sin，形成不规则的年轮线
    warp = (_value_noise((size, size), 4, RNG) - 0.5) * 90.0
    rings = np.sin((yy + warp) * 0.055) * 0.5 + 0.5
    rings = rings**3  # 让年轮成为细线而不是渐变
    # 细纤维（沿 x 拉长：先按列噪声，再横向平滑）
    fiber = _value_noise((size, 32), 2, RNG)
    fiber = np.repeat(fiber, size // 32, axis=1)[:, :size]
    fiber = (fiber - 0.5) * 10.0
    grain = RNG.normal(0.0, 1.6, (size, size)).astype(np.float32)

    # 深色筋：几条更黑的年轮线
    dark = np.clip((rings - 0.82) / 0.18, 0, 1) ** 2 * -55.0

    delta = rings * 22.0 - 14.0 + fiber + grain + dark
    img = np.clip(base[None, None, :] + delta[:, :, None], 0, 255).astype(np.uint8)
    Image.fromarray(img).save(OUT / "table_wood.jpg", quality=90, optimize=True)
    print("table_wood.jpg", size, "x", size)


if __name__ == "__main__":
    OUT.mkdir(parents=True, exist_ok=True)
    floor_planks()
    table_wood()
