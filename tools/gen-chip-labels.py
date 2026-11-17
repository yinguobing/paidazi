#!/usr/bin/env python3
"""把白底黑字的书法字图，转成能直接烘到 3D 筹码面上的牌面贴图。

来源：用户下载的 6 张图（`~/Downloads/buttons/*.png`，2304×1728，白底黑字）。
它们不能直接当贴图用 —— 白底会变成一块白方块，而且字在画面里的位置/大小每张都不一样。
这里做三件事：

1. **白底 → 透明**：alpha = 1 − 亮度。书法是黑字白底，这样边缘的飞白也被保留下来
   （不是硬抠二值，笔画边缘的抗锯齿和枯笔都能留住）。
2. **按墨迹裁边**：每张图里字的占比不同（"碰"占得满、"过"偏上），先量出墨迹的
   包围盒，再裁到那个框。否则每颗筹码上的字大小会不一样。
3. **居中排进方形牌面**：字占牌面的 `INK_RATIO`（0.72），墨色 `INK_COLOR`，
   底是象牙 —— 结果是"一颗象牙筹码上刻着一个字"，可以直接贴到牌的正面。

输出：`assets/labels/<字>.png`（512×512，RGB，无 alpha —— 底面已经烘好，
挂在 3D 面上不需要透明通道，也就不会有透明排序问题）。

用法：
    python3 tools/gen-chip-labels.py            # 从默认目录读
    python3 tools/gen-chip-labels.py 某目录     # 换源目录
"""

import sys
from pathlib import Path

import numpy as np
from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "assets" / "labels"
SRC = Path.home() / "Downloads" / "buttons"

SIZE = 512
INK_RATIO = 0.86
# 竖向预拉伸：**默认 1.0，不拉伸。**
#
# 第一版把字竖向拉了 1.744 倍（=1/cos55°）来抵消俯视压缩，用户否了：
# "不要做故意拉伸"。现在改成用**几何**解决 —— 筹码朝玩家倾斜，
# 让牌面接近垂直于视线（见 `chips::CHIP_TILT_DEG`），贴图保持原比例。
# 真要试拉伸可以用 `--stretch 1.744`。
DEFAULT_STRETCH = 1.0
# 墨色：不是纯黑。纯黑在暖光下会发死，带一点暖褐更像研开的墨
INK = (36, 30, 24)
# 「胡」的反色版：红底 + 象牙字。用户 2026-11-17 定：胡是这一局唯一的高光，
# 做成一整颗朱红漆钮、字是浅的，跟其余五颗象牙钮区分开。
# 红不是纯红（纯红在 4000K 暖光下会偏橙、像报错框），取偏深的朱：
RED_PAPER = (150, 42, 34)
RED_INK = (246, 241, 227)

# 底面：**纯白**。这张图是"乘在材质底色上"的，不是成品色 ——
# 白纸 × 象牙底色 = 象牙，墨色 × 象牙底色 = 暖黑。
# 之前烘成成品象牙色（246,241,227）时，贴到筹码面上会和牌身的象牙差一档，
# 牌面会露出一块方块。
PAPER = (255, 255, 255)


def ink_alpha(img: Image.Image) -> np.ndarray:
    """白底黑字 → alpha。alpha = 1 − 亮度/255，再按 1% 分位归一化。"""
    lum = np.asarray(img.convert("L"), dtype=np.float32) / 255.0
    a = 1.0 - lum
    # 纸不是纯白（有的图带一点灰），把最亮的一小撮压到 0，避免整张图都蒙一层
    lo = np.percentile(a, 99.0)
    if lo > 0:
        a = np.clip(a / lo, 0.0, 1.0)
    return a


def bbox(a: np.ndarray, thresh: float = 0.06) -> tuple[int, int, int, int]:
    """墨迹包围盒（含 1% 边距）。太小的噪点不算 —— 书法图边缘常有扫描灰。"""
    m = a > thresh
    ys, xs = np.where(m)
    if len(ys) == 0:
        raise ValueError("整张图没有墨迹")
    y0, y1, x0, x1 = ys.min(), ys.max(), xs.min(), xs.max()
    return int(y0), int(y1) + 1, int(x0), int(x1) + 1


def bake_direct(
    path: Path,
    size: int,
    paper: tuple[int, int, int] = PAPER,
    ink: tuple[int, int, int] = INK,
    suffix: str = "",
) -> Path:
    """`--no-fit`：**只做白底→乘色图**，不裁、不缩放构图。

    用户重新裁好了 1024×1024、字的视觉重心已经在中心，所以这张图里
    "字在哪、多大"就是最终效果 —— 我们只把它变成"会乘材质底色的图"：
    纸 → 纯白（乘象牙还是象牙），墨 → 暖黑（乘象牙得到暖黑）。
    """
    img = Image.open(path)
    a = ink_alpha(img)
    rgb = np.zeros((*a.shape, 3), dtype=np.float32)
    for c in range(3):
        rgb[:, :, c] = ink[c] * a + paper[c] * (1.0 - a)
    out = Image.fromarray(np.clip(rgb, 0, 255).astype(np.uint8))
    if out.width != size:
        out = out.resize((size, size), Image.LANCZOS)
    OUT.mkdir(parents=True, exist_ok=True)
    dst = OUT / f"{path.stem}{suffix}.png"
    out.save(dst, optimize=True)
    tag = "反色" if suffix else "直接采用（不裁不缩构图）"
    print(f"{path.name:<10} {tag} → {dst.relative_to(ROOT)}")
    return dst


def bake(path: Path, stretch: float) -> Path:
    img = Image.open(path)
    a = ink_alpha(img)
    y0, y1, x0, x1 = bbox(a)
    a = a[y0:y1, x0:x1]
    h, w = a.shape

    # 等比缩放到"最长边 = SIZE × INK_RATIO"；判断长短边时把竖向拉伸也算进去，
    # 这样拉伸后仍然塞得进牌面
    scale = (SIZE * INK_RATIO) / max(h * stretch, w)
    nw, nh = max(1, round(w * scale)), max(1, round(h * scale * stretch))
    ink = Image.fromarray((a * 255).astype(np.uint8), "L").resize((nw, nh), Image.LANCZOS)
    alpha = np.asarray(ink, dtype=np.float32) / 255.0

    canvas = np.zeros((SIZE, SIZE, 3), dtype=np.float32)
    canvas[:] = PAPER
    oy, ox = (SIZE - nh) // 2, (SIZE - nw) // 2
    patch = canvas[oy : oy + nh, ox : ox + nw]
    for c in range(3):
        patch[:, :, c] = INK[c] * alpha + PAPER[c] * (1.0 - alpha)
    canvas[oy : oy + nh, ox : ox + nw] = patch

    OUT.mkdir(parents=True, exist_ok=True)
    dst = OUT / f"{path.stem}.png"
    Image.fromarray(np.clip(canvas, 0, 255).astype(np.uint8)).save(dst, optimize=True)
    # 报一下字占了多少，方便看有没有裁歪
    print(f"{path.name:<10} 墨迹 {w}×{h} → 牌面 {nw}×{nh}  ({dst.relative_to(ROOT)})")
    return dst


def main() -> None:
    args = [a for a in sys.argv[1:]]
    stretch = DEFAULT_STRETCH
    if "--stretch" in args:
        i = args.index("--stretch")
        stretch = float(args[i + 1])
        del args[i : i + 2]
    direct = "--no-fit" in args
    if direct:
        args.remove("--no-fit")
    src = Path(args[0]) if args else SRC
    files = sorted(src.glob("*.png"))
    if not files:
        raise SystemExit(f"{src} 里没有 png")
    for f in files:
        if direct:
            bake_direct(f, SIZE)
            # 胡再来一张反色版（红底象牙字）：按钮用，见 `mechanism::backs`
            if f.stem == "胡":
                bake_direct(f, SIZE, RED_PAPER, RED_INK, "_red")
        else:
            bake(f, stretch)


if __name__ == "__main__":
    main()
