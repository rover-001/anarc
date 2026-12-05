//! Runtime policy for keeping inactive CEF browsers within a bounded footprint.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::model::TabState;

pub const DISCARD_AFTER: Duration = Duration::from_secs(30 * 60);
/// Hard cap on simultaneously live CEF browsers so opening/visiting many tabs
/// cannot exhaust renderer memory, GPU textures, or OS file descriptors.
pub const MAX_LIVE_BROWSERS: usize = 16;

pub fn live_browser_limit() -> usize {
    #[cfg(target_os = "linux")]
    if let Ok(meminfo) = std::fs::read_to_string("/proc/meminfo") {
        return live_browser_limit_from_meminfo(&meminfo);
    }
    MAX_LIVE_BROWSERS
}

#[cfg(target_os = "linux")]
fn live_browser_limit_from_meminfo(meminfo: &str) -> usize {
    const MIB_IN_KIB: u64 = 1024;
    let read_kib = |key: &str| {
        meminfo.lines().find_map(|line| {
            line.strip_prefix(key)?
                .split_whitespace()
                .next()?
                .parse::<u64>()
                .ok()
        })
    };
    let total = read_kib("MemTotal:");
    let available = read_kib("MemAvailable:");
    if total.is_some_and(|kib| kib <= 4 * 1024 * MIB_IN_KIB)
        || available.is_some_and(|kib| kib <= 512 * MIB_IN_KIB)
    {
        4
    } else if total.is_some_and(|kib| kib <= 8 * 1024 * MIB_IN_KIB)
        || available.is_some_and(|kib| kib <= 1024 * MIB_IN_KIB)
    {
        8
    } else {
        MAX_LIVE_BROWSERS
    }
}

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

    #[cfg(target_os = "linux")]
    #[test]
    fn limits_live_browsers_on_small_hosts_and_under_memory_pressure() {
        assert_eq!(live_browser_limit_from_meminfo("MemTotal: 4000000 kB"), 4);
        assert_eq!(live_browser_limit_from_meminfo("MemTotal: 8100000 kB"), 8);
        assert_eq!(
            live_browser_limit_from_meminfo("MemTotal: 16000000 kB\nMemAvailable: 500000 kB"),
            4
        );
        assert_eq!(
            live_browser_limit_from_meminfo("MemAvailable: 850000 kB"),
            8
        );
        assert_eq!(
            live_browser_limit_from_meminfo("MemAvailable: 2000000 kB"),
            16
        );
        assert_eq!(live_browser_limit_from_meminfo(""), MAX_LIVE_BROWSERS);
    }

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
