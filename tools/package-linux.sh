#!/usr/bin/env bash
# 打一个能直接双击运行的 Linux 目录：dist/majiang-3d/{majiang-app, assets/}
#
# 只带运行时要的东西：牌面图（png）、字体。SVG 原图是素材留档，不进包。
#
#   tools/package-linux.sh
#   dist/majiang-3d/majiang-app
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="$ROOT/dist/majiang-3d"

echo "==> 编译 release"
cargo build --release -p majiang-app

echo "==> 拷产物到 $OUT"
rm -rf "$OUT"
mkdir -p "$OUT/assets/faces/png" "$OUT/assets/fonts"
cp "$ROOT/target/release/majiang-app" "$OUT/"
cp "$ROOT"/assets/faces/png/*.png "$OUT/assets/faces/png/"
cp "$ROOT"/assets/fonts/* "$OUT/assets/fonts/"
cp "$ROOT/assets/NOTICE.md" "$OUT/assets/"

echo "==> 验证资源能被找到（离仓库跑一次截屏）"
rm -f "$OUT/verify.png"
(cd "$OUT" && MJ3D_SHOT="$OUT/verify.png" MJ3D_SHOT_FRAMES=240 ./majiang-app >/dev/null 2>&1 || true)
if [ -f "$OUT/verify.png" ]; then
  echo "    OK: $OUT/verify.png"
else
  echo "    FAIL: 没截出图，资源路径有问题" >&2
  exit 1
fi

echo "==> 体积"
du -sh "$OUT" "$OUT/majiang-app"
