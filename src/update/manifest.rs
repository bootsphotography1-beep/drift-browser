//! The signed list of what is in a release.
//!
//! The signature covers the version together with the size and SHA-256 of every
//! file. A file from another release, or an old list under a new tag, does not fit.
use super::{newer, Reason, Result, Version, REPOSITORY};
use minisign_verify::{PublicKey, Signature};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{self, Read};

/// Much larger than any real one.
pub const LIMIT: u64 = 64 * 1024;
pub const SIGNATURE_LIMIT: u64 = 4096;
/// No release comes close to this.
pub const LARGEST: u64 = 512 * 1024 * 1024;
const SCHEMA: u32 = 1;
const APP: &str = "org.floe.browser";

/// What this build of floe can install, or nothing on a system without updates.
pub const TARGET: &str = if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    "macos-arm64"
} else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
    "macos-x64"
} else if cfg!(all(windows, target_arch = "x86_64")) {
    "windows-x64"
} else if cfg!(all(windows, target_arch = "aarch64")) {
    "windows-arm64"
} else {
    ""
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub schema: u32,
    /// The key could sign for another app one day. This list is for floe.
    pub app: String,
    pub version: String,
    pub files: Vec<File>,
    /// UTC Unix seconds. Checked again when an approved update is installed.
    pub expires: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct File {
    pub target: String,
    pub name: String,
    pub size: u64,
    /// In lowercase hexadecimal.
    pub sha256: String,
}

/// A newer version, signed, with a file for this computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub version: Version,
    pub file: File,
    pub expires: u64,
}

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(u64::MAX, |t| t.as_secs())
}

impl Offer {
    pub fn current(&self) -> Result<()> {
        (now() < self.expires).then_some(()).ok_or(Reason::Expired)
    }

    pub fn url(&self) -> String {
        format!(
            "https://github.com/{REPOSITORY}/releases/download/v{}/{}",
            self.version, self.file.name
        )
    }
}

/// The keys that may sign a release. More than one while a new one takes over.
#[derive(Clone)]
pub struct Keys(Vec<PublicKey>);

impl Keys {
    /// The ones that are compiled into floe. A build without any never looks for
    /// updates and accepts none.
    pub fn embedded() -> Self {
        Self::read(include_str!("../../packaging/update/floe-update.pub"))
    }

    /// One key in each line, in base64. Lines that are not a key are comments.
    pub fn read(text: &str) -> Self {
        Self(
            text.lines()
                .filter_map(|line| PublicKey::from_base64(line.trim()).ok())
                .collect(),
        )
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn signed(&self, bytes: &[u8], signature: &str) -> Result<()> {
        let signature = Signature::decode(signature).map_err(|_| Reason::Unsigned)?;
        // The old kind of signature, without a hash first, is never accepted.
        (self.0.iter())
            .any(|key| key.verify(bytes, &signature, false).is_ok())
            .then_some(())
            .ok_or(Reason::Unsigned)
    }
}

impl Manifest {
    /// Nothing in `bytes` is looked at before the signature is known to be good.
    pub fn open(keys: &Keys, bytes: &[u8], signature: &str) -> Result<Self> {
        if bytes.len() as u64 > LIMIT || signature.len() as u64 > SIGNATURE_LIMIT {
            return Err(Reason::Malformed);
        }
        keys.signed(bytes, signature)?;
        let list: Self = serde_json::from_slice(bytes).map_err(|_| Reason::Malformed)?;
        list.check()?;
        Ok(list)
    }

    pub fn new(version: &Version, files: Vec<File>) -> Result<Self> {
        let list = Self {
            schema: SCHEMA,
            app: APP.into(),
            version: version.to_string(),
            files,
            expires: now().checked_add(30 * 86400).ok_or(Reason::Expired)?,
        };
        list.check()?;
        Ok(list)
    }

    pub fn version(&self) -> Result<Version> {
        Version::parse(&self.version).map_err(|_| Reason::Malformed)
    }

    fn check(&self) -> Result<()> {
        let version = self.version()?;
        let once = |file: &File| {
            self.files
                .iter()
                .filter(|f| f.target == file.target)
                .count()
                == 1
        };
        let fine = self.schema == SCHEMA
            && self.app == APP
            && version.pre.is_empty()
            && version.build.is_empty()
            && self.files.iter().all(|f| f.sound() && once(f));
        fine.then_some(()).ok_or(Reason::Malformed)
    }

    /// What this list has for a computer of the kind `target` that runs `running`.
    pub fn offer(&self, running: &Version, target: &str) -> Result<Offer> {
        let version = self.version()?;
        newer(&version, running)?;
        let file = self.files.iter().find(|f| f.target == target);
        let offer = Offer {
            version,
            file: file.ok_or(Reason::Nothing)?.clone(),
            expires: self.expires,
        };
        offer.current()?;
        Ok(offer)
    }
}

impl File {
    /// The name becomes part of an address and of a path.
    fn sound(&self) -> bool {
        let plain = |b: u8| b.is_ascii_alphanumeric() || b"-_.".contains(&b);
        (5..=128).contains(&self.name.len())
            && self.name.bytes().all(plain)
            && self.name.starts_with(|c: char| c.is_ascii_alphanumeric())
            && !self.name.contains("..")
            && !self.name.ends_with('.')
            && !reserved(&self.name)
            && !self.target.is_empty()
            && (1..=LARGEST).contains(&self.size)
            && self.sha256.len() == 64
            && (self.sha256.bytes()).all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    }

    pub fn describe(target: &str, name: &str, from: &mut impl Read) -> io::Result<Self> {
        let (size, sha256) = measure(from, LARGEST)?;
        Ok(Self {
            target: target.into(),
            name: name.into(),
            size,
            sha256,
        })
    }

    /// Whether `from` holds exactly the file on the list.
    pub fn matches(&self, from: &mut impl Read) -> Result<()> {
        let found = measure(from, self.size).map_err(|e| match e.kind() {
            io::ErrorKind::FileTooLarge => Reason::Mismatch,
            _ => Reason::Storage,
        })?;
        if found == (self.size, self.sha256.clone()) {
            Ok(())
        } else {
            Err(Reason::Mismatch)
        }
    }
}

fn reserved(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let stem = name.split('.').next().unwrap_or_default();
    matches!(
        name.as_str(),
        super::MANIFEST | super::SIGNATURE | "outcome.json" | "helper" | "before"
    ) || matches!(stem, "con" | "prn" | "aux" | "nul")
        || matches!(
            stem.as_bytes(),
            [b'c', b'o', b'm', b'1'..=b'9'] | [b'l', b'p', b't', b'1'..=b'9']
        )
}

fn measure(from: &mut impl Read, limit: u64) -> io::Result<(u64, String)> {
    let mut hash = Sha256::new();
    let size = io::copy(&mut from.take(limit + 1), &mut hash)?;
    if size > limit {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    Ok((size, hex(&hash.finalize())))
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
