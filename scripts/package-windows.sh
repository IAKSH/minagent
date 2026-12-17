#!/usr/bin/env bash
# Build a Windows x86_64 package natively on Windows (Git Bash + MSVC toolchain).
#
# Usage: bash scripts/package-windows.sh [--debug|--release]
# Default profile is release. Outputs:
#   dist-artifacts/minagent-<version>-windows-x86_64-<profile>-setup.exe
#   dist-artifacts/minagent-<version>-windows-x86_64-<profile>-portable.zip
#
# The installer is unsigned (--no-sign), so Windows may show a SmartScreen warning.
set -euo pipefail

PROFILE="release"
for arg in "$@"; do
  case "$arg" in
    --debug) PROFILE="debug" ;;
    --release) PROFILE="release" ;;
    -h|--help)
      echo "Usage: bash scripts/package-windows.sh [--debug|--release]"
      exit 0
      ;;
    *)
      echo "unknown argument: $arg" >&2
      exit 1
      ;;
  esac
done

if ! command -v powershell.exe >/dev/null 2>&1; then
  echo "scripts/package-windows.sh 需要在 Windows 上运行（Git Bash + PowerShell）" >&2
  exit 1
fi

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

if command -v pnpm >/dev/null 2>&1; then
  PNPM=(pnpm)
elif command -v pnpm.cmd >/dev/null 2>&1; then
  PNPM=(pnpm.cmd)
else
  echo "pnpm not found in PATH" >&2
  exit 1
fi

VERSION_CONFIG=".cache/build-version.json"
VERSION="$(node scripts/version.mjs --config-out "$VERSION_CONFIG")"
echo "building MinAgent $VERSION ($PROFILE, windows-x86_64)"

# 清除上次构建的 NSIS 安装包，避免按通配符找到多个文件。
rm -f "$ROOT/target/$PROFILE/bundle/nsis"/MinAgent_*_x64-setup.exe

BUILD_ARGS=()
if [ "$PROFILE" = "debug" ]; then
  BUILD_ARGS+=(--debug)
fi

"${PNPM[@]}" tauri build "${BUILD_ARGS[@]}" --bundles nsis --no-sign --config "$VERSION_CONFIG"

EXE="$ROOT/target/$PROFILE/minagent.exe"
if [ ! -f "$EXE" ]; then
  echo "built executable not found: $EXE" >&2
  exit 1
fi

shopt -s nullglob
SETUP_FILES=("$ROOT/target/$PROFILE/bundle/nsis"/MinAgent_*_x64-setup.exe)
shopt -u nullglob
if [ "${#SETUP_FILES[@]}" -ne 1 ]; then
  echo "expected exactly one NSIS installer in target/$PROFILE/bundle/nsis, found ${#SETUP_FILES[@]}" >&2
  exit 1
fi

OUT="$ROOT/dist-artifacts/minagent-windows-x86_64"
rm -rf "$OUT"
mkdir -p "$OUT"
cp "$EXE" "$OUT/"
cp "$ROOT/packaging/windows/README-windows.md" "$OUT/README.md"

SETUP_OUT="$ROOT/dist-artifacts/minagent-${VERSION}-windows-x86_64-${PROFILE}-setup.exe"
cp "${SETUP_FILES[0]}" "$SETUP_OUT"

ZIP_NAME="minagent-${VERSION}-windows-x86_64-${PROFILE}-portable.zip"
ZIP_OUT="$ROOT/dist-artifacts/$ZIP_NAME"
rm -f "$ZIP_OUT"
# 在仓库根目录运行 PowerShell，用相对路径避免 Git Bash 的 POSIX 路径转换问题。
powershell.exe -NoProfile -Command \
  "Compress-Archive -Path 'dist-artifacts/minagent-windows-x86_64' -DestinationPath 'dist-artifacts/$ZIP_NAME' -Force"

echo "built: $SETUP_OUT"
sha256sum "$SETUP_OUT"
echo "built: $ZIP_OUT"
sha256sum "$ZIP_OUT"
