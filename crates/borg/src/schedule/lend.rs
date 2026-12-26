//! Reserved CPUs that their jobs leave idle, for a job that would only wait for CPUs. It starts as a borrower: it
//! reserves its memory like any job and no CPU. The kernel gives it only what no owner wants at that moment
//! (leaf/linux/scope.rs), so a reservation stays a promise: its owner has all its CPUs whenever it wants them.
//!
//! Caches and cores are shared, so the owners get slower all the same: [`chosen`] switches it off.
//!
//! **When.** The waiter decides for itself, from what it measured while it waited ([`WINDOW`]): how long the CPUs jobs may
//! run on were idle, whoever used them otherwise, and how long the jobs waited for CPUs. A job younger than the window
//! counts as if it used its whole share, and the CPUs nobody may reserve do not count at all: where all can be reserved,
//! nothing is lent. What is left has to be half of what the waiter asks for. One borrower starts at a time, and the
//! next only when the window lies after that start. Whatever is not known means no.
//!
//! **The line.** A borrower stays in line for CPUs of its own by its ticket, like a job that waits: at most two later ones
//! that need fewer may pass it (queue.rs). It never stands in the way of an earlier one: it has no CPU that one could
//! wait for, and it only takes memory that is free beside what all earlier ones need. If it can never have its share, or
//! cannot take the one it is offered, it leaves the line and runs on as it is, or it would hold up the later ones.
//!
//! **How many CPUs it is told** (`BORG_SCHEDULE_CPU`): as many as it asked for. Programs choose their number of workers
//! once, and most borrowers get their share later. Until then the workers too many wait and cost next to nothing.
//!
//! **Owners elsewhere.** The scope gives way to everything below the user's service manager. A job outside of that, as in
//! the scope of a login by ssh, is not protected by it: while there is one, no borrower starts, and one that runs
//! keeps off its CPUs ([`Loan::open`]). If it may use no others it stands still (`Pace::Barely`). Other programs of the
//! user outside of the service manager are its equals, which nobody but root could change.

use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

use super::leaf::{Leaf, Manager, Pace, Scope};
use super::platform::{self, BirthClock};
use super::protocol::Idle;
use super::{CpuSet, Lend, Limits, Phase, Row, queue, run};

#[cfg(all(test, target_os = "linux"))]
mod tests;

/// Method: the time over which CPUs have to be idle: six samples, longer than the pause between two steps of a build.
const WINDOW: Duration = Duration::from_secs(3);
/// Baseline: a borrower starts if this part of the CPUs it asks for was idle. With less it would mostly wait, and
/// hold memory for that.
const WORTH: u64 = 2;
/// Baseline: a job that waited for a CPU for more of the time than this.
const PRESSED_PCT: u64 = 50;

/// Derived: a CPU in thousandths.
const CPU: u64 = 1000;

/// The CPU time a job had used and waited, in microseconds. None if it could not be read.
type Strain = Option<(u64, u64)>;

#[derive(Debug)]
struct Point {
    at: Instant,
    idle_us: u64,
    jobs: BTreeMap<u64, Strain>,
}

/// What a waiter knows about the CPUs of others.
#[derive(Debug)]
pub(super) struct Lender {
    manager: Manager,
    /// Looks again whether anything may be lent here: [`Manager::find`].
    find: fn() -> Option<Manager>,
    /// Made when it is needed for the first time, and kept until the job starts.
    scope: Option<Scope>,
    allowed: CpuSet,
    /// The newest one that is a window old, and all since.
    points: VecDeque<Point>,
}

/// What a window showed.
#[derive(Debug, Default)]
struct Seen {
    /// Thousandths of a CPU.
    idle: u64,
    /// By ticket the part of the time some process of the job waited for a CPU, in percent. None if it is not known.
    waited: BTreeMap<u64, Option<u64>>,
}

/// On unless `BORG_LEND=off`. More work gets done and jobs wait less, for which those that lend their CPUs get somewhat
/// slower (docs/commands.md, "What borrowing brings").
pub(super) fn chosen() -> bool {
    std::env::var_os("BORG_LEND").is_none_or(|value| value != "off")
}

/// Whether a job of this process could borrow here at all.
pub(super) fn possible() -> bool {
    Manager::find().is_some()
}

impl Lender {
    /// None where nothing can be lent.
    pub fn new() -> Option<Self> {
        Some(Self { manager: Manager::find()?, find: Manager::find, scope: None, allowed: CpuSet::default(), points: VecDeque::new() })
    }

    /// Takes one reading, at most two a tick.
    pub fn look(&mut self, rows: &[Row], allowed: CpuSet) {
        let now = Instant::now();
        if self.allowed != allowed {
            self.allowed = allowed;
            self.points.clear();
        }
        if self.points.back().is_some_and(|last| now.duration_since(last.at) < run::TICK / 2) {
            return;
        }
        let Ok(idle_us) = platform::idle_us(&allowed) else { return self.points.clear() };
        let started = rows.iter().filter(|row| row.child.is_some());
        let jobs = started.map(|row| (row.ticket, Leaf::open(row).ok().and_then(|leaf| leaf.strain()))).collect();
        self.points.push_back(Point { at: now, idle_us, jobs });
        while self.points.get(1).is_some_and(|next| now.duration_since(next.at) >= WINDOW) {
            self.points.pop_front();
        }
    }

    fn seen(&self) -> Option<Seen> {
        let (first, last) = (self.points.front()?, self.points.back()?);
        let time = last.at.duration_since(first.at);
        if time < WINDOW {
            return None;
        }
        let us = u64::try_from(time.as_micros()).ok()?;
        let waited = |(ticket, now): (&u64, &Strain)| {
            let before = first.jobs.get(ticket).copied().flatten();
            let waited = now.zip(before).and_then(|(now, before)| now.1.checked_sub(before.1));
            (*ticket, waited.map(|waited| waited.saturating_mul(100) / us))
        };
        Some(Seen { idle: last.idle_us.checked_sub(first.idle_us)?.saturating_mul(CPU) / us, waited: last.jobs.iter().map(waited).collect() })
    }

    /// What is known about the job `ticket`, which waits in `rows` with these limits.
    pub fn weigh(&self, rows: &[Row], limits: &Limits, ticket: u64) -> Idle {
        let births = BirthClock::read().ok();
        let age = |row: &Row| births.zip(row.child).map(|(clock, child)| Duration::from_millis(clock.since_ms(child.birth)));
        let known = !elsewhere(rows, &self.manager).any(|_| true);
        weigh(self.seen().filter(|_| known).as_ref(), rows, limits, ticket, |row| age(row).is_none_or(|age| age < WINDOW))
    }

    /// Whether borg still runs below the limits it had when it began to wait. A new one would not hold for the scope.
    pub fn may(&self) -> bool {
        (self.find)().as_ref() == Some(&self.manager)
    }

    /// Asks the service manager for the scope, without any lock. False if it does not make one.
    pub fn make_scope(&mut self, ticket: u64) -> bool {
        self.scope = Scope::make(&self.manager, ticket);
        self.scope.is_some()
    }

    /// For the job that starts now. None if there is no scope yet: it takes too long to make one under the queue's lock.
    pub fn loan(&mut self) -> Option<Loan> {
        let scope = self.scope.take()?;
        Some(Loan { scope, manager: self.manager.clone(), pace: Pace::Idle, mask: self.allowed })
    }
}

/// The jobs that hold CPUs where no borrower gives way to them.
fn elsewhere<'a>(rows: &'a [Row], manager: &'a Manager) -> impl Iterator<Item = &'a Row> {
    rows.iter().filter(|row| row.phase != Phase::Waiting && !row.lend.borrows() && !row.leaf.as_ref().is_some_and(|leaf| manager.holds(leaf)))
}

/// `young` jobs started within the window.
fn weigh(seen: Option<&Seen>, rows: &[Row], limits: &Limits, ticket: u64, young: impl Fn(&Row) -> bool) -> Idle {
    let Some(own) = rows.iter().find(|row| row.ticket == ticket) else {
        return Idle { memory: false, cpus: false, calm: false, seen: false };
    };
    let pool = queue::pool(rows, limits);
    let before = || rows.iter().filter(|row| row.phase == Phase::Waiting && row.ticket < ticket);
    let line = memory_before(rows, ticket).and_then(|line| line.checked_add(own.request.memory_mib));
    let idle = seen.map_or(0, |seen| unused(seen, rows, limits, &young));
    let enough = |row: &Row| idle >= CPU.max(u64::from(row.request.cpu) * CPU / WORTH);
    Idle {
        memory: line.is_some_and(|line| line <= pool.spare.memory_mib),
        cpus: !pool.over_budget && enough(own) && !before().any(|row| row.lend == Lend::May && enough(row)),
        calm: seen.is_some_and(|seen| calm(seen, rows, &young)),
        seen: !rows.iter().any(|row| row.lend.borrows() && young(row)),
    }
}

/// What everybody waits for who is before `ticket` in line. None for a sum no counter holds.
pub(super) fn memory_before(rows: &[Row], ticket: u64) -> Option<u64> {
    let before = rows.iter().filter(|row| row.phase == Phase::Waiting && row.ticket < ticket);
    before.map(|row| row.request.memory_mib).try_fold(0, u64::checked_add)
}

/// The CPUs that were idle and may be used, in thousandths. None are if every CPU can be reserved.
fn unused(seen: &Seen, rows: &[Row], limits: &Limits, young: &impl Fn(&Row) -> bool) -> u64 {
    let kept = limits.allowed.len().saturating_sub(limits.capacity.cpu);
    if kept == 0 {
        return 0;
    }
    let promised = rows.iter().filter(|row| row.phase != Phase::Waiting && young(row)).map(|row| u64::from(row.charged().cpu)).sum::<u64>();
    seen.idle.saturating_sub((u64::from(kept) + promised) * CPU)
}

/// Whether every job older than the window is known to have waited little.
fn calm(seen: &Seen, rows: &[Row], young: &impl Fn(&Row) -> bool) -> bool {
    let waited = |row: &Row| seen.waited.get(&row.ticket).copied().flatten();
    rows.iter().filter(|row| row.phase != Phase::Waiting && !young(row)).all(|row| waited(row).is_some_and(|pct| pct < PRESSED_PCT))
}

/// How a job runs that started as a borrower.
#[derive(Debug)]
pub(super) struct Loan {
    pub scope: Scope,
    manager: Manager,
    pub pace: Pace,
    /// The CPUs its processes may use now.
    pub mask: CpuSet,
}

impl Loan {
    /// Until it gets a share of its own.
    pub fn borrows(&self) -> bool {
        self.pace != Pace::Share
    }

    /// The CPUs of `allowed` it may use beside `rows`. Maybe none: then it has to stand still where it is.
    pub fn open(&self, rows: &[Row], allowed: CpuSet) -> CpuSet {
        open(rows, allowed, &self.manager)
    }
}

fn open(rows: &[Row], allowed: CpuSet, manager: &Manager) -> CpuSet {
    elsewhere(rows, manager).fold(allowed, |open, row| open.difference(&row.charged_ids()))
}
