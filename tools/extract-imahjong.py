#!/usr/bin/env python3
"""把 I.Mahjong-CAN 的 34 个牌面字形拆成中性轮廓数据（JSON）。

为什么要拆：字体的字形是**线稿**（每个形状画成一条细线轮廓），牌框也是线稿，
而且字体本身没有颜色信息。要按"牌 → 第几条线 → 颜色"上色、以后还要按层出
高度/法线/金属图，就得先拿到干净的轮廓。

产物是 `assets/faces/src/can-contours.json`：曲线原样保留（不在这里栅格化），
运行 `gen-faces.py` 时才展平——它不需要 fontTools，只用 numpy + Pillow。

字形来源：https://github.com/SyaoranHinata/I.Mahjong（I.Mahjong-CAN，
M+ 字体授权，可商用/可改/可再分发，见 assets/fonts/LICENSE-IMahjong.txt）。
本脚本只在换字体/换变体时跑一次。

用法（本机系统 Python 没装 fontTools，用 uv 临时装一个）：

    uv run --with fonttools python3 tools/extract-imahjong.py
"""
from __future__ import annotations

import json
import pathlib

from fontTools.pens.recordingPen import DecomposingRecordingPen
from fontTools.ttLib import TTFont

ROOT = pathlib.Path(__file__).resolve().parent.parent
FONT = ROOT / "assets/fonts/I.MahjongCAN.otf"
OUT = ROOT / "assets/faces/src/can-contours.json"

# 我们的牌编号 → Unicode 麻将牌区码位（0=一万 … 33=中）
CODEPOINTS = (
    [0x1F007 + i for i in range(9)]      # 一万..九万
    + [0x1F019 + i for i in range(9)]    # 一筒..九筒
    + [0x1F010 + i for i in range(9)]    # 一索..九索
    + [0x1F000, 0x1F001, 0x1F002, 0x1F003, 0x1F006, 0x1F005, 0x1F004]  # 东南西北白發中
)


def to_contour(rec: list) -> list | None:
    """RecordingPen 的一条闭合子路径 → [起点, 指令...]。

    指令格式：
      ["l", x, y]                       直线
      ["q", x0,y0, ..., xn,yn]          TrueType 二次曲线段（中间是控制点）
      ["c", x1,y1, x2,y2, x,y]          三次贝塞尔段
    """
    start = None
    segs: list = []
    for op, args in rec:
        if op == "moveTo":
            start, segs = list(args[0]), []
        elif op == "lineTo":
            segs.append(["l", *args[0]])
        elif op == "qCurveTo":
            segs.append(["q", *[v for pt in args for v in pt]])
        elif op == "curveTo":
            pts = list(args)
            while len(pts) >= 3:
                segs.append(["c", *pts[0], *pts[1], *pts[2]])
                pts = pts[3:]
    return [start, segs] if start is not None else None


def split_contours(pen_value) -> list:
    out: list = []
    rec: list = []
    for item in pen_value:
        rec.append(item)
        if item[0] == "closePath":
            c = to_contour(rec)
            if c:
                out.append(c)
            rec = []
    return out


def main() -> None:
    font = TTFont(FONT)
    cmap = font.getBestCmap()
    glyphs = font.getGlyphSet()

    tiles = []
    for tid, cp in enumerate(CODEPOINTS):
        name = cmap[cp]
        pen = DecomposingRecordingPen(glyphs)
        glyphs[name].draw(pen)
        tiles.append({
            "id": tid,
            "codepoint": f"U+{cp:04X}",
            "glyph": name,
            "contours": split_contours(pen.value),
        })

    payload = {
        "source": "I.Mahjong-CAN（SyaoranHinata/I.Mahjong），M+ 字体授权",
        "units_per_em": font["head"].unitsPerEm,
        "box": [0, -127, 1361, 1687],
        "tiles": tiles,
    }
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(json.dumps(payload, ensure_ascii=False, separators=(",", ":")))
    print(f"写出 {OUT.relative_to(ROOT)}（{OUT.stat().st_size / 1024:.0f} KB，{len(tiles)} 张）")


if __name__ == "__main__":
    main()
