#!/bin/zsh
set -euo pipefail
trap 'print -u2 "FAILED: line $LINENO, exit $?"' ZERR
cd "${0:A:h}/../.."
if [[ $# != 1 || $1 != r5-* ]]; then
    print -u2 "Usage: zsh tools/gui-proof/r5_gui_proof.sh <r5-step>"
    exit 2
fi
if [[ $1 == r5-export-diary* && -z ${PLASTIC_CHROME:-} ]]; then
    # Reuse the installed headless executable, without using its home or browser profile.
    browser="$HOME/Library/Caches/ms-playwright/chromium_headless_shell-1255/chrome-headless-shell-mac-arm64/chrome-headless-shell"
    if [[ -x $browser ]]; then
        export PLASTIC_CHROME="$browser"
    fi
fi
mkdir -p .local/proofs/ui-8
scratch=$(mktemp -d .local/proofs/ui-8/r5-gui.XXXXXX)
scratch="${scratch:A}"
mkdir "$scratch/home" "$scratch/library" "$scratch/tmp"
export HOME="$scratch/home" PLASTIC_LIBRARY="$scratch/library" TMPDIR="$scratch/tmp"
export PLASTIC_GUI_MIN_IDLE_SECONDS=600 PLASTIC_GUI_MIN_FREE_GIB=60 PLASTIC_GUI_CAPTURE_ONLY=1
export PLASTIC_PROOF_BIN_DIR="${PLASTIC_PROOF_BIN_DIR:-$PWD/target/release}"
exec python3 -B tools/gui-proof/run.py --only "$1" "$scratch/evidence"
