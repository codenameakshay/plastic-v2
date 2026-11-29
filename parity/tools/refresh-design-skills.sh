#!/usr/bin/env bash
set -euo pipefail
trap 'echo "Refresh failed at line $LINENO" >&2' ERR
sources="$(dirname "$0")/../../skills/plastic/design/SOURCES.md"
out=${1:?Provide a new scratch output directory}
mkdir "$out"
mkdir "$out/.archives"
awk -F ' *[|] *' '/^\| / && $2 != "Skill" && $2 != "---" { if (NF!=10 || length($5)!=40 || $5 !~ /^[0-9a-f]+$/) exit 1; print $2,$3,$4,$5,$7,$9; n++ } END { if (!n) exit 1 }' "$sources" |
while read -r name repo path pin license notice; do
  archive="$out/.archives/$pin.tar.gz"
  if [ ! -s "$archive" ]; then
    perl -e 'alarm 120; exec @ARGV' gh api "repos/$repo/tarball/$pin" > "$archive"
  fi
  top="$(tar -tzf "$archive" | awk 'NR==1 { sub(/\/.*/, ""); print }')"
  mkdir "$out/$name"
  tar -xzf "$archive" -C "$out/$name" --strip-components "$(awk -F/ '{ print NF+1 }' <<< "$path")" "$top/$path/"
  tar -xOf "$archive" "$top/$license" > "$out/$name/${license##*/}"
  if [ "$notice" != - ]; then tar -xOf "$archive" "$top/$notice" > "$out/$name/${notice##*/}"; fi
  test -s "$out/$name/SKILL.md"; test -s "$out/$name/${license##*/}"
done
