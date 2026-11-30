#!/usr/bin/env python3
"""把一张米色绒布照片，变成能上绿、且纤维看得见的台呢贴图。

为什么要有这一步
----------------
现在台呢是"米色贴图 × 绿色 base_color"（`scene/mod.rs`：`srgb(0.095,0.47,0.34)`）。
两次乘法下来，照片里那点 ±4% 的纤维起伏被压到看不见 —— 0.24 米拍下来是一整块
纯绿（`footage/macro/0.24m-无景深.png`）。而台呢在近景里占三分之一画面。

所以换一个做法：**把贴图做成中性的细节图**（均值不变、只把纤维对比放大 k 倍），
颜色仍然由 `base_color` 控制。这样：
  1. 明度不许变 —— 台呢和牌背的 1.93:1 是调出来的（`docs/PLAN.md`），不能被这张图带偏；
  2. 换绿换蓝都不必重做贴图；
  3. 对比放大多少是一个数（`--boost`），可以当场调。

顺带重算法线：原来的法线是"从亮度高频算出来的便宜近似"，幅度接近 0，
等于贴着光也没起伏。这里用同一张细节图当高度场，斜率乘一个可调的 `--normal`。

用法：

    python3 tools/gen-felt.py --boost 4 --normal 1.2

产物：`assets/textures/felt_detail.jpg`（灰，均值同原图）
      `assets/textures/felt_detail_normal.jpg`
原图不动（`felt_diffuse.jpg` / `felt_normal.jpg` 留着对照）。
"""
from __future__ import annotations

import argparse
from pathlib import Path

import numpy as np
from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
TEX = ROOT / "assets" / "textures"

SRGB_TO_LIN = 2.4


def to_linear(a: np.ndarray) -> np.ndarray:
    """sRGB 0..1 → 线性光 0..1。贴图是 sRGB 解码进来的，做均值必须在光里做。"""
    return np.where(a <= 0.04045, a / 12.92, ((a + 0.055) / 1.055) ** SRGB_TO_LIN)


def to_srgb(a: np.ndarray) -> np.ndarray:
    a = np.clip(a, 0.0, 1.0)
    return np.where(a <= 0.0031308, a * 12.92, 1.055 * a ** (1 / SRGB_TO_LIN) - 0.055)


def _box1(a: np.ndarray, r: int, axis: int) -> np.ndarray:
    """一维盒式模糊（累积和实现，边缘补边）。"""
    if r < 1:
        return a
    n = a.shape[axis]
    pad = [(0, 0), (0, 0)]
    pad[axis] = (r + 1, r)
    p = np.pad(a, pad, mode="edge")
    c = np.cumsum(p, axis=axis)
    c = np.concatenate(
        [np.zeros_like(np.take(c, [0], axis=axis)), c], axis=axis
    )
    hi = np.take(c, range(2 * r + 1, 2 * r + 1 + n), axis=axis)
    lo = np.take(c, range(0, n), axis=axis)
    return (hi - lo) / (2 * r + 1)


def blur(a: np.ndarray, sigma: float) -> np.ndarray:
    """三次盒式模糊 ≈ 高斯。本机没有 scipy/cv2，也不值得为一个脚本装。"""
    r = max(1, round(sigma / 1.7))
    out = a.astype(np.float32)
    for _ in range(3):
        out = _box1(out, r, 0)
        out = _box1(out, r, 1)
    return out


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--src", default=str(TEX / "felt_diffuse.jpg"))
    ap.add_argument("--out", default=str(TEX / "felt_detail.jpg"))
    ap.add_argument(
        "--boost",
        type=float,
        default=4.0,
        help="纤维对比放大倍数（1 = 原样，太大就成砂纸）",
    )
    ap.add_argument(
        "--normal",
        type=float,
        default=1.2,
        help="法线强度（0.5 平、2 夸张）",
    )
    ap.add_argument(
        "--sigma",
        type=float,
        default=6.0,
        help="分离频率的半径，按 **1k 贴图** 上的像素算（1k 上 6 差不多是「纤维 vs 大块明暗」的分界）。"
        "实际用的时候会按分辨率折算 —— 4k 上就是 24 px，不然同样的物理尺度会被切错。",
    )
    ap.add_argument(
        "--target-std",
        type=float,
        default=0.08,
        help="细节图的目标标准差（线性光）。指数是**解**出来的，不是写死的："
        "同一张照片在 1k 上放大 3 倍和在 4k 上放大 3 倍出来的对比度差得远，"
        "写死指数会让「换高分辨率」反而更糊。",
    )
    args = ap.parse_args()

    src = Path(args.src)
    grey = Image.open(src).convert("L")
    lin = to_linear(np.asarray(grey, dtype=np.float32) / 255.0)

    # 均值（光里）—— 后面要一比一维持住
    mean_lin = float(lin.mean())

    # 像素半径要按分辨率折算：同一个物理尺度，4k 上的半径是 1k 的 4 倍
    scale = grey.size[0] / 1024.0
    sigma = args.sigma * scale

    # 低频 = 大块明暗（打光不匀、绒面整体起伏），高频 = 纤维
    low = blur(lin, sigma)
    detail = (lin + 1e-4) / (low + 1e-4)
    # 先夹住再解指数：夹一次比每次迭代都算分位数便宜得多
    detail = np.clip(detail, 0.5, 2.0)

    # 放大对比。指数是**解出来的**：目标是细节图的标准差落到 `--target-std`。
    # 写死指数会掉进一个坑 —— 同一张照片 1k 放大 3 倍出来是砂纸，4k 放大 3 倍
    # 出来还是平的（每像素的高频占比更小），于是"换高分辨率"反而更糊。
    lo, hi = 0.5, 8.0
    for _ in range(24):
        p = 0.5 * (lo + hi)
        d = np.power(detail, p, dtype=np.float32)
        d /= float(d.mean())
        if float(np.std(mean_lin * d)) < args.target_std:
            lo = p
        else:
            hi = p
    boosted = np.power(detail, 0.5 * (lo + hi), dtype=np.float32)
    boosted /= boosted.mean()

    out_lin = np.clip(mean_lin * boosted, 0.0, 1.0)
    out_srgb = to_srgb(out_lin)
    Image.fromarray((out_srgb * 255.0).round().astype(np.uint8), "L").save(
        args.out, quality=94
    )

    # 法线：先用**平滑过的**高度场求斜率。
    #
    # 第一版直接在原始高频上 `np.gradient`，于是每一个像素的斜率都由相邻两个像素
    # 的**噪点差**决定 —— 出来是彩虹色的胡椒盐（`/tmp/detail-zoom.png` 右半边），
    # 打上光就是砂纸。纤维是"成簇"的，斜率必须在簇的尺度上算：
    # 先按 2 px 平滑，再把斜率系数从 24 压到 6，出来的才是起伏不是噪声。
    height = blur(boosted, 2.0 * scale)
    gy, gx = np.gradient(height)
    # 像素间距随分辨率变细，梯度随之变小 —— 要让"同一个物理斜率"得到同一个法线，
    # 系数得跟着分辨率放大
    k = args.normal * 6.0 * scale
    nx, ny, nz = -gx * k, -gy * k, np.ones_like(height)
    ln = np.sqrt(nx * nx + ny * ny + nz * nz)
    rgb = np.stack([nx / ln, ny / ln, nz / ln], axis=-1)
    enc = np.clip(rgb * 0.5 + 0.5, 0.0, 1.0)
    npath = Path(args.out).with_name(Path(args.out).stem + "_normal.jpg")
    Image.fromarray((enc * 255.0).round().astype(np.uint8), "RGB").save(npath, quality=94)

    # 报数：均值必须没变，对比度要明显变大
    before = float(np.std(to_linear(np.asarray(grey, dtype=np.float32) / 255.0)))
    after = float(np.std(out_lin))
    print(f"源图 {src.name} {grey.size}")
    print(f"均值（线性）{mean_lin:.4f} → {float(out_lin.mean()):.4f}  （必须几乎一样）")
    print(f"标准差     {before:.4f} → {after:.4f}  （放大 {after / before:.2f}×）")
    print(f"细节图 {Path(args.out).name}")
    print(f"法线图 {npath.name}")


if __name__ == "__main__":
    main()
