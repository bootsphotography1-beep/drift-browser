//! Untrusted input can only produce an Attempt. Neither submission nor
//! evidence performs I/O, shows native UI or grants access to the vault.
use super::{
    data::{valid_name, valid_password},
    pending::{Handle, Payload, Slot},
    Entry, Error, Event, Gesture, Origin, Result, Scope, Selection, Target, Vault,
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

const SETTLE: Duration = Duration::from_millis(1200);
const RESPONSE: Duration = Duration::from_secs(180);
const DECISION: Duration = Duration::from_secs(90);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FormKind {
    Login,
    SignUp,
    Change,
}

/// Normalize password inputs in form order. Put the only password of
/// an ordinary login in current. Never pass OTP or cc-* inputs here.
pub struct Fields<'a> {
    pub username: &'a str,
    pub current: Option<&'a str>,
    pub new: Option<&'a str>,
    pub confirm: Option<&'a str>,
    pub edited: bool,
}

pub(super) struct Submission {
    target: Target,
    kind: FormKind,
    username: Zeroizing<String>,
    password: Zeroizing<String>,
    previous: Option<Zeroizing<String>>,
    transaction: u64,
    success: Option<Instant>,
    reviewed: bool,
}

impl Submission {
    fn ready(&self) -> bool {
        self.success.is_some_and(|t| t.elapsed() >= SETTLE)
    }
}

fn same(a: &str, b: &str) -> bool {
    bool::from(a.as_bytes().ct_eq(b.as_bytes()))
}

impl Vault {
    /// Keep only the latest attempt for a tab. The host assigns a unique
    /// transaction to the submission and its associated response chain.
    pub fn submitted(
        &self,
        target: Target,
        transaction: u64,
        fields: Fields<'_>,
    ) -> Result<Attempt> {
        if target.scope != self.scope {
            return Err(Error::UnsafeSite);
        }
        let (kind, password, old) = match (fields.current, fields.new, fields.confirm) {
            (Some(p), None, None) => (FormKind::Login, p, None),
            (None, Some(p), _) => (FormKind::SignUp, p, None),
            (Some(old), Some(p), _) if valid_password(old) && !same(old, p) => {
                (FormKind::Change, p, Some(old))
            }
            _ => return Err(Error::Invalid),
        };
        if !fields.edited
            || !valid_password(password)
            || fields.confirm.is_some_and(|v| !same(v, password))
            || !(valid_name(fields.username)
                || kind == FormKind::Change && fields.username.is_empty())
            || same(fields.username, password)
            || old.is_some_and(|v| same(v, fields.username))
        {
            return Err(Error::Invalid);
        }
        let slot = Slot::Tab(target.tab);
        let submission = Submission {
            target,
            kind,
            transaction,
            success: None,
            reviewed: false,
            username: Zeroizing::new(fields.username.to_owned()),
            password: Zeroizing::new(password.to_owned()),
            previous: old.map(|v| Zeroizing::new(v.to_owned())),
        };
        Ok(Attempt(self.pending.put(
            slot,
            Payload::Login(submission),
            RESPONSE,
        )?))
    }

    /// Feed failures even after an offer has been shown or accepted for
    /// verification. An unrelated response cannot cancel a newer attempt.
    pub fn observe(&self, e: Evidence<'_>) {
        if self.scope != e.scope {
            return;
        }
        self.pending.observe(e.tab, |item| {
            let Payload::Login(s) = &mut item.value else {
                return false;
            };
            if e.transaction != s.transaction {
                return true;
            }
            let Ok(site) = Origin::parse(e.final_url) else {
                return false;
            };
            if e.rejected || e.status >= 400 {
                return false;
            }
            let success = site.matches(&s.target.origin)
                && (200..300).contains(&e.status)
                && !e.form_visible
                && (e.confirmed || (s.kind != FormKind::Change && e.session_changed));
            if s.success.is_some() {
                return success;
            }
            if success {
                s.success = Some(Instant::now());
                item.deadline = Instant::now() + DECISION;
            }
            true
        });
    }
}

/// From the browser process for one response chain. A navigation, a page
/// message, a 200 OK or a new cookie by itself is insufficient.
pub struct Evidence<'a> {
    pub transaction: u64,
    pub scope: Scope,
    pub tab: u64,
    pub final_url: &'a str,
    pub status: u16,
    pub form_visible: bool,
    pub rejected: bool,
    pub session_changed: bool,
    pub confirmed: bool,
}

pub struct Attempt(Handle);

impl Attempt {
    pub fn kind(&self) -> Option<FormKind> {
        self.0
            .with(|item| {
                let Payload::Login(s) = &item.value else {
                    return Err(Error::Stale);
                };
                Ok(s.kind)
            })
            .ok()
    }

    pub fn ready(&self) -> bool {
        self.0
            .with(|item| Ok(matches!(&item.value,Payload::Login(s) if s.ready())))
            .unwrap_or(false)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prompt {
    SavePassword,
    UpdatePassword,
}

pub struct Offer {
    handle: Handle,
    origin: Origin,
    warn: bool,
    old: Option<Selection>,
}

impl Offer {
    pub fn prompt(&self) -> Prompt {
        if self.old.is_some() {
            Prompt::UpdatePassword
        } else {
            Prompt::SavePassword
        }
    }
    pub fn origin(&self) -> &Origin {
        &self.origin
    }
    pub fn warning(&self) -> Option<Event> {
        self.warn.then_some(Event::Lookalike)
    }
    pub fn username(&self) -> Option<Zeroizing<String>> {
        self.handle
            .with(|item| {
                let Payload::Login(s) = &item.value else {
                    return Err(Error::Stale);
                };
                Ok(s.username.clone())
            })
            .ok()
    }
    pub fn expired(&self) -> bool {
        self.handle.with(|_| Ok(())).is_err()
    }
}

pub enum Review {
    Unchanged,
    Offer(Offer),
}

impl Gesture {
    fn owns(&self, handle: &Handle) -> Result<()> {
        if !Arc::ptr_eq(&self.vault.pending, &handle.owner) {
            return Err(Error::Stale);
        }
        Ok(())
    }

    /// Only a trusted review action can initiate an OS challenge.
    pub fn review(self, attempt: Attempt) -> Result<Review> {
        self.owns(&attempt.0)?;
        if !attempt.ready() {
            return Err(Error::Stale);
        }
        let (_, store) = self.open("Check a submitted login against saved floe passwords")?;
        let reviewed = attempt.0.with(|item| {
            let Payload::Login(s) = &mut item.value else {
                return Err(Error::Stale);
            };
            if !s.ready() {
                return Err(Error::Stale);
            }
            let origin = &s.target.origin;
            let mut warn = origin.is_idn();
            let mut old = None;
            let mut resolved = None;
            for row in &store.rows {
                let saved = row.origin()?;
                warn |= origin.warns_about(&saved);
                if row.card || !saved.matches(origin) {
                    continue;
                }
                let unchanged = row.with_entry(&store.key, |entry| {
                    let Entry::Login { username, password } = entry else {
                        return Err(Error::Corrupt);
                    };
                    if s.username.is_empty() {
                        if !s.previous.as_ref().is_some_and(|v| same(password, v)) {
                            return Ok(false);
                        }
                    } else if *s.username != username {
                        return Ok(false);
                    }
                    if old.is_some() {
                        return Err(Error::Conflict);
                    }
                    old = Some(row.selection());
                    resolved = Some(Zeroizing::new(username.to_owned()));
                    Ok(same(password, &s.password))
                })?;
                if unchanged {
                    return Ok(None);
                }
            }
            if let Some(username) = resolved {
                s.username = username;
            }
            if s.username.is_empty() {
                return Err(Error::Conflict);
            }
            s.previous = None;
            self.check(super::AUTH_WINDOW)?;
            s.reviewed = true;
            item.deadline = Instant::now() + DECISION;
            Ok(Some((origin.clone(), warn, old)))
        })?;
        Ok(match reviewed {
            None => Review::Unchanged,
            Some((origin, warn, old)) => Review::Offer(Offer {
                handle: attempt.0,
                origin,
                warn,
                old,
            }),
        })
    }

    /// The prompt has no record setter. Accept only the reviewed account,
    /// password and record revision. A conflicting insert cannot become an edit.
    pub fn accept(self, offer: Offer) -> Result<Event> {
        self.owns(&offer.handle)?;
        if offer.expired() {
            return Err(Error::Stale);
        }
        let (bytes, mut store) = self.open(if offer.old.is_some() {
            "Update this floe password"
        } else {
            "Save this floe password"
        })?;
        let Payload::Login(s) = offer.handle.take()? else {
            return Err(Error::Stale);
        };
        if !s.reviewed {
            return Err(Error::Stale);
        }
        store.put(
            offer.old,
            &s.target.origin,
            Entry::Login {
                username: &s.username,
                password: &s.password,
            },
        )?;
        self.publish(Some(bytes), store)?;
        Ok(if offer.old.is_some() {
            Event::Updated
        } else {
            Event::Saved
        })
    }
}

#[cfg(test)]
impl Attempt {
    pub(super) fn settle(&self) {
        let _ = self.0.with(|item| {
            if let Payload::Login(s) = &mut item.value {
                if let Some(t) = &mut s.success {
                    *t -= SETTLE;
                }
            }
            Ok(())
        });
    }
    pub(super) fn shorten(&self, duration: Duration) {
        self.0
            .with(|item| {
                item.deadline = Instant::now() + duration;
                Ok(())
            })
            .unwrap();
    }
}
