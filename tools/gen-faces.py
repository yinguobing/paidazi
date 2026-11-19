#!/usr/bin/env python3
"""烘牌面：把 I.Mahjong-CAN 的线稿按中式（粤/港）上色规律涂色，输出 34 张 PNG。

**只上色，不碰几何。** 字体的线稿原样使用：每条线是一条"墨区"（even-odd 填出来的
细线），颜色按下面的规则逐条分配；线中间的空心仍然是象牙面。

上色规律的来源（不是拍脑袋）：
  * 筒子：一筒多彩同心圆；二筒绿+蓝上下；三筒蓝红绿斜线；四筒两蓝两绿对角；
    五筒同四筒+中心红；六筒上二绿下四红；七筒上三绿下四红；八筒全蓝；
    九筒三行 蓝/红/绿。
    —— zh-yue.wikipedia.org/wiki/蔴雀牌（并注明"只用蓝红两种颜色的是日本麻雀"）
  * 索子：二/三/四/六/八索全绿；五索中心一条红；七索最顶一条红；九索中间一列红。
    —— 同上
  * 万子：顶部数字蓝、底部「萬」红；风牌蓝；中红；發绿；白板蓝框。
    —— 同上
  * 本作改用**红、绿、墨黑**三色（用户定），所以上面所有"蓝"落在墨黑上。

颜色写在"元素"这一级（牌 → 第几条线 → 颜色），不是按像素涂：想改哪条线改哪一行。
将来要出高度图/法线/金属图，也是从同一份元素表派生。

用法：
    python3 tools/gen-faces.py                    # 覆盖 assets/faces/png/*.png
    python3 tools/gen-faces.py --sheet /tmp/a.png # 另存一张 34 张总览
    python3 tools/gen-faces.py --size 1024x1536   # 换分辨率

几何数据来自 `assets/faces/src/can-contours.json`
（由 `tools/extract-imahjong.py` 从字体里拆出来，换字体时才需要重跑）。
"""
from __future__ import annotations

import argparse
import json
import pathlib

import numpy as np
from PIL import Image, ImageDraw

ROOT = pathlib.Path(__file__).resolve().parent.parent
SRC = ROOT / "assets/faces/src/can-contours.json"
OUT = ROOT / "assets/faces/png"

# 三色墨。数值取自一张真实广东牌的照片（牌面区域三色像素的均值），
# 再按"只用红绿黑"的要求把蓝压成墨黑。
RED = (0x9A, 0x2B, 0x24)
GREEN = (0x1F, 0x4E, 0x2F)
INK = (0x23, 0x20, 0x1A)
IVORY = (0xF6, 0xF1, 0xE3)

SUPERSAMPLE = 4
NAMES = (
    ["%d萬" % i for i in range(1, 10)]
    + ["%d筒" % i for i in range(1, 10)]
    + ["%d索" % i for i in range(1, 10)]
    + ["東", "南", "西", "北", "白", "發", "中"]
)
FILES = (
    ["%02d-Man%d.png" % (i - 1, i) for i in range(1, 10)]
    + ["%02d-Pin%d.png" % (i + 8, i) for i in range(1, 10)]
    + ["%02d-Sou%d.png" % (i + 17, i) for i in range(1, 10)]
    + ["27-Ton.png", "28-Nan.png", "29-Shaa.png", "30-Pei.png",
       "31-Haku.png", "32-Hatsu.png", "33-Chun.png"]
)


# --- 轮廓 → 多边形 -----------------------------------------------------

def flatten(contour, steps: int = 8) -> list[tuple[float, float]]:
    """把一条子路径展平成折线（贝塞尔按 steps 段切）。"""
    start, segs = contour
    pts = [tuple(start)]
    cur = tuple(start)
    for seg in segs:
        if seg[0] == "l":
            cur = (seg[1], seg[2])
            pts.append(cur)
        elif seg[0] == "q":
            nums = seg[1:]
            offs = [(nums[i], nums[i + 1]) for i in range(0, len(nums) - 2, 2)]
            end = (nums[-2], nums[-1])
            prev = cur
            for k, off in enumerate(offs):
                # TrueType：相邻控制点的中点才是曲线上的点
                nxt = offs[k + 1] if k + 1 < len(offs) else None
                stop = ((off[0] + nxt[0]) / 2, (off[1] + nxt[1]) / 2) if nxt else end
                for i in range(1, steps + 1):
                    t = i / steps
                    m = 1 - t
                    pts.append((m * m * prev[0] + 2 * m * t * off[0] + t * t * stop[0],
                                m * m * prev[1] + 2 * m * t * off[1] + t * t * stop[1]))
                prev = stop
            cur = end
        elif seg[0] == "c":
            c1, c2, end = (seg[1], seg[2]), (seg[3], seg[4]), (seg[5], seg[6])
            for i in range(1, steps + 1):
                t = i / steps
                m = 1 - t
                pts.append((m**3 * cur[0] + 3 * m * m * t * c1[0] + 3 * m * t * t * c2[0] + t**3 * end[0],
                            m**3 * cur[1] + 3 * m * m * t * c1[1] + 3 * m * t * t * c2[1] + t**3 * end[1]))
            cur = end
    return pts


def bbox(poly):
    xs = [p[0] for p in poly]
    ys = [p[1] for p in poly]
    return min(xs), min(ys), max(xs), max(ys)


def inside(pt, poly) -> bool:
    x, y = pt
    hit = False
    j = len(poly) - 1
    for i in range(len(poly)):
        xi, yi = poly[i]
        xj, yj = poly[j]
        if (yi > y) != (yj > y) and x < (xj - xi) * (y - yi) / (yj - yi + 1e-12) + xi:
            hit = not hit
        j = i
    return hit


def probe(poly):
    """轮廓内部一点：最左顶点的右邻（轮廓闭合，右邻必在内侧）。"""
    i = min(range(len(poly)), key=lambda k: poly[k][0])
    return poly[i][0] + 0.5, poly[i][1]


# --- 元素：一条"线"就是一环 -------------------------------------------------

def elements(contours):
    """按 even-odd 把轮廓配成"墨区"（每条线一环），并算出嵌套层级。

    字体里的牌框（外框 + 内框，两条 bbox 恰好是整张牌和框内沿的轮廓）先剔掉：
    牌框属于 3D 牌身，不该烘进贴图。
    """
    box = BOX
    frame = [box, (66.0, -61.0, 1295.0, 1621.0)]
    polys = [flatten(c) for c in contours]
    keep = []
    for p in polys:
        b = bbox(p)
        if any(all(abs(b[k] - f[k]) < 3 for k in range(4)) for f in frame):
            continue                      # 牌框
        keep.append(p)

    probes = [probe(p) for p in keep]
    boxes = [bbox(p) for p in keep]
    depth = [sum(1 for j in range(len(keep)) if j != i and inside(probes[i], keep[j]))
             for i in range(len(keep))]

    ink = []
    for i, p in enumerate(keep):
        if depth[i] % 2:
            continue                      # 奇数层是"孔"，不是墨
        holes = [keep[j] for j in range(len(keep))
                 if depth[j] == depth[i] + 1 and inside(probes[j], p)]
        b = boxes[i]
        ink.append({
            "outer": p, "holes": holes, "box": b,
            "cx": (b[0] + b[2]) / 2, "cy": (b[1] + b[3]) / 2,
            "w": b[2] - b[0], "h": b[3] - b[1], "probe": probes[i],
        })

    for e in ink:                          # parent = 包住它的最小墨区
        parent = None
        for o in ink:
            if o is e or not inside(e["probe"], o["outer"]):
                continue
            if parent is None or area(o) < area(parent):
                parent = o
        e["parent"] = parent
    for e in ink:                          # rank = 嵌套层数（筒子的第几环）
        r, p = 0, e["parent"]
        while p is not None:
            r += 1
            p = p["parent"]
        e["rank"] = r
    return ink


def area(e):
    b = e["box"]
    return (b[2] - b[0]) * (b[3] - b[1])


def leaves(ink):
    """最内层的墨区 = 每颗筒的中心点。"""
    has_child = {id(e): False for e in ink}
    for e in ink:
        if e["parent"] is not None:
            has_child[id(e["parent"])] = True
    return [e for e in ink if not has_child[id(e)]]


# --- 上色规则 ---------------------------------------------------------------

def pin_palette(n: int) -> list[tuple[int, int, int]]:
    """筒子 n 颗点时，按"行优先"顺序的颜色（来源见文件头）。"""
    if n == 2:
        return [GREEN, INK]
    if n == 3:
        return [GREEN, RED, INK]
    if n == 4:
        return [INK, GREEN, GREEN, INK]          # 对角同色
    if n == 5:
        return [INK, GREEN, GREEN, INK]          # 中心那颗另外给红
    if n == 6:
        return [GREEN, GREEN] + [RED] * 4        # 上二绿、下四红
    if n == 7:
        return [GREEN] * 3 + [RED] * 4           # 上三绿、下四红
    if n == 8:
        return [INK] * 8
    if n == 9:
        return [GREEN] * 3 + [RED] * 3 + [INK] * 3   # 三行：绿/红/黑
    return [INK] * n


def color_of(tid: int, e, ink) -> tuple[int, int, int]:
    if tid < 9:                                   # 万子：数字墨黑、萬朱红
        return RED if e["cy"] < 900 else INK
    if tid < 27:                                  # 索子
        n = tid - 18 + 1
        sticks = [x for x in ink if x["parent"] is None]
        if n == 1:
            # 眼睛在字体里是独立的一枚环（142×143，环心留着瞳孔的孔）。
            # 整只鸟刷成一色，眼睛就淹进线条里 —— 单独给它红色。
            return RED if (e["rank"] == 1 and e["w"] < 200) else GREEN
        if n == 5:                                # 中心一条红
            mid = min(sticks, key=lambda x: (x["cx"] - CXC) ** 2 + (x["cy"] - CYC) ** 2)
            return RED if e is mid else GREEN
        if n == 7:                                # 顶上一条红，中行中央墨黑
            top = max(sticks, key=lambda x: x["cy"])
            rest = [x for x in sticks if x is not top]
            mid = min(rest, key=lambda x: abs(x["cx"] - CXC))
            if e is top:
                return RED
            if e is mid:
                return INK
            return GREEN
        if n == 9:                                # 中间一列红
            col = min(sticks, key=lambda x: abs(x["cx"] - CXC))
            return RED if abs(e["cx"] - col["cx"]) < 1 else GREEN
        return GREEN
    return {27: INK, 28: INK, 29: INK, 30: INK,    # 东南西北
            31: INK,                              # 白板：墨框
            32: GREEN,                            # 發
            33: RED}[tid]                         # 中


# --- 栅格化 -----------------------------------------------------------------

def draw_elements(size, ink, color_of_one, scale, oy):
    """按颜色分组，一组画一张掩码再贴上去（元素之间不重叠，直接贴就行）。"""
    img = Image.new("RGB", size, IVORY)
    groups: dict[tuple[int, int, int], list] = {}
    for e in ink:
        groups.setdefault(color_of_one(e), []).append(e)
    for color, es in groups.items():
        mask = Image.new("L", size, 0)
        d = ImageDraw.Draw(mask)
        for e in es:
            d.polygon(to_px(e["outer"], scale, oy), fill=255)
            for h in e["holes"]:
                d.polygon(to_px(h, scale, oy), fill=0)
        img.paste(Image.new("RGB", size, color), (0, 0), mask)
    return img


def to_px(poly, scale, oy):
    return [(x * scale, (BOX[3] - y) * scale + oy) for x, y in poly]


def draw_pin(size, n, ink, scale, oy):
    """筒子：线的形状不动，颜色按"就近归属"逐像素分配。

    七筒、八筒这些，外圈在字体里连成了一条轮廓——按元素上色会把整圈涂成同色。
    所以先取每颗点的中心（最内层那枚），再把每条线按最近的点点中心认领。
    """
    if n == 1:                                # 一筒：外→内 墨黑 / 绿 / 红 / 绿
        rings = sorted(ink, key=lambda e: -e["w"])
        colors = [INK, GREEN, RED, GREEN]
        img = Image.new("RGB", size, IVORY)
        for i, e in enumerate(rings[:4]):
            mask = Image.new("L", size, 0)
            d = ImageDraw.Draw(mask)
            d.polygon(to_px(e["outer"], scale, oy), fill=255)
            for h in e["holes"]:
                d.polygon(to_px(h, scale, oy), fill=0)
            img.paste(Image.new("RGB", size, colors[i]), (0, 0), mask)
        return img

    dots = sorted(leaves(ink), key=lambda e: (-e["cy"], e["cx"]))
    colors = pin_palette(n)
    if len(colors) < len(dots):
        colors = colors + [GREEN] * (len(dots) - len(colors))
    colors = colors[: len(dots)]
    if n == 5:                                # 中心那颗红
        mid = min(range(len(dots)),
                  key=lambda i: (dots[i]["cx"] - CXC) ** 2 + (dots[i]["cy"] - CYC) ** 2)
        colors[mid] = RED

    ink_mask = Image.new("L", size, 0)
    d = ImageDraw.Draw(ink_mask)
    for e in ink:
        d.polygon(to_px(e["outer"], scale, oy), fill=255)
        for h in e["holes"]:
            d.polygon(to_px(h, scale, oy), fill=0)

    w, h = size
    yy, xx = np.mgrid[0:h, 0:w]
    best = np.full((h, w), np.inf, dtype=np.float32)
    idx = np.zeros((h, w), dtype=np.int8)
    for i, e in enumerate(dots):
        cx = e["cx"] * scale
        cy = (BOX[3] - e["cy"]) * scale + oy
        d2 = (xx - cx) ** 2 + (yy - cy) ** 2
        closer = d2 < best
        best[closer] = d2[closer]
        idx[closer] = i

    where = np.asarray(ink_mask) > 127
    palette = np.array(colors, dtype=np.uint8)
    out = np.empty((h, w, 3), dtype=np.uint8)
    out[...] = IVORY
    out[where] = palette[idx[where]]
    return Image.fromarray(out)


def bake(tile, size, scale, oy):
    tid = tile["id"]
    ink = elements(tile["contours"])
    if 9 <= tid < 18:
        return draw_pin(size, tid - 8, ink, scale, oy)
    return draw_elements(size, ink, lambda e: color_of(tid, e, ink), scale, oy)


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--size", default="512x768", help="输出尺寸，默认 512x768")
    ap.add_argument("--sheet", help="另存一张 34 张总览")
    args = ap.parse_args()

    global BOX, CXC, CYC
    data = json.loads(SRC.read_text())
    BOX = tuple(float(v) for v in data["box"])
    CXC = (BOX[0] + BOX[2]) / 2
    CYC = (BOX[1] + BOX[3]) / 2

    w, h = (int(v) for v in args.size.lower().split("x"))
    big = (w * SUPERSAMPLE, h * SUPERSAMPLE)
    scale = big[0] / (BOX[2] - BOX[0])
    oy = (big[1] - (BOX[3] - BOX[1]) * scale) / 2

    OUT.mkdir(parents=True, exist_ok=True)
    tiles = []
    for tile, name in zip(data["tiles"], FILES):
        img = bake(tile, big, scale, oy).resize((w, h), Image.LANCZOS)
        img.save(OUT / name)
        tiles.append(img)
    print(f"写出 {OUT.relative_to(ROOT)}/{len(tiles)} 张 {w}×{h}（共 {sum(len(t['contours']) for t in data['tiles'])} 条轮廓）")

    if args.sheet:
        cols, cw, ch = 9, 128, 192
        rows = (len(tiles) + cols - 1) // cols
        sheet = Image.new("RGB", (cols * cw, rows * ch), (13, 58, 44))
        for i, im in enumerate(tiles):
            t = im.copy()
            t.thumbnail((cw - 8, ch - 8))
            sheet.paste(t, ((i % cols) * cw + (cw - t.width) // 2,
                            (i // cols) * ch + (ch - t.height) // 2))
        sheet.save(args.sheet)
        print(f"总览 → {args.sheet}")


if __name__ == "__main__":
    main()
