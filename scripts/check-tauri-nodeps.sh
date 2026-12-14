#!/usr/bin/env bash
# Best-effort compile check of the Tauri layer on machines without GTK/WebKit
# development packages. The generated pkg-config files only satisfy build
# scripts; `cargo check` does not link, so this cannot produce a runnable app.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SHIM="$ROOT/.cache/pkgconfig-shim"
rm -rf "$SHIM"
mkdir -p "$SHIM"

write_pc() {
  local name="$1" version="$2" lib="${1%%-*}"
  cat > "$SHIM/$name.pc" <<EOF
prefix=/usr
exec_prefix=\${prefix}
libdir=/usr/lib64
includedir=/usr/include

Name: $name
Description: local pkg-config shim for cargo check
Version: $version
Libs: -L\${libdir} -l$lib
Cflags: -I\${includedir}
EOF
}

for spec in \
  "glib-2.0:2.80.0" \
  "gobject-2.0:2.80.0" \
  "gio-2.0:2.80.0" \
  "gmodule-2.0:2.80.0" \
  "gthread-2.0:2.80.0" \
  "cairo:1.18.2" \
  "cairo-gobject:1.18.2" \
  "pango:1.54.0" \
  "pangocairo:1.54.0" \
  "harfbuzz:10.0.0" \
  "atk:2.54.0" \
  "gdk-pixbuf-2.0:2.42.12" \
  "gdk-3.0:3.24.50" \
  "gdk-x11-3.0:3.24.50" \
  "gdk-wayland-3.0:3.24.50" \
  "wayland-client:1.23.0" \
  "xkbcommon:1.7.0" \
  "gtk+-3.0:3.24.50" \
  "webkit2gtk-4.1:2.48.0" \
  "javascriptcoregtk-4.1:2.48.0" \
  "libsoup-3.0:3.4.4" \
  "librsvg-2.0:2.59.0" \
  "dbus-1:1.14.10" \
  "libsoup-2.4:2.74.3" \
  "webkit2gtk-4.0:2.48.0" \
  ; do
  write_pc "${spec%%:*}" "${spec##*:}"
done

export PKG_CONFIG_PATH="$SHIM"
export CARGO_HOME="${CARGO_HOME:-$ROOT/.cargo-home}"
cd "$ROOT"
cargo check -p minagent "$@"

