//! The jobs of this machine for a page that stays open (borg-web `/api/schedule`): what the scheduler may
//! hand out and has reserved, the jobs it holds, and those that ended in a range of time with their sums.
//!
//! The numbers are the scheduler's own, from the calls `borg schedule status` and the board of `borg top`
//! make: capacity from platform.rs `limits`, reservations from queue.rs `snapshot`, a job's share from
//! view.rs `demand`, who and what for from describe.rs. Read only: no lock of the scheduler is taken.
//!
//! **Each part stands alone.** What cannot be read says so in its `state` and leaves the others as they are;
//! what is not known of a job is absent, never 0. No path, no value of the environment but a session's id,
//! and no error text (which names files) gets in. A command is the text `borg top` shows, as redacted.
//!
//! Costs per look: the queue, and with a job in it the scheduler's measurements (history.rs), are read whole;
//! a job costs one process read and a search for its repository; the finished jobs cost what was appended
//! (journal/ledger.rs) and O(jobs in the file) for the sums, both only when something changed: until then the
//! answer given before is given again (answers.rs). Looks at the finished jobs take turns: they share one copy.

mod answers;
pub mod fixture;
mod totals;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use serde::{Serialize, Serializer};
use serde_json::value::{RawValue, to_raw_value};

use super::describe::{Details, Reader};
use super::history::History;
use super::journal::{self, Kept, Ledger, Name, Record};
use super::late;
use super::platform::{self, BirthClock};
use super::queue::snapshot;
use super::used::{Used, Watch};
use super::{Capacity, CpuSet, Demand, Hints, Limits, Phase, Row, Store, model, store, view};
use crate::evolution::{self, Policy};
use crate::top::Drone;
use answers::{Answers, Basis, Span};
use totals::Report;

#[cfg(test)]
mod tests;

/// Guard: the finished jobs one answer lists, three days of a busy machine: about 0.6 MB. The sums cover all.
const LISTED: usize = 1_000;
/// Protocol: the last millisecond a JavaScript `Date` can hold.
const LATEST_MS: u64 = 8_640_000_000_000_000;

/// Why a range of time is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RangeError {
    #[error("from must be before to")]
    Order,
    #[error("from and to may be at most 30 days apart: finished jobs are kept that long")]
    Long,
    #[error("to must be at most {LATEST_MS}")]
    Late,
}

/// From a time, included, to a later one, excluded, in Unix milliseconds. Never longer than finished jobs are kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Range {
    from_ms: u64,
    to_ms: u64,
}

impl Range {
    /// # Errors
    /// The range is empty, longer than finished jobs are kept, or past the calendar.
    pub fn new(from_ms: u64, to_ms: u64) -> Result<Self, RangeError> {
        match to_ms.checked_sub(from_ms) {
            None | Some(0) => Err(RangeError::Order),
            _ if to_ms > LATEST_MS => Err(RangeError::Late),
            Some(length) if length > journal::KEEP_MS => Err(RangeError::Long),
            Some(_) => Ok(Self { from_ms, to_ms }),
        }
    }

    fn holds(self, ms: u64) -> bool {
        (self.from_ms..self.to_ms).contains(&ms)
    }
}

/// Whether borg's settings let agents schedule. A job can be scheduled by hand either way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Setting {
    On,
    Off,
    /// The settings file cannot be read: the scheduler then refuses every job.
    Unreadable,
}

/// What the scheduler may hand out.
#[derive(Debug, Serialize)]
struct Pool {
    cpu: u32,
    /// The CPUs jobs are placed on. By default one more than `cpu`, since one is left free.
    cpu_ids: CpuSet,
    memory_mib: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    available_mib: Option<u64>,
}

impl From<Limits> for Pool {
    fn from(Limits { capacity: Capacity { cpu, memory_mib, available_mib }, allowed, .. }: Limits) -> Self {
        Self { cpu, cpu_ids: allowed, memory_mib, available_mib }
    }
}

/// What jobs are charged for. A job whose share is being changed holds the old and the new one.
#[derive(Debug, Serialize)]
struct Reserved {
    cpu: u32,
    cpu_ids: CpuSet,
    /// None for a sum no counter holds.
    #[serde(skip_serializing_if = "Option::is_none")]
    memory_mib: Option<u64>,
}

#[derive(Debug, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
enum Queue {
    Ok(Box<Held>),
    Unreadable {
        #[serde(skip_serializing_if = "Option::is_none")]
        reason: Option<Fault>,
    },
}

/// What the queue holds.
#[derive(Debug, Serialize)]
struct Held {
    reserved: Reserved,
    /// The CPUs that borrowers were told to use, on top of `reserved`: they run on whichever are idle.
    lent: u32,
    /// By the commands that were started, all together.
    used: Used,
    jobs: Vec<Live>,
    /// A job with a share that is not among `jobs`, since the queue was lost. Until it is, no job starts.
    #[serde(skip_serializing_if = "Option::is_none")]
    missing: Option<u64>,
}

/// Why the queue cannot be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Fault {
    /// It is in memory that this process does not see or may not use: it runs in a sandbox, in a container or as another user.
    Unreachable,
    Damaged,
}

impl Fault {
    fn of(error: &std::io::Error) -> Option<Self> {
        use std::io::ErrorKind::{FileTooLarge, InvalidData};
        if super::place::unreachable(error) {
            return Some(Self::Unreachable);
        }
        matches!(error.kind(), InvalidData | FileTooLarge).then_some(Self::Damaged)
    }
}

/// The most CPUs and the most memory a job has held, each at any time. None where the queue does not say: it keeps how
/// often a share changed, the first one and the last change. That is all of two changes, but not of more.
#[derive(Debug, Serialize)]
struct Most {
    #[serde(skip_serializing_if = "Option::is_none")]
    cpu: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    memory_mib: Option<u64>,
}

impl Most {
    fn of(row: &Row) -> Self {
        let grant = &row.grant;
        let held = grant.base.max(grant.charged(row.pending.as_ref()));
        let held = row.last_change.map_or(held, |change| held.max(change.from).max(change.to));
        let told = |can_change: bool| row.changes <= 2 || !can_change;
        Self { cpu: told(grant.live_cpu()).then_some(held.cpu), memory_mib: told(grant.backend.live_memory()).then_some(held.memory_mib) }
    }
}

/// A job the scheduler holds.
#[derive(Debug, Serialize)]
struct Live {
    ticket: u64,
    phase: Phase,
    #[serde(skip_serializing_if = "Option::is_none")]
    drone: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    session: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    harness: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    repo: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    dir: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    queued_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    started_ms: Option<u64>,
    /// The share as `borg schedule status` shows it: asked for by a waiting job, held by any other.
    #[serde(flatten)]
    share: Demand,
    /// What its command line or Borg's estimate asked for. Unknown of a job that was queued on the disk.
    #[serde(skip_serializing_if = "Option::is_none")]
    asked: Option<Demand>,
    /// The fewest CPUs and the least memory it has held: a share never falls below the first one ([`Grant::permits`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    smallest: Option<Demand>,
    #[serde(skip_serializing_if = "Option::is_none")]
    largest: Option<Most>,
    /// It runs on idle CPUs without a share of its own: its CPUs are none of `reserved`.
    borrows: bool,
    /// How long it ran like that before it got a share of its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    borrowed_ms: Option<u64>,
    /// It is in line for a share: to start, or for CPUs of its own while it borrows. Later jobs may have to wait for it.
    in_line: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    reserved: Option<Reserved>,
    /// Since the last look at this page's data, at most a minute ago. Only of a job whose command was started.
    #[serde(skip_serializing_if = "Option::is_none")]
    used: Option<Used>,
    /// The command ended, and what it left behind keeps the share. When it ended nobody wrote down.
    held_after_end: bool,
    /// How long this command usually takes with the CPUs the job was queued for, whatever it holds by now.
    #[serde(skip_serializing_if = "Option::is_none")]
    expected_ms: Option<u64>,
}

/// A job that ended, and what its drone is called now.
#[derive(Debug, Serialize)]
struct Finished {
    #[serde(flatten)]
    job: Record,
    #[serde(skip_serializing_if = "Option::is_none")]
    drone: Option<Name>,
}

#[derive(Debug, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
enum Past {
    Ok {
        /// The end of the oldest job in the file, whatever the range and whichever line it is on.
        since_ms: u64,
        /// Lines nobody can read: damaged, or of a later borg.
        skipped: u64,
        /// The newest ones, newest first.
        jobs: Vec<Finished>,
        /// Whether `jobs` leaves some of the range out, and how many.
        truncated: bool,
        omitted: usize,
        #[serde(flatten)]
        report: Box<Report>,
    },
    /// No job has ended here as far as this borg can tell.
    Empty {
        skipped: u64,
    },
    Unreadable,
}

/// The finished jobs as JSON of their own, which the next look may give again.
#[derive(Debug)]
enum Written {
    Ready(Arc<RawValue>),
    /// Writing it failed: whoever writes the overview gets the error.
    Not(Past),
}

impl Serialize for Written {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Ready(json) => json.as_ref().serialize(serializer),
            Self::Not(past) => past.serialize(serializer),
        }
    }
}

/// This machine's jobs at one time, ready to be written out as JSON.
#[derive(Debug, Serialize)]
pub struct Overview {
    #[serde(skip_serializing_if = "Option::is_none")]
    now_ms: Option<u64>,
    range: Range,
    scheduling: Setting,
    #[serde(skip_serializing_if = "Option::is_none")]
    capacity: Option<Pool>,
    /// The machine's load over the last minute.
    #[serde(skip_serializing_if = "Option::is_none")]
    load: Option<f64>,
    queue: Queue,
    history: Written,
}

/// The finished jobs, and what was said about them.
struct Shelf {
    ledger: Ledger,
    answers: Answers,
}

impl Shelf {
    /// The finished jobs of `range`, with those that are still `waiting` for the disk. `day` tells the day of a
    /// time by the machine's calendar.
    fn answer(&mut self, range: Range, waiting: &[Vec<u8>], reader: &Reader<'_>, day: impl Fn(u64) -> i64) -> Written {
        let Self { ledger, answers } = self;
        ledger.refresh();
        let waiting = ledger.missing(waiting);
        let labels = reader.labels().into_iter().map(|(session, label)| (session.to_owned(), label.as_str().into())).collect();
        answers.stand_on(Basis { version: ledger.version, waiting, labels });
        if let Some(json) = answers.find(range) {
            return Written::Ready(json);
        }
        let basis = answers.basis();
        let past = past(ledger, basis, range, day);
        let span = Span::of(range, ledger.records.iter().chain(&basis.waiting).map(|job| job.ms));
        match to_raw_value(&past).map(Arc::<RawValue>::from) {
            Ok(json) => {
                answers.keep(span, Arc::clone(&json));
                Written::Ready(json)
            }
            Err(_) => Written::Not(past),
        }
    }
}

/// The scheduler of one user, looked at again and again.
pub struct Monitor {
    home: Option<PathBuf>,
    past: Mutex<Shelf>,
    watch: Mutex<Watch>,
}

impl Default for Monitor {
    /// The scheduler of this process's user (`HOME`).
    fn default() -> Self {
        Self::new(std::env::var_os("HOME").filter(|home| !home.is_empty()).map(PathBuf::from))
    }
}

impl Monitor {
    /// The scheduler of the user whose home is `home`. Without one nothing is readable.
    #[must_use]
    pub fn new(home: Option<PathBuf>) -> Self {
        let journal = home.as_deref().map(|home| store::journal(&store::directory_in(home)));
        Self { home, past: Mutex::new(Shelf { ledger: Ledger::at(journal), answers: Answers::default() }), watch: Mutex::default() }
    }

    /// The files an overview is made of, but for the scheduler's measurements, which change with these.
    #[must_use]
    pub fn files(&self) -> Vec<PathBuf> {
        let Some(home) = &self.home else { return Vec::new() };
        let mut files = vec![store::journal(&store::directory_in(home)), evolution::path_in(home)];
        files.extend(Store::of(home).iter().flat_map(|store| store.watched().into_iter().chain(store.shelves().into_iter().flatten())));
        files
    }

    /// The machine now, and the jobs that ended in `range`, named after `drones`.
    pub fn overview<'a>(&self, range: Range, drones: impl IntoIterator<Item = &'a Drone>) -> Overview {
        let reader = Reader::new(drones);
        let policy = self.home.as_deref().and_then(|home| evolution::load_from(&evolution::path_in(home)).ok());
        let limits = policy.and_then(|policy| platform::limits(&policy, 0).ok());
        let clock = Clock::read();
        Overview {
            now_ms: clock.map(|clock| clock.wall),
            range,
            scheduling: setting(policy),
            capacity: limits.map(Pool::from),
            load: platform::load(),
            queue: self.queue(&reader, limits.map(|limits| limits.capacity), clock),
            history: self.finished(range, &reader),
        }
    }

    fn queue(&self, reader: &Reader<'_>, capacity: Option<Capacity>, clock: Option<Clock>) -> Queue {
        let Some(store) = self.home.as_deref().and_then(|home| Store::of(home).ok()) else {
            return Queue::Unreadable { reason: None };
        };
        let begun = Instant::now();
        let (rows, missing) = match store.visible_queue() {
            Ok(queue) => (queue.rows, queue.absent),
            Err(e) => return Queue::Unreadable { reason: Fault::of(&e) },
        };
        // What a panic left is a whole look or none.
        let used = self.watch.lock().unwrap_or_else(PoisonError::into_inner).look(begun, &rows);
        let measured = if rows.is_empty() { None } else { History::load(&store).ok() };
        let live =
            |row: &Row| Live { used: used.jobs.get(&row.ticket).copied(), ..live(row, reader.details(row), clock, usual(row, measured.as_ref(), capacity)) };
        let jobs = rows.iter().map(live).collect();
        let all = snapshot(&rows);
        let (cpu, memory_mib) = all.reserved();
        Queue::Ok(Box::new(Held { reserved: Reserved { cpu, cpu_ids: all.reserved_ids(), memory_mib }, lent: all.lent(), used: used.total, jobs, missing }))
    }

    /// The finished jobs whose lines wait for the disk. To be read before the file (late.rs).
    fn waiting(&self) -> Vec<Vec<u8>> {
        self.home.as_deref().and_then(|home| Store::of(home).ok()).map(|store| late::lines(&store)).unwrap_or_default()
    }

    fn finished(&self, range: Range, reader: &Reader<'_>) -> Written {
        // Before the file: a line is on its way from here to there.
        let waiting = self.waiting();
        self.shelf().answer(range, &waiting, reader, |ms| crate::clock::local_day(i64::try_from(ms).unwrap_or(i64::MAX)))
    }

    /// One reader at a time brings the finished jobs up to date. After a panic they are read afresh.
    fn shelf(&self) -> MutexGuard<'_, Shelf> {
        self.past.lock().unwrap_or_else(|broken| {
            self.past.clear_poison();
            let mut shelf = broken.into_inner();
            shelf.ledger.forget();
            shelf
        })
    }
}

fn setting(policy: Option<Policy>) -> Setting {
    match policy.map(|policy| policy.features.scheduling) {
        Some(true) => Setting::On,
        Some(false) => Setting::Off,
        None => Setting::Unreadable,
    }
}

/// The wall clock and the clock of process starts, read together.
#[derive(Clone, Copy)]
struct Clock {
    wall: u64,
    births: BirthClock,
}

impl Clock {
    fn read() -> Option<Self> {
        Some(Self { wall: journal::wall_ms().ok()?, births: BirthClock::read().ok()? })
    }

    fn at(self, birth: u64) -> u64 {
        self.wall.saturating_sub(self.births.since_ms(birth))
    }
}

/// What `borg schedule estimate` expects of the job's command with the CPUs it was queued for: those are what
/// the earlier runs are sorted by, and a share that changes on the way has no usual time of its own.
fn usual(row: &Row, measured: Option<&History>, capacity: Option<Capacity>) -> Option<u64> {
    let hints = Hints { cpu: Some(row.request.cpu), placement: true, ..Hints::default() };
    model::estimate_in_context(measured?.profile(&row.profile)?, capacity?, hints, true).ok()?.expected_ms
}

fn live(row: &Row, details: Details, clock: Option<Clock>, expected_ms: Option<u64>) -> Live {
    let charged = row.charged();
    let holds = row.phase != Phase::Waiting;
    Live {
        ticket: row.ticket,
        phase: row.phase,
        repo: details.dir.as_deref().and_then(journal::repo),
        dir: details.dir_name(),
        drone: details.drone,
        // The variable may hold anything: only an id gets out.
        session: details.session.filter(|id| journal::session(id).is_some()),
        harness: details.harness,
        label: row.label.clone(),
        command: details.command,
        queued_ms: clock.map(|clock| clock.at(row.owner.birth)),
        started_ms: clock.zip(row.child).map(|(clock, child)| clock.at(child.birth)),
        share: view::demand(row),
        asked: row.asked,
        smallest: holds.then_some(row.grant.base),
        largest: holds.then(|| Most::of(row)),
        borrows: row.lend.borrows(),
        borrowed_ms: row.borrowed_ms,
        in_line: row.in_line(),
        reserved: holds.then(|| Reserved { cpu: charged.cpu, cpu_ids: row.charged_ids(), memory_mib: Some(charged.memory_mib) }),
        used: None,
        held_after_end: row.child.is_some_and(|child| !child.alive()),
        expected_ms,
    }
}

/// A job belongs to the time it left its line: the end of all of it, when its share was given back.
fn past(ledger: &Ledger, Basis { waiting, labels, .. }: &Basis, range: Range, day: impl Fn(u64) -> i64) -> Past {
    if ledger.kept == Kept::Unreadable {
        return Past::Unreadable;
    }
    // Not the first line: a clock that was ahead, then set back, wrote a later time before it.
    let Some(since_ms) = ledger.records.iter().chain(waiting).map(|job| job.ms).min() else { return Past::Empty { skipped: ledger.skipped } };
    let mut found: Vec<&Record> = waiting.iter().rev().chain(ledger.records.iter().rev()).filter(|job| range.holds(job.ms)).collect();
    // Nearly sorted already: only a clock that was set back wrote them in another order.
    found.sort_by_key(|job| std::cmp::Reverse(job.ms));
    let drone = |job: &Record| labels.get(job.session.as_ref()?.as_str()).cloned();
    let omitted = found.len().saturating_sub(LISTED);
    Past::Ok {
        since_ms,
        skipped: ledger.skipped,
        jobs: found.iter().take(LISTED).map(|&job| Finished { drone: drone(job), job: job.clone() }).collect(),
        truncated: omitted > 0,
        omitted,
        report: Box::new(Report::of(&found, labels, day)),
    }
}
