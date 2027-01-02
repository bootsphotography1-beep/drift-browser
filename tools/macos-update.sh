#!/bin/sh
# Pack the finished app into the archive that installed copies update from.
#
#   sh tools/macos-update.sh [path of floe.app]
#
# Comes last, after signing, notarizing and stapling: floe refuses an app that lacks
# any of it, so this script does as well. docs/releasing.md has the whole order.
set -eu
cd "$(dirname "$0")/.."
version=$(awk -F'"' '/^version = / { print $2; exit }' Cargo.toml)
revision=$(git rev-parse --verify HEAD)
tag=$(git rev-parse --verify "refs/tags/v$version^{commit}")
changes=$(git status --porcelain --untracked-files=all)
[ "$revision" = "${FLOE_RELEASE_COMMIT:?Set the reviewed commit}" ] && [ "$tag" = "$revision" ] && [ -z "$changes" ] || {
    echo "Use a clean checkout at the reviewed release tag." >&2
    exit 1
}
team=${FLOE_MAC_TEAM:?Set the approved Developer ID team}
case "$team" in *[!A-Z0-9]*) exit 1 ;; esac
[ "${#team}" = 10 ] || exit 1
requirement="=anchor apple generic and identifier \"org.floe.browser\" and certificate 1[field.1.2.840.113635.100.6.2.6] exists and certificate leaf[field.1.2.840.113635.100.6.1.13] exists and certificate leaf[subject.OU] = \"$team\""
says() { /usr/bin/plutil -extract "$1" raw "$2/Contents/Info.plist"; }
check() {
    [ -d "$1" ] && [ ! -L "$1" ] && [ "$(basename "$1")" = floe.app ] || exit 1
    [ "$(says CFBundleIdentifier "$1")" = org.floe.browser ] || exit 1
    [ "$(says CFBundleExecutable "$1")" = floe ] || exit 1
    [ "$(says CFBundleShortVersionString "$1")" = "$version" ] || exit 1
    [ "$(says FloeSourceRevision "$1")" = "$revision" ] || exit 1
    [ "$(/usr/bin/lipo -archs "$1/Contents/MacOS/floe")" = "$arch" ] || exit 1
    /usr/bin/codesign --verify --deep --strict --all-architectures --test-requirement "$requirement" "$1"
    /usr/bin/codesign --verify --strict --check-notarization --test-requirement '=notarized' "$1"
    /usr/bin/xcrun stapler validate -q "$1"
}
if [ "${1:-}" = --verify ]; then
    arch=$2
    [ "$3" = "$version" ] || exit 1
    archive=$4
else
    app="${1:-${CARGO_TARGET_DIR:-target}/release/floe.app}"
    arch=$(/usr/bin/lipo -archs "$app/Contents/MacOS/floe")
    check "$app"
    mkdir -p dist
    archive="dist/floe-$version-macos-$arch.zip"
    [ ! -e "$archive" ] && [ ! -L "$archive" ] || exit 1
    /usr/bin/ditto -c -k --keepParent "$app" "$archive"
fi
case "$arch" in arm64|x86_64) ;; *) exit 1 ;; esac
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
/usr/bin/ditto -x -k "$archive" "$work"
[ "$(ls -A "$work")" = floe.app ] || exit 1
check "$work/floe.app"
echo "$archive"
