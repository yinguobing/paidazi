#!/usr/bin/env bash
# Build the HarmonyOS host with the OHOS NDK as linker and C compiler.
set -euo pipefail
OHOS_SDK="${OHOS_SDK:-/home/robin/harmonyos/command-line-tools/sdk/default/openharmony}"
NDK="$OHOS_SDK/native"
BIN="$NDK/llvm/bin"
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_OHOS_LINKER="$BIN/aarch64-unknown-linux-ohos-clang"
export CC_aarch64_unknown_linux_ohos="$BIN/aarch64-unknown-linux-ohos-clang"
export CXX_aarch64_unknown_linux_ohos="$BIN/aarch64-unknown-linux-ohos-clang++"
export AR_aarch64_unknown_linux_ohos="$BIN/llvm-ar"
export RANLIB_aarch64_unknown_linux_ohos="$BIN/llvm-ranlib"
export CFLAGS_aarch64_unknown_linux_ohos="--sysroot=$NDK/sysroot"
export CXXFLAGS_aarch64_unknown_linux_ohos="--sysroot=$NDK/sysroot"
# Keep the target directory shared with other worktrees when asked.
cd "$(dirname "$0")"
exec cargo "$@" --target aarch64-unknown-linux-ohos
