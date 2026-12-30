//! **Import from Safari.** One press, and the sign-ins of Safari are in floe.
//!
//! macOS keeps Safari's file closed to other apps. Somebody opens it once, with
//! the floe switch under Privacy & Security → Full Disk Access. If it is closed,
//! the tour says so on one screen (`tour.js`), opens System Settings, and floe
//! looks once a second whether the switch is on. It finishes by itself then.
//!
//! Nothing here happens without a press in floe's own interface, which no web page
//! can reach. `macos_return.rs` opens the file, only to read it, and `floe::jar`
//! reads it in memory. What it finds goes into the store of the container that was
//! in front, and nowhere else. The interface hears a word, how many sites there
//! are and the names of three. The names are not kept, and nothing is logged.
use super::{
    platform, preferences,
    trip::{self, Haul},
    Event, Result, Shell, TabId,
};
use floe::{
    jar::Site,
    waiting::{counts, Job, Note, Pause, FILE_NAME},
};
use serde::Deserialize;
use serde_json::json;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// How often floe looks whether the switch is on.
const PACE: Duration = Duration::from_millis(if cfg!(test) { 50 } else { 1000 });
/// Nobody waits longer than this for a copy that takes seconds.
const STUCK: Duration = Duration::from_secs(120);
/// So many sites are named. The others are counted.
const NAMED: usize = 3;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Ask {
    /// The one button.
    Import,
    /// Open System Settings, and wait for the switch.
    Allow,
    /// They would rather not.
    Stop,
}

pub enum Step {
    /// macOS lets floe in now.
    Open,
    /// The switch was not turned on for a long time.
    Late,
    Haul(Haul),
    /// So many cookies are in the store, of these sites.
    Landed(usize, Vec<String>),
}

#[derive(Default)]
pub struct Import {
    /// An answer with another number is about an import that is over.
    no: u64,
    job: Option<Job>,
    /// The tab whose card asked for one site.
    tab: Option<TabId>,
    /// The one site that did not come over. **Try again** means that site, and never
    /// all of them.
    again: Option<(Job, Option<TabId>)>,
    /// Since when it is being copied.
    since: Option<Instant>,
    /// The same by the clock on the wall, which goes on while the Mac sleeps.
    begun: Option<SystemTime>,
    watch: Option<Watch>,
    /// When somebody went to System Settings, in seconds since 1970. Opening floe
    /// again does not start this afresh.
    left: u64,
    /// The screen was opened from Settings or a card, without the rest of the tour.
    alone: bool,
    imported: bool,
}

/// Looks for the switch until it is dropped.
struct Watch(Arc<AtomicBool>);

impl Drop for Watch {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

fn file() -> Option<PathBuf> {
    // A test keeps nothing.
    if cfg!(test) {
        return None;
    }
    Some(preferences::path()?.with_file_name(FILE_NAME))
}

fn today() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |d| d.as_secs())
}

impl Import {
    /// Also what somebody was doing when macOS closed floe to turn the switch on.
    pub fn load() -> Self {
        let note = file().map(|path| Note::load(&path, today()));
        Self::from(note.unwrap_or_default())
    }

    fn from(note: Note) -> Self {
        let mut own = Self {
            imported: note.imported,
            ..Self::default()
        };
        if let Some(pause) = note.pause {
            (own.alone, own.left) = (pause.alone, pause.since);
            own.job = Some(pause.job);
        }
        own
    }

    /// Somebody has been sent to System Settings and is expected back.
    pub fn waits(&self) -> bool {
        self.job.is_some() && self.since.is_none()
    }

    /// What the interface needs to know to draw itself.
    pub fn state(&self) -> serde_json::Value {
        json!({ "alone": self.alone, "imported": self.imported, "waits": self.watch.is_some() })
    }

    /// Losing the note means pressing the button once more, and no more than that. One
    /// that was called off must not stay, though.
    fn keep(&self, pause: Option<Pause>) {
        let note = Note {
            imported: self.imported,
            pause,
        };
        if let Some(path) = file() {
            if note.replace(&path).is_err() {
                eprintln!("floe: the state of the import was not saved");
            }
        }
    }

    /// It is over. What still comes of it has the number of another one.
    fn end(&mut self) {
        let waited = self.watch.take().is_some();
        self.no += 1;
        (self.job, self.tab, self.since, self.begun) = (None, None, None, None);
        if waited {
            self.keep(None);
        }
    }
}

impl Shell {
    /// The first time the interface is there. An import that macOS interrupted goes on.
    pub(super) fn resume_import(&mut self) -> Result<()> {
        if !self.safari.waits() {
            return Ok(());
        }
        self.setup = true;
        self.watch_safari()
    }

    pub(super) fn import_from_safari(&mut self, ask: Ask) -> Result<()> {
        if self.leaving.load(Ordering::Relaxed) {
            return Ok(());
        }
        match ask {
            // One at a time.
            Ask::Import if self.safari.since.is_some() => Ok(()),
            Ask::Import if self.setup && self.safari.again.is_some() => {
                let (job, tab) = self.safari.again.take().ok_or("Nothing to try again")?;
                self.safari.tab = tab;
                self.copy_from_safari(job)
            }
            Ask::Import => {
                let here = self.model.current();
                let job = Job {
                    workspace: here.id,
                    profile: here.profile,
                    site: None,
                };
                self.safari.tab = None;
                self.copy_from_safari(job)
            }
            Ask::Allow if self.setup && self.safari.waits() => {
                let job = self.safari.job.clone();
                self.safari.left = today();
                // The switch may be on by now, long after floe stopped looking.
                match (job, trip::folder()) {
                    (Some(job), Some(folder)) if !trip::closed(&folder) => {
                        self.copy_from_safari(job)
                    }
                    _ => {
                        platform::open_disk_access();
                        self.watch_safari()
                    }
                }
            }
            Ask::Allow => Ok(()),
            Ask::Stop => self.call_off(),
        }
    }

    /// The card of one site found the file closed. The same screen explains it, and
    /// only that site comes over.
    pub(super) fn allow_for(&mut self, id: TabId, site: &Site) -> Result<()> {
        let home = |w: &&floe::model::Workspace| w.tabs.iter().any(|t| t.id == id);
        let Some(home) = self.model.workspaces.iter().find(home) else {
            return Ok(());
        };
        let (workspace, profile) = (home.id, home.profile);
        self.safari.end();
        self.safari.tab = Some(id);
        self.safari.job = Some(Job {
            workspace,
            profile,
            site: Some(site.name().to_owned()),
        });
        self.closed_to_floe()
    }

    /// The tour is over, or this one screen of it, or the window.
    pub(super) fn leave_import(&mut self) {
        let _ = self.call_off();
        (self.safari.alone, self.safari.again) = (false, None);
    }

    /// Nothing more comes of it, so nobody has to be kept waiting for the rest.
    fn call_off(&mut self) -> Result<()> {
        let busy = self.safari.since.is_some();
        self.safari.end();
        if busy {
            return self.import_says("over", json!({}));
        }
        Ok(())
    }

    pub(super) fn import_alone(&self) -> bool {
        self.safari.alone
    }

    /// A copy that never ends.
    pub(super) fn expire_import(&mut self, now: Instant) {
        let since = self.safari.since;
        if since.is_some_and(|s| now.saturating_duration_since(s) > STUCK) {
            let _ = self.import_ends("unread");
        }
    }

    /// Reads the file on a thread of its own, for as long as that takes.
    fn copy_from_safari(&mut self, job: Job) -> Result<()> {
        let site = job.site.as_deref().map(Site::named);
        let (Some(folder), false) = (trip::folder(), matches!(site, Some(None))) else {
            return self.import_ends("unread");
        };
        let tab = self.safari.tab;
        self.safari.end();
        let own = &mut self.safari;
        (own.job, own.tab, own.since) = (Some(job), tab, Some(Instant::now()));
        own.begun = Some(SystemTime::now());
        let no = own.no;
        let (sender, window) = (self.proxy.sender.clone(), self.window.id());
        std::thread::Builder::new()
            .name("safari".into())
            .spawn(move || {
                let found = trip::haul(&folder, site.flatten().as_ref());
                let _ = sender.send_event((window, Event::FromSafari(no, Step::Haul(found))));
            })?;
        self.import_says("busy", json!({}))
    }

    /// Only tries to open the file, until macOS lets floe.
    fn watch_safari(&mut self) -> Result<()> {
        let Some(folder) = trip::folder() else {
            return self.import_ends("unread");
        };
        let stop = Arc::new(AtomicBool::new(false));
        let own = &mut self.safari;
        own.watch = Some(Watch(stop.clone()));
        // The last one may have sent its answer already. It is not about this press.
        own.no += 1;
        let pause = own.job.clone().map(|job| Pause {
            since: own.left,
            alone: own.alone,
            job,
        });
        own.keep(pause);
        let no = own.no;
        let left = own.left;
        let (sender, window) = (self.proxy.sender.clone(), self.window.id());
        std::thread::Builder::new()
            .name("safari access".into())
            .spawn(move || {
                let step = loop {
                    if stop.load(Ordering::Acquire) {
                        return;
                    }
                    // First of all, or a Mac that wakes up after hours would import.
                    if !counts(left, today()) {
                        break Step::Late;
                    }
                    if !trip::closed(&folder) {
                        break Step::Open;
                    }
                    std::thread::sleep(PACE);
                };
                let _ = sender.send_event((window, Event::FromSafari(no, step)));
            })?;
        self.import_says("waiting", json!({}))
    }

    pub(super) fn import_step(&mut self, no: u64, step: Step) -> Result<()> {
        let Some(job) = (self.safari.job.clone()).filter(|_| self.safari.no == no) else {
            return Ok(());
        };
        // The window is on its way out, so nobody sees what would come of it.
        if self.leaving.load(Ordering::Relaxed) {
            return Ok(());
        }
        // The answer may have waited longer than the press counts.
        let step = match step {
            Step::Open if !counts(self.safari.left, today()) => Step::Late,
            step => step,
        };
        match step {
            Step::Open => {
                platform::ask_attention(&self.window);
                self.copy_from_safari(job)
            }
            Step::Late | Step::Haul(Haul::Closed) => {
                let own = &mut self.safari;
                let waited = own.watch.take().is_some();
                own.since = None;
                if waited {
                    own.keep(None);
                }
                self.closed_to_floe()
            }
            Step::Haul(Haul::Nothing) => self.import_ends("unread"),
            // The Mac slept in the middle of it. The press is too long ago by now.
            Step::Haul(Haul::Cookies(_)) if !self.safari.begun.is_some_and(trip::recent) => {
                self.import_ends("unread")
            }
            Step::Haul(Haul::Cookies(all)) if all.is_empty() => self.import_ends("none"),
            Step::Haul(Haul::Cookies(all)) => {
                // The card was for the page in that tab. It may show another by now.
                let gone = self.safari.tab.is_some_and(|id| !self.away(id));
                let into = (self.model.workspaces.iter())
                    .find(|w| w.id == job.workspace && w.profile == job.profile)
                    .filter(|w| self.clearing.as_ref().is_none_or(|c| c.workspace != w.id))
                    .filter(|w| w.profile.is_none() || platform::containers(&self.chrome))
                    .and_then(|w| platform::store(w.profile));
                let Some(store) = into.filter(|_| !gone) else {
                    return self.import_ends("unread");
                };
                let proxy = self.proxy.for_window(self.window.id());
                trip::put(&store, &all, move |count, sites| {
                    let _ = proxy.send_event(Event::FromSafari(no, Step::Landed(count, sites)));
                });
                Ok(())
            }
            Step::Landed(0, _) => self.import_ends("unread"),
            Step::Landed(_, sites) => {
                // One site may be signed in without a cookie that scripts cannot see.
                let sites = job.site.clone().map_or(sites, |site| vec![site]);
                if sites.is_empty() {
                    return self.import_ends("none");
                }
                let tab = self.safari.tab;
                self.safari.imported = true;
                self.safari.end();
                self.safari.keep(None);
                let names = &sites[..sites.len().min(NAMED)];
                // Which of them it went to only matters where there are several.
                let into = (self.model.workspaces.iter())
                    .find(|w| w.id == job.workspace && self.model.workspaces.len() > 1)
                    .map(|w| w.name.as_str());
                self.import_says(
                    "done",
                    json!({ "count": sites.len(), "names": names, "into": into }),
                )?;
                match tab {
                    Some(id) => self.land_for(id),
                    None => Ok(()),
                }
            }
        }
    }

    /// The one screen that says why, and what to press.
    fn closed_to_floe(&mut self) -> Result<()> {
        if !self.setup {
            self.setup = true;
            self.safari.alone = true;
            self.sync()?;
        }
        self.import_says("closed", json!({}))
    }

    fn import_ends(&mut self, word: &str) -> Result<()> {
        let one = (self.safari.job.take()).filter(|job| job.site.is_some());
        let site = one.as_ref().and_then(|job| job.site.clone());
        self.safari.again = one.map(|job| (job, self.safari.tab));
        self.safari.end();
        self.import_says(word, json!({ "site": site }))
    }

    fn import_says(&self, word: &str, more: serde_json::Value) -> Result<()> {
        #[cfg(test)]
        test::SAID.with_borrow_mut(|all| all.push(format!("{word} {more}")));
        self.chrome
            .evaluate_script(&format!("window.safariImport('{word}',{more})"))?;
        Ok(())
    }
}

#[cfg(test)]
pub mod test {
    use super::*;

    thread_local! {
        /// Everything the interface was told.
        pub static SAID: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    /// As if the Mac had slept for an hour since the copy began.
    pub fn slept(shell: &mut Shell) {
        shell.safari.begun = Some(SystemTime::now() - Duration::from_secs(3600));
    }

    /// What a watcher says that was replaced before anybody heard it.
    pub fn late(shell: &mut Shell, no: u64) {
        shell.import_step(no, Step::Late).unwrap();
    }

    pub fn number(shell: &Shell) -> u64 {
        shell.safari.no
    }

    /// As if macOS had closed floe that many seconds after the press and opened it again.
    pub fn reopened(shell: &mut Shell, site: Option<&str>, after: u64) {
        let job = Job {
            workspace: shell.model.current().id,
            profile: shell.model.current().profile,
            site: site.map(Into::into),
        };
        shell.safari = Import::from(Note {
            imported: false,
            pause: Some(Pause {
                since: today() - after,
                alone: true,
                job,
            }),
        });
        shell.setup = false;
    }
}
