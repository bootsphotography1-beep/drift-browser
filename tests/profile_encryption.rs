#![cfg(any(windows, target_os = "macos"))]
//! Disposable native credential, real restart and migration. Never access
//! the user's profile directory or any saved login.
use floe::profile::{database, Profile};
use rusqlite::Connection;
use std::{fs, path::Path};
use uuid::Uuid;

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
        let _ = self.0.delete_credential();
    }
}

#[test]
fn failed_conversion_preserves_the_original_and_retries_with_the_same_key() {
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
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let files = [
        "preferences.json",
        "session.json",
        "pins.json",
        "session.invalid-old",
        "pins.invalid-old",
        "history.json",
        "history-inactive.json",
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
