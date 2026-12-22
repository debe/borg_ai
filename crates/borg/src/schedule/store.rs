//! Machine-local leases, never collective state. A writer owns exactly one stable sibling lock from
//! before its read through rename. Read-only views see either complete generation and create nothing.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use super::types::key_ok;
use super::{CpuSet, Demand, LeafId, Outcome, Phase, Process, Reason, Receipt, Row, Step, Target, leaf, platform, protocol, run};
use crate::evolution::{Flock, Guard};

#[cfg(test)]
mod tests;

/// Guard: bound admission and diagnostic work in one local user pool.
pub(super) const MAX_JOBS: usize = 256;
/// Guard: bound both caller wait and unread receipt lifetime. A stale request never becomes a retry.
pub(super) const DEADLINE_MS: u64 = 5_000;
/// Guard: do not hang reporting, teardown or an admission change on a stuck local writer.
const ADMIN: Duration = Duration::from_secs(2);
/// Guard: a granted or finished job outwaits any number of busy owners, but not a stopped one.
const HELD: Duration = Duration::from_secs(60);
/// Heuristic: the lock is usually held for one small synced write. Much shorter than the job poll,
/// or an unlucky waiter keeps missing the gaps between other owners.
const LOCK_POLL: Duration = Duration::from_millis(5);
/// Protocol: the empty queue can be read by the previous writer without losing the cursor.
const DRAINED: u32 = 1;
/// Protocol: active ownership includes dispatch state and bounded cleanup identities.
const ACTIVE: u32 = 2;
/// Guard: room for the full compact history (256 × 32 observations) and the bounded live queue.
const STATE_BYTES_LIMIT: usize = 16 * 1024 * 1024;

#[cfg(test)]
pub(in crate::schedule) const TEST_BOOT: &str = "36f83995-c500-4156-9e2d-849c3ce8dda1";

#[derive(Debug)]
pub(super) struct Store {
    pub queue: PathBuf,
    pub history: PathBuf,
    policy: PathBuf,
    boot: String,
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
    _queue: Flock,
}

impl Locked<'_> {
    pub fn submit<E: Event>(self, event: E) -> io::Result<E::Output> {
        self.store.publish(|q| event.react(q)).map(|(out, _)| out)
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
        let home = std::env::var_os("HOME").filter(|h| !h.is_empty()).ok_or_else(|| io::Error::other("HOME is not set"))?;
        let root = Path::new(&home).join(".local/state/borg/schedule");
        Ok(Self::at(&root, platform::boot_id()?, crate::evolution::path().map_err(io::Error::other)?))
    }

    #[cfg(test)]
    pub fn under(root: &Path, boot: String) -> Self {
        Self::at(root, boot, root.join("evolution.json"))
    }

    fn at(root: &Path, boot: String, policy: PathBuf) -> Self {
        Self { queue: root.join("queue.json"), history: root.join("history.json"), policy, boot }
    }

    fn empty(&self) -> Queue {
        Queue {
            version: ACTIVE,
            next: 1,
            boot: self.boot.clone(),
            rows: Vec::new(),
            receipts: Vec::new(),
            cleanup: Vec::new(),
            cadence: super::cadence::Cadence::default(),
        }
    }

    fn load(&self) -> io::Result<Queue> {
        let Some(queue) = read::<Queue>(&self.queue)? else { return Ok(self.empty()) };
        self.validated(queue)
    }

    fn validated(&self, queue: Queue) -> io::Result<Queue> {
        queue.validate()?;
        if queue.boot == self.boot { Ok(queue) } else { Ok(Queue { next: queue.next, cadence: queue.cadence, ..self.empty() }) }
    }

    pub fn visible_queue(&self) -> io::Result<Queue> {
        let mut queue = self.load()?;
        let now = platform::now_ms()?;
        queue.rows.retain(|row| row.visible(now));
        queue.receipts.retain(|reply| reply.expires > now);
        Ok(queue)
    }

    pub fn visible(&self) -> io::Result<Vec<Row>> {
        self.visible_queue().map(|queue| queue.rows)
    }

    pub fn stamp(&self) -> io::Result<Stamp> {
        Ok(self.queue.symlink_metadata()?.into())
    }

    pub fn fenced(&self, wait: Wait) -> io::Result<(Guard, Locked<'_>)> {
        protocol::prepare();
        let mut patience = Patience::new(wait);
        let file = lock_file(&self.queue)?;
        loop {
            if let Some(policy) = Guard::try_acquire(&self.policy)? {
                match file.try_lock() {
                    Ok(()) => return Ok((policy, Locked { store: self, _queue: Flock(file) })),
                    Err(TryLockError::Error(err)) => return Err(err),
                    Err(TryLockError::WouldBlock) => {}
                }
            }
            patience.pause()?;
        }
    }

    /// Release E and Q before removing retired identities. A crash here only leaves work to retry.
    pub fn admission<E: Event>(&self, wait: Wait, event: E) -> io::Result<E::Output> {
        let (result, cleanup) = {
            let (_fence, locked) = self.fenced(wait)?;
            locked.store.publish(|q| event.react(q))?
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
        protocol::prepare();
        Locked { store: self, _queue: lock(&self.queue, wait)? }.submit(event)
    }

    /// Fixture setup and injected commit failures use the production codec and publication path.
    #[cfg(test)]
    pub fn change<T>(&self, wait: Wait, edit: impl FnOnce(&mut Queue) -> io::Result<(T, bool)>) -> io::Result<T> {
        protocol::prepare();
        let _lock = lock(&self.queue, wait)?;
        self.publish(edit).map(|(out, _)| out)
    }

    fn publish<T>(&self, edit: impl FnOnce(&mut Queue) -> io::Result<(T, bool)>) -> io::Result<(T, Vec<Cleanup>)> {
        let mut queue = self.load()?;
        let recovered = queue.recover(platform::now_ms()?)?;
        let (out, dirty) = edit(&mut queue)?;
        if dirty || recovered {
            queue.version = if queue.drained() { DRAINED } else { ACTIVE };
            queue.validate()?;
            save(&self.queue, &queue)?;
        }
        Ok((out, queue.cleanup))
    }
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

impl From<fs::Metadata> for Stamp {
    fn from(m: fs::Metadata) -> Self {
        Self(m.dev(), m.ino(), m.len(), m.ctime(), m.ctime_nsec())
    }
}

struct Generation {
    _pinned: File,
    stamp: Stamp,
    queue: Queue,
}

impl Snapshot {
    pub fn poll(&mut self, store: &Store) -> io::Result<&Queue> {
        let current = store.stamp()?;
        if self.0.as_ref().is_none_or(|old| old.stamp != current) {
            let (file, meta) = reader(&store.queue)?;
            let queue = store.validated(decode(&file, meta.len())?)?;
            self.0 = Some(Generation { _pinned: file, stamp: meta.into(), queue });
        }
        self.0.as_ref().map(|g| &g.queue).ok_or_else(|| invalid("missing queue snapshot"))
    }
}

impl Queue {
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

    fn drained(&self) -> bool {
        self.rows.is_empty() && self.receipts.is_empty() && self.cleanup.is_empty()
    }

    fn recover(&mut self, now: u64) -> io::Result<bool> {
        let n = self.receipts.len();
        self.receipts.retain(|r| r.expires > now);
        if self.version == DRAINED {
            if !self.receipts.is_empty() || self.rows.iter().any(|r| r.legacy_busy(now)) {
                return Err(invalid("queue v1 is active; stop old supervisors and drain jobs, requests and receipts with the previous Borg before switching"));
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
            let g = &self.grant;
            return self.deadline > 0
                && self.child.is_none()
                && g.base == Demand::default()
                && g.current == Demand::default()
                && g.base_ids.is_empty()
                && g.cpu_ids.is_empty()
                && self.pending.is_none();
        }
        let child_ok = match self.phase {
            Phase::Starting => self.child.is_none(),
            _ => self.child.is_some_and(Process::valid),
        };
        child_ok && self.grant_valid()
    }

    fn grant_valid(&self) -> bool {
        let g = &self.grant;
        g.current.valid()
            && g.base == self.request
            && g.base.fits(g.current)
            && g.cpu_ids.len() == g.current.cpu
            && g.base_ids.len() == g.base.cpu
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
    let (file, meta) = match reader(path) {
        Ok(opened) => opened,
        Err(e) if e.kind() == io::ErrorKind::NotFound && !path.is_symlink() => return Ok(None),
        Err(e) => return Err(e),
    };
    decode(&file, meta.len()).map(Some)
}

fn reader(path: &Path) -> io::Result<(File, fs::Metadata)> {
    let f = File::options().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path)?;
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

fn decode<T: DeserializeOwned>(mut file: &File, size: u64) -> io::Result<T> {
    let size = check_size(usize::try_from(size).unwrap_or(usize::MAX))?;
    #[cfg(test)]
    tests::count_read();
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
    serde_json::from_slice(&bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

fn prepare(parent: &Path) -> io::Result<()> {
    fs::DirBuilder::new().recursive(true).mode(0o700).create(parent)?;
    let meta = parent.symlink_metadata()?;
    if !meta.is_dir() {
        return Err(invalid("not a private scheduler directory"));
    }
    if meta.mode() & 0o077 != 0 {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(parent, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

fn lock_file(path: &Path) -> io::Result<File> {
    prepare(path.parent().ok_or_else(|| invalid("state file has no directory"))?)?;
    let file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(crate::live::lock_path(path))?;
    if !file.metadata()?.is_file() {
        return Err(invalid("invalid lock file"));
    }
    Ok(file)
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
struct Patience {
    wait: Wait,
    began: Instant,
    told: bool,
}

impl Patience {
    fn new(wait: Wait) -> Self {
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

    fn left(&self) -> io::Result<Duration> {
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

/// The lock protects the sibling temporary too. An interrupted write can leave only that file;
/// it cannot truncate a readable generation. Never write through a symlink.
pub(super) fn save(path: &Path, data: &impl Serialize) -> io::Result<()> {
    let bytes = serde_json::to_vec(data)?;
    check_size(bytes.len())?;
    let temp = path.with_extension("json.tmp");
    if let Err(e) = fs::remove_file(&temp)
        && e.kind() != io::ErrorKind::NotFound
    {
        return Err(e);
    }
    let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&temp)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    fs::rename(temp, path)?;
    #[cfg(test)]
    tests::count_write();
    Ok(())
}
