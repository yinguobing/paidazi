#!/usr/bin/env python3
"""把录来的牌声做成游戏用的 take 库（ogg）+ 一张清单。

为什么要有这一步：网上的素材是"一大堆牌"的长录音，直接用没法当单张；
而且每条录音的响度差十几 dB。这个脚本做四件事：

1. **切**：从长录音里按给定的时间点切出单张（时间点是人工挑过的"孤立撞击"，
   左右 0.3 s 内没有别的牌声——筛法见 README 的 `sfx-audition/`）
2. **对齐响度**：不按峰值，按"起音后 60 ms 的 RMS"对齐。牌声是 10 ms 的瞬态，
   按峰值对齐会让它比人声低 19 dB，混起来直接听不见
3. **补体感**：真实录音里高频点击很脆但没有重量，叠一层 150 Hz 的合成低频体
   （加完重新归一，所以只改音色不改响度）
4. **出清单**：写 `assets/sfx/manifest.json`（给人和 NOTICE 看）和
   `crates/majiang-app/src/sfx_manifest.rs`（给 Rust 用，避免文件名两处写）

用法：

    # 先把原始录音下载到某个目录（文件名 = Freesound id）
    mkdir -p /tmp/sfx-src && cd /tmp/sfx-src
    curl -LO 'https://cdn.freesound.org/previews/505/505963_...-hq.mp3'  # 见 SOURCES 里的 url
    ...
    python3 tools/sfx-import.py --src /tmp/sfx-src

原始文件不进仓库（15 MB 的 mp3 没意义），但每一个都能按 `SOURCES` 里的 url 重新下载。
"""
from __future__ import annotations

import argparse
import json
import pathlib
import subprocess

import numpy as np

RATE = 44100
ROOT = pathlib.Path(__file__).resolve().parent.parent
SFX = ROOT / "assets" / "sfx"
MANIFEST_RS = ROOT / "crates" / "majiang-app" / "src" / "sfx_manifest.rs"

# --- 素材 -----------------------------------------------------------------
#
# 全部来自 Freesound，授权 CC0（页面明确写 "Creative Commons 0"，无署名义务）。
# 两批都出自同一个录音者（jedg），所以 8 个 take 是同一个房间、同一支麦的声音。
SOURCES = [
    {
        "id": "505963",
        "url": "https://freesound.org/s/505963/",
        "author": "jedg",
        "title": "small single plastic impacts",
        "times": [2.16, 3.34, 10.98, 14.67, 16.56],
    },
    {
        "id": "505964",
        "url": "https://freesound.org/s/505964/",
        "author": "jedg",
        "title": "small plastic object impacts",
        "times": [2.31, 7.60, 10.89],
    },
]
SHUFFLE_SOURCE = {
    "id": "220839",
    "url": "https://freesound.org/s/220839/",
    "author": "RobertWulfman",
    "title": "Shuffling Dominos",
}

# 切多长（相对撞击点的前后）
PRE, POST = 0.004, 0.19
# 各组的响度目标（起音后 60 ms 的 RMS）。念牌音本身约 -18 dB。
TILE_RMS = -26.0
DRAW_RMS = -30.0
PAIR_RMS = -24.0
SHUFFLE_RMS = -22.0
# 低频体：150 Hz + 1.7 倍泛音，24 ms 衰减。gain 是"补多少"，试听选的是 0.30（mid）。
BODY_GAIN, BODY_F0, BODY_DECAY = 0.30, 150.0, 0.024
# 乱序来源：固定种子，跑两遍结果一样
SEED = 5


def load(path: pathlib.Path) -> np.ndarray:
    out = subprocess.run(
        ["ffmpeg", "-v", "quiet", "-i", str(path), "-f", "f32le", "-ac", "1", "-ar", str(RATE), "-"],
        capture_output=True,
        check=True,
    ).stdout
    return np.frombuffer(out, dtype=np.float32).copy()


def save(x: np.ndarray, path: pathlib.Path) -> None:
    peak = float(np.max(np.abs(x))) or 1.0
    if peak > 0.89:  # 留 1 dB 余量，ogg 编码会再抖一点
        x = x * (0.89 / peak)
    pcm = np.clip(x * 32767, -32768, 32767).astype(np.int16)
    subprocess.run(
        ["ffmpeg", "-v", "quiet", "-y", "-f", "s16le", "-ar", str(RATE), "-ac", "1", "-i", "-",
         "-c:a", "libvorbis", "-q:a", "6", str(path)],
        input=pcm.tobytes(),
        check=True,
    )


def fade(x: np.ndarray, fade_in=0.001, fade_out=0.06) -> np.ndarray:
    x = x.copy()
    n = len(x)
    a = int(fade_in * RATE)
    b = int(min(fade_out * RATE, n // 3))
    if a:
        x[:a] *= np.linspace(0, 1, a, dtype=np.float32)
    if b:
        x[-b:] *= np.linspace(1, 0, b, dtype=np.float32)
    return x


def rms_db(x: np.ndarray) -> float:
    return 20 * np.log10(max(float(np.sqrt(np.mean(x**2))), 1e-9))


def norm_rms(x: np.ndarray, target_db: float, head: bool = True) -> np.ndarray:
    """按响度归一。

    牌声是 10 ms 的瞬态，得只看起音那 60 ms（`head=True`）；洗牌是 2 s 的一整段，
    按整段算（不然会按开头那 60 ms 归一，整段的响度就偏了）。
    """
    part = x[: int(0.06 * RATE)] if head else x
    return x * 10 ** ((target_db - rms_db(part)) / 20)


def lowpass(x: np.ndarray, cutoff: float) -> np.ndarray:
    a = float(np.exp(-2 * np.pi * cutoff / RATE))
    y = np.empty_like(x)
    acc = 0.0
    for i, v in enumerate(x):
        acc = a * acc + (1 - a) * v
        y[i] = acc
    return y


def respeed(x: np.ndarray, factor: float) -> np.ndarray:
    """改速度（同时也改音高），模拟"同一副牌里厚度略不同的那张"。"""
    n = int(len(x) / factor)
    return np.interp(np.arange(n) * factor, np.arange(len(x)), x).astype(np.float32)


def body(dur: float, gain: float, rng: np.random.Generator) -> np.ndarray:
    """牌落在台呢上那一下闷响：低频 + 一点泛音 + 起音那一撮噪声。"""
    n = int(dur * RATE)
    t = np.arange(n) / RATE
    thump = np.sin(2 * np.pi * BODY_F0 * t) * np.exp(-t / BODY_DECAY)
    ring = np.sin(2 * np.pi * BODY_F0 * 1.7 * t) * np.exp(-t / (BODY_DECAY * 0.5)) * 0.28
    click = rng.normal(0, 1, n) * np.exp(-t / 0.003) * 0.15
    return (thump + ring + click) * gain


def with_body(take: np.ndarray, rng: np.random.Generator) -> np.ndarray:
    b = body(0.10, BODY_GAIN, rng)
    out = np.zeros(max(len(take), len(b)), dtype=np.float32)
    out[: len(take)] += take
    out[: len(b)] += b[: len(out)]
    return out


def stack(takes: list[np.ndarray], rng: np.random.Generator, target_db: float) -> np.ndarray:
    """几张牌一起落下：不同 take、±3% 音高、18~28 ms 拍差、力度递减。"""
    step = 0.018 + rng.uniform(0, 0.010)
    width = max(len(t) for t in takes)
    out = np.zeros(width + int(step * (len(takes) - 1) * RATE) + int(0.06 * RATE), dtype=np.float32)
    for k, t in enumerate(takes):
        g = 1.0 - 0.10 * k / max(1, len(takes) - 1)
        v = respeed(t, 1.0 + rng.uniform(-0.03, 0.03)) * g
        off = int(k * step * RATE + rng.uniform(0, 0.003) * RATE)
        out[off : off + len(v)] += v
    return norm_rms(out, target_db)


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--src", required=True, help="原始录音目录（文件名 = Freesound id）")
    args = ap.parse_args()
    src = pathlib.Path(args.src)
    SFX.mkdir(parents=True, exist_ok=True)

    rng = np.random.default_rng(SEED)

    # --- 单张：切 → 淡入淡出 → 补体感 → 对齐响度 ---
    takes: list[np.ndarray] = []
    provenance = []
    for s in SOURCES:
        raw = load(src / f"{s['id']}.mp3")
        for at in s["times"]:
            i = int(at * RATE)
            seg = raw[max(0, i - int(PRE * RATE)) : i + int(POST * RATE)].copy()
            seg = fade(seg, 0.001, 0.06)
            takes.append(norm_rms(seg, TILE_RMS))  # 先把每条拉到同一响度，再补体感
            provenance.append({"file": None, "source": s["id"], "at": at})
    for k, t in enumerate(takes, 1):
        x = norm_rms(with_body(t, rng), TILE_RMS)  # 补完重新归一：只改音色不改响度
        name = f"tile_{k:02d}.ogg"
        save(x, SFX / name)
        provenance[k - 1]["file"] = f"sfx/{name}"

    # --- 摸牌：同一材质，低通 + 降速，更轻。三个不同 take，免得"摸牌"每次都一样 ---
    for k, base in enumerate([3, 0, 6], 1):
        draw = norm_rms(
            fade(respeed(lowpass(takes[base], 1600.0), 0.96 + 0.01 * k), 0.001, 0.05), DRAW_RMS
        )
        save(draw, SFX / f"draw_{k:02d}.ogg")

    # --- 碰 / 杠：不同 take 叠 ---
    pong = stack([takes[0], takes[4]], rng, PAIR_RMS)
    kong = stack([takes[0], takes[4], takes[5], takes[7]], rng, PAIR_RMS)
    save(pong, SFX / "pong.ogg")
    save(kong, SFX / "kong.ogg")

    # --- 洗牌：取最密的两秒 ---
    sh = load(src / f"{SHUFFLE_SOURCE['id']}.mp3")
    w = int(2.0 * RATE)
    energy = np.convolve(np.abs(sh), np.ones(w) / w, mode="valid")
    i = int(np.argmax(energy))
    save(norm_rms(fade(sh[i : i + w], 0.005, 0.3), SHUFFLE_RMS, head=False), SFX / "shuffle.ogg")

    # --- 清单 ---
    groups = {
        "tile": [p["file"] for p in provenance],
        "draw": [f"sfx/draw_{k:02d}.ogg" for k in (1, 2, 3)],
        "pong": ["sfx/pong.ogg"],
        "kong": ["sfx/kong.ogg"],
        "shuffle": ["sfx/shuffle.ogg"],
        # 合成的那几个由 tools/gen-sfx.mjs 出，这里只登记
        "win": ["sfx/win.ogg"],
        "ting": ["sfx/ting.ogg"],
        "deadwall": ["sfx/deadwall.ogg"],
    }
    levels = {
        "tile": TILE_RMS,
        "draw": DRAW_RMS,
        "pong": PAIR_RMS,
        "kong": PAIR_RMS,
        "shuffle": SHUFFLE_RMS,
        "win": "synthetic",
        "ting": "synthetic",
        "deadwall": "synthetic",
    }
    manifest = {
        "note": "由 tools/sfx-import.py 生成。响度按起音后 60 ms 的 RMS 对齐（念牌音约 -18 dB）。",
        "groups": groups,
        "target_rms_db": levels,
        "takes": provenance,
        "body": {"gain": BODY_GAIN, "f0": BODY_F0, "decay": BODY_DECAY},
        "license": "CC0（Freesound）",
    }
    (SFX / "manifest.json").write_text(json.dumps(manifest, ensure_ascii=False, indent=1) + "\n")

    lines = [
        "//! 音效清单 —— **由 `tools/sfx-import.py` 生成，别手改**。",
        "//!",
        "//! 每一组都可以有多个 take，播放时随机挑一个；响度已经在生成阶段对齐过",
        "//! （起音后 60 ms 的 RMS），所以这里只有文件名，没有音量。",
        "",
    ]
    for key, files in groups.items():
        const = key.upper() + "_TAKES"
        body_lines = ",\n    ".join(f'"{f}"' for f in files)
        lines.append(f"pub const {const}: &[&str] = &[\n    {body_lines},\n];\n")
    MANIFEST_RS.write_text("\n".join(lines))

    for key, files in groups.items():
        print(f"{key:9s} {len(files)} 个  {files[0]}" + (" ..." if len(files) > 1 else ""))
    print(f"→ {SFX}/manifest.json")
    print(f"→ {MANIFEST_RS}")


if __name__ == "__main__":
    main()
