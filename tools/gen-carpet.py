#!/usr/bin/env python3
"""把一张地毯照片做成桌上能用的贴图（方块裁切 + 缩放 + 可选法线）。

为什么要有这一步：
1. **不裁**：整幅都留着（四边的边框也是地毯的一部分）。裁成正方形会让地毯变小、
   桌边的地面露出来。尺寸靠缩放解决：长边 1600 就够（3.6 m 的地毯 ≈ 440 px/m）。
2. 原图 2304×1728 的 png 有 8.8 MB，进仓库太大，缩到 1600×1200 的 jpg。
3. 地毯的起伏（绒头、绣线）在光照下应该有一点法线，光秃秃一张照片看着像贴纸。
   法线从亮度的高频算出来 —— 这是一招便宜的近似，不是真的扫描法线。

用法：

    python3 tools/gen-carpet.py ~/Downloads/carpet.png
    python3 tools/gen-carpet.py ~/Downloads/carpet.png --normal 1.2

产物：`assets/textures/carpet_diffuse.jpg`（和 `carpet_normal.jpg`）。
"""
from __future__ import annotations

import argparse
import pathlib
import subprocess

import numpy as np

ROOT = pathlib.Path(__file__).resolve().parent.parent
TEX = ROOT / "assets" / "textures"


def decode(path: pathlib.Path) -> np.ndarray:
    out = subprocess.run(
        ["ffmpeg", "-v", "error", "-i", str(path), "-f", "rawvideo",
         "-pix_fmt", "rgb24", "-"],
        capture_output=True, check=True,
    ).stdout
    return np.frombuffer(out, dtype=np.uint8).reshape(-1, 3).astype(np.float32) / 255.0


def probe_size(path: pathlib.Path) -> tuple[int, int]:
    out = subprocess.run(
        ["ffprobe", "-v", "error", "-select_streams", "v:0",
         "-show_entries", "stream=width,height", "-of", "csv=p=0", str(path)],
        capture_output=True, check=True, text=True,
    ).stdout.strip()
    w, h = out.split(",")
    return int(w), int(h)


def square_crop(w: int, h: int) -> str:
    """中心裁成正方形（`--crop` 时才用）。"""
    side = min(w, h)
    return f"crop={side}:{side}:{(w - side) // 2}:{(h - side) // 2}"


def to_jpg(src: pathlib.Path, dst: pathlib.Path, filters: str, quality: int) -> None:
    subprocess.run(
        ["ffmpeg", "-v", "error", "-y", "-i", str(src),
         "-vf", filters, "-q:v", str(max(2, min(31, int(31 - quality / 100 * 29)))),
         str(dst)],
        check=True,
    )


def normal_from_luma(path: pathlib.Path, strength: float) -> np.ndarray:
    """从亮度算一张切空间法线图（Sobel，绿通道朝上 = glTF/Bevy 的约定）。"""
    w, h = probe_size(path)
    rgb = decode(path).reshape(h, w, 3)
    luma = (0.2126 * rgb[..., 0] + 0.7152 * rgb[..., 1] + 0.0722 * rgb[..., 2]).astype(np.float32)
    # 先糊一下：照片的噪点和绒头的高频如果全进法线，牌桌会像砂纸
    k = np.array([1.0, 4.0, 6.0, 4.0, 1.0]) / 16.0
    luma = np.apply_along_axis(lambda m: np.convolve(m, k, mode="same"), 0, luma)
    luma = np.apply_along_axis(lambda m: np.convolve(m, k, mode="same"), 1, luma)
    gy, gx = np.gradient(luma)
    nx = -gx * strength
    ny = gy * strength  # 屏幕 y 朝下，法线图里绿朝上
    nz = np.ones_like(luma)
    norm = np.sqrt(nx * nx + ny * ny + nz * nz)
    return np.stack([nx / norm, ny / norm, nz / norm], axis=-1)


def write_image(rgb: np.ndarray, dst: pathlib.Path) -> None:
    h, w, _ = rgb.shape
    raw = (np.clip(rgb, 0.0, 1.0) * 255.0).astype(np.uint8).tobytes()
    subprocess.run(
        ["ffmpeg", "-v", "error", "-y",
         "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", f"{w}x{h}", "-i", "-",
         "-q:v", "2", str(dst)],
        input=raw, check=True,
    )


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("src", type=pathlib.Path)
    ap.add_argument("--size", type=int, default=1600, help="长边缩到多少像素")
    ap.add_argument("--crop", action="store_true",
                    help="裁成正方形（默认不裁：整幅留着，四边的边框也是毯子的一部分）")
    ap.add_argument("--quality", type=int, default=90, help="jpg 质量（2~100）")
    ap.add_argument("--normal", type=float, default=0.0,
                    help="同时出一张法线图，数值是强度（0 = 不出；1.0 起步，大了像砂纸）")
    args = ap.parse_args()

    w, h = probe_size(args.src)
    print(f"原图 {w}×{h}")
    TEX.mkdir(parents=True, exist_ok=True)
    diffuse = TEX / "carpet_diffuse.jpg"
    if args.crop:
        filters = f"{square_crop(w, h)},scale={args.size}:{args.size}"
        shape = f"{args.size}²"
    else:
        # 长边缩到 size，短边按比例（`-2` 保证是偶数，编码器要求）
        filters = f"scale={args.size}:-2"
        shape = f"长边 {args.size}"
    to_jpg(args.src, diffuse, filters, args.quality)
    ow, oh = probe_size(diffuse)
    print(f"整幅缩到 {ow}×{oh}（{shape}）→ {diffuse.relative_to(ROOT)} "
          f"（{diffuse.stat().st_size / 1024:.0f} KB）")

    if args.normal > 0:
        nrm = normal_from_luma(diffuse, args.normal)
        target = TEX / "carpet_normal.jpg"
        write_image(nrm * 0.5 + 0.5, target)
        print(f"法线图（强度 {args.normal}）→ {target.relative_to(ROOT)} "
              f"（{target.stat().st_size / 1024:.0f} KB）")


if __name__ == "__main__":
    main()
