#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export CARGO_HOME="${CARGO_HOME:-$ROOT/.cargo-home}"
PLUGIN_DIR="$ROOT/examples/plugins/native-hello"

cargo build --release --manifest-path "$PLUGIN_DIR/Cargo.toml"

case "$(uname -m)" in
  x86_64|aarch64) ARCH="$(uname -m)" ;;
  armv7l|armv8l) ARCH="armv7" ;;
  *) ARCH="$(uname -m)" ;;
esac

OUT="$PLUGIN_DIR/native/linux/$ARCH"
mkdir -p "$OUT"
cp "$ROOT/target/release/libnative_hello.so" "$OUT/"
echo "built: $OUT/libnative_hello.so"

