use std::ffi::OsStr;
use std::fs;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use super::*;
use crate::schedule::types::Caveats;

const CAPACITY: Capacity = Capacity { cpu: 3, memory_mib: 8192, available_mib: Some(7000) };
const AUTO: Hints = Hints { cpu: None, memory_mib: None, shared_daemon: false, placement: true, explore: true, phase: None };

fn sample(cpu: u32, wall_ms: u64) -> Observation {
    let grant = Demand { cpu, memory_mib: 1024 };
    Observation {
        initial: grant,
        maximum: grant,
        lane_ms: wall_ms * u64::from(cpu),
        wall_ms,
        cpu_ms: Some(wall_ms),
        peak_mib: Some(640),
        capacity: CAPACITY,
        quality: Quality::Cgroup,
        placed: true,
        policy: Strategy::Baseline,
        ..Observation::default()
    }
}

fn record_n(profile: &mut Profile, sample: Observation, count: usize) {
    for _ in 0..count {
        observe(profile, sample);
    }
}

fn forecast(profile: &Profile) -> Forecast {
    estimate(profile, CAPACITY, AUTO)
}

#[test]
fn cold_prior_and_explicit_hints_do_not_spend_transient_headroom() {
    let profile = Profile::default();
    let tight = Capacity { cpu: 1, memory_mib: 512, available_mib: Some(0) };
    let cold = estimate(&profile, tight, AUTO);
    assert_eq!(cold.demand, Demand { cpu: 1, memory_mib: 512 });
    assert!(cold.feasible);
    assert_eq!(cold.expected_ms, None);

    let memory = estimate(&profile, tight, Hints { memory_mib: Some(64), ..AUTO });
    assert_eq!(memory.demand.memory_mib, 64);
    let cpu = estimate(&profile, tight, Hints { cpu: Some(2), memory_mib: Some(513), ..AUTO });
    assert_eq!(cpu.demand, Demand { cpu: 2, memory_mib: 513 });
    assert_eq!(cpu.policy, Strategy::Explicit);
    assert!(!cpu.feasible);
}

#[test]
fn last_peak_and_nearest_rank_p95_determine_the_learned_floor() {
    let mut profile = Profile::default();
    let normal = Observation { peak_mib: Some(513), ..sample(2, 1000) };
    record_n(&mut profile, normal, 4);
    assert_eq!(forecast(&profile).demand.memory_mib, 1024, "the prior needs five full-tree peaks before it can fall");
    observe(&mut profile, normal);
    assert_eq!(forecast(&profile).demand.memory_mib, 642, "headroom rounds up");

    let high = Observation { peak_mib: Some(3072), ..normal };
    record_n(&mut profile, normal, 14);
    observe(&mut profile, high);
    assert_eq!(forecast(&profile).demand.memory_mib, 3840, "last clean peak protects the very newest evidence even below the p95 rank");
    observe(&mut profile, normal);
    assert_eq!(forecast(&profile).demand.memory_mib, 642, "a single old outlier is past rank ceil(21 × .95) = 20");
    observe(&mut profile, high);
    observe(&mut profile, normal);
    assert_eq!(forecast(&profile).demand.memory_mib, 3840, "two of 23 peaks put the tail in the nearest rank");
}

#[test]
fn low_partial_or_failed_peaks_cannot_erase_a_measured_floor() {
    let mut profile = Profile::default();
    let observed = Observation { peak_mib: Some(3072), ..sample(2, 1000) };
    observe(&mut profile, observed);
    record_n(&mut profile, Observation { peak_mib: Some(4), quality: Quality::Rusage, ..observed }, 36);
    record_n(&mut profile, Observation { peak_mib: Some(8), exit: 1, ..observed }, 36);
    let tight = Capacity { memory_mib: 2560, ..CAPACITY };
    let forecast = estimate(&profile, tight, Hints { memory_mib: Some(16), ..AUTO });
    assert_eq!(forecast.demand.memory_mib, 3840);
    assert!(!forecast.feasible, "a hint or reduced capacity must not silently erase the learned floor");

    let partial = Observation { peak_mib: Some(4096), quality: Quality::Rusage, ..observed };
    observe(&mut profile, partial);
    assert_eq!(estimate(&profile, CAPACITY, AUTO).demand.memory_mib, 5120, "partial evidence may raise the floor");
    record_n(&mut profile, sample(2, 1000), 32);
    assert_eq!(estimate(&profile, CAPACITY, AUTO).demand.memory_mib, 800);
}

#[test]
fn confirmed_idle_memory_converges_without_treating_missing_measurements_as_zero() {
    let mut profile = Profile::default();
    let quiet = Observation { peak_mib: None, ..sample(2, 1000) };
    record_n(&mut profile, quiet, 12);
    assert_eq!(forecast(&profile).demand.memory_mib, 1024);
    record_n(&mut profile, Observation { peak_mib: Some(0), ..quiet }, 5);
    assert_eq!(forecast(&profile).demand.memory_mib, 1, "even a confirmed zero peak needs one reservable MiB");
    assert_eq!(estimate(&profile, CAPACITY, Hints { memory_mib: Some(16), ..AUTO }).demand.memory_mib, 16);
}

#[test]
fn pressure_uses_the_event_grant_and_expires_on_clean_measurements_only() {
    let mut profile = Profile::default();
    let clean = sample(2, 1000);
    let maximum = Demand { memory_mib: 8000, ..clean.maximum };
    observe(&mut profile, Observation { high_mib: Some(3072), maximum, ..clean });
    assert_eq!(forecast(&profile).demand.memory_mib, 3840, "use the threshold at pressure, not the largest loan");
    observe(&mut profile, Observation { exit: 137, ..clean });
    assert_eq!(forecast(&profile).demand.memory_mib, 3840, "SIGKILL without a kernel OOM event is not evidence of OOM");
    observe(&mut profile, Observation { oom_mib: Some(3840), exit: 137, maximum, ..clean });
    record_n(&mut profile, Observation { peak_mib: None, ..clean }, 40);
    assert_eq!(forecast(&profile).demand.memory_mib, 5760, "eviction of the OOM row cannot clear the floor");
    record_n(&mut profile, clean, 3);
    observe(&mut profile, Observation { high_mib: Some(1200), ..clean });
    observe(&mut profile, clean);
    assert_eq!(forecast(&profile).demand.memory_mib, 5760, "a newer smaller event does not overwrite the OOM floor");
    observe(&mut profile, clean);
    assert_eq!(forecast(&profile).demand.memory_mib, 1500);
    record_n(&mut profile, clean, 3);
    assert_eq!(forecast(&profile).demand.memory_mib, 800);
}

#[test]
fn pressure_without_an_attributable_threshold_is_not_a_clean_measurement() {
    let clean = sample(2, 1000);
    let psi = Caveats { memory_pressure: true, ..Caveats::default() };
    for pressured in [Observation { pressure_unknown: true, ..clean }, Observation { caveats: psi, ..clean }] {
        let mut profile = Profile::default();
        observe(&mut profile, pressured);
        assert_eq!(forecast(&profile).expected_ms, None);
        assert_eq!(forecast(&profile).demand.memory_mib, 1024, "pressure alone must not invent an event threshold");
        observe(&mut profile, Observation { oom_mib: Some(3840), ..clean });
        record_n(&mut profile, pressured, 8);
        record_n(&mut profile, clean, 4);
        assert_eq!(forecast(&profile).demand.memory_mib, 5760);
        observe(&mut profile, clean);
        assert_eq!(forecast(&profile).demand.memory_mib, 800);
    }
}

#[test]
fn io_forecast_only_uses_the_last_eight_measured_job_summaries() {
    let mut profile = Profile::default();
    let idle = sample(2, 1000);
    observe(&mut profile, Observation { io_stall_pct: Some(15.0), ..idle });
    assert_eq!(forecast(&profile).io, IoForecast { peak_device_tps: None, io_heavy: None });
    let stalled = Observation { peak_device_tps: Some(2000), io_stalled_once: Some(true), ..idle };
    observe(&mut profile, stalled);
    observe(&mut profile, Observation { peak_device_tps: Some(1000), ..stalled });
    record_n(&mut profile, idle, 10);
    assert_eq!(forecast(&profile).io, IoForecast { peak_device_tps: Some(2000), io_heavy: Some(true) });

    let fast = Observation { peak_device_tps: Some(7000), io_stalled_once: Some(false), ..idle };
    record_n(&mut profile, fast, 7);
    assert_eq!(forecast(&profile).io, IoForecast { peak_device_tps: Some(7000), io_heavy: Some(false) });
    record_n(&mut profile, Observation { peak_device_tps: Some(0), ..fast }, 8);
    assert_eq!(forecast(&profile).io.peak_device_tps, Some(0), "measured idle is not unknown");
}

#[test]
fn resizing_stalls_and_unreliable_or_noncomparable_placement_never_train_the_cpu_arm() {
    let fast = Observation { peak_mib: Some(3072), ..sample(3, 100) };
    let cases = [
        Observation { shared_daemon: true, ..fast },
        Observation { stability: Stability::Uncertain, ..fast },
        Observation { io_stalled_once: Some(true), ..fast },
        Observation { changes: 2, ..fast },
        Observation { maximum: Demand { memory_mib: 1280, ..fast.maximum }, ..fast },
        Observation { placed: false, ..fast },
        Observation { policy: Strategy::Explicit, ..fast },
        Observation { cpu_ms: None, ..fast },
        Observation { quality: Quality::Unknown, ..fast },
    ];
    for not_comparable in cases {
        let mut profile = Profile::default();
        record_n(&mut profile, sample(2, 1000), 8);
        record_n(&mut profile, not_comparable, 5);
        let learned = forecast(&profile);
        assert_eq!(learned.demand.cpu, 2, "excluded completion: {not_comparable:?}");
        assert_eq!(learned.expected_ms, Some(1000));
        assert_eq!(learned.demand.memory_mib, 3840, "measured full-tree memory still counts");
    }
}

#[test]
fn stable_rusage_cpu_placement_learns_but_shared_daemon_and_advisory_hints_fall_back() {
    let mut profile = Profile::default();
    let rusage = |cpu, wall_ms| Observation { quality: Quality::Rusage, ..sample(cpu, wall_ms) };
    record_n(&mut profile, rusage(2, 1000), 6);
    record_n(&mut profile, rusage(3, 600), 3);
    observe(&mut profile, rusage(2, 1000));
    let faster = forecast(&profile);
    assert_eq!(faster.demand, Demand { cpu: 3, memory_mib: 1536 });
    assert_eq!(faster.expected_ms, Some(600));
    assert_eq!(faster.policy, Strategy::Learned);
    for hints in [Hints { shared_daemon: true, ..AUTO }, Hints { placement: false, ..AUTO }] {
        let fallback = estimate(&profile, CAPACITY, hints);
        assert_eq!(fallback.demand.cpu, 2);
        assert_eq!(fallback.expected_ms, None);
    }
    let too_wide = estimate(&profile, CAPACITY, Hints { memory_mib: Some(6000), ..AUTO });
    assert_eq!(too_wide.demand, Demand { cpu: 2, memory_mib: 6000 });
    assert!(too_wide.feasible);
}

#[test]
fn exploitation_requires_three_results_and_five_percent_cost_gain_then_prefers_narrower_ties() {
    let mut profile = Profile::default();
    record_n(&mut profile, sample(2, 1000), 6);
    record_n(&mut profile, sample(3, 900), 3);
    observe(&mut profile, sample(2, 1000));
    assert_eq!(forecast(&profile).policy, Strategy::Baseline, "a 1% improvement in weighted cost is not enough");
    record_n(&mut profile, sample(1, 880), 2);
    assert_eq!(forecast(&profile).demand.cpu, 2, "two fast completions are not enough to exploit");
    observe(&mut profile, sample(1, 880));
    record_n(&mut profile, sample(3, 720), 4);
    let tie = forecast(&profile);
    assert_eq!(tie.policy, Strategy::Learned);
    assert_eq!(tie.demand.cpu, 1, "both medians cost 7920; ties choose the smaller width");
}

#[test]
fn refresh_beats_probe_and_a_second_exploration_falls_back_without_holding() {
    let mut profile = Profile::default();
    record_n(&mut profile, sample(2, 1000), 7);
    let probe = forecast(&profile);
    assert_eq!(probe.demand.cpu, 1, "equal evidence ties toward the narrower neighbor");
    assert_eq!(probe.policy, Strategy::Probe);
    assert!(probe.hold_cpu);
    let reserved = Hints { phase: Some(8), ..AUTO };
    let projected = estimate(&profile, CAPACITY, reserved);
    assert_eq!((projected.policy, projected.demand.cpu, projected.hold_cpu), (Strategy::Baseline, 2, false));
    let quiet = Hints { explore: false, ..AUTO };
    let fallback = estimate(&profile, CAPACITY, quiet);
    assert_eq!(fallback.demand.cpu, 2);
    assert!(!fallback.hold_cpu);

    record_n(&mut profile, sample(2, 1000), 7);
    record_n(&mut profile, sample(3, 600), 5);
    let refresh = forecast(&profile);
    assert_eq!(refresh.policy, Strategy::Baseline);
    assert_eq!(refresh.demand.cpu, 2, "the twentieth decision refreshes despite also being a probe slot");
    assert!(refresh.hold_cpu);
    assert!(!estimate(&profile, CAPACITY, quiet).hold_cpu);
    observe(&mut profile, sample(2, 1000));
    assert_eq!(estimate(&profile, CAPACITY, quiet).policy, Strategy::Learned, "disabling exploration is not refusal to use established evidence");
}

#[test]
fn an_excluded_probe_spends_its_slot_without_reward_or_cooldown() {
    let base = sample(2, 1000);
    let probe = Observation { policy: Strategy::Probe, ..sample(1, 4000) };
    for lost in [
        Observation { io_stalled_once: Some(true), ..probe },
        Observation { changes: 1, ..probe },
        Observation { stability: Stability::Uncertain, ..probe },
        Observation { placed: false, ..probe },
        Observation { cpu_ms: None, ..probe },
    ] {
        let mut profile = Profile::default();
        record_n(&mut profile, base, 7);
        assert_eq!(forecast(&profile).policy, Strategy::Probe);
        observe(&mut profile, lost);
        for _ in 0..3 {
            assert_eq!(forecast(&profile).demand.cpu, 2, "immediate repeat after {lost:?}");
            observe(&mut profile, base);
        }
        let next = forecast(&profile);
        assert_eq!((next.policy, next.demand.cpu, next.expected_ms), (Strategy::Probe, 1, None));
    }
}

#[test]
fn bad_neighbor_retires_until_eight_eligible_completions_then_only_reenters_as_probe() {
    let baseline = sample(2, 1000);
    let wide = sample(3, 600);
    let short = Caveats { timing_imprecise: true, ..Caveats::default() };
    let bad = [
        Observation { wall_ms: 2001, ..wide },
        Observation { exit: 1, ..wide },
        Observation { high_mib: Some(1024), ..wide },
        Observation { exit: 1, wall_ms: 50, caveats: short, ..wide },
        Observation { caveats: Caveats { memory_pressure: true, ..short }, ..wide },
    ];
    for adverse in bad {
        let mut profile = Profile::default();
        record_n(&mut profile, baseline, 5);
        record_n(&mut profile, sample(1, 1800), 6);
        record_n(&mut profile, wide, 3);
        observe(&mut profile, adverse);
        assert_eq!(forecast(&profile).demand.cpu, 1, "the wide arm cannot probe immediately after {adverse:?}");
        record_n(&mut profile, Observation { shared_daemon: true, ..baseline }, 8);
        assert_eq!(forecast(&profile).demand.cpu, 1, "unrelated completions cannot age a ban");
        record_n(&mut profile, baseline, 4);
        assert_eq!(forecast(&profile).demand.cpu, 2, "refreshed baseline takes precedence on decision 20");
        record_n(&mut profile, baseline, 3);
        assert_eq!(forecast(&profile).demand.cpu, 2, "a barred arm must not exploit its stale good median");
        let probe_slot = Hints { phase: Some(PROBE_EVERY - 1), ..AUTO };
        observe(&mut profile, Observation { exit: 1, wall_ms: 50, caveats: short, ..baseline });
        assert_eq!(estimate(&profile, CAPACITY, probe_slot).demand.cpu, 1, "an imprecise outcome doesn't advance the cooldown clock");
        observe(&mut profile, baseline);
        let ready = estimate(&profile, CAPACITY, probe_slot);
        assert_eq!(ready.demand.cpu, 3, "reprobe after eight comparable completions");
        assert_eq!(ready.policy, Strategy::Probe);
    }
}

#[test]
fn capacity_includes_totals_but_not_free_memory_and_a_transition_resets_cpu_history() {
    let mut profile = Profile::default();
    record_n(&mut profile, sample(2, 1000), 6);
    record_n(&mut profile, sample(3, 600), 3);
    observe(&mut profile, sample(2, 1000));
    let low_free = Capacity { available_mib: Some(1), ..CAPACITY };
    assert_eq!(profile.phase(low_free), 10);
    assert_eq!(estimate(&profile, low_free, AUTO).policy, Strategy::Learned);

    let changed = Capacity { memory_mib: 6144, ..CAPACITY };
    assert_eq!(profile.phase(changed), 0);
    let cold = estimate(&profile, changed, AUTO);
    assert_eq!(cold.policy, Strategy::Cold);
    assert_eq!(cold.expected_ms, None);
    observe(&mut profile, Observation { capacity: changed, ..sample(2, 1100) });
    let restored = forecast(&profile);
    assert_eq!(restored.policy, Strategy::Cold, "never resume pre-transition comparisons just because the old limits returned");
    assert_eq!(restored.expected_ms, None);
    assert_eq!(restored.demand.memory_mib, 800, "memory evidence survives a CPU context reset");
}

#[test]
fn only_the_latest_32_observations_can_supply_cpu_comparisons() {
    let mut profile = Profile::default();
    record_n(&mut profile, sample(2, 1000), 6);
    record_n(&mut profile, sample(3, 600), 3);
    observe(&mut profile, sample(2, 1000));
    assert_eq!(forecast(&profile).expected_ms, Some(600));
    record_n(&mut profile, sample(2, 1700), 32);
    assert_eq!(profile.len(), 32);
    let hints = Hints { cpu: Some(3), ..AUTO };
    assert_eq!(estimate(&profile, CAPACITY, hints).expected_ms, None);
    assert_eq!(forecast(&profile).expected_ms, Some(1700));

    let mut legacy = serde_json::to_value(&profile).unwrap();
    for sample in legacy["recent"].as_array_mut().unwrap() {
        sample.as_object_mut().unwrap().remove("caveats");
    }
    let mut restored: Profile = serde_json::from_value(legacy).unwrap();
    assert!(restored.valid());
    assert_eq!(forecast(&restored), forecast(&profile));
    restored.recent.push_back(sample(2, 1000));
    assert!(!restored.valid(), "history cannot load an unbounded ring");
    restored.recent.pop_front();
    restored.recent.back_mut().unwrap().io_stall_pct = Some(101.0);
    assert!(!restored.valid(), "history cannot load impossible pressure telemetry");
}

#[derive(Debug, Default)]
struct Replay {
    cost: u64,
    always_two: u64,
    oracle: u64,
    probes: usize,
    late_widths: [usize; 3],
    learned: [usize; 3],
}

fn replay(profile: &mut Profile, times: [u64; 3], phase: &str) -> Replay {
    let costs = [times[0] * 9, times[1] * 10, times[2] * 11];
    let mut result = Replay::default();
    for step in 0..96 {
        let decision = forecast(profile);
        let width = decision.demand.cpu;
        let index = usize::try_from(width - 1).unwrap();
        result.cost += costs[index];
        result.always_two += costs[1];
        result.oracle += costs.into_iter().min().unwrap();
        result.probes += usize::from(decision.policy == Strategy::Probe);
        result.learned[index] += usize::from(decision.policy == Strategy::Learned);
        if step >= 64 {
            result.late_widths[index] += 1;
        }
        observe(profile, Observation { initial: decision.demand, maximum: decision.demand, policy: decision.policy, ..sample(width, times[index]) });
    }
    println!("{phase}: {result:?}; regret={} vs always-2 regret={}", result.cost - result.oracle, result.always_two - result.oracle);
    result
}

#[test]
fn bandit_adapts_to_reversal_but_does_not_exploit_neighbors_without_a_gain() {
    let mut profile = Profile::default();
    let scalable = replay(&mut profile, [1800, 1000, 600], "scalable / 96 decisions");
    assert!(scalable.late_widths[2] > 16 && scalable.learned[2] > 16, "wider should become the normal choice");
    assert!(scalable.cost < scalable.always_two);
    let reversed = replay(&mut profile, [800, 1000, 3000], "reversed / 96 decisions");
    assert!(reversed.late_widths[0] > 16 && reversed.learned[0] > 16, "narrower should become the normal choice");
    assert!(reversed.late_widths[2] <= 4, "the newly uncompetitive wide arm is only an occasional probe");
    assert!(scalable.cost + reversed.cost < scalable.always_two + reversed.always_two);

    let flat = replay(&mut Profile::default(), [1200, 1000, 1000], "no benefit / 96 decisions");
    assert!(flat.probes > 0);
    assert_eq!(flat.learned, [0; 3]);
    assert!(flat.cost > flat.always_two && flat.cost * 100 <= flat.always_two * 105);
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("borg-schedule-{name}-{}-{now}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        Self(dir.canonicalize().unwrap())
    }

    fn git(&self, dir: &Path, args: &[&OsStr]) {
        let output = Command::new("git")
            .current_dir(dir)
            .env("HOME", &self.0)
            .env("XDG_CONFIG_HOME", &self.0)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_COMMON_DIR")
            .env_remove("GIT_INDEX_FILE")
            .env_remove("GIT_CONFIG_COUNT")
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn linked_worktrees_share_only_the_same_relative_location_and_exact_argv() {
    let tmp = Scratch::new("git-id");
    // Linux filesystems can preserve a raw path in Git's gitdir pointer. macOS filesystems can
    // reject such names, but still pass native non-UTF-8 argv in the same fixture.
    let source = if cfg!(target_os = "linux") { OsString::from_vec(b"source-\xff".to_vec()) } else { OsString::from("source") };
    let primary = tmp.0.join(source);
    let linked = tmp.0.join("linked");
    let independent = tmp.0.join("clone");
    fs::create_dir(&primary).unwrap();
    let git = |args: &[&str]| tmp.git(&primary, &args.iter().map(OsStr::new).collect::<Vec<_>>());
    git(&["init", "-q", "--template=", "-b", "main"]);
    git(&["-c", "user.name=Schedule Test", "-c", "user.email=scheduler@example.invalid", "commit", "-q", "--allow-empty", "-m", "seed"]);
    tmp.git(&primary, &[OsStr::new("worktree"), OsStr::new("add"), OsStr::new("--detach"), linked.as_os_str()]);
    tmp.git(&tmp.0, &[OsStr::new("clone"), OsStr::new("--no-hardlinks"), primary.as_os_str(), independent.as_os_str()]);
    for cwd in [&primary, &linked, &independent] {
        fs::create_dir(cwd.join("nested")).unwrap();
    }
    let args = [OsString::from("/usr/bin/true"), OsString::from_vec(vec![0xff, b'x'])];
    let key = profile_key(&primary.join("nested"), &args);
    assert_eq!(key.len(), 64);
    assert_eq!(key, profile_key(&linked.join("nested"), &args));
    assert_ne!(key, profile_key(&independent.join("nested"), &args));
    assert_ne!(key, profile_key(&linked, &args));
    let different = [args[0].clone(), OsString::from_vec(vec![0xfe, b'x'])];
    assert_ne!(key, profile_key(&linked.join("nested"), &different), "lossy argv would alias these commands");

    let alias = tmp.0.join("alias");
    symlink(linked.join("nested"), &alias).unwrap();
    assert_eq!(key, profile_key(&alias.canonicalize().unwrap(), &args));
}

#[test]
fn physical_identity_fallback_and_length_framing_prevent_aliases() {
    let tmp = Scratch::new("physical-id");
    let cwd = tmp.0.join("working");
    let other = tmp.0.join("other");
    fs::create_dir(&cwd).unwrap();
    fs::create_dir(&other).unwrap();
    let args = ["prog", "ab", "c"].map(OsString::from);
    let key = profile_key(&cwd, &args);
    assert_ne!(key, profile_key(&other, &args));
    assert_ne!(key, profile_key(&cwd, &["prog", "a", "bc"].map(OsString::from)));
    assert_ne!(key, profile_key(&cwd, &["prog", "ab", "c", ""].map(OsString::from)));
    assert_ne!(key, profile_key(&cwd, &["different", "ab", "c"].map(OsString::from)));
    fs::write(cwd.join(".git"), "not a Git pointer").unwrap();
    assert_eq!(key, profile_key(&cwd, &args));
    fs::write(cwd.join(".git"), "gitdir: ../other\n").unwrap();
    assert_eq!(key, profile_key(&cwd, &args), "a canonical pointer target without objects is not a Git identity");
    fs::write(cwd.join(".git"), "gitdir: ../gone\n").unwrap();
    assert_eq!(key, profile_key(&cwd, &args));
    fs::write(cwd.join(".git"), "gitdir: ../other\n").unwrap();
    fs::write(other.join("commondir"), "../gone\n").unwrap();
    assert_eq!(key, profile_key(&cwd, &args));
    fs::remove_file(cwd.join(".git")).unwrap();
    fs::create_dir_all(tmp.0.join(".git/objects")).unwrap();
    symlink("missing", cwd.join(".git")).unwrap();
    assert_eq!(key, profile_key(&cwd, &args), "a broken inner marker must not select the outer repository");
}
