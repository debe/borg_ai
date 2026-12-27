//! Admission and resource accounting on the ordered, pruned queue. The caller owns persistence,
//! liveness checks, and the lock spanning the scan and its commit. The admission net decides each turn.

use std::io;

use super::protocol::{self, Admit, Fact, Skip, Turn};
use super::{CpuSet, Demand, Lend, Limits, Phase, Pool, Row};

/// Guard: after two later grants pass a blocked ticket, drain capacity for it.
pub(super) const MAX_BYPASSES: u8 = 2;
/// Guard: a storage stall may defer an otherwise ready ticket only once, for at most two seconds.
const IO_HOLD_MS: u64 = 2_000;

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) enum Selection {
    #[default]
    Wait,
    Hold {
        ticket: u64,
        until: u64,
    },
    Winner {
        ticket: u64,
        ids: CpuSet,
    },
}

#[derive(Default)]
pub(super) struct Snapshot {
    used: Demand,
    lent: u32,
    overflow: bool,
    occupied: CpuSet,
    /// Some job is past admission.
    active: bool,
    pub waiting: bool,
    drift: bool,
    io_stalled: bool,
}

#[derive(Clone, Copy)]
pub(super) struct Excess {
    pub local: bool,
    pub shared: bool,
    pub memory: bool,
}

impl Excess {
    fn any(self) -> bool {
        self.local || self.shared || self.memory
    }
}

pub(super) fn stalled(row: &Row) -> bool {
    // A borrower may hold up nobody, so its storage stall holds back no start either.
    matches!(row.phase, Phase::Running | Phase::Draining) && row.io_stalled && !row.lend.borrows()
}

/// Only reservations are global. Aggregate them once, then project them into each owner's
/// current affinity, quotas and available RAM. No nested scan of running jobs per waiter.
pub(super) fn snapshot(rows: &[Row]) -> Snapshot {
    let mut state = Snapshot::default();
    for row in rows {
        state.waiting |= row.in_line();
        if row.phase == Phase::Waiting {
            continue;
        }
        state.active = true;
        if row.lend.borrows() {
            state.lent = state.lent.saturating_add(row.grant.current.cpu);
        }
        let charge = row.charged();
        state.used.cpu = state.used.cpu.saturating_add(charge.cpu);
        let sum = state.used.memory_mib.checked_add(charge.memory_mib);
        state.overflow |= sum.is_none();
        state.used.memory_mib = sum.unwrap_or(u64::MAX);
        state.occupied = state.occupied.union(&row.charged_ids());
        state.drift |= row.control_drift || row.step == Some(super::Step::Issued);
        state.io_stalled |= stalled(row);
    }
    state
}

impl Snapshot {
    /// The CPUs and the MiB every job past admission is charged for; None for a sum no counter holds.
    pub fn reserved(&self) -> (u32, Option<u64>) {
        (self.used.cpu, (!self.overflow).then_some(self.used.memory_mib))
    }

    /// The CPUs that borrowers were told to use, on top of what is reserved.
    pub fn lent(&self) -> u32 {
        self.lent
    }

    pub fn stalled(&self) -> bool {
        self.io_stalled
    }

    /// The numbers of those CPUs. A job under change is charged for the old and the new ones.
    pub fn reserved_ids(&self) -> CpuSet {
        self.occupied
    }

    /// The queue already charges the componentwise maximum and ID union once. A growth
    /// must satisfy both totals and the private cap, not merely fit its own leaf.
    pub fn room(&self, pending: &super::Pending, limits: &Limits, before_write: bool) -> bool {
        if pending.to.fits(pending.from) {
            return true;
        }
        let private = limits.private.unwrap_or(limits.capacity);
        let delta = pending.to.memory_mib.saturating_sub(pending.from.memory_mib);
        let available = private.available_mib.unwrap_or(u64::MAX).min(limits.capacity.available_mib.unwrap_or(u64::MAX));
        !self.pool(limits).over_budget && pending.to.fits(private.total()) && limits.allowed.covers(&pending.cpu_ids) && (!before_write || delta <= available)
    }

    /// Which of these limits the charges exceed. `local` counts lanes of this mask only.
    pub fn excess(&self, limits: &Limits) -> Excess {
        Excess {
            local: limits.allowed.intersection(&self.occupied).len() > limits.capacity.cpu,
            shared: self.used.cpu > limits.shared_cpu,
            memory: self.overflow || self.used.memory_mib > limits.capacity.memory_mib,
        }
    }

    fn pool(&self, limits: &Limits) -> Pool {
        let free_ids = limits.allowed.difference(&self.occupied);
        let free = free_ids.len();
        let total = Demand { cpu: limits.shared_cpu, memory_mib: limits.capacity.memory_mib };
        // Every job spends shared budget. Only the charged IDs in this mask spend local lanes.
        let local_used = limits.allowed.len() - free;
        let local = limits.capacity.cpu.saturating_sub(local_used);
        let cpu = total.cpu.saturating_sub(self.used.cpu).min(free).min(local);
        // Available memory is already free: don't subtract reservations from it again.
        let open = open_mib(limits.capacity.available_mib, !self.active, cfg!(target_os = "macos"));
        let memory_mib = total.memory_mib.saturating_sub(self.used.memory_mib).min(open);
        let over_budget = self.excess(limits).any();
        Pool { spare: Demand { cpu, memory_mib }, free_ids, waiting: self.waiting, over_budget, drift: self.drift }
    }
}

/// How much of the memory that is not reserved may be given out. What is `available` bounds it, but a Mac keeps its memory
/// nearly full: there (`crowded`) a job that would be `alone` starts anyway, or it might wait for ever.
fn open_mib(available: Option<u64>, alone: bool, crowded: bool) -> u64 {
    available.filter(|_| !(alone && crowded)).unwrap_or(u64::MAX)
}

pub(super) fn pool(rows: &[Row], limits: &Limits) -> Pool {
    snapshot(rows).pool(limits)
}

impl Pool {
    /// A job that is not in the queue may be using what looks free (claims.rs).
    pub(super) fn held(mut self, absent: bool) -> Self {
        self.drift |= absent;
        self
    }

    /// A private quota is not shared. Only the target's current grant is spent against it.
    pub(super) fn for_job(mut self, grant: &super::Grant, limits: &Limits) -> Self {
        let cap = limits.private.unwrap_or(limits.capacity);
        self.over_budget |= !grant.current.fits(cap.total()) || !limits.allowed.covers(&grant.cpu_ids);
        self.spare.cpu = self.spare.cpu.min(cap.cpu.saturating_sub(grant.current.cpu));
        let remaining = cap.memory_mib.saturating_sub(grant.current.memory_mib);
        self.spare.memory_mib = self.spare.memory_mib.min(remaining).min(cap.available_mib.unwrap_or(u64::MAX));
        self
    }
}

fn fit_ids(row: &Row, pool: &Pool) -> Option<CpuSet> {
    if !row.lacks().fits(pool.spare) {
        return None;
    }
    let ids = pool.free_ids.intersection(&row.allowed);
    (ids.len() >= row.request.cpu).then(|| ids.lowest(row.request.cpu))
}

enum Standing {
    Blocked,
    Stalled { until: u64 },
    Fits(CpuSet),
}

fn standing(row: &Row, state: &Snapshot, now: u64, limits: &mut impl FnMut(&Row) -> Option<Limits>) -> Standing {
    let waits = state.io_stalled && row.phase == Phase::Waiting;
    if waits && let Some(until) = row.io_hold_until.filter(|&until| now < until) {
        return Standing::Stalled { until };
    }
    // The original mask can only shrink. Don't read another supervisor's limits for a job
    // that cannot possibly use its lanes until a reservation is released.
    if row.allowed.difference(&state.occupied).len() < row.request.cpu {
        return Standing::Blocked;
    }
    let Some(ids) = limits(row).and_then(|own| fit_ids(row, &state.pool(&own))) else { return Standing::Blocked };
    if waits && row.io_heavy == Some(true) && row.io_hold_until.is_none() && row.deadline.saturating_sub(now) > IO_HOLD_MS {
        return Standing::Stalled { until: now.saturating_add(IO_HOLD_MS) };
    }
    Standing::Fits(ids)
}

/// One scan's result. Passes paid on the way stay in here unless its grant is committed.
#[derive(Debug, Default)]
pub(super) struct Scan {
    pub choice: Selection,
    admit: Option<Admit>,
    skipped: Vec<Skip>,
}

/// Borrowers that want a share of their own are in this line like all others, by their ticket.
///
/// Rows must be in ticket order, with departed and expired waiters already pruned. A persisted
/// hold reserves position even if capacity fluctuates during the hold; earlier tickets can win.
/// `claimant` says whether a fitting waiter may be granted by this process, and only then.
pub(super) fn scan(
    rows: &mut [Row],
    mut limits: impl FnMut(&Row) -> Option<Limits>,
    now: u64,
    mut claimant: impl FnMut(&mut [Row], u64) -> Fact,
) -> io::Result<Scan> {
    let state = snapshot(rows);
    let mut scan = Scan::default();
    if state.drift || state.overflow || !state.waiting {
        return Ok(scan);
    }
    for index in 0..rows.len() {
        let row = &rows[index];
        if !row.in_line() {
            continue;
        }
        let ticket = row.ticket;
        let (fact, choice) = match standing(row, &state, now, &mut limits) {
            Standing::Blocked => (Fact::Blocked, Selection::Wait),
            Standing::Stalled { until } => (Fact::Stalled, Selection::Hold { ticket, until }),
            Standing::Fits(ids) => (claimant(rows, ticket), Selection::Winner { ticket, ids }),
        };
        match protocol::turn(&rows[index], fact)? {
            Turn::Continue(skip) => scan.skipped.push(skip),
            Turn::Stop => break,
            Turn::Defer => {
                scan.choice = choice;
                break;
            }
            Turn::Grant(admit) => {
                scan.choice = choice;
                scan.admit = Some(admit);
                break;
            }
        }
    }
    Ok(scan)
}

impl Scan {
    /// The CPUs `ticket` may take now, if this scan grants it.
    pub fn won(&self, ticket: u64) -> Option<CpuSet> {
        match self.choice {
            Selection::Winner { ticket: winner, ids } if winner == ticket && self.admit.is_some() => Some(ids),
            _ => None,
        }
    }

    /// Start the winner, or give it as a borrower CPUs of its own, and spend every pass paid to reach it, together. False, and no change, if
    /// the scan granted nothing or the queue has moved on since.
    pub fn commit(self, rows: &mut [Row]) -> bool {
        let (Some(admit), Selection::Winner { ids, .. }) = (self.admit, self.choice) else { return false };
        let waiting = |rows: &[Row], ticket| rows.iter().position(|row| row.ticket == ticket && row.in_line());
        let Some(winner) = waiting(rows, admit.ticket) else { return false };
        let paid = |skip: &Skip| waiting(rows, skip.ticket).filter(|&i| rows[i].bypasses + 1 == skip.spent).map(|i| (i, skip.spent));
        let Some(paid) = self.skipped.iter().map(paid).collect::<Option<Vec<_>>>() else { return false };
        for (index, spent) in paid {
            rows[index].bypasses = spent;
        }
        rows[winner].grant(ids);
        rows[winner].lend = Lend::No;
        if rows[winner].phase == Phase::Waiting {
            rows[winner].phase = Phase::Starting;
        }
        true
    }
}

/// Worst-case fit-first scan: the requested lane of every earlier waiter is reserved. The final
/// ticket fits. Earlier waiters are blocked without spending, so every run repeats the same scan.
fn crowded(n: usize) -> (Vec<Row>, Limits) {
    let allowed: CpuSet = (0..CpuSet::MAX).step_by(4).collect();
    let limits =
        Limits { capacity: super::Capacity { cpu: allowed.len(), memory_mib: 1024, available_mib: None }, shared_cpu: allowed.len(), allowed, private: None };
    let active = n / 2;
    let busy: CpuSet = allowed.iter().take(active).collect();
    let mut reserved = busy.iter();
    let rows = (0..n)
        .zip(1_u64..)
        .map(|(index, ticket)| {
            let mut row = Row {
                ticket,
                request: super::Demand { cpu: 1, memory_mib: 1 },
                allowed: if index + 1 == n { allowed } else { busy },
                deadline: u64::MAX,
                ..Row::default()
            };
            if index < active {
                row.phase = Phase::Running;
                row.grant(reserved.next().into_iter().collect());
            }
            row
        })
        .collect();
    (rows, limits)
}

/// Quantities only: one snapshot, then each waiter's standing. No net and no allocation.
pub(super) fn bench_standing(n: usize) -> impl FnMut() -> u64 {
    let (rows, limits) = crowded(n);
    move || {
        let state = snapshot(std::hint::black_box(&rows));
        let mut own = |_: &Row| Some(std::hint::black_box(limits));
        let fits = |row: &&Row| row.phase == Phase::Waiting && matches!(standing(row, &state, 0, &mut own), Standing::Fits(_));
        rows.iter().find(fits).map_or(0, |row| row.ticket)
    }
}

/// The whole decision, with one net reaction per waiter.
pub(super) fn bench(n: usize) -> impl FnMut() -> u64 {
    let (mut rows, limits) = crowded(n);
    protocol::prepare();
    move || match scan(std::hint::black_box(&mut rows), |_| Some(std::hint::black_box(limits)), 0, |_, _| Fact::Fits) {
        Ok(Scan { choice: Selection::Winner { ticket, .. }, .. }) => ticket,
        _ => 0,
    }
}

/// Every owner at once: what a whole-pool scan would choose, spending nothing.
#[cfg(test)]
pub(super) fn select(rows: &[Row], limits: impl FnMut(&Row) -> Option<Limits>, now: u64) -> Selection {
    scan(&mut rows.to_vec(), limits, now, |_, _| Fact::Fits).unwrap().choice
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schedule::{Capacity, Pending, Reason};

    const TEST_LANES: [u32; 2] = [1, 65];

    fn demand(cpu: u32, memory_mib: u64) -> Demand {
        Demand { cpu, memory_mib }
    }

    fn limits(cpu: u32, memory_mib: u64, ids: impl IntoIterator<Item = u32>) -> Limits {
        Limits { capacity: Capacity { cpu, memory_mib, available_mib: None }, shared_cpu: cpu, allowed: ids.into_iter().collect(), private: None }
    }

    fn waiting(ticket: u64, request: Demand, limits: &Limits) -> Row {
        Row { ticket, request, allowed: limits.allowed, deadline: u64::MAX, ..Row::default() }
    }

    fn running(ticket: u64, request: Demand, ids: impl IntoIterator<Item = u32>) -> Row {
        let ids = ids.into_iter().collect();
        let mut row = Row { ticket, request, phase: Phase::Running, allowed: ids, ..Row::default() };
        row.grant(ids);
        row
    }

    fn winner(ticket: u64, ids: impl IntoIterator<Item = u32>) -> Selection {
        Selection::Winner { ticket, ids: ids.into_iter().collect() }
    }

    fn granted(rows: &mut [Row], limits: &Limits, now: u64) -> bool {
        scan(rows, |_| Some(*limits), now, |_, _| Fact::Fits).unwrap().commit(rows)
    }

    /// Blocked waiters pay on the way, and get it back whatever else ends the scan.
    #[test]
    fn only_a_committed_grant_spends_the_passes_paid_to_reach_it() {
        let limits = limits(4, 4, [1, 2, 3, 4]);
        for (fact, choice) in [(Fact::Uncovered, Selection::Wait), (Fact::Foreign, Selection::Wait), (Fact::Fits, winner(4, [3, 4]))] {
            let mut rows = competing_rows(&limits);
            rows[0].io_stalled = false;
            let mut asked = Vec::new();
            let scan = scan(
                &mut rows,
                |_| Some(limits),
                2_000,
                |_, ticket| {
                    asked.push(ticket);
                    fact
                },
            )
            .unwrap();
            assert_eq!((asked, scan.skipped.len()), (vec![4], 2), "only the first fit is checked, after two blocked waiters paid");
            assert_eq!(scan.choice, choice);
            assert_eq!((rows[1].bypasses, rows[2].bypasses), (1, 0));
            assert_eq!(scan.commit(&mut rows), fact == Fact::Fits);
            assert_eq!((rows[1].bypasses, rows[2].bypasses), if fact == Fact::Fits { (2, 1) } else { (1, 0) });
        }
    }

    #[test]
    fn a_grant_whose_payer_changed_since_the_scan_commits_nothing() {
        let limits = limits(4, 4, [1, 2, 3, 4]);
        let fresh = || {
            let mut rows = Vec::from(competing_rows(&limits));
            rows[0].io_stalled = false;
            let scan = scan(&mut rows, |_| Some(limits), 2_000, |_, _| Fact::Fits).unwrap();
            (rows, scan)
        };
        let (mut rows, scan) = fresh();
        rows[1].bypasses = 2;
        assert!(!scan.commit(&mut rows));
        assert_eq!((rows[1].bypasses, rows[2].bypasses, rows[3].phase), (2, 0, Phase::Waiting));
        let (mut rows, scan) = fresh();
        rows.remove(2);
        assert!(!scan.commit(&mut rows));
        assert_eq!((rows[1].bypasses, rows[2].phase), (1, Phase::Waiting));
    }

    #[test]
    fn charges_survive_draining_sparse_masks_and_unconfirmed_changes() {
        let mut limits = limits(5, 12, [3, 67, 130, 260]);
        limits.capacity.available_mib = Some(4);
        let mut rows =
            [running(1, demand(2, 3), [3, 67]), running(2, demand(1, 2), [900]), waiting(3, demand(1, 4), &limits), waiting(4, demand(1, 4), &limits)];
        rows[0].phase = Phase::Draining;
        rows[0].pending = Some(Pending { revision: 1, from: demand(2, 3), to: demand(1, 3), cpu_ids: [3].into_iter().collect(), reason: Reason::Idle });
        rows[1].pending =
            Some(Pending { revision: 1, from: demand(1, 2), to: demand(1, 4), cpu_ids: [900].into_iter().collect(), reason: Reason::MemoryPressure });
        rows[2].allowed = [67].into_iter().collect();
        assert_eq!(pool(&rows, &limits).spare, demand(2, 4));
        assert_eq!(pool(&rows, &limits).free_ids, [130, 260].into_iter().collect());
        assert_eq!(select(&rows, |_| Some(limits), 0), winner(4, [130]));

        // The extra ID of an unconfirmed increase also cannot be issued to a waiting job.
        rows[1].pending =
            Some(Pending { revision: 1, from: demand(1, 2), to: demand(2, 2), cpu_ids: [130, 900].into_iter().collect(), reason: Reason::CpuPressure });
        assert_eq!(select(&rows, |_| Some(limits), 0), winner(4, [260]));
        limits.shared_cpu = 3;
        assert!(pool(&rows, &limits).over_budget);
        assert_eq!(select(&rows, |_| Some(limits), 0), Selection::Wait);
        limits.shared_cpu = 5;
        rows[0].control_drift = true;
        assert!(pool(&rows, &limits).drift);
        assert_eq!(select(&rows, |_| Some(limits), 0), Selection::Wait);
    }

    #[test]
    fn a_private_quota_limits_only_its_own_job_and_never_grants_already_used_memory() {
        let rows = [running(1, demand(2, 128), [1, 3]), running(2, demand(1, 192), [5])];
        let mut limits = limits(6, 1024, [1, 3, 5, 7, 9, 11]);
        limits.private = Some(Capacity { cpu: 3, memory_mib: 256, available_mib: Some(100) });
        let available = pool(&rows, &limits);
        let job = available.for_job(&rows[0].grant, &limits);
        assert_eq!(job.spare, demand(1, 100));
        assert!(!job.over_budget);
        assert_eq!(available.spare, demand(3, 704));
        for cap in [demand(1, 256), demand(3, 100)] {
            limits.private = Some(Capacity { cpu: cap.cpu, memory_mib: cap.memory_mib, available_mib: None });
            assert!(available.for_job(&rows[0].grant, &limits).over_budget);
        }
    }

    #[test]
    fn queued_single_lane_request_signals_recall_even_when_it_cannot_fit() {
        let mut limits = limits(1, 2, [7, 42]);
        let rows = [running(1, demand(1, 1), [7]), waiting(2, demand(1, 2), &limits)];
        let summary = pool(&rows, &limits);
        assert!(summary.waiting);
        assert_eq!(summary.spare, demand(0, 1));
        assert_eq!(select(&rows, |_| Some(limits), 0), Selection::Wait);

        limits.capacity.cpu = 2;
        limits.shared_cpu = 2;
        assert!(pool(&rows, &limits).waiting);
        assert_eq!(pool(&rows, &limits).spare, demand(1, 1));
        assert_eq!(select(&rows, |_| Some(limits), 0), Selection::Wait); // Free CPU, not enough memory.
        assert_eq!(select(&rows[1..], |_| Some(limits), 0), winner(2, [7]));
        limits.capacity.available_mib = Some(1);
        // Transient memory guard, which does not hold back the only job on a Mac.
        assert_eq!(select(&rows[1..], |_| Some(limits), 0), if cfg!(target_os = "macos") { winner(2, [7]) } else { Selection::Wait });
        assert!(!pool(&rows[..1], &limits).waiting); // Cancelled waiter no longer recalls loans.
    }

    #[test]
    fn memory_that_is_not_free_holds_back_the_second_job_but_on_a_mac_not_the_only_one() {
        assert_eq!([(true, true), (false, true), (true, false), (false, false)].map(|(alone, mac)| open_mib(Some(3), alone, mac)), [u64::MAX, 3, 3, 3]);
        assert_eq!(open_mib(None, false, true), u64::MAX);
        let mut limits = limits(2, 8, [7, 42]);
        limits.capacity.available_mib = Some(1);
        let rows = [running(1, demand(1, 1), [7]), waiting(2, demand(1, 2), &limits)];
        assert_eq!(select(&rows, |_| Some(limits), 0), Selection::Wait);
        let alone = if cfg!(target_os = "macos") { winner(2, [7]) } else { Selection::Wait };
        assert_eq!(select(&rows[1..], |_| Some(limits), 0), alone);
    }

    #[test]
    fn each_owner_has_its_own_free_memory_and_cpu_mask_but_shares_the_two_pass_barrier() {
        let mut low = limits(1, 256, [7]);
        low.capacity.available_mib = Some(253);
        let high = limits(2, 512, [7, 13]);
        let mut rows = vec![waiting(1, demand(1, 256), &low)];
        for ticket in 2..=4 {
            rows.push(waiting(ticket, demand(1, 64), &high));
        }
        // On a Mac what is free counts only beside another job.
        rows.push(running(9, demand(0, 0), []));
        let choose = |rows: &[Row], older| select(rows, |row| Some(if row.ticket == 1 { older } else { high }), 0);
        for ticket in [2, 3] {
            assert_eq!(choose(&rows, low), winner(ticket, [7]));
            let scan = scan(&mut rows, |row| Some(if row.ticket == 1 { low } else { high }), 0, |_, _| Fact::Fits).unwrap();
            assert!(scan.commit(&mut rows));
            rows.remove(1);
        }
        assert_eq!(choose(&rows, low), Selection::Wait);
        low.capacity.available_mib = Some(256);
        assert_eq!(choose(&rows, low), winner(1, [7]));
        rows[0].bypasses = 0;
        low.allowed = [13].into_iter().collect();
        assert_eq!(choose(&rows, low), winner(4, [7]));
        low.allowed = [7].into_iter().collect();
        assert_eq!(choose(&rows, low), winner(1, [7]));
    }

    #[test]
    fn each_blocked_waiter_gets_its_own_drain_barrier() {
        let limits = limits(4, 4, [1, 2, 3, 4]);
        let mut rows = vec![
            running(1, demand(2, 2), [1, 2]),
            waiting(2, demand(3, 3), &limits),
            waiting(3, demand(4, 3), &limits),
            waiting(4, demand(1, 1), &limits),
            waiting(5, demand(1, 1), &limits),
        ];
        rows[2].bypasses = 1;
        let ids = [3].into_iter().collect();
        assert_eq!(select(&rows, |_| Some(limits), 1), Selection::Winner { ticket: 4, ids });
        let [first, stale] = [(); 2].map(|()| scan(&mut rows, |_| Some(limits), 1, |_, _| Fact::Fits).unwrap());
        assert!(first.commit(&mut rows));
        assert_eq!((rows[1].bypasses, rows[2].bypasses), (1, 2));
        assert!(!stale.commit(&mut rows), "one grant from two scans of the same queue");
        assert_eq!((rows[1].bypasses, rows[2].bypasses), (1, 2));
        assert_eq!(select(&rows, |_| Some(limits), 2), Selection::Wait);
        rows.remove(1); // Earlier waiter cancels; the second barrier still applies.
        assert_eq!(select(&rows, |_| Some(limits), 2), Selection::Wait);
        rows.retain(|row| row.phase == Phase::Waiting); // Running jobs drain.
        assert_eq!(select(&rows, |_| Some(limits), 3), winner(3, [1, 2, 3, 4]));
    }

    #[derive(Clone, Copy)]
    struct Trial {
        request: Demand,
        phase: Option<Phase>,
        deadline: u64,
        ids: CpuSet,
        bypasses: u8,
    }

    impl Trial {
        fn new(request: Demand) -> Self {
            Self { request, phase: None, deadline: 0, ids: CpuSet::default(), bypasses: 0 }
        }

        fn row(self, ticket: u64, limits: &Limits) -> Option<Row> {
            let phase = self.phase?;
            let mut row = waiting(ticket, self.request, limits);
            row.phase = phase;
            row.deadline = self.deadline;
            row.bypasses = self.bypasses;
            if phase != Phase::Waiting {
                row.grant(self.ids);
            }
            Some(row)
        }
    }

    #[derive(Default)]
    struct Coverage {
        arrivals: u64,
        grants: u64,
        overtakes: u64,
        finishes: u64,
        cancels: u64,
        timeouts: u64,
    }

    fn oracle(rows: &[Row]) -> Selection {
        let mut idle = TEST_LANES.to_vec();
        let mut ram = 2;
        for row in rows.iter().filter(|row| row.phase != Phase::Waiting) {
            for id in row.grant.cpu_ids.iter() {
                let slot = idle.iter().position(|&available| available == id).expect("overlapping or invalid CPU");
                idle.remove(slot);
            }
            assert_eq!(row.grant.cpu_ids.len(), row.grant.current.cpu);
            assert!(row.grant.current.memory_mib <= ram);
            ram -= row.grant.current.memory_mib;
        }
        let waiting = || rows.iter().filter(|row| row.phase == Phase::Waiting);
        let first_fit = waiting().find(|row| row.request.cpu as usize <= idle.len() && row.request.memory_mib <= ram);
        let barrier = waiting().find(|row| row.bypasses == 2);
        match first_fit {
            Some(row) if barrier.is_none_or(|stop| row.ticket <= stop.ticket) => winner(row.ticket, idle.into_iter().take(row.request.cpu as usize)),
            _ => Selection::Wait,
        }
    }

    fn enumerate(jobs: [Trial; 3], arrived: usize, now: u64, limits: &Limits, coverage: &mut Coverage) {
        let mut rows: Vec<_> = jobs.into_iter().zip(1_u64..).filter_map(|(job, ticket)| job.row(ticket, limits)).collect();
        assert!(rows.windows(2).all(|pair| pair[0].ticket < pair[1].ticket));
        assert!(rows.iter().all(|row| row.bypasses <= 2));
        let choice = select(&rows, |_| Some(*limits), now);
        assert_eq!(choice, oracle(&rows));

        if let Selection::Winner { ticket, ids } = choice {
            coverage.grants += 1;
            let mut next = jobs;
            assert!(granted(&mut rows, limits, now));
            for row in rows {
                let job = &mut next[usize::try_from(row.ticket - 1).unwrap()];
                let skipped = row.ticket < ticket && job.phase == Some(Phase::Waiting);
                assert_eq!(row.bypasses, job.bypasses + u8::from(skipped));
                if row.ticket == ticket {
                    assert_eq!(row.phase, Phase::Starting);
                    assert_eq!(row.grant.cpu_ids, ids);
                    assert_eq!(row.grant.current, job.request);
                } else {
                    assert_eq!(Some(row.phase), job.phase);
                    assert_eq!(row.grant.cpu_ids, job.ids);
                }
                coverage.overtakes += u64::from(skipped);
                job.bypasses = row.bypasses;
                job.phase = Some(row.phase);
                job.ids = row.grant.cpu_ids;
            }
            enumerate(next, arrived, now, limits, coverage);
        }
        if arrived < jobs.len() {
            coverage.arrivals += 1;
            let mut next = jobs;
            next[arrived].phase = Some(Phase::Waiting);
            next[arrived].deadline = now + 1 + u64::try_from(arrived).unwrap();
            enumerate(next, arrived + 1, now, limits, coverage);
        }
        for (index, job) in jobs.into_iter().enumerate() {
            let mut next = jobs;
            match job.phase {
                Some(Phase::Waiting) => {
                    coverage.cancels += 1;
                    next[index].phase = None;
                    enumerate(next, arrived, now, limits, coverage);

                    coverage.timeouts += 1;
                    next = jobs;
                    for expired in &mut next {
                        if expired.phase == Some(Phase::Waiting) && expired.deadline <= job.deadline {
                            expired.phase = None;
                        }
                    }
                    enumerate(next, arrived, job.deadline, limits, coverage);
                }
                Some(Phase::Starting | Phase::Running) => {
                    coverage.cancels += 1;
                    next[index].phase = Some(Phase::Draining);
                    enumerate(next, arrived, now, limits, coverage);

                    coverage.finishes += 1;
                    next[index].phase = None;
                    enumerate(next, arrived, now, limits, coverage);
                }
                Some(Phase::Draining) => {
                    coverage.finishes += 1;
                    next[index].phase = None;
                    enumerate(next, arrived, now, limits, coverage);
                }
                None => {}
            }
        }
    }

    #[test]
    fn enumerates_three_job_arrival_grant_finish_cancel_and_timeout() {
        let limits = limits(2, 2, TEST_LANES);
        let demands = [demand(1, 1), demand(1, 2), demand(2, 1), demand(2, 2)];
        let mut coverage = Coverage::default();
        for a in demands {
            for b in demands {
                for c in demands {
                    enumerate([a, b, c].map(Trial::new), 0, 0, &limits, &mut coverage);
                }
            }
        }
        assert!(coverage.arrivals > 0 && coverage.grants > 0 && coverage.overtakes > 0);
        assert!(coverage.finishes > 0 && coverage.cancels > 0 && coverage.timeouts > 0);
    }

    #[derive(Clone, Copy, Debug)]
    enum Rule {
        Fifo,
        Bounded,
        FitFirst,
    }

    fn choose(rule: Rule, rows: &[Row], limits: &Limits, now: u64) -> Selection {
        if matches!(rule, Rule::Bounded) {
            return select(rows, |_| Some(*limits), now);
        }
        let pool = pool(rows, limits);
        for row in rows.iter().filter(|row| row.phase == Phase::Waiting) {
            if let Some(ids) = fit_ids(row, &pool) {
                return Selection::Winner { ticket: row.ticket, ids };
            }
            if matches!(rule, Rule::Fifo) {
                break;
            }
        }
        Selection::Wait
    }

    struct Replay {
        lane_ticks: u64,
        capacity_ticks: u64,
        p95_wait: u64,
        max_wait: u64,
        head_wait: u64,
        max_overtakes: u64,
        total_overtakes: u64,
    }

    /// Identical arrivals, widths and service times in each replay; a wide job sits behind an
    /// existing half-width reservation while fresh narrow jobs keep filling the remaining lanes.
    fn replay_fairness(rule: Rule) -> Replay {
        let limits = limits(4, 4, [1, 2, 3, 4]);
        let trace: Vec<_> = [(0, 2, 12), (1, 4, 4)].into_iter().chain((2..20).map(|at| (at, 1, 3))).collect();
        let mut rows = Vec::new();
        let mut finish = vec![u64::MAX; trace.len()];
        let mut wait = vec![u64::MAX; trace.len()];
        let mut overtakes = vec![0_u64; trace.len()];
        let index = |ticket| usize::try_from(ticket - 1).unwrap();
        let mut lane_ticks = 0;
        let mut now = 0;
        loop {
            rows.retain(|row: &Row| finish[index(row.ticket)] > now);
            if let Some(&(at, cpu, _)) = trace.get(usize::try_from(now).unwrap()) {
                assert_eq!(at, now);
                rows.push(waiting(now + 1, demand(cpu, u64::from(cpu)), &limits));
            }
            while let Selection::Winner { ticket, ids } = choose(rule, &rows, &limits, now) {
                for row in rows.iter().take_while(|row| row.ticket < ticket).filter(|row| row.phase == Phase::Waiting) {
                    overtakes[index(row.ticket)] += 1;
                }
                let slot = index(ticket);
                let (at, _, duration) = trace[slot];
                assert_eq!(finish[slot], u64::MAX, "ticket launched twice");
                finish[slot] = now + duration;
                wait[slot] = now - at;
                if matches!(rule, Rule::Bounded) {
                    assert!(granted(&mut rows, &limits, now));
                } else {
                    let row = rows.iter_mut().find(|row| row.ticket == ticket).unwrap();
                    row.grant(ids);
                    row.phase = Phase::Starting;
                }
            }
            if rows.is_empty() && now >= u64::try_from(trace.len()).unwrap() {
                break;
            }
            assert!(now < 100, "finite replay failed to drain under {rule:?}");
            lane_ticks += rows.iter().map(|row| u64::from(row.grant.current.cpu)).sum::<u64>();
            now += 1;
        }
        let head_wait = wait[1];
        wait.sort_unstable();
        Replay {
            lane_ticks,
            capacity_ticks: now * u64::from(limits.capacity.cpu),
            p95_wait: wait[(wait.len() * 95).div_ceil(100) - 1],
            max_wait: *wait.last().unwrap(),
            head_wait,
            max_overtakes: *overtakes.iter().max().unwrap(),
            total_overtakes: overtakes.iter().sum(),
        }
    }

    #[test]
    fn bounded_fit_first_reuses_spare_lanes_without_starving_the_wide_job() {
        let [fifo, bounded, unlimited] = [Rule::Fifo, Rule::Bounded, Rule::FitFirst].map(replay_fairness);
        for (name, result) in [("FIFO", &fifo), ("bounded", &bounded), ("unlimited", &unlimited)] {
            eprintln!(
                "{name}: CPU utilization {}% ({}/{} lane-ticks), p95/max wait {}/{}, wide wait {}, max/total overtakes {}/{}",
                100 * result.lane_ticks / result.capacity_ticks,
                result.lane_ticks,
                result.capacity_ticks,
                result.p95_wait,
                result.max_wait,
                result.head_wait,
                result.max_overtakes,
                result.total_overtakes
            );
        }
        assert_eq!(fifo.max_overtakes, 0);
        assert_eq!(bounded.max_overtakes, 2);
        assert!(unlimited.max_overtakes > 2);
        assert_eq!(bounded.head_wait, fifo.head_wait);
        assert!(bounded.head_wait < unlimited.head_wait);
        assert_eq!(bounded.lane_ticks, fifo.lane_ticks);
        assert_eq!(bounded.lane_ticks, unlimited.lane_ticks);
        assert!(bounded.capacity_ticks < fifo.capacity_ticks);
    }

    fn competing_rows(limits: &Limits) -> [Row; 5] {
        let mut rows = [
            running(1, demand(2, 2), [1, 2]),
            waiting(2, demand(4, 4), limits),
            waiting(3, demand(3, 3), limits),
            waiting(4, demand(2, 2), limits),
            waiting(5, demand(1, 1), limits),
        ];
        rows[1].bypasses = 1;
        rows[3].io_heavy = Some(true);
        rows[0].io_stalled = true;
        rows
    }

    #[test]
    fn ssd_hold_reserves_queue_position_and_only_grant_spends_a_bypass() {
        let mut limits = limits(4, 4, [1, 2, 3, 4]);
        let mut rows = competing_rows(&limits);
        let hold = Selection::Hold { ticket: 4, until: 4_000 };
        assert_eq!(select(&rows, |_| Some(limits), 2_000), hold);
        rows[3].io_hold_until = Some(4_000);
        assert_eq!(select(&rows, |_| Some(limits), 2_500), hold);
        limits.capacity.cpu = 3; // Only the younger light ticket fits now.
        assert_eq!(select(&rows, |_| Some(limits), 3_999), hold);
        assert_eq!(select(&rows[..4], |_| Some(limits), 4_000), Selection::Wait);
        assert_eq!((rows[1].bypasses, rows[2].bypasses), (1, 0));
        limits.capacity.cpu = 4;
        assert_eq!(select(&rows, |_| Some(limits), 4_000), winner(4, [3, 4]));
        assert_eq!(select(&rows, |_| Some(limits), 4_500), winner(4, [3, 4]));
        assert_eq!((rows[1].bypasses, rows[2].bypasses), (1, 0));
        assert!(granted(&mut rows, &limits, 4_500));
        assert_eq!((rows[1].bypasses, rows[2].bypasses), (2, 1));
        assert_eq!(rows[4].bypasses, 0);
    }

    #[test]
    fn recovered_cancelled_or_expired_io_holds_do_not_overtake_a_waiter() {
        let limits = limits(4, 4, [1, 2, 3, 4]);
        let mut rows = competing_rows(&limits);
        rows[3].io_hold_until = Some(4_000);
        rows[0].io_stalled = false;
        assert_eq!(select(&rows, |_| Some(limits), 2_500), winner(4, [3, 4]));
        for cancelled in [false, true] {
            let now = if cancelled { 2_500 } else { 5_000 };
            let mut rows = Vec::from(competing_rows(&limits));
            rows[3].deadline = 5_000;
            assert_eq!(select(&rows, |_| Some(limits), 2_000), Selection::Hold { ticket: 4, until: 4_000 });
            rows[3].io_hold_until = Some(4_000);
            assert_eq!((rows[1].bypasses, rows[2].bypasses), (1, 0));
            // Caller prunes the expired or cancelled waiter before selecting under the lock.
            rows.retain(|row| row.ticket != 4 || !(cancelled || row.deadline <= now));
            assert_eq!(select(&rows, |_| Some(limits), now), winner(5, [3]));
            assert_eq!((rows[1].bypasses, rows[2].bypasses), (1, 0));
            assert!(granted(&mut rows, &limits, now));
            assert_eq!((rows[1].bypasses, rows[2].bypasses), (2, 1));
        }
    }

    #[test]
    fn no_storage_delay_for_an_idle_pool_a_short_wait_or_missing_job_evidence() {
        let limits = limits(4, 4, [1, 2, 3, 4]);
        let now = 2_000;
        let mut rows = competing_rows(&limits);
        for deadline in [0, now + 1, now + 2_000] {
            rows[3].deadline = deadline;
            assert_eq!(select(&rows, |_| Some(limits), now), winner(4, [3, 4]));
        }
        rows[3].deadline = now + 2_001;
        for evidence in [None, Some(false)] {
            rows[3].io_heavy = evidence;
            assert_eq!(select(&rows, |_| Some(limits), now), winner(4, [3, 4]));
        }
        rows[3].io_heavy = Some(true);
        assert_eq!(select(&rows[3..], |_| Some(limits), now), winner(4, [1, 2]));
        rows[0].phase = Phase::Draining;
        assert_eq!(select(&rows, |_| Some(limits), now), Selection::Hold { ticket: 4, until: 4_000 });
        rows[0].io_stalled = false;
        assert_eq!(select(&rows, |_| Some(limits), now), winner(4, [3, 4]));
    }

    fn ssd_replay(stalls: [bool; 5], backoff: bool) -> u64 {
        let limits = limits(4, 4, [1, 2, 3, 4]);
        let mut rows = competing_rows(&limits);
        // The baseline removes the SSD backoff only, not the queue's fairness policy.
        rows[3].io_heavy = Some(backoff);
        let arrival = 2_000;
        for (now, stalled) in (arrival..).step_by(500).zip(stalls) {
            rows[0].io_stalled = stalled;
            match select(&rows, |_| Some(limits), now) {
                Selection::Hold { ticket: 4, until } => {
                    assert_eq!(*rows[3].io_hold_until.get_or_insert(until), until);
                }
                Selection::Winner { ticket: 4, .. } => return now - arrival,
                other => panic!("unexpected SSD replay decision: {other:?}"),
            }
        }
        panic!("storage hold did not expire");
    }

    #[test]
    fn cold_and_warm_storage_replays_measure_delay_only() {
        let cold = [true; 5];
        let warm = [false; 5];
        let recover = [true, false, false, false, false];
        let actual = [cold, warm, recover].map(|trace| [ssd_replay(trace, false), ssd_replay(trace, true)]);
        eprintln!("SSD admission delay without/with backoff (ms): cold {:?}, warm {:?}, recovery {:?}", actual[0], actual[1], actual[2]);
        assert_eq!(actual, [[0, 2_000], [0, 0], [0, 500]]);
    }

    #[test]
    fn benchmark_inputs_are_full_scans_to_the_last_ticket() {
        for n in [1, 32, 256] {
            assert_eq!((bench(n)(), bench_standing(n)()), (u64::try_from(n).unwrap(), u64::try_from(n).unwrap()));
        }
    }
}
