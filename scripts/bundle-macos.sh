#!/bin/zsh
# Builds target/Hubbub.app. macOS only delivers notifications to apps in a bundle.
# Signed for this computer only, unless HUBBUB_SIGN names a Developer ID
# certificate. To share the app, use dmg-macos.sh.
# Needs cargo-about: cargo install --locked --features cli cargo-about
set -e
cd "$(dirname "$0")/.."
mkdir -p target
# Fails if a library has a license that about.toml doesn't accept.
cargo about generate --locked --fail --workspace about.hbs -o target/LICENSES-OTHERS.txt
cargo run -p chat_core --example licenses -- target/LICENSES-OTHERS.txt
cargo build --release -p app
DONE="target/Hubbub.app"
APP="target/new/Hubbub.app"
rm -rf target/new
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp crates/app/assets/logo/hubbub.icns "$APP/Contents/Resources/hubbub.icns"
cp target/release/hubbub "$APP/Contents/MacOS/hubbub"
cp LICENSE "$APP/Contents/Resources/LICENSE.txt"
cp target/LICENSES-OTHERS.txt "$APP/Contents/Resources/LICENSES-OTHERS.txt"
cat > "$APP/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>Hubbub</string>
  <key>CFBundleDisplayName</key><string>Hubbub</string>
  <key>CFBundleIdentifier</key><string>local.hubbub</string>
  <key>CFBundleExecutable</key><string>hubbub</string>
  <key>CFBundleIconFile</key><string>hubbub</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>0.6.1</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>LSMinimumSystemVersion</key><string>12.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <!-- Twitch's approval page ends on an address on this computer. -->
  <key>NSAppTransportSecurity</key><dict><key>NSAllowsLocalNetworking</key><true/></dict>
</dict></plist>
PLIST
if [[ -n "${HUBBUB_SIGN:-}" ]]; then
  # The linker's notes for debuggers name files on this Mac. The names of functions
  # stay, so reports about crashes can still be read.
  strip -S "$APP/Contents/MacOS/hubbub"
  # Apple only approves apps with the hardened runtime and a timestamp.
  codesign --force --options runtime --timestamp --sign "$HUBBUB_SIGN" "$APP"
else
  codesign --force --sign - "$APP"
fi
# Swapped in whole, so a copy that is running keeps working until it is quit.
rm -rf "$DONE"
mv "$APP" "$DONE"
rmdir target/new
echo "Built $DONE"
