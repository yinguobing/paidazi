#!/usr/bin/env python3
"""烘牌面：把 I.Mahjong-CAN 的线稿按中式（粤/港）上色规律涂色，输出 34 张 PNG。

**只上色，不碰几何。** 字体的线稿原样使用：每条线是一条"墨区"（even-odd 填出来的
细线），颜色按下面的规则逐条分配；线中间的空心仍然是象牙面。

上色规律：**以用户那副实体牌为准**，一张张确认过的。下面这张表是最终口径，
别再回去按网上的参考图"纠正"—— 那些图（zh-yue.wikipedia.org/wiki/蔴雀牌）只是
最初抄来的起点，其中"蓝"这一列和实体牌对不上（2026-11-22 用户："你说的原画应该是
我们之前在网上找的图片，不是字体里自带的颜色。以我们现在修改为准。"）。

  * 筒子：一筒 墨/绿/红/绿 同心；二筒 **绿上红下**；三筒 绿/红/墨 斜线；
    四筒 **两绿两红对角**；五筒 同四筒+中心红；六筒 上二绿下四红；
    七筒 上三绿下四红；八筒 全墨；九筒 三行 绿/红/墨。
    —— 2、4 两筒 2026-11-22 按实体牌从"绿+墨"改成"绿+红"；7 筒那天改成逐像素上色
    （外圈在字形里是合并的一条轮廓，按元素上色只能给一个颜色）。
  * 索子：二/三/四/六/八索全绿；五索中心一条红；七索最顶一条红、**第二行中间**墨黑；
    九索中间一列红。 —— 七索的黑条原来落在第三行，2026-11-22 按实体牌挪到第二行。
  * 万子：顶部数字墨、底部「萬」红；风牌墨；中红；發绿；白板墨框。

颜色写在"元素"这一级（牌 → 第几条线 → 颜色），不是按像素涂：想改哪条线改哪一行。
将来要出高度图/法线/金属图，也是从同一份元素表派生。

同时烘一张**法线图**（`assets/faces/normal/*.png`）：图案是刻进象牙、再填墨的，
所以墨是凹槽。高度场由墨迹掩码糊一个倒角得到，法线取高度梯度 —— 这样手牌和桌面牌
都能吃到真实的雕刻感（`unlit` 贴法线是不会有反应的，这也是 2026-11-19 翻掉 unlit 的原因）。

用法：
    python3 tools/gen-faces.py                    # 覆盖 assets/faces/png/*.png + normal/
    python3 tools/gen-faces.py --sheet /tmp/a.png # 另存一张 34 张总览
    python3 tools/gen-faces.py --size 1024x1536   # 换分辨率
    python3 tools/gen-faces.py --no-normal        # 只出颜色（调试用）

几何数据来自 `assets/faces/src/can-contours.json`
（由 `tools/extract-imahjong.py` 从字体里拆出来，换字体时才需要重跑）。
"""
from __future__ import annotations

import argparse
import json
import pathlib

from PIL import Image, ImageChops, ImageDraw, ImageFilter

ROOT = pathlib.Path(__file__).resolve().parent.parent
SRC = ROOT / "assets/faces/src/can-contours.json"
OUT = ROOT / "assets/faces/png"

# 三色墨。数值取自一张真实广东牌的照片（牌面区域三色像素的均值），
# 再按"只用红绿黑"的要求把蓝压成墨黑。
RED = (0x9A, 0x2B, 0x24)
GREEN = (0x1F, 0x4E, 0x2F)
INK = (0x23, 0x20, 0x1A)
IVORY = (0xF6, 0xF1, 0xE3)

# 刻痕参数（相对牌宽）。墨水凹槽深 0.35 mm 对应 26 mm 牌宽 ≈ 1.3%，这里按贴图像素给
# 墨与象牙的粗糙度（金属度都是 0）。印上去的墨是哑光的，象牙面是抛光的 ——
# 这个差别在近景里比颜色差别更"真"：墨不反光，牌身反光。
INK_ROUGHNESS = 0.62
IVORY_ROUGHNESS = 0.24

GROOVE_DEPTH = 0.35     # 高度场里凹槽的深度（1.0 = 象牙面）
BEVEL_SIGMA = 1.2       # 倒角宽度（像素，@512 宽）
NORMAL_STRENGTH = 10.0  # 法线坡度放大倍数（3.2 在加载屏上都看不出来）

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


# --- 元素：一条"线"就是一环 -------------------------------------------------

def winding_regions(contours):
    """按 TrueType 的 nonzero 绕数把轮廓配成"墨区"（每条线一环）。

    不能用"嵌套奇偶"：字体里有些笔画是**单条实心轮廓**（比如筒点心那颗 Ø47 的
    圆点，直径比线宽 66 还小，画出来就是一坨），它套在几层环里面，奇偶会把它判成
    "孔" —— 圆心就被挖空了。绕数是字体自己的填充规则，按它判才和原图一致：
      · 轮廓 i 的外侧绕数 = 所有包住它的轮廓的有向面积符号之和
      · 外侧 0 / 内侧非 0 → 墨区开始；外侧非 0 / 内侧 0 → 墨区结束（孔）
      · 两侧都非 0 → 墨区内部的细节线，不改变墨/空
    字体自带的牌框（两条 bbox 恰好是整张牌和框内沿的轮廓）先剔掉。
    """
    frame_boxes = [BOX, (66.0, -61.0, 1295.0, 1621.0)]   # 整牌 / 框内沿
    polys = [flatten(c) for c in contours]
    keep = []
    for p in polys:
        b = bbox(p)
        if any(all(abs(b[k] - f[k]) < 3 for k in range(4)) for f in frame_boxes):
            continue
        keep.append(p)

    probes = [probe(p) for p in keep]
    signs = [-1 if signed_area(p) < 0 else 1 for p in keep]
    w_out, w_in = [], []
    for i in range(len(keep)):
        w = sum(signs[j] for j in range(len(keep)) if j != i and inside(probes[i], keep[j]))
        w_out.append(w)
        w_in.append(w + signs[i])

    starts = [i for i in range(len(keep)) if w_out[i] == 0 and w_in[i] != 0]
    ends = [i for i in range(len(keep)) if w_out[i] != 0 and w_in[i] == 0]

    regions = []
    for s in starts:
        holes = [keep[e] for e in ends
                 if inside(probes[e], keep[s])
                 and not any(t != s and inside(probes[e], keep[t]) and inside(probes[t], keep[s])
                             for t in starts)]
        b = bbox(keep[s])
        regions.append({
            "outer": keep[s], "holes": holes, "box": b,
            "cx": (b[0] + b[2]) / 2, "cy": (b[1] + b[3]) / 2,
            "w": b[2] - b[0], "h": b[3] - b[1],
        })
    return regions


def signed_area(poly):
    a = 0.0
    for i in range(len(poly)):
        x1, y1 = poly[i]
        x2, y2 = poly[(i + 1) % len(poly)]
        a += x1 * y2 - x2 * y1
    return a / 2


def probe(poly):
    """轮廓内部一点。取最左顶点往右挪半格——但要偏一点 y，
    否则射线正好扫过对径的顶点，射线法会数错交点（筒心那颗点踩过这个坑）。"""
    i = min(range(len(poly)), key=lambda k: poly[k][0])
    vx, vy = poly[i]
    for dx, dy in ((0.6, 0.35), (0.6, -0.35), (1.2, 0.7), (1.2, -0.7), (2.0, 1.2), (2.0, -1.2)):
        pt = (vx + dx, vy + dy)
        if inside(pt, poly):
            return pt
    return (vx + 0.6, vy + 0.35)


def ink_mask(regions, size, scale, oy):
    """墨迹掩码：**每个墨区单独画再 OR**。

    顺序不能反：一个墨区的"孔"若在另一个墨区之后才画，会用 0 把人家已经画好的
    墨擦掉（牌框的孔擦掉了筒心那颗点，五筒张的全空心就是这么来的）。
    """
    acc = Image.new("L", size, 0)
    for r in regions:
        one = Image.new("L", size, 0)
        d = ImageDraw.Draw(one)
        d.polygon(to_px(r["outer"], scale, oy), fill=255)
        for h in r["holes"]:
            d.polygon(to_px(h, scale, oy), fill=0)
        acc = ImageChops.lighter(acc, one)
    return acc


# --- 上色规则 ---------------------------------------------------------------

def pin_palette(n: int) -> list[tuple[int, int, int]]:
    """筒子 n 颗点时，按"行优先"顺序的颜色（来源见文件头）。"""
    if n == 2:
        return [GREEN, RED]        # 用户那副牌：绿上红下（原先是"绿+墨"）
    if n == 3:
        return [GREEN, RED, INK]
    if n == 4:
        return [RED, GREEN, GREEN, RED]          # 对角同色：绿 / 红（原先另一对是墨）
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


def dot_centers(regions):
    """筒子每颗点的中心：取小要素（点心/内环）的中心按邻近聚团。

    七筒、八筒的外圈在字体里是连成一条轮廓的，团心会把"整圈"算成一个中心；
    但每颗点里那枚小点心永远是独立的一条，所以拿小要素认点最稳。
    """
    small = [r for r in regions if r["w"] <= 200]
    groups: list[list[dict]] = []
    for r in small:
        for g in groups:
            if abs(g[0]["cx"] - r["cx"]) < 45 and abs(g[0]["cy"] - r["cy"]) < 45:
                g.append(r)
                break
        else:
            groups.append([r])
    centers = [((sum(r["cx"] for r in g) / len(g)), (sum(r["cy"] for r in g) / len(g)))
               for g in groups]
    centers.sort(key=lambda c: (-c[1], c[0]))       # 行优先
    return centers


def group_rows(regions, tol: float | None = None):
    """按 y 把元素分行（从上到下），行内按 x 从左到右。"""
    rows: list[list[dict]] = []
    for r in sorted(regions, key=lambda x: -x["cy"]):
        limit = tol if tol is not None else r["h"] * 0.5
        if rows and abs(rows[-1][0]["cy"] - r["cy"]) < limit:
            rows[-1].append(r)
        else:
            rows.append([r])
    for row in rows:
        row.sort(key=lambda x: x["cx"])
    return rows


def color_of(tid: int, e, regions):
    """一张牌里，这条线该用什么颜色（三色：红 / 绿 / 墨黑）。"""
    if tid < 9:                                   # 万子：数字墨黑、萬朱红
        return RED if e["cy"] < 900 else INK
    if tid < 18:                                  # 筒子：按"最近的点点中心"归属
        n = tid - 9 + 1
        centers = dot_centers(regions)
        if n == 1:                                # 一筒：外→内 墨黑 / 绿 / 红 / 绿
            rings = sorted(regions, key=lambda r: -r["w"])
            rank = rings.index(e) if e in rings else 0
            return [INK, GREEN, RED, GREEN][min(rank, 3)]
        idx = min(range(len(centers)),
                  key=lambda i: (centers[i][0] - e["cx"]) ** 2 + (centers[i][1] - e["cy"]) ** 2)
        colors = pin_palette(n)
        if idx < len(colors):
            color = colors[idx]
        else:
            color = colors[-1]
        if n == 5:                                # 中心那颗红
            mid = min(range(len(centers)),
                      key=lambda i: (centers[i][0] - CXC) ** 2 + (centers[i][1] - CYC) ** 2)
            if idx == mid:
                color = RED
        return color
    if tid < 27:                                  # 索子
        n = tid - 18 + 1
        sticks = regions
        if n == 1:
            # 眼睛在字体里是独立的一枚环，整只鸟刷一色会把它淹掉 —— 单独给红
            return RED if e["w"] < 200 else GREEN
        if n == 5:                                # 中心一条红
            mid = min(sticks, key=lambda x: (x["cx"] - CXC) ** 2 + (x["cy"] - CYC) ** 2)
            return RED if e is mid else GREEN
        if n == 7:
            # 顶上一条红；**第二行**中间那条墨黑（用户 2026-11-22：黑条在第二行，
            # 不在第三行）。行按 y 分：第一行 1 条、二三行各 3 条。
            rows = group_rows(sticks)
            top = rows[0][0]
            mid = None
            if len(rows) > 1:
                mid = min(rows[1], key=lambda x: abs(x["cx"] - CXC))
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

def to_px(poly, scale, oy):
    return [(x * scale, (BOX[3] - y) * scale + oy) for x, y in poly]


def draw(regions, color_of_one, size, scale, oy):
    """先算墨迹（每个墨区单独画再 OR），再按颜色分层贴。"""
    img = Image.new("RGB", size, IVORY)
    lay = ink_mask(regions, size, scale, oy)
    canvas = Image.new("RGB", size, IVORY)
    canvas.paste(Image.new("RGB", size, IVORY), (0, 0), lay)

    groups: dict[tuple[int, int, int], list[dict]] = {}
    for e in regions:
        groups.setdefault(color_of_one(e), []).append(e)
    for color, es in groups.items():
        mask = Image.new("L", size, 0)
        for e in es:
            one = Image.new("L", size, 0)
            d = ImageDraw.Draw(one)
            d.polygon(to_px(e["outer"], scale, oy), fill=255)
            for h in e["holes"]:
                d.polygon(to_px(h, scale, oy), fill=0)
            mask = ImageChops.lighter(mask, one)
        canvas.paste(Image.new("RGB", size, color), (0, 0), mask)
    return canvas


def bake_pin(tid: int, regions, size, scale, oy):
    """筒子：颜色按**离哪颗点最近**逐像素分，不是按元素分。

    为什么不能按元素：七筒/八筒的外圈在字体里连成了一整条轮廓（一条元素横跨整张牌），
    按元素上色只能给它一个颜色 —— 七筒"上三绿下四红"就变成了整圈一个色
    （用户 2026-11-22：头顶三个筒是红的，应该是绿的）。改成以点为种子做最近邻分区，
    一条合并轮廓也能被切开上色，规则还是"行优先的那张调色板"。
    """
    n = tid - 9 + 1
    lay = ink_mask(regions, size, scale, oy)
    if n == 1:
        # 一筒是同心圆，没有"点"可分，仍按元素上色
        return draw(regions, lambda e: color_of(tid, e, regions), size, scale, oy)
    import numpy as np
    centers = dot_centers(regions)
    colors = list(pin_palette(n))
    if len(colors) < len(centers):
        colors += [colors[-1]] * (len(centers) - len(colors))
    if n == 5:
        # 五筒 = 四筒的对角 + 中心红。**按位置给色，不能按调色板下标**：
        # 四角 + 中心按行优先排出来是 [左上, 右上, 中心, 左下, 右下]，照着
        # [墨, 绿, 绿, 墨] 对下标，左下会拿到墨 —— 对角就断了（2026-11-22 修）
        colors = []
        for cx, cy in centers:
            if abs(cx - CXC) < 60 and abs(cy - CYC) < 60:
                colors.append(RED)                # 中心那颗红
            elif (cx - CXC) * (cy - CYC) < 0:
                colors.append(INK)                # 左上-右下这条对角线（和四筒一致）
            else:
                colors.append(GREEN)              # 另一条对角线
    w, h = size
    ys, xs = np.mgrid[0:h, 0:w]
    best = np.full((h, w), np.inf, dtype=np.float32)
    pick = np.zeros((h, w), dtype=np.uint8)
    for k, (cx, cy) in enumerate(centers):
        px, py = cx * scale, (BOX[3] - cy) * scale + oy
        d = ((xs - px) ** 2 + (ys - py) ** 2).astype(np.float32)
        closer = d < best
        best[closer] = d[closer]
        pick[closer] = k
    ink = np.asarray(lay) > 127
    arr = np.empty((h, w, 3), dtype=np.uint8)
    arr[...] = np.array(IVORY, dtype=np.uint8)
    for k, color in enumerate(colors):
        m = ink & (pick == k)
        arr[m] = np.array(color, dtype=np.uint8)
    return Image.fromarray(arr)


def bake(tile, size, scale, oy):
    tid = tile["id"]
    regions = winding_regions(tile["contours"])
    if 9 <= tid < 18:
        return bake_pin(tid, regions, size, scale, oy)
    return draw(regions, lambda e: color_of(tid, e, regions), size, scale, oy)


def bake_normal(img, w, h):
    """由成品颜色图反推高度场，再出法线图（OpenGL / glTF 约定：G 朝上）。

    墨 = 刻进去的凹槽。掩码糊一遍得到倒角，法线是高度梯度；
    法线图必须按**线性**贴图加载（Rust 侧 `is_srgb=false`），否则会被 gamma 解码。
    """
    import numpy as np
    a = np.asarray(img, dtype=np.float32) / 255.0
    ivory = np.array(IVORY, dtype=np.float32) / 255.0
    ink = np.abs(a - ivory).sum(axis=2) > 0.10
    blurred = Image.fromarray((ink.astype(np.float32) * 255).astype(np.uint8))
    blurred = blurred.filter(ImageFilter.GaussianBlur(BEVEL_SIGMA))
    m = np.asarray(blurred, dtype=np.float32) / 255.0

    height = 1.0 - GROOVE_DEPTH * m
    gy, gx = np.gradient(height)                  # 图像坐标：y 向下
    nx = -gx * NORMAL_STRENGTH * w / 512.0
    ny = gy * NORMAL_STRENGTH * h / 768.0         # 转成 glTF 的 +Y 朝上
    nz = np.ones_like(nx)
    ln = np.sqrt(nx * nx + ny * ny + nz * nz)
    nx, ny, nz = nx / ln, ny / ln, nz / ln
    rgb = np.stack([nx * 0.5 + 0.5, ny * 0.5 + 0.5, nz * 0.5 + 0.5], axis=2)
    return Image.fromarray((np.clip(rgb, 0, 1) * 255).astype(np.uint8))


def bake_mr(img):
    """金属-粗糙度图（G = 粗糙度，B = 金属度，都是 0..1 的线性值）。

    墨是印/填进凹槽的颜料：哑光（0.62）；象牙面是抛光塑料：亮（0.24）。
    材质侧 `perceptual_roughness` 要设成 1.0，否则会跟这里的值相乘。
    """
    import numpy as np
    a = np.asarray(img, dtype=np.float32) / 255.0
    ivory = np.array(IVORY, dtype=np.float32) / 255.0
    ink = np.abs(a - ivory).sum(axis=2) > 0.10
    # 边缘用一圈羽化，免得粗糙度突变出一条硬线
    f = np.asarray(Image.fromarray((ink * 255).astype(np.uint8))
                   .filter(ImageFilter.GaussianBlur(0.8)), dtype=np.float32) / 255.0
    rough = IVORY_ROUGHNESS + (INK_ROUGHNESS - IVORY_ROUGHNESS) * f
    h, w = rough.shape
    out = np.zeros((h, w, 3), dtype=np.float32)
    out[..., 1] = rough          # G = roughness
    out[..., 2] = 0.0            # B = metallic（非金属）
    return Image.fromarray((np.clip(out, 0, 1) * 255).astype(np.uint8))


def main() -> None:
    global BOX, CXC, CYC, GROOVE_DEPTH, BEVEL_SIGMA, NORMAL_STRENGTH
    ap = argparse.ArgumentParser()
    ap.add_argument("--size", default="512x768", help="输出尺寸，默认 512x768")
    ap.add_argument("--sheet", help="另存一张 34 张总览")
    ap.add_argument("--no-normal", action="store_true", help="只出颜色，不烘法线")
    ap.add_argument("--groove", type=float, default=GROOVE_DEPTH, help="凹槽深度（高度场）")
    ap.add_argument("--bevel", type=float, default=BEVEL_SIGMA, help="倒角宽（像素 @512 宽）")
    ap.add_argument("--normal-strength", type=float, default=NORMAL_STRENGTH, help="法线坡度倍数")
    args = ap.parse_args()

    data = json.loads(SRC.read_text())
    BOX = tuple(float(v) for v in data["box"])
    CXC = (BOX[0] + BOX[2]) / 2
    CYC = (BOX[1] + BOX[3]) / 2

    GROOVE_DEPTH, BEVEL_SIGMA, NORMAL_STRENGTH = args.groove, args.bevel, args.normal_strength
    w, h = (int(v) for v in args.size.lower().split("x"))
    big = (w * SUPERSAMPLE, h * SUPERSAMPLE)
    scale = big[0] / (BOX[2] - BOX[0])
    oy = (big[1] - (BOX[3] - BOX[1]) * scale) / 2

    OUT.mkdir(parents=True, exist_ok=True)
    (ROOT / "assets/faces/normal").mkdir(parents=True, exist_ok=True)
    (ROOT / "assets/faces/mr").mkdir(parents=True, exist_ok=True)
    tiles = []
    for tile, name in zip(data["tiles"], FILES):
        img = bake(tile, big, scale, oy).resize((w, h), Image.LANCZOS)
        img.save(OUT / name)
        if not args.no_normal:
            normal = bake_normal(img, w, h)
            normal.save(ROOT / "assets/faces/normal" / name)
            bake_mr(img).save(ROOT / "assets/faces/mr" / name)
        tiles.append(img)
    print(f"写出 {OUT.relative_to(ROOT)}/{len(tiles)} 张 {w}×{h}")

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
