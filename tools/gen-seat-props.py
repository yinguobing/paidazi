#!/usr/bin/env python3
"""烘三个座位上的私人物品贴图（`assets/textures/props/`）。

物件本身是 Bevy 基本体拼的（见 `crates/majiang-app/src/seat_props.rs`），这里只
烘几张必须有字/图案的小图：

  book_cover.png   陈老师的《古文观止》封面
  phone_screen.png 苏苏亮着的手机屏（聊天界面，不出现任何真实 App 的界面）
  taxi_tag.png     老炮车钥匙上的出租车牌挂坠

全部是自己画的，不引自外部素材；字形用仓库里已有的字体（朱雀仿宋 / 思源黑体）。

用法：
    python3 tools/gen-seat-props.py
"""
from __future__ import annotations

import random
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "assets" / "textures" / "props"
FANGSONG = ROOT / "assets" / "fonts" / "ZhuqueFangsong-Regular.ttf"
SANS = ROOT / "assets" / "fonts" / "NotoSansSC-Medium.ttf"


def font(path: Path, size: int) -> ImageFont.FreeTypeFont:
    return ImageFont.truetype(str(path), size)


def book_cover() -> Image.Image:
    """深蓝布面线装书，米色签条上写书名，右下角一方小印。"""
    w, h = 512, 320
    img = Image.new("RGB", (w, h), (28, 40, 66))
    rnd = random.Random(7)
    px = img.load()
    # 布纹：极轻的横竖织纹 + 噪点（缩到桌面上看不出来，大图不至于是一块死色）
    for y in range(h):
        for x in range(w):
            n = rnd.randint(-6, 6) + (3 if (x // 3 + y // 3) % 2 == 0 else -2)
            r, g, b = px[x, y]
            px[x, y] = (
                max(0, min(255, r + n)),
                max(0, min(255, g + n)),
                max(0, min(255, b + n)),
            )
    d = ImageDraw.Draw(img)
    # 双线边框
    d.rectangle((18, 18, w - 19, h - 19), outline=(171, 146, 92), width=3)
    d.rectangle((28, 28, w - 29, h - 29), outline=(120, 99, 60), width=1)

    # 竖排签条：右侧偏中，传统题签的位置
    label = (318, 44, 438, 276)
    d.rectangle(label, fill=(232, 218, 186))
    d.rectangle((label[0] + 4, label[1] + 4, label[2] - 5, label[3] - 5),
                outline=(146, 117, 74), width=2)
    f = font(FANGSONG, 46)
    for i, ch in enumerate("古文观止"):
        l, t, r, b = d.textbbox((0, 0), ch, font=f)
        x = (label[0] + label[2]) / 2 - (l + r) / 2
        y = label[1] + 18 + i * 50
        d.text((x, y), ch, font=f, fill=(38, 31, 26))

    # 左下：红色小印「陈」
    d.rounded_rectangle((58, 218, 102, 262), radius=4, fill=(166, 48, 38))
    f2 = font(FANGSONG, 30)
    l, t, r, b = d.textbbox((0, 0), "陈", font=f2)
    d.text((80 - (l + r) / 2, 240 - (t + b) / 2), "陈", font=f2, fill=(244, 230, 208))
    return img


def phone_screen() -> Image.Image:
    """屏幕朝上的聊天界面：粉橙渐变壁纸 + 两条气泡 + 一颗未读红点。"""
    w, h = 512, 288
    img = Image.new("RGB", (w, h), (0, 0, 0))
    d = ImageDraw.Draw(img)
    # 壁纸渐变：桃粉 → 淡紫
    for y in range(h):
        t = y / (h - 1)
        r = int(250 - 36 * t)
        g = int(186 - 40 * t)
        b = int(170 + 62 * t)
        d.line([(0, y), (w, y)], fill=(r, g, b))
    # 顶部状态栏
    d.rectangle((0, 0, w, 26), fill=(40, 30, 48))
    f_small = font(SANS, 16)
    d.text((16, 5), "15:42", font=f_small, fill=(246, 238, 236))
    d.rounded_rectangle((w - 58, 8, w - 16, 19), radius=3, outline=(246, 238, 236), width=2)
    d.rectangle((w - 54, 11, w - 24, 16), fill=(158, 224, 156))
    # 联系人栏
    d.rectangle((0, 26, w, 70), fill=(246, 238, 236))
    d.ellipse((18, 34, 48, 64), fill=(196, 168, 128))
    d.text((58, 40), "二姨夫", font=font(SANS, 22), fill=(52, 44, 46))
    # 对方气泡（左）
    d.rounded_rectangle((24, 88, 262, 144), radius=14, fill=(255, 250, 246))
    d.text((42, 103), "奶茶到了，先放你那边", font=font(SANS, 20), fill=(54, 46, 48))
    # 我方气泡（右）
    d.rounded_rectangle((272, 160, 482, 216), radius=14, fill=(156, 226, 170))
    d.text((290, 175), "马上来，打完这把", font=font(SANS, 20), fill=(36, 52, 40))
    # 底部输入条
    d.rounded_rectangle((24, 244, 488, 276), radius=16, fill=(255, 250, 246))
    d.text((42, 250), "说点什么…", font=font(SANS, 16), fill=(160, 146, 146))
    # 未读红点
    d.ellipse((w - 30, 34, w - 14, 50), fill=(233, 74, 62))
    return img


def taxi_tag() -> Image.Image:
    """钥匙扣上的小黄牌：黑格子 + 「出租」。"""
    w, h = 128, 64
    img = Image.new("RGB", (w, h), (244, 194, 44))
    d = ImageDraw.Draw(img)
    # 顶边一条出租车的黑白格
    for i in range(w // 8):
        d.rectangle((i * 8, 0, i * 8 + 7, 10), fill=(28, 28, 30) if i % 2 == 0 else (248, 240, 220))
    f = font(SANS, 36)
    l, t, r, b = d.textbbox((0, 0), "出租", font=f)
    d.text(((w - (r - l)) / 2 - l, (h - (b - t)) / 2 - t + 4), "出租", font=f, fill=(26, 24, 22))
    return img


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    book_cover().save(OUT / "book_cover.png")
    phone_screen().save(OUT / "phone_screen.png")
    taxi_tag().save(OUT / "taxi_tag.png")
    for p in sorted(OUT.iterdir()):
        print(f"  {p.name:18s} {p.stat().st_size / 1024:7.1f} KB")


if __name__ == "__main__":
    main()
