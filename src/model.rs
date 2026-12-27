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
//! - Every workspace has 1–4 distinct visible panes including its active tab.
//! - Moving focus among visible panes leaves their positions unchanged.
//! - Tab ids are unique across all workspaces and never reused; the
//!   `next_*_id` counters always exceed every live id.
//! - Every workspace color is one of [`COLORS`]; profile ids are unique and
//!   exactly one workspace — Personal — has `profile: None`.
//! - [`Browser::remove_workspace`] never removes Personal or the last
//!   remaining workspace.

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
}

/// Persistent record of a pinned tab inside a container.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedPin {
    pub title: String,
    pub url: String,
}

/// Persistent pins belonging to one container, keyed by its profile
/// (`None` for Personal, `Some(profile)` for isolated containers).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContainerPins {
    pub name: String,
    pub color: String,
    pub profile: Option<[u8; 16]>,
    pub pins: Vec<SavedPin>,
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
    /// Ordered visible tab IDs, including the active tab.
    panes: Vec<TabId>,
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
    fn focus(&mut self, id: TabId) {
        if !self.panes.contains(&id) {
            let slot = self.panes.iter_mut().find(|p| **p == self.active).unwrap();
            *slot = id;
        }
        self.active = id;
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
        };
        let workspace = Workspace {
            id: 1,
            name: "Personal".to_string(),
            color: COLORS[0].to_string(),
            profile: None,
            tabs: vec![tab],
            active: 1,
            panes: vec![1],
        };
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
            if w.tabs.is_empty() || !w.tabs.iter().any(|t| t.id == w.active) {
                return false;
            }
            if !(1..=MAX_PANES).contains(&w.panes.len()) || !w.panes.contains(&w.active) {
                return false;
            }
            let mut panes = HashSet::new();
            for id in &w.panes {
                if !panes.insert(*id) || !w.tabs.iter().any(|t| t.id == *id) {
                    return false;
                }
            }
            for t in &w.tabs {
                if !tab_ids.insert(t.id) || t.id >= self.next_tab_id {
                    return false;
                }
            }
        }
        personal == 1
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
    /// it. When split view is on, the new tab replaces the focused pane and
    /// the split pane stays visible. Returns the new tab's id.
    pub fn new_tab(&mut self, url: String) -> TabId {
        let id = self.fresh_tab_id();
        let tab = Tab {
            id,
            title: title_for(&url),
            url,
            pinned: false,
        };
        let ws = self.current_mut();
        ws.tabs.push(tab);
        ws.focus(id);
        id
    }

    /// Focus the tab `id`, switching `current` to its workspace first when
    /// the tab lives in a background workspace. In split view, selecting
    /// the split tab swaps focus between the two panes (pane positions stay
    /// stable); selecting any other tab replaces the focused pane and keeps
    /// the split pane. Stale id: no-op.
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

    /// Remove one pane, keeping its neighbors in place. Pinned tabs are
    /// protected and remain in the saved section until unpinned. The last
    /// unpinned tab of a workspace is replaced with a blank tab.
    pub fn close(&mut self, id: TabId) {
        let Some(wi) = self
            .workspaces
            .iter()
            .position(|w| w.tabs.iter().any(|t| t.id == id))
        else {
            return;
        };
        if self.workspaces[wi]
            .tabs
            .iter()
            .any(|t| t.id == id && t.pinned)
        {
            return;
        }
        let ws = &mut self.workspaces[wi];
        let ti = ws.tabs.iter().position(|t| t.id == id).unwrap();
        ws.tabs.remove(ti);
        ws.panes.retain(|&p| p != id);
        if ws.tabs.is_empty() {
            let tab = self.fresh_blank_tab();
            let ws = &mut self.workspaces[wi];
            ws.active = tab.id;
            ws.panes.push(tab.id);
            ws.tabs.push(tab);
        } else if ws.active == id {
            if ws.panes.is_empty() {
                ws.panes.push(ws.tabs[ti.min(ws.tabs.len() - 1)].id);
            }
            ws.active = ws.panes[0];
        }
    }

    /// Close all unpinned tabs in `workspace`, keeping every pinned tab
    /// intact. If the workspace has no pinned tabs, replaces the unpinned
    /// tabs with a single fresh `about:blank` tab (leaving an already-sole
    /// blank tab untouched). Returns the number of tabs removed.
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
        if ws.tabs.is_empty() {
            let tab = self.fresh_blank_tab();
            let ws = &mut self.workspaces[wi];
            ws.active = tab.id;
            ws.panes = vec![tab.id];
            ws.tabs.push(tab);
        } else {
            ws.panes.retain(|id| ws.tabs.iter().any(|t| t.id == *id));
            if ws.panes.is_empty() {
                ws.panes.push(ws.tabs[0].id);
            }
            if !ws.panes.contains(&ws.active) {
                ws.active = ws.panes[0];
            }
        }
        removed
    }

    /// Snapshot every container's pinned tabs for separate persistence so
    /// saved pins survive close-all and restarts even when session restore
    /// is disabled.
    pub fn saved_pins(&self) -> Vec<ContainerPins> {
        self.workspaces
            .iter()
            .filter_map(|w| {
                let pins: Vec<SavedPin> = w
                    .tabs
                    .iter()
                    .filter(|t| t.pinned)
                    .map(|t| SavedPin {
                        title: t.title.clone(),
                        url: t.url.clone(),
                    })
                    .collect();
                if pins.is_empty() {
                    return None;
                }
                Some(ContainerPins {
                    name: w.name.clone(),
                    color: w.color.clone(),
                    profile: w.profile,
                    pins,
                })
            })
            .collect()
    }

    /// Merge persisted pins into this browser without duplicating URLs or
    /// creating duplicate profiles. Missing isolated containers are
    /// recreated with their original profile id, name, and valid color.
    pub fn merge_pins(&mut self, saved: &[ContainerPins]) {
        for entry in saved {
            if entry.pins.is_empty() {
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
                    let active = blank.id;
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
                    self.workspaces.push(Workspace {
                        id,
                        name,
                        color,
                        profile: Some(profile),
                        tabs: vec![blank],
                        active,
                        panes: vec![active],
                    });
                    self.workspaces.len() - 1
                }
            };
            for pin in &entry.pins {
                if let Some(existing) = self.workspaces[wi]
                    .tabs
                    .iter_mut()
                    .find(|t| t.pinned && t.url == pin.url)
                {
                    if !pin.title.is_empty() {
                        existing.title = pin.title.clone();
                    }
                    continue;
                }
                if pin.url != "about:blank" {
                    if let Some(existing) = self.workspaces[wi]
                        .tabs
                        .iter_mut()
                        .find(|t| !t.pinned && t.url == pin.url)
                    {
                        existing.pinned = true;
                        if !pin.title.is_empty() {
                            existing.title = pin.title.clone();
                        }
                        continue;
                    }
                }
                let id = self.fresh_tab_id();
                let title = if pin.title.is_empty() {
                    title_for(&pin.url)
                } else {
                    pin.title.clone()
                };
                self.workspaces[wi].tabs.push(Tab {
                    id,
                    title,
                    url: pin.url.clone(),
                    pinned: true,
                });
            }
        }
    }

    /// Build a fresh browser containing only the persisted pinned tabs per
    /// container (used when session restore is disabled). Containers with
    /// pins activate their first pin so it auto-loads; Personal always
    /// exists and gets a blank tab when it has no pins.
    pub fn from_saved_pins(saved: &[ContainerPins]) -> Self {
        let mut browser = Self::default();
        browser.merge_pins(saved);
        for ws in &mut browser.workspaces {
            let first_pin = ws.tabs.iter().find(|t| t.pinned).map(|t| t.id);
            if let Some(pin_id) = first_pin {
                ws.tabs.retain(|t| t.pinned || t.url != "about:blank");
                ws.active = pin_id;
                ws.panes = vec![pin_id];
            }
        }
        browser
    }

    /// Move tab `id` to workspace `destination`, reloading it there under a
    /// NEW tab id (spec §6: moving a tab to another container reloads it
    /// there, signed out). Title, URL and the pinned flag are preserved;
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
        let (ti, title, url, pinned) = {
            let ws = &mut self.workspaces[si];
            let ti = ws.tabs.iter().position(|t| t.id == id).unwrap();
            let tab = ws.tabs.remove(ti);
            ws.panes.retain(|&p| p != id);
            (ti, tab.title, tab.url, tab.pinned)
        };
        if self.workspaces[si].tabs.is_empty() {
            let tab = self.fresh_blank_tab();
            let ws = &mut self.workspaces[si];
            ws.active = tab.id;
            ws.panes.push(tab.id);
            ws.tabs.push(tab);
        } else if self.workspaces[si].active == id {
            let ws = &mut self.workspaces[si];
            if ws.panes.is_empty() {
                ws.panes.push(ws.tabs[ti.min(ws.tabs.len() - 1)].id);
            }
            ws.active = ws.panes[0];
        }
        let new_id = self.fresh_tab_id();
        self.workspaces[di].tabs.push(Tab {
            id: new_id,
            title,
            url,
            pinned,
        });
        true
    }

    pub fn split_tab(&mut self, id: TabId) -> bool {
        let ws = self.current_mut();
        if !ws.tabs.iter().any(|t| t.id == id) {
            return false;
        }
        if ws.panes.contains(&id) {
            if ws.panes.len() == 1 {
                self.toggle_split();
                return self.panes().len() > 1;
            }
        } else {
            if ws.panes.len() >= MAX_PANES {
                return false;
            }
            ws.panes.push(id);
        }
        ws.active = id;
        true
    }

    /// Take one pane out of Split View and keep its tab. The neighbors stay in
    /// order, and focus moves to the pane that takes its place. Returns
    /// `false` when `id` is not a pane or is the only one.
    pub fn unsplit(&mut self, id: TabId) -> bool {
        let ws = self.current_mut();
        let Some(i) = ws.panes.iter().position(|&p| p == id) else {
            return false;
        };
        if ws.panes.len() == 1 {
            return false;
        }
        ws.panes.remove(i);
        if ws.active == id {
            ws.active = ws.panes[i.min(ws.panes.len() - 1)];
        }
        true
    }

    /// Put the tabs of the current workspace in a new order, and its panes as
    /// well. `tabs` must name every tab once. `panes` may leave out panes that
    /// are on screen, which takes them out of Split View, but cannot add any.
    /// Anything else, such as a list from before a tab was opened, changes
    /// nothing and returns `false`.
    pub fn arrange(&mut self, tabs: &[TabId], panes: &[TabId]) -> bool {
        let ws = self.current_mut();
        let distinct = |ids: &[TabId]| ids.iter().collect::<HashSet<_>>().len() == ids.len();
        if tabs.len() != ws.tabs.len()
            || !distinct(tabs)
            || !ws.tabs.iter().all(|t| tabs.contains(&t.id))
            || panes.is_empty()
            || !distinct(panes)
            || !panes.iter().all(|id| ws.panes.contains(id))
        {
            return false;
        }
        if !panes.contains(&ws.active) {
            let i = ws.panes.iter().position(|&p| p == ws.active).unwrap_or(0);
            ws.active = panes[i.min(panes.len() - 1)];
        }
        ws.tabs
            .sort_by_key(|t| tabs.iter().position(|&id| id == t.id));
        ws.panes = panes.to_vec();
        true
    }

    /// Flip `pinned` on tab `id`. Does not reorder `tabs`. Stale id: no-op.
    pub fn toggle_pin(&mut self, id: TabId) {
        if let Some(t) = self.tab_mut(id) {
            t.pinned = !t.pinned;
        }
    }

    /// Toggle split view in the current workspace. Enabling picks the tab
    /// immediately after the active one in list order (wrapping around) as
    /// the split pane; with fewer than two tabs it does nothing. Disabling
    /// clears `split`; the active tab keeps focus.
    pub fn toggle_split(&mut self) {
        let ws = self.current_mut();
        if ws.panes.len() > 1 {
            ws.panes = vec![ws.active];
        } else if ws.tabs.len() >= 2 {
            let i = ws.tabs.iter().position(|t| t.id == ws.active).unwrap();
            let j = (i + 1) % ws.tabs.len();
            ws.panes = vec![ws.tabs[i.min(j)].id, ws.tabs[i.max(j)].id];
        }
    }

    /// Add a workspace named `name` holding one fresh `about:blank` tab and
    /// return its id. Does not switch to it — call [`Browser::switch`].
    /// The new container takes the first unused color from [`COLORS`] and a
    /// fresh random profile id, so its sign-ins stay separate from every
    /// other container (spec §6).
    pub fn add_workspace(&mut self, name: String) -> WorkspaceId {
        let id = self.fresh_workspace_id();
        let tab = self.fresh_blank_tab();
        let active = tab.id;
        let color = self.next_color();
        self.workspaces.push(Workspace {
            id,
            name,
            color,
            profile: Some(uuid::Uuid::new_v4().into_bytes()),
            tabs: vec![tab],
            active,
            panes: vec![active],
        });
        id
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

    fn fresh_tab_id(&mut self) -> TabId {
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
        }
    }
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
        }
        assert!(b.valid(), "valid() must agree with the invariants");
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
        assert!(b.arrange(&[3, 1, 4, 2], &[1]));
        assert_eq!(tab_ids(b.current()), [3, 1, 4, 2]);
        assert!(b.split_tab(2) && b.split_tab(4));
        assert_eq!((b.panes(), b.current().active), (&[1, 2, 4][..], 4));
        // Panes change places and keep the focus.
        assert!(b.arrange(&[3, 4, 1, 2], &[4, 1, 2]));
        assert_eq!((b.panes(), b.current().active), (&[4, 1, 2][..], 4));
        // One is pulled out of the split, and the focus goes to its neighbor.
        assert!(b.arrange(&[1, 2, 3, 4], &[1, 2]));
        assert_eq!((b.panes(), b.current().active), (&[1, 2][..], 1));
        assert_eq!(b.current().tabs.len(), 4);
        let snapshot = b.clone();
        for (tabs, panes) in [
            (&[1, 2, 3][..], &[1, 2][..]),
            (&[1, 2, 3, 3], &[1, 2]),
            (&[1, 2, 3, 99], &[1, 2]),
            (&[1, 2, 3, 4], &[]),
            (&[1, 2, 3, 4], &[1, 1]),
            (&[1, 2, 3, 4], &[1, 3]),
        ] {
            assert!(!b.arrange(tabs, panes));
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
        assert_eq!(b.panes(), &[1, 3, 4]);
        b.select(5);
        assert_eq!(b.panes(), &[5, 3, 4]);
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
    fn new_tab_replaces_focused_pane_and_keeps_split() {
        let mut b = Browser::default();
        let a = b.current().active;
        b.new_tab("https://b.example/".to_string());
        b.toggle_split();
        assert!(b.current().panes.contains(&a));
        let n = b.new_tab("https://y.example/".to_string());
        let ws = b.current();
        assert_eq!(ws.active, n);
        assert!(ws.panes.contains(&a));
        // list order a < n, so the left pane is a and the right pane is the
        // new tab
        assert_eq!(b.panes(), &[a, n]);
        assert_invariants(&b);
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
    fn select_third_tab_replaces_focused_pane_and_keeps_split() {
        let mut b = Browser::default();
        let a = b.current().active;
        let c = b.new_tab("https://b.example/".to_string());
        let d = b.new_tab("https://c.example/".to_string());
        b.select(a);
        b.toggle_split(); // next after a is c
        assert!(b.current().panes.contains(&c));
        b.select(d);
        assert_eq!(b.current().active, d);
        assert!(b.current().panes.contains(&c));
        // list order a < c < d → left pane is c, right pane is d
        assert_eq!(b.panes(), &[d, c]);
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
    fn close_protects_pinned_tabs_until_unpinned() {
        let mut b = Browser::default();
        let start = b.current().active;
        let pin = b.new_tab("https://pinned.example/".to_string());
        b.toggle_pin(pin);
        let reg = b.new_tab("https://regular.example/".to_string());

        let before = b.clone();
        b.close(pin);
        assert_eq!(b, before, "closing a pinned tab must be a no-op");

        b.close(reg);
        b.close(start);
        assert_eq!(tab_ids(b.current()), vec![pin]);
        assert_eq!(b.current().active, pin);
        assert!(b.tab(pin).unwrap().pinned);

        b.close(pin);
        assert_eq!(tab_ids(b.current()), vec![pin]);
        b.toggle_pin(pin);
        b.close(pin);
        assert_ne!(b.current().active, pin);
        assert_eq!(b.current().tabs[0].url, "about:blank");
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
                ("https://www.google.com/", true),
                ("https://docs.rs/", true),
            ]
        );
        assert_eq!(p_ws.active, p_ws.tabs[0].id, "first pin auto-loads");
        let w_ws = &fresh.workspaces[1];
        assert_eq!(w_ws.name, "Work");
        assert_eq!(w_ws.profile, work_profile);
        assert_eq!(w_ws.tabs.len(), 1);
        assert_eq!(w_ws.tabs[0].url, "https://linear.app/");
        assert!(w_ws.tabs[0].pinned);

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
        for _ in 0..1000 {
            let tabs: Vec<TabId> = b
                .workspaces
                .iter()
                .flat_map(|w| w.tabs.iter().map(|t| t.id))
                .collect();
            let spaces: Vec<WorkspaceId> = b.workspaces.iter().map(|w| w.id).collect();
            let pick_tab = |r: u32| tabs[(r as usize) % tabs.len()];
            match next() % 11 {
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
