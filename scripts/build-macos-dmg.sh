#!/usr/bin/env bash
set -euo pipefail

APP_NAME="Pet Cursor"
VERSION="0.2.0"
BUNDLE_ID="com.petcursor.app"
ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
DIST_DIR="$ROOT_DIR/dist"
STAGE_DIR="$ROOT_DIR/target/dmg-stage"
APP_DIR="$STAGE_DIR/${APP_NAME}.app"
ICONSET_DIR="$ROOT_DIR/target/PetCursor.iconset"
ICNS_PATH="$ROOT_DIR/target/PetCursor.icns"

cd "$ROOT_DIR"

export MACOSX_DEPLOYMENT_TARGET="12.0"

echo "=== 1/6 Running Rust unit tests on macOS ==="
cargo test

echo "=== 2/6 Building Universal macOS release binaries (arm64 + x86_64) ==="
rustup target add aarch64-apple-darwin x86_64-apple-darwin
cargo build --release --target aarch64-apple-darwin
cargo build --release --target x86_64-apple-darwin

mkdir -p "$DIST_DIR" "$STAGE_DIR"
rm -rf "$APP_DIR" "$ICONSET_DIR" "$ICNS_PATH"

UNIV_BIN="$ROOT_DIR/target/pet-cursor-universal"
lipo -create \
  "$ROOT_DIR/target/aarch64-apple-darwin/release/pet-cursor" \
  "$ROOT_DIR/target/x86_64-apple-darwin/release/pet-cursor" \
  -output "$UNIV_BIN"
chmod +x "$UNIV_BIN"

echo "=== 3/6 Running smoke test & generating macOS .icns icon ==="
"$UNIV_BIN" --smoke-test
"$UNIV_BIN" --export-iconset "$ICONSET_DIR"
iconutil -c icns "$ICONSET_DIR" -o "$ICNS_PATH"

echo "=== 4/6 Assembling ${APP_NAME}.app bundle ==="
mkdir -p "$APP_DIR/Contents/MacOS" "$APP_DIR/Contents/Resources"
cp "$UNIV_BIN" "$APP_DIR/Contents/MacOS/pet-cursor"
cp "$ICNS_PATH" "$APP_DIR/Contents/Resources/PetCursor.icns"

cat > "$APP_DIR/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>${APP_NAME}</string>
    <key>CFBundleDisplayName</key>
    <string>${APP_NAME}</string>
    <key>CFBundleIdentifier</key>
    <string>${BUNDLE_ID}</string>
    <key>CFBundleVersion</key>
    <string>${VERSION}</string>
    <key>CFBundleShortVersionString</key>
    <string>${VERSION}</string>
    <key>CFBundleExecutable</key>
    <string>pet-cursor</string>
    <key>CFBundleIconFile</key>
    <string>PetCursor</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>LSMinimumSystemVersion</key>
    <string>12.0</string>
    <key>LSUIElement</key>
    <true/>
    <key>NSHighResolutionCapable</key>
    <true/>
</dict>
</plist>
EOF

echo "=== 5/6 Ad-hoc signing ${APP_NAME}.app (required for Apple Silicon M1-M4) ==="
codesign --force --deep --sign - "$APP_DIR"
codesign --verify --deep --strict "$APP_DIR"

echo "=== 6/6 Packaging drag-to-Applications DMG ==="
ln -sfn /Applications "$STAGE_DIR/Applications"
cp "$ROOT_DIR/README.md" "$STAGE_DIR/使用说明.md"

DMG_OUT="$DIST_DIR/PetCursor-${VERSION}-macOS-Universal.dmg"
rm -f "$DMG_OUT"
hdiutil create \
  -volname "${APP_NAME} ${VERSION}" \
  -srcfolder "$STAGE_DIR" \
  -ov -format UDZO \
  "$DMG_OUT"

ls -lh "$DMG_OUT"
echo "Done: $DMG_OUT"
