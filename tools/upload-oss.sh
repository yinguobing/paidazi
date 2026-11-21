#!/usr/bin/env bash
# 把任意发布产物传到 OSS（Windows/macOS 的包也从这儿走）。
#
#   OSS_BUCKET=majiang tools/upload-oss.sh dist/releases/*.zip dist/releases/*.exe
#
# 装包：安装包/便携包都是"文件名带版本、永不变"，缓存一年；latest.json 不缓存。
set -euo pipefail
export PATH="$HOME/.local/bin:$PATH"

[[ -n "${OSS_BUCKET:-}" ]] || { echo "需要 OSS_BUCKET" >&2; exit 1; }
PREFIX="${OSS_PREFIX:-releases}"
DEST="oss://$OSS_BUCKET/$PREFIX"

for f in "$@"; do
  [[ -f "$f" ]] || { echo "找不到 $f" >&2; continue; }
  base="$(basename "$f")"
  case "$base" in
    latest.json) meta="Cache-Control=no-cache" ;;
    *) meta="Cache-Control=max-age=31536000,immutable" ;;
  esac
  echo "==> $base"
  ossutil cp -f "$f" "$DEST/$base" --metadata "$meta"
done

echo "==> 目录：$DEST"
ossutil ls "$DEST" | tail -5
