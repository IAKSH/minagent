#!/usr/bin/env bash
# Build a Linux binary and package it as a tarball.
#
# Usage: bash scripts/package-linux.sh [--debug|--release]
# Default profile is release. The output name includes the build version:
#   dist-artifacts/minagent-<version>-linux-x86_64-<profile>.tar.gz
#
# If ./tools/sysroot (extracted Fedora -devel RPMs) exists it is used for
# pkg-config; otherwise system development packages must be installed.
set -euo pipefail

PROFILE="release"
for arg in "$@"; do
  case "$arg" in
    --debug) PROFILE="debug" ;;
    --release) PROFILE="release" ;;
    -h|--help)
      echo "Usage: bash scripts/package-linux.sh [--debug|--release]"
      exit 0
      ;;
    *)
      echo "unknown argument: $arg" >&2
      exit 1
      ;;
  esac
done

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

VERSION_CONFIG=".cache/build-version.json"
VERSION="$(node scripts/version.mjs --config-out "$VERSION_CONFIG")"
echo "building MinAgent $VERSION ($PROFILE, linux-x86_64)"

BUILD_ARGS=()
if [ "$PROFILE" = "debug" ]; then
  BUILD_ARGS+=(--debug)
fi

pnpm tauri build "${BUILD_ARGS[@]}" --no-bundle --config "$VERSION_CONFIG"

OUT="$ROOT/dist-artifacts/minagent-linux-x86_64"
rm -rf "$OUT"
mkdir -p "$OUT"
cp "$ROOT/target/$PROFILE/minagent" "$OUT/"
cp "$ROOT/packaging/linux/README-linux.md" "$OUT/README.md"
cp "$ROOT/packaging/linux/run.sh" "$OUT/"
cp "$ROOT/src-tauri/icons/128x128.png" "$OUT/icon.png"
chmod +x "$OUT/minagent" "$OUT/run.sh"

ARCHIVE="$ROOT/dist-artifacts/minagent-${VERSION}-linux-x86_64-${PROFILE}.tar.gz"
tar -czf "$ARCHIVE" -C "$ROOT/dist-artifacts" minagent-linux-x86_64
echo "built: $ARCHIVE"
sha256sum "$ARCHIVE"
