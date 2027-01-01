use super::{
    crypto::{self, Record, MAX_ROWS},
    protection::{self, PORTABLE},
    *,
};
use std::{collections::HashMap, path::Path};
use zeroize::Zeroizing;

/// Owned for one import attempt. No Debug, serialization or clone.
pub struct ImportedLogin {
    pub site: String,
    pub user: Zeroizing<String>,
    pub password: Zeroizing<String>,
}

impl ImportedLogin {
    pub fn new(site: &str, user: &str, password: &str) -> Self {
        Self {
            site: site.into(),
            user: Zeroizing::new(user.into()),
            password: Zeroizing::new(password.into()),
        }
    }

    fn entry(&self) -> Entry<'_> {
        Entry::Login {
            username: &self.user,
            password: &self.password,
        }
    }
}

impl Store {
    fn merge(
        &mut self,
        logins: Vec<ImportedLogin>,
        migration: bool,
    ) -> Result<(usize, Vec<ImportedLogin>)> {
        let mut accepted = Vec::new();
        let initial = self.rows.len();
        use sha2::{Digest, Sha256};
        let identity = |site: &str, user: &str| {
            Sha256::new()
                .chain_update(site)
                .chain_update([0])
                .chain_update(user)
                .finalize()
        };
        let mut known = HashMap::new();
        for (index, record) in self.rows.iter().enumerate() {
            record.with_entry(&self.key, |entry| {
                if let Entry::Login { username, .. } = entry {
                    let name = identity(record.origin()?.as_str(), username);
                    if known.insert(name, index).is_some() {
                        return Err(Error::Corrupt);
                    }
                }
                Ok(())
            })?;
        }
        for login in logins {
            let origin = match Origin::stored(&login.site) {
                Ok(origin) if login.entry().validate().is_ok() => origin,
                _ if migration => continue,
                _ => return Err(Error::Corrupt),
            };
            let name = identity(&login.site, &login.user);
            if let Some(&index) = known.get(&name) {
                if migration
                    && self.rows[index].with_entry(&self.key, |e| {
                        Ok(matches!(e,Entry::Login{password,..} if password==*login.password))
                    })?
                {
                    accepted.push(login);
                }
                continue;
            }
            if self.rows.len() >= MAX_ROWS {
                return Err(Error::Full);
            }
            known.insert(name, self.rows.len());
            self.rows
                .push(Record::seal(&self.key, None, &origin, login.entry())?);
            if migration {
                accepted.push(login);
            }
        }
        let added = self.rows.len() - initial;
        Ok((added, accepted))
    }

    fn logins(&self) -> Result<Vec<ImportedLogin>> {
        let mut logins = Vec::new();
        for row in &self.rows {
            row.with_entry(&self.key, |entry| {
                let Entry::Login { username, password } = entry else {
                    return Err(Error::Corrupt);
                };
                logins.push(ImportedLogin::new(
                    row.origin()?.as_str(),
                    username,
                    password,
                ));
                Ok(())
            })?;
        }
        Ok(logins)
    }
}

impl Gesture {
    /// Re-seal every record under a different key before replacing the file.
    /// The same-device key remains a factor, never an alternative unlock.
    pub fn set_passphrase(self) -> Result<()> {
        let (bytes, store, device) = self.open_with_device("Change the floe vault passphrase")?;
        let (header, key) = protection::fresh(&self.ask(PromptFor::Set)?, Some(&device))?;
        let changed = store.rekey(store.id, key, false)?;
        self.publish_with_header(Some(bytes), changed, header)?;
        self.vault.lock();
        Ok(())
    }

    fn write_backup(&self, path: &Path, store: &Store) -> Result<()> {
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("floevault"))
        {
            return Err(Error::Invalid);
        }
        let (mut bytes, key) = protection::fresh(&self.ask(PromptFor::Backup)?, None)?;
        let portable = store.rekey(crypto::random()?, key, true)?;
        bytes.extend(portable.seal(None)?);
        self.check(AUTH_WINDOW)?;
        storage::write_new(path, &bytes).map_err(|_| Error::Storage)?;
        let disk =
            storage::read(path, LIMIT + protection::HEADER as u64).map_err(|_| Error::Storage)?;
        if bytes != disk {
            return Err(Error::Storage);
        }
        let (_, payload) = protection::split(&disk, PORTABLE)?;
        let verified = Store::open(payload, None, portable.key)?;
        for row in verified.rows {
            row.with_entry(&verified.key, |_| Ok(()))?;
        }
        Ok(())
    }

    pub fn backup(self, path: &Path) -> Result<()> {
        let (_, store) = self.open("Back up saved floe passwords")?;
        self.write_backup(path, &store)
    }

    /// Validate every row before publishing. Existing accounts always win.
    pub fn restore(self, path: &Path) -> Result<(usize, usize)> {
        let (bytes, mut store) = self.open("Restore saved floe passwords")?;
        let disk =
            storage::read(path, LIMIT + protection::HEADER as u64).map_err(|_| Error::Storage)?;
        let (header, payload) = protection::split(&disk, PORTABLE)?;
        Store::key_id(payload)?;
        let key = protection::derive(header, &self.ask(PromptFor::Restore)?, None)?;
        let portable = Store::open(payload, None, key)?;
        let logins = portable.logins()?;
        let total = logins.len();
        let (added, _) = store.merge(logins, false)?;
        let counts = (added, total - added);
        if counts.0 != 0 {
            self.publish(Some(bytes), store)?;
        }
        Ok(counts)
    }

    pub fn import_csv(
        self,
        read: impl FnOnce() -> Result<Vec<ImportedLogin>>,
    ) -> Result<(usize, usize)> {
        let (bytes, mut store) = self.open("Import passwords into floe")?;
        self.check(AUTH_WINDOW)?;
        let logins = read()?;
        let mut valid = Vec::new();
        let count = logins.len();
        for login in logins {
            if Origin::parse(&login.site).is_ok_and(|o| o.as_str() == login.site)
                && login.entry().validate().is_ok()
            {
                valid.push(login);
            }
        }
        let (added, _) = store.merge(valid, false)?;
        if added != 0 {
            self.publish(Some(bytes), store)?;
        }
        Ok((added, count - added))
    }

    /// A verified, separately recoverable snapshot precedes publication.
    /// On retry only byte-identical duplicates permit source retirement.
    pub fn migrate(
        self,
        rollback: &Path,
        read: impl FnOnce() -> Result<Vec<ImportedLogin>>,
        retire: impl FnOnce(&[ImportedLogin]) -> Result<()>,
    ) -> Result<(usize, usize)> {
        let (bytes, mut store) = self.open("Move earlier logins to the floe vault")?;
        self.check(AUTH_WINDOW)?;
        let logins = read()?;
        let (added, logins) = store.merge(logins, true)?;
        let counts = (added, logins.len() - added);
        if logins.is_empty() {
            return Ok(counts);
        }
        self.write_backup(rollback, &store)?;
        let key = store.key.clone();
        let mut expected = protection::local(&bytes)?.0.to_vec();
        expected.extend(store.seal(self.vault.scope)?);
        drop(store);
        let _writer = PUBLISH.lock().map_err(|_| Error::Unavailable)?;
        if self.vault.read()?.as_ref() != Some(&bytes) {
            return Err(Error::Stale);
        }
        self.check(AUTH_WINDOW)?;
        storage::write_atomic(&self.vault.path, &expected).map_err(|_| Error::Storage)?;
        let disk = self.vault.read()?.ok_or(Error::Storage)?;
        if disk != expected {
            return Err(Error::Stale);
        }
        let mut verified = Store::open(protection::local(&disk)?.1, self.vault.scope, key)?;
        let expected_count = logins.len();
        let (missing, logins) = verified.merge(logins, true)?;
        if missing != 0 || logins.len() != expected_count {
            return Err(Error::Corrupt);
        }
        self.check(AUTH_WINDOW)?;
        retire(&logins)?;
        Ok(counts)
    }
}
