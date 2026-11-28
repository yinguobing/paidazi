#!/usr/bin/env bash
# 本地打 Linux 包（**没走 CI**：Bevy 在 GitHub runner 上一次 15 分钟起，本地两分钟）：
#
#   dist/paidazi/{paidazi, assets/}                    ← 可直接跑的目录
#   dist/releases/paidazi-<版本>-linux-<arch>.tar.gz   ← 便携包（解压即用）
#   dist/releases/paidazi-<版本>-linux-<arch>.deb      ← 安装包（图标 + 应用菜单 + 卸载）
#   dist/releases/SHA256SUMS.txt                       ← 校验
#
# 带运行时真正会读的东西：assets/ 下除 SVG 原图外全部（牌面、字体、音效、桌面材质）。
#
#   tools/package-linux.sh            # 编译 + 目录 + tar.gz + deb
#   tools/package-linux.sh --no-deb   # 只要 tar.gz（没装 dpkg-deb 的机器）
#   tools/package-linux.sh --skip-build  # 复用 target/dist/paidazi（改完说明文字/打包脚本时用）
#   dist/paidazi/paidazi
set -euo pipefail

# cargo 不在非登录 shell 的 PATH 里（CI 和脚本都踩过）
export PATH="$HOME/.cargo/bin:$PATH"

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="$ROOT/dist/paidazi"
REL="$ROOT/dist/releases"
VER="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -1)"
ARCH="$(uname -m)"
NAME="paidazi-$VER-linux-$ARCH"

SKIP_BUILD=0
NO_DEB=0
for arg in "$@"; do
  case "$arg" in
    --skip-build) SKIP_BUILD=1 ;;
    --no-deb) NO_DEB=1 ;;
    *) echo "不认识的参数：$arg" >&2; exit 2 ;;
  esac
done

if [[ "$SKIP_BUILD" == "1" ]]; then
  [[ -x "$ROOT/target/dist/paidazi" ]] || {
    echo "--skip-build 要 target/dist/paidazi，先正常跑一次" >&2; exit 1; }
  echo "==> 跳过编译（复用 target/dist/paidazi）"
else
  echo "==> 编译 dist 配置（版本 $VER · $ARCH；薄 LTO，7 分钟）"
  cargo build --profile dist -p majiang-app
fi

echo "==> 拷产物到 $OUT"
rm -rf "$OUT"
mkdir -p "$OUT/assets"
# 整份 assets 拷过去，再剔掉只在仓库里留档的 SVG 原图和原字库（它们不参与运行）
cp -r "$ROOT/assets/." "$OUT/assets/"
rm -rf "$OUT/assets/faces/svg" "$OUT/assets/fonts/src"
rm -rf "$OUT/assets/faces/png/.tmp-"*
cp "$ROOT/target/dist/paidazi" "$OUT/"

# 素材许可要跟着二进制一起走（ElevenLabs 免费方案要求署名，见 assets/NOTICE.md）
cp "$ROOT/assets/NOTICE.md" "$OUT/NOTICE.md"
# 玩家先看到的那份声明（怎么装、能做什么、素材授权）
cp "$ROOT/packaging/user/先看这个.txt" "$OUT/先看这个.txt"
# 桌面项 + 安装脚本：Linux 的任务栏图标靠 .desktop 配对（见 tools/install-linux.sh）
cp "$ROOT/packaging/paidazi.desktop" "$OUT/"
cp "$ROOT/tools/install-linux.sh" "$OUT/"
mkdir -p "$OUT/icons"
cp "$ROOT/assets/icons/icon-"*.png "$OUT/icons/" 2>/dev/null || true

echo "==> 验证资源能被找到（离仓库跑一次截屏）"
# 截图只是自检，别留在包里（3 MB 的 PNG 不该跟着发布）。
# 显卡在跑别的重活时可能拿不到 swapchain，这时只警告、不算失败。
VERIFY="$(mktemp -d)/verify.png"
(cd "$OUT" && MJ3D_SHOT="$VERIFY" MJ3D_SHOT_FRAMES=240 ./paidazi >/dev/null 2>&1 || true)
if [ -f "$VERIFY" ]; then
  echo "    OK: 截图在 $VERIFY"
else
  echo "    WARN: 没截出图（显卡忙/没显示），资源路径没验证到" >&2
fi

echo "==> 打包 $NAME"
mkdir -p "$REL"
tar -C "$ROOT/dist" -czf "$REL/$NAME.tar.gz" paidazi

echo "==> 校验和"
# 从这一版开始重写（不是追加）：同版本重打一次不该攒出两行
(cd "$REL" && sha256sum "$NAME.tar.gz" > SHA256SUMS.txt)

if [[ "$NO_DEB" == "0" ]]; then
  echo
  "$ROOT/tools/make-deb.sh" "$OUT"
  echo
  echo "==> 产物"
  ls -lh "$REL/$NAME.tar.gz" "$REL"/*.deb 2>/dev/null | awk '{print $5, $9}'
  echo
  cat "$REL/SHA256SUMS.txt"
  cat <<'TIP'

装上以后：应用菜单里找「牌搭子」，或者命令行 `paidazi`。
不想装到 /usr 的话：`tools/install-linux.sh dist/paidazi`（装到 ~/.local，不需要 sudo）。
TIP
else
  echo "==> 体积"
  du -sh "$REL/$NAME.tar.gz"
  cat "$REL/SHA256SUMS.txt"
fi
