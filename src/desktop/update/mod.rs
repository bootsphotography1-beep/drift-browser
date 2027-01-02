//! Updates, from the button to the next start. `floe::update` decides what is
//! trusted and what may happen next. This module has the threads, the folder and
//! the exchange of the app itself, which happens after the last window has closed.
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod native;
#[cfg(windows)]
#[path = "windows.rs"]
mod native;

use super::{preferences, Command, Event, Proxy, Result, Shell, Url};
use floe::update::{
    self,
    fetch::Source,
    flow::{Memory, Task},
    Flow, Offer, Phase, Reason, Version,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    cell::{Cell, RefCell},
    fs,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

#[cfg(windows)]
pub use native::finish_from_outside;

/// What floe remembers, sealed like the other files of the profile.
const FILE: &str = "update.json";
/// Where a new version waits. Everything in it can be lost at any time.
const FOLDER: &str = "updates";
/// Why the last exchange did not work, for the start after it.
const OUTCOME: &str = "outcome.json";

/// The first look waits until the window is there.
const FIRST: Duration = Duration::from_secs(8);
const EVERY: Duration = Duration::from_secs(4 * 60 * 60);
const AGAIN: Duration = Duration::from_secs(30 * 60);
/// How often the button hears of a running download.
const PACE: Duration = Duration::from_millis(100);

/// What the chrome can ask for. It never names a version, a file or an address.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    /// In the menu: what the button would do now, or look for an update.
    Menu,
    /// The button.
    Press,
    NextLaunch,
    /// Put the prompt or the note away.
    Later,
    /// The prompt can be seen.
    Shown,
    /// What is new, as GitHub has it.
    Notes,
}

pub enum News {
    Looked(update::Result<update::Manifest>),
    DifferentVersion(Version),
    Got(u64),
    Downloaded,
    Done(update::Result<native::Staged>),
}

pub struct Updates {
    flow: RefCell<Flow>,
    source: Source,
    file: Option<PathBuf>,
    folder: Option<PathBuf>,
    staged: RefCell<Option<native::Staged>>,
    next: Cell<Instant>,
    looking: Cell<bool>,
    /// Somebody waits for the answer of this check.
    asked: Cell<bool>,
}

#[derive(Serialize, Deserialize)]
struct Outcome {
    version: Version,
    reason: Reason,
}

impl Updates {
    pub fn load() -> Self {
        let source = Source::new();
        let mut file = preferences::path()
            .filter(|_| source.ready())
            .map(|p| p.with_file_name(FILE));
        let memory = match file.as_deref().map(load_memory) {
            Some(Ok(memory)) => memory,
            _ => {
                // Never replace an unreadable high-water mark with an empty one.
                file = None;
                Memory::default()
            }
        };
        let folder = file.as_ref().map(|p| p.with_file_name(FOLDER));
        let before = memory.clone();
        let broke = folder.as_deref().and_then(outcome);
        let flow = Flow::new(update::running(), memory, broke);
        let changed = *flow.memory() != before;
        let this = Self {
            flow: RefCell::new(flow),
            source,
            file,
            folder,
            staged: RefCell::default(),
            next: Cell::new(Instant::now() + FIRST),
            looking: Cell::new(false),
            asked: Cell::new(false),
        };
        if changed && this.file.is_some() {
            this.save(this.flow.borrow().memory());
        }
        this
    }

    fn ready(&self) -> bool {
        self.file.is_some() && self.source.ready()
    }

    fn save(&self, memory: &Memory) -> bool {
        let Some(path) = &self.file else { return false };
        let saved = serde_json::to_vec(memory)
            .map_err(std::io::Error::other)
            .and_then(|bytes| floe::profile::write(path, &bytes));
        if saved.is_err() {
            eprintln!("floe: the update state was not saved");
        }
        saved.is_ok()
    }

    /// Everything that the chrome draws, and nothing it could follow or open.
    pub fn state(&self) -> serde_json::Value {
        let flow = self.flow.borrow();
        let size = flow.offer().map_or(1, |o| o.file.size.max(1));
        let (phase, part, reason) = match flow.phase() {
            Phase::Idle => ("idle", 0., None),
            Phase::Available => ("available", 0., None),
            Phase::Downloading { got } => ("downloading", got as f64 / size as f64, None),
            Phase::Checking => ("checking", 1., None),
            Phase::Ready => ("ready", 1., None),
            Phase::Failed(reason) => ("failed", 0., Some(reason)),
        };
        json!({
            "phase": phase,
            "version": flow.offer().map(|o| o.version.to_string()),
            "part": part,
            "reason": reason,
            "prompt": flow.prompt(),
            "later": flow.later(),
            "updated": flow.fresh().then(|| flow.running().to_string()),
        })
    }

    #[cfg(target_os = "macos")]
    pub fn phase(&self) -> Phase {
        self.flow.borrow().phase()
    }

    fn look(&self, proxy: &Proxy) {
        if self.looking.replace(true) {
            return;
        }
        let (source, folder) = (self.source.clone(), self.folder.clone());
        let fresh = self.staged.borrow().is_none() && self.flow.borrow().settled();
        let tell = teller(proxy);
        thread::spawn(move || {
            // Whatever an earlier run has left. Nothing is used twice.
            if let Some(folder) = folder.filter(|_| fresh) {
                let _ = clear(&folder);
            }
            tell(News::Looked(source.latest()));
        });
    }

    fn download(&self, offer: Offer, proxy: &Proxy) {
        let (source, folder) = (self.source.clone(), self.folder.clone());
        let tell = teller(proxy);
        thread::spawn(move || {
            let done = bring(&source, folder.as_deref(), &offer, &tell);
            if done.is_err() {
                if let Some(folder) = &folder {
                    let _ = clear(folder);
                }
            }
            tell(News::Done(done));
        });
    }

    /// The last window is closed and the profile is free. Only what was checked
    /// goes in, and it is checked again on the way.
    pub fn leave(&self) {
        let (Some(leave), Some(staged), Some(folder)) = (
            self.flow.borrow().leave(),
            self.staged.borrow_mut().take(),
            self.folder.as_deref(),
        ) else {
            return;
        };
        if staged.offer != leave.offer {
            return;
        }
        if let Err(reason) = native::exchange(staged, folder, leave.reopen) {
            tell_next(folder, &leave.offer.version, reason);
            #[cfg(windows)]
            if leave.reopen {
                native::reopen();
            }
        }
    }
}

fn load_memory(path: &Path) -> std::io::Result<Memory> {
    match floe::profile::read(path, 64 * 1024) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(std::io::Error::other),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Memory::default()),
        Err(e) => Err(e),
    }
}

fn teller(proxy: &Proxy) -> impl Fn(News) + Send + 'static {
    let (sender, window) = (proxy.sender.clone(), proxy.target.get());
    move |news| {
        let _ = sender.send_event((window, Event::Update(news)));
    }
}

fn bring(
    source: &Source,
    folder: Option<&Path>,
    offer: &Offer,
    tell: &impl Fn(News),
) -> update::Result<native::Staged> {
    // Say so before anything is downloaded for nothing.
    let folder = folder.ok_or(Reason::Storage)?;
    floe::storage::directory(folder).map_err(|_| Reason::Storage)?;
    clear(folder).map_err(|_| Reason::Storage)?;
    let place = native::place(folder)?;
    let (list, signature) = source.list(&update::running(), offer, |v| {
        tell(News::DifferentVersion(v))
    })?;
    let path = folder.join(&offer.file.name);
    let mut last = Instant::now();
    source.download(offer, &path, |got| {
        if last.elapsed() >= PACE {
            last = Instant::now();
            tell(News::Got(got));
        }
    })?;
    tell(News::Downloaded);
    fs::write(folder.join(update::MANIFEST), list).map_err(|_| Reason::Storage)?;
    fs::write(folder.join(update::SIGNATURE), signature).map_err(|_| Reason::Storage)?;
    offer.current()?;
    native::prepare(place, folder, &path, offer)
}

/// Empty the folder, but never follow a link out of it.
fn clear(folder: &Path) -> std::io::Result<()> {
    let meta = match fs::symlink_metadata(folder) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        meta => meta?,
    };
    if floe::storage::linked(&meta) || !meta.is_dir() {
        return Err(std::io::Error::other("Expected a folder"));
    }
    native::unused(folder)?;
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let meta = fs::symlink_metadata(entry.path())?;
        if meta.is_dir() && !floe::storage::linked(&meta) {
            fs::remove_dir_all(entry.path())?;
        } else {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

fn tell_next(folder: &Path, version: &Version, reason: Reason) {
    let version = version.clone();
    if let Ok(bytes) = serde_json::to_vec(&Outcome { version, reason }) {
        let _ = fs::write(folder.join(OUTCOME), bytes);
    }
}

fn outcome(folder: &Path) -> Option<(Version, Reason)> {
    let path = folder.join(OUTCOME);
    let bytes = floe::storage::read(&path, 4096).ok()?;
    let _ = fs::remove_file(path);
    let Outcome { version, reason } = serde_json::from_slice(&bytes).ok()?;
    Some((version, reason))
}

/// Words for an answer that somebody waits for. `update.js` has the longer ones.
fn answer(reason: Reason) -> String {
    match reason {
        Reason::Expired => "This release has expired.".into(),
        Reason::Storage => "The update history could not be saved.".into(),
        Reason::Older => "No newer eligible release is available.".into(),
        Reason::Nothing => "There is no update for this computer yet.".into(),
        Reason::Offline => "floe couldn’t reach GitHub to look for updates.".into(),
        _ => "The latest release isn’t signed the way floe expects, so it was ignored.".into(),
    }
}

impl Shell {
    /// Called every few seconds. Nobody has to wait for what it starts.
    pub(super) fn look_for_update(&self) {
        let updates = &self.updates;
        let expired = {
            let flow = updates.flow.borrow();
            (flow.settled() || flow.phase() == Phase::Ready)
                && flow.offer().is_some_and(|offer| offer.current().is_err())
        };
        if expired {
            updates.flow.borrow_mut().disarm();
            updates.staged.borrow_mut().take();
            updates.next.set(Instant::now());
            let _ = self.show_update();
        }
        if updates.ready()
            && !self.setup
            && Instant::now() >= updates.next.get()
            && updates.flow.borrow().settled()
        {
            updates.look(&self.proxy);
        }
    }

    pub(super) fn show_update(&self) -> Result<()> {
        if self.heard {
            let state = self.updates.state();
            let script = format!("window.receiveUpdate({state})");
            self.chrome.evaluate_script(&script)?;
        }
        Ok(())
    }

    fn say(&self, words: &str) -> Result<()> {
        let script = format!("window.notice({},5000)", json!(words));
        self.chrome.evaluate_script(&script)?;
        Ok(())
    }

    pub(super) fn update_action(&mut self, action: Action) -> Result<()> {
        let updates = self.updates.clone();
        let task = match action {
            Action::Menu if updates.flow.borrow().phase() == Phase::Idle => {
                if !updates.ready() {
                    return self.say("This build of floe doesn’t update itself.");
                }
                updates.asked.set(true);
                updates.look(&self.proxy);
                return self.say("Looking for updates…");
            }
            Action::Menu | Action::Press => updates.flow.borrow_mut().press(),
            Action::NextLaunch => updates.flow.borrow_mut().postpone(),
            Action::Shown => updates.flow.borrow_mut().shown(),
            Action::Later => {
                updates.flow.borrow_mut().dismiss();
                None
            }
            Action::Notes => {
                let page = {
                    let flow = updates.flow.borrow();
                    update::notes(flow.offer().map_or(flow.running(), |o| &o.version))
                };
                self.tab_for(Url::parse(&page)?);
                return self.sync();
            }
        };
        match task {
            Some(Task::Confirm(offer, later)) => {
                // No Flow borrow across a native modal loop. Recheck the exact offer on return.
                if updates.looking.get() {
                    return self.say("An update check is in progress. Please try again shortly.");
                }
                if native::confirm(&offer) {
                    let approved = updates.flow.borrow_mut().approve(offer, later);
                    if let Some(offer) = approved {
                        updates.download(offer, &self.proxy);
                    }
                }
            }
            Some(Task::Save) => {
                updates.save(updates.flow.borrow().memory());
            }
            // The way Quit goes, so tabs, downloads and the profile are left in order.
            Some(Task::Restart) => {
                let _ = self.proxy.send_event(Event::Command(Command::Quit));
            }
            None => {}
        }
        self.show_update()
    }

    pub(super) fn update_news(&mut self, news: News) -> Result<()> {
        let updates = self.updates.clone();
        let mut flow = updates.flow.borrow_mut();
        match news {
            News::Looked(found) => {
                updates.looking.set(false);
                let asked = updates.asked.take();
                let wait = match found {
                    Err(Reason::Offline) => AGAIN,
                    _ => EVERY,
                };
                updates.next.set(Instant::now() + wait);
                let result = found.and_then(|list| {
                    let version = list.version()?;
                    let result = list.offer(flow.running(), update::manifest::TARGET);
                    let advanced = match &result {
                        Ok(offer) => flow.found(offer.clone()),
                        Err(_) => flow.observe(&version),
                    };
                    if advanced && !updates.save(flow.memory()) {
                        flow.disarm();
                        return Err(Reason::Storage);
                    }
                    result.and_then(|_| advanced.then_some(()).ok_or(Reason::Older))
                });
                if asked {
                    match result {
                        Ok(()) => self.say("A new version of floe is ready to download.")?,
                        Err(reason) => self.say(&answer(reason))?,
                    }
                }
            }
            News::DifferentVersion(version) => {
                if flow.observe(&version) {
                    updates.save(flow.memory());
                }
            }
            News::Got(got) => {
                if !flow.progress(got) {
                    return Ok(());
                }
            }
            News::Downloaded => flow.downloaded(),
            News::Done(Ok(staged)) => {
                if flow.offer() == Some(&staged.offer) && staged.offer.current().is_ok() {
                    *updates.staged.borrow_mut() = Some(staged);
                    flow.checked();
                } else {
                    flow.failed(Reason::Mismatch);
                }
            }
            News::Done(Err(reason)) => {
                super::trace(&format!("update failed: {reason:?}"));
                flow.failed(reason);
            }
        }
        drop(flow);
        self.show_update()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chrome_names_no_version_file_or_address() {
        for sent in ["menu", "press", "nextLaunch", "later", "shown", "notes"] {
            let sent = format!(r#"{{"update":"{sent}"}}"#);
            let Ok(Command::Update(_)) = serde_json::from_str(&sent) else {
                panic!("{sent}")
            };
            assert!(serde_json::from_str::<super::super::Observation>(&sent).is_err());
        }
        for sent in [
            r#"{"update":{"press":"0.9.0"}}"#,
            r#"{"update":{"notes":"https://example.org/"}}"#,
            r#"{"update":["press","C:/floe.exe"]}"#,
            r#"{"update":"install"}"#,
            r#""update""#,
        ] {
            assert!(serde_json::from_str::<Command>(sent).is_err(), "{sent}");
        }
    }

    #[test]
    fn review_chrome_alone_cannot_authorize_install_on_exit() {
        use super::super::{chrome_command, BLANK};
        use floe::update::manifest::File;

        for action in ["press", "nextLaunch", "menu"] {
            let mut flow = Flow::new(Version::new(1, 0, 0), Memory::default(), None);
            assert!(flow.found(Offer {
                version: Version::new(1, 1, 0),
                expires: u64::MAX,
                file: File::describe("windows-x64", "fixture.exe", &mut &b"fixture"[..]).unwrap(),
            }));
            let body = format!(r#"view:{{"update":"{action}"}}"#);
            assert!(chrome_command("https://example.org/", &body, "view").is_none());
            assert!(chrome_command(BLANK, &body, "different-view").is_none());
            if let Some(Command::Update(action)) = chrome_command(BLANK, &body, "view") {
                let requested = match action {
                    Action::NextLaunch => flow.postpone(),
                    Action::Press | Action::Menu => flow.press(),
                    _ => None,
                };
                assert!(matches!(requested, Some(Task::Confirm(_, _))));
                // Simulate successful verification, with no native confirmation.
                flow.downloaded();
                flow.checked();
            } else {
                panic!("valid chrome action rejected");
            }
            assert!(flow.leave().is_none(), "{action} armed an install");
        }
    }

    #[test]
    fn an_outcome_is_told_once() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(outcome(dir.path()), None);
        tell_next(dir.path(), &Version::new(0, 3, 0), Reason::Install);
        let told = Some((Version::new(0, 3, 0), Reason::Install));
        assert_eq!(outcome(dir.path()), told);
        assert_eq!(outcome(dir.path()), None);
        fs::write(dir.path().join(OUTCOME), "{").unwrap();
        assert_eq!(outcome(dir.path()), None);
    }

    #[test]
    fn the_folder_is_emptied_and_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        let (folder, other) = (dir.path().join("updates"), dir.path().join("keep"));
        clear(&folder).unwrap();
        for path in [&folder.join("old/deep"), &other] {
            fs::create_dir_all(path).unwrap();
            fs::write(path.join("file"), "x").unwrap();
        }
        clear(&folder).unwrap();
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
        assert!(other.join("file").exists());
        assert!(clear(&other.join("file")).is_err());
    }

    /// Windows shows it, and the exchange reads it to see that all went well.
    #[test]
    fn the_version_of_the_file_is_the_one_of_cargo() {
        let rc = include_str!("../../../assets/floe.rc");
        let version = env!("CARGO_PKG_VERSION");
        let commas = version.replace('.', ",");
        for line in [
            format!("FILEVERSION {commas},0"),
            format!("PRODUCTVERSION {commas},0"),
            format!("\"ProductVersion\", \"{version}\\0\""),
            format!("\"FileVersion\", \"{version}\\0\""),
        ] {
            assert!(rc.contains(&line), "{line} is not in assets/floe.rc");
        }
    }
}
