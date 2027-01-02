use super::vault::store_secret;
use super::*;
use keyring::Entry;
use std::io::{Read, Seek, SeekFrom};
use uuid::Uuid;

#[cfg(any(windows, test))]
mod readback;

const ID: &str = "profile.key-id";
const SERVICE: &str = "org.floe.browser.local-profile.v1";
const MIB: u64 = 1024 * 1024;
const MAX_PREFLIGHT_FILE: usize = 8 * 1024 * 1024;
const MAX_PREFLIGHT_TOTAL: usize = 16 * 1024 * 1024;

fn cacheable_preflight(name: &str, len: usize) -> bool {
    len <= MAX_PREFLIGHT_FILE
        && (matches!(
            name,
            "session.json"
                | "preferences.json"
                | "shield.json"
                | "downloads.json"
                | "icons.json"
                | crate::waiting::FILE_NAME
        ) || history::is_store(name))
}

fn sidecar(name: &str) -> bool {
    name.starts_with("imports-")
        && [".sqlite-shm", ".sqlite-wal", ".sqlite-journal"]
            .iter()
            .any(|suffix| name.ends_with(suffix))
}

// Writers before encrypted staging used three different naming schemes.
// Match only their exact basenames, including the decimal PID or canonical
// UUID. A leftover is a recovery copy, never a replacement for a live store.
fn legacy_temp_limit(name: &str) -> Option<u64> {
    if name == "preferences.json.tmp" {
        return Some(MIB);
    }
    if name == "background.image.tmp" {
        return Some(crate::backdrop::LIMIT as u64);
    }
    if name
        .strip_prefix(".tmp")
        .is_some_and(|id| id.len() == 6 && id.bytes().all(|b| b.is_ascii_alphanumeric()))
    {
        return Some(128 * MIB);
    }
    let canonical_uuid = |s: &str| Uuid::parse_str(s).is_ok_and(|id| id.to_string() == s);
    if name.strip_prefix("canvas.").is_some_and(canonical_uuid) {
        return Some(MIB);
    }
    let (base, pid) = name.strip_suffix(".tmp")?.rsplit_once('.')?;
    if !pid
        .parse::<u32>()
        .is_ok_and(|n| n != 0 && n.to_string() == pid)
    {
        return None;
    }
    match base {
        "session" | "pins" => Some(128 * MIB),
        "downloads" => Some(MIB),
        "icons" => Some(64 * MIB),
        "history" => Some(history::LIMIT),
        _ if base.strip_prefix("history-").is_some_and(canonical_uuid) => Some(history::LIMIT),
        _ => None,
    }
}

pub(super) fn limit(name: &str) -> Option<u64> {
    match name {
        "session.json" | "pins.json" => Some(128 * MIB),
        "preferences.json" | "downloads.json" | "shield.json" | "canvas.json" | "update.json" => {
            Some(MIB)
        }
        "canvas.id" => Some(16),
        crate::waiting::FILE_NAME => Some(64 * 1024),
        "icons.json" => Some(64 * MIB),
        "background.image" => Some(crate::backdrop::LIMIT as u64),
        _ if history::is_store(name) => Some(history::LIMIT),
        _ if sidecar(name) => Some(database::LIMIT),
        _ if name.starts_with("session.invalid-") || name.starts_with("pins.invalid-") => {
            Some(128 * MIB)
        }
        _ if name.starts_with("imports-")
            && (name.ends_with(".sqlite") || name.ends_with(".sqlite.logins")) =>
        {
            Some(database::LIMIT)
        }
        _ => legacy_temp_limit(name),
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

fn has_magic(file: &mut fs::File, size: u64) -> io::Result<bool> {
    if size < MAGIC.len() as u64 {
        return Ok(false);
    }
    let mut header = [0; MAGIC.len()];
    file.seek(SeekFrom::Start(0))?;
    file.read_exact(&mut header)?;
    file.seek(SeekFrom::Start(0))?;
    Ok(header == MAGIC)
}

fn encrypted(path: &Path) -> io::Result<bool> {
    let mut file = storage::open_regular(path, u64::MAX)?;
    let size = file.metadata()?.len();
    has_magic(&mut file, size)
}

fn credential(id: Uuid) -> io::Result<Entry> {
    Entry::new(SERVICE, &id.to_string()).map_err(|_| denied())
}

fn denied() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "Credential store unavailable",
    )
}

fn fetch(entry: &Entry) -> io::Result<Secret> {
    let key = Zeroizing::new(entry.get_secret().map_err(|e| match e {
        keyring::Error::NoEntry => io::Error::new(io::ErrorKind::NotFound, "Profile key missing"),
        _ => denied(),
    })?);
    if key.len() != 32 {
        return Err(invalid());
    }
    Ok(key)
}

#[derive(Debug)]
pub enum Recovery {
    MissingKey,
    DamagedMarker,
    DamagedFiles(Vec<PathBuf>),
}

fn sync_dir(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    fs::File::open(dir)?.sync_all()?;
    #[cfg(windows)]
    let _ = dir;
    Ok(())
}

// Called only under the profile lock. Move originals, including any legacy
// bytes, without decoding or re-writing them. Never reuse an archive name.
pub(super) fn quarantine(
    root: &Path,
    reason: Recovery,
    confirm: &mut impl FnMut(&Recovery, &Path) -> bool,
) -> io::Result<()> {
    let parent = root.join("quarantine");
    let dest = parent.join(Uuid::new_v4().to_string());
    let paths = match &reason {
        Recovery::DamagedFiles(files) => files.clone(),
        _ => {
            let mut paths: Vec<_> = stores(root)?.into_iter().map(|(p, _)| p).collect();
            let marker = root.join(ID);
            // Keep the old marker until every corresponding store is safe.
            if marker.try_exists()? {
                paths.push(marker);
            }
            paths
        }
    };
    for path in &paths {
        storage::open_regular(path, u64::MAX)?;
    }
    if !confirm(&reason, &dest) {
        return Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "Recovery declined",
        ));
    }
    storage::directory(&parent)?;
    fs::create_dir(&dest)?;
    sync_dir(root)?;
    sync_dir(&parent)?;
    for path in paths {
        fs::rename(&path, dest.join(purpose(&path)?))?;
        sync_dir(&dest)?;
        sync_dir(root)?;
    }
    Ok(())
}

fn existing(root: &Path, had_lock: bool) -> io::Result<Option<(Profile, Uuid, bool)>> {
    let marker = root.join(ID);
    let data = match storage::open_regular(&marker, u64::MAX) {
        Ok(file) if file.metadata()?.len() > 128 => return Err(invalid()),
        Ok(file) => storage::read_file(file, 128)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            for (path, _) in stores(root)? {
                // Never treat a previously opened profile as a first upgrade
                // just because its marker (or even its magic bytes) was lost.
                if had_lock || encrypted(&path)? || purpose(&path)?.ends_with(".logins") {
                    return Err(invalid());
                }
            }
            return Ok(None);
        }
        Err(e) => return Err(e),
    };
    let (id, state) = data.split_at_checked(16).ok_or_else(invalid)?;
    let id = Uuid::from_slice(id).map_err(|_| invalid())?;
    if !state.starts_with(MAGIC) || state.len() < OVERHEAD as usize {
        return Err(invalid());
    }
    let profile = Profile::new(fetch(&credential(id)?)?, None);
    let migrating = match &profile.open(ID, state)?[..] {
        b"ready" => false,
        b"migrating" => true,
        _ => return Err(invalid()),
    };
    Ok(Some((profile, id, migrating)))
}

impl Profile {
    pub fn unlock(root: &Path) -> io::Result<Self> {
        Self::unlock_with_recovery(root, |_, _| false)
    }

    pub fn unlock_with_recovery(
        root: &Path,
        mut confirm: impl FnMut(&Recovery, &Path) -> bool,
    ) -> io::Result<Self> {
        storage::directory(root)?;
        let path = root.join("profile.lock");
        let (lock, had_lock) = match fs::File::create_new(&path) {
            Ok(file) => (file, false),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                (storage::open_regular(&path, 0)?, true)
            }
            Err(e) => return Err(e),
        };
        lock.try_lock().map_err(|e| match e {
            fs::TryLockError::WouldBlock => {
                io::Error::new(io::ErrorKind::WouldBlock, "Profile in use")
            }
            fs::TryLockError::Error(e) => e,
        })?;
        let opened = match existing(root, had_lock) {
            Ok(opened) => opened,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                quarantine(root, Recovery::MissingKey, &mut confirm)?;
                None
            }
            Err(e) if e.kind() == io::ErrorKind::InvalidData => {
                quarantine(root, Recovery::DamagedMarker, &mut confirm)?;
                None
            }
            Err(e) => return Err(e),
        };
        let marker = root.join(ID);
        let (mut profile, id, migrating) = match opened {
            Some(opened) => opened,
            None => {
                let id = Uuid::new_v4();
                let credential = credential(id)?;
                if !matches!(
                    credential.get_secret().map(Zeroizing::new),
                    Err(keyring::Error::NoEntry)
                ) {
                    return Err(denied());
                }
                let mut profile = Self::ephemeral()?;
                store_secret(&credential, &mut profile.master)?;
                let publish = || {
                    #[cfg(windows)]
                    readback::verify(&credential, &profile.master, std::thread::sleep)?;
                    #[cfg(target_os = "macos")]
                    if fetch(&credential)? != profile.master {
                        return Err(invalid());
                    }
                    profile.mark(&marker, id, b"migrating")
                };
                if let Err(e) = publish() {
                    // sync may have failed *after* rename. Never delete a key
                    // that a published marker might already reference.
                    if matches!(marker.try_exists(), Ok(false)) {
                        let _ = credential.delete_credential();
                    }
                    return Err(e);
                }
                (profile, id, true)
            }
        };
        profile._lock = Some(lock);
        profile.prepare_stores(root, migrating, &mut confirm)?;
        if migrating {
            profile.mark(&marker, id, b"ready")?;
        }
        Ok(profile)
    }

    fn mark(&self, marker: &Path, id: Uuid, phase: &[u8]) -> io::Result<()> {
        let mut record = id.as_bytes().to_vec();
        record.extend(self.seal(ID, phase)?);
        storage::write_atomic(marker, &record)
    }

    pub(super) fn prepare_stores(
        &self,
        root: &Path,
        migrating: bool,
        confirm: &mut impl FnMut(&Recovery, &Path) -> bool,
    ) -> io::Result<()> {
        let mut files = stores(root)?;
        // Recover SQLite before handling leftover sidecars. Keep all the
        // companions of an unreadable legacy database together.
        files.sort_by_key(|(path, _)| purpose(path).is_ok_and(sidecar));
        let mut damaged = Vec::new();
        let mut cached_bytes = 0usize;
        for (path, max) in files {
            let name = purpose(&path)?;
            if sidecar(name) && (!path.try_exists()? || damaged.contains(&path)) {
                continue;
            }
            let mut file = storage::open_regular(&path, u64::MAX)?;
            let size = file.metadata()?.len();
            // The split login index was introduced with encryption. No
            // unsealed version of it can be a legitimate legacy input.
            // Older upgrades missed some plaintext scratch files. Seal them
            // in place even on a ready profile. Never allow a plaintext live
            // store on that path or rewrap a damaged envelope as plaintext.
            let sealed = (!migrating && legacy_temp_limit(name).is_none())
                || name.ends_with(".logins")
                // It lets an import from Safari go on, so nobody but floe may write it.
                || name == crate::waiting::FILE_NAME
                || has_magic(&mut file, size)?;
            if size > max + if sealed { OVERHEAD } else { 0 } {
                damaged.push(path.clone());
            } else if sealed {
                // Preflight before any defaulting loader runs. This does not
                // poison the write guard for files explicitly set aside.
                let bytes = storage::read_file(file, max + OVERHEAD)?;
                match self.open(name, &bytes).and_then(|plain| {
                    history::validate(name, &plain)?;
                    Ok(plain)
                }) {
                    Ok(plain) => {
                        if cacheable_preflight(name, plain.len())
                            && cached_bytes.saturating_add(plain.len()) <= MAX_PREFLIGHT_TOTAL
                        {
                            cached_bytes += plain.len();
                            self.preflight.lock().unwrap().insert(path.clone(), plain);
                        }
                    }
                    Err(_) => damaged.push(path.clone()),
                }
            } else if name.ends_with(".sqlite") {
                // Release our read handle before SQLite opens the file.
                drop(file);
                if let Err(e) = database::migrate(self, &path) {
                    if !database::is_corrupt(&*e) {
                        return Err(io::Error::other("Could not migrate profile database"));
                    }
                    damaged.push(path.clone());
                }
            } else {
                let bytes = Zeroizing::new(storage::read_file(file, max)?);
                if history::validate(name, &bytes).is_err() {
                    // A declined upgrade must leave the original in place,
                    // including its exact plaintext bytes.
                    damaged.push(path.clone());
                } else {
                    self.write(&path, &bytes)?;
                }
            }
            if !sealed && name.ends_with(".sqlite") && damaged.last() == Some(&path) {
                for suffix in ["-journal", "-wal", "-shm"] {
                    let other = root.join(format!("{name}{suffix}"));
                    if other.try_exists()? {
                        damaged.push(other);
                    }
                }
            }
        }
        if !damaged.is_empty() {
            quarantine(root, Recovery::DamagedFiles(damaged), confirm)?;
        }
        Ok(())
    }
}
