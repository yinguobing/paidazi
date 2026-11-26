#!/usr/bin/env python3
"""用阿里云 **qwen-audio-3.1-tts-flash** 烘所有声音（念牌音 + 台词）。

为什么换成这个模型（2026-11-24 用户听完 A/B 定的）：

- `qwen3-tts-flash` 对 1~2 个字**每次重新采样**：同一句「碰」两次请求，字节都不一样，
  「一万」到「九万」时长 0.56~1.36 秒，音色会漂。`seed` 也压不住。
- `qwen-audio-3.1-tts-flash` 同输入即同输出（实测同句两次字节完全一致），
  时长范围收窄到 0.72~0.96，而且支持 `language_hints`（太原话）和 `instruction`。

音色（2026-11-26 按基频重排，相邻至少 43 Hz，见 docs/TALK.md）：

    老炮    xunanchuan_v3.1   + zh-shan（太原话）  84 Hz
    陈老师  longsanshu_v3.1                      107 Hz
    你·男   longshu_v3.1                         160 Hz
    苏苏    yeqinghe_v3.1                        300 Hz
    你·女   longanli_v3.1                        203 Hz（只烘念牌音，见 EXTRA）

做法：**每条念 3 遍，取中位**。理由跟当年 `gen-voice.py` 一样 —— 短词的基频和
时长会抖，取三遍里"最像另外两遍"的那条，比只取一遍稳。

用法：

    DASHSCOPE_API_KEY=... python3 tools/bake-qwen31.py [--takes 3] [--workers 6]

产物：
    /tmp/mj3d-qwen31-callouts/<dir>/<t00..t33,pong,kong,hu,zimo,ting>.wav
    /tmp/mj3d-qwen31-talk/<seat>-<key>-<i>.wav

之后分别用 `tools/bake-callouts.sh`（若有）和 `tools/bake-talk.sh --skip-bake` 转 ogg。
"""
from __future__ import annotations

import argparse
import concurrent.futures as cf
import json
import os
import pathlib
import subprocess
import sys
import urllib.request
import wave

import numpy as np

API = "https://dashscope.aliyuncs.com/api/v1/services/audio/tts/SpeechSynthesizer"
MODEL = "qwen-audio-3.1-tts-flash"

# 座位 → (目录名, voice, language_hints)
SEATS = {
    0: ("longshu", "longshu_v3.1", None),
    1: ("xunanchuan", "xunanchuan_v3.1", ["zh-shan"]),
    2: ("yeqinghe", "yeqinghe_v3.1", None),
    3: ("longsanshu", "longsanshu_v3.1", None),
}

# 玩家的备选嗓子：只烘念牌音，不参与聊天（设置里"玩家音色 男/女"用）
EXTRA = {
    "longanli": ("longanli_v3.1", None),
}
VERBS = {"pong": "碰", "kong": "杠", "hu": "胡了", "zimo": "自摸", "ting": "报听"}

# 念牌音专用指令：报牌是一个字两个字，模型会按"吆喝"处理，音调往上扬。
# 实测（2026-11-26，longsanshu 同一句「一万」）：不加指令 160 Hz，
# 加"平稳地说，音调不要抬高" 111 Hz —— 正好落进 91（老炮）/130（玩家）中间。
# 用户 2026-11-26："A 的念牌声调上扬" —— 这不是漂移，是语气，指令能压住。
CALLOUT_INSTRUCTION = {
    # 陈老师：报牌会往上扬（160 Hz → 107 Hz）
    "longsanshu": "平稳地说，音调不要抬高",
    # 苏苏：念牌拖着唱（「一万」0.91 秒，别人 0.4~0.6）→ 0.43 秒，音高不变
    "yeqinghe": "干净利落地报牌，像牌桌上喊一声",
}


def synth(key: str, text: str, voice: str, hints, instruction: str | None = None) -> bytes:
    """合成一条。阿里云这一档的**并发配额是 1**：多线程会 429，必须串行 + 退避。"""
    import time

    delay = 2.0
    for attempt in range(6):
        try:
            return _synth_once(key, text, voice, hints, instruction)
        except urllib.error.HTTPError as e:
            if e.code != 429:
                raise
            time.sleep(delay)
            delay *= 2
    return _synth_once(key, text, voice, hints, instruction)


def _synth_once(key: str, text: str, voice: str, hints, instruction: str | None = None) -> bytes:
    inp = {"text": text, "voice": voice, "format": "wav", "sample_rate": 24000}
    if instruction:
        inp["instruction"] = instruction
    if hints:
        inp["language_hints"] = hints
    body = json.dumps({"model": MODEL, "input": inp}).encode()
    req = urllib.request.Request(
        API,
        data=body,
        headers={"Authorization": f"Bearer {key}", "Content-Type": "application/json"},
    )
    d = json.loads(urllib.request.urlopen(req, timeout=90).read())
    return urllib.request.urlopen(d["output"]["audio"]["url"], timeout=90).read()


def analyse(path: pathlib.Path) -> tuple[float, float]:
    """(时长秒, 基频 Hz)。基频用自相关的中位数，够用来挑"像的那条"。"""
    with wave.open(str(path)) as w:
        sr = w.getframerate()
        x = np.frombuffer(w.readframes(w.getnframes()), dtype=np.int16).astype(np.float32) / 32768
    win = int(0.04 * sr)
    hop = win // 2
    vals = []
    for i in range(0, len(x) - win, hop):
        f = x[i : i + win]
        if np.sqrt((f**2).mean()) < 0.02:
            continue
        f = f - f.mean()
        ac = np.correlate(f, f, "full")[win - 1 :]
        lo, hi = int(sr / 400), int(sr / 70)
        if hi >= len(ac):
            continue
        k = np.argmax(ac[lo:hi]) + lo
        if ac[k] > 0.3 * ac[0]:
            vals.append(sr / k)
    return len(x) / sr, (float(np.median(vals)) if vals else 0.0)


def trim(src: pathlib.Path, dst: pathlib.Path) -> None:
    """去首尾静音 → 补 35ms 引子 + 100ms 尾巴 → 6ms 淡入淡出。

    **必须分三步**：整条链里 `apad` 之后接 `areverse` 会把整段变成静音
    （实测 peak=0，2026-11-24 踩过一次，longshu 的念牌音整批被写成无声）。
    """
    t1 = dst.with_suffix(".t1.wav")
    t2 = dst.with_suffix(".t2.wav")
    for af, inp, out in [
        (
            "silenceremove=start_periods=1:start_threshold=-40dB,"
            "areverse,silenceremove=start_periods=1:start_threshold=-40dB,areverse",
            src,
            t1,
        ),
        ("adelay=35|35,apad=pad_dur=0.10", t1, t2),
        ("afade=t=in:d=0.006,areverse,afade=t=in:d=0.006,areverse", t2, dst),
    ]:
        subprocess.run(
            ["ffmpeg", "-y", "-v", "error", "-i", str(inp), "-af", af,
             "-ar", "24000", "-ac", "1", str(out)],
            check=True,
        )
    t1.unlink(missing_ok=True)
    t2.unlink(missing_ok=True)


def best_take(key: str, text: str, voice: str, hints, takes: int, tmp: pathlib.Path,
              instruction: str | None = None) -> pathlib.Path:
    raw = []
    for i in range(takes):
        p = tmp / f"take{i}.wav"
        p.write_bytes(synth(key, text, voice, hints, instruction))
        raw.append(p)
    stats = []
    for i, p in enumerate(raw):
        t = tmp / f"trim{i}.wav"
        trim(p, t)
        dur, f0 = analyse(t)
        stats.append((dur, f0, t))
    f0s = sorted(s[1] for s in stats if s[1] > 0)
    med_f0 = f0s[len(f0s) // 2] if f0s else 0.0
    # 挑法（2026-11-26 改）：先在"基频落在中位 ±8%"的候选里，取**最短**的那条。
    #
    # 以前只按"基频最接近中位"挑，于是苏苏那种把「一万」拖着唱的 take 会被选中
    # （实测 0.97 秒，别人 0.4~0.6）。念牌音是要卡节奏的：**短**比"音高像"重要，
    # 音高只要在同一条嗓子的分布里就够了。
    band = med_f0 * 0.08 if med_f0 > 0 else float("inf")
    close = [s for s in stats if abs(s[1] - med_f0) <= band] or stats
    close.sort(key=lambda s: s[0])
    return close[0][2]


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--takes", type=int, default=3)
    ap.add_argument("--workers", type=int, default=6)
    ap.add_argument("--lines", default="/tmp/talk-lines.json")
    ap.add_argument("--only", default="", help="只烘这几套念牌音（逗号分隔的目录名），不管台词")
    args = ap.parse_args()

    key = os.environ.get("DASHSCOPE_API_KEY")
    if not key:
        p = pathlib.Path.home() / ".config" / "majiang-3d" / "dashscope.key"
        key = p.read_text().strip() if p.exists() else ""
    if not key:
        print("要 DASHSCOPE_API_KEY", file=sys.stderr)
        return 1

    lines = json.loads(pathlib.Path(args.lines).read_text())
    tiles = lines["tiles"]
    callout_dir = pathlib.Path("/tmp/mj3d-qwen31-callouts")
    talk_dir = pathlib.Path("/tmp/mj3d-qwen31-talk")
    tmp_root = pathlib.Path("/tmp/mj3d-qwen31-tmp")
    for d in (callout_dir, talk_dir, tmp_root):
        d.mkdir(parents=True, exist_ok=True)

    only = {x.strip() for x in args.only.split(",") if x.strip()}

    def want(folder: str) -> bool:
        return not only or folder in only

    jobs = []  # (目标路径, 文本, 座位, 标签)
    for seat, (folder, voice, hints) in SEATS.items():
        if not want(folder):
            continue
        out = callout_dir / folder
        out.mkdir(parents=True, exist_ok=True)
        names = [f"t{i:02d}" for i in range(34)]
        for name, text in zip(names, tiles):
            jobs.append((out / f"{name}.wav", text, seat, f"{folder}/{name}"))
        for name, text in VERBS.items():
            jobs.append((out / f"{name}.wav", text, seat, f"{folder}/{name}"))

    for folder, (voice, hints) in EXTRA.items():
        if not want(folder):
            continue
        out = callout_dir / folder
        out.mkdir(parents=True, exist_ok=True)
        for name, text in zip([f"t{i:02d}" for i in range(34)], tiles):
            jobs.append((out / f"{name}.wav", text, -1, f"{folder}/{name}"))
        for name, text in VERBS.items():
            jobs.append((out / f"{name}.wav", text, -1, f"{folder}/{name}"))

    for s in [] if only else lines["seats"]:
        seat = s["seat"]
        for bucket in s["lines"]:
            for i, text in enumerate(bucket["texts"]):
                jobs.append(
                    (talk_dir / f"{seat}-{bucket['key']}-{i}.wav", text, seat,
                     f"talk {seat}-{bucket['key']}-{i}")
                )

    print(f"共 {len(jobs)} 条 × {args.takes} 遍", flush=True)

    def run(job):
        path, text, seat, _label = job
        if seat >= 0:
            voice, hints = SEATS[seat][1], SEATS[seat][2]
        else:
            voice, hints = EXTRA[path.parent.name]
        sub = tmp_root / f"{_label.replace('/', '_').replace(' ', '_')}"
        sub.mkdir(parents=True, exist_ok=True)
        # 只有念牌音吃指令；台词（句子）保持本人原本的语气
        is_callout = path.parent.parent == callout_dir
        instr = CALLOUT_INSTRUCTION.get(path.parent.name) if is_callout else None
        best = best_take(key, text, voice, hints, args.takes, sub, instr)
        path.write_bytes(best.read_bytes())
        print("  ✓", _label, text, flush=True)

    with cf.ThreadPoolExecutor(max_workers=args.workers) as pool:
        list(pool.map(run, jobs))
    print("完成")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
