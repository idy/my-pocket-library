#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."
mode=${1:-}
if [[ $# -gt 0 ]]; then
    shift
fi

case "$mode" in
    run)
        sh scripts/fetch-pdfium.sh
        exec cargo run --locked "$@"
        ;;
    build) exec cargo build --locked "$@" ;;
    test)
        cargo test --locked --no-default-features "$@"
        exec cargo build --locked "$@"
        ;;
    package) exec bash scripts/package.sh "$@" ;;
    *)
        printf '%s\n' 'Usage: scripts/dev.sh {run|build|test|package} [arguments]' >&2
        exit 2
        ;;
esac
