#!/usr/bin/env python3
"""把壁画里**左下角那簇云纹**烘成引导页背景（裁切 + 压暗 + 降饱和 + 模糊 + 暗角）。

为什么离线做（2026-11-26 用户："既然做不了模糊，那干脆复用一下永乐宫那张图片"）：
egui 只能画色块，运行时做不了模糊；但引导页背景是**静态**的，烘资源时糊好即可，
运行时只是贴一张 jpg，零 GPU 成本。

为什么裁左下角（用户 2026-11-26："左下角那个云纹看着不错"）：
整铺《朝元图》人物太密，字压不住；云纹是卷曲的线，虚化之后只剩轮廓，
既有壁画的质感，又不会跟文字抢注意力。

用法：python3 tools/make-onboard-bg.py
产物：assets/textures/mural_soft.jpg
"""
from __future__ import annotations

import pathlib

from PIL import Image, ImageDraw, ImageEnhance, ImageFilter

ROOT = pathlib.Path(__file__).resolve().parent.parent
SRC = ROOT / "assets/textures/mural_shanxi.jpg"
DST = ROOT / "assets/textures/mural_soft.jpg"

# 原图 2048×1228，左下角那簇云纹在这里
CROP = (0, 1000, 420, 1228)
WIDTH = 2560
BRIGHTNESS = 0.55
SATURATION = 0.60
BLUR = 18            # 再大就认不出卷了（试过 40：一片糊）
VIGNETTE = 200       # 暗角羽化半径


def main() -> int:
    src = Image.open(SRC).convert("RGB")
    crop = src.crop(CROP)
    h = round(crop.height * WIDTH / crop.width)
    im = crop.resize((WIDTH, h), Image.LANCZOS)
    im = ImageEnhance.Brightness(im).enhance(BRIGHTNESS)
    im = ImageEnhance.Color(im).enhance(SATURATION)
    im = im.filter(ImageFilter.GaussianBlur(radius=BLUR))

    mask = Image.new("L", im.size, 0)
    draw = ImageDraw.Draw(mask)
    draw.ellipse(
        (-im.width * 0.25, -im.height * 0.2, im.width * 1.25, im.height * 1.2),
        fill=255,
    )
    mask = mask.filter(ImageFilter.GaussianBlur(radius=VIGNETTE))
    im = Image.composite(im, Image.new("RGB", im.size, (0, 0, 0)), mask)

    im.save(DST, quality=88, optimize=True)
    print(f"{DST.relative_to(ROOT)}  {im.size[0]}×{im.size[1]}  {DST.stat().st_size // 1024} KB")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
