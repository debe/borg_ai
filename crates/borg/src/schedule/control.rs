//! Select one resize from confirmed reservations and bounded owner-local evidence. The owner
//! is responsible for exit/cancellation priority, revalidation under lock, and OS readback.

mod window;

use super::protocol::{self, Choice, Wants};
use super::{Counters, CpuSet, Demand, Grant, Pool, Reason, Target};
use std::hint::black_box;
use std::io;
use std::time::Duration;

pub(super) use window::Window;

/// Guard: reclaim at least 10% of the current RAM grant unless required or requested.
const MIN_MEMORY_SAVING_PCT: u128 = 10;
/// Guard: relieve RAM pressure by a quarter at a time, never more than the verified spare.
const MEMORY_GROWTH_DIVISOR: u64 = 4;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Decision {
    Hold(&'static str),
    Change(Change),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Change {
    pub to: Demand,
    pub cpu_ids: CpuSet,
    pub reason: Reason,
}

const IDLE: &str = "idle";

/// Check a mailbox request before recording it. The owner checks the exact safe RAM floor and
/// confirms even a no-op; the submitter has only the owner's last published readiness flags.
pub(super) fn preflight(grant: &Grant, pool: &Pool, target: Target, memory_ready: bool, cpu_blocked: bool) -> Result<(), &'static str> {
    if !supported(grant, target) {
        return Err("unsupported");
    }
    if pool.drift {
        return Err("busy");
    }
    match target {
        Target::Cpu(width) => preflight_cpu(grant, pool, width, cpu_blocked),
        Target::MemoryMib(mib) if mib == grant.current.memory_mib => Ok(()),
        Target::MemoryMib(mib) => preflight_memory(grant, pool, mib, memory_ready),
    }
}

fn supported(grant: &Grant, target: Target) -> bool {
    match target {
        Target::Cpu(_) => grant.backend.live_cpu(),
        Target::MemoryMib(_) => grant.backend.live_memory(),
    }
}

fn unchanged(grant: &Grant, target: Target) -> bool {
    match target {
        Target::Cpu(width) => width == grant.current.cpu,
        Target::MemoryMib(mib) => mib == grant.current.memory_mib,
    }
}

fn preflight_cpu(grant: &Grant, pool: &Pool, width: u32, blocked: bool) -> Result<(), &'static str> {
    if grant.fixed_cpu {
        return Err("fixed");
    }
    if width < grant.base.cpu {
        return Err("unsafe");
    }
    let additional = width.saturating_sub(grant.current.cpu);
    if additional == 0 {
        return Ok(());
    }
    if blocked {
        return Err("pressure");
    }
    growth_allowed(pool, additional <= pool.spare.cpu && additional <= pool.free_ids.len())
}

fn preflight_memory(grant: &Grant, pool: &Pool, mib: u64, ready: bool) -> Result<(), &'static str> {
    if mib < grant.base.memory_mib {
        return Err("unsafe");
    }
    match mib.checked_sub(grant.current.memory_mib) {
        Some(additional) => growth_allowed(pool, additional <= pool.spare.memory_mib),
        None if ready => Ok(()),
        None => Err("unsafe"),
    }
}

fn growth_allowed(pool: &Pool, fits: bool) -> Result<(), &'static str> {
    if pool.waiting || pool.drift {
        Err("busy")
    } else if pool.over_budget || !fits {
        Err("capacity")
    } else {
        Ok(())
    }
}

/// A stale waiter must never suppress an action. Recheck these decisions under the writer lock.
pub(super) fn may_act(state: &Window, grant: &Grant) -> bool {
    let relief = grant.backend.live_memory() && state.memory_pressure() && state.memory_growth_allowed();
    relief || state.cpu_hungry() || idle_return(state, grant).is_some()
}

/// A quiet loan only needs the writer if there is actual demand for a recall.
pub(super) fn recallable(state: &Window, grant: &Grant) -> bool {
    grant.current.cpu > grant.base.cpu || memory_return(state, grant, Reason::Budget).is_some()
}

/// The addressed job. Without `permitted` its placement is in doubt and nothing may be written.
#[derive(Clone, Copy)]
pub(super) struct Turn {
    pub ticket: u64,
    pub revision: u64,
    pub permitted: bool,
}

type Offer = Result<Change, &'static str>;

/// Every adjustment that would be possible on its own, each measured without regard to the others.
struct Proposals {
    recall: Option<Change>,
    asked: Option<Offer>,
    relief: Offer,
    growth: Offer,
    idle: Option<Change>,
}

impl Proposals {
    fn measure(state: &Window, grant: &Grant, pool: &Pool, request: Option<Target>) -> Self {
        Self {
            recall: recall_reason(pool).and_then(|reason| recall(state, grant, reason)),
            asked: request.map(|target| operator(state, grant, pool, target)),
            relief: memory_relief(state, grant, pool),
            growth: cpu_growth(state, grant, pool),
            idle: idle_return(state, grant),
        }
    }

    fn wants(&self, permitted: bool) -> Wants {
        Wants {
            permitted,
            recall: self.recall.is_some(),
            asked: self.asked.as_ref().map(Result::is_ok),
            relief: self.relief.is_ok(),
            growth: self.growth.is_ok(),
            idle: self.idle.is_some(),
        }
    }

    fn pick(self, choice: Choice) -> io::Result<Decision> {
        let picked = match choice {
            Choice::Inhibited => return Ok(Decision::Hold("drift")),
            Choice::Recall => self.recall,
            Choice::Operator | Choice::Denied => return self.asked.map(settled).ok_or_else(unmatched),
            Choice::Relief => self.relief.ok(),
            Choice::Growth => self.growth.ok(),
            Choice::Return => self.idle,
            Choice::Hold => return Ok(Decision::Hold(self.relief.err().filter(|&why| why != IDLE).or(self.growth.err()).unwrap_or(IDLE))),
        };
        picked.map(Decision::Change).ok_or_else(unmatched)
    }
}

/// The net picks one proposal. Only `Reason::Operator` can apply the request's target.
pub(super) fn decide(turn: Turn, state: &Window, grant: &Grant, pool: &Pool, request: Option<Target>) -> io::Result<Decision> {
    let proposals = Proposals::measure(state, grant, pool, request);
    let choice = protocol::control(turn.ticket, turn.revision, proposals.wants(turn.permitted))?;
    proposals.pick(choice)
}

fn settled(asked: Offer) -> Decision {
    asked.map_or_else(Decision::Hold, Decision::Change)
}

fn unmatched() -> io::Error {
    super::store::invalid("choice without its proposal")
}

fn recall_reason(pool: &Pool) -> Option<Reason> {
    if pool.waiting {
        Some(Reason::Waiting)
    } else if pool.over_budget {
        Some(Reason::Budget)
    } else {
        None
    }
}

fn recall(state: &Window, grant: &Grant, reason: Reason) -> Option<Change> {
    if grant.backend.live_cpu() && grant.current.cpu > grant.base.cpu {
        return Some(cpu_change(grant, grant.base.cpu, &CpuSet::default(), reason));
    }
    memory_return(state, grant, reason)
}

fn operator(state: &Window, grant: &Grant, pool: &Pool, target: Target) -> Offer {
    preflight(grant, pool, target, state.memory_ready(), state.cpu_blocked())?;
    if unchanged(grant, target) {
        return Err("unchanged");
    }
    match target {
        Target::Cpu(width) => Ok(cpu_change(grant, width, &pool.free_ids, Reason::Operator)),
        Target::MemoryMib(mib) if mib > grant.current.memory_mib => Ok(memory_change(grant, mib, Reason::Operator)),
        Target::MemoryMib(mib) => {
            if state.memory_floor().is_some_and(|floor| mib >= floor) {
                Ok(memory_change(grant, mib, Reason::Operator))
            } else {
                Err("unsafe")
            }
        }
    }
}

fn memory_relief(state: &Window, grant: &Grant, pool: &Pool) -> Offer {
    growth_allowed(pool, true)?;
    if !grant.backend.live_memory() || !state.memory_pressure() {
        return Err(IDLE);
    }
    if !state.memory_growth_allowed() {
        return Err("cooldown");
    }
    let current = grant.current.memory_mib;
    let spare = pool.spare.memory_mib.min(u64::MAX - current);
    if spare == 0 {
        return Err("capacity");
    }
    let grown = current + current.div_ceil(MEMORY_GROWTH_DIVISOR).min(spare);
    Ok(memory_change(grant, grown, Reason::MemoryPressure))
}

fn cpu_growth(state: &Window, grant: &Grant, pool: &Pool) -> Offer {
    growth_allowed(pool, true)?;
    if state.cpu_blocked() {
        return Err("pressure");
    }
    if !grant.backend.live_cpu() || grant.fixed_cpu || grant.hold_cpu || !state.cpu_hungry() {
        return Err(IDLE);
    }
    if pool.spare.cpu == 0 || pool.free_ids.is_empty() {
        return Err("capacity");
    }
    Ok(cpu_change(grant, grant.current.cpu + 1, &pool.free_ids, Reason::CpuPressure))
}

fn idle_return(state: &Window, grant: &Grant) -> Option<Change> {
    if grant.backend.live_cpu() && !grant.fixed_cpu && !grant.hold_cpu && grant.current.cpu > grant.base.cpu && state.cpu_idle() {
        return Some(cpu_change(grant, grant.current.cpu - 1, &CpuSet::default(), Reason::Idle));
    }
    memory_return(state, grant, Reason::Idle)
}

fn memory_return(state: &Window, grant: &Grant, reason: Reason) -> Option<Change> {
    if !grant.backend.live_memory() || grant.current.memory_mib <= grant.base.memory_mib {
        return None;
    }
    let idle = reason == Reason::Idle;
    if idle && !state.memory_idle_allowed() {
        return None;
    }
    let to = state.memory_floor()?.max(grant.base.memory_mib);
    let saved = grant.current.memory_mib.checked_sub(to)?;
    if saved == 0 || (idle && u128::from(saved) * 100 < u128::from(grant.current.memory_mib) * MIN_MEMORY_SAVING_PCT) {
        return None;
    }
    Some(memory_change(grant, to, reason))
}

fn cpu_change(grant: &Grant, cpu: u32, free: &CpuSet, reason: Reason) -> Change {
    let cpu_ids = if cpu > grant.current.cpu {
        grant.cpu_ids.union(&free.lowest(cpu - grant.current.cpu))
    } else {
        let extras = grant.cpu_ids.difference(&grant.base_ids);
        grant.base_ids.union(&extras.lowest(cpu - grant.base.cpu))
    };
    Change { to: Demand { cpu, ..grant.current }, cpu_ids, reason }
}

fn memory_change(grant: &Grant, memory_mib: u64, reason: Reason) -> Change {
    Change { to: Demand { memory_mib, ..grant.current }, cpu_ids: grant.cpu_ids, reason }
}

fn bench_loan() -> (Window, Grant) {
    let ids = [2, 67].into_iter().collect();
    let base = Demand { cpu: 2, memory_mib: 1024 };
    let grant =
        Grant { base, current: Demand { memory_mib: 1280, ..base }, base_ids: ids, cpu_ids: ids, backend: super::Backend::CgroupCpuset, ..Grant::default() };
    let mut state = Window::default();
    let counters = Counters {
        current_bytes: Some(900 * super::platform::MIB),
        interval_peak_bytes: Some(900 * super::platform::MIB),
        high: Some(0),
        tree_high: Some(0),
        oom: Some(0),
        memory_some_us: Some(0),
        cpu_usage_us: Some(0),
        cpu_some_us: Some(0),
        ..Counters::default()
    };
    for i in 0..=20 {
        state.sample(Duration::from_millis(i * 500), counters, &grant, Some(false));
    }
    (state, grant)
}

/// Benchmark a production idle-return decision with a fully populated clean window.
pub(super) fn bench() -> impl FnMut() -> u64 {
    let (state, grant) = bench_loan();
    let (pool, turn) = (Pool::default(), Turn { ticket: 1, revision: 0, permitted: true });
    move || match black_box(decide(turn, black_box(&state), black_box(&grant), black_box(&pool), None)) {
        Ok(Decision::Change(change)) => change.to.memory_mib,
        _ => 0,
    }
}

/// The same proposals without the net's choice between them.
pub(super) fn bench_proposals() -> impl FnMut() -> u64 {
    let (state, grant) = bench_loan();
    let pool = Pool::default();
    move || {
        let proposals = black_box(Proposals::measure(black_box(&state), black_box(&grant), black_box(&pool), None));
        proposals.idle.map_or(0, |change| change.to.memory_mib)
    }
}

#[cfg(test)]
mod tests;
