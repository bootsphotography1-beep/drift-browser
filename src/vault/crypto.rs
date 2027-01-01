use super::{Entry, Error, Origin, Result, Scope};
use chacha20poly1305::{aead::AeadInPlace, KeyInit, XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

pub(super) const LIMIT: u64 = 16 * 1024 * 1024;
pub(super) const MAX_ROWS: usize = 10_000;
const MAGIC: &[u8; 8] = b"FLOEVLT\x01";
const VERSION: u8 = 1;
const HEADER: usize = MAGIC.len() + 16 + 24;
type Bytes = Zeroizing<Vec<u8>>;
pub(super) type Key = Box<Zeroizing<[u8; 32]>>;

pub(super) fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| Error::Unavailable)?;
    Ok(bytes)
}

pub(super) fn new_key() -> Result<Key> {
    let mut key = Key::default();
    getrandom::fill(&mut **key).map_err(|_| Error::Unavailable)?;
    Ok(key)
}

fn encrypt(key: &Key, nonce: &[u8; 24], aad: &[u8], mut bytes: Bytes) -> Result<Vec<u8>> {
    XChaCha20Poly1305::new((&***key).into())
        .encrypt_in_place(XNonce::from_slice(nonce), aad, &mut *bytes)
        .map_err(|_| Error::Unavailable)?;
    Ok(std::mem::take(&mut *bytes))
}

fn decrypt(key: &Key, nonce: &[u8; 24], aad: &[u8], ciphertext: &[u8]) -> Result<Bytes> {
    let mut bytes = Zeroizing::new(ciphertext.to_vec());
    XChaCha20Poly1305::new((&***key).into())
        .decrypt_in_place(XNonce::from_slice(nonce), aad, &mut *bytes)
        .map_err(|_| Error::Corrupt)?;
    Ok(bytes)
}

/// Versioned references prevent stale Settings rows and prompt overwrites.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    id: [u8; 16],
    nonce: [u8; 24],
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Record {
    version: u8,
    id: [u8; 16],
    origin: String,
    pub card: bool,
    nonce: [u8; 24],
    ciphertext: Vec<u8>,
}

impl Record {
    fn aad(&self) -> Vec<u8> {
        [
            b"floe/record/".as_slice(),
            &[self.version, self.card as u8],
            &self.id,
            self.origin.as_bytes(),
        ]
        .concat()
    }

    pub fn origin(&self) -> Result<Origin> {
        Origin::stored(&self.origin)
    }

    pub fn selection(&self) -> Selection {
        Selection {
            id: self.id,
            nonce: self.nonce,
        }
    }

    pub fn seal(
        key: &Key,
        old: Option<Selection>,
        origin: &Origin,
        value: Entry<'_>,
    ) -> Result<Self> {
        let mut record = Self {
            version: VERSION,
            id: match old {
                Some(s) => s.id,
                None => random()?,
            },
            card: matches!(value, Entry::Card { .. }),
            origin: origin.as_str().to_owned(),
            nonce: random()?,
            ciphertext: Vec::new(),
        };
        record.ciphertext = encrypt(key, &record.nonce, &record.aad(), value.encode()?)?;
        Ok(record)
    }

    pub fn with_entry<T>(
        &self,
        key: &Key,
        use_entry: impl FnOnce(Entry<'_>) -> Result<T>,
    ) -> Result<T> {
        if self.version != VERSION {
            return Err(Error::Corrupt);
        }
        let bytes = decrypt(key, &self.nonce, &self.aad(), &self.ciphertext)?;
        use_entry(Entry::decode(&bytes, self.card)?)
    }
}

pub(super) struct Store {
    pub id: [u8; 16],
    pub rows: Vec<Record>,
    pub key: Key,
}

impl Store {
    pub fn key_id(bytes: &[u8]) -> Result<[u8; 16]> {
        if bytes.len() < HEADER + 16 || bytes.len() as u64 > LIMIT || !bytes.starts_with(MAGIC) {
            return Err(Error::Corrupt);
        }
        bytes[8..24].try_into().map_err(|_| Error::Corrupt)
    }

    fn aad(scope: Scope, id: &[u8; 16]) -> Vec<u8> {
        [
            MAGIC.as_slice(),
            id,
            &[scope.is_some() as u8],
            &scope.unwrap_or_default(),
        ]
        .concat()
    }

    pub fn open(bytes: &[u8], scope: Scope, key: Key) -> Result<Self> {
        let id = Self::key_id(bytes)?;
        let nonce = bytes[24..HEADER].try_into().map_err(|_| Error::Corrupt)?;
        let plain = decrypt(&key, nonce, &Self::aad(scope, &id), &bytes[HEADER..])?;
        let rows: Vec<Record> = serde_json::from_slice(&plain).map_err(|_| Error::Corrupt)?;
        let mut ids = std::collections::HashSet::new();
        if rows.len() > MAX_ROWS
            || rows
                .iter()
                .any(|r| r.version != VERSION || r.origin().is_err() || !ids.insert(r.id))
        {
            return Err(Error::Corrupt);
        }
        Ok(Self { id, rows, key })
    }

    pub fn rekey(&self, id: [u8; 16], key: Key, logins_only: bool) -> Result<Self> {
        let mut rows = Vec::new();
        for row in &self.rows {
            if logins_only && row.card {
                continue;
            }
            let origin = row.origin()?;
            rows.push(row.with_entry(&self.key, |entry| Record::seal(&key, None, &origin, entry))?);
        }
        Ok(Self { id, key, rows })
    }

    pub fn seal(&self, scope: Scope) -> Result<Vec<u8>> {
        if self.rows.len() > MAX_ROWS {
            return Err(Error::Full);
        }
        let nonce = random()?;
        // Only already encrypted payloads and metadata enter serde.
        // Origins are canonical ASCII. Each encrypted byte needs at most
        // three digits and a separator. Reserve header fields and the tag
        // up front so serialization cannot abandon a buffer of site names.
        let capacity = 18
            + self
                .rows
                .iter()
                .map(|r| 320 + r.origin.len() + 4 * r.ciphertext.len())
                .sum::<usize>();
        let mut plain = Zeroizing::new(Vec::with_capacity(capacity));
        serde_json::to_writer(&mut *plain, &self.rows).map_err(|_| Error::Corrupt)?;
        if (plain.len() + HEADER + 16) as u64 > LIMIT {
            return Err(Error::Full);
        }
        let ciphertext = encrypt(&self.key, &nonce, &Self::aad(scope, &self.id), plain)?;
        Ok([MAGIC.as_slice(), &self.id, &nonce, &ciphertext].concat())
    }

    pub fn find(&self, selection: Selection) -> Result<&Record> {
        self.rows
            .iter()
            .find(|r| r.selection() == selection)
            .ok_or(Error::Stale)
    }

    pub fn login(&self, site: &Origin, username: &str) -> Result<Option<&Record>> {
        for row in &self.rows {
            if !row.card
                && row.origin == site.as_str()
                && row.with_entry(&self.key, |e| {
                    Ok(matches!(e,Entry::Login {username:u,..} if u==username))
                })?
            {
                return Ok(Some(row));
            }
        }
        Ok(None)
    }

    pub fn put(
        &mut self,
        old: Option<Selection>,
        site: &Origin,
        value: Entry<'_>,
    ) -> Result<Selection> {
        value.validate()?;
        if !site.eligible() {
            return Err(Error::UnsafeSite);
        }
        // Check the selected revision first. A concurrent edit is stale,
        // even when the replacement still uses the same account name.
        if let Some(selection) = old {
            self.find(selection)?;
        }
        if let Entry::Login { username, .. } = value {
            if self
                .login(site, username)?
                .is_some_and(|r| Some(r.selection()) != old)
            {
                return Err(Error::Conflict);
            }
        }
        let record = Record::seal(&self.key, old, site, value)?;
        let selection = record.selection();
        if let Some(old) = old {
            let row = self
                .rows
                .iter_mut()
                .find(|r| r.selection() == old)
                .ok_or(Error::Stale)?;
            if row.origin != record.origin || row.card != record.card {
                return Err(Error::UnsafeSite);
            }
            *row = record;
        } else {
            self.rows.push(record);
        }
        Ok(selection)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_authenticates_id_origin_version_kind_nonce_and_payload() {
        let site = Origin::parse("https://vault.example").unwrap();
        let key = new_key().unwrap();
        let value = Entry::Login {
            username: "fixture",
            password: "fixture-only-secret",
        };
        let mut row = Record::seal(&key, None, &site, value).unwrap();
        let next = Record::seal(&key, Some(row.selection()), &site, value).unwrap();
        assert_ne!(row.nonce, next.nonce);
        let valid = |r: &Record| r.with_entry(&key, |_| Ok(())).is_ok();
        assert!(valid(&row));
        row.origin = "https://swapped.example".into();
        assert!(!valid(&row));
        row.origin = site.as_str().into();
        row.id[0] ^= 1;
        assert!(!valid(&row));
        row.id[0] ^= 1;
        row.version += 1;
        assert!(!valid(&row));
        row.version = VERSION;
        row.card = true;
        assert!(!valid(&row));
        row.card = false;
        row.nonce[0] ^= 1;
        assert!(!valid(&row));
        row.nonce[0] ^= 1;
        row.ciphertext[0] ^= 1;
        assert!(!valid(&row));
    }

    #[test]
    fn every_envelope_byte_and_container_are_authenticated() {
        let db = Store {
            id: random().unwrap(),
            key: new_key().unwrap(),
            rows: Vec::new(),
        };
        let mut blob = db.seal(None).unwrap();
        assert!(Store::open(&blob, None, db.key.clone()).is_ok());
        assert!(Store::open(&blob, Some([0; 16]), db.key.clone()).is_err());
        assert!(Store::open(&blob, None, new_key().unwrap()).is_err());
        for i in 0..blob.len() {
            assert!(Store::open(&blob[..i], None, db.key.clone()).is_err());
            blob[i] ^= 1;
            assert!(Store::open(&blob, None, db.key.clone()).is_err());
            blob[i] ^= 1;
        }
    }
}
