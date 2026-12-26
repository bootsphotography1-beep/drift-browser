//! Deterministic tab/workspace model for drift-browser v0.
//!
//! Pure data and logic: `std` only, no I/O, no `unsafe`, no randomness or
//! clocks, so the same call sequence always yields the same state. The
//! desktop host owns rendering and webview lifecycle; this module owns
//! identity, focus and pane geometry.
//!
//! # Invariants (preserved by every method)
//!
//! - `Browser.workspaces` is never empty and `Browser.current` always names
//!   one of its workspaces.
//! - Every workspace holds at least one tab.
//! - `Workspace.active` always names a tab in the same workspace.
//! - `Workspace.split`, when `Some`, names a *different* tab in the same
//!   workspace: `active` is the focused pane, `split` the other visible one.
//! - Tab ids and workspace ids are unique across the whole browser and are
//!   never reused.
//!
//! Every method that takes an id treats a stale (unknown) id as a no-op and
//! never panics on bad input. The fields are `pub` for easy inspection, but
//! mutating them directly can break the invariants above — treat them as
//! read-only outside this module and go through the methods.
//!
//! # Panes
//!
//! A workspace shows one pane (`split == None`) or two. [`Browser::panes`]
//! reports `(left, right)` for the current workspace, where left/right
//! follow the tab list order. Pane positions therefore stay stable when
//! focus moves between the two panes: [`Browser::select`] on the split tab
//! swaps `active` and `split` without touching the list order.

/// Identifier of a tab, unique across all workspaces.
pub type TabId = u64;
/// Identifier of a workspace.
pub type WorkspaceId = u64;

/// A single tab.
///
/// `title` is a placeholder derived from the URL at creation time (see
/// [`Browser::new_tab`]); the host overwrites it with the real page title
/// through [`Browser::tab_mut`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tab {
    pub id: TabId,
    pub title: String,
    pub url: String,
    pub pinned: bool,
}

/// A named group of tabs with one focused tab and an optional split pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workspace {
    pub id: WorkspaceId,
    pub name: String,
    /// Tabs in insertion order. The model never reorders this vec;
    /// `pinned` is a flag only (hosts typically render pinned tabs first).
    pub tabs: Vec<Tab>,
    /// The focused tab. Always present in `tabs`.
    pub active: TabId,
    /// The other visible tab when split view is on. Never equal to `active`
    /// and always present in `tabs`.
    pub split: Option<TabId>,
}

/// The whole browser state: an ordered list of workspaces plus the id of
/// the current (visible) one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Browser {
    pub workspaces: Vec<Workspace>,
    pub current: WorkspaceId,
    next_tab_id: TabId,
    next_workspace_id: WorkspaceId,
}

impl Default for Browser {
    /// One workspace named `"Default"` holding a single focused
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
            name: "Default".to_string(),
            tabs: vec![tab],
            active: 1,
            split: None,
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

    /// `(left, right)` panes of the current workspace; `right` is `None`
    /// when split view is off. Left/right follow the tab list order, so
    /// they stay put when focus swaps between the two panes. Degrades to a
    /// single pane (instead of panicking) if a field was corrupted by
    /// direct mutation.
    pub fn panes(&self) -> (TabId, Option<TabId>) {
        let ws = self.current();
        let Some(split) = ws.split else {
            return (ws.active, None);
        };
        let pos = |id: TabId| ws.tabs.iter().position(|t| t.id == id);
        match (pos(ws.active), pos(split)) {
            (Some(a), Some(b)) => {
                if a <= b {
                    (ws.active, Some(split))
                } else {
                    (split, Some(ws.active))
                }
            }
            _ => (ws.active, None),
        }
    }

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
        ws.active = id;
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
        if ws.active == id {
            return; // already focused
        }
        if ws.split == Some(id) {
            // Move focus to the other pane. The list order is untouched,
            // so left/right pane positions stay stable.
            ws.split = Some(ws.active);
            ws.active = id;
        } else {
            // Replace the focused pane; the split pane stays visible.
            ws.active = id;
        }
    }

    /// Close tab `id` wherever it lives. Fix-ups, in order:
    /// - closing the focused pane of a split moves focus to the other pane
    ///   and ends the split;
    /// - closing the split pane ends the split, focus unchanged;
    /// - closing the focused tab otherwise moves focus to the next tab, or
    ///   the previous one when it was last;
    /// - closing a workspace's last tab substitutes a fresh `about:blank`
    ///   tab — workspaces are never removed and never left empty.
    ///
    /// Stale id: no-op. `current` never changes.
    pub fn close(&mut self, id: TabId) {
        let Some(wi) = self
            .workspaces
            .iter()
            .position(|w| w.tabs.iter().any(|t| t.id == id))
        else {
            return; // stale id
        };

        let became_empty = {
            let ws = &mut self.workspaces[wi];
            let Some(ti) = ws.tabs.iter().position(|t| t.id == id) else {
                return; // cannot happen; stay panic-free
            };
            ws.tabs.remove(ti);

            if ws.tabs.is_empty() {
                true
            } else {
                if ws.active == id {
                    match ws.split {
                        // Focused pane of a split closed: focus the other
                        // pane and end the split.
                        Some(s) if s != id => {
                            ws.active = s;
                            ws.split = None;
                        }
                        // Single-pane close: focus the next tab, else the
                        // previous one.
                        _ => {
                            ws.active = if ti < ws.tabs.len() {
                                ws.tabs[ti].id
                            } else {
                                ws.tabs[ti - 1].id
                            };
                            ws.split = None; // defensive: split pointed at the closed tab
                        }
                    }
                } else if ws.split == Some(id) {
                    // Split pane closed: end the split, focus unchanged.
                    ws.split = None;
                }
                false
            }
        };

        if became_empty {
            let tab = self.fresh_blank_tab();
            let new_id = tab.id;
            let ws = &mut self.workspaces[wi];
            ws.tabs.push(tab);
            ws.active = new_id;
            ws.split = None;
        }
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
        if ws.split.is_some() {
            ws.split = None;
            return;
        }
        if ws.tabs.len() < 2 {
            return; // no second tab to show in the other pane
        }
        let active = ws.active;
        let pos = ws.tabs.iter().position(|t| t.id == active).unwrap_or(0);
        let candidate = ws.tabs[(pos + 1) % ws.tabs.len()].id;
        if candidate != active {
            ws.split = Some(candidate);
        }
    }

    /// Add a workspace named `name` holding one fresh `about:blank` tab and
    /// return its id. Does not switch to it — call [`Browser::switch`].
    pub fn add_workspace(&mut self, name: String) -> WorkspaceId {
        let id = self.fresh_workspace_id();
        let tab = self.fresh_blank_tab();
        let active = tab.id;
        self.workspaces.push(Workspace {
            id,
            name,
            tabs: vec![tab],
            active,
            split: None,
        });
        id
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
            if let Some(s) = w.split {
                assert_ne!(s, w.active, "workspace {} split == active", w.id);
                assert!(
                    w.tabs.iter().any(|t| t.id == s),
                    "workspace {} split tab missing",
                    w.id
                );
            }
        }
        let (left, right) = b.panes();
        let cur = b.current();
        assert!(cur.tabs.iter().any(|t| t.id == left), "left pane missing");
        if let Some(r) = right {
            assert_ne!(left, r, "panes identical");
            assert!(cur.tabs.iter().any(|t| t.id == r), "right pane missing");
        }
    }

    #[test]
    fn default_starts_with_one_workspace_and_one_blank_tab() {
        let b = Browser::default();
        assert_eq!(b.workspaces.len(), 1);
        let ws = b.current();
        assert_eq!(ws.id, b.current);
        assert_eq!(ws.name, "Default");
        assert_eq!(ws.tabs.len(), 1);
        let t = &ws.tabs[0];
        assert_eq!(t.url, "about:blank");
        assert_eq!(t.title, "New Tab");
        assert!(!t.pinned);
        assert_eq!(ws.active, t.id);
        assert_eq!(ws.split, None);
        assert_eq!(b.panes(), (t.id, None));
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
        assert_eq!(b.panes(), (id, None));
        assert_invariants(&b);
    }

    #[test]
    fn new_tab_replaces_focused_pane_and_keeps_split() {
        let mut b = Browser::default();
        let a = b.current().active;
        b.new_tab("https://b.example/".to_string());
        b.toggle_split();
        assert_eq!(b.current().split, Some(a));
        let n = b.new_tab("https://y.example/".to_string());
        let ws = b.current();
        assert_eq!(ws.active, n);
        assert_eq!(ws.split, Some(a));
        // list order a < n, so the left pane is a and the right pane is the
        // new tab
        assert_eq!(b.panes(), (a, Some(n)));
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
        assert_eq!(b.current().split, Some(a));
        let panes = b.panes();
        assert_eq!(panes, (a, Some(d))); // a is earlier in the list → left
        b.select(a); // focus the other pane
        assert_eq!(b.current().active, a);
        assert_eq!(b.current().split, Some(d));
        assert_eq!(b.panes(), panes, "pane order must not move with focus");
        b.select(d); // and back
        assert_eq!(b.current().active, d);
        assert_eq!(b.current().split, Some(a));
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
        assert_eq!(b.current().split, Some(a));
        assert_eq!(b.panes(), (a, Some(c)));
        b.select(a);
        assert_eq!(b.current().active, a);
        assert_eq!(b.current().split, Some(c));
        assert_eq!(b.panes(), (a, Some(c)), "left/right stay put");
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
        assert_eq!(b.current().split, Some(d));
        assert_eq!(b.panes(), (c, Some(d))); // c before d in list → left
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
        assert!(b.current().split.is_some());
        let active = b.current().active;
        b.toggle_split(); // back off
        assert_eq!(b.current().split, None);
        assert_eq!(b.current().active, active);
        assert_eq!(b.panes(), (active, None));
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
        assert_eq!(b.current().split, Some(c));
        b.select(d);
        assert_eq!(b.current().active, d);
        assert_eq!(b.current().split, Some(c), "split pane stays visible");
        // list order a < c < d → left pane is c, right pane is d
        assert_eq!(b.panes(), (c, Some(d)));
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
        assert_eq!(b.current().split, Some(a));
        b.close(a); // close the unfocused split pane
        assert_eq!(b.current().split, None);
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
        assert_eq!(b.current().split, None);
        assert_eq!(tab_ids(b.current()), vec![a]);
        assert_eq!(b.panes(), (a, None));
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
        assert_eq!(ws.split, None);
        assert_eq!(b.panes(), (t.id, None));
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
            assert_eq!(ws2.split, None);
            ws2.active
        };
        b.switch(w2);
        assert_eq!(b.current().id, w2);
        assert_eq!(b.panes(), (t2, None));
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
            match next() % 9 {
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
