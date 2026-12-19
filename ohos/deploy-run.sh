#!/usr/bin/env bash
# Package the current cdylib into a signed HAP, install it, launch on the
# tablet and print the mirrored native log (paidazi.log -> PaidaziNative).
set -euo pipefail
cd "$(dirname "$0")"
OUT="${1:-/tmp/hilog-paidazi-latest.txt}"
BIN=/home/robin/harmonyos/command-line-tools/sdk/default/openharmony/native/llvm/bin
HDC=/home/robin/harmonyos/command-line-tools/sdk/default/openharmony/toolchains/hdc
cp rust/target/aarch64-unknown-linux-ohos/release/libpaidazi_ohos.so entry/libs/arm64-v8a/libpaidazi_ohos.so
mkdir -p entry/src/main/resources/rawfile/assets
rsync -a --delete ../assets/ entry/src/main/resources/rawfile/assets/
DEVECO_SDK_HOME=/home/robin/harmonyos/command-line-tools/sdk \
  /home/robin/harmonyos/command-line-tools/bin/hvigorw assembleHap \
  --mode module -p product=default -p module=entry@default -p buildMode=debug --no-daemon > /tmp/paidazi-hap.log 2>&1
tail -1 /tmp/paidazi-hap.log
$HDC install -r entry/build/default/outputs/default/entry-default-signed.hap 2>&1 | tail -1
$HDC shell aa force-stop com.yinguobing.paidazi >/dev/null 2>&1 || true
$HDC shell "power-shell wakeup" >/dev/null 2>&1 || true
( timeout "${CAPTURE:-12}" $HDC shell "hilog" > "$OUT" 2>&1 & )
sleep 2
$HDC shell aa start -a EntryAbility -b com.yinguobing.paidazi 2>&1 | tail -1
sleep "${WAIT:-8}"
echo "=== PAIDAZI ($OUT)"
grep -E "PaidaziNative|PaidaziArk" "$OUT" | sed 's/.*PaidaziNative: //' | tail -"${LINES:-45}"
echo "=== EXIT"
grep -E "paidazi.*exit with signal|Paidazi Bevy app exited|PANIC" "$OUT" | tail -3 || true
$HDC shell "pidof com.yinguobing.paidazi" 2>&1 || true
