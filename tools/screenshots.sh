#!/bin/sh
# tools/screenshots.sh: captures the Store screenshots from a desktop build,
# with the generated sample library and the Chinese UI, into store/screenshots.
# Needs GStreamer and the PDFium of scripts/fetch-pdfium.sh.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
[ -d samples/library ] || python3 tools/make-samples.py
sh scripts/fetch-pdfium.sh
cargo build --locked
save=$(mktemp -d "${TMPDIR:-/tmp}/shelf-shots.XXXXXX")
out=store/screenshots
mkdir -p "$out"
shot() {
    SHELF_TF2="$root/samples/library" GIZLET_SAVE_DIR="$save" GIZLET_LANG=zh-CN \
        SHELF_SCRIPT="$2" SHELF_CAPTURE="$out/$1.png" ./target/debug/shelf
}
shot shelf "A A wait:1"
shot reader "A A Right A wait:1 Right"
shot listen "Right Right A A A Y wait:0.3"
shot unlock "A A Right Y wait:6.5 B"
shot recent "R wait:0.5"
shot settings "R R Down Down Down Down"
echo "$out"
