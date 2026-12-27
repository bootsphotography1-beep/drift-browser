//! Which tab the mini player in the sidebar belongs to.
//!
//! The engines report whether a tab can be heard. This keeps their order, what
//! the player paused and what it muted. The host owns the views.

use crate::model::TabId;

#[derive(Debug, Default)]
pub struct Sound {
    /// Tabs that can be heard, the last one to start at the end.
    heard: Vec<TabId>,
    /// Paused from the player, which stays so that it can play again. Then it is
    /// `true` until the engine hears the tab.
    held: Option<(TabId, bool)>,
    muted: Vec<TabId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Now {
    pub id: TabId,
    pub playing: bool,
    pub muted: bool,
}

impl Sound {
    /// What the player shows: the tab that started last, or the one it paused.
    pub fn now(&self) -> Option<Now> {
        let held = self.held.map(|(id, _)| id);
        let id = self.heard.last().copied().or(held)?;
        Some(Now {
            id,
            playing: self.held != Some((id, false)),
            muted: self.is_muted(id),
        })
    }

    /// An engine reports a stop up to two seconds late, so silence never ends
    /// a pause and a pause does not wait for silence.
    pub fn hear(&mut self, id: TabId, audible: bool) {
        let known = self.heard.contains(&id);
        if audible && !known {
            self.heard.push(id);
            // Something new plays, here or in another tab.
            self.held = None;
        } else if !audible {
            self.heard.retain(|&t| t != id);
        }
    }

    pub fn hold(&mut self, id: TabId) {
        self.held = Some((id, false));
    }

    /// A paused tab plays again.
    pub fn resume(&mut self, id: TabId) {
        if self.heard.contains(&id) {
            self.release(id);
        } else if self.held == Some((id, false)) {
            self.held = Some((id, true));
        }
    }

    /// The tab shows another page.
    pub fn release(&mut self, id: TabId) {
        self.held = self.held.filter(|&(t, _)| t != id);
    }

    pub fn is_muted(&self, id: TabId) -> bool {
        self.muted.contains(&id)
    }

    pub fn mute(&mut self, id: TabId, on: bool) {
        self.muted.retain(|&t| t != id);
        if on {
            self.muted.push(id);
        }
    }

    /// A tab the player may need must not be put to sleep.
    pub fn needs(&self, id: TabId) -> bool {
        self.held.is_some_and(|(t, _)| t == id) || self.heard.contains(&id)
    }

    /// Forget tabs that are closed or asleep.
    pub fn retain(&mut self, live: impl Fn(TabId) -> bool) {
        self.heard.retain(|&t| live(t));
        self.muted.retain(|&t| live(t));
        self.held = self.held.filter(|&(t, _)| live(t));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(s: &Sound) -> Option<(TabId, bool)> {
        s.now().map(|n| (n.id, n.playing))
    }

    #[test]
    fn the_player_follows_the_tab_that_started_last() {
        let mut s = Sound::default();
        assert_eq!(s.now(), None);
        s.hear(1, true);
        s.hear(2, true);
        s.hear(1, true); // a repeated report changes nothing
        assert_eq!(shown(&s), Some((2, true)));
        s.hear(2, false);
        assert_eq!(shown(&s), Some((1, true)));
        s.hear(1, false);
        assert_eq!(s.now(), None);
    }

    #[test]
    fn a_pause_from_the_player_keeps_it_there() {
        let mut s = Sound::default();
        s.hear(1, true);
        s.hold(1);
        assert_eq!(shown(&s), Some((1, false)), "before the engine is silent");
        s.hear(1, false);
        assert_eq!(shown(&s), Some((1, false)));
        assert!(s.needs(1), "a paused tab stays awake");
        s.resume(1);
        assert_eq!(shown(&s), Some((1, true)), "before the engine hears it");
        s.hear(1, true);
        assert_eq!(shown(&s), Some((1, true)));
        // Played again before the engine noticed the pause.
        s.hold(1);
        s.resume(1);
        assert_eq!(shown(&s), Some((1, true)));
        // Another page in the same tab has nothing to resume.
        s.hold(1);
        s.hear(1, false);
        s.release(1);
        assert_eq!(s.now(), None);
    }

    #[test]
    fn another_tab_takes_over_from_a_paused_one() {
        let mut s = Sound::default();
        s.hear(1, true);
        s.hold(1);
        s.hear(1, false);
        s.hear(2, true);
        assert_eq!(shown(&s), Some((2, true)));
        s.hear(2, false);
        assert_eq!(s.now(), None);
    }

    #[test]
    fn closing_a_tab_ends_its_player_and_its_mute() {
        let mut s = Sound::default();
        s.hear(1, true);
        s.hear(2, true);
        s.mute(2, true);
        assert!(s.now().unwrap().muted);
        s.retain(|id| id != 2);
        assert_eq!(shown(&s), Some((1, true)));
        assert!(!s.is_muted(2) && !s.needs(2));
        s.hold(1);
        s.retain(|_| false);
        assert_eq!(s.now(), None);
    }
}
