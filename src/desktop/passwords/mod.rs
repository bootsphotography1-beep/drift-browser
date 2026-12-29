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
use std::time::{Duration, Instant};
use uuid::Uuid;
use zeroize::Zeroizing;

type Secret = Zeroizing<String>;
type Account = (String, String);
const SAVE_LIFETIME: Duration = Duration::from_secs(300);
const LIFETIME: Duration = Duration::from_secs(60);

fn origin(raw: &str) -> Option<String> {
    let url = Url::parse(raw).ok()?;
    (address::permitted(&url)
        && (url.scheme() == "https" || matches!(url.host_str(), Some("localhost" | "127.0.0.1"))))
    .then(|| url.origin().ascii_serialization())
}

fn valid_user(user: &str) -> bool {
    !user.is_empty()
        && user.len() <= import::MAX_USERNAME_BYTES
        && !user.chars().any(|c| {
            c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
}

pub(super) struct Form {
    site: String,
    key: String,
    kind: Kind,
    user: String,
    secret: Secret,
}

impl std::fmt::Debug for Form {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Form(redacted)")
    }
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
enum Kind {
    Focus,
    Save,
    Dismiss,
    Cancel,
}

pub(super) fn form(source: &str, body: &str, channel: &str) -> Option<Form> {
    if body.len() > 36 * 1024 {
        return None;
    }
    let data = body.strip_prefix(channel)?.strip_prefix(':')?;
    let (site, key, kind, user, password): (String, String, Kind, String, String) =
        serde_json::from_str(data).ok()?;
    let secret = Secret::new(password);
    if site != origin(source)?
        || Uuid::parse_str(key.strip_prefix("_floe_")?).is_err()
        || (!user.is_empty() && (!valid_user(&user) || user == *secret))
        || secret.len() > import::MAX_PASSWORD_BYTES
        || secret.contains('\0')
        || (kind == Kind::Save) == secret.is_empty()
    {
        return None;
    }
    Some(Form {
        site,
        key,
        kind,
        user,
        secret,
    })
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
    offer: Option<Offer>,
    list: Option<List>,
    pending: Option<(Request, native::Prompt)>,
}

impl Vault {
    pub fn clear_offer(&mut self) {
        self.offer = None;
    }
    pub fn prompt(&self) -> Option<serde_json::Value> {
        let o = self.offer.as_ref()?;
        Some(
            json!({"site":o.form.site, "user":o.form.user, "users":o.users,
            "save":o.form.kind==Kind::Save, "token":o.token}),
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

impl Shell {
    fn vault_url(&self, tab: TabId) -> Option<String> {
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

    pub(super) fn offer_password(&mut self, tab: TabId, form: Form) -> Result<()> {
        if self.vault.pending.is_some()
            || self.vault_url(tab).and_then(|u| origin(&u)).as_ref() != Some(&form.site)
        {
            return Ok(());
        }
        if let Some(o) = &self.vault.offer {
            if o.form.kind == Kind::Save && matches!(form.kind, Kind::Focus | Kind::Dismiss) {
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
        let users: Vec<_> = store
            .accounts(Some(&form.site))?
            .into_iter()
            .map(|a| a.1)
            .filter(|u| valid_user(u))
            .collect();
        if form.kind == Kind::Focus && users.is_empty() {
            return Ok(());
        }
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
                Store::for_profile(self.model.current().profile)?.never_save(&site)
            }
            Action::Save(token, user)
                if token == o.token
                    && o.form.kind == Kind::Save
                    && valid_user(&user)
                    && user != *o.form.secret
                    && (o.form.user.is_empty() || o.form.user == user) =>
            {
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
                // ExecuteScript is asynchronous. Guard inside the destination
                // too, before resolving the per-document callback.
                let script = Secret::new(format!(
                    "if(window===top && location.origin==={} ) window[{}]?.(...{});",
                    json!(site),
                    json!(key),
                    *args
                ));
                page.view.evaluate_script(&script)?;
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
