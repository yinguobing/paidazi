#!/usr/bin/env python3
"""把环境声素材做成能无缝循环的一层，并写出 Rust 用的清单。

为什么需要这一步：ElevenLabs 那批素材每条只有 10.06 s，而且电平差了 30 dB
（平均 -50.9 到 -20.8 dB，见 `sfx-audition/nature-elevenlabs/README.md`）。
直接 `PlaybackSettings::LOOP` 循环，接缝处的波形跳变会是一声"咔"，10 s 的周期也听得出来。

这里做四件事：

1. **削掉低频垃圾**：40 Hz 以下的内容在 3 cm 的桌面音箱上根本发不出来，
   只会占动态余量。
2. **交叉淡化接成循环**：把尾巴 2.5 s 用等功率淡入叠回开头，循环点处波形
   连续（`y[L-1]=x[N-F-1]` 后面紧跟 `y[0]≈x[N-F]`，本来就是相邻采样）。
3. **统一响度**：按 EBU R128 积分响度（不是 RMS、更不是峰值）把每层归一化到
   同一个值，层与层之间的相对音量才有意义。
4. **出清单**：写 `crates/majiang-app/src/ambience_manifest.rs`，
   循环时长/响度/相对增益都在里面，避免代码和素材各说各的。

用法：

    python3 tools/ambience-build.py                 # 生成 assets/sfx/ambience/*.ogg
    python3 tools/ambience-build.py --preview 120    # 额外渲一段混音试听（临时文件）

素材本身不进仓库（mp3 在 `sfx-audition/`），但都在 README 里记了来源与授权。
"""
from __future__ import annotations

import argparse
import pathlib
import subprocess
import sys
import tempfile

import numpy as np

RATE = 44100
ROOT = pathlib.Path(__file__).resolve().parent.parent
SRC = ROOT / "sfx-audition" / "nature-elevenlabs"
OUT = ROOT / "assets" / "sfx" / "ambience"
MANIFEST_RS = ROOT / "crates" / "majiang-app" / "src" / "ambience_manifest.rs"

#: 交叉淡化长度的候选（秒）。具体用哪个是每层各自挑出来的：
#: 淡化区里叠了两份素材，虫鸣这种"有事件"的内容叠起来会变密（+5 dB 那样），
#: 溪流这种连续噪声则几乎没影响。挑一个让淡化区的电平跟主体最接近的长度。
FADE_CHOICES = (1.0, 1.25, 1.5, 1.75, 2.0, 2.25, 2.5, 2.75, 3.0, 3.25, 3.5)
#: 总音量。**必须跟 Rust 里 `Mix::ambience` 的默认值一致**，不然这里量出来的
#: 混音响度跟游戏里听到的不是一回事。
MASTER = 0.62
#: 每层归一化到的积分响度。三层都到这个值，剩下的差异全靠 `gain_db` 摆。
TARGET_LUFS = -26.0
#: 编码质量（libvorbis q5 约 128 kbps，跟原始 mp3 同档，听不出二次损失）
VORBIS_Q = "5"

# 三层。`gain_db` 是相对第一层的量：虫鸣最抓耳放 0，风叶当底 -5，溪流只留一丝 -11。
LAYERS = [
    {
        "id": "insects",
        "file": "04_夏日虫鸣.mp3",
        "out": "insects.ogg",
        "gain_db": 0.0,
    },
    {
        "id": "leaves",
        "file": "02_轻风树叶.mp3",
        "out": "leaves.ogg",
        "gain_db": -5.0,
    },
    {
        "id": "stream",
        "file": "06_山间溪流.mp3",
        "out": "stream.ogg",
        "gain_db": -11.0,
    },
]


def decode(path: pathlib.Path) -> np.ndarray:
    """解成 44.1 kHz 立体声 float32，顺手削掉 40 Hz 以下。"""
    raw = subprocess.run(
        [
            "ffmpeg", "-v", "error", "-i", str(path),
            "-af", "highpass=f=40",
            "-f", "f32le", "-ac", "2", "-ar", str(RATE), "-",
        ],
        capture_output=True, check=True,
    ).stdout
    return np.frombuffer(raw, dtype="<f4").reshape(-1, 2).copy()


def loopify(x: np.ndarray, fade_secs: float) -> np.ndarray:
    """把一段音频接成无缝循环。

    做法：取 `x[F:]` 当主体，再把尾巴 `x[N-F:]` 用等功率淡出叠回开头。
    结果是长度 `N-F` 的循环，而且循环点两侧本来就是原信号里相邻的两个采样。
    """
    n = x.shape[0]
    f = int(fade_secs * RATE)
    if f * 2 >= n:
        raise ValueError(f"素材太短（{n / RATE:.2f}s），放不下 {fade_secs}s 的交叉淡化")
    u = np.linspace(0.0, np.pi / 2, f, endpoint=True)[:, None]
    head_fade_in, tail_fade_out = np.sin(u), np.cos(u)
    y = np.empty((n - f, 2), dtype=np.float32)
    # 开头 F 个采样：素材开头淡入 + 素材尾巴淡出
    y[:f] = x[:f] * head_fade_in + x[n - f:] * tail_fade_out
    # 剩下的原样搬
    y[f:] = x[f:n - f]
    return y


def measure_lufs(path: pathlib.Path) -> tuple[float, float]:
    """EBU R128 积分响度与真峰值（dBFS）。"""
    out = subprocess.run(
        ["ffmpeg", "-v", "info", "-i", str(path), "-af", "ebur128=peak=true", "-f", "null", "-"],
        capture_output=True, text=True, check=True,
    ).stderr
    integrated = peak = None
    for line in out.splitlines():
        line = line.strip()
        if line.startswith("I:"):
            integrated = float(line.split()[1])
        elif line.startswith("Peak:"):
            peak = float(line.split()[1])
    if integrated is None or peak is None:
        raise RuntimeError(f"量不出响度：{path}")
    return integrated, peak


def write_wav(x: np.ndarray, path: pathlib.Path) -> None:
    raw = np.clip(x, -1.0, 1.0).astype("<f4").tobytes()
    subprocess.run(
        [
            "ffmpeg", "-v", "error", "-y",
            "-f", "f32le", "-ar", str(RATE), "-ac", "2", "-i", "-",
            "-c:a", "pcm_s16le", str(path),
        ],
        input=raw, capture_output=True, check=True,
    )


def seam_report(x: np.ndarray, fade_secs: float) -> dict[str, float]:
    """循环点到底接得干不干净 —— 两个数都该跟曲子内部没区别。

    - `xfade_db`：交叉淡化那一段的 RMS 减主体 RMS（dB）。等功率淡化会把两份素材叠在一起，
      有"事件"的内容（虫鸣、鸟叫）叠起来会变密 —— 这个数越大，循环点越听得出来。
    - `seam_click`：环绕点处最后一个采样到第一个采样的跳变 ÷ 内部相邻采样差的 99.99 分位。
      >2 就是一声"咔"；接得好的话在 0.3 以下。
    """
    mono = x.mean(axis=1)
    fade = int(fade_secs * RATE)
    xfade_rms = np.sqrt(np.mean(mono[:fade] ** 2))
    body_rms = np.sqrt(np.mean(mono[fade:] ** 2))
    seam_step = float(abs(mono[0] - mono[-1]))
    p999 = float(np.percentile(np.abs(np.diff(mono)), 99.99))
    return {
        "xfade_db": float(20 * np.log10((xfade_rms + 1e-12) / (body_rms + 1e-12))),
        "seam_click": seam_step / (p999 + 1e-12),
    }


def pick_fade(x: np.ndarray) -> tuple[float, np.ndarray, dict[str, float]]:
    """挑交叉淡化长度：淡化区电平最接近主体；差 0.05 dB 以内算打平，打平时取长的。

    从长往短试，`<` 比较留着先试到的那个，所以打平时结果是较长的淡化 ——
    淡化越长，素材被"剪掉"的那部分越多，但接缝越听不出来。
    """
    best: tuple[float, np.ndarray, dict[str, float], float] | None = None
    for fade in reversed(FADE_CHOICES):
        y = loopify(x, fade)
        report = seam_report(y, fade)
        score = abs(report["xfade_db"])
        if best is None or score < best[3] - 0.05:
            best = (fade, y, report, score)
    assert best is not None
    return best[0], best[1], best[2]


def encode_ogg(x: np.ndarray, out: pathlib.Path) -> None:
    with tempfile.NamedTemporaryFile(suffix=".wav", delete=False) as tmp:
        wav = pathlib.Path(tmp.name)
    try:
        write_wav(x, wav)
        out.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run(
            ["ffmpeg", "-v", "error", "-y", "-i", str(wav),
             "-c:a", "libvorbis", "-q:a", VORBIS_Q, str(out)],
            capture_output=True, check=True,
        )
    finally:
        wav.unlink(missing_ok=True)


def decode_ogg(path: pathlib.Path) -> np.ndarray:
    """按运行时的方式解码回来：vorbis 有编码延迟，解码出来的长度会比输入短一点。

    所有报出来的数（循环时长、响度、接缝）都量这个，不量编码前的那份 ——
    真正在箱子里转的是它。
    """
    raw = subprocess.run(
        ["ffmpeg", "-v", "error", "-i", str(path),
         "-f", "f32le", "-ac", "2", "-ar", str(RATE), "-"],
        capture_output=True, check=True,
    ).stdout
    return np.frombuffer(raw, dtype="<f4").reshape(-1, 2).copy()


def measure_ogg_lufs(path: pathlib.Path) -> tuple[float, float]:
    with tempfile.NamedTemporaryFile(suffix=".wav", delete=False) as tmp:
        wav = pathlib.Path(tmp.name)
    try:
        write_wav(decode_ogg(path), wav)
        return measure_lufs(wav)
    finally:
        wav.unlink(missing_ok=True)


def build_layer(layer: dict) -> dict:
    src = SRC / layer["file"]
    if not src.exists():
        sys.exit(f"缺素材：{src}")
    fade, x, _ = pick_fade(decode(src))
    out = OUT / layer["out"]

    # 两遍：先按编码前量到响度补一次，编码完再按真实文件复量一次。
    # vorbis 往返会差 0.1~0.2 LU，只补一遍的话最后落不到目标上。
    for _ in range(2):
        encode_ogg(x, out)
        loudness, peak = measure_ogg_lufs(out)
        if abs(loudness - TARGET_LUFS) < 0.1:
            break
        x = (x * 10 ** ((TARGET_LUFS - loudness) / 20.0)).astype(np.float32)
        peak = measure_ogg_lufs(out)[1]
    if peak > -1.0:
        sys.exit(f"{layer['id']} 归一化后真峰值 {peak:.2f} dBTP 太高，会削波")

    played = decode_ogg(out)
    return {
        **layer,
        "fade": fade,
        # 循环点在运行时是按**解码后**的长度绕回去的
        "loop_secs": played.shape[0] / RATE,
        "lufs": loudness,
        "peak": peak,
        "seam": seam_report(played, fade),
        "bytes": out.stat().st_size,
    }


def write_manifest(built: list[dict]) -> None:
    lines = [
        "//! 环境声清单 —— **由 `tools/ambience-build.py` 生成，别手改**。",
        "//!",
        "//! 每条都是已经接成无缝循环、并按 EBU R128 归一化过积分响度的 ogg。",
        "//! 这里的 `lufs` / `loop_secs` 是量出来的，不是设想的：换素材就重跑工具。",
        "",
        "/// 一层做好的环境声。",
        "pub struct Built {",
        "    /// 层名：`MJ3D_AMB_LAYERS=insects,stream` 用这个点单",
        "    pub id: &'static str,",
        "    /// 相对 `assets/` 的路径",
        "    pub path: &'static str,",
        "    /// 循环一次多长（交叉淡化之后）",
        "    pub loop_secs: f32,",
        "    /// 积分响度（LUFS）",
        "    pub lufs: f32,",
        "    /// 相对第一层的增益（dB）",
        "    pub gain_db: f32,",
        "}",
        "",
        "pub const LAYERS: &[Built] = &[",
    ]
    for b in built:
        lines.append(
            f'    Built {{ id: "{b["id"]}", path: "sfx/ambience/{b["out"]}", '
            f"loop_secs: {b['loop_secs']:.3f}, "
            f"lufs: {b['lufs']:.1f}, gain_db: {b['gain_db']:.1f} }},"
        )
    lines += ["];", ""]
    MANIFEST_RS.write_text("\n".join(lines))


def voice(built_list: list[dict], seconds: float) -> dict[str, np.ndarray]:
    """按 Rust 那边的混音方式算出每层各贡献了什么。

    这里刻意复制 `ambience.rs` 的算法（两份微变调副本 + 慢 LFO），
    所以改那边的参数时这里也要跟着改 —— 它是验收工具，不是运行时。
    """
    lfo = {  # id -> (周期 s, 相位, 深度)；跟 `ambience.rs::LAYER_TUNE` 对齐
        "insects": (23.7, 0.0, 0.22),
        "leaves": (31.3, 2.1, 0.32),
        "stream": (17.1, 4.0, 0.26),
    }
    detune = 1.0035
    n = int(seconds * RATE)
    t = np.arange(n) / RATE
    out: dict[str, np.ndarray] = {}
    for b in built_list:
        loop = decode_ogg(ROOT / "assets" / "sfx" / "ambience" / b["out"])
        period, phase, depth = lfo[b["id"]]
        gain = 10 ** (b["gain_db"] / 20.0) * MASTER * 0.5
        acc = np.zeros((n, 2), dtype=np.float64)
        for speed, offset in ((1.0, 0.0), (detune, 0.5)):
            # 采样位置（不是秒）：`t` 是秒，乘采样率才落到波形上
            pos = (t * RATE * speed + offset * len(loop)) % len(loop)
            idx = pos.astype(np.int64)
            frac = (pos - idx)[:, None]
            nxt = (idx + 1) % len(loop)
            acc += loop[idx] * (1 - frac) + loop[nxt] * frac
        breathe = 1.0 + depth * np.sin(2 * np.pi * t / period + phase)
        out[b["id"]] = acc * (gain * breathe)[:, None]
    return out


def envelope(signal: np.ndarray, window: float = 0.1) -> np.ndarray:
    """每 `window` 秒的 RMS，用来画"呼吸"曲线。"""
    step = int(window * RATE)
    mono = signal.mean(axis=1)
    n = len(mono) // step
    return np.sqrt((mono[: n * step].reshape(n, step) ** 2).mean(axis=1))


def write_png(path: pathlib.Path, rgb: np.ndarray) -> None:
    """极简 PNG 写出（没有 matplotlib，也不想为一张图装一个）。"""
    import struct
    import zlib

    h, w, _ = rgb.shape
    raw = b"".join(b"\x00" + rgb[y].tobytes() for y in range(h))

    def chunk(tag: bytes, data: bytes) -> bytes:
        return (struct.pack(">I", len(data)) + tag + data
                + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF))

    path.write_bytes(
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )


def plot_envelopes(layers: dict[str, np.ndarray], path: pathlib.Path) -> None:
    """画三层各自的"呼吸"和它们的和 —— 循环周期该被这条慢包络盖住。"""
    sum_signal = np.sum(list(layers.values()), axis=0)
    series = [(name, envelope(sig)) for name, sig in layers.items()]
    series.append(("sum", envelope(sum_signal)))
    peak = max(float(env.max()) for _, env in series)
    w, h, pad = 1400, 300, 8
    img = np.full((h, w, 3), 0x16, dtype=np.uint8)
    img[:] = (0x16, 0x1A, 0x1E)
    for x in range(w):  # 竖向参考线，每 10 s 一根
        if x % (w // 6) == 0:
            img[:, x] = (0x2A, 0x30, 0x36)
    colors = [(0x8F, 0xBF, 0x6A), (0xC8, 0xB4, 0x6E), (0x6F, 0xA8, 0xC8), (0xE8, 0xE4, 0xDA)]
    for (name, env), color in zip(series, colors):
        pts = []
        for i, v in enumerate(env):
            x = pad + int(i / max(1, len(env) - 1) * (w - 2 * pad))
            y = h - pad - int(v / peak * (h - 2 * pad))
            pts.append((x, y))
        # 粗一点点：每段画两列，单像素线在缩略图里会看不见
        for (x0, y0), (x1, y1) in zip(pts, pts[1:]):
            for x in range(min(x0, x1), max(x0, x1) + 1):
                tt = 0.0 if x1 == x0 else (x - x0) / (x1 - x0)
                y = int(round(y0 + (y1 - y0) * tt))
                for dy in (0, 1):
                    if 0 <= y + dy < h:
                        img[y + dy, x] = color
    write_png(path, img)
    print(f"包络图：{path}（绿=虫鸣 黄=风叶 蓝=溪流 白=三层之和；横向一分钟，竖向归一化）")


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--preview", type=float, default=60.0,
                    help="渲这么多秒的混音来量响度/画包络（临时文件，不进仓库）")
    ap.add_argument("--preview-wav", type=str, default="",
                    help="把混音写到这个 wav")
    ap.add_argument("--plot", type=str, default="",
                    help="把三层包络画成 png")
    ap.add_argument("--only", type=str, default="",
                    help="只用这几层算混音（逗号分隔，跟 MJ3D_AMB_LAYERS 一个意思）")
    args = ap.parse_args()

    built = [build_layer(layer) for layer in LAYERS]
    write_manifest(built)

    print(f"{'层':<9}{'循环':>8}{'淡化':>7}{'LUFS':>8}{'真峰':>8}{'淡化区':>8}{'咔':>7}{'大小':>8}")
    for b in built:
        seam = b["seam"]
        print(
            f"{b['id']:<9}{b['loop_secs']:>7.2f}s{b['fade']:>6.2f}s{b['lufs']:>8.1f}"
            f"{b['peak']:>8.1f}{seam['xfade_db']:>7.1f}dB"
            f"{seam['seam_click']:>7.2f}{b['bytes'] / 1024:>7.0f}K"
        )

    if args.preview > 0:
        used = built
        if args.only:
            wanted: set[str] = {x.strip() for x in args.only.split(",") if x.strip()}
            used = [b for b in built if b["id"] in wanted]
        layers = voice(used, args.preview)
        mix = np.sum(list(layers.values()), axis=0)
        with tempfile.NamedTemporaryFile(suffix=".wav", delete=False) as tmp:
            wav = pathlib.Path(tmp.name)
        write_wav(mix, wav)
        loudness, peak = measure_lufs(wav)
        print(f"\n混音 {args.preview:.0f}s（总音量 {MASTER:.2f}）：积分 {loudness:.1f} LUFS，"
              f"真峰 {peak:.1f} dBTP")
        if args.preview_wav:
            pathlib.Path(args.preview_wav).write_bytes(wav.read_bytes())
            print(f"混音写到 {args.preview_wav}")
        if args.plot:
            plot_envelopes(layers, pathlib.Path(args.plot))
        wav.unlink(missing_ok=True)


if __name__ == "__main__":
    main()
