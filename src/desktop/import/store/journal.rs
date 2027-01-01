//! The encrypted SQLite image is both the index and the operation log.
//! A save first publishes a new, unguessable native ID as pending. Only
//! after writing that ID can we switch the account and retire the old ID.
//! An explicit delete publishes its intent before touching the vault.
//! No phase relies on guessing whether a failed rename became visible.
use super::{Connection, Result, Store, Verified};
use rusqlite::{params, OptionalExtension};
use std::sync::MutexGuard;
use uuid::Uuid;
use zeroize::Zeroizing;

pub(super) struct Login {
    pub origin: String,
    pub user: String,
    // NULL is the pre-journal service + site + username convention.
    pub id: Option<String>,
}

impl Login {
    pub fn fresh(origin: &str, user: &str) -> Self {
        Self {
            origin: origin.into(),
            user: user.into(),
            id: Some(Uuid::new_v4().to_string()),
        }
    }
    fn row(row: &rusqlite::Row) -> rusqlite::Result<Self> {
        Ok(Self {
            origin: row.get(0)?,
            user: row.get(1)?,
            id: row.get(2)?,
        })
    }
}

pub(super) trait Vault: Send + Sync {
    #[cfg(test)]
    fn write(&self, _login: &Login, _password: &str) -> Result<()> {
        Err("Test fixture must supply an isolated credential store".into())
    }
    fn read(&self, proof: &Verified, login: &Login) -> Result<Option<Zeroizing<String>>>;
    fn delete(&self, login: &Login) -> Result<()>;
}

pub(super) struct Native(pub String);
impl Native {
    fn entry(&self, login: &Login) -> Result<keyring::Entry> {
        Ok(match &login.id {
            Some(id) => keyring::Entry::new(
                "org.floe.browser.login.v2",
                &Uuid::parse_str(id)?.to_string(),
            )?,
            None => keyring::Entry::new(&format!("{} {}", self.0, login.origin), &login.user)?,
        })
    }
}

impl Vault for Native {
    fn read(&self, _: &Verified, login: &Login) -> Result<Option<Zeroizing<String>>> {
        match self.entry(login)?.get_password() {
            Ok(secret) => Ok(Some(Zeroizing::new(secret))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(keyring::Error::BadEncoding(mut bytes)) => {
                // Keep this source indexed. Never propagate an error holding its bytes.
                zeroize::Zeroize::zeroize(&mut bytes);
                Ok(None)
            }
            Err(e) => Err(e.into()),
        }
    }
    fn delete(&self, login: &Login) -> Result<()> {
        Ok(floe::profile::vault::delete(&self.entry(login)?)?)
    }
}

pub(super) struct Journal<'a> {
    store: &'a Store,
    db: Connection,
    _guard: MutexGuard<'a, ()>,
}

impl Store {
    pub(super) fn journal(&self) -> Result<Journal<'_>> {
        let guard = self.lock.lock().unwrap();
        let db = self.open()?;
        if !db.table_exists(None, "credential_ops")? {
            db.execute_batch(
                "ALTER TABLE accounts ADD COLUMN credential TEXT;
                 CREATE TABLE credential_ops(
                   origin TEXT NOT NULL, username TEXT NOT NULL, credential TEXT,
                   action TEXT NOT NULL CHECK(action IN ('stage','retire')),
                   PRIMARY KEY(origin, username)
                 );",
            )?;
        }
        Ok(Journal {
            store: self,
            db,
            _guard: guard,
        })
    }
}

impl Journal<'_> {
    pub fn has_logins(&self) -> Result<bool> {
        Ok(self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM accounts) OR EXISTS(SELECT 1 FROM credential_ops)",
            [],
            |row| row.get(0),
        )?)
    }

    fn publish(&mut self) -> Result<()> {
        self.store.save(&mut self.db)
    }

    fn current(&self, origin: &str, user: &str) -> Result<Option<Login>> {
        Ok(self
            .db
            .query_row(
                "SELECT origin,username,credential FROM accounts WHERE origin=?1 AND username=?2",
                [origin, user],
                Login::row,
            )
            .optional()?)
    }

    fn operations(&self, action: &str) -> Result<Vec<Login>> {
        let mut query = self
            .db
            .prepare("SELECT origin,username,credential FROM credential_ops WHERE action=?1")?;
        let rows = query.query_map([action], Login::row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    fn clear(&self, login: &Login) -> Result<()> {
        self.db.execute(
            "DELETE FROM credential_ops WHERE origin=?1 AND username=?2",
            [&login.origin, &login.user],
        )?;
        Ok(())
    }

    fn retire(&self, login: &Login) -> Result<()> {
        self.db.execute(
            "INSERT INTO credential_ops VALUES (?1,?2,?3,'retire')",
            params![login.origin, login.user, login.id],
        )?;
        Ok(())
    }

    fn promote(&self, login: &Login) -> Result<Option<Login>> {
        self.clear(login)?;
        let previous = self.current(&login.origin, &login.user)?;
        if let Some(old) = &previous {
            self.retire(old)?;
        }
        self.db.execute(
            "INSERT OR REPLACE INTO accounts(origin,username,credential) VALUES (?1,?2,?3)",
            params![login.origin, login.user, login.id],
        )?;
        Ok(previous)
    }

    // Before deleting, the durable index must either reference the replacement
    // or still list the account with an explicit pending delete. NoEntry is
    // success on retry after a crash between native deletion and publication.
    fn finish(&mut self, retired: Vec<Login>) -> Result<()> {
        if retired.is_empty() {
            return Ok(());
        }
        for login in retired {
            self.store.vault.delete(&login)?;
            self.db.execute(
                "DELETE FROM accounts WHERE origin=?1 AND username=?2 AND credential IS ?3",
                params![login.origin, login.user, login.id],
            )?;
            self.clear(&login)?;
        }
        self.publish()
    }

    // Only a verified manager unlock or import can check the native store
    // for staged passwords. A locked vault is not evidence of absence.
    pub fn recover(&mut self, proof: &Verified) -> Result<()> {
        let staged = self.operations("stage")?;
        if !staged.is_empty() {
            for login in staged {
                if self.store.vault.read(proof, &login)?.is_some() {
                    self.promote(&login)?;
                } else {
                    self.clear(&login)?;
                }
            }
            self.publish()?;
        }
        self.finish(self.operations("retire")?)
    }

    #[cfg(test)]
    pub fn contains(&self, proof: &Verified, origin: &str, user: &str) -> Result<bool> {
        let Some(current) = self.current(origin, user)? else {
            return Ok(false);
        };
        Ok(self.store.vault.read(proof, &current)?.is_some())
    }

    #[cfg(test)]
    pub fn read(
        &mut self,
        proof: &Verified,
        origin: &str,
        user: &str,
    ) -> Result<Zeroizing<String>> {
        let current = self.current(origin, user)?.ok_or("Unknown login")?;
        let password = self
            .store
            .vault
            .read(proof, &current)?
            .ok_or("Missing login")?;
        // Migrate a legacy label only after an authorized read. A failed
        // maintenance write must not prevent use of the original password.
        if current.id.is_none() {
            let _ = self.save(origin, user, &password);
        }
        Ok(password)
    }

    #[cfg(test)]
    pub fn save(&mut self, origin: &str, user: &str, password: &str) -> Result<()> {
        if self.write_batch(&[(
            Login::fresh(origin, user),
            Zeroizing::new(password.to_owned()),
        )])? != 1
        {
            return Err("Could not save login".into());
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn edit(
        &mut self,
        proof: &Verified,
        origin: &str,
        user: &str,
        name: &str,
        password: &str,
    ) -> Result<()> {
        let old = self.current(origin, user)?.ok_or("Unknown login")?;
        if user == name {
            if password.is_empty() {
                return Err("Missing password".into());
            }
            return self.save(origin, user, password);
        }
        if self.current(origin, name)?.is_some() {
            return Err("Username already saved".into());
        }
        let existing;
        let password = if password.is_empty() {
            existing = self.store.vault.read(proof, &old)?.ok_or("Missing login")?;
            existing.as_str()
        } else {
            password
        };
        if password == name {
            return Err("Invalid username".into());
        }
        let new = Login::fresh(origin, name);
        // Until the rename is published, recovery should discard the new
        // native item. Switch both rows and the cleanup intent in one image.
        self.retire(&new)?;
        self.publish()?;
        self.store.vault.write(&new, password)?;
        self.clear(&new)?;
        self.retire(&old)?;
        self.db.execute(
            "UPDATE accounts SET username=?3,credential=?4 WHERE origin=?1 AND username=?2",
            params![origin, user, name, new.id],
        )?;
        self.publish()?;
        self.finish(vec![old])
    }

    #[cfg(test)]
    pub fn stage(&mut self, entries: &[(Login, Zeroizing<String>)]) -> Result<()> {
        for (login, _) in entries {
            // Never overwrite an unfinished intent for the same account.
            self.db.execute(
                "INSERT INTO credential_ops VALUES (?1,?2,?3,'stage')",
                params![login.origin, login.user, login.id],
            )?;
        }
        self.publish()
    }

    #[cfg(test)]
    pub fn write_batch(&mut self, entries: &[(Login, Zeroizing<String>)]) -> Result<usize> {
        if entries.is_empty() {
            return Ok(0);
        }
        self.stage(entries)?;
        let mut saved = 0;
        let mut retired = Vec::new();
        for (login, password) in entries {
            if self.store.vault.write(login, password).is_ok() {
                retired.extend(self.promote(login)?);
                saved += 1;
            }
            // On an ambiguous error leave the intent for verified recovery.
            // A failed save must not erase the only reference to a native ID.
        }
        self.publish()?;
        self.finish(retired)?;
        Ok(saved)
    }

    #[cfg(test)]
    pub fn delete(&mut self, origin: &str, user: &str) -> Result<()> {
        if let Some(current) = self.current(origin, user)? {
            self.retire(&current)?;
            self.publish()?;
            self.finish(vec![current])?;
        }
        Ok(())
    }

    pub fn batch(&mut self, proof: &Verified) -> Result<Vec<floe::vault::ImportedLogin>> {
        self.recover(proof)?;
        let mut query = self
            .db
            .prepare("SELECT origin,username,credential FROM accounts ORDER BY origin,username")?;
        let rows = query.query_map([], Login::row)?;
        let mut batch = Vec::new();
        for row in rows {
            let login = row?;
            let Some(password) = self.store.vault.read(proof, &login)? else {
                continue;
            };
            batch.push(floe::vault::ImportedLogin {
                site: login.origin,
                user: Zeroizing::new(login.user),
                password,
            });
        }
        Ok(batch)
    }

    pub fn retire_batch(
        &mut self,
        proof: &Verified,
        expected: &[floe::vault::ImportedLogin],
    ) -> Result<()> {
        let current = self.batch(proof)?;
        let by_name: std::collections::HashMap<_, _> = current
            .iter()
            .map(|row| {
                (
                    (row.site.as_str(), row.user.as_str()),
                    row.password.as_str(),
                )
            })
            .collect();
        for row in expected {
            if by_name
                .get(&(row.site.as_str(), row.user.as_str()))
                .copied()
                != Some(row.password.as_str())
            {
                return Err("Earlier logins changed".into());
            }
            let login = self
                .current(&row.site, &row.user)?
                .ok_or("Missing earlier login")?;
            self.retire(&login)?;
        }
        // Only verified matches enter the existing durable deletion journal.
        self.publish()?;
        self.finish(self.operations("retire")?)
    }

    pub fn delete_all(&mut self, proof: &Verified) -> Result<()> {
        self.recover(proof)?;
        self.db.execute(
            "INSERT INTO credential_ops SELECT origin,username,credential,'retire' FROM accounts",
            [],
        )?;
        self.publish()?;
        self.finish(self.operations("retire")?)
    }
}
