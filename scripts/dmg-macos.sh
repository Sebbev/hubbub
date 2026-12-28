#!/bin/zsh
# Builds target/Hubbub-<version>.dmg, signed and approved by Apple, so it opens on
# other Macs without a warning. It runs on the kind of Mac it was built on.
#
#   HUBBUB_NOTARY=<profile> ./scripts/dmg-macos.sh
#
# Needs a "Developer ID Application" certificate in the keychain, and a login for
# Apple's check, saved once under any name. One login does for every app of a team:
#
#   xcrun notarytool store-credentials <profile>
set -euo pipefail
cd "$(dirname "$0")/.."
: "${HUBBUB_NOTARY:?Set it to the name of your saved notarytool login}"

# With several certificates, set HUBBUB_SIGN to the right one.
if [[ -z "${HUBBUB_SIGN:-}" ]]; then
  HUBBUB_SIGN=$(security find-identity -v -p codesigning |
    sed -n 's/.*"\(Developer ID Application: .*\)"/\1/p' | head -1)
fi
[[ -n "$HUBBUB_SIGN" ]] || { echo 'No "Developer ID Application" certificate in the keychain.' >&2; exit 1; }
export HUBBUB_SIGN

# Messages about crashes name source files, and with them the folders, and so the
# name, of whoever builds. The last one that fits is used.
SEP=$'\x1f'
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=home$SEP--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo$SEP--remap-path-prefix=$PWD=hubbub"
./scripts/bundle-macos.sh
codesign --verify --strict target/Hubbub.app

# The app should not say what the folders or the user on this Mac are called. The name
# only counts as a whole word, since longer ones, such as in an address, can contain it.
# grep says 1 when it finds nothing.
FOLDER=$(LC_ALL=C grep -rlaiF -- "$HOME" target/Hubbub.app || [[ $? == 1 ]])
NAME=$(LC_ALL=C grep -rlaiwF -- "$(id -un)" target/Hubbub.app || [[ $? == 1 ]])
if [[ -n "$FOLDER$NAME" ]]; then
  echo "The home folder or user name of this Mac is in the app:" >&2
  printf '%s\n' "$FOLDER" "$NAME" | sort -u >&2
  exit 1
fi

VERSION=$(/usr/libexec/PlistBuddy -c "Print :CFBundleShortVersionString" target/Hubbub.app/Contents/Info.plist)
DMG="target/Hubbub-$VERSION.dmg"
STAGE=$(mktemp -d)
trap 'rm -rf "$STAGE"' EXIT
ditto target/Hubbub.app "$STAGE/Hubbub.app"
# What the user drags the app onto.
ln -s /Applications "$STAGE/Applications"
hdiutil create -quiet -volname Hubbub -srcfolder "$STAGE" -ov -format UDZO "$DMG"
codesign --force --timestamp --sign "$HUBBUB_SIGN" "$DMG"

echo "Waiting for Apple's check. This usually takes a few minutes."
xcrun notarytool submit "$DMG" --keychain-profile "$HUBBUB_NOTARY" --wait
# Fails if Apple said no. `xcrun notarytool log <id> --keychain-profile <profile>` says why.
xcrun stapler staple "$DMG"
# The same file under a name that never changes, so the website can always link to
# the newest: releases/latest/download/Hubbub.dmg
cp "$DMG" target/Hubbub.dmg

echo "Put these files in the GitHub release with the tag v$VERSION:"
echo "  $DMG"
echo "  target/Hubbub.dmg"
