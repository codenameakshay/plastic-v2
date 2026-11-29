#!/bin/zsh
set -euo pipefail
trap 'print -u2 "GUI3 proof failed at line $LINENO"' ZERR
cd "${0:A:h}/../.."
if [[ $# != 1 ]]; then
    print -u2 'Usage: zsh tools/gui-proof/gui3_proof.sh STEP'
    exit 2
fi
case "$1" in
    project-create-open|app-focus-request|project-open-copy-pixels|r5-export-frame|\
    code-matte-preview|caption-behind-subject-no-matte|caption-preset-scope|\
    caption-style-effective|caption-transcribe-local|caption-subject-no-person|caption-subject-person) ;;
    *) print -u2 "Not a GUI3 mailbox step: $1"; exit 2 ;;
esac

mkdir -p .local/proofs/ui-8
scratch=$(mktemp -d "$PWD/.local/proofs/ui-8/gui3-window.XXXXXXXX")
mkdir "$scratch/home" "$scratch/library" "$scratch/tmp"
export PLASTIC_GUI_SOURCE_HOME="${PLASTIC_GUI_SOURCE_HOME:-${HOME:-}}"
export HOME="$scratch/home" PLASTIC_LIBRARY="$scratch/library" TMPDIR="$scratch/tmp"
export PLASTIC_GUI_CAPTURE_ONLY=1 PLASTIC_GUI_MIN_IDLE_SECONDS=600 PLASTIC_GUI_MIN_FREE_GIB=60
export PLASTIC_PROOF_BIN_DIR="${PLASTIC_PROOF_BIN_DIR:-$PWD/target/release}"
exec python3 -B tools/gui-proof/run.py --only "$1" "$scratch/evidence"
