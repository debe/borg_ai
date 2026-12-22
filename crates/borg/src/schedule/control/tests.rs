use super::*;
use crate::schedule::{Backend, Change, platform::MIB};

const TURN: Turn = Turn { ticket: 7, revision: 3, permitted: true };

fn ids(cpus: &[u32]) -> CpuSet {
    cpus.iter().copied().collect()
}

fn grant() -> Grant {
    let base = Demand { cpu: 2, memory_mib: 1024 };
    Grant { base, current: base, base_ids: ids(&[2, 67]), cpu_ids: ids(&[2, 67]), backend: Backend::CgroupCpuset, ..Grant::default() }
}

fn pool() -> Pool {
    Pool { spare: Demand { cpu: 3, memory_mib: 2048 }, free_ids: ids(&[1, 65, 900]), ..Pool::default() }
}

struct Replay {
    state: Window,
    grant: Grant,
    counts: Counters,
    ms: u64,
    io_stalled: Option<bool>,
}

impl Replay {
    fn new(grant: Grant) -> Self {
        let counts = Counters {
            current_bytes: Some(900 * MIB),
            peak_bytes: Some(2400 * MIB),
            interval_peak_bytes: Some(0),
            high_bytes: Some(grant.current.memory_mib * MIB),
            high: Some(0),
            tree_high: Some(0),
            oom: Some(0),
            cpu_usage_us: Some(0),
            memory_some_us: Some(0),
            cpu_some_us: Some(0),
        };
        let mut state = Window::default();
        state.sample(Duration::ZERO, counts, &grant, None);
        Self { state, grant, counts, ms: 0, io_stalled: Some(false) }
    }

    fn tick(&mut self, millis: u64) {
        self.ms += millis;
        self.state.sample(Duration::from_millis(self.ms), self.counts, &self.grant, self.io_stalled);
    }

    fn busy_tick(&mut self, millis: u64) {
        self.counts.cpu_usage_us = self.counts.cpu_usage_us.map(|prev| prev + u64::from(self.grant.current.cpu) * millis * 850);
        self.counts.cpu_some_us = self.counts.cpu_some_us.map(|prev| prev + millis * 100);
        self.tick(millis);
    }

    fn quiet_ticks(&mut self, count: u32) {
        for _ in 0..count {
            self.tick(500);
        }
    }

    fn decision(&self, pool: &Pool) -> Decision {
        decide(TURN, &self.state, &self.grant, pool, None).unwrap()
    }

    fn request(&self, pool: &Pool, target: Target) -> Decision {
        decide(TURN, &self.state, &self.grant, pool, Some(target)).unwrap()
    }

    fn applied(&mut self, decision: Decision) {
        let Decision::Change(super::Change { to, cpu_ids, reason }) = decision else { panic!("expected a change: {decision:?}") };
        let change = Change { revision: 1, from: self.grant.current, to, reason, elapsed_ms: self.ms };
        self.applied_at(change, self.ms);
        self.grant.current = to;
        self.grant.cpu_ids = cpu_ids;
    }

    fn applied_at(&mut self, change: Change, millis: u64) {
        self.state.changed(Duration::from_millis(millis), &change);
    }
}

fn memory(to: u64, cpus: &[u32], reason: Reason) -> Decision {
    Decision::Change(super::Change { to: Demand { cpu: u32::try_from(cpus.len()).unwrap(), memory_mib: to }, cpu_ids: ids(cpus), reason })
}

#[test]
fn a_high_event_gets_ram_relief_even_during_storage_stalls() {
    let mut trace = Replay::new(grant());
    trace.io_stalled = Some(true);
    trace.counts.memory_some_us = None;
    trace.counts.high = Some(1);
    trace.tick(500);
    let increase = trace.decision(&pool());
    assert_eq!(increase, memory(1280, &[2, 67], Reason::MemoryPressure));
    assert_eq!(trace.request(&pool(), Target::Cpu(3)), Decision::Hold("pressure"));
    trace.applied(increase);

    for high in 2..=4 {
        trace.counts.high = Some(high);
        trace.tick(500);
        assert_eq!(trace.decision(&pool()), Decision::Hold("cooldown"));
    }

    trace.counts.high = Some(5);
    trace.tick(500);
    let mut constrained = pool();
    constrained.spare.memory_mib = 80;
    assert_eq!(trace.decision(&constrained), memory(1360, &[2, 67], Reason::MemoryPressure));
    constrained.spare.memory_mib = 0;
    assert_eq!(trace.decision(&constrained), Decision::Hold("capacity"));
}

#[test]
fn cache_usage_is_not_pressure_and_stalls_need_two_near_limit_intervals() {
    let mut grant = grant();
    grant.current.memory_mib = 1025;
    let mut trace = Replay::new(grant);
    trace.counts.current_bytes = Some(1000 * MIB);
    trace.quiet_ticks(4);
    assert_eq!(trace.decision(&pool()), Decision::Hold("idle"));

    trace.counts.memory_some_us = Some(5_000);
    trace.tick(500);
    assert_eq!(trace.decision(&pool()), Decision::Hold("pressure"));
    trace.counts.current_bytes = Some(900 * MIB);
    trace.counts.memory_some_us = Some(10_000);
    trace.tick(500);
    assert_eq!(trace.decision(&pool()), Decision::Hold("pressure"));
    trace.counts.current_bytes = Some(1000 * MIB);
    trace.counts.memory_some_us = Some(15_000);
    trace.tick(500);
    assert_eq!(trace.decision(&pool()), Decision::Hold("pressure"));
    trace.counts.memory_some_us = Some(20_000);
    trace.tick(500);
    assert_eq!(trace.decision(&pool()), memory(1282, &[2, 67], Reason::MemoryPressure));
}

#[test]
fn growth_needs_four_busy_intervals_and_waiters_recall_all_loans() {
    let mut trace = Replay::new(grant());
    for _ in 0..3 {
        trace.busy_tick(500);
        assert_eq!(trace.decision(&pool()), Decision::Hold("idle"));
    }
    trace.busy_tick(500);
    let increase = trace.decision(&pool());
    assert_eq!(increase, memory(1024, &[1, 2, 67], Reason::CpuPressure));
    trace.applied(increase);
    assert_eq!(trace.decision(&pool()), Decision::Hold("idle"));

    let mut waiting = pool();
    waiting.waiting = true;
    assert_eq!(trace.request(&waiting, Target::MemoryMib(1280)), memory(1024, &[2, 67], Reason::Waiting));
    let over = Pool { over_budget: true, ..pool() };
    assert_eq!(trace.decision(&over), memory(1024, &[2, 67], Reason::Budget));
}

#[test]
fn cpu_hunger_needs_measured_pressure_and_two_seconds() {
    let mut trace = Replay::new(grant());
    trace.counts.cpu_some_us = None;
    for _ in 0..5 {
        trace.busy_tick(500);
    }
    assert_eq!(trace.decision(&pool()), Decision::Hold("idle"));
    assert_eq!(trace.request(&pool(), Target::Cpu(3)), memory(1024, &[1, 2, 67], Reason::Operator));

    trace.counts.cpu_some_us = Some(0);
    trace.tick(500);
    for _ in 0..6 {
        trace.busy_tick(300);
        assert_eq!(trace.decision(&pool()), Decision::Hold("idle"));
    }
    trace.busy_tick(300);
    assert_eq!(trace.decision(&pool()), memory(1024, &[1, 2, 67], Reason::CpuPressure));
}

#[test]
fn sustained_io_pressure_resets_cpu_hunger_but_does_not_prevent_return() {
    let mut trace = Replay::new(grant());
    for _ in 0..3 {
        trace.busy_tick(500);
    }
    trace.io_stalled = Some(true);
    trace.busy_tick(500);
    assert_eq!(trace.decision(&pool()), Decision::Hold("pressure"));
    assert_eq!(trace.request(&pool(), Target::Cpu(3)), Decision::Hold("pressure"));
    trace.io_stalled = Some(false);
    for _ in 0..3 {
        trace.busy_tick(500);
        assert_eq!(trace.decision(&pool()), Decision::Hold("idle"));
    }
    trace.busy_tick(500);
    let increase = trace.decision(&pool());
    trace.applied(increase);

    trace.io_stalled = Some(true);
    trace.quiet_ticks(10);
    assert_eq!(trace.decision(&pool()), memory(1024, &[2, 67], Reason::Idle));
}

#[test]
fn missing_io_pressure_requires_four_fresh_busy_intervals_after_recovery() {
    let mut trace = Replay::new(grant());
    for _ in 0..3 {
        trace.busy_tick(500);
    }
    trace.io_stalled = None;
    for _ in 0..5 {
        trace.busy_tick(500);
        assert_eq!(trace.decision(&pool()), Decision::Hold("idle"));
    }
    assert_eq!(trace.request(&pool(), Target::Cpu(3)), memory(1024, &[1, 2, 67], Reason::Operator));

    trace.io_stalled = Some(false);
    for _ in 0..3 {
        trace.busy_tick(500);
        assert_eq!(trace.decision(&pool()), Decision::Hold("idle"));
    }
    trace.busy_tick(500);
    assert_eq!(trace.decision(&pool()), memory(1024, &[1, 2, 67], Reason::CpuPressure));
}

#[test]
fn counter_regression_and_missing_memory_pressure_reset_cpu_growth() {
    let mut trace = Replay::new(grant());
    for _ in 0..3 {
        trace.busy_tick(500);
    }
    trace.counts.cpu_usage_us = Some(0);
    trace.tick(500);
    assert_eq!(trace.decision(&pool()), Decision::Hold("idle"));
    for _ in 0..3 {
        trace.busy_tick(500);
    }
    trace.counts.memory_some_us = None;
    for _ in 0..5 {
        trace.busy_tick(500);
        assert_eq!(trace.decision(&pool()), Decision::Hold("idle"));
    }
    assert_eq!(trace.request(&pool(), Target::Cpu(3)), memory(1024, &[1, 2, 67], Reason::Operator));
}

#[test]
fn a_fixed_or_probe_width_does_not_expand_automatically() {
    for grant in [Grant { fixed_cpu: true, ..grant() }, Grant { hold_cpu: true, ..grant() }] {
        let mut trace = Replay::new(grant);
        for _ in 0..4 {
            trace.busy_tick(500);
        }
        assert_eq!(trace.decision(&pool()), Decision::Hold("idle"));
        let expected = if grant.fixed_cpu { Decision::Hold("fixed") } else { memory(1024, &[1, 2, 67], Reason::Operator) };
        assert_eq!(trace.request(&pool(), Target::Cpu(3)), expected);
    }
}

#[test]
fn idle_cpu_return_waits_for_five_seconds_and_keeps_sparse_base_ids() {
    let mut grant = grant();
    grant.current.cpu = 4;
    grant.cpu_ids = ids(&[1, 2, 67, 900]);
    let mut trace = Replay::new(grant);
    trace.quiet_ticks(9);
    assert_eq!(trace.decision(&pool()), Decision::Hold("idle"));
    // Exactly 60% of the narrower width is not quiet.
    trace.counts.cpu_usage_us = Some(900_000);
    trace.tick(500);
    assert_eq!(trace.decision(&pool()), Decision::Hold("idle"));
    trace.quiet_ticks(10);
    assert_eq!(trace.decision(&pool()), memory(1024, &[1, 2, 67], Reason::Idle));
}

#[test]
fn operator_increase_suppresses_idle_but_not_safety_recall() {
    let mut trace = Replay::new(grant());
    trace.applied(trace.request(&pool(), Target::Cpu(4)));
    trace.quiet_ticks(19);
    assert_eq!(trace.decision(&pool()), Decision::Hold("idle"));
    assert_eq!(trace.decision(&Pool { waiting: true, ..pool() }), memory(1024, &[2, 67], Reason::Waiting));
    trace.tick(500);
    assert_eq!(trace.decision(&pool()), memory(1024, &[1, 2, 67], Reason::Idle));
}

#[test]
fn cpu_interval_crossing_a_grant_change_does_not_count_at_new_width() {
    let mut trace = Replay::new(grant());
    let change = Change { revision: 1, from: trace.grant.current, to: Demand { cpu: 3, memory_mib: 1024 }, reason: Reason::CpuPressure, elapsed_ms: 1 };
    trace.applied_at(change, 1);
    trace.grant.current = change.to;
    trace.grant.cpu_ids = ids(&[1, 2, 67]);
    let pool = Pool { free_ids: ids(&[65, 900]), ..pool() };
    for _ in 0..4 {
        trace.busy_tick(500);
        assert_eq!(trace.decision(&pool), Decision::Hold("idle"));
    }
    trace.busy_tick(500);
    assert_eq!(trace.decision(&pool), memory(1024, &[1, 2, 65, 67], Reason::CpuPressure));
}

fn memory_loan(mib: u64) -> Grant {
    let mut grant = grant();
    grant.current.memory_mib = mib;
    grant
}

fn crossing_memory_boundary(coverage_lost: bool) -> Replay {
    let mut trace = Replay::new(if coverage_lost { memory_loan(1280) } else { grant() });
    if coverage_lost {
        trace.state.discard();
    } else {
        let from = trace.grant.current;
        let to = Demand { memory_mib: 1280, ..from };
        trace.applied_at(Change { revision: 1, from, to, reason: Reason::MemoryPressure, elapsed_ms: 1 }, 1);
        trace.grant.current = to;
    }
    trace
}

#[test]
fn measured_pressure_across_a_boundary_vetoes_cpu_growth_without_triggering_relief() {
    for coverage_lost in [true, false] {
        for (psi, high, tree_high, oom) in [(5_000, 0, 0, 0), (0, 1, 1, 0), (0, 0, 1, 0), (0, 0, 0, 1)] {
            let mut trace = crossing_memory_boundary(coverage_lost);
            trace.counts.memory_some_us = Some(psi);
            trace.counts.high = Some(high);
            trace.counts.tree_high = Some(tree_high);
            trace.counts.oom = Some(oom);
            trace.busy_tick(500);
            assert_eq!(trace.request(&pool(), Target::Cpu(3)), Decision::Hold("pressure"));
            assert_eq!(trace.decision(&pool()), Decision::Hold("pressure"));
            trace.busy_tick(500);
            assert_eq!(trace.request(&pool(), Target::Cpu(3)), memory(1280, &[1, 2, 67], Reason::Operator));
        }
    }
}

#[test]
fn a_clear_interval_across_a_boundary_is_not_evidence_for_growth_or_return() {
    for coverage_lost in [true, false] {
        let mut trace = crossing_memory_boundary(coverage_lost);
        trace.busy_tick(500);
        for _ in 0..3 {
            trace.busy_tick(500);
            assert_eq!(trace.decision(&pool()), Decision::Hold("idle"));
        }
        trace.busy_tick(500);
        assert_eq!(trace.decision(&pool()), memory(1280, &[1, 2, 67], Reason::CpuPressure));
        trace.quiet_ticks(15);
        assert_eq!(trace.request(&pool(), Target::MemoryMib(1125)), Decision::Hold("unsafe"));
        trace.tick(500);
        assert_eq!(trace.request(&pool(), Target::MemoryMib(1125)), memory(1125, &[2, 67], Reason::Operator));
    }
}

#[test]
fn descendant_high_and_tree_counter_regression_break_clean_and_busy_windows() {
    for (tree_high, hold) in [(11, "pressure"), (3, "idle")] {
        let mut trace = Replay::new(memory_loan(1280));
        trace.counts.tree_high = Some(10);
        trace.quiet_ticks(20);
        for _ in 0..3 {
            trace.busy_tick(500);
        }
        assert_eq!(trace.request(&pool(), Target::MemoryMib(1125)), memory(1125, &[2, 67], Reason::Operator));

        trace.counts.tree_high = Some(tree_high);
        trace.busy_tick(500);
        assert_eq!(trace.decision(&pool()), Decision::Hold(hold));
        assert_eq!(trace.request(&pool(), Target::MemoryMib(1125)), Decision::Hold("unsafe"));
        let cpu = if tree_high > 10 { Decision::Hold("pressure") } else { memory(1280, &[1, 2, 67], Reason::Operator) };
        assert_eq!(trace.request(&pool(), Target::Cpu(3)), cpu);
        for _ in 0..3 {
            trace.busy_tick(500);
            assert_eq!(trace.decision(&pool()), Decision::Hold("idle"));
        }
        trace.busy_tick(500);
        assert_eq!(trace.decision(&pool()), memory(1280, &[1, 2, 67], Reason::CpuPressure));
    }
}

#[test]
fn ram_return_requires_twenty_clean_intervals_and_the_measured_margin() {
    let mut trace = Replay::new(memory_loan(1280));
    trace.quiet_ticks(19);
    assert!(!trace.state.memory_ready());
    assert_eq!(trace.decision(&pool()), Decision::Hold("idle"));
    assert_eq!(trace.request(&pool(), Target::MemoryMib(1125)), Decision::Hold("unsafe"));
    trace.tick(500);
    assert!(trace.state.memory_ready());
    assert_eq!(trace.request(&pool(), Target::MemoryMib(1124)), Decision::Hold("unsafe"));
    assert_eq!(trace.request(&pool(), Target::MemoryMib(1125)), memory(1125, &[2, 67], Reason::Operator));
    assert_eq!(trace.decision(&pool()), memory(1125, &[2, 67], Reason::Idle));
}

#[test]
fn clean_samples_need_ten_seconds_and_break_on_a_gap_or_bad_clock() {
    let mut trace = Replay::new(memory_loan(1280));
    for _ in 0..24 {
        trace.tick(400);
    }
    assert!(!trace.state.memory_ready());
    trace.tick(400);
    assert!(trace.state.memory_ready());
    trace.tick(1001);
    assert!(!trace.state.memory_ready());
    trace.quiet_ticks(20);
    assert!(trace.state.memory_ready());
    trace.tick(0);
    assert!(!trace.state.memory_ready());
    trace.quiet_ticks(20);
    assert!(trace.state.memory_ready());
    trace.ms -= 250;
    trace.tick(0);
    assert_eq!(trace.decision(&pool()), Decision::Hold("idle"));
}

#[test]
fn high_oom_stall_missing_data_and_counter_resets_invalidate_clean_ram() {
    let clean = Replay::new(memory_loan(1280)).counts;
    for (before, after) in [
        (clean, Counters { high: Some(1), ..clean }),
        (clean, Counters { oom: Some(1), ..clean }),
        (clean, Counters { memory_some_us: Some(5_000), ..clean }),
        (clean, Counters { memory_some_us: None, ..clean }),
        (clean, Counters { current_bytes: None, ..clean }),
        (clean, Counters { interval_peak_bytes: None, ..clean }),
        (clean, Counters { oom: None, ..clean }),
        (clean, Counters { high: None, ..clean }),
        (clean, Counters { tree_high: None, ..clean }),
        (clean, Counters { tree_high: Some(1), ..clean }),
        (Counters { tree_high: Some(1), ..clean }, clean),
        (Counters { high: Some(9), ..clean }, clean),
        (clean, Counters { peak_bytes: Some(1000 * MIB), ..clean }),
        (Counters { memory_some_us: Some(5_000), ..clean }, clean),
    ] {
        let mut trace = Replay::new(memory_loan(1280));
        trace.counts = before;
        trace.quiet_ticks(21);
        assert!(trace.state.memory_ready());
        trace.counts = after;
        trace.tick(500);
        assert_eq!(trace.request(&pool(), Target::MemoryMib(1125)), Decision::Hold("unsafe"));
    }
}

#[test]
fn rolling_peak_remembers_a_new_between_sample_spike_until_it_ages_out() {
    let mut trace = Replay::new(memory_loan(1280));
    trace.counts.peak_bytes = Some(2600 * MIB);
    trace.tick(500);
    trace.quiet_ticks(19);
    assert!(trace.state.memory_ready());
    assert_eq!(trace.decision(&pool()), Decision::Hold("idle"));
    trace.tick(500);
    assert_eq!(trace.decision(&pool()), memory(1125, &[2, 67], Reason::Idle));
    // Wrap the bounded ring, then demonstrate that an older maximum cannot pin all future returns.
    trace.quiet_ticks(32);
    assert_eq!(trace.decision(&pool()), memory(1125, &[2, 67], Reason::Idle));
}

#[test]
fn recurring_bursts_below_an_older_record_are_in_the_return_floor() {
    let mut trace = Replay::new(memory_loan(256));
    trace.grant.base.memory_mib = 128;
    trace.counts.current_bytes = Some(80 * MIB);
    trace.counts.peak_bytes = Some(230 * MIB);
    trace.counts.interval_peak_bytes = Some(180 * MIB);
    trace.quiet_ticks(21);
    assert_eq!(trace.decision(&pool()), memory(225, &[2, 67], Reason::Idle));
    assert_eq!(trace.request(&pool(), Target::MemoryMib(224)), Decision::Hold("unsafe"));
    trace.counts.interval_peak_bytes = Some(80 * MIB);
    trace.quiet_ticks(19);
    assert_eq!(trace.decision(&pool()), memory(225, &[2, 67], Reason::Idle));
    trace.tick(500);
    assert_eq!(trace.decision(&pool()), memory(128, &[2, 67], Reason::Idle));
}

#[test]
fn waiting_and_operator_returns_can_save_less_than_ten_percent_but_keep_the_base() {
    let mut trace = Replay::new(memory_loan(1200));
    trace.quiet_ticks(20);
    assert_eq!(trace.decision(&pool()), Decision::Hold("idle"));
    assert_eq!(trace.request(&pool(), Target::MemoryMib(1125)), memory(1125, &[2, 67], Reason::Operator));
    assert_eq!(trace.decision(&Pool { waiting: true, ..pool() }), memory(1125, &[2, 67], Reason::Waiting));

    trace.counts.current_bytes = Some(100 * MIB);
    trace.quiet_ticks(21);
    assert_eq!(trace.decision(&pool()), memory(1024, &[2, 67], Reason::Idle));
    assert_eq!(trace.request(&pool(), Target::MemoryMib(1023)), Decision::Hold("unsafe"));
}

#[test]
fn ram_relief_preempts_but_does_not_reset_a_ready_cpu_return() {
    let mut grant = memory_loan(1280);
    grant.current.cpu = 3;
    grant.cpu_ids = ids(&[1, 2, 67]);
    let mut trace = Replay::new(grant);
    trace.quiet_ticks(9);
    trace.counts.high = Some(1);
    trace.tick(500);
    let relief = trace.decision(&pool());
    assert_eq!(relief, memory(1600, &[1, 2, 67], Reason::MemoryPressure));
    trace.applied(relief);
    assert_eq!(trace.decision(&pool()), memory(1600, &[2, 67], Reason::Idle));
    assert_eq!(trace.request(&pool(), Target::MemoryMib(1280)), Decision::Hold("unsafe"));
}

#[test]
fn cpu_changes_preserve_ram_evidence_but_a_ram_change_resets_it() {
    let mut trace = Replay::new(memory_loan(1280));
    trace.quiet_ticks(19);
    trace.applied(trace.request(&pool(), Target::Cpu(3)));
    trace.tick(500);
    assert_eq!(trace.decision(&pool()), memory(1125, &[1, 2, 67], Reason::Idle));

    trace.applied(trace.request(&pool(), Target::MemoryMib(1536)));
    assert_eq!(trace.request(&pool(), Target::MemoryMib(1125)), Decision::Hold("unsafe"));
    trace.quiet_ticks(20);
    assert_eq!(trace.request(&pool(), Target::MemoryMib(1125)), memory(1125, &[1, 2, 67], Reason::Operator));
}

#[test]
fn preflight_refuses_before_mutation_and_no_ops_still_need_owner_readback() {
    let grant = grant();
    let check = |pool: Pool, target| preflight(&grant, &pool, target, false, false);
    assert_eq!(check(Pool { waiting: true, ..pool() }, Target::Cpu(3)), Err("busy"));
    assert_eq!(check(Pool { over_budget: true, ..pool() }, Target::Cpu(3)), Err("capacity"));
    assert_eq!(check(Pool { free_ids: ids(&[65]), ..pool() }, Target::Cpu(4)), Err("capacity"));
    assert_eq!(check(Pool { drift: true, ..pool() }, Target::Cpu(2)), Err("busy"));
    assert_eq!(check(pool(), Target::MemoryMib(1023)), Err("unsafe"));
    assert_eq!(check(pool(), Target::MemoryMib(10_000)), Err("capacity"));
    assert_eq!(preflight(&memory_loan(1280), &pool(), Target::MemoryMib(1125), false, false), Err("unsafe"));
    assert_eq!(preflight(&grant, &pool(), Target::Cpu(3), false, true), Err("pressure"));
    assert_eq!(preflight(&grant, &pool(), Target::MemoryMib(1125), false, true), Ok(()));
    assert_eq!(preflight(&grant, &Pool { waiting: true, ..pool() }, Target::Cpu(2), false, true), Ok(()));
    assert_eq!(preflight(&Grant { fixed_cpu: true, ..grant }, &pool(), Target::Cpu(2), false, false), Err("fixed"));
    assert_eq!(preflight(&Grant { backend: Backend::Affinity, ..grant }, &pool(), Target::Cpu(2), false, false), Err("unsupported"));
    assert_eq!(preflight(&Grant { backend: Backend::Cpuset, ..grant }, &pool(), Target::MemoryMib(1024), false, false), Err("unsupported"));
    let trace = Replay::new(grant);
    assert_eq!(trace.request(&pool(), Target::Cpu(2)), Decision::Hold("unchanged"));
    assert_eq!(trace.request(&pool(), Target::MemoryMib(1024)), Decision::Hold("unchanged"));
}
