#!/usr/bin/env python3
"""生成游戏图标：一张"中"字麻将牌，圆角、象牙面、墨绿牌背、一点投影。

为什么用"中"：麻将里辨识度最高的一个字，16×16 缩下去还是一个红方块，
不会糊成一团；比"一索"那只鸟扛缩。牌背露一点墨绿，跟游戏里的牌一致。

产物（`assets/icons/`）：
    icon-1024.png … icon-16.png   给窗口/文档用
    icon.ico                      Windows 可执行文件（多尺寸）
    icon.icns                     macOS 应用包
    icon-128.rgba                 原始像素（Bevy 装窗口图标要 RGBA 字节，
                                  这样运行时不用带 PNG 解码器）

如果当前目录有 `ohos/`，顺手生成鸿蒙桌面图标：
    ohos/AppScope/resources/base/media/foreground.png  墨绿台呢底上的"中"字牌（透明底）
    ohos/AppScope/resources/base/media/background.png  墨绿台呢（满幅不透明）
    ohos/entry/src/main/resources/base/media/…         同上副本
    ohos/entry/src/main/resources/base/media/startIcon.png  启动页小图标
分层图标前景必须留在中心安全区里，所以牌比桌面版小一圈，见 build_ohos_*。

用法：
    uv run --with pillow python tools/gen-icon.py
"""
from __future__ import annotations

import pathlib

from PIL import Image, ImageDraw, ImageFilter

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "assets" / "icons"
FACE = ROOT / "assets" / "faces" / "png" / "33-Chun.png"

S = 1024            # 主图边长
PLATE = 800         # 牌面边长
RADIUS = 120        # 圆角
IVORY = (250, 244, 228, 255)
BACK = (23, 71, 51, 255)        # 墨绿（跟 tiles 的牌背一个色系）
SHADOW = (0, 0, 0, 70)


def glyph() -> Image.Image:
    """把"中"从牌面图里抠出来：象牙底去掉，只留红字。"""
    face = Image.open(FACE).convert("RGB")
    px = face.load()
    w, h = face.size
    mask = Image.new("L", (w, h), 0)
    mp = mask.load()
    xs, ys = [], []
    for y in range(h):
        for x in range(w):
            r, g, b = px[x, y]
            # 象牙底是 (250,244,228) 附近；偏红偏暗的才是笔画
            if r - g > 40 or (r < 200 and g < 160):
                mp[x, y] = 255
                xs.append(x)
                ys.append(y)
    if not xs:
        raise SystemExit("没从牌面里抠出字")
    box = (min(xs) - 8, min(ys) - 8, max(xs) + 9, max(ys) + 9)
    out = Image.new("RGBA", face.size, (0, 0, 0, 0))
    out.paste(face, (0, 0), mask)
    return out.crop(box)


def rounded(size: int, radius: int, fill) -> Image.Image:
    layer = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    ImageDraw.Draw(layer).rounded_rectangle(
        [0, 0, size - 1, size - 1], radius=radius, fill=fill
    )
    return layer


def build() -> Image.Image:
    canvas = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    left = (S - PLATE) // 2

    # 投影
    shadow = rounded(PLATE, RADIUS, SHADOW).filter(ImageFilter.GaussianBlur(26))
    canvas.alpha_composite(shadow, (left, left + 26))

    # 牌背：往右下错开一点，露出一条墨绿，看着有厚度
    canvas.alpha_composite(rounded(PLATE, RADIUS, BACK), (left + 20, left + 20))

    # 象牙牌面
    face = rounded(PLATE, RADIUS, IVORY)
    # 牌面上一圈很淡的内描边，缩小时边缘不会糊
    ImageDraw.Draw(face).rounded_rectangle(
        [3, 3, PLATE - 4, PLATE - 4], radius=RADIUS - 2,
        outline=(214, 205, 184, 255), width=3,
    )
    canvas.alpha_composite(face, (left, left))

    # 中：占牌面的 58%，居中偏上一点点（视觉重心）
    g = glyph()
    target = int(PLATE * 0.58)
    scale = target / g.width
    g = g.resize((target, int(g.height * scale)), Image.LANCZOS)
    gx = left + (PLATE - g.width) // 2
    gy = left + int((PLATE - g.height) / 2) - 12
    canvas.alpha_composite(g, (gx, gy))
    return canvas


OHOS_PLATE = 560            # 前景牌边长，留在中心安全区（约 2/3 画幅）内
OHOS_RADIUS = 84
OHOS_BACK_OFFSET = 16


def build_ohos_foreground() -> Image.Image:
    """鸿蒙分层图标的前景：透明底，一块"中"字牌。

    系统会把前景和背景一起裁成桌面形状，所以内容要收紧：牌面 + 错位的牌背
    连同投影都留在中心安全区附近，避免被圆角/圆形裁掉。
    """
    canvas = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    left = (S - OHOS_PLATE - OHOS_BACK_OFFSET) // 2

    shadow = rounded(OHOS_PLATE, OHOS_RADIUS, (0, 0, 0, 60)).filter(
        ImageFilter.GaussianBlur(14)
    )
    canvas.alpha_composite(shadow, (left, left + 14))

    canvas.alpha_composite(
        rounded(OHOS_PLATE, OHOS_RADIUS, BACK),
        (left + OHOS_BACK_OFFSET, left + OHOS_BACK_OFFSET),
    )

    face = rounded(OHOS_PLATE, OHOS_RADIUS, IVORY)
    ImageDraw.Draw(face).rounded_rectangle(
        [3, 3, OHOS_PLATE - 4, OHOS_PLATE - 4], radius=OHOS_RADIUS - 2,
        outline=(214, 205, 184, 255), width=3,
    )
    canvas.alpha_composite(face, (left, left))

    g = glyph()
    target = int(OHOS_PLATE * 0.58)
    scale = target / g.width
    g = g.resize((target, int(g.height * scale)), Image.LANCZOS)
    gx = left + (OHOS_PLATE - g.width) // 2
    gy = left + int((OHOS_PLATE - g.height) / 2) - 8
    canvas.alpha_composite(g, (gx, gy))
    return canvas


def build_ohos_background() -> Image.Image:
    """鸿蒙分层图标的背景：墨绿台呢，中心略亮、四周压暗。"""
    top = (34, 92, 66)
    bottom = (18, 57, 41)
    img = Image.new("RGB", (S, S))
    px = img.load()
    cx = cy = (S - 1) / 2
    for y in range(S):
        ty = y / (S - 1)
        base_r = top[0] + (bottom[0] - top[0]) * ty
        base_g = top[1] + (bottom[1] - top[1]) * ty
        base_b = top[2] + (bottom[2] - top[2]) * ty
        for x in range(S):
            dx = (x - cx) / cx
            dy = (y - cy) / cy
            d = min(1.0, (dx * dx + dy * dy) ** 0.5)
            light = 1.12 - 0.28 * d  # 中心提亮 12%，边缘压暗 16%
            px[x, y] = (
                min(255, int(base_r * light)),
                min(255, int(base_g * light)),
                min(255, int(base_b * light)),
            )
    return img


def write_ohos_icons() -> None:
    """写鸿蒙工程的桌面图标和启动页图标；仓库里没有 ohos/ 就跳过。"""
    ohos = ROOT / "ohos"
    if not ohos.is_dir():
        return
    fg = build_ohos_foreground()
    bg = build_ohos_background()

    media_dirs = [
        ohos / "AppScope" / "resources" / "base" / "media",
        ohos / "entry" / "src" / "main" / "resources" / "base" / "media",
    ]
    for media in media_dirs:
        if not media.is_dir():
            continue
        fg.save(media / "foreground.png")
        bg.save(media / "background.png")

    # 启动页图标：把牌裁到只剩一圈小边距，144×144 透明底。
    bbox = fg.getchannel("A").getbbox()
    if bbox:
        pad = 10
        box = (
            max(0, bbox[0] - pad),
            max(0, bbox[1] - pad),
            min(S, bbox[2] + pad),
            min(S, bbox[3] + pad),
        )
        side = max(box[2] - box[0], box[3] - box[1])
        crop = Image.new("RGBA", (side, side), (0, 0, 0, 0))
        crop.alpha_composite(fg.crop(box), ((side - (box[2] - box[0])) // 2,
                                           (side - (box[3] - box[1])) // 2))
        crop.resize((144, 144), Image.LANCZOS).save(
            ohos / "entry" / "src" / "main" / "resources" / "base" / "media" / "startIcon.png"
        )


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    master = build()
    master.save(OUT / "icon-1024.png")
    sizes = [512, 256, 128, 64, 48, 32, 16]
    for s in sizes:
        master.resize((s, s), Image.LANCZOS).save(OUT / f"icon-{s}.png")
    # Windows / macOS 的多尺寸容器
    master.save(
        OUT / "icon.ico",
        sizes=[(s, s) for s in [16, 24, 32, 48, 64, 128, 256]],
    )
    master.save(
        OUT / "icon.icns",
        sizes=[(s, s) for s in [16, 32, 64, 128, 256, 512, 1024]],
    )
    # 窗口图标要的是裸 RGBA，省得运行时再解 PNG
    (OUT / "icon-128.rgba").write_bytes(
        master.resize((128, 128), Image.LANCZOS).tobytes("raw", "RGBA")
    )
    write_ohos_icons()
    for p in sorted(OUT.iterdir()):
        print(f"  {p.name:16s} {p.stat().st_size / 1024:7.1f} KB")


if __name__ == "__main__":
    main()
