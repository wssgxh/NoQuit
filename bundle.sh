#!/bin/sh
# Builds and packages NoQuit.app (menu bar only, no Dock icon) as a universal
# binary for Apple silicon and Intel Macs.
#   ./bundle.sh            builds target/NoQuit.app
#   ./bundle.sh install    builds, installs to /Applications and launches it
#   ./bundle.sh zip        builds and zips it as target/NoQuit-<version>.zip
set -e
cd "$(dirname "$0")"
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml)
for arch in aarch64 x86_64; do
    cargo build --release --target "$arch-apple-darwin"
done

APP=target/NoQuit.app
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
lipo -create -output "$APP/Contents/MacOS/noquit" \
    target/aarch64-apple-darwin/release/noquit target/x86_64-apple-darwin/release/noquit
cp assets/AppIcon.icns "$APP/Contents/Resources/AppIcon.icns"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>NoQuit</string>
    <key>CFBundleDisplayName</key><string>NoQuit</string>
    <key>CFBundleIdentifier</key><string>com.local.noquit</string>
    <key>CFBundleExecutable</key><string>noquit</string>
    <key>CFBundleIconFile</key><string>AppIcon</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleVersion</key><string>$VERSION</string>
    <key>CFBundleShortVersionString</key><string>$VERSION</string>
    <key>LSMinimumSystemVersion</key><string>11.0</string>
    <key>LSUIElement</key><true/>
    <key>NSAppSleepDisabled</key><true/>
</dict>
</plist>
PLIST
# Prefer the self-signed certificate in the keychain: with a stable signing identity,
# Accessibility access survives rebuilds. Without it, fall back to ad-hoc signing
# (access has to be granted again after every rebuild).
IDENTITY="Local Code Signing"
if security find-identity -p codesigning | grep -q "\"$IDENTITY\""; then
    codesign --force --sign "$IDENTITY" "$APP"
else
    echo "warning: certificate \"$IDENTITY\" not found, using ad-hoc signing (Accessibility access must be granted again after each rebuild)"
    codesign --force --sign - "$APP"
fi
echo "Built ${APP}"

if [ "$1" = "install" ]; then
    pkill -x noquit 2>/dev/null || true
    rm -rf /Applications/NoQuit.app
    cp -R "$APP" /Applications/
    open /Applications/NoQuit.app
    echo "Installed /Applications/NoQuit.app and launched it"
    echo "On first launch, enable NoQuit in System Settings → Privacy & Security → Accessibility"
fi

if [ "$1" = "zip" ]; then
    ZIP="target/NoQuit-$VERSION.zip"
    rm -f "$ZIP"
    ditto -c -k --keepParent "$APP" "$ZIP"
    echo "Zipped $ZIP"
fi
