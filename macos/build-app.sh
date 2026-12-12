#!/bin/sh
# Build TW3K Faction Creator as a native macOS app and install it to ~/Applications.
set -eu
cd "$(dirname "$0")/.."
export PATH="/opt/homebrew/opt/rustup/bin:$PATH"

cargo build --release --locked --bins

VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
APP="target/release/TW3K Faction Creator.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/tw3k-faction-creator "$APP/Contents/MacOS/"
cp macos/TW3KFactionCreator.icns "$APP/Contents/Resources/"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>TW3K Faction Creator</string>
  <key>CFBundleDisplayName</key><string>TW3K Faction Creator</string>
  <key>CFBundleIdentifier</key><string>com.github.catennacio.tw3k-faction-creator</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleExecutable</key><string>tw3k-faction-creator</string>
  <key>CFBundleIconFile</key><string>TW3KFactionCreator</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.utilities</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
codesign --force --deep --sign - "$APP"

mkdir -p "$HOME/Applications"
rm -rf "$HOME/Applications/TW3K Faction Creator.app"
# Remove the app installed under its former name.
rm -rf "$HOME/Applications/Sect Forge.app"
cp -R "$APP" "$HOME/Applications/"
echo "Installed TW3K Faction Creator $VERSION to ~/Applications/TW3K Faction Creator.app"
