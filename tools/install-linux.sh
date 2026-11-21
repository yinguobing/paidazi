#!/usr/bin/env bash
# 把包安装到 ~/.local（不需要 sudo），桌面环境就能认到图标、任务栏才对得上。
#
#   tools/install-linux.sh dist/majiang-3d      # 装一份
#   tools/install-linux.sh --uninstall
#
# 为什么需要这一步：Linux 上"任务栏里的图标"不是程序自己画的 —— 桌面环境拿窗口的
# app_id/WM_CLASS（`paidazi`）去找同名 .desktop 文件，再读里面的 Icon=。
# 只把窗口图标塞进 winit 只够标题栏，任务栏那一格还是白纸。
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
APP="paidazi"
PREFIX="${XDG_DATA_HOME:-$HOME/.local/share}"
OPT="${XDG_DATA_HOME:-$HOME/.local/share}/$APP"
BIN="$HOME/.local/bin"

if [[ "${1:-}" == "--uninstall" ]]; then
  rm -rf "$OPT"
  rm -f "$PREFIX/applications/$APP.desktop" "$BIN/$APP"
  for s in 16 32 48 64 128 256 512; do
    rm -f "$PREFIX/icons/hicolor/${s}x${s}/apps/$APP.png"
  done
  echo "已卸载（$APP）"
  exit 0
fi

SRC="${1:-$ROOT/dist/majiang-3d}"
[[ -d "$SRC" ]] || { echo "找不到 $SRC，先跑 tools/publish.sh" >&2; exit 1; }

echo "==> 拷程序到 $OPT"
rm -rf "$OPT"
mkdir -p "$OPT"
cp -r "$SRC/." "$OPT/"

echo "==> 装图标"
for s in 16 32 48 64 128 256 512; do
  src="$ROOT/assets/icons/icon-$s.png"
  [[ -f "$src" ]] || continue
  d="$PREFIX/icons/hicolor/${s}x${s}/apps"
  mkdir -p "$d"
  cp "$src" "$d/$APP.png"
done

echo "==> 装桌面项"
mkdir -p "$PREFIX/applications"
sed "s|^Exec=.*|Exec=$OPT/majiang-app|" "$ROOT/packaging/$APP.desktop" \
  > "$PREFIX/applications/$APP.desktop"

command -v update-desktop-database >/dev/null && update-desktop-database "$PREFIX/applications" || true
command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -f -t "$PREFIX/icons/hicolor" >/dev/null 2>&1 || true

echo "==> 完成：应用菜单里找「牌搭子」；也可以直接 $OPT/majiang-app"
