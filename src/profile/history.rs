//! Use the same decoder during migration, authenticated preflight and loading.
use super::*;
use serde::{Deserialize, Serialize};
use std::cell::OnceCell;

pub(super) const LIMIT: u64 = 32 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
pub struct Entry {
    pub value: String,
    pub title: String,
    pub visits: u32,
    pub last: u64,
    #[serde(skip)]
    pub folded: OnceCell<(String, String)>,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Book {
    pub pages: Vec<Entry>,
    pub searches: Vec<Entry>,
}

pub(super) fn is_store(name: &str) -> bool {
    name == "history.json" || (name.starts_with("history-") && name.ends_with(".json"))
}

fn decode(bytes: &[u8]) -> io::Result<Book> {
    serde_json::from_slice(bytes)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "Unreadable history"))
}

pub(super) fn validate(name: &str, bytes: &[u8]) -> io::Result<()> {
    if is_store(name) {
        decode(bytes)?;
    }
    Ok(())
}

impl Profile {
    pub fn read_history(&self, path: &Path) -> io::Result<Option<Book>> {
        match self.read(path, LIMIT) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
            Ok(bytes) => decode(&bytes).map(Some).inspect_err(|_| {
                // The file may have changed since preflight. Block even a
                // queued write until explicit recovery on the next startup.
                self.failed.lock().unwrap().insert(path.to_owned());
            }),
        }
    }
}
