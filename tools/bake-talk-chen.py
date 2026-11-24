#!/usr/bin/env python3
"""陈老师的短评：用 **qwen3-tts**（eric）烘，跟老炮的 tide 是真正的两个男声。

为什么单独一条流程（2026-11-24 用户定）：

- 云端只有 stella / tide 两把嗓子。三个人硬捏第三把，怎么调都像同一个人的两种情绪。
- 所以陈老师换成 qwen3 的 eric —— 另一套模型、另一把嗓子，跟老炮一下子就分开了。
- 他**只报牌 + 短评，不聊天**：念牌音从 JS 仓库恢复（`web/player-voices/eric/`），
  短评这十几条用同一条克隆管线和同一份参考音生成。

在 qwen3-tts 容器里跑（3090）：

    docker run --rm --gpus all --user $(id -u):$(id -g) \
      -e HOME=/tmp -e NUMBA_CACHE_DIR=/tmp/numba \
      -v /data/models:/data/models:ro \
      -v ~/developer/majiang/web/player-voices/eric/_ref.wav:/refs/ref.wav:ro \
      -v /tmp/talk-chen.json:/work/chen.json:ro \
      -v /tmp/mj3d-talk-chen:/out \
      -v "$PWD/tools/bake-talk-chen.py:/bake.py:ro" \
      --entrypoint python3 qwen3-tts:local /bake.py

输入 `/tmp/talk-chen.json`：`{"<键>-<序号>": "台词", ...}`（由 `tools/bake-talk.sh`
从 `persona.rs` 导出后生成）。输出 `/out/<键>-<序号>.wav`。
"""
from __future__ import annotations

import json
import sys

import soundfile as sf
import torch
from qwen_tts import Qwen3TTSModel

BASE = "/data/models/qwen3-tts-1.7b-base"
REF = "/refs/ref.wav"
# 参考音的原句（当年 `gen-voice.py` 就是用它做的克隆提示，必须一字不差）
REF_TEXT = "这牌我先不要了，你们谁要拿去。我就在这儿等着，看你们能打出什么花样来。"
MAX_TOKENS = 60

def main() -> int:
    items = json.load(open("/work/chen.json", encoding="utf-8"))
    keys = list(items)
    texts = [items[k] for k in keys]
    print(f"{len(texts)} 条：{keys}", flush=True)

    model = Qwen3TTSModel.from_pretrained(
        BASE, device_map="cuda:0", dtype=torch.bfloat16,
        attn_implementation="flash_attention_2",
    )
    prompt = model.create_voice_clone_prompt(ref_audio=REF, ref_text=REF_TEXT)

    # 一次 8 条（整批会 OOM，跟当年 gen-voice.py 一样）
    chunk = 8
    done = 0
    for start in range(0, len(texts), chunk):
        part = texts[start:start + chunk]
        wavs, sr = model.generate_voice_clone(
            text=part,
            voice_clone_prompt=prompt,
            non_streaming_mode=True,
            max_new_tokens=MAX_TOKENS,
            temperature=0.9,
            top_p=1.0,
            top_k=50,
            repetition_penalty=1.05,
        )
        for key, wav in zip(keys[start:start + chunk], wavs):
            sf.write(f"/out/{key}.wav", wav, sr)
            done += 1
            print(f"  {key} {items[key]} {len(wav)/sr:.2f}s", flush=True)
    print(f"完成 {done} 条")
    return 0

if __name__ == "__main__":
    sys.exit(main())
