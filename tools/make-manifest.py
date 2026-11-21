#!/usr/bin/env python3
"""生成 `dist/releases/latest.json`：版本、日期、各平台产物的大小与 sha256。

单独的脚本（不再塞在 publish.sh 的 heredoc 里）：Windows/macOS 的包是别处打的，
要能"把已有产物重新列一遍清单"而不重编。
"""
from __future__ import annotations

import hashlib
import json
import pathlib
import re
import sys


def main() -> None:
    root = pathlib.Path(__file__).resolve().parent.parent
    rel = root / "dist" / "releases"
    ver = re.search(
        r'^version = "(.*)"', (root / "Cargo.toml").read_text(), re.M
    ).group(1)
    if len(sys.argv) > 1:
        ver = sys.argv[1]
    files = []
    for p in sorted(rel.iterdir()):
        if not p.is_file() or ver not in p.name:
            continue
        if p.suffix not in {".gz", ".zip", ".exe"}:
            continue
        plat = "win64" if p.name.endswith(".exe") else p.name.split(f"-{ver}-")[-1].split(".")[0]
        files.append({
            "platform": plat,
            "name": p.name,
            "size": p.stat().st_size,
            "sha256": hashlib.sha256(p.read_bytes()).hexdigest(),
        })
    manifest = {
        "version": ver,
        "released": __import__("datetime").date.today().isoformat(),
        "files": files,
        "notes": "CHANGELOG.md",
    }
    (rel / "latest.json").write_text(
        json.dumps(manifest, ensure_ascii=False, indent=2) + "\n"
    )
    print(f"latest.json：{len(files)} 个产物（版本 {ver}）")


if __name__ == "__main__":
    main()
