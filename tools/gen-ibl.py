#!/usr/bin/env python3
"""把 Poly Haven 的室内 HDRI 烘成 Bevy 用的 IBL 贴图（环境光）。

Bevy 的 `EnvironmentMapLight` 要两张**立方体贴图**：
- `diffuse_map`：漫反射辐照度（很糊，尺寸小）
- `specular_map`：镜面预过滤（带 mip 链，越糊的 mip 对应越粗糙，Bevy 按粗糙度选层）

没有 toktx / cmgen 这类工具，就在这边自己算，直接输出原始 RGBA8 二进制
（`assets/ibl/{diffuse,specular}.bin`，face 顺序 +X -X +Y -Y +Z -Z），
Rust 那边用 `Image::new(..., TextureDimension::Cube, ...)` 直接装成贴图。

- 漫反射：球谐（SH，L=2）投影 + 重建 —— 这就是"辐照度"的标准近似，天然平滑无接缝。
- 镜面：按 mip 逐级做越来越强的等距柱状高斯模糊，再投影到立方体各面。
  不是物理精确的 GGX，但粗糙度→模糊的映射在观感上是对的。

用法：
    python3 tools/gen-ibl.py /tmp/hdri/wooden_lounge_4k.hdr
"""
from __future__ import annotations

import argparse
import pathlib

import numpy as np
from PIL import Image, ImageFilter

# 同目录下有个 gen-hdri-backdrop.py（文件名带连字符，只能走 importlib）
import importlib.util

_spec = importlib.util.spec_from_file_location(
    "gen_hdri_backdrop", pathlib.Path(__file__).with_name("gen-hdri-backdrop.py")
)
_mod = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(_mod)
read_hdr = _mod.read_hdr


ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "assets" / "ibl"

# 立方体六面，顺序与 Bevy / 图形 API 一致：+X -X +Y -Y +Z -Z
FACES: list[tuple[np.ndarray, np.ndarray, np.ndarray]] = [
    (np.array([1.0, 0, 0]), np.array([0.0, 0, -1]), np.array([0.0, 1, 0])),
    (np.array([-1.0, 0, 0]), np.array([0.0, 0, 1]), np.array([0.0, 1, 0])),
    (np.array([0.0, 1, 0]), np.array([1.0, 0, 0]), np.array([0.0, 0, 1])),
    (np.array([0.0, -1, 0]), np.array([1.0, 0, 0]), np.array([0.0, 0, -1])),
    (np.array([0.0, 0, 1.0]), np.array([1.0, 0, 0]), np.array([0.0, 1, 0])),
    (np.array([0.0, 0, -1.0]), np.array([-1.0, 0, 0]), np.array([0.0, 1, 0])),
]


def dirs_for_face(size: int, face: int) -> np.ndarray:
    """某一面上每个像素对应的单位方向向量，(size, size, 3)。"""
    right, up, fwd = FACES[face]
    s = np.linspace(-1.0, 1.0, size, dtype=np.float32)
    u, v = np.meshgrid(s, s)
    d = fwd[None, None, :] + right[None, None, :] * u[:, :, None] + up[None, None, :] * v[:, :, None]
    return d / np.linalg.norm(d, axis=2, keepdims=True)


def sample_equirect(equi: np.ndarray, dirs: np.ndarray) -> np.ndarray:
    """按方向在等距柱状图上做双线性采样。equi: (H, W, 3)。"""
    h, w = equi.shape[:2]
    x = np.arctan2(dirs[..., 0], dirs[..., 2]) / (2 * np.pi) + 0.5  # 0..1
    y = np.arccos(np.clip(dirs[..., 1], -1.0, 1.0)) / np.pi  # 0 顶 .. 1 底
    px = np.clip(x * (w - 1), 0, w - 1)
    py = np.clip(y * (h - 1), 0, h - 1)
    x0 = np.floor(px).astype(np.int32)
    y0 = np.floor(py).astype(np.int32)
    x1 = np.minimum(x0 + 1, w - 1)
    y1 = np.minimum(y0 + 1, h - 1)
    fx = (px - x0)[..., None]
    fy = (py - y0)[..., None]
    top = equi[y0, x0] * (1 - fx) + equi[y0, x1] * fx
    bot = equi[y1, x0] * (1 - fx) + equi[y1, x1] * fx
    return top * (1 - fy) + bot * fy


def sh_basis(d: np.ndarray) -> np.ndarray:
    """实球谐（L<=2），返回 (..., 9)。"""
    x, y, z = d[..., 0], d[..., 1], d[..., 2]
    return np.stack(
        [
            0.282095 + 0 * x,
            0.488603 * y,
            0.488603 * z,
            0.488603 * x,
            1.092548 * x * y,
            1.092548 * y * z,
            0.315392 * (3 * z * z - 1),
            1.092548 * x * z,
            0.546274 * (x * x - y * y),
        ],
        axis=-1,
    )


def project_sh(equi: np.ndarray) -> np.ndarray:
    """把等距柱状图投影到 SH L=2（带立体角权重），返回 (9, 3)。"""
    h, w = equi.shape[:2]
    # 像素中心方向
    theta = (np.arange(h) + 0.5) / h * np.pi  # 0..pi（上到下）
    phi = (np.arange(w) + 0.5) / w * 2 * np.pi - np.pi
    th, ph = np.meshgrid(theta, phi, indexing="ij")
    d = np.stack(
        [np.sin(th) * np.sin(ph), np.cos(th), np.sin(th) * np.cos(ph)], axis=-1
    ).astype(np.float32)
    weight = (np.sin(th) * (np.pi / h) * (2 * np.pi / w))[..., None]
    basis = sh_basis(d)
    coeffs = np.einsum("hwk,hwc->kc", basis * weight, equi)
    # 重建卷积系数（Lambert 核，L<=2 时前 3 个系数有缩放）
    normalize = np.array([np.pi, 2 * np.pi / 3, 2 * np.pi / 3, 2 * np.pi / 3,
                           np.pi / 4, np.pi / 4, np.pi / 4, np.pi / 4, np.pi / 4])
    return coeffs * normalize[:, None]


def render_sh(coeffs: np.ndarray, size: int) -> np.ndarray:
    """用 SH 系数重建六面（很平滑）。"""
    faces = []
    for f in range(6):
        d = dirs_for_face(size, f)
        faces.append(sh_basis(d) @ coeffs)
    return np.stack(faces)


def render_equirect_faces(equi: np.ndarray, size: int) -> np.ndarray:
    return np.stack([sample_equirect(equi, dirs_for_face(size, f)) for f in range(6)])


def blur_equirect(equi: np.ndarray, radius: float) -> np.ndarray:
    """等距柱状图上做模糊：水平方向环绕、垂直方向按边缘延拓。

    两遍一维盒式模糊（够近似高斯了），比 PIL 省事，也不受浮点格式限制。
    """
    if radius <= 0:
        return equi
    r = max(1, int(round(radius)))
    out = equi
    # 水平（环绕 360°）
    k = min(r, max(1, out.shape[1] // 4))
    band = np.concatenate([out[:, -k:], out, out[:, :k]], axis=1)
    acc = np.zeros_like(out)
    for i in range(2 * k + 1):
        acc += band[:, i : i + out.shape[1]]
    out = acc / (2 * k + 1)
    # 垂直（边缘延拓）
    k = min(r, max(1, out.shape[0] // 4))
    band = np.pad(out, ((k, k), (0, 0), (0, 0)), mode="edge")
    acc = np.zeros_like(out)
    for i in range(2 * k + 1):
        acc += band[i : i + out.shape[0]]
    return acc / (2 * k + 1)


def to_bytes(faces: np.ndarray) -> bytes:
    """(6, s, s, 3) 的线性值 → RGBA8（clamp + sRGB 编码）。"""
    rgb = np.clip(faces, 0.0, 1.0)
    srgb = np.where(rgb <= 0.0031308, rgb * 12.92, 1.055 * np.power(rgb, 1 / 2.4) - 0.055)
    rgba = np.empty(faces.shape[:3] + (4,), dtype=np.uint8)
    rgba[..., :3] = (np.clip(srgb, 0, 1) * 255).astype(np.uint8)
    rgba[..., 3] = 255
    return rgba.tobytes()


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("hdr")
    ap.add_argument("--exposure", type=float, default=1.0)
    args = ap.parse_args()

    equi = read_hdr(args.hdr) * args.exposure
    # 反向：线性 HDR → 先压到 0~1（Reinhard），后面算卷积都在这个范围内
    equi = equi / (1.0 + equi)

    OUT.mkdir(parents=True, exist_ok=True)

    diffuse = render_sh(project_sh(equi), 32)
    (OUT / "diffuse.bin").write_bytes(to_bytes(diffuse))
    print("diffuse.bin", diffuse.shape, (OUT / "diffuse.bin").stat().st_size // 1024, "KB")

    # 镜面：只做一层，但预先模糊到"中等粗糙度"。
    # Bevy 的 specular_map 理论上要 6 级 mip 按粗糙度选层；未压缩贴图的多 mip 上传
    # 在 Bevy 0.20 里只对压缩格式走通，这里干脆给一张已经糊过的贴图 —— 房间很暗，
    # 想要的正是"柔和的整体反光"，不是镜面倒影。
    spec = render_equirect_faces(blur_equirect(equi, 8.0), 64)
    (OUT / "specular.bin").write_bytes(to_bytes(spec))
    sizes = [64]
    total = (OUT / "specular.bin").stat().st_size // 1024
    print("specular.bin", sizes, total, "KB")


if __name__ == "__main__":
    main()
