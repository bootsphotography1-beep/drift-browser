//! Untrusted documents can offer a login. Only the sealed chrome can pick
//! an action, and only a matching native completion can authorize it.
mod native;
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
type Account = (String, String);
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

pub(super) fn form(source: &str, body: &str, channel: &str) -> Option<Form> {
    if body.len() > 36 * 1024 {
        return None;
    }
    let data = body.strip_prefix(channel)?.strip_prefix(':')?;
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

/// Only the login for `user`, if there is one. Any of them otherwise.
fn matching(users: Vec<String>, user: &str) -> Vec<String> {
    match users.iter().find(|u| u.eq_ignore_ascii_case(user)) {
        Some(one) => vec![one.clone()],
        None => users,
    }
}

fn secret<'de, D: serde::Deserializer<'de>>(input: D) -> std::result::Result<Secret, D::Error> {
    String::deserialize(input).map(Secret::new)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Action {
    Unlock,
    Lock,
    Reveal(String, usize),
    Copy(String, usize),
    Edit(
        String,
        usize,
        String,
        #[serde(deserialize_with = "secret")] Secret,
    ),
    Delete(String, usize),
    Save(String, String),
    Never(String),
    Fill(String, usize),
}

struct Offer {
    tab: TabId,
    space: u64,
    token: String,
    since: Instant,
    form: Form,
    users: Vec<String>,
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

struct List {
    tab: TabId,
    space: u64,
    token: String,
    since: Instant,
    rows: Vec<Account>,
}

enum Operation {
    Unlock,
    Import,
    Reveal(String, usize),
    Copy,
    Edit(String, Secret),
    Delete,
    DeleteContainer(u64, [u8; 16]),
    Fill(String),
}

struct Request {
    tab: TabId,
    space: u64,
    id: Uuid,
    since: Instant,
    op: Operation,
    account: Account,
}

pub(super) struct Verified(());

#[cfg(test)]
pub(super) fn test_verification() -> Verified {
    Verified(())
}

impl Request {
    fn matches_destination(&self, url: &str) -> bool {
        match self.op {
            Operation::DeleteContainer(..) => true, // chrome action, independent of the page
            Operation::Fill(_) => origin(url).as_ref() == Some(&self.account.0),
            _ => url == SETTINGS,
        }
    }
    fn authorize(
        &self,
        id: Uuid,
        success: bool,
        tab: TabId,
        space: u64,
        url: &str,
    ) -> Option<Verified> {
        (self.matches_destination(url)
            && success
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
    list: Option<List>,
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
        Some(
            json!({"site":o.form.site, "user":o.form.user, "users":o.users,
            "save":o.form.kind==Kind::Save, "name":o.form.kind==Kind::Account, "token":o.token}),
        )
    }
    pub fn has_offer(&self) -> bool {
        self.offer.is_some()
    }
    pub fn height(&self) -> Option<u32> {
        let o = self.offer.as_ref()?;
        Some(if o.form.kind == Kind::Save {
            252
        } else {
            128 + o.users.len().min(4) as u32 * 38
        })
    }
}

/// ExecuteScript is asynchronous. Guard inside the destination too, before
/// resolving the per-document callback.
fn fill_script(site: &str, key: &str, args: &str) -> Secret {
    Secret::new(format!(
        "if(window===top && location.origin==={} ) window[{}]?.(...{args});",
        json!(site),
        json!(key),
    ))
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
        if self.vault.list.as_ref().is_some_and(|l| {
            gone(l.tab, l.space, l.since) || self.vault_url(l.tab).as_deref() != Some(SETTINGS)
        }) {
            self.vault.list = None;
            let _ = self.chrome.evaluate_script("window.lockPasswords()");
        }
        if self.vault.pending.as_ref().is_some_and(|(r, _)| {
            gone(r.tab, r.space, r.since)
                || !r.matches_destination(&self.vault_url(r.tab).unwrap_or_default())
                || navigation == Some(r.tab) && matches!(r.op, Operation::Fill(_))
        }) {
            if let Some((r, _)) = self.vault.pending.take() {
                if matches!(r.op, Operation::Import) {
                    let _ = self.chrome.evaluate_script("window.importFinished(null)");
                }
            }
        }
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
        if matches!(form.kind, Kind::Type | Kind::Down) {
            form.kind = Kind::Dismiss;
        }
        if self.vault.pending.is_some()
            || self.vault_url(tab).and_then(|u| origin(&u)).as_ref() != Some(&form.site)
        {
            return Ok(());
        }
        if let Some(o) = &self.vault.offer {
            if o.form.kind == Kind::Save
                && matches!(form.kind, Kind::Focus | Kind::Account | Kind::Dismiss)
            {
                return Ok(());
            }
            self.hide_palette()?;
        }
        if matches!(form.kind, Kind::Dismiss | Kind::Cancel)
            || self.palette.as_ref().is_some_and(|p| p.shown)
        {
            return Ok(());
        }
        let ws = self.model.current();
        let store = Store::for_profile(ws.profile)?;
        if form.kind == Kind::Save && store.blocked(&form.site)? {
            return Ok(());
        }
        let mut users: Vec<_> = store
            .accounts(Some(&form.site))?
            .into_iter()
            .map(|a| a.1)
            .filter(|u| valid_user(u))
            .collect();
        if form.kind != Kind::Save && users.is_empty() {
            return Ok(());
        }
        form.user = match form.kind {
            Kind::Save => self.vault.names.whose(tab, &form),
            Kind::Focus => {
                users = matching(users, &self.vault.names.whose(tab, &form));
                String::new()
            }
            _ => String::new(),
        };
        self.vault.offer = Some(Offer {
            tab,
            space: ws.id,
            token: Uuid::new_v4().to_string(),
            since: Instant::now(),
            form,
            users,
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
        if matches!(action, Action::Lock) {
            self.vault.list = None;
            if url == SETTINGS {
                self.vault.pending = None;
            }
            return Ok(());
        }
        if self.vault.pending.is_some() {
            return Ok(());
        }
        if url == SETTINGS {
            let (op, account) = match &action {
                Action::Unlock => (Operation::Unlock, Account::default()),
                Action::Reveal(token, i)
                | Action::Copy(token, i)
                | Action::Delete(token, i)
                | Action::Edit(token, i, ..) => {
                    let Some(row) = self
                        .vault
                        .list
                        .as_ref()
                        .filter(|l| l.token == *token)
                        .and_then(|l| l.rows.get(*i))
                    else {
                        return Ok(());
                    };
                    let op = match action {
                        Action::Reveal(..) => Operation::Reveal(token.clone(), *i),
                        Action::Copy(..) => Operation::Copy,
                        Action::Edit(_, _, name, password) => {
                            if !valid_user(&name)
                                || name == *password
                                || password.contains('\0')
                                || password.len() > import::MAX_PASSWORD_BYTES
                                || (name == row.1 && password.is_empty())
                            {
                                return Ok(());
                            }
                            Operation::Edit(name, password)
                        }
                        _ => Operation::Delete,
                    };
                    (op, row.clone())
                }
                _ => return Ok(()),
            };
            return self.verify_password(op, account);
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
                // This write can only consume the submitted secret. It grants
                // no Verified capability to read an existing credential.
                let store = Store::for_profile(self.model.current().profile)?;
                if !store.blocked(&site)? {
                    let notice = if store.save_login(&site, &user, &o.form.secret).is_ok() {
                        "window.notice('Password saved')"
                    } else {
                        "window.notice('Could not confirm the save. Unlock Passwords in Settings to check and recover pending changes.')"
                    };
                    self.chrome.evaluate_script(notice)?;
                }
                Ok(())
            }
            Action::Fill(token, i) if token == o.token && o.form.kind == Kind::Focus => {
                let Some(user) = o.users.get(i) else {
                    return Ok(());
                };
                self.verify_password(Operation::Fill(o.form.key), (site, user.clone()))
            }
            Action::Fill(token, i) if token == o.token && o.form.kind == Kind::Account => {
                let (Some(user), Some(page)) = (o.users.get(i), self.pages.get(&tab)) else {
                    return Ok(());
                };
                // Chosen in floe's own view. No secret is read, so there is
                // nothing to verify. The next step offers the login for it.
                let args = serde_json::to_string(&(user,))?;
                page.view
                    .evaluate_script(&fill_script(&site, &o.form.key, &args))?;
                page.view.focus()?;
                self.vault.names.note(tab, &site, user);
                Ok(())
            }
            _ => Ok(()),
        }
    }

    pub(super) fn verify_import(&mut self, id: u64) -> Result<()> {
        let ws = self.model.current();
        if id != ws.id
            || self.vault_url(ws.active).as_deref() != Some(SETTINGS)
            || self.vault.pending.is_some()
        {
            return Ok(self.chrome.evaluate_script("window.importFinished(null)")?);
        }
        self.verify_password(Operation::Import, Account::default())
    }

    pub(super) fn verify_container_deletion(&mut self, id: u64, profile: [u8; 16]) -> Result<()> {
        if self.vault.pending.is_some() {
            return Err("Verification in progress".into());
        }
        self.verify_password(Operation::DeleteContainer(id, profile), Account::default())
    }

    fn verify_password(&mut self, op: Operation, account: Account) -> Result<()> {
        let reason = match op {
            Operation::Unlock => "View saved logins".into(),
            Operation::Import => "Import passwords".into(),
            Operation::Fill(_) => format!("Fill a password on {}", account.0),
            Operation::Copy => format!("Copy a password for {}", account.0),
            Operation::Edit(..) => format!("Edit a saved login for {}", account.0),
            Operation::DeleteContainer(..) => {
                "Delete this container and its saved passwords".into()
            }
            Operation::Delete => format!("Delete a password for {}", account.0),
            Operation::Reveal(..) => format!("Show a password for {}", account.0),
        };
        let ws = self.model.current();
        let id = Uuid::new_v4();
        let window = self.window.id();
        let tx = self.proxy.sender.clone();
        let request = Request {
            tab: ws.active,
            space: ws.id,
            since: Instant::now(),
            id,
            op,
            account,
        };
        match native::verify(&self.window, &reason, move |ok| {
            let _ = tx.send_event((window, Event::Verified(id, ok)));
        }) {
            Ok(prompt) => self.vault.pending = Some((request, prompt)),
            Err(_) => self.password_failed(&request)?,
        }
        Ok(())
    }

    fn password_failed(&self, r: &Request) -> Result<()> {
        if matches!(r.op, Operation::Import) {
            self.chrome.evaluate_script("window.importFinished(null)")?;
        }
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
        let url = self.vault_url(r.tab).unwrap_or_default();
        let Some(proof) = r.authorize(id, ok, ws.active, ws.id, &url) else {
            return self.password_failed(&r);
        };
        let store = Store::for_profile(ws.profile)?;
        let (site, user) = &r.account;
        match r.op {
            Operation::Import => {
                self.start_import(ws.id, import::Source::Passwords, Some(proof))?
            }
            Operation::Unlock => {
                store.recover_logins(&proof)?;
                self.show_logins(&store)?;
            }
            Operation::DeleteContainer(id, profile) => {
                self.delete_container(id, profile, Some(&proof))?;
            }
            Operation::Delete => {
                store.delete_login(&proof, site, user)?;
                self.show_logins(&store)?;
            }
            Operation::Edit(name, password) => {
                if store
                    .edit_login(&proof, site, user, &name, &password)
                    .is_err()
                {
                    self.chrome.evaluate_script(
                        "window.notice('Could not confirm the edit. Unlock Passwords again and check the username.')",
                    )?;
                } else {
                    self.show_logins(&store)?;
                }
            }
            Operation::Copy => {
                native::copy(&store.read_login(&proof, site, user)?)?;
                self.chrome
                    .evaluate_script("window.notice('Password copied')")?;
            }
            Operation::Reveal(token, index) => {
                let secret = store.read_login(&proof, site, user)?;
                let args = Secret::new(serde_json::to_string(&(token, index, &*secret))?);
                self.chrome
                    .evaluate_script(&Secret::new(format!("window.revealLogin(...{})", *args)))?;
            }
            Operation::Fill(key) => {
                let Some(page) = self.pages.get(&r.tab).filter(|p| !p.loading) else {
                    return Ok(());
                };
                let secret = store.read_login(&proof, site, user)?;
                let args = Secret::new(serde_json::to_string(&(user, &*secret))?);
                page.view.evaluate_script(&fill_script(site, &key, &args))?;
                page.view.focus()?;
            }
        }
        Ok(())
    }

    fn show_logins(&mut self, store: &Store) -> Result<()> {
        let ws = self.model.current();
        let rows = store.accounts(None)?;
        let token = Uuid::new_v4().to_string();
        let args = serde_json::to_string(&(ws.id, ws.active, &token, &rows))?;
        self.vault.list = Some(List {
            tab: ws.active,
            space: ws.id,
            token,
            since: Instant::now(),
            rows,
        });
        Ok(self
            .chrome
            .evaluate_script(&format!("window.savedLogins(...{args})"))?)
    }
}
