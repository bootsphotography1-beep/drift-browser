#!/bin/sh
# Assemble a signed application for local use on a Mac.
#
#   sh tools/macos-app.sh [debug|release] [--install]
#
# FLOE_IDENTITY  Name or hash of a certificate in the keychain, for example
#                "Developer ID Application: … (TEAMID)". Without one the bundle
#                is signed ad hoc.
# FLOE_PROFILE   Path of a provisioning profile that allows org.floe.browser the
#                passkey entitlement. It is embedded and the entitlement is
#                claimed. macOS stops an app that claims it without such a
#                profile, so every other bundle leaves it out.
#                docs/architecture.md says how to get one.
set -eu
cd "$(dirname "$0")/.."
# Only a clean, pinned build can produce an update candidate. Local builds
# deliberately carry no release provenance.
revision=local
if [ -n "${FLOE_RELEASE_COMMIT:-}" ]; then
    revision=$(git rev-parse --verify HEAD)
    changes=$(git status --porcelain --untracked-files=all)
    [ "$revision" = "$FLOE_RELEASE_COMMIT" ] && [ -z "$changes" ] && [ "${1:-release}" = release ] || exit 1
fi
case "${1:-release}" in
    release) profile=release; cargo build --locked --release ;;
    debug) profile=debug; cargo build --locked ;;
    *) echo "Usage: $0 [debug|release] [--install]" >&2; exit 2 ;;
esac
out="${CARGO_TARGET_DIR:-target}/$profile"
app="$out/floe.app"
name=org.floe.browser
identity="${FLOE_IDENTITY:--}"
passkeys=com.apple.developer.web-browser.public-key-credential
version=$(awk -F'"' '/^version = / { print $2; exit }' Cargo.toml)
rm -f "$app/Contents/embedded.provisionprofile"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
install -m 755 "$out/floe" "$app/Contents/MacOS/floe"
cp assets/icons/floe.icns "$app/Contents/Resources/floe.icns"
# A browser has to name both schemes, or Apple grants it no passkeys and it
# cannot be chosen as the default browser.
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "https://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
    <key>FloeSourceRevision</key><string>$revision</string>
    <key>CFBundleName</key><string>floe</string>
    <key>CFBundleDisplayName</key><string>floe</string>
    <key>CFBundleIdentifier</key><string>$name</string>
    <key>CFBundleExecutable</key><string>floe</string>
    <key>CFBundleIconFile</key><string>floe.icns</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleURLTypes</key><array><dict>
        <key>CFBundleURLName</key><string>Web site URL</string>
        <key>LSHandlerRank</key><string>Alternate</string>
        <key>CFBundleTypeRole</key><string>Viewer</string>
        <key>CFBundleURLSchemes</key><array><string>http</string><string>https</string></array>
    </dict></array>
    <key>CFBundleDocumentTypes</key><array><dict>
        <key>CFBundleTypeName</key><string>Web document</string>
        <key>CFBundleTypeRole</key><string>Viewer</string>
        <key>LSHandlerRank</key><string>Alternate</string>
        <key>LSItemContentTypes</key><array>
            <string>public.html</string><string>public.xhtml</string><string>public.url</string>
        </array>
    </dict></array>
    <key>NSAppTransportSecurity</key><dict>
        <!-- Pages only, for sites that have no https. floe itself never uses http. -->
        <key>NSAllowsArbitraryLoadsInWebContent</key><true/>
    </dict>
    <key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
if [ -n "${FLOE_PROFILE:-}" ]; then
    [ "$identity" != - ] || { echo "FLOE_PROFILE needs FLOE_IDENTITY as well." >&2; exit 2; }
    work=$(mktemp -d)
    trap 'rm -rf "$work"' EXIT
    security cms -D -i "$FLOE_PROFILE" > "$work/profile.plist"
    # PlistBuddy keeps the dots of a key together. plutil takes them for a path.
    allows() { /usr/libexec/PlistBuddy -c "Print :Entitlements:$1" "$work/profile.plist" 2>/dev/null; }
    [ "$(allows $passkeys)" = true ] || { echo "This profile does not allow $passkeys." >&2; exit 1; }
    team=$(allows com.apple.developer.team-identifier)
    id=$(allows com.apple.application-identifier)
    case "$id" in
        "$team.$name" | "$team.*") ;;
        *) echo "This profile is for $id, not for $name." >&2; exit 1 ;;
    esac
    cat > "$work/entitlements.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "https://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
    <key>com.apple.application-identifier</key><string>$team.$name</string>
    <key>com.apple.developer.team-identifier</key><string>$team</string>
    <key>$passkeys</key><true/>
</dict></plist>
PLIST
    cp "$FLOE_PROFILE" "$app/Contents/embedded.provisionprofile"
    codesign --force --options runtime --timestamp --entitlements "$work/entitlements.plist" --sign "$identity" "$app"
elif [ "$identity" != - ]; then
    codesign --force --options runtime --timestamp --sign "$identity" "$app"
else
    codesign --force --sign - "$app"
fi
codesign --verify --strict "$app"
if [ -z "${FLOE_PROFILE:-}" ]; then
    echo "Passkeys: this build lacks Apple's browser entitlement ($passkeys). See docs/architecture.md." >&2
fi
if [ "${2:-}" = --install ]; then
    app_path=/Applications/floe.app
    if [ -L "$app_path" ] || { [ -e "$app_path" ] && [ "$(plutil -extract CFBundleIdentifier raw "$app_path/Contents/Info.plist")" != "$name" ]; }; then
        echo "Refusing to replace an unrelated app or symlink at $app_path" >&2
        exit 1
    fi
    /usr/bin/rsync -a --checksum --delete "$app/" "$app_path/"
    codesign --verify --strict "$app_path"
    /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$app_path"
    app=$app_path
fi
echo "$app"
