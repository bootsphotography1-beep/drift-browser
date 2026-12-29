use super::super::local_profile;
use super::super::passwords::Verified;
use super::{
    is_link, read_bounded, Link, Result, Url, MAX_CREDENTIALS, MAX_CSV_BYTES, MAX_LINKS,
    MAX_PASSWORD_BYTES, MAX_URL_BYTES, MAX_USERNAME_BYTES,
};
use floe::{address, preferences, profile::database};
use rusqlite::{params, Connection};
use std::sync::Mutex;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub(in crate::desktop) struct Store {
    pub(super) path: PathBuf,
    service: String,
}

// The last imported history stays warm for incremental queries. All windows
// share one writer per index class. A failed publish leaves the old cache intact.
static HISTORY: Mutex<Option<(PathBuf, Connection)>> = Mutex::new(None);
static ACCOUNTS: Mutex<()> = Mutex::new(());

impl Store {
    pub fn for_profile(profile: Option<[u8; 16]>) -> Result<Self> {
        let key = profile
            .map(|p| uuid::Uuid::from_bytes(p).to_string())
            .unwrap_or_else(|| "personal".into());
        let path = preferences::path()
            .ok_or("No application storage")?
            .with_file_name(format!("imports-{key}.sqlite"));
        Ok(Self {
            path,
            service: format!("floe-{key}"),
        })
    }

    #[cfg(test)]
    pub fn exists(&self) -> bool {
        self.path.exists() || database::logins(&self.path).exists()
    }

    fn open(&self) -> Result<Connection> {
        database::load(&*local_profile()?, &database::logins(&self.path))
    }

    fn save(&self, db: &Connection) -> Result<()> {
        database::save(&*local_profile()?, &database::logins(&self.path), db)
    }

    pub(super) fn save_history(&self, links: Vec<Link>) -> Result<usize> {
        let mut cached = HISTORY.lock().unwrap();
        let profile = local_profile()?;
        let mut db = database::load(&profile, &self.path)?;
        let tx = db.transaction()?;
        let mut count = 0;
        {
            let mut save = tx.prepare("INSERT OR IGNORE INTO history VALUES(?1,?2)")?;
            for link in links.into_iter().take(MAX_LINKS) {
                count += save.execute(params![link.url, link.title])?;
            }
        }
        tx.commit()?;
        database::save(&profile, &self.path, &db)?;
        *cached = Some((self.path.clone(), db));
        Ok(count)
    }

    pub(in crate::desktop) fn search(
        &self,
        query: &str,
        cancelled: impl FnMut() -> bool + Send + 'static,
    ) -> Result<Vec<Link>> {
        if query.is_empty() || query.len() > MAX_URL_BYTES {
            return Ok(Vec::new());
        }
        let mut cached = HISTORY.lock().unwrap();
        if !self.path.try_exists()? {
            return Ok(Vec::new());
        }
        if cached.as_ref().is_none_or(|(path, _)| path != &self.path) {
            let db = database::load(&*local_profile()?, &self.path)?;
            *cached = Some((self.path.clone(), db));
        }
        let db = &cached.as_ref().unwrap().1;
        db.progress_handler(512, Some(cancelled))?;
        let mut stmt = db.prepare(
            "SELECT url,title FROM history
             WHERE instr(lower(url),lower(?1)) OR instr(lower(title),lower(?1))
             ORDER BY rowid DESC LIMIT 8",
        )?;
        let mut rows = stmt.query([query])?;
        let mut links = Vec::new();
        while let Some(row) = rows.next()? {
            links.extend(Link::new(
                &row.get::<_, String>(0)?,
                &row.get::<_, String>(1)?,
            ));
        }
        Ok(links)
    }

    fn entry(&self, origin: &str, user: &str) -> keyring::Result<keyring::Entry> {
        keyring::Entry::new(&format!("{} {origin}", self.service), user)
    }

    pub fn accounts(&self, origin: Option<&str>) -> Result<Vec<(String, String)>> {
        let _guard = ACCOUNTS.lock().unwrap();
        if !database::logins(&self.path).try_exists()? {
            return Ok(Vec::new());
        }
        let db = self.open()?;
        let mut query = db.prepare("SELECT origin,username FROM accounts WHERE (?1 IS NULL OR origin=?1) ORDER BY origin,username")?;
        let rows = query.query_map([origin], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn never_save(&self, origin: &str) -> Result<()> {
        let _guard = ACCOUNTS.lock().unwrap();
        let db = self.open()?;
        db.execute("INSERT OR IGNORE INTO never_save VALUES (?1)", [origin])?;
        self.save(&db)
    }

    pub fn blocked(&self, origin: &str) -> Result<bool> {
        let _guard = ACCOUNTS.lock().unwrap();
        Ok(database::logins(&self.path).try_exists()?
            && self.open()?.query_row(
                "SELECT EXISTS(SELECT 1 FROM never_save WHERE origin=?1)",
                [origin],
                |r| r.get(0),
            )?)
    }

    pub fn read_login(
        &self,
        _: &Verified,
        origin: &str,
        user: &str,
    ) -> Result<zeroize::Zeroizing<String>> {
        Ok(zeroize::Zeroizing::new(
            self.entry(origin, user)?.get_password()?,
        ))
    }

    pub fn save_login(&self, origin: &str, user: &str, password: &str) -> Result<()> {
        self.change_login(origin, user, true, || {
            Ok(self.entry(origin, user)?.set_password(password)?)
        })
    }

    pub fn delete_login(&self, _: &Verified, origin: &str, user: &str) -> Result<()> {
        self.change_login(origin, user, false, || {
            match self.entry(origin, user)?.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(e) => Err(e.into()),
            }
        })
    }

    // Roll back the index if the native store refuses the operation.
    fn change_login(
        &self,
        origin: &str,
        user: &str,
        save: bool,
        change: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let _guard = ACCOUNTS.lock().unwrap();
        let mut db = self.open()?;
        let tx = db.transaction()?;
        let sql = if save {
            "INSERT OR IGNORE INTO accounts VALUES (?1,?2)"
        } else {
            "DELETE FROM accounts WHERE origin=?1 AND username=?2"
        };
        tx.execute(sql, params![origin, user])?;
        change()?;
        tx.commit()?;
        self.save(&db)
    }

    pub(super) fn passwords(&self, _: &Verified, path: &Path) -> Result<(usize, bool)> {
        self.import_csv(path, |origin, user, password| {
            self.entry(origin, user)?.set_password(password)?;
            Ok(())
        })
    }

    // The account index is for deduplication and container removal. Passwords
    // never appear in SQLite, logs, error messages, session state or history.
    fn import_csv(
        &self,
        path: &Path,
        mut save: impl FnMut(&str, &str, &str) -> Result<()>,
    ) -> Result<(usize, bool)> {
        let bytes = zeroize::Zeroizing::new(read_bounded(path, MAX_CSV_BYTES)?);
        let mut csv = csv::Reader::from_reader(io::Cursor::new(bytes.as_slice()));
        let headers = csv.headers()?;
        let column = |name: &str| {
            headers
                .iter()
                .position(|s| s.trim().eq_ignore_ascii_case(name))
                .ok_or("Missing column")
        };
        let (site, user, secret) = (column("url")?, column("username")?, column("password")?);
        let _guard = ACCOUNTS.lock().unwrap();
        let db = self.open()?;
        let mut count = 0;
        let mut skipped = false;
        for (seen_rows, row) in csv.records().enumerate() {
            if seen_rows >= MAX_CREDENTIALS {
                skipped = true;
                break;
            }
            let Ok(row) = row else {
                skipped = true;
                continue;
            };
            let (Some(raw_url), Some(username), Some(password)) =
                (row.get(site), row.get(user), row.get(secret))
            else {
                skipped = true;
                continue;
            };
            if raw_url.len() > MAX_URL_BYTES || raw_url.chars().any(char::is_control) {
                skipped = true;
                continue;
            }
            let Some(url) = Url::parse(raw_url).ok().filter(address::permitted) else {
                skipped = true;
                continue;
            };
            let origin = url.origin().ascii_serialization();
            if username.is_empty()
                || username.len() > MAX_USERNAME_BYTES
                || username.chars().any(char::is_control)
                || username == password
                || password.is_empty()
                || password.len() > MAX_PASSWORD_BYTES
                || password.contains('\0')
            {
                skipped = true;
                continue;
            }
            if db.execute(
                "INSERT OR IGNORE INTO accounts VALUES (?1,?2)",
                params![origin, username],
            )? == 0
            {
                continue;
            }
            if save(&origin, username, password).is_err() {
                db.execute(
                    "DELETE FROM accounts WHERE origin=?1 AND username=?2",
                    params![origin, username],
                )?;
                skipped = true;
            } else {
                count += 1;
            }
        }
        self.save(&db)?;
        Ok((count, skipped))
    }

    /// Erase the imported pages. Saved logins have a file of their own.
    pub(super) fn forget_history(&self) -> Result<()> {
        let mut cache = HISTORY.lock().unwrap();
        cache.take_if(|(path, _)| path == &self.path);
        match fs::remove_file(&self.path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            result => Ok(result?),
        }
    }

    pub(super) fn remove(&self) -> Result<()> {
        let _guard = ACCOUNTS.lock().unwrap();
        let mut cache = HISTORY.lock().unwrap();
        if cache.as_ref().is_some_and(|(path, _)| path == &self.path) {
            *cache = None;
        }
        if database::logins(&self.path).try_exists()? {
            let db = self.open()?;
            let mut stmt = db.prepare("SELECT origin,username FROM accounts")?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                let entry = self.entry(&row.get::<_, String>(0)?, &row.get::<_, String>(1)?)?;
                match entry.delete_credential() {
                    Ok(()) | Err(keyring::Error::NoEntry) => (),
                    Err(e) => return Err(e.into()),
                }
            }
        }
        for path in [&self.path, &database::logins(&self.path)] {
            match fs::remove_file(path) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                result => result?,
            }
        }
        for suffix in ["-wal", "-shm", "-journal"] {
            let mut sidecar = self.path.as_os_str().to_owned();
            sidecar.push(suffix);
            let sidecar = PathBuf::from(sidecar);
            if fs::symlink_metadata(&sidecar).is_ok_and(|m| !is_link(&m) && m.is_file()) {
                let _ = fs::remove_file(sidecar);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
fn index_bytes(store: &Store) -> zeroize::Zeroizing<Vec<u8>> {
    let path = database::logins(&store.path);
    assert!(fs::read(&path).unwrap().starts_with(b"FLOE\0\x01"));
    local_profile()
        .unwrap()
        .read(&path, database::LIMIT)
        .unwrap()
}

#[cfg(test)]
#[test]
fn csv_handles_quoted_fields_skips_duplicates_and_keeps_secrets_out_of_storage() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("passwords.csv");
    fs::write(&path,"Title,URL,Username,Password\nExample,https://example.org/a,user,\"p,a\"\"ssword\"\nAgain,https://example.org/,user,other\nInvalid,file:///local,user,bad").unwrap();
    let mut store = Store::for_profile(None).unwrap();
    // Canonicalize so macOS /var -> /private/var does not trigger SQLITE_OPEN_NOFOLLOW.
    store.path = temp.path().canonicalize().unwrap().join("test.db");
    let result = store
        .import_csv(&path, |site, user, pw| {
            assert_eq!(
                (site, user, pw),
                ("https://example.org", "user", "p,a\"ssword")
            );
            Ok(())
        })
        .unwrap();
    assert_eq!(result, (1, true));
    assert!(!String::from_utf8_lossy(&index_bytes(&store)).contains("p,a\"ssword"));
}

#[cfg(test)]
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
    let mut store = Store::for_profile(None).unwrap();
    store.path = temp.path().canonicalize().unwrap().join("test.db");
    let mut saved = Vec::new();
    let result = store
        .import_csv(&path, |site, user, pw| {
            saved.push((site.to_owned(), user.to_owned(), pw.to_owned()));
            Ok(())
        })
        .unwrap();
    assert_eq!(result, (1, true));
    assert_eq!(
        saved,
        vec![(
            "https://example.org".into(),
            "validuser".into(),
            "validpass".into()
        )]
    );
    let raw = String::from_utf8_lossy(&index_bytes(&store)).into_owned();
    assert!(!raw.contains("validpass"));
    assert!(!raw.contains("secret1"));
    assert!(!raw.contains("secret2"));
}

#[cfg(test)]
#[test]
fn login_crud_rolls_back_failures_and_keeps_secrets_out_of_the_index() {
    let temp = tempfile::tempdir().unwrap();
    let mut store = Store::for_profile(None).unwrap();
    store.path = temp.path().canonicalize().unwrap().join("test.db");
    let entry =
        keyring::Entry::new_with_credential(Box::<keyring::mock::MockCredential>::default());
    let site = "https://example.org";
    let user = "alice";
    assert!(store
        .change_login(site, user, true, || Err("store unavailable".into()))
        .is_err());
    assert!(store.accounts(None).unwrap().is_empty());
    for secret in ["synthetic-first", "synthetic-update"] {
        store
            .change_login(site, user, true, || Ok(entry.set_password(secret)?))
            .unwrap();
        assert_eq!(
            store.accounts(Some(site)).unwrap(),
            [(site.to_owned(), user.to_owned())]
        );
        assert!(store
            .accounts(Some("https://example.org:8443"))
            .unwrap()
            .is_empty());
        assert!(entry.get_password().unwrap() == secret);
        assert!(!String::from_utf8_lossy(&index_bytes(&store)).contains(secret));
    }
    store.never_save(site).unwrap();
    assert!(store.blocked(site).unwrap());
    assert!(!store.blocked("https://accounts.example.org").unwrap());
    assert!(store
        .change_login(site, user, false, || Err("denied".into()))
        .is_err());
    assert_eq!(store.accounts(None).unwrap().len(), 1);
    store
        .change_login(site, user, false, || Ok(entry.delete_credential()?))
        .unwrap();
    assert!(store.accounts(None).unwrap().is_empty());
    assert!(matches!(entry.get_password(), Err(keyring::Error::NoEntry)));
}
