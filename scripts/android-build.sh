#!/usr/bin/env bash
# 构建 Android debug APK（补丁生成工程 -> 本地工具链 -> 前端/Rust 交叉编译）。
# 产物：dist-artifacts/minagent-android-debug.apk
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

if [ ! -d src-tauri/gen/android ]; then
  CI=true pnpm tauri android init
fi
bash scripts/patch-android.sh
bash scripts/prepare-proot-android.sh

# shellcheck disable=SC1091
. scripts/android-env.sh
export CI=true
export CARGO_PROFILE_DEV_DEBUG=0
export CARGO_PROFILE_DEV_STRIP=debuginfo

CI=true pnpm tauri android build --debug --apk "$@"

APK="src-tauri/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk"
mkdir -p dist-artifacts
cp "$APK" dist-artifacts/minagent-android-debug.apk
ls -la dist-artifacts/minagent-android-debug.apk
sha256sum dist-artifacts/minagent-android-debug.apk
