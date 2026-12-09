#!/bin/sh
# scripts/package.sh [TARGET...]: builds My Pocket Library for each target,
# assembles its app folder in dist/shelf-<TARGET> and writes its .gzl to dist/.
# With no target it builds the Gizlet OS package, aarch64-unknown-linux-gnu.
#
# Every target needs Python 3.11+ (or uv, or PYTHON naming one):
# - aarch64-unknown-linux-gnu (Gizlet OS): zig, the Rust target, and Gizlet
#   runtime 1's libraylib.so. Set GIZLET_RAYLIB_LIB to the folder holding it;
#   gizlet/os builds it with `bazel build --config=r36s //runtime:raylib`.
# - x86_64-pc-windows-msvc: Windows with Visual Studio's C++ tools, CMake and
#   LLVM (libclang). Playback uses Windows Media Foundation natively.
# - aarch64-apple-darwin, x86_64-apple-darwin: macOS, CMake and the Rust
#   targets. Playback uses AVFoundation natively.
# PDFium for each target is downloaded by scripts/fetch-pdfium.sh.
#
# Adapted from Overeaten (https://github.com/gizlet/overeaten) and Models Viewer
# (https://github.com/gizlet/models-viewer), MIT License.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
target_dir=${CARGO_TARGET_DIR:-target}
[ $# -gt 0 ] || set -- aarch64-unknown-linux-gnu

fail() {
    echo "$1" >&2
    exit 1
}

if [ -n "${PYTHON:-}" ]; then
    python=$PYTHON
elif python3 -c 'import tomllib' 2>/dev/null; then
    python=python3
elif command -v uv >/dev/null; then
    python="uv run --no-project --python 3.12 python"
else
    fail "packaging needs Python 3.11 or newer; set PYTHON"
fi

host=$(uname -s)
for target in "$@"; do
    case "$target" in
        aarch64-unknown-linux-gnu)
            : "${GIZLET_RAYLIB_LIB:?set GIZLET_RAYLIB_LIB to the folder holding runtime 1 libraylib.so}"
            [ -f "$GIZLET_RAYLIB_LIB/libraylib.so" ] || fail "no libraylib.so in $GIZLET_RAYLIB_LIB"
            ;;
        x86_64-pc-windows-msvc)
            case "$host" in
                MINGW* | MSYS* | CYGWIN*) ;;
                *) fail "$target packages build only on Windows; CI builds them on windows-2025" ;;
            esac
            ;;
        aarch64-apple-darwin | x86_64-apple-darwin)
            [ "$host" = Darwin ] || fail "$target packages build only on macOS; CI builds them on macos-26"
            ;;
        *) fail "gizlet.toml declares no package for $target" ;;
    esac
done

version=$($python -c 'import tomllib; print(tomllib.load(open("gizlet.toml", "rb"))["version"], end="")')

for target in "$@"; do
    exe=shelf
    case "$target" in
        aarch64-unknown-linux-gnu)
            pdfium_plat=linux-arm64
            pdfium_lib=libpdfium.so
            # bindgen reads raylib.h for the device: give it zig's glibc headers.
            zig_lib=$(zig env | sed -n -e 's/.*\.lib_dir = "\(.*\)".*/\1/p' -e 's/.*"lib_dir": *"\([^"]*\)".*/\1/p')
            inc=$zig_lib/libc/include
            [ -d "$inc/generic-glibc" ] || fail "zig's glibc headers are missing under $inc"
            CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER="$root/scripts/zig-cc" \
                CC_aarch64_unknown_linux_gnu="$root/scripts/zig-cc" \
                AR_aarch64_unknown_linux_gnu="zig ar" \
                BINDGEN_EXTRA_CLANG_ARGS_aarch64_unknown_linux_gnu="-isystem $inc/aarch64-linux-gnu -isystem $inc/generic-glibc -isystem $inc/any-linux-any" \
                GIZLET_APP_VERSION="$version" \
                cargo build --release --locked --target "$target" --features gizlet-os
            ;;
        x86_64-pc-windows-msvc)
            exe=shelf.exe
            pdfium_plat=win-x64
            pdfium_lib=pdfium.dll
            GIZLET_APP_VERSION="$version" cargo build --release --locked --target "$target"
            ;;
        aarch64-apple-darwin)
            pdfium_plat=mac-arm64
            pdfium_lib=libpdfium.dylib
            GIZLET_APP_VERSION="$version" cargo build --release --locked --target "$target"
            ;;
        x86_64-apple-darwin)
            pdfium_plat=mac-x64
            pdfium_lib=libpdfium.dylib
            GIZLET_APP_VERSION="$version" cargo build --release --locked --target "$target"
            ;;
    esac

    pdfium_dir="$root/vendor/pdfium-$pdfium_plat"
    sh scripts/fetch-pdfium.sh "$pdfium_plat" "$pdfium_dir"

    out="$root/dist/shelf-$target"
    rm -rf "$out"
    mkdir -p "$out/bin" "$out/lib" "$out/licenses/pdfium"
    cp "$target_dir/$target/release/$exe" "$out/bin/$exe"
    cp "$pdfium_dir/lib/$pdfium_lib" "$out/lib/$pdfium_lib"
    cp LICENSE "$out/licenses/shelf-MIT.txt"
    cp NOTICE.md "$out/licenses/NOTICE.md"
    cp assets/fonts/Inter-OFL.txt assets/fonts/SpaceGrotesk-OFL.txt assets/fonts/DroidSansFallback-LICENSE.txt "$out/licenses/"
    rayui_dir=$(cargo metadata --locked --format-version 1 --filter-platform "$target" |
        $python -c 'import json, pathlib, sys; print(next(pathlib.Path(p["manifest_path"]).parent.as_posix() for p in json.load(sys.stdin)["packages"] if p["name"] == "rayui"))')
    cp "$rayui_dir/LICENSE" "$out/licenses/rayui-MIT.txt"
    input_dir=$(cargo metadata --locked --format-version 1 --filter-platform "$target" |
        $python -c 'import json, pathlib, sys; print(next(pathlib.Path(p["manifest_path"]).parent.as_posix() for p in json.load(sys.stdin)["packages"] if p["name"] == "gizlet-device-input"))')
    cp "$input_dir/LICENSE" "$out/licenses/gizlet-device-input-MIT.txt"
    cp "$pdfium_dir/LICENSE" "$out/licenses/pdfium/LICENSE"
    cp "$pdfium_dir"/licenses/* "$out/licenses/pdfium/"
    $python scripts/pack.py "$out" "$target"
done
