"""把整个包里的图片按"屏幕上真的看得见的尺寸"缩小，只用于 web 包。

桌面版 24 GB 显存，257 张图解出来要 **578 MB** 也没事；手机上这 578 MB 会直接把
WebGL 上下文打爆 —— 表现就是加载到一半白屏，`localStorage` 里只留下 `boot`。
（`docs/SPIKE-TOY.md` §6.4，2026-12-05）

规则：
- `faces/`（牌面 512×768）→ 长边 192：手牌在 720p 下也就 60 px 宽
- `textures/` → 长边 512：台呢/木纹都是平铺的，512 的平铺贴图看不出软
- `labels/` → 长边 1024：上面是字，留着

目标是把"解码后"从 578 MB 压到 120 MB 上下（含 mipmap 约 150 MB）——
手机 WebGL 上下文才吃得下。
- 其它目录（音视频、字体、JSON）不动

    python3 tools/web-textures.py <目录>

原地覆盖。幂等：已经是小尺寸的图直接跳过。
"""

from pathlib import Path
import sys

from PIL import Image

# 目录前缀 → 长边上限
RULES = [
    ("faces/", 192),
    ("textures/", 512),
    ("labels/", 1024),
]

# 例外：**牌桌自己那张脸**。台呢和桌面木料是画面里最大、最平、最斜着看的一块，
# 512 加各向异性 4 会在侧边拉出明显条纹（用户 2026-12-05："台呢左侧和上侧有条纹，
# 像被拉升"）。这几张保留 1024 原尺寸，代价是几 MB 显存。
KEEP_FULL = ("felt_", "table_", "wood_", "carpet_")


def limit_for(rel: str) -> int | None:
    name = rel.rsplit("/", 1)[-1]
    if name.startswith(KEEP_FULL):
        return 1024
    for prefix, cap in RULES:
        if rel.startswith(prefix):
            return cap
    return None


def shrink(path: Path, cap: int) -> tuple[int, int] | None:
    with Image.open(path) as im:
        w, h = im.size
        if max(w, h) <= cap:
            return None
        scale = cap / max(w, h)
        size = (max(1, round(w * scale)), max(1, round(h * scale)))
        fmt = im.format
        resized = im.resize(size, Image.LANCZOS)
        # 带 alpha 的图保持 PNG，其余按原格式重存（JPEG 质量 88，肉眼无差）
        if fmt == "JPEG":
            resized.convert("RGB").save(path, "JPEG", quality=88, optimize=True)
        else:
            resized.save(path, fmt or "PNG", optimize=True)
        return (w, h)


def main() -> None:
    root = Path(sys.argv[1] if len(sys.argv) > 1 else "dist/assets")
    if not root.is_dir():
        raise SystemExit(f"没有这个目录：{root}")
    before = after = 0
    changed = 0
    for path in sorted(root.rglob("*")):
        if not path.is_file() or path.suffix.lower() not in (".png", ".jpg", ".jpeg"):
            continue
        rel = path.relative_to(root).as_posix()
        cap = limit_for(rel)
        if cap is None:
            continue
        with Image.open(path) as im:
            px = im.size[0] * im.size[1] * 4 / 1048576
        before += px
        old = shrink(path, cap)
        with Image.open(path) as im:
            new = im.size[0] * im.size[1] * 4 / 1048576
        after += new
        if old:
            changed += 1
            print(f"  {rel}: {old[0]}x{old[1]} → 长边 {cap}（{px:.1f} → {new:.1f} MB）")
    print(f"缩了 {changed} 张：解码后 {before:.0f} MB → {after:.0f} MB")


if __name__ == "__main__":
    main()
