#!/usr/bin/env python3
"""烘三个 AI 的念牌音（DeepSeek TTS），并**预慢**陈老师那份。

为什么不用 qwen3 了（2026-11-24 用户定）：AI 玩家只要三把嗓子，念牌音和台词
必须是**同一个人**。qwen3 那五套是给人类玩家选音色用的，不该混进 AI 这边。
座位 0（你）的 `vivian` 保留 —— 它不是"角色"，只是播报。

三个人的映射（跟 `majiang-talk/src/persona.rs` 一致）：

    老炮   tide     1.0
    苏苏   stella   1.0
    陈老师 tide     0.9   ← 烘的时候就放慢，播放按 1.0（比运行时变速干净）

输出：`assets/voice/{tide,stella,tide-low}/{t00..t33,pong,kong,hu,zimo,ting}.ogg`

用法：

    DEEPSEEK_API_KEY=... python3 tools/bake-callouts.py
    uv run --with pillow python tools/gen-audio-durations.py   # 时长表要重跑

去静音是必须的：DeepSeek 每条前后各带 ~0.15 s 空白，不去的话「碰」会从
0.45 s 变成 0.76 s，节奏整个被撑开。
"""
from __future__ import annotations

import json
import os
import pathlib
import struct
import subprocess
import sys
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "assets" / "voice"
API = "https://api.deepseek.com/v1/tools/tts"

# 念牌用的动词。跟 `majiang-app/src/audio.rs` 的 `VoiceClip` 一一对应。
VERBS = {"pong": "碰", "kong": "杠", "hu": "胡了", "zimo": "自摸", "ting": "报听"}

# 座位 → (输出目录, voice_id, 处理)。目录名就是真实的音色，别叫 dylan 了。
#
# 2026-11-24 用户听完 A/B 定的：
#   老炮   耦合提速 1.08（音高 +8%、语速 +8%，重采样，无算法痕迹）
#   陈老师 只放慢 0.95（音高不动 —— tide 本来就沉，再压就闷）
SEATS = [
    (1, "tide", "tide", ("speed", 1.08)),
    (2, "stella", "stella", None),
    (3, "tide-slow", "tide", ("tempo", 0.95)),
]


def wav_header(pcm: bytes, rate: int = 24000) -> bytes:
    return (
        b"RIFF"
        + struct.pack("<I", 36 + len(pcm))
        + b"WAVEfmt "
        + struct.pack("<IHHIIHH", 16, 1, 1, rate, rate * 2, 2, 16)
        + b"data"
        + struct.pack("<I", len(pcm))
        # 头后面必须接上 PCM 本体 —— 第一版漏了这一行，117 条全是空音频
        + pcm
    )


def tts(key: str, text: str, voice: str) -> bytes:
    body = json.dumps({"text": text, "voice_id": voice, "format": "pcm"}).encode()
    req = urllib.request.Request(
        API,
        data=body,
        headers={"Authorization": f"Bearer {key}", "Content-Type": "application/json"},
    )
    return urllib.request.urlopen(req, timeout=60).read()


def trim(src: pathlib.Path, dst: pathlib.Path) -> None:
    """去掉首尾静音（-40 dB 以下），统一成 24 kHz 单声道。"""
    subprocess.run(
        [
            "ffmpeg", "-y", "-v", "error", "-i", str(src),
            "-af",
            "silenceremove=start_periods=1:start_threshold=-40dB,"
            "areverse,silenceremove=start_periods=1:start_threshold=-40dB,areverse",
            "-ar", "24000", "-ac", "1", str(dst),
        ],
        check=True,
    )


def main() -> int:
    key = os.environ.get("DEEPSEEK_API_KEY")
    if not key:
        print("要 DEEPSEEK_API_KEY", file=sys.stderr)
        return 1
    lines = json.loads((pathlib.Path("/tmp/talk-lines.json")).read_text())
    tiles = lines["tiles"]
    keys = [f"t{i:02d}" for i in range(34)] + list(VERBS)
    texts = tiles + list(VERBS.values())

    tmp = pathlib.Path("/tmp/callout-bake")
    tmp.mkdir(exist_ok=True)

    for seat, folder, voice, effect in SEATS:
        out = OUT / folder
        out.mkdir(parents=True, exist_ok=True)
        print(f"座位 {seat} → {folder}（{voice}，{effect}）")
        for name, text in zip(keys, texts):
            raw = tmp / f"{name}.pcm"
            raw.write_bytes(wav_header(tts(key, text, voice)))
            trimmed = tmp / f"{name}.trim.wav"
            trim(raw, trimmed)
            final = out / f"{name}.ogg"
            if effect is None:
                subprocess.run(
                    ["sox", str(trimmed), str(final), "rate", "-v", "24000"], check=True
                )
            else:
                kind, amount = effect
                subprocess.run(
                    ["sox", str(trimmed), str(final), kind, str(amount), "rate", "-v", "24000"],
                    check=True,
                )
            dur = float(
                subprocess.run(
                    ["soxi", "-D", str(final)], capture_output=True, text=True, check=True
                ).stdout
            )
            print(f"  {name:5s} {text:4s} {dur:.2f}s")
    print("完成。别忘了重跑 tools/gen-audio-durations.py")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
