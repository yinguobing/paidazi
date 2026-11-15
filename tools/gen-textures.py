#!/usr/bin/env python3
"""生成背景渐变贴图。

台呢和木纹用的是 Poly Haven 的 CC0 素材（见 assets/NOTICE.md），
只有背景这块渐变是自己生成的：它不需要纹理细节，只要一个方向上的过渡。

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


def backdrop(width: int = 512, height: int = 512) -> None:
    """背景：很暗的竖直渐变，上冷下暖，别让画面上半截是死黑。"""
    top = np.array([10, 13, 16], dtype=np.float32)
    mid = np.array([16, 20, 22], dtype=np.float32)
    bot = np.array([26, 22, 18], dtype=np.float32)
    t = np.linspace(0.0, 1.0, height, dtype=np.float32)[:, None]
    ramp = np.where(
        t < 0.55,
        top + (mid - top) * (t / 0.55),
        mid + (bot - mid) * ((t - 0.55) / 0.45),
    )
    img = np.repeat(ramp[:, None, :], width, axis=1)
    noise = RNG.normal(0.0, 0.8, (height, width, 1)).astype(np.float32)
    img = np.clip(img + noise, 0, 255).astype(np.uint8)
    Image.fromarray(img).save(OUT / "backdrop.png", optimize=True)
    print("backdrop.png", width, "x", height)


if __name__ == "__main__":
    OUT.mkdir(parents=True, exist_ok=True)
    backdrop()
