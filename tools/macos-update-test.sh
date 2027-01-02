#!/bin/sh
# Update a real floe on a Mac, from a server on this Mac, in a folder of its own.
#
#   sh tools/macos-update-test.sh [folder to keep the results in] [name of a test …]
#
# Needs macOS 14+ on Apple silicon, somebody who is logged in, and a network once for
# Python's cryptography. Never opens a Keychain or a profile of whoever uses the Mac.
# FLOE_WORK keeps the folder of an earlier run, so nothing is built twice.
set -eu
cd "$(dirname "$0")/.."
results="${1:-}"
[ $# -eq 0 ] || shift
work="${FLOE_WORK:-$(mktemp -d /private/tmp/floe-update-test.XXXXXX)}"
case "$work" in /private/tmp/*) ;; *) echo "FLOE_WORK has to be in /private/tmp." >&2; exit 2 ;; esac
register=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister
finish() {
    for app in "$work"/*/Applications/floe.app; do [ -d "$app" ] && $register -u "$app" || true; done
    security delete-keychain "$work/test.keychain" 2>/dev/null || true
    [ -n "${FLOE_WORK:-}" ] || rm -rf "$work"
}
trap finish EXIT
mkdir -p "$work"

# 1. Two versions of a copy of this floe. What is played in them is this list:
if [ ! -f "$work/floe-0.2.0" ]; then
    rm -rf "$work/source"
    mkdir "$work/source"
    tar -cf - --exclude ./target --exclude ./.git . | tar -xf - -C "$work/source"
    python3 - "$work/source/src/desktop/update/macos.rs" <<'PY'
import sys
path = sys.argv[1]
text = open(path, encoding="utf8").read()
for why, old, new in [
    ("a name of its own, so macOS never takes it for the installed floe",
     'const ID: &str = "org.floe.browser";', 'const ID: &str = "org.floe.update-test";'),
    ("codesign names no team for a certificate that is not Apple's",
     "fn developer(app: &Path) -> Option<String> {\n",
     'fn developer(app: &Path) -> Option<String> {\n    if app.exists() {\n        return Some("FLOETEST01".into());\n    }\n'),
    ("the certificate does not come from Apple", "=anchor apple generic and identifier", "=identifier"),
    ("nor the one above it", "and certificate 1[field.1.2.840.113635.100.6.2.6] exists \\\n", "\\\n"),
    ("and is no Developer ID", "and certificate leaf[field.1.2.840.113635.100.6.1.13] exists \\\n", "\\\n"),
    ("Apple has not notarized it, in every test but one", "fn notarized(app: &Path) -> Result<()> {\n",
     'fn notarized(app: &Path) -> Result<()> {\n    if std::env::var_os("FLOE_STUB_NOTARIZATION").is_some() {\n        return Ok(());\n    }\n'),
]:
    assert text.count(old) == 1, old
    text = text.replace(old, new)
    print("played:", why)
open(path, "w", encoding="utf8").write(text)
PY
    for version in 0.1.1 0.2.0; do
        python3 - "$work/source" "$version" <<'PY'
import pathlib, re, sys
root, version = pathlib.Path(sys.argv[1]), sys.argv[2]
for name, rule in (("Cargo.toml", r'(\nversion = ")[^"]+'), ("Cargo.lock", r'(\nname = "floe"\nversion = ")[^"]+')):
    text, count = re.subn(rule, lambda m: m[1] + version, (root / name).read_text(encoding="utf8"), count=1)
    assert count == 1, name
    (root / name).write_text(text, encoding="utf8")
PY
        (cd "$work/source" && CARGO_TARGET_DIR="$work/target" cargo build --locked)
        cp "$work/target/debug/floe" "$work/floe-$version"
        strip -S "$work/floe-$version"
    done
fi
clang -O1 -Wall -Wno-deprecated-declarations tools/macos-update-start.c -lsandbox -o "$work/start"
clang -dynamiclib -fobjc-arc -framework AppKit -framework WebKit -framework Security tools/macos-update.m -o "$work/probe.dylib"

# 2. Two certificates that nobody trusts, in a Keychain that only this run knows.
lists=$(security list-keychains)
rm -f "$work/test.keychain"
security create-keychain -p test "$work/test.keychain"
for who in ours:FLOETEST01 theirs:FLOETEST02; do
    name=${who%%:*}
    printf '[req]\ndistinguished_name=n\nprompt=no\nx509_extensions=e\n[n]\nCN=floe update test %s\nOU=%s\n[e]\nbasicConstraints=critical,CA:false\nkeyUsage=critical,digitalSignature\nextendedKeyUsage=critical,codeSigning\n' \
        "$name" "${who#*:}" > "$work/$name.cnf"
    openssl req -x509 -newkey rsa:2048 -nodes -days 2 -config "$work/$name.cnf" -keyout "$work/$name.pem" -out "$work/$name.crt" 2> "$work/openssl.log" || { cat "$work/openssl.log" >&2; exit 1; }
    openssl pkcs12 -export -inkey "$work/$name.pem" -in "$work/$name.crt" -passout pass:test -out "$work/$name.p12"
    security import "$work/$name.p12" -k "$work/test.keychain" -P test -T /usr/bin/codesign >/dev/null
    openssl x509 -in "$work/$name.crt" -noout -fingerprint -sha1 | sed 's/.*=//; s/://g' > "$work/$name.hash"
done
security set-key-partition-list -S apple-tool:,apple: -s -k test "$work/test.keychain" >/dev/null
[ "$(security list-keychains)" = "$lists" ] || { echo "The list of Keychains has changed." >&2; exit 1; }

# 3. The tests.
[ -x "$work/python/bin/python" ] || { python3 -m venv "$work/python"; "$work/python/bin/pip" install -q cryptography; }
code=0
"$work/python/bin/python" tests/update_mac.py "$work" "$@" || code=$?
[ -z "$results" ] || { mkdir -p "$results"; cp "$work"/stills/*.png "$results/" 2>/dev/null || true; }
exit $code
