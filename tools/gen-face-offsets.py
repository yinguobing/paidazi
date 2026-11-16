#!/usr/bin/env python3
"""算出每张牌面图案相对画布中心的偏移，生成 Rust 表。

素材（`assets/faces/png/`）里每张图的墨迹留白并不一致：一萬上留 168 px、下留 129 px，
五萬是上 102 / 下 129。直接按画布中心铺到牌面上，图案看起来就偏了。
这里对每张图取"墨迹包围盒中心"，和画布中心求差，运行时用来把采样窗口挪过去。

用法：
    python3 tools/gen-face-offsets.py
"""
from __future__ import annotations

import pathlib

import numpy as np
from PIL import Image

ROOT = pathlib.Path(__file__).resolve().parent.parent
FACES = ROOT / "assets" / "faces" / "png"
OUT = ROOT / "crates" / "majiang-app" / "src" / "face_offsets.rs"

# 与 scene.rs 里的 FACE_FILES 顺序一致（索引 = 牌的 id）
ORDER = (
    [f"{i - 1:02d}-Man{i}.png" for i in range(1, 10)]
    + [f"{i + 8:02d}-Pin{i}.png" for i in range(1, 10)]
    + [f"{i + 17:02d}-Sou{i}.png" for i in range(1, 10)]
    + ["27-Ton.png", "28-Nan.png", "29-Shaa.png", "30-Pei.png",
       "31-Haku.png", "32-Hatsu.png", "33-Chun.png"]
)


def offset(path: pathlib.Path) -> tuple[float, float]:
    im = np.asarray(Image.open(path).convert("L"), dtype=np.float32)
    h, w = im.shape
    ink = im < 140
    if not ink.any():
        return (0.0, 0.0)
    cols = np.where(ink.any(axis=0))[0]
    rows = np.where(ink.any(axis=1))[0]
    cx = (cols.min() + cols.max()) / 2.0
    cy = (rows.min() + rows.max()) / 2.0
    return ((cx / (w - 1)) - 0.5, (cy / (h - 1)) - 0.5)


def main() -> None:
    table = []
    for name in ORDER:
        path = FACES / name
        if not path.exists():
            raise SystemExit(f"缺图：{path}")
        table.append(offset(path))

    body = ",\n    ".join(f"({dx:.5}, {dy:.5})" for dx, dy in table)
    OUT.write_text(
        "//! 34 张牌面图案相对画布中心的偏移（uv 单位）。\n"
        "//!\n"
        "//! 由 `tools/gen-face-offsets.py` 从 `assets/faces/png/` 里算出来：素材每张图的\n"
        "//! 墨迹留白不一样，直接按画布中心铺到牌面上图案会偏。**不要手改**。\n"
        "\n"
        f"pub const FACE_OFFSETS: [(f32, f32); {len(table)}] = [\n    {body},\n];\n"
    )
    print(f"face_offsets.rs: {len(table)} 张，最大偏移 "
          f"x={max(abs(dx) for dx, _ in table):.3f} y={max(abs(dy) for _, dy in table):.3f}")


if __name__ == "__main__":
    main()
