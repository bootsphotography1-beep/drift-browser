#!/bin/sh
# Pack the app into a disk image with a drag-to-Applications window.
#
#   sh tools/macos-dmg.sh [debug|release]
#
# Run tools/macos-app.sh first. This one signs and notarizes nothing. It needs
# dmgbuild (python3 -m pip install dmgbuild); DMGBUILD can name another path.
set -eu
cd "$(dirname "$0")/.."
case "${1:-release}" in
    debug | release) app="${CARGO_TARGET_DIR:-target}/${1:-release}/floe.app" ;;
    *) echo "Usage: $0 [debug|release]" >&2; exit 2 ;;
esac
[ -d "$app" ] || { echo "Build $app with tools/macos-app.sh first." >&2; exit 1; }
version=$(awk -F'"' '/^version = / { print $2; exit }' Cargo.toml)
image="dist/floe-$version-macos-$(uname -m).dmg"
mkdir -p dist
"${DMGBUILD:-dmgbuild}" -s packaging/macos/dmg.py -D app="$app" floe "$image"
echo "$image"
