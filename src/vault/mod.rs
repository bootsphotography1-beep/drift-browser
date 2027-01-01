//! Native-only, per-container vault. Call blocking operations on a worker.
//! Only trusted chrome may mint a Gesture. No API here is a web IPC handler.
//! See docs/security/vault-threat-model.md and docs/security/vault-api.md.
mod crypto;
mod data;
mod detection;
mod fill;
mod pending;
mod protection;
mod transfer;
pub use fill::{FillCompletion, FillPermit, Preparation};
pub use protection::PromptFor;
pub use transfer::ImportedLogin;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod platform;
#[cfg(windows)]
#[path = "windows.rs"]
mod platform;
mod site;
#[cfg(test)]
mod tests;

use crate::storage;
pub use crypto::Selection;
use crypto::{Key, Store, LIMIT};
pub use data::{Brand, Entry, Mask};
pub use detection::{Attempt, Evidence, Fields, FormKind, Offer, Prompt, Review};
pub use site::{Frame, Origin, Target};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

pub type Scope = Option<[u8; 16]>;
pub type Result<T> = std::result::Result<T, Error>;
const AUTH_WINDOW: Duration = Duration::from_secs(60);
const GESTURE_WINDOW: Duration = Duration::from_secs(5);
pub const DISPLAY_WINDOW: Duration = Duration::from_secs(30);

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Denied,
    Unavailable,
    Invalid,
    UnsafeSite,
    Stale,
    Conflict,
    Corrupt,
    Full,
    Storage,
}

trait Keystore: Send + Sync {
    // Both operations must perform fresh OS verification before key access.
    fn create(&self, name: &str, auth: &Gesture) -> Result<Key>;
    fn discard_unpublished(&self, name: &str);
    fn load(&self, name: &str, reason: &str, auth: &Gesture) -> Result<Key>;
}

pub struct Vault {
    scope: Scope,
    path: PathBuf,
    keys: Box<dyn Keystore>,
    epoch: AtomicU64,
    pending: Arc<pending::Pending>,
}

/// Short-lived, single-use and bound to one vault, never a serialized token.
pub struct Gesture {
    vault: Arc<Vault>,
    cancellation: Cancellation,
    prompt: Option<protection::PromptFn>,
    #[cfg(windows)]
    hwnd: isize,
    epoch: u64,
    started: Instant,
}

/// Keep this handle in chrome to revoke a single in-flight request.
#[derive(Clone, Default)]
pub struct Cancellation {
    canceled: Arc<AtomicBool>,
    owner: Option<(std::sync::Weak<Vault>, u64, Instant)>,
}

impl Cancellation {
    pub fn cancel(&self) {
        self.canceled.store(true, Ordering::Release);
    }

    /// Check again before consuming a worker result on the UI thread.
    pub fn expired(&self) -> bool {
        self.canceled.load(Ordering::Acquire)
            || self.owner.as_ref().is_some_and(|(vault, epoch, start)| {
                start.elapsed() >= AUTH_WINDOW
                    || vault
                        .upgrade()
                        .is_none_or(|v| v.epoch.load(Ordering::Acquire) != *epoch)
            })
    }
}

pub enum Summary<'a> {
    Login(&'a str),
    Card(Mask),
}

pub struct Row<'a> {
    pub selection: Selection,
    pub origin: &'a Origin,
    pub summary: Summary<'a>,
}

/// Native caller must ask for the security code at fill time. It is
/// borrowed transiently and cannot be represented in Entry or Store.
pub enum Fill<'a> {
    Login {
        username: &'a str,
        password: &'a str,
    },
    Card {
        name: &'a str,
        number: &'a str,
        month: u8,
        year: u16,
        cvv: &'a str,
    },
}

#[derive(PartialEq, Eq, Debug)]
pub enum Event {
    Lookalike,
    Saved,
    Updated,
    Deleted,
    Filled,
}

impl Drop for Vault {
    fn drop(&mut self) {
        self.pending.clear();
    }
}

impl Vault {
    /// Share across chrome windows. Profile owns the cross-process lock.
    pub fn for_container(scope: Scope) -> Result<Arc<Self>> {
        let path = crate::preferences::path()
            .ok_or(Error::Storage)?
            .with_file_name(format!("vault-{}.bin", scope_name(scope)));
        Ok(Arc::new(Self {
            scope,
            path,
            keys: Box::new(platform::Native),
            epoch: AtomicU64::new(0),
            pending: Arc::default(),
        }))
    }

    /// Call only on an explicit click or key choice in trusted chrome.
    pub fn user_gesture(self: &Arc<Self>, #[cfg(windows)] hwnd: isize) -> Gesture {
        Gesture {
            vault: self.clone(),
            cancellation: Cancellation::default(),
            prompt: None,
            #[cfg(windows)]
            hwnd,
            epoch: self.epoch.load(Ordering::Acquire),
            started: Instant::now(),
        }
    }

    /// Forget one tab's queued submissions and fills on close or dismissal.
    pub fn dismiss_tab(&self, tab: u64) {
        self.pending.dismiss(tab);
    }

    /// Revoke all operations on screen lock, suspend or container teardown.
    pub fn lock(&self) {
        self.epoch.fetch_add(1, Ordering::AcqRel);
        self.pending.clear();
    }

    fn key_name(&self, id: [u8; 16]) -> String {
        format!(
            "org.floe.browser.vault.v1/{}/{}",
            scope_name(self.scope),
            uuid::Uuid::from_bytes(id)
        )
    }

    fn read(&self) -> Result<Option<Vec<u8>>> {
        match storage::read(&self.path, LIMIT + protection::HEADER as u64) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(Error::Storage),
        }
    }
}

fn scope_name(scope: Scope) -> String {
    scope.map_or_else(
        || "personal".to_owned(),
        |id| uuid::Uuid::from_bytes(id).to_string(),
    )
}

// Only serialize compare-and-publish. No mutex is held during OS prompts
// or callbacks. A second window cannot clobber a concurrent save.
static PUBLISH: Mutex<()> = Mutex::new(());

impl Gesture {
    pub fn cancellation(&self) -> Cancellation {
        Cancellation {
            canceled: self.cancellation.canceled.clone(),
            owner: Some((Arc::downgrade(&self.vault), self.epoch, self.started)),
        }
    }

    #[cfg(any(test, target_os = "macos"))]
    fn wait_for_auth(&self, rx: std::sync::mpsc::Receiver<bool>) -> Result<()> {
        self.wait_for_reply(rx)?.then_some(()).ok_or(Error::Denied)
    }

    fn wait_for_reply<T>(&self, rx: std::sync::mpsc::Receiver<T>) -> Result<T> {
        use std::sync::mpsc::RecvTimeoutError;
        loop {
            self.check(AUTH_WINDOW)?;
            match rx.recv_timeout(Duration::from_millis(50)) {
                Ok(value) => return self.check(AUTH_WINDOW).map(|_| value),
                Err(RecvTimeoutError::Timeout) => continue,
                _ => return Err(Error::Denied),
            }
        }
    }

    fn check(&self, timeout: Duration) -> Result<()> {
        if self.cancellation.canceled.load(Ordering::Acquire)
            || self.epoch != self.vault.epoch.load(Ordering::Acquire)
            || self.started.elapsed() >= timeout
        {
            return Err(Error::Stale);
        }
        Ok(())
    }

    pub fn with_prompt(
        mut self,
        prompt: impl Fn(PromptFor) -> Result<zeroize::Zeroizing<String>> + Send + 'static,
    ) -> Self {
        self.prompt = Some(Box::new(prompt));
        self
    }

    fn ask(&self, purpose: PromptFor) -> Result<zeroize::Zeroizing<String>> {
        self.check(AUTH_WINDOW)?;
        let answer = self.prompt.as_ref().ok_or(Error::Denied)?(purpose)?;
        self.check(AUTH_WINDOW)?;
        if answer.is_empty() || answer.len() > 4096 {
            return Err(Error::Invalid);
        }
        Ok(answer)
    }

    fn open(&self, reason: &str) -> Result<(Vec<u8>, Store)> {
        self.open_with_device(reason)
            .map(|(bytes, store, _)| (bytes, store))
    }

    fn open_with_device(&self, reason: &str) -> Result<(Vec<u8>, Store, Key)> {
        self.check(GESTURE_WINDOW)?;
        let bytes = self.vault.read()?.ok_or(Error::Unavailable)?;
        let (header, payload) = protection::local(&bytes)?;
        let id = Store::key_id(payload)?;
        self.check(GESTURE_WINDOW)?;
        let key = self
            .vault
            .keys
            .load(&self.vault.key_name(id), reason, self)?;
        self.check(AUTH_WINDOW)?;
        let master = if header.is_empty() {
            key.clone()
        } else {
            protection::derive(header, &self.ask(PromptFor::Unlock)?, Some(&key))?
        };
        let store = Store::open(payload, self.vault.scope, master)?;
        if self.vault.read()?.as_ref() != Some(&bytes) {
            return Err(Error::Stale);
        }
        self.check(AUTH_WINDOW)?;
        Ok((bytes, store, key))
    }

    fn publish(&self, before: Option<Vec<u8>>, store: Store) -> Result<()> {
        let header = protection::local(before.as_deref().unwrap_or_default())?
            .0
            .to_vec();
        self.publish_with_header(before, store, header)
    }

    fn publish_with_header(
        &self,
        before: Option<Vec<u8>>,
        store: Store,
        mut bytes: Vec<u8>,
    ) -> Result<()> {
        bytes.extend(store.seal(self.vault.scope)?);
        drop(store);
        let _writer = PUBLISH.lock().map_err(|_| Error::Unavailable)?;
        if self.vault.read()? != before {
            return Err(Error::Stale);
        }
        self.check(AUTH_WINDOW)?;
        storage::write_atomic(&self.vault.path, &bytes).map_err(|_| Error::Storage)?;
        if self.vault.read()?.as_ref() != Some(&bytes) {
            return Err(Error::Storage);
        }
        Ok(())
    }

    /// Explicit opt-in only. A missing key never triggers provisioning.
    pub fn create(self) -> Result<()> {
        self.initialize(None)
    }

    pub fn create_with_login(self, origin: &Origin, username: &str, password: &str) -> Result<()> {
        let value = Entry::Login { username, password };
        value.validate()?;
        if !origin.eligible() {
            return Err(Error::UnsafeSite);
        }
        self.initialize(Some((origin, value)))
    }

    fn initialize(self, first: Option<(&Origin, Entry<'_>)>) -> Result<()> {
        self.check(GESTURE_WINDOW)?;
        if self.vault.read()?.is_some() {
            return Err(Error::Conflict);
        }
        let id = crypto::random()?;
        let name = self.vault.key_name(id);
        let key = self.vault.keys.create(&name, &self)?;
        let mut store = Store {
            id,
            rows: Vec::new(),
            key,
        };
        let result = (|| {
            if let Some((origin, value)) = first {
                store.put(None, origin, value)?;
            }
            self.publish(None, store)
        })();
        // Only discard if no write was even attempted. A sync failure
        // after atomic replacement must never strand the new vault.
        if matches!(
            result,
            Err(Error::Stale | Error::Unavailable | Error::Full | Error::Corrupt)
        ) {
            self.vault.keys.discard_unpublished(&name);
        }
        result
    }

    /// Unlocked only for this callback sequence. No reusable key, reveal
    /// permission or card number is returned with the list.
    pub fn unlock(self, visit: impl FnMut(Row<'_>)) -> Result<()> {
        self.list(None, visit).map(|_| ())
    }

    fn list(
        self,
        filter: Option<&Origin>,
        mut visit: impl FnMut(Row<'_>),
    ) -> Result<Option<Event>> {
        let (_, store) = self.open("View saved floe accounts and masked cards")?;
        let mut warn = filter.is_some_and(Origin::is_idn);
        for record in &store.rows {
            let origin = record.origin()?;
            if let Some(site) = filter {
                warn |= site.warns_about(&origin);
                if !site.matches(&origin) {
                    continue;
                }
            }
            record.with_entry(&store.key, |entry| {
                let summary = match entry {
                    Entry::Login { username, .. } => Summary::Login(username),
                    Entry::Card { number, .. } => Summary::Card(Mask::of(number)),
                };
                self.check(AUTH_WINDOW)?;
                visit(Row {
                    selection: record.selection(),
                    origin: &origin,
                    summary,
                });
                Ok(())
            })?;
        }
        Ok(warn.then_some(Event::Lookalike))
    }

    pub fn reveal(self, selection: Selection, show: impl FnOnce(Entry<'_>)) -> Result<()> {
        let (_, store) = self.open("Reveal a saved floe password or card")?;
        store.find(selection)?.with_entry(&store.key, |entry| {
            self.check(AUTH_WINDOW)?;
            show(entry);
            Ok(())
        })
    }

    pub fn save(self, origin: &Origin, value: Entry<'_>) -> Result<Selection> {
        self.write(None, origin, value)
    }

    pub fn edit(
        self,
        selection: Selection,
        origin: &Origin,
        value: Entry<'_>,
    ) -> Result<Selection> {
        self.write(Some(selection), origin, value)
    }

    fn write(self, old: Option<Selection>, origin: &Origin, value: Entry<'_>) -> Result<Selection> {
        value.validate()?;
        let (bytes, mut store) = self.open(if old.is_some() {
            "Update a saved floe entry"
        } else {
            "Save a new floe entry"
        })?;
        let selection = store.put(old, origin, value)?;
        self.publish(Some(bytes), store)?;
        Ok(selection)
    }

    pub fn delete(self, selection: Selection) -> Result<Event> {
        let (bytes, mut store) = self.open("Delete a saved floe entry")?;
        store.find(selection)?;
        store.rows.retain(|r| r.selection() != selection);
        self.publish(Some(bytes), store)?;
        Ok(Event::Deleted)
    }

    /// Return only exact matches to native chrome, plus a non-authorizing
    /// warning. Never send the result or account count to a page.
    pub fn suggestions(self, target: &Target, visit: impl FnMut(Row<'_>)) -> Result<Option<Event>> {
        if target.scope != self.vault.scope {
            return Err(Error::UnsafeSite);
        }
        self.list(Some(&target.origin), visit)
    }
}
