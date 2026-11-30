//! Runtime policy for keeping inactive CEF browsers within a bounded footprint.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::model::TabState;

pub const DISCARD_AFTER: Duration = Duration::from_secs(30 * 60);
/// Hard cap on simultaneously live CEF browsers so opening/visiting many tabs
/// cannot exhaust renderer memory, GPU textures, or OS file descriptors.
pub const MAX_LIVE_BROWSERS: usize = 16;
static PLUGIN_ENABLED: AtomicBool = AtomicBool::new(true);

pub(crate) fn set_plugin_enabled(enabled: bool) {
    PLUGIN_ENABLED.store(enabled, Ordering::Relaxed);
}

#[derive(Default)]
pub struct TabLifecycle {
    last_active: HashMap<String, Instant>,
    states: HashMap<String, TabState>,
}

impl TabLifecycle {
    pub fn opened(&mut self, tab_id: &str, now: Instant) {
        self.last_active.insert(tab_id.to_owned(), now);
        self.states.insert(tab_id.to_owned(), TabState::Live);
    }

    pub fn activated(&mut self, tab_id: &str, now: Instant) {
        self.last_active.insert(tab_id.to_owned(), now);
        self.states.insert(tab_id.to_owned(), TabState::Live);
    }

    pub fn deactivated(&mut self, tab_id: &str, now: Instant) {
        if self.states.contains_key(tab_id) {
            self.last_active.insert(tab_id.to_owned(), now);
        }
    }

    pub fn closed(&mut self, tab_id: &str) {
        self.last_active.remove(tab_id);
        self.states.remove(tab_id);
    }

    pub fn state(&self, tab_id: &str) -> Option<TabState> {
        self.states.get(tab_id).copied()
    }

    #[cfg(test)]
    pub fn discard_expired(&mut self, now: Instant, active: Option<&str>) -> Vec<String> {
        self.discard_expired_many(
            now,
            &active.into_iter().map(str::to_owned).collect::<Vec<_>>(),
        )
    }

    pub fn discard_expired_many(&mut self, now: Instant, active: &[String]) -> Vec<String> {
        if !PLUGIN_ENABLED.load(Ordering::Relaxed) {
            return Vec::new();
        }
        let expired: Vec<String> = self
            .last_active
            .iter()
            .filter(|(id, last)| {
                !active.iter().any(|active_id| active_id == *id)
                    && now.saturating_duration_since(**last) >= DISCARD_AFTER
                    && self.states.get(*id) == Some(&TabState::Live)
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in &expired {
            self.states.insert(id.clone(), TabState::Discarded);
        }
        expired
    }

    /// Evicts the least-recently-active inactive `Live` tabs whenever the total
    /// number of live tabs exceeds `max_live`, keeping all `active` tabs alive.
    pub fn discard_excess_many(&mut self, active: &[String], max_live: usize) -> Vec<String> {
        let live_count = self
            .states
            .values()
            .filter(|state| **state == TabState::Live)
            .count();
        if live_count <= max_live {
            return Vec::new();
        }
        let mut candidates: Vec<(String, Instant)> = self
            .states
            .iter()
            .filter(|(id, state)| {
                **state == TabState::Live && !active.iter().any(|active_id| active_id == *id)
            })
            .map(|(id, _)| {
                let last = self
                    .last_active
                    .get(id)
                    .copied()
                    .unwrap_or_else(Instant::now);
                (id.clone(), last)
            })
            .collect();
        candidates.sort_by_key(|(_, last)| *last);
        let to_evict = (live_count - max_live).min(candidates.len());
        let evicted: Vec<String> = candidates
            .into_iter()
            .take(to_evict)
            .map(|(id, _)| id)
            .collect();
        for id in &evicted {
            self.states.insert(id.clone(), TabState::Discarded);
        }
        evicted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discards_only_inactive_live_tabs_after_thirty_minutes() {
        set_plugin_enabled(true);
        let start = Instant::now();
        let mut lifecycle = TabLifecycle::default();
        lifecycle.opened("old", start);
        lifecycle.opened("active", start);
        lifecycle.opened("recent", start + DISCARD_AFTER - Duration::from_secs(1));

        assert!(
            lifecycle
                .discard_expired(start + DISCARD_AFTER, Some("active"))
                .contains(&"old".to_owned())
        );
        assert_eq!(lifecycle.state("old"), Some(TabState::Discarded));
        assert_eq!(lifecycle.state("active"), Some(TabState::Live));
        assert_eq!(lifecycle.state("recent"), Some(TabState::Live));
        lifecycle.activated("old", start + DISCARD_AFTER);
        assert_eq!(lifecycle.state("old"), Some(TabState::Live));
    }

    #[test]
    fn discards_oldest_inactive_tabs_when_exceeding_max_live() {
        let start = Instant::now();
        let mut lifecycle = TabLifecycle::default();
        lifecycle.opened("oldest", start);
        lifecycle.opened("middle", start + Duration::from_secs(5));
        lifecycle.opened("newest", start + Duration::from_secs(10));
        lifecycle.opened("active", start);

        let evicted = lifecycle.discard_excess_many(&["active".to_owned()], 2);
        assert_eq!(evicted, vec!["oldest".to_owned(), "middle".to_owned()]);
        assert_eq!(lifecycle.state("oldest"), Some(TabState::Discarded));
        assert_eq!(lifecycle.state("middle"), Some(TabState::Discarded));
        assert_eq!(lifecycle.state("newest"), Some(TabState::Live));
        assert_eq!(lifecycle.state("active"), Some(TabState::Live));
    }
}
