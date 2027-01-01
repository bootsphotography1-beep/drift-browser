use super::*;

fn prompted(f: &Fixture, text: &'static str) -> Gesture {
    f.vault
        .gesture()
        .with_prompt(move |_| Ok(Zeroizing::new(text.to_owned())))
}

#[test]
fn passphrase_requires_both_factors_and_survives_edits() {
    let f = fixture();
    let v = &f.vault;
    v.gesture().save(&site(), login(PASS)).unwrap();
    let old = v.gesture();
    let result = old.cancellation();
    assert!(!result.expired());
    let mut selection = None;
    v.gesture()
        .unlock(|r| selection = Some(r.selection))
        .unwrap();
    let Preparation::Ready(permit) = v
        .gesture()
        .prepare_fill(selection.unwrap(), target(), None)
        .unwrap()
    else {
        panic!()
    };
    prompted(&f, NEW).set_passphrase().unwrap();
    assert_eq!(old.check(AUTH_WINDOW), Err(Error::Stale));
    assert!(result.expired());
    assert!(permit.dispatch(&target(), |_, _| panic!()).is_err());
    if let Some(dir) = std::env::var_os("FLOE_VAULT_TEST_PROOF") {
        fs::copy(&v.path, PathBuf::from(dir).join("protected.bin")).unwrap();
    }
    let bytes = fs::read(&v.path).unwrap();
    let os = f.device.item.lock().unwrap().as_ref().unwrap().1.clone();
    assert!(Store::open(&bytes[protection::HEADER..], None, os).is_err());
    assert!(v.gesture().unlock(|_| panic!()).is_err());
    assert!(prompted(&f, PASS).unlock(|_| panic!()).is_err());
    f.device.allow(false);
    assert_eq!(prompted(&f, NEW).unlock(|_| panic!()), Err(Error::Denied));
    f.device.allow(true);
    let mut selected = None;
    prompted(&f, NEW)
        .unlock(|r| selected = Some(r.selection))
        .unwrap();
    let next = prompted(&f, NEW)
        .edit(selected.unwrap(), &site(), login(NEW))
        .unwrap();
    assert!(v.gesture().reveal(next, |_| panic!()).is_err());
    prompted(&f, NEW)
        .reveal(next, |e| {
            assert!(matches!(e, Entry::Login { password: NEW, .. }))
        })
        .unwrap();
    f.vault
        .gesture()
        .with_prompt(|purpose| {
            Ok(Zeroizing::new(
                if purpose == PromptFor::Unlock {
                    NEW
                } else {
                    PASS
                }
                .to_string(),
            ))
        })
        .set_passphrase()
        .unwrap();
    assert!(prompted(&f, NEW).unlock(|_| panic!()).is_err());
    prompted(&f, PASS).unlock(|_| {}).unwrap();
}

#[test]
fn portable_backup_detects_corruption_merges_without_overwriting_and_scans_clean() {
    let a = fixture();
    a.vault.gesture().save(&site(), login(PASS)).unwrap();
    let path = a.dir.path().join("fixture.floevault");
    prompted(&a, NEW).backup(&path).unwrap();
    let bytes = fs::read(&path).unwrap();
    assert!(prompted(&a, PASS).backup(&path).is_err());
    assert!(fs::read(&path).unwrap() == bytes);
    let b = fixture();
    let initial = fs::read(&b.vault.path).unwrap();
    assert!(prompted(&b, PASS).restore(&path).is_err());
    for i in [0, 8, 12, 16, 20, 38, bytes.len() - 1] {
        let mut bad = bytes.clone();
        bad[i] ^= 1;
        fs::write(&path, bad).unwrap();
        assert!(prompted(&b, NEW).restore(&path).is_err());
    }
    fs::write(&path, &bytes[..bytes.len() / 2]).unwrap();
    assert!(prompted(&b, NEW).restore(&path).is_err());
    assert!(initial == fs::read(&b.vault.path).unwrap());
    fs::write(&path, &bytes).unwrap();
    assert_eq!(prompted(&b, NEW).restore(&path).unwrap(), (1, 0));
    let mut id = None;
    b.vault
        .gesture()
        .unlock(|row| id = Some(row.selection))
        .unwrap();
    let id = b
        .vault
        .gesture()
        .edit(id.unwrap(), &site(), login(NEW))
        .unwrap();
    assert_eq!(prompted(&b, NEW).restore(&path).unwrap(), (0, 1));
    b.vault
        .gesture()
        .reveal(id, |e| {
            assert!(matches!(e, Entry::Login { password: NEW, .. }))
        })
        .unwrap();
    for marker in [SITE, USER, PASS, NEW] {
        let wide: Vec<_> = marker.encode_utf16().flat_map(u16::to_le_bytes).collect();
        for needle in [marker.as_bytes(), wide.as_slice()] {
            assert!(!bytes.windows(needle.len()).any(|w| w == needle));
        }
    }
    if let Some(dir) = std::env::var_os("FLOE_VAULT_TEST_PROOF") {
        fs::copy(path, PathBuf::from(dir).join("fixture.floevault")).unwrap();
    }
    println!("portable backup: 4 synthetic markers, UTF-8 and UTF-16LE, 0 matches");
}

#[test]
fn migration_retries_after_retirement_fails_and_never_retires_on_failed_publish() {
    let f = fixture();
    let make = || Ok(vec![ImportedLogin::new(SITE, USER, PASS)]);
    let path = f.dir.path().join("rollback.floevault");
    f.device.allow(false);
    assert!(prompted(&f, NEW)
        .migrate(&path, || panic!(), |_| panic!())
        .is_err());
    f.device.allow(true);
    fs::create_dir(&path).unwrap();
    assert!(prompted(&f, NEW)
        .migrate(&path, make, |_| panic!())
        .is_err());
    fs::remove_dir(&path).unwrap();
    assert_eq!(
        prompted(&f, NEW).migrate(&path, make, |_| Err(Error::Storage)),
        Err(Error::Storage)
    );
    let again = path.with_file_name("retry.floevault");
    assert_eq!(
        prompted(&f, NEW)
            .migrate(&again, make, |rows| {
                assert_eq!(rows.len(), 1);
                Ok(())
            })
            .unwrap(),
        (0, 1)
    );
    let mut n = 0;
    f.vault.gesture().unlock(|_| n += 1).unwrap();
    assert_eq!(n, 1);
    let other = fixture();
    assert_eq!(prompted(&other, NEW).restore(&path).unwrap(), (1, 0));
    let mixed = prompted(&f, NEW)
        .migrate(
            &path.with_file_name("conflict.floevault"),
            || {
                Ok(vec![
                    ImportedLogin::new(SITE, USER, NEW),
                    ImportedLogin::new(SITE, "  ", PASS),
                    ImportedLogin::new(SITE, "another", NEW),
                ])
            },
            |batch| {
                assert_eq!(batch.len(), 1);
                assert!(batch[0].user.as_str() == "another");
                Ok(())
            },
        )
        .unwrap();
    assert_eq!(mixed, (1, 0));
}

#[test]
fn first_login_is_atomic_and_csv_merge_rechecks_cancellation() {
    let f = unconfigured();
    let v = &f.vault;
    assert_eq!(
        v.gesture().create_with_login(&site(), USER, PASS),
        Err(Error::Denied)
    );
    assert!(!v.path.exists());
    f.device.allow(true);
    v.gesture().create_with_login(&site(), USER, PASS).unwrap();
    let before = fs::read(&v.path).unwrap();
    assert_eq!(
        v.gesture().create_with_login(&site(), USER, NEW),
        Err(Error::Conflict)
    );
    let g = v.gesture();
    let stop = g.cancellation();
    let batch = || {
        Ok(vec![
            ImportedLogin::new(SITE, USER, NEW),
            ImportedLogin::new(SITE, "second", &"x".repeat(4096)),
            ImportedLogin::new("http://example.org", "insecure", PASS),
        ])
    };
    assert_eq!(
        g.import_csv(|| {
            stop.cancel();
            batch()
        }),
        Err(Error::Stale)
    );
    assert!(before == fs::read(&v.path).unwrap());
    assert_eq!(v.gesture().import_csv(batch).unwrap(), (1, 2));
    assert_eq!(v.gesture().import_csv(batch).unwrap(), (0, 3));
    let mut ids = vec![];
    v.gesture().unlock(|r| ids.push(r.selection)).unwrap();
    assert_eq!(ids.len(), 2);
    for (index, id) in ids.into_iter().enumerate() {
        v.gesture()
            .reveal(id, |e| {
                let Entry::Login { password, .. } = e else {
                    panic!()
                };
                assert!(if index == 0 {
                    password == PASS
                } else {
                    password.len() == 4096
                });
            })
            .unwrap();
    }
}

#[test]
fn interrupted_vault_write_reopens_previous_login() {
    let f = fixture();
    let v = &f.vault;
    let id = v.gesture().save(&site(), login(PASS)).unwrap();
    let (_, mut store) = v.gesture().open("test").unwrap();
    store.put(Some(id), &site(), login(NEW)).unwrap();
    let bytes = store.seal(None).unwrap();
    let staged = crate::storage::stage(f.dir.path(), &bytes).unwrap();
    let abandoned = staged.into_temp_path().keep().unwrap();
    assert!(fs::read(&abandoned).unwrap() == bytes);
    v.gesture()
        .reveal(id, |e| {
            assert!(matches!(e, Entry::Login { password: PASS, .. }))
        })
        .unwrap();
    let new = v.gesture().edit(id, &site(), login(NEW)).unwrap();
    v.gesture()
        .reveal(new, |e| {
            assert!(matches!(e, Entry::Login { password: NEW, .. }))
        })
        .unwrap();
}
