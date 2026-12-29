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
    p.write(&a, b"first").unwrap();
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
    fs::write(root.join("history.json"), b"legacy").unwrap();
    let profile = Profile::ephemeral().unwrap();
    profile
        .prepare_stores(&root, true, &mut |why, _| {
            matches!(why, Recovery::DamagedFiles(_))
        })
        .unwrap();
    assert!(!file.exists());
    assert_eq!(
        &*profile.read(&root.join("history.json"), 20).unwrap(),
        b"legacy"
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
