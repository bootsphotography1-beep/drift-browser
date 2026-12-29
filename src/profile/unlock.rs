use super::*;
use keyring::Entry;
use std::io::Read;
use uuid::Uuid;

const ID: &str = "profile.key-id";
const SERVICE: &str = "org.floe.browser.local-profile.v1";
const MIB: u64 = 1024 * 1024;

fn sidecar(name: &str) -> bool {
    name.starts_with("imports-")
        && [".sqlite-shm", ".sqlite-wal", ".sqlite-journal"]
            .iter()
            .any(|suffix| name.ends_with(suffix))
}

pub(super) fn limit(name: &str) -> Option<u64> {
    match name {
        "session.json" | "pins.json" => Some(128 * MIB),
        "preferences.json" | "downloads.json" | "shield.json" | "canvas.json" => Some(MIB),
        "canvas.id" => Some(16),
        "icons.json" => Some(64 * MIB),
        "background.image" => Some(crate::backdrop::LIMIT as u64),
        "history.json" => Some(32 * MIB),
        _ if sidecar(name) => Some(database::LIMIT),
        // Older NamedTempFile writes could leave plaintext after a crash.
        _ if name
            .strip_prefix(".tmp")
            .is_some_and(|id| id.len() == 6 && id.bytes().all(|b| b.is_ascii_alphanumeric())) =>
        {
            Some(128 * MIB)
        }
        _ if name.starts_with("history-") && name.ends_with(".json") => Some(32 * MIB),
        _ if name.starts_with("session.invalid-") || name.starts_with("pins.invalid-") => {
            Some(128 * MIB)
        }
        _ if name.starts_with("imports-")
            && (name.ends_with(".sqlite") || name.ends_with(".sqlite.logins")) =>
        {
            Some(database::LIMIT)
        }
        _ => None,
    }
}

fn stores(root: &Path) -> io::Result<Vec<(PathBuf, u64)>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(root)? {
        let path = entry?.path();
        if let Ok(name) = purpose(&path) {
            if let Some(max) = limit(name) {
                files.push((path, max));
            }
        }
    }
    Ok(files)
}

fn encrypted(path: &Path, limit: u64) -> io::Result<bool> {
    let mut header = [0; MAGIC.len()];
    let mut file = storage::open_regular(path, limit + OVERHEAD)?;
    if file.metadata()?.len() < MAGIC.len() as u64 {
        return Ok(false);
    }
    file.read_exact(&mut header)?;
    Ok(header == MAGIC)
}

fn credential(id: Uuid) -> io::Result<Entry> {
    Entry::new(SERVICE, &id.to_string()).map_err(|_| invalid())
}

#[cfg(windows)]
fn store_key(id: Uuid, key: &mut [u8]) -> io::Result<()> {
    use windows_sys::Win32::Security::Credentials::{
        CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
    };
    // keyring's default Windows writer allows enterprise roaming. Keep this
    // credential local to the current user on this computer.
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    let mut target = wide(&format!("{id}.{SERVICE}"));
    let mut account = wide(&id.to_string());
    let credential = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: target.as_mut_ptr(),
        UserName: account.as_mut_ptr(),
        CredentialBlobSize: key.len() as u32,
        CredentialBlob: key.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };
    // SAFETY: both NUL-terminated strings and the sized key buffer are live
    // throughout the synchronous call. CredWriteW copies their contents.
    if unsafe { CredWriteW(&credential, 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn fetch(entry: &Entry) -> io::Result<Secret> {
    let key = Zeroizing::new(entry.get_secret().map_err(|_| invalid())?);
    if key.len() != 32 {
        return Err(invalid());
    }
    Ok(key)
}

impl Profile {
    pub fn unlock(root: &Path) -> io::Result<Self> {
        storage::directory(root)?;
        let path = root.join("profile.lock");
        let lock = match fs::File::create_new(&path) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => storage::open_regular(&path, 0)?,
            Err(e) => return Err(e),
        };
        // WouldBlock means that another floe has this profile open.
        lock.try_lock().map_err(io::Error::from)?;

        // Only a public random lookup ID and an authenticated migration flag live on disk.
        let marker = root.join(ID);
        let (profile, id) = match storage::read(&marker, 128) {
            Ok(data) => {
                let (id, state) = data.split_at_checked(16).ok_or_else(invalid)?;
                let id = Uuid::from_slice(id).map_err(|_| invalid())?;
                let profile = Self::new(fetch(&credential(id)?)?, Some(lock));
                match &profile.open(ID, state)?[..] {
                    b"ready" => return Ok(profile),
                    b"migrating" => (profile, id),
                    _ => return Err(invalid()),
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                // A missing marker must never strand an existing encrypted profile.
                for (path, max) in stores(root)? {
                    if encrypted(&path, max)? {
                        return Err(invalid());
                    }
                }
                let id = Uuid::new_v4();
                let credential = credential(id)?;
                if !matches!(
                    credential.get_secret().map(Zeroizing::new),
                    Err(keyring::Error::NoEntry)
                ) {
                    return Err(invalid());
                }
                let mut profile = Self::ephemeral()?;
                profile._lock = Some(lock);
                #[cfg(windows)]
                store_key(id, &mut profile.master)?;
                #[cfg(target_os = "macos")]
                credential
                    .set_secret(&profile.master)
                    .map_err(|_| invalid())?;
                if fetch(&credential)? != profile.master {
                    return Err(invalid());
                }
                profile.mark(&marker, id, b"migrating")?;
                (profile, id)
            }
            Err(e) => return Err(e),
        };
        profile.migrate(root)?;
        profile.mark(&marker, id, b"ready")?;
        Ok(profile)
    }

    fn mark(&self, marker: &Path, id: Uuid, phase: &[u8]) -> io::Result<()> {
        let mut record = id.as_bytes().to_vec();
        record.extend(self.seal(ID, phase)?);
        storage::write_atomic(marker, &record)
    }

    pub(super) fn migrate(&self, root: &Path) -> io::Result<()> {
        // Leave sidecars for SQLite recovery. Only seal surviving or orphaned
        // files after all legacy databases have closed successfully.
        let mut files = stores(root)?;
        files.sort_by_key(|(path, _)| purpose(path).is_ok_and(sidecar));
        for (path, max) in files {
            if sidecar(purpose(&path)?) && !path.try_exists()? {
                continue;
            }
            if encrypted(&path, max)? {
                // A previous run may have stopped after publishing this file.
                self.read(&path, max)?;
            } else if purpose(&path)?.ends_with(".sqlite") {
                database::migrate(self, &path).map_err(|_| invalid())?;
            } else {
                let bytes = Zeroizing::new(storage::read(&path, max)?);
                self.write(&path, &bytes)?;
            }
        }
        Ok(())
    }
}
