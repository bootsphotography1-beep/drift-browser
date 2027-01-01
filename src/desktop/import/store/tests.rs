use super::*;
use crate::desktop::passwords::test_verification;
use std::sync::atomic::{AtomicBool, Ordering};

const SITE: &str = "https://example.org";

#[derive(Clone, Default)]
struct Fixture {
    secrets: Arc<Mutex<HashMap<Option<String>, String>>>,
    denied: Arc<AtomicBool>,
    error_after_write: Arc<AtomicBool>,
    block_after_delete: Arc<Mutex<Option<PathBuf>>>,
    block_after_write: Arc<Mutex<Option<PathBuf>>>,
}

fn block(index: &Path) {
    fs::rename(index, index.with_extension("backup")).unwrap();
    fs::create_dir(index).unwrap();
}

fn restore(index: &Path) {
    fs::remove_dir(index).unwrap();
    fs::rename(index.with_extension("backup"), index).unwrap();
}

impl Fixture {
    fn store(&self, dir: &tempfile::TempDir) -> Store {
        let path = dir.path().join("imports-personal.sqlite");
        Store {
            lock: account_lock(&path),
            path,
            vault: Box::new(self.clone()),
        }
    }

    fn check(&self) -> Result<()> {
        if self.denied.load(Ordering::Relaxed) {
            return Err("Native store denied".into());
        }
        Ok(())
    }
}

impl Vault for Fixture {
    fn write(&self, login: &Login, password: &str) -> Result<()> {
        self.check()?;
        self.secrets
            .lock()
            .unwrap()
            .insert(login.id.clone(), password.to_owned());
        if let Some(index) = self.block_after_write.lock().unwrap().take() {
            block(&index);
        }
        if self.error_after_write.load(Ordering::Relaxed) {
            return Err("Indeterminate write".into());
        }
        Ok(())
    }
    fn read(&self, _: &Verified, login: &Login) -> Result<Option<Zeroizing<String>>> {
        self.check()?;
        Ok(self
            .secrets
            .lock()
            .unwrap()
            .get(&login.id)
            .cloned()
            .map(Zeroizing::new))
    }
    fn delete(&self, login: &Login) -> Result<()> {
        self.check()?;
        self.secrets.lock().unwrap().remove(&login.id);
        if let Some(index) = self.block_after_delete.lock().unwrap().take() {
            block(&index);
        }
        Ok(())
    }
}

fn index_bytes(store: &Store) -> zeroize::Zeroizing<Vec<u8>> {
    let path = database::logins(&store.path);
    assert!(fs::read(&path).unwrap().starts_with(b"FLOE\0\x01"));
    local_profile()
        .unwrap()
        .read(&path, database::LIMIT)
        .unwrap()
}

#[test]
fn csv_handles_quoted_fields_skips_duplicates_and_keeps_secrets_out_of_storage() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("passwords.csv");
    fs::write(&path,"Title,URL,Username,Password\nExample,https://example.org/a,user,\"p,a\"\"ssword\"\nAgain,https://example.org/,user,other\nInvalid,file:///local,user,bad").unwrap();
    let store = Fixture::default().store(&temp);
    let proof = test_verification();
    let result = store.passwords(&proof, &path).unwrap();
    assert_eq!(
        &*store.read_login(&proof, SITE, "user").unwrap(),
        "p,a\"ssword"
    );
    assert_eq!(result, (1, true));
    assert!(!String::from_utf8_lossy(&index_bytes(&store)).contains("p,a\"ssword"));
}

#[test]
fn csv_rejects_control_usernames_and_oversized_fields() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("passwords.csv");
    let long_user = "u".repeat(MAX_USERNAME_BYTES + 1);
    let long_pass = "p".repeat(MAX_PASSWORD_BYTES + 1);
    let content = format!(
        "URL,Username,Password\n\
         https://example.org/,\"bad\nuser\",secret1\n\
         https://example.org/,{long_user},secret2\n\
         https://example.org/,gooduser,{long_pass}\n\
         https://example.org/,validuser,validpass\n"
    );
    fs::write(&path, content).unwrap();
    let store = Fixture::default().store(&temp);
    let proof = test_verification();
    let result = store.passwords(&proof, &path).unwrap();
    assert_eq!(result, (1, true));
    assert_eq!(
        store.accounts(None).unwrap(),
        [(SITE.into(), "validuser".into())]
    );
    assert_eq!(
        &*store.read_login(&proof, SITE, "validuser").unwrap(),
        "validpass"
    );
    let raw = String::from_utf8_lossy(&index_bytes(&store)).into_owned();
    assert!(!raw.contains("validpass"));
    assert!(!raw.contains("secret1"));
    assert!(!raw.contains("secret2"));
}

#[test]
fn verified_edit_keeps_the_origin_and_rejects_missing_or_conflicting_rows() {
    let temp = tempfile::tempdir().unwrap();
    let vault = Fixture::default();
    let store = vault.store(&temp);
    let proof = test_verification();
    store.save_login(SITE, "alice", "fixture-first").unwrap();
    store.save_login(SITE, "other", "fixture-other").unwrap();
    let edit = |old, new, password| store.edit_login(&proof, SITE, old, new, password);
    assert!(edit("alice", "other", "fixture-new").is_err());
    assert!(edit("missing", "missing", "fixture-new").is_err());
    edit("alice", "alice", "fixture-next").unwrap();
    edit("alice", "renamed", "").unwrap();
    assert!(store.read_login(&proof, SITE, "alice").is_err());
    assert_eq!(
        &*store.read_login(&proof, SITE, "renamed").unwrap(),
        "fixture-next"
    );
    edit("renamed", "final", "fixture-new").unwrap();
    assert_eq!(
        &*store.read_login(&proof, SITE, "final").unwrap(),
        "fixture-new"
    );
    assert_eq!(
        &*store.read_login(&proof, SITE, "other").unwrap(),
        "fixture-other"
    );
    assert_eq!(vault.secrets.lock().unwrap().len(), 2);
    assert!(!String::from_utf8_lossy(&index_bytes(&store)).contains("fixture-"));
}

#[test]
fn interrupted_rename_keeps_one_recoverable_login() {
    let temp = tempfile::tempdir().unwrap();
    let vault = Fixture::default();
    let store = vault.store(&temp);
    let proof = test_verification();
    store.save_login(SITE, "alice", "fixture-first").unwrap();
    vault.error_after_write.store(true, Ordering::Relaxed);
    assert!(store
        .edit_login(&proof, SITE, "alice", "renamed", "fixture-new")
        .is_err());
    vault.error_after_write.store(false, Ordering::Relaxed);
    store.recover_logins(&proof).unwrap();
    assert_eq!(
        &*store.read_login(&proof, SITE, "alice").unwrap(),
        "fixture-first"
    );
    assert!(store.read_login(&proof, SITE, "renamed").is_err());
    assert_eq!(vault.secrets.lock().unwrap().len(), 1);
}

#[test]
fn login_crud_rolls_back_failures_and_keeps_secrets_out_of_the_index() {
    let temp = tempfile::tempdir().unwrap();
    let vault = Fixture::default();
    let store = vault.store(&temp);
    let proof = test_verification();
    vault.denied.store(true, Ordering::Relaxed);
    assert!(store.save_login(SITE, "alice", "synthetic-first").is_err());
    assert!(store.accounts(None).unwrap().is_empty());
    vault.denied.store(false, Ordering::Relaxed);
    store.recover_logins(&proof).unwrap();
    for secret in ["synthetic-first", "synthetic-update"] {
        store.save_login(SITE, "alice", secret).unwrap();
        assert_eq!(
            store.accounts(Some(SITE)).unwrap(),
            [(SITE.into(), "alice".into())]
        );
        assert!(store
            .accounts(Some("https://example.org:8443"))
            .unwrap()
            .is_empty());
        assert_eq!(&*store.read_login(&proof, SITE, "alice").unwrap(), secret);
        assert_eq!(vault.secrets.lock().unwrap().len(), 1);
        assert!(!String::from_utf8_lossy(&index_bytes(&store)).contains(secret));
    }
    store.never_save(SITE).unwrap();
    assert!(store.blocked(SITE).unwrap());
    assert!(!store.blocked("https://accounts.example.org").unwrap());
    vault.denied.store(true, Ordering::Relaxed);
    assert!(store.delete_login(&proof, SITE, "alice").is_err());
    assert_eq!(store.accounts(None).unwrap().len(), 1);
    vault.denied.store(false, Ordering::Relaxed);
    vault.store(&temp).recover_logins(&proof).unwrap();
    assert!(store.accounts(None).unwrap().is_empty());
    assert!(vault.secrets.lock().unwrap().is_empty());
}

#[test]
fn failed_index_publish_preserves_previously_saved_login() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Fixture::default();
    let store = vault.store(&dir);
    let proof = test_verification();
    store.save_login(SITE, "alice", "first").unwrap();
    let index = database::logins(&store.path);
    let mut journal = store.journal().unwrap();
    block(&index);
    assert!(journal.delete(SITE, "alice").is_err());
    drop(journal);
    restore(&index);
    let reopened = vault.store(&dir);
    reopened.recover_logins(&proof).unwrap();
    assert_eq!(reopened.accounts(None).unwrap().len(), 1);
    assert_eq!(
        &*reopened.read_login(&proof, SITE, "alice").unwrap(),
        "first"
    );
}

#[test]
fn failed_save_and_update_publish_recover_after_verified_unlock_only() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Fixture::default();
    let proof = test_verification();
    for secret in ["first-secret", "next-secret"] {
        let store = vault.store(&dir);
        let index = database::logins(&store.path);
        *vault.block_after_write.lock().unwrap() = Some(index.clone());
        assert!(store.save_login(SITE, "alice", secret).is_err());
        restore(&index);
        let reopened = vault.store(&dir);
        assert!(!String::from_utf8_lossy(&index_bytes(&reopened)).contains(secret));
        if secret == "first-secret" {
            assert!(reopened.accounts(None).unwrap().is_empty());
        } else {
            assert_eq!(
                &*reopened.read_login(&proof, SITE, "alice").unwrap(),
                "first-secret"
            );
        }
        vault.denied.store(true, Ordering::Relaxed);
        assert!(reopened.recover_logins(&proof).is_err());
        vault.denied.store(false, Ordering::Relaxed);
        reopened.recover_logins(&proof).unwrap();
        reopened.recover_logins(&proof).unwrap();
        assert_eq!(
            &*reopened.read_login(&proof, SITE, "alice").unwrap(),
            secret
        );
        assert_eq!(vault.secrets.lock().unwrap().len(), 1);
    }
}

#[test]
fn interrupted_csv_recovers_written_rows_and_reimport_repairs_missing_secret() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Fixture::default();
    let proof = test_verification();
    let rows = ["a", "b"].map(|u| (Login::fresh(SITE, u), Zeroizing::new("synthetic".into())));
    vault.store(&dir).journal().unwrap().stage(&rows).unwrap();
    vault.write(&rows[0].0, &rows[0].1).unwrap();
    // Reopen after only the first native write reached the system store.
    let reopened = vault.store(&dir);
    reopened.recover_logins(&proof).unwrap();
    assert_eq!(
        reopened.accounts(None).unwrap(),
        [(SITE.into(), "a".into())]
    );
    let csv = dir.path().join("fixture.csv");
    fs::write(
        &csv,
        "url,username,password\nhttps://example.org,a,new-a\nhttps://example.org,b,new-b\n",
    )
    .unwrap();
    assert_eq!(reopened.passwords(&proof, &csv).unwrap(), (1, false));
    assert_eq!(
        &*reopened.read_login(&proof, SITE, "a").unwrap(),
        "synthetic"
    );
    vault.delete(&rows[0].0).unwrap();
    assert_eq!(reopened.passwords(&proof, &csv).unwrap(), (1, false));
    assert_eq!(&*reopened.read_login(&proof, SITE, "a").unwrap(), "new-a");
    assert_eq!(reopened.passwords(&proof, &csv).unwrap(), (0, false));
}

#[test]
fn new_profiles_are_independent_and_unindexed_accounts_cannot_read_legacy_secrets() {
    let dir = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let vault = Fixture::default();
    let proof = test_verification();
    let a = vault.store(&dir);
    let b = vault.store(&other);
    vault.secrets.lock().unwrap().insert(None, "legacy".into());
    let mut db = a.open().unwrap();
    db.execute("INSERT INTO accounts VALUES (?1,?2)", [SITE, "alice"])
        .unwrap();
    a.save(&mut db).unwrap();
    assert!(b.read_login(&proof, SITE, "alice").is_err());
    b.save_login(SITE, "alice", "independent").unwrap();
    assert_eq!(&*a.read_login(&proof, SITE, "alice").unwrap(), "legacy");
    assert!(!vault.secrets.lock().unwrap().contains_key(&None));
    assert!(b.remove(None).is_err());
    assert_eq!(
        &*b.read_login(&proof, SITE, "alice").unwrap(),
        "independent"
    );
    b.remove(Some(&proof)).unwrap();
    assert_eq!(&*a.read_login(&proof, SITE, "alice").unwrap(), "legacy");
    assert_eq!(vault.secrets.lock().unwrap().len(), 1);
}

#[test]
fn indeterminate_native_write_remains_recoverable() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Fixture::default();
    let store = vault.store(&dir);
    vault.error_after_write.store(true, Ordering::Relaxed);
    assert!(store.save_login(SITE, "alice", "synthetic").is_err());
    let proof = test_verification();
    let reopened = vault.store(&dir);
    reopened.recover_logins(&proof).unwrap();
    assert_eq!(
        &*reopened.read_login(&proof, SITE, "alice").unwrap(),
        "synthetic"
    );
}

#[test]
fn interrupted_delete_cleanup_replays_and_allows_reimport() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Fixture::default();
    let store = vault.store(&dir);
    let proof = test_verification();
    store.save_login(SITE, "alice", "old").unwrap();
    let index = database::logins(&store.path);
    *vault.block_after_delete.lock().unwrap() = Some(index.clone());
    assert!(store.delete_login(&proof, SITE, "alice").is_err());
    restore(&index);
    let reopened = vault.store(&dir);
    reopened.recover_logins(&proof).unwrap();
    assert!(reopened.accounts(None).unwrap().is_empty());
    let csv = dir.path().join("fixture.csv");
    fs::write(
        &csv,
        "url,username,password\nhttps://example.org,alice,repaired\n",
    )
    .unwrap();
    assert_eq!(reopened.passwords(&proof, &csv).unwrap(), (1, false));
    assert_eq!(
        &*reopened.read_login(&proof, SITE, "alice").unwrap(),
        "repaired"
    );
}

#[test]
fn migration_preserves_legacy_and_staged_logins_until_verified_retirement() {
    let temp = tempfile::tempdir().unwrap();
    let fixture = Fixture::default();
    let store = fixture.store(&temp);
    let proof = test_verification();
    fixture
        .secrets
        .lock()
        .unwrap()
        .insert(None, "original".into());
    let mut db = store.open().unwrap();
    db.execute("INSERT INTO accounts VALUES (?1,?2)", [SITE, "legacy"])
        .unwrap();
    store.save(&mut db).unwrap();
    store.never_save("https://blocked.example").unwrap();
    fixture.error_after_write.store(true, Ordering::Relaxed);
    assert!(store.save_login(SITE, "second", "staged").is_err());
    let mut batch = store.migration_batch(&proof).unwrap();
    assert_eq!(batch.len(), 2);
    assert_eq!(fixture.secrets.lock().unwrap().len(), 2);
    batch[0].password.push('x');
    assert!(store.retire_migrated(&proof, &batch).is_err());
    assert_eq!(fixture.secrets.lock().unwrap().len(), 2);
    batch[0].password.pop();
    fixture.denied.store(true, Ordering::Relaxed);
    assert!(store.retire_migrated(&proof, &batch).is_err());
    fixture.denied.store(false, Ordering::Relaxed);
    let index = database::logins(&store.path);
    *fixture.block_after_delete.lock().unwrap() = Some(index.clone());
    assert!(store.retire_migrated(&proof, &batch).is_err());
    restore(&index);
    let reopened = fixture.store(&temp);
    assert!(reopened.migration_batch(&proof).unwrap().is_empty());
    assert!(!reopened.has_logins().unwrap());
    assert!(fixture.secrets.lock().unwrap().is_empty());
    assert!(reopened.blocked("https://blocked.example").unwrap());
}

#[test]
fn migration_missing_source_keeps_all_references() {
    let dir = tempfile::tempdir().unwrap();
    let fixture = Fixture::default();
    let store = fixture.store(&dir);
    store.save_login(SITE, "one", "fixture").unwrap();
    fixture.secrets.lock().unwrap().clear();
    store.save_login(SITE, "two", "fixture-two").unwrap();
    let proof = test_verification();
    let batch = store.migration_batch(&proof).unwrap();
    assert_eq!(batch.len(), 1);
    store.retire_migrated(&proof, &batch).unwrap();
    assert_eq!(
        store.accounts(None).unwrap(),
        [(SITE.to_owned(), "one".to_owned())]
    );
    assert!(store.has_logins().unwrap());
}

#[test]
fn csv_warns_when_an_account_appears_again_with_another_password() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fixture.csv");
    let csv="url,username,password\nhttps://example.org/,alice,fixture-first\nhttps://example.org/login,alice,fixture-second";
    fs::write(&path, csv).unwrap();
    let (batch, skipped) = Store::csv(&path).unwrap();
    assert!(skipped);
    assert_eq!(batch.len(), 1);
    assert!(batch[0].password.as_str() == "fixture-first");
    assert!(fs::read_to_string(path).unwrap() == csv);
}
