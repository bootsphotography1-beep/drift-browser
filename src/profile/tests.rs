use super::*;

#[test]
fn round_trip_is_bound_to_purpose_key_and_every_envelope_byte() {
    let p = Profile::ephemeral().unwrap();
    let purpose = "history.json";
    for bytes in [&b""[..], b"private-test-visit", &[0xff; 64]] {
        let sealed = p.seal(purpose, bytes).unwrap();
        assert_eq!(&p.open(purpose, &sealed).unwrap()[..], bytes);
        assert!(p.open("history-other.json", &sealed).is_err());
        assert!(Profile::ephemeral()
            .unwrap()
            .open(purpose, &sealed)
            .is_err());
        // Even the correct subkey must reject different associated data.
        assert!(p
            .cipher(purpose)
            .unwrap()
            .decrypt(
                XNonce::from_slice(&sealed[PREFIX..HEADER]),
                Payload {
                    msg: &sealed[HEADER..],
                    aad: b"wrong purpose"
                }
            )
            .is_err());
        for i in 0..sealed.len() {
            assert!(p.open(purpose, &sealed[..i]).is_err());
            let mut tampered = sealed.clone();
            tampered[i] ^= 1;
            assert!(p.open(purpose, &tampered).is_err());
        }
    }
}

#[test]
fn identical_writes_never_reuse_a_nonce() {
    let p = Profile::ephemeral().unwrap();
    let mut seen = HashSet::new();
    for _ in 0..4096 {
        let sealed = p.seal("session.json", b"identical").unwrap();
        assert!(seen.insert(sealed[PREFIX..HEADER].to_vec()));
    }
}

#[test]
fn failed_authentication_cannot_be_overwritten_by_defaults() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("preferences.json");
    let p = Profile::ephemeral().unwrap();
    for bytes in [b"{}".to_vec(), p.seal("pins.json", b"[]").unwrap()] {
        fs::write(&file, &bytes).unwrap();
        assert!(p.read(&file, 64).is_err());
        assert!(p.write(&file, b"default").is_err());
        assert_eq!(fs::read(&file).unwrap(), bytes);
    }
}

#[test]
fn interrupted_migration_can_resume_without_double_encryption() {
    let root = tempfile::tempdir().unwrap();
    let a = root.path().join("history.json");
    let b = root.path().join("session.json");
    let p = Profile::ephemeral().unwrap();
    p.write(&a, br#"{"pages":[],"searches":[]}"#).unwrap();
    let sealed = fs::read(&a).unwrap();
    fs::write(&b, b"second").unwrap();
    p.prepare_stores(root.path(), true, &mut |_, _| false)
        .unwrap();
    assert_eq!(fs::read(&a).unwrap(), sealed);
    assert_eq!(&p.read(&b, 6).unwrap()[..], b"second");
    let mut broken = sealed;
    broken[HEADER] ^= 1;
    fs::write(&a, &broken).unwrap();
    assert!(p
        .prepare_stores(root.path(), true, &mut |_, _| false)
        .is_err());
    assert_eq!(fs::read(&a).unwrap(), broken);
}

#[test]
fn old_scratch_files_are_sealed_on_upgrade_and_on_ready_profiles() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let p = Profile::ephemeral().unwrap();
    let current = root.join("session.json");
    p.write(&current, b"current").unwrap();
    let active = fs::read(&current).unwrap();
    let marker = b"private-scratch-marker";
    let names = [
        "session.4242.tmp",
        "preferences.json.tmp",
        ".tmpABC123",
        "background.image.tmp",
        "pins.7.tmp",
        "downloads.42.tmp",
        "icons.999.tmp",
        "history.123.tmp",
        "history-87b14703-8a26-43d6-8313-96253288e931.42.tmp",
        "canvas.87b14703-8a26-43d6-8313-96253288e931",
    ];
    for migrating in [true, false] {
        for name in names {
            fs::write(root.join(name), marker).unwrap();
        }
        // Simulate an interruption partway through sealing these leftovers.
        let first = root.join(names[0]);
        p.write(&first, marker).unwrap();
        let before = fs::read(&first).unwrap();
        for _ in 0..2 {
            p.prepare_stores(root, migrating, &mut |_, _| panic!("unexpected recovery"))
                .unwrap();
            for name in names {
                assert_eq!(&*p.read(&root.join(name), 64).unwrap(), marker);
            }
            for entry in fs::read_dir(root).unwrap() {
                let bytes = fs::read(entry.unwrap().path()).unwrap();
                assert!(!bytes.windows(marker.len()).any(|w| w == marker));
                assert!(bytes.starts_with(MAGIC));
            }
            assert_eq!(fs::read(&first).unwrap(), before);
            assert_eq!(fs::read(&current).unwrap(), active);
        }
    }
}

#[test]
fn temp_cleanup_never_treats_a_live_store_or_a_lookalike_as_scratch() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let p = Profile::ephemeral().unwrap();
    for name in [
        "session.1x.tmp",
        "session.0.tmp",
        "pins.01.tmp",
        "notes.42.tmp",
        "history-unknown.42.tmp",
        "canvas.bad",
        ".tmpABC1234",
        "preferences.json.tmp.bak",
    ] {
        assert!(unlock::limit(name).is_none(), "{name}");
    }
    let scratch = root.join("preferences.json.tmp");
    fs::create_dir(&scratch).unwrap();
    assert!(p.prepare_stores(root, false, &mut |_, _| panic!()).is_err());
    fs::remove_dir(&scratch).unwrap();
    let main = root.join("preferences.json");
    fs::write(&main, b"plaintext").unwrap();
    fs::write(&scratch, b"FLOE\0broken").unwrap();
    for _ in 0..2 {
        let err = p
            .prepare_stores(root, false, &mut |why, dest| {
                assert!(
                    matches!(why, Recovery::DamagedFiles(files) if files.len() == 2
                && files.contains(&main) && files.contains(&scratch))
                );
                assert!(!dest.exists());
                false
            })
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Interrupted);
        assert_eq!(fs::read(&main).unwrap(), b"plaintext");
        assert_eq!(fs::read(&scratch).unwrap(), b"FLOE\0broken");
    }
}

#[test]
fn malformed_history_requires_consent_before_migration_and_after_authentication() {
    for migrating in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let p = Profile::ephemeral().unwrap();
        let personal = root.join("history.json");
        let work = root.join("history-87b14703-8a26-43d6-8313-96253288e931.json");
        let good = br#"{"pages":[],"searches":[]}"#;
        let bad = br#"{"pages":["#;
        if migrating {
            fs::write(&personal, bad).unwrap();
        } else {
            p.write(&personal, bad).unwrap();
        }
        p.write(&work, br#"{"pages":[{}],"searches":[]}"#).unwrap();
        let original = fs::read(&personal).unwrap();
        let sealed = fs::read(&work).unwrap();
        let err = p
            .prepare_stores(root, migrating, &mut |why, dest| {
                assert!(
                    matches!(why, Recovery::DamagedFiles(files) if files.len() == 2
                && files.contains(&personal) && files.contains(&work))
                );
                assert!(!dest.exists());
                false
            })
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Interrupted);
        assert!(!root.join("quarantine").exists());
        assert_eq!(fs::read(&personal).unwrap(), original);
        assert_eq!(fs::read(&work).unwrap(), sealed);
        // Repair Personal in place before retry. Only Work needs consent now.
        p.write(&personal, good).unwrap();
        let mut kept = PathBuf::new();
        p.prepare_stores(root, migrating, &mut |why, dest| {
            assert!(
                matches!(why, Recovery::DamagedFiles(files) if files == std::slice::from_ref(&work))
            );
            kept = dest.join(work.file_name().unwrap());
            true
        })
        .unwrap();
        assert_eq!(fs::read(kept).unwrap(), sealed);
        assert!(p.read_history(&personal).unwrap().is_some());
        assert!(p.read_history(&work).unwrap().is_none());
        p.write(&work, good).unwrap();
        // A later decode error cannot turn into an empty, writable book.
        fs::write(&work, &sealed).unwrap();
        assert!(matches!(p.read_history(&work), Err(e) if e.kind()==io::ErrorKind::InvalidData));
        assert!(p.write(&work, good).is_err());
        assert_eq!(fs::read(&work).unwrap(), sealed);
    }
}

/// A note that anybody could have written must not start an import from Safari.
#[test]
fn an_unsealed_note_about_safari_is_set_aside_even_during_migration() {
    for migrating in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let p = Profile::ephemeral().unwrap();
        let note = root.join(crate::waiting::FILE_NAME);
        let forged = br#"{"imported":false,"pause":{"since":1,"alone":true,"job":{"workspace":1,"profile":null,"site":null}}}"#;
        fs::write(&note, forged).unwrap();
        p.prepare_stores(root, migrating, &mut |why, _| {
            matches!(why, Recovery::DamagedFiles(files) if files == std::slice::from_ref(&note))
        })
        .unwrap();
        assert!(!note.exists());
        // One that floe wrote stays.
        p.write(&note, forged).unwrap();
        p.prepare_stores(root, migrating, &mut |_, _| panic!("unexpected recovery"))
            .unwrap();
        assert_eq!(&*p.read(&note, 1024).unwrap(), forged);
    }
}

#[test]
fn migration_never_overwrites_a_different_login_index_on_retry() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let history = root.join("imports-personal.sqlite");
    rusqlite::Connection::open(&history).unwrap()
        .execute_batch("CREATE TABLE history(url TEXT UNIQUE,title TEXT); INSERT INTO history VALUES ('https://example.test','example');").unwrap();
    let index = database::logins(&history);
    let profile = Profile::ephemeral().unwrap();
    let mut db = database::load(&profile, &index).unwrap();
    db.execute(
        "INSERT INTO accounts VALUES ('https://example.test','original')",
        [],
    )
    .unwrap();
    database::save(&profile, &index, &mut db).unwrap();
    let before = fs::read(&index).unwrap();
    assert!(profile
        .prepare_stores(&root, true, &mut |_, _| false)
        .is_err());
    assert!(fs::read(&index).unwrap() == before);
}

#[test]
fn malformed_legacy_schema_can_be_set_aside_without_discarding_other_files() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let file = root.join("imports-personal.sqlite");
    rusqlite::Connection::open(&file)
        .unwrap()
        .execute_batch("CREATE TABLE accounts(bad TEXT);")
        .unwrap();
    let book = br#"{"pages":[],"searches":[]}"#;
    fs::write(root.join("history.json"), book).unwrap();
    let profile = Profile::ephemeral().unwrap();
    profile
        .prepare_stores(&root, true, &mut |why, _| {
            matches!(why, Recovery::DamagedFiles(_))
        })
        .unwrap();
    assert!(!file.exists());
    assert_eq!(
        &*profile.read(&root.join("history.json"), 128).unwrap(),
        book
    );
}

#[test]
fn interrupted_sqlite_split_reuses_its_matching_login_index() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let history = root.join("imports-personal.sqlite");
    rusqlite::Connection::open(&history)
        .unwrap()
        .execute_batch(
            "CREATE TABLE accounts(origin TEXT, username TEXT, UNIQUE(origin,username));
        INSERT INTO accounts VALUES ('https://example.test','original');",
        )
        .unwrap();
    let profile = Profile::ephemeral().unwrap();
    let legacy = fs::read(&history).unwrap();
    database::migrate(&profile, &history).unwrap();
    let index = database::logins(&history);
    let before = fs::read(&index).unwrap();
    // Simulate a stop after index publication, before history replacement.
    fs::write(&history, legacy).unwrap();
    profile
        .prepare_stores(&root, true, &mut |_, _| false)
        .unwrap();
    assert!(fs::read(&index).unwrap() == before);
    assert!(fs::read(&history).unwrap().starts_with(MAGIC));
}

#[test]
fn oversized_legacy_database_keeps_its_sidecars_in_quarantine() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let main = root.join("imports-test.sqlite");
    let wal = root.join("imports-test.sqlite-wal");
    fs::write(&main, b"legacy").unwrap();
    fs::File::create(&wal)
        .unwrap()
        .set_len(database::LIMIT + 1)
        .unwrap();
    let mut dest = PathBuf::new();
    Profile::ephemeral()
        .unwrap()
        .prepare_stores(&root, true, &mut |_, folder| {
            dest = folder.to_owned();
            true
        })
        .unwrap();
    assert!(!main.exists() && !wal.exists());
    assert_eq!(
        fs::metadata(dest.join("imports-test.sqlite-wal"))
            .unwrap()
            .len(),
        database::LIMIT + 1
    );
    assert_eq!(
        fs::read(dest.join("imports-test.sqlite")).unwrap(),
        b"legacy"
    );
}

#[test]
fn a_profile_that_is_open_elsewhere_is_told_apart_from_a_broken_one() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("profile.lock");
    let other = fs::File::create_new(&path).unwrap();
    other.try_lock().unwrap();
    // Refused before the system credential store is asked for anything.
    let error = Profile::unlock(root.path()).err().unwrap();
    assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
    drop(other);
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    let error = Profile::unlock(root.path()).err().unwrap();
    assert_ne!(error.kind(), io::ErrorKind::WouldBlock);
}

#[test]
fn preflight_cache_is_one_shot_and_evicted_on_write_or_clear() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let p = Profile::ephemeral().unwrap();
    let prefs = root.join("preferences.json");
    let shield = root.join("shield.json");
    p.write(&prefs, b"{\"v\":1}").unwrap();
    p.write(&shield, b"{\"enabled\":true}").unwrap();
    p.prepare_stores(root, false, &mut |_, _| panic!("unexpected recovery"))
        .unwrap();
    assert_eq!(p.preflight.lock().unwrap().len(), 2);

    // Consumed once even if the backing file changes right after preflight.
    fs::write(&prefs, b"mutated").unwrap();
    assert_eq!(&*p.read(&prefs, 64).unwrap(), b"{\"v\":1}");
    assert!(p.read(&prefs, 64).is_err());

    // Clear drops any unused entries.
    p.clear_preflight();
    assert!(p.preflight.lock().unwrap().is_empty());

    // Restore valid prefs, then verify write eviction and limit enforcement.
    fs::remove_file(&prefs).unwrap();
    p.write(&shield, b"{\"enabled\":true}").unwrap();
    p.prepare_stores(root, false, &mut |_, _| panic!("unexpected recovery"))
        .unwrap();
    p.write(&shield, b"{\"enabled\":false}").unwrap();
    assert_eq!(&*p.read(&shield, 64).unwrap(), b"{\"enabled\":false}");

    p.prepare_stores(root, false, &mut |_, _| panic!("unexpected recovery"))
        .unwrap();
    assert!(p.read(&shield, 4).is_err());
    assert!(p.failed.lock().unwrap().contains(&shield));
}
