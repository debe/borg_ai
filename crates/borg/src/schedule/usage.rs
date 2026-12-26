//! How much memory the last runs of a command used beside what they had: `usage.json`, so that the next run can get what
//! it needs. How many CPUs they used is only in `jobs.jsonl`: nothing learns from it. Kept twice, under the key of the
//! exact command (model.rs `profile_key`) and under that of its kind (kind.rs). It is a file of its own since an older
//! Borg, which shares the others, refuses a field it does not know.
//!
//! A run is here if its command ran and Borg saw it end. One that was cancelled says so, as one that was only
//! partly measured does ([`Extent`]): both needed at least that much. A job that was refused, timed out or
//! could not be started used nothing and is only in `jobs.jsonl`.
//!
//! The file is written under a lock of its own, by an atomic replace, private to this user, and not by the job but by
//! the process that brings such records to the disk (late.rs). What waits for that is read with it. It is bounded: the
//! key used longest ago goes first, and of a key its oldest run. A file that is damaged or from a later Borg is reported
//! and left as it is; the job's result does not depend on it.
//!
//! Costs: O(file) per job before it queues (sizing.rs) and after its share was given back, never under the queue
//! lock, and once more for all records that are written together. Only the runs of the job's two keys are parsed.

use std::borrow::Cow;
use std::collections::{BTreeMap, btree_map};
use std::io;

use serde::{Deserialize, Serialize};
use serde_json::value::{RawValue, to_raw_value};

use super::gauge::{Extent, PeakBy};
use super::journal::{Outcome, Share, Trail};
use super::late::{self, Desk, Kind, LateError};
use super::store::{self, Store};
use super::types::{PROFILES, key_ok};
use super::{Spec, report};

/// Protocol: a file of another version is left alone.
const VERSION: u32 = 1;
/// Guard: the keys kept, as many as history.json keeps commands.
const KEYS: usize = PROFILES;
/// Derived: the fewest runs of which the highest twentieth is one of them.
pub(super) const RUNS: usize = 20;

/// One run. What was not measured is absent, never 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Run {
    pub outcome: Outcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit: Option<i32>,
    /// What the run asked for: by a flag, or if it got something else than Borg's own estimate (sizing.rs).
    /// Absent if that is what it was given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked_mib: Option<u64>,
    /// The share at the start.
    pub given: Share,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peak_mib: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peak_by: Option<PeakBy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measured: Option<Extent>,
    /// A process of it was seen to let a daemon outside do its work, which its command line did not say.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub client: bool,
    /// It ran for some time on idle CPUs of others (lend.rs), which is no normal run.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub borrowed: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File<'a> {
    version: u32,
    /// Counts the changes; `updated` is its value at the last change of a key.
    sequence: u64,
    #[serde(borrow)]
    keys: BTreeMap<&'a str, Entry<'a>>,
}

impl File<'_> {
    /// Empty for a key that is not in it.
    fn runs(&self, key: &str) -> Result<Vec<Run>, UsageError> {
        self.keys.get(key).map_or_else(|| Ok(Vec::new()), |entry| runs(entry.runs))
    }

    /// Whether `added` can go in. [`extended`] leaves out what cannot.
    fn takes(&self, added: &Added<'_>) -> Result<(), UsageError> {
        self.sequence.checked_add(added.keys().count() as u64).ok_or(UsageError::Damaged("its counter is used up"))?;
        added.keys().try_for_each(|key| self.runs(key).map(drop))
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry<'a> {
    updated: u64,
    /// The last [`RUNS`], oldest first.
    #[serde(borrow)]
    runs: &'a RawValue,
}

#[derive(Deserialize)]
struct Versioned {
    version: u32,
}

#[derive(Debug, thiserror::Error)]
pub(super) enum UsageError {
    #[error("usage.json is from a later borg and stays as it is")]
    Later,
    #[error("usage.json is damaged and stays as it is ({0})")]
    Damaged(&'static str),
    #[error("usage.json is damaged and stays as it is ({0})")]
    Unreadable(#[source] serde_json::Error),
    #[error("{0}")]
    Io(#[from] io::Error),
}

impl From<UsageError> for io::Error {
    fn from(error: UsageError) -> Self {
        match error {
            UsageError::Io(error) => error,
            other => Self::new(io::ErrorKind::InvalidData, other),
        }
    }
}

/// A run on its way into the file (late.rs).
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Added<'a> {
    #[serde(borrow)]
    command: Cow<'a, str>,
    #[serde(borrow, default, skip_serializing_if = "Option::is_none")]
    kind: Option<Cow<'a, str>>,
    run: Run,
}

impl Added<'_> {
    fn keys(&self) -> impl Iterator<Item = &str> {
        [Some(&*self.command), self.kind.as_deref()].into_iter().flatten()
    }

    fn all(records: &[Vec<u8>]) -> Vec<Added<'_>> {
        let added = records.iter().filter_map(|bytes| serde_json::from_slice::<Added<'_>>(bytes).ok());
        added.filter(|added| added.keys().all(key_ok)).collect()
    }
}

/// Leaves what a run used for the disk. Never fails: it says so on stderr.
pub(super) fn hand_over(store: &Store, desk: &Desk, spec: &Spec<'_>, trail: &Trail, outcome: Outcome) {
    let Some((keys, run)) = trail.keys().zip(trail.run(spec, outcome)) else { return };
    let added = Added { command: (&*keys.command).into(), kind: keys.kind.as_deref().map(Cow::from), run };
    // A file that does not take it is reported here, since nobody hears the process that writes.
    let left = || -> Result<(), LateError> {
        takes(store::bytes(&store.usage)?.as_deref(), &added).map_err(io::Error::from)?;
        desk.put(Kind::Run, &added)
    };
    if let Err(e) = left() {
        report(format_args!("what this job used is not kept: {e}"));
    }
}

fn takes(file: Option<&[u8]>, added: &Added<'_>) -> Result<(), UsageError> {
    file.map_or(Ok(()), |bytes| parse(bytes)?.takes(added))
}

/// Puts one into the file at once.
#[cfg(test)]
pub(super) fn add(store: &Store, command: &str, kind: Option<&str>, run: Run) -> Result<(), UsageError> {
    let path = &store.usage;
    let _lock = store::lock(path, store::Wait::Admin)?;
    let (before, added) = (store::bytes(path)?, Added { command: command.into(), kind: kind.map(Cow::from), run });
    takes(before.as_deref(), &added)?;
    Ok(store::replace(path, &extended(before.as_deref(), &[added])?)?)
}

/// The file `before` with the runs that ended since. What is no record is left out.
pub(super) fn with(before: Option<&[u8]>, records: &[Vec<u8>]) -> io::Result<Vec<u8>> {
    Ok(extended(before, &Added::all(records))?)
}

/// A key whose runs cannot be read stays as it is, and the others get theirs.
fn extended(before: Option<&[u8]>, added: &[Added<'_>]) -> Result<Vec<u8>, UsageError> {
    let mut file = before.map_or_else(|| Ok(File { version: VERSION, sequence: 0, keys: BTreeMap::new() }), parse)?;
    let mut changed: BTreeMap<&str, (u64, Vec<Run>)> = BTreeMap::new();
    for (key, run) in added.iter().flat_map(|added| added.keys().map(|key| (key, added.run))) {
        let (updated, known) = match changed.entry(key) {
            btree_map::Entry::Occupied(entry) => entry.into_mut(),
            btree_map::Entry::Vacant(entry) => match file.runs(key) {
                Ok(runs) => entry.insert((0, runs)),
                Err(_) => continue,
            },
        };
        file.sequence = file.sequence.checked_add(1).ok_or(UsageError::Damaged("its counter is used up"))?;
        *updated = file.sequence;
        known.push(run);
    }
    let raw = changed.into_iter().map(|(key, (updated, runs))| Ok((key, updated, to_raw_value(latest(&runs))?)));
    let raw = raw.collect::<serde_json::Result<Vec<_>>>().map_err(io::Error::from)?;
    file.keys.extend(raw.iter().map(|(key, updated, runs)| (*key, Entry { updated: *updated, runs })));
    evict(&mut file.keys);
    Ok(serde_json::to_vec(&file).map_err(io::Error::from)?)
}

/// What is kept of the runs of a key.
fn latest(runs: &[Run]) -> &[Run] {
    runs.get(runs.len().saturating_sub(RUNS)..).unwrap_or_default()
}

/// What is known of a command before it runs, oldest first: its own runs and those of its kind.
#[derive(Debug, Default)]
pub(super) struct Evidence {
    pub command: Vec<Run>,
    pub kind: Vec<Run>,
}

/// Reads without the lock: the file is only ever replaced as a whole. The runs that wait for the disk count too. What
/// cannot be read is an error, and then nobody knows what the command needs.
pub(super) fn evidence(store: &Store, command: &str, kind: Option<&str>) -> io::Result<Evidence> {
    let (bytes, waiting) = late::known(store, Kind::Run, &store.usage)?;
    let mut found = bytes.map_or_else(|| Ok(Evidence::default()), |bytes| known(&bytes, command, kind)).map_err(io::Error::other)?;
    for added in Added::all(&waiting) {
        for (key, runs) in [(Some(command), &mut found.command), (kind, &mut found.kind)] {
            if key.is_some_and(|key| added.keys().any(|of| of == key)) {
                runs.push(added.run);
            }
        }
    }
    for runs in [&mut found.command, &mut found.kind] {
        runs.drain(..runs.len().saturating_sub(RUNS));
    }
    Ok(found)
}

fn known(bytes: &[u8], command: &str, kind: Option<&str>) -> Result<Evidence, UsageError> {
    let file = parse(bytes)?;
    Ok(Evidence { command: file.runs(command)?, kind: kind.map_or_else(|| Ok(Vec::new()), |key| file.runs(key))? })
}

/// Lets the keys used longest ago go.
fn evict(keys: &mut BTreeMap<&str, Entry<'_>>) {
    while keys.len() > KEYS
        && let Some(oldest) = keys.iter().min_by_key(|(_, entry)| entry.updated).map(|(&key, _)| key)
    {
        keys.remove(oldest);
    }
}

fn parse(bytes: &[u8]) -> Result<File<'_>, UsageError> {
    let file: File<'_> = serde_json::from_slice(bytes).map_err(|e| later(bytes).unwrap_or(UsageError::Unreadable(e)))?;
    if file.version != VERSION {
        return Err(later(bytes).unwrap_or(UsageError::Damaged("its version is unknown")));
    }
    let valid = |(key, entry): (&&str, &Entry<'_>)| key_ok(key) && (1..=file.sequence).contains(&entry.updated);
    if file.keys.len() > KEYS || !file.keys.iter().all(valid) {
        return Err(UsageError::Damaged("its keys are not what borg writes"));
    }
    Ok(file)
}

fn later(bytes: &[u8]) -> Option<UsageError> {
    serde_json::from_slice::<Versioned>(bytes).is_ok_and(|file| file.version > VERSION).then_some(UsageError::Later)
}

fn runs(raw: &RawValue) -> Result<Vec<Run>, UsageError> {
    serde_json::from_str(raw.get()).map_err(UsageError::Unreadable)
}

/// A full file: its keys, its bytes and the run it is full of.
fn full() -> io::Result<(Vec<String>, Vec<u8>, Run)> {
    let run = Run {
        outcome: Outcome::Finished,
        exit: Some(0),
        asked_mib: Some(4096),
        given: Share { cpu: 4, memory_mib: 4096 },
        peak_mib: Some(3100),
        peak_by: Some(PeakBy::Processes),
        measured: Some(Extent::Whole),
        client: false,
        borrowed: false,
    };
    let keys: Vec<_> = (0..KEYS).map(|n| blake3::hash(&n.to_le_bytes()).to_hex().to_string()).collect();
    let runs = to_raw_value(&[run; RUNS])?;
    let entries = keys.iter().zip(1..).map(|(key, updated)| (key.as_str(), Entry { updated, runs: &runs })).collect();
    let bytes = serde_json::to_vec(&File { version: VERSION, sequence: KEYS as u64, keys: entries })?;
    Ok((keys, bytes, run))
}

/// A full file with one more run: read, changed and made ready to write.
pub(super) fn bench() -> io::Result<impl FnMut() -> u64> {
    let (keys, bytes, run) = full()?;
    let added = [Added { command: keys[0].clone().into(), kind: Some(keys[1].clone().into()), run }];
    Ok(move || extended(Some(&bytes), &added).map_or(0, |bytes| bytes.len() as u64))
}

/// A full file asked for the runs of two keys.
pub(super) fn bench_evidence() -> io::Result<impl FnMut() -> u64> {
    let (keys, bytes, _) = full()?;
    Ok(move || known(&bytes, &keys[0], Some(&keys[1])).map_or(0, |found| (found.command.len() + found.kind.len()) as u64))
}

/// Two keys with all the runs that are kept.
pub(super) fn bench_runs() -> io::Result<Evidence> {
    let (_, _, run) = full()?;
    Ok(Evidence { command: vec![run; RUNS], kind: vec![run; RUNS] })
}

#[cfg(test)]
mod tests;
