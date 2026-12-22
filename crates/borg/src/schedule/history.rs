//! Completion feedback is independent of queue leases and never held across an admission or a child.
//! An unreadable profile file cannot be replaced by a cold estimate, even after a successful command.

use std::collections::BTreeMap;
use std::io;
use std::num::NonZeroU64;

use serde::{Deserialize, Serialize};

use super::cadence::successor;
use super::model::Profile;
use super::store::{self, Store, Wait};
use super::types::{PROFILES, key_ok};
use super::{Observation, ProfileKey};

#[cfg(test)]
mod tests;

/// Protocol: feedback remains readable across a drained scheduler upgrade.
const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct History {
    version: u32,
    sequence: u64,
    profiles: BTreeMap<ProfileKey, Entry>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    updated: u64,
    profile: Profile,
}

impl Entry {
    fn valid(&self, sequence: u64) -> bool {
        (1..=sequence).contains(&self.updated) && self.profile.generation().is_none_or(|g| g.get() <= self.updated) && self.profile.valid()
    }
}

impl History {
    fn load(state: &Store) -> io::Result<Self> {
        let Some(h) = store::read::<Self>(&state.history)? else {
            return Ok(Self { version: VERSION, sequence: 0, profiles: BTreeMap::new() });
        };
        let valid = |(key, e): (&String, &Entry)| key_ok(key) && e.valid(h.sequence);
        if h.version != VERSION || h.profiles.len() > PROFILES || !h.profiles.iter().all(valid) {
            return Err(store::invalid("invalid schedule history"));
        }
        Ok(h)
    }

    fn merge(&mut self, key: &str, origin: Option<NonZeroU64>, sample: Observation) -> io::Result<()> {
        let exhausted = || store::invalid("history sequence exhausted");
        // A reset is relative to the reservation, not feedback order or the history LRU clock.
        let successor = successor(origin).ok_or_else(exhausted)?;
        let updated = self.sequence.checked_add(1).ok_or_else(exhausted)?.max(successor.get());
        self.sequence = updated;
        if self.profiles.len() >= PROFILES && !self.profiles.contains_key(key) {
            let oldest = self.profiles.values().map(|e| e.updated).min();
            self.profiles.retain(|_, e| Some(e.updated) != oldest);
        }
        let entry = self.profiles.entry(key.into()).or_insert_with(|| Entry { updated, profile: Profile::default() });
        entry.updated = updated;
        entry.profile.feedback(sample, origin, successor);
        Ok(())
    }
}

pub(super) fn profile(state: &Store, key: &str) -> Profile {
    match History::load(state) {
        Ok(mut h) => h.profiles.remove(key).map(|entry| entry.profile).unwrap_or_default(),
        Err(e) => {
            super::report(format_args!("history unavailable ({e}); using cold estimate"));
            Profile::default()
        }
    }
}

pub(super) fn record_in_context(state: &Store, key: &str, origin: Option<NonZeroU64>, sample: Observation) -> io::Result<()> {
    let _guard = store::lock(&state.history, Wait::Admin)?;
    let mut h = History::load(state)?;
    h.merge(key, origin, sample)?;
    store::save(&state.history, &h)
}

/// Record fixture observations in the initial context without acquiring a lease.
#[cfg(test)]
pub(super) fn record(state: &Store, key: &str, sample: Observation) -> io::Result<()> {
    record_in_context(state, key, None, sample)
}
