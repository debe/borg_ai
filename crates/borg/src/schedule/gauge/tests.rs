use super::*;

const MS: fn(u64) -> Duration = Duration::from_millis;

fn exit(wall_ms: u64, cpu_ms: Option<u64>, peak_mib: Option<u64>) -> run::Exit {
    run::Exit { status: 0, launched: true, cancelled: false, wall_ms, last_live_ms: wall_ms, cpu_ms, peak_mib }
}

fn counters(used_ms: u64, waited_ms: u64) -> Counters {
    Counters { cpu_usage_us: Some(used_ms * 1000), cpu_some_us: Some(waited_ms * 1000), ..Counters::default() }
}

fn at(ms: u64) -> Span {
    Span { begun: MS(ms), done: MS(ms) }
}

/// Readings at `(ms, used ms)` of a job on `cpus`, whose processes never wait.
fn run_of(cpus: u32, points: &[(u64, u64)]) -> Usage {
    let mut gauge = Gauge::start(&counters(0, 0));
    for &(ms, used) in points {
        gauge.read(at(ms), cpus, &counters(used, 0));
    }
    gauge.finish(&exit(points.last().map_or(0, |&(ms, _)| ms), None, None), true)
}

fn busiest(points: &[(u64, u64)]) -> Option<(u32, CpuBy)> {
    run_of(16, points).busiest
}

#[test]
fn the_busiest_five_seconds_are_found_between_quiet_ones() {
    // Idle for 10 s, 3 CPUs for 6 s, idle again. One tick each half second.
    let used = |tick: u64| (tick * 500).clamp(10_000, 16_000).saturating_sub(10_000) * 3;
    let points: Vec<_> = (1..=60).map(|tick| (tick * 500, used(tick))).collect();
    assert_eq!(busiest(&points), Some((3000, CpuBy::Window)));
    // A burst shorter than the window counts with the quiet around it.
    let burst: Vec<_> = (1..=60_u64).map(|tick| (tick * 500, (tick * 500).clamp(10_000, 11_000).saturating_sub(10_000) * 5)).collect();
    assert_eq!(busiest(&burst), Some((1000, CpuBy::Window)));
}

#[test]
fn a_window_is_whole_at_five_seconds_and_a_shorter_job_counts_over_its_life() {
    assert_eq!(busiest(&[(4999, 4999)]), Some((1000, CpuBy::Life)));
    assert_eq!(busiest(&[(5000, 5000)]), Some((1000, CpuBy::Window)));
    assert_eq!(busiest(&[(200, 500)]), Some((2500, CpuBy::Life)));
    assert_eq!(busiest(&[(0, 5)]), None, "no time, no rate");
    // The last half second of a longer job is no window of its own, however busy.
    assert_eq!(busiest(&[(5000, 0), (5500, 2000)]), Some((363, CpuBy::Window)));
}

#[test]
fn a_late_or_slow_reading_never_shows_more_than_the_counters_prove() {
    // 2 CPUs all the time. The tick at 3 s came 40 s late.
    let steady: Vec<_> = [500, 1000, 2500, 43_000, 43_500, 44_000, 48_500].map(|ms| (ms, ms * 2)).to_vec();
    assert_eq!(busiest(&steady), Some((2000, CpuBy::Window)));
    // The counter was read at 6 s, and only then the owner lost its CPU for a second.
    let mut gauge = Gauge::start(&counters(0, 0));
    gauge.read(Span { begun: MS(1000), done: MS(2000) }, 4, &counters(1000, 0));
    gauge.read(Span { begun: MS(6000), done: MS(6000) }, 4, &counters(6000, 0));
    let used = gauge.finish(&exit(6000, None, None), true);
    assert_eq!(used.busiest, Some((1000, CpuBy::Window)), "from the start of the earlier reading to the end of the later one");
    let mut slow = Gauge::start(&counters(0, 0));
    slow.read(Span { begun: MS(5000), done: MS(6000) }, 4, &counters(5000, 0));
    assert_eq!(slow.finish(&exit(6000, None, None), true).busiest, Some((833, CpuBy::Window)));
}

#[test]
fn a_counter_that_goes_back_starts_afresh_and_says_that_some_is_missing() {
    let used = run_of(4, &[(500, 9_000), (1000, 100), (1500, 600)]);
    assert_eq!((used.busiest, used.measured), (None, Some(Extent::Partial)), "half a second after it is neither a window nor the whole run");
    let points: Vec<_> = [(500, 9_000)].into_iter().chain((2..=10).map(|tick| (tick * 500, tick * 500))).collect();
    assert_eq!(run_of(4, &points).busiest, None, "five seconds, but the first of them are on the old count");
    let points: Vec<_> = [(500, 9_000)].into_iter().chain((2..=14).map(|tick| (tick * 500, tick * 500))).collect();
    let used = run_of(4, &points);
    assert_eq!((used.busiest, used.measured), (Some((1000, CpuBy::Window)), Some(Extent::Partial)));
}

#[test]
fn a_missing_counter_is_unknown_and_never_idle() {
    let nothing = Counters::default();
    let mut gauge = Gauge::start(&nothing);
    gauge.read(at(6000), 2, &nothing);
    let used = gauge.finish(&exit(6000, Some(6000), None), true);
    assert_eq!(used, Usage { measured: Some(Extent::Partial), ..Usage::default() }, "no cgroup, and too long for its total to say how busy it was");

    // Read again later: the gap is covered by the counter itself.
    let mut gauge = Gauge::start(&counters(0, 0));
    gauge.read(at(3000), 2, &nothing);
    gauge.read(at(6000), 2, &counters(6000, 0));
    let used = gauge.finish(&exit(6000, None, None), true);
    assert_eq!((used.busiest, used.measured), (Some((1000, CpuBy::Window)), Some(Extent::Whole)));

    // Not known at the start, or not at the end: some of the run is missing.
    let mut late = Gauge::start(&nothing);
    late.read(at(500), 2, &counters(4000, 0));
    late.read(at(1000), 2, &counters(4500, 0));
    let used = late.finish(&exit(1000, None, None), true);
    assert_eq!((used.busiest, used.measured), (None, Some(Extent::Partial)));
    let mut lost = Gauge::start(&counters(0, 0));
    lost.read(at(5000), 2, &counters(5000, 0));
    lost.read(at(5500), 2, &nothing);
    assert_eq!(lost.finish(&exit(5500, None, None), true).measured, Some(Extent::Partial));
}

#[test]
fn work_outside_the_cgroup_leaves_a_measurement_partial() {
    for (inside, extent) in [(true, Extent::Whole), (false, Extent::Partial)] {
        let mut gauge = Gauge::start(&counters(0, 0));
        gauge.read(at(1000), 2, &counters(10, 0));
        assert_eq!(gauge.finish(&exit(1000, None, None), inside).measured, Some(extent));
    }
}

#[test]
fn without_a_cgroup_only_a_short_run_says_how_busy_it_was() {
    let of = |wall, cpu| Gauge::start(&Counters::default()).finish(&exit(wall, cpu, Some(70)), true);
    let short = of(2000, Some(5000));
    assert_eq!((short.busiest, short.peak_mib, short.measured), (Some((2500, CpuBy::Reaped)), Some((70, PeakBy::Largest)), Some(Extent::Partial)));
    assert_eq!([of(5000, Some(5000)).busiest, of(0, Some(5)).busiest, of(100, None).busiest], [None; 3]);
}

#[test]
fn a_job_is_held_back_by_the_share_it_had_at_that_time_or_by_waiting() {
    let held = |cpus: [u32; 2], used: u64, waited: Option<u64>| {
        let mut gauge = Gauge::start(&counters(0, 0));
        for (i, cpus) in cpus.into_iter().enumerate() {
            let n = i as u64 + 1;
            let counters = Counters { cpu_some_us: waited.map(|ms| ms * n * 500), ..counters(used * n / 2, 0) };
            gauge.read(at(2500 * n), cpus, &counters);
        }
        gauge.finish(&exit(5000, None, None), true).held
    };
    assert_eq!([held([1, 1], 4250, Some(0)), held([1, 1], 4249, Some(0))], [Some(Held::Share), Some(Held::No)]);
    assert_eq!(held([1, 3], 8499, Some(0)), Some(Held::No), "2 CPUs on average, not the 1 it began with");
    assert_eq!([held([4, 4], 100, Some(500)), held([4, 4], 100, Some(499))], [Some(Held::Pressure), Some(Held::No)]);
    assert_eq!(held([4, 4], 100, None), None, "no pressure file: nobody knows");
    assert_eq!(held([1, 1], 5000, None), Some(Held::Share));
}

#[test]
fn a_job_once_held_back_stays_so() {
    let mut gauge = Gauge::start(&counters(0, 0));
    for (ms, used) in [(5000, 5000), (10_000, 5000), (15_000, 5000)] {
        gauge.read(at(ms), 1, &counters(used, 0));
    }
    let used = gauge.finish(&exit(15_000, None, None), true);
    assert_eq!((used.busiest, used.held), (Some((1000, CpuBy::Window)), Some(Held::Share)));
}

#[test]
fn the_peak_is_of_the_whole_job_and_never_below_its_largest_process() {
    let peak = |cgroup: Option<u64>, sums: &[Option<u64>], largest: Option<u64>| {
        let bytes = |mib: Option<u64>| mib.map(|mib| mib * platform::MIB - 1);
        let mut gauge = Gauge::start(&Counters::default());
        gauge.read(at(100), 1, &Counters { peak_bytes: bytes(cgroup), ..Counters::default() });
        gauge.read(at(200), 1, &Counters::default());
        for (i, &sum) in sums.iter().enumerate() {
            gauge.memory(MS(i as u64 * 1000), bytes(sum));
        }
        gauge.finish(&exit(100, None, largest), true).peak_mib
    };
    assert_eq!(peak(Some(900), &[], Some(300)), Some((900, PeakBy::Cgroup)));
    assert_eq!(peak(None, &[Some(200), Some(700), Some(100), None], Some(300)), Some((700, PeakBy::Processes)));
    assert_eq!(peak(None, &[Some(200)], Some(300)), Some((300, PeakBy::Processes)));
    assert_eq!(peak(None, &[None], Some(300)), Some((300, PeakBy::Largest)));
    assert_eq!(peak(None, &[], None), None);
    let mut empty = Gauge::start(&Counters { peak_bytes: Some(0), ..Counters::default() });
    empty.memory(MS(0), Some(platform::MIB));
    assert_eq!(empty.finish(&exit(100, None, None), true).peak_mib, Some((1, PeakBy::Processes)), "a peak of nothing is none");
}

#[test]
fn processes_are_looked_at_once_a_second_and_not_beside_the_cgroups_own_peak() {
    let mut gauge = Gauge::start(&counters(0, 0));
    let looks = (1..=10).filter(|tick| {
        let now = MS(tick * 500);
        let wants = gauge.wants_memory(now);
        if wants {
            gauge.memory(now, Some(1));
        }
        wants
    });
    assert_eq!(looks.count(), 5);
    gauge.read(at(9000), 1, &Counters { peak_bytes: Some(1), ..counters(0, 0) });
    assert!(!gauge.wants_memory(MS(9000)));
}

/// Two CPUs for 1.5 s, then `left` CPUs by what the command left behind until Borg ended it.
fn left_behind(left: u64, until: u64) -> Usage {
    let mut gauge = Gauge::start(&counters(0, 0));
    let used = |ms: u64| ms.min(1500) * 2 + ms.saturating_sub(1500) * left;
    gauge.read(at(500), 2, &counters(used(500), 0));
    gauge.read(at(1000), 2, &counters(used(1000), 0));
    gauge.command_ended(at(1500), 2, &counters(used(1500), 0));
    (4..=until / 500).for_each(|tick| gauge.read(at(tick * 500), 2, &counters(used(tick * 500), 0)));
    gauge.finish(&exit(until, None, None), true)
}

#[test]
fn the_wait_for_what_a_short_command_left_behind_is_no_part_of_its_need() {
    let need = (Some((2000, CpuBy::Life)), Some(Held::Share), Some(Extent::Whole));
    for until in [1500, 3500, 5500, 9000] {
        let used = left_behind(0, until);
        assert_eq!((used.busiest, used.held, used.measured), need, "{until} ms");
    }
    // What it left behind may be all of its work.
    assert_eq!(left_behind(4, 3500).busiest, Some(((1500 * 2 + 2000 * 4) * 1000 / 3500, CpuBy::Life)));
    assert_eq!(left_behind(4, 7500).busiest, Some((4000, CpuBy::Window)));
}

#[test]
fn without_a_cgroup_the_wait_for_leftovers_is_not_counted_either() {
    let mut gauge = Gauge::start(&Counters::default());
    gauge.command_ended(at(4000), 2, &Counters::default());
    assert_eq!(gauge.finish(&exit(8000, Some(8000), None), true).busiest, Some((2000, CpuBy::Reaped)));
}

#[test]
fn the_end_of_a_command_judges_no_run_with_a_missing_part() {
    let mut gauge = Gauge::start(&counters(0, 0));
    gauge.read(at(500), 2, &counters(9000, 0));
    gauge.read(at(1000), 2, &counters(10, 0));
    gauge.command_ended(at(1500), 2, &counters(1000, 0));
    let used = gauge.finish(&exit(1500, None, None), true);
    assert_eq!((used.busiest, used.measured), (None, Some(Extent::Partial)));
}

#[test]
fn a_client_seen_once_makes_the_run_partly_measured_and_ends_the_looking() {
    let mut gauge = Gauge::start(&counters(0, 0));
    assert!(gauge.wants_names(MS(500)));
    gauge.names(MS(500), false);
    assert!(!gauge.wants_names(MS(1000)) && gauge.wants_names(MS(1500)));
    gauge.names(MS(1500), true);
    assert!(!gauge.wants_names(MS(9000)));
    gauge.read(at(9000), 1, &counters(10, 0));
    let used = gauge.finish(&exit(9000, None, None), true);
    assert_eq!((used.measured, used.client), (Some(Extent::Partial), true), "the next runs have to know why");
}
