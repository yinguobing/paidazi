#!/usr/bin/env python3
"""扫一遍代码，把 `MJ3D_*` 环境变量列成表，写进 `docs/ENV-AUDIT.md` 的附录块。

为什么要有这个脚本：这份清单是**手写不动的**。2026-11-20 那份 `docs/ENV.md` 数到 155 个，
到 12-01 已经 215 个 —— 11 天里加了 60 个，靠人记必然漂。所以分析（哪几个该留、哪几个
是死变量）手写在文档里，全量表由这里生成，改代码之后重跑一次就行。

只写两个标记之间的内容，标记之外一律不动：

    <!-- BEGIN:env-table -->  …  <!-- END:env-table -->

用法：
    python3 tools/env-audit.py          # 重写附录块
    python3 tools/env-audit.py --check  # 不写文件，只检查表格是不是最新的（CI 用）
"""

from __future__ import annotations

import argparse
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
DOC = ROOT / "docs" / "ENV-AUDIT.md"
BEGIN = "<!-- BEGIN:env-table -->"
END = "<!-- END:env-table -->"
VAR = re.compile(r"MJ3D_[A-Z0-9_]+")

# 注释里出现、但**故意留着**的名字：它们是"历史说明"，不是能设的旋钮。
# 值是这句话出现的地方（给报错的人一个抓手）。新加一条之前先问：这是不是在
# 告诉后来的人"这个名字曾经存在、为什么没了"？不是的话请改注释，别往这里塞。
HISTORICAL = {
    "MJ3D_WIND_FRAME": "tuning.rs 里说明真名是 _OFF、值还取反",
    "MJ3D_BLOOM": "menu/room.rs 里说明那个变量早就不存在",
    "MJ3D_FACE_TINT": "scene/mod.rs 里说明那个补丁已删",
    "MJ3D_A_": "scene/mod.rs 里记着旧拼写 bug",
    "MJ3D_LAMP_Y": "灯位置是动态拼出来的（MJ3D_{name}），不是这个名字",
    "MJ3D_KEY_X": "灯位置是动态拼出来的（MJ3D_{name}），不是这个名字",
    "MJ3D_LANTORN": "light.rs 的反面测试：拼错的键不该改变任何东西",
}


def scan() -> dict[str, dict]:
    """{变量名: {reads, comments, defaults, test, family}}"""
    out: dict[str, dict] = {}
    for p in sorted((ROOT / "crates").rglob("*.rs")):
        rel = p.relative_to(ROOT).as_posix()
        lines = p.read_text(encoding="utf-8", errors="replace").splitlines()
        # 这个文件里 `#[cfg(test)]` 出现的位置：之后的读点算测试夹具
        test_at = [i for i, line in enumerate(lines, 1) if line.strip().startswith("#[cfg(test)]")]
        for i, line in enumerate(lines, 1):
            for m in VAR.finditer(line):
                name = m.group(0)
                rec = out.setdefault(
                    name, {"reads": [], "comments": [], "defaults": set(), "test": True, "family": False}
                )
                if line.lstrip().startswith("//"):
                    rec["comments"].append(f"{rel}:{i}")
                    continue
                # `format!("MJ3D_K_{name}")`：家族前缀，不是一个能设的变量
                if re.search(r'MJ3D_[A-Z0-9_]*_\{', line):
                    rec["family"] = True
                rec["reads"].append(f"{rel}:{i}")
                if not test_at or i < test_at[-1]:
                    rec["test"] = False
                d = re.search(r'"' + re.escape(name) + r'"\s*,\s*([^)]*)\)', line)
                if d:
                    once = d.group(1).strip()
                    rec["defaults"].add(once[:32])
                elif "env::var(" in line and "ok()" not in line:
                    # 手写 std::env::var：默认值在下一行，这里不猜
                    rec["defaults"].add("见代码")
    return out


def shorten(loc: str) -> str:
    """`crates/majiang-app/src/scene/light.rs:300` -> `scene/light.rs:300`"""
    body, _, ln = loc.rpartition(":")
    parts = body.split("/")
    keep = "/".join(parts[parts.index("src") + 1 :]) if "src" in parts else parts[-1]
    return f"{keep}:{ln}"


def drift(vars_: dict[str, dict]) -> list[str]:
    """注释里提到、代码里没人读、又不在白名单里的名字。

    这就是 `MJ3D_WIND_FRAME` 那种事故的来源：注释写着这个开关怎么用，代码读的却是
    另一个名字（而且值还取反）。机器能查的只有"名存不存在"，语义对不对还得人看，
    但光是存在性就够挡住大半。
    """
    bad = []
    for name, rec in sorted(vars_.items()):
        if rec["reads"] or rec["family"] or name in HISTORICAL:
            continue
        bad.append(f"{name}（只在注释里：{rec['comments'][0]}）")
    return bad


def render(vars_: dict[str, dict]) -> str:
    rows = []
    live = [n for n, r in vars_.items() if r["reads"] and not r["family"]]
    dead = [n for n, r in vars_.items() if not r["reads"]]
    for name in sorted(vars_.items()):
        n, rec = name
        if rec["family"]:
            sites = f"家族前缀，动态拼接：{shorten(rec['reads'][0])}"
            default, flag = "—", "家族"
        elif rec["reads"]:
            sites = ", ".join(shorten(x) for x in rec["reads"][:2])
            if len(rec["reads"]) > 2:
                sites += f" +{len(rec['reads']) - 2}"
            default = " / ".join(sorted(rec["defaults"])) or "—"
            flag = "测试夹具" if rec["test"] else ""
        else:
            sites = f"（只有注释）{shorten(rec['comments'][0])}"
            default = "—"
            flag = "⚠ 死变量"
        rows.append(f"| `{n}` | {default} | {sites} | {flag} |")

    head = [
        "| 变量 | 默认 | 读的地方（前两处） | 标记 |",
        "|---|---|---|---|",
        *rows,
        "",
        f"共 **{len(vars_)}** 个：代码里真的读的 {len(live)} 个，只在注释里出现的 "
        f"{len(dead)} 个，另有 “家族” 与 “测试夹具” 各若干（不是能设的旋钮）。"
        "“默认”一栏取自 `env_*(...)` 的第二参数；写 `见代码` 的是手写 `std::env::var`、默认值在下一行。",
    ]
    return "\n".join([BEGIN, *head, END])


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--check", action="store_true", help="只检查附录是不是最新的")
    args = ap.parse_args()

    block = render(scan())
    text = DOC.read_text(encoding="utf-8") if DOC.exists() else ""
    if BEGIN in text and END in text:
        a = text.index(BEGIN)
        b = text.index(END) + len(END)
        new = text[:a] + block + text[b:]
    else:
        new = (text.rstrip() + "\n\n" + block + "\n") if text else (block + "\n")

    bad = drift(scan())
    if args.check:
        rc = 0
        if new != text:
            print("docs/ENV-AUDIT.md 的附录块过期了：跑一次 `python3 tools/env-audit.py`", file=sys.stderr)
            rc = 1
        if bad:
            print("这些名字只在注释里活着，代码里没人读：", file=sys.stderr)
            for x in bad:
                print(f"  - {x}", file=sys.stderr)
            print(
                "要么改注释（真名是什么就写什么），要么在 tools/env-audit.py 的 HISTORICAL 里"
                "说明为什么留着。",
                file=sys.stderr,
            )
            rc = 1
        if rc == 0:
            print("docs/ENV-AUDIT.md 附录是最新的，注释里也没有悬空的名字")
        return rc

    DOC.parent.mkdir(parents=True, exist_ok=True)
    DOC.write_text(new, encoding="utf-8")
    print(f"写了 {DOC.relative_to(ROOT)}（{len(scan())} 个变量）")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
