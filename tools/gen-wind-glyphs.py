#!/usr/bin/env python3
"""把东南西北四个字烘成"印在台呢上"的贴图（带一圈柔光）。

为什么不用 3D 文字（Text2d）：Bevy 的 2D 渲染图只跑 2D 相机，3D 视图里
Text2d 根本不会被画出来（实测在桌心什么都看不见）。用一张贴图 + 一个面片
既稳，也能把**光晕**烘进去 —— 运行时只要调材质颜色就能让它"亮起来"。

用法：tools/gen-wind-glyphs.py
产出：assets/textures/wind/{east,south,west,north}.png（256×256，RGBA）
"""
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = Path(__file__).resolve().parent.parent
FONT = ROOT / "assets/fonts/NotoSansSC-Medium.ttf"
OUT = ROOT / "assets/textures/wind"

# 字本身用偏白的象牙色，光晕也是同色 —— 运行时靠材质 base_color 染色，
# 所以这里烘中性的白，别把颜色写死。
INK = (255, 252, 244, 255)
SIZE = 256
GLYPH_PX = 178


def draw_glyph(char: str, px: int) -> Image.Image:
    font = ImageFont.truetype(str(FONT), px)
    img = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)
    # 用字形的实际包围盒居中（不同字的墨迹上下留白不一样）
    l, t, r, b = draw.textbbox((0, 0), char, font=font)
    draw.text(((SIZE - (r - l)) / 2 - l, (SIZE - (b - t)) / 2 - t), char,
              font=font, fill=INK)
    return img


def make(char: str) -> Image.Image:
    core = draw_glyph(char, GLYPH_PX)

    # 光晕：把字放大一点、模糊，压暗后垫在下面；再叠一层中等模糊做过渡
    halo = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    for px, blur, alpha in ((GLYPH_PX, 14, 150), (GLYPH_PX, 6, 110)):
        layer = draw_glyph(char, px)
        layer = layer.filter(ImageFilter.GaussianBlur(blur))
        # 只保留 alpha，颜色统一成字色
        a = layer.getchannel("A").point(lambda v: int(v * alpha / 255))
        tinted = Image.new("RGBA", (SIZE, SIZE), INK[:3] + (0,))
        tinted.putalpha(a)
        halo = Image.alpha_composite(halo, tinted)

    return Image.alpha_composite(halo, core)


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    for name, char in (("east", "东"), ("south", "南"), ("west", "西"), ("north", "北")):
        img = make(char)
        path = OUT / f"{name}.png"
        img.save(path)
        print(f"{path.relative_to(ROOT)}  {img.size}")


if __name__ == "__main__":
    main()
