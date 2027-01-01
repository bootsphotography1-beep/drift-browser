//! Chrome owns opaque handles. The vault owns (and can wipe) pending
//! secrets, even while an OS prompt or a UI-thread handoff is outstanding.
use super::{crypto, detection::Submission, fill::Prepared, Error, Result};
use std::{
    collections::HashMap,
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
pub(super) enum Slot {
    Tab(u64),
    Fill(u64),
}
pub(super) enum Payload {
    Login(Submission),
    Fill(Prepared),
}

pub(super) struct Item {
    id: [u8; 16],
    pub deadline: Instant,
    pub value: Payload,
}

#[derive(Default)]
struct State {
    items: HashMap<Slot, Item>,
    running: bool,
}

#[derive(Default)]
pub(super) struct Pending {
    state: Mutex<State>,
    changed: Condvar,
}

pub(super) struct Handle {
    pub owner: Arc<Pending>,
    slot: Slot,
    id: [u8; 16],
}

impl Pending {
    pub fn dismiss(&self, tab: u64) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.items.remove(&Slot::Tab(tab));
        state.items.remove(&Slot::Fill(tab));
        self.changed.notify_one();
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.state.lock().unwrap().items.is_empty()
    }

    pub fn clear(&self) {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .items
            .clear();
        self.changed.notify_one();
    }

    pub fn put(self: &Arc<Self>, slot: Slot, value: Payload, lifetime: Duration) -> Result<Handle> {
        let id = crypto::random()?;
        let mut state = self.state.lock().map_err(|_| Error::Unavailable)?;
        if !state.running {
            let owner = self.clone();
            std::thread::Builder::new()
                .name("vault expiry".into())
                .spawn(move || owner.expire())
                .map_err(|_| Error::Unavailable)?;
            state.running = true;
        }
        state.items.insert(
            slot,
            Item {
                id,
                value,
                deadline: Instant::now() + lifetime,
            },
        );
        self.changed.notify_one();
        Ok(Handle {
            owner: self.clone(),
            slot,
            id,
        })
    }

    // At most one sleeper per nonempty vault. No thread per page event.
    fn expire(&self) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            let now = Instant::now();
            state.items.retain(|_, item| item.deadline > now);
            let Some(next) = state.items.values().map(|item| item.deadline).min() else {
                state.running = false;
                return;
            };
            state = self
                .changed
                .wait_timeout(state, next.saturating_duration_since(now))
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }

    /// Evidence can arrive while a worker owns the only handle.
    pub fn observe(&self, tab: u64, apply: impl FnOnce(&mut Item) -> bool) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let slot = Slot::Tab(tab);
        if let Some(item) = state.items.get_mut(&slot) {
            if item.deadline <= Instant::now() || !apply(item) {
                state.items.remove(&slot);
            }
            self.changed.notify_one();
        }
    }
}

impl Handle {
    pub fn with<T>(&self, f: impl FnOnce(&mut Item) -> Result<T>) -> Result<T> {
        let mut state = self.owner.state.lock().map_err(|_| Error::Unavailable)?;
        let item = state
            .items
            .get_mut(&self.slot)
            .filter(|i| i.id == self.id)
            .ok_or(Error::Stale)?;
        if item.deadline <= Instant::now() {
            state.items.remove(&self.slot);
            return Err(Error::Stale);
        }
        let result = f(item);
        self.owner.changed.notify_one();
        result
    }
    pub fn take(&self) -> Result<Payload> {
        let mut state = self.owner.state.lock().map_err(|_| Error::Unavailable)?;
        if !state.items.get(&self.slot).is_some_and(|i| i.id == self.id) {
            return Err(Error::Stale);
        }
        let item = state.items.remove(&self.slot).ok_or(Error::Stale)?;
        self.owner.changed.notify_one();
        if item.deadline <= Instant::now() {
            return Err(Error::Stale);
        }
        Ok(item.value)
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = self.take();
    }
}
