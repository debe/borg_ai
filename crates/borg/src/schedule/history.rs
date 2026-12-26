//! Completion feedback is independent of queue leases and never held across an admission or a child. An ended job
//! only leaves it (late.rs); every reader here takes the file and what waits for it together.
//! An unreadable profile file cannot be replaced by a cold estimate, even after a successful command.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::io;
use std::num::NonZeroU64;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::cadence::successor;
use super::late::{self, Desk, Kind, LateError};
use super::model::Profile;
use super::store::{self, Store};
use super::types::{PROFILES, key_ok};
use super::{Observation, ProfileKey};

#[cfg(test)]
mod tests;

/// Protocol: feedback remains readable across a drained scheduler upgrade.
const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct History {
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

/// What one job taught, on its way into the file (late.rs).
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Feedback<'a> {
    #[serde(borrow)]
    pub key: Cow<'a, str>,
    pub origin: Option<NonZeroU64>,
    pub sample: Observation,
}

impl History {
    /// With what waits for the disk.
    pub fn load(state: &Store) -> io::Result<Self> {
        let (bytes, waiting) = late::known(state, Kind::Feedback, &state.history)?;
        Self::of(bytes.as_deref(), &waiting)
    }

    /// One that has to be there.
    pub fn read(path: &Path) -> io::Result<Self> {
        Self::parse(&store::bytes(path)?.ok_or(io::ErrorKind::NotFound)?)
    }

    /// The file `before` with `records`. One that is no record or cannot be added is left out: the job has said so.
    fn of(before: Option<&[u8]>, records: &[Vec<u8>]) -> io::Result<Self> {
        let mut h = before.map_or_else(|| Ok(Self { version: VERSION, sequence: 0, profiles: BTreeMap::new() }), Self::parse)?;
        let feedback = records.iter().filter_map(|bytes| serde_json::from_slice::<Feedback<'_>>(bytes).ok());
        for f in feedback.filter(|f| key_ok(&f.key)) {
            let _ = h.merge(&f.key, f.origin, f.sample);
        }
        Ok(h)
    }

    fn parse(bytes: &[u8]) -> io::Result<Self> {
        let h: Self = store::parse(bytes)?;
        let valid = |(key, e): (&String, &Entry)| key_ok(key) && e.valid(h.sequence);
        if h.version != VERSION || h.profiles.len() > PROFILES || !h.profiles.iter().all(valid) {
            return Err(store::invalid("invalid schedule history"));
        }
        Ok(h)
    }

    pub fn profiles(&self) -> impl Iterator<Item = &Profile> {
        self.profiles.values().map(|entry| &entry.profile)
    }

    pub fn profile(&self, key: &str) -> Option<&Profile> {
        self.profiles.get(key).map(|entry| &entry.profile)
    }

    /// An error changes nothing.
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

/// The file `before` with what jobs taught since.
pub(super) fn with(before: Option<&[u8]>, records: &[Vec<u8>]) -> io::Result<Vec<u8>> {
    store::encode(&History::of(before, records)?)
}

/// Leaves what the job taught for the disk. A file that does not take it is reported by the job, since nobody hears the
/// process that writes.
pub(super) fn hand_over(state: &Store, desk: &Desk, feedback: &Feedback<'_>) -> Result<(), LateError> {
    History::of(store::bytes(&state.history)?.as_deref(), &[])?.merge(&feedback.key, feedback.origin, feedback.sample)?;
    desk.put(Kind::Feedback, feedback)
}

/// Puts one into the file at once.
#[cfg(test)]
pub(super) fn record_in_context(state: &Store, key: &str, origin: Option<NonZeroU64>, sample: Observation) -> io::Result<()> {
    let _guard = store::lock(&state.history, store::Wait::Admin)?;
    let record = serde_json::to_vec(&Feedback { key: key.into(), origin, sample })?;
    store::replace(&state.history, &with(store::bytes(&state.history)?.as_deref(), &[record])?)
}

/// Record fixture observations in the initial context without acquiring a lease.
#[cfg(test)]
pub(super) fn record(state: &Store, key: &str, sample: Observation) -> io::Result<()> {
    record_in_context(state, key, None, sample)
}
