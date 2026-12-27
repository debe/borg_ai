//! The gated child's resource lifetime. Sampling and the two-phase control protocol run on the
//! wrapper thread. No kernel measurement, history error or diagnostic may replace the child status.

use std::fs::File;
use std::io;
use std::time::{Duration, Instant};

use super::admit::{Promote, Turn};
use super::gauge::{Gauge, Span, Usage};
use super::io::Tracker;
use super::journal::{Ending, Trail};
use super::leaf::{Leaf, Pace};
use super::lend::Loan;
use super::protocol::{self, Ended, Go, Ready};
use super::reconcile::{self, Controller, Tick};
use super::store::{Event as QueueEvent, Queue, Wait};
use super::{
    Award, Backend, Change, Counters, CpuSet, Demand, Grant, LeafId, Lease, Limits, Observation, Phase, Process, Quality, Row, Spec, Stability, platform,
    queue, report, run, store,
};
use crate::evolution::Guard;

pub(super) fn execute(lease: &Lease<'_>, mut award: Award, spec: &Spec<'_>, trail: &Trail) -> io::Result<(i32, Option<Observation>)> {
    let ticket = lease.ticket();
    let initial = award.grant.base;
    // Outlives the job below: undone only after its group was removed.
    #[cfg(target_os = "linux")]
    let _nest = if award.loan.is_some() { None } else { super::leaf::Nest::enter()? };
    let mut job = Job {
        lease,
        trail,
        controller: Controller::new(&award.grant),
        soft_limit: award.soft_limit,
        loan: award.loan.take(),
        admitted: Admitted { total: award.capacity.total(), shared_cpu: award.shared_cpu },
        child: None,
        leaf: None,
        tracker: None,
        #[cfg(target_os = "linux")]
        comparison: None,
        trace: Trace::new(&award, spec.hints.shared_daemon),
        placed: Counters::default(),
        gauge: None,
        started: Instant::now(),
        reported_error: false,
    };
    let result = match run::execute(spec.argv, ticket, initial, &mut job) {
        Err(e) if NotLent::is(&e) => {
            job.step_back()?;
            return Err(e);
        }
        ended => ended,
    };
    let feedback = result.as_ref().ok().filter(|e| e.launched && !e.cancelled).map(|exit| job.feedback(exit));
    if let Ok(exit) = &result {
        trail.ending(job.ending(exit, feedback.as_ref()));
    }
    let settled = job.cleanup(result.is_ok());
    // It ran slower than on a share of its own, or on more CPUs than it reserved: no time to compare with.
    let feedback = feedback.filter(|_| job.loan.is_none()).and_then(|sample| {
        let qualified = qualify(ticket, sample, job.controller.whole(), settled);
        qualified.inspect_err(|e| report(format_args!("J{ticket} feedback unqualified: {e}"))).ok()
    });
    let exit = result?;
    report(format_args!("J{ticket} finished status={} wall_ms={}", exit.status, exit.wall_ms));
    Ok((exit.status, feedback))
}

/// History v1 already ranks evidence: only `Quality::Cgroup` can lower the memory floor, for every
/// later scan and for an older Borg too. A peak that may miss workers must not claim that rank.
fn qualify(ticket: u64, mut sample: Observation, whole: bool, settled: bool) -> io::Result<Observation> {
    let (counted, stable) = (sample.quality == Quality::Cgroup, sample.stability == Stability::Stable);
    let lesson = protocol::feedback(ticket, Ended { whole, settled, counted, stable })?;
    if counted && !lesson.memory {
        sample.quality = Quality::Rusage;
    }
    if !lesson.width {
        sample.stability.invalidate();
    }
    Ok(sample)
}

/// The limits this job was admitted under.
struct Admitted {
    total: Demand,
    shared_cpu: u32,
}

impl Admitted {
    /// Admission charged this job. A neighbour's resize, or its later grant under wider limits of its
    /// own, takes nothing back. Only smaller limits or a neighbour outside its own charge do.
    fn keeps(&self, grant: &Grant, limits: &Limits, rows: &[Row]) -> bool {
        let private = limits.private.unwrap_or(limits.capacity).total();
        // A borrower has none.
        let placed = grant.cpu_ids.is_empty() || limits.allowed.covers(&grant.cpu_ids);
        let own = grant.current.fits(private) && placed;
        let now = limits.capacity;
        let over = queue::snapshot(rows).excess(limits);
        let cut = over.local && now.cpu < self.total.cpu
            || over.shared && limits.shared_cpu < self.shared_cpu
            || over.memory && now.memory_mib < self.total.memory_mib;
        own && !cut && !rows.iter().any(|row| row.escaped)
    }
}

struct Job<'a> {
    lease: &'a Lease<'a>,
    trail: &'a Trail,
    controller: Controller,
    /// Whether the memory of the grant may throttle the job (`Award::soft_limit`).
    soft_limit: bool,
    /// For a job that started as a borrower, to its end.
    loan: Option<Loan>,
    admitted: Admitted,
    child: Option<Process>,
    leaf: Option<Leaf>,
    tracker: Option<Tracker>,
    #[cfg(target_os = "linux")]
    comparison: Option<platform::Comparison>,
    trace: Trace,
    /// The counters as the job was placed, and what it used since it started.
    placed: Counters,
    gauge: Option<Gauge>,
    started: Instant,
    reported_error: bool,
}

struct Pin<'a> {
    lease: &'a Lease<'a>,
    id: &'a LeafId,
}

impl QueueEvent for Pin<'_> {
    type Output = ();

    fn react(self, q: &mut Queue) -> io::Result<((), bool)> {
        let row = q.owned(self.lease.ticket(), self.lease.owner())?;
        if row.phase != Phase::Starting || row.leaf.is_some() {
            return Err(store::invalid("lost placement reservation"));
        }
        row.leaf = Some(self.id.clone());
        Ok(((), true))
    }
}

struct Placed<'a> {
    job: &'a Job<'a>,
    child: Process,
}

impl QueueEvent for Placed<'_> {
    type Output = ();

    fn react(self, q: &mut Queue) -> io::Result<((), bool)> {
        let lease = self.job.lease;
        let grant = &self.job.controller.grant;
        let row = q.owned(lease.ticket(), lease.owner())?;
        if row.phase != Phase::Starting || row.grant.cpu_ids != grant.cpu_ids {
            return Err(store::invalid("lost starting reservation"));
        }
        row.child = Some(self.child);
        if self.job.leaf.is_none() {
            row.leaf = None;
        }
        row.phase = Phase::Running;
        row.grant.backend = grant.backend;
        Ok(((), true))
    }
}

struct Launch<'a, 'e> {
    job: &'a Job<'a>,
    child: Process,
    watched: bool,
    fence: &'e Guard,
}

impl<'e> QueueEvent for Launch<'_, 'e> {
    type Output = Option<Go<'e>>;

    fn react(self, q: &mut Queue) -> io::Result<(Self::Output, bool)> {
        let lease = self.job.lease;
        let grant = &self.job.controller.grant;
        let leaf = self.job.leaf.as_ref();
        let row = q.owned(lease.ticket(), lease.owner())?;
        if row.phase != Phase::Running || row.child != Some(self.child) || &row.grant != grant || row.leaf.as_ref() != leaf.and_then(Leaf::recorded) {
            return Err(store::invalid("lost launch identity"));
        }
        let limits = super::limits_for(0, leaf)?;
        let mut dirty = false;
        // Look at every neighbour now. An escape seen here is published together with the answer.
        super::leaf::peers_hold(&mut q.rows, Some(lease.ticket()), leaf, &mut dirty);
        #[cfg(target_os = "linux")]
        let placed = super::leaf::ready(leaf, self.child, grant);
        #[cfg(target_os = "macos")]
        let placed = self.child.alive();
        let room = self.job.admitted.keeps(grant, &limits, &q.rows);
        let ready = Ready { placed, room, supervised: self.watched && self.child.alive() && run::cancelled().is_none() };
        let row = q.owned(lease.ticket(), lease.owner())?;
        Ok((protocol::launch(self.fence, row, self.child, ready)?, dirty))
    }
}

impl Job<'_> {
    fn place(&mut self, child: Process, offered: Option<LeafId>) -> io::Result<(Backend, Option<File>)> {
        if self.loan.is_some() {
            return self.place_borrower(child, offered);
        }
        self.claim(offered, 0)?;
        if let Some(leaf) = &mut self.leaf {
            if let Some(killer) = leaf.killer()? {
                let tracker = Tracker::new(leaf);
                if let Some(backend) = leaf.place(child, &self.controller.grant, self.soft_limit)? {
                    self.tracker = Some(tracker);
                    return Ok((backend, Some(killer)));
                }
            }
            leaf.remove()?;
            self.leaf = None;
        }
        let backend = platform::pin(child.pid, &self.controller.grant.cpu_ids)?;
        #[cfg(target_os = "macos")]
        {
            self.leaf = Some(Leaf::of(self.lease.owner(), child));
        }
        Ok((backend, None))
    }

    /// Persists the recovery identity before any task moves. Only this fresh, empty leaf can supply a zero baseline for
    /// devices that first appear after exec.
    fn claim(&mut self, offered: Option<LeafId>, beside: u32) -> io::Result<()> {
        self.leaf = offered.map(|id| Leaf::claim(self.lease.owner(), self.lease.ticket(), id, beside)).transpose()?;
        if let Some(leaf) = &self.leaf {
            #[cfg(all(borg_scheduler_test, target_os = "linux"))]
            super::barriers::at("pinning")?;
            self.lease.submit(Wait::Launch, Pin { lease: self.lease, id: leaf.id() })?;
        }
        Ok(())
    }

    /// Without a group of its own nobody could give a borrower its CPUs later.
    fn place_borrower(&mut self, child: Process, offered: Option<LeafId>) -> io::Result<(Backend, Option<File>)> {
        let beside = self.loan.as_ref().map_or(0, |loan| loan.scope.guard());
        self.claim(offered, beside)?;
        let Some(leaf) = &mut self.leaf else { return Err(NotLent(store::invalid("it has no group of its own")).into()) };
        let (tracker, killer) = (Tracker::new(leaf), leaf.killer()?);
        leaf.lodge(child)?;
        self.tracker = Some(tracker);
        Ok((Backend::Advisory, killer))
    }

    /// Reads the counters, all absent without a cgroup, and gives them to the gauge. On macOS there is only the CPU time,
    /// every second.
    fn counters(&mut self, take: fn(&mut Gauge, Span, u32, &Counters)) -> Counters {
        let begun = self.started.elapsed();
        let counters = self.leaf.as_mut().map_or_else(Counters::default, Leaf::sample);
        if let Some(gauge) = &mut self.gauge {
            take(gauge, Span { begun, done: self.started.elapsed() }, self.controller.grant.current.cpu, &counters);
        }
        #[cfg(target_os = "macos")]
        self.look_at_processes();
        counters
    }

    fn sample(&mut self) -> Counters {
        let mut counters = self.counters(Gauge::read);
        let grant = &self.controller.grant;
        if grant.current.memory_mib > grant.base.memory_mib {
            // Without resettable peak evidence the lifetime peak is a conservative bound.
            counters.interval_peak_bytes = self.leaf.as_mut().and_then(Leaf::interval_peak).or(counters.peak_bytes);
        }
        self.trace.reading(counters, &self.controller);
        counters
    }

    /// Each look at the processes finds all of it at once. One from before the start has no gauge to go to.
    #[cfg(target_os = "macos")]
    fn look_at_processes(&mut self) {
        let Some(leaf) = &mut self.leaf else { return };
        let (seen, whole) = (leaf.seen(), leaf.whole());
        if let Some((gauge, seen)) = self.gauge.as_mut().zip(seen) {
            let now = self.started.elapsed();
            gauge.memory(now, seen.memory);
            gauge.names(now, seen.client);
        }
        if !whole {
            self.controller.strayed();
        }
    }

    #[cfg(target_os = "linux")]
    fn look_at_processes(&mut self) {
        let (Some(gauge), Some(leaf)) = (&mut self.gauge, &self.leaf) else { return };
        let now = self.started.elapsed();
        if gauge.wants_memory(now) {
            let bytes = leaf.resident_bytes(&mut gauge.share);
            gauge.memory(now, bytes);
        }
        if gauge.wants_names(now) {
            gauge.names(now, leaf.runs_client());
        }
    }

    #[cfg(target_os = "linux")]
    fn compare(&mut self, stalled: bool) {
        let (Some(context), Some(leaf)) = (&mut self.comparison, &self.leaf) else { return };
        let total = context.total(|name, buffer| leaf.read(name, buffer));
        compare_capacity(&mut self.trace.sample, total.ok());
        if self.trace.sample.stability != Stability::Stable || self.trace.sample.changes != 0 || stalled {
            self.comparison = None;
        }
    }

    fn feedback(&mut self, exit: &run::Exit) -> Observation {
        let counters = self.sample();
        let elapsed = self.started.elapsed();
        #[cfg(target_os = "linux")]
        self.compare(false);
        let ticket = self.lease.ticket();
        let mut observation = self.trace.finish(exit, &mut self.controller, counters, elapsed);
        if let (Some(leaf), Some(tracker)) = (&self.leaf, self.tracker.take()) {
            tracker.finish(leaf, ticket, &mut observation);
        } else {
            report(format_args!("J{ticket} I/O peak_dev_tps=unavailable stall_pct=unavailable accounted_requests=unavailable"));
        }
        #[cfg(target_os = "linux")]
        if self.comparison.is_some() {
            let grant = &self.controller.grant;
            if !self.leaf.as_ref().is_some_and(|leaf| leaf.coverage(grant, None) == super::leaf::Coverage::Exact) {
                observation.stability.invalidate();
            }
            compare_capacity(&mut observation, super::limits().ok().map(|caps| caps.capacity.total()));
        }
        observation
    }

    /// How the run ended, with what the command used if it ran: as measured for `feedback`, which a
    /// cancelled one does not give.
    fn ending(&mut self, exit: &run::Exit, feedback: Option<&Observation>) -> Ending {
        let cpu_ms = match feedback {
            Some(sample) => sample.cpu_ms,
            None if exit.launched => cpu_ms(&self.sample(), exit),
            None => None,
        };
        let gauge = self.gauge.take().filter(|_| exit.launched);
        // A client of a daemon waits while the work is done outside the job.
        let inside = self.controller.whole() && !self.trace.sample.shared_daemon;
        let usage = gauge.map_or_else(Usage::default, |gauge| gauge.finish(exit, inside));
        Ending { status: exit.status, launched: exit.launched, cancelled: exit.cancelled, cpu_ms, usage }
    }

    fn cleanup(&mut self, drained: bool) -> bool {
        self.vacated(drained) && self.lease.release()
    }

    /// After a loan that came to nothing, and before the command ran: the job is where it was, by its old ticket.
    ///
    /// # Errors
    /// It is not proven that nothing is left of it, or the queue could not be written. Then it ends.
    fn step_back(&mut self) -> io::Result<()> {
        if !self.vacated(false) {
            return Err(io::Error::other("could not leave the idle CPUs it did not get"));
        }
        // Its scope ends first.
        self.loan = None;
        self.lease.rejoin()
    }

    /// Whether nothing is left of the job. If not, whoever comes later recovers its share.
    fn vacated(&mut self, drained: bool) -> bool {
        if !drained && self.child.is_some_and(Process::group_alive) {
            self.lease.defer_recovery();
            return false;
        }
        if let Some(leaf) = &self.leaf
            && let Err(error) = leaf.remove()
        {
            report(format_args!("J{} leaf cleanup unconfirmed: {error}", self.lease.ticket()));
            self.lease.defer_recovery();
            return false;
        }
        true
    }

    /// The step of a borrower at every tick: keep its place behind everybody, or take a share of its own.
    fn borrow(&mut self, leader_live: bool) -> io::Result<()> {
        let (Some(loan), Some(leaf)) = (&mut self.loan, &self.leaf) else { return Ok(()) };
        // Also after the promotion, and after one whose publication failed.
        loan.scope.hold(loan.pace)?;
        if !loan.borrows() || !leader_live || run::cancelled().is_some() {
            return Ok(());
        }
        let ticket = self.lease.ticket();
        match turn(self.lease, loan, leaf)? {
            Turn::Promoted(grant) => {
                loan.pace = Pace::Share;
                self.controller.grant = grant;
                self.trail.borrowed(millis(self.started.elapsed()));
                report(format_args!("J{ticket} has a share of its own now: {} CPU", grant.current.cpu));
            }
            Turn::Stays(why) => report(format_args!("J{ticket} could not take a share of its own and goes on with idle CPUs: {why}")),
            Turn::Borrows(open) => stay_clear(loan, leaf, open)?,
        }
        Ok(())
    }

    fn changed(&mut self, change: Change) {
        self.trace.changed(change);
        self.trail.resized(change.to);
        let Change { revision, from, to, reason, elapsed_ms } = change;
        report(format_args!(
            "J{} revision {revision} {reason:?} at {elapsed_ms} ms: {} CPU {} MiB -> {} CPU {} MiB",
            self.lease.ticket(),
            from.cpu,
            from.memory_mib,
            to.cpu,
            to.memory_mib
        ));
    }
}

/// Keeps a borrower on the CPUs `open` to it. If there are none it cannot go anywhere, so it stands still.
fn stay_clear(loan: &mut Loan, leaf: &Leaf, open: CpuSet) -> io::Result<()> {
    loan.pace = if open.is_empty() { Pace::Barely } else { Pace::Idle };
    loan.scope.hold(loan.pace)?;
    if !open.is_empty() && open != loan.mask {
        leaf.confine(&open)?;
        loan.mask = open;
    }
    Ok(())
}

/// Asks whether it is the turn of a borrower. The queue, the threads and the weight change under one lock.
fn turn(lease: &Lease<'_>, loan: &mut Loan, leaf: &Leaf) -> io::Result<Turn> {
    let (_fence, locked) = lease.fenced(Wait::Admission(0))?;
    let take = |ids: &CpuSet| leaf.confine(ids).and_then(|()| loan.scope.hold(Pace::Share));
    let turn = locked.submit(Promote { lease, open: |rows: &[Row], allowed| loan.open(rows, allowed), take });
    if matches!(turn, Err(_) | Ok(Turn::Stays(_))) {
        // Whatever of a share the kernel took goes back at once. The next tick opens the other CPUs again.
        loan.mask = CpuSet::default();
        loan.scope.hold(loan.pace)?;
    }
    turn
}

/// A borrower that could not be put where it gives way to others. It has not started, and waits again.
#[derive(Debug, thiserror::Error)]
#[error("could not run on idle CPUs: {0}")]
pub(super) struct NotLent(#[source] io::Error);

impl From<NotLent> for io::Error {
    fn from(e: NotLent) -> Self {
        Self::other(e)
    }
}

impl NotLent {
    pub fn is(error: &io::Error) -> bool {
        error.get_ref().is_some_and(|inner| inner.is::<Self>())
    }
}

/// A queue that is busy now is asked again at the next tick.
fn busy(error: io::Error) -> io::Result<()> {
    if error.kind() == io::ErrorKind::TimedOut { Ok(()) } else { Err(error) }
}

fn millis(time: Duration) -> u64 {
    u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
}

impl run::Supervisor for Job<'_> {
    fn lodge(&mut self, child: u32) -> io::Result<u32> {
        let Some(loan) = &self.loan else { return Ok(0) };
        loan.scope.take_in(child).map_err(NotLent)?;
        Ok(loan.scope.guard())
    }

    fn prepare(&mut self, child: Process, offered: Option<LeafId>) -> io::Result<run::Hold> {
        self.child = Some(child);
        let (backend, killer) = self.place(child, offered)?;
        self.controller.grant.backend = backend;
        let grant = &self.controller.grant;
        #[cfg(all(borg_scheduler_test, target_os = "linux"))]
        super::barriers::at("placing")?;
        self.lease.submit(Wait::Launch, Placed { job: self, child })?;
        report(format_args!(
            "J{} running {} CPU {} MiB backend={}",
            self.lease.ticket(),
            grant.base.cpu,
            grant.base.memory_mib,
            serde_json::json!(grant.backend)
        ));
        #[cfg(target_os = "linux")]
        if backend.live_cpu() && !grant.fixed_cpu && !self.trace.sample.shared_daemon && self.trace.sample.stability == Stability::Stable {
            self.comparison = platform::Comparison::begin().ok();
            if self.comparison.is_none() {
                self.trace.sample.stability.invalidate();
            }
            self.compare(false);
        }
        self.placed = self.sample();
        self.controller.baseline(self.placed);
        Ok(run::Hold { killer, claim: self.lease.claim()? })
    }

    fn start<'e>(&mut self, child: Process, watched: bool, fence: &'e mut Option<Guard>) -> io::Result<(Instant, Go<'e>)> {
        #[cfg(all(borg_scheduler_test, target_os = "linux"))]
        super::barriers::at("launching")?;
        let (guard, locked) = self.lease.fenced(Wait::Launch)?;
        let fence = &*fence.insert(guard);
        let go = locked
            .submit(Launch { job: self, child, watched, fence })?
            .ok_or_else(|| io::Error::other("the job's placement, a neighbour's placement or the resource limits changed before launch"))?;
        self.started = Instant::now();
        self.gauge = Some(Gauge::start(&self.placed));
        #[cfg(target_os = "macos")]
        if let Some(leaf) = &mut self.leaf {
            leaf.begin();
        }
        if let Some(tracker) = &mut self.tracker {
            tracker.start(self.started);
        }
        Ok((self.started, go))
    }

    fn launched(&mut self) {
        self.trail.launched();
    }

    fn exited(&mut self, stopped: bool) {
        self.trail.exited(stopped);
        // What it and its children used in all is only there until it is waited for.
        #[cfg(target_os = "macos")]
        self.counters(Gauge::read);
        if self.loan.as_ref().is_some_and(Loan::borrows) {
            self.trail.borrowed(millis(self.started.elapsed()));
        }
    }

    fn tick(&mut self, leader_live: bool) {
        let counters = self.sample();
        let sampled = Instant::now();
        #[cfg(target_os = "linux")]
        self.look_at_processes();
        let stalled = self.tracker.as_mut().zip(self.leaf.as_ref()).and_then(|(tracker, leaf)| tracker.sample(leaf));
        #[cfg(target_os = "linux")]
        self.compare(stalled == Some(true));
        let Some(child) = self.child else { return };
        let tick = Tick { lease: self.lease, child, elapsed: sampled.duration_since(self.started), sampled, counters, stalled };
        // First of all: until its row is back in a lost queue, nobody else is given a share.
        let kept = self.lease.keep();
        let result = if let Err(e) = kept {
            Err(e)
        } else if leader_live && run::cancelled().is_none() {
            let old = self.controller.memory_threshold();
            let bracket = |before, after| self.trace.bracket(before, after, old);
            self.controller.tick(&tick, self.leaf.as_mut(), bracket)
        } else {
            self.controller.check_drain(&tick, self.leaf.as_ref(), leader_live).map(|()| None)
        };
        // No share that was ever borrowed changes afterwards, so no change gets lost here.
        let result = result.and_then(|change| self.borrow(leader_live).or_else(busy).map(|()| change));
        match result {
            Ok(change) => {
                self.reported_error = false;
                if let Some(change) = change {
                    self.changed(change);
                }
            }
            Err(e) => {
                self.controller.uncertain = true;
                if !std::mem::replace(&mut self.reported_error, true) {
                    report(format_args!("J{} control unconfirmed: {e}", self.lease.ticket()));
                }
            }
        }
    }

    fn draining(&mut self) {
        self.counters(Gauge::command_ended);
        if let Err(e) = reconcile::draining(self.lease, self.controller.escaped) {
            report(format_args!("J{} could not record that its command ended: {e}", self.lease.ticket()));
        }
    }

    fn empty(&self) -> bool {
        self.leaf.as_ref().is_none_or(Leaf::empty)
    }

    fn ask(&self, group: libc::pid_t, signal: libc::c_int) {
        if let Some(Err(e)) = self.leaf.as_ref().map(|leaf| leaf.ask(group, signal)) {
            report(format_args!("J{} could not ask all its processes to end: {e}", self.lease.ticket()));
        }
    }

    fn strayed(&mut self) {
        // Without a cgroup nothing says that its tree is empty.
        if self.leaf.as_ref().and_then(Leaf::recorded).is_some() {
            self.controller.strayed();
        }
    }
}

/// What a job used in all. A cgroup has counted everything. The processes of macOS may end unseen, but what the command and
/// the children it waited for used is known for sure.
fn cpu_ms(counters: &Counters, exit: &run::Exit) -> Option<u64> {
    let counted = counters.cpu_usage_us.map(|us| us / 1000);
    if cfg!(target_os = "macos") { counted.max(exit.cpu_ms) } else { counted.or(exit.cpu_ms) }
}

#[cfg(any(target_os = "linux", test))]
fn compare_capacity(sample: &mut Observation, total: Option<Demand>) {
    match total {
        Some(now) if now != sample.capacity.total() => sample.stability = Stability::CapacityChanged,
        Some(_) => {}
        None => sample.stability.invalidate(),
    }
}

/// A missing counter at the write boundary keeps the interval ambiguous until that individual
/// counter is readable again. Never replay its old value as a new event on a larger grant.
#[derive(Default)]
struct Event {
    previous: u64,
    crossed: bool,
}

impl Event {
    fn record(&mut self, counter: Option<u64>, threshold: Option<u64>, floor: &mut Option<u64>) -> bool {
        self.crossed |= threshold.is_none();
        let Some(now) = counter else { return false };
        let before = std::mem::replace(&mut self.previous, now);
        let ambiguous = std::mem::take(&mut self.crossed);
        if now > before && !ambiguous {
            *floor = (*floor).max(threshold);
        }
        now < before || (now > before && ambiguous)
    }
}

/// Lane time belongs to the last confirmed width. Pressure belongs to the threshold active when
/// the counter increased, not a later (possibly much larger) loan.
struct Trace {
    sample: Observation,
    high: Event,
    oom: Event,
    drifted: bool,
    at_ms: u64,
}

fn threshold_matches(counters: Counters, mib: u64) -> bool {
    counters.high_bytes.is_some_and(|actual| mib.checked_mul(platform::MIB) == Some(actual))
}

impl Trace {
    fn new(award: &Award, shared_daemon: bool) -> Self {
        let initial = award.grant.base;
        let sample = Observation {
            initial,
            maximum: initial,
            capacity: award.capacity,
            policy: award.policy,
            stability: award.stability,
            shared_daemon,
            ..Observation::default()
        };
        Self { sample, high: Event::default(), oom: Event::default(), drifted: false, at_ms: 0 }
    }

    /// The supervisor's published drift bit is from the previous pass. Bind the counters to
    /// this reading too, including on final sampling when there is no next control pass.
    fn reading(&mut self, counters: Counters, controller: &Controller) {
        let grant = &controller.grant;
        let drift = grant.backend.live_memory() && !threshold_matches(counters, grant.current.memory_mib);
        let previous = std::mem::replace(&mut self.drifted, drift);
        if drift {
            self.sample.stability.invalidate();
        }
        self.measure(counters, controller.memory_threshold().filter(|_| !drift && !previous));
    }

    fn bracket(&mut self, before: Counters, after: Counters, old: Option<u64>) {
        self.measure(before, old.filter(|&mib| !self.drifted && threshold_matches(before, mib)));
        // Even a successful write does not timestamp a simultaneous event. Preserve measured
        // peaks but do not assign such pressure to either threshold or count the run as clean.
        self.measure(after, None);
    }

    fn measure(&mut self, counters: Counters, threshold: Option<u64>) {
        let sample = &mut self.sample;
        // A fresh leaf starts at zero. A nested throttle is real pressure but does not
        // establish a floor at this leaf's (possibly much higher) memory.high setting.
        sample.caveats.memory_pressure |= counters.tree_high.is_some_and(|n| n > 0);
        sample.pressure_unknown |= self.high.record(counters.high, threshold, &mut sample.high_mib);
        sample.pressure_unknown |= self.oom.record(counters.oom, threshold, &mut sample.oom_mib);
        if let Some(bytes) = counters.peak_bytes.filter(|n| *n > 0) {
            sample.peak_mib = sample.peak_mib.max(Some(bytes.div_ceil(platform::MIB)));
        }
    }

    fn charge(&mut self, ms: u64, width: u32) {
        let lanes = ms.saturating_sub(self.at_ms).saturating_mul(u64::from(width));
        self.sample.lane_ms = self.sample.lane_ms.saturating_add(lanes);
        self.at_ms = ms;
    }

    fn changed(&mut self, change: Change) {
        self.charge(change.elapsed_ms, change.from.cpu);
        self.sample.maximum = self.sample.maximum.max(change.to);
        self.sample.changes = self.sample.changes.saturating_add(1);
    }

    fn finish(&mut self, exit: &run::Exit, controller: &mut Controller, counters: Counters, elapsed: Duration) -> Observation {
        // A job can exit between ticks. The last PSI interval still qualifies its outcome,
        // even though no resize decision may follow it.
        controller.observe(elapsed, counters, None);
        let grant = &controller.grant;
        self.charge(exit.wall_ms, grant.current.cpu);
        let mut sample = self.sample;
        sample.wall_ms = exit.wall_ms;
        sample.exit = exit.status;
        sample.caveats.timing_imprecise = !super::model::resolved_time(exit.last_live_ms, exit.wall_ms);
        sample.caveats.memory_pressure |= controller.memory_pressure;
        // A successful sched_setaffinity at launch only verifies the leader. Workers may change
        // their own masks, so only the effective tree cpuset is fixed-width CPU evidence.
        sample.placed = grant.backend.live_cpu();
        if controller.uncertain {
            sample.stability.invalidate();
        }
        sample.cpu_ms = cpu_ms(&counters, exit);
        sample.quality = if counters.peak_bytes.is_some_and(|n| n > 0) && counters.high.is_some() && counters.tree_high.is_some() && counters.oom.is_some() {
            Quality::Cgroup
        } else {
            sample.peak_mib = sample.peak_mib.max(exit.peak_mib);
            if exit.peak_mib.is_some() || exit.cpu_ms.is_some() { Quality::Rusage } else { Quality::Unknown }
        };
        sample
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::schedule::{Capacity, Grant, Hints, Reason, Strategy, model};

    fn award(backend: Backend) -> Award {
        let initial = Demand { cpu: 2, memory_mib: 3840 };
        let grant = Grant { base: initial, current: initial, backend, ..Grant::default() };
        Award {
            grant,
            capacity: Capacity { cpu: 4, memory_mib: 8192, available_mib: None },
            shared_cpu: 4,
            policy: Strategy::Baseline,
            stability: Stability::Stable,
            soft_limit: true,
            loan: None,
        }
    }

    /// Four lanes, one of them kept free, and a neighbour admitted later under wider limits of its own.
    #[test]
    fn only_smaller_limits_or_an_escape_take_back_an_admitted_start() {
        let grant = |cpu, ids: [u32; 2]| {
            let demand = Demand { cpu, memory_mib: 64 };
            Grant { base: demand, current: demand, cpu_ids: ids.into_iter().collect(), ..Grant::default() }
        };
        let running = |ticket, grant| Row { ticket, phase: Phase::Running, grant, ..Row::default() };
        let capacity = Capacity { cpu: 3, memory_mib: 512, available_mib: None };
        let limits = Limits { capacity, shared_cpu: 7, allowed: (0..4).collect(), private: None };
        let admitted = Admitted { total: capacity.total(), shared_cpu: 7 };
        let mine = grant(2, [0, 1]);
        let mut rows = [running(1, mine), running(2, grant(2, [2, 3]))];
        assert!(queue::pool(&rows, &limits).over_budget, "the neighbour's lanes count against this narrower mask");
        assert!(admitted.keeps(&mine, &limits, &rows));
        let smaller = Capacity { memory_mib: 100, ..capacity };
        for cut in [Limits { shared_cpu: 3, ..limits }, Limits { capacity: smaller, ..limits }] {
            assert!(!admitted.keeps(&mine, &cut, &rows));
            assert!(admitted.keeps(&mine, &cut, &rows[..1]), "what is left still covers this job alone");
        }
        let spare = Capacity { memory_mib: 200, ..capacity };
        assert!(admitted.keeps(&mine, &Limits { capacity: spare, ..limits }, &rows), "a cut above what is reserved, beside unrelated lanes");
        assert!(!admitted.keeps(&mine, &Limits { private: Some(Capacity { cpu: 1, ..capacity }), ..limits }, &rows));
        assert!(!admitted.keeps(&mine, &Limits { allowed: (1..4).collect(), ..limits }, &rows));
        rows[1].escaped = true;
        assert!(!admitted.keeps(&mine, &limits, &rows));
    }

    pub(in crate::schedule) fn completed(backend: Backend, counters: Counters) -> Observation {
        let award = award(backend);
        let mut trace = Trace::new(&award, false);
        let mut controller = Controller::new(&award.grant);
        trace.reading(counters, &controller);
        let exit = run::Exit { status: 0, launched: true, cancelled: false, wall_ms: 1000, last_live_ms: 950, cpu_ms: Some(900), peak_mib: Some(1) };
        trace.finish(&exit, &mut controller, counters, Duration::from_millis(exit.wall_ms))
    }

    fn fixed_width(cpu: u32, exit: &run::Exit, configure: impl FnOnce(&mut Controller)) -> Observation {
        let mut award = award(Backend::CgroupCpuset);
        award.grant.base.cpu = cpu;
        award.grant.current.cpu = cpu;
        let mut controller = Controller::new(&award.grant);
        configure(&mut controller);
        let counters = Counters {
            peak_bytes: Some(3500 * platform::MIB),
            high_bytes: Some(3840 * platform::MIB),
            tree_high: Some(0),
            high: Some(0),
            oom: Some(0),
            ..Counters::default()
        };
        let mut trace = Trace::new(&award, false);
        trace.reading(counters, &controller);
        trace.finish(exit, &mut controller, counters, Duration::from_millis(exit.wall_ms))
    }

    fn peak(mib: u64, whole: bool, settled: bool) -> Observation {
        let counters = Counters {
            peak_bytes: Some(mib * platform::MIB),
            high_bytes: Some(3840 * platform::MIB),
            tree_high: Some(0),
            high: Some(0),
            oom: Some(0),
            ..Counters::default()
        };
        qualify(7, completed(Backend::CgroupCpuset, counters), whole, settled).unwrap()
    }

    #[test]
    fn a_run_that_left_its_tree_can_raise_but_never_lower_the_memory_floor() {
        let floor = |samples: &[(Observation, usize)]| {
            let mut profile = model::Profile::default();
            for &(sample, count) in samples {
                (0..count).for_each(|_| model::observe(&mut profile, sample));
            }
            // As a later process, possibly an older Borg, reads it back.
            let wire = serde_json::to_string(&profile).unwrap();
            let profile: model::Profile = serde_json::from_str(&wire).unwrap();
            model::estimate(&profile, award(Backend::CgroupCpuset).capacity, Hints::default()).demand.memory_mib
        };
        let clean = peak(410, true, true);
        assert_eq!(floor(&[(clean, 5)]), 513);
        // Workers outside the cgroup leave a tiny, plausible peak behind.
        for escaped in [peak(3, false, true), peak(3, true, false), peak(3, false, false)] {
            assert_eq!(floor(&[(clean, 4), (escaped, 1)]), 1024, "the fifth run did not measure the whole job");
            let high = peak(3072, true, true);
            assert_eq!(floor(&[(clean, 5), (high, 1), (escaped, 20)]), 3840, "neither as the latest peak nor in the percentile");
        }
        assert_eq!(floor(&[(clean, 5), (peak(4000, false, true), 1)]), 5000);
    }

    #[test]
    fn a_changed_capacity_ends_the_comparison_but_keeps_a_whole_peak() {
        let mut sample = peak(410, true, true);
        sample.stability = Stability::CapacityChanged;
        let kept = qualify(7, sample, true, true).unwrap();
        assert_eq!((kept.quality, kept.stability), (Quality::Cgroup, Stability::CapacityChanged));
        let lost = qualify(7, sample, false, true).unwrap();
        assert_eq!((lost.quality, lost.stability), (Quality::Rusage, Stability::CapacityChanged));
    }

    #[test]
    fn launch_affinity_alone_cannot_train_a_width_even_when_the_leader_stays_put() {
        for backend in [Backend::Affinity, Backend::CgroupAffinity, Backend::Cgroup, Backend::Advisory, Backend::Cpuset, Backend::CgroupCpuset] {
            let counters = Counters {
                tree_high: Some(0),
                high: Some(0),
                oom: Some(0),
                peak_bytes: Some(3072 * platform::MIB),
                high_bytes: Some(3840 * platform::MIB),
                ..Counters::default()
            };
            let result = completed(backend, counters);
            let mut profile = model::Profile::default();
            model::observe(&mut profile, result);
            let forecast = model::estimate(&profile, result.capacity, Hints { placement: true, ..Hints::default() });
            assert_eq!(forecast.expected_ms, matches!(backend, Backend::Cpuset | Backend::CgroupCpuset).then_some(1000));
            assert_eq!(forecast.demand.memory_mib, 3840);
        }
    }

    #[test]
    fn an_in_run_quota_drop_breaks_the_context_even_when_restored_at_exit() {
        let stable = completed(Backend::CgroupCpuset, Counters { high_bytes: Some(3840 * platform::MIB), ..Counters::default() });
        let mut profile = model::Profile::default();
        let hints = Hints { placement: true, ..Hints::default() };
        model::observe(&mut profile, stable);
        assert_eq!(model::estimate(&profile, stable.capacity, hints).expected_ms, Some(1000));
        let mut slowed = Observation { wall_ms: 6000, peak_mib: Some(3072), ..stable };
        compare_capacity(&mut slowed, Some(Demand { cpu: 1, ..stable.capacity.total() }));
        compare_capacity(&mut slowed, Some(stable.capacity.total()));
        compare_capacity(&mut slowed, None);
        model::observe(&mut profile, slowed);
        let forecast = model::estimate(&profile, stable.capacity, hints);
        assert_eq!(forecast.expected_ms, None);
        assert_eq!(forecast.demand.memory_mib, 3840);
        model::observe(&mut profile, stable);
        assert_eq!(model::estimate(&profile, stable.capacity, hints).expected_ms, Some(1000));
    }

    #[test]
    fn events_before_during_and_after_a_write_have_distinct_attribution() {
        let old = Counters {
            tree_high: Some(0),
            high: Some(0),
            oom: Some(0),
            peak_bytes: Some(160 * platform::MIB),
            high_bytes: Some(128 * platform::MIB),
            ..Counters::default()
        };
        let high = Counters { high: Some(1), ..old };
        for (before, after, expected) in [(high, high, Some(128)), (old, high, None), (old, Counters::default(), None), (old, old, Some(192))] {
            let mut trace = Trace::new(&award(Backend::Cgroup), false);
            trace.measure(old, Some(128));
            trace.bracket(before, after, Some(128));
            trace.measure(high, Some(192));
            assert_eq!(trace.sample.high_mib, expected);
            assert_eq!(trace.sample.pressure_unknown, expected.is_none());
            assert_eq!(trace.sample.peak_mib, Some(160));
        }
    }

    #[test]
    fn drift_and_recovery_do_not_assign_events_to_the_last_published_grant() {
        let award = award(Backend::CgroupCpuset);
        let controller = Controller::new(&award.grant);
        let mut trace = Trace::new(&award, false);
        let matched = Counters { tree_high: Some(0), high: Some(0), oom: Some(0), high_bytes: Some(3840 * platform::MIB), ..Counters::default() };
        trace.reading(matched, &controller);
        trace.reading(Counters { high_bytes: Some(512 * platform::MIB), high: Some(1), ..matched }, &controller);
        trace.reading(Counters { high: Some(1), oom: Some(1), ..matched }, &controller);
        assert_eq!((trace.sample.high_mib, trace.sample.oom_mib), (None, None));
        assert!(trace.sample.pressure_unknown);
        trace.reading(Counters { high: Some(2), oom: Some(1), ..matched }, &controller);
        assert_eq!((trace.sample.high_mib, trace.sample.oom_mib), (Some(3840), None));
        assert_eq!(trace.sample.stability, Stability::Uncertain);
    }

    #[test]
    fn a_one_poll_difference_cannot_train_a_faster_cpu_arm() {
        let hints = Hints { placement: true, ..Hints::default() };
        let mut profile = model::Profile::default();
        for (cpu, last_live_ms, wall_ms) in [(2, 50, 100); 5].into_iter().chain([(3, 0, 50); 3]) {
            let exit = run::Exit { status: 0, launched: true, cancelled: false, wall_ms, last_live_ms, cpu_ms: Some(65), peak_mib: None };
            model::observe(&mut profile, fixed_width(cpu, &exit, |_| {}));
        }
        let forecast = model::estimate(&profile, award(Backend::CgroupCpuset).capacity, hints);
        assert_eq!((forecast.expected_ms, forecast.demand.cpu, forecast.demand.memory_mib), (None, 2, 4375));
    }

    #[test]
    fn fast_failure_and_psi_only_pressure_reject_a_verified_learned_width() {
        let hints = Hints { placement: true, phase: Some(0), ..Hints::default() };
        let exit = run::Exit { status: 0, launched: true, cancelled: false, wall_ms: 1000, last_live_ms: 950, cpu_ms: Some(65), peak_mib: None };
        let baseline = fixed_width(2, &exit, |_| {});
        let wide = [550, 600, 650].map(|wall_ms| fixed_width(3, &run::Exit { wall_ms, last_live_ms: wall_ms - 20, ..exit }, |_| {}));
        let failed = run::Exit { status: 1, wall_ms: 50, last_live_ms: 0, ..exit };
        for (exit, pressure) in [(&failed, false), (&exit, true)] {
            for uncertain in [false, true] {
                let mut profile = model::Profile::default();
                for sample in [baseline; 5].into_iter().chain(wide) {
                    model::observe(&mut profile, sample);
                }
                assert_eq!(model::estimate(&profile, baseline.capacity, hints).policy, Strategy::Learned);
                let outcome = fixed_width(3, exit, |controller| {
                    controller.memory_pressure = pressure;
                    controller.uncertain = uncertain;
                });
                model::observe(&mut profile, outcome);
                let profile = serde_json::from_str(&serde_json::to_string(&profile).unwrap()).unwrap();
                let forecast = model::estimate(&profile, baseline.capacity, hints);
                let expected = if uncertain { (Strategy::Learned, 3, Some(600)) } else { (Strategy::Baseline, 2, Some(1000)) };
                assert_eq!((forecast.policy, forecast.demand.cpu, forecast.expected_ms), expected);
                let wide_hints = Hints { cpu: Some(3), ..hints };
                assert_eq!(model::estimate(&profile, baseline.capacity, wide_hints).expected_ms, Some(600));
            }
        }
    }

    #[test]
    fn below_limit_psi_even_at_exit_is_not_a_clean_timing_or_a_clean_memory_peak() {
        let award = award(Backend::CgroupCpuset);
        let exit = run::Exit { status: 0, launched: true, cancelled: false, wall_ms: 1000, last_live_ms: 980, cpu_ms: Some(90), peak_mib: None };
        let hints = Hints { placement: true, ..Hints::default() };
        let clean = fixed_width(2, &exit, |_| {});
        for (first, last, pressured) in [(0, 4999, false), (0, 5000, true), (5000, 5000, true), (5000, 10000, true)] {
            let mut trace = Trace::new(&award, false);
            let mut controller = Controller::new(&award.grant);
            let mut c = Counters {
                current_bytes: Some(100 * platform::MIB),
                peak_bytes: Some(3500 * platform::MIB),
                high_bytes: Some(3840 * platform::MIB),
                high: Some(0),
                tree_high: Some(0),
                oom: Some(0),
                memory_some_us: Some(0),
                ..Counters::default()
            };
            controller.baseline(c);
            c.memory_some_us = Some(first);
            controller.observe(run::TICK, c, Some(false));
            c.memory_some_us = Some(last);
            trace.reading(c, &controller);
            let result = trace.finish(&exit, &mut controller, c, 2 * run::TICK);
            assert_eq!((result.high_mib, result.oom_mib), (None, None));
            let mut timings = model::Profile::default();
            model::observe(&mut timings, result);
            assert_eq!(model::estimate(&timings, result.capacity, hints).expected_ms, (!pressured).then_some(1000));
            let mut peaks = model::Profile::default();
            model::observe(&mut peaks, Observation { high_mib: Some(3840), ..clean });
            for sample in [clean; 4].into_iter().chain([result]) {
                model::observe(&mut peaks, sample);
            }
            assert_eq!(model::estimate(&peaks, result.capacity, hints).demand.memory_mib, if pressured { 4800 } else { 4375 });
        }
    }

    #[test]
    fn measured_pressure_and_lane_cost_follow_the_confirmed_timeline_not_maximum() {
        let initial = Demand { cpu: 2, memory_mib: 1024 };
        let grant = Grant { base: initial, current: initial, backend: Backend::CgroupCpuset, ..Grant::default() };
        let capacity = Capacity { cpu: 4, memory_mib: 8192, available_mib: None };
        let mut trace = Trace::new(
            &Award { grant, capacity, shared_cpu: capacity.cpu, policy: Strategy::Baseline, stability: Stability::Stable, soft_limit: true, loan: None },
            false,
        );
        let mut counters = Counters { tree_high: Some(0), high: Some(0), oom: Some(0), peak_bytes: Some(900 * platform::MIB), ..Counters::default() };
        trace.measure(counters, Some(1024));
        counters.high = Some(1);
        trace.measure(counters, Some(1024));
        let loan = Demand { cpu: 2, memory_mib: 2048 };
        let wider = Demand { cpu: 3, ..loan };
        trace.changed(Change { from: initial, to: loan, revision: 1, reason: Reason::Operator, elapsed_ms: 2000 });
        trace.measure(Counters::default(), Some(2048));
        trace.measure(counters, Some(2048));
        trace.changed(Change { from: loan, to: wider, revision: 2, reason: Reason::Operator, elapsed_ms: 3000 });
        let exit = run::Exit { status: 0, launched: true, cancelled: false, wall_ms: 5000, last_live_ms: 4950, cpu_ms: Some(20), peak_mib: Some(12) };
        let sample = trace.finish(&exit, &mut Controller::new(&Grant { current: wider, ..grant }), counters, Duration::from_secs(5));
        assert_eq!((sample.maximum, sample.high_mib, sample.changes, sample.lane_ms), (wider, Some(1024), 2, 12000));
        let mut profile = model::Profile::default();
        model::observe(&mut profile, sample);
        let forecast = model::estimate(&profile, capacity, Hints::default());
        assert_eq!(forecast.demand.memory_mib, 1280);
        assert_eq!(forecast.expected_ms, None);
    }
}
