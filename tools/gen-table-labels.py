#!/usr/bin/env python3
"""烘桌面上"印上去"的几样东西：桌心光点 + 三家 AI 的座位名牌。

为什么烘成贴图而不是用 3D 文字：Bevy 的 2D 渲染图只跑 2D 相机，3D 视图里
`Text2d` 一行字都画不出来（实测桌心空着）。贴图 + 面片既稳，也能把**光晕**烘进去 ——
运行时只染材质颜色，就能做"轮到谁谁亮"。

名牌只做 AI 那三家：自己那侧不用印（谁不知道自己是谁）。
座位名跟 `play.rs` 的 `SeatSpec` 一致；改名要重跑这个脚本。

用法：tools/gen-table-labels.py
产出：
  assets/textures/labels/dot.png          桌心光点（软边圆点，运行时染色）
  assets/textures/labels/seat{1,2,3}.png  三家 AI 的座位名牌（深色底板 + 象牙字）
"""
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = Path(__file__).resolve().parent.parent
FONT = ROOT / "assets/fonts/NotoSansSC-Medium.ttf"
OUT = ROOT / "assets/textures/labels"

INK = (255, 252, 244, 255)
PLATE = (384, 120)
# 座位 1/2/3 的名字（座位 0 是玩家自己，那一侧不印）
NAMES = {1: "老炮", 2: "苏苏", 3: "老陈"}


def halo(layer: Image.Image, blur: int, alpha: int) -> Image.Image:
    """把一层 alpha 模糊成光晕，颜色统一成字色。"""
    blurred = layer.filter(ImageFilter.GaussianBlur(blur))
    a = blurred.getchannel("A").point(lambda v: int(v * alpha / 255))
    tinted = Image.new("RGBA", layer.size, INK[:3] + (0,))
    tinted.putalpha(a)
    return tinted


def dot() -> Image.Image:
    """软边圆点：中间实、外圈渐隐（烘焙的光晕）。"""
    size = 128
    img = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    r = size * 0.22
    d.ellipse((size / 2 - r, size / 2 - r, size / 2 + r, size / 2 + r), fill=INK)
    return Image.alpha_composite(halo(img, 14, 190), img)


def plate(name: str) -> Image.Image:
    """座位牌：深色底板 + 象牙字。

    底板是必须的：台呢深绿、带绒布纹理，字直接压上去对比度不够（试过，远看是一片浅色糊影）。
    做成一块很淡的暗色圆角牌，像嵌在桌上的一小块牌子。
    """
    img = Image.new("RGBA", PLATE, (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    d.rounded_rectangle(
        (6, 6, PLATE[0] - 6, PLATE[1] - 6),
        radius=18,
        fill=(10, 22, 16, 150),
        outline=(200, 196, 180, 60),
        width=2,
    )
    text = Image.new("RGBA", PLATE, (0, 0, 0, 0))
    td = ImageDraw.Draw(text)
    font = ImageFont.truetype(str(FONT), 70)
    l, t, r, b = td.textbbox((0, 0), name, font=font)
    td.text(((PLATE[0] - (r - l)) / 2 - l, (PLATE[1] - (b - t)) / 2 - t),
            name, font=font, fill=INK)
    glow = halo(text, 7, 120)
    return Image.alpha_composite(Image.alpha_composite(img, glow), text)


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    p = OUT / "dot.png"
    dot().save(p)
    print(f"{p.relative_to(ROOT)}")
    for seat, name in NAMES.items():
        p = OUT / f"seat{seat}.png"
        plate(name).save(p)
        print(f"{p.relative_to(ROOT)}  {name}")


if __name__ == "__main__":
    main()
