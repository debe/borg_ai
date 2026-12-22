//! Owned cgroup accounting and controls. Unsupported platforms keep static/advisory placement.

/// The counter baseline and its monotonic instant must travel together to the pre-write PSI check.
pub(super) type Reading<'a> = (&'a super::Counters, std::time::Instant);

/// Coverage is an observation, not an I/O result. In particular, a failed final membership
/// check can be the only evidence of an escape before the leader returns.
#[derive(Default)]
pub(super) struct Attempt {
    pub coverage: Coverage,
    pub sent: bool,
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
    if let Some(child) = child {
        let placement = linux::placement(leaf, child, grant);
        if placement.drift() {
            return placement;
        }
    }
    #[cfg(target_os = "macos")]
    let _ = child;
    match leaf {
        Some(leaf) => leaf.coverage(grant, pending),
        None if grant.backend.live_cpu() || grant.backend.live_memory() => Coverage::Drift,
        None => Coverage::Exact,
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
pub(super) use linux::{Creation, Leaf, Nest, ready, remove_retired, retains, running};

#[cfg(target_os = "macos")]
mod advisory {
    use std::io;

    use crate::schedule::{Backend, Counters, Grant, LeafId, Pending, Process, Row};

    pub(in crate::schedule) struct Leaf(LeafId);

    fn unavailable() -> io::Error {
        io::Error::new(io::ErrorKind::Unsupported, "job cgroups are unavailable")
    }

    impl Leaf {
        pub(in crate::schedule) fn create(_owner: Process, _ticket: u64, _sibling: bool, _key: blake3::Hash) -> io::Result<Option<Self>> {
            Err(unavailable())
        }

        pub(in crate::schedule) fn claim(_owner: Process, _ticket: u64, _id: LeafId) -> io::Result<Self> {
            Err(unavailable())
        }

        pub(in crate::schedule) fn killer(&self) -> io::Result<Option<std::fs::File>> {
            Err(unavailable())
        }

        pub(in crate::schedule) fn open(_row: &Row) -> io::Result<Self> {
            Err(unavailable())
        }

        pub(in crate::schedule) fn id(&self) -> &LeafId {
            &self.0
        }

        pub(in crate::schedule) fn place(&self, _child: Process, _grant: &Grant) -> io::Result<Option<Backend>> {
            Err(unavailable())
        }

        pub(in crate::schedule) fn read(&self, _name: &'static str, buffer: &mut String) -> io::Result<()> {
            buffer.clear();
            Err(unavailable())
        }

        pub(in crate::schedule) fn sample(&mut self) -> Counters {
            Counters::default()
        }

        pub(in crate::schedule) fn interval_peak(&mut self) -> Option<u64> {
            None
        }

        pub(in crate::schedule) fn coverage(&self, _grant: &Grant, _pending: Option<&Pending>) -> super::Coverage {
            super::Coverage::Drift
        }

        pub(in crate::schedule) fn apply(
            &mut self,
            _write: crate::schedule::protocol::Write<'_>,
            _last: super::Reading<'_>,
            _attempt: &mut super::Attempt,
        ) -> io::Result<()> {
            Err(unavailable())
        }

        pub(in crate::schedule) fn empty(&self) -> bool {
            false
        }

        pub(in crate::schedule) fn remove(&self) -> io::Result<()> {
            Err(unavailable())
        }
    }

    pub(in crate::schedule) fn running(_leaf: Option<&Leaf>, _child: Process, grant: &Grant) -> super::Coverage {
        if grant.backend == Backend::Advisory { super::Coverage::Exact } else { super::Coverage::Drift }
    }

    pub(in crate::schedule) fn remove_retired(_owner: Process, _ticket: u64, _id: &LeafId) -> io::Result<()> {
        Err(unavailable())
    }

    pub(in crate::schedule) fn retains(row: &Row) -> bool {
        row.leaf.is_some()
    }
}

#[cfg(target_os = "macos")]
pub(super) use advisory::{Leaf, remove_retired, retains, running};
