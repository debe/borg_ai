//! What an ended job leaves for the disk: its records wait here until one process has written them, so that nobody
//! who called `borg schedule run` waits for a busy disk. That took up to 90 s beside heavy writers, and the locks were
//! then busy for so long that most records were lost.
//!
//! **Where.** One small file per record in a [`Shelf`]: a folder beside the queue's in memory (place.rs `beside`), or
//! in the state folder where that cannot be had. There the caller can still wait for the disk to take the names of
//! three small files, but for no sync. A record is an addition and never a state, so an old one cannot overwrite
//! newer data.
//!
//! **Who writes.** The job that ends starts a [`writer`] if none holds the shelf's lock: a process of its own that
//! keeps nothing of the caller's open and ends when nothing waits. While the disk is stuck there is one, and it holds
//! no lock that a job waits for. If it dies, the next job that ends starts another. Only a job whose writer would die
//! with it stays until that is done.
//!
//! **Once.** `history.json` and `usage.json`: the new file is ready under a name of the shelf's own, then an
//! [`Intent`] names the records in it, then the rename makes it true. An intent without that file was carried out.
//! `jobs.jsonl`: the intent says where the file ended before the records were appended, so what is there already can
//! be told from what is not. `protocol/late.rs` decides for the first kind, and both are proven there.
//!
//! **Who reads.** [`known`] and [`lines`] give what is on the disk together with what waits, so the next job knows
//! what the last one taught.
//!
//! **What is lost:** what waits when the last session of the user ends or the machine stops, and what does not fit
//! ([`MOST`]). In the state folder a shelf has the boot in its name, and those of earlier boots are thrown away: after a
//! power loss nobody could tell what was written.

use std::cell::Cell;
use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use serde::{Deserialize, Serialize};

use super::place::Folder;
use super::store::{self, Stamp, Store};
use super::{platform, protocol, report};
use crate::evolution::Flock;

#[cfg(test)]
pub(super) mod tests;
mod writer;

#[cfg(test)]
pub(super) use writer::all as write_all;
pub(super) use writer::{FLAG, wake, write};

/// Guard: the files on one shelf, three per job. With [`BYTES`] at most 12 MiB of memory: a job every half second for
/// eight minutes in which the disk takes nothing.
const MOST: usize = 3072;
/// Guard: the bytes of one record. The longest is a line of `jobs.jsonl`, under 1,280.
const BYTES: usize = 4096;
/// Guard: looks at a file that is replaced again and again. Then what waits is left out for once.
const LOOKS: u8 = 16;
/// What the name of a record ends with while it is being written.
const NEW: &str = "new";
/// What the name of a shelf in the state folder begins with.
pub(super) const DISK: &str = "late-";
/// Held by the writer of a shelf.
const LOCK: &str = "writer.lock";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// For `history.json`.
    Feedback,
    /// For `usage.json`.
    Run,
    /// For `jobs.jsonl`.
    Line,
}

impl Kind {
    const ALL: [Self; 3] = [Self::Feedback, Self::Run, Self::Line];

    /// The end of a record's name.
    const fn ending(self) -> &'static str {
        match self {
            Self::Feedback => ".feedback",
            Self::Run => ".run",
            Self::Line => ".line",
        }
    }

    const fn intent(self) -> &'static str {
        match self {
            Self::Feedback => "feedback.intent",
            Self::Run => "run.intent",
            Self::Line => "line.intent",
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub(super) enum LateError {
    #[error("too many records wait for the disk")]
    Full,
    #[error("its record is too long")]
    Long,
    #[error("there is no place for it ({0})")]
    Nowhere(String),
    #[error("{0}")]
    Io(#[from] io::Error),
}

/// Which records a file is about to hold. Written before it does.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Intent {
    pub names: Vec<String>,
    /// Where the file ended before they were appended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<End>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct End {
    pub device: u64,
    pub inode: u64,
    pub len: u64,
}

/// A folder with records that wait.
#[derive(Debug)]
pub(super) enum Shelf {
    Memory(Folder),
    Disk(PathBuf),
}

impl Shelf {
    /// For an ending job, made if there is none. Never in a state folder of another user, who could not use it.
    fn make(store: &Store) -> io::Result<Self> {
        store.own()?;
        let memory = store.beside(true).map_err(io::Error::from).and_then(|folder| folder.close().map(|()| folder));
        if let Ok(folder) = memory {
            return Ok(Self::Memory(folder));
        }
        let path = store.shelf();
        match fs::DirBuilder::new().mode(0o700).create(&path) {
            Err(e) if e.kind() != ErrorKind::AlreadyExists => return Err(e),
            _ => {}
        }
        if path.symlink_metadata()?.is_dir() { Ok(Self::Disk(path)) } else { Err(store::invalid("not a folder")) }
    }

    /// Those there are. Not every process sees the memory, so there can be two. None for another user: not even its
    /// lock may be made there.
    fn all(store: &Store) -> Vec<Self> {
        if store.own().is_err() {
            return Vec::new();
        }
        let disk = Some(store.shelf()).filter(|path| path.symlink_metadata().is_ok_and(|meta| meta.is_dir()));
        store.beside(false).ok().map(Self::Memory).into_iter().chain(disk.map(Self::Disk)).collect()
    }

    fn file(&self, name: &str) -> PathBuf {
        match self {
            Self::Memory(folder) => folder.file(name),
            Self::Disk(path) => path.join(name),
        }
    }

    /// Where this shelf's writer makes the next `path` ready. No other writer uses that name, an older Borg's neither.
    fn draft(&self, path: &Path) -> PathBuf {
        path.with_extension(match self {
            Self::Memory(_) => "json.late",
            Self::Disk(_) => "json.late-disk",
        })
    }

    /// The names of everything here.
    fn entries(&self) -> io::Result<Vec<String>> {
        let names = fs::read_dir(self.file("."))?.map(|entry| entry.map(|entry| entry.file_name().into_string()));
        names.filter_map(|name| name.map(Result::ok).transpose()).collect()
    }

    /// The records of one kind, oldest first.
    pub fn names(&self, kind: Kind) -> io::Result<Vec<String>> {
        let mut names = self.entries()?;
        names.retain(|name| name.ends_with(kind.ending()));
        names.sort_unstable();
        Ok(names)
    }

    fn waits(&self) -> io::Result<bool> {
        Ok(self.entries()?.iter().any(|name| Kind::ALL.iter().any(|kind| name.ends_with(kind.ending()))))
    }

    /// None if it is gone, or no record of Borg's.
    pub fn read(&self, name: &str) -> io::Result<Option<Vec<u8>>> {
        match store::bytes(&self.file(name)) {
            Err(e) if matches!(e.kind(), ErrorKind::InvalidData | ErrorKind::FileTooLarge) => Ok(None),
            read => read,
        }
    }

    /// One that cannot be read may be about any record here. Then none is written twice.
    pub fn intent(&self, kind: Kind) -> io::Result<Option<Intent>> {
        match store::read::<Intent>(&self.file(kind.intent())) {
            Err(e) if e.kind() == ErrorKind::InvalidData => Ok(Some(Intent { names: self.names(kind)?, after: None })),
            read => read,
        }
    }

    pub fn intend(&self, kind: Kind, intent: &Intent) -> io::Result<()> {
        store::replace_unsynced(&self.file(kind.intent()), &serde_json::to_vec(intent)?)
    }

    /// Records that are where they belong, and then the word that they were on their way there.
    pub fn forget<'n>(&self, kind: Kind, names: impl IntoIterator<Item = &'n String>) -> io::Result<()> {
        names.into_iter().map(String::as_str).chain([kind.intent()]).try_for_each(|name| gone(&self.file(name)))
    }

    /// The names in an intent that was carried out for the replaced file `path`.
    fn written(&self, kind: Kind, path: &Path) -> io::Result<Option<Vec<String>>> {
        let Some(intent) = self.intent(kind)? else { return Ok(None) };
        Ok(protocol::arrived(self.draft(path).try_exists()?)?.then_some(intent.names))
    }

    /// What waits for the replaced file `path`. The order counts: an intent goes only after all that it names.
    fn waiting(&self, kind: Kind, path: &Path) -> io::Result<Vec<Vec<u8>>> {
        let written = self.written(kind, path)?.unwrap_or_default();
        let names = self.names(kind)?;
        names.iter().filter(|name| !written.contains(name)).filter_map(|name| self.read(name).transpose()).collect()
    }

    /// None while a writer has it.
    fn claim(&self) -> io::Result<Option<Flock>> {
        let mut options = File::options();
        options.write(true).create(true).truncate(false).mode(0o600).custom_flags(libc::O_NOFOLLOW);
        let file = options.open(self.file(LOCK))?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Flock(file))),
            Err(fs::TryLockError::WouldBlock) => Ok(None),
            Err(fs::TryLockError::Error(e)) => Err(e),
        }
    }

    fn put(&self, kind: Kind, bytes: &[u8]) -> io::Result<()> {
        /// Tells the records of one process apart.
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!("{:016x}-{:08x}-{:08x}", platform::now_ms()?, std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        let new = self.file(&format!("{name}.{NEW}"));
        store::fresh(&new, bytes).and_then(|_| fs::rename(&new, self.file(&format!("{name}{}", kind.ending())))).inspect_err(|_| {
            let _ = fs::remove_file(&new);
        })
    }
}

fn gone(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Where one ending job puts its records.
#[derive(Debug)]
pub(super) struct Desk {
    shelf: Result<Shelf, LateError>,
    room: Cell<usize>,
}

impl Desk {
    /// Jobs that end at the same moment may each find the last free place: that is one more job each.
    pub fn open(store: &Store) -> Self {
        let shelf = Shelf::make(store).map_err(LateError::from);
        let used = shelf.as_ref().ok().and_then(|shelf| shelf.entries().ok()).map_or(0, |names| names.len());
        Self { shelf, room: Cell::new(MOST.saturating_sub(used)) }
    }

    pub fn put(&self, kind: Kind, record: &impl Serialize) -> Result<(), LateError> {
        let shelf = self.shelf.as_ref().map_err(|e| LateError::Nowhere(e.to_string()))?;
        let bytes = serde_json::to_vec(record).map_err(io::Error::from)?;
        if bytes.len() > BYTES {
            return Err(LateError::Long);
        }
        self.room.set(self.room.get().checked_sub(1).ok_or(LateError::Full)?);
        Ok(shelf.put(kind, &bytes)?)
    }
}

/// A file, if there is one, and the records that belong to it and wait.
type Known = (Option<Vec<u8>>, Vec<Vec<u8>>);

/// The file `path` as it is on the disk, and the records that wait for it and are not in it. Only the rename puts
/// records in, and it changes the file's stamp: with the same one before and after, both belong together.
pub(super) fn known(store: &Store, kind: Kind, path: &Path) -> io::Result<Known> {
    together(path, || Shelf::all(store).iter().filter_map(|shelf| shelf.waiting(kind, path).ok()).flatten().collect())
}

fn together(path: &Path, mut waiting: impl FnMut() -> Vec<Vec<u8>>) -> io::Result<Known> {
    for _ in 0..LOOKS {
        let before = Stamp::of(path);
        let waiting = waiting();
        let (bytes, after) = store::stamped(path)?;
        if before == after {
            return Ok((bytes, waiting));
        }
    }
    Ok((store::bytes(path)?, Vec::new()))
}

/// The lines that wait for `jobs.jsonl`, oldest first. To be read before the file: then each is in one of them, and in
/// both if it was written in between.
pub(super) fn lines(store: &Store) -> Vec<Vec<u8>> {
    let read = |shelf: &Shelf| -> io::Result<Vec<_>> { shelf.names(Kind::Line)?.iter().filter_map(|name| shelf.read(name).transpose()).collect() };
    Shelf::all(store).iter().filter_map(|shelf| read(shelf).ok()).flatten().collect()
}

/// Changes whenever [`lines`] may.
pub(super) fn stamps(store: &Store) -> [Option<Stamp>; 2] {
    let [memory, disk] = store.shelves();
    [memory.and_then(|path| Stamp::of(&path)), disk.and_then(|path| Stamp::of(&path))]
}
