#!/usr/bin/env python3
"""烘桌面上"印上去"的几样东西：桌心光点 + 三家 AI 的座位名牌。

为什么烘成贴图而不是用 3D 文字：Bevy 的 2D 渲染图只跑 2D 相机，3D 视图里
`Text2d` 一行字都画不出来（实测桌心空着）。贴图 + 面片既稳，也能把**光晕**烘进去 ——
运行时只染材质颜色，就能做"轮到谁谁亮"。

名牌只做 AI 那三家：自己那侧不用印（谁不知道自己是谁）。
座位名跟 `play.rs` 的 `SeatSpec` 一致；改名要重跑这个脚本。

用法：tools/gen-table-labels.py
产出：
  assets/textures/labels/dot.png          桌心光点（软边圆点，运行时染色）
  assets/textures/labels/seat{1,2,3}.png  三家 AI 的座位名牌（深色底板 + 象牙字）
  assets/textures/labels/tray_circle.png / tray_case.png  两块侧托板上的竖排刻字
  assets/textures/labels/numeral_{01..32}.png  那一格数字（汉字，透明底，漆红）

为什么不运行时排字：3D 视图里 `Text2d` 一行都画不出来（见上），所以数字提前烘成
32 张透明小图，运行时只换材质的贴图；固定字（第/圈/局）跟它们一起烘在一张图上。
"""
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = Path(__file__).resolve().parent.parent
FONT = ROOT / "assets/fonts/NotoSansSC-Medium.ttf"
OUT = ROOT / "assets/textures/labels"

INK = (255, 252, 244, 255)
# 名牌 160 × 32 mm，2.8 px/mm（牌越浅，近沿越不会被立着的牌挡住）
PLATE = (448, 123)
# 座位 1/2/3 的名字（座位 0 是玩家自己，那一侧不印）
# 四家都印：用户 2026-11-18 定"四家都挂名牌下"，自己那侧也补一块
# 名牌上的名字。座位 3 是「陈老师」——「老陈」只是老炮嘴里的叫法。
# 三个字的名牌要留意宽度：`plate_w` 按最长名字定，改完看一遍截图。
NAMES = {0: "你", 1: "老炮", 2: "苏苏", 3: "陈老师"}


def halo(layer: Image.Image, blur: int, alpha: int) -> Image.Image:
    """把一层 alpha 模糊成光晕，颜色统一成字色。"""
    blurred = layer.filter(ImageFilter.GaussianBlur(blur))
    a = blurred.getchannel("A").point(lambda v: int(v * alpha / 255))
    tinted = Image.new("RGBA", layer.size, INK[:3] + (0,))
    tinted.putalpha(a)
    return tinted


def dot() -> Image.Image:
    """软边圆点：中间实、外圈渐隐（烘焙的光晕）。"""
    size = 128
    img = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    r = size * 0.22
    d.ellipse((size / 2 - r, size / 2 - r, size / 2 + r, size / 2 + r), fill=INK)
    return Image.alpha_composite(halo(img, 14, 190), img)


def plate(name: str) -> Image.Image:
    """座位牌：深色底板 + 象牙字；名字靠左，右边半块留给**累计分**。

    底板是必须的：台呢深绿、带绒布纹理，字直接压上去对比度不够（远看是一片浅色糊影）。
    累计分（"余 12 / 欠 4"）运行时用铜色字模拼在同一块底板上 —— 用户 2026-11-18：
    "积分不再额外添加背景，使用名字牌背景即可"，所以这里不挖槽。
    """
    img = Image.new("RGBA", PLATE, (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    d.rounded_rectangle(
        (6, 6, PLATE[0] - 6, PLATE[1] - 6),
        radius=18,
        fill=(10, 22, 16, 150),
        outline=(200, 196, 180, 60),
        width=2,
    )
    # 记分槽：右侧 40%，比底板再深一档，像挖出来的一格
    text = Image.new("RGBA", PLATE, (0, 0, 0, 0))
    td = ImageDraw.Draw(text)
    font = ImageFont.truetype(str(FONT), 70)
    l, t, r, b = td.textbbox((0, 0), name, font=font)
    # 名字**右对齐到分栏线**（60 mm 处，1~2 个字都贴着这条线），积分紧跟在后面 ——
    # 居中的话"你"和"老炮"右沿差一截，积分反而离得远（用户："名字与积分之间距离太大"）
    td.text((int(PLATE[0] * 0.46) - (r - l) - l, (PLATE[1] - (b - t)) / 2 - t),
            name, font=font, fill=INK)
    glow = halo(text, 7, 120)
    return Image.alpha_composite(Image.alpha_composite(img, glow), text)


# --- 侧托板上的圈/局 ---------------------------------------------------------
#
# 直接印在木托板上（用户判过：象牙小牌"字小、跟手牌外形像、抢注意力"），
# 竖排。**两块板**：远的一块「第 N 圈」、近的一块「第 N 局」——
# 中间那道分隔线会被读成「一」，所以干脆断开成两块木头。
# 尺寸跟 `sideboard.rs` 的常量一一对应。
BOARD_MM = (32.0, 54.0)      # 每块板的顶面（x 外伸 × z 沿桌沿）
BOARD_PPM = 12               # 12 px/mm → 384 × 648
INK_RED = (242, 112, 82, 255)  # 漆红：跟玩家名字的象牙色分开；要够亮才压得住黑漆
PANEL = (10, 7, 5, 255)       # 漆底：字压在中调棕木上只有 2.5:1，垫一层实心的黑漆
CHINESE = ["一", "二", "三", "四", "五", "六", "七", "八", "九", "十",
           "十一", "十二", "十三", "十四", "十五", "十六", "十七", "十八",
           "十九", "二十", "二十一", "二十二", "二十三", "二十四", "二十五",
           "二十六", "二十七", "二十八", "二十九", "三十", "三十一", "三十二"]
#: 一块板上的三格：上「第」、中数字、下「圈 / 局」（板中心为 0）
SLOT_Z = (-17.0, 0.0, 17.0)
GLYPH_MM = 12.0
NUM_MM = (24.0, 15.0)  # 数字那一格（= sideboard.rs 的 NUM_SIZE）
#: 数字的墨迹最多占多大。格子是 24 × 15 mm，留边不是为了好看 ——
#: 墨迹**超出格子就真的被面片切掉**（十三 以前按固定字号排，二十一以后三个字直接把
#: 两边切平）。所以这里按墨迹实测尺寸收敛字号，而不是按字数分两档。
NUM_INK_MM = (21.0, 12.0)


def px(mm: float) -> int:
    return int(round(mm * BOARD_PPM))


def board(bottom: str) -> Image.Image:
    """一块板的顶面：竖排「第 · 数字位 · 圈/局」。透明底叠在木纹上。

    木头的材质（清漆高光、粗糙度）交给 3D，这里只管漆字。
    """
    w, h = px(BOARD_MM[0]), px(BOARD_MM[1])
    img = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    # 先垫一层近黑的漆底：字直接压在中调红棕木上，肉眼就是"红字压红木"，
    # 实测对比度只有 1.9:1（WCAG 大字也要 3:1）。垫底之后字是"亮红压在黑漆上"。
    inset_x, inset_y = px(2.5), px(2.0)
    d.rounded_rectangle(
        (inset_x, inset_y, w - inset_x, h - inset_y),
        radius=px(4.0),
        fill=PANEL,
    )
    font = ImageFont.truetype(str(FONT), px(GLYPH_MM))
    cx = px(BOARD_MM[0] / 2.0)
    for text, z in (("第", SLOT_Z[0]), (bottom, SLOT_Z[2])):
        l, t, r, b = d.textbbox((0, 0), text, font=font)
        cy = px(z + BOARD_MM[1] / 2.0)
        d.text((cx - (r - l) / 2 - l, cy - (b - t) / 2 - t), text, font=font, fill=INK_RED)
    return img


def numeral(n: int) -> Image.Image:
    """板上的那一格数字：透明底、漆红，单独一张（运行时换贴图）。

    字号不是按字数拍的，是**量出来的**：从 `GLYPH_MM` 往下收，直到墨迹装进
    `NUM_INK_MM`。一、九这种单个字保持 12 mm；十一…二十 收到 9 mm 左右还宽宽松松；
    二十一…三十二 三个字只能收到 7 mm 一档，但不切边。
    """
    ppm = 24
    w, h = int(NUM_MM[0] * ppm), int(NUM_MM[1] * ppm)
    img = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    text = CHINESE[n - 1]

    size = GLYPH_MM
    while True:
        font = ImageFont.truetype(str(FONT), int(round(size * ppm)))
        l, t, r, b = d.textbbox((0, 0), text, font=font)
        if (r - l) <= NUM_INK_MM[0] * ppm and (b - t) <= NUM_INK_MM[1] * ppm:
            break
        size -= 0.5
        assert size > 4.0, f"{n}「{text}」缩到 {size} mm 还装不进 {NUM_INK_MM}"
    d.text(((w - (r - l)) / 2 - l, (h - (b - t)) / 2 - t), text, font=font, fill=INK_RED)
    return img, size


def numeral_ink(img: Image.Image) -> tuple[int, int]:
    bb = img.split()[3].getbbox()
    return bb[2] - bb[0], bb[3] - bb[1]


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    p = OUT / "dot.png"
    dot().save(p)
    print(f"{p.relative_to(ROOT)}")
    for seat, name in NAMES.items():
        p = OUT / f"seat{seat}.png"
        plate(name).save(p)
        print(f"{p.relative_to(ROOT)}  {name}")
    for name, bottom in (("tray_circle.png", "圈"), ("tray_case.png", "局")):
        p = OUT / name
        board(bottom).save(p)
        print(f"{p.relative_to(ROOT)}  {bottom}")
    for n in range(1, len(CHINESE) + 1):
        p = OUT / f"numeral_{n:02}.png"
        img, size = numeral(n)
        ink = numeral_ink(img)
        img.save(p)
        # 墨迹必须留在画布内：出了边就不是"留白不够"，是面片直接切字
        assert ink[0] < NUM_MM[0] * 24 and ink[1] < NUM_MM[1] * 24, f"{n} 墨迹 {ink} 出界"
        if n in (1, 10, 11, 13, 20, 21, 29, 32):
            print(f"  {p.name}  {CHINESE[n - 1]:<4} 字号 {size:>4.1f} mm  墨迹 "
                  f"{ink[0] / 24:.1f} × {ink[1] / 24:.1f} mm")
    print(f"{OUT.relative_to(ROOT)}/numeral_01..{len(CHINESE):02}.png  （{len(CHINESE)} 张）")


if __name__ == "__main__":
    main()
