#!/usr/bin/env bash
# 把牌搭子装到 ~/.local（**不需要 sudo**），桌面环境就能认到图标、应用菜单也对得上。
#
#   ./install-linux.sh                    # 在解压出来的包里直接跑（最常见）
#   ./install-linux.sh <目录>             # 指定别的程序目录
#   tools/install-linux.sh                # 在仓库里跑，装 dist/paidazi
#   ./install-linux.sh --uninstall
#
# 为什么需要这一步：Linux 上"任务栏/菜单里的图标"不是程序自己画的 —— 桌面环境拿窗口的
# app_id（`paidazi`）去找同名 .desktop 文件，再读里面的 Icon=。只把窗口图标塞进 winit
# 只够标题栏，任务栏那一格还是白纸。
#
# 和 .deb 的区别：.deb 装到 /opt + /usr（系统级，`apt remove` 卸载）；
# 这个脚本装到 ~/.local（当前用户，删目录就干净）。
set -euo pipefail

APP="paidazi"
HERE="$(cd "$(dirname "$0")" && pwd)"
PREFIX="${XDG_DATA_HOME:-$HOME/.local/share}"
OPT="$PREFIX/$APP"
BIN="$HOME/.local/bin"

if [[ "${1:-}" == "--uninstall" ]]; then
  rm -rf "$OPT"
  rm -f "$PREFIX/applications/$APP.desktop" "$BIN/$APP"
  for s in 16 32 48 64 128 256 512 1024; do
    rm -f "$PREFIX/icons/hicolor/${s}x${s}/apps/$APP.png"
  done
  command -v update-desktop-database >/dev/null && update-desktop-database -q "$PREFIX/applications" || true
  echo "已卸载（$APP）"
  exit 0
fi

# 三种运行位置都要能找到"程序 + 素材 + 图标 + .desktop"：
#   1. 解压出来的包：脚本就在程序旁边
#   2. 仓库里：tools/install-linux.sh → dist/paidazi
#   3. 显式给一个目录
if [[ -n "${1:-}" ]]; then
  SRC="$1"
elif [[ -x "$HERE/$APP" ]]; then
  SRC="$HERE"
else
  SRC="$(cd "$HERE/.." && pwd)/dist/$APP"
fi
[[ -x "$SRC/$APP" ]] || { echo "找不到 $SRC/$APP（先跑 tools/package-linux.sh）" >&2; exit 1; }

# 图标和 .desktop：包里有就用包里的，没有就回仓库里拿（开发时直接跑仓库里的脚本）
ICONS="$SRC/icons"
[[ -d "$ICONS" ]] || ICONS="$(cd "$HERE/.." && pwd)/assets/icons"
DESKTOP="$SRC/$APP.desktop"
[[ -f "$DESKTOP" ]] || DESKTOP="$(cd "$HERE/.." && pwd)/packaging/$APP.desktop"

echo "==> 拷程序到 $OPT"
rm -rf "$OPT"
mkdir -p "$OPT"
cp -r "$SRC/." "$OPT/"
# 安装目录里不需要这两样（图标已经在系统目录里，安装脚本自己也不用再留一份）
rm -rf "$OPT/icons" "$OPT/$APP.desktop" "$OPT/install-linux.sh"

echo "==> 装图标"
for s in 16 32 48 64 128 256 512 1024; do
  src="$ICONS/icon-$s.png"
  [[ -f "$src" ]] || continue
  d="$PREFIX/icons/hicolor/${s}x${s}/apps"
  mkdir -p "$d"
  cp "$src" "$d/$APP.png"
done

echo "==> 装桌面项"
mkdir -p "$PREFIX/applications"
sed "s|^Exec=.*|Exec=$OPT/$APP|" "$DESKTOP" > "$PREFIX/applications/$APP.desktop"

# 顺手放一份命令行入口（有 ~/.local/bin 且已在 PATH 里才生效）
if [[ -d "$BIN" ]]; then
  ln -sf "$OPT/$APP" "$BIN/$APP"
fi

command -v update-desktop-database >/dev/null && update-desktop-database -q "$PREFIX/applications" || true
command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q -t -f "$PREFIX/icons/hicolor" >/dev/null 2>&1 || true

echo "==> 完成：应用菜单里找「牌搭子」；也可以直接 $OPT/$APP"
echo "    卸载：$0 --uninstall"
