//! What became of a password that a page submitted. Only facts from the engine
//! count: the status of the answer, the address that is shown, whether a session
//! cookie that no script can touch has changed. What the page shows can hold a
//! save back, and can only confirm a change that the engine has seen arrive.
use floe::vault::{Attempt, Evidence, FormKind, Scope, Vault};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

const EVERY: Duration = Duration::from_millis(400);
/// A page that answers without leaving gets this long to take its form away.
const PATIENCE: Duration = Duration::from_secs(5);

#[derive(serde::Deserialize, Clone, Copy)]
pub struct Shown {
    pub form: bool,
    pub said: bool,
}

pub struct Watch {
    pub transaction: u64,
    pub slot: u64,
    pub scope: Scope,
    pub space: u64,
    pub site: String,
    pub user: Zeroizing<String>,
    pub attempt: Attempt,
    kind: FormKind,
    before: Option<u64>,
    now: Option<u64>,
    shown: Option<Shown>,
    /// The status, whether a new document brought it, and since when.
    answer: Option<(u16, bool, Instant)>,
    next: Instant,
}

impl Watch {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        transaction: u64,
        slot: u64,
        scope: Scope,
        space: u64,
        site: String,
        user: Zeroizing<String>,
        attempt: Attempt,
    ) -> Option<Self> {
        Some(Self {
            transaction,
            slot,
            scope,
            space,
            site,
            user,
            kind: attempt.kind()?,
            attempt,
            before: None,
            now: None,
            shown: None,
            answer: None,
            next: Instant::now(),
        })
    }

    /// The digest of the session as it was, and then as it is.
    pub fn session(&mut self, digest: u64) {
        if self.before.is_none() {
            // One that is only known after the answer says nothing.
            if self.answer.is_none() {
                self.before = Some(digest);
            }
        } else {
            self.now = Some(digest);
        }
    }

    /// A 2xx for something else on the page must not hide an earlier refusal, so
    /// each one is judged as it comes.
    pub fn answered(&mut self, status: u16, document: bool, vault: &Vault, url: &str) {
        let refused = if document {
            status >= 400
        } else {
            matches!(status, 400 | 401 | 403 | 422 | 429)
        };
        if document || refused || (200..300).contains(&status) {
            self.answer = Some((status, document, Instant::now()));
            self.shown = None;
            self.now = None;
            self.next = Instant::now() + EVERY;
        }
        if refused {
            self.tell(vault, url, true);
        }
    }

    /// When to look at the page and its session again.
    pub fn due(&mut self, now: Instant) -> bool {
        let due = self.answer.is_some() && now >= self.next;
        if due {
            self.next = now + EVERY;
        }
        due
    }

    pub fn wake(&self) -> Instant {
        self.next.max(Instant::now() + Duration::from_millis(50))
    }

    pub fn looked(&mut self, shown: Shown) {
        self.shown = Some(shown);
    }

    /// Say what is known, once all of it is from after the answer.
    pub fn weigh(&mut self, vault: &Vault, url: &str) {
        let (Some(shown), Some((_, document, since))) = (self.shown, self.answer) else {
            return;
        };
        if self.now.is_none() && self.kind != FormKind::Change {
            return;
        }
        // It asks again, so the password was wrong or something is missing.
        let again = shown.form && (document || since.elapsed() >= PATIENCE);
        self.tell(vault, url, again);
    }

    fn tell(&self, vault: &Vault, url: &str, rejected: bool) {
        let shown = self.shown.unwrap_or(Shown {
            form: true,
            said: false,
        });
        vault.observe(Evidence {
            transaction: self.transaction,
            scope: self.scope,
            tab: self.slot,
            final_url: url,
            status: self.answer.map_or(0, |a| a.0),
            form_visible: shown.form,
            rejected,
            session_changed: self.before.is_some() && self.now.is_some() && self.before != self.now,
            confirmed: self.kind == FormKind::Change && shown.said,
        });
    }
}
