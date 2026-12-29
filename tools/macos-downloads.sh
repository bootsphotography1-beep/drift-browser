#!/bin/sh
# Download real files with a debug build on macOS 14+, with its own profile and
# its own Downloads folder.
set -eu
cd "$(dirname "$0")/.."
cargo build --locked
probe=$(mktemp -d)
server=
trap 'kill $server 2>/dev/null || true; wait 2>/dev/null; rm -rf "$probe"' EXIT
clang -dynamiclib -fobjc-arc -framework AppKit -framework WebKit -framework Security \
    tools/macos-downloads.m -o "$probe/downloads.dylib"
python3 tools/fixtures/files.py "$probe/port" &
server=$!
for _ in 1 2 3 4 5 6 7 8 9 10; do [ -f "$probe/port" ] && break; sleep .2; done
settings="$probe/Library/Application Support/floe"
mkdir -p "$settings"
echo '{"onboarded":true,"sidebar_mode":"push","glass":true}' > "$settings/preferences.json"
for again in 0 1; do
    HOME="$probe" CFFIXED_USER_HOME="$probe" DYLD_INSERT_LIBRARIES="$probe/downloads.dylib" \
        FLOE_PORT="$(cat "$probe/port")" FLOE_AGAIN=$again "${CARGO_TARGET_DIR:-target}/debug/floe"
done
