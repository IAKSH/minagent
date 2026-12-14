#!/usr/bin/env bash
# Usage: . scripts/android-env.sh [sdk-root]
# Exports JAVA_HOME / ANDROID_HOME / NDK_HOME / GRADLE_USER_HOME for Tauri Android builds.
# Safe to source; does not change files.

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

export ANDROID_HOME="${1:-${ANDROID_HOME:-$ROOT/tools/android-sdk}}"
export JAVA_HOME="${JAVA_HOME:-$ROOT/tools/jdk}"
export ANDROID_USER_HOME="${ANDROID_USER_HOME:-$ROOT/tools/android-user-home}"
unset ANDROID_SDK_HOME 2>/dev/null || true
mkdir -p "$ANDROID_USER_HOME"
if [ -z "${NDK_HOME:-}" ]; then
  NDK_HOME="$(ls -d "$ANDROID_HOME"/ndk/* 2>/dev/null | sort -V | tail -n1 || true)"
fi
export NDK_HOME
if [ -x "$ROOT/tools/cargo/bin/rustup" ]; then
  export RUSTUP_HOME="${RUSTUP_HOME:-$ROOT/tools/rustup}"
  export CARGO_HOME="${CARGO_HOME:-$ROOT/.cargo-home}"
  export PATH="$ROOT/tools/cargo/bin:$PATH"
else
  export CARGO_HOME="${CARGO_HOME:-$ROOT/.cargo-home}"
fi
export GRADLE_USER_HOME="${GRADLE_USER_HOME:-$ROOT/tools/gradle}"
export PATH="$JAVA_HOME/bin:$ANDROID_HOME/platform-tools:$ANDROID_HOME/cmdline-tools/latest/bin:$ROOT/tools/cargo/bin:$PATH"

echo "JAVA_HOME=$JAVA_HOME"
echo "ANDROID_HOME=$ANDROID_HOME"
echo "NDK_HOME=${NDK_HOME:-<missing>}"
echo "GRADLE_USER_HOME=$GRADLE_USER_HOME"

if [ ! -x "$JAVA_HOME/bin/java" ]; then
  echo "warning: java not found at $JAVA_HOME/bin/java" >&2
fi
if [ ! -d "$ANDROID_HOME/platforms/android-37" ]; then
  echo "warning: Android SDK platform 37 not installed" >&2
fi
if [ ! -d "$NDK_HOME" ]; then
  echo "warning: NDK not found" >&2
fi

