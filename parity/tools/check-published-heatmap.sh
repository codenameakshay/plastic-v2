#!/bin/sh
set -eu

report=${1:?Pass the JSON report from a fresh full parity run}
scratch=$(mktemp -d)
cleanup() {
    rm -f -- "$scratch/parity/STATUS.md" "$scratch/docs/parity.svg"
    rmdir -- "$scratch/docs" "$scratch/parity" "$scratch"
}
trap cleanup EXIT

mkdir "$scratch/docs" "$scratch/parity"
cp parity/STATUS.md "$scratch/parity/STATUS.md"
"${PLASTIC_BIN:-target/release/plastic}" parity --from-report "$report" \
    --svg "$scratch/docs/parity.svg" --readme "$scratch/parity/STATUS.md" > /dev/null

failed=0
diff -u parity/STATUS.md "$scratch/parity/STATUS.md" || failed=1
diff -u docs/parity.svg "$scratch/docs/parity.svg" || failed=1
exit "$failed"
