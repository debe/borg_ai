//! Reserve CPU decision slots with the ticket, not with completion feedback. Concurrent submitters
//! share one cursor even when neither has finished. An estimate never spends a slot.

use std::collections::BTreeMap;
use std::io;
use std::num::NonZeroU64;

use serde::{Deserialize, Serialize};

use super::model::{CYCLE, Profile};
use super::types::{PROFILES, key_ok};
use super::{Capacity, Demand, ProfileKey};

#[derive(Debug, Default, Serialize, Deserialize)]
pub(super) struct Cadence(BTreeMap<ProfileKey, Cursor>);

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Cursor {
    ticket: u64,
    total: Demand,
    phase: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    generation: Option<NonZeroU64>,
}

#[derive(Clone, Copy)]
pub(super) struct Slot {
    pub phase: u8,
    /// Highest known generation for this profile; a reset becomes a new origin only on reserve.
    pub generation: Option<NonZeroU64>,
    pub reset: bool,
}

/// Derived: a capacity-change completion can advance its origin by exactly one generation.
pub(super) fn successor(generation: Option<NonZeroU64>) -> Option<NonZeroU64> {
    NonZeroU64::MIN.checked_add(generation.map_or(0, NonZeroU64::get))
}

impl Cadence {
    pub fn valid(&self, next: u64) -> bool {
        self.0.len() <= PROFILES && self.0.iter().all(|(key, c)| key_ok(key) && (1..next).contains(&c.ticket) && c.total.valid() && c.phase < CYCLE)
    }

    pub fn slot(&self, key: &str, profile: &Profile, capacity: Capacity) -> Slot {
        let cursor = self.0.get(key);
        let generation = profile.generation().max(cursor.and_then(|c| c.generation));
        // A full table may have evicted this key's fence while retaining older history.
        let reset = (cursor.is_none() && self.0.len() == PROFILES)
            || cursor.map(|c| c.total).or_else(|| profile.comparison_total()).is_some_and(|total| total != capacity.total());
        // Missing history cannot rewind a persisted cursor; newer feedback can reset it once.
        let phase = match cursor {
            Some(c) if !reset && c.generation == generation => c.phase,
            None if !reset => profile.phase(capacity),
            _ => 0,
        };
        Slot { phase, generation, reset }
    }

    pub fn reserve(&mut self, key: &str, capacity: Capacity, slot: Slot, ticket: u64) -> io::Result<Option<NonZeroU64>> {
        // A completion racing this reservation may propose origin + 1. Leave that value
        // behind even if the old profile has since been evicted.
        let generation = if slot.reset {
            // Carry the largest cursor generation past eviction as well as a change of totals.
            let previous = slot.generation.max(self.0.values().filter_map(|c| c.generation).max());
            Some(successor(previous).and_then(|next| successor(Some(next))).ok_or_else(|| io::Error::other("comparison generation exhausted"))?)
        } else {
            slot.generation
        };
        let next = Cursor { ticket, total: capacity.total(), phase: (slot.phase + 1) % CYCLE, generation };
        if let Some(cursor) = self.0.get_mut(key) {
            *cursor = next;
        } else {
            if self.0.len() == PROFILES {
                let oldest = self.0.values().map(|c| c.ticket).min();
                self.0.retain(|_, c| Some(c.ticket) != oldest);
            }
            self.0.insert(key.to_owned(), next);
        }
        Ok(generation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_cursor_without_a_generation_keeps_its_slot() {
        let key = "a".repeat(64);
        let wire = format!(r#"{{"{key}":{{"ticket":7,"total":{{"cpu":3,"memory_mib":512}},"phase":3}}}}"#);
        let cadence: Cadence = serde_json::from_str(&wire).unwrap();
        let cap = Capacity { cpu: 3, memory_mib: 512, available_mib: None };
        assert!(cadence.valid(8));
        assert_eq!(cadence.slot(&key, &Profile::default(), cap).phase, 3);
    }

    #[test]
    fn capacity_changes_reset_cadence_but_free_space_and_other_commands_do_not() {
        let mut cadence = Cadence::default();
        let profile = Profile::default();
        let cap = Capacity { cpu: 3, memory_mib: 512, available_mib: None };
        let key = "a".repeat(64);
        cadence.reserve(&key, cap, Slot { phase: 2, generation: None, reset: false }, 1).unwrap();
        assert_eq!(cadence.slot(&key, &profile, Capacity { available_mib: Some(20), ..cap }).phase, 3);
        assert_eq!(cadence.slot(&key, &profile, Capacity { cpu: 2, ..cap }).phase, 0);
        assert_eq!(cadence.slot(&key, &profile, Capacity { memory_mib: 511, ..cap }).phase, 0);
        assert_eq!(cadence.slot(&"b".repeat(64), &profile, cap).phase, 0);
        assert!(!cadence.valid(1));
        assert!(cadence.valid(2));
        for (ticket, id) in (2..).zip(0..PROFILES) {
            cadence.reserve(&format!("{id:064x}"), cap, Slot { phase: 0, generation: None, reset: false }, ticket).unwrap();
        }
        assert_eq!(cadence.slot(&key, &profile, cap).phase, 0);
        assert_eq!(cadence.slot(&"0".repeat(64), &profile, cap).phase, 1);
        assert!(cadence.valid(u64::MAX));
    }
}
