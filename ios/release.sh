#!/bin/zsh
# Archives the app and uploads it to TestFlight.
# usage: ios/release.sh <build-number>
#
# Signing stays outside the repository, in the folder $PLASTIC_SIGNING:
#   config                TEAM=…  APP=<App Store Connect app ID>  ASC_PROFILE=<asc profile>  P12=<path>  P12_PASSWORD_FILE=<path>
#   app.mobileprovision   App Store profile for the bundle ID
#   ExportOptions.plist   method app-store-connect, manual signing
set -euo pipefail
BUILD=${1:?build number}
SIGN=${PLASTIC_SIGNING:?folder with the signing files}
source "$SIGN/config"
ROOT=${0:A:h}
OUT=$ROOT/build/release
KEYCHAIN=$SIGN/build.keychain-db
SECRET=$(uuidgen)
BEFORE=("${(@f)$(security list-keychains -d user | tr -d '" ')}")

cleanup() {
  security list-keychains -d user -s "${BEFORE[@]}" || true
  security delete-keychain "$KEYCHAIN" 2>/dev/null || true
}
trap cleanup EXIT

# The app record must belong to the same account as the signing team.
OWNER=$(security cms -D -i "$SIGN/app.mobileprovision" 2>/dev/null | plutil -extract TeamIdentifier.0 raw -)
[[ $OWNER == $TEAM ]] || { print -u2 "The profile belongs to team $OWNER, not $TEAM."; exit 1; }
[[ $(asc --profile "$ASC_PROFILE" apps view --id "$APP" --output json) == *com.codenameakshay.plasticremote* ]] || { print -u2 "That app record is not in the $ASC_PROFILE account."; exit 1; }

security create-keychain -p "$SECRET" "$KEYCHAIN"
security set-keychain-settings -lut 3600 "$KEYCHAIN"
security unlock-keychain -p "$SECRET" "$KEYCHAIN"
security import "$P12" -k "$KEYCHAIN" -P "$(cat "$P12_PASSWORD_FILE")" -T /usr/bin/codesign -T /usr/bin/security >/dev/null
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$SECRET" "$KEYCHAIN" >/dev/null
security list-keychains -d user -s "$KEYCHAIN" "${BEFORE[@]}"

PROFILE=$(security cms -D -i "$SIGN/app.mobileprovision" 2>/dev/null)
PROFILES="$HOME/Library/Developer/Xcode/UserData/Provisioning Profiles"
mkdir -p "$PROFILES"
cp "$SIGN/app.mobileprovision" "$PROFILES/$(print -r -- "$PROFILE" | plutil -extract UUID raw -).mobileprovision"

cd "$ROOT"
xcodegen generate -q
mkdir -p "$OUT"
ARCHIVE=$OUT/$BUILD.xcarchive
xcodebuild -project PlasticRemote.xcodeproj -scheme PlasticRemote -configuration Release -destination generic/platform=iOS \
  -archivePath "$ARCHIVE" -jobs 4 CURRENT_PROJECT_VERSION="$BUILD" DEVELOPMENT_TEAM="$TEAM" CODE_SIGN_STYLE=Manual \
  CODE_SIGN_IDENTITY="Apple Distribution" PROVISIONING_PROFILE_SPECIFIER="$(print -r -- "$PROFILE" | plutil -extract Name raw -)" \
  OTHER_CODE_SIGN_FLAGS="--keychain $KEYCHAIN" archive | grep -E "error:|ARCHIVE"
xcodebuild -exportArchive -archivePath "$ARCHIVE" -exportPath "$OUT/$BUILD" -exportOptionsPlist "$SIGN/ExportOptions.plist" | grep -E "error:|EXPORT"
# Check the file that goes to Apple, not the archive it came from.
rm -rf "$OUT/$BUILD/check"
unzip -qo "$OUT/$BUILD/PlasticRemote.ipa" -d "$OUT/$BUILD/check"
SIGNED=$(codesign -dv "$OUT/$BUILD/check/Payload/PlasticRemote.app" 2>&1)
[[ $SIGNED == *"TeamIdentifier=$TEAM"* ]] || { print -u2 "Signed by the wrong team."; exit 1; }
asc --profile "$ASC_PROFILE" builds upload --app "$APP" --ipa "$OUT/$BUILD/PlasticRemote.ipa" --wait --output json | tail -c 600
