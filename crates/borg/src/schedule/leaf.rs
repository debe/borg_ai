//! Owned cgroup accounting and controls. macOS has none: there a job is the list of its processes, which are measured
//! one by one (darwin.rs), and its placement stays advisory.

use std::time::Instant;

/// The counter baseline and its monotonic instant must travel together to the pre-write PSI check.
pub(super) type Reading<'a> = (&'a super::Counters, Instant);

/// Coverage is an observation, not an I/O result. In particular, a failed final membership
/// check can be the only evidence of an escape before the leader returns.
#[derive(Default)]
pub(super) struct Attempt {
    pub coverage: Coverage,
    pub sent: bool,
}

/// What a view finds when it looks at a job.
pub(super) struct Look {
    /// The CPU time was read between these two.
    pub begun: Instant,
    pub done: Instant,
    pub cpu_used_us: Option<u64>,
    pub memory_bytes: Option<u64>,
}

/// How much of a job's shared memory is really there, from the last time that was looked up.
#[cfg(target_os = "linux")]
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Share {
    /// This much was there, of this much counted.
    part: Option<(u64, u64)>,
    next: Option<Instant>,
}

#[cfg(target_os = "linux")]
impl Share {
    /// Baseline: looking it up takes at most one part in this many of the time while the job stays as it is. It took 2 to 4 ms for 600 MB, and half a
    /// second for 32 processes that share 4 GB.
    const REST: u32 = 50;

    /// Baseline: if the counted memory changed by more than one part in this many, other processes may have it now.
    const CHANGE: u64 = 4;

    fn due(&self, now: Instant, counted: u64) -> bool {
        self.next.is_none_or(|next| now >= next) || self.part.is_none_or(|(_, of)| counted.abs_diff(of) > of / Self::CHANGE)
    }

    fn learn(&mut self, there: u64, counted: u64, began: Instant, done: Instant) {
        self.part = Some((there, counted));
        self.next = done.checked_add(done.saturating_duration_since(began).saturating_mul(Self::REST));
    }

    /// As much of `counted` as was there the last time, or all of it.
    fn of(&self, counted: u64) -> u64 {
        let Some((there, of)) = self.part else { return counted };
        let part = (u128::from(counted) * u128::from(there)).checked_div(u128::from(of));
        part.and_then(|part| u64::try_from(part).ok()).unwrap_or(counted)
    }
}

/// A narrower grant still fits the reservation but cannot train a fixed-width comparison.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Coverage {
    #[default]
    Exact,
    #[cfg_attr(target_os = "macos", allow(dead_code, reason = "only a cgroup can hold less than it was granted"))]
    Contained,
    /// Both masks still contain the base. Returning the loan cannot add a CPU.
    Recallable,
    /// The command has just ended, so it proves nothing about where it was. That is no drift, but no leave to act
    /// either. The controls hold for what it left behind.
    #[cfg_attr(target_os = "macos", allow(dead_code, reason = "only a cgroup or a mask can be asked of a process"))]
    Ended,
    Drift,
    /// A live task escaped its reservation. Its descendants may have inherited the escape.
    Escaped,
}

impl Coverage {
    pub fn drift(self) -> bool {
        matches!(self, Self::Drift | Self::Escaped)
    }
}

impl super::Row {
    /// Any observer can fence an escape under the writer lock. Even an exact later readback
    /// by the supervisor cannot undo it. Ordinary control drift remains recoverable.
    pub(super) fn record_coverage(&mut self, coverage: Coverage) -> bool {
        let escaped = !self.escaped && coverage == Coverage::Escaped;
        self.escaped |= escaped;
        let drift = self.escaped || coverage.drift();
        let changed = self.control_drift != drift || escaped;
        self.control_drift = drift;
        changed
    }
}

/// A leader that is still alive during cancellation must still be in the charged tree.
/// After its exit the leaf controls alone cover its remaining contained descendants.
pub(super) fn retained(leaf: Option<&Leaf>, child: Option<super::Process>, grant: &super::Grant, pending: Option<&super::Pending>) -> Coverage {
    #[cfg(target_os = "linux")]
    let placement = child.map_or(Coverage::Exact, |child| linux::placement(leaf, child, grant));
    #[cfg(target_os = "macos")]
    let (placement, _) = (Coverage::Exact, child);
    if placement.drift() {
        return placement;
    }
    match leaf.map(|leaf| leaf.coverage(grant, pending)) {
        Some(Coverage::Exact) => placement,
        Some(controls) => controls,
        None if grant.backend.live_cpu() || grant.backend.live_memory() => Coverage::Drift,
        None => placement,
    }
}

fn observed(row: &super::Row, pinned: Option<&Leaf>) -> Coverage {
    let child = row.child.filter(|child| row.phase == super::Phase::Running && child.alive());
    let opened;
    let leaf = match &row.leaf {
        None => None,
        Some(id) if pinned.is_some_and(|leaf| leaf.id() == id) => pinned,
        Some(_) => {
            opened = Leaf::open(row).ok();
            opened.as_ref()
        }
    };
    retained(leaf, child, &row.grant, row.pending.as_ref())
}

/// Reopen by identity before lending spare capacity, even when only descendants remain.
/// A refusal must publish any newly witnessed escape in the same transaction.
pub(super) fn charges_hold(rows: &mut [super::Row], pinned: Option<&Leaf>, dirty: &mut bool) -> bool {
    peers_hold(rows, None, pinned, dirty)
}

/// Inspect every peer, including when an earlier observation already rules out growth. An issued
/// change is no drift: its row is charged for both sides of it, and the kernel must stay within them.
/// The addressed owner has a separate, exact two-sided readback during reconciliation.
pub(super) fn peers_hold(rows: &mut [super::Row], except: Option<u64>, pinned: Option<&Leaf>, dirty: &mut bool) -> bool {
    let mut covered = true;
    for row in rows.iter_mut().filter(|r| r.child.is_some() && Some(r.ticket) != except) {
        let coverage = observed(row, pinned);
        if coverage == Coverage::Escaped {
            *dirty |= row.record_coverage(coverage);
        }
        // A job removes its group before its row. With nobody left, there is nothing to cover.
        let over = coverage == Coverage::Drift && row.drained().unwrap_or(false);
        covered &= (over || !coverage.drift()) && !row.control_drift;
    }
    covered
}

/// Both posting and claiming a resize require current kernel evidence under the queue lock.
/// A change in flight still counts as drift here: no new growth is decided beside it.
pub(super) fn checked_pool(rows: &mut [super::Row], limits: &super::Limits, pinned: Option<&Leaf>, dirty: &mut bool) -> super::Pool {
    let mut pool = super::queue::pool(rows, limits);
    pool.drift |= !charges_hold(rows, pinned, dirty);
    pool
}

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub(super) use linux::{Creation, Leaf, Manager, Nest, Pace, Scope, Sight, ready, remove_retired, retains, running};

#[cfg(target_os = "macos")]
mod darwin;
#[cfg(any(test, target_os = "macos"))]
#[cfg_attr(target_os = "linux", allow(dead_code, reason = "only macOS asks about each process, the decisions are tested here too"))]
mod tree;

#[cfg(target_os = "macos")]
mod advisory {
    use std::io;

    use super::Leaf;
    use crate::schedule::{Backend, Grant, LeafId, Process, Row};

    /// No group here can give way to another one, so nothing is lent and none is ever found. It is not an empty enum: to
    /// the compiler everything after a call that returns one would be unreachable.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(in crate::schedule) struct Manager;

    impl Manager {
        pub(in crate::schedule) fn find() -> Option<Self> {
            None
        }

        pub(in crate::schedule) fn holds(&self, _leaf: &LeafId) -> bool {
            false
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(in crate::schedule) enum Pace {
        Share,
        Idle,
        Barely,
    }

    #[derive(Debug)]
    pub(in crate::schedule) enum Scope {}

    impl Scope {
        pub(in crate::schedule) fn make(_manager: &Manager, _ticket: u64) -> Option<Self> {
            None
        }

        pub(in crate::schedule) fn guard(&self) -> u32 {
            match *self {}
        }

        pub(in crate::schedule) fn take_in(&self, _child: u32) -> io::Result<()> {
            match *self {}
        }

        pub(in crate::schedule) fn hold(&self, _pace: Pace) -> io::Result<()> {
            match *self {}
        }
    }

    pub(in crate::schedule) fn running(_leaf: Option<&Leaf>, _child: Process, grant: &Grant) -> super::Coverage {
        if grant.backend == Backend::Advisory { super::Coverage::Exact } else { super::Coverage::Drift }
    }

    pub(in crate::schedule) fn remove_retired(_owner: Process, _ticket: u64, _id: &LeafId) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub(in crate::schedule) fn retains(row: &Row) -> bool {
        row.leaf.is_some()
    }
}

#[cfg(target_os = "macos")]
pub(super) use advisory::{Manager, Pace, Scope, remove_retired, retains, running};
#[cfg(target_os = "macos")]
pub(super) use darwin::{Leaf, Sight};
