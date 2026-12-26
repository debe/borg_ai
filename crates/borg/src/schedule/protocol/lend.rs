//! Idle CPUs that others have reserved. `Lending` lets the next waiter start on them: that takes its memory out of the
//! pool and no CPU, so whoever is in line before it finds as many CPUs as without it. `Promotion` takes place after
//! the admission net granted a borrower CPUs of its own: only what the kernel confirmed keeps them, else they go back
//! and the borrower leaves the line. So it can hold up nobody behind it either.

use super::{Arc, CLAIM, Cell, LazyLock, Marks, Name, POOL, Rest, SubnetDef, Transition, definition, discard, io, route};

#[cfg(test)]
mod proofs;

const SHORT: Name = "Short";
const MEMORY: Name = "MemoryBesideTheLine";
const NO_MEMORY: Name = "MemoryOfTheLine";
const IDLE: Name = "ReservedButIdle";
const IN_USE: Name = "InUseOrUnknown";
const CALM: Name = "PressureLow";
const PRESSED: Name = "PressureHighOrUnknown";
const SEEN: Name = "LastLoanSeen";
const RECENT: Name = "LoanTooRecent";
const LENT: Name = "Lent";
const NOT_LENT: Name = "NotLent";
/// Only the memory of the borrower.
const LOAN: Name = "MemoryClaim";

const LEND_IN: Marks = &[POOL, MEMORY, NO_MEMORY, IDLE, IN_USE, CALM, PRESSED, SEEN, RECENT];
const LEND_OUT: &[Rest<bool>] = &[Rest(LENT, true, &[POOL, LOAN]), Rest(NOT_LENT, false, &[POOL])];

const OFFERED: Name = "Offered";
const HOLDS: Name = "KernelHoldsShare";
const FAILED: Name = "KernelRefused";
const PROMOTED: Name = "Promoted";
const STAYS: Name = "Stays";

const PROMOTE_IN: Marks = &[CLAIM, HOLDS, FAILED];
/// The claim is what the admission net made of the pool's one update token. It is given back to the pool or kept.
const PROMOTE_OUT: &[Rest<bool>] = &[Rest(PROMOTED, true, &[CLAIM]), Rest(STAYS, false, &[POOL])];

/// What is known when a waiter lacks CPUs, measured under the queue lock. Nothing unknown counts as true.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::schedule) struct Idle {
    /// The memory it needs is free on top of what everybody before it in line needs.
    pub memory: bool,
    /// Enough reserved CPUs are idle, and nobody before it in line could take them the same way.
    pub cpus: bool,
    pub calm: bool,
    /// What the last borrower does to the others can be seen by now.
    pub seen: bool,
}

fn lend_def() -> SubnetDef {
    let to = |name, exit, take: &[Name], give| route::<u64>(name, (SHORT, exit), take, give);
    let refusals = [("KeepMemory", NO_MEMORY), ("KeepCpus", IN_USE), ("AwaitCalm", PRESSED), ("AwaitEffect", RECENT)];
    let arcs: Vec<Transition> = std::iter::once(to("Lend", LENT, &[POOL, MEMORY, IDLE, CALM, SEEN], &[POOL, LOAN]))
        .chain(refusals.map(|(name, fact)| to(name, NOT_LENT, &[POOL, fact], &[POOL])))
        .chain(LEND_IN.iter().filter(|&&fact| fact != POOL).map(|&fact| discard(fact, NOT_LENT)))
        .collect();
    definition::<u64, _>("Lending", SHORT, LEND_IN, LEND_OUT, arcs)
}

fn promote_def() -> SubnetDef {
    let arcs =
        [route::<u64>("KeepShare", (OFFERED, PROMOTED), &[CLAIM, HOLDS], &[CLAIM]), route::<u64>("ReturnShare", (OFFERED, STAYS), &[CLAIM, FAILED], &[POOL])];
    definition::<u64, _>("Promotion", OFFERED, PROMOTE_IN, PROMOTE_OUT, arcs)
}

static LEND: LazyLock<Cell<u64, bool>> = LazyLock::new(|| Cell::compile(&lend_def(), SHORT, LEND_IN, LEND_OUT));
static PROMOTE: LazyLock<Cell<u64, bool>> = LazyLock::new(|| Cell::compile(&promote_def(), OFFERED, PROMOTE_IN, PROMOTE_OUT));

pub(super) fn prepare() {
    LazyLock::force(&LEND);
    LazyLock::force(&PROMOTE);
}

fn facts(idle: Idle) -> [Name; 5] {
    let one = |fact, yes, no| if fact { yes } else { no };
    [POOL, one(idle.memory, MEMORY, NO_MEMORY), one(idle.cpus, IDLE, IN_USE), one(idle.calm, CALM, PRESSED), one(idle.seen, SEEN, RECENT)]
}

/// Whether the waiter `ticket` starts on idle CPUs of others.
pub(in crate::schedule) fn lend(ticket: u64, idle: Idle) -> io::Result<bool> {
    LEND.run(&Arc::new(ticket), &facts(idle))
}

/// Whether the borrower `ticket` keeps the share it was granted. `held` is what the kernel said about it.
pub(in crate::schedule) fn promote(ticket: u64, held: bool) -> io::Result<bool> {
    PROMOTE.run(&Arc::new(ticket), &[CLAIM, if held { HOLDS } else { FAILED }])
}
