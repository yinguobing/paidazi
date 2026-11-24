#!/usr/bin/env python3
"""扫一遍 assets 里的音频，把每段的时长写成 Rust 表。

为什么要这个：**声音也有时长**。念牌要 0.5 s，牌落桌要 0.2 s。真人打牌会等
"五万"念完再摸牌，而我们原来的节奏完全不管声音多长 —— 动画 0.4 s 就以为
"这一手结束了"，下一家抢在语音半截就动手。

Bevy 的 `AudioSource` 只有字节，不给时长，所以时长在**生成阶段**量好写进代码：
`crates/majiang-app/src/audio_durations.rs`。

用法（在仓库根目录）：

    python3 tools/gen-audio-durations.py

素材没变就不用重跑；换了音频再跑一次（README 里有记）。
"""
from __future__ import annotations

import json
import pathlib
import subprocess

ROOT = pathlib.Path(__file__).resolve().parent.parent
ASSETS = ROOT / "assets"
OUT = ROOT / "crates" / "majiang-app" / "src" / "audio_durations.rs"


def seconds(path: pathlib.Path) -> float:
    """用 ffprobe 量时长（不依赖 python 音频库）。"""
    out = subprocess.run(
        [
            "ffprobe",
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "json",
            str(path),
        ],
        capture_output=True,
        check=True,
        text=True,
    ).stdout
    return round(float(json.loads(out)["format"]["duration"]), 3)


def main() -> None:
    rows: list[tuple[str, float]] = []
    # **按 posix 字符串排序，不是按 Path 排序**：Path 是按「分段」比的，
    # `voice/tide/...` 会排在 `voice/tide-low/...` 前面；而 Rust 的二分查找按
    # 整个字符串比，`-`(45) < `/`(47)，`tide-low` 应该在前。两边顺序不一致时，
    # 查表会静默返回 None（测试 `音频文件和时长表一一对应` 才发现）。
    files = [p for p in ASSETS.rglob("*.ogg")]
    for path in sorted(files, key=lambda p: p.relative_to(ASSETS).as_posix()):
        rel = path.relative_to(ASSETS).as_posix()
        rows.append((rel, seconds(path)))

    lines = [
        # 时长是量出来的：0.318 会撞上 clippy 的"近似 1/π"检查。这是数据不是常量。
        "#![allow(clippy::approx_constant)]",
        "",
        "//! 每段音频多长（秒）—— **由 `tools/gen-audio-durations.py` 生成，别手改**。",
        "//!",
        "//! Bevy 的 `AudioSource` 只有字节、不给时长，所以时长在生成阶段量好写进来。",
        "//! 节奏要用它：念牌念了 0.5 s，下一家就不该在 0.2 s 的时候摸牌。",
        "",
        "/// 按路径排好序，方便二分。",
        f"pub const DURATIONS: &[(&str, f32)] = &[",
    ]
    for rel, sec in rows:
        lines.append(f'    ("{rel}", {sec}),')
    lines += [
        "];",
        "",
        "/// 某段音频多长（秒）。查不到返回 `None`（换了素材、表没重跑就会这样）。",
        "pub fn seconds(asset: &str) -> Option<f32> {",
        "    DURATIONS",
        "        .binary_search_by(|(name, _)| (*name).cmp(asset))",
        "        .ok()",
        "        .map(|i| DURATIONS[i].1)",
        "}",
        "",
        "#[cfg(test)]",
        "mod tests {",
        "    use super::*;",
        "",
        "    /// 表是排序的（二分的前提），而且每段都是正数。",
        "    #[test]",
        "    fn 表是排好序的() {",
        "        assert!(DURATIONS.windows(2).all(|w| w[0].0 < w[1].0), \"表没排序\");",
        "        assert!(DURATIONS.iter().all(|(_, s)| *s > 0.01), \"有零时长的音频\");",
        "    }",
        "",
        "    /// 最常用的几段必须查得到：牌落桌、摸牌、洗牌、念牌音。",
        "    #[test]",
        "    fn 常用音频查得到() {",
        '        for asset in ["sfx/tile_01.ogg", "sfx/shuffle.ogg", "voice/xunanchuan/t00.ogg"] {',
        "            assert!(seconds(asset).is_some(), \"查不到 {asset} 的时长\");",
        "        }",
        '        assert!(seconds("sfx/没有这个.ogg").is_none());',
        "    }",
        "",
        "    /// assets 里的每个音频都得在表里，表里的每一条也得真有文件。",
        "    ///",
        "    /// 换素材时最容易漏的一步是\"忘了重跑 `tools/gen-audio-durations.py`\"：",
        "    /// 表现上不会报错，只是节奏按旧时长走 —— 念牌还没念完下家就摸牌，或者反过来干等。",
        "    /// 这条测试把它变成\"跑测试就红\"。",
        "    #[test]",
        "    fn 音频文件和时长表一一对应() {",
        "        let root = std::path::Path::new(env!(\"CARGO_MANIFEST_DIR\")).join(\"../../assets\");",
        "        let mut on_disk: Vec<String> = Vec::new();",
        "        for sub in [\"sfx\", \"voice\"] {",
        "            collect_ogg(&root.join(sub), &root, &mut on_disk);",
        "        }",
        "        on_disk.sort();",
        "        assert!(",
        "            !on_disk.is_empty(),",
        "            \"assets 里一个音频都没找到：{}\",",
        "            root.display()",
        "        );",
        "",
        "        let missing: Vec<&str> = on_disk",
        "            .iter()",
        "            .map(String::as_str)",
        "            .filter(|a| seconds(a).is_none())",
        "            .collect();",
        "        assert!(",
        "            missing.is_empty(),",
        "            \"这些音频没有时长，重跑 `python3 tools/gen-audio-durations.py`：{missing:?}\"",
        "        );",
        "",
        "        let stale: Vec<&str> = DURATIONS",
        "            .iter()",
        "            .map(|(name, _)| *name)",
        "            .filter(|name| !root.join(name).exists())",
        "            .collect();",
        "        assert!(stale.is_empty(), \"表里这些条目已经没有对应文件：{stale:?}\");",
        "    }",
        "",
        "    /// 递归收集 `*.ogg`，路径用相对 assets 的 `sfx/...` 形式（跟表里的键一致）。",
        "    fn collect_ogg(dir: &std::path::Path, root: &std::path::Path, out: &mut Vec<String>) {",
        "        let Ok(entries) = std::fs::read_dir(dir) else {",
        "            return;",
        "        };",
        "        for entry in entries.flatten() {",
        "            let path = entry.path();",
        "            if path.is_dir() {",
        "                collect_ogg(&path, root, out);",
        "            } else if path.extension().is_some_and(|e| e == \"ogg\") {",
        "                let rel = path.strip_prefix(root).expect(\"在 assets 里\");",
        "                out.push(rel.to_string_lossy().replace('\\\\', \"/\"));",
        "            }",
        "        }",
        "    }",
        "}",
    ]
    OUT.write_text("\n".join(lines) + "\n")
    print(f"{len(rows)} 段音频 → {OUT}")


if __name__ == "__main__":
    main()
