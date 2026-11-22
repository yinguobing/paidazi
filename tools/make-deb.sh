#!/usr/bin/env bash
# 把 `dist/paidazi`（tools/package-linux.sh 组装好的目录）打成 .deb 安装包。
#
#   tools/make-deb.sh                 # 用 dist/paidazi
#   tools/make-deb.sh <组装目录>      # 指定别的目录
#
# 为什么要 .deb：Linux 上"图标 + 应用菜单"不是程序自己能画的 —— 桌面环境拿窗口的
# app_id（`paidazi`）去找 /usr/share/applications 里同名的 .desktop，再读里面的 Icon=，
# 然后去 hicolor 图标主题里找图。这三样东西必须**装到系统目录**才生效，所以
# 光一个 tar.gz 永远做不到"装上就有菜单项"。`tools/install-linux.sh` 是免 sudo 的
# 替代方案（装到 ~/.local），但玩家多半想要一个能双击的 .deb。
#
# 布局：
#   /opt/paidazi/                程序 + assets（Bevy 按"exe 同目录下的 assets"找资源）
#   /usr/bin/paidazi             软链到 /opt/paidazi/paidazi（current_exe 会解析符号链接，
#                                所以资源照样从 /opt/paidazi/assets 找）
#   /usr/share/applications/paidazi.desktop
#   /usr/share/icons/hicolor/*/apps/paidazi.png
#   /usr/share/doc/paidazi/      版权 + 素材许可 + 给玩家的说明
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SRC="${1:-$ROOT/dist/paidazi}"
REL="$ROOT/dist/releases"
APP="paidazi"
VER="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -1)"

[[ -d "$SRC" ]] || { echo "找不到 $SRC（先跑 tools/package-linux.sh）" >&2; exit 1; }
[[ -x "$SRC/$APP" ]] || { echo "$SRC/$APP 不是可执行文件" >&2; exit 1; }
command -v dpkg-deb >/dev/null || { echo "没有 dpkg-deb（apt install dpkg）" >&2; exit 1; }

# dpkg 的架构名和 uname 不是一套
case "$(uname -m)" in
  x86_64) DEB_ARCH="amd64" ;;
  aarch64) DEB_ARCH="arm64" ;;
  *) DEB_ARCH="$(dpkg --print-architecture)" ;;
esac

# 这个包能装到哪台机器上，由**二进制自己**说了算：从动态符号里读出它要的
# 最高 GLIBC 版本，写进 Depends。手写一个 "libc6 (>= 2.31)" 是猜的 —— 装上去
# 一跑就 "GLIBC_2.43 not found"，比装不上的反馈晚得多。
GLIBC="$(objdump -T "$SRC/$APP" 2>/dev/null \
  | grep -o 'GLIBC_2\.[0-9]\+' | sort -uV | tail -1 | sed 's/^GLIBC_//' || true)"
if [[ -z "$GLIBC" ]]; then
  GLIBC="2.39"
  echo "WARN: 读不出 GLIBC 版本（缺 objdump？），Depends 先按 $GLIBC 写" >&2
fi

STAGE="$(mktemp -d)/${APP}_${VER}_${DEB_ARCH}"
trap 'rm -rf "$(dirname "$STAGE")"' EXIT

echo "==> 摆目录 $STAGE"
mkdir -p "$STAGE/opt/$APP" \
         "$STAGE/usr/bin" \
         "$STAGE/usr/share/applications" \
         "$STAGE/usr/share/doc/$APP" \
         "$STAGE/DEBIAN"

cp -r "$SRC/." "$STAGE/opt/$APP/"
# 安装包里不需要"怎么装"的说明和截图（那是 tar.gz 里的东西）
rm -rf "$STAGE/opt/$APP"/安装-*.png "$STAGE/opt/$APP/$APP.desktop" \
       "$STAGE/opt/$APP/install-linux.sh" "$STAGE/opt/$APP/icons"

ln -sf "/opt/$APP/$APP" "$STAGE/usr/bin/$APP"

# 图标：hicolor 主题，每个尺寸一张（桌面环境自己挑合适的）
for s in 16 32 48 64 128 256 512 1024; do
  src="$ROOT/assets/icons/icon-$s.png"
  [[ -f "$src" ]] || continue
  d="$STAGE/usr/share/icons/hicolor/${s}x${s}/apps"
  mkdir -p "$d"
  cp "$src" "$d/$APP.png"
done

# 桌面项：Exec 用系统 PATH 里的 paidazi（/usr/bin 的软链），图标名对得上
cat > "$STAGE/usr/share/applications/$APP.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=牌搭子
Name[en]=Paidazi
GenericName=麻将
Comment=一个人也能打的三维麻将
Exec=paidazi
Icon=paidazi
Terminal=false
Categories=Game;BoardGame;
StartupWMClass=paidazi
DESKTOP

# 版权文件：Debian 要求 /usr/share/doc/<pkg>/copyright 在；素材许可见 NOTICE.md
{
  echo "Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/"
  echo "Upstream-Name: paidazi"
  echo "Source: https://github.com/yinguobing/majiang-3d"
  echo
  echo "Files: *"
  echo "Copyright: 2026 尹国冰"
  echo "License: MIT"
  sed 's/^$/./; s/^/ /' "$ROOT/LICENSE"
  echo
  echo "Files: assets/*"
  echo "Copyright: 见 assets/NOTICE.md（字体、音效、牌面的逐项授权与作者）"
  echo "License: 逐项不同，见 NOTICE.md"
} > "$STAGE/usr/share/doc/$APP/copyright"
cp "$ROOT/assets/NOTICE.md" "$STAGE/usr/share/doc/$APP/NOTICE.md"
cp "$ROOT/packaging/user/先看这个.txt" "$STAGE/usr/share/doc/$APP/先看这个.txt"

# 装完刷一次菜单/图标缓存（没有这两个命令就算了，很多最小系统上没装）
cat > "$STAGE/DEBIAN/postinst" <<'POSTINST'
#!/bin/sh
set -e
command -v update-desktop-database >/dev/null && update-desktop-database -q /usr/share/applications || true
command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true
exit 0
POSTINST
chmod 755 "$STAGE/DEBIAN/postinst"

INSTALLED_KB="$(du -sk --exclude=DEBIAN "$STAGE" | cut -f1)"
cat > "$STAGE/DEBIAN/control" <<CONTROL
Package: $APP
Version: $VER-1
Architecture: $DEB_ARCH
Maintainer: 尹国冰 <yinguobing@gmail.com>
Installed-Size: $INSTALLED_KB
Section: games
Priority: optional
Homepage: https://yinguobing.cn
Depends: libc6 (>= $GLIBC), libgcc-s1, libasound2 | libasound2t64
Recommends: libvulkan1, libx11-6, libwayland-client0, libxkbcommon0, mesa-vulkan-drivers | nvidia-driver
Description: 牌搭子 —— 一个人也能打的三维麻将
 山西忻州规则的三人机麻将，用 Rust + Bevy 写成的真三维牌桌。
 单机、离线、不需要登录，四个座位三个 AI 对手。
 .
 安装后在应用菜单里找「牌搭子」；也可以命令行直接跑 paidazi。
CONTROL

echo "==> 打 .deb"
mkdir -p "$REL"
OUT="$REL/$APP-$VER-linux-$DEB_ARCH.deb"
# --root-owner-group：不用 fakeroot 也能把所有文件属主写成 root
dpkg-deb --build --root-owner-group "$STAGE" "$OUT" >/dev/null

echo "==> 校验和"
(cd "$REL" && sha256sum "$(basename "$OUT")" >> SHA256SUMS.txt)

echo "==> 内容"
dpkg-deb -f "$OUT" Package Version Architecture Depends Installed-Size
du -h "$OUT"
