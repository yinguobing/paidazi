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

INK = (32, 26, 20, 255)        # 墨字
BRASS_INK = (200, 164, 96, 255)  # 铜（钱）
INK_RED = (242, 112, 82, 255)   # 朱漆：跟圈/局 侧板同一个红
IVORY = (240, 233, 216, 255)   # 荒庄牌的象牙字
LACQUER = (24, 20, 17, 255)    # 荒庄牌的炭黑底
PANEL = (10, 7, 5, 255)        # 黑漆面板：跟圈/局 侧板同一个漆底

#: 番名（顺序无所谓，文件名就是番名）
FANS = ["胡牌", "缺门", "暗杠", "明杠", "庄家", "夹张", "边张", "吊张",
        "青龙", "圈风刻", "杠上开花", "放铳", "自摸",
        # 扣点子（忻州）那套的计分明细
        "七对", "一条龙", "清一色", "暗杠暗抠"]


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
    """一张番牌的面：**黑漆面板 + 朱漆字**，透明底（底下的浅木由 3D 材质给）。

    为什么不再把木纹烘进来：用户 2026-11-18 的判定 —— "结算引入了新的元素，它们属于
    另一个维度，材质和配色需要通盘整体考虑"。桌面上的"字"只有一套语言：黑漆面板上写
    朱漆字（圈/局 侧板就是它）。番牌照抄这套，木只是载体。
    """
    w, h = int(PLAQUE_MM[0] * PLAQUE_PPM), int(PLAQUE_MM[1] * PLAQUE_PPM)
    img = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    # 黑漆面板：留 2.2 mm 木边，跟侧板的 2.5/2.0 mm 一个量级
    inset = int(2.2 * PLAQUE_PPM)
    d.rounded_rectangle(
        (inset, inset, w - 1 - inset, h - 1 - inset),
        radius=int(3.0 * PLAQUE_PPM),
        fill=PANEL,
    )
    # 面板内一圈极淡的亮线：漆面反的一道边，让它有厚度
    d.rounded_rectangle(
        (inset + 2, inset + 2, w - 3 - inset, h - 3 - inset),
        radius=int(3.0 * PLAQUE_PPM),
        outline=(96, 70, 56, 120),
        width=1,
    )

    name_top, name_bottom = int(h * 0.08), int(h * 0.92)
    n = max(1, len(name))
    per = (name_bottom - name_top) // n
    cell = min(per, int(w * 0.72), int(15.0 * PLAQUE_PPM))
    for i, ch in enumerate(name):
        f = fit_font(d, ch, cell, int(per * 0.94), PLAQUE_PPM)
        l, t, r, b = d.textbbox((0, 0), ch, font=f)
        cy = name_top + per * i + per // 2
        d.text((w // 2 - (r - l) / 2 - l, cy - (b - t) / 2 - t), ch, font=f, fill=INK_RED)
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
           "连庄", font=f2, fill=(200, 164, 96, 255))
    return img


DIGIT_PPM = 24
#: 数字格：只画字形，颜色留白，运行时由材质 `base_color` 染
DIGIT_MM = (20.0, 20.0)


def digit(text: str) -> Image.Image:
    """一个字模格（12 × 20 mm）：白色字形，居中。

    **按墨迹居中，不按 `textbbox` 居中**：Pillow 对 `-`、`+` 这类符号返回的
    bbox 不是墨迹框，实测负号因此偏上 2 mm（比数字高半个字），用户一眼看出来
    "负号与数字没有对齐"。所以先画在空白画布上、量 alpha 通道的墨迹、再贴到格子中间。
    """
    w, h = int(DIGIT_MM[0] * DIGIT_PPM), int(DIGIT_MM[1] * DIGIT_PPM)
    # 符号比数字放大一点：负号的横画比数字的笔画细，同字号看着像另一个字体
    size = DIGIT_MM[1] * (0.86 if text.isdigit() else 0.98)
    f = ImageFont.truetype(str(FONT), int(size * DIGIT_PPM))
    # 基线放在画布**下沿的中间那一行**：字号约 20 mm、上沿要再往上抬 18 mm，
    # 放太高就会被画布顶边切掉（第一版把数字的头顶齐刷刷削平了，就是这个）
    tmp = Image.new("RGBA", (w * 2, h * 2), (0, 0, 0, 0))
    d = ImageDraw.Draw(tmp)
    d.text((w // 2, h * 3 // 2), text, font=f, fill=(255, 255, 255, 255), anchor="ls")
    bb = tmp.split()[3].getbbox()
    glyph = tmp.crop(bb)
    out = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    out.alpha_composite(glyph, ((w - glyph.width) // 2, (h - glyph.height) // 2))
    return out


# --- 铜牌（四家记分）--------------------------------------------------------
#
# 用户："将四家得分做成金属质标牌显示在桌面上圈风位置"，并且"翻机关吧，
# 符合玩家的已有认知" —— 所以这是机关背面的一张**黄铜面**，翻上来就是账。
#
# 结构上一句"太复杂"就砍掉了风字/座位名/「本局累计」两行：**位置就是身份**
# （四块板本来就在四个风位上），牌面上只留一个数，数字运行时用 digit_*.png 拼。
SCORE_MM = 90.0
SCORE_PPM = 20                 # 1800 × 1800
BRASS = (212, 180, 116)
ENGRAVE = (52, 38, 22, 255)    # 刻痕里的深色


def score_face() -> Image.Image:
    """分数牌的面：**黑漆 + 一圈细铜边**，不印任何字（数字运行时用铜色字模拼）。

    为什么不整块黄铜（用户 2026-11-18）：90 mm 的亮铜是桌面上除台呢之外面积最大的
    饱和色，而铜对台呢只有 3.4:1 —— 和台呢是一对弱配，怎么调都像上了釉的陶片。
    改成黑漆底之后，桌面上"发光的东西"只剩那个数：铜压黑漆 6.56:1。
    """
    import numpy as np
    n = int(SCORE_MM * SCORE_PPM)
    rng = np.random.default_rng(5)
    ys = np.arange(n)[:, None].astype(float)
    xs = np.arange(n)[None, :].astype(float)
    # 漆面：近黑，但不是纯 0 —— 纯黑在暗灯下就是一坨，留一点起伏当"漆的厚度"
    base = np.zeros((n, n, 3), dtype=float)
    base[:, :] = (14, 10, 8)
    puff = 0.5 * np.sin(ys / 11.0) + 0.5 * np.sin((xs + ys) / 23.0)
    base += (puff[:, :, None] * 3.0)
    base += rng.normal(0, 0.8, (n, n, 1))
    img = Image.fromarray(np.clip(base, 0, 255).astype("uint8"), "RGB").convert("RGBA")
    d = ImageDraw.Draw(img)

    # 铜边：1.6 mm 宽的那一圈 —— "铜=钱"这条语义只占这么点面积
    edge = int(1.6 * SCORE_PPM)
    d.rectangle((edge, edge, n - 1 - edge, n - 1 - edge), outline=BRASS_INK, width=max(2, int(0.7 * SCORE_PPM)))
    # 铜边内侧一道暗刻线，像嵌进去的
    d.rectangle((edge * 2, edge * 2, n - 1 - edge * 2, n - 1 - edge * 2),
                outline=(58, 42, 24, 255), width=max(1, n // 480))
    return img


def draw_face() -> Image.Image:
    """荒庄面：跟记分面同一块黑漆 + 铜边，只是中间写「荒庄 / 连庄」。

    用户 2026-11-20："荒庄是没有记分牌的，正好把荒庄提示放在风向牌背面，
    复用记分牌的翻转动画。" 所以它必须是 **90 × 90 的方脸**，直接贴到机关背面。
    """
    import numpy as np

    n = int(SCORE_MM * SCORE_PPM)
    rng = np.random.default_rng(9)
    ys = np.arange(n)[:, None].astype(float)
    xs = np.arange(n)[None, :].astype(float)
    base = np.full((n, n, 3), (14, 10, 8), dtype=float)
    puff = 0.5 * np.sin(ys / 11.0) + 0.5 * np.sin((xs + ys) / 23.0)
    base += puff[:, :, None] * 3.0
    base += rng.normal(0, 0.8, (n, n, 1))
    img = Image.fromarray(np.clip(base, 0, 255).astype("uint8"), "RGB").convert("RGBA")
    d = ImageDraw.Draw(img)
    edge = int(1.6 * SCORE_PPM)
    d.rectangle((edge, edge, n - 1 - edge, n - 1 - edge), outline=BRASS_INK,
                width=max(2, int(0.7 * SCORE_PPM)))
    d.rectangle((edge * 2, edge * 2, n - 1 - edge * 2, n - 1 - edge * 2),
                outline=(58, 42, 24, 255), width=max(1, n // 480))

    # 大字「荒庄」，下面小字「连庄」—— 和原来那块匾一个读法
    f = ImageFont.truetype(str(FONT), int(SCORE_MM * 0.30 * SCORE_PPM))
    text = "荒庄"
    l, t, r, b = d.textbbox((0, 0), text, font=f)
    d.text((n // 2 - (r - l) / 2 - l, int(n * 0.44) - (b - t) / 2 - t), text, font=f, fill=IVORY)
    f2 = ImageFont.truetype(str(FONT), int(SCORE_MM * 0.11 * SCORE_PPM))
    l2, t2, r2, b2 = d.textbbox((0, 0), "连庄", font=f2)
    d.text((n // 2 - (r2 - l2) / 2 - l2, int(n * 0.74) - (b2 - t2) / 2 - t2),
           "连庄", font=f2, fill=BRASS_INK)
    return img


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    for name in FANS:
        p = OUT / f"plaque_{name}.png"
        plaque(name).save(p)
        print(f"{p.relative_to(ROOT)}  {name}")
    for ch, name in [(str(i), f"digit_{i}") for i in range(10)] + [
        ("+", "sign_plus"), ("\u2212", "sign_minus"), ("\u00d7", "sign_times"),
        ("\u4f59", "sign_yu"), ("\u6b20", "sign_qian"),
        ("\u6dfb", "sign_tian"), ("\u6263", "sign_kou"),
    ]:
        p = OUT / f"{name}.png"
        digit(ch).save(p)
    print(f"{OUT.relative_to(ROOT)}/digit_0..9.png + sign_*.png")
    p = OUT / "score.png"
    score_face().save(p)
    print(f"{p.relative_to(ROOT)}  （分数牌：黑漆 + 铜边，字运行时拼）")
    for stale in ("score_bronze.png", "score_nickel.png"):
        q = OUT / stale
        if q.exists():
            q.unlink()
    p = OUT / "plaque_draw.png"
    draw_plaque().save(p)
    print(f"{p.relative_to(ROOT)}  荒庄")
    p = OUT / "plate_draw.png"
    draw_face().save(p)
    print(f"{p.relative_to(ROOT)}  荒庄面（贴机关背面，90×90）")


if __name__ == "__main__":
    main()
