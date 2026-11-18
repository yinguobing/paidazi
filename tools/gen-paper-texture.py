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
另外烘一张**法线图**（`paper_normal.jpg`）：灯罩离镜头只有 0.6 m，纸的纤维和
轻微的褶皱只有在法线上才看得出来 —— 只靠 albedo，近看就是一块渐变。
（这也是"灯看起来模糊"的真正另一半原因，见 PLAN §44.2。）

用法：python3 tools/gen-paper-texture.py
产出：assets/textures/paper.jpg、assets/textures/paper_normal.jpg
"""
from pathlib import Path

import numpy as np
from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "assets" / "textures" / "paper.jpg"
NORMAL_OUT = ROOT / "assets" / "textures" / "paper_normal.jpg"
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

    # 糊纸的接缝：一道竖线，微微凸起（纸是搭接上去的）
    seam_x = int(SIZE * 0.62)
    seam = np.exp(-((xs - seam_x) ** 2) / (2 * 1.6**2))
    height = thick * 0.6 + fiber * 0.25 + seam * 1.4

    base = 0.94 + thick * 0.035 + fiber * 0.012 - stain - seam * 0.05
    img = np.clip(base * 255, 0, 255).astype("uint8")
    Image.fromarray(img, "L").convert("RGB").save(OUT, quality=92)
    print(OUT, f"{w}×{h}")

    # 法线：从高度场求梯度（环绕，保证可平铺）
    strength = 1.6
    dhdx = (np.roll(height, -1, axis=1) - np.roll(height, 1, axis=1)) * 0.5 * strength
    dhdy = (np.roll(height, -1, axis=0) - np.roll(height, 1, axis=0)) * 0.5 * strength
    nx = -dhdx
    ny = -dhdy
    nz = np.ones_like(height)
    norm = np.sqrt(nx**2 + ny**2 + nz**2)
    rgb = np.stack([nx / norm, ny / norm, nz / norm], axis=-1)
    out = np.clip((rgb * 0.5 + 0.5) * 255, 0, 255).astype("uint8")
    Image.fromarray(out, "RGB").save(NORMAL_OUT, quality=92)
    print(NORMAL_OUT, f"{w}×{h}")


if __name__ == "__main__":
    main()
