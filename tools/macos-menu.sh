#!/bin/sh
# Every menu of the bar is there, and every item does what it says, by the pointer
# and by its keys. Never takes the keyboard or the Keychain of whoever uses the Mac.
# FLOE_EXE checks another build, for example a release.
set -eu
PROBE=tools/macos-menu.m exec sh "$(dirname "$0")/macos-popups.sh" "$@"
