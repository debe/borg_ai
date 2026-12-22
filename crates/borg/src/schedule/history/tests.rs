//! The persisted limit is by last update, not sorted digest order or last access.

use super::*;
use crate::schedule::{Capacity, Demand, Hints, Quality, Stability, model};

fn sample(peak_mib: u64) -> Observation {
    let initial = Demand { cpu: 2, memory_mib: 1024 };
    Observation {
        initial,
        maximum: initial,
        capacity: Capacity { cpu: 4, memory_mib: 8192, available_mib: None },
        quality: Quality::Cgroup,
        peak_mib: Some(peak_mib),
        ..Observation::default()
    }
}

#[test]
fn merge_evicts_only_least_recently_updated_profile() {
    let mut h = History { version: VERSION, sequence: 0, profiles: BTreeMap::new() };
    for id in 0..PROFILES {
        h.merge(&format!("{id:064x}"), None, sample(32)).unwrap();
    }
    h.merge(&"0".repeat(64), None, sample(3072)).unwrap();
    h.merge(&"f".repeat(64), None, sample(128)).unwrap();
    assert!(!h.profiles.contains_key(&format!("{:064x}", 1)));
    assert_eq!(h.profiles.len(), PROFILES);
    let observed = &h.profiles[&"0".repeat(64)].profile;
    assert_eq!(model::estimate(observed, sample(0).capacity, Hints::default()).demand.memory_mib, 3840);
    assert_eq!(model::estimate(&h.profiles[&"f".repeat(64)].profile, sample(0).capacity, Hints::default()).demand.memory_mib, 1024);
}

#[test]
fn after_history_eviction_a_late_reset_cannot_outrank_its_reservation_successor() {
    let mut h = History { version: VERSION, sequence: 0, profiles: BTreeMap::new() };
    let key = "b".repeat(64);
    let old = NonZeroU64::new(7);
    let current = NonZeroU64::new(9);
    let baseline = Observation { placed: true, cpu_ms: Some(1500), wall_ms: 1100, ..sample(640) };
    h.merge(&key, old, baseline).unwrap();
    for id in 0..PROFILES {
        h.merge(&format!("{id:064x}"), None, sample(32)).unwrap();
    }
    let late = Observation { stability: Stability::CapacityChanged, peak_mib: Some(1536), ..baseline };
    h.merge(&key, old, late).unwrap();
    h.merge(&key, current, baseline).unwrap();
    let hints = Hints { placement: true, ..Hints::default() };
    let forecast = model::estimate(&h.profiles[&key].profile, baseline.capacity, hints);
    assert_eq!(forecast.expected_ms, Some(baseline.wall_ms));
    assert_eq!(forecast.demand.memory_mib, 1920);
}

#[test]
fn simultaneous_completions_merge_once_per_writer_and_keep_both_peaks() {
    let root = std::env::temp_dir().join(format!("borg-history-{}", std::process::id()));
    let state = Store::under(&root, store::TEST_BOOT.into());
    let key = "e".repeat(64);
    let barrier = std::sync::Barrier::new(4);
    std::thread::scope(|scope| {
        let (state, key, barrier) = (&state, &key, &barrier);
        for peak in [32, 3072, 1024, 512] {
            scope.spawn(move || {
                barrier.wait();
                record(state, key, sample(peak)).unwrap();
            });
        }
    });
    let h = History::load(&state).unwrap();
    assert_eq!(h.sequence, 4);
    let forecast = model::estimate(&h.profiles[&key].profile, sample(0).capacity, Hints::default());
    assert_eq!(forecast.samples, 4);
    assert_eq!(forecast.demand.memory_mib, 3840);
    std::fs::remove_dir_all(root).unwrap();
}
