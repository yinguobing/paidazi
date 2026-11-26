#!/usr/bin/env python3
"""把牌桌那张壁画烘成引导页的背景（压暗 + 降饱和 + 高斯模糊）。

为什么离线做（2026-11-26 用户："既然做不了模糊，那干脆复用一下永乐宫那张图片"）：
egui 只能画色块，运行时做不了模糊；但引导页的背景图是**静态**的，
在烘资源的时候糊好就行 —— 一张 96 KB 的 jpg，运行时零成本。

用法：python3 tools/make-onboard-bg.py
产物：assets/textures/mural_soft.jpg（2560 宽，4:3 附近，跟窗口比例差得不多）
"""
from __future__ import annotations

import pathlib

from PIL import Image, ImageEnhance, ImageFilter

ROOT = pathlib.Path(__file__).resolve().parent.parent
SRC = ROOT / "assets/textures/mural_shanxi.jpg"
DST = ROOT / "assets/textures/mural_soft.jpg"

WIDTH = 2560
BRIGHTNESS = 0.42   # 太亮会把字吃掉
SATURATION = 0.75   # 稍微去彩，别跟铜色按钮抢
BLUR = 26           # 半径 = 宽度的 ~1%，看得出是"虚的"，但不至于糊成色块


def main() -> int:
    src = Image.open(SRC).convert("RGB")
    h = round(src.height * WIDTH / src.width)
    im = src.resize((WIDTH, h), Image.LANCZOS)
    im = ImageEnhance.Brightness(im).enhance(BRIGHTNESS)
    im = ImageEnhance.Color(im).enhance(SATURATION)
    im = im.filter(ImageFilter.GaussianBlur(radius=BLUR))
    im.save(DST, quality=88, optimize=True)
    print(f"{DST.relative_to(ROOT)}  {im.size[0]}×{im.size[1]}  {DST.stat().st_size // 1024} KB")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
