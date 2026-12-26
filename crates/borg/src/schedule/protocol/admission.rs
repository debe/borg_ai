//! One waiter's turn in the ordered scan. A blocked waiter pays a pass to let the scan go on; without
//! one the scan ends there. The payment stays outside the queue until the winner's grant is
//! committed, so a poll, a storage hold or a refused attempt spends nothing.

use std::sync::{Arc, LazyLock};

use super::{CLAIM, Cell, Marks, Name, POOL, Rest, SubnetDef, Transition, definition, io, route};
use crate::schedule::store::invalid;
use crate::schedule::{Demand, Process, Row};

#[cfg(test)]
mod proofs;

pub(super) const TURN: Name = "Turn";
/// The two consumable passes, as one token that moves down per payment.
pub(super) const BOTH: Name = "BothPasses";
pub(super) const LAST: Name = "LastPass";
pub(super) const SPENT: Name = "PassesSpent";
pub(super) const BLOCKED: Name = "Blocked";
const STALLED: Name = "StorageStalled";
pub(super) const FITS: Name = "OwnFit";
const UNCOVERED: Name = "OwnFitPeerEscaped";
pub(super) const FOREIGN: Name = "AnotherOwnersFit";
pub(super) const SKIPPED: Name = "Skipped";
pub(super) const GRANTED: Name = "Granted";
const DEFERRED: Name = "Deferred";
pub(super) const STOPPED: Name = "Stopped";

const IN: Marks = &[POOL, BOTH, LAST, SPENT, BLOCKED, STALLED, FITS, UNCOVERED, FOREIGN];
/// A grant turns the pool's one update token into the claim: no scan can grant twice.
const OUT: &[Rest<Verdict>] = &[
    Rest(SKIPPED, Verdict::Skip(1), &[POOL, LAST]),
    Rest(SKIPPED, Verdict::Skip(2), &[POOL, SPENT]),
    Rest(GRANTED, Verdict::Grant, &[CLAIM]),
    Rest(DEFERRED, Verdict::Defer, &[POOL, BOTH]),
    Rest(DEFERRED, Verdict::Defer, &[POOL, LAST]),
    Rest(DEFERRED, Verdict::Defer, &[POOL, SPENT]),
    Rest(STOPPED, Verdict::Stop, &[POOL, BOTH]),
    Rest(STOPPED, Verdict::Stop, &[POOL, LAST]),
    Rest(STOPPED, Verdict::Stop, &[POOL, SPENT]),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    /// How many passes the waiter has then spent.
    Skip(u8),
    Grant,
    Defer,
    Stop,
}

type Waiter = (u64, Process, Demand);

/// Independent facts about one waiter, measured under the queue lock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::schedule) enum Fact {
    Blocked,
    Stalled,
    Fits,
    Uncovered,
    Foreign,
}

impl Fact {
    fn port(self) -> Name {
        match self {
            Self::Blocked => BLOCKED,
            Self::Stalled => STALLED,
            Self::Fits => FITS,
            Self::Uncovered => UNCOVERED,
            Self::Foreign => FOREIGN,
        }
    }
}

/// An uncommitted payment. Only a committed grant may write it back to the queue.
#[derive(Debug)]
pub(in crate::schedule) struct Skip {
    pub ticket: u64,
    pub spent: u8,
}

/// The right to start one waiter, once.
#[derive(Debug)]
pub(in crate::schedule) struct Admit {
    pub ticket: u64,
}

#[derive(Debug)]
pub(in crate::schedule) enum Turn {
    Continue(Skip),
    Grant(Admit),
    Defer,
    Stop,
}

pub(super) fn definition_of() -> SubnetDef {
    let to = |name, exit, passes, fact, give| route::<Waiter>(name, (TURN, exit), &[POOL, passes, fact], give);
    let arcs: [Transition; 15] = [
        to("SpendFirstPass", SKIPPED, BOTH, BLOCKED, &[POOL, LAST]),
        to("SpendLastPass", SKIPPED, LAST, BLOCKED, &[POOL, SPENT]),
        to("DrainForWaiter", STOPPED, SPENT, BLOCKED, &[POOL, SPENT]),
        to("GrantUnpassed", GRANTED, BOTH, FITS, &[CLAIM]),
        to("GrantPassedOnce", GRANTED, LAST, FITS, &[CLAIM]),
        to("GrantPassedTwice", GRANTED, SPENT, FITS, &[CLAIM]),
        to("DeferUnpassed", DEFERRED, BOTH, STALLED, &[POOL, BOTH]),
        to("DeferPassedOnce", DEFERRED, LAST, STALLED, &[POOL, LAST]),
        to("DeferPassedTwice", DEFERRED, SPENT, STALLED, &[POOL, SPENT]),
        to("RefuseUnpassed", STOPPED, BOTH, UNCOVERED, &[POOL, BOTH]),
        to("RefusePassedOnce", STOPPED, LAST, UNCOVERED, &[POOL, LAST]),
        to("RefusePassedTwice", STOPPED, SPENT, UNCOVERED, &[POOL, SPENT]),
        to("LeaveUnpassed", STOPPED, BOTH, FOREIGN, &[POOL, BOTH]),
        to("LeavePassedOnce", STOPPED, LAST, FOREIGN, &[POOL, LAST]),
        to("LeavePassedTwice", STOPPED, SPENT, FOREIGN, &[POOL, SPENT]),
    ];
    definition::<Waiter, _>("Admission", TURN, IN, OUT, arcs)
}

static ADMISSION: LazyLock<Cell<Waiter, Verdict>> = LazyLock::new(|| Cell::compile(&definition_of(), TURN, IN, OUT));

pub(super) fn prepare() {
    LazyLock::force(&ADMISSION);
}

pub(in crate::schedule) fn turn(row: &Row, fact: Fact) -> io::Result<Turn> {
    let passes = *[BOTH, LAST, SPENT].get(usize::from(row.bypasses)).ok_or_else(|| invalid("waiter passed too often"))?;
    let waiter = Arc::new((row.ticket, row.owner, row.request));
    Ok(match ADMISSION.run(&waiter, &[POOL, passes, fact.port()])? {
        Verdict::Skip(spent) => Turn::Continue(Skip { ticket: row.ticket, spent }),
        Verdict::Grant => Turn::Grant(Admit { ticket: row.ticket }),
        Verdict::Defer => Turn::Defer,
        Verdict::Stop => Turn::Stop,
    })
}
