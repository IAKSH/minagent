#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PLUGIN="${1:-$ROOT/examples/plugins/native-hello}"
NAME="$(basename "$PLUGIN")"
DEST="${XDG_CONFIG_HOME:-$HOME/.config}/dev.minagent.app/plugins/$NAME"

if [ ! -f "$PLUGIN/plugin.json" ]; then
  echo "not a plugin directory: $PLUGIN" >&2
  exit 1
fi

rm -rf "$DEST"
mkdir -p "$DEST"
cp "$PLUGIN/plugin.json" "$DEST/"
if [ -f "$PLUGIN/index.js" ]; then
  cp "$PLUGIN/index.js" "$DEST/"
fi
if [ -d "$PLUGIN/native" ]; then
  cp -r "$PLUGIN/native" "$DEST/"
fi
if [ -d "$PLUGIN/skills" ]; then
  cp -r "$PLUGIN/skills" "$DEST/"
fi

echo "installed plugin to: $DEST"
echo "restart MinAgent to load it"

