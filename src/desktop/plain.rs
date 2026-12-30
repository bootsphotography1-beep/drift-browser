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
    /// None before the page is asked for.
    until: Option<Instant>,
    /// WebView2 shows a page about the error before it says what went wrong.
    failed: bool,
    /// The engine has yet to begin with this. What it begins with after that is
    /// not this attempt any more.
    ahead: bool,
    /// The site itself has the word. After a redirect to another one it does not.
    own: bool,
}

#[derive(Default)]
pub struct Plain {
    tries: RefCell<HashMap<TabId, Try>>,
    /// Origins that turned out to have no https.
    without: RefCell<HashSet<String>>,
    turns: RefCell<HashMap<TabId, (Url, Instant, u8)>>,
}

/// Whether a form may go to an http address. Only from a page that came over http
/// itself, not one of this computer, and not if a server sent it on.
pub fn sends(from: Option<&str>, redirected: bool) -> bool {
    !redirected
        && from.is_some_and(|from| from.starts_with("http:") && address::plaintext_remote(from))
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
            ahead: true,
            own: true,
        };
        self.tries.borrow_mut().insert(tab, attempt);
        https
    }

    /// The same for a page that asked to go to `url` itself. `from` is the document
    /// in the tab. Only the https page of a site can say that it wants http.
    pub fn turn(&self, tab: TabId, url: Url, from: Option<&Url>, now: Instant) -> Url {
        let mut turns = self.turns.borrow_mut();
        let known = turns
            .get(&tab)
            .filter(|(to, since, _)| *to == url && now.duration_since(*since) < ROUNDS);
        let (since, count) = known.map_or((now, 0), |(_, since, n)| (*since, *n));
        let own = address::secured(&url).is_some_and(|https| {
            from.is_some_and(|from| from.scheme() == "https" && origin(from) == origin(&https))
        });
        let count = count + u8::from(own);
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
        if let Some(attempt) = self.tries.borrow_mut().get_mut(&tab) {
            (attempt.ahead, attempt.own) = (true, true);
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
    /// answers with the http address of the same site has no use for https. Only
    /// its own answer counts, a redirect, and not what another page asks for.
    pub fn passes(&self, tab: TabId, url: &Url, redirected: bool) -> bool {
        if let Some(attempt) = (self.tries.borrow_mut().get_mut(&tab)).filter(|_| redirected) {
            let https = address::secured(&attempt.http).map(|https| origin(&https));
            if address::permitted(url) {
                attempt.own = https == Some(origin(url));
            } else if attempt.own && address::viewable(url) && origin(&attempt.http) == origin(url)
            {
                self.without.borrow_mut().insert(origin(url));
            }
        }
        address::permitted(url) || self.known(url)
    }

    /// `passes`, as far as the address alone can tell. wry has nothing else.
    pub fn may(&self, tab: TabId, url: &Url) -> bool {
        address::permitted(url) || self.known(url) || self.awaits(tab, url)
    }

    fn awaits(&self, tab: TabId, url: &Url) -> bool {
        let tries = self.tries.borrow();
        address::viewable(url)
            && (tries.get(&tab)).is_some_and(|attempt| origin(&attempt.http) == origin(url))
    }

    /// Whether this site turned out to have no https.
    pub fn known(&self, url: &Url) -> bool {
        address::viewable(url) && self.without.borrow().contains(&origin(url))
    }

    /// A document has come from `url`, so the attempt is over, even if the rest of
    /// it never comes. If that was over https, the site does have it, whatever a
    /// bad connection made of it before.
    pub fn came(&self, tab: TabId, url: &Url) {
        self.done(tab);
        let mut http = url.clone();
        if url.scheme() == "https" && http.set_scheme("http").is_ok() {
            self.without.borrow_mut().remove(&origin(&http));
        }
    }

    /// https is missing. The http address that was meant, to be loaded instead.
    pub fn fall(&self, tab: TabId) -> Option<Url> {
        let http = self.tries.borrow_mut().remove(&tab)?.http;
        self.without.borrow_mut().insert(origin(&http));
        Some(http)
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

    /// The engine begins with `url`, and not because of a redirect. The first time
    /// that is the attempt itself. After that somebody has gone elsewhere, perhaps
    /// to another page of the same site, and the attempt is over.
    pub fn left(&self, tab: TabId, url: &Url) {
        let mut tries = self.tries.borrow_mut();
        let Some(attempt) = tries.get_mut(&tab) else {
            return;
        };
        let first = std::mem::take(&mut attempt.ahead)
            && address::secured(&attempt.http).is_some_and(|https| origin(&https) == origin(url));
        if !first {
            tries.remove(&tab);
        }
    }

    /// This tab went somewhere, or gave up.
    pub fn done(&self, tab: TabId) {
        self.tries.borrow_mut().remove(&tab);
    }

    /// Browsing data is cleared, and this came from browsing.
    pub fn clear(&self) {
        self.without.borrow_mut().clear();
        self.turns.borrow_mut().clear();
    }

    /// The page of this tab goes away. Tells which address was meant, if that was
    /// still open, and the https address that stands for it.
    pub fn forget(&self, tab: TabId) -> Option<(Url, Url)> {
        self.turns.borrow_mut().remove(&tab);
        let http = self.tries.borrow_mut().remove(&tab)?.http;
        Some((address::secured(&http)?, http))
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
        assert!(plain.passes(1, &at("https://old.test:8080/"), false));
        assert_eq!(plain.fall(1), Some(given.clone()));
        // Once, and never for another tab or for something else.
        assert_eq!(plain.fall(1), None);
        assert_eq!(plain.fall(2), None);
        // The site is known now, and only this site.
        assert!(plain.passes(1, &given, false));
        assert!(plain.passes(2, &at("http://old.test:8080/next"), false));
        assert_eq!(plain.aim(2, given.clone()), given);
        assert!(!plain.passes(1, &at("http://old.test/"), false));
        assert!(!plain.passes(1, &at("http://sub.old.test:8080/"), false));
        assert!(!plain.passes(1, &at("http://other.test/"), false));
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
        let welcome = at("http://old.test/welcome");
        plain.aim(1, at("http://old.test/"));
        assert!(!plain.passes(1, &at("http://other.test/"), true));
        assert!(!plain.passes(2, &welcome, true));
        // Another page that asks for it in the meantime is not an answer.
        assert!(plain.may(1, &welcome) && !plain.passes(1, &welcome, false));
        assert!(plain.passes(1, &welcome, true));
        for text in [
            "http://user@old.test/",
            "file:///etc/hosts",
            "javascript:alert(1)",
            "ftp://old.test/",
        ] {
            for redirected in [false, true] {
                assert!(!plain.passes(1, &at(text), redirected), "{text}");
            }
            assert!(!plain.may(1, &at(text)), "{text}");
        }
    }

    #[test]
    fn only_the_site_itself_can_send_a_tab_to_its_http_address() {
        let plain = Plain::default();
        let old = at("http://old.test/");
        plain.aim(1, old.clone());
        assert!(plain.passes(1, &at("https://other.test/"), true));
        assert!(!plain.passes(1, &at("http://old.test/else"), true));
        assert!(!plain.known(&old));
        // Back at the site, it may say so again.
        assert!(plain.passes(1, &at("https://old.test/back"), true));
        assert!(plain.passes(1, &old, true));
        plain.clear();
        assert!(!plain.known(&old));
    }

    #[test]
    fn a_script_cannot_send_a_tab_back_and_forth_forever() {
        let plain = Plain::default();
        let (now, old) = (Instant::now(), at("http://old.test/"));
        let secure = at("https://old.test/");
        for _ in 1..TURNS {
            let to = plain.turn(1, old.clone(), Some(&secure), now);
            assert_eq!(to.scheme(), "https");
        }
        assert_eq!(plain.turn(1, old.clone(), Some(&secure), now), old);
        // Somebody who presses the same link now and then is not that.
        let (other, there) = (at("http://other.test/"), at("https://other.test/"));
        for n in 0..5 {
            let to = plain.turn(1, other.clone(), Some(&there), now + ROUNDS * n);
            assert_eq!(to.scheme(), "https");
        }
    }

    #[test]
    fn a_page_cannot_say_that_another_site_has_no_https() {
        let plain = Plain::default();
        let (now, bank) = (Instant::now(), at("http://bank.test/"));
        for from in ["https://evil.test/", "http://bank.test/", "about:blank"] {
            for _ in 0..3 * TURNS {
                let to = plain.turn(1, bank.clone(), Some(&at(from)), now);
                assert_eq!(to.scheme(), "https", "{from}");
            }
        }
        assert_eq!(plain.turn(1, bank.clone(), None, now).scheme(), "https");
        assert!(!plain.known(&bank));
    }

    #[test]
    fn a_site_that_does_come_over_https_is_asked_for_it_again() {
        let plain = Plain::default();
        let old = at("http://old.test/");
        plain.aim(1, old.clone());
        plain.fall(1);
        plain.came(1, &old);
        plain.came(1, &at("https://other.test/"));
        assert!(plain.known(&old));
        plain.came(1, &at("https://old.test/welcome"));
        assert_eq!(plain.aim(1, old).scheme(), "https");
    }

    #[test]
    fn only_a_page_that_was_asked_for_runs_out_of_time() {
        let plain = Plain::default();
        let now = Instant::now();
        let old = at("http://old.test/");
        plain.aim(1, old.clone());
        assert_eq!(plain.next(|_| true), None);
        plain.depart(1, now);
        assert_eq!(plain.next(|_| true), Some((1, now + PATIENCE)));
        assert_eq!(plain.next(|tab| tab != 1), None);
        plain.left(1, &at("https://old.test/"));
        assert!(plain.next(|_| true).is_some());
        plain.came(1, &at("https://old.test/"));
        assert_eq!(plain.next(|_| true), None);
        // It is there, so what goes wrong after that is no reason for http.
        assert_eq!(plain.fall(1), None);
        assert!(!plain.failed(1));
    }

    #[test]
    fn whoever_goes_elsewhere_is_not_sent_back() {
        let plain = Plain::default();
        for elsewhere in ["https://old.test/next", "https://other.test/"] {
            plain.aim(1, at("http://old.test/"));
            plain.left(1, &at("https://old.test/"));
            plain.left(1, &at(elsewhere));
            assert_eq!(plain.fall(1), None, "{elsewhere}");
        }
        // Not even if the attempt had not begun.
        plain.aim(1, at("http://old.test/"));
        plain.left(1, &at("https://other.test/"));
        assert_eq!(plain.fall(1), None);
        // Loading it again is the same attempt.
        plain.aim(1, at("http://old.test/"));
        plain.left(1, &at("https://old.test/"));
        plain.head(1, &mut "https://old.test/".to_owned());
        plain.left(1, &at("https://old.test/"));
        assert!(plain.fall(1).is_some());
    }

    #[test]
    fn a_closed_tab_leaves_nothing_behind() {
        let plain = Plain::default();
        let (http, https) = (at("http://old.test/"), at("https://old.test/"));
        plain.aim(1, http.clone());
        plain.depart(1, Instant::now());
        assert_eq!(plain.forget(1), Some((https, http.clone())));
        assert_eq!(plain.next(|_| true), None);
        assert_eq!((plain.forget(1), plain.fall(1)), (None, None));
        assert!(!plain.known(&http));
    }

    #[test]
    fn a_form_goes_over_http_only_from_a_page_that_did() {
        assert!(sends(Some("http://old.test/"), false));
        assert!(!sends(Some("http://old.test/"), true));
        assert!(!sends(Some("https://safe.test/"), false));
        assert!(!sends(Some("http://127.0.0.1:8000/"), false));
        assert!(!sends(None, false));
    }
}
