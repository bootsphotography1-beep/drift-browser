//! Sites without https. Every page is asked for over https first. Only if that
//! shows that the site has none is the http address loaded that was meant, and
//! nothing else. The address field says "Not secure" for as long as it is there.
//!
//! Nothing here is saved: the next launch tries https again.
use super::{address, TabId};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};
use url::Url;

/// Many sites without https do not refuse it. They just never answer.
const PATIENCE: Duration = Duration::from_secs(5);
/// A site may send its https pages back to http with a script. That goes round
/// this often within `ROUNDS`, and then http is what it wants.
const TURNS: u8 = 3;
const ROUNDS: Duration = Duration::from_secs(10);

/// One attempt over https.
struct Try {
    http: Url,
    /// None before the page is asked for, and after it has begun to come.
    until: Option<Instant>,
    /// WebView2 shows a page about the error before it says what went wrong.
    failed: bool,
}

#[derive(Default)]
pub struct Plain {
    tries: RefCell<HashMap<TabId, Try>>,
    /// Origins that turned out to have no https.
    without: RefCell<HashSet<String>>,
    turns: RefCell<HashMap<TabId, (Url, Instant, u8)>>,
}

fn origin(url: &Url) -> String {
    url.origin().ascii_serialization()
}

impl Plain {
    /// What the tab loads to get to `url`. An http address is remembered until it
    /// is known whether the site has https.
    pub fn aim(&self, tab: TabId, url: Url) -> Url {
        self.done(tab);
        let Some(https) = address::secured(&url) else {
            return url;
        };
        if self.without.borrow().contains(&origin(&url)) {
            return url;
        }
        let attempt = Try {
            http: url,
            until: None,
            failed: false,
        };
        self.tries.borrow_mut().insert(tab, attempt);
        https
    }

    /// The same for a page that asked to go to `url` itself.
    pub fn turn(&self, tab: TabId, url: Url, now: Instant) -> Url {
        let mut turns = self.turns.borrow_mut();
        let known = turns
            .get(&tab)
            .filter(|(to, since, _)| *to == url && now.duration_since(*since) < ROUNDS);
        let (since, count) = known.map_or((now, 1), |(_, since, n)| (*since, n + 1));
        if count >= TURNS {
            turns.remove(&tab);
            self.without.borrow_mut().insert(origin(&url));
        } else {
            turns.insert(tab, (url.clone(), since, count));
        }
        self.aim(tab, url)
    }

    /// For a page that is about to load the address of its tab. One that was kept
    /// as http, over a restart for example, starts with https again.
    pub fn head(&self, tab: TabId, address: &mut String) {
        if let Some(url) = Url::parse(address)
            .ok()
            .filter(|url| address::secured(url).is_some())
        {
            *address = self.aim(tab, url).into();
        }
        self.depart(tab, Instant::now());
    }

    /// The page is asked for now.
    pub fn depart(&self, tab: TabId, now: Instant) {
        if let Some(attempt) = self.tries.borrow_mut().get_mut(&tab) {
            attempt.until = Some(now + PATIENCE);
        }
    }

    /// Whether the page of this tab may go to `url` as it is. An https page that
    /// answers with the http address of the same site has no use for https.
    pub fn passes(&self, tab: TabId, url: &Url) -> bool {
        if address::permitted(url) {
            return true;
        }
        if !address::viewable(url) {
            return false;
        }
        let to = origin(url);
        let sent_back = self
            .tries
            .borrow()
            .get(&tab)
            .is_some_and(|attempt| origin(&attempt.http) == to);
        if sent_back {
            self.without.borrow_mut().insert(to);
            return true;
        }
        self.without.borrow().contains(&to)
    }

    /// Whether this site turned out to have no https.
    #[cfg(windows)]
    pub fn known(&self, url: &str) -> bool {
        Url::parse(url).is_ok_and(|url| self.without.borrow().contains(&origin(&url)))
    }

    /// https is missing. The http address that was meant, to be loaded instead.
    pub fn fall(&self, tab: TabId) -> Option<Url> {
        let http = self.tries.borrow_mut().remove(&tab)?.http;
        self.without.borrow_mut().insert(origin(&http));
        Some(http)
    }

    /// The document comes in, however long the rest of it takes.
    #[cfg(windows)]
    pub fn arrived(&self, tab: TabId) {
        if let Some(attempt) = self.tries.borrow_mut().get_mut(&tab) {
            attempt.until = None;
        }
    }

    /// The document that comes is only about an error.
    #[cfg(windows)]
    pub fn fail(&self, tab: TabId) {
        if let Some(attempt) = self.tries.borrow_mut().get_mut(&tab) {
            attempt.failed = true;
        }
    }

    pub fn failed(&self, tab: TabId) -> bool {
        self.tries.borrow().get(&tab).is_some_and(|a| a.failed)
    }

    /// Somebody went to `url` before https had answered. The attempt is over if
    /// that is another site.
    pub fn left(&self, tab: TabId, url: &Url) {
        let mut tries = self.tries.borrow_mut();
        let first = |attempt: &Try| address::secured(&attempt.http).map(|https| origin(&https));
        if tries
            .get(&tab)
            .and_then(first)
            .is_some_and(|to| to != origin(url))
        {
            tries.remove(&tab);
        }
    }

    /// This tab went somewhere, or gave up.
    pub fn done(&self, tab: TabId) {
        self.tries.borrow_mut().remove(&tab);
    }

    /// When the next of these tabs has waited long enough for https.
    pub fn next(&self, here: impl Fn(TabId) -> bool) -> Option<(TabId, Instant)> {
        self.tries
            .borrow()
            .iter()
            .filter(|(tab, _)| here(**tab))
            .filter_map(|(tab, attempt)| Some((*tab, attempt.until?)))
            .min_by_key(|(_, until)| *until)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Url {
        Url::parse(text).unwrap()
    }

    #[test]
    fn https_is_tried_first_and_then_the_very_address_that_was_given() {
        let plain = Plain::default();
        let given = at("http://old.test:8080/a%20b?q=1&r=#part");
        assert_eq!(
            plain.aim(1, given.clone()).as_str(),
            "https://old.test:8080/a%20b?q=1&r=#part"
        );
        assert!(plain.passes(1, &at("https://old.test:8080/")));
        assert_eq!(plain.fall(1), Some(given.clone()));
        // Once, and never for another tab or for something else.
        assert_eq!(plain.fall(1), None);
        assert_eq!(plain.fall(2), None);
        // The site is known now, and only this site.
        assert!(plain.passes(1, &given));
        assert!(plain.passes(2, &at("http://old.test:8080/next")));
        assert_eq!(plain.aim(2, given.clone()), given);
        assert!(!plain.passes(1, &at("http://old.test/")));
        assert!(!plain.passes(1, &at("http://sub.old.test:8080/")));
        assert!(!plain.passes(1, &at("http://other.test/")));
    }

    #[test]
    fn an_https_address_never_loses_its_s() {
        let plain = Plain::default();
        for text in [
            "https://safe.test/",
            "http://localhost:8000/",
            "about:blank",
        ] {
            assert_eq!(plain.aim(1, at(text)).as_str(), text);
            assert_eq!(plain.fall(1), None);
        }
        // Not even where the attempt before it was one for http.
        plain.aim(1, at("http://old.test/"));
        plain.aim(1, at("https://safe.test/"));
        assert_eq!(plain.fall(1), None);
    }

    #[test]
    fn a_site_that_answers_https_with_its_http_address_gets_that() {
        let plain = Plain::default();
        plain.aim(1, at("http://old.test/"));
        assert!(!plain.passes(1, &at("http://other.test/")));
        assert!(!plain.passes(2, &at("http://old.test/")));
        assert!(plain.passes(1, &at("http://old.test/welcome")));
        for text in [
            "http://user@old.test/",
            "file:///etc/hosts",
            "javascript:alert(1)",
            "ftp://old.test/",
        ] {
            assert!(!plain.passes(1, &at(text)), "{text}");
        }
    }

    #[test]
    fn a_script_cannot_send_a_tab_back_and_forth_forever() {
        let plain = Plain::default();
        let (now, old) = (Instant::now(), at("http://old.test/"));
        for _ in 1..TURNS {
            assert_eq!(plain.turn(1, old.clone(), now).scheme(), "https");
        }
        assert_eq!(plain.turn(1, old.clone(), now), old);
        // Somebody who presses the same link now and then is not that.
        let other = at("http://other.test/");
        for n in 0..5 {
            let then = now + ROUNDS * n;
            assert_eq!(plain.turn(1, other.clone(), then).scheme(), "https");
        }
    }

    #[test]
    fn only_a_page_that_was_asked_for_runs_out_of_time() {
        let plain = Plain::default();
        let now = Instant::now();
        plain.aim(1, at("http://old.test/"));
        assert_eq!(plain.next(|_| true), None);
        plain.depart(1, now);
        assert_eq!(plain.next(|_| true), Some((1, now + PATIENCE)));
        assert_eq!(plain.next(|tab| tab != 1), None);
        plain.left(1, &at("https://old.test/next"));
        assert!(plain.next(|_| true).is_some());
        plain.left(1, &at("https://other.test/"));
        assert_eq!(plain.next(|_| true), None);
        assert!(!plain.failed(1));
    }
}
