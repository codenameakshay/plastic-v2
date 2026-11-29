#!/bin/bash
set -euo pipefail
trap 'printf "render-graphics.sh failed at line %s\n" "$LINENO" >&2' ERR

here="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)"
export PLASTIC_CHROME="${PLASTIC_CHROME:-$HOME/Library/Caches/ms-playwright/chromium_headless_shell-1255/chrome-headless-shell-mac-arm64/chrome-headless-shell}"
exec python3 -B "$here/render.py" "$@"
