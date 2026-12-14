#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ABI="${1:-arm64-v8a}"
# shellcheck disable=SC1091
. "$ROOT/scripts/android-env.sh"
export CARGO_HOME="$ROOT/.cargo-home"

case "$ABI" in
  arm64-v8a)
    TARGET="aarch64-linux-android"
    CC_NAME="aarch64-linux-android24-clang"
    ABI_DIR="arm64-v8a"
    ;;
  armeabi-v7a)
    TARGET="armv7-linux-androideabi"
    CC_NAME="armv7a-linux-androideabi24-clang"
    ABI_DIR="armeabi-v7a"
    ;;
  x86_64)
    TARGET="x86_64-linux-android"
    CC_NAME="x86_64-linux-android24-clang"
    ABI_DIR="x86_64"
    ;;
  *)
    echo "unsupported ABI: $ABI (arm64-v8a | armeabi-v7a | x86_64)" >&2
    exit 1
    ;;
esac

TOOLCHAIN="$NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64"
CLANG="$TOOLCHAIN/bin/$CC_NAME"
if [ ! -x "$CLANG" ]; then
  echo "NDK clang not found: $CLANG" >&2
  exit 1
fi

TARGET_ENV="${TARGET//-/_}"
TARGET_UPPER="${TARGET^^}"
CARGO_TARGET_ENV="${TARGET_UPPER//-/_}"
export "CC_${TARGET_ENV}=$CLANG"
export "AR_${TARGET_ENV}=$TOOLCHAIN/bin/llvm-ar"
export "CARGO_TARGET_${CARGO_TARGET_ENV}_LINKER=$CLANG"
export RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=-Wl,-z,max-page-size=16384"

rustup target add "$TARGET" >/dev/null 2>&1 || true
cargo build --release --target "$TARGET" \
  --manifest-path "$ROOT/examples/plugins/native-hello/Cargo.toml"

OUT="$ROOT/examples/plugins/native-hello/native/android/$ABI_DIR"
mkdir -p "$OUT"
cp "$ROOT/target/$TARGET/release/libnative_hello.so" "$OUT/"
chmod 0444 "$OUT/libnative_hello.so"
echo "built: $OUT/libnative_hello.so"

