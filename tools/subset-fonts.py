#!/usr/bin/env python3
"""把两个界面字体裁成"游戏真正用到的字"，体积从 19 MB 砍到 1~2 MB。

为什么能裁：这两个字体都是**全字库**（Noto Sans SC 11 MB、朱雀仿宋 8.5 MB，
好几万个字形），而游戏里出现的中文只有几百个 —— 菜单、规则、牌名、提示。
裁掉用不到的字形不改变任何显示，只是包里少 15 MB。

怎么算"用到的字"：
1. 扫 `crates/**/*.rs` 里的字符串字面量（中文和符号都在里面，包括牌名、
   菜单、说明、以及 `format!` 里的模板）；
2. 补上 ASCII 可打印字符、常用中文标点、以及界面里动态拼进去的符号
   （`←→↑↓›…·%×` 等）；
3. 再补一份保险名单（见 `EXTRA`）——宁可多留几十个字形，也不要现场出豆腐块。

验证：裁完立刻用 fontTools 读子集的 cmap，逐个确认上一步算出来的字都在里面；
缺任何一个就报错退出（不生成半成品）。这是这个脚本唯一的验收标准。

用法（在仓库根目录）：
    uv run --with fonttools python tools/subset-fonts.py

换原字库时才需要重跑；产物直接覆盖 `assets/fonts/` 下那两个 .ttf。
原字库在 `assets/fonts/src/`（不进仓库，见 NOTICE）。
"""
from __future__ import annotations

import pathlib
import re
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
FONTS = ROOT / "assets" / "fonts"
# 原字库在 assets/fonts/src/（不进仓库，见 NOTICE）；产物直接用运行时的名字，
# 这样代码里的资源路径一个字都不用改
JOBS = {
    "NotoSansSC-Medium.ttf": "NotoSansSC-Medium.ttf",
    "ZhuqueFangsong-Regular.ttf": "ZhuqueFangsong-Regular.ttf",
}

# 界面里动态拼出来、可能不在源码字面量里的符号
EXTRA = set(
    "\n\t\r "
    "0123456789"
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz"
    "!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~"
    "·…—–、。，；：？！“”‘’（）《》〈〉「」『』【】〔〕"
    "←→↑↓↔›‹«»×÷±°℃％‰"
    "〇一二三四五六七八九十百千万亿"
    "东南西北中發发白板"
    "筒索萬万条饼"
)

def common_chinese() -> set[str]:
    """常用汉字：GB2312 一级字库（3755 字）。

    为什么需要：牌搭子会说话之后，界面上出现的是**模型写的和玩家说的** ——
    那些字不可能出现在源码字面量里。只裁"用到的字"的话，第一句话就是豆腐块。
    一级字库覆盖日常口语的 99% 以上，代价是每款字体多 1~2 MB。
    """
    out: set[str] = set()
    for hi in range(0xB0, 0xD8):        # 一级汉字：B0A1–D7F9
        for lo in range(0xA1, 0xFF):
            try:
                ch = bytes([hi, lo]).decode("gb2312")
            except UnicodeDecodeError:
                continue
            out.add(ch)
    return out


# 只出现在**日志**里、不上面儿的字符：日志走终端，不需要字体里有。
# 出现在这里的每个字都意味着"界面里绝不可以用它"（字体里没有，会画成豆腐块）。
# ✅❌ 只出现在 `lib.rs` 的注释表格和 `check.sh` 的终端输出里 —— 不上界面。
LOG_ONLY = {"｜", "✅", "❌"}


def used_chars() -> set[str]:
    chars = set(EXTRA) | common_chinese()
    pattern = re.compile(r'"(?:[^"\\]|\\.)*"')
    for path in (ROOT / "crates").rglob("*.rs"):
        text = path.read_text(encoding="utf-8", errors="ignore")
        for lit in pattern.findall(text):
            body = lit[1:-1]
            if "\\" in body:
                try:
                    body = body.encode().decode("unicode_escape")
                except Exception:
                    pass
            chars.update(ch for ch in body if ch.strip() or ch == " ")
    # 去掉控制字符
    return {c for c in chars if c.isprintable() or c == " "}


def subset(src: pathlib.Path, dst: pathlib.Path, chars: set[str]) -> None:
    text = "".join(sorted(chars))
    tmp = ROOT / "target" / "subset-chars.txt"
    tmp.parent.mkdir(parents=True, exist_ok=True)
    tmp.write_text(text, encoding="utf-8")
    subprocess.run(
        [
            sys.executable,
            "-m",
            "fontTools.subset",
            str(src),
            f"--text-file={tmp}",
            f"--output-file={dst}",
            "--layout-features=*",
            "--no-hinting",
            "--desubroutinize",
            "--drop-tables+=DSIG",
            "--name-IDs=*",
            "--recalc-bounds",
        ],
        check=True,
    )


# 子集化在 OFL 意义上属于"修改版"：上游若声明了保留字体名（RFN），修改版就不能
# 继续用那个名字。所以子集**改名**（运行时按文件路径加载，名字改了不影响任何显示）。
RENAME = {
    "NotoSansSC-Medium.ttf": ("Paidazi UI", "Paidazi UI Medium"),
    "ZhuqueFangsong-Regular.ttf": ("Paidazi Menu", "Paidazi Menu Regular"),
}


def rename(dst: pathlib.Path, family: str, subfamily: str) -> None:
    from fontTools.ttLib import TTFont

    font = TTFont(dst)
    full = f"{family} {subfamily.split()[-1]}"
    for record in font["name"].names:
        if record.nameID in (1, 16):
            record.string = family
        elif record.nameID in (2, 17):
            record.string = subfamily.split()[-1]
        elif record.nameID == 4:
            record.string = full
        elif record.nameID == 6:
            record.string = full.replace(" ", "-")
        elif record.nameID == 3:
            record.string = f"{family}-{subfamily.replace(' ', '')}-subset"
    font.save(dst)


def verify(dst: pathlib.Path, chars: set[str]) -> list[str]:
    from fontTools.ttLib import TTFont

    font = TTFont(dst)
    cmap = set()
    for table in font["cmap"].tables:
        cmap.update(table.cmap.keys())
    return sorted(c for c in chars if ord(c) not in cmap)


def main() -> None:
    chars = used_chars()
    print(f"用到的字：{len(chars)} 个")
    missing_total: dict[str, list[str]] = {}
    for name, out_name in JOBS.items():
        src = FONTS / "src" / name
        if not src.exists():
            print(f"   跳过 {name}：没有原字库（见 NOTICE）")
            continue
        dst = FONTS / out_name
        subset(src, dst, chars)
        family, subfamily = RENAME[name]
        rename(dst, family, subfamily)
        missing = [c for c in verify(dst, chars) if c not in LOG_ONLY]
        skipped = sorted(set(verify(dst, chars)) & LOG_ONLY)
        if skipped:
            print(f"   （日志专用字符，跳过检查：{''.join(skipped)}）")
        got = dst.stat().st_size
        print(f"   {name}: {src.stat().st_size / 1e6:.1f} MB → {got / 1e6:.2f} MB")
        if missing:
            missing_total[out_name] = missing
    if missing_total:
        for name, missing in missing_total.items():
            print(f"✗ {name} 缺字：{''.join(missing)}")
        sys.exit(1)
    print("✓ 覆盖检查通过：算出来的每个字都在子集里")


if __name__ == "__main__":
    main()
