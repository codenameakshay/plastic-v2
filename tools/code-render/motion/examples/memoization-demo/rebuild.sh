#!/usr/bin/env bash
set -euo pipefail
trap 'printf "Build failed at line %s\n" "$LINENO" >&2' ERR

if [[ $# != 1 || ! -d $1 ]]; then
  printf 'Usage: bash rebuild.sh <existing scratch parent>\n' >&2
  exit 2
fi

example=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
export PLASTIC_HOME
PLASTIC_HOME=$(cd -- "$example/../../../../.." && pwd -P)
plastic=${PLASTIC_BIN:-$PLASTIC_HOME/target/release/plastic}
scratch=$(mktemp -d "$(cd -- "$1" && pwd -P)/memoization-build.XXXXXXXX")
printf 'Build files: %s\n' "$scratch" >&2

export PLAYWRIGHT_BROWSERS_PATH=${PLAYWRIGHT_BROWSERS_PATH:-$HOME/Library/Caches/ms-playwright}
export HOME="$scratch/home" TMPDIR="$scratch/tmp" PLASTIC_LIBRARY="$scratch/library"
export PLASTIC_CODE_CACHE="$scratch/code-cache"
mkdir "$HOME" "$TMPDIR" "$PLASTIC_LIBRARY" "$PLASTIC_CODE_CACHE" "$scratch/checks" "$scratch/stills"
project="$PLASTIC_LIBRARY/memoization-demo.plastic"

"$plastic" --json project create 'Why memoization works' --out "$project" > "$scratch/create.json"
"$plastic" --json source print "$project" > "$scratch/empty.json"
revision=$(jq -er '.revision' "$scratch/empty.json")
jq '.project | .canvas.fps = 60 | .tracks[] |= (
  if .id == "Video" then .id = "Graphics" | .name = "Graphics" else . end
)' "$scratch/empty.json" > "$scratch/setup.json"
"$plastic" --json source check "$project" "$scratch/setup.json" | jq -e '.ok' > /dev/null
"$plastic" --json source apply "$project" "$scratch/setup.json" --expect-rev "$revision" | jq -e '.applied' > /dev/null

add_beat() {
  local name=$1 at=$2 duration=$3
  local source="$example/$name.tsx" proof="$scratch/checks/$name"
  "$plastic" --json code check "$source" --duration "$duration" --frames 9 \
    --out "$proof" --sheet "$proof.png" > "$proof.json"
  jq -e '.ok and .painted == 9' "$proof.json" > /dev/null
  "$plastic" --json graphic "$project" "$source" --track Graphics \
    --at "$at" --duration "$duration" > "$proof-placement.json"
  jq -e '.checked' "$proof-placement.json" > /dev/null
}

add_beat title 0 4
add_beat cache 4 13
add_beat calls 17 12
add_beat work 29 11

"$plastic" --json verify "$project" > "$scratch/verify.json"
jq -e '.ok and .duration == 40 and .errors == 0 and .warnings == 0' "$scratch/verify.json" > /dev/null
"$plastic" source print "$project" --tsx > "$scratch/timeline.tsx"
"$plastic" --json look "$project" --at 0,1.7,2.7,3.8,4.05,7.22,9.4,13.0,16.8,18,20.5,24.3,28.6,30.1,32.2,34.8,37.2,39.75 \
  --width 960 --out "$scratch/stills" --sheet "$scratch/stills.png" > "$scratch/look.json"
test -s "$scratch/stills.png"
printf '%s\n' "$project"
