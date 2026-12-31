//! Only profile files pass through here. External import sources use storage::read.
//! No plaintext fallback during normal reads, even if the header is damaged.
use crate::storage;
use chacha20poly1305::{
    aead::{Aead, Payload},
    KeyInit, XChaCha20Poly1305, XNonce,
};
use hkdf::Hkdf;
use sha2::Sha256;
use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
};
use zeroize::Zeroizing;

#[cfg(any(windows, target_os = "macos"))]
pub mod database;
#[cfg(any(windows, target_os = "macos"))]
pub mod history;
#[cfg(all(test, any(windows, target_os = "macos")))]
mod tests;
#[cfg(any(windows, target_os = "macos"))]
mod unlock;
#[cfg(any(windows, target_os = "macos"))]
pub mod vault;
#[cfg(any(windows, target_os = "macos"))]
pub use unlock::Recovery;

const MAGIC: &[u8] = b"FLOE\0";
const VERSION: u8 = 1;
const PREFIX: usize = MAGIC.len() + 1;
const HEADER: usize = PREFIX + 24;
const OVERHEAD: u64 = HEADER as u64 + 16;
type Secret = Zeroizing<Vec<u8>>;

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Cannot authenticate local profile",
    )
}

fn random(bytes: &mut [u8]) -> io::Result<()> {
    getrandom::fill(bytes).map_err(|_| io::Error::other("System randomness unavailable"))
}

pub struct Profile {
    master: Secret,
    // Keep an unreadable store intact even if a best-effort loader returns defaults.
    failed: Mutex<HashSet<PathBuf>>,
    // One-shot plaintext cache populated by startup authentication under the
    // exclusive profile lock, so loaders skip a second read + decrypt.
    preflight: Mutex<HashMap<PathBuf, Secret>>,
    _lock: Option<fs::File>,
}

static ACTIVE: Mutex<Weak<Profile>> = Mutex::new(Weak::new());

impl Profile {
    fn new(master: Secret, lock: Option<fs::File>) -> Self {
        Self {
            master,
            failed: Mutex::default(),
            preflight: Mutex::default(),
            _lock: lock,
        }
    }

    pub fn clear_preflight(&self) {
        self.preflight.lock().unwrap().clear();
    }

    fn cipher(&self, purpose: &str) -> io::Result<XChaCha20Poly1305> {
        let mut subkey = Zeroizing::new([0u8; 32]);
        Hkdf::<Sha256>::new(Some(b"org.floe.browser/profile/v1"), &self.master)
            .expand(purpose.as_bytes(), subkey.as_mut())
            .map_err(|_| invalid())?;
        Ok(XChaCha20Poly1305::new((&*subkey).into()))
    }

    fn seal(&self, purpose: &str, bytes: &[u8]) -> io::Result<Vec<u8>> {
        let mut out = Vec::with_capacity(bytes.len() + OVERHEAD as usize);
        out.extend_from_slice(MAGIC);
        out.push(VERSION);
        out.resize(HEADER, 0);
        random(&mut out[PREFIX..])?;
        let aad = [&out[..PREFIX], purpose.as_bytes()].concat();
        let encrypted = self
            .cipher(purpose)?
            .encrypt(
                XNonce::from_slice(&out[PREFIX..]),
                Payload {
                    msg: bytes,
                    aad: &aad,
                },
            )
            .map_err(|_| invalid())?;
        out.extend(encrypted);
        Ok(out)
    }

    fn open(&self, purpose: &str, data: &[u8]) -> io::Result<Secret> {
        if data.len() < OVERHEAD as usize
            || !data.starts_with(MAGIC)
            || data[MAGIC.len()] != VERSION
        {
            return Err(invalid());
        }
        let aad = [&data[..PREFIX], purpose.as_bytes()].concat();
        self.cipher(purpose)?
            .decrypt(
                XNonce::from_slice(&data[PREFIX..HEADER]),
                Payload {
                    msg: &data[HEADER..],
                    aad: &aad,
                },
            )
            .map(Zeroizing::new)
            .map_err(|_| invalid())
    }

    pub fn read(&self, path: &Path, limit: u64) -> io::Result<Secret> {
        if let Some(plain) = self.preflight.lock().unwrap().remove(path) {
            if plain.len() as u64 <= limit {
                return Ok(plain);
            }
            self.failed.lock().unwrap().insert(path.into());
            return Err(io::Error::other("File too large"));
        }
        let result = storage::read(path, limit.saturating_add(OVERHEAD))
            .and_then(|data| self.open(purpose(path)?, &data));
        if matches!(&result, Err(e) if e.kind() != io::ErrorKind::NotFound) {
            self.failed.lock().unwrap().insert(path.into());
        }
        result
    }

    pub fn write(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        if self.failed.lock().unwrap().contains(path) {
            return Err(invalid());
        }
        self.preflight.lock().unwrap().remove(path);
        let name = purpose(path)?;
        #[cfg(any(windows, target_os = "macos"))]
        if unlock::limit(name).is_some_and(|max| bytes.len() as u64 > max) {
            return Err(io::Error::other("Profile store exceeds read limit"));
        }
        let data = self.seal(name, bytes)?;
        storage::write_atomic(path, &data)
    }

    /// Ask before moving damaged stores, byte for byte, into a fresh folder
    /// under `root/quarantine/<UUID>/`. Declining leaves every file untouched
    /// and returns `Interrupted`. If moving fails after consent, `write` keeps
    /// refusing to replace the affected files.
    pub fn quarantine_damaged(
        &self,
        root: &Path,
        paths: &[PathBuf],
        mut confirm: impl FnMut(&Recovery, &Path) -> bool,
    ) -> io::Result<()> {
        let mut accepted = false;
        let result = unlock::quarantine(
            root,
            Recovery::DamagedFiles(paths.to_vec()),
            &mut |why, dest| {
                accepted = confirm(why, dest);
                if accepted {
                    let mut failed = self.failed.lock().unwrap();
                    for path in paths {
                        failed.insert(path.clone());
                    }
                }
                accepted
            },
        );
        if result.is_ok() && accepted {
            let mut failed = self.failed.lock().unwrap();
            for path in paths {
                failed.remove(path);
            }
        }
        result
    }

    // The event loop owns the only long-lived reference. Dropping it releases
    // the profile lock and wipes the master after outstanding writes finish.
    pub fn activate(self) -> io::Result<Arc<Self>> {
        let mut active = ACTIVE.lock().unwrap();
        if active.upgrade().is_some() {
            return Err(io::Error::other("Profile already open"));
        }
        let profile = Arc::new(self);
        *active = Arc::downgrade(&profile);
        Ok(profile)
    }

    /// A fresh, nonpersistent key for isolated test profiles.
    pub fn ephemeral() -> io::Result<Self> {
        let mut key = Zeroizing::new(vec![0; 32]);
        random(&mut key)?;
        Ok(Self::new(key, None))
    }
}

fn purpose(path: &Path) -> io::Result<&str> {
    path.file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(invalid)
}

#[cfg(not(test))]
pub fn active() -> io::Result<Arc<Profile>> {
    ACTIVE.lock().unwrap().upgrade().ok_or_else(invalid)
}

#[cfg(test)]
pub fn active() -> io::Result<Arc<Profile>> {
    static INSTANCE: std::sync::OnceLock<Arc<Profile>> = std::sync::OnceLock::new();
    Ok(INSTANCE
        .get_or_init(|| Arc::new(Profile::ephemeral().unwrap()))
        .clone())
}

pub fn read(path: &Path, limit: u64) -> io::Result<Secret> {
    active()?.read(path, limit)
}

pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    active()?.write(path, bytes)
}
