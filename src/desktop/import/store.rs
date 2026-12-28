use super::{Link, Result, Url};
use floe::{address, preferences};
use rusqlite::{params, Connection, OpenFlags};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub(super) struct Store {
    pub path: PathBuf,
    service: String,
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
            path,
            service: format!("floe-{key}"),
        })
    }

    pub fn exists(&self) -> bool {
        self.path.is_file()
    }

    fn open(&self) -> Result<Connection> {
        fs::create_dir_all(self.path.parent().unwrap())?;
        let db = Connection::open(&self.path)?;
        db.execute_batch("CREATE TABLE IF NOT EXISTS history(url TEXT UNIQUE, title TEXT);
            CREATE TABLE IF NOT EXISTS accounts(origin TEXT, username TEXT, UNIQUE(origin,username));")?;
        Ok(db)
    }

    pub fn save_history(&self, links: Vec<Link>) -> Result<usize> {
        let mut db = self.open()?;
        let tx = db.transaction()?;
        let mut count = 0;
        {
            let mut save = tx.prepare("INSERT OR IGNORE INTO history VALUES(?1,?2)")?;
            for link in links {
                count += save.execute(params![link.url, link.title])?;
            }
        }
        tx.commit()?;
        Ok(count)
    }

    pub fn search(&self, query: &str) -> Result<Vec<Link>> {
        let db = Connection::open_with_flags(&self.path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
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

    pub fn passwords(&self, path: &Path) -> Result<(usize, bool)> {
        self.import_csv(path, |origin, user, password| {
            self.entry(origin, user)?.set_password(password)?;
            Ok(())
        })
    }

    // The account index is for deduplication and container removal. Passwords
    // never appear in SQLite, logs, session state or webview messages.
    fn import_csv(
        &self,
        path: &Path,
        save: impl Fn(&str, &str, &str) -> Result<()>,
    ) -> Result<(usize, bool)> {
        let mut csv = csv::Reader::from_path(path)?;
        let headers = csv.headers()?;
        let column = |name: &str| {
            headers
                .iter()
                .position(|s| s.trim().eq_ignore_ascii_case(name))
                .ok_or("Missing column")
        };
        let (site, user, secret) = (column("url")?, column("username")?, column("password")?);
        let db = self.open()?;
        let mut count = 0;
        let mut skipped = false;
        for row in csv.records() {
            let Ok(row) = row else {
                skipped = true;
                continue;
            };
            let Some(url) = Url::parse(&row[site]).ok().filter(address::permitted) else {
                skipped = true;
                continue;
            };
            let origin = url.origin().ascii_serialization();
            let username = &row[user];
            let password = &row[secret];
            if username.is_empty()
                || username.contains('\0')
                || password.is_empty()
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
        Ok((count, skipped))
    }

    pub fn remove(&self) -> Result<()> {
        if !self.path.try_exists()? {
            return Ok(());
        }
        {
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
        fs::remove_file(&self.path)?;
        Ok(())
    }
}

#[cfg(test)]
#[test]
fn csv_handles_quoted_fields_skips_duplicates_and_keeps_secrets_out_of_storage() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("passwords.csv");
    fs::write(&path,"Title,URL,Username,Password\nExample,https://example.org/a,user,\"p,a\"\"ssword\"\nAgain,https://example.org/,user,other\nInvalid,file:///local,user,bad").unwrap();
    let mut store = Store::for_profile(None).unwrap();
    store.path = temp.path().join("test.db");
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
    assert!(!String::from_utf8_lossy(&fs::read(store.path).unwrap()).contains("p,a\"ssword"));
}
