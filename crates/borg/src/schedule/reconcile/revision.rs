//! Certification: the owner projects independent facts under a fresh E → Q. An issued revision can
//! settle here, any number of times until it is resolved, but never be issued again.

use std::io;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::{Controller, Tick};
use crate::evolution::Guard;
use crate::schedule::leaf::{self, Coverage, Leaf};
use crate::schedule::protocol::{self, Claim, Decision, Evidence};
use crate::schedule::store::{Event, Queue, invalid};
use crate::schedule::{Change, Grant, Limits, Outcome, Pending, Reason, Receipt, Row, Step, limits_for, platform, queue};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Readback {
    Target,
    Original,
    Held(Coverage),
}

impl Readback {
    fn observe(leaf: &Leaf, claim: &Claim) -> Self {
        let p = &claim.pending;
        let proposed = Grant { current: p.to, cpu_ids: p.cpu_ids, ..claim.grant };
        let requested = leaf::running(Some(leaf), claim.child, &proposed);
        match requested {
            Coverage::Exact => Self::Target,
            Coverage::Escaped => Self::Held(Coverage::Escaped),
            _ => readback(leaf::running(Some(leaf), claim.child, &claim.grant), requested, p.to.fits(p.from)),
        }
    }

    fn evidence(self) -> Evidence {
        match self {
            Self::Original => Evidence::Original,
            Self::Target => Evidence::Target,
            Self::Held(Coverage::Escaped) => Evidence::Escape,
            Self::Held(_) => Evidence::Partial,
        }
    }

    fn coverage(self) -> Coverage {
        match self {
            Self::Held(coverage) => coverage,
            Self::Original | Self::Target => Coverage::Exact,
        }
    }
}

/// A narrow readback proves neither side, but can still be covered by the larger charge.
pub(super) fn readback(old: Coverage, requested: Coverage, returning: bool) -> Readback {
    if old == Coverage::Escaped || requested == Coverage::Escaped {
        Readback::Held(Coverage::Escaped)
    } else if old == Coverage::Exact {
        Readback::Original
    } else if returning {
        Readback::Held(old)
    } else {
        Readback::Held(requested)
    }
}

pub(super) struct Completion {
    pub change: Option<Change>,
    pub elapsed: Duration,
    pub coverage: Coverage,
    pub uncertain: bool,
    pub retained: bool,
}

pub(super) struct Certify<'a> {
    pub owner: &'a mut Controller,
    pub tick: &'a Tick<'a>,
    pub guard: &'a Guard,
    pub claim: &'a Arc<Claim>,
    pub leaf: &'a Leaf,
}

impl Event for Certify<'_> {
    type Output = Completion;

    fn react(self, q: &mut Queue) -> io::Result<(Completion, bool)> {
        let Self { owner, tick, guard, claim, leaf } = self;
        if leaf.id() != &claim.leaf {
            return Err(invalid("lost pinned job identity"));
        }
        let row = tick.owned(q, &owner.grant)?;
        let escaped = owner.escaped || row.escaped;
        let mut observed = false;
        let peers = leaf::peers_hold(&mut q.rows, Some(tick.lease.ticket()), None, &mut observed);
        let limits = limits_for(0, Some(leaf)).ok();
        let seen = if escaped { Readback::Held(Coverage::Escaped) } else { Readback::observe(leaf, claim) };
        // The in-memory witness must survive a failed publication. It cannot grant anything.
        owner.evidence(seen.coverage());
        let facts = Facts { seen, peers, limits, sent: owner.sent, at: Instant::now() };
        let (result, dirty) = Review { tick, guard, claim, facts }.react(q)?;
        Ok((result, observed || dirty))
    }
}

pub(super) struct Facts {
    pub seen: Readback,
    pub peers: bool,
    pub limits: Option<Limits>,
    pub sent: bool,
    pub at: Instant,
}

pub(super) struct Review<'a> {
    pub tick: &'a Tick<'a>,
    pub guard: &'a Guard,
    pub claim: &'a Arc<Claim>,
    pub facts: Facts,
}

impl Event for Review<'_> {
    type Output = Completion;

    fn react(mut self, q: &mut Queue) -> io::Result<(Completion, bool)> {
        let index = q.rows.binary_search_by_key(&self.tick.lease.ticket(), |r| r.ticket).map_err(|_| invalid("lost revision"))?;
        let row = &q.rows[index];
        self.validate(q, row)?;
        if row.escaped {
            self.facts.seen = Readback::Held(Coverage::Escaped);
        }
        let room = self.room(&queue::snapshot(&q.rows));
        let decision = protocol::certify(self.guard, self.claim, self.tick.current(), room && self.facts.sent, self.facts.seen.evidence())?;
        self.settle(q, index, decision, room)
    }
}

impl Review<'_> {
    fn validate(&self, q: &Queue, row: &Row) -> io::Result<()> {
        if self.tick.child != row.child.ok_or_else(|| invalid("lost child"))? || self.tick.lease.owner() != row.owner || !self.claim.matches(q, row) {
            return Err(invalid("stale revision identity"));
        }
        if !matches!(row.step, Some(Step::Issued | Step::Unresolved | Step::NotSent)) {
            return Err(invalid("closed revision"));
        }
        Ok(())
    }

    fn room(&self, spending: &queue::Snapshot) -> bool {
        let p = &self.claim.pending;
        p.to.fits(p.from) || (self.facts.peers && self.facts.limits.as_ref().is_some_and(|limits| spending.room(p, limits, false)))
    }

    fn settle(&self, q: &mut Queue, index: usize, decision: Decision, room: bool) -> io::Result<(Completion, bool)> {
        let row = &mut q.rows[index];
        let pending = self.claim.pending;
        let coverage = self.facts.seen.coverage();
        let stalled = self.tick.stalled == Some(true);
        let mut dirty = row.record_coverage(coverage);
        dirty |= std::mem::replace(&mut row.io_stalled, stalled) != stalled;
        let elapsed = self.tick.elapsed.saturating_add(self.facts.at.duration_since(self.tick.sampled));
        let mut done = Completion { change: None, elapsed, coverage, uncertain: true, retained: false };
        let (outcome, why) = match decision {
            Decision::Hold => {
                let step = if self.facts.sent { Step::Unresolved } else { Step::NotSent };
                dirty |= row.step.replace(step) != Some(step);
                done.retained = true;
                return Ok((done, dirty));
            }
            Decision::Fence => {
                row.step = Some(Step::Fenced);
                done.retained = true;
                (Outcome::Unconfirmed, "escape")
            }
            // The recheck between publication and the write saw the room go: nothing was sent.
            Decision::Original => {
                done.uncertain = self.facts.sent;
                (Outcome::Refused, if room || self.facts.sent { "denied" } else { "capacity" })
            }
            Decision::Applied | Decision::Excess => {
                done.change = Some(commit(row, pending, u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX))?);
                done.uncertain = decision == Decision::Excess;
                if done.uncertain { (Outcome::Unconfirmed, "capacity") } else { (Outcome::Applied, "operator") }
            }
            Decision::Issue | Decision::Decline => return Err(invalid("invalid settlement disposition")),
        };
        if !done.retained {
            row.pending = None;
            row.step = None;
        }
        if pending.reason == Reason::Operator {
            let reply = Receipt::new(row.ticket, pending.revision, outcome, why, row.grant.current);
            reply.deliver(&mut q.receipts, platform::now_ms()?);
        }
        Ok((done, true))
    }
}

fn commit(row: &mut Row, pending: Pending, elapsed_ms: u64) -> io::Result<Change> {
    let Pending { revision, from, to, cpu_ids, reason } = pending;
    let change = Change { revision, from, to, reason, elapsed_ms };
    row.changes = row.changes.checked_add(1).ok_or_else(|| invalid("change count exhausted"))?;
    row.grant.current = to;
    row.grant.cpu_ids = cpu_ids;
    row.last_change = Some(change);
    if from.memory_mib != to.memory_mib {
        row.readiness.memory_ready = false;
    }
    Ok(change)
}
