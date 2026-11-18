#!/usr/bin/env python3
"""烘结算区的两块牌子：**番牌**（木签）和**荒庄牌**（黑漆大牌）。

用户定的形制：
  胡牌以后"将'缺门''自摸'这类附加效果也做成木质标牌显示在赢家桌面上"，
  荒庄"也可以做成牌，不过要和其它木牌样式有较大差异——它不是胡牌的附加属性，
  是一种'结果'"。

所以这是**两种**东西，不是同一套牌换个字：
  番牌   40 × 62 mm  浅黄杨木、黑漆字、右下朱红番值 —— 是"这局的属性"，几条并排
  荒庄牌 120 × 62 mm 深炭黑漆、象牙字、暗红细边 —— 是"这一局的结果"，一块压场

番名是**封闭词汇表**（`crates/majiang-core/src/score.rs` 里 13 个 + 荒庄），
所以每张都能提前烘；番值跟着地方规矩变（`rules.fan`），所以番值不烘进名字里 ——
运行时按 `FanValue` 决定印什么字（`＋2` / `×2`），牌子本体只有番名。

用法：tools/gen-settle-labels.py
产出：assets/textures/labels/plaque_<番名>.png、plaque_draw.png
"""
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = Path(__file__).resolve().parent.parent
FONT = ROOT / "assets/fonts/NotoSansSC-Medium.ttf"
OUT = ROOT / "assets/textures/labels"

# 番牌：跟 `settle.rs` 的常量一一对应
PLAQUE_MM = (40.0, 62.0)
PLAQUE_PPM = 20          # 20 px/mm → 800 × 1240，够近看
# 荒庄牌：比例上比番牌宽一点就够 —— 用户看过 120 mm 那版："太宽了不好看"。
# 78 mm 刚好放下横排的「荒庄」加上下留边，和番牌同一进深（62 mm），一排能对齐。
DRAW_MM = (78.0, 62.0)
DRAW_PPM = 20            # 1560 × 1240

INK = (32, 26, 20, 255)        # 黑漆字
RED = (176, 52, 38, 255)       # 番值的朱红
IVORY = (240, 233, 216, 255)   # 荒庄牌的象牙字
LACQUER = (24, 20, 17, 255)    # 荒庄牌的炭黑底

#: 番名（顺序无所谓，文件名就是番名）
FANS = ["胡牌", "缺门", "暗杠", "明杠", "庄家", "夹张", "边张", "吊张",
        "青龙", "圈风刻", "杠上开花", "放铳", "自摸"]


def wood(w: int, h: int, seed: int = 0) -> Image.Image:
    """浅黄杨木：底色 + 竖向木纹 + 一点打磨的明暗。"""
    import numpy as np
    rng = np.random.default_rng(seed)
    base = np.zeros((h, w, 3), dtype=float)
    base[:, :] = (178, 139, 84)
    xs = np.arange(w)[None, :].astype(float)
    ys = np.arange(h)[:, None].astype(float)
    # 几道不同波长的竖纹叠加，横向越远越淡
    grain = (
        0.5 * np.sin(xs / 7.0 + rng.normal(0, 0.6))
        + 0.3 * np.sin(xs / 23.0 + 1.7)
        + 0.2 * np.sin(xs / 61.0 + 4.1)
    )
    grain = grain + 0.15 * np.sin((xs + ys * 0.35) / 3.0)
    base -= grain[:, :, None] * 4.0
    base -= (ys / h)[:, :, None] * 6.0   # 下半略深，像压在手边的牌
    base += rng.normal(0, 1.6, (h, w, 1))
    img = Image.fromarray(np.clip(base, 0, 255).astype("uint8"), "RGB").convert("RGBA")
    d = ImageDraw.Draw(img)
    # 四周一圈暗边：牌子是有厚度的，边缘不该跟中间一样亮
    d.rectangle((0, 0, w - 1, h - 1), outline=(120, 88, 50, 255), width=max(2, w // 200))
    d.rectangle((0, 0, w - 1, h - 1), outline=(74, 52, 30, 255), width=max(1, w // 400))
    # 内框：真牌子会起一道线，也让这块木头一眼不像麻将牌
    inset = int(min(w, h) * 0.045)
    d.rectangle((inset, inset, w - 1 - inset, h - 1 - inset),
                outline=(96, 68, 38, 190), width=max(1, w // 320))
    return img


def fit_font(draw: ImageDraw.ImageDraw, text: str, cell: int, max_h: int, ppm: int):
    """一个字最多占 `cell` 宽、`max_h` 高：从大到小试到装得下。"""
    mm = cell / ppm
    while mm > 3.0:
        f = ImageFont.truetype(str(FONT), int(round(mm * ppm)))
        l, t, r, b = draw.textbbox((0, 0), text, font=f)
        if (r - l) <= cell and (b - t) <= max_h:
            return f
        mm -= 0.25
    return ImageFont.truetype(str(FONT), int(4.0 * ppm))


def plaque(name: str) -> Image.Image:
    """一张番牌：番名竖排居中，底部一条凹槽留给番值。"""
    w, h = int(PLAQUE_MM[0] * PLAQUE_PPM), int(PLAQUE_MM[1] * PLAQUE_PPM)
    img = wood(w, h, seed=len(name))
    d = ImageDraw.Draw(img)

    # 名字区占 6%..94%，上下留边（不印番值：用户要的是"附加效果"这块牌，
    # 番值跟着地方规矩变，而这块牌是印好的）
    name_top, name_bottom = int(h * 0.07), int(h * 0.93)
    n = max(1, len(name))
    per = (name_bottom - name_top) // n
    cell = min(per, int(w * 0.74), int(15.0 * PLAQUE_PPM))
    for i, ch in enumerate(name):
        f = fit_font(d, ch, cell, int(per * 0.94), PLAQUE_PPM)
        l, t, r, b = d.textbbox((0, 0), ch, font=f)
        cy = name_top + per * i + per // 2
        d.text((w // 2 - (r - l) / 2 - l, cy - (b - t) / 2 - t), ch, font=f, fill=INK)

    return img


def draw_plaque() -> Image.Image:
    """荒庄牌：黑漆大牌，象牙字横排，暗红细边 —— 跟番牌不像同一套东西。"""
    w, h = int(DRAW_MM[0] * DRAW_PPM), int(DRAW_MM[1] * DRAW_PPM)
    img = Image.new("RGBA", (w, h), LACQUER)
    d = ImageDraw.Draw(img)
    # 漆面一点不均匀（灯下的反光会把它放大，全平反而假）
    import numpy as np
    rng = np.random.default_rng(11)
    a = np.array(img).astype(float)
    a[:, :, :3] += rng.normal(0, 2.2, (h, w, 1))
    img = Image.fromarray(np.clip(a, 0, 255).astype("uint8")).convert("RGBA")
    d = ImageDraw.Draw(img)
    d.rectangle((0, 0, w - 1, h - 1), outline=(96, 30, 24, 255), width=max(2, w // 300))

    # 用户："将'连庄'那两个小字放在下边而不是右边" —— 上下两行才像一块匾，
    # 左右并排会读成"荒庄连庄"一串。
    f = ImageFont.truetype(str(FONT), int(DRAW_MM[1] * 0.34 * DRAW_PPM))
    text = "荒庄"
    l, t, r, b = d.textbbox((0, 0), text, font=f)
    d.text((w // 2 - (r - l) / 2 - l, int(h * 0.42) - (b - t) / 2 - t), text, font=f, fill=IVORY)
    f2 = ImageFont.truetype(str(FONT), int(DRAW_MM[1] * 0.13 * DRAW_PPM))
    l2, t2, r2, b2 = d.textbbox((0, 0), "连庄", font=f2)
    d.text((w // 2 - (r2 - l2) / 2 - l2, int(h * 0.75) - (b2 - t2) / 2 - t2),
           "连庄", font=f2, fill=(206, 122, 96, 255))
    return img


DIGIT_PPM = 24
#: 数字格：只画字形，颜色留白，运行时由材质 `base_color` 染
DIGIT_MM = (16.0, 20.0)


def digit(text: str) -> Image.Image:
    w, h = int(DIGIT_MM[0] * DIGIT_PPM), int(DIGIT_MM[1] * DIGIT_PPM)
    img = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    f = ImageFont.truetype(str(FONT), int(DIGIT_MM[1] * 0.86 * DIGIT_PPM))
    l, t, r, b = d.textbbox((0, 0), text, font=f)
    d.text((w / 2 - (r - l) / 2 - l, h / 2 - (b - t) / 2 - t), text, font=f, fill=(255, 255, 255, 255))
    return img


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    for name in FANS:
        p = OUT / f"plaque_{name}.png"
        plaque(name).save(p)
        print(f"{p.relative_to(ROOT)}  {name}")
    for ch, name in [(str(i), f"digit_{i}") for i in range(10)] + [
        ("+", "sign_plus"), ("-", "sign_minus"), ("\u00d7", "sign_times"),
    ]:
        p = OUT / f"{name}.png"
        digit(ch).save(p)
    print(f"{OUT.relative_to(ROOT)}/digit_0..9.png + sign_*.png")
    p = OUT / "plaque_draw.png"
    draw_plaque().save(p)
    print(f"{p.relative_to(ROOT)}  荒庄")


if __name__ == "__main__":
    main()
