#!/bin/bash
# Universal (x86_64 + arm64) release build as "Tile Boss.app" with icon,
# ad-hoc signed, as dist/mac/TileBoss-<version>-mac.dmg (drag to
# Applications) and TileBoss-mac.zip. Runs on macOS (CI).
# First launch on the Mac: xattr -dr com.apple.quarantine "Tile Boss.app"
# (or right-click → Open), as the app is not notarized.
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
rm -rf "$out"; mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
# Icon: the Flutter Mac app's icon set (data/mac/icon) → AppIcon.icns.
set_dir="$out/AppIcon.iconset"; mkdir -p "$set_dir"
for s in 16 32 128 256 512; do
  cp "data/mac/icon/app_icon_$s.png" "$set_dir/icon_${s}x${s}.png"
  cp "data/mac/icon/app_icon_$((s * 2)).png" "$set_dir/icon_${s}x${s}@2x.png"
done
iconutil -c icns -o "$app/Contents/Resources/AppIcon.icns" "$set_dir"
rm -rf "$set_dir"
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
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.photography</string>
  <key>NSHumanReadableCopyright</key><string>Copyright 2026 alt-swrm. Apache-2.0.</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSPrincipalClass</key><string>NSApplication</string>
  <key>NSDesktopFolderUsageDescription</key><string>Tile Boss opens photos and saves prints and projects in folders you choose.</string>
  <key>NSDocumentsFolderUsageDescription</key><string>Tile Boss opens photos and saves prints and projects in folders you choose.</string>
  <key>NSDownloadsFolderUsageDescription</key><string>Tile Boss opens photos and saves prints and projects in folders you choose.</string>
  <key>NSRemovableVolumesUsageDescription</key><string>Tile Boss opens photos from memory cards and external drives.</string>
  <key>UTExportedTypeDeclarations</key>
  <array>
    <dict>
      <key>UTTypeIdentifier</key><string>dev.tileboss.album</string>
      <key>UTTypeDescription</key><string>Tile Boss Album</string>
      <key>UTTypeConformsTo</key><array><string>public.json</string></array>
      <key>UTTypeIconFile</key><string>AppIcon</string>
      <key>UTTypeTagSpecification</key>
      <dict><key>public.filename-extension</key><array><string>tbalbum</string></array></dict>
    </dict>
    <dict>
      <key>UTTypeIdentifier</key><string>dev.tileboss.layout</string>
      <key>UTTypeDescription</key><string>Tile Boss Album Layout</string>
      <key>UTTypeConformsTo</key><array><string>public.json</string></array>
      <key>UTTypeIconFile</key><string>AppIcon</string>
      <key>UTTypeTagSpecification</key>
      <dict><key>public.filename-extension</key><array><string>tblayout</string></array></dict>
    </dict>
  </array>
  <key>CFBundleDocumentTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeName</key><string>Tile Boss Album</string>
      <key>CFBundleTypeRole</key><string>Editor</string>
      <key>LSHandlerRank</key><string>Owner</string>
      <key>CFBundleTypeIconFile</key><string>AppIcon</string>
      <key>LSItemContentTypes</key><array><string>dev.tileboss.album</string></array>
    </dict>
    <dict>
      <key>CFBundleTypeName</key><string>Tile Boss Album Layout</string>
      <key>CFBundleTypeRole</key><string>Editor</string>
      <key>LSHandlerRank</key><string>Owner</string>
      <key>CFBundleTypeIconFile</key><string>AppIcon</string>
      <key>LSItemContentTypes</key><array><string>dev.tileboss.layout</string></array>
    </dict>
  </array>
</dict>
</plist>
PLIST
codesign --force --deep -s - "$app"
tool/mac/check_macho.sh "$app/Contents/MacOS/tile-boss"
plutil -lint "$app/Contents/Info.plist"
codesign --verify --strict --verbose=2 "$app"
(cd "$out" && ditto -c -k --keepParent "Tile Boss.app" TileBoss-mac.zip)
# Disk image: the app and an Applications link to drag it onto.
stage="$out/dmg"; mkdir -p "$stage"
cp -R "$app" "$stage/"
ln -s /Applications "$stage/Applications"
hdiutil create -quiet -volname "Tile Boss" -srcfolder "$stage" -fs HFS+ -format UDZO \
  -ov "$out/TileBoss-$version-mac.dmg"
rm -rf "$stage"
hdiutil verify -quiet "$out/TileBoss-$version-mac.dmg"

ls -l "$out"
