//! The last finished jobs, for a view that is drawn again every second.

use std::io;
use std::os::unix::fs::FileExt as _;
use std::path::{Path, PathBuf};

use super::{Line, Outcome, Text, VERSION};
use crate::clock::lasting;
use crate::names;
use crate::schedule::describe::{Details, Reader};
use crate::schedule::late;
use crate::schedule::store::{self, Stamp, Store};
use crate::schedule::view;
use crate::top::{Drone, SEP};

/// Display: how many finished jobs the view lists.
const SHOWN: usize = 100;
/// Display: a share given back this long after the command ended was held by what it left behind; less is
/// borg's own work.
const HELD_MS: u64 = 1_000;
/// Guard: the bytes read for them. A line is under 1,280 bytes, so they always fit. A longer line than this
/// is none of borg's, and no view of the file has it.
pub(super) const TAIL: u64 = 128 * 1024;

/// The finished jobs as lines, newest first, or why there are none.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Past {
    /// No job has ended here yet, as far as this version knows.
    Missing,
    Unreadable,
    /// Empty when the file holds no line this version can read.
    Shown(Vec<String>),
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Tail {
    Missing,
    Unreadable,
    Read(Vec<Line<'static>>),
}

/// The tail of the file as it was when it last changed, and the jobs whose lines wait for the disk.
pub(crate) struct Recent {
    path: Option<PathBuf>,
    /// Where lines can wait.
    store: Option<Store>,
    seen: Option<Seen>,
    pub(super) tail: Tail,
}

/// The file and the shelves (late.rs) as they were.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Seen(Option<Stamp>, [Option<Stamp>; 2]);

impl Recent {
    #[must_use]
    pub fn new() -> Self {
        Self { store: Store::open().ok(), ..Self::at(store::directory().ok().map(|dir| store::journal(&dir))) }
    }

    pub(super) fn at(path: Option<PathBuf>) -> Self {
        Self { path, store: None, seen: None, tail: Tail::Unreadable }
    }

    #[cfg(all(test, target_os = "linux"))]
    pub(in crate::schedule) fn of(store: Store) -> Self {
        Self { path: Some(store.journal.clone()), store: Some(store), ..Self::at(None) }
    }

    #[cfg(all(test, target_os = "linux"))]
    pub(in crate::schedule) fn tickets(&self) -> Vec<u64> {
        if let Tail::Read(jobs) = &self.tail { jobs.iter().filter_map(|job| job.ticket).collect() } else { Vec::new() }
    }

    /// The finished jobs, named after `drones` as they are called now.
    pub fn past<'a>(&mut self, drones: impl IntoIterator<Item = &'a Drone>, now: i64) -> Past {
        self.refresh();
        match &self.tail {
            Tail::Missing => Past::Missing,
            Tail::Unreadable => Past::Unreadable,
            Tail::Read(jobs) => Past::Shown(view::finished(jobs, &Reader::new(drones), now)),
        }
    }

    /// Reads it next time, changed or not.
    pub(super) fn forget(&mut self) {
        self.seen = None;
    }

    /// Reads the tail and what waits again if either is another than last time. Returns whether it did. The stamps are
    /// from before the read: what is written meanwhile changes the next ones.
    pub(in crate::schedule) fn refresh(&mut self) -> bool {
        let Some(path) = &self.path else { return false };
        let seen = Seen(Stamp::of(path), self.store.as_ref().map(late::stamps).unwrap_or_default());
        if seen.0.is_some() && self.seen == Some(seen) {
            return false;
        }
        let waiting = self.store.as_ref().map(late::lines).unwrap_or_default();
        let waiting: Vec<_> = waiting.iter().rev().filter_map(|line| parse(line)).map(Line::into_owned).collect();
        (self.seen, self.tail) = match read(path) {
            Ok(jobs) => (Some(seen), Tail::Read(newest(waiting, jobs))),
            Err(e) if e.kind() == io::ErrorKind::NotFound && waiting.is_empty() => (None, Tail::Missing),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (None, Tail::Read(newest(waiting, Vec::new()))),
            Err(_) => (None, Tail::Unreadable),
        };
        true
    }
}

/// Lines that wait, but for those written since they were read, and then those of the file.
fn newest(mut waiting: Vec<Line<'static>>, jobs: Vec<Line<'static>>) -> Vec<Line<'static>> {
    waiting.retain(|line| !jobs.contains(line));
    waiting.extend(jobs);
    waiting.truncate(SHOWN);
    waiting
}

/// The newest lines, newest first.
fn read(path: &Path) -> io::Result<Vec<Line<'static>>> {
    let (file, meta) = store::reader(path)?;
    let from = meta.len().saturating_sub(TAIL);
    let mut bytes = vec![0; usize::try_from(meta.len() - from).map_err(io::Error::other)?];
    file.read_exact_at(&mut bytes, from)?;
    let whole = if from == 0 { 0 } else { bytes.iter().position(|&b| b == b'\n').map_or(bytes.len(), |end| end + 1) };
    let lines = bytes.get(whole..).unwrap_or_default().rsplit(|&b| b == b'\n');
    Ok(lines.filter_map(parse).take(SHOWN).map(Line::into_owned).collect())
}

impl Text<'_> {
    fn clean(&self) -> String {
        names::clean(&self.0)
    }
}

/// What stands for a drone that no longer shows: its repo and its harness.
pub(in crate::schedule) fn whereabouts(repo: Option<&str>, harness: Option<&str>) -> Option<String> {
    let parts: Vec<&str> = repo.into_iter().chain(harness).collect();
    (!parts.is_empty()).then(|| parts.join(SEP))
}

/// None for a line that is damaged or of another version.
pub(in crate::schedule) fn parse(line: &[u8]) -> Option<Line<'_>> {
    serde_json::from_slice(line).ok().filter(|line: &Line<'_>| line.v == VERSION)
}

/// What the view says about a line. The file is this user's own, but its text is cleaned again: it goes to a
/// terminal, and another program may have written it.
impl Line<'_> {
    pub fn ended_as(&self) -> String {
        match (self.outcome, self.exit) {
            (Outcome::Finished, Some(0)) => "finished".to_owned(),
            (Outcome::Finished, Some(code)) => format!("failed ({code})"),
            (Outcome::Finished, None) => "lost".to_owned(),
            (Outcome::Cancelled, _) => "cancelled".to_owned(),
            (Outcome::Refused, _) => "refused".to_owned(),
            (Outcome::TimedOut, _) => "timed out".to_owned(),
            (Outcome::NotStarted, _) => "not started".to_owned(),
        }
    }

    /// How long the command itself ran.
    pub fn ran_ms(&self) -> Option<u64> {
        Some(self.ended_ms?.saturating_sub(self.started_ms?))
    }

    /// Its drone if that still shows, else the repo and the harness.
    pub fn who(&self, reader: &Reader<'_>) -> String {
        let session = self.session.as_ref().map(|Text(id)| id.as_ref());
        reader.drone(session).unwrap_or_else(|| {
            let [repo, harness] = [&self.repo, &self.harness].map(|text| text.as_ref().map(Text::clean));
            whereabouts(repo.as_deref(), harness.as_deref()).unwrap_or_else(|| "-".to_owned())
        })
    }

    /// Its label and program, after what became of its share if that outlived the command.
    pub fn what(&self) -> String {
        let program = Details { command: self.program.as_ref().map(Text::clean), ..Details::default() };
        let what = program.what(self.label.as_ref().map(Text::clean).as_deref());
        match (self.ended_ms, self.released_ms) {
            (Some(_), None) => format!("[share not confirmed free] {what}"),
            (Some(ended), Some(freed)) if freed.saturating_sub(ended) >= HELD_MS => {
                format!("[share held {} longer] {what}", lasting(freed - ended))
            }
            _ => what,
        }
    }

    pub(super) fn into_owned(self) -> Line<'static> {
        let own = |text: Option<Text<'_>>| text.map(|Text(t)| Text(t.into_owned().into()));
        Line {
            v: self.v,
            ms: self.ms,
            ticket: self.ticket,
            session: own(self.session),
            harness: own(self.harness),
            repo: own(self.repo),
            label: own(self.label),
            program: own(self.program),
            queued_ms: self.queued_ms,
            started_ms: self.started_ms,
            ended_ms: self.ended_ms,
            released_ms: self.released_ms,
            asked: self.asked,
            share: self.share,
            largest: self.largest,
            smallest: self.smallest,
            cpu_ms: self.cpu_ms,
            busiest_milli: self.busiest_milli,
            busiest_by: self.busiest_by,
            peak_mib: self.peak_mib,
            peak_by: self.peak_by,
            held_back: self.held_back,
            measured: self.measured,
            borrowed_ms: self.borrowed_ms,
            exit: self.exit,
            outcome: self.outcome,
        }
    }
}
