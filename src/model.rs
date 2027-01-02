//! Tab/workspace model for floe v0.
//!
//! Pure data and logic: `std` plus `serde` (persistence) and `uuid` (one
//! random profile id per added workspace), no I/O, no `unsafe`, no clocks.
//! Tab and workspace ids stay deterministic — the same call sequence always
//! yields the same ids; only a new workspace's profile id is random. The
//! desktop host owns rendering and webview lifecycle; this module owns
//! identity, focus and pane geometry.
//!
//! # Invariants (preserved by every method)
//!
//! - `Browser.workspaces` is never empty and `Browser.current` always names
//!   one of its workspaces.
//! - Every workspace holds at least one tab.
//! - `Workspace.active` always names a tab in the same workspace.
//! - A split holds 2–4 distinct tabs of its workspace, and a tab is in at most
//!   one split. The visible panes are the split that holds the active tab, or
//!   that tab alone. Looking at another tab therefore never takes a split apart.
//! - Moving focus among visible panes leaves their positions unchanged.
//! - A tab in a folder is pinned exactly when its folder is. Folder ids come from
//!   the same counter as tab ids.
//! - A tab has a [`Home`] exactly when it is pinned. Only pinning sets where that
//!   is. The page of the tab can go anywhere without changing it.
//! - Tab ids are unique across all workspaces and never reused; the
//!   `next_*_id` counters always exceed every live id.
//! - Every workspace color is one of [`COLORS`]; profile ids are unique and
//!   exactly one workspace — Personal — has `profile: None`.
//! - [`Browser::remove_workspace`] never removes Personal or the last
//!   remaining workspace.

use crate::layout::{self, Shape};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const MAX_PANES: usize = 4;

/// Container colors, in the order a new container takes them (spec §6:
/// "A new container takes the first unused one"). Personal uses the
/// first, indigo. The host maps each name to its `--box-*` token, which
/// follows the active theme; the name itself never changes.
pub const COLORS: [&str; 8] = [
    "indigo", "sky", "teal", "moss", "amber", "rust", "rose", "plum",
];

/// The three starter tabs of [`Browser::first_run`], as `(title, url)`
/// (spec §8). The same three appear as tiles on the start page.
pub const STARTER_TABS: [(&str, &str); 3] = [
    ("Google", "https://www.google.com/"),
    ("Wikipedia", "https://www.wikipedia.org/"),
    ("YouTube", "https://www.youtube.com/"),
];

/// Identifier of a tab, unique across all workspaces.
pub type TabId = u64;
/// Identifier of a workspace.
pub type WorkspaceId = u64;
/// Identifier of a folder. No tab has the same one.
pub type FolderId = u64;

/// What a folder is called until it gets a name.
pub const FOLDER: &str = "New Folder";

/// A row's destination. Only the grid, Saved, and pinned folders survive close.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TabHome {
    Regular,
    Grid,
    Saved,
    Folder(FolderId),
}

impl From<Option<FolderId>> for TabHome {
    fn from(folder: Option<FolderId>) -> Self {
        folder.map_or(Self::Regular, Self::Folder)
    }
}

/// Where a tab was when it was pinned. Closing the pin takes it back there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Home {
    pub title: String,
    pub url: String,
}

/// A single tab.
///
/// `title` is a placeholder derived from the URL at creation time (see
/// [`Browser::new_tab`]); the host overwrites it with the real page title
/// through [`Browser::tab_mut`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tab {
    pub id: TabId,
    pub title: String,
    pub url: String,
    pub pinned: bool,
    /// Full-width Saved row. Older standalone pins stay in the icon grid.
    #[serde(default)]
    pub saved: bool,
    /// The folder it lies in, one of its workspace.
    #[serde(default)]
    pub folder: Option<FolderId>,
    /// `url` is where the page is now. Pins from before this have none until
    /// [`Browser::upgrade`].
    #[serde(default)]
    pub home: Option<Home>,
}

impl Tab {
    /// The only way in and out of a pin. One that is a pin already keeps its home.
    fn pin(&mut self, pinned: bool) {
        self.pinned = pinned;
        self.home = pinned.then(|| self.home.take().unwrap_or_else(|| self.here()));
    }

    fn here(&self) -> Home {
        Home {
            title: self.title.clone(),
            url: self.url.clone(),
        }
    }

    /// What outlasts the page: the home of a pin. While it is there, its page
    /// knows the title best.
    pub fn kept(&self) -> Home {
        match &self.home {
            Some(home) if home.url != self.url => home.clone(),
            _ => self.here(),
        }
    }

    fn go_home(&mut self) {
        let home = self.kept();
        (self.title, self.url) = (home.title.clone(), home.url.clone());
        self.home = Some(home);
    }

    /// The page at `url` has loaded. A home without https that turns out to have
    /// it is never asked for without it again. It stays the same address.
    pub fn arrived(&mut self) {
        let Some(home) = &mut self.home else {
            return;
        };
        let bare = home.url.strip_prefix("http:");
        if bare.is_some() && bare == self.url.strip_prefix("https:") {
            home.url.clone_from(&self.url);
        }
        if home.url == self.url {
            home.title.clone_from(&self.title);
        }
    }

    /// Where it lies now.
    fn place(&self) -> TabHome {
        match self.folder {
            Some(id) => TabHome::Folder(id),
            None if self.saved => TabHome::Saved,
            None if self.pinned => TabHome::Grid,
            None => TabHome::Regular,
        }
    }

    pub fn is_grid_pin(&self) -> bool {
        self.pinned && !self.saved && self.folder.is_none()
    }
}

/// A named place for tabs in the list. A pinned one stays in the pinned section,
/// with or without tabs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Folder {
    pub id: FolderId,
    pub name: String,
    pub pinned: bool,
    pub open: bool,
}

/// What [`Browser::restore_folder`] needs to undo a deletion. Kept in memory only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemovedFolder {
    pub folder: Folder,
    index: usize,
    tabs: Vec<RemovedRow>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RemovedRow {
    id: TabId,
    /// Where the deletion put it. Moved since then, it stays there.
    left: TabHome,
    /// The home of a second pin to the same address, which gave up its pin.
    home: Option<Home>,
}

impl RemovedFolder {
    /// The homes it remembers, for the host to clean like those of closed tabs.
    pub fn homes_mut(&mut self) -> impl Iterator<Item = &mut Home> {
        self.tabs.iter_mut().filter_map(|row| row.home.as_mut())
    }
}

/// Tabs that share the window, in the order of the cells their shape gives them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Split {
    pub panes: Vec<TabId>,
    pub shape: Shape,
}

/// Persistent record of a pinned tab inside a container.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedPin {
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub saved: bool,
    /// Which of the saved folders it lies in.
    #[serde(default)]
    pub folder: Option<usize>,
}

/// Persistent record of a pinned folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedFolder {
    pub name: String,
    pub open: bool,
}

/// Persistent pins belonging to one container, keyed by its profile
/// (`None` for Personal, `Some(profile)` for isolated containers).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContainerPins {
    pub name: String,
    pub color: String,
    pub profile: Option<[u8; 16]>,
    pub pins: Vec<SavedPin>,
    #[serde(default)]
    pub folders: Vec<SavedFolder>,
}

/// A named group of tabs with one to four panes and a focused tab.
///
/// In the interface this is a *container* (spec §6): a named, colored set
/// of tabs with its own sign-ins.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workspace {
    pub id: WorkspaceId,
    pub name: String,
    /// Container color, one of [`COLORS`]. Never the only cue: the name is
    /// always shown alongside it.
    pub color: String,
    /// Web profile isolation. `None` for Personal — the default profile, so
    /// existing sign-ins survive; otherwise a stable random id, one per
    /// container, which the host passes when a page is created or woken
    /// (macOS `with_data_store_identifier`, Windows profile name).
    pub profile: Option<[u8; 16]>,
    /// Tabs in insertion order until [`Browser::arrange`] changes it.
    /// `pinned` is a flag only (hosts typically render pinned tabs first).
    pub tabs: Vec<Tab>,
    /// The focused tab. Always present in `tabs`.
    pub active: TabId,
    /// Ordered visible tab IDs, including the active tab. Follows from `splits`
    /// and `active`, and is saved for versions that knew only one split.
    panes: Vec<TabId>,
    #[serde(default)]
    splits: Vec<Split>,
    #[serde(default)]
    folders: Vec<Folder>,
}

/// The whole browser state: an ordered list of workspaces plus the id of
/// the current (visible) one.
///
/// Serializes to the session file; run [`Browser::valid`] on the result of
/// deserializing before trusting it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Browser {
    pub workspaces: Vec<Workspace>,
    pub current: WorkspaceId,
    next_tab_id: TabId,
    next_workspace_id: WorkspaceId,
}

impl Workspace {
    /// A workspace with one tab in it.
    fn new(
        id: WorkspaceId,
        name: String,
        color: String,
        profile: Option<[u8; 16]>,
        tab: Tab,
    ) -> Self {
        Workspace {
            id,
            name,
            color,
            profile,
            active: tab.id,
            panes: vec![tab.id],
            tabs: vec![tab],
            splits: Vec::new(),
            folders: Vec::new(),
        }
    }

    pub fn folders(&self) -> &[Folder] {
        &self.folders
    }

    pub fn splits(&self) -> &[Split] {
        &self.splits
    }

    /// How the visible panes share the window.
    pub fn shape(&self) -> Shape {
        self.split_of(self.active)
            .map_or(Shape::default(), |i| self.splits[i].shape)
    }

    fn has(&self, id: TabId) -> bool {
        self.tabs.iter().any(|t| t.id == id)
    }

    fn split_of(&self, id: TabId) -> Option<usize> {
        self.splits.iter().position(|s| s.panes.contains(&id))
    }

    /// The tabs that share a split with `id`, or `id` alone.
    fn mates(&self, id: TabId) -> Vec<TabId> {
        self.split_of(id)
            .map_or_else(|| vec![id], |i| self.splits[i].panes.clone())
    }

    /// The visible panes, worked out from the splits.
    fn seen(&self) -> Vec<TabId> {
        self.mates(self.active)
    }

    /// Whether a closed folder keeps the tab out of the list.
    fn tucked(&self, tab: &Tab) -> bool {
        (self.folders.iter()).any(|f| Some(f.id) == tab.folder && !f.open)
    }

    fn focus(&mut self, id: TabId) {
        self.active = id;
        let folder = self.tabs.iter().find(|t| t.id == id).unwrap().folder;
        if let Some(f) = self.folders.iter_mut().find(|f| Some(f.id) == folder) {
            f.open = true;
        }
        self.settle();
    }

    /// Bring the splits and the visible panes in line with the tabs. A split that
    /// is down to one tab is none.
    fn settle(&mut self) {
        let tabs = &self.tabs;
        if self.splits.len() > 2 {
            let live: HashSet<TabId> = tabs.iter().map(|t| t.id).collect();
            for split in &mut self.splits {
                split.panes.retain(|id| live.contains(id));
                split.shape = split.shape.of(split.panes.len());
            }
        } else {
            for split in &mut self.splits {
                split.panes.retain(|id| tabs.iter().any(|t| t.id == *id));
                split.shape = split.shape.of(split.panes.len());
            }
        }
        self.splits.retain(|s| s.panes.len() > 1);
        self.panes = self.seen();
    }

    /// Take a tab out of its split and hand on the focus if it had it: to the pane
    /// that takes its place. Returns whether it was in a split.
    fn part(&mut self, id: TabId) -> bool {
        let Some(at) = self.split_of(id) else {
            return false;
        };
        let panes = &mut self.splits[at].panes;
        let i = panes.iter().position(|&p| p == id).unwrap();
        panes.remove(i);
        let next = panes[i.min(panes.len() - 1)];
        if self.active == id {
            self.active = next;
        }
        self.settle();
        true
    }

    /// Remove a tab. What had been around it on the screen takes the focus, and
    /// otherwise its neighbor in the list, if possible one that can be seen. The
    /// caller gives an empty workspace a new tab.
    fn remove(&mut self, id: TabId) -> Tab {
        self.part(id);
        let i = self.tabs.iter().position(|t| t.id == id).unwrap();
        let tab = self.tabs.remove(i);
        if self.active == id && !self.tabs.is_empty() {
            let near = (i..self.tabs.len())
                .chain((0..i).rev())
                .find(|&n| !self.tucked(&self.tabs[n]))
                .unwrap_or(i.min(self.tabs.len() - 1));
            self.focus(self.tabs[near].id);
        }
        tab
    }

    fn accepts(&self, home: TabHome) -> bool {
        !matches!(home, TabHome::Folder(id) if !self.folders.iter().any(|f| f.id == id))
    }

    fn put(&mut self, id: TabId, home: TabHome) {
        let (folder, pinned) = match home {
            TabHome::Folder(id) => (
                Some(id),
                self.folders.iter().any(|f| f.id == id && f.pinned),
            ),
            _ => (None, home != TabHome::Regular),
        };
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
            tab.folder = folder;
            tab.pin(pinned);
            tab.saved = home == TabHome::Saved;
        }
    }

    fn valid(&self) -> bool {
        let mut ids = HashSet::new();
        let mut split = HashSet::new();
        self.folders.iter().all(|f| ids.insert(f.id))
            && self.tabs.iter().all(|t| t.pinned == t.home.is_some())
            && self.tabs.iter().all(|t| match t.folder {
                None => !t.saved || t.pinned,
                Some(id) => {
                    !t.saved && (self.folders.iter()).any(|f| f.id == id && f.pinned == t.pinned)
                }
            })
            && self.splits.iter().all(|s| {
                (2..=MAX_PANES).contains(&s.panes.len())
                    && s.panes.iter().all(|&id| split.insert(id) && self.has(id))
            })
            && self.has(self.active)
            && self.panes == self.seen()
    }
}

impl Default for Browser {
    /// One workspace named `"Personal"` — indigo, on the default web
    /// profile so existing sign-ins survive — holding a single focused
    /// `about:blank` tab.
    fn default() -> Self {
        let tab = Tab {
            id: 1,
            title: title_for("about:blank"),
            url: "about:blank".to_string(),
            pinned: false,
            saved: false,
            folder: None,
            home: None,
        };
        let workspace = Workspace::new(1, "Personal".into(), COLORS[0].into(), None, tab);
        Browser {
            workspaces: vec![workspace],
            current: 1,
            next_tab_id: 2,
            next_workspace_id: 2,
        }
    }
}

impl Browser {
    /// First-launch state (spec §8): Personal with the Start page
    /// (`about:blank`) focused, plus the three [`STARTER_TABS`] appended in
    /// order and dormant — not focused and in no pane, so the host builds
    /// no webview and contacts no site until one is opened. They are
    /// ordinary tabs and can be closed. Their titles are the spec's short
    /// names; the host overwrites them with real page titles on load.
    pub fn first_run() -> Self {
        let mut browser = Self::default();
        for (title, url) in STARTER_TABS {
            let id = browser.fresh_tab_id();
            browser.current_mut().tabs.push(Tab {
                id,
                title: title.to_string(),
                url: url.to_string(),
                pinned: false,
                saved: false,
                folder: None,
                home: None,
            });
        }
        browser
    }

    /// Check every invariant against possibly malformed data, e.g. straight
    /// after deserialization. Never panics; returns `false` on the first
    /// violation. The host should fall back to [`Browser::first_run`] or
    /// [`Browser::default`] when this returns `false`.
    pub fn valid(&self) -> bool {
        if self.workspaces.is_empty() {
            return false;
        }
        let ws_ids: HashSet<WorkspaceId> = self.workspaces.iter().map(|w| w.id).collect();
        if ws_ids.len() != self.workspaces.len() || !ws_ids.contains(&self.current) {
            return false;
        }
        let mut tab_ids = HashSet::new();
        let mut profiles = HashSet::new();
        let mut personal = 0usize;
        for w in &self.workspaces {
            if !COLORS.contains(&w.color.as_str()) {
                return false;
            }
            match &w.profile {
                None => personal += 1,
                Some(p) => {
                    if !profiles.insert(*p) {
                        return false;
                    }
                }
            }
            if w.id >= self.next_workspace_id {
                return false;
            }
            if !w.valid() {
                return false;
            }
            for id in (w.tabs.iter().map(|t| t.id)).chain(w.folders.iter().map(|f| f.id)) {
                if !tab_ids.insert(id) || id >= self.next_tab_id {
                    return false;
                }
            }
        }
        personal == 1
    }

    /// Take over a session from a version that knew only the panes on screen.
    /// They become a split. A pin without a home gets the address that was kept
    /// for it. Call it before [`Browser::valid`].
    pub fn upgrade(&mut self) {
        for w in &mut self.workspaces {
            for tab in &mut w.tabs {
                tab.pin(tab.pinned);
            }
            if w.panes.len() > 1 && w.splits.is_empty() {
                w.splits.push(Split {
                    panes: w.panes.clone(),
                    shape: Shape::default(),
                });
            }
        }
    }

    /// The current (visible) workspace.
    ///
    /// Falls back to the first workspace if `current` was corrupted by
    /// direct field mutation; panics only if `workspaces` is empty, which
    /// no method allows.
    pub fn current(&self) -> &Workspace {
        self.workspaces
            .iter()
            .find(|w| w.id == self.current)
            .or_else(|| self.workspaces.first())
            .expect("Browser.workspaces is never empty")
    }

    /// Look up a tab by id across all workspaces. `None` for stale ids.
    pub fn tab(&self, id: TabId) -> Option<&Tab> {
        self.workspaces
            .iter()
            .find_map(|w| w.tabs.iter().find(|t| t.id == id))
    }

    /// Mutable look-up across all workspaces, e.g. to set a real page
    /// title or URL. `None` for stale ids.
    pub fn tab_mut(&mut self, id: TabId) -> Option<&mut Tab> {
        self.workspaces
            .iter_mut()
            .find_map(|w| w.tabs.iter_mut().find(|t| t.id == id))
    }

    pub fn panes(&self) -> &[TabId] {
        &self.current().panes
    }

    /// A transferred native view retains its identity and all page state.
    /// Open `url` in a new tab appended to the current workspace and focus
    /// it. It has the window to itself: a split that was on screen stays as it
    /// is, out of sight. Returns the new tab's id.
    pub fn new_tab(&mut self, url: String) -> TabId {
        let id = self.fresh_tab_id();
        self.open_tab(id, url);
        id
    }

    /// The same for a tab whose id was taken with [`Browser::fresh_tab_id`]
    /// before there was anything to show in it.
    pub fn open_tab(&mut self, id: TabId, url: String) {
        let tab = Tab {
            id,
            title: title_for(&url),
            url,
            pinned: false,
            saved: false,
            folder: None,
            home: None,
        };
        let ws = self.current_mut();
        ws.tabs.push(tab);
        ws.focus(id);
    }

    /// Focus the tab `id`, switching `current` to its workspace first when
    /// the tab lives in a background workspace. A tab of a split brings the
    /// whole split back with it, and any other tab is shown alone. A closed
    /// folder opens for its tab. Stale id: no-op.
    pub fn select(&mut self, id: TabId) {
        let Some(wi) = self
            .workspaces
            .iter()
            .position(|w| w.tabs.iter().any(|t| t.id == id))
        else {
            return; // stale id
        };
        self.current = self.workspaces[wi].id;
        let ws = &mut self.workspaces[wi];
        ws.focus(id);
    }

    /// Focus a standalone New Tab, reusing one across repeated pin visits.
    fn focus_blank(&mut self, wi: usize) {
        let ws = &self.workspaces[wi];
        let blank = ws.tabs.iter().find(|t| {
            !t.pinned && t.folder.is_none() && t.url == "about:blank" && ws.split_of(t.id).is_none()
        });
        let id = if let Some(tab) = blank {
            tab.id
        } else {
            let tab = self.fresh_blank_tab();
            let id = tab.id;
            self.workspaces[wi].tabs.push(tab);
            id
        };
        self.workspaces[wi].focus(id);
    }

    /// On restart no visible pane should wake a pin. Keep saved splits intact
    /// so selecting a member later still brings back the whole split.
    pub fn rest_pins(&mut self) {
        for wi in 0..self.workspaces.len() {
            let ws = &self.workspaces[wi];
            if ws.tabs.iter().any(|t| t.pinned && ws.panes.contains(&t.id)) {
                self.focus_blank(wi);
            }
        }
    }

    /// A pin keeps its identity and goes back home. The host releases its page.
    /// Closing a background row leaves the current page alone.
    /// The last tab of a workspace is replaced with a blank one.
    pub fn close(&mut self, id: TabId) {
        let Some(wi) = self.workspaces.iter().position(|w| w.has(id)) else {
            return;
        };
        if let Some(pin) = self.workspaces[wi]
            .tabs
            .iter_mut()
            .find(|t| t.id == id && t.pinned)
        {
            pin.go_home();
            let grid = pin.is_grid_pin();
            let show_start = self.workspaces[wi].active == id || grid;
            self.workspaces[wi].part(id);
            if show_start {
                self.focus_blank(wi);
            }
            return;
        }
        self.workspaces[wi].remove(id);
        self.refill(wi);
    }

    /// Take a pin of any kind off the list, with the place it had for
    /// [`Self::reopen_at`]. Explicit removal is separate from ending a live session.
    pub fn remove_pin(&mut self, id: TabId) -> Option<(usize, Tab)> {
        let wi = self.workspaces.iter().position(|w| w.id == self.current)?;
        let ws = &mut self.workspaces[wi];
        let index = ws.tabs.iter().position(|t| t.id == id && t.pinned)?;
        let tab = ws.remove(id);
        self.refill(wi);
        Some((index, tab))
    }

    /// Give a workspace that lost its last tab a blank one.
    fn refill(&mut self, wi: usize) {
        if self.workspaces[wi].tabs.is_empty() {
            let tab = self.fresh_blank_tab();
            let ws = &mut self.workspaces[wi];
            let id = tab.id;
            ws.tabs.push(tab);
            ws.focus(id);
        }
    }

    /// Bring back a tab that was closed, into its folder if that is still there.
    pub fn reopen(&mut self, tab: Tab) -> TabId {
        self.reopen_at(tab, self.current().tabs.len())
    }

    /// Undo removal at the previous position, even if other tabs have since closed.
    pub fn reopen_at(&mut self, tab: Tab, index: usize) -> TabId {
        let url = tab.kept().url;
        let id = self.new_tab(tab.url);
        let ws = self.current_mut();
        // Its folder may be gone. Like the tabs that were in it then, it becomes a
        // Saved row, unless its address is a pin outside of folders already.
        let twice = || {
            (ws.tabs.iter()).any(|t| {
                t.pinned && t.folder.is_none() && url != "about:blank" && t.kept().url == url
            })
        };
        let home = match tab.folder {
            Some(f) if ws.accepts(TabHome::Folder(f)) => TabHome::Folder(f),
            Some(_) if tab.pinned && twice() => TabHome::Regular,
            _ if tab.saved || (tab.pinned && tab.folder.is_some()) => TabHome::Saved,
            _ if tab.pinned => TabHome::Grid,
            _ => TabHome::Regular,
        };
        if let Some(t) = ws.tabs.iter_mut().find(|t| t.id == id) {
            (t.title, t.home) = (tab.title, tab.home);
        }
        ws.put(id, home);
        let row = ws.tabs.pop().unwrap();
        ws.tabs.insert(index.min(ws.tabs.len()), row);
        ws.focus(id);
        id
    }

    /// Close all unpinned tabs in `workspace`, keeping every pinned tab
    /// intact. If the workspace has no pinned tabs, replaces the unpinned
    /// tabs with a single fresh `about:blank` tab (leaving an already-sole
    /// blank tab untouched). Folders that are not pinned go with their tabs.
    /// Returns the number of tabs removed.
    pub fn close_all_unpinned(&mut self, workspace: WorkspaceId) -> usize {
        let Some(wi) = self.workspaces.iter().position(|w| w.id == workspace) else {
            return 0;
        };
        let ws = &self.workspaces[wi];
        if ws.tabs.len() == 1 && !ws.tabs[0].pinned && ws.tabs[0].url == "about:blank" {
            return 0;
        }
        let before = ws.tabs.len();
        let ws = &mut self.workspaces[wi];
        ws.tabs.retain(|t| t.pinned);
        let removed = before - ws.tabs.len();
        if removed == 0 {
            return 0;
        }
        ws.folders.retain(|f| f.pinned);
        if !ws.tabs.is_empty() {
            let kept = |id: &TabId| ws.tabs.iter().any(|t| t.id == *id);
            if !kept(&ws.active) {
                let next = ws.panes.iter().copied().find(|id| kept(id));
                ws.active = next.unwrap_or(ws.tabs[0].id);
            }
            ws.settle();
        }
        self.refill(wi);
        removed
    }

    /// Snapshot every container's pinned tabs for separate persistence so
    /// saved pins survive close-all and restarts even when session restore
    /// is disabled.
    pub fn saved_pins(&self) -> Vec<ContainerPins> {
        self.workspaces
            .iter()
            .filter_map(|w| {
                let kept: Vec<&Folder> = w.folders.iter().filter(|f| f.pinned).collect();
                let pins: Vec<SavedPin> = w
                    .tabs
                    .iter()
                    .filter(|t| t.pinned)
                    .map(|t| {
                        let Home { title, url } = t.kept();
                        SavedPin {
                            title,
                            url,
                            saved: t.saved,
                            folder: kept.iter().position(|f| Some(f.id) == t.folder),
                        }
                    })
                    .collect();
                if pins.is_empty() && kept.is_empty() {
                    return None;
                }
                Some(ContainerPins {
                    name: w.name.clone(),
                    color: w.color.clone(),
                    profile: w.profile,
                    pins,
                    folders: (kept.iter())
                        .map(|f| SavedFolder {
                            name: f.name.clone(),
                            open: f.open,
                        })
                        .collect(),
                })
            })
            .collect()
    }

    /// Merge persisted pins into this browser without duplicating rows or
    /// creating duplicate profiles. Missing isolated containers are
    /// recreated with their original profile id, name, and valid color.
    pub fn merge_pins(&mut self, saved: &[ContainerPins]) {
        for entry in saved {
            if entry.pins.is_empty() && entry.folders.is_empty() {
                continue;
            }
            let wi = match self
                .workspaces
                .iter()
                .position(|w| w.profile == entry.profile)
            {
                Some(i) => i,
                None => {
                    let Some(profile) = entry.profile else {
                        continue;
                    };
                    let id = self.fresh_workspace_id();
                    let blank = self.fresh_blank_tab();
                    let color = if COLORS.contains(&entry.color.as_str()) {
                        entry.color.clone()
                    } else {
                        self.next_color()
                    };
                    let name = if entry.name.trim().is_empty() {
                        "Container".to_string()
                    } else {
                        entry.name.clone()
                    };
                    self.workspaces
                        .push(Workspace::new(id, name, color, Some(profile), blank));
                    self.workspaces.len() - 1
                }
            };
            // A folder with the same name is the same folder, once.
            let mut folders: Vec<FolderId> = Vec::new();
            for saved in &entry.folders {
                let there = (self.workspaces[wi].folders.iter())
                    .find(|f| f.pinned && f.name == saved.name && !folders.contains(&f.id))
                    .map(|f| f.id);
                let id = there.unwrap_or_else(|| {
                    let id = self.fresh_tab_id();
                    self.workspaces[wi].folders.push(Folder {
                        id,
                        name: saved.name.clone(),
                        pinned: true,
                        open: saved.open,
                    });
                    id
                });
                folders.push(id);
            }
            // Match each occurrence once. Equal URLs can be different rows,
            // even in one folder, and merging the same snapshot is idempotent.
            let mut matched = HashSet::new();
            for pin in &entry.pins {
                let folder = pin.folder.and_then(|i| folders.get(i)).copied();
                if let Some(existing) = self.workspaces[wi].tabs.iter_mut().find(|t| {
                    t.pinned
                        && t.folder == folder
                        && t.saved == pin.saved
                        && t.kept().url == pin.url
                        && !matched.contains(&t.id)
                }) {
                    matched.insert(existing.id);
                    if !pin.title.is_empty() {
                        if existing.url == pin.url {
                            existing.title = pin.title.clone();
                        }
                        if let Some(home) = &mut existing.home {
                            home.title = pin.title.clone();
                        }
                    }
                    continue;
                }
                if pin.url != "about:blank" {
                    if let Some(existing) = self.workspaces[wi]
                        .tabs
                        .iter_mut()
                        .find(|t| !t.pinned && t.url == pin.url)
                    {
                        matched.insert(existing.id);
                        existing.saved = pin.saved;
                        existing.folder = folder;
                        if !pin.title.is_empty() {
                            existing.title = pin.title.clone();
                        }
                        existing.pin(true);
                        continue;
                    }
                }
                let id = self.fresh_tab_id();
                matched.insert(id);
                let title = if pin.title.is_empty() {
                    title_for(&pin.url)
                } else {
                    pin.title.clone()
                };
                let mut tab = Tab {
                    id,
                    title,
                    url: pin.url.clone(),
                    pinned: false,
                    saved: pin.saved,
                    folder,
                    home: None,
                };
                tab.pin(true);
                self.workspaces[wi].tabs.push(tab);
            }
        }
    }

    /// Restore pins alongside each container's initial New Tab.
    pub fn from_saved_pins(saved: &[ContainerPins]) -> Self {
        let mut browser = Self::default();
        browser.merge_pins(saved);
        browser
    }

    /// Move tab `id` to workspace `destination`, reloading it there under a
    /// NEW tab id (spec §6: moving a tab to another container reloads it
    /// there, signed out). Title, URL and the pin with its home are preserved, its
    /// folder stays behind;
    /// the fresh id tells the host to build the page in the destination's
    /// profile and drop the old one. The tab lands dormant in the
    /// destination: focus, panes and the current workspace are left
    /// untouched. The source workspace is repaired exactly as
    /// [`Browser::close`] would leave it. Returns `false` for a stale tab
    /// id, a stale destination, or when the tab already lives there.
    pub fn move_tab(&mut self, id: TabId, destination: WorkspaceId) -> bool {
        let Some(si) = self
            .workspaces
            .iter()
            .position(|w| w.tabs.iter().any(|t| t.id == id))
        else {
            return false;
        };
        let Some(di) = self.workspaces.iter().position(|w| w.id == destination) else {
            return false;
        };
        if si == di {
            return false;
        }
        let tab = self.workspaces[si].remove(id);
        self.refill(si);
        let new_id = self.fresh_tab_id();
        self.workspaces[di].tabs.push(Tab {
            id: new_id,
            folder: None,
            ..tab
        });
        true
    }

    /// Show the tab `id` beside the ones on screen. It leaves any other split.
    pub fn split_tab(&mut self, id: TabId) -> bool {
        let ws = self.current_mut();
        if !ws.has(id) {
            return false;
        }
        if ws.panes.contains(&id) {
            if ws.panes.len() == 1 {
                self.toggle_split();
                return self.panes().len() > 1;
            }
            ws.active = id;
            return true;
        }
        if ws.panes.len() >= MAX_PANES {
            return false;
        }
        ws.part(id);
        match ws.split_of(ws.active) {
            None => ws.splits.push(Split {
                panes: vec![ws.active, id],
                shape: Shape::default(),
            }),
            Some(i) => {
                let split = &mut ws.splits[i];
                split.panes = layout::join(split.shape, &split.panes, id);
            }
        }
        ws.focus(id);
        true
    }

    /// Take one tab out of its split and keep it in the list. The neighbors stay
    /// in order, and focus moves to the pane that takes its place. Returns
    /// `false` when `id` is in no split.
    pub fn unsplit(&mut self, id: TabId) -> bool {
        self.current_mut().part(id)
    }

    /// Give the visible panes another order or shape. Anything but the same panes
    /// changes nothing and returns `false`.
    pub fn tile(&mut self, panes: &[TabId], shape: Shape) -> bool {
        let ws = self.current_mut();
        let Some(i) = ws.split_of(ws.active) else {
            return false;
        };
        if !same(panes, &ws.splits[i].panes) {
            return false;
        }
        ws.splits[i] = Split {
            panes: panes.to_vec(),
            shape,
        };
        ws.settle();
        true
    }

    /// Put the tabs of the current workspace in a new order after `id` was moved.
    /// `tabs` must name every tab once. `split` is the new order of the split that
    /// holds `id`, and leaving `id` out takes it from there. `home` is where it
    /// lies now. Anything else, such as a list from before a tab was opened,
    /// changes nothing and returns `false`.
    pub fn arrange(
        &mut self,
        tabs: &[TabId],
        id: TabId,
        split: &[TabId],
        home: impl Into<TabHome>,
    ) -> bool {
        let home = home.into();
        let ws = self.current_mut();
        let now: Vec<TabId> = ws.tabs.iter().map(|t| t.id).collect();
        if !same(tabs, &now) || !ws.has(id) || !ws.accepts(home) {
            return false;
        }
        let at = ws.split_of(id);
        let mates = at.map_or(&[][..], |i| &ws.splits[i].panes);
        let rest: Vec<TabId> = mates.iter().copied().filter(|&p| p != id).collect();
        let leaves = at.is_some() && same(split, &rest);
        if !leaves && !same(split, mates) {
            return false;
        }
        if leaves {
            ws.part(id);
        } else if let Some(i) = at {
            ws.splits[i].panes = split.to_vec();
        }
        let order: std::collections::HashMap<TabId, usize> =
            tabs.iter().enumerate().map(|(i, &id)| (id, i)).collect();
        ws.tabs.sort_by_key(|t| order.get(&t.id).copied());
        ws.put(id, home);
        ws.settle();
        true
    }

    /// Add a folder to the current workspace. A tab goes into it, together with
    /// the tabs it shares the window with.
    pub fn add_folder(&mut self, pinned: bool, tab: Option<TabId>) -> FolderId {
        let id = self.fresh_tab_id();
        let ws = self.current_mut();
        ws.folders.push(Folder {
            id,
            name: FOLDER.to_string(),
            pinned,
            open: true,
        });
        if let Some(tab) = tab {
            self.shelve(tab, Some(id));
        }
        id
    }

    /// Move a tab, and the rest of its split, into a folder or out of any.
    /// Returns `false` for a stale id.
    pub fn shelve(&mut self, id: TabId, home: impl Into<TabHome>) -> bool {
        let home = home.into();
        let ws = self.current_mut();
        if !ws.has(id) || !ws.accepts(home) {
            return false;
        }
        for id in ws.mates(id) {
            ws.put(id, home);
        }
        true
    }

    /// A folder of the current workspace.
    pub fn folder_mut(&mut self, id: FolderId) -> Option<&mut Folder> {
        self.current_mut().folders.iter_mut().find(|f| f.id == id)
    }

    /// Pin a folder with everything in it, or unpin it.
    pub fn pin_folder(&mut self, id: FolderId, pinned: bool) -> bool {
        let Some(folder) = self.folder_mut(id) else {
            return false;
        };
        folder.pinned = pinned;
        for tab in &mut self.current_mut().tabs {
            if tab.folder == Some(id) {
                tab.pin(pinned);
            }
        }
        true
    }

    /// Remove a folder and keep its tabs, in their order, ahead of the rows that
    /// follow it in the list. Those of a pinned folder become Saved rows. One whose
    /// address is a pin outside of folders already stays open as a regular tab, so
    /// that nothing is pinned twice. Stale id: `None`.
    pub fn remove_folder(&mut self, id: FolderId) -> Option<RemovedFolder> {
        let ws = self.current_mut();
        let index = ws.folders.iter().position(|f| f.id == id)?;
        let folder = ws.folders.remove(index);
        let (mut inside, rest): (Vec<Tab>, Vec<Tab>) =
            ws.tabs.drain(..).partition(|t| t.folder == Some(id));
        ws.tabs = rest;
        let mut pins: HashSet<String> = (ws.tabs.iter())
            .filter(|t| t.pinned && t.folder.is_none())
            .map(|t| t.kept().url)
            .collect();
        let mut tabs = Vec::new();
        for tab in &mut inside {
            let url = tab.kept().url;
            let twice = folder.pinned && url != "about:blank" && !pins.insert(url);
            let home = if twice { tab.home.clone() } else { None };
            tab.folder = None;
            tab.saved = folder.pinned && !twice;
            tab.pin(tab.saved);
            tabs.push(RemovedRow {
                id: tab.id,
                left: tab.place(),
                home,
            });
        }
        for place in [TabHome::Saved, TabHome::Regular] {
            let at = (ws.tabs.iter().position(|t| t.place() == place)).unwrap_or(ws.tabs.len());
            let rows: Vec<Tab> = inside.extract_if(.., |t| t.place() == place).collect();
            ws.tabs.splice(at..at, rows);
        }
        Some(RemovedFolder {
            folder,
            index,
            tabs,
        })
    }

    /// Undo [`Browser::remove_folder`] in the same workspace. Tabs that were closed
    /// or moved since then are left alone.
    pub fn restore_folder(&mut self, removed: RemovedFolder) -> bool {
        let RemovedFolder {
            folder,
            index,
            tabs: rows,
        } = removed;
        let ws = self.current_mut();
        if ws.folders.iter().any(|f| f.id == folder.id) {
            return false;
        }
        let (id, pinned) = (folder.id, folder.pinned);
        ws.folders.insert(index.min(ws.folders.len()), folder);
        let mut first = None;
        let mut back = Vec::new();
        for row in rows {
            let here = |t: &Tab| t.id == row.id && t.place() == row.left;
            let Some(at) = ws.tabs.iter().position(here) else {
                continue;
            };
            let mut tab = ws.tabs.remove(at);
            first.get_or_insert(at);
            tab.home = tab.home.or(row.home);
            tab.saved = false;
            tab.folder = Some(id);
            tab.pin(pinned);
            back.push(tab);
        }
        let at = first.unwrap_or(0).min(ws.tabs.len());
        ws.tabs.splice(at..at, back);
        true
    }

    /// Flip `pinned` on tab `id` and take it out of its folder, which has a pin of
    /// its own. Does not reorder `tabs`. Stale id: no-op.
    pub fn toggle_pin(&mut self, id: TabId) {
        if let Some(t) = self.tab_mut(id) {
            t.pin(!t.pinned);
            t.saved = false;
            t.folder = None;
        }
    }

    /// Toggle split view in the current workspace. Enabling picks the tab
    /// immediately after the active one in list order (wrapping around), if
    /// possible one that is in no other split; with fewer than two tabs it does
    /// nothing. Disabling takes the visible split apart; the active tab keeps
    /// focus.
    pub fn toggle_split(&mut self) {
        let ws = self.current_mut();
        if let Some(i) = ws.split_of(ws.active) {
            ws.splits.remove(i);
        } else if ws.tabs.len() >= 2 {
            let n = ws.tabs.len();
            let i = ws.tabs.iter().position(|t| t.id == ws.active).unwrap();
            let after = || (1..n).map(|k| (i + k) % n);
            let j = after()
                .find(|&j| ws.split_of(ws.tabs[j].id).is_none() && !ws.tucked(&ws.tabs[j]))
                .or_else(|| after().next())
                .unwrap();
            let panes = vec![ws.tabs[i.min(j)].id, ws.tabs[i.max(j)].id];
            ws.part(ws.tabs[j].id);
            ws.splits.push(Split {
                panes,
                shape: Shape::default(),
            });
        }
        ws.settle();
    }

    /// Add a workspace named `name` holding one fresh `about:blank` tab and
    /// return its id. Does not switch to it — call [`Browser::switch`].
    /// The new container takes the first unused color from [`COLORS`] and a
    /// fresh random profile id, so its sign-ins stay separate from every
    /// other container (spec §6).
    pub fn add_workspace(&mut self, name: String) -> WorkspaceId {
        let id = self.fresh_workspace_id();
        let tab = self.fresh_blank_tab();
        let color = self.next_color();
        let profile = Some(uuid::Uuid::new_v4().into_bytes());
        self.workspaces
            .push(Workspace::new(id, name, color, profile, tab));
        id
    }

    /// Add these containers, by name and color, and stay in the current one. A
    /// name that is taken, in any case, is left out. Says whether one was added.
    pub fn seed(&mut self, wanted: Vec<(String, String)>) -> bool {
        let before = self.workspaces.len();
        for (name, color) in wanted.into_iter().take(COLORS.len()) {
            let name: String = name.trim().chars().take(40).collect();
            let taken = |w: &Workspace| w.name.to_lowercase() == name.to_lowercase();
            if name.is_empty() || self.workspaces.iter().any(taken) {
                continue;
            }
            self.add_workspace(name);
            if let Some(ws) = (self.workspaces.last_mut()).filter(|_| COLORS.contains(&&*color)) {
                ws.color = color;
            }
        }
        self.workspaces.len() > before
    }

    /// Remove workspace `id` and all its tabs. Personal — the workspace on
    /// the default web profile (`profile: None`), which holds existing
    /// sign-ins — is protected, as is the last remaining workspace.
    /// Returns `false` for a stale or protected id. When the removed
    /// workspace was current, the first remaining workspace becomes
    /// current.
    pub fn remove_workspace(&mut self, id: WorkspaceId) -> bool {
        let Some(i) = self.workspaces.iter().position(|w| w.id == id) else {
            return false;
        };
        if self.workspaces[i].profile.is_none() || self.workspaces.len() == 1 {
            return false;
        }
        self.workspaces.remove(i);
        if self.current == id {
            self.current = self.workspaces[0].id;
        }
        true
    }

    /// Make workspace `id` the current one. Stale id: no-op.
    pub fn switch(&mut self, id: WorkspaceId) {
        if self.workspaces.iter().any(|w| w.id == id) {
            self.current = id;
        }
    }

    fn current_mut(&mut self) -> &mut Workspace {
        match self.workspaces.iter().position(|w| w.id == self.current) {
            Some(i) => &mut self.workspaces[i],
            None => self
                .workspaces
                .first_mut()
                .expect("Browser.workspaces is never empty"),
        }
    }

    /// The first color in [`COLORS`] no workspace uses yet, cycling back
    /// through the list once all eight are taken.
    fn next_color(&self) -> String {
        let used: HashSet<&str> = self.workspaces.iter().map(|w| w.color.as_str()).collect();
        COLORS
            .iter()
            .copied()
            .find(|c| !used.contains(c))
            .unwrap_or(COLORS[self.workspaces.len() % COLORS.len()])
            .to_string()
    }

    pub fn fresh_tab_id(&mut self) -> TabId {
        let id = self.next_tab_id;
        self.next_tab_id = self.next_tab_id.wrapping_add(1);
        id
    }

    fn fresh_workspace_id(&mut self) -> WorkspaceId {
        let id = self.next_workspace_id;
        self.next_workspace_id = self.next_workspace_id.wrapping_add(1);
        id
    }

    fn fresh_blank_tab(&mut self) -> Tab {
        let id = self.fresh_tab_id();
        Tab {
            id,
            title: title_for("about:blank"),
            url: "about:blank".to_string(),
            pinned: false,
            saved: false,
            folder: None,
            home: None,
        }
    }
}

/// Whether two lists hold the same tabs, each of them once.
fn same(a: &[TabId], b: &[TabId]) -> bool {
    a.len() == b.len() && a.iter().collect::<HashSet<_>>() == b.iter().collect()
}

/// Placeholder title for a URL: `"New Tab"` for `about:blank`, otherwise
/// the host part with scheme and path stripped. The host replaces it with
/// the real page title.
fn title_for(url: &str) -> String {
    if url == "about:blank" {
        return "New Tab".to_string();
    }
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let host = rest.split('/').next().unwrap_or(rest);
    if host.is_empty() {
        url.to_string()
    } else {
        host.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab_ids(ws: &Workspace) -> Vec<TabId> {
        ws.tabs.iter().map(|t| t.id).collect()
    }

    fn workspace(b: &Browser, id: WorkspaceId) -> &Workspace {
        b.workspaces
            .iter()
            .find(|w| w.id == id)
            .expect("workspace exists")
    }

    fn assert_invariants(b: &Browser) {
        assert!(!b.workspaces.is_empty(), "browser has no workspaces");
        assert!(
            b.workspaces.iter().any(|w| w.id == b.current),
            "current workspace missing"
        );
        for w in &b.workspaces {
            assert!(!w.tabs.is_empty(), "workspace {} is empty", w.id);
            assert!(
                w.tabs.iter().any(|t| t.id == w.active),
                "workspace {} active tab missing",
                w.id
            );
            assert!((1..=MAX_PANES).contains(&w.panes.len()));
            assert!(w.panes.contains(&w.active));
            for (i, id) in w.panes.iter().enumerate() {
                assert!(!w.panes[..i].contains(id));
                assert!(w.tabs.iter().any(|t| t.id == *id));
            }
            let mut split = HashSet::new();
            for s in &w.splits {
                assert!((2..=MAX_PANES).contains(&s.panes.len()));
                assert!(s.panes.iter().all(|id| split.insert(*id) && w.has(*id)));
            }
            assert_eq!(w.panes.len() > 1, split.contains(&w.active));
            for t in w.tabs.iter().filter(|t| t.folder.is_some()) {
                let folder = w.folders.iter().find(|f| Some(f.id) == t.folder);
                assert_eq!(folder.expect("folder exists").pinned, t.pinned);
            }
        }
        assert!(b.valid(), "valid() must agree with the invariants");
    }

    #[test]
    fn settle_and_arrange_preserve_order_with_many_tabs() {
        let mut b = Browser::default();
        let mut ids = vec![1];
        for i in 0..999 {
            ids.push(b.new_tab(format!("https://tab-{i}.example/")));
        }
        for pair in ids.chunks(2).take(100) {
            b.select(pair[0]);
            assert!(b.split_tab(pair[1]));
        }
        let mut reversed = ids.clone();
        reversed.reverse();
        assert!(b.arrange(&reversed, reversed[0], &[], None));
        assert_eq!(tab_ids(b.current()), reversed);
        assert_invariants(&b);
    }

    #[test]
    fn unsplit_keeps_the_tab_and_moves_focus_to_a_neighbor() {
        let mut b = Browser::default();
        for id in 2..=3 {
            b.new_tab("https://example.org".into());
            b.select(1);
            assert!(b.split_tab(id));
            b.select(1);
        }
        assert_eq!(b.panes(), &[1, 2, 3]);
        assert!(!b.unsplit(99));
        // Another pane keeps the focus where it is.
        assert!(b.unsplit(3));
        assert_eq!((b.panes(), b.current().active), (&[1, 2][..], 1));
        // The focused pane hands it on.
        assert!(b.unsplit(1));
        assert_eq!((b.panes(), b.current().active), (&[2][..], 2));
        assert!(!b.unsplit(2), "one pane always stays");
        assert_eq!(b.current().tabs.len(), 3);
        assert_invariants(&b);
    }

    #[test]
    fn arrange_reorders_tabs_and_panes_or_changes_nothing() {
        let mut b = Browser::default();
        for _ in 0..3 {
            b.new_tab("https://example.org".into());
        }
        b.select(1);
        assert!(b.arrange(&[3, 1, 4, 2], 3, &[], None));
        assert_eq!(tab_ids(b.current()), [3, 1, 4, 2]);
        assert!(b.split_tab(2) && b.split_tab(4));
        assert_eq!((b.panes(), b.current().active), (&[1, 2, 4][..], 4));
        // Panes change places and keep the focus.
        assert!(b.arrange(&[3, 4, 1, 2], 4, &[4, 1, 2], None));
        assert_eq!((b.panes(), b.current().active), (&[4, 1, 2][..], 4));
        // One is pulled out of the split, and the focus goes to its neighbor.
        assert!(b.arrange(&[1, 2, 3, 4], 4, &[1, 2], None));
        assert_eq!((b.panes(), b.current().active), (&[1, 2][..], 1));
        assert_eq!(b.current().tabs.len(), 4);
        let snapshot = b.clone();
        for (tabs, id, split, folder) in [
            (&[1, 2, 3][..], 1, &[1, 2][..], None),
            (&[1, 2, 3, 3], 1, &[1, 2], None),
            (&[1, 2, 3, 99], 1, &[1, 2], None),
            (&[1, 2, 3, 4], 1, &[], None),
            (&[1, 2, 3, 4], 1, &[1, 1], None),
            (&[1, 2, 3, 4], 1, &[1, 3], None),
            (&[1, 2, 3, 4], 3, &[1, 2], None),
            (&[1, 2, 3, 4], 99, &[], None),
            (&[1, 2, 3, 4], 3, &[], Some(99)),
        ] {
            assert!(!b.arrange(tabs, id, split, folder));
        }
        assert_eq!(b, snapshot);
        assert_invariants(&b);
    }

    #[test]
    fn split_cap_focus_and_close() {
        let mut b = Browser::default();
        for _ in 0..4 {
            b.new_tab("about:blank".into());
        }
        b.select(1);
        for id in 2..=4 {
            assert!(b.split_tab(id));
        }
        assert_eq!(b.panes(), &[1, 2, 3, 4]);
        let snapshot = b.clone();
        assert!(!b.split_tab(5));
        assert!(!b.split_tab(999));
        assert_eq!(b, snapshot);
        b.select(2);
        b.close(2);
        assert_eq!(b.panes(), &[1, 3, 4], "three of four go on");
        assert_eq!(b.current().active, 3);
        b.select(5);
        assert_eq!(b.panes(), &[5]);
        let other = b.add_workspace("other".into());
        b.switch(other);
        assert!(!b.split_tab(1));
        assert_invariants(&b);
    }

    #[test]
    fn default_starts_with_one_personal_workspace_and_one_blank_tab() {
        let b = Browser::default();
        assert_eq!(b.workspaces.len(), 1);
        let ws = b.current();
        assert_eq!(ws.id, b.current);
        assert_eq!(ws.name, "Personal");
        assert_eq!(ws.color, "indigo");
        assert_eq!(ws.profile, None, "Personal uses the default profile");
        assert_eq!(ws.tabs.len(), 1);
        let t = &ws.tabs[0];
        assert_eq!(t.url, "about:blank");
        assert_eq!(t.title, "New Tab");
        assert!(!t.pinned);
        assert_eq!(ws.active, t.id);
        assert_eq!(ws.panes.len(), 1);
        assert_eq!(b.panes(), &[t.id]);
        assert_invariants(&b);
    }

    #[test]
    fn first_run_opens_start_plus_three_dormant_starters() {
        let b = Browser::first_run();
        assert_eq!(b.workspaces.len(), 1);
        let ws = b.current();
        assert_eq!(ws.name, "Personal");
        assert_eq!(ws.tabs.len(), 4);
        let start = &ws.tabs[0];
        assert_eq!(start.url, "about:blank");
        assert_eq!(ws.active, start.id, "the Start page is focused");
        assert_eq!(ws.panes, vec![start.id]);
        let starters: Vec<(&str, &str)> = ws.tabs[1..]
            .iter()
            .map(|t| (t.title.as_str(), t.url.as_str()))
            .collect();
        assert_eq!(starters, STARTER_TABS);
        for t in &ws.tabs[1..] {
            assert!(!ws.panes.contains(&t.id), "starters stay dormant");
            assert!(!t.pinned);
        }
        assert_eq!(b.next_tab_id, 5);
        assert_invariants(&b);
    }

    #[test]
    fn new_tab_appends_to_current_workspace_and_focuses() {
        let mut b = Browser::default();
        let first = b.current().active;
        let id = b.new_tab("https://example.com/x".to_string());
        assert_ne!(id, first);
        let ws = b.current();
        assert_eq!(tab_ids(ws), vec![first, id]);
        assert_eq!(ws.active, id);
        assert_eq!(ws.tabs[1].title, "example.com");
        assert_eq!(ws.tabs[1].url, "https://example.com/x");
        assert_eq!(b.panes(), &[id]);
        assert_invariants(&b);
    }

    #[test]
    fn a_tab_can_take_its_id_before_it_opens() {
        let mut b = Browser::default();
        let kept = b.fresh_tab_id();
        let other = b.new_tab("https://a.example/".to_string());
        b.open_tab(kept, "https://b.example/".to_string());
        assert_ne!(kept, other);
        assert_eq!(b.current().active, kept);
        assert_eq!(b.panes(), &[kept]);
        assert_invariants(&b);
    }

    #[test]
    fn a_new_tab_opens_alone_and_the_split_comes_back_with_its_tabs() {
        let mut b = Browser::default();
        let a = b.current().active;
        let c = b.new_tab("https://b.example/".to_string());
        b.toggle_split();
        assert_eq!(b.panes(), &[a, c]);
        let n = b.new_tab("https://y.example/".to_string());
        assert_eq!((b.panes(), b.current().active), (&[n][..], n));
        assert_eq!(b.current().splits.len(), 1, "the group stays a group");
        assert_eq!(b.current().splits[0].panes, [a, c]);
        for id in [a, c] {
            b.select(id);
            assert_eq!((b.panes(), b.current().active), (&[a, c][..], id));
            b.select(n);
            assert_eq!(b.panes(), &[n]);
        }
        assert_invariants(&b);
    }

    #[test]
    fn closing_split_tabs_shrinks_the_group_and_then_dissolves_it() {
        let mut b = Browser::default();
        for _ in 0..3 {
            b.new_tab("https://b.example/".to_string());
        }
        b.select(1);
        assert!(b.split_tab(2) && b.split_tab(3));
        // Out of sight as well as on screen.
        b.select(4);
        b.close(1);
        assert_eq!(b.current().splits[0].panes, [2, 3]);
        assert_eq!(b.panes(), &[4]);
        b.select(2);
        assert_eq!(b.panes(), &[2, 3]);
        b.close(2);
        assert_eq!((b.panes(), b.current().active), (&[3][..], 3));
        assert!(b.current().splits.is_empty(), "one tab is no split");
        assert_eq!(b.current().shape(), Shape::Left);
        assert_invariants(&b);
    }

    #[test]
    fn groups_live_side_by_side_and_a_tab_is_in_one_at_most() {
        let mut b = Browser::default();
        for _ in 0..4 {
            b.new_tab("https://b.example/".to_string());
        }
        b.select(1);
        assert!(b.split_tab(2));
        b.select(3);
        assert!(b.split_tab(4));
        assert_eq!(b.panes(), &[3, 4]);
        b.select(1);
        assert_eq!(b.panes(), &[1, 2]);
        assert_eq!(b.current().splits.len(), 2);
        // Taking 3 over leaves 4 alone.
        assert!(b.split_tab(3));
        assert_eq!(b.panes(), &[1, 2, 3]);
        assert_eq!(b.current().splits.len(), 1);
        assert_invariants(&b);
        // The next tab that is free is preferred to one of a split.
        b.select(5);
        b.toggle_split();
        assert_eq!(b.panes(), &[4, 5]);
        assert_eq!(b.current().splits[0].panes, [1, 2, 3]);
        assert_invariants(&b);
    }

    #[test]
    fn tile_swaps_and_turns_the_visible_panes_only() {
        let mut b = Browser::default();
        for _ in 0..3 {
            b.new_tab("https://b.example/".to_string());
        }
        b.select(1);
        assert!(!b.tile(&[1], Shape::Top), "one pane has no shape");
        assert!(b.split_tab(2));
        assert!(b.tile(&[2, 1], Shape::Left));
        assert_eq!((b.panes(), b.current().active), (&[2, 1][..], 2));
        assert!(b.tile(&[1, 2], Shape::Bottom));
        assert_eq!(b.current().shape(), Shape::Top, "two have two shapes");
        assert!(b.split_tab(3));
        assert_eq!(
            (b.panes(), b.current().shape()),
            (&[1, 2, 3][..], Shape::Top)
        );
        assert!(b.tile(&[1, 2, 3], Shape::Bottom));
        assert_eq!(b.current().shape(), Shape::Bottom);
        // The fourth takes half of the long one, and the shape is the grid.
        assert!(b.split_tab(4));
        assert_eq!(
            (b.panes(), b.current().shape()),
            (&[1, 2, 4, 3][..], Shape::Left)
        );
        let snapshot = b.clone();
        for panes in [&[1, 2, 3][..], &[1, 2, 3, 3], &[1, 2, 3, 99], &[]] {
            assert!(!b.tile(panes, Shape::Top));
        }
        assert_eq!(b, snapshot);
        assert_invariants(&b);
    }

    #[test]
    fn folders_hold_tabs_and_give_them_back() {
        let mut b = Browser::default();
        for _ in 0..3 {
            b.new_tab("https://b.example/".to_string());
        }
        b.select(1);
        assert!(b.split_tab(2));
        // A split goes into a folder as one.
        let f = b.add_folder(false, Some(1));
        let of = |b: &Browser| -> Vec<_> { b.current().tabs.iter().map(|t| t.folder).collect() };
        assert_eq!(of(&b), [Some(f), Some(f), None, None]);
        assert_eq!(b.current().folders[0].name, FOLDER);
        assert!(b.shelve(3, Some(f)));
        assert!(!b.shelve(3, Some(99)) && !b.shelve(99, Some(f)));
        // Dragging says where the tab lies now.
        assert!(b.arrange(&[1, 2, 4, 3], 4, &[], Some(f)));
        assert!(b.arrange(&[1, 2, 4, 3], 3, &[], None));
        assert_eq!(of(&b), [Some(f), Some(f), Some(f), None]);
        // The pin is the folder's, and a tab that gets its own leaves it.
        assert!(b.pin_folder(f, true));
        assert_eq!(b.current().tabs.iter().filter(|t| t.pinned).count(), 3);
        assert_invariants(&b);
        b.toggle_pin(4);
        assert_eq!(
            (b.tab(4).unwrap().pinned, b.tab(4).unwrap().folder),
            (false, None)
        );
        // A closed one opens for the tab that is selected in it.
        b.select(3);
        b.folder_mut(f).unwrap().open = false;
        b.select(1);
        assert!(b.current().folders[0].open);
        // Its tabs outlive it, pinned as they were.
        assert!(b.remove_folder(f).is_some() && b.remove_folder(f).is_none());
        assert!(b.tab(1).unwrap().pinned && b.tab(1).unwrap().folder.is_none());
        assert_eq!(b.current().tabs.len(), 4);
        assert_invariants(&b);
    }

    /// What the host does when the page of a tab has gone somewhere.
    fn go(b: &mut Browser, id: TabId, url: &str, title: &str) {
        let tab = b.tab_mut(id).unwrap();
        (tab.url, tab.title) = (url.into(), title.into());
    }

    const HOME: &str = "https://home.example/board";

    /// A tab that was pinned at [`HOME`], and a regular one that has the focus.
    fn pinned_at_home(home: TabHome) -> (Browser, TabId, TabId) {
        let mut b = Browser::default();
        let pin = b.new_tab(HOME.into());
        b.tab_mut(pin).unwrap().title = "Board".into();
        match home {
            TabHome::Grid => b.toggle_pin(pin),
            TabHome::Folder(_) => {
                b.add_folder(true, Some(pin));
            }
            home => assert!(b.shelve(pin, home)),
        }
        let other = b.new_tab("https://other.example/".into());
        (b, pin, other)
    }

    #[test]
    fn a_closed_pin_goes_back_to_where_it_was_pinned() {
        for home in [TabHome::Grid, TabHome::Saved, TabHome::Folder(0)] {
            for in_front in [true, false] {
                let (mut b, pin, other) = pinned_at_home(home);
                let before = b.tab(pin).unwrap().clone();
                for url in ["https://home.example/500", "https://else.example/"] {
                    go(&mut b, pin, url, "Server error");
                    assert_eq!(
                        b.tab(pin).unwrap().url,
                        url,
                        "it still goes where it is sent"
                    );
                    b.select(if in_front { pin } else { other });
                    b.close(pin);
                    assert_eq!(b.tab(pin), Some(&before), "{home:?} in front: {in_front}");
                    assert_eq!(tab_ids(b.current()), [1, pin, other], "it keeps its place");
                    assert_invariants(&b);
                }
            }
        }
    }

    #[test]
    fn a_removed_pin_stays_away_and_undo_puts_it_back_in_its_place() {
        for home in [TabHome::Grid, TabHome::Saved, TabHome::Folder(0)] {
            for in_front in [true, false] {
                let (mut b, pin, other) = pinned_at_home(home);
                let before = b.tab(pin).unwrap().clone();
                b.select(if in_front { pin } else { other });
                let (index, tab) = b.remove_pin(pin).unwrap();
                assert_eq!(tab_ids(b.current()), [1, other]);
                assert_eq!(b.current().active, other, "{home:?} in front: {in_front}");
                assert!(b.saved_pins().iter().all(|c| c.pins.is_empty()));
                assert_invariants(&b);
                let back = b.reopen_at(tab, index);
                assert_eq!(tab_ids(b.current()), [1, back, other]);
                let after = b.tab(back).unwrap();
                assert_eq!(after, &Tab { id: back, ..before }, "{home:?}");
                assert_invariants(&b);
            }
        }
        // Only a pin is removed this way, and a split loses just that pane.
        let (mut b, pin, other) = pinned_at_home(TabHome::Grid);
        assert!(b.remove_pin(other).is_none());
        assert!(b.split_tab(pin));
        assert!(b.remove_pin(pin).is_some());
        assert_eq!(b.panes(), [other]);
        assert_invariants(&b);
    }

    #[test]
    fn removing_a_pin_and_deleting_its_folder_undo_in_any_order() {
        let setup = || {
            let mut b = Browser::default();
            let folder = b.add_folder(true, None);
            let ids = ["a", "b", "c"].map(|name| {
                let id = b.new_tab(format!("https://{name}.example/"));
                assert!(b.shelve(id, Some(folder)));
                id
            });
            (b, folder, ids)
        };
        let urls = |b: &Browser, home: TabHome| -> Vec<String> {
            let tabs = b.current().tabs.iter();
            (tabs.filter(|t| t.place() == home))
                .map(|t| t.url.clone())
                .collect()
        };
        let all = [
            "https://a.example/",
            "https://b.example/",
            "https://c.example/",
        ];

        // A tab that came out of a deleted folder is removed like any other pin.
        let (mut b, folder, [_, middle, _]) = setup();
        b.remove_folder(folder).unwrap();
        let (index, tab) = b.remove_pin(middle).unwrap();
        assert_eq!(urls(&b, TabHome::Saved), [all[0], all[2]]);
        b.reopen_at(tab, index);
        assert_eq!(urls(&b, TabHome::Saved), all);
        assert_invariants(&b);

        // Removed first, it goes back into the folder once that is there again.
        let (mut b, folder, [_, middle, _]) = setup();
        let (index, tab) = b.remove_pin(middle).unwrap();
        let gone = b.remove_folder(folder).unwrap();
        let mut without = b.clone();
        assert!(b.restore_folder(gone));
        assert_eq!(urls(&b, TabHome::Folder(folder)), [all[0], all[2]]);
        b.reopen_at(tab.clone(), index);
        assert_eq!(urls(&b, TabHome::Folder(folder)), all);
        assert_invariants(&b);

        // Without the folder it is a Saved row, but never a second pin.
        let mut twice = without.clone();
        without.reopen_at(tab.clone(), index);
        assert_eq!(urls(&without, TabHome::Saved).len(), 3);
        assert_invariants(&without);
        let pin = twice.new_tab(all[1].into());
        twice.toggle_pin(pin);
        twice.reopen_at(tab, index);
        assert_eq!(urls(&twice, TabHome::Saved), [all[0], all[2]]);
        assert!(urls(&twice, TabHome::Regular).contains(&all[1].to_string()));
        assert_invariants(&twice);
    }

    #[test]
    fn a_pin_in_a_split_goes_home_when_its_pane_is_closed() {
        let (mut b, pin, other) = pinned_at_home(TabHome::Grid);
        assert!(b.split_tab(pin));
        go(&mut b, pin, "https://else.example/", "Else");
        b.close(pin);
        assert_eq!(b.tab(pin).unwrap().url, HOME);
        assert!(b.tab(other).is_some());
        assert_invariants(&b);
    }

    #[test]
    fn going_somewhere_and_opening_tabs_from_a_pin_leave_its_home_alone() {
        let (mut b, pin, _) = pinned_at_home(TabHome::Grid);
        let saved = b.saved_pins();
        b.select(pin);
        go(&mut b, pin, "https://home.example/500", "Server error");
        // A new tab, and a link that opens one and is closed again.
        b.new_tab("about:blank".into());
        b.select(pin);
        let link = b.new_tab("https://linked.example/".into());
        go(&mut b, link, "https://linked.example/next", "Next");
        assert_eq!(b.saved_pins(), saved);
        b.close(link);
        b.select(pin);
        assert_eq!(b.saved_pins(), saved);
        assert_eq!(b.tab(pin).unwrap().url, "https://home.example/500");
        // What is kept for the next start is not a second pin beside this one.
        let count = b.current().tabs.len();
        b.merge_pins(&saved);
        assert_eq!(b.current().tabs.len(), count);
        assert_eq!(b.tab(pin).unwrap().title, "Server error");
        assert_invariants(&b);
    }

    #[test]
    fn only_unpinning_and_pinning_again_gives_a_pin_another_home() {
        let (mut b, pin, other) = pinned_at_home(TabHome::Grid);
        let next = "https://home.example/next";
        go(&mut b, pin, next, "Next");
        // It stays the same pin wherever pins can lie.
        let folder = b.add_folder(true, None);
        for home in [TabHome::Saved, TabHome::Folder(folder), TabHome::Grid] {
            assert!(b.shelve(pin, home));
            assert_eq!(b.saved_pins()[0].pins[0].url, HOME, "{home:?}");
            assert!(b.arrange(&[1, pin, other], pin, &[], home));
            assert_eq!(b.saved_pins()[0].pins[0].url, HOME, "{home:?}");
            assert_invariants(&b);
        }
        b.toggle_pin(pin);
        assert_eq!(b.tab(pin).unwrap().url, next, "the page stays where it is");
        assert_invariants(&b);
        b.toggle_pin(pin);
        go(&mut b, pin, HOME, "Board");
        b.close(pin);
        let tab = b.tab(pin).unwrap();
        assert_eq!((tab.url.as_str(), tab.title.as_str()), (next, "Next"));
        assert_invariants(&b);
    }

    #[test]
    fn a_home_that_turns_out_to_have_https_is_never_asked_for_without_it() {
        let mut b = Browser::default();
        let pin = b.new_tab("http://old.example/a?q=1".into());
        b.toggle_pin(pin);
        let home = |b: &Browser| b.saved_pins()[0].pins[0].url.clone();
        for elsewhere in [
            "https://old.example/",
            "https://evil.example/a?q=1",
            "http://old.example/a?q=2",
        ] {
            go(&mut b, pin, elsewhere, "Else");
            b.tab_mut(pin).unwrap().arrived();
            assert_eq!(home(&b), "http://old.example/a?q=1", "{elsewhere}");
        }
        go(&mut b, pin, "https://old.example/a?q=1", "Safe");
        b.tab_mut(pin).unwrap().arrived();
        go(&mut b, pin, "http://old.example/a?q=1", "Bare");
        b.tab_mut(pin).unwrap().arrived();
        assert_eq!(home(&b), "https://old.example/a?q=1");
        b.close(pin);
        let tab = b.tab(pin).unwrap();
        assert_eq!(
            (tab.url.as_str(), tab.title.as_str()),
            ("https://old.example/a?q=1", "Safe")
        );
        // A tab that is no pin has nothing to remember.
        b.toggle_pin(pin);
        b.tab_mut(pin).unwrap().arrived();
        assert_invariants(&b);
    }

    #[test]
    fn a_folder_that_is_pinned_gives_its_tabs_their_homes() {
        let mut b = Browser::default();
        let t = b.new_tab(HOME.into());
        let folder = b.add_folder(false, Some(t));
        assert!(b.pin_folder(folder, true));
        go(&mut b, t, "https://else.example/", "Else");
        assert!(b.pin_folder(folder, true), "it was pinned already");
        assert!(b.remove_folder(folder).is_some());
        b.close(t);
        assert_eq!(b.tab(t).unwrap().url, HOME);
        assert_invariants(&b);
    }

    /// The full-width pins, in the order they are listed.
    fn saved_rows(b: &Browser) -> Vec<TabId> {
        let tabs = b.current().tabs.iter();
        tabs.filter(|t| t.saved).map(|t| t.id).collect()
    }

    fn open(b: &mut Browser, name: &str, home: impl Into<TabHome>) -> TabId {
        let id = b.new_tab(format!("https://{name}.example/"));
        assert!(b.shelve(id, home));
        id
    }

    #[test]
    fn a_deleted_pinned_folder_leaves_its_tabs_pinned_in_its_place() {
        let mut b = Browser::default();
        let before = open(&mut b, "before", TabHome::Saved);
        let folder = b.add_folder(true, None);
        let other = b.add_folder(true, None);
        let one = open(&mut b, "one", Some(folder));
        let kept = open(&mut b, "kept", Some(other));
        let after = open(&mut b, "after", TabHome::Saved);
        let two = open(&mut b, "two", Some(folder));
        b.select(before);
        b.folder_mut(folder).unwrap().open = false;
        go(&mut b, two, "https://else.example/", "Else");
        let snapshot = b.clone();

        let gone = b.remove_folder(folder).unwrap();
        // Saved rows come right after the pinned folders.
        assert_eq!(saved_rows(&b), [one, two, before, after]);
        assert_eq!(b.tab(kept).unwrap().folder, Some(other));
        assert_eq!(b.tab(two).unwrap().url, "https://else.example/");
        assert_eq!(b.tab(two).unwrap().kept().url, "https://two.example/");
        assert_eq!(b.current().active, before);
        assert_invariants(&b);

        assert!(b.restore_folder(gone.clone()));
        assert_eq!(b.current().folders, snapshot.current().folders);
        assert_eq!(saved_rows(&b), [before, after]);
        for tab in &snapshot.current().tabs {
            assert_eq!(b.tab(tab.id), Some(tab));
        }
        assert!(!b.restore_folder(gone), "only once");
        assert_invariants(&b);
    }

    #[test]
    fn a_deleted_folder_pins_no_address_twice_and_closes_nothing() {
        let mut b = Browser::default();
        let grid = open(&mut b, "a", TabHome::Grid);
        let saved = open(&mut b, "b", TabHome::Saved);
        // The pin is what counts, wherever its page is.
        go(&mut b, grid, "https://else.example/", "Else");
        let folder = b.add_folder(true, None);
        let [a, c, b2, c2] = ["a", "c", "b", "c"].map(|n| open(&mut b, n, Some(folder)));
        let snapshot = b.clone();
        let gone = b.remove_folder(folder).unwrap();
        assert_eq!(saved_rows(&b), [c, saved]);
        for id in [a, b2, c2] {
            let tab = b.tab(id).unwrap();
            assert!(!tab.pinned && tab.folder.is_none() && tab.home.is_none());
        }
        assert_eq!(b.saved_pins()[0].pins.len(), 3);
        assert_invariants(&b);

        assert!(b.restore_folder(gone));
        let inside: Vec<_> = (b.current().tabs.iter())
            .filter(|t| t.folder == Some(folder))
            .map(|t| t.id)
            .collect();
        assert_eq!(inside, [a, c, b2, c2], "in their old order");
        for tab in &snapshot.current().tabs {
            assert_eq!(b.tab(tab.id), Some(tab));
        }
        assert_invariants(&b);
    }

    #[test]
    fn deleting_empty_loose_and_split_folders() {
        let mut b = Browser::default();
        let last = b.new_tab("https://last.example/".into());
        let empty = b.add_folder(true, None);
        let tabs = b.current().tabs.clone();
        let gone = b.remove_folder(empty).unwrap();
        assert!(b.current().folders.is_empty());
        assert_eq!(b.current().tabs, tabs);
        assert!(b.restore_folder(gone));
        assert_eq!(b.current().folders[0].id, empty);

        // Tabs of a folder that was never pinned do not turn into pins.
        let loose = b.add_folder(false, None);
        let x = open(&mut b, "x", Some(loose));
        let y = open(&mut b, "y", Some(loose));
        assert!(b.remove_folder(loose).is_some());
        assert_eq!(tab_ids(b.current()), [x, y, 1, last]);
        assert!(b.current().tabs.iter().all(|t| !t.pinned));

        b.select(x);
        assert!(b.split_tab(y));
        let folder = b.add_folder(true, Some(x));
        let gone = b.remove_folder(folder).unwrap();
        assert_eq!(b.panes(), [x, y]);
        assert_eq!(saved_rows(&b), [x, y]);
        // What happened to a tab in the meantime is not undone.
        b.toggle_pin(y);
        assert!(b.restore_folder(gone));
        assert_eq!(b.tab(x).unwrap().folder, Some(folder));
        assert!(!b.tab(y).unwrap().pinned && b.tab(y).unwrap().folder.is_none());
        assert_invariants(&b);
    }

    #[test]
    fn a_pin_takes_its_home_along_to_another_container_and_through_undo() {
        let (mut b, pin, _) = pinned_at_home(TabHome::Saved);
        go(&mut b, pin, "https://else.example/", "Else");
        let (index, tab) = b.remove_pin(pin).unwrap();
        let pin = b.reopen_at(tab, index);
        assert_eq!(b.tab(pin).unwrap().url, "https://else.example/");
        assert_eq!(b.saved_pins()[0].pins[0].url, HOME);
        let work = b.add_workspace("Work".into());
        assert!(b.move_tab(pin, work));
        assert_eq!(b.saved_pins()[0].pins[0].url, HOME);
        let moved = workspace(&b, work).tabs.last().unwrap().id;
        b.close(moved);
        assert_eq!(b.tab(moved).unwrap().url, HOME);
        assert_invariants(&b);
    }

    #[test]
    fn pins_from_before_homes_take_the_address_they_have() {
        let (b, pin, other) = pinned_at_home(TabHome::Grid);
        let mut value = serde_json::to_value(&b).unwrap();
        for tab in value["workspaces"][0]["tabs"].as_array_mut().unwrap() {
            tab.as_object_mut().unwrap().remove("home");
        }
        let mut old: Browser = serde_json::from_value(value).unwrap();
        old.upgrade();
        assert_eq!(old, b);
        go(&mut old, pin, "https://else.example/", "Else");
        // Taking it over again finds the home that is stored now.
        old.upgrade();
        for id in [pin, other] {
            old.close(id);
        }
        assert_eq!(old.tab(pin).unwrap().url, HOME);
        assert!(old.tab(other).is_none());
        assert_invariants(&old);
    }

    #[test]
    fn a_pinned_folder_stays_when_its_tabs_are_closed() {
        let mut b = Browser::default();
        let t = b.new_tab("https://b.example/".to_string());
        let kept = b.add_folder(true, Some(t));
        let loose = b.add_folder(false, Some(1));
        assert_eq!(b.close_all_unpinned(1), 1);
        assert_eq!(tab_ids(b.current()), [t]);
        assert!(b.folder_mut(loose).is_none());
        let gone = b.tab(t).unwrap().clone();
        b.close(t);
        assert_eq!(b.tab(t), Some(&gone));
        assert_ne!(b.current().active, t);
        assert!(b.remove_pin(t).is_some());
        assert!(b.tab(t).is_none());
        assert_eq!(b.current().folders.len(), 1);
        assert_eq!(b.current().tabs[0].url, "about:blank");
        b.folder_mut(kept).unwrap().name = "Reading".into();
        let next = Browser::from_saved_pins(&b.saved_pins());
        assert!(next.valid());
        assert_eq!(next.current().folders[0].name, "Reading");
        assert!(next.current().folders[0].pinned);
        // Reopened, it is back where it was.
        let back = b.reopen(gone);
        assert_eq!(b.tab(back).unwrap().folder, Some(kept));
        assert!(b.tab(back).unwrap().pinned);
        assert_invariants(&b);
    }

    #[test]
    fn drag_between_saved_folder_and_regular_preserves_identity_and_undo() {
        let mut b = Browser::default();
        let t = b.new_tab("https://read.example/".into());
        let other = b.new_tab("https://other.example/".into());
        let folder = b.add_folder(true, None);
        let order = [t, 1, other];
        assert!(b.arrange(&order, t, &[], TabHome::Saved));
        assert!(b.tab(t).unwrap().saved);
        assert!(b.remove_pin(other).is_none());
        for home in [TabHome::Saved, TabHome::Folder(folder)] {
            assert!(b.arrange(&order, t, &[], home));
            let kept = b.tab(t).unwrap().clone();
            assert!(kept.pinned);
            b.close(t);
            assert_eq!(b.current().active, other, "background close");
            assert_eq!(b.tab(t), Some(&kept));
            b.select(t);
            assert_eq!(b.tab(t).unwrap().url, "https://read.example/");
            b.close(t);
            assert_eq!(b.current().active, 1);
            assert_eq!(b.tab(t), Some(&kept));
            b.select(other);
            assert_invariants(&b);
        }
        assert!(b.arrange(&order, t, &[], TabHome::Regular));
        assert!(!b.tab(t).unwrap().pinned && b.tab(t).unwrap().folder.is_none());
        assert!(b.shelve(t, TabHome::Saved));
        let (index, removed) = b.remove_pin(t).unwrap();
        assert!(b.tab(t).is_none() && b.remove_pin(t).is_none());
        let back = b.reopen_at(removed, index);
        assert_eq!(tab_ids(b.current()), [back, 1, other]);
        assert!(b.tab(back).unwrap().saved);
        assert_invariants(&b);
    }

    #[test]
    fn pinned_folders_are_saved_per_container_and_merge_once() {
        let mut b = Browser::default();
        let work = b.add_workspace("Work".into());
        b.switch(work);
        let t = b.new_tab("https://linear.app/".to_string());
        let f = b.add_folder(true, Some(t));
        b.add_folder(false, None);
        b.folder_mut(f).unwrap().name = "Team".into();
        b.folder_mut(f).unwrap().open = false;
        let saved = b.saved_pins();
        assert_eq!(saved.len(), 1, "Personal has nothing to save");
        assert_eq!(
            (saved[0].folders.len(), saved[0].pins[0].folder),
            (1, Some(0))
        );

        let mut next = Browser::from_saved_pins(&saved);
        for _ in 0..2 {
            assert_invariants(&next);
            assert!(next.workspaces[0].folders.is_empty());
            let ws = &next.workspaces[1];
            assert_eq!((ws.folders.len(), ws.tabs.len()), (1, 2));
            assert_eq!(
                (ws.folders[0].name.as_str(), ws.folders[0].open),
                ("Team", false)
            );
            assert_eq!(ws.tabs[1].folder, Some(ws.folders[0].id));
            next.merge_pins(&saved);
        }
        // Files from before folders still read.
        let old = r#"[{"name":"Personal","color":"indigo","profile":null,
            "pins":[{"title":"A","url":"https://a.example/"}]}]"#;
        let pins: Vec<ContainerPins> = serde_json::from_str(old).unwrap();
        assert!(Browser::from_saved_pins(&pins).current().tabs[1].pinned);
    }

    #[test]
    fn a_session_from_before_groups_keeps_its_split() {
        let mut b = Browser::default();
        b.new_tab("https://b.example/".to_string());
        b.toggle_split();
        let mut value = serde_json::to_value(&b).unwrap();
        let ws = value["workspaces"][0].as_object_mut().unwrap();
        ws.remove("splits");
        ws.remove("folders");
        for tab in ws["tabs"].as_array_mut().unwrap() {
            tab.as_object_mut().unwrap().remove("folder");
        }
        let mut old: Browser = serde_json::from_value(value).unwrap();
        assert!(!old.valid());
        old.upgrade();
        assert_eq!(old, b);
        assert!(old.valid());
    }

    #[test]
    fn select_focuses_tab_and_ignores_stale_ids() {
        let mut b = Browser::default();
        let a = b.current().active;
        let c = b.new_tab("https://b.example/".to_string());
        assert_eq!(b.current().active, c);
        b.select(a);
        assert_eq!(b.current().active, a);
        let before = b.clone();
        b.select(a); // already focused: no-op
        assert_eq!(b, before);
        b.select(u64::MAX); // stale id: no-op
        assert_eq!(b, before);
        b.select(c);
        assert_eq!(b.current().active, c);
        assert_invariants(&b);
    }

    #[test]
    fn select_switches_current_to_the_tabs_workspace() {
        let mut b = Browser::default();
        let w1 = b.current().id;
        let w2 = b.add_workspace("Second".to_string());
        assert_eq!(b.current().id, w1, "add_workspace must not switch");
        let t2 = workspace(&b, w2).active;
        b.select(t2);
        assert_eq!(b.current().id, w2);
        assert_eq!(b.current().active, t2);
        assert_invariants(&b);
    }

    #[test]
    fn split_focus_swap_keeps_left_right_panes_stable() {
        let mut b = Browser::default();
        let a = b.current().active;
        b.new_tab("https://b.example/".to_string());
        let d = b.new_tab("https://c.example/".to_string());
        // tabs [a, _, d], focus on d; split wraps around to a
        b.toggle_split();
        assert_eq!(b.current().active, d);
        assert!(b.current().panes.contains(&a));
        let panes = b.panes().to_vec();
        assert_eq!(panes, [a, d]); // a is earlier in the list → left
        b.select(a); // focus the other pane
        assert_eq!(b.current().active, a);
        assert!(b.current().panes.contains(&d));
        assert_eq!(b.panes(), panes, "pane order must not move with focus");
        b.select(d); // and back
        assert_eq!(b.current().active, d);
        assert!(b.current().panes.contains(&a));
        assert_eq!(b.panes(), panes);
        assert_invariants(&b);
    }

    #[test]
    fn split_of_adjacent_tabs_swaps_focus_in_place() {
        let mut b = Browser::default();
        let a = b.current().active;
        let c = b.new_tab("https://b.example/".to_string());
        // tabs [a, c], focus on c; split wraps around to a
        b.toggle_split();
        assert!(b.current().panes.contains(&a));
        assert_eq!(b.panes(), &[a, c]);
        b.select(a);
        assert_eq!(b.current().active, a);
        assert!(b.current().panes.contains(&c));
        assert_eq!(b.panes(), &[a, c], "left/right stay put");
        assert_invariants(&b);
    }

    #[test]
    fn toggle_split_picks_next_tab_after_active() {
        let mut b = Browser::default();
        b.new_tab("https://b.example/".to_string());
        let c = b.new_tab("https://c.example/".to_string());
        let d = b.new_tab("https://d.example/".to_string());
        b.select(c); // focus the middle tab
        b.toggle_split(); // next after c is d
        assert_eq!(b.current().active, c);
        assert!(b.current().panes.contains(&d));
        assert_eq!(b.panes(), &[c, d]); // c before d in list → left
        assert_invariants(&b);
    }

    #[test]
    fn toggle_split_needs_two_tabs_and_toggles_off() {
        let mut b = Browser::default();
        let before = b.clone();
        b.toggle_split(); // only one tab: no-op
        assert_eq!(b, before);
        b.new_tab("https://b.example/".to_string());
        b.toggle_split();
        assert!(b.panes().len() == 2);
        let active = b.current().active;
        b.toggle_split(); // back off
        assert_eq!(b.current().panes.len(), 1);
        assert_eq!(b.current().active, active);
        assert_eq!(b.panes(), &[active]);
        assert_invariants(&b);
    }

    #[test]
    fn select_shows_a_tab_of_no_split_alone() {
        let mut b = Browser::default();
        let a = b.current().active;
        let c = b.new_tab("https://b.example/".to_string());
        let d = b.new_tab("https://c.example/".to_string());
        b.select(a);
        b.toggle_split(); // next after a is c
        assert_eq!(b.panes(), &[a, c]);
        b.select(d);
        assert_eq!((b.panes(), b.current().active), (&[d][..], d));
        b.select(c);
        assert_eq!((b.panes(), b.current().active), (&[a, c][..], c));
        assert_invariants(&b);
    }

    #[test]
    fn close_focused_tab_moves_focus_to_next_then_previous() {
        let mut b = Browser::default();
        let a = b.current().active;
        let c = b.new_tab("https://b.example/".to_string());
        let d = b.new_tab("https://c.example/".to_string());
        // tabs [a, c, d], focus on d (last)
        b.close(d);
        assert_eq!(tab_ids(b.current()), vec![a, c]);
        assert_eq!(b.current().active, c, "last tab closed → previous focused");
        b.close(c);
        assert_eq!(tab_ids(b.current()), vec![a]);
        assert_eq!(b.current().active, a);
        // middle tab: next gains focus
        let e = b.new_tab("https://d.example/".to_string());
        let f = b.new_tab("https://e.example/".to_string());
        b.select(e);
        b.close(e);
        assert_eq!(tab_ids(b.current()), vec![a, f]);
        assert_eq!(b.current().active, f, "middle tab closed → next focused");
        assert_invariants(&b);
    }

    #[test]
    fn close_split_pane_ends_split_and_keeps_focus() {
        let mut b = Browser::default();
        let a = b.current().active;
        let c = b.new_tab("https://b.example/".to_string());
        b.toggle_split(); // tabs [a, c], focus c, split a
        assert!(b.current().panes.contains(&a));
        b.close(a); // close the unfocused split pane
        assert_eq!(b.current().panes.len(), 1);
        assert_eq!(b.current().active, c);
        assert_eq!(tab_ids(b.current()), vec![c]);
        assert_invariants(&b);
    }

    #[test]
    fn close_focused_pane_of_split_focuses_the_other_pane() {
        let mut b = Browser::default();
        let a = b.current().active;
        let c = b.new_tab("https://b.example/".to_string());
        b.toggle_split(); // focus c, split a
        b.close(c); // close the focused pane
        assert_eq!(b.current().active, a);
        assert_eq!(b.current().panes.len(), 1);
        assert_eq!(tab_ids(b.current()), vec![a]);
        assert_eq!(b.panes(), &[a]);
        assert_invariants(&b);
    }

    #[test]
    fn close_last_tab_substitutes_a_fresh_blank_tab() {
        let mut b = Browser::default();
        let a = b.current().active;
        b.close(a);
        let ws = b.current();
        assert_eq!(ws.tabs.len(), 1, "workspace must never be empty");
        let t = &ws.tabs[0];
        assert_ne!(t.id, a, "ids are never reused");
        assert_eq!(t.url, "about:blank");
        assert_eq!(t.title, "New Tab");
        assert_eq!(ws.active, t.id);
        assert_eq!(ws.panes.len(), 1);
        assert_eq!(b.panes(), &[t.id]);
        assert_invariants(&b);
    }

    #[test]
    fn close_ignores_stale_ids() {
        let mut b = Browser::default();
        let before = b.clone();
        b.close(u64::MAX);
        assert_eq!(b, before);
    }

    #[test]
    fn close_in_background_workspace_keeps_current() {
        let mut b = Browser::default();
        let w1 = b.current().id;
        let w2 = b.add_workspace("Second".to_string());
        b.switch(w2);
        let t0 = workspace(&b, w2).tabs[0].id;
        let t1 = b.new_tab("https://b.example/".to_string());
        b.switch(w1);
        b.close(t1); // background workspace's focused tab
        assert_eq!(b.current().id, w1);
        let ws2 = workspace(&b, w2);
        assert_eq!(tab_ids(ws2), vec![t0]);
        assert_eq!(ws2.active, t0, "focus moves to the neighbor");
        // closing its last tab substitutes a fresh blank tab
        b.close(t0);
        let ws2 = workspace(&b, w2);
        assert_eq!(ws2.tabs.len(), 1);
        assert_ne!(ws2.tabs[0].id, t0);
        assert_eq!(b.current().id, w1);
        assert_invariants(&b);
    }

    #[test]
    fn move_tab_reloads_under_a_new_id_and_preserves_title_url_and_pin() {
        let mut b = Browser::default();
        let personal = b.current().id;
        let work = b.add_workspace("Work".into());
        let t = b.new_tab("https://example.com/".into());
        b.tab_mut(t).unwrap().title = "Example".into();
        b.toggle_pin(t);
        b.select(t);
        let work_active = workspace(&b, work).active;
        let work_panes = workspace(&b, work).panes.clone();
        assert!(b.move_tab(t, work));
        assert!(b.tab(t).is_none(), "the old id is retired");
        let ws = workspace(&b, work);
        let moved = ws.tabs.last().unwrap();
        assert_ne!(moved.id, t, "the move reloads under a new id");
        assert_eq!(moved.title, "Example");
        assert_eq!(moved.url, "https://example.com/");
        assert!(moved.pinned);
        assert!(!ws.panes.contains(&moved.id), "the tab lands dormant");
        assert_eq!(ws.active, work_active, "destination focus untouched");
        assert_eq!(ws.panes, work_panes, "destination panes untouched");
        assert_eq!(b.current, personal, "current workspace untouched");
        // the source is repaired exactly as close() would leave it
        assert_eq!(tab_ids(b.current()), vec![1]);
        assert_eq!(b.current().active, 1);
        assert_eq!(b.panes(), &[1]);
        assert_invariants(&b);
    }

    #[test]
    fn move_tab_out_of_a_split_keeps_the_remaining_panes_stable() {
        let mut b = Browser::default();
        let a = b.current().active;
        let c = b.new_tab("https://b.example/".into());
        b.toggle_split(); // panes [a, c], focus c
        let work = b.add_workspace("Work".into());
        // the unfocused split pane leaves; focus and the remaining pane stay
        assert!(b.move_tab(a, work));
        assert_eq!(b.panes(), &[c]);
        assert_eq!(b.current().active, c);
        assert_eq!(tab_ids(b.current()), vec![c]);
        // split again, then move the focused pane; its neighbor gains focus
        let d = b.new_tab("https://d.example/".into());
        b.select(c);
        b.toggle_split(); // panes [c, d], focus c
        assert!(b.move_tab(c, work));
        assert_eq!(tab_ids(b.current()), vec![d]);
        assert_eq!(b.current().active, d);
        assert_eq!(b.panes(), &[d]);
        assert_eq!(workspace(&b, work).tabs.len(), 3);
        assert_invariants(&b);
    }

    #[test]
    fn move_tab_last_tab_substitutes_a_blank_in_the_source() {
        let mut b = Browser::default();
        let work = b.add_workspace("Work".into());
        b.switch(work);
        let only = b.current().active;
        assert!(b.move_tab(only, 1));
        let ws = workspace(&b, work);
        assert_eq!(ws.tabs.len(), 1, "workspace must never be empty");
        assert_ne!(ws.tabs[0].id, only);
        assert_eq!(ws.tabs[0].url, "about:blank");
        assert_eq!(ws.active, ws.tabs[0].id);
        assert_eq!(ws.panes, vec![ws.tabs[0].id]);
        assert_invariants(&b);
    }

    #[test]
    fn move_tab_rejects_stale_ids_and_the_same_workspace() {
        let mut b = Browser::default();
        let personal = b.current().id;
        let t = b.current().active;
        let before = b.clone();
        assert!(!b.move_tab(u64::MAX, personal));
        assert!(!b.move_tab(t, u64::MAX));
        assert!(!b.move_tab(t, personal), "already there: no-op");
        assert_eq!(b, before);
    }

    #[test]
    fn remove_workspace_protects_personal_and_the_last_workspace() {
        let mut b = Browser::default();
        let personal = b.current().id;
        let before = b.clone();
        assert!(!b.remove_workspace(personal), "Personal is protected");
        assert!(!b.remove_workspace(u64::MAX));
        assert_eq!(b, before);
        let work = b.add_workspace("Work".into());
        b.switch(work);
        assert!(b.remove_workspace(work));
        assert_eq!(b.workspaces.len(), 1);
        assert_eq!(b.current, personal, "current falls back to the survivor");
        assert!(!b.remove_workspace(personal), "the last workspace stays");
        assert_invariants(&b);
    }

    #[test]
    fn remove_workspace_drops_its_tabs_and_keeps_current_otherwise() {
        let mut b = Browser::default();
        let personal = b.current().id;
        let work = b.add_workspace("Work".into());
        let play = b.add_workspace("Play".into());
        let t = workspace(&b, work).active;
        assert!(b.remove_workspace(work));
        assert!(b.tab(t).is_none(), "the container's tabs are dropped");
        assert_eq!(b.current, personal);
        let ids: Vec<WorkspaceId> = b.workspaces.iter().map(|w| w.id).collect();
        assert_eq!(ids, vec![personal, play]);
        assert_invariants(&b);
    }

    #[test]
    fn new_workspaces_take_the_first_unused_color_and_a_unique_profile() {
        let mut b = Browser::default();
        assert_eq!(b.current().color, "indigo");
        assert_eq!(b.current().profile, None);
        let mut profiles = HashSet::new();
        for (i, color) in ["sky", "teal", "moss", "amber", "rust", "rose", "plum"]
            .iter()
            .enumerate()
        {
            let id = b.add_workspace(format!("W{i}"));
            let ws = workspace(&b, id);
            assert_eq!(&ws.color, color);
            profiles.insert(ws.profile.expect("new containers get a profile"));
        }
        assert_eq!(profiles.len(), 7, "profile ids are unique");
        let extra = b.add_workspace("W7".into());
        assert_eq!(
            workspace(&b, extra).color,
            "indigo",
            "all eight colors used → cycles"
        );
        assert_invariants(&b);
    }

    #[test]
    fn the_tour_adds_containers_without_opening_one() {
        let mut b = Browser::default();
        let here = b.current().id;
        let pair = |name: &str, color: &str| (name.to_string(), color.to_string());
        assert!(b.seed(vec![
            pair("Work", "rust"),
            pair("work", "moss"),
            pair("  ", "moss"),
            pair("School", "no such color"),
        ]));
        let all: Vec<_> = (b.workspaces.iter())
            .map(|w| (w.name.as_str(), w.color.as_str()))
            .collect();
        assert_eq!(
            all,
            [("Personal", "indigo"), ("Work", "rust"), ("School", "sky")]
        );
        assert_eq!(b.current().id, here);
        assert!(b.workspaces[1].profile.is_some());
        assert!(!b.seed(vec![pair("WORK", "rust")]), "a second tour");
        assert_invariants(&b);
    }

    #[test]
    fn valid_accepts_every_reachable_state() {
        assert!(Browser::default().valid());
        assert!(Browser::first_run().valid());
        let mut b = Browser::first_run();
        let work = b.add_workspace("Work".into());
        let t = b.new_tab("https://example.com/".into());
        b.toggle_split();
        assert!(b.move_tab(t, work));
        b.toggle_pin(b.current().active);
        b.switch(work);
        b.close(b.current().active);
        assert!(b.valid());
    }

    #[test]
    fn valid_rejects_malformed_states_without_panicking() {
        let good = Browser::first_run();

        let mut b = good.clone();
        b.workspaces.clear();
        assert!(!b.valid(), "no workspaces");

        let mut b = good.clone();
        b.current = u64::MAX;
        assert!(!b.valid(), "current names no workspace");

        let mut b = good.clone();
        b.add_workspace("A".into());
        let dup = b.workspaces[0].id;
        b.workspaces[1].id = dup;
        assert!(!b.valid(), "duplicate workspace ids");

        let mut b = good.clone();
        b.workspaces[0].tabs.clear();
        assert!(!b.valid(), "empty workspace");

        let mut b = good.clone();
        b.workspaces[0].active = u64::MAX;
        assert!(!b.valid(), "active tab missing");

        let mut b = good.clone();
        b.workspaces[0].panes.clear();
        assert!(!b.valid(), "no panes");

        let mut b = good.clone();
        b.workspaces[0].panes = vec![1, 1];
        assert!(!b.valid(), "duplicate panes");

        let mut b = good.clone();
        b.workspaces[0].panes = vec![1, 999];
        assert!(!b.valid(), "pane names a missing tab");

        let mut b = good.clone();
        b.workspaces[0].panes = vec![1, 2, 3, 4, 2];
        assert!(!b.valid(), "more panes than MAX_PANES");

        let split = |panes: &[TabId]| Split {
            panes: panes.to_vec(),
            shape: Shape::Left,
        };
        for (splits, why) in [
            (vec![split(&[1])], "a split of one"),
            (vec![split(&[1, 1])], "a tab twice in a split"),
            (vec![split(&[1, 99])], "a split names a missing tab"),
            (vec![split(&[1, 2]), split(&[2, 3])], "a tab in two splits"),
            (vec![split(&[1, 2])], "the visible panes are not the split"),
        ] {
            let mut b = good.clone();
            b.workspaces[0].splits = splits;
            assert!(!b.valid(), "{why}");
        }

        let mut b = good.clone();
        b.workspaces[0].tabs[0].folder = Some(99);
        assert!(!b.valid(), "a tab names a missing folder");

        let mut b = good.clone();
        b.add_folder(true, Some(1));
        b.workspaces[0].tabs[0].pinned = false;
        assert!(!b.valid(), "a loose tab in a pinned folder");

        let mut b = good.clone();
        b.add_folder(true, None);
        b.workspaces[0].folders[0].id = 1;
        assert!(!b.valid(), "a folder with the id of a tab");

        let mut b = good.clone();
        b.add_workspace("A".into());
        b.workspaces[1].tabs[0].id = 1;
        assert!(!b.valid(), "duplicate tab id across workspaces");

        let mut b = good.clone();
        b.workspaces[0].color = "chartreuse".into();
        assert!(!b.valid(), "unknown color");

        let mut b = good.clone();
        b.add_workspace("A".into());
        b.add_workspace("B".into());
        let p = b.workspaces[1].profile;
        b.workspaces[2].profile = p;
        assert!(!b.valid(), "duplicate profile id");

        let mut b = good.clone();
        b.add_workspace("A".into());
        b.workspaces[1].profile = None;
        assert!(!b.valid(), "a second Personal");

        let mut b = good.clone();
        b.workspaces[0].profile = Some([7; 16]);
        assert!(!b.valid(), "no Personal at all");

        let mut b = good.clone();
        b.next_tab_id = 1;
        assert!(!b.valid(), "next_tab_id collides with a live tab");

        let mut b = good.clone();
        b.next_workspace_id = 1;
        assert!(
            !b.valid(),
            "next_workspace_id collides with a live workspace"
        );

        assert!(good.valid(), "the unmodified state stays valid");
    }

    #[test]
    fn serde_round_trip_preserves_the_whole_state() {
        let mut b = Browser::first_run();
        let work = b.add_workspace("Work".into());
        let t = b.new_tab("https://example.com/".into());
        b.tab_mut(t).unwrap().title = "Example".into();
        b.toggle_pin(t);
        assert!(b.move_tab(t, work));
        b.switch(work);
        let json = serde_json::to_string(&b).unwrap();
        let back: Browser = serde_json::from_str(&json).unwrap();
        assert_eq!(back, b);
        assert!(back.valid());
    }

    #[test]
    fn serde_rejects_incomplete_json_and_valid_catches_broken_invariants() {
        assert!(serde_json::from_str::<Browser>("{}").is_err());
        assert!(serde_json::from_str::<Browser>("not json").is_err());
        // Complete shape but broken invariants: deserializes fine, and
        // valid() is what catches it.
        let mut value = serde_json::to_value(Browser::default()).unwrap();
        value["workspaces"][0]["color"] = serde_json::json!("chartreuse");
        let b: Browser = serde_json::from_value(value).unwrap();
        assert!(!b.valid());
    }

    #[test]
    fn add_workspace_starts_with_blank_tab_and_does_not_switch() {
        let mut b = Browser::default();
        let w1 = b.current().id;
        let w2 = b.add_workspace("Second".to_string());
        assert_ne!(w1, w2);
        assert_eq!(b.current().id, w1);
        assert_eq!(b.workspaces.len(), 2);
        let t2 = {
            let ws2 = workspace(&b, w2);
            assert_eq!(ws2.name, "Second");
            assert_eq!(ws2.tabs.len(), 1);
            assert_eq!(ws2.tabs[0].url, "about:blank");
            assert_eq!(ws2.active, ws2.tabs[0].id);
            assert_eq!(ws2.panes.len(), 1);
            ws2.active
        };
        b.switch(w2);
        assert_eq!(b.current().id, w2);
        assert_eq!(b.panes(), &[t2]);
        assert_invariants(&b);
    }

    #[test]
    fn switch_ignores_stale_ids() {
        let mut b = Browser::default();
        let before = b.clone();
        b.switch(u64::MAX);
        assert_eq!(b, before);
    }

    #[test]
    fn closing_a_pin_shows_new_tab_and_selecting_it_reuses_the_pin() {
        let mut b = Browser::default();
        let start = b.current().active;
        let pin = b.new_tab("https://pinned.example/".into());
        b.toggle_pin(pin);
        let saved = b.saved_pins();
        let reg = b.new_tab("https://regular.example/".into());

        // A background close and a foreground close both land on New Tab.
        for _ in 0..2 {
            b.close(pin);
            assert_eq!(b.panes(), [start]);
            assert_eq!(tab_ids(b.current()), [start, pin, reg]);
            assert_eq!(b.saved_pins(), saved);
            b.select(pin);
            assert_eq!(b.panes(), [pin]);
        }
        b.close(start);
        b.close(reg);
        b.close(pin);
        let blank = b.current().active;
        assert_eq!(b.tab(blank).unwrap().url, "about:blank");
        assert_eq!(tab_ids(b.current()), [pin, blank]);
        b.toggle_pin(pin);
        assert!(b.saved_pins().is_empty());
        b.close(pin);
        assert_eq!(tab_ids(b.current()), [blank]);
        assert_invariants(&b);
    }

    #[test]
    fn restoring_a_split_with_a_pin_keeps_it_dormant_until_selection() {
        let mut b = Browser::default();
        let pin = b.new_tab("https://pin.example/".into());
        b.toggle_pin(pin);
        b.select(1);
        assert!(b.split_tab(pin));
        b.select(1);
        let split = b.panes().to_vec();
        b.rest_pins();
        let blank = b.current().active;
        assert_ne!(blank, 1, "the blank pane belongs to a split");
        assert_eq!(b.panes(), [blank]);
        b.select(pin);
        assert_eq!(b.panes(), split);
        b.close(pin);
        assert_eq!(b.current().splits().len(), 0);
        assert_eq!(b.panes(), [1]);
        assert!(b.tab(pin).unwrap().pinned);
        assert_invariants(&b);
    }

    #[test]
    fn close_all_unpinned_preserves_pins_per_container() {
        let mut b = Browser::default();
        let personal = b.current().id;
        let p1 = b.new_tab("https://p1.example/".to_string());
        let p2 = b.new_tab("https://p2.example/".to_string());
        b.toggle_pin(p1);
        b.toggle_pin(p2);
        let _r1 = b.new_tab("https://r1.example/".to_string());
        let _r2 = b.new_tab("https://r2.example/".to_string());

        let work = b.add_workspace("Work".to_string());
        b.switch(work);
        let wp = b.new_tab("https://work-pin.example/".to_string());
        b.toggle_pin(wp);
        let _wr = b.new_tab("https://work-reg.example/".to_string());

        assert_eq!(b.close_all_unpinned(personal), 3); // blank + r1 + r2
        assert_eq!(tab_ids(workspace(&b, personal)), vec![p1, p2]);
        assert_eq!(workspace(&b, personal).active, p1);
        assert_eq!(workspace(&b, personal).panes, vec![p1]);
        assert_eq!(b.close_all_unpinned(personal), 0);

        // Work container unaffected until explicitly closed.
        assert_eq!(workspace(&b, work).tabs.len(), 3);
        assert_eq!(b.close_all_unpinned(work), 2);
        assert_eq!(tab_ids(workspace(&b, work)), vec![wp]);
        assert_eq!(workspace(&b, work).active, wp);
        assert_eq!(b.close_all_unpinned(u64::MAX), 0);
        assert_invariants(&b);
    }

    #[test]
    fn close_all_unpinned_without_pins_leaves_one_blank_tab() {
        let mut b = Browser::default();
        let ws = b.current().id;
        assert_eq!(b.close_all_unpinned(ws), 0, "sole blank tab stays put");
        b.new_tab("https://a.example/".to_string());
        b.new_tab("https://b.example/".to_string());
        assert_eq!(b.close_all_unpinned(ws), 3);
        assert_eq!(b.current().tabs.len(), 1);
        assert_eq!(b.current().tabs[0].url, "about:blank");
        assert_invariants(&b);
    }

    #[test]
    fn saved_pins_merge_and_from_saved_pins_survive_restore_disabled() {
        let mut b = Browser::first_run();
        let google = b.current().tabs[1].id;
        b.toggle_pin(google);
        let custom = b.new_tab("https://docs.rs/".to_string());
        b.tab_mut(custom).unwrap().title = "Docs".to_string();
        b.toggle_pin(custom);

        let work = b.add_workspace("Work".to_string());
        b.switch(work);
        let work_profile = b.current().profile;
        let wp = b.new_tab("https://linear.app/".to_string());
        b.tab_mut(wp).unwrap().title = "Linear".to_string();
        b.toggle_pin(wp);
        b.new_tab("https://ephemeral.example/".to_string());

        let snapshot = b.saved_pins();
        assert_eq!(snapshot.len(), 2);

        // Fresh browser with restore disabled keeps only pinned tabs and profiles.
        let fresh = Browser::from_saved_pins(&snapshot);
        assert!(fresh.valid());
        assert_eq!(fresh.workspaces.len(), 2);
        let p_ws = &fresh.workspaces[0];
        assert_eq!(p_ws.profile, None);
        assert_eq!(
            p_ws.tabs
                .iter()
                .map(|t| (t.url.as_str(), t.pinned))
                .collect::<Vec<_>>(),
            vec![
                ("about:blank", false),
                ("https://www.google.com/", true),
                ("https://docs.rs/", true),
            ]
        );
        assert_eq!(p_ws.active, p_ws.tabs[0].id);
        let w_ws = &fresh.workspaces[1];
        assert_eq!(w_ws.name, "Work");
        assert_eq!(w_ws.profile, work_profile);
        assert_eq!(w_ws.tabs.len(), 2);
        assert_eq!(w_ws.active, w_ws.tabs[0].id);
        assert_eq!(w_ws.tabs[1].url, "https://linear.app/");
        assert!(w_ws.tabs[1].pinned);

        // Merging into first_run promotes matching starter tab instead of duplicating.
        let mut fallback = Browser::first_run();
        fallback.merge_pins(&snapshot);
        assert_eq!(
            fallback.workspaces[0]
                .tabs
                .iter()
                .filter(|t| t.url == "https://www.google.com/")
                .count(),
            1
        );
        assert!(
            fallback.workspaces[0]
                .tabs
                .iter()
                .find(|t| t.url == "https://www.google.com/")
                .unwrap()
                .pinned
        );
        // Merging again is idempotent.
        let count_before = fallback.workspaces[0].tabs.len();
        fallback.merge_pins(&snapshot);
        assert_eq!(fallback.workspaces[0].tabs.len(), count_before);
        assert_invariants(&fallback);
    }

    #[test]
    fn toggle_pin_flips_the_flag_without_reordering() {
        let mut b = Browser::default();
        let a = b.current().active;
        let before = b.clone();
        b.toggle_pin(a);
        assert!(b.tab(a).unwrap().pinned);
        assert_eq!(tab_ids(b.current()), vec![a], "list order unchanged");
        b.toggle_pin(a);
        assert!(!b.tab(a).unwrap().pinned);
        assert_eq!(b, before, "two flips restore the original state");
        b.toggle_pin(u64::MAX); // stale: no-op
        assert_eq!(b, before);
    }

    #[test]
    fn tab_lookup_spans_all_workspaces() {
        let mut b = Browser::default();
        let w2 = b.add_workspace("Second".to_string());
        let t2 = workspace(&b, w2).active;
        let t1 = b.current().active;
        assert_ne!(t1, t2);
        assert_eq!(b.tab(t2).unwrap().url, "about:blank");
        b.tab_mut(t2).unwrap().title = "Edited".to_string();
        assert_eq!(b.tab(t2).unwrap().title, "Edited");
        assert_eq!(workspace(&b, w2).tabs[0].title, "Edited");
        assert!(b.tab(u64::MAX).is_none());
        assert!(b.tab_mut(u64::MAX).is_none());
    }

    #[test]
    fn ids_are_unique_across_workspaces_and_never_reused() {
        let mut b = Browser::default();
        let t1 = b.current().active;
        let w2 = b.add_workspace("Second".to_string());
        let t2 = b.new_tab("https://a.example/".to_string()); // current workspace
        b.switch(w2);
        let t3 = b.new_tab("https://b.example/".to_string());
        b.close(t3);
        let t4 = b.new_tab("https://c.example/".to_string());
        assert_ne!(t4, t3, "closed ids are not reused");
        let all: Vec<TabId> = b
            .workspaces
            .iter()
            .flat_map(|w| w.tabs.iter().map(|t| t.id))
            .collect();
        let mut unique = all.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), all.len(), "duplicate tab ids");
        for id in [t1, t2, t4] {
            assert!(all.contains(&id));
        }
        assert_invariants(&b);
    }

    #[test]
    fn titles_are_derived_from_the_url() {
        assert_eq!(title_for("about:blank"), "New Tab");
        assert_eq!(title_for("https://example.com/path?q=1"), "example.com");
        assert_eq!(title_for("https://example.com"), "example.com");
        assert_eq!(title_for("http://example.com:8080/x"), "example.com:8080");
        assert_eq!(title_for("example.com/x"), "example.com");
        assert_eq!(title_for(""), "");
    }

    #[test]
    fn invariants_hold_under_deterministic_pseudo_random_ops() {
        let mut b = Browser::default();
        let mut rng = 0x2545_F491_4F6C_DD1D_u64;
        let mut next = || {
            // xorshift64: deterministic across runs and platforms
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            (rng >> 32) as u32
        };
        for _ in 0..4000 {
            let tabs: Vec<TabId> = b
                .workspaces
                .iter()
                .flat_map(|w| w.tabs.iter().map(|t| t.id))
                .collect();
            let spaces: Vec<WorkspaceId> = b.workspaces.iter().map(|w| w.id).collect();
            let pick_tab = |r: u32| tabs[(r as usize) % tabs.len()];
            let folders: Vec<_> = b.current().folders.iter().map(|f| f.id).collect();
            let pick_folder =
                |r: u32| (!folders.is_empty()).then(|| folders[(r as usize) % folders.len()]);
            match next() % 20 {
                0 => {
                    b.new_tab(format!("https://t{}.example/", next()));
                }
                1 => b.select(pick_tab(next())),
                2 => b.close(pick_tab(next())),
                3 => b.toggle_pin(pick_tab(next())),
                4 => b.toggle_split(),
                5 => {
                    b.add_workspace(format!("W{}", next()));
                }
                6 => b.switch(spaces[(next() as usize) % spaces.len()]),
                7 => {
                    // stale ids must all be no-ops
                    b.select(u64::MAX);
                    b.close(u64::MAX);
                    b.toggle_pin(u64::MAX);
                    b.switch(u64::MAX);
                    b.move_tab(u64::MAX, u64::MAX);
                    b.remove_workspace(u64::MAX);
                }
                8 => {
                    let id = pick_tab(next());
                    let dest = spaces[(next() as usize) % spaces.len()];
                    b.move_tab(id, dest);
                }
                9 => {
                    let dest = spaces[(next() as usize) % spaces.len()];
                    b.remove_workspace(dest);
                }
                10 | 11 => {
                    b.split_tab(pick_tab(next()));
                }
                12 => {
                    b.unsplit(pick_tab(next()));
                }
                13 => {
                    let mut panes = b.panes().to_vec();
                    panes.rotate_left(1);
                    b.tile(&panes, Shape::ALL[(next() as usize) % 4]);
                }
                14 => {
                    b.add_folder(next() % 2 == 0, Some(pick_tab(next())));
                }
                15 => {
                    b.shelve(pick_tab(next()), pick_folder(next()));
                }
                16 => {
                    if let Some(id) = pick_folder(next()) {
                        b.pin_folder(id, next() % 2 == 0);
                        b.folder_mut(id).unwrap().open = next() % 2 == 0;
                    }
                }
                17 => {
                    let count = b.current().tabs.len();
                    let gone = b.remove_folder(pick_folder(next()).unwrap_or(u64::MAX));
                    assert_eq!(b.current().tabs.len(), count, "no tab is lost");
                    assert_invariants(&b);
                    if let Some(gone) = gone.filter(|_| next() % 2 == 0) {
                        if next() % 2 == 0 {
                            b.close(pick_tab(next()));
                            b.toggle_pin(pick_tab(next()));
                        }
                        assert!(b.restore_folder(gone));
                        assert_invariants(&b);
                    }
                    if next() % 8 == 0 {
                        b.close_all_unpinned(b.current);
                    }
                }
                18 => {
                    if let Some((index, tab)) = b.remove_pin(pick_tab(next())) {
                        assert_invariants(&b);
                        if next() % 2 == 0 {
                            b.remove_folder(pick_folder(next()).unwrap_or(u64::MAX));
                        }
                        b.reopen_at(tab, index);
                    }
                }
                _ => {
                    let id = pick_tab(next());
                    b.select(id);
                    b.toggle_split();
                }
            }
            assert_invariants(&b);
        }
    }
}
