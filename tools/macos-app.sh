#!/bin/sh
# Assemble an ad-hoc signed application for local use on a Mac.
set -eu
cd "$(dirname "$0")/.."
case "${1:-release}" in
    release) profile=release; cargo build --locked --release ;;
    debug) profile=debug; cargo build --locked ;;
    *) echo "Usage: $0 [debug|release]" >&2; exit 2 ;;
esac
out="${CARGO_TARGET_DIR:-target}/$profile"
app="$out/floe.app"
version=$(awk -F'"' '/^version = / { print $2; exit }' Cargo.toml)
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
install -m 755 "$out/floe" "$app/Contents/MacOS/floe"
cp assets/icons/floe.icns "$app/Contents/Resources/floe.icns"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "https://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
    <key>CFBundleName</key><string>floe</string>
    <key>CFBundleDisplayName</key><string>floe</string>
    <key>CFBundleIdentifier</key><string>org.floe.browser</string>
    <key>CFBundleExecutable</key><string>floe</string>
    <key>CFBundleIconFile</key><string>floe.icns</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
codesign --force --sign - "$app"
codesign --verify --strict "$app"
echo "$app"
