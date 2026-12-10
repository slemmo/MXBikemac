#!/usr/bin/env bash
# Builds "Ridgeline MX.app" for Apple Silicon and zips it into dist/.
# Usage (on a Mac):  ./scripts/build_mac_app.sh
set -euo pipefail
cd "$(dirname "$0")/.."

APP_NAME="Ridgeline MX"
BIN="ridgeline-mx"
TARGET="${TARGET:-aarch64-apple-darwin}"
VERSION="$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)"

rustup target add "$TARGET" >/dev/null 2>&1 || true
cargo build --release --target "$TARGET"

APP="dist/$APP_NAME.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "target/$TARGET/release/$BIN" "$APP/Contents/MacOS/$BIN"

# App icon from the 1024px PNG
ICONSET="$(mktemp -d)/AppIcon.iconset"
mkdir -p "$ICONSET"
for s in 16 32 128 256 512; do
  sips -z $s $s assets/icon/icon_1024.png --out "$ICONSET/icon_${s}x${s}.png" >/dev/null
  d=$((s * 2))
  sips -z $d $d assets/icon/icon_1024.png --out "$ICONSET/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/AppIcon.icns"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>$APP_NAME</string>
  <key>CFBundleDisplayName</key><string>$APP_NAME</string>
  <key>CFBundleIdentifier</key><string>io.github.slemmo.ridgelinemx</string>
  <key>CFBundleExecutable</key><string>$BIN</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.racing-games</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST

# Ad-hoc signature so Apple Silicon will run it (not notarized).
codesign --force --deep --sign - "$APP"

(cd dist && rm -f "Ridgeline-MX-macOS-arm64.zip" && ditto -c -k --keepParent "$APP_NAME.app" "Ridgeline-MX-macOS-arm64.zip")
echo "Built $APP and dist/Ridgeline-MX-macOS-arm64.zip"
