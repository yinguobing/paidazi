#!/usr/bin/env python3
"""烘一张"纸"的贴图：灯罩是纸糊的，近看不能是一块纯色。

没有现成的纸纹理可用（台呢那张是粗织物、木纹太有序），纸的特征是：
  - 底色偏暖的米白，不是纯白
  - 极细的纤维走向（横竖交错），尺度只有零点几毫米
  - 不均匀：一片片的深浅（手工抄纸的厚薄），还有几处水渍

这张图是**乘色图**（喂给材质的 base_color_texture），所以只做明暗起伏，
颜色靠材质给。512² 就够 —— 灯罩在画面里也就几百像素宽，而且大部分在焦外。

用法：python3 tools/gen-paper-texture.py
产出：assets/textures/paper.jpg
"""
from pathlib import Path

import numpy as np
from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "assets" / "textures" / "paper.jpg"
SIZE = 512


def main() -> None:
    rng = np.random.default_rng(20261118)
    h = w = SIZE
    ys, xs = np.mgrid[0:h, 0:w].astype(float)

    # 纤维：两条正交的细正弦叠加高频噪声（横竖都有，但不成格子）
    fiber = (
        np.sin(xs * 0.9 + rng.normal(0, 0.4, (h, 1))) * 0.5
        + np.sin(ys * 1.1 + rng.normal(0, 0.4, (1, w))) * 0.5
    )
    fiber = fiber + rng.normal(0, 0.6, (h, w))

    # 抄纸的厚薄：低频噪声（几厘米一片），用双线性放大一张小随机场来造
    small = rng.normal(0, 1, (16, 16))
    thick = np.asarray(
        Image.fromarray(((small - small.min()) / (np.ptp(small) + 1e-6) * 255).astype("uint8"))
        .resize((w, h), Image.BICUBIC)
    ).astype(float)
    thick = (thick - thick.mean()) / (thick.std() + 1e-6)

    # 水渍：两处很淡的椭圆暗斑
    stain = np.zeros((h, w))
    for (cx, cy, rx, ry, depth) in [(150, 360, 90, 60, 0.05), (400, 120, 70, 110, 0.035)]:
        d = ((xs - cx) / rx) ** 2 + ((ys - cy) / ry) ** 2
        stain += depth * np.exp(-d * 1.6)

    base = 0.94 + thick * 0.035 + fiber * 0.012 - stain
    img = np.clip(base * 255, 0, 255).astype("uint8")
    Image.fromarray(img, "L").convert("RGB").save(OUT, quality=92)
    print(OUT, f"{w}×{h}")


if __name__ == "__main__":
    main()
