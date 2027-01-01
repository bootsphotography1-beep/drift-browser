//! Idle-tab unloading manager.
//!
//! Decides which hidden webviews the host should unload. The host owns
//! snapshots, tab metadata and the actual teardown; this type only tracks
//! idle clocks and proposes drop candidates. std only, no threads, no sleeps.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

/// Tracks idle clocks for live webviews and proposes which hidden ones to unload.
#[derive(Debug)]
pub struct Idle {
    timeout: Duration,
    max_hidden: usize,
    /// Tab id -> last instant it was visible (or first seen hidden).
    last_seen: HashMap<u64, Instant>,
}

impl Idle {
    pub fn new(timeout: Duration, max_hidden: usize) -> Self {
        Self {
            timeout,
            max_hidden,
            last_seen: HashMap::new(),
        }
    }

    /// Change capacity without resetting recency or waking discarded pages.
    pub fn set_limit(&mut self, max_hidden: usize) {
        self.max_hidden = max_hidden;
    }

    /// Reconcile against a fresh host snapshot.
    ///
    /// * `live`      - ids of all webviews currently alive.
    /// * `visible`   - subset of `live` currently shown; re-seeing resets the idle clock.
    /// * `protected` - subset of `live` that must never unload (audio, dirty).
    ///
    /// Returns live, hidden, unprotected ids to drop: tabs idle for at least
    /// `timeout`, plus the oldest excess when hidden tabs outnumber
    /// `max_hidden`. Protected tabs count toward the cap but are never
    /// chosen. The result is sorted oldest-idle first, ties broken by id.
    pub fn reconcile(
        &mut self,
        now: Instant,
        live: &[u64],
        visible: &[u64],
        protected: &[u64],
    ) -> Vec<u64> {
        // Dedup the snapshot so counts and output stay deterministic.
        let mut live: Vec<u64> = live.to_vec();
        live.sort_unstable();
        live.dedup();

        self.last_seen
            .retain(|id, _| live.binary_search(id).is_ok());

        // Reuse the snapshot for candidates. Protected tabs consume capacity
        // and continue aging, but never enter the eviction list.
        let visible_set = (visible.len() > 8).then(|| visible.iter().copied().collect::<HashSet<_>>());
        let protected_set = (protected.len() > 8).then(|| protected.iter().copied().collect::<HashSet<_>>());
        let mut hidden: usize = 0;
        live.retain(|id| {
            let seen = self.last_seen.entry(*id).or_insert(now);
            let is_visible = match &visible_set {
                Some(set) => set.contains(id),
                None => visible.contains(id),
            };
            if is_visible {
                *seen = now;
                return false;
            }
            hidden += 1;
            let is_protected = match &protected_set {
                Some(set) => set.contains(id),
                None => protected.contains(id),
            };
            !is_protected
        });

        // Expired tabs are already a prefix of the oldest-first list.
        live.sort_unstable_by_key(|id| (self.last_seen[id], *id));
        let expired = live.partition_point(|id| {
            now.saturating_duration_since(self.last_seen[id]) >= self.timeout
        });
        live.truncate(expired.max(hidden.saturating_sub(self.max_hidden)));
        live
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expires_after_timeout() {
        let start = Instant::now();
        let mut idle = Idle::new(Duration::from_secs(60), 10);
        // Tab 1 first seen hidden at start.
        assert!(idle.reconcile(start, &[1], &[], &[]).is_empty());
        // 30s later: still fresh.
        assert!(idle
            .reconcile(start + Duration::from_secs(30), &[1], &[], &[])
            .is_empty());
        // 61s later: expired.
        assert_eq!(
            idle.reconcile(start + Duration::from_secs(61), &[1], &[], &[]),
            vec![1]
        );
    }

    #[test]
    fn reseeing_resets_idle_clock() {
        let start = Instant::now();
        let mut idle = Idle::new(Duration::from_secs(60), 10);
        idle.reconcile(start, &[1], &[], &[]);
        // Seen visible at +50s: clock resets.
        idle.reconcile(start + Duration::from_secs(50), &[1], &[1], &[]);
        // +100s (50s since reset): not expired.
        assert!(idle
            .reconcile(start + Duration::from_secs(100), &[1], &[], &[])
            .is_empty());
        // +111s (61s since reset): expired.
        assert_eq!(
            idle.reconcile(start + Duration::from_secs(111), &[1], &[], &[]),
            vec![1]
        );
    }

    #[test]
    fn cap_drops_oldest_excess() {
        let start = Instant::now();
        let mut idle = Idle::new(Duration::from_secs(3600), 2);
        // Stage distinct idle clocks: 1 oldest, then 2, then 3.
        idle.reconcile(start, &[1, 2, 3], &[1, 2, 3], &[]);
        idle.reconcile(start + Duration::from_secs(1), &[1, 2, 3], &[2, 3], &[]);
        idle.reconcile(start + Duration::from_secs(2), &[1, 2, 3], &[3], &[]);
        // All hidden now; 3 hidden over cap 2 -> drop oldest excess: tab 1.
        assert_eq!(
            idle.reconcile(start + Duration::from_secs(3), &[1, 2, 3], &[], &[]),
            vec![1]
        );
        // Tab 1 gone: 2 hidden, at cap, nothing to drop.
        assert!(idle
            .reconcile(start + Duration::from_secs(4), &[2, 3], &[], &[])
            .is_empty());
    }

    #[test]
    fn visible_and_protected_never_unload() {
        let start = Instant::now();
        let mut idle = Idle::new(Duration::from_secs(10), 0);
        idle.reconcile(start, &[1, 2, 3], &[1, 2, 3], &[]);
        // All idle 100s (expired) and over cap 0, but 1 is visible, 2 protected.
        assert_eq!(
            idle.reconcile(start + Duration::from_secs(100), &[1, 2, 3], &[1], &[2]),
            vec![3]
        );
    }

    #[test]
    fn protected_occupies_cap_but_is_never_dropped() {
        let start = Instant::now();
        let mut idle = Idle::new(Duration::from_secs(3600), 0);
        idle.reconcile(start, &[1, 2], &[1, 2], &[]);
        // Cap 0: both hidden are excess, but 1 is protected -> only 2 drops.
        assert_eq!(
            idle.reconcile(start + Duration::from_secs(1), &[1, 2], &[], &[1]),
            vec![2]
        );
        // Only the protected tab remains; still nothing to drop.
        assert!(idle
            .reconcile(start + Duration::from_secs(2), &[1], &[], &[1])
            .is_empty());
    }

    #[test]
    fn tightening_the_budget_keeps_recent_pages_and_respects_protection() {
        let start = Instant::now();
        let mut idle = Idle::new(Duration::from_secs(300), 4);
        let live = [1, 2, 3, 4, 5, 6];
        let panes = [5, 6];
        // 4 is pinned, 1 is revisited more recently than 2 or 3.
        idle.reconcile(start, &live, &panes, &[4]);
        idle.reconcile(start + Duration::from_secs(60), &live, &[1, 5, 6], &[4]);
        let later = start + Duration::from_secs(121);
        assert!(idle.reconcile(later, &live, &panes, &[4]).is_empty());
        idle.set_limit(2);
        assert_eq!(idle.reconcile(later, &live, &panes, &[4]), [2, 3]);
        idle.set_limit(0);
        assert_eq!(idle.reconcile(later, &[1, 4, 5, 6], &panes, &[4]), [1]);
        idle.set_limit(4);
        // A released pin is still subject to its original idle deadline.
        let deadline = start + Duration::from_secs(300);
        assert_eq!(idle.reconcile(deadline, &[4, 5, 6], &panes, &[]), [4]);
    }

    #[test]
    fn stale_entries_are_discarded() {
        let start = Instant::now();
        let mut idle = Idle::new(Duration::from_secs(60), 10);
        idle.reconcile(start, &[1], &[], &[]);
        // Tab 1 leaves; its entry is discarded.
        idle.reconcile(start + Duration::from_secs(30), &[], &[], &[]);
        assert!(idle.last_seen.is_empty());
        // Tab 1 returns much later: clock restarts, not expired.
        assert!(idle
            .reconcile(start + Duration::from_secs(120), &[1], &[], &[])
            .is_empty());
    }

    #[test]
    fn drops_sorted_oldest_first() {
        let start = Instant::now();
        let mut idle = Idle::new(Duration::from_secs(60), 10);
        idle.reconcile(start, &[7, 3, 5], &[7, 3, 5], &[]);
        idle.reconcile(start + Duration::from_secs(1), &[7, 3, 5], &[5], &[]);
        idle.reconcile(start + Duration::from_secs(2), &[7, 3, 5], &[], &[]);
        // At +61s all are expired; 3 and 7 share the oldest clock, 5 is newer.
        // Order is by age, then id - not input order.
        assert_eq!(
            idle.reconcile(start + Duration::from_secs(61), &[7, 3, 5], &[], &[]),
            vec![3, 7, 5]
        );
    }
}
