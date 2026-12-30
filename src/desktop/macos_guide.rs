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
use floe::{address, jar::Site};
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
    /// The trip that the walk is about, by its number. One that began at the card
    /// in a page is none of its business.
    trip: Option<u64>,
    /// The step at hand belongs to that trip, so floe has no other words for it.
    speaks: bool,
}

#[cfg(test)]
impl Guide {
    pub fn waits(&self) -> Option<TabId> {
        self.tab
    }
}

impl Shell {
    /// Whether the trip under way is the one of the walk.
    pub(super) fn guide_leads(&self) -> bool {
        let its = self.guide.as_ref().and_then(|g| g.trip);
        its.is_some() && its == self.trip.as_ref().map(trip::Trip::no)
    }

    pub(super) fn guide_minds(&mut self) {
        let leads = self.guide_leads();
        if let Some(guide) = &mut self.guide {
            guide.speaks = leads;
        }
    }

    pub(super) fn guide_speaks(&self) -> bool {
        self.guide.as_ref().is_some_and(|g| g.speaks)
    }

    /// Its last word on a trip is about to be said. What ends the trip then says no
    /// other.
    pub(super) fn guide_lets_go(&mut self) {
        if let Some(guide) = &mut self.guide {
            guide.trip = None;
        }
    }

    /// Ends the trip of the walk with this word.
    pub(super) fn guide_ends(&mut self, word: &str) -> Result<()> {
        if !self.guide_leads() {
            return Ok(());
        }
        self.guide_lets_go();
        let Some((id, site)) = (self.trip.as_ref()).map(|t| (t.whose().0, t.name().to_owned()))
        else {
            return Ok(());
        };
        self.end_trip(id)?;
        self.guide_says_of(word, &site)
    }

    /// The trip of the walk is gone, whoever ended it. The tour must hear of that,
    /// or it would wait for ever.
    pub(super) fn guide_lost(&mut self) -> Result<()> {
        if self.guide_leads() || self.guide.as_ref().is_none_or(|g| g.trip.is_none()) {
            return Ok(());
        }
        self.guide_lets_go();
        self.guide_says_of("stopped", "")
    }

    pub(super) fn guide_from_settings(&mut self) -> Result<()> {
        self.guide_over()?;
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
        self.guide.get_or_insert_default();
        let trip = self.trip.as_ref().filter(|_| self.guide_leads());
        match ask {
            Ask::Open(text) => self.guide_to_safari(&text),
            // It is on its way already, and says so when it is here.
            Ask::Back | Ask::Folder if trip.is_some_and(trip::Trip::busy) => Ok(()),
            Ask::Back => match trip.map(trip::Trip::whose) {
                Some((id, false)) => self.bring(id),
                Some((_, true)) => self.guide_says("folder"),
                None => self.guide_says("stopped"),
            },
            Ask::Folder => {
                if trip.is_some() {
                    self.ask_again()
                } else {
                    self.guide_says("stopped")
                }
            }
            Ask::Stop => self.guide_stops(),
        }
    }

    fn guide_to_safari(&mut self, text: &str) -> Result<()> {
        // Words for a search are no site.
        let site = address::resolve_input(text, self.prefs.search)
            .filter(|(_, terms)| terms.is_none())
            .and_then(|(url, _)| address::handoff(&url));
        // One that cannot come back is no site either, and gets no tab.
        let Some(target) = site.filter(|url| Site::of(url).is_some()) else {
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
        let guide = self.guide.get_or_insert_default();
        (guide.tab, guide.trip) = (Some(id), Some(trip.no()));
        self.set_out(Some(trip))?;
        self.guide_minds();
        self.sync()?;
        self.hand_over(id, &target, Passkey::Sent)?;
        self.guide_says("open")
    }

    /// Tells the tour how far it is. Nothing but the name of the site goes along.
    pub(super) fn guide_says(&self, word: &str) -> Result<()> {
        let trip = self.trip.as_ref().filter(|_| self.guide_leads());
        self.guide_says_of(word, trip.map_or("", |t| t.name()))
    }

    pub(super) fn guide_says_of(&self, word: &str, site: &str) -> Result<()> {
        if self.guide.is_some() {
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
        if self.model.tab(id).is_some() && !self.pages.contains_key(&id) {
            self.model.select(id);
            let page = self.create(id, Default::default(), None)?;
            self.pages.insert(id, page);
        }
        Ok(())
    }

    pub(super) fn guide_landed(&mut self, id: TabId) {
        if let Some(guide) = &mut self.guide {
            guide.tab.take_if(|tab| *tab == id);
        }
    }

    /// Somebody went a step back. Only the trip of the walk ends with that.
    fn guide_stops(&mut self) -> Result<()> {
        if !self.guide_leads() {
            return Ok(());
        }
        self.guide_lets_go();
        self.set_out(None)
    }

    /// The tour is over. A tab whose sign-in never came goes too.
    pub(super) fn guide_over(&mut self) -> Result<()> {
        self.guide_stops()?;
        let Some(guide) = self.guide.take() else {
            return Ok(());
        };
        if let Some(id) = guide.tab.filter(|id| !self.pages.contains_key(id)) {
            self.model.close(id);
        }
        Ok(())
    }

    /// Safari's small window in front of floe if macOS has one, or else Safari.
    pub(super) fn hand_over(&mut self, id: TabId, target: &url::Url, sent: Passkey) -> Result<()> {
        let no = self.trip.as_ref().map_or(0, trip::Trip::no);
        if self.stay_here() {
            return self.departed(id, no, sent);
        }
        super::platform::open_in_safari(target, &self.proxy, move |opened| {
            super::Event::Safari(id, no, if opened { sent } else { Passkey::Failed })
        });
        Ok(())
    }
}

/// What a step of the way back is called in the tour, and whether the trip is over
/// with it.
pub fn word(step: &trip::Step, right: bool) -> (&'static str, bool) {
    use trip::{Haul, Step};
    let word = match step {
        Step::Shut => "shut",
        Step::Folder(None) => "cancelled",
        Step::Folder(Some(_)) if !right => "wrong",
        Step::Folder(Some(_)) => "busy",
        Step::Haul(Haul::Closed) => "refused",
        Step::Haul(Haul::Nothing) | Step::Landed(0) => "unread",
        Step::Haul(Haul::Cookies(all)) if all.is_empty() => "empty",
        Step::Haul(Haul::Cookies(_)) => "busy",
        Step::Landed(_) => "done",
    };
    (word, matches!(word, "unread" | "empty" | "done"))
}

#[cfg(test)]
pub mod test {
    thread_local! {
        /// Everything the tour was told.
        pub static SAID: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    }
}
