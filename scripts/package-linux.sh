#!/usr/bin/env bash
# Build a Linux release binary and package it as a tarball.
#
# If ./tools/sysroot (extracted Fedora -devel RPMs) exists it is used for
# pkg-config; otherwise system development packages must be installed.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
export CARGO_HOME="${CARGO_HOME:-$ROOT/.cargo-home}"

if [ -d "$ROOT/tools/sysroot/usr/lib64/pkgconfig" ]; then
  export SYSROOT="$ROOT/tools/sysroot"
  export PKG_CONFIG_PATH="$SYSROOT/usr/lib64/pkgconfig:$SYSROOT/usr/share/pkgconfig"
  export PKG_CONFIG_SYSROOT_DIR="$SYSROOT"
  export LIBRARY_PATH="${LIBRARY_PATH:-$SYSROOT/usr/lib64:$SYSROOT/usr/lib:/usr/lib64}"
  export LD_LIBRARY_PATH="${LD_LIBRARY_PATH:-$SYSROOT/usr/lib64:$SYSROOT/usr/lib:/usr/lib64}"
fi

pnpm tauri build --no-bundle

OUT="$ROOT/dist-artifacts/minagent-linux-x86_64"
rm -rf "$OUT"
mkdir -p "$OUT"
cp "$ROOT/target/release/minagent" "$OUT/"
cp "$ROOT/packaging/linux/README-linux.md" "$OUT/README.md"
cp "$ROOT/packaging/linux/run.sh" "$OUT/"
cp "$ROOT/src-tauri/icons/128x128.png" "$OUT/icon.png"
chmod +x "$OUT/minagent" "$OUT/run.sh"

tar -czf "$ROOT/dist-artifacts/minagent-linux-x86_64.tar.gz" -C "$ROOT/dist-artifacts" minagent-linux-x86_64
echo "built: $ROOT/dist-artifacts/minagent-linux-x86_64.tar.gz"

