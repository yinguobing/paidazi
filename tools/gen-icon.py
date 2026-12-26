#!/usr/bin/env python3
"""生成游戏图标：一张"中"字麻将牌，圆角、象牙面、墨绿牌背。

为什么用"中"：麻将里辨识度最高的一个字，16×16 缩下去还是一个红方块，
不会糊成一团；比"一索"那只鸟扛缩。牌背露一点墨绿，跟游戏里的牌一致。

产物（`assets/icons/`）：
    icon-1024.png … icon-16.png   给窗口/文档用
    icon.ico                      Windows 可执行文件（多尺寸）
    icon.icns                     macOS 应用包
    icon-128.rgba                 原始像素（Bevy 装窗口图标要 RGBA 字节，
                                  这样运行时不用带 PNG 解码器）

主机图标铺满画布：牌面占满 1024，只在右下角错出 24px 墨绿牌背，圆角外透明。
不留外圈透明边——留了图标在桌面/任务栏上会整体缩小一圈，看着像描了白框。

如果当前目录有 `ohos/`，顺手生成鸿蒙桌面图标：
    ohos/…/media/foreground.png  透明底红"中"，位置和背景层对齐（分层视差用）
    ohos/…/media/background.png  整块牌面 + 墨绿牌背，铺满不透明，系统自己切圆角
    ohos/…/media/startIcon.png   启动页小图标，直接用主图缩到 144×144

用法：
    uv run --with pillow python tools/gen-icon.py
"""
from __future__ import annotations

import pathlib

from PIL import Image, ImageDraw

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "assets" / "icons"
FACE = ROOT / "assets" / "faces" / "png" / "33-Chun.png"

S = 1024            # 主图边长
PLATE = 1000        # 牌面边长，剩下的 24px 给右下角错出的牌背
RADIUS = 150        # 圆角
IVORY = (250, 244, 228, 255)
BACK = (23, 71, 51, 255)        # 墨绿（跟 tiles 的牌背一个色系）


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


def place_glyph(canvas: Image.Image, plate: int) -> None:
    """把"中"按牌面比例贴到左上角为原点的牌面上。占 58%，居中偏上一点。"""
    g = glyph()
    target = int(plate * 0.58)
    scale = target / g.width
    g = g.resize((target, int(g.height * scale)), Image.LANCZOS)
    gx = (plate - g.width) // 2
    gy = int((plate - g.height) / 2) - plate * 3 // 200
    canvas.alpha_composite(g, (gx, gy))


def build_tile(with_glyph: bool = True) -> Image.Image:
    """铺满画布的麻将牌：象牙牌面 + 右下错位墨绿牌背，只圆角外透明。"""
    canvas = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    off = S - PLATE

    # 牌背：往右下错开一点，露出一条墨绿，看着有厚度
    canvas.alpha_composite(rounded(PLATE, RADIUS, BACK), (off, off))

    # 象牙牌面，铺满左上角
    face = rounded(PLATE, RADIUS, IVORY)
    # 牌面上一圈很淡的内描边，缩小时边缘不会糊
    ImageDraw.Draw(face).rounded_rectangle(
        [3, 3, PLATE - 4, PLATE - 4], radius=RADIUS - 2,
        outline=(214, 205, 184, 255), width=3,
    )
    canvas.alpha_composite(face, (0, 0))

    if with_glyph:
        place_glyph(canvas, PLATE)
    return canvas


def build() -> Image.Image:
    return build_tile()


def build_ohos_foreground() -> Image.Image:
    """鸿蒙分层图标的前景：透明底，只有红"中"，位置和背景层的牌面一致。

    牌面、牌背都在背景层铺满，前景只留字；系统做视差/动效时字会跟着动，
    也不会再在牌身周围出现一圈边。
    """
    canvas = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    place_glyph(canvas, PLATE)
    return canvas


def build_ohos_background() -> Image.Image:
    """鸿蒙分层图标的背景：铺满的牌面 + 墨绿牌背，不透明。

    透明圆角处垫墨绿，系统会按桌面形状自己裁切；这样图标在桌面上是
    一块满幅的牌，不会缩在绿色底中间还带一圈深色边。
    """
    bg = Image.new("RGBA", (S, S), BACK)
    bg.alpha_composite(build_tile(with_glyph=False))
    return bg.convert("RGB")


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

    # 启动页图标：主图直接缩到 144×144，圆角外透明。
    build().resize((144, 144), Image.LANCZOS).save(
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
