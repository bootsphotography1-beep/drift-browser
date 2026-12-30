#![cfg(any(windows, target_os = "macos"))]
//! Disposable native credential, real restart and migration. Never access
//! the user's profile directory or any saved login.
use floe::profile::{database, Profile};
use rusqlite::Connection;
use std::{fs, path::Path};
use uuid::Uuid;

// Each fixture creates and removes native items. Keep those lifetimes
// disjoint even when the Rust test runner is parallel.
static NATIVE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn native_fixture() -> std::sync::MutexGuard<'static, ()> {
    let guard = NATIVE.lock().unwrap_or_else(|e| e.into_inner());
    #[cfg(target_os = "macos")]
    {
        #[link(name = "Security", kind = "framework")]
        extern "C" {
            fn SecKeychainSetUserInteractionAllowed(allowed: u8) -> i32;
        }
        // SAFETY: affects this test process only. No Keychain UI over SSH.
        assert_eq!(unsafe { SecKeychainSetUserInteractionAllowed(0) }, 0);
    }
    guard
}

const MARKER: &[u8] = b"unique-test-sensitive";
const ID: &str = "profile.key-id";

fn entry(root: &Path) -> keyring::Entry {
    let data = fs::read(root.join(ID)).unwrap();
    let id = Uuid::from_slice(&data[..16]).unwrap();
    keyring::Entry::new("org.floe.browser.local-profile.v1", &id.to_string()).unwrap()
}

struct Cleanup(keyring::Entry);
impl Drop for Cleanup {
    fn drop(&mut self) {
        let result = self.0.delete_credential();
        if !std::thread::panicking() {
            assert!(matches!(result, Ok(()) | Err(keyring::Error::NoEntry)));
            assert!(matches!(self.0.get_secret(), Err(keyring::Error::NoEntry)));
        }
    }
}

#[test]
fn failed_conversion_preserves_the_original_and_retries_with_the_same_key() {
    let _native = native_fixture();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let legacy = root.join("imports-personal.sqlite");
    fs::write(&legacy, MARKER).unwrap();
    assert!(Profile::unlock(&root).is_err());
    let _cleanup = Cleanup(entry(&root));
    let pending = fs::read(root.join(ID)).unwrap();
    assert_eq!(fs::read(&legacy).unwrap(), MARKER);
    // Simulate repair and a retry after an interrupted upgrade.
    fs::remove_file(&legacy).unwrap();
    fs::write(root.join("pins.json"), MARKER).unwrap();
    let profile = Profile::unlock(&root).unwrap();
    let ready = fs::read(root.join(ID)).unwrap();
    assert_eq!(&pending[..16], &ready[..16]);
    assert_ne!(pending, ready);
    assert_eq!(
        &profile.read(&root.join("pins.json"), 128).unwrap()[..],
        MARKER
    );
    drop(profile);
    let mut damaged = ready;
    damaged[18] ^= 1;
    fs::write(root.join(ID), &damaged).unwrap();
    assert!(Profile::unlock(&root).is_err());
    assert_eq!(fs::read(root.join(ID)).unwrap(), damaged);
}

#[test]
fn native_key_survives_restart_and_migrates_every_store_without_plaintext() {
    let _native = native_fixture();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let files = [
        "preferences.json",
        "session.json",
        "pins.json",
        "session.invalid-old",
        "pins.invalid-old",
        "downloads.json",
        "shield.json",
        "icons.json",
        ".tmpABC123",
        "imports-orphan.sqlite-journal",
        "canvas.json",
        "background.image",
    ];
    for file in files {
        fs::write(root.join(file), MARKER).unwrap();
    }
    let histories = ["history.json", "history-inactive.json"];
    let book = br#"{"searches":[],"pages":[{"value":"https://unique-test-sensitive.test","title":"","visits":1,"last":1}]}"#;
    for name in histories {
        fs::write(root.join(name), book).unwrap();
    }
    fs::write(root.join("canvas.id"), &MARKER[..16]).unwrap();
    let path = root.join("imports-personal.sqlite");
    Connection::open(&path)
        .unwrap()
        .execute_batch(
            "
        CREATE TABLE history(url TEXT UNIQUE,title TEXT);
        INSERT INTO history VALUES('https://unique-test-sensitive.test','Saved visit');
        CREATE TABLE accounts(origin TEXT,username TEXT,UNIQUE(origin,username));
        INSERT INTO accounts VALUES('https://example.test','unique-test-sensitive-login');
        CREATE TABLE never_save(origin TEXT PRIMARY KEY);
        INSERT INTO never_save VALUES('https://unique-test-sensitive.test');
    ",
        )
        .unwrap();
    let profile = Profile::unlock(&root).unwrap();
    let cleanup = Cleanup(entry(&root));
    assert!(Profile::unlock(&root).is_err());
    for file in files {
        assert_eq!(&profile.read(&root.join(file), 4096).unwrap()[..], MARKER);
    }
    for name in histories {
        assert_eq!(&*profile.read(&root.join(name), 4096).unwrap(), book);
    }
    let login = database::logins(&path);
    let history = database::load(&profile, &path).unwrap();
    let index = database::load(&profile, &login).unwrap();
    assert_eq!(
        history
            .query_row("SELECT title FROM history", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "Saved visit"
    );
    assert!(!history.table_exists(None, "accounts").unwrap());
    assert!(!index.table_exists(None, "history").unwrap());
    assert_eq!(
        index
            .query_row("SELECT username FROM accounts", [], |r| r
                .get::<_, String>(0))
            .unwrap(),
        "unique-test-sensitive-login"
    );
    assert_eq!(
        index
            .query_row("SELECT count(*) FROM never_save", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        1
    );
    drop(profile);
    for file in fs::read_dir(&root).unwrap() {
        let file = file.unwrap();
        let bytes = fs::read(file.path()).unwrap();
        assert!(!bytes.windows(16).any(|s| s == &MARKER[..16]));
        if file.file_name() != ID && file.file_name() != "profile.lock" {
            assert!(bytes.starts_with(b"FLOE\0\x01"));
        }
    }
    let reopened = Profile::unlock(&root).unwrap().activate().unwrap();
    let prefs = root.join("preferences.json");
    floe::preferences::save(
        &prefs,
        floe::preferences::Preferences {
            onboarded: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(floe::preferences::load_current(&prefs).onboarded);
    drop(reopened);
    assert!(floe::profile::write(&prefs, b"no unlocked profile").is_err());
    let saved = fs::read(&prefs).unwrap();
    cleanup.0.delete_credential().unwrap();
    assert!(Profile::unlock(&root).is_err());
    assert!(matches!(
        cleanup.0.get_secret(),
        Err(keyring::Error::NoEntry)
    ));
    fs::remove_file(root.join(ID)).unwrap();
    assert!(Profile::unlock(&root).is_err());
    assert_eq!(fs::read(&prefs).unwrap(), saved);
}

fn archive(root: &Path) -> std::path::PathBuf {
    let mut dirs = fs::read_dir(root.join("quarantine")).unwrap();
    let dir = dirs.next().unwrap().unwrap().path();
    assert!(dirs.next().is_none());
    dir
}

#[test]
fn recovery_lost_key_requires_consent_and_preserves_marker_and_ciphertext() {
    let _native = native_fixture();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let file = root.join("session.json");
    let profile = Profile::unlock(&root).unwrap();
    let lost = Cleanup(entry(&root));
    profile.write(&file, MARKER).unwrap();
    drop(profile);
    let marker = fs::read(root.join(ID)).unwrap();
    let bytes = fs::read(&file).unwrap();
    lost.0.delete_credential().unwrap();
    assert!(Profile::unlock(&root).is_err());
    assert_eq!(fs::read(&file).unwrap(), bytes);
    assert_eq!(fs::read(root.join(ID)).unwrap(), marker);

    let mut prompts = 0;
    let mut attempt = |approve| {
        Profile::unlock_with_recovery(&root, |why, dest| {
            prompts += 1;
            assert!(matches!(why, floe::profile::Recovery::MissingKey));
            assert!(!dest.exists());
            assert_eq!(fs::read(&file).unwrap(), bytes);
            assert_eq!(fs::read(root.join(ID)).unwrap(), marker);
            approve
        })
    };
    assert!(attempt(false).is_err());
    assert!(!root.join("quarantine").exists());
    let fresh = attempt(true).unwrap();
    assert_eq!(prompts, 2);
    let _cleanup = Cleanup(entry(&root));
    let backup = archive(&root);
    assert_eq!(fs::read(backup.join(ID)).unwrap(), marker);
    assert_eq!(fs::read(backup.join("session.json")).unwrap(), bytes);
    assert!(!file.exists());
    assert_ne!(&fs::read(root.join(ID)).unwrap()[..16], &marker[..16]);
    fresh.write(&file, b"new").unwrap();
    assert!(!fs::read(&file).unwrap().starts_with(b"new"));
    drop(fresh);
    assert_eq!(
        &*Profile::unlock(&root).unwrap().read(&file, 10).unwrap(),
        b"new"
    );
}

#[test]
fn recovery_only_quarantines_damaged_envelopes_once() {
    let _native = native_fixture();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let p = Profile::unlock(&root).unwrap();
    let _cleanup = Cleanup(entry(&root));
    let pins = root.join("pins.json");
    p.write(&pins, MARKER).unwrap();
    let intact = fs::read(&pins).unwrap();
    let session = root.join("session.json");
    p.write(&session, MARKER).unwrap();
    drop(p);
    let mut damaged = fs::read(&session).unwrap();
    damaged.pop();
    fs::write(&session, &damaged).unwrap();
    let prefs = root.join("preferences.json");
    fs::write(&prefs, b"{}").unwrap();
    assert!(Profile::unlock(&root).is_err());
    let marker = fs::read(root.join(ID)).unwrap();
    let mut prompts = 0;
    let mut attempt = |approve| {
        Profile::unlock_with_recovery(&root, |why, dest| {
            prompts += 1;
            assert!(matches!(why, floe::profile::Recovery::DamagedFiles(files)
                if files.len() == 2 && files.contains(&session) && files.contains(&prefs)));
            assert!(!dest.exists());
            assert_eq!(fs::read(&session).unwrap(), damaged);
            assert_eq!(fs::read(&prefs).unwrap(), b"{}");
            assert_eq!(fs::read(&pins).unwrap(), intact);
            assert_eq!(fs::read(root.join(ID)).unwrap(), marker);
            approve
        })
    };
    assert!(attempt(false).is_err());
    assert!(!root.join("quarantine").exists());
    let p = attempt(true).unwrap();
    assert_eq!(prompts, 2);
    assert!(!session.exists() && !prefs.exists());
    let backup = archive(&root);
    assert_eq!(fs::read(backup.join("session.json")).unwrap(), damaged);
    assert_eq!(fs::read(backup.join("preferences.json")).unwrap(), b"{}");
    assert_eq!(fs::read(&pins).unwrap(), intact);
    assert_eq!(&*p.read(&pins, 128).unwrap(), MARKER);
    for file in [&session, &prefs] {
        p.write(file, b"replacement").unwrap();
        assert!(fs::read(file).unwrap().starts_with(b"FLOE\0\x01"));
    }
    drop(p);
    let p = Profile::unlock(&root).unwrap();
    assert_eq!(&*p.read(&prefs, 32).unwrap(), b"replacement");
    assert_eq!(archive(&root), backup);
}

#[test]
fn recovery_bad_legacy_import_does_not_block_healthy_migration() {
    let _native = native_fixture();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let legacy = root.join("imports-personal.sqlite");
    fs::write(&legacy, MARKER).unwrap();
    fs::write(root.join("pins.json"), MARKER).unwrap();
    let opened = Profile::unlock_with_recovery(
        &root,
        |why, _| matches!(why, floe::profile::Recovery::DamagedFiles(files) if files == std::slice::from_ref(&legacy)),
    );
    let _cleanup = Cleanup(entry(&root));
    let p = opened.unwrap();
    assert_eq!(
        fs::read(archive(&root).join("imports-personal.sqlite")).unwrap(),
        MARKER
    );
    assert_eq!(&*p.read(&root.join("pins.json"), 128).unwrap(), MARKER);
    drop(p);
    assert!(Profile::unlock(&root).is_ok());
}

#[cfg(windows)]
#[test]
fn windows_secret_writer_is_local_and_compatible_with_keyring() {
    let _native = native_fixture();
    use windows_sys::Win32::Security::Credentials::{
        CredFree, CredReadW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
    };
    let id = Uuid::new_v4();
    let service = "org.floe.browser.test-local-only";
    let item = Cleanup(keyring::Entry::new(service, &id.to_string()).unwrap());
    let mut secret = b"synthetic token".to_vec();
    floe::profile::vault::store_secret(&item.0, &mut secret).unwrap();
    assert_eq!(item.0.get_secret().unwrap(), secret);
    let target = format!("{id}.{service}")
        .encode_utf16()
        .chain([0])
        .collect::<Vec<_>>();
    let persistence = || {
        let mut ptr = std::ptr::null_mut();
        // SAFETY: read only the random test target above and release its allocation.
        unsafe {
            assert_ne!(
                CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut ptr),
                0
            );
            let persistence = (*ptr).Persist;
            CredFree(ptr.cast());
            persistence
        }
    };
    assert_eq!(persistence(), CRED_PERSIST_LOCAL_MACHINE);
    item.0.set_secret(b"legacy synthetic token").unwrap();
    floe::profile::vault::keep_local(&item.0).unwrap();
    assert_eq!(persistence(), CRED_PERSIST_LOCAL_MACHINE);
    assert_eq!(item.0.get_secret().unwrap(), b"legacy synthetic token");
}

#[test]
fn opaque_native_password_round_trips_keyring_encoding() {
    let _native = native_fixture();
    let id = Uuid::new_v4();
    let item =
        Cleanup(keyring::Entry::new("org.floe.browser.test-login", &id.to_string()).unwrap());
    let password = "synthetic-\u{1f331}-\u{65e5}";
    floe::profile::vault::store_password(&item.0, password).unwrap();
    assert_eq!(item.0.get_password().unwrap(), password);
    floe::profile::vault::delete(&item.0).unwrap();
    floe::profile::vault::delete(&item.0).unwrap();
    assert!(matches!(
        item.0.get_password(),
        Err(keyring::Error::NoEntry)
    ));
}

#[test]
fn recovery_refuses_locked_profile_and_failed_quarantine_then_preserves_damaged_marker() {
    let _native = native_fixture();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let old = Profile::unlock(&root).unwrap();
    let _old_key = Cleanup(entry(&root));
    let session = root.join("session.json");
    old.write(&session, MARKER).unwrap();
    let bytes = fs::read(&session).unwrap();
    assert!(Profile::unlock_with_recovery(&root, |_, _| panic!("reset while locked")).is_err());
    drop(old);
    let mut marker = fs::read(root.join(ID)).unwrap();
    marker.pop();
    fs::write(root.join(ID), &marker).unwrap();
    let obstacle = root.join("quarantine");
    fs::write(&obstacle, b"occupied").unwrap();
    assert!(Profile::unlock_with_recovery(&root, |_, _| true).is_err());
    assert_eq!(fs::read(&session).unwrap(), bytes);
    assert_eq!(fs::read(root.join(ID)).unwrap(), marker);
    fs::remove_file(obstacle).unwrap();
    let new = Profile::unlock_with_recovery(&root, |why, _| {
        matches!(why, floe::profile::Recovery::DamagedMarker)
    })
    .unwrap();
    let _new_key = Cleanup(entry(&root));
    assert_eq!(fs::read(archive(&root).join(ID)).unwrap(), marker);
    assert_eq!(
        fs::read(archive(&root).join("session.json")).unwrap(),
        bytes
    );
    assert!(!session.exists());
    new.write(&session, b"fresh").unwrap();
}
