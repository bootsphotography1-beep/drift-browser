//! The way back from Safari. A passkey signs somebody in there, and this brings
//! the cookies of that one site to the tab that sent them.
//!
//! macOS has no better way. `ASWebAuthenticationSession` hands back an address
//! that the site has agreed on and no session, it opens the default browser and
//! not always Safari, and extensions of Safari cannot read HttpOnly cookies.
//!
//! What has to happen before anything is read:
//! - Somebody pressed **Sign in with Safari** for this tab, and then the button
//!   that brings the sign-in of that site back. No web page can do either.
//! - macOS lets floe in. It keeps the file closed until somebody turns on the floe
//!   switch under Full Disk Access (`macos_safari.rs`), and floe tries nothing else.
//!
//! `floe::jar` then reads the cookies of that site and no other. They go into the
//! store of the container that the tab belongs to and are never written down,
//! logged or sent to a web view of floe.
use super::{offer, platform, sheet, Event, Passkey, Result, Shell, TabId};
use block2::RcBlock;
use floe::{
    filter::Filter,
    jar::{self, Cookie, SameSite, Site},
};
use objc2::{rc::Retained, runtime::AnyObject};
use objc2_foundation::{
    ns_string, NSDate, NSHTTPCookie, NSHTTPCookieDomain, NSHTTPCookieExpires, NSHTTPCookieName,
    NSHTTPCookiePath, NSHTTPCookieSameSiteLax, NSHTTPCookieSameSitePolicy,
    NSHTTPCookieSameSiteStrict, NSHTTPCookieSecure, NSHTTPCookieValue, NSMutableDictionary,
    NSString,
};
use objc2_web_kit::WKWebsiteDataStore;
use serde_json::json;
use std::{
    cell::Cell,
    fs,
    io::{ErrorKind, Read},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use url::Url;
use wry::{WebView, WebViewExtMacOS};
use zeroize::Zeroizing;

/// Long enough to find a phone or a key.
const LIFETIME: Duration = Duration::from_secs(15 * 60);
/// WebKit writes a new cookie down within three seconds.
const SETTLE: Duration = Duration::from_millis(if cfg!(test) { 100 } else { 4000 });
/// How long a page that asks again is taken for one that kept its sign-in.
const FRESH: Duration = Duration::from_secs(120);
/// Nobody waits longer than this for a copy that takes seconds.
const PATIENCE: Duration = Duration::from_secs(120);
const JAR: &str = "Cookies.binarycookies";

pub enum Haul {
    Cookies(Vec<Cookie>),
    /// macOS keeps the file closed.
    Closed,
    /// It is not a file that floe can read.
    Nothing,
}

pub enum Step {
    /// The small window of Safari has closed.
    Shut,
    Haul(Haul),
    /// So many cookies are in the store.
    Landed(usize),
}

/// One visit to Safari, for one site and one tab.
pub struct Trip {
    no: u64,
    tab: TabId,
    site: Site,
    /// What Safari was given. The tab goes there in the end.
    target: Url,
    sent: Passkey,
    until: Instant,
    /// Since when it is on its way back.
    back: Option<Instant>,
    /// Since when its cookies are being copied.
    busy: Option<Instant>,
    /// When the button was pressed that brings them back, by the clock on the wall.
    pressed: Option<SystemTime>,
    pill: Option<offer::Pill>,
    /// Safari's small window in front of floe, unless Safari itself has the page.
    sheet: Option<sheet::Sheet>,
}

pub struct Brought {
    tab: TabId,
    site: Site,
    at: Instant,
}

impl Trip {
    pub fn new(tab: TabId, shown: &Url, target: Url, sent: Passkey) -> Option<Self> {
        thread_local!(static COUNT: Cell<u64> = const { Cell::new(0) });
        COUNT.set(COUNT.get() + 1);
        Some(Self {
            no: COUNT.get(),
            tab,
            site: Site::of(shown)?,
            target,
            sent,
            until: Instant::now() + LIFETIME,
            back: None,
            busy: None,
            pressed: None,
            pill: None,
            sheet: None,
        })
    }

    pub fn no(&self) -> u64 {
        self.no
    }

    /// What there is to offer over the page of this tab.
    pub fn offers(&self, id: TabId) -> Option<Passkey> {
        (self.tab == id && self.back.is_none()).then_some(self.sent)
    }
}

/// Whether a copy that began then may still land. The clock on the wall goes on while
/// the Mac sleeps, and one that was set back ends it too.
pub fn recent(begun: SystemTime) -> bool {
    begun.elapsed().is_ok_and(|gone| gone <= PATIENCE)
}

/// Where Safari has kept its cookies since it runs in a sandbox. Named profiles
/// of Safari have a folder of their own, which floe does not look for.
pub fn folder() -> Option<PathBuf> {
    #[cfg(test)]
    if true {
        return test::FOLDER.with_borrow(Clone::clone);
    }
    let home = PathBuf::from(std::env::var_os("HOME")?);
    Some(home.join("Library/Containers/com.apple.Safari/Data/Library/Cookies"))
}

/// Only to read it, and only the file itself.
fn open(folder: &Path) -> std::io::Result<fs::File> {
    fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(folder.join(JAR))
}

/// Whether macOS keeps the file closed to floe. Nothing is read to find out.
pub fn closed(folder: &Path) -> bool {
    matches!(open(folder), Err(e) if e.kind() == ErrorKind::PermissionDenied)
}

/// Reads the file once, and keeps nothing of it but the cookies of this site, or
/// those of every site that somebody is signed in to. Whoever floe blocks as a
/// tracker is left out of those.
pub fn haul(folder: &Path, site: Option<&Site>) -> Haul {
    let file = match open(folder) {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::PermissionDenied => return Haul::Closed,
        // Safari was never used on this Mac.
        Err(e) if e.kind() == ErrorKind::NotFound => return Haul::Cookies(Vec::new()),
        Err(_) => return Haul::Nothing,
    };
    let own = file.metadata().ok().filter(|m| {
        m.is_file() && m.uid() == unsafe { libc::geteuid() } && m.len() <= jar::MAX_BYTES
    });
    let Some(own) = own else {
        return Haul::Nothing;
    };
    // At its full size from the start, so that no copy is left behind by growing.
    let size = own.len() as usize;
    let mut bytes = Zeroizing::new(Vec::with_capacity(size + 1));
    if (file.take(size as u64)).read_to_end(&mut bytes).is_err() {
        return Haul::Nothing;
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let now = now.map_or(f64::INFINITY, |d| d.as_secs_f64());
    let found = match site {
        Some(site) => jar::read(&bytes, site, now),
        None => {
            let trackers = Filter::default();
            jar::read_all(&bytes, now, |host| {
                trackers.blocks(&format!("https://{host}/"))
            })
        }
    };
    found.map_or(Haul::Nothing, Haul::Cookies)
}

/// The cookie with every rule that came with it, or none at all.
fn native(cookie: &Cookie) -> Option<Retained<NSHTTPCookie>> {
    let yes = ns_string!("TRUE");
    let all: Retained<NSMutableDictionary<NSString, AnyObject>> = NSMutableDictionary::new();
    let text = NSString::from_str;
    unsafe {
        all.insert(NSHTTPCookieName, &*text(&cookie.name));
        all.insert(NSHTTPCookieValue, &*text(&cookie.value));
        all.insert(NSHTTPCookieDomain, &*text(&cookie.domain));
        all.insert(NSHTTPCookiePath, &*text(&cookie.path));
        let end = NSDate::dateWithTimeIntervalSince1970(cookie.expires);
        all.insert(NSHTTPCookieExpires, &*end);
        if cookie.secure {
            all.insert(NSHTTPCookieSecure, yes);
        }
        if cookie.http_only {
            // Foundation knows this name without having published it.
            all.insert(ns_string!("HttpOnly"), yes);
        }
        let rule = cookie.same_site.map(|rule| match rule {
            SameSite::Lax => NSHTTPCookieSameSiteLax,
            SameSite::Strict => NSHTTPCookieSameSiteStrict,
        });
        if let Some(rule) = rule {
            all.insert(NSHTTPCookieSameSitePolicy, rule);
        }
        let made = NSHTTPCookie::cookieWithProperties(&all)?;
        // A cookie that lost a rule on the way would be open to scripts or to an
        // unencrypted connection.
        let same = made.isHTTPOnly() == cookie.http_only
            && made.isSecure() == cookie.secure
            && made.sameSitePolicy().as_deref() == rule
            && made.domain().to_string() == cookie.domain
            && made.path().to_string() == cookie.path
            // Foundation shortens a very long life, which is no harm.
            && (made.expiresDate())
                .is_some_and(|end| end.timeIntervalSince1970() < cookie.expires + 1.);
        same.then_some(made)
    }
}

/// The store of the container that this view belongs to.
fn store(view: &WebView) -> Retained<WKWebsiteDataStore> {
    unsafe { view.webview().configuration().websiteDataStore() }
}

/// Puts the cookies into this store. `done` hears how many WebKit took, and which
/// sites they are a sign-in for.
pub fn put(
    store: &Retained<WKWebsiteDataStore>,
    cookies: &[Cookie],
    done: impl FnOnce(usize, Vec<String>) + 'static,
) {
    let all = cookies.iter().filter_map(|c| Some((c, native(c)?)));
    let (taken, made): (Vec<_>, Vec<_>) = all.unzip();
    let (count, sites) = (made.len(), jar::sites(taken));
    if count == 0 {
        return done(0, sites);
    }
    // No view may be there to keep the store, so it stays until all of them are in.
    let whole = store.clone();
    let done = move || {
        drop(whole);
        done(count, sites);
    };
    let (left, done) = (Rc::new(Cell::new(count)), Rc::new(Cell::new(Some(done))));
    let store = unsafe { store.httpCookieStore() };
    for cookie in made {
        let (left, done) = (left.clone(), done.clone());
        let taken = RcBlock::new(move || {
            left.set(left.get() - 1);
            if let Some(done) = (left.get() == 0).then(|| done.take()).flatten() {
                done();
            }
        });
        unsafe { store.setCookie_completionHandler(&cookie, Some(&taken)) };
    }
}

impl Shell {
    /// Whether Safari has the page of this tab.
    pub(super) fn away(&self, id: TabId) -> bool {
        self.trip.as_ref().is_some_and(|t| t.tab == id)
            && (self.pages.get(&id))
                .is_some_and(|p| matches!(p.passkey, Passkey::Sent | Passkey::SentHome))
    }

    pub(super) fn end_trip(&mut self, id: TabId) -> Result<()> {
        self.trip.take_if(|t| t.tab == id);
        self.unsend(id)
    }

    /// Without a trip there is nothing to bring back, so no card may offer it.
    fn unsend(&mut self, id: TabId) -> Result<()> {
        if self.trip.as_ref().is_some_and(|t| t.tab == id) {
            return Ok(());
        }
        let sent = (self.pages.get(&id))
            .is_some_and(|p| matches!(p.passkey, Passkey::Sent | Passkey::SentHome));
        if sent {
            self.passkey(id, Passkey::Dismissed)?;
        }
        Ok(())
    }

    /// A window has one way back at a time. The last tab that went has it.
    pub(super) fn set_out(&mut self, trip: Option<Trip>) -> Result<()> {
        let last = std::mem::replace(&mut self.trip, trip);
        last.map_or(Ok(()), |last| self.unsend(last.tab))
    }

    /// The tab shows another document. On another site there is nothing to bring
    /// back to.
    pub(super) fn leave_trip(&mut self, id: TabId) -> Result<()> {
        let now = self.model.tab(id).and_then(|t| Url::parse(&t.url).ok());
        let site = now.as_ref().and_then(Site::of);
        self.trip
            .take_if(|t| t.tab == id && site.as_ref() != Some(&t.site));
        Ok(())
    }

    /// Safari's small window in front of floe if macOS has one, or else Safari.
    pub(super) fn hand_over(&mut self, id: TabId, target: &Url, sent: Passkey) -> Result<()> {
        let no = self.trip.as_ref().map_or(0, Trip::no);
        if self.stay_here() {
            return self.departed(id, no, sent);
        }
        platform::open_in_safari(target, &self.proxy, move |opened| {
            Event::Safari(id, no, if opened { sent } else { Passkey::Failed })
        });
        Ok(())
    }

    /// The sign-in in a small window of Safari, so that nobody leaves floe. Says
    /// whether macOS had one to give.
    fn stay_here(&mut self) -> bool {
        let Some(trip) = &mut self.trip else {
            return false;
        };
        let (no, proxy) = (trip.no, self.proxy.for_window(self.window.id()));
        trip.sheet = sheet::open(&self.window, &trip.target, move || {
            let _ = proxy.send_event(Event::Trip(no, Step::Shut));
        });
        trip.sheet.is_some()
    }

    pub(super) fn expire_trip(&mut self, now: Instant) {
        // An unloaded tab has no page to drop, but it can be closed all the same.
        let model = &self.model;
        self.trip.take_if(|t| model.tab(t.tab).is_none());
        let stuck = |t: &Trip| {
            t.busy
                .is_some_and(|b| now.saturating_duration_since(b) > PATIENCE)
        };
        if let Some(id) = self.trip.as_ref().filter(|t| stuck(t)).map(|t| t.tab) {
            // What still comes of it has the number of a trip that is over. Some of
            // it may be there by now, so nobody is told that nothing was copied.
            let _ = self.end_trip(id);
            let _ = self.tell(
                "That took too long. Look at the site again, or use a password or a code here.",
                10_000,
            );
        }
        let over = |t: &mut Trip| t.back.is_none() && t.until <= now;
        if let Some(trip) = self.trip.take_if(over) {
            if self
                .pages
                .get(&trip.tab)
                .is_some_and(|p| p.passkey == trip.sent)
            {
                let _ = self.passkey(trip.tab, Passkey::Dismissed);
            }
        }
    }

    /// The page asks for a passkey although its cookies just came from Safari.
    pub(super) fn stayed(&self, id: TabId, now: Instant) -> bool {
        let Some(last) = self.brought.as_ref().filter(|b| b.tab == id) else {
            return false;
        };
        let shown = self.model.tab(id).and_then(|t| Url::parse(&t.url).ok());
        now.saturating_duration_since(last.at) < FRESH
            && shown.as_ref().and_then(Site::of).as_ref() == Some(&last.site)
    }

    /// macOS has opened Safari for the trip with this number, or not. The number is
    /// zero where the site cannot come back.
    pub(super) fn departed(&mut self, id: TabId, no: u64, now: Passkey) -> Result<()> {
        // An answer for a trip that is over, or that another one has replaced since.
        let its = self.trip.as_ref().map(|t| t.no);
        let late = no != 0 && its != Some(no);
        if late && (now == Passkey::Failed || self.trip.as_ref().is_some_and(|t| t.tab == id)) {
            return Ok(());
        }
        if now == Passkey::Failed {
            self.end_trip(id)?;
            return self.passkey(id, now);
        }
        if let Some(trip) = self.trip.as_mut().filter(|t| t.tab == id) {
            trip.pill = offer::Pill::new(&self.proxy, id, trip.site.name(), self.dark);
            return self.passkey(id, now);
        }
        // Safari has it, but the tab has gone on or its site cannot come back.
        match self.pages.get(&id).map(|p| p.passkey) {
            Some(Passkey::Offered | Passkey::Failed) => self.passkey(id, Passkey::Dismissed),
            _ => Ok(()),
        }
    }

    /// Only a press on one of floe's own cards gets here.
    pub(super) fn bring(&mut self, id: TabId) -> Result<()> {
        if self.model.tab(id).is_none() {
            return self.end_trip(id);
        }
        let Some(trip) = (self.trip.as_mut()).filter(|t| t.tab == id && t.back.is_none()) else {
            return Ok(());
        };
        (trip.back, trip.pressed) = (Some(Instant::now()), Some(SystemTime::now()));
        (trip.pill, trip.sheet) = (None, None);
        // First of all somebody is back in floe, whatever comes of the rest.
        self.model.select(id);
        self.sync()?;
        platform::come_forward(&self.window);
        self.passkey(id, Passkey::Dismissed)?;
        self.fetch()
    }

    fn fetch(&mut self) -> Result<()> {
        let (Some(trip), Some(folder)) = (&mut self.trip, folder()) else {
            return self.keep("Safari’s sign-ins could not be found. Nothing was copied.");
        };
        trip.busy = Some(Instant::now());
        let (no, site) = (trip.no, trip.site.clone());
        let ready = trip.back.unwrap_or_else(Instant::now) + SETTLE;
        let (sender, window) = (self.proxy.sender.clone(), self.window.id());
        std::thread::Builder::new()
            .name("safari".into())
            .spawn(move || {
                std::thread::sleep(ready.saturating_duration_since(Instant::now()));
                let found = haul(&folder, Some(&site));
                let _ = sender.send_event((window, Event::Trip(no, Step::Haul(found))));
            })?;
        let site = self.trip.as_ref().map_or("", |t| t.site.name());
        self.tell(&format!("Bringing {site} back from Safari…"), 8000)
    }

    pub(super) fn returned(&mut self, no: u64, step: Step) -> Result<()> {
        // Nothing comes over into a window that is on its way out.
        if self.leaving.load(std::sync::atomic::Ordering::Relaxed) {
            return Ok(());
        }
        // Whoever closed it is in floe again, where the card in the page is enough.
        // It says nothing about the sign-in, so nothing is copied for it.
        if let (Step::Shut, Some(trip)) = (&step, &mut self.trip) {
            if trip.no == no {
                (trip.pill, trip.sheet) = (None, None);
            }
            return Ok(());
        }
        let Some(trip) = (self.trip.as_ref()).filter(|t| t.no == no && t.back.is_some()) else {
            return Ok(());
        };
        let (id, site) = (trip.tab, trip.site.name().to_owned());
        let recent = trip.pressed.is_some_and(recent);
        match step {
            Step::Shut => Ok(()),
            Step::Haul(Haul::Cookies(_)) if !recent => {
                self.keep("That took too long. Nothing was copied. You can try again.")
            }
            Step::Haul(Haul::Closed) => {
                // The card is there again, for whoever would rather not.
                let whole = trip.site.clone();
                if self.setup {
                    return self.keep("macOS keeps Safari’s sign-ins closed. Nothing was copied.");
                }
                self.stand_by()?;
                self.allow_for(id, &whole)
            }
            Step::Haul(Haul::Nothing) => {
                self.end_trip(id)?;
                self.tell(
                    "Safari’s sign-ins could not be read. Nothing was copied. Use a password or a code here.",
                    10_000,
                )
            }
            Step::Haul(Haul::Cookies(cookies)) if !cookies.is_empty() => {
                // The tab may have gone somewhere else since the press.
                self.leave_trip(id)?;
                let (Some(_), Some(page)) = (&self.trip, self.pages.get(&id)) else {
                    self.end_trip(id)?;
                    return self.tell("The tab has moved on. Nothing was copied.", 8000);
                };
                let proxy = self.proxy.for_window(self.window.id());
                put(&store(&page.view), &cookies, move |count, _| {
                    let _ = proxy.send_event(Event::Trip(no, Step::Landed(count)));
                });
                Ok(())
            }
            Step::Landed(0) => {
                self.end_trip(id)?;
                self.tell(
                    &format!("floe could not bring {site} over. Use a password or a code here."),
                    10_000,
                )
            }
            Step::Haul(Haul::Cookies(_)) => {
                self.end_trip(id)?;
                self.tell(
                    &format!(
                        "Safari has saved no sign-in for {site}. Use a password or a code here."
                    ),
                    10_000,
                )
            }
            Step::Landed(_) => self.land(),
        }
    }

    /// The import brought the sign-in of this tab over, once macOS let it.
    pub(super) fn land_for(&mut self, id: TabId) -> Result<()> {
        if !self.away(id) {
            return Ok(());
        }
        self.land()?;
        self.passkey(id, Passkey::Dismissed)
    }

    /// The cookies are there. Whether they are enough, only the site can say.
    fn land(&mut self) -> Result<()> {
        let Some(trip) = self.trip.take() else {
            return Ok(());
        };
        let id = trip.tab;
        self.tell(
            &format!(
                "What Safari has saved for {} is here now. If it still asks, use a password or a code here.",
                trip.site.name()
            ),
            10_000,
        )?;
        self.brought = Some(Brought {
            tab: id,
            site: trip.site,
            at: Instant::now(),
        });
        // A page that is not ready yet loads by itself as soon as it is.
        if let Some(page) = self.pages.get_mut(&id).filter(|p| p.ready) {
            page.restore = None;
            page.going = page.ready && page.occupied();
            page.view.load_url(trip.target.as_str())?;
        }
        self.render_page(id)
    }

    /// Nothing came of it, but Safari still has the sign-in and it can be tried
    /// again from the card in the page.
    fn keep(&mut self, why: &str) -> Result<()> {
        self.stand_by()?;
        self.tell(why, 10_000)
    }

    fn stand_by(&mut self) -> Result<()> {
        if let Some(trip) = &mut self.trip {
            (trip.back, trip.busy) = (None, None);
            let (id, sent) = (trip.tab, trip.sent);
            self.passkey(id, sent)?;
        }
        Ok(())
    }

    fn tell(&self, what: &str, hold: u32) -> Result<()> {
        #[cfg(test)]
        test::TOLD.set(what.into());
        if self.setup {
            return Ok(()); // the tour has words of its own
        }
        self.chrome
            .evaluate_script(&format!("window.notice({},{hold})", json!(what)))?;
        Ok(())
    }
}

#[cfg(test)]
pub mod test {
    use super::*;
    use std::cell::RefCell;

    thread_local! {
        /// Stands in for Safari's folder. No test ever goes near the real one.
        pub static FOLDER: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
        pub static TOLD: RefCell<String> = const { RefCell::new(String::new()) };
    }

    /// The card over Safari. Says whether there is one to press.
    pub fn press(shell: &Shell, go: bool) -> bool {
        let pill = shell.trip.as_ref().and_then(|t| t.pill.as_ref());
        pill.inspect(|p| p.press(go)).is_some()
    }

    pub fn take(folder: &Path, url: &str) -> Haul {
        haul(folder, Site::of(&Url::parse(url).unwrap()).as_ref())
    }

    pub fn give(view: &WebView, haul: &Haul, done: impl FnOnce(usize) + 'static) {
        match haul {
            Haul::Cookies(cookies) => put(&store(view), cookies, |count, _| done(count)),
            _ => panic!("nothing to give"),
        }
    }
}

/// Only the file itself, whatever its name points to, and only one of this user.
#[test]
fn what_is_not_a_cookie_file_of_this_user_is_not_read() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let there = dir.path().join(JAR);
    let look = || test::take(dir.path(), "http://localhost/");
    assert!(
        matches!(look(), Haul::Cookies(all) if all.is_empty()),
        "no file"
    );
    assert!(!closed(dir.path()), "a missing file is not a closed one");
    fs::write(&there, "SQLite format 3").unwrap();
    assert!(matches!(look(), Haul::Nothing), "another kind of file");
    fs::write(&there, b"cook\0\0\0\0").unwrap();
    assert!(matches!(look(), Haul::Cookies(all) if all.is_empty()));
    fs::set_permissions(&there, fs::Permissions::from_mode(0o0)).unwrap();
    assert!(matches!(look(), Haul::Closed), "a closed file");
    assert!(closed(dir.path()) && matches!(haul(dir.path(), None), Haul::Closed));
    let real = dir.path().join("real");
    fs::rename(&there, &real).unwrap();
    fs::set_permissions(&real, fs::Permissions::from_mode(0o600)).unwrap();
    std::os::unix::fs::symlink(&real, &there).unwrap();
    assert!(matches!(look(), Haul::Nothing), "a link");
    fs::remove_file(&there).unwrap();
    fs::create_dir(&there).unwrap();
    assert!(matches!(look(), Haul::Nothing), "a folder");
}
