//! Idle-tab unloading manager.
//!
//! Decides which hidden webviews the host should unload. The host owns
//! snapshots, tab metadata and the actual teardown; this type only tracks
//! idle clocks and proposes drop candidates. std only, no threads, no sleeps.

use std::collections::HashMap;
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

        // Discard stale entries for tabs that are no longer live.
        self.last_seen.retain(|id, _| live.contains(id));

        // Re-seeing a tab resets its idle clock.
        for id in visible {
            if live.contains(id) {
                self.last_seen.insert(*id, now);
            }
        }

        // Hidden = live minus visible; start the clock on first sight.
        let hidden: Vec<u64> = live
            .iter()
            .copied()
            .filter(|id| !visible.contains(id))
            .collect();
        for id in &hidden {
            self.last_seen.entry(*id).or_insert(now);
        }

        // Unload candidates: hidden and not protected.
        let candidates: Vec<u64> = hidden
            .iter()
            .copied()
            .filter(|id| !protected.contains(id))
            .collect();

        // Expired tabs (idle >= timeout); these are always the oldest candidates.
        let mut to_drop: Vec<u64> = candidates
            .iter()
            .copied()
            .filter(|id| now.saturating_duration_since(self.last_seen[id]) >= self.timeout)
            .collect();

        // Oldest excess over the hidden cap, after accounting for expired drops.
        let excess = (hidden.len() - to_drop.len()).saturating_sub(self.max_hidden);
        if excess > 0 {
            let mut by_age: Vec<u64> = candidates
                .iter()
                .copied()
                .filter(|id| !to_drop.contains(id))
                .collect();
            by_age.sort_by_key(|id| (self.last_seen[id], *id));
            to_drop.extend(by_age.into_iter().take(excess));
        }

        to_drop.sort_by_key(|id| (self.last_seen[id], *id));
        to_drop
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
