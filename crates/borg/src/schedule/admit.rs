//! Admission changes belong to the winning process. No process can spend its neighbour's turn,
//! and a job keeps its original request until it is either granted or removed.

use std::cell::Cell;
use std::io;
use std::num::NonZeroU64;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use super::cadence::Slot;
use super::claims::Claim;
use super::journal::Trail;
use super::lend::{self, Lender, Loan};
use super::model::{self, Profile};
use super::protocol::{self, Fact};
use super::queue::{self, Selection};
use super::seat::Seat;
use super::sizing::{self, Ask, Size};
use super::store::{Event, Locked, Queue, Stamp, Store, Wait, invalid};
use crate::evolution::Guard;

use super::{
    Backend, Capacity, CpuSet, Demand, Forecast, Grant, Hints, Lend, Limits, Phase, Process, Row, Stability, Strategy, history, leaf, platform, report, run,
};

#[derive(Debug)]
pub(super) struct Award {
    pub grant: Grant,
    pub capacity: Capacity,
    pub shared_cpu: u32,
    pub policy: Strategy,
    pub stability: Stability,
    /// Whether its memory may be a limit. Not if it is less than the job would have without sizing.
    pub soft_limit: bool,
    /// It starts on idle CPUs of others, without one of its own.
    pub loan: Option<Loan>,
}

pub(super) struct Lease<'a> {
    pub store: &'a Store,
    seat: Seat,
    /// None in tests that make a job without a queue.
    line: Option<Line<'a>>,
    /// A waiting row holds nothing and expires on its own.
    granted: Cell<bool>,
    released: Cell<bool>,
    /// Where the time of a confirmed release is noted, on whatever way out of the run.
    freed: Option<&'a OnceLock<u64>>,
}

/// What a job waits with, each time it waits.
struct Line<'a> {
    ask: Ask<'a>,
    size: Size,
    until: u64,
    /// The machine when it queued.
    total: Demand,
}

pub(super) struct Request<'a> {
    pub key: &'a str,
    pub kind: Option<&'a str>,
    pub hints: Hints,
    pub label: Option<&'a str>,
    pub deadline: u64,
    /// Whether it may start on idle CPUs of others.
    pub may_borrow: bool,
}

struct Offer {
    ticket: u64,
    size: Size,
    slot: Slot,
}

struct Queued {
    ticket: u64,
    claim: Option<Claim>,
    row: Row,
    size: Size,
    total: Demand,
    generation: Option<NonZeroU64>,
}

fn qualify(award: &mut Award, total: Demand, hints: Hints) {
    if total != award.capacity.total() {
        award.stability = if spends_slot(hints) { Stability::CapacityChanged } else { Stability::Uncertain };
    }
}

#[derive(Default)]
struct Pass {
    award: Option<Award>,
    dirty: bool,
    held: bool,
    /// It could start as a borrower if it had a scope.
    lendable: bool,
    /// It no longer asks for idle CPUs: it would leave a limit that borg runs under by now.
    barred: bool,
    /// A job whose row is missing since the queue was lost.
    absent: Option<u64>,
}

pub(super) fn deadline(seconds: u64) -> io::Result<u64> {
    if seconds == 0 {
        return Ok(0);
    }
    let now = platform::now_ms()?;
    seconds.checked_mul(1000).and_then(|ms| now.checked_add(ms)).ok_or_else(|| invalid("wait time overflows the system clock"))
}

pub(super) fn remaining(until: u64) -> io::Result<Duration> {
    if run::cancelled().is_some() {
        return Err(cancelled());
    }
    if until == 0 {
        return Ok(Duration::ZERO);
    }
    let left = until.saturating_sub(platform::now_ms()?);
    if left == 0 {
        return Err(timeout());
    }
    Ok(Duration::from_millis(left))
}

pub(super) fn cancelled() -> io::Error {
    io::Error::new(io::ErrorKind::Interrupted, "cancelled")
}

fn timeout() -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, "timed out waiting for capacity")
}

fn spends_slot(hints: Hints) -> bool {
    hints.placement && !hints.shared_daemon && hints.cpu.is_none()
}

impl Queue {
    /// Project the same next slot for an optional estimate and the actual submission. The
    /// latter alone reserves it, with the fixed demand, under the queue writer lock.
    pub(super) fn forecast(&self, key: &str, profile: &Profile, capacity: Capacity, mut hints: Hints) -> io::Result<(Forecast, Slot)> {
        let slot = self.cadence.slot(key, profile, capacity);
        let comparable = !slot.reset && slot.generation == profile.generation();
        if comparable && spends_slot(hints) {
            hints.explore = !self.rows.iter().any(|r| r.profile == key && r.grant.hold_cpu && !r.grant.fixed_cpu);
            hints.phase = Some(slot.phase);
        }
        Ok((model::estimate_in_context(profile, capacity, hints, comparable)?, slot))
    }
}

/// One policy generation per poll. Every predecessor must fit its *own* current limits;
/// only this process can actually promote its ticket, never a ticket read through /proc.
struct Poll {
    policy: crate::evolution::Policy,
    own: Limits,
}

impl Poll {
    fn begin() -> io::Result<Self> {
        let policy = crate::evolution::load().map_err(io::Error::other)?;
        let own = platform::limits(&policy, 0)?;
        Ok(Self { policy, own })
    }

    fn bounds(&self, row: &Row, ticket: u64) -> Option<Limits> {
        if row.ticket == ticket {
            return Some(self.own);
        }
        if row.ticket > ticket {
            return None;
        }
        // Pruning checked birth before discovery. A vanished, reused or unreadable owner
        // cannot win on someone else's limits. It still retains its two-pass barrier.
        let bounds = platform::limits(&self.policy, row.owner.pid).ok()?;
        row.owner.alive().then_some(bounds)
    }
}

fn require_fit(request: Demand, capacity: Capacity) -> io::Result<()> {
    if request.valid() && request.fits(capacity.total()) {
        return Ok(());
    }
    Err(io::Error::other(format!(
        "infeasible: {} CPU {} MiB requested, capacity {} CPU {} MiB",
        request.cpu, request.memory_mib, capacity.cpu, capacity.memory_mib
    )))
}

/// The claim comes before anybody can read of the ticket or of its grant.
fn claimed(store: &Store, q: &mut Queue, ticket: u64, granted: bool) -> io::Result<Option<Claim>> {
    let claim = q.claim(store, ticket)?;
    if let Some(claim) = claim.as_ref().filter(|_| granted) {
        claim.granted()?;
    }
    Ok(claim)
}

impl Request<'_> {
    fn submit(&self, store: &Store, (profile, size): (&Profile, &Size), q: &mut Queue, owner: Process) -> io::Result<(Option<(Queued, Pass)>, bool)> {
        let poll = Poll::begin()?;
        remaining(self.deadline)?;
        let offer = self.enqueue(profile, size, q, owner, &poll.own)?;
        let pass = admit(q, (offer.ticket, owner), &poll, &offer.size, None)?;
        if pass.award.is_none() && self.deadline == 0 {
            // A refused observer may be the only process to have seen an escape. Commit
            // its evidence without spending a ticket, a bypass or a comparison slot.
            q.withdraw(offer.ticket)?;
            return Ok((None, pass.dirty));
        }
        let claim = claimed(store, q, offer.ticket, pass.award.is_some())?;
        let queued = Queued { claim, ..self.reserve(q, &offer, poll.own.capacity)? };
        Ok((Some((queued, pass)), true))
    }

    fn reserve(&self, q: &mut Queue, offer: &Offer, capacity: Capacity) -> io::Result<Queued> {
        let &Offer { ticket, size, slot } = offer;
        let generation = if spends_slot(self.hints) { q.cadence.reserve(self.key, capacity, slot, ticket)? } else { slot.generation };
        let row = q.rows.last().filter(|row| row.ticket == ticket).cloned().ok_or_else(|| invalid("lost provisional ticket"))?;
        Ok(Queued { ticket, claim: None, row, size, total: capacity.total(), generation })
    }

    fn enqueue(&self, profile: &Profile, size: &Size, q: &mut Queue, owner: Process, limits: &Limits) -> io::Result<Offer> {
        remaining(self.deadline)?;
        let (forecast, slot) = q.forecast(self.key, profile, limits.capacity, self.hints)?;
        require_fit(forecast.demand, limits.capacity)?;
        let size = size.under(&forecast);
        let ticket = q.issue()?;
        q.rows.push(Row {
            ticket,
            owner,
            profile: self.key.to_owned(),
            label: self.label.map(str::to_owned),
            request: size.least(),
            policy: forecast.policy,
            allowed: limits.allowed,
            deadline: self.deadline,
            grant: Grant { fixed_cpu: self.hints.cpu.is_some(), hold_cpu: forecast.hold_cpu, ..Grant::default() },
            io_heavy: forecast.io.io_heavy,
            lend: if self.may_borrow && self.deadline != 0 && q.private() { Lend::May } else { Lend::No },
            asked: q.private().then_some(size.request),
            ..Row::default()
        });
        Ok(Offer { ticket, size, slot })
    }
}

/// Shorten outstanding holds on recovery, keeping the marker that each turn was already held.
fn recovered(rows: &mut [Row], now: u64) -> bool {
    if rows.iter().any(queue::stalled) {
        return false;
    }
    let mut dirty = false;
    for row in rows {
        if row.io_hold_until.is_some_and(|until| until > now) {
            row.io_hold_until = Some(now);
            dirty = true;
        }
    }
    dirty
}

fn hold(rows: &mut [Row], ticket: u64, until: u64) -> io::Result<bool> {
    let row = rows.iter_mut().find(|r| r.ticket == ticket).ok_or_else(|| invalid("lost held ticket"))?;
    if row.io_hold_until.is_some() {
        return Ok(false);
    }
    row.io_hold_until = Some(until);
    Ok(true)
}

/// Only the owner rejects its own impossible request. A transient shortage of free lanes
/// or available memory doesn't make the fixed request impossible.
fn waiting(row: &Row, request: Demand, limits: &Limits) -> io::Result<()> {
    if row.phase != Phase::Waiting {
        return Err(invalid("ticket already granted"));
    }
    // The share it waits for is never more than that (`Size::least`).
    require_fit(request, reach(row, limits))
}

/// The most its owner can ever get within its limits of now.
fn reach(row: &Row, limits: &Limits) -> Capacity {
    let eligible = row.allowed.intersection(&limits.allowed).len();
    Capacity { cpu: limits.capacity.cpu.min(eligible), ..limits.capacity }
}

fn admit(q: &mut Queue, (ticket, owner): (u64, Process), poll: &Poll, size: &Size, lender: Option<&mut Lender>) -> io::Result<Pass> {
    let now = platform::now_ms()?;
    // Whether it can ever run is asked of what it would get without sizing.
    waiting(q.owned(ticket, owner)?, size.request, &poll.own)?;
    let mut pass = Pass { dirty: recovered(&mut q.rows, now), absent: q.absent, ..Pass::default() };
    let scan = queue::scan(&mut q.rows, |row| poll.bounds(row, ticket), now, claimant(ticket, q.absent, &mut pass.dirty))?;
    match scan.choice {
        Selection::Hold { ticket: id, until } => {
            pass.dirty |= hold(&mut q.rows, id, until)?;
            pass.held = id == ticket;
        }
        Selection::Winner { .. } => {
            pass.award = Some(grant(q, scan, (ticket, owner), &poll.own, size)?);
            pass.dirty = true;
        }
        Selection::Wait => {
            if let Some(lender) = lender.filter(|_| q.absent.is_none()) {
                pass.lend(q, (ticket, owner), &poll.own, size, lender)?;
            }
        }
    }
    Ok(pass)
}

/// Every waiter may look at the others, but only this process gives its own `ticket` anything.
fn claimant(ticket: u64, absent: Option<u64>, observed: &mut bool) -> impl FnMut(&mut [Row], u64) -> Fact {
    move |rows, winner| match winner == ticket {
        false => Fact::Foreign,
        // A job that is not in the queue may be using what looks free.
        true if absent.is_none() & leaf::charges_hold(rows, None, observed) => Fact::Fits,
        true => Fact::Uncovered,
    }
}

/// Whether a job that has to wait may start on CPUs that others have reserved and do not use (lend.rs).
fn lendable(q: &mut Queue, (ticket, owner): (u64, Process), own: &Limits, lender: &mut Lender, dirty: &mut bool) -> io::Result<bool> {
    if q.owned(ticket, owner)?.lend != Lend::May || !q.private() {
        return Ok(false);
    }
    lender.look(&q.rows, own.allowed);
    let calm = !queue::snapshot(&q.rows).stalled() && protocol::lend(ticket, lender.weigh(&q.rows, own, ticket))?;
    Ok(calm && leaf::charges_hold(&mut q.rows, None, dirty))
}

impl Pass {
    fn lend(&mut self, q: &mut Queue, who: (u64, Process), own: &Limits, size: &Size, lender: &mut Lender) -> io::Result<()> {
        self.lendable = lendable(q, who, own, lender, &mut self.dirty)?;
        if self.lendable && !lender.may() {
            // Whoever waits behind it need not leave the idle CPUs to it.
            q.owned(who.0, who.1)?.lend = Lend::No;
            (self.lendable, self.barred, self.dirty) = (false, true, true);
        }
        if let Some(loan) = self.lendable.then(|| lender.loan()).flatten() {
            self.award = Some(borrow(q, who, own, size, loan)?);
            self.dirty = true;
        }
        Ok(())
    }

    /// Whether it decides again before anything in the queue changes.
    fn urgent(&self, until: u64) -> io::Result<bool> {
        Ok(self.held || self.lendable || remaining(until)? <= run::TICK)
    }
}

/// Starts it with the memory that is free beside what everybody before it needs, as in [`grant`], and no CPU.
fn borrow(q: &mut Queue, (ticket, owner): (u64, Process), own: &Limits, size: &Size, loan: Loan) -> io::Result<Award> {
    let line = lend::memory_before(&q.rows, ticket).unwrap_or(u64::MAX);
    let spare = queue::pool(&q.rows, own).spare.memory_mib.saturating_sub(line);
    let row = q.owned(ticket, owner)?;
    row.request.memory_mib = row.request.memory_mib.max(size.given.memory_mib.min(spare));
    row.borrow();
    row.phase = Phase::Starting;
    Ok(Award { loan: Some(loan), stability: Stability::Uncertain, ..awarded(row, own, size) })
}

/// Starts the winner with the memory it waited for, and as much of what sizing would add as is free now.
fn grant(q: &mut Queue, scan: queue::Scan, (ticket, owner): (u64, Process), own: &Limits, size: &Size) -> io::Result<Award> {
    let spare = queue::pool(&q.rows, own).spare.memory_mib;
    let row = q.owned(ticket, owner)?;
    row.request.memory_mib = row.request.memory_mib.max(size.given.memory_mib.min(spare));
    if !scan.commit(&mut q.rows) {
        return Err(invalid("grant conflict"));
    }
    Ok(awarded(q.owned(ticket, owner)?, own, size))
}

impl Award {
    fn announce(&self, ticket: u64, size: &Size) {
        if let Some(more) = size.more(self.grant.base) {
            report(format_args!("J{ticket} {more}"));
        }
        if self.loan.is_some() {
            report(format_args!("J{ticket} borrows {} CPU that others reserved and do not use", self.grant.base.cpu));
        }
    }
}

fn awarded(row: &Row, own: &Limits, size: &Size) -> Award {
    Award {
        grant: row.grant,
        policy: row.policy,
        capacity: own.capacity,
        shared_cpu: own.shared_cpu,
        stability: Stability::Stable,
        soft_limit: row.grant.base.memory_mib >= size.request.memory_mib,
        loan: None,
    }
}

struct Submit<'a> {
    store: &'a Store,
    request: &'a Request<'a>,
    owner: Process,
    profile: &'a Profile,
    size: &'a Size,
}

impl Event for Submit<'_> {
    type Output = Option<(Queued, Pass)>;

    fn react(self, q: &mut Queue) -> io::Result<(Self::Output, bool)> {
        self.request.submit(self.store, (self.profile, self.size), q, self.owner)
    }
}

/// Why it waits longer than its neighbours is said once.
#[derive(Default)]
struct Told {
    held: bool,
    missing: bool,
}

impl Told {
    fn once(&mut self, ticket: u64, pass: &Pass) {
        if pass.held && !std::mem::replace(&mut self.held, true) {
            report(format_args!("J{ticket} io_pressure"));
        }
        if let Some(absent) = pass.absent.filter(|_| !std::mem::replace(&mut self.missing, true)) {
            report(format_args!("J{ticket} waits until J{absent} is in the queue again, which was lost"));
        }
    }
}

struct Retry<'a> {
    lease: &'a Lease<'a>,
    until: u64,
    size: &'a Size,
    lender: Option<&'a mut Lender>,
}

impl Event for Retry<'_> {
    type Output = Pass;

    fn react(self, q: &mut Queue) -> io::Result<(Pass, bool)> {
        let poll = Poll::begin()?;
        remaining(self.until)?;
        let seat = &self.lease.seat;
        let pass = admit(q, (seat.ticket, seat.owner), &poll, self.size, self.lender)?;
        if pass.award.is_some() {
            seat.granted()?;
        }
        let dirty = pass.dirty;
        Ok((pass, dirty))
    }
}

/// No scope for this job, so whoever waits behind it need not leave the idle CPUs to it.
struct Decline<'a>(&'a Lease<'a>);

impl Event for Decline<'_> {
    type Output = ();

    fn react(self, q: &mut Queue) -> io::Result<((), bool)> {
        q.owned(self.0.ticket(), self.0.owner())?.lend = Lend::No;
        Ok(((), true))
    }
}

/// A borrower that did not start, and of which nothing is left, waits again: by its old ticket, so before everybody who
/// came after it, and with the passes it has left. It borrows no more.
struct Rejoin<'a>(&'a Lease<'a>);

impl Event for Rejoin<'_> {
    type Output = ();

    fn react(self, q: &mut Queue) -> io::Result<((), bool)> {
        let lease = self.0;
        let line = lease.line()?;
        let row = q.owned(lease.ticket(), lease.owner())?;
        if row.phase != Phase::Starting || !row.lend.borrows() {
            return Err(invalid("the job has started"));
        }
        let Grant { fixed_cpu, hold_cpu, .. } = row.grant;
        row.grant = Grant { fixed_cpu, hold_cpu, ..Grant::default() };
        row.request = line.size.least();
        (row.phase, row.lend, row.leaf) = (Phase::Waiting, Lend::No, None);
        lease.seat.waits()?;
        Ok(((), true))
    }
}

/// A borrower looks whether it is its turn, and takes its share if the kernel does. `take` gets the CPUs offered,
/// `open` says on which of its mask it may run without a share.
pub(super) struct Promote<'a, O, T> {
    pub lease: &'a Lease<'a>,
    pub open: O,
    pub take: T,
}

#[derive(Debug)]
pub(super) enum Turn {
    /// It goes on as before, on these CPUs.
    Borrows(CpuSet),
    Promoted(Grant),
    /// The share went back, and it leaves the line.
    Stays(io::Error),
}

impl<O: FnOnce(&[Row], CpuSet) -> CpuSet, T: FnOnce(&CpuSet) -> io::Result<()>> Event for Promote<'_, O, T> {
    type Output = Turn;

    fn react(self, q: &mut Queue) -> io::Result<(Turn, bool)> {
        let who = (self.lease.ticket(), self.lease.owner());
        let row = q.owned(who.0, who.1)?;
        let (allowed, in_line) = (row.allowed, row.in_line() && row.phase == Phase::Running);
        let (turn, dirty) = if in_line { promote(q, who, &Poll::begin()?, self.take)? } else { (None, false) };
        Ok((turn.unwrap_or_else(|| Turn::Borrows((self.open)(&q.rows, allowed))), dirty))
    }
}

/// None as long as it is not the borrower's turn.
fn promote(q: &mut Queue, (ticket, owner): (u64, Process), poll: &Poll, take: impl FnOnce(&CpuSet) -> io::Result<()>) -> io::Result<(Option<Turn>, bool)> {
    let row = q.owned(ticket, owner)?;
    let most = reach(row, &poll.own);
    if !row.lacks().fits(most.total()) {
        // Later jobs would wait behind it for CPUs that nobody can give it.
        row.lend = Lend::Stays;
        let why = format!("infeasible: {} CPU requested, capacity {} CPU", row.request.cpu, most.cpu);
        return Ok((Some(Turn::Stays(io::Error::other(why))), true));
    }
    let mut dirty = false;
    let scan = queue::scan(&mut q.rows, |row| poll.bounds(row, ticket), platform::now_ms()?, claimant(ticket, q.absent, &mut dirty))?;
    let Some(ids) = scan.won(ticket) else { return Ok((None, dirty)) };
    let taken = take(&ids);
    if !protocol::promote(ticket, taken.is_ok())? {
        q.owned(ticket, owner)?.lend = Lend::Stays;
        return Ok((taken.err().map(Turn::Stays), true));
    }
    if !scan.commit(&mut q.rows) {
        return Err(invalid("promotion conflict"));
    }
    let row = q.owned(ticket, owner)?;
    row.grant.backend = Backend::Affinity;
    row.borrowed_ms = platform::BirthClock::read().ok().zip(row.child).map(|(clock, child)| clock.since_ms(child.birth));
    Ok((Some(Turn::Promoted(row.grant)), true))
}

struct Release<'a>(&'a Lease<'a>);

enum Released {
    /// This owner removed the row. True if nothing about its last grant is in doubt.
    Settled(bool),
    /// Somebody removed it before: nobody here knows when, or what of its share is still in use.
    Lost,
    /// The claim outlives this owner. Any later process retires it once group and tree are empty.
    Populated,
}

impl Event for Release<'_> {
    type Output = Released;

    fn react(self, q: &mut Queue) -> io::Result<(Released, bool)> {
        let seat = &self.0.seat;
        let Some(index) = q.rows.iter().position(|row| seat.mine(row)) else {
            return Ok((Released::Lost, false));
        };
        q.stop(seat.ticket, seat.owner, false)?;
        if !q.rows[index].drained()? {
            return Ok((Released::Populated, true));
        }
        let row = q.rows.remove(index);
        seat.free();
        Ok((Released::Settled(!row.control_drift && row.pending.is_none()), true))
    }
}

/// A decision takes both locks and reads every running job. Many waiters doing that all the time
/// would keep a CPU busy. A new queue is a reason at once. Free memory, quotas and dead owners change
/// without one, so look at them at the pace of the supervisors.
#[derive(Default)]
struct Watch(Option<(Stamp, Instant)>);

impl Watch {
    /// `urgent` near the end of a hold or of the wait itself: both pass without a new queue.
    fn due(&mut self, queue: Option<Stamp>, now: Instant, urgent: bool) -> bool {
        let quiet = !urgent && self.0.is_some_and(|(seen, tried)| Some(seen) == queue && now.duration_since(tried) < run::TICK);
        if !quiet {
            self.0 = queue.map(|stamp| (stamp, now));
        }
        !quiet
    }
}

impl<'a> Lease<'a> {
    pub fn new(store: &'a Store, seat: Seat) -> Self {
        Self { store, seat, line: None, granted: Cell::new(false), released: Cell::new(false), freed: None }
    }

    pub fn ticket(&self) -> u64 {
        self.seat.ticket
    }

    pub fn owner(&self) -> Process {
        self.seat.owner
    }

    /// The claim on the share, for the process that ends the job if this one dies.
    pub fn claim(&self) -> io::Result<Option<std::fs::File>> {
        self.seat.copy()
    }

    /// See [`Store::keep`]. A busy queue is tried again at the next tick.
    pub fn keep(&self) -> io::Result<()> {
        self.store.keep(&self.seat).or_else(|e| if e.kind() == io::ErrorKind::TimedOut { Ok(()) } else { Err(e) })
    }

    /// Every event of the owner brings its row back first if the queue was lost.
    pub fn submit<E: Event>(&self, wait: Wait, event: E) -> io::Result<E::Output> {
        self.store.submit_as(Some(&self.seat), wait, event)
    }

    pub fn fenced(&self, wait: Wait) -> io::Result<(Guard, Locked<'_>)> {
        self.store.fenced(Some(&self.seat), wait)
    }

    pub fn acquire(store: &'a Store, request: &Request<'a>, trail: &'a Trail) -> io::Result<(Self, Award, Option<NonZeroU64>)> {
        // Immutable estimates only. Reservation of the matching generation still happens under Q.
        let profile = history::profile(store, request.key);
        let ask = Ask::new((request.key, request.kind), request.hints, &profile, super::limits()?.capacity)?;
        let size = sizing::take(store, &ask);
        let acquired = Self::queue(store, request, (&profile, &ask, &size), trail);
        if acquired.is_err() {
            sizing::give_back(store, &ask, &size);
        }
        acquired
    }

    fn queue(
        store: &'a Store,
        request: &Request<'a>,
        (profile, ask, size): (&Profile, &Ask<'a>, &Size),
        trail: &'a Trail,
    ) -> io::Result<(Self, Award, Option<NonZeroU64>)> {
        let owner = Process::current()?;
        // One try means one look at the free capacity. A neighbour's short write does not count as that.
        let wait = if request.deadline == 0 { Wait::Admin } else { Wait::Admission(request.deadline) };
        let (queued, pass) = store.admission(None, wait, Submit { store, request, owner, profile, size })?.ok_or_else(timeout)?;
        let Queued { ticket, claim, row, size, total, generation } = queued;
        trail.queued(ticket, size.asked());
        let lend = row.lend;
        let mut lease = Self::new(store, Seat::new(ticket, owner, claim, Some(row)));
        lease.line = Some(Line { ask: *ask, size, until: request.deadline, total });
        lease.freed = Some(trail.freed());
        if let Some(less) = size.less() {
            report(format_args!("J{ticket} {less}"));
        }
        let demand = size.least();
        report(format_args!("J{ticket} queued {} CPU {} MiB", demand.cpu, demand.memory_mib));
        let award = lease.served(pass, lend, trail)?;
        Ok((lease, award, generation))
    }

    /// Waits until the job may start.
    fn served(&self, pass: Pass, lend: Lend, trail: &Trail) -> io::Result<Award> {
        let line = self.line()?;
        let mut award = self.wait(pass, line.until, &line.size, lend)?;
        self.granted.set(true);
        trail.granted(award.grant.base);
        award.announce(self.ticket(), &line.size);
        qualify(&mut award, line.total, line.ask.hints);
        if line.until != 0 {
            remaining(line.until)?;
        }
        Ok(award)
    }

    fn line(&self) -> io::Result<&Line<'a>> {
        self.line.as_ref().ok_or_else(|| invalid("lost place in line"))
    }

    /// Puts a borrower that could not start, and of which nothing is left, back in line.
    pub fn rejoin(&self) -> io::Result<()> {
        self.submit(Wait::Release, Rejoin(self))?;
        self.granted.set(false);
        Ok(())
    }

    /// Waits once more, for a share, after it [went back in line](Self::rejoin).
    pub fn again(&self, trail: &Trail) -> io::Result<Award> {
        let line = self.line()?;
        trail.waits_again();
        self.served(Pass::default(), Lend::No, trail).inspect_err(|_| sizing::give_back(self.store, &line.ask, &line.size))
    }

    /// Makes the scope that was missing. None, and the job no longer asks for idle CPUs, if there is none to be had.
    fn scoped(&self, lender: Option<Lender>, until: u64) -> io::Result<Option<Lender>> {
        let Some(mut lender) = lender else { return Ok(None) };
        if lender.make_scope(self.ticket()) {
            return Ok(Some(lender));
        }
        self.submit(Wait::Admission(until), Decline(self))?;
        Ok(None)
    }

    fn wait(&self, mut pass: Pass, until: u64, size: &Size, lend: Lend) -> io::Result<Award> {
        let mut told = Told::default();
        let mut lender = Some(lend).filter(|&lend| lend == Lend::May && pass.award.is_none()).and_then(|_| Lender::new());
        let mut watch = Watch::default();
        loop {
            if let Some(award) = pass.award {
                return Ok(award);
            }
            told.once(self.ticket(), &pass);
            if pass.barred {
                // With its scope, and not under the queue's lock: that waits for a process to end.
                lender = None;
            } else if pass.lendable {
                lender = self.scoped(lender, until)?;
            }
            std::thread::sleep(remaining(until)?.min(run::POLL));
            // Read before the decision: whatever is published meanwhile asks for another one.
            let urgent = pass.urgent(until)?;
            if !watch.due(self.store.stamp().ok(), Instant::now(), urgent) {
                continue;
            }
            pass = self.store.admission(Some(&self.seat), Wait::Admission(until), Retry { lease: self, until, size, lender: lender.as_mut() })?;
        }
    }

    #[cfg(test)]
    pub fn update<T>(&self, edit: impl FnOnce(&mut Row) -> io::Result<T>) -> io::Result<T> {
        self.store.change(Wait::Admin, |q| Ok((edit(q.owned(self.ticket(), self.owner())?)?, true)))
    }

    /// A fatal wait error cannot prove drain. Leave recovery to future readers once both owner
    /// and group are positively gone. This path is not a release.
    pub fn defer_recovery(&self) {
        self.released.set(true);
    }

    /// The caller believes the job drained, or it never passed the gate. Its group and tree are read
    /// again under the lock before anything is given back. Never remove a row of another process. A failed release is recoverable by liveness pruning.
    /// The final locked view includes escapes seen only by a competitor, even on a short job.
    pub fn release(&self) -> bool {
        if self.released.replace(true) {
            return false;
        }
        let wait = if self.granted.get() { Wait::Release } else { Wait::Admin };
        match self.submit(wait, Release(self)) {
            Ok(Released::Settled(clean)) => {
                if let Some((freed, now)) = self.freed.zip(platform::now_ms().ok()) {
                    freed.get_or_init(|| now);
                }
                return clean;
            }
            Ok(Released::Lost) => {}
            Ok(Released::Populated) => report(format_args!("J{} not confirmed empty; its resources stay reserved", self.ticket())),
            Err(e) => report(format_args!("J{} release unconfirmed: {e}; next admission recovers dead owners", self.ticket())),
        }
        false
    }
}

impl Drop for Lease<'_> {
    fn drop(&mut self) {
        self.release();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schedule::journal::bench::Files;
    use crate::schedule::store::TEST_BOOT;
    use crate::schedule::{Observation, Quality, Stability};

    fn success(capacity: Capacity) -> Observation {
        let initial = Demand { cpu: 2, memory_mib: 1024 };
        Observation {
            initial,
            maximum: initial,
            wall_ms: 1000,
            cpu_ms: Some(1200),
            peak_mib: Some(640),
            capacity,
            quality: Quality::Cgroup,
            placed: true,
            policy: Strategy::Baseline,
            ..Observation::default()
        }
    }

    const CAPACITY: Capacity = Capacity { cpu: 4, memory_mib: 4096, available_mib: None };
    const REDUCED: Capacity = Capacity { memory_mib: 3072, ..CAPACITY };

    fn scratch(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("borg-admission-{name}-{}", std::process::id()))
    }

    fn request(key: &str) -> Request<'_> {
        Request { key, kind: None, label: None, hints: Hints { placement: true, ..Hints::default() }, deadline: u64::MAX, may_borrow: false }
    }

    fn enqueue(state: &Store, request: &Request<'_>) -> (Strategy, bool, Option<NonZeroU64>) {
        enqueue_at(state, request, CAPACITY)
    }

    fn enqueue_at(state: &Store, request: &Request<'_>, capacity: Capacity) -> (Strategy, bool, Option<NonZeroU64>) {
        let owner = Process::current().unwrap();
        let limits = Limits { allowed: (0..capacity.cpu).collect(), shared_cpu: capacity.cpu, capacity, private: None };
        state
            .change(Wait::Admin, |q| {
                let profile = history::profile(state, request.key);
                let size = sizing::take(state, &Ask::new((request.key, None), request.hints, &profile, capacity)?);
                let offer = request.enqueue(&profile, &size, q, owner, &limits)?;
                let queued = request.reserve(q, &offer, capacity)?;
                let row = q.owned(queued.ticket, owner)?;
                Ok(((row.policy, row.grant.hold_cpu, queued.generation), true))
            })
            .unwrap()
    }

    fn clear(state: &Store) {
        state
            .change(Wait::Admin, |q| {
                q.rows.clear();
                Ok(((), true))
            })
            .unwrap();
    }

    #[test]
    fn concurrent_decisions_take_different_slots_before_either_completion() {
        let root = scratch("slots");
        let state = Store::under(&root, TEST_BOOT.into());
        let key = "a".repeat(64);
        let req = request(&key);
        for _ in 0..6 {
            history::record(&state, &key, success(CAPACITY)).unwrap();
        }
        let submit = |hints| {
            let (policy, hold, _) = enqueue(&state, &Request { hints, ..req });
            (policy, hold)
        };
        let estimate = || state.visible_queue().unwrap().forecast(&key, &history::profile(&state, &key), CAPACITY, req.hints).unwrap().0;
        assert_eq!(submit(req.hints), (Strategy::Baseline, false)); // decision 7
        assert_eq!(submit(Hints { cpu: Some(1), ..req.hints }), (Strategy::Explicit, false));
        assert_eq!(estimate().policy, Strategy::Probe);
        assert_eq!(estimate().demand.cpu, 1, "diagnostics must not spend the probe");
        let (forecast, size) = sizing::now(&state, (&key, None), req.hints, CAPACITY).unwrap();
        assert_eq!((forecast.policy, size.given.cpu, size.asked().cpu), (Strategy::Probe, 1, 1), "an estimate says one thing");
        assert!(size.why().starts_with("requested 1 CPU ") && size.why().contains(", gets 1 CPU "), "{}", size.why());
        assert_eq!(submit(req.hints), (Strategy::Probe, true)); // decision 8, same six completions
        assert_eq!(submit(req.hints), (Strategy::Baseline, false));
        assert_eq!(submit(req.hints), (Strategy::Baseline, false), "no simultaneous held refresh");
        clear(&state);
        assert_eq!(submit(req.hints), (Strategy::Baseline, false));
        assert_eq!(submit(req.hints), (Strategy::Probe, true)); // decision 12
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn restored_capacity_restarts_the_cursor_and_late_feedback_does_not_restart_it_again() {
        let root = scratch("context");
        let state = Store::under(&root, TEST_BOOT.into());
        let key = "b".repeat(64);
        let req = request(&key);
        let late = enqueue(&state, &req).2;
        let changed = enqueue(&state, &req).2; // The old cursor is at phase two.
        clear(&state);
        let clean = success(CAPACITY);
        let changed_sample = Observation { stability: Stability::CapacityChanged, ..clean };
        history::record_in_context(&state, &key, changed, changed_sample).unwrap();
        for _ in 0..5 {
            let (_, _, origin) = enqueue(&state, &req);
            history::record_in_context(&state, &key, origin, clean).unwrap();
        }
        assert_eq!(enqueue(&state, &req).0, Strategy::Baseline, "the sixth decision must not probe");
        let late_sample = Observation { peak_mib: Some(1536), peak_device_tps: Some(2000), ..changed_sample };
        history::record_in_context(&state, &key, late, late_sample).unwrap();
        let profile = history::profile(&state, &key);
        let estimate = state.visible_queue().unwrap().forecast(&key, &profile, CAPACITY, req.hints).unwrap().0;
        assert_eq!(estimate.expected_ms, Some(clean.wall_ms), "late feedback must not erase the new baseline");
        assert_eq!(estimate.demand.memory_mib, 1920, "late feedback still informs RAM");
        assert_eq!(estimate.io.peak_device_tps, Some(2000));
        assert_eq!(enqueue(&state, &req).0, Strategy::Baseline);
        let (policy, held, _) = enqueue(&state, &req);
        assert_eq!((policy, held), (Strategy::Probe, true), "the eighth decision is the first probe");
        for _ in 0..4 {
            assert_eq!(enqueue(&state, &req).0, Strategy::Baseline, "the existing probe owns exploration");
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn stale_or_unreadable_history_cannot_rewind_an_already_reserved_slot() {
        let root = scratch("stale");
        let state = Store::under(&root, TEST_BOOT.into());
        let key = "c".repeat(64);
        let req = request(&key);
        let clean = success(CAPACITY);
        for _ in 0..5 {
            history::record(&state, &key, clean).unwrap();
        }
        let stale = history::profile(&state, &key);
        let origin = enqueue(&state, &req).2;
        let changed = Observation { stability: Stability::CapacityChanged, ..clean };
        history::record_in_context(&state, &key, origin, changed).unwrap();
        let (_, _, current) = enqueue(&state, &req);
        let forecast = |profile: &Profile| state.visible_queue().unwrap().forecast(&key, profile, CAPACITY, req.hints).unwrap();
        let (estimate, slot) = forecast(&stale);
        assert_eq!((estimate.expected_ms, slot.phase, slot.generation), (None, 1, current));
        let good = std::fs::read(&state.history).unwrap();
        std::fs::write(&state.history, b"broken history").unwrap();
        assert_eq!(enqueue(&state, &req).2, current);
        std::fs::write(&state.history, good).unwrap();
        let (_, slot) = forecast(&history::profile(&state, &key));
        assert_eq!((slot.phase, slot.generation), (2, current));

        std::fs::remove_file(&state.history).unwrap();
        history::record_in_context(&state, &key, origin, changed).unwrap();
        let (_, slot) = forecast(&history::profile(&state, &key));
        assert_eq!((slot.phase, slot.generation), (2, current), "late changed feedback may not reset a surviving cursor after history loss");
        std::fs::remove_dir_all(root).unwrap();
    }

    fn forecast_at(state: &Store, req: &Request<'_>, capacity: Capacity) -> (Forecast, Slot) {
        state.visible_queue().unwrap().forecast(req.key, &history::profile(state, req.key), capacity, req.hints).unwrap()
    }

    fn learned_at_original_capacity(state: &Store, key: &str) {
        let baseline = success(CAPACITY);
        let wide = Demand { cpu: 3, ..baseline.initial };
        let narrow = Demand { cpu: 1, ..baseline.initial };
        let wide = Observation { initial: wide, maximum: wide, wall_ms: 600, ..baseline };
        let narrow = Observation { initial: narrow, maximum: narrow, exit: 1, ..baseline };
        for sample in [baseline; 6].into_iter().chain([wide; 3]).chain([narrow]) {
            history::record(state, key, sample).unwrap();
        }
    }

    #[test]
    fn less_memory_than_the_request_is_no_limit_and_more_is_not_waited_for() {
        let state = Store::under(&scratch("soft-limit"), TEST_BOOT.into());
        let owner = Process::current().unwrap();
        let allowed: crate::schedule::CpuSet = (0..CAPACITY.cpu).collect();
        let own = Limits { allowed, shared_cpu: CAPACITY.cpu, capacity: CAPACITY, private: None };
        let poll = Poll { policy: crate::evolution::Policy::default(), own };
        let given = Demand { cpu: 1, memory_mib: 512 };
        let award = |poll: &Poll, given, request| {
            let mut q = state.empty();
            let ticket = q.issue().unwrap();
            let size = Size::fixed(request).giving(given);
            q.rows.push(Row { ticket, owner, profile: "a".repeat(64), request: size.least(), allowed, deadline: u64::MAX, ..Row::default() });
            admit(&mut q, (ticket, owner), poll, &size, None).map(|pass| pass.award.unwrap())
        };
        let grant = |request| award(&poll, given, request).map(|award| award.soft_limit);
        assert!(grant(given).unwrap());
        assert!(grant(Demand { memory_mib: 256, ..given }).unwrap(), "more than asked for is the limit it always was");
        assert!(!grant(Demand { memory_mib: 513, ..given }).unwrap());
        for impossible in [Demand { cpu: 5, ..given }, Demand { memory_mib: 4097, ..given }] {
            let refused = grant(impossible).unwrap_err().to_string();
            assert!(refused.contains(&format!("infeasible: {} CPU {} MiB requested", impossible.cpu, impossible.memory_mib)), "{refused}");
        }
        let request = Demand { cpu: 1, memory_mib: 1024 };
        for (available_mib, reserved) in [(None, 4096), (Some(3000), 3000), (Some(1024), 1024)] {
            let own = Limits { capacity: Capacity { available_mib, ..CAPACITY }, ..poll.own };
            let poll = Poll { policy: crate::evolution::Policy::default(), own };
            let award = award(&poll, Demand { memory_mib: 40_000, ..request }, request).unwrap();
            // The only job starts on a Mac whatever is free.
            let reserved = if cfg!(target_os = "macos") { 4096 } else { reserved };
            assert_eq!((award.grant.base.memory_mib, award.grant.current.memory_mib, award.soft_limit), (reserved, reserved, true));
        }
    }

    /// Four CPUs. An owner has three, and a borrower that asked for two runs beside it.
    fn borrowing(state: &Store) -> (Queue, Process) {
        let mut q = state.empty();
        let owner = Process::current().unwrap();
        for (cpu, phase) in [(3, Phase::Running), (2, Phase::Running)] {
            let ticket = q.issue().unwrap();
            let request = Demand { cpu, memory_mib: 512 };
            let allowed = (0..4).collect();
            q.rows.push(Row { ticket, owner, phase, request, allowed, profile: "a".repeat(64), deadline: u64::MAX, ..Row::default() });
        }
        q.rows[0].grant((0..3).collect());
        q.rows[1].borrow();
        (q, owner)
    }

    fn four() -> Poll {
        let own = Limits { allowed: (0..4).collect(), shared_cpu: 4, capacity: CAPACITY, private: None };
        Poll { policy: crate::evolution::Policy::default(), own }
    }

    fn waits(q: &mut Queue, owner: Process, cpu: u32) -> u64 {
        let ticket = q.issue().unwrap();
        let request = Demand { cpu, memory_mib: 512 };
        q.rows.push(Row { ticket, owner, request, allowed: (0..4).collect(), profile: "a".repeat(64), deadline: u64::MAX, ..Row::default() });
        ticket
    }

    #[test]
    fn a_borrower_takes_a_share_in_its_turn_and_before_every_later_job() {
        let state = Store::under(&scratch("promote"), TEST_BOOT.into());
        let (mut q, owner) = borrowing(&state);
        let later = waits(&mut q, owner, 1);
        let ask = |q: &mut Queue| {
            let mut offered = None;
            let (turn, _) = promote(q, (2, owner), &four(), |ids| {
                offered = Some(*ids);
                Ok(())
            })
            .unwrap();
            (turn, offered)
        };
        assert!(matches!(ask(&mut q), (None, None)), "one CPU is free, and it asked for two");
        assert_eq!(q.rows[1].charged(), Demand { cpu: 0, memory_mib: 512 });
        q.rows.remove(0);
        // Whatever CPUs this very process may use, on which the scan judges the others.
        q.rows[0].bypasses = queue::MAX_BYPASSES;
        // The later job sees that it is not its turn, although there is room for both.
        let size = Size::fixed(Demand { cpu: 1, memory_mib: 512 });
        assert!(admit(&mut q, (later, owner), &four(), &size, None).unwrap().award.is_none());
        // This process stands for its command only while it is promoted: the scans judge a child by the CPUs it really has.
        q.rows[0].child = Some(owner);
        let age = || platform::BirthClock::read().unwrap().since_ms(owner.birth);
        let before = age();
        let (Some(Turn::Promoted(grant)), Some(ids)) = ask(&mut q) else { panic!("its turn") };
        q.rows[0].child = None;
        assert_eq!((grant.cpu_ids, grant.current, grant.backend), (ids, Demand { cpu: 2, memory_mib: 512 }, Backend::Affinity));
        assert_eq!((ids.len(), q.rows[0].lend, q.rows[0].phase, q.rows[0].charged().cpu), (2, Lend::No, Phase::Running, 2));
        assert!(q.rows[0].borrowed_ms.is_some_and(|ms| (before..=age()).contains(&ms)), "from its start until now it had none of its own");
        assert!(admit(&mut q, (later, owner), &four(), &size, None).unwrap().award.is_some());
    }

    #[test]
    fn an_earlier_job_comes_before_a_borrower_and_finds_its_cpus_free() {
        let state = Store::under(&scratch("promote-head"), TEST_BOOT.into());
        let (mut q, owner) = borrowing(&state);
        // The head came before the borrower, and needs everything.
        let request = Demand { cpu: 4, memory_mib: 2048 };
        q.rows[1].ticket = 3;
        q.rows.insert(1, Row { ticket: 2, phase: Phase::Waiting, request, lend: Lend::No, bypasses: queue::MAX_BYPASSES, ..q.rows[1].clone() });
        q.rows[1].grant = Grant::default();
        q.issue().unwrap();
        q.rows.remove(0);
        let turn = promote(&mut q, (3, owner), &four(), |_| panic!("not its turn")).unwrap();
        assert!(turn.0.is_none());
        let award = admit(&mut q, (2, owner), &four(), &Size::fixed(request), None).unwrap().award.unwrap();
        assert_eq!(award.grant.current, request);
    }

    #[test]
    fn a_borrower_the_kernel_refuses_leaves_the_line_and_gives_the_share_back() {
        let state = Store::under(&scratch("promote-refused"), TEST_BOOT.into());
        let (mut q, owner) = borrowing(&state);
        let later = waits(&mut q, owner, 4);
        q.rows.remove(0);
        let turn = promote(&mut q, (2, owner), &four(), |_| Err(invalid("no"))).unwrap();
        assert!(matches!(turn, (Some(Turn::Stays(why)), true) if why.to_string() == "no"));
        assert_eq!((q.rows[0].lend, q.rows[0].charged().cpu, q.rows[0].charged_ids().len()), (Lend::Stays, 0, 0));
        // It is never offered one again, and holds up nobody.
        assert!(promote(&mut q, (2, owner), &four(), |_| panic!("out of the line")).unwrap().0.is_none());
        let size = Size::fixed(Demand { cpu: 4, memory_mib: 512 });
        assert!(admit(&mut q, (later, owner), &four(), &size, None).unwrap().award.is_some());
    }

    /// The machine got smaller than what it asked for, by the user's limit or by the CPUs its own process may use.
    #[test]
    fn a_borrower_that_can_never_get_its_share_leaves_the_line() {
        let state = Store::under(&scratch("promote-never"), TEST_BOOT.into());
        let smaller = |cpu, allowed: u32| Poll {
            own: Limits { allowed: (0..allowed).collect(), shared_cpu: cpu, capacity: Capacity { cpu, ..CAPACITY }, private: None },
            policy: crate::evolution::Policy::default(),
        };
        for poll in [smaller(1, 4), smaller(4, 1)] {
            let (mut q, owner) = borrowing(&state);
            q.rows.remove(0);
            q.rows[0].bypasses = queue::MAX_BYPASSES;
            let (turn, dirty) = promote(&mut q, (2, owner), &poll, |_| panic!("it does not fit")).unwrap();
            assert!(dirty && matches!(turn, Some(Turn::Stays(why)) if why.to_string() == "infeasible: 2 CPU requested, capacity 1 CPU"));
            assert_eq!((q.rows[0].lend, q.rows[0].in_line()), (Lend::Stays, false));
            let later = waits(&mut q, owner, 1);
            let size = Size::fixed(Demand { cpu: 1, memory_mib: 512 });
            assert!(admit(&mut q, (later, owner), &smaller(1, 4), &size, None).unwrap().award.is_some(), "it holds up nobody");
        }
        // Its memory it has already, so less of that for jobs changes nothing.
        let (mut q, owner) = borrowing(&state);
        q.rows[0].request.cpu = 2;
        q.rows[0].grant((0..2).collect());
        let less = Poll { own: Limits { capacity: Capacity { memory_mib: 256, ..CAPACITY }, ..four().own }, ..four() };
        promote(&mut q, (2, owner), &less, |_| Ok(())).unwrap();
        assert_ne!(q.rows[1].lend, Lend::Stays);
    }

    #[test]
    fn a_loan_that_came_to_nothing_costs_no_place_in_line() {
        let root = scratch("rejoin");
        let state = Store::under(&root, TEST_BOOT.into());
        let (borrowed, owner) = borrowing(&state);
        let key = "a".repeat(64);
        let hints = Hints { cpu: Some(2), memory_mib: Some(512), ..Hints::default() };
        let line = Line {
            ask: Ask::new((&key, None), hints, &Profile::default(), CAPACITY).unwrap(),
            size: Size::fixed(Demand { cpu: 2, memory_mib: 512 }),
            until: u64::MAX,
            total: CAPACITY.total(),
        };
        let claim = state
            .change(Wait::Admin, |q| {
                for _ in &borrowed.rows {
                    q.issue()?;
                }
                q.rows = borrowed.rows;
                q.rows[0].child = Some(owner);
                // As it is before the command runs. It was passed once, and got more memory than it waited for.
                q.rows[1].phase = Phase::Starting;
                q.rows[1].bypasses = 1;
                q.rows[1].request.memory_mib = 900;
                q.rows[1].borrow();
                waits(q, owner, 4);
                Ok((claimed(&state, q, 2, true)?, true))
            })
            .unwrap();
        let mut lease = Lease::new(&state, Seat::new(2, owner, claim, None));
        lease.line = Some(line);
        lease.granted.set(true);
        lease.rejoin().unwrap();
        let missed = state.change(Wait::Admin, |q| Ok((q.absent, false))).unwrap();
        assert_eq!(missed, None, "nobody waits for a share it no longer has, not even until it looks at the queue again");
        let rows = state.visible().unwrap();
        assert_eq!(rows.iter().map(|row| row.ticket).collect::<Vec<_>>(), [1, 2, 3]);
        assert_eq!((rows[1].phase, rows[1].lend, rows[1].bypasses), (Phase::Waiting, Lend::No, 1));
        assert_eq!((rows[1].request, rows[1].grant.current, rows[1].charged()), (Demand { cpu: 2, memory_mib: 512 }, Demand::default(), Demand::default()));
        assert!(!lease.granted.get());
        assert!(lease.rejoin().is_err(), "only what has not started");
        lease.defer_recovery();
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Whether a waiter would borrow from an owner that leaves three of its CPUs idle, after `change`.
    #[cfg(target_os = "linux")]
    fn lendable(own: Capacity, change: impl FnOnce(&mut Queue)) -> bool {
        static ROOMS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = ROOMS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let room = crate::schedule::place::tests::Room::new(&format!("lendable-{n}"));
        lendable_in(&Store::roomy(&room), own, change)
    }

    #[cfg(target_os = "linux")]
    fn lendable_in(state: &Store, own: Capacity, change: impl FnOnce(&mut Queue)) -> bool {
        let (pass, lend) = offered(state, own, change, crate::schedule::leaf::Manager::nowhere);
        assert!(!pass.barred && lend != Lend::Borrows);
        pass.lendable
    }

    /// `now` is what the waiter finds about the limits it runs under.
    #[cfg(target_os = "linux")]
    fn offered(state: &Store, own: Capacity, change: impl FnOnce(&mut Queue), now: fn() -> crate::schedule::leaf::Manager) -> (Pass, Lend) {
        use crate::schedule::leaf::Manager;
        state.change(Wait::Admin, |q| Ok((q.issue()?, true))).unwrap();
        state
            .change(Wait::Admin, |q| {
                let (rows, owner) = borrowing(state);
                q.rows = rows.rows;
                q.rows[0].leaf = Some(Manager::leaf());
                q.rows[1] = Row { lend: Lend::May, phase: Phase::Waiting, grant: Grant::default(), ..q.rows[1].clone() };
                change(q);
                let own = Limits { allowed: (0..5).collect(), shared_cpu: own.cpu, capacity: own, private: None };
                let poll = Poll { policy: crate::evolution::Policy::default(), own };
                let mut lender = Lender::quiet(&[1], own.allowed, now).unwrap();
                let pass = admit(q, (2, owner), &poll, &Size::fixed(q.rows[1].request), Some(&mut lender))?;
                // Without a scope nothing is given yet.
                assert!(pass.award.is_none() && q.rows[1].phase == Phase::Waiting);
                Ok(((pass, q.rows[1].lend), false))
            })
            .unwrap()
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn nothing_is_lent_while_anything_about_the_queue_is_in_doubt() {
        assert!(lendable(CAPACITY, |_| ()));
        let files = Files(scratch("lendable"));
        let disk = Store::under(&files.0, TEST_BOOT.into());
        assert!(!lendable_in(&disk, CAPACITY, |_| ()), "an older Borg may read the queue");
        assert!(!lendable(CAPACITY, |q| q.rows[1].lend = Lend::No), "it must not");
        assert!(!lendable(CAPACITY, |q| q.absent = Some(9)), "a job is not in the queue");
        assert!(!lendable(CAPACITY, |q| q.rows[0].io_stalled = true), "the disk is what everybody waits for");
        let looked_at = |drift| lendable(CAPACITY, |q| (q.rows[0].child, q.rows[0].control_drift) = (Some(q.rows[0].owner), drift));
        assert!(looked_at(false) && !looked_at(true), "a job uses more than it was given");
        assert!(!lendable(CAPACITY, |q| q.rows[0].leaf = None), "nobody would give way to it");
        assert!(!lendable(Capacity { cpu: 2, ..CAPACITY }, |_| ()), "more is reserved than there is by now");
        assert!(!lendable(Capacity { memory_mib: 1023, ..CAPACITY }, |_| ()), "its memory is not free");
    }

    /// The scope would leave a limit that was set while the job waited. Asked again and again, the service manager made
    /// hundreds of scopes for it.
    #[test]
    #[cfg(target_os = "linux")]
    fn a_limit_that_appears_while_a_job_waits_ends_its_wish_to_borrow() {
        use crate::schedule::leaf::Manager;
        let room = crate::schedule::place::tests::Room::new("barred");
        let (pass, lend) = offered(&Store::roomy(&room), CAPACITY, |_| (), Manager::elsewhere);
        assert!(pass.barred && !pass.lendable && pass.dirty, "it asks for no scope");
        assert_eq!(lend, Lend::No, "and leaves the idle CPUs to those behind it");
        assert!(!pass.urgent(u64::MAX).unwrap());
    }

    #[test]
    fn only_a_queue_in_memory_says_who_may_borrow_and_what_was_asked() {
        let files = Files(scratch("may-borrow"));
        let state = Store::under(&files.0, TEST_BOOT.into());
        let key = "d".repeat(64);
        enqueue(&state, &Request { may_borrow: true, ..request(&key) });
        let row = state.visible().unwrap().remove(0);
        assert_eq!((row.lend, row.asked), (Lend::No, None));
        // Nor does one on the disk say how long a job borrowed.
        let borrowed = |q: &mut Queue| {
            q.rows[0].borrowed_ms = Some(1);
            Ok(((), true))
        };
        state.change(Wait::Admin, borrowed).unwrap();
        assert_eq!(state.visible().unwrap()[0].borrowed_ms, None);
    }

    #[test]
    fn a_waiter_promoted_at_different_totals_cannot_train_the_original_comparison() {
        let root = scratch("grant-capacity");
        let state = Store::under(&root, TEST_BOOT.into());
        let key = "9".repeat(64);
        let req = request(&key);
        let (_, _, generation) = enqueue(&state, &req);
        let mut award = Award {
            grant: Grant::default(),
            capacity: REDUCED,
            shared_cpu: REDUCED.cpu,
            policy: Strategy::Cold,
            stability: Stability::Stable,
            soft_limit: true,
            loan: None,
        };
        qualify(&mut award, CAPACITY.total(), req.hints);
        let sample = Observation { stability: award.stability, peak_mib: Some(1536), peak_device_tps: Some(2000), ..success(REDUCED) };
        history::record_in_context(&state, &key, generation, sample).unwrap();
        let forecast = forecast_at(&state, &req, REDUCED).0;
        assert_eq!((forecast.expected_ms, forecast.demand.memory_mib, forecast.io.peak_device_tps), (None, 1920, Some(2000)));
        assert_eq!(history::profile(&state, &key).generation(), Some(NonZeroU64::MIN));
        for hints in [Hints::default(), Hints { cpu: Some(2), ..req.hints }, Hints { shared_daemon: true, ..req.hints }] {
            let mut non_slot = Award { stability: Stability::Stable, loan: None, ..award };
            qualify(&mut non_slot, CAPACITY.total(), hints);
            assert_eq!(non_slot.stability, Stability::Uncertain);
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_waiter_decides_again_after_any_publication_and_otherwise_at_the_supervisors_pace() {
        let root = scratch("watch");
        let state = Store::under(&root, TEST_BOOT.into());
        let publish = || state.change(Wait::Admin, |_| Ok(((), true))).unwrap();
        publish();
        let mut watch = Watch::default();
        let start = Instant::now();
        let old = state.stamp().unwrap();
        assert!(watch.due(Some(old), start, false), "the first look always decides");
        assert!(!watch.due(Some(state.stamp().unwrap()), start + run::POLL, false), "nothing happened");
        publish();
        let new = state.stamp().unwrap();
        assert_ne!(old, new, "same bytes, new publication");
        assert!(watch.due(Some(new), start + run::POLL, false));
        assert!(!watch.due(Some(new), start + run::POLL * 2, false));
        assert!(watch.due(Some(new), start + run::POLL + run::TICK, false), "a dead owner publishes nothing");
        assert!(!watch.due(Some(new), start + run::POLL * 2 + run::TICK, false));
        assert!(watch.due(Some(new), start + run::POLL * 2 + run::TICK, true), "the end of a hold or of the wait publishes nothing");
        assert!(watch.due(None, start, false) && watch.due(None, start, false), "an unreadable queue is no reason to wait");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn even_a_cancelled_waiting_admission_retires_the_previous_comparison() {
        let root = scratch("waiting-capacity");
        let state = Store::under(&root, TEST_BOOT.into());
        let key = "d".repeat(64);
        let req = request(&key);
        learned_at_original_capacity(&state, &key);
        assert_eq!(enqueue(&state, &req).0, Strategy::Learned);
        let warm = forecast_at(&state, &req, CAPACITY).0;
        assert_eq!((warm.expected_ms, warm.demand.cpu), (Some(600), 3));
        assert_eq!(forecast_at(&state, &req, REDUCED).0.expected_ms, None);
        let fixed = Request { hints: Hints { cpu: Some(3), ..req.hints }, ..req };
        let (policy, _, origin) = enqueue_at(&state, &fixed, REDUCED);
        assert_eq!(policy, Strategy::Explicit);
        let fixed_result = Observation { policy, stability: Stability::CapacityChanged, ..success(REDUCED) };
        history::record_in_context(&state, &key, origin, fixed_result).unwrap();
        let after_fixed = forecast_at(&state, &req, CAPACITY).0;
        assert_eq!((after_fixed.expected_ms, after_fixed.demand), (warm.expected_ms, warm.demand), "a fixed CPU job does not open a comparison");
        let before = std::fs::read(&state.history).unwrap();

        assert_eq!(enqueue_at(&state, &req, REDUCED).0, Strategy::Cold);
        let (quiet, slot) = forecast_at(&state, &req, CAPACITY);
        assert_eq!((quiet.policy, quiet.expected_ms, quiet.demand.cpu, slot.phase), (Strategy::Cold, None, 2, 0));
        let row = state.visible_queue().unwrap().rows.pop().unwrap();
        assert_eq!(row.phase, Phase::Waiting);
        Lease::new(&state, Seat::new(row.ticket, row.owner, None, None)).release();
        assert_eq!(forecast_at(&state, &req, CAPACITY).0, quiet);
        assert_eq!(forecast_at(&state, &fixed, CAPACITY).0.expected_ms, None);
        assert_eq!(enqueue(&state, &req).0, Strategy::Cold);
        assert_eq!(forecast_at(&state, &req, CAPACITY).1.phase, 1, "only the new admission spent a slot");
        assert_eq!(std::fs::read(&state.history).unwrap(), before, "no feedback was needed to reset comparisons");
        std::fs::remove_dir_all(root).unwrap();
    }

    fn late_feedback(state: &Store, key: &str, old: Option<NonZeroU64>, reduced: Option<NonZeroU64>, before: bool) {
        for (origin, capacity, changed) in [(old, CAPACITY, !before), (reduced, REDUCED, before)] {
            let mut sample = success(capacity);
            sample.wall_ms = 80;
            if changed {
                sample.stability = Stability::CapacityChanged;
                sample.peak_mib = Some(1536);
                sample.peak_device_tps = Some(2000);
            }
            history::record_in_context(state, key, origin, sample).unwrap();
        }
    }

    #[test]
    fn out_of_order_feedback_neither_restarts_the_cursor_nor_reseeds_restored_totals() {
        for before in [true, false] {
            let root = scratch(if before { "late-first" } else { "fresh-first" });
            let state = Store::under(&root, TEST_BOOT.into());
            let key = "e".repeat(64);
            let req = request(&key);
            learned_at_original_capacity(&state, &key);
            let old = enqueue(&state, &req).2;
            let reduced = enqueue_at(&state, &req, REDUCED).2;
            clear(&state);
            let (policy, _, restored) = enqueue(&state, &req);
            assert_eq!(policy, Strategy::Cold);
            let fresh = Observation { wall_ms: 1600, ..success(CAPACITY) };
            if before {
                // History may disappear with the fresh cursor still alive. Old changed feedback
                // must not claim its generation, nor prevent the first new baseline from counting.
                std::fs::remove_file(&state.history).unwrap();
                late_feedback(&state, &key, old, reduced, before);
                let (quiet, slot) = forecast_at(&state, &req, CAPACITY);
                assert_eq!((quiet.expected_ms, slot.phase), (None, 1));
            }
            history::record_in_context(&state, &key, restored, fresh).unwrap();
            if !before {
                late_feedback(&state, &key, old, reduced, before);
            }
            let (known, slot) = forecast_at(&state, &req, CAPACITY);
            assert_eq!((known.expected_ms, slot.phase), (Some(1600), 1));
            assert_eq!(known.demand.memory_mib, 1920);
            assert_eq!(known.io.peak_device_tps, Some(2000));
            for _ in 2..=5 {
                let (_, _, origin) = enqueue(&state, &req);
                history::record_in_context(&state, &key, origin, fresh).unwrap();
            }
            for _ in 6..=7 {
                assert_eq!(enqueue(&state, &req).0, Strategy::Baseline);
            }
            let next = forecast_at(&state, &req, CAPACITY).0;
            assert_eq!((next.policy, next.demand.cpu), (Strategy::Probe, 1), "the old narrow-arm cooldown must not survive");
            assert_eq!(enqueue(&state, &req).0, Strategy::Probe);
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn evicting_a_cursor_with_no_feedback_cannot_resurrect_its_older_history() {
        let root = scratch("evicted-cursor");
        let state = Store::under(&root, TEST_BOOT.into());
        let key = "f".repeat(64);
        let req = request(&key);
        learned_at_original_capacity(&state, &key);
        assert_eq!(enqueue(&state, &req).0, Strategy::Learned);
        let (_, _, reduced) = enqueue_at(&state, &req, REDUCED);
        clear(&state);
        state
            .change(Wait::Admin, |q| {
                let profile = Profile::default();
                for id in 0..crate::schedule::types::PROFILES {
                    let other = format!("{id:064x}");
                    let slot = q.cadence.slot(&other, &profile, CAPACITY);
                    let ticket = q.issue()?;
                    q.cadence.reserve(&other, CAPACITY, slot, ticket)?;
                }
                Ok(((), true))
            })
            .unwrap();
        assert_eq!(forecast_at(&state, &req, CAPACITY).0.expected_ms, None);
        let (policy, _, origin) = enqueue(&state, &req);
        assert_eq!(policy, Strategy::Cold);
        let old_change = Observation { stability: Stability::CapacityChanged, ..success(REDUCED) };
        history::record_in_context(&state, &key, reduced, old_change).unwrap();
        history::record_in_context(&state, &key, origin, success(CAPACITY)).unwrap();
        assert_eq!(forecast_at(&state, &req, CAPACITY).0.expected_ms, Some(1000));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn only_the_last_stalled_descendant_releases_an_active_hold_early() {
        let mut rows = [Row { phase: Phase::Draining, io_stalled: true, ..Row::default() }, Row { io_hold_until: Some(2000), ..Row::default() }];
        assert!(!recovered(&mut rows, 500));
        assert_eq!(rows[1].io_hold_until, Some(2000));
        rows[0].io_stalled = false;
        assert!(recovered(&mut rows, 1000));
        rows[0].io_stalled = true;
        assert!(!recovered(&mut rows, 1500));
        assert_eq!(rows[1].io_hold_until, Some(1000));
    }
}
