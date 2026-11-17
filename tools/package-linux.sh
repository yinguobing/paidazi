#!/usr/bin/env bash
# 打一个能直接双击运行的 Linux 目录：dist/majiang-3d/{majiang-app, assets/}
#
# 带运行时真正会读的东西：assets/ 下除 SVG 原图外全部（牌面、字体、音效、桌面材质）。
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
mkdir -p "$OUT/assets"
# 整份 assets 拷过去，再剔掉只在仓库里留档的 SVG 原图 —— 以后加素材不用再改这个脚本
cp -r "$ROOT/assets/." "$OUT/assets/"
rm -rf "$OUT/assets/faces/svg"
cp "$ROOT/target/release/majiang-app" "$OUT/"

echo "==> 验证资源能被找到（离仓库跑一次截屏）"
# 截图只是自检，别留在包里（3 MB 的 PNG 不该跟着发布）
VERIFY="$(mktemp -d)/verify.png"
(cd "$OUT" && MJ3D_SHOT="$VERIFY" MJ3D_SHOT_FRAMES=240 ./majiang-app >/dev/null 2>&1 || true)
if [ -f "$VERIFY" ]; then
  echo "    OK: 截图在 $VERIFY"
else
  echo "    FAIL: 没截出图，资源路径有问题" >&2
  exit 1
fi

echo "==> 体积"
du -sh "$OUT" "$OUT/majiang-app"
