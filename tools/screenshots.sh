#!/bin/sh
# tools/screenshots.sh: captures the Store screenshots at 1024×768 from a
# desktop build, with the generated sample library and the Chinese UI, into
# store/screenshots. Runs in the background without taking focus.
set -eu
# Keep fixtures in the temporary profile even when launched from Gizlet.
unset GIZLET_SHARED_DIR GIZLET_BROKER
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
[ -d samples/library ] || python3 tools/make-samples.py
sh scripts/fetch-pdfium.sh
cargo build --locked
save=$(mktemp -d "${TMPDIR:-/tmp}/shelf-shots.XXXXXX")
trap 'rm -rf "$save"' EXIT
ln -s "$root/samples/library" "$save/library"
out=store/screenshots
mkdir -p "$out"
shot() {
    GIZLET_SAVE_DIR="$save" GIZLET_LANG=zh-CN \
        SHELF_WINDOW=1024x768 SHELF_SCRIPT="$2" SHELF_CAPTURE="$out/$1.png" ./target/debug/shelf
}
# Folders in natural order on home:
# 0=Continue, 1=Picture books, 2=Songs, 3=Stories, 4=Textbooks, 5=Videos, 6=Settings
shot shelf "Right wait:1.5"
shot transcript "Right Right Right A A Right wait:0.5"
shot reader "Right A A Right A wait:0.5"
shot listen "Right A A A Y wait:1.5"
shot unlock "Right A A A Y wait:6.5 B"
shot recent "Y wait:1"
shot settings "Right Right Right Right Right Right A wait:1"
echo "$out"
