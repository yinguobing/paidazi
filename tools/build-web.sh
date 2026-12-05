#!/usr/bin/env bash
# 把牌搭子编成网页包（B站 Toy 用）。
#
#   tools/build-web.sh              # 调试包：不优化，几十秒编译，用来在浏览器里查问题
#   tools/build-web.sh --release    # 出包：cargo release + wasm-opt -Oz（wasm-opt 要十几分钟）
#
# 产物在 dist/：index.html + paidazi.{js,wasm} + assets/。整包 zip 之后就是上传件。
set -euo pipefail

cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
# 目标目录放磁盘上：/tmp 是 16G tmpfs，wasm 目标动辄十几 G，能把机器搞挂
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-/home/robin/developer/wt-toy-target}"

profile_args=(--profile dev)
wasm_profile=debug
if [[ "${1:-}" == "--release" ]]; then
  profile_args=(--release)
  wasm_profile=release
fi

echo "==> cargo build ($wasm_profile)"
cargo build "${profile_args[@]}" --target wasm32-unknown-unknown -p majiang-app --bin paidazi

input="$CARGO_TARGET_DIR/wasm32-unknown-unknown/$wasm_profile/paidazi.wasm"
rm -rf dist
mkdir -p dist

echo "==> wasm-bindgen"
wasm-bindgen --target web --no-typescript --out-dir dist --out-name paidazi "$input"

# 调试包不做 wasm-opt：它一次要十几分钟，查 bug 时等不起。
if [[ "$wasm_profile" == release ]]; then
  echo "==> wasm-opt -Oz（这一步很慢，十几分钟）"
  wasm-opt -Oz \
    --enable-bulk-memory --enable-nontrapping-float-to-int \
    -o dist/paidazi_bg.wasm dist/paidazi_bg.wasm
fi

cp web/index.html dist/index.html
# 资源：Toy 上没有"外部链接"，一切都得在这个目录里；但它只放行固定后缀，
# 而且不是所有资源 web 都用得上 —— 多余的一律不进去。
#   *.otf     只给 tools/extract-imahjong.py 拆字形用，运行时不读（授权照留）
#   ibl/*.bin wasm 用 include_bytes! 编进 wasm 了，不需要再拷一份
#   icons/*   窗口图标只在原生用（rgba/ico/icns 也都不在白名单里）
#   .tmp-*    画图工具留下的临时垃圾
rsync -a \
  --exclude '*.otf' \
  --exclude 'ibl/*.bin' \
  --exclude 'icons/' \
  --exclude '.tmp-*' \
  assets/ dist/assets/

# 手机显存是硬约束：257 张图原尺寸解出来 578 MB，WebGL 上下文直接被打爆
# （加载到一半白屏、localStorage 只剩 `boot`）。按屏幕实际看得见的尺寸缩一遍。
python3 tools/web-textures.py dist/assets

# 授权原文是 .txt（不在 Toy 白名单里，会被静默丢掉）。内容不动，改成 .md 一起带走 ——
# 牌面字那部分来源本来就写着"见 assets/fonts/LICENSE-IMahjong.txt"，得让它在包里。
for f in dist/assets/fonts/LICENSE-*.txt; do
  mv "$f" "${f%.txt}.md"
done

# Toy 上传件：zip 根目录必须直接是 index.html（不能套一层文件夹）
rm -f dist.zip
(cd dist && zip -qr -9 ../dist.zip index.html paidazi.js paidazi_bg.wasm assets)

echo "==> 体积"
du -sh dist/assets
ls -l dist/paidazi_bg.wasm | awk '{printf "wasm  %.1f MB\n", $5/1048576}'
du -sh dist
ls -l dist.zip | awk '{printf "zip   %.1f MB\n", $5/1048576}'
