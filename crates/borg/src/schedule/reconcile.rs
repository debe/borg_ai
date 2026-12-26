//! Issue and certification are separate queue generations. A revision is charged and authorized in
//! one of them, under the policy fence E that its owner keeps until the write can no longer land. No
//! persisted state authorizes a write: only the live issuer receives it, once, after publication.

mod revision;

use std::io;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::control::{self, Decision, Turn, Window};
use super::leaf::{self, Coverage, Leaf};
use super::protocol::{self, Claim, Evidence, Write};
use super::store::{Event, Queue, Snapshot, Wait, invalid};
use super::types::Readiness;
use super::{
    Change, Counters, Demand, Grant, Lease, Limits, Mail, Outcome, Pending, Phase, Process, Reason, Receipt, Row, Step, limits_for, platform, queue, report,
    run,
};
use crate::evolution::Guard;
use revision::{Certify, Completion};

/// The one authorized write, and the spending it was authorized against.
type Issued<'e> = Option<(Write<'e>, queue::Snapshot)>;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy)]
pub(super) struct Tick<'a> {
    pub lease: &'a Lease<'a>,
    pub child: Process,
    pub elapsed: Duration,
    pub sampled: Instant,
    pub counters: Counters,
    pub stalled: Option<bool>,
}

impl Tick<'_> {
    fn current(&self) -> bool {
        run::cancelled().is_none() && self.child.alive()
    }

    fn owned<'a>(&self, q: &'a mut Queue, grant: &Grant) -> io::Result<&'a mut Row> {
        let row = q.owned(self.lease.ticket(), self.lease.owner())?;
        if row.phase != Phase::Running || row.child != Some(self.child) || row.grant != *grant {
            return Err(invalid("lost running grant"));
        }
        Ok(row)
    }
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
struct Signals {
    coverage: Coverage,
    stalled: bool,
    readiness: Readiness,
}

impl Signals {
    /// Called with the writer lock held. A read before seeing this revision cannot confirm
    /// even an unchanged target: the effective cpuset may have changed before the post.
    fn check_mail(&mut self, row: &Row, verify: impl FnOnce() -> Coverage) {
        if row.mailbox.is_some() {
            self.coverage = verify();
            if self.coverage != Coverage::Exact {
                self.readiness = Readiness::default();
            }
        }
    }

    fn publish(self, row: &mut Row) -> bool {
        let dirty = row.record_coverage(self.coverage) || row.io_stalled != self.stalled || row.readiness != self.readiness;
        row.io_stalled = self.stalled;
        row.readiness = self.readiness;
        dirty
    }

    fn permits(self, pool: &super::Pool) -> bool {
        self.coverage == Coverage::Exact || (self.coverage == Coverage::Recallable && (pool.waiting || pool.over_budget))
    }
}

pub(super) struct Controller {
    pub grant: Grant,
    pub uncertain: bool,
    pub memory_pressure: bool,
    pub(super) escaped: bool,
    /// Some check could not place every worker inside the tree. Its peak may miss memory.
    gap: bool,
    window: Window,
    pending: Option<Arc<Claim>>,
    sent: bool,
    /// The queue still says `Issued`: neither certified nor given up.
    unsettled: bool,
    published: Signals,
    cache: Snapshot,
}

impl Controller {
    pub fn new(grant: &Grant) -> Self {
        Self {
            grant: *grant,
            uncertain: false,
            memory_pressure: false,
            escaped: false,
            gap: false,
            window: Window::default(),
            pending: None,
            sent: false,
            unsettled: false,
            published: Signals::default(),
            cache: Snapshot::default(),
        }
    }

    pub fn baseline(&mut self, counters: Counters) {
        self.window.sample(Duration::ZERO, counters, &self.grant, None);
    }

    pub(super) fn observe(&mut self, elapsed: Duration, counters: Counters, stalled: Option<bool>) {
        self.memory_pressure |= self.window.sample(elapsed, counters, &self.grant, stalled);
    }

    /// A restored leader mask says nothing about a surviving worker's inherited affinity.
    /// Remember the observation even if we lose the writer lock on this pass.
    fn evidence(&mut self, coverage: Coverage) -> Coverage {
        self.escaped |= coverage == Coverage::Escaped;
        self.gap |= coverage.drift();
        if !matches!(coverage, Coverage::Exact | Coverage::Ended) || self.escaped {
            self.uncertain = true;
            self.window.discard();
        }
        if self.escaped { Coverage::Escaped } else { coverage }
    }

    fn signals(&mut self, tick: &Tick<'_>, coverage: Coverage) -> Signals {
        self.observe(tick.elapsed, tick.counters, tick.stalled);
        Signals {
            coverage: self.evidence(coverage),
            stalled: tick.stalled == Some(true),
            readiness: Readiness {
                memory_ready: self.grant.current.memory_mib > self.grant.base.memory_mib && self.window.memory_ready(),
                cpu_blocked: self.grant.backend.live_cpu() && self.window.cpu_blocked(),
            },
        }
    }

    /// A worker of this job runs while its tree is empty, so the tree did not count it.
    pub fn strayed(&mut self) {
        self.gap = true;
    }

    /// No check saw work outside the tree. Work that left it and ended before the leader did is not
    /// looked for.
    pub fn whole(&self) -> bool {
        !self.gap && self.pending.is_none()
    }

    pub fn memory_threshold(&self) -> Option<u64> {
        let moving = self.pending.as_ref().is_some_and(|p| p.pending.from.memory_mib != p.pending.to.memory_mib);
        (!moving && !self.published.coverage.drift()).then_some(self.grant.current.memory_mib)
    }

    /// No actuation after exit or cancellation. Surviving workers still spend resources and
    /// can stall. Publish only transitions; never restore comparison eligibility after drift.
    pub fn check_drain(&mut self, tick: &Tick<'_>, leaf: Option<&Leaf>, leader_live: bool) -> io::Result<()> {
        self.observe(tick.elapsed, tick.counters, tick.stalled);
        let child = leader_live.then_some(tick.child);
        let coverage = self.evidence(leaf::retained(leaf, child, &self.grant, self.pending.as_ref().map(|claim| &claim.pending)));
        let stalled = tick.stalled == Some(true);
        let new_escape = self.escaped && self.published.coverage != Coverage::Escaped;
        // Nobody certifies after the exit. The larger charge stays, but others may plan beside it.
        let step = self.unsettled.then_some(if self.sent { Step::Unresolved } else { Step::NotSent });
        if step.is_some() || new_escape || self.published.coverage.drift() != coverage.drift() || self.published.stalled != stalled {
            tick.lease.submit(Wait::Admission(0), DrainSample { lease: tick.lease, coverage, stalled, step })?;
            self.unsettled = false;
            self.published.coverage = coverage;
            self.published.stalled = stalled;
        }
        Ok(())
    }

    fn needed(&mut self, tick: &Tick<'_>, flags: Signals, capacity: impl FnOnce() -> io::Result<Limits>) -> io::Result<bool> {
        if flags != self.published {
            return Ok(true);
        }
        let backend = self.grant.backend;
        if flags.coverage.drift() || !(backend.live_cpu() || backend.live_memory()) {
            return Ok(false);
        }
        if control::may_act(&self.window, &self.grant) {
            return Ok(true);
        }
        self.mail_or_recall(tick.lease, capacity)
    }

    // A stale waiter can cause a needless recheck, never suppress a decision. Even with the
    // same queue inode, a change to the live limits can require recalling a loan.
    fn mail_or_recall(&mut self, lease: &Lease<'_>, capacity: impl FnOnce() -> io::Result<Limits>) -> io::Result<bool> {
        let q = self.cache.poll(lease.store)?;
        let row = q.rows.iter().find(|r| r.ticket == lease.ticket()).ok_or_else(|| invalid("running ticket no longer present"))?;
        if row.mailbox.is_some() {
            return Ok(true);
        }
        if !control::recallable(&self.window, &self.grant) {
            return Ok(false);
        }
        let caps = capacity()?;
        let pool = queue::pool(&q.rows, &caps).for_job(&self.grant, &caps);
        Ok(pool.waiting || pool.over_budget)
    }

    /// The caller's empty `fence` receives E. It must outlive the returned write.
    pub(super) fn propose<'e>(
        &mut self,
        tick: &Tick<'_>,
        leaf: Option<&Leaf>,
        fence: &'e mut Option<Guard>,
        verify: impl Fn(&Grant) -> Coverage,
        capacity: impl Fn() -> io::Result<Limits>,
    ) -> io::Result<Issued<'e>> {
        let mut flags = self.signals(tick, verify(&self.grant));
        if !self.needed(tick, flags, &capacity)? {
            return Ok(None);
        }
        #[cfg(all(borg_scheduler_test, target_os = "linux"))]
        super::barriers::at("deciding")?;
        let (guard, locked) = tick.lease.fenced(Wait::Admission(0))?;
        let guard = &*fence.insert(guard);
        let issued = locked.submit(Observe { owner: self, tick, guard, leaf, flags: &mut flags, verify, capacity })?;
        self.published = flags;
        Ok(issued)
    }

    pub fn tick(&mut self, tick: &Tick<'_>, mut leaf: Option<&mut Leaf>, bracket: impl FnOnce(Counters, Counters)) -> io::Result<Option<Change>> {
        if self.pending.is_some() {
            self.observe(tick.elapsed, tick.counters, tick.stalled);
        } else {
            self.start(tick, leaf.as_deref_mut(), bracket)?;
        }
        let Some(claim) = self.pending.as_ref().map(Arc::clone) else { return Ok(None) };
        let leaf = leaf.ok_or_else(|| invalid("lost delegated control"))?;
        #[cfg(all(borg_scheduler_test, target_os = "linux"))]
        super::barriers::at("certifying")?;
        let (guard, locked) = tick.lease.fenced(Wait::Admission(0))?;
        let result = locked.submit(Certify { owner: self, guard: &guard, claim: &claim, tick, leaf })?;
        Ok(self.finish(tick, &claim, result))
    }

    /// Decide, publish and act under one E. Q is free again before the kernel write.
    fn start(&mut self, tick: &Tick<'_>, leaf: Option<&mut Leaf>, bracket: impl FnOnce(Counters, Counters)) -> io::Result<()> {
        let mut fence = None;
        let pinned = leaf.as_deref();
        let issued = self.propose(tick, pinned, &mut fence, |grant| leaf::running(pinned, tick.child, grant), || limits_for(0, pinned))?;
        let Some((write, spending)) = issued else { return Ok(()) };
        let claim = Arc::clone(write.claim());
        self.pending = Some(Arc::clone(&claim));
        self.sent = false;
        self.unsettled = true;
        #[cfg(all(borg_scheduler_test, target_os = "linux"))]
        super::barriers::at("issued")?;
        let leaf = leaf.ok_or_else(|| invalid("lost delegated control"))?;
        let pending = &claim.pending;
        let before = (pending.from.memory_mib != pending.to.memory_mib).then(|| leaf.sample());
        let result = self.act(tick, leaf, write, &spending);
        #[cfg(all(borg_scheduler_test, target_os = "linux"))]
        super::barriers::at("written")?;
        drop(fence);
        if let Some(before) = before {
            bracket(before, leaf.sample());
        }
        if let Err(e) = result {
            report(format_args!("J{} revision {} write refused: {e}", tick.lease.ticket(), pending.revision));
        }
        Ok(())
    }

    /// E excludes cooperating grants, policy publication and writes. A concurrent drain can only
    /// improve this bound. Private limits do not take E: re-read them immediately before the write.
    fn act(&mut self, tick: &Tick<'_>, leaf: &mut Leaf, write: Write<'_>, spending: &queue::Snapshot) -> io::Result<()> {
        let pending = &write.claim().pending;
        let room = pending.to.fits(pending.from) || limits_for(0, Some(leaf)).is_ok_and(|caps| spending.room(pending, &caps, true));
        if !tick.current() || !room {
            return Err(io::Error::other("capacity or ownership changed before write"));
        }
        let mut attempt = leaf::Attempt::default();
        let result = leaf.apply(write, (&tick.counters, tick.sampled), &mut attempt);
        self.sent = attempt.sent;
        self.evidence(attempt.coverage);
        result
    }

    /// Re-evaluate, including current pool and the operator's exact request, under the writer lock.
    fn decide<'e>(
        &self,
        q: &mut Queue,
        tick: &Tick<'_>,
        guard: &'e Guard,
        flags: Signals,
        pool: impl FnOnce(&mut [Row]) -> super::Pool,
    ) -> io::Result<(Issued<'e>, bool)> {
        let now = platform::now_ms()?;
        let row = tick.owned(q, &self.grant)?;
        if row.pending.is_some() {
            return Err(invalid("previous revision unresolved"));
        }
        let dirty = flags.publish(row);
        let mail = row.mailbox.take();
        let allowed = row.allowed;
        let mut pool = pool(&mut q.rows).held(q.absent.is_some());
        pool.free_ids = pool.free_ids.intersection(&allowed);
        let row = tick.owned(q, &self.grant)?;
        let (from, revision) = (row.grant.current, row.revision);
        let permitted = flags.permits(&pool) && !row.escaped;
        let turn = Turn { ticket: row.ticket, revision, permitted };
        // Too late to follow, but it neither delays a recall nor goes unanswered.
        let request = mail.filter(|m| m.expires > now).map(|m| m.target);
        let (issued, why) = match control::decide(turn, &self.window, &self.grant, &pool, request)? {
            Decision::Hold(why) => (None, why),
            Decision::Change(control::Change { to, cpu_ids, reason }) => {
                let revision = successor(revision, reason)?;
                self.issue(q, tick, guard, Pending { revision, from, to, cpu_ids, reason }, (flags.coverage, &pool))?
            }
        };
        let answered = issued.as_ref().is_some_and(|(write, _)| write.claim().pending.reason == Reason::Operator);
        if let Some(mail) = mail.filter(|_| !answered) {
            refusal(&mail, why, now, tick.lease.ticket(), from).deliver(&mut q.receipts, now);
        }
        let dirty = dirty || mail.is_some() || issued.is_some();
        Ok((issued, dirty))
    }

    /// Charge the revision first, so that the net judges the total it would leave behind.
    /// Every other outcome withdraws it from this unpublished generation.
    fn issue<'e>(
        &self,
        q: &mut Queue,
        tick: &Tick<'_>,
        guard: &'e Guard,
        pending: Pending,
        (coverage, pool): (Coverage, &super::Pool),
    ) -> io::Result<(Issued<'e>, &'static str)> {
        let boot = q.boot.clone();
        let row = tick.owned(q, &self.grant)?;
        let previous = std::mem::replace(&mut row.revision, pending.revision);
        row.pending = Some(pending);
        row.step = Some(Step::Issued);
        let room = available(&self.grant, &pending, pool);
        let spending = queue::snapshot(&q.rows);
        let row = tick.owned(q, &self.grant)?;
        let claim = Claim::new(&boot, row, pending)?;
        let refused = match protocol::issue(guard, &claim, tick.current(), room, Evidence::before(coverage, pending.reason))? {
            Ok(write) => return Ok((Some((write, spending)), "busy")),
            Err(protocol::Decision::Original) => "capacity",
            Err(_) => "drift",
        };
        row.revision = previous;
        row.pending = None;
        row.step = None;
        Ok((None, refused))
    }

    fn finish(&mut self, tick: &Tick<'_>, claim: &Claim, result: Completion) -> Option<Change> {
        self.unsettled = false;
        self.published.stalled = tick.stalled == Some(true);
        self.published.coverage = self.evidence(result.coverage);
        self.uncertain |= result.uncertain;
        // A fence is terminal for the owner; only the queue retains the union until drain.
        if result.retained && !self.escaped {
            return None;
        }
        self.pending = None;
        if let Some(change) = result.change {
            self.grant.current = claim.pending.to;
            self.grant.cpu_ids = claim.pending.cpu_ids;
            self.window.changed(result.elapsed, &change);
            if change.from.memory_mib != change.to.memory_mib {
                self.published.readiness.memory_ready = false;
            }
        }
        result.change
    }
}

struct Observe<'a, 'e, V, C> {
    owner: &'a mut Controller,
    tick: &'a Tick<'a>,
    guard: &'e Guard,
    leaf: Option<&'a Leaf>,
    flags: &'a mut Signals,
    verify: V,
    capacity: C,
}

impl<'e, V: Fn(&Grant) -> Coverage, C: Fn() -> io::Result<Limits>> Event for Observe<'_, 'e, V, C> {
    type Output = Issued<'e>;

    fn react(self, q: &mut Queue) -> io::Result<(Issued<'e>, bool)> {
        let Self { owner, tick, guard, leaf, flags, verify, capacity } = self;
        let row = tick.owned(q, &owner.grant)?;
        if row.escaped {
            flags.coverage = owner.evidence(Coverage::Escaped);
        } else {
            flags.check_mail(row, || owner.evidence(verify(&owner.grant)));
        }
        if !tick.current() || owner.escaped {
            let dirty = flags.publish(row);
            if owner.escaped
                && let Some(mail) = row.mailbox.take()
            {
                let reply = Receipt::new(row.ticket, mail.revision, Outcome::Refused, "drift", row.grant.current);
                reply.deliver(&mut q.receipts, platform::now_ms()?);
                return Ok((None, true));
            }
            return Ok((None, dirty));
        }
        let caps = capacity()?;
        let mut observed = false;
        let (issued, dirty) = owner.decide(q, tick, guard, *flags, |rows| leaf::checked_pool(rows, &caps, leaf, &mut observed).for_job(&owner.grant, &caps))?;
        if tick.owned(q, &owner.grant)?.escaped {
            flags.coverage = owner.evidence(Coverage::Escaped);
        }
        Ok((issued, dirty || observed))
    }
}

fn refusal(mail: &Mail, why: &str, now: u64, ticket: u64, grant: Demand) -> Receipt {
    let why = if mail.expires <= now { "expired" } else { why };
    let outcome = if why == "unchanged" { Outcome::Unchanged } else { Outcome::Refused };
    Receipt::new(ticket, mail.revision, outcome, why, grant)
}

/// An operator's request already took its revision when it was posted.
fn successor(revision: u64, reason: Reason) -> io::Result<u64> {
    if reason == Reason::Operator {
        return Ok(revision);
    }
    revision.checked_add(1).ok_or_else(|| invalid("revision exhausted"))
}

fn available(grant: &Grant, pending: &Pending, pool: &super::Pool) -> bool {
    if pending.to.fits(pending.from) {
        return true;
    }
    let new_ids = pending.cpu_ids.difference(&grant.cpu_ids);
    !pool.over_budget
        && !pool.drift
        && !pool.waiting
        && new_ids.difference(&pool.free_ids).is_empty()
        && new_ids.len() <= pool.spare.cpu
        && pending.to.memory_mib.saturating_sub(pending.from.memory_mib) <= pool.spare.memory_mib
}

struct DrainSample<'a> {
    lease: &'a Lease<'a>,
    coverage: Coverage,
    stalled: bool,
    /// What becomes of a change that was issued but never certified.
    step: Option<Step>,
}

impl Event for DrainSample<'_> {
    type Output = ();

    fn react(self, q: &mut Queue) -> io::Result<((), bool)> {
        let row = q.owned(self.lease.ticket(), self.lease.owner())?;
        let mut dirty = row.record_coverage(self.coverage) || row.io_stalled != self.stalled;
        if self.step.is_some() && row.step == Some(Step::Issued) {
            row.step = self.step;
            dirty = true;
        }
        row.io_stalled = self.stalled;
        Ok(((), dirty))
    }
}

struct Stop<'a> {
    lease: &'a Lease<'a>,
    escaped: bool,
}

impl Event for Stop<'_> {
    type Output = ();

    fn react(self, q: &mut Queue) -> io::Result<((), bool)> {
        q.stop(self.lease.ticket(), self.lease.owner(), self.escaped).map(|dirty| ((), dirty))
    }
}

pub(super) fn draining(lease: &Lease<'_>, escaped: bool) -> io::Result<()> {
    lease.submit(Wait::Admin, Stop { lease, escaped })
}
