//! A revision is charged and authorized in one published reaction, or it never existed. From then on
//! it owns the union until the original or the installed grant is certified.
//! PolicyFence leaves with Writing. It can return only after the physical write can no longer land.

use super::{Arc, Cell, ESCAPED, FENCE, LazyLock, Marks, Name, POOL, Rest, SubnetDef, Transition, definition, invalid, io, route};
use crate::evolution::Guard;
use crate::schedule::{Grant, LeafId, Pending, Phase, Process, Reason, Row, leaf::Coverage, store::Queue};

#[cfg(test)]
pub(super) mod proofs;

/// The old and proposed sides are immutable. The place determines ownership of the original,
/// their componentwise maximum and union, or the installed target. No persisted PID is a capability.
#[derive(Debug)]
pub(in crate::schedule) struct Claim {
    boot: String,
    ticket: u64,
    owner: Process,
    pub child: Process,
    pub leaf: LeafId,
    pub grant: Grant,
    pub pending: Pending,
}

impl Claim {
    pub fn new(boot: &str, row: &Row, pending: Pending) -> io::Result<Arc<Self>> {
        Ok(Arc::new(Self {
            boot: boot.to_owned(),
            ticket: row.ticket,
            owner: row.owner,
            child: row.child.ok_or_else(|| invalid("missing running child"))?,
            leaf: row.leaf.clone().ok_or_else(|| invalid("missing control identity"))?,
            grant: row.grant,
            pending,
        }))
    }

    pub fn matches(&self, q: &Queue, row: &Row) -> bool {
        self.boot == q.boot
            && self.ticket == row.ticket
            && self.owner == row.owner
            && Some(self.child) == row.child
            && Some(&self.leaf) == row.leaf.as_ref()
            && self.grant == row.grant
            && row.phase == Phase::Running
            && row.revision == self.pending.revision
            && row.pending == Some(self.pending)
    }
}

/// Not Clone or Deserialize. Its lifetime also prevents dropping E before consuming the write.
pub(in crate::schedule) struct Write<'e> {
    _fence: &'e Guard,
    claim: Arc<Claim>,
}

impl Write<'_> {
    pub fn claim(&self) -> &Arc<Claim> {
        &self.claim
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::schedule) enum Decision {
    Issue,
    Decline,
    Applied,
    Original,
    Excess,
    Hold,
    Fence,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::schedule) enum Evidence {
    Original,
    Recallable,
    Target,
    Partial,
    Escape,
}

impl Evidence {
    /// Before anything is sent. A narrower effective cpuset still permits a recall to the base.
    pub fn before(coverage: Coverage, reason: Reason) -> Self {
        match coverage {
            Coverage::Exact => Self::Original,
            Coverage::Escaped => Self::Escape,
            Coverage::Recallable if matches!(reason, Reason::Waiting | Reason::Budget) => Self::Recallable,
            _ => Self::Partial,
        }
    }

    fn port(self) -> Name {
        match self {
            Self::Original => ORIGINAL,
            Self::Recallable => BASE,
            Self::Target => TARGET,
            Self::Partial => PARTIAL,
            Self::Escape => LOST,
        }
    }
}

const FREE: Name = "FreeRevision";
const BUSY: Name = "Outstanding";
const WRITING: Name = "Writing";
const ROOM: Name = "Room";
const CUT: Name = "Withdrawn";
const LIVE: Name = "Live";
const STOP: Name = "Stop";
const ORIGINAL: Name = "ExactOriginal";
const BASE: Name = "IntactBase";
const TARGET: Name = "ExactTarget";
const PARTIAL: Name = "Partial";
const LOST: Name = "Outside";
const CURRENT: Name = "Current";
const ISSUED: Name = "Issued";
const REFUSED: Name = "Refused";
const DECLINED: Name = "Declined";
const HELD: Name = "Unresolved";
const FENCED: Name = "Fenced";
const APPLIED: Name = "Applied";
const EXCESS: Name = "InstalledExcess";

const RETURNED: Marks = &[POOL, FREE, FENCE];
const RETAINED: Marks = &[POOL, BUSY, FENCE];
const TAINTED: Marks = &[POOL, BUSY, FENCE, ESCAPED];
const UNTAKEN: Marks = &[POOL, FREE, FENCE, ESCAPED];
const SENDING: Marks = &[POOL, BUSY, WRITING];
const ISSUE_IN: Marks = &[POOL, FENCE, FREE, ROOM, CUT, LIVE, STOP, ORIGINAL, BASE, PARTIAL, LOST];
const CERTIFY_IN: Marks = &[POOL, FENCE, BUSY, ROOM, CUT, LIVE, STOP, ORIGINAL, TARGET, PARTIAL, LOST];

const ISSUE_OUT: &[Rest<Decision>] = &[
    Rest(ISSUED, Decision::Issue, SENDING),
    Rest(REFUSED, Decision::Original, RETURNED),
    Rest(DECLINED, Decision::Decline, RETURNED),
    Rest(FENCED, Decision::Fence, UNTAKEN),
];
const CERTIFY_OUT: &[Rest<Decision>] = &[
    Rest(APPLIED, Decision::Applied, RETURNED),
    Rest(EXCESS, Decision::Excess, RETURNED),
    Rest(REFUSED, Decision::Original, RETURNED),
    Rest(HELD, Decision::Hold, RETAINED),
    Rest(FENCED, Decision::Fence, TAINTED),
];

const ALLOWED: Name = "Allowed";
const BLOCKED: Name = "Blocked";
const STOPPED: Name = "Stopped";

/// Consume every permit before branching. The intermediate place owns them until one whole
/// output set is deposited. No inhibitor on an in-flight output, no executor priority assumption.
fn check(entry: Name, revision: Name) -> [Transition; 4] {
    [
        route::<Claim>("WithinBudget", (entry, ALLOWED), &[POOL, revision, FENCE, LIVE, ROOM], &[]),
        route::<Claim>("OverBudget", (entry, BLOCKED), &[POOL, revision, FENCE, LIVE, CUT], &[]),
        route::<Claim>("StopInBudget", (entry, STOPPED), &[POOL, revision, FENCE, STOP, ROOM], &[]),
        route::<Claim>("StopOverBudget", (entry, STOPPED), &[POOL, revision, FENCE, STOP, CUT], &[]),
    ]
}

/// One reaction takes the free revision, charges it and authorizes its write, or leaves all three.
/// Nothing is outstanding before Issued, so no other outcome has anything to retain.
fn issue_def() -> SubnetDef {
    let mut arcs = Vec::from(check(CURRENT, FREE));
    arcs.extend([
        route::<Claim>("Issue", (ALLOWED, ISSUED), &[ORIGINAL], SENDING),
        route::<Claim>("IssueRecall", (ALLOWED, ISSUED), &[BASE], SENDING),
        route::<Claim>("RefuseOnCut", (BLOCKED, REFUSED), &[ORIGINAL], RETURNED),
        route::<Claim>("DeclinePartial", (ALLOWED, DECLINED), &[PARTIAL], RETURNED),
        route::<Claim>("DeclineRecallOnCut", (BLOCKED, DECLINED), &[BASE], RETURNED),
        route::<Claim>("DeclinePartialOnCut", (BLOCKED, DECLINED), &[PARTIAL], RETURNED),
        route::<Claim>("DeclineOnStop", (STOPPED, DECLINED), &[ORIGINAL], RETURNED),
        route::<Claim>("DeclineRecallOnStop", (STOPPED, DECLINED), &[BASE], RETURNED),
        route::<Claim>("DeclinePartialOnStop", (STOPPED, DECLINED), &[PARTIAL], RETURNED),
        route::<Claim>("FenceOnEscape", (ALLOWED, FENCED), &[LOST], UNTAKEN),
        route::<Claim>("FenceOnCut", (BLOCKED, FENCED), &[LOST], UNTAKEN),
        route::<Claim>("FenceOnStop", (STOPPED, FENCED), &[LOST], UNTAKEN),
    ]);
    definition::<Claim, _>("Issue", CURRENT, ISSUE_IN, ISSUE_OUT, arcs)
}

fn certify_def() -> SubnetDef {
    let mut arcs = Vec::from(check(ISSUED, BUSY));
    arcs.extend([
        route::<Claim>("Certify", (ALLOWED, APPLIED), &[TARGET], RETURNED),
        route::<Claim>("AccountExcess", (BLOCKED, EXCESS), &[TARGET], RETURNED),
        route::<Claim>("NoCertificateOnStop", (STOPPED, HELD), &[TARGET], RETAINED),
        route::<Claim>("OriginalRetained", (ALLOWED, REFUSED), &[ORIGINAL], RETURNED),
        route::<Claim>("RefuseOnCut", (BLOCKED, REFUSED), &[ORIGINAL], RETURNED),
        route::<Claim>("KeepOnStop", (STOPPED, HELD), &[ORIGINAL], RETAINED),
        route::<Claim>("KeepPartialOnStop", (STOPPED, HELD), &[PARTIAL], RETAINED),
        route::<Claim>("KeepPartial", (ALLOWED, HELD), &[PARTIAL], RETAINED),
        route::<Claim>("KeepPartialOnCut", (BLOCKED, HELD), &[PARTIAL], RETAINED),
        route::<Claim>("FenceOnStop", (STOPPED, FENCED), &[LOST], TAINTED),
        route::<Claim>("FenceOnCut", (BLOCKED, FENCED), &[LOST], TAINTED),
        route::<Claim>("FenceOnEscape", (ALLOWED, FENCED), &[LOST], TAINTED),
    ]);
    definition::<Claim, _>("Certify", ISSUED, CERTIFY_IN, CERTIFY_OUT, arcs)
}

type Machine = Cell<Claim, Decision>;
static ISSUE: LazyLock<Machine> = LazyLock::new(|| Cell::compile(&issue_def(), CURRENT, ISSUE_IN, ISSUE_OUT));
static CERTIFY: LazyLock<Machine> = LazyLock::new(|| Cell::compile(&certify_def(), ISSUED, CERTIFY_IN, CERTIFY_OUT));

pub(super) fn prepare() {
    for cell in [&ISSUE, &CERTIFY] {
        LazyLock::force(cell);
    }
}

fn budget(room: bool) -> Name {
    if room { ROOM } else { CUT }
}

fn facts(revision: Name, live: bool, room: bool, evidence: Evidence) -> [Name; 6] {
    [POOL, revision, FENCE, if live { LIVE } else { STOP }, budget(room), evidence.port()]
}

/// The caller already holds E and keeps it borrowed until the returned write is spent.
pub(in crate::schedule) fn issue<'e>(
    guard: &'e Guard,
    claim: &Arc<Claim>,
    live: bool,
    room: bool,
    evidence: Evidence,
) -> io::Result<Result<Write<'e>, Decision>> {
    let result = ISSUE.run(claim, &facts(FREE, live, room, evidence))?;
    Ok(if result == Decision::Issue { Ok(Write { _fence: guard, claim: Arc::clone(claim) }) } else { Err(result) })
}

pub(in crate::schedule) fn certify(_guard: &Guard, claim: &Arc<Claim>, live: bool, room: bool, evidence: Evidence) -> io::Result<Decision> {
    CERTIFY.run(claim, &facts(BUSY, live, room, evidence))
}
