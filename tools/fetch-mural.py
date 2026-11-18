#!/usr/bin/env python3
"""把永乐宫《朝元图》做成背景墙的壁画贴图。

为什么是它：用户要"山西特色"。永乐宫在**山西芮城**，三清殿《朝元图》是元代
（1325 年，马君祥等）的壁画，山西最出名的壁画，没有之一。

授权：Wikimedia Commons 上的高清扫描标为 **Public domain**（14 世纪的作品，
扫描件按 PD-Art 处理）。底图是 `元 马君祥等 朝元图（永乐宫三清殿壁画）分段2.tif`
（10289×8070），这里取 3840 宽的缩略图，再裁一条横向的画面。

用法：python3 tools/fetch-mural.py      （要联网，只在准备素材时跑）
产出：assets/textures/mural_shanxi.jpg（2048×1365）
"""
from pathlib import Path
import json
import urllib.parse
import urllib.request

import numpy as np
from PIL import Image, ImageEnhance

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "assets" / "textures" / "mural_shanxi.jpg"
TITLE = "File:元 马君祥等 朝元图（永乐宫三清殿壁画）分段2.tif"
UA = {"User-Agent": "majiang-3d/0.2 (mural asset)"}


def original_url() -> str:
    q = {"action": "query", "titles": TITLE, "prop": "imageinfo",
         "iiprop": "url", "format": "json"}
    url = "https://commons.wikimedia.org/w/api.php?" + urllib.parse.urlencode(q)
    data = json.load(urllib.request.urlopen(urllib.request.Request(url, headers=UA), timeout=60))
    page = next(iter(data["query"]["pages"].values()))
    return page["imageinfo"][0]["url"]


def thumb_url(width: int) -> str:
    q = {
        "action": "query", "titles": TITLE, "prop": "imageinfo",
        "iiprop": "url", "iiurlwidth": str(width), "format": "json",
    }
    url = "https://commons.wikimedia.org/w/api.php?" + urllib.parse.urlencode(q)
    data = json.load(urllib.request.urlopen(urllib.request.Request(url, headers=UA), timeout=60))
    page = next(iter(data["query"]["pages"].values()))
    return page["imageinfo"][0]["thumburl"]


def main() -> None:
    tmp = Path("/tmp/mural_seg_raw.jpg")
    if not tmp.exists():
        url = thumb_url(3840)
        with urllib.request.urlopen(urllib.request.Request(url, headers=UA), timeout=300) as r:
            tmp.write_bytes(r.read())
        print("下载完成，缓存在", tmp)
    im = Image.open(tmp).convert("RGB")
    w, h = im.size

    # **按墙面的比例裁**，不拉伸。
    #
    # 墙面是 9 × 3.8 m（比例 2.37），贴图原来是 1.47 —— 按 1:1 的 uv 铺上去，
    # 横向被拉了 1.6 倍，人物整个变胖（用户 2026-11-19 一眼看出来的"形变"）。
    # 这里直接从源图裁成 2.37 的横条：横向像素不动，只裁高度，比例天然对齐。
    wall_aspect = 9.0 / 5.4
    crop_h = int(round(w / wall_aspect))
    crop_h = min(crop_h, h)
    # 竖向位置：取人物头部那一段（天上云气占太多的话，画面里全是云）
    top = int((h - crop_h) * 0.35)
    box = (0, top, w, top + crop_h)
    im = im.crop(box)
    im = im.resize((2048, int(2048 * im.size[1] / im.size[0])), Image.LANCZOS)

    # 压一档对比、提一点暖：夜里的壁画不该是展厅里的亮度
    im = ImageEnhance.Color(im).enhance(0.92)
    im = ImageEnhance.Brightness(im).enhance(0.88)
    arr = np.asarray(im).astype(np.float32)
    arr[..., 0] *= 1.04   # 暖
    arr[..., 2] *= 0.94
    im = Image.fromarray(np.clip(arr, 0, 255).astype("uint8"))
    im.save(OUT, quality=90)
    print(OUT, im.size)


if __name__ == "__main__":
    main()
