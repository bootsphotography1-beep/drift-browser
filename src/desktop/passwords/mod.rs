//! Untrusted documents can offer a login. Only the sealed chrome can pick
//! an action, and only a matching native completion can authorize it.
mod native;
pub(super) mod wire;
pub(super) use wire::Host;
#[cfg(test)]
mod tests;

use super::{
    address,
    import::{self, Store},
    Event, Result, Shell, TabId, Url, SETTINGS,
};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
use uuid::Uuid;
use zeroize::Zeroizing;

pub(super) use native::copy;

type Secret = Zeroizing<String>;
const SAVE_LIFETIME: Duration = Duration::from_secs(300);
const LIFETIME: Duration = Duration::from_secs(60);
const NAME_LIFETIME: Duration = Duration::from_secs(300);

pub(super) fn origin(raw: &str) -> Option<String> {
    let url = Url::parse(raw).ok()?;
    (address::permitted(&url)
        && (url.scheme() == "https" || matches!(url.host_str(), Some("localhost" | "127.0.0.1"))))
    .then(|| url.origin().ascii_serialization())
}

/// The scheme and registrable domain of a page, by the Public Suffix List. A
/// name typed on login.example.co.uk belongs to example.co.uk, never to co.uk.
/// A host without one, such as localhost or an IP address, stands for itself.
pub(super) fn registrable(raw: &str) -> Option<String> {
    origin(raw)?;
    let url = Url::parse(raw).ok()?;
    let host = match url.host()? {
        url::Host::Domain(name) => psl::domain_str(name).unwrap_or(name).to_owned(),
        address => address.to_string(),
    };
    Some(format!("{}://{host}", url.scheme()))
}

fn valid_user(user: &str) -> bool {
    !user.is_empty()
        && user.len() <= import::MAX_USERNAME_BYTES
        && !user.chars().any(|c| {
            c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
}

pub(super) struct Form {
    pub recipient: Option<wire::Recipient>,
    pub site: String,
    pub key: String,
    pub kind: Kind,
    pub user: String,
    /// An address that the page only shows. It can stand in for a name.
    hint: String,
    pub secret: Secret,
    pub place: About,
}

/// Where a form is and where it goes, for the vault (locker/mod.rs). The page says
/// so, and can only talk itself out of something with it.
#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct About {
    pub form: u64,
    pub actions: Vec<String>,
    pub at: [f64; 4],
    pub sort: String,
    #[serde(deserialize_with = "secret")]
    pub old: Secret,
}

impl std::fmt::Debug for Form {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Form(redacted)")
    }
}

#[derive(Deserialize, PartialEq, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub(super) enum Kind {
    Focus,
    /// The first step of a sign-in, which asks for a name and nothing else.
    Account,
    /// A name that somebody typed into one.
    Name,
    Save,
    /// A field that asks for a card.
    Card,
    /// What is typed under an open list, only ever into the field for a name.
    Type,
    /// The arrow that leads into the list.
    Down,
    Dismiss,
    Cancel,
}

#[derive(Deserialize)]
struct Message(
    String,
    String,
    Kind,
    String,
    #[serde(deserialize_with = "secret")] Secret,
    #[serde(default)] String,
    #[serde(default)] About,
);

#[cfg(test)]
fn form(source: &str, body: &str, channel: &str) -> Option<Form> {
    parse_form(source, body.strip_prefix(channel)?.strip_prefix(':')?)
}

fn parse_form(source: &str, data: &str) -> Option<Form> {
    if data.len() > 36 * 1024 {
        return None;
    }
    let Message(site, key, kind, user, secret, mut hint, place) =
        serde_json::from_str(data).ok()?;
    if site != origin(source)?
        || Uuid::parse_str(key.strip_prefix("_floe_")?).is_err()
        || (!user.is_empty() && (!valid_user(&user) || user == *secret))
        || secret.len() > import::MAX_PASSWORD_BYTES
        || secret.contains('\0')
        || place.old.len() > import::MAX_PASSWORD_BYTES
        || place.actions.len() > 65
        || (kind == Kind::Save) == secret.is_empty()
    {
        return None;
    }
    // A bad guess is no reason to lose the password.
    if !valid_user(&hint) || !hint.contains('@') || hint == *secret {
        hint.clear();
    }
    Some(Form {
        recipient: None,
        site,
        key,
        kind,
        user,
        hint,
        secret,
        place,
    })
}

struct Typed {
    site: String,
    user: Secret,
    since: Instant,
}

/// Names typed into the first step of a sign-in, one per tab. They stay in the
/// memory of this process, are never written down or sent to a page, and are gone
/// with the tab, its page, the site they were typed on, or after a few minutes.
#[derive(Default)]
struct Names(HashMap<TabId, Typed>);

impl Names {
    fn note(&mut self, tab: TabId, page: &str, user: &str) {
        self.0.remove(&tab);
        let Some(site) = registrable(page).filter(|_| valid_user(user)) else {
            return;
        };
        self.0.insert(
            tab,
            Typed {
                site,
                user: Secret::new(user.into()),
                since: Instant::now(),
            },
        );
    }

    fn get(&self, tab: TabId, page: &str) -> Option<&str> {
        let typed = self.0.get(&tab)?;
        (typed.since.elapsed() < NAME_LIFETIME && registrable(page).as_ref() == Some(&typed.site))
            .then_some(typed.user.as_str())
    }

    /// `shown` is the address in a tab, or nothing for a tab without a page.
    fn expire(&mut self, shown: impl Fn(TabId) -> Option<String>) {
        self.0.retain(|&tab, typed| {
            typed.since.elapsed() < NAME_LIFETIME
                && shown(tab).and_then(|url| registrable(&url)).as_ref() == Some(&typed.site)
        });
    }

    /// Whose login a form is about: what its own fields say, then what was typed
    /// before it in the same tab, then what the page shows.
    fn whose(&self, tab: TabId, form: &Form) -> String {
        if !form.user.is_empty() {
            return form.user.clone();
        }
        self.get(tab, &form.site)
            .filter(|user| *user != form.secret.as_str())
            .unwrap_or(&form.hint)
            .to_owned()
    }
}

fn secret<'de, D: serde::Deserializer<'de>>(input: D) -> std::result::Result<Secret, D::Error> {
    String::deserialize(input).map(Secret::new)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Action {
    Save(String, String),
    Never(String),
}

struct Offer {
    tab: TabId,
    space: u64,
    token: String,
    since: Instant,
    form: Form,
}

impl Offer {
    // Only a previously accepted submission can cross a redirect. Its site
    // stays immutable. A fill offer always belongs to one document.
    fn remains(&self, tab: TabId, space: u64, url: Option<&str>, navigating: bool) -> bool {
        self.tab == tab
            && self.space == space
            && !self.expired()
            && url.and_then(origin).is_some_and(|site| {
                self.form.kind == Kind::Save || (!navigating && site == self.form.site)
            })
    }

    fn expired(&self) -> bool {
        let limit = if self.form.kind == Kind::Save {
            SAVE_LIFETIME
        } else {
            LIFETIME
        };
        self.since.elapsed() >= limit
    }
}

struct Request {
    tab: TabId,
    space: u64,
    id: Uuid,
    since: Instant,
    container: u64,
    profile: [u8; 16],
}

pub(super) struct Verified(());

#[cfg(test)]
pub(super) fn test_verification() -> Verified {
    Verified(())
}

impl Request {
    fn authorize(&self, id: Uuid, success: bool, tab: TabId, space: u64) -> Option<Verified> {
        (success
            && self.id == id
            && self.tab == tab
            && self.space == space
            && self.since.elapsed() < LIFETIME)
            .then_some(Verified(()))
    }
}

#[derive(Default)]
pub(super) struct Vault {
    names: Names,
    offer: Option<Offer>,
    pending: Option<(Request, native::Prompt)>,
}

impl Vault {
    /// The system is asking for one thing already.
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
    pub fn whose(&self, tab: TabId, form: &Form) -> String {
        self.names.whose(tab, form)
    }
    pub fn clear_offer(&mut self) {
        self.offer = None;
    }
    /// The page of this tab is gone.
    pub fn forget(&mut self, tab: TabId) {
        self.names.0.remove(&tab);
    }
    pub fn prompt(&self) -> Option<serde_json::Value> {
        let o = self.offer.as_ref()?;
        Some(json!({"site":o.form.site, "user":o.form.user, "save":true, "token":o.token}))
    }
    pub fn has_offer(&self) -> bool {
        self.offer.is_some()
    }
    pub fn height(&self) -> Option<u32> {
        self.offer.as_ref().map(|_| 252)
    }
}

pub(super) fn migrate(
    gesture: floe::vault::Gesture,
    store: Store,
    path: &std::path::Path,
) -> floe::vault::Result<(usize, usize)> {
    // The core invokes read only after both factors, and retire only after
    // durable backup, publication, re-open and comparison of every login.
    let proof = Verified(());
    gesture.migrate(
        path,
        || {
            store
                .migration_batch(&proof)
                .map_err(|_| floe::vault::Error::Storage)
        },
        |batch| {
            store
                .retire_migrated(&proof, batch)
                .map_err(|_| floe::vault::Error::Storage)
        },
    )
}

impl Shell {
    pub(super) fn vault_url(&self, tab: TabId) -> Option<String> {
        if self.setup || self.model.current().active != tab {
            return None;
        }
        if self.model.tab(tab)?.url == SETTINGS {
            return Some(SETTINGS.into());
        }
        let p = self.pages.get(&tab)?;
        if !p.committed || p.blank || !self.on_screen(tab) {
            return None;
        }
        let url = super::platform::shown(&p.view)?;
        #[cfg(target_os = "macos")]
        if url.starts_with("https:") {
            use wry::WebViewExtMacOS;
            let view = p.view.webview();
            // Check the committed document, including mixed content. WebKit
            // handles certificate challenges with system trust, no exceptions.
            if !unsafe { view.hasOnlySecureContent() && view.serverTrust().is_some() } {
                return None;
            }
        }
        Some(url)
    }

    pub(super) fn expire_passwords(&mut self, navigation: Option<TabId>) {
        let (model, pages) = (&self.model, &self.pages);
        self.vault.names.expire(|tab| {
            model.tab(tab)?;
            super::platform::shown(&pages.get(&tab)?.view)
        });
        let ws = self.model.current();
        let (active, current) = (ws.active, ws.id);
        let gone = |tab, space, since: Instant| {
            tab != active || space != current || since.elapsed() >= LIFETIME
        };
        if self.vault.offer.as_ref().is_some_and(|o| {
            !o.remains(
                active,
                current,
                self.vault_url(o.tab).as_deref(),
                navigation == Some(o.tab),
            )
        }) {
            let _ = self.hide_palette();
        }
        if self
            .vault
            .pending
            .as_ref()
            .is_some_and(|(r, _)| gone(r.tab, r.space, r.since))
        {
            self.vault.pending = None;
        }
        self.expire_password_import();
    }

    pub(super) fn offer_password(&mut self, tab: TabId, mut form: Form) -> Result<()> {
        if form.kind == Kind::Name {
            // The address may have moved on within the site by now. Any other
            // one means that the page that sent this is gone.
            let shown = (self.pages.get(&tab)).and_then(|p| super::platform::shown(&p.view));
            if self.model.tab(tab).is_some()
                && shown.and_then(|u| registrable(&u)) == registrable(&form.site)
            {
                self.vault.names.note(tab, &form.site, &form.user);
            }
            return Ok(());
        }
        if self.offer_locker(tab, &form)? {
            return Ok(());
        }
        if form.kind != Kind::Save
            || self.vault.busy()
            || self.palette.as_ref().is_some_and(|p| p.shown)
        {
            return Ok(());
        }
        let ws = self.model.current();
        if Store::for_profile(ws.profile)?.blocked(&form.site)? {
            return Ok(());
        }
        form.user = self.vault.names.whose(tab, &form);
        self.vault.offer = Some(Offer {
            tab,
            space: ws.id,
            token: Uuid::new_v4().to_string(),
            since: Instant::now(),
            form,
        });
        self.open_palette()
    }

    pub(super) fn password_action(&mut self, action: Action) -> Result<()> {
        self.expire_passwords(None);
        let ws = self.model.current();
        let tab = ws.active;
        let Some(url) = self.vault_url(tab) else {
            return Ok(());
        };
        if self.vault.busy() || url == SETTINGS {
            return Ok(());
        }
        let Some(o) = self.vault.offer.take() else {
            return Ok(());
        };
        self.hide_palette()?;
        let site = o.form.site;
        match action {
            Action::Never(token) if token == o.token && o.form.kind == Kind::Save => {
                self.vault.forget(tab);
                Store::for_profile(self.model.current().profile)?.never_save(&site)
            }
            Action::Save(token, user)
                if token == o.token
                    && o.form.kind == Kind::Save
                    && valid_user(&user)
                    && user != *o.form.secret =>
            {
                self.vault.forget(tab);
                self.save_first(site, user, o.form.secret)
            }
            _ => Ok(()),
        }
    }

    pub(super) fn verify_container_deletion(&mut self, id: u64, profile: [u8; 16]) -> Result<()> {
        if self.vault.pending.is_some() {
            return Err("Verification in progress".into());
        }
        let container = id;
        let reason = "Delete this container and its saved passwords";
        let ws = self.model.current();
        let id = Uuid::new_v4();
        let window = self.window.id();
        let tx = self.proxy.sender.clone();
        let request = Request {
            tab: ws.active,
            space: ws.id,
            since: Instant::now(),
            id,
            container,
            profile,
        };
        match native::verify(&self.window, reason, move |ok| {
            let _ = tx.send_event((window, Event::Verified(id, ok)));
        }) {
            Ok(prompt) => self.vault.pending = Some((request, prompt)),
            Err(_) => self.password_failed(&request)?,
        }
        Ok(())
    }

    fn password_failed(&self, _: &Request) -> Result<()> {
        Ok(self.chrome.evaluate_script(
            "window.notice('Could not verify. Check device sign-in and try again.')",
        )?)
    }

    pub(super) fn verified_password(&mut self, id: Uuid, ok: bool) -> Result<()> {
        if self.vault.pending.as_ref().is_none_or(|(r, _)| r.id != id) {
            return Ok(());
        }
        let (r, _) = self.vault.pending.take().unwrap();
        let ws = self.model.current();
        let Some(proof) = r.authorize(id, ok, ws.active, ws.id) else {
            return self.password_failed(&r);
        };
        self.delete_container(r.container, r.profile, Some(&proof))
    }
}
