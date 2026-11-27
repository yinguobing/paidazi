#!/usr/bin/env python3
"""宣传片的声音脊柱：先定声音，画面再贴上去。

    python3 tools/promo-spine.py      # A 片：38 秒一镜到底
    python3 tools/promo-spine.py b    # B 片：20 秒拼剪（一局牌的缩影）

为什么声音先做
--------------
这条片的主打是"听见三个人说话"，不是"看这张桌子"。台词是**预录的**（`assets/talk/`，
212 条，音色跟联网时同一个人），时长确定、不用赌网络延迟 —— 所以先把声音按秒排好，
录画面时才知道每一段要几秒、要什么动作。

产出的 `spine.md` 就是拍摄单：每条 take 要求多长时间、必须包含哪个动作。
`spine.srt` 是字幕（名字 / 身份 + 台词两行），`spine-wave.png` 用来肉眼核对落点。

改台词就改下面的 BEATS，重跑这一个脚本；不用重录画面，除非时长变了。
"""

import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "footage" / "promo"  # build() 里按片号改
SR = 48000

# 三个人：座位号 1/2/3 → assets/talk/<seat>-<bucket>-<i>.ogg
WHO = {1: ("老炮", "45 · 开出租的"), 2: ("苏苏", "28 · 会计"), 3: ("陈老师", "52 · 语文老师")}

# (秒, 来源, 增益, 台词字幕 / 音效说明)
# 来源写 "talk:1-open-0" 或 "sfx:shuffle"；秒 = 起点，重叠由下面的 overlap 检查兜住。

# —— B 片（20 秒，拼剪版）：一局牌的缩影，不绕桌
# 台词从 12 句压到 6 句：20 秒里塞不下更多，塞进去就是抢。
BEATS_B = [
    # 1 发牌：一句招呼押在洗牌声上，前三秒先让人听见人
    (0.00, "sfx:shuffle", 0.75, None),
    (1.40, "talk:1-open-0", 0.95, "三缺一，来啦"),
    (3.30, "sfx:wall_rise", 0.55, None),
    # 2 摸牌（微距，不出台词——留一秒让画面自己说话）
    (3.80, "sfx:draw_01", 0.55, None),
    # 3 打出去：牌先落桌，别人才有得说
    (4.60, "sfx:tile_03", 0.75, None),
    (4.90, "talk:2-danger-0", 0.95, "这张不保险吧"),
    (6.60, "talk:3-danger-0", 0.95, "生张"),
    # 4 杠：这一拍的台词必须是"杠"的话，不能是点评
    (7.60, "sfx:kong", 0.7, None),
    (8.00, "talk:1-kong-0", 0.9, "接着杠"),
    # 5 长镜头：唯一一段连续飞行，只垫一句预告
    (12.00, "talk:1-kong-2", 0.9, "杠上开花咯"),
    # 6 胡 + 落版
    (14.60, "sfx:win", 0.7, None),
    (15.80, "talk:1-lose-1", 0.95, "你手气好"),
    (17.00, "talk:2-lose-0", 0.9, "算错了"),
]

BEATS_A = [
    # 冷开场：一句招呼盖在洗牌声上 —— 前三秒先让人听见"有人"，再让他看见桌子
    (0.00, "sfx:shuffle", 0.7, None),
    (1.50, "talk:1-open-0", 0.95, "三缺一，来啦"),
    (3.40, "sfx:wall_rise", 0.6, None),
    (4.30, "sfx:tile_01", 0.5, None),
    (4.80, "sfx:tile_02", 0.5, None),
    (5.30, "sfx:draw_01", 0.5, None),
    # —— 同一张牌，三个人三句话：这一段的全部意义就是"三种脾气"
    (6.10, "sfx:tile_03", 0.75, None),
    (7.00, "talk:1-danger-0", 0.95, "生张也敢打"),
    (8.60, "talk:2-danger-0", 0.95, "这张不保险吧"),
    (10.40, "talk:3-danger-0", 0.95, "生张"),
    (12.10, "talk:1-danger-1", 0.9, "胆儿不小啊"),
    # —— 报听
    (14.40, "sfx:draw_02", 0.5, None),
    (15.20, "talk:1-declare-0", 0.95, "听了啊"),
    (16.20, "sfx:ting", 0.45, None),
    (17.10, "sfx:tile_04", 0.45, None),
    (17.80, "sfx:tile_05", 0.45, None),
    (18.50, "sfx:draw_03", 0.45, None),
    (19.30, "talk:2-danger-1", 0.9, "我可不敢打"),
    (21.10, "talk:3-listen-1", 0.9, "稳着打"),
    (22.60, "sfx:tile_06", 0.45, None),
    # —— 胡了
    (23.80, "sfx:draw_01", 0.5, None),
    (24.50, "sfx:win", 0.7, None),
    (25.70, "talk:1-lose-1", 0.95, "你手气好"),
    (26.90, "talk:2-lose-0", 0.9, "算错了"),
    (28.15, "talk:3-lose-0", 0.9, "嗯"),
    (29.60, "sfx:tile_07", 0.5, None),
    (30.30, "sfx:tile_08", 0.5, None),
    # 输家的嘴硬，收在这句上（"这可咋整"是整片最像山西人的一句）
    (31.00, "talk:1-tic-0", 0.9, "这可咋整"),
    # —— 落版（无台词，环境声托着）
    (34.00, "sfx:shuffle", 0.35, None),
]

# 两条片：`a` 是一镜到底（38 秒，路线见 tools/cam/fly.json），`b` 是拼剪（20 秒）
FILMS = {
    "a": (38.0, BEATS_A),
    "b": (20.0, BEATS_B),
}

# 底噪：环境声循环铺满全片，压得很低
BED = ("sfx:ambience/insects", 0.30, 1.5, 2.5)   # 文件, 增益, 淡入秒, 淡出秒


def path_of(src: str) -> Path:
    kind, name = src.split(":", 1)
    p = ROOT / "assets" / ("talk" if kind == "talk" else "sfx") / f"{name}.ogg"
    if not p.exists():
        sys.exit(f"缺素材：{p}")
    return p


def dur_of(p: Path) -> float:
    out = subprocess.run(
        ["ffprobe", "-v", "error", "-show_entries", "format=duration",
         "-of", "default=nw=1:nk=1", str(p)],
        capture_output=True, text=True, check=True).stdout.strip()
    return float(out)


def measure_lufs(p: Path) -> float:
    """整段积分响度（LUFS）。ebur128 的汇总行形如 `    I:         -24.3 LUFS`。"""
    out = subprocess.run(
        ["ffmpeg", "-hide_banner", "-nostats", "-i", str(p),
         "-af", "ebur128", "-f", "null", "-"],
        capture_output=True, text=True, check=True).stderr
    vals = [ln.split("I:")[1].split("LUFS")[0].strip()
            for ln in out.splitlines() if "I:" in ln and "LUFS" in ln]
    if not vals:
        sys.exit("量不出响度（ebur128 没有汇总行）")
    return float(vals[-1])


def build(film: str = "a"):
    global TOTAL, BEATS, OUT
    TOTAL, BEATS = FILMS[film]
    OUT = ROOT / "footage" / ("promo" if film == "a" else f"promo-{film}")
    OUT.mkdir(parents=True, exist_ok=True)
    rows = []
    for start, src, gain, line in BEATS:
        p = path_of(src)
        d = dur_of(p)
        rows.append({"t": start, "src": src, "file": p, "dur": d, "gain": gain, "line": line})
    rows.sort(key=lambda r: r["t"])

    # 叠在一起的两条会互相盖，直接报错（宁可当场停，也不要剪完才发现听不清）
    talk = [r for r in rows if r["line"]]
    for a, b in zip(talk, talk[1:]):
        if a["t"] + a["dur"] > b["t"] + 0.02:
            sys.exit(f"两句撞在一起：{a['src']} 说到 {a['t'] + a['dur']:.2f}s，"
                     f"{b['src']} 从 {b['t']:.2f}s 就开口")
    assert rows[-1]["t"] + rows[-1]["dur"] <= TOTAL + 0.01, "最后一条超出片长"

    # —— 一条 ffmpeg：底噪循环 + 每个落点 adelay + amix（normalize=0，不让它自动压）
    inputs = ["-f", "lavfi", "-i", f"anullsrc=r={SR}:cl=stereo"]
    chains = []
    bed_file, bed_gain, bed_in, bed_out = BED
    inputs += ["-stream_loop", "-1", "-i", str(path_of(bed_file))]
    bed_idx = 1
    chains.append(
        f"[{bed_idx}:a]aformat=sample_fmts=fltp:sample_rates={SR}:channel_layouts=stereo,"
        f"atrim=0:{TOTAL},volume={bed_gain},"
        f"afade=t=in:d={bed_in},afade=t=out:st={TOTAL - bed_out}:d={bed_out}[bed]")

    labels = ["[0:a]", "[bed]"]
    for i, r in enumerate(rows):
        idx = i + 2
        inputs += ["-i", str(r["file"])]
        ms = int(round(r["t"] * 1000))
        chains.append(
            f"[{idx}:a]aformat=sample_fmts=fltp:sample_rates={SR}:channel_layouts=stereo,"
            f"volume={r['gain']},adelay={ms}:all=1[c{i}]")
        labels.append(f"[c{i}]")

    chains.append(
        "".join(labels) + f"amix=inputs={len(labels)}:normalize=0:duration=first[mix]")
    chains.append(f"[mix]afade=t=out:st={TOTAL - 1.2}:d=1.2[mout]")

    cmd = ["ffmpeg", "-y", "-hide_banner", "-v", "error", *inputs,
           "-filter_complex", ";".join(chains), "-map", "[mout]",
           "-t", str(TOTAL), "-c:a", "pcm_s16le", str(OUT / "_mix.wav")]
    subprocess.run(cmd, check=True)

    # —— 响度对齐到 -14 LUFS（视频号的通行值）。
    # 两遍：先量，再一次性加固定增益 —— 不用 loudnorm 的自动增益，那条会把
    # 34~41 秒那段几乎只有底噪的地方整段抬起来，"安静"就没了。
    lufs = measure_lufs(OUT / "_mix.wav")
    gain = round(-14.0 - lufs, 2)
    subprocess.run(
        ["ffmpeg", "-y", "-hide_banner", "-v", "error", "-i", str(OUT / "_mix.wav"),
         "-af", f"volume={gain}dB,alimiter=limit=0.89:level=disabled",
         "-c:a", "pcm_s16le", str(OUT / "spine.wav")], check=True)
    (OUT / "_mix.wav").unlink()

    # —— 字幕
    # 出 ASS 而不是 SRT：SRT 没有 PlayRes，libass 会按 384 高换算，1080×1920 上
    # 字号直接放大 5 倍、整句出画（2026-11-27 实测）。ASS 自己写头，字号就是像素。
    def ass_ts(x):
        h = int(x // 3600)
        m = int(x % 3600 // 60)
        s = x % 60
        return f"{h}:{m:02d}:{s:05.2f}"

    def esc(t):
        return t.replace("\\", "＼").replace("{", "（").replace("}", "）")

    head = """[Script Info]
ScriptType: v4.00+
PlayResX: 1080
PlayResY: 1920
WrapStyle: 2
ScaledBorderAndShadow: yes

[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
Style: Who,Noto Sans CJK SC,34,&H00B9D8C4,&H00B9D8C4,&H00121A16,&H80000000,0,0,0,0,100,100,2,0,1,2,0,2,80,80,300,1
Style: Say,Noto Sans CJK SC,62,&H00F5F0E6,&H00F5F0E6,&H00121A16,&H80000000,-1,0,0,0,100,100,1,0,1,3,0,2,80,80,228,1

[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
"""
    events = []
    spoken = [r for r in rows if r["line"]]
    for n, r in enumerate(spoken):
        seat = int(r["src"].split(":")[1].split("-")[0])
        name, tag = WHO[seat]
        start = max(r["t"] - 0.1, 0.0)
        end = min(r["t"] + r["dur"] + 0.6, TOTAL - 0.3)
        # 下一条字幕压上来之前必须收掉，否则两条同时在屏上
        if n + 1 < len(spoken):
            end = min(end, spoken[n + 1]["t"] - 0.15)
        a, b = ass_ts(start), ass_ts(end)
        events.append(f"Dialogue: 0,{a},{b},Who,,0,0,0,,{{\\fad(140,140)}}{esc(name)} · {esc(tag)}")
        events.append(f"Dialogue: 1,{a},{b},Say,,0,0,0,,{{\\fad(140,140)}}「{esc(r['line'])}」")
    (OUT / "spine.ass").write_text(head + "\n".join(events) + "\n", encoding="utf-8")

    # 顺带留一份干净的 SRT（有些平台要挂字幕轨，不需要样式）
    def ts(x):
        h, m, s = int(x // 3600), int(x % 3600 // 60), x % 60
        return f"{h:02d}:{m:02d}:{s:06.3f}".replace(".", ",")

    cues = []
    for n, r in enumerate(spoken, 1):
        end = min(r["t"] + r["dur"] + 0.6, TOTAL - 0.3)
        if n < len(spoken):
            end = min(end, spoken[n]["t"] - 0.15)
        cues.append(f"{n}\n{ts(r['t'] - 0.1)} --> {ts(end)}\n「{r['line']}」\n")
    (OUT / "spine.srt").write_text("\n".join(cues), encoding="utf-8")

    # —— 拍摄单
    md = ["# 声音脊柱（拍摄单）", "",
          f"片长 {TOTAL:.0f} 秒。改台词就改 `tools/promo-spine.py` 里的 BEATS 再跑一次；"
          "画面按这张表贴。", "",
          "| 起 | 止 | 时长 | 内容 |", "|---|---|---|---|"]
    for r in rows:
        if r["line"]:
            seat = int(r["src"].split(":")[1].split("-")[0])
            what = f"**{WHO[seat][0]}**：「{r['line']}」"
        else:
            what = f"音效 `{r['src'].split(':', 1)[1]}`"
        md.append(f"| {r['t']:.2f} | {r['t'] + r['dur']:.2f} | "
                  f"{r['dur']:.2f} | {what} |")
    (OUT / "spine.md").write_text("\n".join(md) + "\n", encoding="utf-8")

    (OUT / "spine.json").write_text(
        json.dumps({"total": TOTAL, "beats": [
            {"t": r["t"], "dur": round(r["dur"], 3), "src": r["src"], "line": r["line"]}
            for r in rows]}, ensure_ascii=False, indent=1), encoding="utf-8")

    # —— 波形图：肉眼核对每个落点
    subprocess.run(
        ["ffmpeg", "-y", "-hide_banner", "-v", "error", "-i", str(OUT / "spine.wav"),
         "-filter_complex",
         "showwavespic=s=1800x360:colors=0x8ad4a8:split_channels=0",
         "-frames:v", "1", str(OUT / "spine-wave.png")], check=True)

    talk = len([r for r in rows if r["line"]])
    print(f"spine.wav {TOTAL:.0f}s · {len(rows)} 个落点（{talk} 句台词）")
    print(f"  {OUT / 'spine.md'}")
    print(f"  {OUT / 'spine.srt'}")
    print(f"  {OUT / 'spine-wave.png'}")


if __name__ == "__main__":
    # 用法：python3 tools/promo-spine.py [a|b]
    build(sys.argv[1] if len(sys.argv) > 1 else "a")
