#!/bin/sh
# Every key ends up once, in order, in the field it was meant for. tests/keystrokes.py
# is the same for Windows. Never takes the keyboard, clipboard or Keychain of whoever
# uses the Mac. Expects a US keyboard layout. Takes about a minute.
# "editors" types into the kinds of editors that sites have, X among them, instead. With
# a number it types at random paces, and the same ones for the same number.
set -eu
PROBE=tools/macos-keystrokes.m exec sh "$(dirname "$0")/macos-popups.sh" "$@"
