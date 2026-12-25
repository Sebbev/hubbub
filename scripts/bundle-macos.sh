#!/bin/zsh
# Builds target/Hubbub.app. macOS only delivers notifications to apps in a bundle.
# Signed for this computer only; sharing it needs an Apple Developer ID.
set -e
cd "$(dirname "$0")/.."
cargo build --release -p app -p player
DONE="target/Hubbub.app"
APP="target/new/Hubbub.app"
rm -rf target/new
mkdir -p "$APP/Contents/MacOS"
cp target/release/hubbub "$APP/Contents/MacOS/hubbub"
cat > "$APP/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>Hubbub</string>
  <key>CFBundleDisplayName</key><string>Hubbub</string>
  <key>CFBundleIdentifier</key><string>local.hubbub</string>
  <key>CFBundleExecutable</key><string>hubbub</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>0.0.1</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>LSMinimumSystemVersion</key><string>12.0</string>
  <key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
# The player is an app inside the app, with its own name in the menu bar.
PLAYER="$APP/Contents/Helpers/Hubbub Player.app"
mkdir -p "$PLAYER/Contents/MacOS"
cp target/release/player "$PLAYER/Contents/MacOS/player"
cat > "$PLAYER/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>Hubbub Player</string>
  <key>CFBundleDisplayName</key><string>Hubbub Player</string>
  <key>CFBundleIdentifier</key><string>local.hubbub.player</string>
  <key>CFBundleExecutable</key><string>player</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>0.0.1</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>LSMinimumSystemVersion</key><string>12.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <!-- Approving Hubbub ends on a page that the app itself serves. -->
  <key>NSAppTransportSecurity</key><dict><key>NSAllowsLocalNetworking</key><true/></dict>
</dict></plist>
PLIST
codesign --force --sign - "$PLAYER"
codesign --force --sign - "$APP"
# Swapped in whole, so a copy that is running keeps working until it is quit.
rm -rf "$DONE"
mv "$APP" "$DONE"
rmdir target/new
echo "Built $DONE"
