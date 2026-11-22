#!/usr/bin/env bash
# 本地构建 → 打包 → 写清单 → 传 OSS。一条命令发一个版本。
#
# 2026-11-22 起：Linux/Windows 都走**本地**打包（CI 额度换成"只编 macOS"）。
#   tools/publish.sh              # 打包 Linux（tar.gz + deb）并写清单，然后按 OSS_BUCKET 决定传不传
#   OSS_BUCKET=majiang OSS_PREFIX=releases tools/publish.sh
#
# 环境变量：
#   OSS_BUCKET   必填才会上传；不填只本地出包 + 打印上传命令
#   OSS_PREFIX   OSS 里的目录前缀，默认 releases
#   OSS_ENDPOINT 默认 oss-cn-beijing.aliyuncs.com（用 ossutil 配置里的 region 也行）
#   OSS_PUBLIC   1 = 打印公开链接（bucket 公共读）；0（默认）= 打印预签名链接命令
#
# 为什么不再等 CI：Bevy 在 GitHub runner 上一次 15 分钟起，而我们只要一个
# Linux 包；本地构建 2 分钟。CI 只在需要 macOS 包时手动跑（见 release.yml）。
set -euo pipefail

export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH"

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

VER="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
ARCH="$(uname -m)"
NAME="paidazi-$VER-linux-$ARCH"
REL="$ROOT/dist/releases"
PREFIX="${OSS_PREFIX:-releases}"

echo "==> 清理同平台的旧版本包"
# 不清的话 latest.json 会把上一个版本也列进去（"发一版"变成了"攒一摞"）
rm -f "$REL"/paidazi-*-linux-"$ARCH".tar.gz "$REL"/paidazi-*-linux-"$ARCH".deb \
      "$REL"/SHA256SUMS.txt

echo "==> 打包 $NAME"
tools/package-linux.sh

echo "==> 写清单"
python3 "$ROOT/tools/make-manifest.py"

if [[ -z "${OSS_BUCKET:-}" ]]; then
  echo
  echo "OSS_BUCKET 没设，只出包。要上传就："
  echo "  OSS_BUCKET=你的bucket tools/publish.sh"
  exit 0
fi

DEST="oss://$OSS_BUCKET/$PREFIX"
echo "==> 上传到 $DEST"

# 安装包：文件名带版本，永远不会变 —— 缓存一年
# ossutil 2.x 的元数据参数是 `--metadata key=value`（不是 --meta）
ossutil cp -f "$REL/$NAME.tar.gz" "$DEST/$NAME.tar.gz" \
  --metadata "Cache-Control=max-age=31536000,immutable"
# Linux 玩家更想要安装包（桌面图标 + 应用菜单），有就一起传
if [[ -f "$REL/${NAME%.tar.gz}.deb" ]]; then
  ossutil cp -f "$REL/${NAME%.tar.gz}.deb" "$DEST/${NAME%.tar.gz}.deb" \
    --metadata "Cache-Control=max-age=31536000,immutable"
fi
ossutil cp -f "$REL/SHA256SUMS.txt" "$DEST/SHA256SUMS.txt" \
  --metadata "Cache-Control=max-age=31536000,immutable" || true
# 清单：必须实时，不缓存
ossutil cp -f "$REL/latest.json" "$DEST/latest.json" \
  --metadata "Cache-Control=no-cache"

ENDPOINT="${OSS_ENDPOINT:-oss-cn-beijing.aliyuncs.com}"
echo
if [[ "${OSS_PUBLIC:-0}" == "1" ]]; then
  echo "公开链接（bucket 需公共读）："
  echo "  https://$OSS_BUCKET.$ENDPOINT/$PREFIX/$NAME.tar.gz"
  echo "  https://$OSS_BUCKET.$ENDPOINT/$PREFIX/latest.json"
else
  echo "私有 bucket：生成两种链接（默认 7 天有效）"
  echo "  ossutil presign \"$DEST/latest.json\" --expires-duration 7d"
  echo "  ossutil presign \"$DEST/$NAME.tar.gz\" --expires-duration 7d"
fi
echo
echo "顺手刷一下 CDN 缓存（控制台 → 刷新预热 → 目录 $PREFIX/）"
