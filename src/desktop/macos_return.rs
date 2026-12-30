//! The way back from Safari. A passkey signs somebody in there, and this brings
//! the cookies of that one site to the tab that sent them.
//!
//! macOS has no better way. `ASWebAuthenticationSession` hands back an address
//! that the site has agreed on and no session, it opens the default browser and
//! not always Safari, and extensions of Safari cannot read HttpOnly cookies.
//!
//! What has to happen before anything is read:
//! - Somebody pressed **Sign in with Safari** for this tab, and then the button
//!   that brings the sign-in of that site back: on the card, or in the tour of
//!   floe (`guide`). No web page can do either.
//! - They chose Safari's cookie folder in the system's own dialog. macOS keeps
//!   it closed otherwise, and floe tries nothing else to get in.
//!
//! `floe::jar` then reads the cookies of that site and no other. They go into the
//! store of the container that the tab belongs to and are never written down,
//! logged or sent to a web view of floe.
use super::{guide, offer, platform, sheet, Event, Passkey, Result, Shell, TabId};
use block2::RcBlock;
use floe::jar::{self, Cookie, SameSite, Site};
use objc2::{rc::Retained, runtime::AnyObject, MainThreadMarker};
use objc2_foundation::{
    ns_string, NSDate, NSHTTPCookie, NSHTTPCookieDomain, NSHTTPCookieExpires, NSHTTPCookieName,
    NSHTTPCookiePath, NSHTTPCookieSameSiteLax, NSHTTPCookieSameSitePolicy,
    NSHTTPCookieSameSiteStrict, NSHTTPCookieSecure, NSHTTPCookieValue, NSMutableDictionary,
    NSString, NSURL,
};
use serde_json::json;
use std::{
    cell::Cell,
    fs,
    io::{ErrorKind, Read},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    rc::Rc,
    sync::atomic::{AtomicBool, Ordering},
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

/// The folder was opened to floe since it started. macOS decides how long that
/// lasts, so the next start asks again.
static OPENED: AtomicBool = AtomicBool::new(false);

pub enum Haul {
    Cookies(Vec<Cookie>),
    /// macOS keeps the folder closed.
    Closed,
    /// There is no such file, or it is not one that floe can read.
    Nothing,
}

pub enum Step {
    /// The small window of Safari has closed.
    Shut,
    /// What was chosen in the system's dialog.
    Folder(Option<PathBuf>),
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
            pill: None,
            sheet: None,
        })
    }

    pub fn no(&self) -> u64 {
        self.no
    }

    /// The tab it is for, and whether it is on its way back.
    pub fn whose(&self) -> (TabId, bool) {
        (self.tab, self.back.is_some())
    }

    /// Whether its cookies are being copied.
    pub fn busy(&self) -> bool {
        self.busy.is_some()
    }

    pub fn name(&self) -> &str {
        self.site.name()
    }

    /// What there is to offer over the page of this tab.
    pub fn offers(&self, id: TabId) -> Option<Passkey> {
        (self.tab == id && self.back.is_none()).then_some(self.sent)
    }
}

/// Where Safari has kept its cookies since it runs in a sandbox. Named profiles
/// of Safari have a folder of their own, which floe does not look for.
fn folder() -> Option<PathBuf> {
    #[cfg(test)]
    if true {
        return test::FOLDER.with_borrow(Clone::clone);
    }
    let home = PathBuf::from(std::env::var_os("HOME")?);
    Some(home.join("Library/Containers/com.apple.Safari/Data/Library/Cookies"))
}

/// Reads the file once, and keeps nothing of it but the cookies of this site.
fn haul(folder: &Path, site: &Site) -> Haul {
    let opened = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(folder.join(JAR));
    let file = match opened {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::PermissionDenied => return Haul::Closed,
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
    jar::read(&bytes, site, now).map_or(Haul::Nothing, Haul::Cookies)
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

/// Puts the cookies into the store of this view. `done` hears how many WebKit took.
fn put(view: &WebView, cookies: &[Cookie], done: impl FnOnce(usize) + 'static) {
    let made: Vec<_> = cookies.iter().filter_map(native).collect();
    let count = made.len();
    if count == 0 {
        return done(0);
    }
    let (left, done) = (Rc::new(Cell::new(count)), Rc::new(Cell::new(Some(done))));
    // The store of the container that this tab belongs to.
    let store = unsafe {
        let store = view.webview().configuration().websiteDataStore();
        store.httpCookieStore()
    };
    for cookie in made {
        let (left, done) = (left.clone(), done.clone());
        let taken = RcBlock::new(move || {
            left.set(left.get() - 1);
            if let Some(done) = (left.get() == 0).then(|| done.take()).flatten() {
                done(count);
            }
        });
        unsafe { store.setCookie_completionHandler(&cookie, Some(&taken)) };
    }
}

/// Asks for the folder in the system's own dialog, which is what opens it to floe.
fn ask_folder(window: &tao::window::Window, site: &Site, done: impl Fn(Option<PathBuf>) + 'static) {
    #[cfg(test)]
    if true {
        let _ = (window, site);
        test::ASKED.set(test::ASKED.get() + 1);
        done(test::CHOSEN.with_borrow(Clone::clone));
        return;
    }
    use objc2_app_kit::{NSModalResponseOK, NSOpenPanel, NSWindow};
    use tao::platform::macos::WindowExtMacOS;
    let Some(main) = MainThreadMarker::new() else {
        return done(None);
    };
    // The window outlives this call, and tao hands out its NSWindow.
    let Some(window) = (unsafe { window.ns_window().cast::<NSWindow>().as_ref() }) else {
        return done(None);
    };
    let panel = NSOpenPanel::openPanel(main);
    panel.setCanChooseFiles(false);
    panel.setCanChooseDirectories(true);
    panel.setAllowsMultipleSelection(false);
    panel.setCanCreateDirectories(false);
    panel.setPrompt(Some(&NSString::from_str("Allow")));
    panel.setMessage(Some(&NSString::from_str(&format!(
        "This is the right folder. Press Allow. floe takes only your {} sign-in.",
        site.name()
    ))));
    if let Some(folder) = folder() {
        panel.setDirectoryURL(Some(&NSURL::fileURLWithPath_isDirectory(
            &NSString::from_str(&folder.to_string_lossy()),
            true,
        )));
    }
    let asked = panel.clone();
    let answered = RcBlock::new(move |answer| {
        let chosen = (answer == NSModalResponseOK).then(|| asked.URL()).flatten();
        let path = chosen.and_then(|url| url.path());
        done(path.map(|path| PathBuf::from(path.to_string())));
    });
    panel.beginSheetModalForWindow_completionHandler(window, &answered);
}

/// Whether this is the folder floe asked for. The dialog may name it without the
/// links in its path.
fn same(chosen: &Path) -> bool {
    folder().is_some_and(|folder| {
        chosen == folder
            || matches!((chosen.canonicalize(), folder.canonicalize()), (Ok(a), Ok(b)) if a == b)
    })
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
        self.guide_lost()?;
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
        self.guide_lost()?;
        last.map_or(Ok(()), |last| self.unsend(last.tab))
    }

    /// The tab shows another document. On another site there is nothing to bring
    /// back to.
    pub(super) fn leave_trip(&mut self, id: TabId) -> Result<()> {
        // Under the tour nobody can take the tab elsewhere. It only waits there for
        // its cookies, and may be sent on by the site meanwhile.
        if self.guide_leads() && self.trip.as_ref().is_some_and(Trip::busy) {
            return Ok(());
        }
        let now = self.model.tab(id).and_then(|t| Url::parse(&t.url).ok());
        let site = now.as_ref().and_then(Site::of);
        self.trip
            .take_if(|t| t.tab == id && site.as_ref() != Some(&t.site));
        self.guide_lost()
    }

    /// The sign-in in a small window of Safari, so that nobody leaves floe. Says
    /// whether macOS had one to give.
    pub(super) fn stay_here(&mut self) -> bool {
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
            self.guide_minds();
            let _ = self.guide_ends("unread");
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
        let _ = self.guide_lost();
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
            if self.guide_leads() && its == Some(no) {
                self.guide_ends("failed")?;
            }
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
        trip.back = Some(Instant::now());
        (trip.pill, trip.sheet) = (None, None);
        self.guide_minds();
        // First of all somebody is back in floe, whatever comes of the rest.
        self.model.select(id);
        self.sync()?;
        platform::come_forward(&self.window);
        self.passkey(id, Passkey::Dismissed)?;
        if OPENED.load(Ordering::Relaxed) {
            if self.guide_leads() {
                self.guide_says("busy")?;
            }
            return self.fetch();
        }
        if self.guide_leads() {
            // The tour shows what comes first, and asks for it then.
            return self.guide_says("folder");
        }
        self.ask_for_it()
    }

    /// The system's dialog, for the trip that is on its way back.
    fn ask_for_it(&self) -> Result<()> {
        let proxy = self.proxy.for_window(self.window.id());
        if let Some(trip) = &self.trip {
            let no = trip.no;
            ask_folder(&self.window, &trip.site, move |chosen| {
                let _ = proxy.send_event(Event::Trip(no, Step::Folder(chosen)));
            });
        }
        Ok(())
    }

    /// From the tour, also after the dialog was closed or another folder chosen.
    pub(super) fn ask_again(&mut self) -> Result<()> {
        if let Some(trip) = &mut self.trip {
            trip.back.get_or_insert_with(Instant::now);
        }
        self.ask_for_it()
    }

    fn fetch(&mut self) -> Result<()> {
        let (Some(trip), Some(folder)) = (&mut self.trip, folder()) else {
            self.keep("Safari’s sign-ins could not be found. Nothing was copied.")?;
            return self.guide_ends("unread");
        };
        trip.busy = Some(Instant::now());
        let (no, site) = (trip.no, trip.site.clone());
        let ready = trip.back.unwrap_or_else(Instant::now) + SETTLE;
        let (sender, window) = (self.proxy.sender.clone(), self.window.id());
        std::thread::Builder::new()
            .name("safari".into())
            .spawn(move || {
                std::thread::sleep(ready.saturating_duration_since(Instant::now()));
                let found = haul(&folder, &site);
                let _ = sender.send_event((window, Event::Trip(no, Step::Haul(found))));
            })?;
        let site = self.trip.as_ref().map_or("", |t| t.site.name());
        self.tell(&format!("Bringing {site} back from Safari…"), 8000)
    }

    pub(super) fn returned(&mut self, no: u64, step: Step) -> Result<()> {
        self.guide_minds();
        // Whoever closed it is in floe again, where the card in the page is enough.
        // It says nothing about the sign-in, so nothing is copied for it.
        if let (Step::Shut, Some(trip)) = (&step, &mut self.trip) {
            if trip.no == no {
                (trip.pill, trip.sheet) = (None, None);
                if self.guide_leads() {
                    self.guide_says("shut")?;
                }
            }
            return Ok(());
        }
        let Some(trip) = (self.trip.as_ref()).filter(|t| t.no == no && t.back.is_some()) else {
            return Ok(());
        };
        let (id, site) = (trip.tab, trip.site.name().to_owned());
        let right = matches!(&step, Step::Folder(Some(chosen)) if same(chosen));
        let (word, last) = guide::word(&step, right);
        if !self.guide_leads() {
            return self.take_step(id, &site, no, step);
        }
        if last {
            self.guide_lets_go();
        }
        let arrives = matches!(&step, Step::Haul(Haul::Cookies(all)) if !all.is_empty());
        let page = if arrives { self.guide_page(id) } else { Ok(()) };
        if page
            .and_then(|()| self.take_step(id, &site, no, step))
            .is_err()
        {
            // Whatever it was, nobody is left waiting for it. A sign-in that is here
            // is here, also if the page could not be loaded again.
            self.guide_lets_go();
            self.end_trip(id)?;
            return self.guide_says_of(if word == "done" { word } else { "unread" }, &site);
        }
        // A trip that ended on the way has been called off already.
        if last || self.guide_leads() {
            self.guide_says_of(word, &site)?;
        }
        Ok(())
    }

    fn take_step(&mut self, id: TabId, site: &str, no: u64, step: Step) -> Result<()> {
        match step {
            Step::Shut => Ok(()),
            Step::Folder(None) => {
                self.keep("Nothing was copied. The sign-in stays in Safari until you allow it.")
            }
            Step::Folder(Some(chosen)) if !same(&chosen) => {
                self.keep("That is not Safari’s folder. Nothing was copied.")
            }
            Step::Folder(_) => self.fetch(),
            Step::Haul(Haul::Closed) => {
                OPENED.store(false, Ordering::Relaxed);
                self.keep(&format!(
                    "macOS kept Safari’s folder closed, so {site} is not signed in here. Use a password or a code."
                ))
            }
            Step::Haul(Haul::Nothing) => {
                self.end_trip(id)?;
                self.tell(
                    "Safari’s sign-ins could not be read. Nothing was copied. Use a password or a code here.",
                    10_000,
                )
            }
            Step::Haul(Haul::Cookies(cookies)) if !cookies.is_empty() => {
                OPENED.store(true, Ordering::Relaxed);
                // The tab may have gone somewhere else since the press.
                self.leave_trip(id)?;
                let (Some(_), Some(page)) = (&self.trip, self.pages.get(&id)) else {
                    self.end_trip(id)?;
                    return self.tell("The tab has moved on. Nothing was copied.", 8000);
                };
                let proxy = self.proxy.for_window(self.window.id());
                put(&page.view, &cookies, move |count| {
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
                OPENED.store(true, Ordering::Relaxed);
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
        self.guide_landed(id);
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
        if let Some(trip) = &mut self.trip {
            (trip.back, trip.busy) = (None, None);
            let (id, sent) = (trip.tab, trip.sent);
            self.passkey(id, sent)?;
        }
        self.tell(why, 10_000)
    }

    fn tell(&self, what: &str, hold: u32) -> Result<()> {
        #[cfg(test)]
        test::TOLD.set(what.into());
        if self.guide_speaks() {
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
        /// What somebody chooses in the system's dialog.
        pub static CHOSEN: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
        pub static ASKED: Cell<usize> = const { Cell::new(0) };
        pub static TOLD: RefCell<String> = const { RefCell::new(String::new()) };
    }

    pub fn forget() {
        OPENED.store(false, Ordering::Relaxed);
    }

    /// The card over Safari. Says whether there is one to press.
    pub fn press(shell: &Shell, go: bool) -> bool {
        let pill = shell.trip.as_ref().and_then(|t| t.pill.as_ref());
        pill.inspect(|p| p.press(go)).is_some()
    }

    pub fn take(folder: &Path, url: &str) -> Haul {
        haul(folder, &Site::of(&Url::parse(url).unwrap()).unwrap())
    }

    pub fn give(view: &WebView, haul: &Haul, done: impl FnOnce(usize) + 'static) {
        match haul {
            Haul::Cookies(cookies) => put(view, cookies, done),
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
    assert!(matches!(look(), Haul::Nothing), "no file");
    fs::write(&there, "SQLite format 3").unwrap();
    assert!(matches!(look(), Haul::Nothing), "another kind of file");
    fs::write(&there, b"cook\0\0\0\0").unwrap();
    assert!(matches!(look(), Haul::Cookies(all) if all.is_empty()));
    fs::set_permissions(&there, fs::Permissions::from_mode(0o0)).unwrap();
    assert!(matches!(look(), Haul::Closed), "a closed file");
    let real = dir.path().join("real");
    fs::rename(&there, &real).unwrap();
    fs::set_permissions(&real, fs::Permissions::from_mode(0o600)).unwrap();
    std::os::unix::fs::symlink(&real, &there).unwrap();
    assert!(matches!(look(), Haul::Nothing), "a link");
    fs::remove_file(&there).unwrap();
    fs::create_dir(&there).unwrap();
    assert!(matches!(look(), Haul::Nothing), "a folder");
}
