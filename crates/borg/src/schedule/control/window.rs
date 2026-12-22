use std::time::Duration;

use crate::schedule::{Change, Counters, Grant, Reason, platform::MIB};

/// Guard: discard gaps longer than two nominal 500 ms ticks rather than treating them as stable.
const MAX_GAP: Duration = Duration::from_secs(1);
/// Guard: require two consecutive near-limit, stalled intervals to act without a `high` event.
const MEMORY_PRESSURE_INTERVALS: u8 = 2;
/// Guard: check memory PSI against a 90% threshold so allocation alone is not pressure.
const MEMORY_NEAR_PCT: u128 = 90;
/// Guard: even 1% memory PSI means the interval was not clean enough for a safe return.
const MEMORY_STALL_PCT: u128 = 1;
/// Guard: after a memory change, wait two seconds before another automatic increase.
const MEMORY_GROWTH_COOLDOWN: Duration = Duration::from_secs(2);
/// Guard: one short lull must not cause memory to be reclaimed.
const MEMORY_CLEAN_INTERVALS: usize = 20;
/// Guard: 20 intervals must also span at least ten seconds before RAM can be reclaimed.
const MEMORY_CLEAN_TIME: Duration = Duration::from_secs(10);
/// Guard: bound the rolling history, leaving room for shorter-than-nominal ticks.
const MEMORY_WINDOW: usize = 32;
/// Guard: retain a quarter above the observed working set when returning RAM (5/4 of peak).
const MEMORY_MARGIN_NUM: u128 = 5;
/// Guard: the denominator of the retained quarter margin.
const MEMORY_MARGIN_DEN: u128 = 4;
/// Guard: avoid widening for throughput alone; require 85% of current CPU capacity and PSI.
const CPU_BUSY_PCT: u128 = 85;
/// Guard: runnable threads must spend at least 10% of the interval waiting for CPU.
const CPU_STALL_PCT: u128 = 10;
/// Guard: require four consecutive busy, stalled intervals before lending a CPU.
const CPU_PRESSURE_INTERVALS: u8 = 4;
/// Guard: four busy samples must also cover at least two seconds.
const CPU_PRESSURE_TIME: Duration = Duration::from_secs(2);
/// Guard: a job must use under 60% of the proposed narrower width to relinquish a CPU.
const CPU_IDLE_PCT: u128 = 60;
/// Guard: require five seconds of quiet before an unrequested idle CPU return.
const CPU_IDLE_TIME: Duration = Duration::from_secs(5);
/// Guard: do not automatically undo an operator increase after one short quiet spell.
const OPERATOR_IDLE_COOLDOWN: Duration = Duration::from_secs(10);
/// Derived: cgroup counters use microseconds, while the monotonic sample clock uses nanoseconds.
const NS_PER_US: u128 = 1000;

/// Evidence maintained only by the owner from cumulative counters on its monotonic job clock.
#[derive(Default)]
pub(in crate::schedule) struct Window {
    previous: Option<(Duration, Counters)>,
    interrupted: bool,
    io_stalled: Option<bool>,
    memory: MemoryWindow,
    cpu: CpuWindow,
}

impl Window {
    /// Evidence can become invalid without undoing a confirmed change or its cooldown.
    /// Keep the previous counters: known pressure is a veto even across uncertain coverage.
    pub(in crate::schedule) fn discard(&mut self) {
        self.memory.reset();
        self.cpu.reset();
        self.interrupted = true;
    }

    /// Return measured memory pressure even when it cannot justify raising this job's limit.
    /// A baseline, including the first sample after a gap, is not itself an interval.
    pub(in crate::schedule) fn sample(&mut self, elapsed: Duration, counters: Counters, grant: &Grant, io_stalled: Option<bool>) -> bool {
        self.io_stalled = io_stalled;
        let previous = self.previous.replace((elapsed, counters));
        let interrupted = std::mem::take(&mut self.interrupted);
        let Some(tick) = interval(previous, elapsed, counters) else {
            self.memory.blocked = None;
            self.memory.reset();
            self.cpu.reset();
            return false;
        };
        let mixed = interrupted || tick.start < self.memory.adjusted_at;
        self.memory.sample(&tick, grant.current.memory_mib, mixed);
        if mixed {
            self.cpu.reset();
        } else if grant.backend.live_cpu() && !grant.fixed_cpu && !grant.hold_cpu {
            let clear = self.memory.blocked == Some(false) && io_stalled == Some(false);
            self.cpu.sample(&tick, grant.current.cpu, clear);
        }
        self.memory.blocked == Some(true)
    }

    /// Reset only evidence affected by a verified adjustment. An interval crossing a change
    /// cannot speak for either grant, even when the previous sample preceded the write by little.
    pub(in crate::schedule) fn changed(&mut self, elapsed: Duration, change: &Change) {
        let operator = change.reason == Reason::Operator;
        if change.from.cpu != change.to.cpu {
            self.cpu.reset();
            self.cpu.adjusted_at = elapsed;
            if operator {
                self.cpu.idle_after = idle_after(elapsed, change.to.cpu > change.from.cpu);
            }
        }
        if change.from.memory_mib != change.to.memory_mib {
            self.memory.reset();
            self.memory.adjusted_at = elapsed;
            self.memory.growth_after = elapsed.saturating_add(MEMORY_GROWTH_COOLDOWN);
            self.cpu.clear_hunger();
            if operator {
                self.memory.idle_after = idle_after(elapsed, change.to.memory_mib > change.from.memory_mib);
            }
        }
    }

    /// Repeat the same PSI test at the write boundary. A stale sample never authorizes a return.
    #[cfg(target_os = "linux")]
    pub(in crate::schedule) fn memory_quiet(before: Option<u64>, after: Option<u64>, span: Duration) -> bool {
        !span.is_zero() && span <= MAX_GAP && stall_reached(before, after, span, MEMORY_STALL_PCT) == Some(false)
    }

    /// Whether there may be a safe memory return; the exact floor can exceed the target.
    pub(in crate::schedule) fn memory_ready(&self) -> bool {
        self.memory.clean.ready()
    }

    /// Known memory or I/O pressure vetoes all CPU growth, including operator requests.
    pub(in crate::schedule) fn cpu_blocked(&self) -> bool {
        self.io_stalled == Some(true) || self.memory.blocked == Some(true)
    }

    pub(in crate::schedule) fn memory_pressure(&self) -> bool {
        self.memory.high || self.memory.near >= MEMORY_PRESSURE_INTERVALS
    }

    pub(super) fn memory_growth_allowed(&self) -> bool {
        self.elapsed() >= self.memory.growth_after
    }

    pub(super) fn memory_idle_allowed(&self) -> bool {
        self.elapsed() >= self.memory.idle_after
    }

    pub(super) fn memory_floor(&self) -> Option<u64> {
        let peak = u128::from(self.memory.clean.peak()?);
        u64::try_from((peak * MEMORY_MARGIN_NUM).div_ceil(MEMORY_MARGIN_DEN * u128::from(MIB))).ok()
    }

    pub(super) fn cpu_hungry(&self) -> bool {
        self.cpu.busy_intervals >= CPU_PRESSURE_INTERVALS && self.cpu.busy_time >= CPU_PRESSURE_TIME
    }

    pub(super) fn cpu_idle(&self) -> bool {
        self.cpu.quiet_time >= CPU_IDLE_TIME && self.elapsed() >= self.cpu.idle_after
    }

    fn elapsed(&self) -> Duration {
        self.previous.map_or(Duration::ZERO, |(time, _)| time)
    }
}

fn idle_after(elapsed: Duration, grew: bool) -> Duration {
    if grew { elapsed.saturating_add(OPERATOR_IDLE_COOLDOWN) } else { elapsed }
}

struct Interval {
    start: Duration,
    span: Duration,
    before: Counters,
    after: Counters,
}

fn interval(previous: Option<(Duration, Counters)>, elapsed: Duration, after: Counters) -> Option<Interval> {
    let (start, before) = previous?;
    let span = elapsed.checked_sub(start)?;
    (!span.is_zero() && span <= MAX_GAP).then_some(Interval { start, span, before, after })
}

fn delta(before: Option<u64>, after: Option<u64>) -> Option<u64> {
    after?.checked_sub(before?)
}

/// Compare a PSI delta with the interval before rounding either side.
fn stall_reached(before: Option<u64>, after: Option<u64>, span: Duration, pct: u128) -> Option<bool> {
    let stalled_ns = u128::from(delta(before, after)?) * NS_PER_US;
    Some(stalled_ns * 100 >= span.as_nanos() * pct)
}

#[derive(Default)]
struct MemoryWindow {
    clean: CleanMemory,
    near: u8,
    high: bool,
    blocked: Option<bool>,
    adjusted_at: Duration,
    growth_after: Duration,
    idle_after: Duration,
}

impl MemoryWindow {
    fn reset(&mut self) {
        self.clean.clear();
        self.near = 0;
        self.high = false;
        self.blocked = self.blocked.filter(|&blocked| blocked);
    }

    fn sample(&mut self, tick: &Interval, current_mib: u64, mixed: bool) {
        let stalled = stall_reached(tick.before.memory_some_us, tick.after.memory_some_us, tick.span, MEMORY_STALL_PCT);
        let high = delta(tick.before.high, tick.after.high);
        let tree_high = delta(tick.before.tree_high, tick.after.tree_high);
        let oom = delta(tick.before.oom, tick.after.oom);
        self.blocked = memory_blocked([high, tree_high, oom], stalled);
        if mixed {
            // Across a change or loss of coverage, pressure can only veto; it cannot authorize a resize.
            self.reset();
            return;
        }
        self.high = high.is_some_and(|count| count > 0);
        let near = stalled == Some(true)
            && tick.after.current_bytes.is_some_and(|bytes| u128::from(bytes) * 100 >= u128::from(current_mib) * u128::from(MIB) * MEMORY_NEAR_PCT);
        self.near = if near { self.near.saturating_add(1) } else { 0 };
        if self.blocked == Some(false)
            && let Some(peak) = interval_peak(tick)
        {
            self.clean.push(CleanTick { span: tick.span, peak });
        } else {
            self.clean.clear();
        }
    }
}

fn memory_blocked(events: [Option<u64>; 3], stalled: Option<bool>) -> Option<bool> {
    if stalled == Some(true) || events.iter().flatten().any(|&count| count > 0) {
        Some(true)
    } else if events == [Some(0); 3] {
        stalled
    } else {
        None
    }
}

fn interval_peak(tick: &Interval) -> Option<u64> {
    // The descriptor-local peak includes bursts hidden by an older, larger lifetime record.
    let observed = tick.before.current_bytes?.max(tick.after.current_bytes?).max(tick.after.interval_peak_bytes?);
    match (tick.before.peak_bytes, tick.after.peak_bytes) {
        (Some(before), Some(after)) if after < before => None,
        (Some(before), Some(after)) if after > before => Some(observed.max(after)),
        _ => Some(observed),
    }
}

#[derive(Clone, Copy, Default)]
struct CleanTick {
    span: Duration,
    peak: u64,
}

#[derive(Default)]
struct CleanMemory {
    ticks: [CleanTick; MEMORY_WINDOW],
    next: usize,
    len: usize,
    span: Duration,
}

impl CleanMemory {
    fn clear(&mut self) {
        self.len = 0;
        self.span = Duration::ZERO;
    }

    fn push(&mut self, tick: CleanTick) {
        if self.len == MEMORY_WINDOW {
            self.span -= self.ticks[self.next].span;
        } else {
            self.len += 1;
        }
        self.ticks[self.next] = tick;
        self.next = (self.next + 1) % MEMORY_WINDOW;
        self.span += tick.span;
    }

    fn ready(&self) -> bool {
        self.len >= MEMORY_CLEAN_INTERVALS && self.span >= MEMORY_CLEAN_TIME
    }

    fn peak(&self) -> Option<u64> {
        if !self.ready() {
            return None;
        }
        let mut span = Duration::ZERO;
        let mut peak = 0;
        for count in 1..=self.len {
            let tick = &self.ticks[(self.next + MEMORY_WINDOW - count) % MEMORY_WINDOW];
            span += tick.span;
            peak = peak.max(tick.peak);
            if count >= MEMORY_CLEAN_INTERVALS && span >= MEMORY_CLEAN_TIME {
                return Some(peak);
            }
        }
        None
    }
}

#[derive(Default)]
struct CpuWindow {
    busy_intervals: u8,
    busy_time: Duration,
    quiet_time: Duration,
    adjusted_at: Duration,
    idle_after: Duration,
}

impl CpuWindow {
    fn reset(&mut self) {
        self.clear_hunger();
        self.quiet_time = Duration::ZERO;
    }

    fn clear_hunger(&mut self) {
        self.busy_intervals = 0;
        self.busy_time = Duration::ZERO;
    }

    fn sample(&mut self, tick: &Interval, width: u32, clear: bool) {
        let usage = delta(tick.before.cpu_usage_us, tick.after.cpu_usage_us);
        let Some(usage) = usage.filter(|_| tick.start >= self.adjusted_at) else {
            self.reset();
            return;
        };
        let used = u128::from(usage) * NS_PER_US * 100;
        let span = tick.span.as_nanos();
        let quiet = used < span * u128::from(width.saturating_sub(1)) * CPU_IDLE_PCT;
        self.quiet_time = if quiet { self.quiet_time.saturating_add(tick.span) } else { Duration::ZERO };
        let busy = clear
            && used >= span * u128::from(width) * CPU_BUSY_PCT
            && stall_reached(tick.before.cpu_some_us, tick.after.cpu_some_us, tick.span, CPU_STALL_PCT) == Some(true);
        if busy {
            self.busy_intervals = self.busy_intervals.saturating_add(1);
            self.busy_time = self.busy_time.saturating_add(tick.span);
        } else {
            self.clear_hunger();
        }
    }
}
