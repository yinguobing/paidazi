#!/usr/bin/env python3
"""生成房间用的贴图：木地板。

台呢、桌面木料、房间全景都用 Poly Haven 的 CC0 素材（见 assets/NOTICE.md）。
地板这块是程序化生成的：它要铺满 10 米见方、还要有清晰的板缝和木纹，
用现成 1k 素材拉那么大会糊，自己画反而更干净。

用法：
    python3 tools/gen-textures.py            # 写到 assets/textures/
"""
from __future__ import annotations

import pathlib

import numpy as np
from PIL import Image

OUT = pathlib.Path(__file__).resolve().parent.parent / "assets" / "textures"
RNG = np.random.default_rng(20261116)


def _value_noise(shape: tuple[int, int], cells: int, rng: np.random.Generator) -> np.ndarray:
    """低频噪声：小网格随机值 + 双线性放大，用于"大块的深浅不均"。"""
    h, w = shape
    grid = rng.random((cells + 1, cells + 1)).astype(np.float32)
    ys = np.linspace(0, cells, h, endpoint=False)
    xs = np.linspace(0, cells, w, endpoint=False)
    y0 = ys.astype(int)
    x0 = xs.astype(int)
    fy = (ys - y0)[:, None]
    fx = (xs - x0)[None, :]
    # smoothstep 让放大后没有格子边
    fy = fy * fy * (3 - 2 * fy)
    fx = fx * fx * (3 - 2 * fx)
    g00 = grid[np.ix_(y0, x0)]
    g10 = grid[np.ix_(y0, x0 + 1)]
    g01 = grid[np.ix_(y0 + 1, x0)]
    g11 = grid[np.ix_(y0 + 1, x0 + 1)]
    top = g00 * (1 - fx) + g10 * fx
    bot = g01 * (1 - fx) + g11 * fx
    return top * (1 - fy) + bot * fy


def floor_planks(size: int = 2048, meters: float = 10.0) -> None:
    """木地板：沿 x 方向铺板，板宽约 18 cm，端头错缝。

    铺满 `meters` 见方（贴图按 1:1 贴上，所以整体像素 = size/meters）。
    """
    px_per_m = size / meters
    plank_w = int(0.18 * px_per_m)  # 单块板宽（像素）
    seam = max(1, int(0.003 * px_per_m))  # 板缝宽（像素）

    base = np.array([96, 68, 48], dtype=np.float32)
    img = np.zeros((size, size, 3), dtype=np.float32)

    rows = int(np.ceil(size / plank_w))
    for row in range(rows):
        y0 = row * plank_w
        y1 = min(size, y0 + plank_w)
        if y0 >= size:
            break
        # 每块板的底色略有差异，看起来才不像塑料
        tone = RNG.normal(0.0, 7.0)
        warm = RNG.normal(0.0, 3.0)
        # 沿 x 的木纹：低频 + 细密，横向拉伸
        grain = _value_noise((y1 - y0, size), 2, RNG)
        grain = (grain - 0.5) * 22.0
        fiber = RNG.normal(0.0, 2.4, (y1 - y0, size)).astype(np.float32)
        streak = np.sin(np.arange(size) * (0.02 + RNG.random() * 0.01))[None, :] * 3.0

        block = base[None, None, :] + (grain + fiber + streak)[:, :, None]
        block[:, :, 0] += tone + warm
        block[:, :, 1] += tone - warm * 0.3
        block[:, :, 2] += tone - warm * 0.6
        img[y0:y1] = block

        # 端头缝：每块板随机错开，长度 1.2~2.4 m
        x = int(RNG.random() * size)
        while x < size:
            length = int(RNG.uniform(1.2, 2.4) * px_per_m)
            x += length
            if x >= size:
                break
            img[y0:y1, max(0, x - seam) : min(size, x)] *= 0.45
        # 长边缝（每行顶部一条）
        img[y0 : min(y1, y0 + seam)] *= 0.42

    img = np.clip(img, 0, 255).astype(np.uint8)
    Image.fromarray(img).save(OUT / "floor_planks.jpg", quality=88, optimize=True)
    print("floor_planks.jpg", size, "x", size, "(10 m)")



def night_paving(size: int = 2048, meters: float = 4.0) -> None:
    """青砖地：砖面偏冷的灰蓝，砖缝里有苔痕。

    **这是 albedo，不是"夜景"。** 第一版把夜色烘进了贴图（基色 46,50,53），
    材质上又乘了 0.52，结果地面在画面上几乎是纯黑 —— 50° 俯角下玩家只能看到
    "一块暗背景"，看不出脚底下是砖。夜色该由灯和雾来造：贴图给的是砖本来的颜色
    （青砖反照率大约 0.3），暗到什么程度交给月光和灯。

    `meters` 是"这一张贴图铺多少米"：4 m 大约 6 块砖横排，
    桌边到画面边缘约 3~5 m，铺 2~3 次就够，不会有明显的重复感。
    """
    px_per_m = size / meters
    brick_w = int(0.62 * px_per_m)  # 一块砖 62 cm
    brick_h = int(0.30 * px_per_m)  # 30 cm
    joint = max(2, int(0.012 * px_per_m))  # 砖缝 12 mm

    base = np.array([108, 116, 120], dtype=np.float32)
    # 大尺度的明暗起伏：地面不是一块平色，有湿、有干、有被灯照亮的一侧
    low = _value_noise((size, size), 4, RNG)
    low = (low - 0.5) * 34.0
    img = np.tile(base, (size, size, 1)) + low[:, :, None]

    rows = int(np.ceil(size / brick_h))
    for row in range(rows):
        y0 = row * brick_h
        y1 = min(size, y0 + brick_h)
        if y0 >= size:
            break
        # 每块砖略有色差，冷一点
        tone = RNG.normal(0.0, 11.0)
        block = img[y0:y1]
        block[:, :, 0] += tone - 2.0
        block[:, :, 1] += tone
        block[:, :, 2] += tone + 3.0
        # 砖面细颗粒
        grain = RNG.normal(0.0, 3.2, (y1 - y0, size)).astype(np.float32)
        img[y0:y1] += grain[:, :, None]
        # 横缝
        img[y0 : min(y1, y0 + joint)] *= 0.32
        # 错缝：每行砖头错开半块
        offset = (row % 2) * brick_w // 2
        x = offset
        while x < size:
            img[y0:y1, max(0, x - joint) : min(size, x)] *= 0.34
            x += brick_w

    # 苔痕：砖缝附近的绿色噪点（只落在暗的地方，看着才像"长了苔"）
    moss = _value_noise((size, size), 3, RNG)
    dark = (img.mean(axis=2) < 62.0).astype(np.float32)
    moss_mask = np.clip((moss - 0.62) * 4.0, 0.0, 1.0) * dark
    img[:, :, 0] -= moss_mask * 14.0
    img[:, :, 1] += moss_mask * 34.0
    img[:, :, 2] -= moss_mask * 10.0

    # 湿斑：低频乘法，把地面分成"湿的暗、干的亮"几块
    wet = _value_noise((size, size), 32, RNG)
    wet = 0.62 + 0.55 * np.clip((wet - 0.35) * 1.6, 0.0, 1.0)
    img *= wet[:, :, None]

    img = np.clip(img, 0, 255).astype(np.uint8)
    Image.fromarray(img).save(OUT / "night_paving.jpg", quality=86, optimize=True)
    print("night_paving.jpg", size, "x", size, f"({meters} m)")


def night_sky(size: int = 2048, height: int = 1024) -> None:
    """等距柱状的夜景天空：上方深蓝近黑，地平线附近一点冷光，右上角一轮虚月。

    星点只给很少、很暗的几颗 —— 多了就假，像贴纸。
    """
    ys = np.linspace(0.0, 1.0, height)[:, None]
    # v=0 是上方（相机里看到的是球的内侧，材质会翻 v）
    top = np.array([7, 11, 18], dtype=np.float32)
    # 地平线附近留一层薄雾般的冷光：远处的树影要有东西可衬，否则一片死黑
    horizon = np.array([44, 54, 62], dtype=np.float32)
    t = np.clip(ys * 1.6, 0.0, 1.0) ** 1.4
    img = top[None, None, :] * (1 - t[:, :, None]) + horizon[None, None, :] * t[:, :, None]
    img = np.tile(img, (1, size, 1)).astype(np.float32)

    # 树影：烘进天空球。做成 3D 面片在低俯角下会变成大黑三角（试过），
    # 静态背景上的剪影反而稳定 —— 反正是"远山/远树"，它本来就不该有视差。
    crown = (
        0.52
        + 0.030 * np.sin(np.linspace(0, 1, size) * 9.0 + 0.6)
        + 0.018 * np.sin(np.linspace(0, 1, size) * 23.0 + 2.2)
        + 0.008 * np.sin(np.linspace(0, 1, size) * 61.0 + 1.1)
    )
    yy = np.linspace(0.0, 1.0, height)[:, None]
    below = (yy > crown[None, :]).astype(np.float32)
    # 越靠近地平线越黑（远树是背光的）
    depth = np.clip((yy - crown[None, :]) * 30.0, 0.0, 1.0)
    tree = below * (0.25 + 0.75 * depth)
    img = img * (1.0 - tree[:, :, None] * 0.92) + np.array([9, 13, 15])[None, None, :] * (
        tree[:, :, None] * 0.92
    )

    # 右上方的虚月：一大团柔和的光，不是硬圆
    yy, xx = np.mgrid[0:height, 0:size].astype(np.float32)
    cx, cy = size * 0.74, height * 0.20
    r = np.sqrt(((xx - cx) / 1.0) ** 2 + ((yy - cy) / 0.62) ** 2)
    glow = np.exp(-(r / (size * 0.055)) ** 1.6) * 60.0
    img += glow[:, :, None] * np.array([0.85, 0.92, 1.0])[None, None, :]

    # 很少的星
    for _ in range(70):
        sx = int(RNG.integers(0, size))
        sy = int(RNG.integers(0, int(height * 0.55)))
        b = RNG.uniform(6.0, 26.0)
        img[max(0, sy - 1) : sy + 2, max(0, sx - 1) : sx + 2] += b

    img = np.clip(img, 0, 255).astype(np.uint8)
    Image.fromarray(img).save(OUT / "night_sky.jpg", quality=88, optimize=True)
    print("night_sky.jpg", size, "x", height)



def tree_line(width: int = 2048, height: int = 512) -> None:
    """远处的树影剪影：一条不平整的树冠线，中间有高有低，边缘带细枝。

    透明 PNG。夜景里当"远山/树影"用，颜色由材质给（近黑），所以这里只画 alpha。
    """
    x = np.linspace(0.0, 1.0, width)
    # 三层不同频率的起伏叠起来，才有远树的层次感
    waves = (
        0.10 * np.sin(x * 6.0 + 0.7)
        + 0.06 * np.sin(x * 17.0 + 2.1)
        + 0.03 * np.sin(x * 41.0 + 0.3)
        + 0.02 * np.sin(x * 97.0 + 1.7)
    )
    crown = 0.30 + waves  # 树冠线（0=底部，1=顶部）
    ys = np.linspace(1.0, 0.0, height)[:, None]
    alpha = (ys < crown[None, :]).astype(np.float32)
    # 顶部做一点羽化，剪影边缘不会像刀切
    edge = np.clip((crown[None, :] - ys) * height / 6.0, 0.0, 1.0)
    alpha = np.minimum(alpha, edge)

    img = np.zeros((height, width, 4), dtype=np.uint8)
    img[:, :, 0] = 10
    img[:, :, 1] = 14
    img[:, :, 2] = 14
    img[:, :, 3] = (alpha * 255).astype(np.uint8)
    Image.fromarray(img, "RGBA").save(OUT / "tree_line.png", optimize=True)
    print("tree_line.png", width, "x", height)


def firefly_glow(size: int = 64) -> None:
    """萤火虫的光点：一个几像素的亮点 + 一小圈很淡的光晕，边缘必须压到 0。

    第一版是「宽光晕」，两个问题：贴到 7.5 cm 的面片上就是一个拳头大的光斑
    （用户："像流星"）；而且边缘 alpha 还有 12/255，在暗背景上能看出一块**方形**
    的淡光 —— 面片的四个角直接暴露出来。

    现在：核心 sigma 只有 0.1（半径的 1/10），光晕 sigma 0.35，到 r=1（面片边缘）
    时 exp(-(1/0.35)²) = 3e-4，乘上 0.18 后小于 1/255，四边自然是 0，不会有方框。
    """
    ys = np.linspace(-1.0, 1.0, size)[:, None]
    xs = np.linspace(-1.0, 1.0, size)[None, :]
    r = np.sqrt(xs * xs + ys * ys)
    core = np.exp(-((r / 0.10) ** 2))
    halo = np.exp(-((r / 0.35) ** 2)) * 0.18
    a = np.clip(core + halo, 0.0, 1.0)
    # 保险：明确把最外圈清零，不依赖指数的尾巴够不够小
    a[r >= 0.98] = 0.0
    img = np.zeros((size, size, 4), dtype=np.uint8)
    # 偏黄绿（萤火虫的冷光），核心接近白，读起来才像"一点"光而不是一块色块
    img[:, :, 0] = 252
    img[:, :, 1] = 255
    img[:, :, 2] = 178
    img[:, :, 3] = (a * 255).astype(np.uint8)
    Image.fromarray(img, "RGBA").save(OUT / "firefly_glow.png", optimize=True)
    print("firefly_glow.png", size, "x", size, "边缘 alpha =", int(img[0, 0, 3]))


def hole_depth(size: int = 128) -> None:
    """机关翻开时露出的那个洞：不要一块纯黑，要有"槽"的层次。

    台呢没法真挖洞（要重建整张网格），所以洞是盖在台呢上的一块面片。
    纯黑读起来像一块黑布；真实的凹槽是这样：
    - **边缘一圈稍亮**：槽壁的倒角被灯光扫到；
    - **往里迅速变暗**：光进不去；
    - **最里面几乎全黑**，再叠一点点噪点，避免死板的纯色。
    """
    y, x = np.mgrid[0:size, 0:size].astype(np.float32)
    # 到边缘的距离（0 = 边上，1 = 中心），圆角方形：取到最近一条边的距离
    u = np.minimum(np.minimum(x, size - 1 - x), np.minimum(y, size - 1 - y)) / (size * 0.5)
    u = np.clip(u, 0.0, 1.0)
    # 槽壁倒角：边缘 0~8% 有一道亮边，然后指数衰减到内部
    lip = np.exp(-((u / 0.12) ** 2)) * 0.16
    inner = 0.030 * (1.0 - u) ** 0.7
    base = 0.022 + lip + inner
    # 越远（画面上方）越暗：光从玩家这一侧打过来
    v = y / size
    base *= 0.75 + 0.35 * v
    # 细噪点：别让里面是一整块纯色
    base += RNG.normal(0.0, 0.004, (size, size)).astype(np.float32)
    rgb = np.clip(base[:, :, None] * np.array([0.98, 1.0, 0.97]), 0.0, 1.0)
    img = (rgb * 255).astype(np.uint8)
    Image.fromarray(img).save(OUT / "hole_depth.png", optimize=True)
    print("hole_depth.png", size, "x", size)


def table_wood(size: int = 1024) -> None:
    """桌面木料：连续的胡桃木纹理（不是拼板）。

    Poly Haven 的 veneer 贴图对比度太低，铺到 1 m 长的桌沿上被光照一压就成
    一块塑料似的棕色。这里自己画：靠"低频扰动的年轮 + 细纤维 + 几道深色筋"，
    对比度拉出来，缩到桌沿这个尺度也看得出是木头。
    """
    base = np.array([104, 72, 48], dtype=np.float32)
    yy, xx = np.mgrid[0:size, 0:size].astype(np.float32)

    # 年轮：把 y 用低频噪声扰动，再取 sin，形成不规则的年轮线
    warp = (_value_noise((size, size), 4, RNG) - 0.5) * 90.0
    rings = np.sin((yy + warp) * 0.055) * 0.5 + 0.5
    rings = rings**3  # 让年轮成为细线而不是渐变
    # 细纤维（沿 x 拉长：先按列噪声，再横向平滑）
    fiber = _value_noise((size, 32), 2, RNG)
    fiber = np.repeat(fiber, size // 32, axis=1)[:, :size]
    fiber = (fiber - 0.5) * 10.0
    grain = RNG.normal(0.0, 1.6, (size, size)).astype(np.float32)

    # 深色筋：几条更黑的年轮线
    dark = np.clip((rings - 0.82) / 0.18, 0, 1) ** 2 * -55.0

    delta = rings * 22.0 - 14.0 + fiber + grain + dark
    img = np.clip(base[None, None, :] + delta[:, :, None], 0, 255).astype(np.uint8)
    Image.fromarray(img).save(OUT / "table_wood.jpg", quality=90, optimize=True)
    print("table_wood.jpg", size, "x", size)


if __name__ == "__main__":
    OUT.mkdir(parents=True, exist_ok=True)
    floor_planks()
    table_wood()
    night_paving()
    night_sky()
    tree_line()
    firefly_glow()
    hole_depth()
