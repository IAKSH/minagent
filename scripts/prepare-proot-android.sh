#!/usr/bin/env bash
# 准备 Android arm64 的 PRoot 运行时文件。
#
# 以 APK 原生库（lib*.so）的形式打包 Termux 的 PRoot 5.1.107.105、loader、
# libtalloc 与 libandroid-shmem。Android 上非 root 的应用只能执行 APK native
# library 目录里的代码，所以不能把 proot 直接放进 files/ 目录执行。
# 所有下载都固定在带 SHA-256 的版本上；源文件均为 GPLv2/GPLv3 兼容的开源软件。
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CACHE="$ROOT/tools/proot-android"
OUT="$CACHE/out/arm64-v8a"
PATCHELF_VERSION="0.19.3"

PROOT_URL="https://packages.termux.dev/apt/termux-main/pool/main/p/proot/proot_5.1.107.105_aarch64.deb"
PROOT_SHA256="da329490a50b9708d3be17357013cb3cd1c20b84c1849b51d437cb19ea2b1439"
TALLOC_URL="https://packages.termux.dev/apt/termux-main/pool/main/libt/libtalloc/libtalloc_2.5.0_aarch64.deb"
TALLOC_SHA256="556591f43bb773ad8777e1a29522640866a55f95dab71914418b94a8c58ad5a7"
SHMEM_URL="https://packages.termux.dev/apt/termux-main/pool/main/liba/libandroid-shmem/libandroid-shmem_0.7_aarch64.deb"
SHMEM_SHA256="0da3a24d558b93c92bcf8d611e0826a99ff96e396b148e6cdf33b47c47c57ff6"
PATCHELF_URL="https://github.com/NixOS/patchelf/releases/download/${PATCHELF_VERSION}/patchelf-${PATCHELF_VERSION}-x86_64.tar.gz"
PATCHELF_SHA256="38861b171079e440b25ac86483284f690d0ee7921dba98b0c8fe04a9b0a11667"

if [ -f "$OUT/.ready" ] && [ "${PROOT_FORCE:-0}" != "1" ]; then
  READY=1
else
  READY=0
fi

download() {
  local url="$1" dest="$2" sha="$3"
  mkdir -p "$(dirname "$dest")"
  if [ -f "$dest" ] && echo "$sha  $dest" | sha256sum -c - >/dev/null 2>&1; then
    return 0
  fi
  curl -fL --retry 3 --connect-timeout 20 -o "$dest.part" "$url"
  echo "$sha  $dest.part" | sha256sum -c - >/dev/null
  mv "$dest.part" "$dest"
}

extract_deb() {
  local deb="$1" dest="$2"
  mkdir -p "$dest"
  if [ ! -f "$dest/.extracted" ]; then
    ar p "$deb" data.tar.xz | tar -xJ -C "$dest"
    touch "$dest/.extracted"
  fi
}

if [ "$READY" != "1" ]; then
  echo "[proot] downloading pinned Termux PRoot packages..."
  download "$PROOT_URL" "$CACHE/debs/proot.deb" "$PROOT_SHA256"
  download "$TALLOC_URL" "$CACHE/debs/libtalloc.deb" "$TALLOC_SHA256"
  download "$SHMEM_URL" "$CACHE/debs/libandroid-shmem.deb" "$SHMEM_SHA256"

  rm -rf "$CACHE/extract" "$OUT"
  mkdir -p "$CACHE/extract" "$OUT"
  extract_deb "$CACHE/debs/proot.deb" "$CACHE/extract/proot"
  extract_deb "$CACHE/debs/libtalloc.deb" "$CACHE/extract/libtalloc"
  extract_deb "$CACHE/debs/libandroid-shmem.deb" "$CACHE/extract/shmem"

  PREFIX="data/data/com.termux/files/usr"
  PROOT="$CACHE/extract/proot/$PREFIX/bin/proot"
  LOADER="$CACHE/extract/proot/$PREFIX/libexec/proot/loader"
  TALLOC="$CACHE/extract/libtalloc/$PREFIX/lib/libtalloc.so.2.5.0"
  SHMEM="$CACHE/extract/shmem/$PREFIX/lib/libandroid-shmem.so"

  if [ ! -f "$PROOT" ] || [ ! -f "$LOADER" ] || [ ! -f "$TALLOC" ] || [ ! -f "$SHMEM" ]; then
    echo "[proot] unexpected package layout" >&2
    exit 1
  fi

  cp "$PROOT" "$OUT/libproot.so"
  cp "$LOADER" "$OUT/libproot-loader.so"
  cp "$TALLOC" "$OUT/libtalloc.so"
  cp "$SHMEM" "$OUT/libandroid-shmem.so"

  if command -v patchelf >/dev/null 2>&1; then
    PATCH="$(command -v patchelf)"
  else
    if [ "$(uname -m)" != "x86_64" ]; then
      echo "[proot] patchelf is required on non-x86_64 build hosts" >&2
      exit 1
    fi
    download "$PATCHELF_URL" "$CACHE/patchelf.tar.gz" "$PATCHELF_SHA256"
    mkdir -p "$CACHE/patchelf"
    tar -xzf "$CACHE/patchelf.tar.gz" -C "$CACHE/patchelf"
    PATCH="$CACHE/patchelf/bin/patchelf"
  fi

  # Termux 的 proot RUNPATH 指向 $PREFIX/lib；改为原生库目录，并把符号链接名的
  # libtalloc.so.2 改成能作为 JNI lib 打包/加载的 libtalloc.so。patchelf 改写会
  # 追加段，显式固定 16 KB page size 以保持 Android 15+ 的 16 KB 页兼容。
  "$PATCH" --page-size 16384 --set-rpath '$ORIGIN' "$OUT/libproot.so"
  "$PATCH" --page-size 16384 --replace-needed libtalloc.so.2 libtalloc.so "$OUT/libproot.so"
  "$PATCH" --page-size 16384 --set-soname libtalloc.so "$OUT/libtalloc.so"
  "$PATCH" --page-size 16384 --set-soname libandroid-shmem.so "$OUT/libandroid-shmem.so"
  chmod 0755 "$OUT/libproot.so" "$OUT/libproot-loader.so" "$OUT/libtalloc.so" "$OUT/libandroid-shmem.so"

  if command -v readelf >/dev/null 2>&1; then
    for elf in "$OUT"/*.so; do
      while read -r align; do
        [ -n "$align" ] || continue
        if [ "$((align))" -lt 16384 ]; then
          echo "[proot] $elf is not 16 KB page compatible (LOAD align $align)" >&2
          exit 1
        fi
      done < <(LC_ALL=C readelf -lW "$elf" | awk '/^  LOAD/ {print $NF}' | sort -u)
    done
  fi

  echo "source: $PROOT_URL" > "$OUT/SOURCE.txt"
  echo "source: $TALLOC_URL" >> "$OUT/SOURCE.txt"
  echo "source: $SHMEM_URL" >> "$OUT/SOURCE.txt"
  touch "$OUT/.ready"
fi

if [ -d "$ROOT/src-tauri/gen/android" ]; then
  JNI="$ROOT/src-tauri/gen/android/app/src/main/jniLibs/arm64-v8a"
  mkdir -p "$JNI"
  cp "$OUT"/libproot.so "$OUT"/libproot-loader.so "$OUT"/libtalloc.so "$OUT"/libandroid-shmem.so "$JNI"/
  echo "[proot] installed native libs into $JNI"
else
  echo "[proot] cached in $OUT (Android project not generated yet)"
fi
