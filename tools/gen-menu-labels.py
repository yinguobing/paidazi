#!/usr/bin/env python3
"""烘主菜单要用的贴图。

主菜单的形制是用户 2026-11-18 定的："空桌上摆实物" —— 一张空桌子，桌心一块
黑漆招牌，下面一排小牌子，再下面几颗象牙钮。所以这里烘三样东西：

1. **招牌** `menu_title.png` —— 260 × 88 mm，黑漆面板 + 朱漆「麻将」。
   跟结算区那排番牌是同一套语言（`gen-settle-labels.py`）：桌面上的字只有一种
   写法，黑漆底上写朱漆字，木只是载体。
2. **规则牌** `menu_rule_<名>_<on|off>.png` —— 62 × 44 mm，四块：
   山西 / 太原 / 榆次 / 长治。未选 = 黑漆 + 朱漆字；选中 = 黑漆 + 象牙字 + 铜细边
   （颜色反过来说明"这块是按下去的"）。
3. **象牙钮面** `labels/<字>.png` —— 512×512，白底墨字，乘到象牙材质上。
   跟游戏里「碰/杠/胡」那批筹码同一套做法（`gen-chip-labels.py`）。**区别**：
   那批字是用户自己写的书法，这里没有对应的字，只能用 Noto 排 —— 菜单是开局前
   的东西，跟牌桌上的手写按钮不是同一种笔画，反而分得清。

产出：`assets/textures/labels/` 和 `assets/labels/`。

用法：python3 tools/gen-menu-labels.py
"""
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parent.parent
FONT = ROOT / "assets/fonts/NotoSansSC-Medium.ttf"
TEX = ROOT / "assets" / "textures" / "labels"
CHIPS = ROOT / "assets" / "labels"

PPM = 20                       # 20 px/mm，跟结算牌一个密度
INK_RED = (242, 112, 82, 255)  # 朱漆
IVORY = (240, 233, 216, 255)   # 象牙
PANEL = (10, 7, 5, 255)        # 黑漆面板
BRASS = (200, 164, 96, 255)    # 铜

TITLE_MM = (300.0, 100.0)
RULE_MM = (62.0, 44.0)
RULES = ["山西", "太原", "榆次", "长治"]

#: 象牙钮上的字。菜单里的按钮不带书法，统一用 Noto —— 见文件头
CHIP_LABELS = ["开始", "设置", "退出", "返回", "主菜单", "音量−", "音量＋", "节奏−", "节奏＋"]


def lacquer_panel(w: int, h: int, radius_mm: float = 3.0, inset_mm: float = 2.2) -> Image:
    """黑漆面板（四周留出木边，由 3D 的浅木牌身透出来）。"""
    img = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    inset = int(inset_mm * PPM)
    d.rounded_rectangle(
        (inset, inset, w - 1 - inset, h - 1 - inset),
        radius=int(radius_mm * PPM),
        fill=PANEL,
    )
    # 漆面反的一道边：让它有厚度，不然像贴纸
    d.rounded_rectangle(
        (inset + 2, inset + 2, w - 3 - inset, h - 3 - inset),
        radius=int(radius_mm * PPM),
        outline=(96, 70, 56, 120),
        width=1,
    )
    return img


def fit(draw: ImageDraw.ImageDraw, text: str, max_w: int, max_h: int):
    """把一行字装进给定的框：从大到小试到装得下。"""
    mm = max_h / PPM
    while mm > 3.0:
        f = ImageFont.truetype(str(FONT), int(round(mm * PPM)))
        l, t, r, b = draw.textbbox((0, 0), text, font=f)
        if (r - l) <= max_w and (b - t) <= max_h:
            return f
        mm -= 0.25
    return ImageFont.truetype(str(FONT), int(4.0 * PPM))


def title() -> Image:
    w, h = int(TITLE_MM[0] * PPM), int(TITLE_MM[1] * PPM)
    img = lacquer_panel(w, h, radius_mm=4.0, inset_mm=3.0)
    d = ImageDraw.Draw(img)
    f = fit(d, "麻将", int(w * 0.86), int(h * 0.72))
    l, t, r, b = d.textbbox((0, 0), "麻将", font=f)
    d.text((w / 2 - (r - l) / 2 - l, h / 2 - (b - t) / 2 - t), "麻将", font=f, fill=INK_RED)
    # 两头各一道铜线：招牌的"挂"感
    y = h // 2
    for x0, x1 in ((int(w * 0.06), int(w * 0.16)), (int(w * 0.84), int(w * 0.94))):
        d.line((x0, y, x1, y), fill=BRASS, width=max(2, h // 120))
    return img


def rule(name: str, on: bool) -> Image:
    w, h = int(RULE_MM[0] * PPM), int(RULE_MM[1] * PPM)
    img = lacquer_panel(w, h)
    d = ImageDraw.Draw(img)
    if on:
        # 选中：象牙字 + 一圈铜边 —— 跟"没选的黑底朱字"正好反过来
        inset = int(2.2 * PPM)
        d.rounded_rectangle(
            (inset + 2, inset + 2, w - 3 - inset, h - 3 - inset),
            radius=int(3.0 * PPM),
            outline=BRASS,
            width=max(2, PPM // 5),
        )
    f = fit(d, name, int(w * 0.74), int(h * 0.46))
    l, t, r, b = d.textbbox((0, 0), name, font=f)
    d.text(
        (w / 2 - (r - l) / 2 - l, h / 2 - (b - t) / 2 - t),
        name,
        font=f,
        fill=IVORY if on else INK_RED,
    )
    return img


def chip_label(text: str) -> Image:
    """象牙钮面：白底墨字（乘色图，见 `chips.rs` 的 `base_color`）。"""
    size = 512
    img = Image.new("RGB", (size, size), (252, 252, 252))
    d = ImageDraw.Draw(img)
    # 三字标签（音量−）要缩一点，两字的（开始）可以铺满
    f = fit(d, text, int(size * 0.80), int(size * 0.44 if len(text) > 2 else size * 0.58))
    l, t, r, b = d.textbbox((0, 0), text, font=f)
    d.text(
        (size / 2 - (r - l) / 2 - l, size / 2 - (b - t) / 2 - t),
        text,
        font=f,
        fill=(32, 26, 20),
    )
    return img


def main() -> None:
    TEX.mkdir(parents=True, exist_ok=True)
    CHIPS.mkdir(parents=True, exist_ok=True)

    t = title()
    t.save(TEX / "menu_title.png")
    print(f"menu_title.png  {t.size[0]}×{t.size[1]}  ({TITLE_MM[0]:.0f}×{TITLE_MM[1]:.0f} mm)")

    for name in RULES:
        for on in (False, True):
            img = rule(name, on)
            file = f"menu_rule_{name}_{'on' if on else 'off'}.png"
            img.save(TEX / file)
            print(f"{file}  {img.size[0]}×{img.size[1]}")

    for text in CHIP_LABELS:
        img = chip_label(text)
        img.save(CHIPS / f"{text}.png")
        print(f"labels/{text}.png  512×512")


if __name__ == "__main__":
    main()
