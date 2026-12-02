#!/bin/sh
# scripts/package.sh [TARGET]: builds My Pocket Library for aarch64 Gizlet OS and writes
# dist/io.gizlet.shelf-<version>-aarch64-unknown-linux-gnu-lite.gzl, with the
# app folder beside it in dist/shelf.
#
# Needs Python 3.11+ (or uv, or PYTHON naming one), zig, the Rust target
# aarch64-unknown-linux-gnu and Gizlet runtime 1's libraylib.so: set
# GIZLET_RAYLIB_LIB to the folder holding it. gizlet/os builds it with
# `bazel build --config=r36s //runtime:raylib`. PDFium is downloaded by
# scripts/fetch-pdfium.sh.
#
# Adapted from Overeaten (https://github.com/gizlet/overeaten), MIT License.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
target=aarch64-unknown-linux-gnu
if [ $# -gt 0 ] && [ "$1" != "$target" ]; then
    echo "My Pocket Library is packaged for $target only: it plays through Gizlet runtime 1's GStreamer" >&2
    exit 1
fi
out=$root/dist/shelf

: "${GIZLET_RAYLIB_LIB:?set GIZLET_RAYLIB_LIB to the folder holding runtime 1 libraylib.so}"
[ -f "$GIZLET_RAYLIB_LIB/libraylib.so" ] || { echo "no libraylib.so in $GIZLET_RAYLIB_LIB" >&2; exit 1; }

if [ -n "${PYTHON:-}" ]; then
    python=$PYTHON
elif python3 -c 'import tomllib' 2>/dev/null; then
    python=python3
elif command -v uv >/dev/null; then
    python="uv run --no-project --python 3.12 python"
else
    echo "packaging needs Python 3.11 or newer; set PYTHON" >&2
    exit 1
fi

# bindgen reads raylib.h for the device: give it zig's glibc headers.
zig_lib=$(zig env | sed -n -e 's/.*\.lib_dir = "\(.*\)".*/\1/p' -e 's/.*"lib_dir": *"\([^"]*\)".*/\1/p')
inc=$zig_lib/libc/include
[ -d "$inc/generic-glibc" ] || { echo "zig's glibc headers are missing under $inc" >&2; exit 1; }
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER="$root/scripts/zig-cc"
export CC_aarch64_unknown_linux_gnu="$root/scripts/zig-cc"
export AR_aarch64_unknown_linux_gnu="zig ar"
export BINDGEN_EXTRA_CLANG_ARGS_aarch64_unknown_linux_gnu="-isystem $inc/aarch64-linux-gnu -isystem $inc/generic-glibc -isystem $inc/any-linux-any"

cd "$root"
cargo build --release --locked --target "$target" --features gizlet-os
sh scripts/fetch-pdfium.sh linux-arm64 "$root/vendor/pdfium-linux-arm64"

rm -rf "$out"
mkdir -p "$out/bin" "$out/lib" "$out/assets/fonts" "$out/licenses/pdfium"
cp "target/$target/release/shelf" "$out/bin/shelf"
cp vendor/pdfium-linux-arm64/lib/libpdfium.so "$out/lib/"
cp assets/fonts/*.ttf "$out/assets/fonts/"
cp LICENSE "$out/licenses/shelf-MIT.txt"
cp NOTICE.md "$out/licenses/NOTICE.md"
cp assets/fonts/Inter-OFL.txt assets/fonts/SpaceGrotesk-OFL.txt assets/fonts/DroidSansFallback-LICENSE.txt "$out/licenses/"
cp vendor/pdfium-linux-arm64/LICENSE "$out/licenses/pdfium/LICENSE"
cp vendor/pdfium-linux-arm64/licenses/* "$out/licenses/pdfium/"
$python scripts/pack.py "$out" "$target"
