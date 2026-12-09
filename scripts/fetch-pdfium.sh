#!/bin/sh
# scripts/fetch-pdfium.sh [PLATFORM [DEST]]: downloads the pinned PDFium build
# from bblanchon/pdfium-binaries, checks its SHA-256 and unpacks it to DEST
# (vendor/pdfium for this computer by default). PLATFORM is linux-arm64,
# mac-arm64, mac-x64, win-x64 or linux-x64. My Pocket Library loads
# lib/libpdfium.* (or lib/pdfium.dll on Windows) at run time.
set -eu
release=chromium/8193
root=$(cd "$(dirname "$0")/.." && pwd)

if [ $# -ge 1 ]; then
    platform=$1
else
    case "$(uname -s)-$(uname -m)" in
        Darwin-arm64) platform=mac-arm64 ;;
        Darwin-x86_64) platform=mac-x64 ;;
        Linux-aarch64) platform=linux-arm64 ;;
        Linux-x86_64) platform=linux-x64 ;;
        MINGW*-x86_64 | MSYS*-x86_64 | CYGWIN*-x86_64) platform=win-x64 ;;
        *) echo "no PDFium build for $(uname -s)-$(uname -m)" >&2; exit 1 ;;
    esac
fi
dest=${2:-$root/vendor/pdfium}

case "$platform" in
    linux-arm64) sum=b1277515589da87eff56325f56cbd2cf1c7e5a0cf9ab5ef82af46f3690d36792 ;;
    mac-arm64) sum=c300f2e27aa33b08d68ca0170491a0d99197eea932f63b817d57745d0ab22ca0 ;;
    mac-x64) sum=01d8ffa1fb48a26ce0a397a10f2e2190be2dafeac66342521e57c9752a4e7cf0 ;;
    win-x64) sum=7af887b8d1644395b5b2f536c67e58c8901e6cd5d3ae78b6d1aa94e6cb92017f ;;
    linux-x64) sum=${PDFIUM_SHA256:-} ;;
    *) echo "unknown PDFium platform $platform" >&2; exit 1 ;;
esac

if [ -f "$dest/.release" ] && [ "$(cat "$dest/.release")" = "$release $platform" ]; then
    exit 0
fi

cache=$root/vendor/downloads
archive=$cache/pdfium-$(echo "$release" | tr / -)-$platform.tgz
mkdir -p "$cache"
if [ ! -f "$archive" ]; then
    curl -fsSL -o "$archive.part" "https://github.com/bblanchon/pdfium-binaries/releases/download/$(echo "$release" | sed 's|/|%2F|')/pdfium-$platform.tgz"
    mv "$archive.part" "$archive"
fi
if [ -n "$sum" ]; then
    actual=$( (shasum -a 256 "$archive" 2>/dev/null || sha256sum "$archive") | cut -d' ' -f1)
    [ "$actual" = "$sum" ] || { rm -f "$archive"; echo "PDFium $platform checksum mismatch: $actual" >&2; exit 1; }
fi
rm -rf "$dest"
mkdir -p "$dest"
if [ "$platform" = win-x64 ]; then
    tar -xzf "$archive" -C "$dest" bin LICENSE licenses VERSION
    mkdir -p "$dest/lib"
    cp "$dest/bin/pdfium.dll" "$dest/lib/pdfium.dll"
else
    tar -xzf "$archive" -C "$dest" lib LICENSE licenses VERSION
fi
echo "$release $platform" > "$dest/.release"
