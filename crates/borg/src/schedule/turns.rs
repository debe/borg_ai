//! Whose turn it is for the full request (protocol/sizing.rs), per command or kind: `turns.json`. A turn is taken
//! before the run queues, under a lock of its own, so that drones that start one command at the same time
//! take turns too. A run that then gets no share gives a full turn back. It is a file of its own because an older
//! Borg, which shares the others, refuses a field it does not know.
//!
//! **Where.** The working copy is beside the queue in memory: a turn is written before the run queues, and beside
//! heavy writers that write to the disk took over a minute. The process that brings the records of ended jobs to the
//! disk (late.rs) copies it too.
//! What a logout loses are the turns since the last copy: one more full or smaller share than was due.
//!
//! It is not synced and nothing depends on it but the next full turn: a file that cannot be read starts again, one
//! of a later Borg stays as it is and the request counts. A Borg that is killed while it waits loses its turn.
//!
//! Costs: O(keys), one small read and write, and only for a run that would get a smaller share.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::place::Folder;
use super::protocol::{Sizing, Spent};
use super::store::{self, Store, Wait};
use super::types::{PROFILES, key_ok};

/// Protocol: a file of a later version is left alone.
const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File<'a> {
    version: u32,
    /// Counts the changes; `updated` is its value at the last change of a key.
    sequence: u64,
    #[serde(borrow)]
    keys: BTreeMap<&'a str, Entry>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    updated: u64,
    /// The smaller shares since the last full one.
    smaller: u8,
}

#[derive(Deserialize)]
struct Versioned {
    version: u32,
}

impl<'a> File<'a> {
    fn new() -> Self {
        Self { version: VERSION, sequence: 0, keys: BTreeMap::new() }
    }

    /// None if a later Borg wrote it.
    fn parse(bytes: &'a [u8]) -> Option<Self> {
        if serde_json::from_slice::<Versioned>(bytes).is_ok_and(|file| file.version > VERSION) {
            return None;
        }
        let whole = |file: &File<'_>| file.keys.len() <= PROFILES && file.sequence < u64::MAX && file.keys.keys().all(|key| key_ok(key));
        Some(serde_json::from_slice(bytes).ok().filter(whole).unwrap_or_else(Self::new))
    }

    fn turn(&self, key: &str) -> Spent {
        self.keys.get(key).and_then(|entry| Spent::new(entry.smaller)).unwrap_or_default()
    }

    fn set(&mut self, key: &'a str, turn: Spent) {
        self.sequence += 1;
        self.keys.insert(key, Entry { updated: self.sequence, smaller: turn.spent() });
        if self.keys.len() > PROFILES
            && let Some(oldest) = self.keys.iter().min_by_key(|(_, entry)| entry.updated).map(|(&key, _)| key)
        {
            self.keys.remove(oldest);
        }
    }
}

/// The file's name beside the queue in memory.
const NAME: &str = "turns.json";

/// The working copy, or the one on the disk as long as there is no other. Unreadable is as good as damaged: what
/// a write then cannot replace either is an error there.
fn read(store: &Store, memory: Option<&Folder>) -> Vec<u8> {
    let read = |path: &Path| store::bytes(path).ok().flatten();
    memory.and_then(|folder| read(&folder.file(NAME))).or_else(|| read(&store.turns)).unwrap_or_default()
}

/// Copies the turns to the disk, which may take as long as a busy disk likes. No job waits for it.
///
/// # Errors
/// They stay in memory, for the next copy.
pub(super) fn keep(store: &Store) -> io::Result<()> {
    let Some(turns) = store.memory_folder().and_then(|folder| store::bytes(&folder.file(NAME)).ok().flatten()) else { return Ok(()) };
    if store::bytes(&store.turns)?.is_some_and(|kept| kept == turns) {
        return Ok(());
    }
    // Not the turns' own lock: a job that wants to start must not wait for this. No job takes this one.
    let _lock = store::lock(&store.usage, Wait::Admin)?;
    store::replace_unsynced(&store.turns, &read(store, store.memory_folder().as_ref()))
}

/// The turn of the next run under `key`. Takes nothing.
pub(super) fn peek(store: &Store, key: &str) -> Spent {
    let bytes = read(store, store.memory_folder().as_ref());
    File::parse(&bytes).map(|file| file.turn(key)).unwrap_or_default()
}

/// Lets `decide` spend the turn of `key`.
pub(super) fn take(store: &Store, key: &str, decide: impl FnOnce(Spent) -> io::Result<Sizing>) -> io::Result<Sizing> {
    change(store, key, |turn| {
        let sizing = decide(turn)?;
        Ok((sizing, next(turn, sizing)))
    })
}

/// Whose turn it is after a run that got `sizing`.
pub(super) fn next(turn: Spent, sizing: Sizing) -> Spent {
    match sizing {
        Sizing::Less(next) => next,
        Sizing::Refresh => Spent::default(),
        Sizing::Unknown | Sizing::Needed => turn,
    }
}

/// The full turn that a run took and could not use is the next one's.
pub(super) fn give_back(store: &Store, key: &str) -> io::Result<()> {
    change(store, key, |_| Ok(((), Spent::FULL)))
}

fn change<T>(store: &Store, key: &str, edit: impl FnOnce(Spent) -> io::Result<(T, Spent)>) -> io::Result<T> {
    let _lock = store::lock(&store.turns, Wait::Admin)?;
    let memory = store.memory_folder();
    let bytes = read(store, memory.as_ref());
    let mut file = File::parse(&bytes).ok_or_else(|| store::invalid("turns.json is from a later borg"))?;
    let (out, next) = edit(file.turn(key))?;
    file.set(key, next);
    let path = memory.as_ref().map_or_else(|| store.turns.clone(), |folder| folder.file(NAME));
    store::replace_unsynced(&path, &serde_json::to_vec(&file)?)?;
    Ok(out)
}

/// The next turn in a full file, but for the read and the write.
pub(super) fn bench() -> io::Result<impl FnMut() -> u64> {
    let keys: Vec<_> = (0..PROFILES).map(|n| format!("{n:064x}")).collect();
    let mut full = File::new();
    keys.iter().for_each(|key| full.set(key, Spent::default()));
    let bytes = serde_json::to_vec(&full)?;
    Ok(move || {
        let Some(mut file) = File::parse(&bytes) else { return 0 };
        file.set(&keys[0], Spent::FULL);
        serde_json::to_vec(&file).map_or(0, |bytes| bytes.len() as u64)
    })
}

#[cfg(test)]
mod tests;
