#!/usr/bin/env python3
"""牌身的微观表面：一张可平铺的法线图 + 一张粗糙度图（抛光塑料的"橘皮"）。

为什么要这个：牌身现在是纯色 PBR —— 一块完美的塑料。真实牌面有注塑留下的
极细橘皮纹、还有打磨的走向；这两种东西在近景里决定了"塑料"还是"模型"。

做法：FFT 带通白噪声（天然可平铺）→ 当高度场 → 取梯度得法线；同一份噪声
调制粗糙度。幅度刻意做得很小（±2° 倾斜、±0.04 粗糙度），它是"摸得到的细节"，
不该抢戏。

用法：
    python3 tools/gen-tile-surface.py            # 写 assets/textures/
"""
from __future__ import annotations

import pathlib

import numpy as np
from PIL import Image

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "assets/textures"

SIZE = 512
SEED = 20_261_119


def band_noise(rng, size, lo, hi):
    """FFT 带通噪声：频域里只留 lo..hi 的环带，再逆变换 → 天然可平铺。"""
    white = rng.normal(size=(size, size))
    spec = np.fft.fft2(white)
    fy = np.fft.fftfreq(size)[:, None]
    fx = np.fft.fftfreq(size)[None, :]
    radius = np.sqrt(fx * fx + fy * fy)
    mask = ((radius >= lo) & (radius <= hi)).astype(np.float32)
    field = np.real(np.fft.ifft2(spec * mask))
    field -= field.mean()
    peak = np.abs(field).max() or 1.0
    return field / peak


def main() -> None:
    rng = np.random.default_rng(SEED)

    # 橘皮：中频为主；再叠一层更细的高频，塑料的"皮肤感"
    peel = 0.7 * band_noise(rng, SIZE, 0.02, 0.06) + 0.3 * band_noise(rng, SIZE, 0.06, 0.18)
    # 打磨走向：横向拉长的低频（把 y 轴频率压掉 → 横向条纹）
    streak = band_noise(rng, SIZE, 0.004, 0.02)
    height = 0.75 * peel + 0.25 * streak

    # 高度 → 法线（OpenGL 约定，G 朝上）
    gy, gx = np.gradient(height)
    strength = 0.9                       # 峰值倾斜约 ±4°（橘皮是细节，不是砂纸）
    nx = -gx * strength
    ny = gy * strength
    nz = np.ones_like(nx)
    ln = np.sqrt(nx * nx + ny * ny + nz * nz)
    rgb = np.stack([nx / ln * 0.5 + 0.5, ny / ln * 0.5 + 0.5, nz / ln * 0.5 + 0.5], axis=2)
    Image.fromarray((np.clip(rgb, 0, 1) * 255).astype(np.uint8)).save(OUT / "plastic_normal.png")

    # 粗糙度：0.20 基础，±0.045 的起伏（G 通道，B 通道 0 = 非金属）
    rough = 0.20 + 0.045 * peel
    out = np.zeros((SIZE, SIZE, 3), dtype=np.float32)
    out[..., 1] = rough
    Image.fromarray((np.clip(out, 0, 1) * 255).astype(np.uint8)).save(OUT / "plastic_rough.png")

    print(f"写出 {OUT.relative_to(ROOT)}/plastic_{{normal,rough}}.png（{SIZE}²，可平铺）")
    print(f"  法线峰值倾斜 ≈ {np.degrees(np.arctan(nx.max())):.1f}°")
    print(f"  粗糙度 {rough.min():.3f} ~ {rough.max():.3f}")


if __name__ == "__main__":
    main()
