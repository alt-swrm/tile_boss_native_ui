#!/bin/bash
# Universal (x86_64 + arm64) release build as "Tile Boss.app", ad-hoc
# signed, zipped: dist/mac/TileBoss-mac.zip. Runs on macOS (CI).
# First Launch on the Mac: xattr -dr com.apple.quarantine "Tile Boss.app".
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
cd "$root"
export MACOSX_DEPLOYMENT_TARGET=13.0
version=$(awk -F'"' '/^version/{print $2; exit}' Cargo.toml)
for t in x86_64-apple-darwin aarch64-apple-darwin; do
  cargo build --locked --release --target "$t"
done
out=dist/mac
app="$out/Tile Boss.app"
rm -rf "$out"; mkdir -p "$app/Contents/MacOS"
lipo -create -output "$app/Contents/MacOS/tile-boss" \
  target/x86_64-apple-darwin/release/tile-boss target/aarch64-apple-darwin/release/tile-boss
cat >"$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Tile Boss</string>
  <key>CFBundleDisplayName</key><string>Tile Boss</string>
  <key>CFBundleIdentifier</key><string>dev.tileboss.TileBoss</string>
  <key>CFBundleExecutable</key><string>tile-boss</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSPrincipalClass</key><string>NSApplication</string>
  <key>NSDesktopFolderUsageDescription</key><string>Tile Boss opens photos and saves prints and projects in folders you choose.</string>
  <key>NSDocumentsFolderUsageDescription</key><string>Tile Boss opens photos and saves prints and projects in folders you choose.</string>
  <key>NSDownloadsFolderUsageDescription</key><string>Tile Boss opens photos and saves prints and projects in folders you choose.</string>
  <key>NSRemovableVolumesUsageDescription</key><string>Tile Boss opens photos from memory cards and external drives.</string>
</dict>
</plist>
PLIST
codesign --force --deep -s - "$app"
tool/mac/check_macho.sh "$app/Contents/MacOS/tile-boss"
(cd "$out" && ditto -c -k --keepParent "Tile Boss.app" TileBoss-mac.zip)
ls -l "$out"
