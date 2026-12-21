#!/usr/bin/env bash
# Build a Windows x86_64 package.
#
# On Windows: native build with Git Bash + MSVC (PowerShell for the archive).
# On Linux x86_64: cross-compile with cargo-xwin and system NSIS.
#
# Usage: bash scripts/package-windows.sh [--debug|--release] [--portable]
# Default profile is release. --portable skips the NSIS installer and only
# produces the portable zip. Outputs:
#   dist-artifacts/minagent-<version>-windows-x86_64-<profile>-setup.exe
#   dist-artifacts/minagent-<version>-windows-x86_64-<profile>-portable.zip
#
# The installer is unsigned (--no-sign), so Windows may show a SmartScreen warning.
set -euo pipefail

PROFILE="release"
PORTABLE_ONLY=false
for arg in "$@"; do
  case "$arg" in
    --debug) PROFILE="debug" ;;
    --release) PROFILE="release" ;;
    --portable) PORTABLE_ONLY=true ;;
    -h|--help)
      echo "Usage: bash scripts/package-windows.sh [--debug|--release] [--portable]"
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

HOST_OS="$(uname -s)"
case "$HOST_OS" in
  Linux)
    CROSS=true
    ;;
  MINGW*|MSYS*|CYGWIN*)
    CROSS=false
    ;;
  *)
    echo "unsupported build host: $HOST_OS (use Linux x86_64 or Windows Git Bash)" >&2
    exit 1
    ;;
esac

if [ "$CROSS" = false ] && ! command -v powershell.exe >/dev/null 2>&1; then
  echo "native Windows packaging needs Git Bash + PowerShell" >&2
  exit 1
fi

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
if [ "$PORTABLE_ONLY" = true ]; then
  echo "building MinAgent $VERSION ($PROFILE, windows-x86_64, portable)"
else
  echo "building MinAgent $VERSION ($PROFILE, windows-x86_64)"
fi

BUILD_ARGS=()
if [ "$PROFILE" = "debug" ]; then
  BUILD_ARGS+=(--debug)
fi

if [ "$CROSS" = true ]; then
  has_windows_std() {
    local libdir
    libdir="$(rustc --print target-libdir --target x86_64-pc-windows-msvc 2>/dev/null || true)"
    [ -n "$libdir" ] && compgen -G "$libdir/libstd-*.rlib" >/dev/null
  }

  # Prefer the system Rust toolchain; only fall back to the repo-local one when
  # the Windows target is not installed globally.
  if ! has_windows_std && [ -d "$ROOT/tools/rustup" ] && [ -x "$ROOT/tools/cargo/bin/rustc" ]; then
    export RUSTUP_HOME="${RUSTUP_HOME:-$ROOT/tools/rustup}"
    export CARGO_HOME="${CARGO_HOME:-$ROOT/.cargo-home}"
    export PATH="$ROOT/tools/cargo/bin:$PATH"
    hash -r
  fi
  if ! has_windows_std; then
    echo "Rust target x86_64-pc-windows-msvc is missing. Install it with: rustup target add x86_64-pc-windows-msvc" >&2
    exit 1
  fi

  if ! command -v cargo-xwin >/dev/null 2>&1; then
    if [ -x "$ROOT/.cargo-home/bin/cargo-xwin" ]; then
      export PATH="$ROOT/.cargo-home/bin:$PATH"
      hash -r
    else
      echo "cargo-xwin not found. Install it with: cargo install --locked cargo-xwin" >&2
      exit 1
    fi
  fi

  if [ -z "${XWIN_CACHE_DIR:-}" ] && [ -d "$ROOT/.cache/xwin" ]; then
    export XWIN_CACHE_DIR="$ROOT/.cache/xwin"
  fi

  for tool in cargo rustc cargo-xwin clang-cl lld-link llvm-lib llvm-rc llvm-mt; do
    if ! command -v "$tool" >/dev/null 2>&1; then
      echo "required tool not found in PATH: $tool" >&2
      exit 1
    fi
  done

  if [ "$PORTABLE_ONLY" = false ]; then
    if [ -n "${NSIS_PATH:-}" ]; then
      MAKENSIS="$NSIS_PATH/makensis"
    else
      MAKENSIS="$(command -v makensis || true)"
    fi
    if [ -z "$MAKENSIS" ] || [ ! -x "$MAKENSIS" ]; then
      echo "makensis not found. Install system NSIS (Fedora: mingw32-nsis mingw64-nsis mingw-nsis-base)." >&2
      exit 1
    fi
    if ! "$MAKENSIS" -VERSION >/dev/null 2>&1; then
      echo "makensis cannot start; install both default 32-bit stubs and amd64 stubs (Fedora: mingw32-nsis mingw64-nsis mingw-nsis-base)." >&2
      exit 1
    fi
    NSIS_DIR="${NSIS_PATH:-$(
      "$MAKENSIS" -HDRINFO 2>/dev/null |
        tr ',' '\n' |
        sed -n 's/^[[:space:]]*NSISDIR=//p' |
        head -n1
    )}"
    if [ -n "$NSIS_DIR" ] && [ ! -f "$NSIS_DIR/Stubs/zlib-amd64-unicode" ]; then
      echo "NSIS is missing amd64 stubs; install a compatible 64-bit NSIS distribution." >&2
      exit 1
    fi
  fi

  BUILD_ARGS+=(--runner cargo-xwin --target x86_64-pc-windows-msvc)
  TARGET_DIR="$ROOT/target/x86_64-pc-windows-msvc"
else
  TARGET_DIR="$ROOT/target"
fi

if [ "$PORTABLE_ONLY" = true ]; then
  BUILD_ARGS+=(--no-bundle)
else
  BUILD_ARGS+=(--bundles nsis --no-sign)
  # 清除上次构建的 NSIS 安装包，避免按通配符找到多个文件。
  rm -f "$TARGET_DIR/$PROFILE/bundle/nsis"/MinAgent_*_x64-setup.exe
fi

"${PNPM[@]}" tauri build "${BUILD_ARGS[@]}" --config "$VERSION_CONFIG"

EXE="$TARGET_DIR/$PROFILE/minagent.exe"
if [ ! -f "$EXE" ]; then
  echo "built executable not found: $EXE" >&2
  exit 1
fi

SETUP_FILES=()
if [ "$PORTABLE_ONLY" = false ]; then
  shopt -s nullglob
  SETUP_FILES=("$TARGET_DIR/$PROFILE/bundle/nsis"/MinAgent_*_x64-setup.exe)
  shopt -u nullglob
  if [ "${#SETUP_FILES[@]}" -ne 1 ]; then
    echo "expected exactly one NSIS installer in ${TARGET_DIR#$ROOT/}/$PROFILE/bundle/nsis, found ${#SETUP_FILES[@]}" >&2
    exit 1
  fi
fi

OUT="$ROOT/dist-artifacts/minagent-windows-x86_64"
rm -rf "$OUT"
mkdir -p "$OUT"
cp "$EXE" "$OUT/"
cp "$ROOT/packaging/windows/README-windows.md" "$OUT/README.md"

SETUP_OUT=""
if [ "$PORTABLE_ONLY" = false ]; then
  SETUP_OUT="$ROOT/dist-artifacts/minagent-${VERSION}-windows-x86_64-${PROFILE}-setup.exe"
  cp "${SETUP_FILES[0]}" "$SETUP_OUT"
fi

ZIP_NAME="minagent-${VERSION}-windows-x86_64-${PROFILE}-portable.zip"
ZIP_OUT="$ROOT/dist-artifacts/$ZIP_NAME"
rm -f "$ZIP_OUT"
if [ "$CROSS" = true ]; then
  if ! command -v zip >/dev/null 2>&1; then
    echo "zip not found in PATH" >&2
    exit 1
  fi
  (cd "$ROOT/dist-artifacts" && zip -qr "$ZIP_NAME" minagent-windows-x86_64)
else
  # 在仓库根目录运行 PowerShell，用相对路径避免 Git Bash 的 POSIX 路径转换问题。
  powershell.exe -NoProfile -Command \
    "Compress-Archive -Path 'dist-artifacts/minagent-windows-x86_64' -DestinationPath 'dist-artifacts/$ZIP_NAME' -Force"
fi

if [ "$PORTABLE_ONLY" = false ]; then
  echo "built: $SETUP_OUT"
  sha256sum "$SETUP_OUT"
fi
echo "built: $ZIP_OUT"
sha256sum "$ZIP_OUT"
