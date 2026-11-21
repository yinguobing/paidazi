#!/usr/bin/env python3
"""生成游戏图标：一张"中"字麻将牌，圆角、象牙面、墨绿牌背、一点投影。

为什么用"中"：麻将里辨识度最高的一个字，16×16 缩下去还是一个红方块，
不会糊成一团；比"一索"那只鸟扛缩。牌背露一点墨绿，跟游戏里的牌一致。

产物（`assets/icons/`）：
    icon-1024.png … icon-16.png   给窗口/文档用
    icon.ico                      Windows 可执行文件（多尺寸）
    icon.icns                     macOS 应用包
    icon-128.rgba                 原始像素（Bevy 装窗口图标要 RGBA 字节，
                                  这样运行时不用带 PNG 解码器）

用法：
    uv run --with pillow python tools/gen-icon.py
"""
from __future__ import annotations

import pathlib

from PIL import Image, ImageDraw, ImageFilter

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "assets" / "icons"
FACE = ROOT / "assets" / "faces" / "png" / "33-Chun.png"

S = 1024            # 主图边长
PLATE = 800         # 牌面边长
RADIUS = 120        # 圆角
IVORY = (250, 244, 228, 255)
BACK = (23, 71, 51, 255)        # 墨绿（跟 tiles 的牌背一个色系）
SHADOW = (0, 0, 0, 70)


def glyph() -> Image.Image:
    """把"中"从牌面图里抠出来：象牙底去掉，只留红字。"""
    face = Image.open(FACE).convert("RGB")
    px = face.load()
    w, h = face.size
    mask = Image.new("L", (w, h), 0)
    mp = mask.load()
    xs, ys = [], []
    for y in range(h):
        for x in range(w):
            r, g, b = px[x, y]
            # 象牙底是 (250,244,228) 附近；偏红偏暗的才是笔画
            if r - g > 40 or (r < 200 and g < 160):
                mp[x, y] = 255
                xs.append(x)
                ys.append(y)
    if not xs:
        raise SystemExit("没从牌面里抠出字")
    box = (min(xs) - 8, min(ys) - 8, max(xs) + 9, max(ys) + 9)
    out = Image.new("RGBA", face.size, (0, 0, 0, 0))
    out.paste(face, (0, 0), mask)
    return out.crop(box)


def rounded(size: int, radius: int, fill) -> Image.Image:
    layer = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    ImageDraw.Draw(layer).rounded_rectangle(
        [0, 0, size - 1, size - 1], radius=radius, fill=fill
    )
    return layer


def build() -> Image.Image:
    canvas = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    left = (S - PLATE) // 2

    # 投影
    shadow = rounded(PLATE, RADIUS, SHADOW).filter(ImageFilter.GaussianBlur(26))
    canvas.alpha_composite(shadow, (left, left + 26))

    # 牌背：往右下错开一点，露出一条墨绿，看着有厚度
    canvas.alpha_composite(rounded(PLATE, RADIUS, BACK), (left + 20, left + 20))

    # 象牙牌面
    face = rounded(PLATE, RADIUS, IVORY)
    # 牌面上一圈很淡的内描边，缩小时边缘不会糊
    ImageDraw.Draw(face).rounded_rectangle(
        [3, 3, PLATE - 4, PLATE - 4], radius=RADIUS - 2,
        outline=(214, 205, 184, 255), width=3,
    )
    canvas.alpha_composite(face, (left, left))

    # 中：占牌面的 58%，居中偏上一点点（视觉重心）
    g = glyph()
    target = int(PLATE * 0.58)
    scale = target / g.width
    g = g.resize((target, int(g.height * scale)), Image.LANCZOS)
    gx = left + (PLATE - g.width) // 2
    gy = left + int((PLATE - g.height) / 2) - 12
    canvas.alpha_composite(g, (gx, gy))
    return canvas


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    master = build()
    master.save(OUT / "icon-1024.png")
    sizes = [512, 256, 128, 64, 48, 32, 16]
    for s in sizes:
        master.resize((s, s), Image.LANCZOS).save(OUT / f"icon-{s}.png")
    # Windows / macOS 的多尺寸容器
    master.save(
        OUT / "icon.ico",
        sizes=[(s, s) for s in [16, 24, 32, 48, 64, 128, 256]],
    )
    master.save(
        OUT / "icon.icns",
        sizes=[(s, s) for s in [16, 32, 64, 128, 256, 512, 1024]],
    )
    # 窗口图标要的是裸 RGBA，省得运行时再解 PNG
    (OUT / "icon-128.rgba").write_bytes(
        master.resize((128, 128), Image.LANCZOS).tobytes("raw", "RGBA")
    )
    for p in sorted(OUT.iterdir()):
        print(f"  {p.name:16s} {p.stat().st_size / 1024:7.1f} KB")


if __name__ == "__main__":
    main()
