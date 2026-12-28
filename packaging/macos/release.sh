#!/bin/sh
# Build Plastic.app with the CLI and runtime tools inside, and zip it for a GitHub release.
# Usage: packaging/macos/release.sh [out-dir]   (run from the repo root on an Apple silicon Mac)
# PLASTIC_CODESIGN="Apple Development: …" signs with your own certificate. macOS then remembers that the firewall
# lets iPhones in. Without it every build is a stranger, and macOS asks again.
set -eu

root=$(cd "$(dirname "$0")/../.." && pwd)
out=${1:-"$root/target/release-dist"}
case $out in /*) ;; *) out="$PWD/$out" ;; esac
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -1)
revision=$(git -C "$root" rev-parse HEAD)
# CFBundleVersion must be numeric; keep the full commit in PlasticBuildRevision.
build=$(printf '%d' "0x$(echo "$revision" | cut -c1-8)" | awk '{ printf "%d.%d.%d", 1 + int($1 / 10000) % 9999, int($1 / 100) % 100, $1 % 100 }')

target=aarch64-apple-darwin
build_dir="$root/target/$target/release"
CARGO_INCREMENTAL=0 CARGO_BUILD_BUILD_DIR="$root/target" cargo build --release --locked -p plastic-cli -p plastic-preview --manifest-path "$root/Cargo.toml" \
  --target "$target" --target-dir "$root/target"

mkdir -p "$out"
out=$(cd "$out" && pwd -P)
stage=$(mktemp -d "$out/.plastic-release.XXXXXX")
trap 'rm -rf "$stage"' 0
app="$stage/Plastic.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources/tools"
cp "$build_dir/plastic-preview" "$build_dir/plastic" "$app/Contents/MacOS/"
sed -e "s/@PLASTIC_VERSION@/$version/" -e "s/@PLASTIC_BUILD_VERSION@/$build/" -e "s/@PLASTIC_REVISION@/$revision/" \
  "$root/packaging/macos/Info.plist" > "$app/Contents/Info.plist"

res="$app/Contents/Resources"
cp -R "$root/assets" "$root/recipes" "$root/skills" "$res/"
for tool in capture code-render matte separate tsx-eval; do
  rsync -a --exclude node_modules --exclude '*.test.mjs' --exclude '*_test.py' "$root/tools/$tool" "$res/tools/"
done
cp "$root/tools/format-ids.mjs" "$res/tools/"
mkdir -p "$res/tools/gui-proof" && cp "$root/tools/gui-proof/drive.swift" "$res/tools/gui-proof/"
(cd "$res/tools/code-render" && npm ci --omit=dev --no-audit --no-fund --silent)

codesign --force --deep -s "${PLASTIC_CODESIGN:--}" "$app"
codesign --verify --deep --strict "$app"

zip="plastic-$version-macos-arm64.zip"
(cd "$stage" && ditto -c -k --keepParent Plastic.app "$zip" && shasum -a 256 "$zip" > "$zip.sha256")
rm -rf "$out/Plastic.app"
mv "$app" "$stage/$zip" "$stage/$zip.sha256" "$out/"
cat "$out/$zip.sha256"
