#!/usr/bin/env python3
"""把 Poly Haven 的 CC0 室内 HDRI 转成"模糊背景板"贴图。

为什么费事自己解 HDR：ffmpeg 的 Radiance 解码器在这个文件上直接报错
（Picture size 0x0 invalid）。RGBE 格式本身很简单，自己解反而稳。

流程：Radiance RGBE → 线性浮点 → Reinhard 映射到 0~1 → gamma → JPEG，
然后高斯模糊 + 压暗，最后只留一张 2048×1024 的等距柱状图。

用法：
    python3 tools/gen-hdri-backdrop.py /tmp/hdri/wooden_lounge.hdr \\
        assets/textures/room_blur.jpg --exposure 1.2 --blur 14 --darken 0.5
"""
from __future__ import annotations

import argparse

import numpy as np
from PIL import Image, ImageFilter


def read_hdr(path: str) -> np.ndarray:
    """读 Radiance .hdr（RGBE），返回线性浮点 RGB，形状 (h, w, 3)。"""
    data = open(path, "rb").read()
    # 头：若干行文本，直到空行
    pos = 0
    while True:
        end = data.index(b"\n", pos)
        line = data[pos:end]
        pos = end + 1
        if not line or line == b"\r":
            break
    # 分辨率行：形如 "-Y 512 +X 1024"
    end = data.index(b"\n", pos)
    res = data[pos:end].split()
    pos = end + 1
    if res[0] != b"-Y" or res[2] != b"+X":
        raise SystemExit(f"不支持的分辨率行: {res!r}")
    height, width = int(res[1]), int(res[3])

    rgb = np.zeros((height, width, 3), dtype=np.float32)
    for y in range(height):
        if width >= 8 and width < 32768 and data[pos] == 2 and data[pos + 1] == 2:
            # 新式：分通道 RLE
            if (data[pos + 2] << 8 | data[pos + 3]) != width:
                raise SystemExit("RLE 行宽不符")
            pos += 4
            channels = np.empty((4, width), dtype=np.uint8)
            for c in range(4):
                x = 0
                while x < width:
                    count = int(data[pos])
                    pos += 1
                    if count > 128:
                        run = count - 128
                        channels[c, x : x + run] = data[pos]
                        pos += 1
                        x += run
                    else:
                        channels[c, x : x + count] = np.frombuffer(
                            data, dtype=np.uint8, count=count, offset=pos
                        )
                        pos += count
                        x += count
            e = channels[3].astype(np.int32)
            scale = np.where(e > 0, np.exp2(e - 136.0), 0.0).astype(np.float32)
            rgb[y] = channels[:3].transpose(1, 0) * scale[:, None]
        else:
            # 旧式：直接 RGBE
            px = np.frombuffer(data, dtype=np.uint8, count=width * 4, offset=pos)
            pos += width * 4
            px = px.reshape(width, 4).astype(np.float32)
            e = px[:, 3]
            scale = np.where(e > 0, np.exp2(e - 136.0), 0.0)
            rgb[y] = px[:, :3] * scale[:, None]
    return rgb


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("src")
    ap.add_argument("dst")
    ap.add_argument("--exposure", type=float, default=1.0)
    ap.add_argument("--blur", type=float, default=14.0)
    ap.add_argument("--darken", type=float, default=1.0)
    ap.add_argument("--width", type=int, default=2048)
    args = ap.parse_args()

    linear = read_hdr(args.src) * args.exposure
    # Reinhard：HDR 直接压会一片白，这样能保住暗部的暖色
    mapped = linear / (1.0 + linear)
    srgb = np.where(
        mapped <= 0.0031308,
        mapped * 12.92,
        1.055 * np.power(np.clip(mapped, 0, None), 1 / 2.4) - 0.055,
    )
    img = Image.fromarray((np.clip(srgb, 0, 1) * 255).astype(np.uint8))

    height = round(args.width * img.height / img.width)
    img = img.resize((args.width, height), Image.LANCZOS)
    if args.blur > 0:
        img = img.filter(ImageFilter.GaussianBlur(args.blur))
    if args.darken != 1.0:
        arr = np.asarray(img).astype(np.float32) * args.darken
        img = Image.fromarray(np.clip(arr, 0, 255).astype(np.uint8))
    img.save(args.dst, quality=90, optimize=True)
    print(f"{args.dst}: {img.size[0]}x{img.size[1]}")


if __name__ == "__main__":
    main()
