//! Machine-local leases, never collective state. A writer owns exactly one stable sibling lock from
//! before its read through rename. Read-only views see either complete generation and create nothing.
//!
//! **Where.** place.rs: in memory on Linux, else on the disk. The lock file is on the disk either way, and
//! `queue.json` beside it says which. The queue moves to memory under that lock, and only when nobody needs anything
//! in it any more; the pointer to it is the one write of the move that a busy disk can hold up, and no job runs then.
//! If the queue in memory is lost, the owners enter their rows again (seat.rs, claims.rs).
//!
//! **No wait for the disk.** The queue is only worth something until this machine stops: its processes, CPUs and
//! cgroups are of one boot, whose id it holds. So it is replaced as a whole but never synced: a sync took up to
//! 43 s beside heavy writers, under the lock that every other job needs. On the disk a power loss can then leave it, or
//! the pointer, empty, full of zero bytes or cut off. A queue that cannot be decoded and is surely from before this
//! boot counts as empty ([`Store::outlived`]); any other damage is an error. Lost with it are the next ticket number
//! and the turns of the learner (cadence.rs), which goes on from the history. Tickets start at 1 again: they only tell the jobs of
//! one boot apart, and `jobs.jsonl` repeats them. What Borg learned (history.json, usage.json) is synced,
//! under locks of its own, by a process that no job waits for (late.rs).

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt as _, FileExt as _, MetadataExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use super::claims::{Claim, Claims};
use super::place::{Folder, Memory, Place, PlaceError, Pointer, Reach, owned, user};
use super::protocol::{Found, Residence};
use super::seat::Seat;
use super::types::key_ok;
use super::{CpuSet, Demand, LeafId, Lend, Outcome, Phase, Process, Reason, Receipt, Row, Step, Target, leaf, platform, protocol, run};
use crate::evolution::{Flock, Guard};
use crate::live::open_quietly;

#[cfg(test)]
mod tests;

/// Guard: bound admission and diagnostic work in one local user pool.
pub(super) const MAX_JOBS: usize = 256;
/// Guard: bound both caller wait and unread receipt lifetime. A stale request never becomes a retry.
pub(super) const DEADLINE_MS: u64 = 5_000;
/// Guard: do not hang reporting, teardown or an admission change on a stuck local writer.
const ADMIN: Duration = Duration::from_secs(2);
/// Guard: a granted or finished job outwaits any number of busy owners, but not a stopped one.
pub(super) const HELD: Duration = Duration::from_secs(60);
/// Heuristic: the lock is usually held for one small write. Much shorter than the job poll,
/// or an unlucky waiter keeps missing the gaps between other owners.
pub(super) const LOCK_POLL: Duration = Duration::from_millis(5);
/// Protocol: the empty queue can be read by the previous writer without losing the cursor.
const DRAINED: u32 = 1;
/// Protocol: active ownership includes dispatch state and bounded cleanup identities.
const ACTIVE: u32 = 2;
/// Guard: room for the full compact history (256 × 32 observations) and the bounded live queue.
const STATE_BYTES_LIMIT: usize = 16 * 1024 * 1024;
/// Protocol: a longer `queue.json` is no pointer, so nobody has to read it to know.
const POINTER_BYTES: u64 = 1024;
/// Protocol: the queue's name in either folder.
const QUEUE: &str = "queue.json";

#[cfg(test)]
pub(in crate::schedule) const TEST_BOOT: &str = "36f83995-c500-4156-9e2d-849c3ce8dda1";

#[derive(Debug)]
pub(super) struct Store {
    pub queue: PathBuf,
    pub history: PathBuf,
    pub journal: PathBuf,
    pub usage: PathBuf,
    pub turns: PathBuf,
    /// The locks of the living owners (claims.rs).
    pub owners: PathBuf,
    root: PathBuf,
    memory: Option<Memory>,
    policy: PathBuf,
    boot: String,
    /// When this boot began, by the clock that dates files. Only damage asks for it.
    booted: fn() -> io::Result<SystemTime>,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub(super) struct Queue {
    version: u32,
    pub boot: String,
    next: u64,
    pub rows: Vec<Row>,
    pub receipts: Vec<Receipt>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    cleanup: Vec<Cleanup>,
    #[serde(default)]
    pub cadence: super::cadence::Cadence,
    /// A job that was given a share and is not in here, since the queue was lost. Nobody is given another one until it is.
    #[serde(skip)]
    pub absent: Option<u64>,
    /// Some owner could not claim its ticket, so the queue must not leave the disk.
    #[serde(skip)]
    unclaimed: bool,
    /// The queue cannot do without claims: it is in memory.
    #[serde(skip)]
    volatile: bool,
}

/// Where a queue was found.
#[derive(Debug)]
enum Site {
    Disk,
    Memory(Folder, Stamp),
    /// It was in memory, there, and is lost.
    Lost(Place),
    /// In memory, but of another state folder that had this pointer first. Refused while a job or a caller there needs it.
    Another(Folder, PlaceError),
    Hidden(PlaceError),
}

impl Site {
    /// `queue` is what was read there. Only here its cleanup work is done, so that of [`Self::Another`] keeps nobody
    /// waiting: the folder it is of may be gone for ever.
    fn found(&self, queue: &Queue) -> Found {
        match self {
            Self::Disk if queue.drained() => Found::Clear,
            Self::Another(..) if queue.rows.is_empty() && queue.receipts.is_empty() => Found::Clear,
            Self::Disk => Found::Kept,
            Self::Memory(..) => Found::Reached,
            Self::Lost(_) => Found::Lost,
            Self::Another(..) | Self::Hidden(_) => Found::Hidden,
        }
    }

    /// Where the pointer leads that stays as it is. None if there is none, or not for this queue.
    fn pointed(&self) -> Option<&Place> {
        match self {
            Self::Memory(folder, _) => Some(folder.place()),
            Self::Lost(place) => Some(place),
            _ => None,
        }
    }

    /// Writes `queue` where it was found in memory. False if it was not there, or is not any more: then what was read
    /// is whole, so nobody has to come back.
    fn rewritten(&self, queue: &Queue) -> io::Result<bool> {
        let Self::Memory(folder, _) = self else { return Ok(false) };
        let bytes = encode(queue)?;
        match folder.close().and_then(|()| replace_unsynced(&folder.file(QUEUE), &bytes)) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(folder.refused(e).into()),
        }
    }

    fn refusal(self) -> io::Error {
        match self {
            Self::Hidden(why) | Self::Another(_, why) => why.into(),
            _ => invalid("the queue has no place"),
        }
    }
}

/// What `queue.json` in the state folder is.
enum Entry {
    Missing,
    /// To the queue of this boot or of an earlier one.
    Pointer(Pointer, Stamp),
    /// A queue, as far as the length and the first look tell. Read already if it is short.
    Queue(File, fs::Metadata, Option<Vec<u8>>),
}

/// Another one whenever a queue may have been made anew. In memory no change of a row shows here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Spot {
    Disk(Stamp),
    Memory { pointer: Stamp, generation: u64 },
}

#[derive(Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Cleanup {
    ticket: u64,
    owner: Process,
    leaf: LeafId,
}

pub(super) trait Event {
    type Output;
    fn react(self, queue: &mut Queue) -> io::Result<(Self::Output, bool)>;
}

/// Q is consumed by publication. The caller can retain E across exactly one kernel effect.
pub(super) struct Locked<'a> {
    store: &'a Store,
    queue: Flock,
    seat: Option<&'a Seat>,
}

impl Locked<'_> {
    pub fn submit<E: Event>(self, event: E) -> io::Result<E::Output> {
        self.store.publish(&self.queue.0, self.seat, |q| event.react(q)).map(|(out, _)| out)
    }
}

/// An owner looks after its row: entering it again, if it is lost, comes before every event.
struct Stay;

impl Event for Stay {
    type Output = ();

    fn react(self, _: &mut Queue) -> io::Result<((), bool)> {
        Ok(((), false))
    }
}

#[derive(Clone, Copy)]
pub(super) enum Wait {
    /// Zero means one nonblocking attempt.
    Admission(u64),
    Admin,
    /// The job holds its resources and has not started yet. Only a stop signal cuts this short.
    Launch,
    /// The job is over. Giving up early would keep its resources charged until this owner is gone.
    /// After a stop signal nobody waits longer than for a report.
    Release,
}

/// Where this user's scheduler state is, whether or not it exists yet.
pub(super) fn directory() -> io::Result<PathBuf> {
    let home = std::env::var_os("HOME").filter(|h| !h.is_empty()).ok_or_else(|| io::Error::other("HOME is not set"))?;
    Ok(directory_in(Path::new(&home)))
}

/// [`directory`] of the user whose home is `home`.
pub(super) fn directory_in(home: &Path) -> PathBuf {
    home.join(".local/state/borg/schedule")
}

/// The queue in the scheduler state at `root`, or the pointer to it.
fn queue(root: &Path) -> PathBuf {
    root.join(QUEUE)
}

/// The finished jobs (journal.rs) in the scheduler state at `root`.
pub(super) fn journal(root: &Path) -> PathBuf {
    root.join("jobs.jsonl")
}

pub(super) fn invalid(why: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

pub(super) fn label_ok(value: &str) -> bool {
    value.len() <= 48
        && value.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        && value.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

impl Process {
    pub fn current() -> io::Result<Self> {
        let pid = std::process::id();
        let (_, _, birth) = crate::procs::stat(pid).ok_or_else(|| io::Error::other("cannot verify scheduler process identity"))?;
        Ok(Self { pid, birth })
    }

    fn valid(self) -> bool {
        self.pid > 0 && i32::try_from(self.pid).is_ok() && self.birth != 0
    }
}

impl Store {
    pub fn open() -> io::Result<Self> {
        Ok(Self::at(&directory()?, platform::boot_id()?, crate::evolution::path().map_err(io::Error::other)?, Memory::system()))
    }

    /// The scheduler of the user whose home is `home`.
    pub fn of(home: &Path) -> io::Result<Self> {
        Ok(Self::at(&directory_in(home), platform::boot_id()?, crate::evolution::path_in(home), Memory::system()))
    }

    /// Makes `rows` the whole queue, on the disk, for the fixtures of benches and tests.
    pub fn fill(&self, rows: Vec<Row>) -> io::Result<()> {
        let next = rows.last().map_or(1, |row| row.ticket + 1);
        let queue = Queue { rows, next, ..self.empty() };
        queue.validate()?;
        if let Some(parent) = self.queue.parent() {
            prepare(parent)?;
        }
        replace_unsynced(&self.queue, &encode(&queue)?)
    }

    /// Its queue stays on the disk.
    #[cfg(test)]
    pub fn under(root: &Path, boot: String) -> Self {
        Self::at(root, boot, root.join("evolution.json"), None)
    }

    /// Its queue goes to the test's own memory folder.
    #[cfg(all(test, target_os = "linux"))]
    pub fn roomy(room: &super::place::tests::Room) -> Self {
        Self::at(&room.state, TEST_BOOT.into(), room.state.join("evolution.json"), Some(room.memory()))
    }

    fn at(root: &Path, boot: String, policy: PathBuf, memory: Option<Memory>) -> Self {
        Self {
            queue: queue(root),
            history: root.join("history.json"),
            journal: journal(root),
            usage: root.join("usage.json"),
            turns: root.join("turns.json"),
            owners: root.join("owners.lock"),
            root: root.to_owned(),
            memory,
            policy,
            boot,
            booted: platform::booted,
        }
    }

    pub(super) fn empty(&self) -> Queue {
        Queue {
            version: ACTIVE,
            next: 1,
            boot: self.boot.clone(),
            rows: Vec::new(),
            receipts: Vec::new(),
            cleanup: Vec::new(),
            cadence: super::cadence::Cadence::default(),
            absent: None,
            unclaimed: false,
            volatile: false,
        }
    }

    /// Whether the state folder is this user's, or not there yet. See [`owned`].
    pub fn own(&self) -> Result<(), PlaceError> {
        match fs::metadata(&self.root) {
            Ok(meta) => owned(&self.root, &meta, user()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
    }

    fn entry(&self) -> io::Result<Entry> {
        self.own()?;
        let Some((file, meta)) = existing(&self.queue)? else { return Ok(Entry::Missing) };
        if meta.len() > POINTER_BYTES {
            return Ok(Entry::Queue(file, meta, None));
        }
        // What cannot be read whole is no pointer, but may be what a power loss left of one.
        let Ok(bytes) = contents(&file, meta.len()) else { return Ok(Entry::Queue(file, meta, None)) };
        if !serde_json::from_slice::<Kind<'_>>(&bytes).is_ok_and(|kind| kind.memory.is_some()) {
            return Ok(Entry::Queue(file, meta, Some(bytes)));
        }
        let pointer: Pointer = serde_json::from_slice(&bytes).map_err(damaged)?;
        if !platform::canonical_boot_uuid(&pointer.boot) || pointer.next == 0 {
            return Err(invalid("invalid pointer to the queue"));
        }
        Ok(Entry::Pointer(pointer, meta.into()))
    }

    /// Where the queue is that `pointer`, of this boot, names.
    fn follow(&self, pointer: &Pointer, stamp: Stamp) -> io::Result<Site> {
        let Some(memory) = &self.memory else { return Ok(Site::Hidden(pointer.unreachable("this machine has no /dev/shm".to_owned()))) };
        Ok(match memory.reach(pointer, &self.root) {
            Reach::There(folder) if existing(&folder.file(QUEUE))?.is_some() => Site::Memory(folder, stamp),
            Reach::There(_) | Reach::Gone => Site::Lost(pointer.place().clone()),
            Reach::Another(Some(folder)) => {
                Site::Another(folder, pointer.unreachable("its jobs are of another state folder, of which this one is a copy".to_owned()))
            }
            Reach::Another(None) => Site::Disk,
            Reach::Hidden(why) => Site::Hidden(why),
        })
    }

    /// The queue and where it is. What was lost or cannot be reached is empty here: only [`protocol::residence`] says
    /// whether that may be used.
    fn look(&self) -> io::Result<(Queue, Site)> {
        let (pointer, stamp) = match self.entry()? {
            Entry::Missing => return Ok((self.empty(), Site::Disk)),
            Entry::Queue(file, meta, bytes) => return self.on_disk(&file, &meta, bytes).map(|queue| (queue, Site::Disk)),
            Entry::Pointer(pointer, stamp) => (pointer, stamp),
        };
        let fresh = || Queue { next: pointer.next, volatile: pointer.boot == self.boot, ..self.empty() };
        if pointer.boot != self.boot {
            return Ok((fresh(), Site::Disk));
        }
        let site = self.follow(&pointer, stamp)?;
        let (folder, lost) = match &site {
            Site::Memory(folder, _) => (folder, Site::Lost(pointer.place().clone())),
            Site::Another(folder, _) => (folder, Site::Disk),
            _ => return Ok((fresh(), site)),
        };
        let Some((file, meta)) = existing(&folder.file(QUEUE))? else { return Ok((fresh(), lost)) };
        self.in_memory(&file, &meta).map(|queue| (queue, site))
    }

    fn in_memory(&self, file: &File, meta: &fs::Metadata) -> io::Result<Queue> {
        let queue = decode::<Queue>(file, meta.len())?;
        queue.validate()?;
        if queue.boot != self.boot {
            return Err(invalid("the queue in memory is of another boot"));
        }
        Ok(Queue { volatile: true, ..queue })
    }

    fn on_disk(&self, file: &File, meta: &fs::Metadata, bytes: Option<Vec<u8>>) -> io::Result<Queue> {
        match bytes.map_or_else(|| decode(file, meta.len()), |bytes| parse(&bytes)) {
            Err(e) if e.kind() == io::ErrorKind::InvalidData && self.outlived(meta) => Ok(self.empty()),
            queue => self.validated(queue?),
        }
    }

    /// For a view: the queue as it is, by the same decision that writers go by. Changes nothing.
    fn load(&self) -> io::Result<Queue> {
        let (mut queue, site) = self.look()?;
        if matches!(site, Site::Another(..)) {
            // As for a writer: nobody in the folder it is of may ever do this for its dead owners.
            queue.recover(platform::now_ms()?)?;
        }
        if protocol::residence(site.found(&queue))? == Residence::Refused { Err(site.refusal()) } else { Ok(queue) }
    }

    /// Whether a damaged queue is surely from before this boot, so that nothing in it can still run. Two things
    /// have to say so, since the clock that dates files may be wrong: the file is older than this boot, and no Borg
    /// has written a queue in it, which the lock file would name ([`mark`]). In doubt it is from this boot, and an
    /// error: jobs may be running that nobody would count.
    fn outlived(&self, meta: &fs::Metadata) -> bool {
        let written = u64::try_from(meta.ctime()).ok().and_then(|s| UNIX_EPOCH.checked_add(Duration::from_secs(s)));
        let before = written.zip((self.booted)().ok()).is_some_and(|(written, booted)| written + Duration::from_secs(1) < booted);
        before && !marked(&crate::live::lock_path(&self.queue), &self.boot)
    }

    fn validated(&self, queue: Queue) -> io::Result<Queue> {
        queue.validate()?;
        if queue.boot == self.boot { Ok(queue) } else { Ok(Queue { next: queue.next, cadence: queue.cadence, ..self.empty() }) }
    }

    pub fn visible_queue(&self) -> io::Result<Queue> {
        let mut queue = self.load()?;
        if let Some(ticket) = self.missing(&queue) {
            // Without the lock a new grant shows its claim before its row. That is over at the next look.
            std::thread::sleep(run::POLL);
            queue = self.load()?;
            queue.absent = self.missing(&queue).filter(|&still| still == ticket);
        }
        let now = platform::now_ms()?;
        queue.rows.retain(|row| row.visible(now));
        queue.receipts.retain(|reply| reply.expires > now);
        Ok(queue)
    }

    /// Only a queue in memory can lose a row.
    fn missing(&self, queue: &Queue) -> Option<u64> {
        if !queue.volatile {
            return None;
        }
        Claims::open(&self.owners).and_then(|claims| claims.absent(&queue.rows)).unwrap_or_default()
    }

    pub fn visible(&self) -> io::Result<Vec<Row>> {
        self.visible_queue().map(|queue| queue.rows)
    }

    pub fn stamp(&self) -> io::Result<Stamp> {
        self.current().and_then(|here| here.stamp())
    }

    /// The file that holds the queue now.
    fn current(&self) -> io::Result<Here> {
        let Entry::Pointer(pointer, stamp) = self.entry()? else { return Ok(Here { path: self.queue.clone(), _folder: None }) };
        if pointer.boot != self.boot {
            return Err(io::ErrorKind::NotFound.into());
        }
        match self.follow(&pointer, stamp)? {
            Site::Memory(folder, _) => Ok(Here { path: folder.file(QUEUE), _folder: Some(folder) }),
            Site::Hidden(why) => Err(why.into()),
            Site::Disk | Site::Lost(_) | Site::Another(..) => Err(io::ErrorKind::NotFound.into()),
        }
    }

    /// The folder of the queue in memory, if it is there. For what may be lost with it.
    pub fn memory_folder(&self) -> Option<Folder> {
        match self.entry().ok()? {
            Entry::Pointer(pointer, stamp) if pointer.boot == self.boot => match self.follow(&pointer, stamp).ok()? {
                Site::Memory(folder, _) => Some(folder),
                _ => None,
            },
            _ => None,
        }
    }

    /// The folder in memory for what ended jobs leave (late.rs).
    pub fn beside(&self, make: bool) -> Result<Folder, PlaceError> {
        self.memory.as_ref().ok_or(PlaceError::Unsafe)?.beside(&self.root, make)
    }

    /// The one in the state folder, for this boot only.
    pub fn shelf(&self) -> PathBuf {
        self.root.join(format!("{}{}", super::late::DISK, self.boot))
    }

    /// Both by name, for a view that watches them.
    pub fn shelves(&self) -> [Option<PathBuf>; 2] {
        [self.memory.as_ref().and_then(|memory| memory.beside_path(&self.root).ok()), Some(self.shelf())]
    }

    /// The files that change with the queue, for a view that watches them by name: the one in the state folder, and
    /// the one it points to.
    pub fn watched(&self) -> Vec<PathBuf> {
        let mut files = vec![self.queue.clone()];
        if let (Ok(Entry::Pointer(pointer, _)), Some(memory)) = (self.entry(), &self.memory)
            && pointer.boot == self.boot
        {
            files.push(memory.path(&pointer, QUEUE));
        }
        files
    }

    fn spot(&self) -> io::Result<Option<Spot>> {
        Ok(match self.entry()? {
            Entry::Missing => None,
            Entry::Queue(_, meta, _) => Some(Spot::Disk(meta.into())),
            Entry::Pointer(pointer, stamp) if pointer.boot == self.boot => match self.follow(&pointer, stamp)? {
                Site::Memory(folder, pointer) => Some(Spot::Memory { pointer, generation: folder.generation }),
                _ => None,
            },
            Entry::Pointer(..) => None,
        })
    }

    /// Once per tick of a running owner: its row is still in the queue, or it enters it again. In memory this reads
    /// the queue only after it was made anew. Never waits longer than one pass of the supervisor.
    pub fn keep(&self, seat: &Seat) -> io::Result<()> {
        if !seat.claimed() {
            return Ok(());
        }
        let spot = self.spot()?;
        if spot.is_some_and(|spot| seat.seen(&spot)) {
            return Ok(());
        }
        let queue = self.load()?;
        if queue.rows.iter().any(|row| seat.mine(row)) {
            seat.note(&queue, spot);
            return Ok(());
        }
        let until = platform::now_ms()?.saturating_add(u64::try_from(run::POLL.as_millis()).unwrap_or(u64::MAX));
        self.submit_as(Some(seat), Wait::Admission(until), Stay)
    }

    pub fn fenced<'a>(&'a self, seat: Option<&'a Seat>, wait: Wait) -> io::Result<(Guard, Locked<'a>)> {
        protocol::prepare();
        let mut patience = Patience::new(wait);
        let file = lock_file(&self.queue)?;
        loop {
            if let Some(policy) = Guard::try_acquire(&self.policy)? {
                match file.try_lock() {
                    Ok(()) => return Ok((policy, Locked { store: self, queue: Flock(file), seat })),
                    Err(TryLockError::Error(err)) => return Err(err),
                    Err(TryLockError::WouldBlock) => {}
                }
            }
            patience.pause()?;
        }
    }

    /// Release E and Q before removing retired identities. A crash here only leaves work to retry.
    pub fn admission<E: Event>(&self, seat: Option<&Seat>, wait: Wait, event: E) -> io::Result<E::Output> {
        let (result, cleanup) = {
            let (_fence, locked) = self.fenced(seat, wait)?;
            self.publish(&locked.queue.0, seat, |q| event.react(q))?
        };
        self.cleanup(cleanup);
        Ok(result)
    }

    fn cleanup(&self, mut retired: Vec<Cleanup>) {
        /// A waiter comes here with every decision. Once per process is enough to say it.
        static REPORTED: AtomicBool = AtomicBool::new(false);
        let mut failed = false;
        let quiet = REPORTED.load(Ordering::Relaxed);
        retired.retain(|item| match leaf::remove_retired(item.owner, item.ticket, &item.leaf) {
            Ok(()) => true,
            Err(error) => {
                if !quiet {
                    super::report(format_args!("J{} cleanup deferred: {error}", item.ticket));
                }
                failed = true;
                false
            }
        });
        REPORTED.fetch_or(failed, Ordering::Relaxed);
        if !retired.is_empty()
            && let Err(error) = self.submit(Wait::Admission(0), Cleared(retired))
        {
            super::report(format_args!("cleanup acknowledgment deferred: {error}"));
        }
    }

    pub fn submit<E: Event>(&self, wait: Wait, event: E) -> io::Result<E::Output> {
        self.submit_as(None, wait, event)
    }

    pub fn submit_as<E: Event>(&self, seat: Option<&Seat>, wait: Wait, event: E) -> io::Result<E::Output> {
        protocol::prepare();
        Locked { store: self, queue: lock(&self.queue, wait)?, seat }.submit(event)
    }

    /// Fixture setup and injected commit failures use the production codec and publication path.
    #[cfg(test)]
    pub fn change<T>(&self, wait: Wait, edit: impl FnOnce(&mut Queue) -> io::Result<(T, bool)>) -> io::Result<T> {
        protocol::prepare();
        let lock = lock(&self.queue, wait)?;
        self.publish(&lock.0, None, edit).map(|(out, _)| out)
    }

    #[cfg(test)]
    fn write(&self, queue: &Queue) -> io::Result<()> {
        replace_unsynced(&self.queue, &encode(queue)?)
    }

    /// `lock` is the queue's lock file, held. `seat` is the owner's whose event this is.
    fn publish<T>(&self, lock: &File, seat: Option<&Seat>, edit: impl FnOnce(&mut Queue) -> io::Result<(T, bool)>) -> io::Result<(T, Vec<Cleanup>)> {
        let Opened { mut queue, site, place, dirty } = self.opened(seat)?;
        let (out, edited) = edit(&mut queue)?;
        if dirty || edited {
            queue.version = if queue.drained() { DRAINED } else { ACTIVE };
            queue.validate()?;
            self.settle(lock, place, &site, &mut queue)?;
        }
        if let Some(seat) = seat {
            // Without a spot the next look reads the queue.
            seat.note(&queue, self.spot().unwrap_or_default());
        }
        Ok((out, queue.cleanup))
    }

    /// The queue as an event finds it: the dead are gone, the owner of the event is in it, and it says who is missing.
    fn opened(&self, seat: Option<&Seat>) -> io::Result<Opened> {
        let now = platform::now_ms()?;
        let (mut queue, site) = self.look()?;
        let mut dirty = queue.recover(now)?;
        let place = protocol::residence(site.found(&queue))?;
        if place == Residence::Refused {
            return Err(site.refusal());
        }
        self.census(&mut queue, place)?;
        if let Some(seat) = seat {
            dirty |= seat.enter(&mut queue, now)?;
        }
        queue.absent = Claims::open(&self.owners).and_then(|claims| claims.absent(&queue.rows)).or_else(|e| queue.excuse(e))?;
        Ok(Opened { queue, site, place, dirty })
    }

    /// A queue that begins anew goes on after the tickets of all living owners.
    fn census(&self, queue: &mut Queue, place: Residence) -> io::Result<()> {
        if matches!(place, Residence::New | Residence::Restored) {
            let highest = Claims::open(&self.owners).and_then(|claims| claims.highest()).map(Some).or_else(|e| queue.excuse(e))?;
            queue.follow(highest.unwrap_or_default());
        }
        Ok(())
    }

    fn settle(&self, lock: &File, place: Residence, site: &Site, queue: &mut Queue) -> io::Result<()> {
        if site.rewritten(queue)? {
            return Ok(());
        }
        let made = if place == Residence::OnDisk || queue.unclaimed { None } else { self.made(queue, site)? };
        match made {
            Some(folder) if place == Residence::New => self.replace_queue(lock, &encode(&Pointer::new(&self.boot, queue.next, &folder))?),
            // The pointer is there already.
            Some(_) => Ok(()),
            None => {
                queue.settled();
                self.replace_queue(lock, &encode(queue)?)
            }
        }
    }

    fn replace_queue(&self, lock: &File, bytes: &[u8]) -> io::Result<()> {
        replace_unsynced(&self.queue, bytes)?;
        // Only now, or a failed write would leave an old damaged queue that looks like one of this boot. A
        // failed mark leaves the decision about later damage to the clock alone.
        let _ = mark(lock, &self.boot);
        Ok(())
    }

    /// The queue written to a folder in memory. None if it has to be on the disk.
    fn made(&self, queue: &Queue, site: &Site) -> io::Result<Option<Folder>> {
        let made = self.memory.as_ref().ok_or(PlaceError::Unsafe).and_then(|memory| {
            let folder = site.pointed().map_or_else(|| memory.make(&self.root), |place| memory.remake(place))?;
            replace_unsynced(&folder.file(QUEUE), &encode(queue)?).map_err(|e| folder.refused(e))?;
            Ok(folder)
        });
        match made {
            Ok(folder) => Ok(Some(folder)),
            // An older Borg would take a queue on the disk for a whole one.
            Err(e) if queue.volatile && queue.absent.is_some() => Err(e.into()),
            Err(e) => {
                say_disk(&e);
                Ok(None)
            }
        }
    }
}

/// Once per process is enough.
fn say_disk(why: &PlaceError) {
    static REPORTED: AtomicBool = AtomicBool::new(false);
    if why.matters() && !REPORTED.swap(true, Ordering::Relaxed) {
        super::report(format_args!("the queue stays on the disk: {why}"));
    }
}

/// A queue with the lock held, before an event.
struct Opened {
    queue: Queue,
    site: Site,
    place: Residence,
    dirty: bool,
}

/// What tells a pointer from a queue.
#[derive(Deserialize)]
struct Kind<'a> {
    #[serde(borrow)]
    memory: Option<&'a serde_json::value::RawValue>,
}

struct Cleared(Vec<Cleanup>);

impl Event for Cleared {
    type Output = ();

    fn react(self, q: &mut Queue) -> io::Result<((), bool)> {
        let total = q.cleanup.len();
        q.cleanup.retain(|item| !self.0.contains(item));
        Ok(((), total != q.cleanup.len()))
    }
}

/// Only a hint to the supervisor to attempt a decision. Keeping the descriptor alive prevents
/// inode reuse. Every decision that changes anything starts over under the writer lock.
#[derive(Default)]
pub(super) struct Snapshot(Option<Generation>);

/// Every publication replaces the file, so any change shows here without a lock or a read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Stamp(u64, u64, u64, i64, i64);

impl Stamp {
    /// Of the file or folder that has the name now.
    pub fn of(path: &Path) -> Option<Self> {
        path.symlink_metadata().ok().map(Self::from)
    }
}

impl From<fs::Metadata> for Stamp {
    fn from(m: fs::Metadata) -> Self {
        Self(m.dev(), m.ino(), m.len(), m.ctime(), m.ctime_nsec())
    }
}

/// An open folder keeps its path good.
struct Here {
    path: PathBuf,
    _folder: Option<Folder>,
}

impl Here {
    fn stamp(&self) -> io::Result<Stamp> {
        Ok(self.path.symlink_metadata()?.into())
    }
}

struct Generation {
    _pinned: File,
    stamp: Stamp,
    queue: Queue,
}

impl Snapshot {
    pub fn poll(&mut self, store: &Store) -> io::Result<&Queue> {
        let here = store.current()?;
        let current = here.stamp()?;
        if self.0.as_ref().is_none_or(|old| old.stamp != current) {
            let (file, meta) = reader(&here.path)?;
            let queue = store.validated(decode(&file, meta.len())?)?;
            self.0 = Some(Generation { _pinned: file, stamp: meta.into(), queue });
        }
        self.0.as_ref().map(|g| &g.queue).ok_or_else(|| invalid("missing queue snapshot"))
    }
}

impl Queue {
    /// Later tickets are higher than `ticket`.
    pub fn follow(&mut self, ticket: u64) {
        self.next = self.next.max(ticket.saturating_add(1));
    }

    /// Claims `ticket` for its owner, before anybody can read of it. None where that is impossible and the queue can
    /// do without.
    pub fn claim(&mut self, store: &Store, ticket: u64) -> io::Result<Option<Claim>> {
        Claim::new(&store.owners, ticket).map(Some).or_else(|e| self.excuse(e))
    }

    /// On the disk a queue is not lost in a boot, so it needs no claims. Then it has to stay there.
    fn excuse<T>(&mut self, why: io::Error) -> io::Result<Option<T>> {
        if self.volatile {
            return Err(why);
        }
        self.unclaimed = true;
        Ok(None)
    }

    pub fn issue(&mut self) -> io::Result<u64> {
        if self.rows.len() >= MAX_JOBS {
            return Err(io::Error::other("queue full"));
        }
        let id = self.next;
        self.next = id.checked_add(1).ok_or_else(|| invalid("ticket space exhausted"))?;
        Ok(id)
    }

    /// Undo only the last, still uncommitted submission. Observations about other jobs survive.
    pub fn withdraw(&mut self, ticket: u64) -> io::Result<()> {
        if self.rows.last().is_none_or(|row| row.ticket != ticket || row.phase != Phase::Waiting) {
            return Err(invalid("lost provisional ticket"));
        }
        self.rows.pop();
        self.next = ticket;
        Ok(())
    }

    pub fn owned(&mut self, ticket: u64, owner: Process) -> io::Result<&mut Row> {
        self.rows.iter_mut().find(|r| r.ticket == ticket && r.owner == owner).ok_or_else(|| invalid("ticket expired or lost"))
    }

    pub fn stop(&mut self, ticket: u64, owner: Process, escaped: bool) -> io::Result<bool> {
        let row = self.rows.iter_mut().find(|r| r.ticket == ticket && r.owner == owner).ok_or_else(|| invalid("ticket expired or lost"))?;
        let dirty = escaped && row.record_coverage(leaf::Coverage::Escaped);
        Ok(row.stop(platform::now_ms()?, &mut self.receipts) || dirty)
    }

    fn validate(&self) -> io::Result<()> {
        if !matches!(self.version, DRAINED | ACTIVE) || !platform::canonical_boot_uuid(&self.boot) || self.next == 0 || self.rows.len() > MAX_JOBS {
            return Err(invalid("invalid queue header"));
        }
        self.validate_mail()?;
        self.validate_cleanup()?;
        if !self.cadence.valid(self.next) {
            return Err(invalid("invalid schedule cadence"));
        }
        self.validate_rows()
    }

    fn validate_mail(&self) -> io::Result<()> {
        let outstanding = self.rows.iter().filter(|r| r.owes_receipt()).count();
        if outstanding + self.receipts.len() > MAX_JOBS {
            return Err(invalid("too many outstanding receipts"));
        }
        for (i, reply) in self.receipts.iter().enumerate() {
            if !reply.valid(self.next) || self.receipts[..i].iter().any(|r| r.ticket == reply.ticket) {
                return Err(invalid("invalid or duplicate receipt"));
            }
            if self.rows.iter().any(|row| row.ticket == reply.ticket && (row.owes_receipt() || row.revision < reply.revision)) {
                return Err(invalid("receipt conflicts with active request"));
            }
        }
        Ok(())
    }

    fn validate_cleanup(&self) -> io::Result<()> {
        if self.cleanup.len() > MAX_JOBS || (self.version == DRAINED && !self.cleanup.is_empty()) {
            return Err(invalid("invalid cleanup backlog"));
        }
        for (i, item) in self.cleanup.iter().enumerate() {
            if !item.owner.valid() || item.ticket == 0 || item.ticket >= self.next || !item.leaf.valid() {
                return Err(invalid("invalid cleanup identity"));
            }
            if self.rows.iter().any(|row| row.ticket == item.ticket) || self.cleanup[..i].iter().any(|prior| prior.ticket == item.ticket) {
                return Err(invalid("duplicate cleanup ticket"));
            }
        }
        Ok(())
    }

    fn validate_rows(&self) -> io::Result<()> {
        let mut last = 0;
        let mut occupied = CpuSet::default();
        for row in &self.rows {
            if row.ticket <= last || row.ticket >= self.next || !row.valid() || !row.stage_valid(self.version) {
                return Err(invalid("invalid queue row"));
            }
            let ids = row.charged_ids();
            if !occupied.intersection(&ids).is_empty() {
                return Err(invalid("overlapping queue grants"));
            }
            last = row.ticket;
            occupied = occupied.union(&ids);
        }
        Ok(())
    }

    /// Whether this queue is in memory, where no older Borg reads it.
    pub fn private(&self) -> bool {
        self.volatile
    }

    /// For the disk, where Borg 0.17.1 may read it. A job that borrows already is not hidden: that one then refuses
    /// the queue until it ends, as it refuses one in memory.
    fn settled(&mut self) {
        for row in &mut self.rows {
            (row.asked, row.borrowed_ms) = (None, None);
            if row.lend == Lend::May {
                row.lend = Lend::No;
            }
        }
    }

    fn drained(&self) -> bool {
        self.rows.is_empty() && self.receipts.is_empty() && self.cleanup.is_empty()
    }

    fn recover(&mut self, now: u64) -> io::Result<bool> {
        let n = self.receipts.len();
        self.receipts.retain(|r| r.expires > now);
        if self.version == DRAINED {
            if !self.receipts.is_empty() || self.rows.iter().any(|r| r.legacy_busy(now)) {
                return Err(invalid("an older borg still has jobs in the queue; wait until they end, or stop them, before you use this one"));
            }
            let stale = !self.rows.is_empty();
            // Their owners are gone, but not necessarily the groups they made.
            for row in std::mem::take(&mut self.rows) {
                self.cleanup.extend(row.leaf.map(|leaf| Cleanup { ticket: row.ticket, owner: row.owner, leaf }));
            }
            return Ok(stale || n != 0);
        }
        let mut dirty = n != self.receipts.len();
        let mut index = 0;
        while index < self.rows.len() {
            let row = &mut self.rows[index];
            let expired = row.phase == Phase::Waiting && row.deadline <= now;
            if !expired && row.owner.alive() {
                dirty |= row.expire_mail(now, &mut self.receipts);
                index += 1;
                continue;
            }
            let release = row.drained()?;
            dirty |= row.stop(now, &mut self.receipts);
            if release && self.retire(index) {
                dirty = true;
            } else {
                index += 1;
            }
        }
        Ok(dirty)
    }

    /// A full backlog keeps the row, and its charge, until a cleanup succeeds. Failing instead would
    /// also stop the only transaction that shortens the backlog.
    fn retire(&mut self, index: usize) -> bool {
        if self.rows[index].leaf.is_some() && self.cleanup.len() >= MAX_JOBS {
            return false;
        }
        let row = self.rows.remove(index);
        if let Some(leaf) = row.leaf {
            self.cleanup.push(Cleanup { ticket: row.ticket, owner: row.owner, leaf });
        }
        true
    }
}

impl Receipt {
    pub fn new(ticket: u64, revision: u64, result: Outcome, reason: &str, grant: Demand) -> Self {
        Self { ticket, revision, result, reason: reason.to_owned(), grant, expires: 0 }
    }

    pub fn deliver(mut self, replies: &mut Vec<Self>, now: u64) {
        self.expires = now.saturating_add(DEADLINE_MS);
        replies.push(self);
    }

    fn valid(&self, next: u64) -> bool {
        self.ticket > 0
            && self.ticket < next
            && self.revision > 0
            && self.grant.valid()
            && !self.reason.is_empty()
            && self.reason.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
    }
}

impl LeafId {
    fn valid(&self) -> bool {
        self.device != 0 && self.root != 0 && self.inode != 0 && !self.parents.contains(&0)
    }
}

impl Row {
    /// Both the process group and the job's own cgroup tree, read now. Unknown counts as populated.
    pub fn drained(&self) -> io::Result<bool> {
        let group = self.child.is_some_and(Process::group_alive);
        let tree = self.leaf.is_some() && leaf::retains(self);
        protocol::recover(self, group, tree)
    }

    pub fn owes_receipt(&self) -> bool {
        let operator = self.pending.is_some_and(|p| p.reason == Reason::Operator) && self.step != Some(Step::Fenced);
        self.phase == Phase::Running && (self.mailbox.is_some() || operator)
    }

    /// A claimed request may outlive its caller. Close it once on entry into drain or on exit.
    pub fn stop(&mut self, now: u64, replies: &mut Vec<Receipt>) -> bool {
        if self.phase != Phase::Running {
            return false;
        }
        self.expire_mail(now, replies);
        if self.owes_receipt() {
            let outcome = if self.mailbox.take().is_some() { Outcome::Refused } else { Outcome::Unconfirmed };
            Receipt::new(self.ticket, self.revision, outcome, "exited", self.grant.current).deliver(replies, now);
        }
        self.phase = Phase::Draining;
        true
    }

    fn expire_mail(&mut self, now: u64, replies: &mut Vec<Receipt>) -> bool {
        let Some(mail) = self.mailbox.take_if(|m| m.expires <= now) else { return false };
        if mail.expires.saturating_add(DEADLINE_MS) > now {
            Receipt::new(self.ticket, mail.revision, Outcome::Refused, "expired", self.grant.current).deliver(replies, mail.expires);
        }
        true
    }

    fn stage_valid(&self, version: u32) -> bool {
        if self.leaf.as_ref().is_some_and(|leaf| !leaf.valid()) {
            return false;
        }
        if version == DRAINED {
            return self.step.is_none();
        }
        self.step.is_some() == self.pending.is_some()
            && (self.step != Some(Step::Fenced) || self.escaped)
            && (self.pending.is_none() || matches!(self.phase, Phase::Running | Phase::Draining))
    }

    fn valid(&self) -> bool {
        self.owner.valid()
            && key_ok(&self.profile)
            && self.label.as_deref().is_none_or(label_ok)
            && self.bypasses <= super::queue::MAX_BYPASSES
            && self.request.valid()
            && self.allowed.len() >= self.request.cpu
            && self.phase_valid()
            && self.control_valid()
    }

    fn control_valid(&self) -> bool {
        let placed = match &self.leaf {
            Some(_) => self.phase != Phase::Waiting,
            None => !self.grant.backend.live_cpu() && !self.grant.backend.live_memory(),
        };
        placed
            && (!self.escaped || self.control_drift)
            && self.mailbox.is_none_or(|mail| {
                self.phase == Phase::Running
                    && self.pending.is_none()
                    && mail.revision != 0
                    && mail.revision == self.revision
                    && !matches!(mail.target, Target::Cpu(0) | Target::MemoryMib(0))
            })
    }

    fn phase_valid(&self) -> bool {
        if self.phase == Phase::Waiting {
            return !self.lend.borrows() && self.waiting_valid();
        }
        let child_ok = match self.phase {
            Phase::Starting => self.child.is_none(),
            _ => self.child.is_some_and(Process::valid),
        };
        child_ok && self.grant_valid()
    }

    fn waiting_valid(&self) -> bool {
        let g = &self.grant;
        self.deadline > 0
            && self.child.is_none()
            && g.base == Demand::default()
            && g.current == Demand::default()
            && g.base_ids.is_empty()
            && g.cpu_ids.is_empty()
            && self.pending.is_none()
    }

    /// A borrower has no CPU, and nothing about that can be pending.
    fn ids_valid(&self) -> bool {
        let g = &self.grant;
        if self.lend.borrows() {
            return g.cpu_ids.is_empty() && g.base_ids.is_empty() && self.pending.is_none();
        }
        g.cpu_ids.len() == g.current.cpu && g.base_ids.len() == g.base.cpu
    }

    fn grant_valid(&self) -> bool {
        let g = &self.grant;
        g.current.valid()
            && g.base == self.request
            && g.base.fits(g.current)
            && self.ids_valid()
            && g.base_ids.difference(&g.cpu_ids).is_empty()
            && self.charged_ids().difference(&self.allowed).is_empty()
            && self.pending_valid()
    }

    fn pending_valid(&self) -> bool {
        self.pending.as_ref().is_none_or(|p| p.revision != 0 && p.revision == self.revision && self.grant.permits(p))
    }

    fn visible(&self, now: u64) -> bool {
        if self.phase == Phase::Waiting && self.deadline <= now {
            return false;
        }
        self.owner.alive() || self.child.is_some_and(Process::group_alive) || (self.leaf.is_some() && leaf::retains(self))
    }

    fn legacy_busy(&self, now: u64) -> bool {
        self.visible(now) || self.pending.is_some() || self.mailbox.is_some_and(|mail| mail.expires > now)
    }
}

pub(super) fn read<T: DeserializeOwned>(path: &Path) -> io::Result<Option<T>> {
    existing(path)?.map(|(file, meta)| decode(&file, meta.len())).transpose()
}

/// A whole state file for a caller that borrows from it. None without one.
pub(super) fn bytes(path: &Path) -> io::Result<Option<Vec<u8>>> {
    existing(path)?.map(|(file, meta)| contents(&file, meta.len())).transpose()
}

/// The same, and which file that was.
pub(super) fn stamped(path: &Path) -> io::Result<(Option<Vec<u8>>, Option<Stamp>)> {
    let Some((file, meta)) = existing(path)? else { return Ok((None, None)) };
    Ok((Some(contents(&file, meta.len())?), Some(meta.into())))
}

fn existing(path: &Path) -> io::Result<Option<(File, fs::Metadata)>> {
    match reader(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound && !path.is_symlink() => Ok(None),
        opened => opened.map(Some),
    }
}

pub(super) fn reader(path: &Path) -> io::Result<(File, fs::Metadata)> {
    let f = open_quietly(File::options().read(true), libc::O_NOFOLLOW | libc::O_NONBLOCK, path)?;
    let meta = f.metadata()?;
    if !meta.is_file() {
        return Err(invalid("not a regular state file"));
    }
    Ok((f, meta))
}

fn check_size(size: usize) -> io::Result<usize> {
    if size > STATE_BYTES_LIMIT {
        return Err(io::Error::new(io::ErrorKind::FileTooLarge, "scheduler state exceeds byte limit"));
    }
    Ok(size)
}

fn decode<T: DeserializeOwned>(file: &File, size: u64) -> io::Result<T> {
    parse(&contents(file, size)?)
}

pub(super) fn parse<T: DeserializeOwned>(bytes: &[u8]) -> io::Result<T> {
    #[cfg(test)]
    tests::count_read();
    serde_json::from_slice(bytes).map_err(damaged)
}

fn damaged(error: serde_json::Error) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}

fn contents(mut file: &File, size: u64) -> io::Result<Vec<u8>> {
    let size = check_size(usize::try_from(size).unwrap_or(usize::MAX))?;
    // Borg publishes immutable generations by rename. Reject in-place growth, even if the
    // original bytes parse, without letting it grow the allocation beyond the checked size.
    let mut bytes = Vec::with_capacity(size);
    file.take(size as u64).read_to_end(&mut bytes)?;
    if bytes.len() != size || file.read(&mut [0])? != 0 {
        return Err(invalid("scheduler state changed size during read"));
    }
    if bytes.iter().find(|b| !b.is_ascii_whitespace()) != Some(&b'{') {
        return Err(invalid("invalid state document"));
    }
    Ok(bytes)
}

fn prepare(parent: &Path) -> io::Result<()> {
    fs::DirBuilder::new().recursive(true).mode(0o700).create(parent).map_err(|e| refused(e, parent))?;
    let meta = parent.symlink_metadata()?;
    if !meta.is_dir() {
        return Err(invalid("not a private scheduler directory"));
    }
    owned(parent, &meta, user())?;
    if meta.mode() & 0o077 != 0 {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(parent, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

fn lock_file(path: &Path) -> io::Result<File> {
    let folder = path.parent().ok_or_else(|| invalid("state file has no directory"))?;
    prepare(folder)?;
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false).mode(0o600);
    let file = open_quietly(&mut options, libc::O_NOFOLLOW | libc::O_NONBLOCK, &crate::live::lock_path(path)).map_err(|e| refused(e, folder))?;
    if !file.metadata()?.is_file() {
        return Err(invalid("invalid lock file"));
    }
    Ok(file)
}

fn refused(error: io::Error, folder: &Path) -> io::Error {
    if !matches!(error.kind(), io::ErrorKind::ReadOnlyFilesystem | io::ErrorKind::PermissionDenied) {
        return error;
    }
    io::Error::new(error.kind(), format!("{} is not writable here ({error}): run it outside the sandbox", folder.display()))
}

pub(super) fn lock(path: &Path, wait: Wait) -> io::Result<Flock> {
    let mut patience = Patience::new(wait);
    let file = lock_file(path)?;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(Flock(file)),
            Err(TryLockError::Error(e)) => return Err(e),
            Err(TryLockError::WouldBlock) => {}
        }
        patience.pause()?;
    }
}

/// One wait for a busy lock. The caller holds no lock while it pauses.
pub(super) struct Patience {
    wait: Wait,
    began: Instant,
    told: bool,
}

impl Patience {
    pub fn new(wait: Wait) -> Self {
        Self { wait, began: Instant::now(), told: false }
    }

    fn pause(&mut self) -> io::Result<()> {
        let left = self.left()?;
        if left.is_zero() {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "scheduler queue is busy"));
        }
        if !self.told && self.began.elapsed() >= ADMIN {
            self.told = true;
            super::report(format_args!("waiting for the scheduler queue"));
        }
        std::thread::sleep(left.min(LOCK_POLL));
        Ok(())
    }

    pub fn left(&self) -> io::Result<Duration> {
        let waited = self.began.elapsed();
        let stopped = run::cancelled().is_some();
        Ok(match self.wait {
            Wait::Admission(0) => Duration::ZERO,
            Wait::Admission(_) if stopped => return Err(super::admit::cancelled()),
            Wait::Admission(until) => Duration::from_millis(until.saturating_sub(platform::now_ms()?)),
            Wait::Launch | Wait::Release if !stopped => HELD.saturating_sub(waited),
            Wait::Launch => return Err(super::admit::cancelled()),
            Wait::Admin | Wait::Release => ADMIN.saturating_sub(waited),
        })
    }
}

/// Names this boot in the queue's lock file, once per boot. An older Borg leaves the text alone.
fn mark(lock: &File, boot: &str) -> io::Result<()> {
    if names(lock, boot) {
        return Ok(());
    }
    lock.set_len(0)?;
    lock.write_all_at(boot.as_bytes(), 0)
}

fn marked(lock: &Path, boot: &str) -> bool {
    reader(lock).is_ok_and(|(file, _)| names(&file, boot))
}

fn names(lock: &File, boot: &str) -> bool {
    let mut text = [0; platform::UUID_LEN];
    lock.read_exact_at(&mut text, 0).is_ok() && text == *boot.as_bytes()
}

pub(super) fn encode(data: &impl Serialize) -> io::Result<Vec<u8>> {
    let bytes = serde_json::to_vec(data)?;
    check_size(bytes.len())?;
    Ok(bytes)
}

/// Makes the next generation of a file ready beside it and waits until the disk has it, for [`publish`]. Unlike a
/// temporary one an earlier `draft` is never missing in between: late.rs reads something from that.
pub(super) fn draft(draft: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true).mode(0o600).custom_flags(libc::O_NOFOLLOW);
    let mut file = options.open(draft)?;
    file.write_all(bytes)?;
    sync(&file)
}

/// Replaces a file as a whole and waits until the disk has it: never where a job waits for it.
pub(super) fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let (temp, file) = written(path, bytes)?;
    sync(&file)?;
    publish(&temp, path)
}

/// Every wait for the disk in the scheduler is this one.
fn sync(file: &File) -> io::Result<()> {
    #[cfg(test)]
    tests::count_sync();
    file.sync_all()
}

/// Replaces a file as a whole for every reader, but not for a power loss: that can leave neither the old nor
/// the new one readable.
pub(super) fn replace_unsynced(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let (temp, _) = written(path, bytes)?;
    publish(&temp, path)
}

/// The lock protects the sibling temporary too. An interrupted write can leave only that file;
/// it cannot truncate a readable generation. Never write through a symlink.
fn written(path: &Path, bytes: &[u8]) -> io::Result<(PathBuf, File)> {
    let temp = path.with_extension("json.tmp");
    if let Err(e) = fs::remove_file(&temp)
        && e.kind() != io::ErrorKind::NotFound
    {
        return Err(e);
    }
    let file = fresh(&temp, bytes)?;
    Ok((temp, file))
}

/// A new file for this user alone.
pub(super) fn fresh(path: &Path, bytes: &[u8]) -> io::Result<File> {
    let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?;
    file.write_all(bytes)?;
    Ok(file)
}

pub(super) fn publish(temp: &Path, path: &Path) -> io::Result<()> {
    fs::rename(temp, path)?;
    #[cfg(test)]
    tests::count_write();
    Ok(())
}
