//! The walk through a sign-in with Safari, for somebody who has never done it. The
//! tour shows it one step at a time, and Settings can open it again.
//!
//! It adds no way to read anything. Safari is opened, the folder is asked for and
//! the sign-in of one site is copied by `macos_return.rs`, as from the card in a
//! page. This says which step it is at, and holds the system's dialog back until
//! the tour has shown a picture of it.
//!
//! The buttons of the walk are in the trusted interface, so it has commands for
//! them. They count only while the tour covers the window, and what was copied
//! goes into the store of the tab and never to the interface.
use super::{trip, Passkey, Result, Shell, TabId, BLANK};
use floe::address;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Ask {
    /// Safari, for the site that was typed or picked.
    Open(String),
    /// Somebody says that they are signed in there.
    Back,
    /// They have seen the picture and want the dialog.
    Folder,
    /// They went back a step.
    Stop,
}

#[derive(Default)]
pub struct Guide {
    /// Opened from Settings, without the rest of the tour.
    pub alone: bool,
    /// The tab that waits for the sign-in. It has no page until there is one.
    tab: Option<TabId>,
}

#[cfg(test)]
impl Guide {
    pub fn waits(&self) -> Option<TabId> {
        self.tab
    }
}

impl Shell {
    pub(super) fn guided(&self) -> bool {
        self.guide.is_some()
    }

    pub(super) fn guide_from_settings(&mut self) -> Result<()> {
        self.guide = Some(Guide {
            alone: true,
            ..Guide::default()
        });
        self.setup = true;
        self.sync()
    }

    pub(super) fn guide(&mut self, ask: Ask) -> Result<()> {
        if !self.setup {
            return Ok(());
        }
        match ask {
            Ask::Open(text) => self.guide_to_safari(&text),
            Ask::Back => match self.trip.as_ref().map(trip::Trip::whose) {
                Some((id, false)) => self.bring(id),
                Some((_, true)) => self.guide_says("folder"),
                None => self.guide_says("stopped"),
            },
            Ask::Folder => {
                if self.trip.is_some() {
                    self.ask_again()
                } else {
                    self.guide_says("stopped")
                }
            }
            Ask::Stop => self.set_out(None),
        }
    }

    fn guide_to_safari(&mut self, text: &str) -> Result<()> {
        // Words for a search are no site.
        let site = address::resolve_input(text, self.prefs.search)
            .filter(|(_, terms)| terms.is_none())
            .and_then(|(url, _)| address::handoff(&url));
        let Some(target) = site else {
            return self.guide_says("unknown");
        };
        let active = self.model.current().active;
        let blank = |id: &TabId| self.model.tab(*id).is_some_and(|t| t.url == BLANK);
        let waiting = (self.guide.as_ref().and_then(|g| g.tab))
            .filter(|id| self.model.tab(*id).is_some())
            .or(Some(active).filter(blank));
        let id = waiting.unwrap_or_else(|| self.model.new_tab(BLANK.into()));
        let Some(trip) = trip::Trip::new(id, &target, target.clone(), Passkey::Sent) else {
            return self.guide_says("unknown");
        };
        if let Some(tab) = self.model.tab_mut(id) {
            tab.title = target.host_str().unwrap_or_default().into();
            tab.url = target.to_string();
        }
        self.guide.get_or_insert_default().tab = Some(id);
        self.set_out(Some(trip))?;
        self.sync()?;
        self.hand_over(id, &target, Passkey::Sent)?;
        self.guide_says("open")
    }

    /// Tells the tour how far it is. Nothing but the name of the site goes along.
    pub(super) fn guide_says(&self, word: &str) -> Result<()> {
        if self.guided() {
            let site = self.trip.as_ref().map_or("", |t| t.name());
            self.guide_says_of(word, site)?;
        }
        Ok(())
    }

    pub(super) fn guide_says_of(&self, word: &str, site: &str) -> Result<()> {
        if self.guided() {
            #[cfg(test)]
            test::SAID.with_borrow_mut(|all| all.push(format!("{word} {site}")));
            self.chrome
                .evaluate_script(&format!("window.safariGuide('{word}',{})", json!(site)))?;
        }
        Ok(())
    }

    /// The sign-in is about to arrive, and the tab needs a page to take it. The
    /// tour lies over it.
    pub(super) fn guide_page(&mut self, id: TabId) -> Result<()> {
        if self.guided() && self.model.tab(id).is_some() && !self.pages.contains_key(&id) {
            self.model.select(id);
            let page = self.create(id, Default::default(), None)?;
            self.pages.insert(id, page);
        }
        Ok(())
    }

    pub(super) fn guide_landed(&mut self) {
        if let Some(guide) = &mut self.guide {
            guide.tab = None;
        }
    }

    /// The tour is over. A tab whose sign-in never came goes too.
    pub(super) fn guide_over(&mut self) -> Result<()> {
        let Some(guide) = self.guide.take() else {
            return Ok(());
        };
        self.set_out(None)?;
        if let Some(id) = guide.tab.filter(|id| !self.pages.contains_key(id)) {
            self.model.close(id);
        }
        Ok(())
    }

    /// Safari's small window in front of floe if macOS has one, or else Safari.
    pub(super) fn hand_over(&mut self, id: TabId, target: &url::Url, sent: Passkey) -> Result<()> {
        if self.stay_here() {
            return self.departed(id, sent);
        }
        super::platform::open_in_safari(target, &self.proxy, move |opened| {
            super::Event::Safari(id, if opened { sent } else { Passkey::Failed })
        });
        Ok(())
    }
}

/// What a step of the way back is called in the tour.
pub fn word(step: &trip::Step, right: bool) -> &'static str {
    use trip::{Haul, Step};
    match step {
        Step::Shut => "shut",
        Step::Folder(None) => "cancelled",
        Step::Folder(Some(_)) if !right => "wrong",
        Step::Folder(Some(_)) => "busy",
        Step::Haul(Haul::Closed) => "refused",
        Step::Haul(Haul::Nothing) | Step::Landed(0) => "unread",
        Step::Haul(Haul::Cookies(all)) if all.is_empty() => "empty",
        Step::Haul(Haul::Cookies(_)) => "busy",
        Step::Landed(_) => "done",
    }
}

#[cfg(test)]
pub mod test {
    thread_local! {
        /// Everything the tour was told.
        pub static SAID: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    }
}
