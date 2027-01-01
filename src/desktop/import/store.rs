mod journal;
#[cfg(test)]
mod tests;
use super::super::local_profile;
use super::super::passwords::Verified;
use super::{
    is_link, read_bounded, Link, Result, Url, MAX_CREDENTIALS, MAX_CSV_BYTES, MAX_LINKS,
    MAX_PASSWORD_BYTES, MAX_URL_BYTES, MAX_USERNAME_BYTES,
};
use floe::{address, preferences, profile::database};
use journal::{Login, Native, Vault};
use rusqlite::{params, Connection};
use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex, Weak},
};
use zeroize::Zeroizing;

type CsvRows = Vec<(Login, Zeroizing<String>)>;

pub(in crate::desktop) struct Store {
    pub(super) path: PathBuf,
    vault: Box<dyn Vault>,
    lock: Arc<Mutex<()>>,
}

// The last imported history stays warm for incremental queries. All windows
// share one writer per index class. A failed publish leaves the old cache intact.
static HISTORY: Mutex<Option<(PathBuf, Connection)>> = Mutex::new(None);
// Keep a slow native import from blocking another container's login lookup.
fn account_lock(path: &Path) -> Arc<Mutex<()>> {
    type Locks = HashMap<PathBuf, Weak<Mutex<()>>>;
    static LOCKS: LazyLock<Mutex<Locks>> = LazyLock::new(Mutex::default);
    let mut locks = LOCKS.lock().unwrap();
    locks.retain(|_, lock| lock.strong_count() != 0);
    if let Some(lock) = locks.get(path).and_then(Weak::upgrade) {
        return lock;
    }
    let lock = Arc::new(Mutex::new(()));
    locks.insert(path.to_owned(), Arc::downgrade(&lock));
    lock
}

impl Store {
    pub fn for_profile(profile: Option<[u8; 16]>) -> Result<Self> {
        let key = profile
            .map(|p| uuid::Uuid::from_bytes(p).to_string())
            .unwrap_or_else(|| "personal".into());
        let path = preferences::path()
            .ok_or("No application storage")?
            .with_file_name(format!("imports-{key}.sqlite"));
        Ok(Self {
            lock: account_lock(&path),
            path,
            vault: Box::new(Native(format!("floe-{key}"))),
        })
    }

    #[cfg(test)]
    pub fn exists(&self) -> bool {
        self.path.exists() || database::logins(&self.path).exists()
    }

    fn open(&self) -> Result<Connection> {
        database::load(&*local_profile()?, &database::logins(&self.path))
    }

    fn save(&self, db: &mut Connection) -> Result<()> {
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
        database::save(&profile, &self.path, &mut db)?;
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
        let db = &mut cached.as_mut().unwrap().1;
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

    #[cfg(test)]
    pub fn accounts(&self, origin: Option<&str>) -> Result<Vec<(String, String)>> {
        let _guard = self.lock.lock().unwrap();
        if !database::logins(&self.path).try_exists()? {
            return Ok(Vec::new());
        }
        let db = self.open()?;
        let mut query = db.prepare("SELECT origin,username FROM accounts WHERE (?1 IS NULL OR origin=?1) ORDER BY origin,username")?;
        let rows = query.query_map([origin], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn never_save(&self, origin: &str) -> Result<()> {
        let _guard = self.lock.lock().unwrap();
        let mut db = self.open()?;
        db.execute("INSERT OR IGNORE INTO never_save VALUES (?1)", [origin])?;
        self.save(&mut db)
    }

    pub fn blocked(&self, origin: &str) -> Result<bool> {
        let _guard = self.lock.lock().unwrap();
        Ok(database::logins(&self.path).try_exists()?
            && self.open()?.query_row(
                "SELECT EXISTS(SELECT 1 FROM never_save WHERE origin=?1)",
                [origin],
                |r| r.get(0),
            )?)
    }

    #[cfg(test)]
    pub fn read_login(
        &self,
        proof: &Verified,
        origin: &str,
        user: &str,
    ) -> Result<Zeroizing<String>> {
        self.journal()?.read(proof, origin, user)
    }

    #[cfg(test)]
    pub fn save_login(&self, origin: &str, user: &str, password: &str) -> Result<()> {
        self.journal()?.save(origin, user, password)
    }

    #[cfg(test)]
    pub fn edit_login(
        &self,
        proof: &Verified,
        origin: &str,
        user: &str,
        name: &str,
        password: &str,
    ) -> Result<()> {
        self.journal()?.edit(proof, origin, user, name, password)
    }

    #[cfg(test)]
    pub fn delete_login(&self, _: &Verified, origin: &str, user: &str) -> Result<()> {
        self.journal()?.delete(origin, user)
    }

    #[cfg(test)]
    pub fn recover_logins(&self, proof: &Verified) -> Result<()> {
        self.journal()?.recover(proof)
    }

    pub fn migration_batch(&self, proof: &Verified) -> Result<Vec<floe::vault::ImportedLogin>> {
        self.journal()?.batch(proof)
    }

    pub fn retire_migrated(
        &self,
        proof: &Verified,
        logins: &[floe::vault::ImportedLogin],
    ) -> Result<()> {
        self.journal()?.retire_batch(proof, logins)
    }

    // Reproduce the earlier journal's behavior in isolated recovery fixtures.
    #[cfg(test)]
    pub(super) fn passwords(&self, proof: &Verified, path: &Path) -> Result<(usize, bool)> {
        let (mut entries, skipped) = Self::parse_csv(path)?;
        let mut index = self.journal()?;
        index.recover(proof)?;
        let mut batch = Vec::new();
        for (login, password) in entries.drain(..) {
            if !index.contains(proof, &login.origin, &login.user)? {
                batch.push((login, password));
            }
        }
        let saved = index.write_batch(&batch)?;
        Ok((saved, skipped || saved != batch.len()))
    }

    pub fn csv(path: &Path) -> Result<(Vec<floe::vault::ImportedLogin>, bool)> {
        let (rows, skipped) = Self::parse_csv(path)?;
        Ok((
            rows.into_iter()
                .map(|(login, password)| floe::vault::ImportedLogin {
                    site: login.origin,
                    user: Zeroizing::new(login.user),
                    password,
                })
                .collect(),
            skipped,
        ))
    }

    fn parse_csv(path: &Path) -> Result<(CsvRows, bool)> {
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
        let mut batch = Vec::new();
        let mut seen = std::collections::HashSet::new();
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
            if !seen.insert((origin.clone(), username.to_owned())) {
                skipped = true;
                continue;
            }
            batch.push((
                Login::fresh(&origin, username),
                Zeroizing::new(password.to_owned()),
            ));
        }
        Ok((batch, skipped))
    }

    pub fn has_logins(&self) -> Result<bool> {
        if !database::logins(&self.path).try_exists()? {
            return Ok(false);
        }
        self.journal()?.has_logins()
    }

    /// Erase the imported pages. Saved logins and their journal have a file of their own.
    pub(super) fn forget_history(&self) -> Result<()> {
        let mut cache = HISTORY.lock().unwrap();
        cache.take_if(|(path, _)| path == &self.path);
        match fs::remove_file(&self.path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            result => Ok(result?),
        }
    }

    pub(super) fn remove(&self, proof: Option<&Verified>) -> Result<()> {
        let mut index = self.journal()?;
        if index.has_logins()? {
            index.delete_all(proof.ok_or("Verify before deleting saved passwords")?)?;
        }
        let mut cache = HISTORY.lock().unwrap();
        if cache.as_ref().is_some_and(|(path, _)| path == &self.path) {
            *cache = None;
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
