//! Admission changes belong to the winning process. No process can spend its neighbour's turn,
//! and a job keeps its original request until it is either granted or removed.

use std::io;
use std::num::NonZeroU64;
use std::time::{Duration, Instant};

use super::cadence::Slot;
use super::model::{self, Profile};
use super::protocol::Fact;
use super::queue::{self, Selection};
use super::store::{Event, Queue, Stamp, Store, Wait, invalid};
use super::{Capacity, Demand, Forecast, Grant, Hints, Limits, Phase, Process, Row, Stability, Strategy, history, leaf, platform, report, run};

#[derive(Debug)]
pub(super) struct Award {
    pub grant: Grant,
    pub capacity: Capacity,
    pub shared_cpu: u32,
    pub policy: Strategy,
    pub stability: Stability,
}

pub(super) struct Lease<'a> {
    pub store: &'a Store,
    pub owner: Process,
    pub ticket: u64,
    /// A waiting row holds nothing and expires on its own.
    granted: bool,
    released: bool,
}

pub(super) struct Request<'a> {
    pub key: &'a str,
    pub hints: Hints,
    pub label: Option<&'a str>,
    pub deadline: u64,
}

struct Offer {
    ticket: u64,
    demand: Demand,
    slot: Slot,
}

struct Queued {
    ticket: u64,
    demand: Demand,
    total: Demand,
    generation: Option<NonZeroU64>,
}

impl Queued {
    fn qualify(&self, award: &mut Award, hints: Hints) {
        if self.total != award.capacity.total() {
            award.stability = if spends_slot(hints) { Stability::CapacityChanged } else { Stability::Uncertain };
        }
    }
}

#[derive(Default)]
struct Pass {
    award: Option<Award>,
    dirty: bool,
    held: bool,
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

impl Request<'_> {
    fn submit(&self, profile: &Profile, q: &mut Queue, owner: Process) -> io::Result<(Option<(Queued, Pass)>, bool)> {
        let poll = Poll::begin()?;
        remaining(self.deadline)?;
        let offer = self.enqueue(profile, q, owner, &poll.own)?;
        let pass = admit(q, offer.ticket, owner, &poll)?;
        if pass.award.is_none() && self.deadline == 0 {
            // A refused observer may be the only process to have seen an escape. Commit
            // its evidence without spending a ticket, a bypass or a comparison slot.
            q.withdraw(offer.ticket)?;
            return Ok((None, pass.dirty));
        }
        let queued = self.reserve(q, &offer, poll.own.capacity)?;
        Ok((Some((queued, pass)), true))
    }

    fn reserve(&self, q: &mut Queue, offer: &Offer, capacity: Capacity) -> io::Result<Queued> {
        let &Offer { ticket, demand, slot } = offer;
        let generation = if spends_slot(self.hints) { q.cadence.reserve(self.key, capacity, slot, ticket)? } else { slot.generation };
        Ok(Queued { ticket, demand, total: capacity.total(), generation })
    }

    fn enqueue(&self, profile: &Profile, q: &mut Queue, owner: Process, limits: &Limits) -> io::Result<Offer> {
        remaining(self.deadline)?;
        let (forecast, slot) = q.forecast(self.key, profile, limits.capacity, self.hints)?;
        require_fit(forecast.demand, limits.capacity)?;
        let ticket = q.issue()?;
        q.rows.push(Row {
            ticket,
            owner,
            profile: self.key.to_owned(),
            label: self.label.map(str::to_owned),
            request: forecast.demand,
            policy: forecast.policy,
            allowed: limits.allowed,
            deadline: self.deadline,
            grant: Grant { fixed_cpu: self.hints.cpu.is_some(), hold_cpu: forecast.hold_cpu, ..Grant::default() },
            io_heavy: forecast.io.io_heavy,
            ..Row::default()
        });
        Ok(Offer { ticket, demand: forecast.demand, slot })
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
fn waiting(row: &Row, limits: &Limits) -> io::Result<()> {
    if row.phase != Phase::Waiting {
        return Err(invalid("ticket already granted"));
    }
    let eligible = row.allowed.intersection(&limits.allowed).len();
    require_fit(row.request, Capacity { cpu: limits.capacity.cpu.min(eligible), ..limits.capacity })
}

fn admit(q: &mut Queue, ticket: u64, owner: Process, poll: &Poll) -> io::Result<Pass> {
    let now = platform::now_ms()?;
    waiting(q.owned(ticket, owner)?, &poll.own)?;
    let mut pass = Pass { dirty: recovered(&mut q.rows, now), ..Pass::default() };
    let mut observed = false;
    let claimant = |rows: &mut [Row], winner| match winner == ticket {
        false => Fact::Foreign,
        true if leaf::charges_hold(rows, None, &mut observed) => Fact::Fits,
        true => Fact::Uncovered,
    };
    let scan = queue::scan(&mut q.rows, |row| poll.bounds(row, ticket), now, claimant)?;
    pass.dirty |= observed;
    match scan.choice {
        Selection::Hold { ticket: id, until } => {
            pass.dirty |= hold(&mut q.rows, id, until)?;
            pass.held = id == ticket;
        }
        Selection::Winner { .. } => {
            if !scan.commit(&mut q.rows) {
                return Err(invalid("grant conflict"));
            }
            let row = q.owned(ticket, owner)?;
            pass.award = Some(Award {
                grant: row.grant,
                policy: row.policy,
                capacity: poll.own.capacity,
                shared_cpu: poll.own.shared_cpu,
                stability: Stability::Stable,
            });
            pass.dirty = true;
        }
        Selection::Wait => {}
    }
    Ok(pass)
}

struct Submit<'a> {
    request: &'a Request<'a>,
    owner: Process,
    profile: &'a Profile,
}

impl Event for Submit<'_> {
    type Output = Option<(Queued, Pass)>;

    fn react(self, q: &mut Queue) -> io::Result<(Self::Output, bool)> {
        self.request.submit(self.profile, q, self.owner)
    }
}

struct Retry<'a> {
    lease: &'a Lease<'a>,
    until: u64,
}

impl Event for Retry<'_> {
    type Output = Pass;

    fn react(self, q: &mut Queue) -> io::Result<(Pass, bool)> {
        let poll = Poll::begin()?;
        remaining(self.until)?;
        let pass = admit(q, self.lease.ticket, self.lease.owner, &poll)?;
        let dirty = pass.dirty;
        Ok((pass, dirty))
    }
}

struct Release<'a>(&'a Lease<'a>);

enum Released {
    /// The row is gone, or was. True if nothing about its last grant is in doubt.
    Settled(bool),
    /// The claim outlives this owner. Any later process retires it once group and tree are empty.
    Populated,
}

impl Event for Release<'_> {
    type Output = Released;

    fn react(self, q: &mut Queue) -> io::Result<(Released, bool)> {
        let lease = self.0;
        let Some(index) = q.rows.iter().position(|r| r.ticket == lease.ticket && r.owner == lease.owner) else {
            return Ok((Released::Settled(false), false));
        };
        q.stop(lease.ticket, lease.owner, false)?;
        if !q.rows[index].drained()? {
            return Ok((Released::Populated, true));
        }
        let row = q.rows.remove(index);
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
    pub fn new(store: &'a Store, owner: Process, ticket: u64) -> Self {
        Self { store, owner, ticket, granted: false, released: false }
    }

    pub fn acquire(store: &'a Store, request: &Request<'_>) -> io::Result<(Self, Award, Option<NonZeroU64>)> {
        let owner = Process::current()?;
        // One try means one look at the free capacity. A neighbour's short write does not count as that.
        let wait = if request.deadline == 0 { Wait::Admin } else { Wait::Admission(request.deadline) };
        // Immutable estimate only. Reservation of the matching generation still happens under Q.
        let profile = history::profile(store, request.key);
        let (queued, pass) = store.admission(wait, Submit { request, owner, profile: &profile })?.ok_or_else(timeout)?;
        let Queued { ticket, demand, generation, .. } = queued;
        let mut lease = Self::new(store, owner, ticket);
        report(format_args!("J{ticket} queued {} CPU {} MiB", demand.cpu, demand.memory_mib));
        let mut award = lease.wait(pass, request.deadline)?;
        lease.granted = true;
        queued.qualify(&mut award, request.hints);
        if request.deadline != 0 {
            remaining(request.deadline)?;
        }
        Ok((lease, award, generation))
    }

    fn wait(&self, mut pass: Pass, until: u64) -> io::Result<Award> {
        let mut told = false;
        let mut watch = Watch::default();
        loop {
            if let Some(award) = pass.award {
                return Ok(award);
            }
            if pass.held && !told {
                report(format_args!("J{} io_pressure", self.ticket));
                told = true;
            }
            std::thread::sleep(remaining(until)?.min(run::POLL));
            // Read before the decision: whatever is published meanwhile asks for another one.
            let urgent = pass.held || remaining(until)? <= run::TICK;
            if !watch.due(self.store.stamp().ok(), Instant::now(), urgent) {
                continue;
            }
            pass = self.store.admission(Wait::Admission(until), Retry { lease: self, until })?;
        }
    }

    #[cfg(test)]
    pub fn update<T>(&self, edit: impl FnOnce(&mut Row) -> io::Result<T>) -> io::Result<T> {
        self.store.change(Wait::Admin, |q| Ok((edit(q.owned(self.ticket, self.owner)?)?, true)))
    }

    /// A fatal wait error cannot prove drain. Leave recovery to future readers once both owner
    /// and group are positively gone. This path is not a release.
    pub fn defer_recovery(&mut self) {
        self.released = true;
    }

    /// The caller believes the job drained, or it never passed the gate. Its group and tree are read
    /// again under the lock before anything is given back. Never remove a row of another process. A failed release is recoverable by liveness pruning.
    /// The final locked view includes escapes seen only by a competitor, even on a short job.
    pub fn release(&mut self) -> bool {
        if std::mem::replace(&mut self.released, true) {
            return false;
        }
        let wait = if self.granted { Wait::Release } else { Wait::Admin };
        match self.store.submit(wait, Release(self)) {
            Ok(Released::Settled(clean)) => return clean,
            Ok(Released::Populated) => report(format_args!("J{} not confirmed empty; its resources stay reserved", self.ticket)),
            Err(e) => report(format_args!("J{} release unconfirmed: {e}; next admission recovers dead owners", self.ticket)),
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
        Request { key, label: None, hints: Hints { placement: true, ..Hints::default() }, deadline: u64::MAX }
    }

    fn enqueue(state: &Store, request: &Request<'_>) -> (Strategy, bool, Option<NonZeroU64>) {
        enqueue_at(state, request, CAPACITY)
    }

    fn enqueue_at(state: &Store, request: &Request<'_>, capacity: Capacity) -> (Strategy, bool, Option<NonZeroU64>) {
        let owner = Process::current().unwrap();
        let limits = Limits { allowed: (0..capacity.cpu).collect(), shared_cpu: capacity.cpu, capacity, private: None };
        state
            .change(Wait::Admin, |q| {
                let offer = request.enqueue(&history::profile(state, request.key), q, owner, &limits)?;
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
    fn a_waiter_promoted_at_different_totals_cannot_train_the_original_comparison() {
        let root = scratch("grant-capacity");
        let state = Store::under(&root, TEST_BOOT.into());
        let key = "9".repeat(64);
        let req = request(&key);
        let (_, _, generation) = enqueue(&state, &req);
        let queued = Queued { ticket: 1, demand: success(CAPACITY).initial, total: CAPACITY.total(), generation };
        let mut award = Award { grant: Grant::default(), capacity: REDUCED, shared_cpu: REDUCED.cpu, policy: Strategy::Cold, stability: Stability::Stable };
        queued.qualify(&mut award, req.hints);
        let sample = Observation { stability: award.stability, peak_mib: Some(1536), peak_device_tps: Some(2000), ..success(REDUCED) };
        history::record_in_context(&state, &key, generation, sample).unwrap();
        let forecast = forecast_at(&state, &req, REDUCED).0;
        assert_eq!((forecast.expected_ms, forecast.demand.memory_mib, forecast.io.peak_device_tps), (None, 1920, Some(2000)));
        assert_eq!(history::profile(&state, &key).generation(), Some(NonZeroU64::MIN));
        for hints in [Hints::default(), Hints { cpu: Some(2), ..req.hints }, Hints { shared_daemon: true, ..req.hints }] {
            let mut non_slot = Award { stability: Stability::Stable, ..award };
            queued.qualify(&mut non_slot, hints);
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
        Lease::new(&state, row.owner, row.ticket).release();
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
