#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PLUGIN="${1:-$ROOT/examples/plugins/native-hello}"
NAME="$(basename "$PLUGIN")"
PKG="${MINAGENT_PACKAGE:-dev.minagent.app}"

if ! command -v adb >/dev/null 2>&1; then
  echo "adb not found; install android-tools or use Android Studio platform-tools" >&2
  exit 1
fi

adb push "$PLUGIN" "/data/local/tmp/$NAME"
adb shell run-as "$PKG" mkdir -p files/plugins
adb shell run-as "$PKG" rm -rf "files/plugins/$NAME"
adb shell run-as "$PKG" cp -r "/data/local/tmp/$NAME" "files/plugins/$NAME"
adb shell run-as "$PKG" chmod -R u+rw "files/plugins/$NAME" || true

echo "installed $NAME to $PKG/files/plugins/$NAME"
echo "if the app shows a different plugin directory in Settings, copy there instead (debug builds only)."

