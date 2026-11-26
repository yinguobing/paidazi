#!/usr/bin/env python3
"""把 Lucide 的两个图标烘成右上角状态区用的 PNG（象牙白、透明底）。

用户 2026-11-26 定的分工：
    话语气泡 = DeepSeek（台词）  声波条 = 百炼（语音）
    状态只用**亮 / 暗**表示，不加斜杠；说明靠悬停文字。

为什么烘成 PNG：Bevy 不读 SVG；图标只有两枚，烘一次就够，运行时零成本。
颜色烘成纯白 + alpha，运行时用 `ImageNode.color` 直接染色（正常象牙白、失效压暗）。

用法：uv run --with cairosvg python tools/gen-status-icons.py
"""
from __future__ import annotations

import io
import pathlib

import cairosvg
from PIL import Image

ROOT = pathlib.Path(__file__).resolve().parent.parent
SRC = ROOT / "tools" / "icons"
DST = ROOT / "assets" / "textures" / "status"
SIZE = 96          # 2x（HUD 上用 22~24 px，缩下去还有余量）
WHITE = (255, 255, 255)

ICONS = {"chat": SRC / "chat.svg", "wave": SRC / "wave.svg"}


def bake(path: pathlib.Path) -> Image.Image:
    png = cairosvg.svg2png(url=str(path), output_width=SIZE, output_height=SIZE)
    im = Image.open(io.BytesIO(png)).convert("RGBA")
    px = im.load()
    out = Image.new("RGBA", im.size, (0, 0, 0, 0))
    op = out.load()
    for y in range(im.size[1]):
        for x in range(im.size[0]):
            r, g, b, a = px[x, y]
            lum = (r + g + b) / 3.0
            # Lucide 是黑线透明底：亮度取反得到覆盖率
            alpha = int(max(0.0, min(255.0, (255.0 - lum) * 1.1)) * (a / 255.0))
            op[x, y] = (*WHITE, alpha)
    return out


def main() -> int:
    DST.mkdir(parents=True, exist_ok=True)
    for name, path in ICONS.items():
        im = bake(path)
        out = DST / f"{name}.png"
        im.save(out)
        print(f"{out.relative_to(ROOT)}  {im.size[0]}×{im.size[1]}  {out.stat().st_size // 1024} KB")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
