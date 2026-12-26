//! Every finished job still in the file, for a view that stays open: the first look reads the file, a later
//! one only the lines appended since.
//!
//! An append leaves everything before it as it was. Whatever else happened to the file (a prune, a copy put
//! in its place, an edit) makes it another one, read again from the start: another inode, a length that did
//! not grow, or another line where the last one read was. The file read last stays open, so that its inode
//! cannot come back as a different file.
//!
//! Costs: one `stat` while nothing changed, else O(appended). Memory: a [`Record`] of at most
//! [`RECORD`] bytes per line, and each different text once. The list of a busy month's 9,000 lines takes 5.5 MB, the
//! spare room of a grown list included, and that of ten times as many 44 MB: only the 30 days of the file bound it. A
//! line longer than [`TAIL`] is damaged: it is skipped and counted, and no more than that of it is held at once.

use std::collections::HashSet;
use std::fs::{File, Metadata};
use std::io::{self, BufRead, BufReader, Read as _, Seek as _, SeekFrom};
use std::os::unix::fs::{FileExt as _, MetadataExt as _};
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Serialize, Serializer};

use super::recent::{TAIL, parse};
use super::{CpuBy, Extent, Held, Line, Outcome, PeakBy, Share, Text};
use crate::names;
use crate::schedule::store::{self, Stamp};

/// A text shared by all jobs that have it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(in crate::schedule) struct Name(Arc<str>);

impl Name {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for Name {
    fn from(text: &str) -> Self {
        Self(text.into())
    }
}

impl std::borrow::Borrow<str> for Name {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl Serialize for Name {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

/// A [`Line`] to keep, with its fields. Copying one copies no text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(in crate::schedule) struct Record {
    pub ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ticket: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<Name>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub harness: Option<Name>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repo: Option<Name>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<Name>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub program: Option<Name>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub queued_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub released_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asked: Option<Share>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub share: Option<Share>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub largest: Option<Share>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub smallest: Option<Share>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cpu_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub busiest_milli: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub busiest_by: Option<CpuBy>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peak_mib: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peak_by: Option<PeakBy>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub held_back: Option<Held>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub measured: Option<Extent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub borrowed_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit: Option<i32>,
    pub outcome: Outcome,
}

/// Guard: the bytes of a [`Record`]: thousands are held (module doc).
const RECORD: usize = 336;
const _: () = assert!(size_of::<Record>() <= RECORD);

/// Whether there is anything to look at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::schedule) enum Kept {
    Missing,
    Unreadable,
    Read,
}

/// The file as far as it was read.
struct Source {
    _pinned: File,
    inode: (u64, u64),
    len: u64,
    stamp: Stamp,
    /// Where the next line starts, and the line that ends there; of one that is too long, its last part.
    end: u64,
    last: Vec<u8>,
}

impl Source {
    /// Whether `file` is this one with something appended.
    fn grew_into(&self, file: &File, meta: &Metadata) -> io::Result<bool> {
        if self.inode != (meta.dev(), meta.ino()) || meta.len() <= self.len {
            return Ok(false);
        }
        let Some(at) = self.end.checked_sub(self.last.len() as u64) else { return Ok(false) };
        let mut same = vec![0; self.last.len()];
        file.read_exact_at(&mut same, at)?;
        Ok(same == self.last)
    }
}

pub(in crate::schedule) struct Ledger {
    path: Option<PathBuf>,
    source: Option<Source>,
    pub kept: Kept,
    /// In the order they were written.
    pub records: Vec<Record>,
    /// Lines that are damaged or of a later version.
    pub skipped: u64,
    /// Another one whenever any of the above may be: what was made of them before holds no longer.
    pub version: u64,
    names: HashSet<Name>,
    /// Bytes of lines taken in so far.
    #[cfg(test)]
    pub read: u64,
}

impl Ledger {
    pub fn at(path: Option<PathBuf>) -> Self {
        Self {
            path,
            source: None,
            kept: Kept::Unreadable,
            records: Vec::new(),
            skipped: 0,
            version: 0,
            names: HashSet::new(),
            #[cfg(test)]
            read: 0,
        }
    }

    /// Takes in what changed since the last look.
    pub fn refresh(&mut self) {
        let Some(path) = &self.path else { return };
        let stamp = path.symlink_metadata().map(Stamp::from);
        if let (Ok(now), Some(source)) = (&stamp, &self.source)
            && source.stamp == *now
        {
            return;
        }
        match stamp.and_then(|_| store::reader(path)).and_then(|(file, meta)| self.follow(file, &meta)) {
            Ok(()) => {
                self.kept = Kept::Read;
                self.version += 1;
            }
            Err(e) => {
                self.forget();
                self.kept = if e.kind() == io::ErrorKind::NotFound { Kept::Missing } else { Kept::Unreadable };
            }
        }
    }

    /// Bytes set aside for the last line. A buffer never shrinks, so also the most that was held of it.
    #[cfg(test)]
    pub fn held(&self) -> usize {
        self.source.as_ref().map_or(0, |source| source.last.capacity())
    }

    /// Bytes the list of the jobs takes, its spare room included.
    #[cfg(test)]
    pub fn listed(&self) -> usize {
        self.records.capacity() * size_of::<Record>()
    }

    /// The jobs of `lines` that are not in the file as it was read.
    pub fn missing(&mut self, lines: &[Vec<u8>]) -> Vec<Record> {
        let jobs: Vec<_> = lines.iter().filter_map(|line| parse(line)).map(|line| Record::of(&line, &mut self.names)).collect();
        if jobs.is_empty() {
            return jobs;
        }
        let times: HashSet<u64> = jobs.iter().map(|job| job.ms).collect();
        let written: Vec<_> = self.records.iter().filter(|job| times.contains(&job.ms)).collect();
        jobs.into_iter().filter(|job| !written.contains(&job)).collect()
    }

    /// Back to nothing read, so that the next look reads the whole file.
    pub fn forget(&mut self) {
        *self = Self { version: self.version + 1, ..Self::at(self.path.take()) };
    }

    /// The stamp is from before the read: what is appended meanwhile changes the next one.
    fn follow(&mut self, file: File, meta: &Metadata) -> io::Result<()> {
        let grew = match &self.source {
            Some(source) => source.grew_into(&file, meta)?,
            None => false,
        };
        if !grew {
            self.forget();
        }
        let (mut end, mut last) = self.source.take().map(|source| (source.end, source.last)).unwrap_or_default();
        end = self.take_in(&file, end, meta.len(), &mut last)?;
        self.source = Some(Source { _pinned: file, inode: (meta.dev(), meta.ino()), len: meta.len(), stamp: meta.clone().into(), end, last });
        Ok(())
    }

    /// Reads the lines from `at` to `len` and returns where the next one starts. A last line without its
    /// end counts once it is whole: until then a write may be under way, or it was torn, and the
    /// next look starts there again.
    fn take_in(&mut self, mut file: &File, mut at: u64, len: u64, last: &mut Vec<u8>) -> io::Result<u64> {
        file.seek(SeekFrom::Start(at))?;
        let mut input = BufReader::new(file.take(len.saturating_sub(at)));
        let mut line = Vec::new();
        loop {
            let (read, whole) = next_line(&mut input, &mut line)?;
            let parsed = if whole { parse(&line) } else { None };
            if read == 0 || (parsed.is_none() && !line.ends_with(b"\n")) {
                return Ok(at);
            }
            match parsed {
                Some(parsed) => {
                    let record = Record::of(&parsed, &mut self.names);
                    self.records.push(record);
                }
                None => self.skipped += u64::from(!whole || !line.trim_ascii().is_empty()),
            }
            at += read;
            #[cfg(test)]
            {
                self.read += read;
            }
            std::mem::swap(last, &mut line);
        }
    }
}

/// Reads one line into `line`, and says how long it was and whether `line` holds all of it: of one longer than
/// [`TAIL`] only the last part stays.
fn next_line(input: &mut impl BufRead, line: &mut Vec<u8>) -> io::Result<(u64, bool)> {
    line.clear();
    let (mut read, mut whole) = (0, true);
    loop {
        let room = TAIL.saturating_sub(line.len() as u64);
        let more = input.by_ref().take(room).read_until(b'\n', line)? as u64;
        read += more;
        if more == 0 || line.ends_with(b"\n") {
            return Ok((read, whole));
        }
        if more == room {
            whole = false;
            line.drain(..line.len() / 2);
        }
    }
}

impl Record {
    /// The text is cleaned as `borg top` cleans it: another program may have written the file.
    fn of(line: &Line<'_>, names: &mut HashSet<Name>) -> Self {
        let mut keep = |text: &str| {
            names.get(text).cloned().unwrap_or_else(|| {
                let new = Name::from(text);
                names.insert(new.clone());
                new
            })
        };
        // An id is whole or none: cut to a name's length it would be another one.
        let session = line.session.as_ref().and_then(|Text(id)| super::session(id)).map(&mut keep);
        let mut name = |text: &Option<Text<'_>>| Some(names::clean(&text.as_ref()?.0)).filter(|text| !text.is_empty()).map(|text| keep(&text));
        Self {
            ms: line.ms,
            ticket: line.ticket,
            session,
            harness: name(&line.harness),
            repo: name(&line.repo),
            label: name(&line.label),
            program: name(&line.program),
            queued_ms: line.queued_ms,
            started_ms: line.started_ms,
            ended_ms: line.ended_ms,
            released_ms: line.released_ms,
            asked: line.asked,
            share: line.share,
            largest: line.largest,
            smallest: line.smallest,
            cpu_ms: line.cpu_ms,
            busiest_milli: line.busiest_milli,
            busiest_by: line.busiest_by,
            peak_mib: line.peak_mib,
            peak_by: line.peak_by,
            held_back: line.held_back,
            measured: line.measured,
            borrowed_ms: line.borrowed_ms,
            exit: line.exit,
            outcome: line.outcome,
        }
    }
}
