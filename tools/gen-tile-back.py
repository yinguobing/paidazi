#!/usr/bin/env python3
"""烘牌背：墨绿背板 + 一圈象牙窄边 + 一条刻线。

**这一圈边是功能件。** 台呢压深以后牌背（墨绿）和台呢（深绿）的明度差只有 1.9:1，
一整圈牌墙看过去像一块板。牌墙要"一张一张"读出来，靠的不是牌背和台呢的颜色差
（那样台呢就永远不能深），而是**牌和牌之间的亮边**：相邻两张各有一条浅边，中间是
1.2 mm 的缝，屏幕上是"亮-暗-亮"的网格，台呢压多深都不影响。

尺寸是量出来的（坐姿机位、2560 宽）：一张牌背约 31 px ≈ 31 mm，也就是 **1 px/mm**。
- 窄边 4.5% 牌宽 = 1.4 mm ≈ 1.4 px：正好在"读得出来"的门槛上。实测牌墙那一带的
  行平均梯度 0.96 → 7.06，亮度极差 36 → 131。
- 刻线 0.4 mm ≈ 0.4 px：坐姿下看不出来，近景/结算时才是一条线 —— 所以它只是第二档
  细节，别指望它救台呢。
- 团花（`--motif`，默认**关**）：0.31 mm 的团花在近景里像一块脏印，1.1 mm 的糊成
  一坨，2.3 mm 的像贴纸。这个尺寸没有中间地带，所以默认不出。

用法：
    python3 tools/gen-tile-back.py                  # 覆盖 assets/textures/tile_back_*.png
    python3 tools/gen-tile-back.py --sheet /tmp/x.png   # 另存一张大图（albedo | normal）
    python3 tools/gen-tile-back.py --no-rim         # 不出边（对照用）
    python3 tools/gen-tile-back.py --motif          # 加中心团花（读不出来，只做对比）
    python3 tools/gen-tile-back.py --loading        # 出加载界面那一套（金色团花，另存一组图）
    python3 tools/gen-tile-back.py --loading --frame  # 加载版再套一圈金线（默认不套）
"""
from __future__ import annotations

import argparse
import pathlib

import numpy as np
from PIL import Image, ImageFilter

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "assets/textures"

# 牌背墨绿：与 Rust 侧 `green_color`（srgb 0.090,0.280,0.200）一致
FIELD = (0x17, 0x47, 0x33)
# 边：比牌身象牙暗一档的暖白 —— 它是"背板上印的一圈"，不该比牌面亮
RIM = (0x9C, 0x92, 0x76)
# 刻纹：凹槽里的墨（比底色再暗一档）
INK = (0x0B, 0x26, 0x1B)
# 加载界面的金：偏暖的哑光金（不起镜面，免得被那盏主光打爆）
GOLD = (0xC9, 0xA2, 0x5B)
GOLD_METAL = 0.85

W, H = 512, 728                 # 26 × 36 mm 的牌背（0.7036 ≈ 512/728）
RIM_W = 0.045                   # 边宽（占牌宽）→ 1.4 mm，桌上约 2.4 px
INSET = 0.085                   # 细框离牌边
LINE_W = 0.012                  # 刻线宽（1% 牌宽 ≈ 0.23 mm，贴图上约 5 px）

# 高度：边是微微凸起（+），刻纹是凹槽（−）。单位随意，法线按梯度算
RIM_RAISE = 0.28
GROOVE = 0.55
BEVEL = 1.6                     # 倒角宽度（像素）
NORMAL_STRENGTH = 1.35

FIELD_ROUGH = 0.44
RIM_ROUGH = 0.30
INK_ROUGH = 0.56


def rosette(cx, cy, r, petals=8, width=2.0):
    """八瓣小团花（只出掩码，交给调用方上色/挖槽）。"""
    from PIL import ImageDraw
    m = Image.new("L", (W, H), 0)
    d = ImageDraw.Draw(m)
    for i in range(petals):
        a = 2 * np.pi * i / petals
        px, py = cx + np.cos(a) * r * 0.55, cy + np.sin(a) * r * 0.55
        rr = r * 0.45
        d.ellipse([px - rr, py - rr, px + rr, py + rr], outline=255, width=int(width))
    d.ellipse([cx - r * 0.22, cy - r * 0.22, cx + r * 0.22, cy + r * 0.22], outline=255, width=int(width))
    return m


def build(rim=True, motif=False, gold=False, frame=True):
    from PIL import ImageDraw
    rng = np.random.default_rng(7)

    # --- 1. 底：墨绿 + 极细噪点（塑料不是纯色）--------------------
    a = np.zeros((H, W, 3), np.float32)
    a[:] = np.array(FIELD, np.float32) / 255.0
    a += (rng.normal(0, 0.006, (H, W, 1))).astype(np.float32)
    a = np.clip(a, 0, 1)

    # 高度场：0 = 背板面
    height = np.zeros((H, W), np.float32)

    # --- 2. 刻纹掩码（先画，边上色时再合成）------------------------
    ink = Image.new("L", (W, H), 0)
    d = ImageDraw.Draw(ink)
    x0, y0 = int(W * INSET), int(H * INSET)
    x1, y1 = W - x0, H - y0
    lw = max(2, int(W * LINE_W))
    d.rectangle([x0, y0, x1, y1], outline=255, width=lw)
    # 细框里再收一条更细的（双线才有"刻"的层次）
    j = int(W * 0.016)
    d.rectangle([x0 + j, y0 + j, x1 - j, y1 - j], outline=255, width=max(2, lw // 2))
    if motif:
        # 中心团花：**默认不出**。实测 0.3 mm 的团花在近景里像一块脏印，
        # 1.1 mm 的又糊成一坨（见 docs/PLAN.md）。要出就用 --motif。
        ro = rosette(W / 2, H / 2, W * 0.17, width=max(2, lw))
        ink = Image.fromarray(np.maximum(np.asarray(ink), np.asarray(ro)))
    if gold:
        # 加载界面专用：牌放大 2.6 倍（牌背约 400×570 px），团花和金线才读得出来。
        # 金色是**嵌进凹槽的金属**，所以粗糙度/金属度按金给，法线照旧是凹槽。
        gold_ink = Image.new("L", (W, H), 0)
        gd = ImageDraw.Draw(gold_ink)
        if frame:
            k = int(W * 0.075)
            gd.rectangle([k, k, W - k, H - k], outline=255, width=max(2, int(W * 0.022)))
        ro = rosette(W / 2, H / 2, W * 0.30, width=max(2, int(W * 0.020)))
        gd.bitmap((0, 0), ro, fill=255)
        ink = gold_ink

    m_ink = np.asarray(ink.filter(ImageFilter.GaussianBlur(0.6)), np.float32) / 255.0

    # --- 3. 边 + 刻纹上色 -----------------------------------------
    rim_mask = np.zeros((H, W), np.float32)
    if rim:
        rw = int(W * RIM_W)
        rim_mask[:rw, :] = 1
        rim_mask[-rw:, :] = 1
        rim_mask[:, :rw] = 1
        rim_mask[:, -rw:] = 1
        rim_mask = np.asarray(
            Image.fromarray((rim_mask * 255).astype(np.uint8)).filter(ImageFilter.GaussianBlur(0.8)),
            np.float32,
        ) / 255.0
    col_rim = np.array(RIM, np.float32) / 255.0
    col_ink = np.array(GOLD if gold else INK, np.float32) / 255.0
    a = a * (1 - rim_mask[..., None]) + col_rim * rim_mask[..., None]
    a = a * (1 - m_ink[..., None]) + col_ink * m_ink[..., None]

    # --- 4. 高度场：边凸起，刻纹凹下 ------------------------------
    height += RIM_RAISE * rim_mask
    height -= GROOVE * m_ink
    # 倒角：整张高度场糊一下再算梯度，边缘才有"圆角"而不是刀口
    height = np.asarray(
        Image.fromarray(((height + 1.0) * 127.5).clip(0, 255).astype(np.uint8)).filter(
            ImageFilter.GaussianBlur(BEVEL)
        ),
        np.float32,
    ) / 127.5 - 1.0

    gy, gx = np.gradient(height)
    nx = -gx * NORMAL_STRENGTH * (W / 512.0)
    ny = gy * NORMAL_STRENGTH * (H / 728.0)
    nz = np.ones_like(nx)
    ln = np.sqrt(nx * nx + ny * ny + nz * nz)
    nmap = np.stack([nx / ln * 0.5 + 0.5, ny / ln * 0.5 + 0.5, nz / ln * 0.5 + 0.5], 2)

    # --- 5. 粗糙度：边亮一点、刻纹哑一点 ---------------------------
    rough = FIELD_ROUGH + (RIM_ROUGH - FIELD_ROUGH) * rim_mask + (INK_ROUGH - FIELD_ROUGH) * m_ink
    mr = np.zeros((H, W, 3), np.float32)
    mr[..., 1] = rough.clip(0, 1)
    # 金是金属：B 通道 = 金属度。绿色背板是塑料（0）
    mr[..., 2] = (GOLD_METAL * m_ink) if gold else 0.0

    prefix = "tile_back_load" if gold else "tile_back"
    out = {
        f"{prefix}_albedo.png": (a * 255).clip(0, 255).astype(np.uint8),
        f"{prefix}_normal.png": (nmap * 255).clip(0, 255).astype(np.uint8),
        f"{prefix}_mr.png": (mr * 255).clip(0, 255).astype(np.uint8),
    }
    return out


def main() -> None:
    global RIM_W
    ap = argparse.ArgumentParser()
    ap.add_argument("--sheet", help="另存一张示意图")
    ap.add_argument("--no-rim", action="store_true", help="不出边（对照）")
    ap.add_argument("--motif", action="store_true", help="出中心团花（默认不出：这个尺寸读不出来）")
    ap.add_argument("--loading", action="store_true", help="出加载界面那一套（金色团花，牌放大 2.6 倍才看得清）")
    ap.add_argument("--frame", action="store_true", help="加载版加一圈金线内框（默认不要：单团花更干净）")
    ap.add_argument("--rim-width", type=float, default=RIM_W)
    args = ap.parse_args()
    RIM_W = args.rim_width

    imgs = build(
        rim=not args.no_rim and not args.loading,
        motif=args.motif or args.loading,
        gold=args.loading,
        frame=args.frame,
    )
    OUT.mkdir(parents=True, exist_ok=True)
    for name, arr in imgs.items():
        Image.fromarray(arr).save(OUT / name)
        print("wrote", OUT / name)
    if args.sheet:
        keys = sorted(imgs)
        a = Image.fromarray(imgs[keys[0]])
        n = Image.fromarray(imgs[keys[1]])
        sheet = Image.new("RGB", (a.width * 2 + 24, a.height), (30, 30, 30))
        sheet.paste(a, (0, 0))
        sheet.paste(n, (a.width + 24, 0))
        sheet.save(args.sheet)
        print("wrote", args.sheet)


if __name__ == "__main__":
    main()
