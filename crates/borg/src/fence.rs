//! The store write fence: one lock per store directory that every borg writer of a file an erase
//! changes takes shared around its write, and `borg memory forget --apply` takes exclusive for its whole
//! rewrite (forget.rs). While an erase holds it, no fenced write runs, so the erase rewrites plainly: no
//! line appended meanwhile can be lost, and no read-modify-write cycle can put erased text back.
//!
//! **The lock.** `flock(2)` on `<dir>/.write.lock` ([`FILE`], created empty, never removed), where `dir`
//! is [`dir_of`] the file written: its directory, or the store when that directory is one of the store's
//! own (`state/`, `stats/`, `queen/`, ...: [`SUBDIRS`]). A state directory outside the store
//! (`BORG_STATE`, e.g. `/tmp/borg`) is a fence directory of its own; the erase takes it, and rewrites
//! the files in it, only when `BORG_STATE` names it in the erase's own environment (forget.rs
//! `state_dirs`). The writer
//! and the erase name a file by the same path, so they agree on its fence whatever the heuristic says.
//! A flock goes with its process: one that dies holding it holds nothing.
//!
//! **Writers** ([`shared`], or [`around`] a file) take it shared: shared holders never wait for each
//! other, only for an erase. One that finds an erase holding it polls every [`POLL`], then gives up
//! with [`FenceError::Erasing`] and adds one byte to `<dir>/.write.skipped` ([`SKIPPED`], [`skipped`]):
//! the write it guarded is not made, and the caller takes its fallback (a hook skips, as it does on any
//! failed write). How long it polls:
//! - In a hook ([`set_budget`] with [`HOOK_WAIT`]): the process has one wait in all, [`HOOK_WAIT`] from
//!   its first wait on any fence. So a hook waits at most [`HOOK_WAIT`] for the fences together,
//!   however many writes and fence directories it meets; once that has passed, every later writer of
//!   the hook tries once. A session's wake waiter (listen.rs), which lives for many wakes, has the
//!   same wait for each pass over its log ([`reset_budget`]).
//! - Elsewhere: [`WRITER_WAIT`] per write. Once a wait on a fence directory expired, this process's
//!   writers of that directory try once until [`WRITER_WAIT`] has passed since, so a long-running
//!   process loses at most one wait per directory in that time however many writes it skips.
//! - Whatever the above: a thread that holds a file lock (live.rs `FileLock`: `locked`, `hold`) tries
//!   once, and leaves the process's waits as they are ("Lock order").
//!
//! So no borg process waits for an erase while it holds a file lock a hook may block on, and a hook
//! that waits for a file lock (the episodes', the candidates', a session's queue or `.swept` file)
//! waits only for its holder's own work, never for an erase through it: an erase costs a hook at most
//! [`HOOK_WAIT`] in all. Two locks a holder may wait for an erase under, no hook waits for: the lessons'
//! lock that `borg learn` holds for its whole run (live.rs `serialized`; `borg move` takes it the same
//! way, live.rs `hold_serialized`), and a session's lock (live.rs
//! `acquire`, a lock file of its own) that the session-end judge `borg learn` runs holds while it
//! writes its verdicts (hook.rs `judge_session`). A detached check waits for the latter, so it may wait
//! for an erase through it, up to the judge's [`WRITER_WAIT`] per fence directory.
//!
//! A lock file this process may not open for writing (another user's, in a shared store) is opened for
//! reading: `flock` needs no more. One that cannot be opened at all or locked (a read-only directory
//! where it is missing, a file system without `flock`, which answers `ENOLCK`) fails open for a writer,
//! as live.rs `locked` does: it writes unfenced. The erase needs the same lock file and stops with that
//! error, so it never runs where no writer can be fenced. On NFS, Linux emulates `flock` with
//! byte-range locks, which hold across clients only while the server's lock manager runs.
//!
//! **Removals** take no fence: a removal adds no text. One that meets an erase rewriting that very file
//! may see it come back, cleaned, by the erase's rename; the erase passes a file that is gone as empty.
//!
//! **The erase** ([`exclusive`]) polls for at most [`ERASE_WAIT`], then fails with [`FenceError::Busy`]:
//! busy, try again. It holds the fence of every directory it rewrites in, sorted, for its whole rewrite;
//! forget.rs takes them all within one [`ERASE_WAIT`]. Under them it takes one lock more, the messages'
//! (`messages.jsonl`'s), around that log's rewrite: the messages' writers append under it, unfenced. By
//! text it also rewrites the hand-off files under their own locks, as their writers take them, unfenced:
//! each hand-off log's lock around its rewrite, and the operation lock of each hand-off whose operation
//! logs it rewrites, tried once (one an operation holds stops the erase, nothing changed) and held to
//! the end. The
//! mesh's quarantine (borg-mesh origin.rs
//! `quarantine`) takes its store's fence exclusive the same way, for one log's read and rename (a synced
//! log or the reasoning), and the log's own lock inside it: the messages' writers append under that
//! lock, unfenced, and every other such log's writers under the fence. For the lessons it takes their
//! lock first (the order `borg learn` takes them in), and no lock inside. So no append made meanwhile is
//! lost. A round of it (origin.rs `apply`) polls for the fence within one [`ERASE_WAIT`] for all its
//! logs; busy past that, it leaves that log and the ones after it for its next round. A writer that
//! meets it waits as for an erase.
//!
//! **Re-entrancy.** A thread that holds a fence (shared or exclusive) takes it again for free: no
//! syscall, a depth in a thread-local list. So the erase's own helpers, which write through fenced
//! helpers, never wait for the erase, and a fenced read-modify-write cycle (live.rs `fenced`) may append
//! through a fenced helper. Thread-local, not process-wide: another thread of the same process (the mesh
//! daemon's) waits like any writer. The guards are neither `Send` nor `Sync`: dropped on the thread
//! that took them. A thread that holds a fence shared cannot take it exclusive ([`FenceError::Upgrade`]).
//!
//! **Lock order.** Only an erase and the mesh's quarantine take a fence exclusive. The erase takes only
//! fences (sorted by directory) and, under them, the messages' lock while it rewrites that log (by text
//! also a hand-off log's lock while it rewrites that log, and hand-offs' operation locks, tried once). The
//! quarantine holds one fence and, under it, the lock of the log it rewrites (not the lessons': it takes
//! theirs before the fence). A
//! writer takes the fence before its file locks:
//! live.rs `fenced`, the transcript sweep (the `.swept` file's fence, then its lock), moves.rs
//! `with_locks` (as `borg learn`: the stores' lessons' locks first, then the fences, then the
//! `episodes.jsonl` locks), the wake's reserved asks (hook.rs `take_reserved`: the state directory's and the
//! store's fences, then the queue's lock), the detached checks' hand-over of jobs (check_async.rs) and
//! the selection's decision (hook.rs `decide`: the fence, then the decision lock). Under a fence it
//! holds, a writer may take other file locks: `presence.rs` `touch` updates the clone list and the names
//! (their locks) under the presence record's fence, and `stats.rs` `backfill` folds every log under the
//! store's. A fence a thread first takes while it holds a file lock (a store other than the lock's, as
//! the sweep's placing into another collective, or under a lock that took none first) tries once: on
//! an erase it fails at once, counted, and its caller takes its fallback (the sweep keeps its offset;
//! the mesh's `store_messages`, which appends the origin records of a peer's messages under the
//! messages' lock, ends that sync session with the error, nothing written, and the peer offers the
//! lines again at the next round).
//! None of that can form a cycle: shared holders never block each other, an erase holds no file lock but
//! the messages' and the hand-off files' (taken last; an operation lock is only tried), and the erase and
//! the quarantine wait under their fences only for a log's
//! lock, whose holder never waits for a fence
//! (one taken under a counted lock tries once; the lessons' lock, whose holder may wait, it takes
//! before its fence, and polls the fence for at most [`ERASE_WAIT`] under it). The commands that wait
//! under a lessons' lock (`borg learn`, `borg memory absorb`, a move, the quarantine) take it before
//! their fences and other file locks, sorted when they take two (a move): a move never holds an
//! `episodes.jsonl` lock or a fence while it waits for a learn run, which takes those under its
//! lessons' lock. An erase or a quarantine
//! polls for the fence without blocking, so it never queues ahead of a shared taker. A
//! writer that holds two fence directories (a state directory outside the store, then the store) can
//! meet an erase that took them in the other order; both waits are bounded, so the shorter gives up
//! first and the other goes on.
//!
//! **Cost.** A first acquire and its release: one `open`, one `flock`, one `close` (the release), no file
//! read; about 2400 user-space instructions in a debug build (`bench_shared_acquire_release`). A nested
//! one: a scan of the thread's held fences, no syscall, about 270.

use std::cell::RefCell;
use std::fs::{File, TryLockError};
use std::io::Write;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// The fence's lock file in its directory.
pub const FILE: &str = ".write.lock";
/// One byte per write a fence's wait gave up on, in its directory ([`skipped`]).
pub const SKIPPED: &str = ".write.skipped";

/// The store's own directories whose files share the store's fence (`dir_of`).
pub const SUBDIRS: [&str; 10] = ["state", "stats", "queen", "presence", "mesh", "steer", "messages", "handoff", "listen", "vectors"];

/// Guard: how long a writer outside a hook waits for an erase to let go. Derived from what an erase
/// takes: `borg memory forget --apply` of one lesson in a 184 MB store ran 1.2 s whole in a debug build
/// (fence held for less), so a writer that waits sixty loses no write to an erase fifty times that
/// size; one stuck longer (a stopped process) is a failure its caller reports.
pub const WRITER_WAIT: Duration = Duration::from_secs(60);
/// Guard: how long a hook's writers wait for an erase, all together ([`set_budget`]). A hook must never
/// hang: a third of what the stop keeps for its records and answer (live.rs `AFTER_CALL`), the bound
/// hook.rs `DECIDE_WAIT` uses too, so the decision lock and the fences together leave the stop a third
/// of it. An erase that holds a fence longer makes the hook skip the write (its fallback,
/// `.write.skipped` counts it).
pub const HOOK_WAIT: Duration = match crate::live::AFTER_CALL.checked_div(3) {
    Some(d) => d,
    None => crate::live::AFTER_CALL,
};
/// Guard: how long an erase waits for the writers to let go of all its fences before it says busy.
/// Writers hold the fence around one write or one read-modify-write cycle (a fold of the outcome log's
/// tail, a transcript sweep's placing): milliseconds, seconds for a sweep of a long transcript or the
/// one-time statistics backfill of a large store. The mesh's quarantine waits the same ([`exclusive`]).
pub const ERASE_WAIT: Duration = Duration::from_secs(10);
/// Method: how often a waiting writer or erase tries the lock again.
pub const POLL: Duration = Duration::from_millis(5);

/// How this process's writers wait (module doc "Writers"). Read only when a fence is contended.
#[derive(Debug)]
struct Waits {
    /// A hook's one wait in all ([`set_budget`]): its length, and when its first wait began.
    budget: Option<(Duration, Option<Instant>)>,
    /// Outside a hook: per fence directory, when a writer's wait on it last expired.
    expired: Vec<(PathBuf, Instant)>,
}

impl Waits {
    /// The wait left for a writer of `dir` at `now`.
    fn left(&mut self, dir: &Path, now: Instant) -> Duration {
        match &mut self.budget {
            Some((total, started)) => total.saturating_sub(now.saturating_duration_since(*started.get_or_insert(now))),
            None => match self.expired.iter().find(|(d, _)| d == dir) {
                Some((_, at)) if now.saturating_duration_since(*at) < WRITER_WAIT => Duration::ZERO,
                _ => WRITER_WAIT,
            },
        }
    }

    /// The one wait of [`set_budget`] whole again, counted from the next wait.
    fn restart(&mut self) {
        if let Some((_, started)) = &mut self.budget {
            *started = None;
        }
    }

    /// A writer's wait on `dir` expired at `now`.
    fn expire(&mut self, dir: &Path, now: Instant) {
        if self.budget.is_some() {
            return;
        }
        match self.expired.iter_mut().find(|(d, _)| d == dir) {
            Some((_, at)) => *at = now,
            None => self.expired.push((dir.to_path_buf(), now)),
        }
    }
}

static WAITS: Mutex<Waits> = Mutex::new(Waits { budget: None, expired: Vec::new() });

/// This process's writers' waits, a poisoned lock taken as it is (it holds plain data).
fn waits() -> std::sync::MutexGuard<'static, Waits> {
    WAITS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Gives this process's writers one wait of `total` in all ([`HOOK_WAIT`] in a hook), counted from the
/// first wait on any fence (module doc "Writers").
pub fn set_budget(total: Duration) {
    waits().budget = Some((total, None));
}

/// Starts this process's one wait ([`set_budget`]) anew, whole: for a long-lived process that sets one
/// (listen.rs's wake waiter), at each pass of its own, which then waits as a hook does. No budget set:
/// nothing changes.
pub fn reset_budget() {
    waits().restart();
}

/// Why a fence was not taken.
#[derive(Debug, thiserror::Error)]
pub enum FenceError {
    /// A writer's wait expired: an erase holds the fence. The write was not made.
    #[error("{}: an erase (borg memory forget) holds the store's write fence; not written", dir.display())]
    Erasing { dir: PathBuf },
    /// An erase's wait expired: writers hold the fence.
    #[error("{}: busy, borg is writing to this store; try again", dir.display())]
    Busy { dir: PathBuf },
    /// This thread holds the fence shared and asked for it exclusive.
    #[error("{}: this thread holds the write fence shared and cannot take it exclusive", dir.display())]
    Upgrade { dir: PathBuf },
    /// The erase's lock file cannot be opened or locked.
    #[error("cannot lock {}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

impl From<FenceError> for std::io::Error {
    fn from(e: FenceError) -> Self {
        let kind = match &e {
            FenceError::Erasing { .. } | FenceError::Busy { .. } | FenceError::Upgrade { .. } => std::io::ErrorKind::ResourceBusy,
            FenceError::Io { source, .. } => source.kind(),
        };
        std::io::Error::new(kind, e)
    }
}

/// Whether `e` is a write a fence refused ([`FenceError::Erasing`]: an erase held it past the wait), as
/// opposed to any other failure of the write.
#[must_use]
pub fn refused(e: &std::io::Error) -> bool {
    e.get_ref().and_then(|i| i.downcast_ref::<FenceError>()).is_some_and(|f| matches!(f, FenceError::Erasing { .. }))
}

/// The fence directory of `file`: its directory, or the store when that is one of [`SUBDIRS`]. No
/// syscall, no allocation.
#[must_use]
pub fn dir_of(file: &Path) -> &Path {
    let Some(parent) = file.parent() else { return file };
    match parent.file_name().and_then(|n| n.to_str()) {
        Some(n) if SUBDIRS.contains(&n) => parent.parent().unwrap_or(parent),
        _ => parent,
    }
}

/// A fence this thread holds: its lock file (open, locked) and how many guards hold it.
struct Held {
    id: u64,
    dir: PathBuf,
    exclusive: bool,
    depth: usize,
    file: File,
}

thread_local! {
    static HELD: RefCell<Vec<Held>> = const { RefCell::new(Vec::new()) };
    static NEXT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// The id of the fence on `dir` this thread holds, one guard more; None when it holds none there.
fn join(dir: &Path, exclusive: bool) -> Result<Option<u64>, FenceError> {
    HELD.with_borrow_mut(|held| match held.iter_mut().find(|h| h.dir == dir) {
        Some(h) if exclusive && !h.exclusive => Err(FenceError::Upgrade { dir: dir.to_path_buf() }),
        Some(h) => {
            h.depth += 1;
            Ok(Some(h.id))
        }
        None => Ok(None),
    })
}

/// Registers the newly locked `file` of `dir`: its id.
fn register(dir: &Path, exclusive: bool, file: File) -> u64 {
    let id = NEXT.with(|n| {
        let id = n.get();
        n.set(id.wrapping_add(1));
        id
    });
    HELD.with_borrow_mut(|held| held.push(Held { id, dir: dir.to_path_buf(), exclusive, depth: 1, file }));
    id
}

/// One guard of the fence `id` less; the lock is let go with the last. Closing the file does that, unless a
/// program another thread starts just then inherited it: then only once that one runs. An erase unlocks it
/// first, as a writer may try only once. A writer spares the call: whoever waits for it tries again.
fn leave(id: u64) {
    let last = HELD.with_borrow_mut(|held| {
        let at = held.iter().position(|h| h.id == id)?;
        held[at].depth -= 1;
        (held[at].depth == 0).then(|| held.swap_remove(at))
    });
    if let Some(Held { exclusive: true, file, .. }) = &last {
        let _ = file.unlock();
    }
}

/// The fence held shared ([`shared`]), let go when dropped; on the thread that took it (not `Send`).
/// Holds nothing when its lock file could not be locked (module doc: a writer fails open).
#[derive(Debug)]
#[must_use = "the fence is let go when the guard drops"]
pub struct Shared {
    id: Option<u64>,
    _thread: PhantomData<*const ()>,
}

impl Drop for Shared {
    fn drop(&mut self) {
        if let Some(id) = self.id {
            leave(id);
        }
    }
}

/// The fence held exclusive ([`exclusive`]), let go when dropped; on the thread that took it.
#[derive(Debug)]
#[must_use = "the fence is let go when the guard drops"]
pub struct Exclusive {
    id: u64,
    _thread: PhantomData<*const ()>,
}

impl Drop for Exclusive {
    fn drop(&mut self) {
        leave(self.id);
    }
}

fn shared_guard(id: Option<u64>) -> Shared {
    Shared { id, _thread: PhantomData }
}

/// `dir`'s lock file, opened (created, and `dir` with it, when missing). One this process may not open
/// for writing (another user's, in a shared store) is opened for reading: `flock` needs no more.
fn open(dir: &Path) -> Result<File, FenceError> {
    let path = dir.join(FILE);
    let open = || std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(&path);
    let file = match open() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => std::fs::create_dir_all(dir).and_then(|()| open()),
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => File::open(&path).map_err(|_| e),
        other => other,
    };
    file.map_err(|source| FenceError::Io { path, source })
}

/// Tries `lock` on `file` every [`POLL`] until it holds or `wait` is over: whether it holds.
fn poll(file: &File, wait: Duration, lock: impl Fn(&File) -> Result<(), TryLockError>, path: &Path) -> Result<bool, FenceError> {
    let until = Instant::now() + wait;
    loop {
        match lock(file) {
            Ok(()) => return Ok(true),
            Err(TryLockError::WouldBlock) if Instant::now() < until => std::thread::sleep(POLL),
            Err(TryLockError::WouldBlock) => return Ok(false),
            Err(TryLockError::Error(source)) => return Err(FenceError::Io { path: path.to_path_buf(), source }),
        }
    }
}

/// Takes the fence of `dir` shared for a write (module doc "Writers": how long it waits). Nested in a
/// fence this thread holds on `dir`, it costs no syscall. A lock file that cannot be opened or locked
/// gives a guard that holds nothing: the write goes on unfenced.
///
/// # Errors
/// [`FenceError::Erasing`] when an erase holds it past this process's wait (the write must not be
/// made; one byte goes to [`SKIPPED`]).
pub fn shared(dir: &Path) -> Result<Shared, FenceError> {
    shared_for(dir, |now| (!crate::live::holds_file_lock()).then(|| waits().left(dir, now)))
}

/// [`shared`] with a wait of `wait`, for tests that make a fence's wait expire.
#[cfg(test)]
pub(crate) fn shared_within(dir: &Path, wait: Duration) -> Result<Shared, FenceError> {
    shared_for(dir, |_| Some(wait))
}

/// [`shared`], waiting what `wait` gives at the first contention: None tries once and leaves this
/// process's waits as they are (a thread that holds a file lock, module doc "Lock order").
fn shared_for(dir: &Path, wait: impl FnOnce(Instant) -> Option<Duration>) -> Result<Shared, FenceError> {
    if let Some(id) = join(dir, false)? {
        return Ok(shared_guard(Some(id)));
    }
    let Ok(file) = open(dir) else { return Ok(shared_guard(None)) };
    let path = dir.join(FILE);
    let mut waited = false;
    let held = match file.try_lock_shared() {
        Ok(()) => Ok(true),
        Err(TryLockError::WouldBlock) => {
            let w = wait(Instant::now());
            waited = w.is_some();
            w.map_or(Ok(false), |w| poll(&file, w, File::try_lock_shared, &path))
        }
        Err(TryLockError::Error(source)) => Err(FenceError::Io { path, source }),
    };
    match held {
        Ok(true) => Ok(shared_guard(Some(register(dir, false, file)))),
        Ok(false) => {
            if waited {
                waits().expire(dir, Instant::now());
            }
            count_skip(dir);
            Err(FenceError::Erasing { dir: dir.to_path_buf() })
        }
        Err(_) => Ok(shared_guard(None)),
    }
}

/// [`shared`] on the fence of `file` ([`dir_of`]).
///
/// # Errors
/// As [`shared`].
pub fn around(file: &Path) -> Result<Shared, FenceError> {
    shared(dir_of(file))
}

/// Takes the fence of `dir` exclusive for an erase (or the mesh's quarantine), waiting at most
/// [`ERASE_WAIT`] for the writers.
/// Nested in an exclusive fence this thread holds on `dir`, it costs no syscall.
///
/// # Errors
/// [`FenceError::Busy`] when writers hold it past the wait, [`FenceError::Upgrade`] when this thread
/// holds it shared, [`FenceError::Io`] when its lock file cannot be opened or locked.
pub fn exclusive(dir: &Path) -> Result<Exclusive, FenceError> {
    exclusive_within(dir, ERASE_WAIT)
}

/// [`exclusive`] with a wait of `wait`.
///
/// # Errors
/// As [`exclusive`].
pub fn exclusive_within(dir: &Path, wait: Duration) -> Result<Exclusive, FenceError> {
    if let Some(id) = join(dir, true)? {
        return Ok(Exclusive { id, _thread: PhantomData });
    }
    let file = open(dir)?;
    if !poll(&file, wait, File::try_lock, &dir.join(FILE))? {
        return Err(FenceError::Busy { dir: dir.to_path_buf() });
    }
    Ok(Exclusive { id: register(dir, true, file), _thread: PhantomData })
}

/// One byte to `dir`'s [`SKIPPED`]: a write given up on. Best effort; no erase rewrites that file.
fn count_skip(dir: &Path) {
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join(SKIPPED)) {
        let _ = f.write_all(b".");
    }
}

/// How many writes a fence's wait gave up on in `dir`, ever ([`SKIPPED`]'s length).
#[must_use]
pub fn skipped(dir: &Path) -> u64 {
    std::fs::metadata(dir.join(SKIPPED)).map_or(0, |m| m.len())
}

/// Appends `bytes` to `file` in one write (`O_APPEND`), under its fence; creates its directory.
///
/// # Errors
/// The fence's ([`shared`]) or the write's.
pub fn append(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(d) = file.parent() {
        std::fs::create_dir_all(d)?;
    }
    let _fence = around(file)?;
    std::fs::OpenOptions::new().create(true).append(true).open(file)?.write_all(bytes)
}

/// Writes `bytes` to `file` whole (`std::fs::write`), under its fence.
///
/// # Errors
/// The fence's ([`shared`]) or the write's.
pub fn write(file: &Path, bytes: impl AsRef<[u8]>) -> std::io::Result<()> {
    let _fence = around(file)?;
    std::fs::write(file, bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("borg-fence-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_files_fence_is_its_stores() {
        let s = Path::new("/b/collectives/c");
        assert_eq!(dir_of(&s.join("lessons.jsonl")), s);
        assert_eq!(dir_of(&s.join("state").join("x.ctx")), s);
        assert_eq!(dir_of(&s.join("stats").join("events.jsonl")), s);
        assert_eq!(dir_of(Path::new("/tmp/borg/x.ctx")), Path::new("/tmp/borg"));
    }

    /// Shared holders never wait for each other; an erase waits for them, and they for it.
    #[test]
    fn writers_share_and_an_erase_excludes() {
        let d = temp("share");
        let a = shared(&d).unwrap();
        let b = std::thread::scope(|s| s.spawn(|| shared(&d).map(drop).is_ok()).join().unwrap());
        assert!(b, "another thread's writer shares it");
        let busy = std::thread::scope(|s| s.spawn(|| exclusive_within(&d, Duration::from_millis(30)).map(drop)).join().unwrap());
        assert!(matches!(busy, Err(FenceError::Busy { .. })), "{busy:?}");
        drop(a);
        let x = std::thread::scope(|s| s.spawn(|| exclusive_within(&d, Duration::from_millis(30)).map(drop).is_ok()).join().unwrap());
        assert!(x, "once the writers let go");
        let _ = std::fs::remove_dir_all(d);
    }

    /// A program that another thread starts just then has a copy of the open lock file until it runs. That
    /// must not keep a finished erase in the way of a writer that tries once.
    #[test]
    fn a_finished_erase_lets_go_even_of_an_inherited_lock_file() {
        let d = temp("inherited");
        let ex = exclusive(&d).unwrap();
        let inherited = HELD.with_borrow(|held| held[0].file.try_clone()).unwrap();
        drop(ex);
        assert!(shared_within(&d, Duration::ZERO).is_ok());
        drop(inherited);
        let _ = std::fs::remove_dir_all(d);
    }

    /// The thread holding the erase writes through fenced helpers without waiting for itself; another
    /// thread of the same process waits, gives up, and counts the skipped write.
    #[test]
    fn the_erase_thread_writes_through_its_own_fence() {
        let d = temp("reentrant");
        let ex = exclusive(&d).unwrap();
        append(&d.join("a.jsonl"), b"mine\n").unwrap();
        {
            let _nested = shared(&d).unwrap();
            let _deeper = around(&d.join("state").join("s.ctx")).unwrap();
            assert_eq!(HELD.with_borrow(Vec::len), 1, "nested guards take no lock of their own");
        }
        let other = std::thread::scope(|s| s.spawn(|| shared_for(&d, |_| Some(Duration::from_millis(20))).map(drop)).join().unwrap());
        assert!(matches!(other, Err(FenceError::Erasing { .. })), "{other:?}");
        assert_eq!(skipped(&d), 1);
        let started = Instant::now();
        let again = std::thread::scope(|s| s.spawn(|| shared(&d).map(drop)).join().unwrap());
        assert!(again.is_err() && started.elapsed() < Duration::from_secs(1), "a wait that expired lately is not waited again");
        assert_eq!(std::io::Error::from(again.unwrap_err()).kind(), std::io::ErrorKind::ResourceBusy);
        drop(ex);
        assert_eq!(std::fs::read_to_string(d.join("a.jsonl")).unwrap(), "mine\n");
        assert!(HELD.with_borrow(Vec::is_empty));
        let _ = std::fs::remove_dir_all(d);
    }

    /// A hook's writer that meets an erase waits for it (at most `HOOK_WAIT`), then writes.
    #[test]
    fn a_hook_writer_waits_for_the_erase_then_writes() {
        let d = temp("hook");
        let (tx, rx) = std::sync::mpsc::channel();
        let held = Duration::from_millis(200);
        let erase = {
            let d = d.clone();
            std::thread::spawn(move || {
                let ex = exclusive(&d).unwrap();
                tx.send(()).unwrap();
                std::thread::sleep(held);
                drop(ex);
            })
        };
        rx.recv().unwrap();
        let started = Instant::now();
        let fence = shared_for(&d, |_| Some(HOOK_WAIT)).expect("the erase let go within the hook's wait");
        assert!(started.elapsed() >= held / 2, "it waited for the erase");
        append(&d.join("state").join("s.ctx"), b"#borg-asked L1\n").unwrap();
        drop(fence);
        erase.join().unwrap();
        assert_eq!(std::fs::read_to_string(d.join("state").join("s.ctx")).unwrap(), "#borg-asked L1\n");
        assert_eq!(skipped(&d), 0);
        let _ = std::fs::remove_dir_all(d);
    }

    /// A hook's writers share one wait: after it, every writer of any fence directory tries once. Outside
    /// a hook the latch is per directory: another directory's writer waits its own.
    #[test]
    fn a_hook_waits_once_in_all_and_a_process_once_per_directory() {
        let t0 = Instant::now();
        let ms = Duration::from_millis;
        let (a, b) = (Path::new("/s/a"), Path::new("/s/b"));
        let mut hook = Waits { budget: Some((HOOK_WAIT, None)), expired: Vec::new() };
        assert_eq!(hook.left(a, t0), HOOK_WAIT);
        hook.expire(a, t0 + HOOK_WAIT);
        assert_eq!(hook.left(b, t0 + HOOK_WAIT), Duration::ZERO, "another directory: the wait is spent");
        assert_eq!(hook.left(a, t0 + ms(400) * 10), Duration::ZERO, "and stays spent");
        let mut other = Waits { budget: Some((HOOK_WAIT, None)), expired: Vec::new() };
        assert_eq!(other.left(a, t0), HOOK_WAIT);
        assert_eq!(other.left(b, t0 + ms(300)), HOOK_WAIT - ms(300), "what is left of the one wait");
        hook.restart();
        assert_eq!(hook.left(a, t0 + ms(400) * 10), HOOK_WAIT, "started anew (`reset_budget`): whole again");
        let mut long = Waits { budget: None, expired: Vec::new() };
        long.expire(a, t0);
        assert_eq!(long.left(a, t0 + ms(10)), Duration::ZERO);
        assert_eq!(long.left(b, t0 + ms(10)), WRITER_WAIT, "per directory");
        long.expire(b, t0 + ms(20));
        assert_eq!(long.left(a, t0 + ms(30)), Duration::ZERO, "a's latch outlives b's expiry");
        assert_eq!(long.left(a, t0 + WRITER_WAIT), WRITER_WAIT, "it lapses after a whole wait");
    }

    /// A thread that holds a file lock (live.rs `locked`) tries a fence once, and its failure latches no
    /// wait of the process: a writer of the same directory without a file lock still waits.
    #[test]
    fn a_fence_under_a_file_lock_tries_once_and_latches_nothing() {
        let d = temp("under-lock");
        let ex = exclusive(&d).unwrap();
        let started = Instant::now();
        let under = std::thread::scope(|s| s.spawn(|| crate::live::locked(&d.join("q.queued"), || shared(&d).map(drop))).join().unwrap());
        assert!(matches!(under, Err(FenceError::Erasing { .. })), "{under:?}");
        assert!(started.elapsed() < Duration::from_secs(1), "tried once");
        assert_eq!(skipped(&d), 1, "the skip is counted");
        assert!(waits().expired.iter().all(|(x, _)| x != &d), "no wait latched");
        drop(ex);
        let _ = std::fs::remove_dir_all(d);
    }

    /// A lock file this process may only read (another user's, made 0444 here) is opened for reading:
    /// the writer holds a real lock, and the erase waits for it.
    #[test]
    fn a_read_only_lock_file_still_fences() {
        use std::os::unix::fs::PermissionsExt;
        let d = temp("read-only");
        std::fs::write(d.join(FILE), "").unwrap();
        std::fs::set_permissions(d.join(FILE), std::fs::Permissions::from_mode(0o444)).unwrap();
        let w = shared(&d).unwrap();
        assert!(w.id.is_some(), "a lock is held");
        let busy = std::thread::scope(|s| s.spawn(|| exclusive_within(&d, Duration::from_millis(20)).map(drop)).join().unwrap());
        assert!(matches!(busy, Err(FenceError::Busy { .. })), "{busy:?}");
        drop(w);
        let _ = std::fs::remove_dir_all(d);
    }

    /// A lock file that cannot be opened fails open for a writer and closed for the erase.
    #[test]
    fn an_unlockable_fence_lets_writers_write_and_stops_the_erase() {
        let d = temp("unlockable");
        std::fs::create_dir_all(d.join(FILE)).unwrap();
        append(&d.join("a.jsonl"), b"x\n").unwrap();
        assert_eq!(std::fs::read_to_string(d.join("a.jsonl")).unwrap(), "x\n");
        assert!(matches!(exclusive_within(&d, Duration::from_millis(10)), Err(FenceError::Io { .. })));
        assert!(HELD.with_borrow(Vec::is_empty));
        let _ = std::fs::remove_dir_all(d);
    }

    /// A shared holder cannot take its fence exclusive (it would wait for itself).
    #[test]
    fn a_shared_holder_cannot_upgrade() {
        let d = temp("upgrade");
        let _s = shared(&d).unwrap();
        assert!(matches!(exclusive(&d), Err(FenceError::Upgrade { .. })));
        let _ = std::fs::remove_dir_all(d);
    }

    /// Guards dropped out of order keep the lock until the last.
    #[test]
    fn the_lock_goes_with_the_last_guard() {
        let d = temp("order");
        let a = shared(&d).unwrap();
        let b = shared(&d).unwrap();
        drop(a);
        let busy = std::thread::scope(|s| s.spawn(|| exclusive_within(&d, Duration::from_millis(20)).is_err()).join().unwrap());
        assert!(busy, "still held by the second guard");
        drop(b);
        let free = std::thread::scope(|s| s.spawn(|| exclusive_within(&d, Duration::from_millis(20)).map(drop).is_ok()).join().unwrap());
        assert!(free);
        let _ = std::fs::remove_dir_all(d);
    }

    /// The fence's cost per write, as fixed work: `BORG_FENCE_BENCH_N` (default 100000) shared
    /// acquire+release pairs, each the thread's first hold (`BORG_FENCE_BENCH_NESTED` unset) or nested in
    /// a hold it keeps (set). Run under `valgrind --tool=callgrind` (instructions) or `strace -c -f`
    /// (syscalls) at N and at 0, and divide the difference by N.
    #[test]
    #[ignore = "a bench: run alone under callgrind or strace"]
    fn bench_shared_acquire_release() {
        let d = temp("bench");
        let n: u64 = std::env::var("BORG_FENCE_BENCH_N").ok().and_then(|s| s.parse().ok()).unwrap_or(100_000);
        let nested = std::env::var_os("BORG_FENCE_BENCH_NESTED").map(|_| shared(&d).unwrap());
        for _ in 0..n {
            drop(std::hint::black_box(shared(&d).unwrap()));
        }
        drop(nested);
        println!("fence-bench pairs={n}");
        let _ = std::fs::remove_dir_all(d);
    }
}
