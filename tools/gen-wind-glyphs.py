#!/usr/bin/env python3
"""把东南西北四个字烘成"印在台呢上"的贴图（带一圈柔光）。

为什么不用 3D 文字（Text2d）：Bevy 的 2D 渲染图只跑 2D 相机，3D 视图里
Text2d 根本不会被画出来（实测在桌心什么都看不见）。用一张贴图 + 一个面片
既稳，也能把**光晕**烘进去 —— 运行时只要调材质颜色就能让它"亮起来"。

用法：tools/gen-wind-glyphs.py
产出：assets/textures/wind/{east,south,west,north}.png（256×256，RGBA）
      assets/textures/wind/frame.png（同一个尺寸的圆角描边环，标庄家用）

**为什么庄家用"框"而不是金色**（用户 2026-11-17 的判断）：桌面四个方位字现在
同时表达两件事 —— 谁坐庄（金色）和轮到谁（更亮 + 呼吸）。两件都靠颜色/明度，
叠加时"庄家"这条信息会被"轮到谁"整个盖掉。拆成两条通道：
**框 = 庄家（静态）**、**发光 = 轮到谁（呼吸）**，互不覆盖。
"""
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = Path(__file__).resolve().parent.parent
FONT = ROOT / "assets/fonts/NotoSansSC-Medium.ttf"
OUT = ROOT / "assets/textures/wind"

# 字本身用偏白的象牙色，光晕也是同色 —— 运行时靠材质 base_color 染色，
# 所以这里烘中性的白，别把颜色写死。
INK = (255, 252, 244, 255)
SIZE = 256
GLYPH_PX = 178


def draw_glyph(char: str, px: int) -> Image.Image:
    font = ImageFont.truetype(str(FONT), px)
    img = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)
    # 用字形的实际包围盒居中（不同字的墨迹上下留白不一样）
    l, t, r, b = draw.textbbox((0, 0), char, font=font)
    draw.text(((SIZE - (r - l)) / 2 - l, (SIZE - (b - t)) / 2 - t), char,
              font=font, fill=INK)
    return img


def make(char: str) -> Image.Image:
    core = draw_glyph(char, GLYPH_PX)

    # 光晕：把字放大一点、模糊，压暗后垫在下面；再叠一层中等模糊做过渡
    halo = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    for px, blur, alpha in ((GLYPH_PX, 14, 150), (GLYPH_PX, 6, 110)):
        layer = draw_glyph(char, px)
        layer = layer.filter(ImageFilter.GaussianBlur(blur))
        # 只保留 alpha，颜色统一成字色
        a = layer.getchannel("A").point(lambda v: int(v * alpha / 255))
        tinted = Image.new("RGBA", (SIZE, SIZE), INK[:3] + (0,))
        tinted.putalpha(a)
        halo = Image.alpha_composite(halo, tinted)

    return Image.alpha_composite(halo, core)


# 框的几何（都在 256 px 的贴图里算）：字心 178 px ≈ 62.6 mm，板 90 mm，
# 所以 1 mm ≈ 2.84 px。留边 7 mm、线宽 2.5 mm、圆角 8 mm —— 线再细，
# 55° 俯角、一米开外就只剩 1~2 px，动起来会闪。
FRAME_INSET_PX = round(7.0 * 256 / 90)
FRAME_LINE_PX = round(2.5 * 256 / 90)
FRAME_RADIUS_PX = round(8.0 * 256 / 90)


def make_frame() -> Image.Image:
    """圆角描边的环。烘中性白，运行时靠材质 base_color 染色（跟字一样）。"""
    big = 4  # 4× 超采样再缩，圆角才不毛
    size = SIZE * big
    inset = FRAME_INSET_PX * big
    line = FRAME_LINE_PX * big
    radius = FRAME_RADIUS_PX * big
    img = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)
    draw.rounded_rectangle(
        [inset, inset, size - inset, size - inset],
        radius=radius,
        outline=INK,
        width=line,
    )
    return img.resize((SIZE, SIZE), Image.LANCZOS)


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    for name, char in (("east", "东"), ("south", "南"), ("west", "西"), ("north", "北")):
        img = make(char)
        path = OUT / f"{name}.png"
        img.save(path)
        print(f"{path.relative_to(ROOT)}  {img.size}")

    path = OUT / "frame.png"
    make_frame().save(path)
    print(f"{path.relative_to(ROOT)}  {SIZE}×{SIZE}（圆角框，标庄家）")


if __name__ == "__main__":
    main()
