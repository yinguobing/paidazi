#!/usr/bin/env python3
"""算出"游戏真正会读哪些素材"，给打包脚本用（只拷这些）。

为什么要它：`assets/` 里有三类东西只对**开发**有意义 ——
1. 仓库里留档的原始素材（`faces/svg/` 旧 SVG、`fonts/src/` 原始字库）；
2. 历史版本留下、现在没人读的贴图/贴字（2D 时代的 `textures/labels/胡.png` 之类）；
3. 生成脚本的中间产物。
把它们打进包，既占体积，又让人以为"游戏资源就这么乱"。

判据（宁可多留、不可少留）：
- 代码/工具里的字符串字面量，按 **子串包含** 匹配（`"{tex_root}/textures/felt_diffuse.jpg"`
  这种拼出来的路径，只有子串匹配才认得出来）、外加目录前缀匹配；
- 字面量里带 `{` 的（`format!("labels/{name}.png")`）：把 `{` 之前那段当**目录前缀**，
  整个目录一起留 —— 静态分析看不到 `name` 的全集，漏一个就是一块空贴图；
- 另外硬编码一份 `ALWAYS`（动态拼出来的路径、清单文件等）；
- `DEV_ONLY` 里的东西（仓库留档的 SVG 原图、原字库）一律不进包，但许可证要留。

输出：`assets.manifest`（每行一个相对路径），并在 stderr 打一份统计。
"""
from __future__ import annotations

import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
ASSETS = ROOT / "assets"

# 静态分析看不到的（改加载逻辑时记得同步这里）：
# - 动态拼出来的固定文件
# - `MJ3D_WOOD` 能现场换的几种木料（默认只有 wood_dark，但换个环境变量就得有）
# - 目录前缀规则兜不住的（`textures/wind/<n>.png` 这类由名单拼的，靠前缀规则已覆盖）
ALWAYS = [
    "ibl/diffuse.bin",
    "ibl/specular.bin",
    "sfx/manifest.json",
    "textures/wood_dark.jpg",
    "textures/wood_rosewood.jpg",
    "textures/wood_diffuse.jpg",
    "textures/wood_normal.jpg",
    "textures/table_wood.jpg",
]

# 只有在仓库里留档意义的东西：不进包（但许可证必须随产物分发）
DEV_ONLY = [
    "faces/svg/",
    "fonts/src/",
]
# 这些即使在 DEV_ONLY 目录下也要留
KEEP_ALWAYS_DEV = [
    "fonts/LICENSE-",
]

EXT = r"(?:png|jpg|jpeg|ttf|otf|ogg|wav|bin|json|rgba|ico|icns)"


def literals() -> set[str]:
    out: set[str] = set()
    sources = list((ROOT / "crates").rglob("*.rs")) + list((ROOT / "tools").rglob("*.*"))
    for path in sources:
        if not path.is_file():
            continue
        for chunk in re.findall(
            r'"([^"\\\n]{1,120})"',
            path.read_text(encoding="utf-8", errors="ignore"),
        ):
            out.add(chunk)
    return out


def main() -> None:
    blob = literals()
    # 目录前缀：代码里出现 "faces/png/" 这种，就把该目录下所有文件都算引用
    prefixes = {b for b in blob if b.endswith("/")}
    # `format!("labels/{name}.png")`：把 `{` 之前那段当目录前缀（`labels/`）
    for b in blob:
        if "{" in b:
            head = b.split("{", 1)[0]
            if "/" in head:
                prefixes.add(head)
    # 子串匹配：拼出来的路径（"…/textures/xxx.jpg"、"textures/{wood_name}.jpg"）
    # 只能这么认 —— 去掉扩展名再比，`wood_dark` 这种只以"名字片段"出现的才认得出。
    # 宁可多留：漏一个素材，玩的时候就是一块粉色的空贴图。
    joined = "\n".join(blob)
    files = sorted(p for p in ASSETS.rglob("*") if p.is_file())
    keep: list[pathlib.Path] = []
    for p in files:
        rel = p.relative_to(ASSETS).as_posix()
        stem = p.stem  # 不带扩展名
        dev_only = any(rel.startswith(d) for d in DEV_ONLY)
        keep_dev = any(rel.startswith(k) for k in KEEP_ALWAYS_DEV)
        if dev_only and not keep_dev:
            continue
        # 许可证与 NOTICE 必须随产物分发（OFL 要求），不看代码里有没有引用
        if p.name.startswith("LICENSE") or p.name == "NOTICE.md":
            keep.append(p)
            continue
        if rel in ALWAYS or p.name in joined or stem in joined:
            keep.append(p)
            continue
        if any(rel.startswith(pre) for pre in prefixes):
            keep.append(p)
    keep_set = set(keep)
    drop = [p for p in files if p not in keep_set]
    manifest = ROOT / "assets.manifest"
    # 显式 UTF-8 + `\n`：Windows 上默认会按 GBK 读、写出 CRLF（整份 diff 变噪声）
    manifest.write_text(
        "".join(f"{p.relative_to(ASSETS).as_posix()}\n" for p in keep),
        encoding="utf-8",
        newline="\n",
    )
    kept_mb = sum(p.stat().st_size for p in keep) / 1e6
    drop_mb = sum(p.stat().st_size for p in drop) / 1e6
    print(
        f"素材 {len(files)} 个：留 {len(keep)}（{kept_mb:.1f} MB），"
        f"不进包 {len(drop)}（{drop_mb:.1f} MB）",
        file=sys.stderr,
    )
    if drop:
        biggest = sorted(drop, key=lambda p: -p.stat().st_size)[:6]
        print("  不进的几个大的：" + "、".join(
            f"{p.relative_to(ASSETS)}" for p in biggest), file=sys.stderr)


if __name__ == "__main__":
    main()
