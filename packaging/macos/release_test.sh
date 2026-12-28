#!/bin/sh
set -eu

root=$(cd "$(dirname "$0")/../.." && pwd -P)
mkdir -p "$root/target"
scratch=$(mktemp -d "$root/target/release-test.XXXXXX")
trap 'rm -rf "$scratch"' EXIT

repo="$scratch/checkout"
mkdir -p "$repo/packaging/macos" "$repo/target/release" "$scratch/bin"
cp "$root/packaging/macos/release.sh" "$root/packaging/macos/Info.plist" "$repo/packaging/macos/"
printf 'version = "0.1.0"\n' > "$repo/Cargo.toml"
for dir in assets recipes skills tools/capture tools/code-render tools/matte tools/separate tools/tsx-eval tools/gui-proof; do
  mkdir -p "$repo/$dir"
done
touch "$repo/tools/format-ids.mjs" "$repo/tools/gui-proof/drive.swift"
printf '#!/bin/sh\nprintf "62a2fc42b8303bb885d91f5c9383bad128bda5d4\\n"\n' > "$scratch/bin/git"
printf '%s\n' '#!/bin/sh' 'set -eu' \
  'target=${CARGO_TARGET_DIR:-$TEST_REPO/target}' \
  'arch=${CARGO_BUILD_TARGET:-}' \
  '[ "${CARGO_INCREMENTAL:-}" = 0 ]' \
  '[ "${CARGO_BUILD_BUILD_DIR:-}" = "$TEST_REPO/target" ]' \
  'while [ "$#" -gt 0 ]; do' \
  '  case $1 in --target-dir) shift; target=$1 ;; --target) shift; arch=$1 ;; esac' \
  '  shift' 'done' 'target=$target${arch:+/$arch}' \
  'mkdir -p "$target/release"' 'cp /bin/echo "$target/release/plastic-preview"' \
  'cp /bin/pwd "$target/release/plastic"' > "$scratch/bin/cargo"
chmod +x "$scratch/bin/git" "$scratch/bin/cargo"
ln -s /usr/bin/true "$scratch/bin/npm"

export PATH="$scratch/bin:/usr/bin:/bin" TEST_REPO="$repo"
unset CARGO_INCREMENTAL CARGO_BUILD_BUILD_DIR
cd "$scratch"
case ${1:-all} in
  all|relative) /bin/sh "$repo/packaging/macos/release.sh" 'relative output'
    (cd 'relative output' && shasum -a 256 -c plastic-0.1.0-macos-arm64.zip.sha256) ;;
esac
case ${1:-all} in
  all|preserve) mkdir -p 'existing output/Plastic.app'
    touch 'existing output/unrelated' 'existing output/Plastic.app/old-build'
    /bin/sh "$repo/packaging/macos/release.sh" "$scratch/existing output"
    test -f 'existing output/unrelated'
    test ! -e 'existing output/Plastic.app/old-build' ;;
esac
case ${1:-all} in
  all|target) rm -f "$repo/target/release/plastic" "$repo/target/release/plastic-preview" \
      "$repo/target/aarch64-apple-darwin/release/plastic" "$repo/target/aarch64-apple-darwin/release/plastic-preview"
    CARGO_TARGET_DIR="$scratch/alternate-target" CARGO_BUILD_TARGET=x86_64-apple-darwin \
      CARGO_BUILD_BUILD_DIR="$scratch/alternate-build" CARGO_INCREMENTAL=1 \
      /bin/sh "$repo/packaging/macos/release.sh" "$scratch/pinned"
    test -x 'pinned/Plastic.app/Contents/MacOS/plastic' ;;
esac
