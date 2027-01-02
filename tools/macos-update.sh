#!/bin/sh
# Pack the finished app into the archive that installed copies update from.
#
#   sh tools/macos-update.sh [path of floe.app]
#
# Comes last, after signing, notarizing and stapling: floe refuses an app that lacks
# any of it, so this script does as well. docs/releasing.md has the whole order.
set -eu
cd "$(dirname "$0")/.."
app="${1:-${CARGO_TARGET_DIR:-target}/release/floe.app}"
[ -d "$app" ] && [ "$(basename "$app")" = floe.app ] || { echo "$app is not a floe.app." >&2; exit 1; }
version=$(awk -F'"' '/^version = / { print $2; exit }' Cargo.toml)
says() { plutil -extract "$1" raw "$2/Contents/Info.plist"; }
# The same questions that `genuine` in src/desktop/update/macos.rs asks.
check() {
    [ "$(says CFBundleIdentifier "$1")" = org.floe.browser ] || { echo "This is not floe." >&2; exit 1; }
    [ "$(says CFBundleShortVersionString "$1")" = "$version" ] || { echo "This app is not version $version." >&2; exit 1; }
    codesign --verify --deep --strict --all-architectures "$1"
    codesign --verify --strict --check-notarization --test-requirement '=notarized' "$1"
    xcrun stapler validate -q "$1"
}
check "$app"
archive="dist/floe-$version-macos-$(uname -m).zip"
mkdir -p dist
rm -f "$archive"
ditto -c -k --keepParent "$app" "$archive"
# What comes out again has to be just as good.
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
ditto -x -k "$archive" "$work"
[ "$(ls -A "$work")" = floe.app ] || { echo "There is more than floe.app in $archive." >&2; exit 1; }
check "$work/floe.app"
echo "$archive"
