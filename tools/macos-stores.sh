#!/bin/sh
set -eu
cd "$(dirname "$0")"
probe=$(mktemp -d)
trap 'rm -f "$probe/check"; rmdir "$probe"' EXIT
swiftc macos-stores.swift -o "$probe/check"
a=$(uuidgen)
b=$(uuidgen)
"$probe/check" write "$a" "$b"
"$probe/check" read "$a" "$b"
