#!/usr/bin/env python3
"""生成难度分档的动物图标（兔子 / 狐狸 / 鹰）。

素材来自 game-icons.net（作者 Lorc、Delapouite，**CC BY 3.0**，署名在 assets/NOTICE.md）。
为什么用它而不是自己画：这套图标是"单色剪影 + 粗笔画"，跟桌面上那套朱砂/墨的印章风格
同一个路子；自己用代码画动物，做到不难看要花的时间比这多十倍。

输出：
  assets/textures/difficulty/{rabbit,fox,eagle}.png   512×512，透明底，象牙色
  /tmp/difficulty-preview.png                          给人看的对比条（图标 + 名字 + 选中态）

用法：
  uv run --with cairosvg --with pillow tools/gen-difficulty-icons.py
"""

from __future__ import annotations

import io
import os
import urllib.request

import cairosvg
from PIL import Image, ImageDraw, ImageFont

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT_DIR = os.path.join(ROOT, "assets", "textures", "difficulty")

# 图标来源（单色 SVG，白色前景 / 透明底）
SOURCES = {
    "rabbit": "https://game-icons.net/icons/ffffff/000000/1x1/delapouite/rabbit.svg",
    "fox": "https://game-icons.net/icons/ffffff/000000/1x1/lorc/fox-head.svg",
    "eagle": "https://game-icons.net/icons/ffffff/000000/1x1/delapouite/eagle-head.svg",
}

# 牌桌上的象牙色（跟牌面/筹码同一档），跟 UI 里的 TEXT_LIGHT 对齐
IVORY = (232, 226, 212, 255)
# 未选中时压暗一档：同一个形状，不用两套素材
IVORY_DIM = (150, 144, 132, 255)
INK = (26, 24, 22, 255)
VERMILION = (168, 44, 36, 255)

SIZE = 512
FONT_PATH = os.path.join(ROOT, "assets", "fonts", "ZhuqueFangsong-Regular.ttf")


def fetch(url: str) -> bytes:
    with urllib.request.urlopen(url, timeout=30) as r:
        return r.read()


def rasterize(svg: bytes, px: int = SIZE) -> Image.Image:
    png = cairosvg.svg2png(bytestring=svg, output_width=px, output_height=px)
    assert png is not None
    return Image.open(io.BytesIO(png)).convert("RGBA")


def tint(icon: Image.Image, color: tuple[int, int, int, int]) -> Image.Image:
    """把白色剪影染成目标色。

    game-icons.net 的 SVG 是"**黑底 + 白图形**"（`ffffff/000000` 那一段就是前景/背景），
    直接按 alpha 染会得到一整块实心方块 —— 遮罩要从**亮度**取：白=255（有图形）、
    黑=0（背景）。
    """
    solid = Image.new("RGBA", icon.size, color)
    solid.putalpha(icon.convert("L"))
    return solid


def compose_preview(icons: dict[str, Image.Image], out: str) -> None:
    """给人看的一条：未选中 / 选中 两行，图标 + 中文名。"""
    cell, gap, pad = 180, 28, 36
    w = pad * 2 + cell * 3 + gap * 2
    h = pad * 2 + cell * 2 + gap + 56
    canvas = Image.new("RGBA", (w, h), INK)
    draw = ImageDraw.Draw(canvas)
    font = ImageFont.truetype(FONT_PATH, 40)
    small = ImageFont.truetype(FONT_PATH, 28)

    names = {"rabbit": "兔子", "fox": "狐狸", "eagle": "鹰"}
    for row, (label, color, bg) in enumerate(
        [("未选中", IVORY_DIM, None), ("选中", IVORY, VERMILION)]
    ):
        y = pad + row * (cell + gap + 56)
        draw.text((pad, y - 34), label, font=small, fill=IVORY_DIM)
        for i, (key, icon) in enumerate(icons.items()):
            x = pad + i * (cell + gap)
            if bg is not None:
                draw.rounded_rectangle(
                    [x - 6, y - 6, x + cell + 6, y + cell + 6], radius=18, outline=bg, width=4
                )
            canvas.alpha_composite(tint(icon.resize((cell, cell)), color), (x, y))
            tw = draw.textlength(names[key], font=font)
            draw.text(
                (x + (cell - tw) / 2, y + cell + 6),
                names[key],
                font=font,
                fill=VERMILION if bg else IVORY,
            )
    canvas.save(out)
    print(f"预览：{out}")


def main() -> None:
    os.makedirs(OUT_DIR, exist_ok=True)
    icons = {}
    for key, url in SOURCES.items():
        icon = rasterize(fetch(url))
        icons[key] = icon
        path = os.path.join(OUT_DIR, f"{key}.png")
        tint(icon, IVORY).save(path)
        print(f"{path}  {icon.size[0]}×{icon.size[1]}")
    compose_preview(icons, "/tmp/difficulty-preview.png")


if __name__ == "__main__":
    main()
