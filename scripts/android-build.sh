#!/usr/bin/env bash
# 构建 64 位 Android debug APK（arm64-v8a + x86_64；补丁生成工程 -> 本地工具链 -> 前端/Rust 交叉编译）。
# 产物：dist-artifacts/minagent-<version>-android-universal-debug.apk
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

# shellcheck disable=SC1091
. scripts/android-env.sh

VERSION_CONFIG=".cache/build-version.json"
VERSION="$(node scripts/version.mjs --config-out "$VERSION_CONFIG")"
echo "building MinAgent $VERSION (android-universal64-debug)"

if [ ! -d src-tauri/gen/android ]; then
  CI=true pnpm tauri android init --config "$VERSION_CONFIG"
fi
bash scripts/patch-android.sh
bash scripts/prepare-proot-android.sh

export CI=true
export CARGO_PROFILE_DEV_DEBUG=0
export CARGO_PROFILE_DEV_STRIP=debuginfo

# 只构建 64 位 ABI；32 位目标（armv7 / i686）不再进入安装包。
ANDROID_TARGETS=(aarch64 x86_64)
CI=true pnpm tauri android build --debug --apk \
  --config "$VERSION_CONFIG" \
  --target "${ANDROID_TARGETS[@]}" \
  "$@"

APK="src-tauri/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk"
OUT="dist-artifacts/minagent-${VERSION}-android-universal-debug.apk"
mkdir -p dist-artifacts
cp "$APK" "$OUT"
ls -la "$OUT"
sha256sum "$OUT"
