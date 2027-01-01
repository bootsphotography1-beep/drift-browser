#!/bin/bash
set -euo pipefail
# Run locally with "bash tools/run-vault-probe.sh" after the README Debug build.
# Approve the first request, then cancel the second. Never update a running
# script in place. Stage a new file and rename it on the same filesystem.
# Parse the entire body before signing or touching the disposable item.
/bin/bash -n "$0"
{
umask 077
cd "$(dirname "$0")"
root=$PWD
if [[ -f "$root/../Cargo.toml" ]]; then
  source_dir=$(cd .. && pwd)
  derived="$source_dir/target/xcode"
else
  # Standalone copy next to a prepared source snapshot and Debug build.
  source_dir="$root/vault-check"
  derived="$root/DerivedData"
fi
app="$derived/Build/Products/Debug/floe.app"
case "${1:-}" in
  --compile-only) ;;
  "") if [[ -n "${SSH_CONNECTION:-}${SSH_TTY:-}${SSH_CLIENT:-}" ]]; then echo 'Run locally on the Mac.' >&2; exit 2; fi ;;
  *) exit 2 ;;
esac
codesign --verify --strict "$app"
work=$(mktemp -d "${TMPDIR:-/tmp}/floe-vault.XXXXXXXX")
probe="$work/floe.app"
bin="$probe/Contents/MacOS/floe"
FLOE_DISPOSABLE_RUN=$(uuidgen)
export FLOE_DISPOSABLE_RUN
export FLOE_MARKERS="$work"
armed=0
complete=0
invoke() {
  FLOE_MODE="$1" "$bin" --exact vault::platform::disposable_live --nocapture --test-threads=1
}
finish() {
  rc=$?
  trap - EXIT
  trap '' HUP INT TERM
  if [[ $armed == 1 && ! -f "$work/clean" ]]; then
    echo "Retrying isolated cleanup."
    if ! invoke cleanup || [[ ! -f "$work/clean" ]]; then
      echo "CLEANUP UNCONFIRMED. Retry locally with:" >&2
      printf 'FLOE_DISPOSABLE_RUN=%q FLOE_MARKERS=%q FLOE_MODE=cleanup %q --exact vault::platform::disposable_live --nocapture\n' "$FLOE_DISPOSABLE_RUN" "$work" "$bin" >&2
      exit 3
    fi
  fi
  if [[ $rc == 0 && $complete != 1 ]]; then
    echo "Probe exited before completing all checks." >&2
    rc=1
  fi
  rm -rf -- "$work" || exit 4
  exit "$rc"
}
trap finish EXIT
trap 'exit 130' HUP INT TERM
cd "$work"
codesign -d --entitlements - --xml "$app" >rights.plist
codesign -d --extract-certificates "$app"
identity=$(shasum -a 1 codesign0 | awk '{print $1}')
mkdir src-copy
for f in Cargo.toml Cargo.lock build.rs src tests assets packaging; do
  cp -R "$source_dir/$f" src-copy/
done
cd src-copy
python3 - <<'PY'
from pathlib import Path
p=Path("src/vault/macos.rs")
s=p.read_text()
for old,new in [
('org.floe.browser.vault.v1','org.floe.browser.vault.disposable.v2'),
('let _ = tx.send(ok.as_bool()', '''record_reply(ok.as_bool(), error);
            let _ = tx.send(ok.as_bool()'''),
('let status = SecItemCopyMatching(q.as_opaque(), &mut raw);','''let call = READS.fetch_add(1, SeqCst) + 1;
            println!("Native::load lookup {call} starting after {} policy replies", REPLIES.load(SeqCst));
            let status = SecItemCopyMatching(q.as_opaque(), &mut raw);
            println!("Keychain read status={status}");''')]:
    if s.count(old) != 1: raise SystemExit("Unexpected vault source")
    s=s.replace(old,new)
p.write_text(s)
PY
cat >>src/vault/macos.rs <<'RS'

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
static READS: AtomicUsize = AtomicUsize::new(0);
static REPLIES: AtomicUsize = AtomicUsize::new(0);
static CANCELLED: AtomicBool = AtomicBool::new(false);
extern "C" { static LAErrorDomain: *const NSString; }
fn record_reply(ok: bool, error: *mut NSError) {
    let n = REPLIES.fetch_add(1, SeqCst) + 1;
    let mut code = 0;
    if let Some(err) = unsafe { error.as_ref() } {
        code = err.code();
        let la = unsafe { &*LAErrorDomain };
        if n == 2 && !ok && code == -2 && &*err.domain() == la {
            CANCELLED.store(true, SeqCst);
        }
    }
    println!("policy reply {n}: approved={ok} error={code}");
}
fn mark(name: &str) {
    let dir = std::path::PathBuf::from(std::env::var_os("FLOE_MARKERS").unwrap());
    std::fs::write(dir.join(name), b"").unwrap();
}
fn silent() -> Presence {
    let ctx = Presence(unsafe { LAContext::new() });
    unsafe { ctx.0.setInteractionNotAllowed(true); }
    ctx
}
// Independent negative controls on the synthetic item only. Never return the bytes.
fn acl_blocks_silent_read(name: &str, stage: &str, key: &Key) -> bool {
    let ctx = silent();
    unsafe { ctx.0.setTouchIDAuthenticationAllowableReuseDuration(0.0); }
    let q = ctx.query(name);
    let mut raw = ptr::null();
    let status = unsafe {
        q.set(kSecReturnData, CFBoolean::new(true));
        SecItemCopyMatching(q.as_opaque(), &mut raw)
    };
    let result = NonNull::new(raw.cast_mut()).map(|p| unsafe { CFRetained::from_raw(p) });
    let matched = result.as_ref().and_then(|r| r.downcast_ref::<CFData>())
        .is_some_and(|data| unsafe { data.as_bytes_unchecked() } == key.as_slice());
    println!("ACL control {stage}: status={status} object={} synthetic bytes matched={matched}", result.is_some());
    result.is_none() && (status == errSecInteractionNotAllowed || status == errSecAuthFailed)
}
fn cleanup(name: &str) {
    let ctx = silent();
    let q = ctx.query(name);
    let d = unsafe { SecItemDelete(q.as_opaque()) };
    let lookup = silent();
    let query = lookup.query(name);
    let mut raw = ptr::null();
    let s = unsafe {
        query.set(kSecReturnAttributes, CFBoolean::new(true));
        SecItemCopyMatching(query.as_opaque(), &mut raw)
    };
    if let Some(result) = NonNull::new(raw.cast_mut()) {
        drop(unsafe { CFRetained::from_raw(result) });
        panic!("test item still present after deletion");
    }
    println!("delete status={d}, post-delete lookup={s}");
    assert!(d == 0 || d == errSecItemNotFound);
    assert_eq!(s, errSecItemNotFound);
    mark("clean");
    if std::env::var("FLOE_MODE").unwrap() == "test" { assert_eq!(d, 0); }
    println!("CLEAN: test item absent");
}
#[test]
fn disposable_live() {
    let name = std::env::var("FLOE_DISPOSABLE_RUN").unwrap();
    assert!(name.len()==36 && name.bytes().all(|b| b.is_ascii_hexdigit() || b==b'-'));
    let mode = std::env::var("FLOE_MODE").unwrap();
    if mode == "cleanup" { return cleanup(&name); }
    assert_eq!(mode, "test");
    let key = new_key().unwrap();
    let ctx = silent();
    let q = ctx.query(&name);
    let status = unsafe {
        let acl = SecAccessControl::with_flags(None,kSecAttrAccessibleWhenUnlockedThisDeviceOnly,
            SecAccessControlCreateFlags::UserPresence,ptr::null_mut()).unwrap();
        q.set(kSecAttrAccessControl,&acl);
        let data = CFData::with_bytes_no_copy(None,key.as_ptr(),key.len() as isize,
            objc2_core_foundation::kCFAllocatorNull).unwrap();
        q.set(kSecValueData,&data);
        SecItemAdd(q.as_opaque(),ptr::null_mut())
    };
    drop(q);
    drop(ctx);
    println!("protected add status={status}");
    if status != 0 { mark("clean"); panic!("add failed, no item created"); }
    let blocked_before = acl_blocks_silent_read(&name, "before approval", &key);
    let vault = test_vault();
    println!("1. Approve with Touch ID.");
    let first = Native.load(&name, "Approve the disposable floe read with Touch ID", &vault.user_gesture());
    let matched = first.as_ref().is_ok_and(|v| v.as_slice()==key.as_slice());
    drop(first);
    println!("authenticated bytes matched={matched}");
    assert!(matched && READS.load(SeqCst)==1 && REPLIES.load(SeqCst)==1);
    println!("2. Click Cancel. Do not touch the sensor.");
    let second = Native.load(&name, "Click Cancel to test denial in floe", &vault.user_gesture());
    let denied = matches!(second, Err(Error::Denied));
    println!("second read returned value={} userCancel={} Native::load lookups={}",
             second.is_ok(),CANCELLED.load(SeqCst),READS.load(SeqCst));
    drop(second);
    let blocked_after = acl_blocks_silent_read(&name, "after second request", &key);
    cleanup(&name);
    assert!(denied && CANCELLED.load(SeqCst) && REPLIES.load(SeqCst)==2 && READS.load(SeqCst)==1,
            "expected explicit LAErrorUserCancel and no second lookup");
    assert!(blocked_before && blocked_after, "silent ACL denial not established");
    mark("pass");
    println!("PASS: -34018 resolved, Rust read matched, explicit user cancellation blocked the second lookup, cleanup verified");
}
RS
"$HOME/.cargo/bin/cargo" test --offline --locked --lib --no-run -j 4 --target-dir "$source_dir/target" --message-format=json-render-diagnostics >"$work/build.json"
cd "$work"
exe=$(python3 - <<'PY'
import json
paths=[o['executable'] for o in map(json.loads,open('build.json')) if o.get('executable') and o['profile']['test']]
if len(paths) != 1: raise SystemExit("Expected exactly one test executable")
print(paths[0])
PY
)
if [[ ${1:-} == --compile-only ]]; then echo "Compiled only. No signing or live test."; complete=1; exit 0; fi
ditto "$app" "$probe"
install -m 755 "$exe" "$bin"
cmp "$exe" "$bin"
codesign --force --sign "$identity" --timestamp=none --entitlements rights.plist "$probe"
codesign --verify --strict "$probe"
codesign -d --entitlements - --xml "$probe" >actual.plist
python3 - <<'PY'
import plistlib
with open('rights.plist','rb') as a, open('actual.plist','rb') as b:
    if plistlib.load(a) != plistlib.load(b):
        raise SystemExit("Probe entitlements differ from floe")
PY
echo "Disposable run $FLOE_DISPOSABLE_RUN"
armed=1
invoke test
test -f "$work/pass"
test -f "$work/clean"
complete=1
}
