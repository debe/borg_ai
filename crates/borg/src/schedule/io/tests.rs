use std::fs;
use std::path::{Path, PathBuf};

use super::counters::Generation;
use super::*;

const HALF: Duration = Duration::from_millis(500);

fn catalog() -> Catalog {
    let mut catalog = Catalog {
        devices: vec![Device { number: Number(259, 0), name: "nvme0n1".into(), generation: Some(Generation { node: (7, 41), sequence: Some(19) }) }],
        available: true,
        ..Catalog::default()
    };
    catalog.reindex();
    catalog
}

fn sample(catalog: &Catalog, at: Instant, input: Option<&str>, total: Option<u64>, host: bool) -> Sample {
    let mut cells = vec![Cell::Absent; catalog.devices.len()];
    if let Some(text) = input {
        if host {
            diskstats(text, catalog, &mut cells);
        } else {
            iostat(text, catalog, &mut cells);
        }
    }
    Sample { cells, at: input.map(|_| at), psi: total.map(|total| TimedPsi { at, total }) }
}

fn pair<'a>(catalog: &'a Catalog, before: &'a Sample, after: &'a Sample) -> Pair<'a> {
    Pair { samples: (before, after), catalogs: (catalog, catalog), fresh: false }
}

fn whole_disk(root: &Path, name: &str, dev: &str, rotational: bool, attached: bool) {
    let path = root.join(name);
    fs::create_dir_all(path.join("queue")).unwrap();
    if attached {
        fs::create_dir(path.join("device")).unwrap();
    }
    fs::write(path.join("dev"), format!("{dev}\n")).unwrap();
    fs::write(path.join("queue/rotational"), if rotational { "1\n" } else { "0\n" }).unwrap();
}

struct DiskFixture(PathBuf);

impl DiskFixture {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("borg-schedule-disks-{}-{name}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let fixture = Self(dir);
        let root = fixture.root();
        whole_disk(&root, "nvme0n1", "259:0", false, true);
        whole_disk(&root, "nvme1n1", "259:2", false, true);
        fixture
    }

    fn root(&self) -> PathBuf {
        self.0.join("block")
    }

    fn replace_first_without_diskseq(&self) {
        let root = self.root();
        // Keep the old directory alive so even filesystems that recycle inodes must differ.
        fs::rename(root.join("nvme0n1"), self.0.join("old")).unwrap();
        whole_disk(&root, "nvme0n1", "259:0", false, true);
    }
}

impl Drop for DiskFixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn host_counts_only_completed_transfers_of_each_nonrotational_whole_disk() {
    let tmp = std::env::temp_dir().join(format!("borg-schedule-disks-{}", std::process::id()));
    fs::create_dir(&tmp).unwrap();
    let root = tmp.as_path();
    whole_disk(root, "nvme0n1", "259:0", false, true);
    whole_disk(root, "nvme1n1", "259:2", false, true);
    whole_disk(root, "nvme0n1/nvme0n1p1", "259:1", false, false);
    whole_disk(root, "dm-0", "253:0", false, false);
    whole_disk(root, "loop0", "7:0", false, false);
    whole_disk(root, "sda", "8:0", true, true);
    fs::write(root.join("nvme0n1/diskseq"), "19\n").unwrap();
    let mut catalog = Catalog::default();
    files::capture(&mut catalog, Some(root), &mut String::new(), |_, _| ());
    fs::remove_dir_all(root).unwrap();

    let now = Instant::now();
    let before = "259 0 nvme0n1 1000 17 30000 5 4000 12 99000 20 0 0 0 12 0 0 0 13 0\n259 2 nvme1n1 1 0 10 0 0 0 0 0";
    let after = "\
        259 2 nvme1n1 3 0 30 0 7 0 99 0\n\
        259 0 nvme0n1 1600 888 60000 11 4400 444 999999 25 0 1000 5000 99 0 0 0 893 0\n\
        259 1 nvme0n1p1 600 0 10 0 400 0 10 0\n\
        253 0 dm-0 600 0 10 0 400 0 10 0\n\
        7 0 loop0 600 0 10 0 400 0 10 0\n\
        8 0 sda 600 0 10 0 400 0 10 0";
    let before = sample(&catalog, now, Some(before), Some(10_000), true);
    let after = sample(&catalog, now + HALF, Some(after), Some(85_000), true);
    assert_eq!(
        pair(&catalog, &before, &after).project(true),
        json!({
            "devices": [
                {"device":"nvme0n1", "read_tps":1200, "write_tps":800, "tps":2000},
                {"device":"nvme1n1", "read_tps":4, "write_tps":14, "tps":18}
            ],
            "stall_pct": 15.0
        })
    );
}

#[test]
fn job_parses_reordered_cgroup_fields_without_attributing_unrelated_writes() {
    let catalog = catalog();
    let now = Instant::now();
    let before = sample(&catalog, now, Some("259:0 wios=11 wbytes=8 rios=50 rbytes=0"), Some(0), false);
    let later = "8:0 wios=4000 rios=6000\n259:1 wios=8000 rios=8000\n259:0 wbytes=9999 dios=6500 wios=11 dbytes=99 rios=70";
    let after = sample(&catalog, now + HALF, Some(later), Some(75_000), false);
    assert_eq!(
        pair(&catalog, &before, &after).project(false),
        json!({
            "devices": [{"device":"nvme0n1", "read_tps":40, "write_tps":0, "tps":40}],
            "stall_pct": 15.0
        })
    );
    let unrelated = sample(&catalog, now + HALF, Some("253:0 wios=1 rios=60000"), Some(75_000), false);
    assert!(pair(&catalog, &before, &unrelated).traffic(|_| ()).is_none());
}

#[test]
fn job_with_psi_but_no_io_interface_does_not_inherit_host_traffic() {
    let catalog = catalog();
    let now = Instant::now();
    let before = sample(&catalog, now, None, Some(0), false);
    let after = sample(&catalog, now + HALF, None, Some(75_000), false);
    let p = pair(&catalog, &before, &after);
    assert_eq!(p.project(false), json!({"devices": null, "stall_pct":15.0}));
    let mut evidence = Evidence::default();
    assert_eq!(evidence.update(&p, |_| ()), Some(false));
    assert_eq!(evidence.stalled_once, None);
    assert_eq!(evidence.peak_tps, None);

    let row = Row { ticket: 1, phase: Phase::Running, ..Row::default() };
    let rows = [row];
    let (_, jobs) = Scan::begin(&rows).finish(&rows);
    assert_eq!(jobs[&1], json!({"devices": null, "stall_pct": null}));
}

#[test]
fn invalid_and_duplicate_counters_do_not_make_idle_samples() {
    let catalog = catalog();
    let now = Instant::now();
    let before = sample(&catalog, now, Some("259:0 rios=10 wios=7"), Some(1000), false);
    for input in
        ["259:0 rios=11", "259:0 rios=11 wios=-3", "259:0 rios=10 wios=6", "259:0 rios=11 rios=12 wios=8", "259:0 rios=11 wios=8\n259:0 rios=11 wios=8"]
    {
        let after = sample(&catalog, now + HALF, Some(input), Some(999), false);
        assert_eq!(
            pair(&catalog, &before, &after).project(false),
            json!({
                "devices":[{"device":"nvme0n1","read_tps":null,"write_tps":null,"tps":null}], "stall_pct":null
            }),
            "{input}"
        );
    }
    for input in ["259 0 nvme0n1 1 0 0 0", "259 0 nvme0n1 gone 1 0 0 0", "259 0 other 1 2 3 4 5"] {
        let after = sample(&catalog, now + HALF, Some(input), None, true);
        assert_eq!(after.cells, [Cell::Invalid]);
    }
    for input in ["", "full avg10=15.00 total=75000", "some avg10=15.00", "some total=bad", "some total=5 total=7"] {
        assert_eq!(psi(input), None, "{input}");
    }
    assert_eq!(psi("full total=77\nsome avg60=4.34 total=0 avg10=9.00"), Some(0));
}

#[test]
fn hotplug_never_bridges_a_reused_device_number() {
    let catalog = catalog();
    let now = Instant::now();
    let before = sample(&catalog, now, Some("259:0 rios=1 wios=1"), Some(0), false);
    for (inode, sequence) in [(41, Some(20)), (42, Some(19)), (41, None)] {
        let mut after_catalog = Catalog {
            devices: vec![Device { number: Number(259, 0), name: "nvme0n1".into(), generation: Some(Generation { node: (7, inode), sequence }) }],
            available: true,
            ..Catalog::default()
        };
        after_catalog.reindex();
        let after = sample(&after_catalog, now + HALF, Some("259:0 rios=20 wios=40"), Some(75_000), false);
        let p = Pair { samples: (&before, &after), catalogs: (&catalog, &after_catalog), fresh: true };
        assert_eq!(p.project(false)["devices"][0]["tps"], Value::Null);
        assert!(p.traffic(|_| ()).is_none());
        assert_eq!(p.interval_pressure().unwrap().pct(), 15.0);
    }
}

#[test]
fn a_diskseq_change_during_capture_cannot_supply_a_rate_or_whole_run_count() {
    let disks = DiskFixture::new("capture-diskseq");
    let root = disks.root();
    let diskseq = root.join("nvme0n1/diskseq");
    fs::write(&diskseq, "19\n").unwrap();
    let now = Instant::now();
    let mut scratch = String::new();
    let mut initial = Snapshot::default();
    initial.capture(Some(&root), &mut scratch, |out, catalog, _| {
        *out = sample(catalog, now, Some("259:2 rios=1 wios=2"), Some(0), false);
    });
    let mut latest = Snapshot::default();
    latest.capture(Some(&root), &mut scratch, |out, catalog, _| {
        fs::write(&diskseq, "20\n").unwrap();
        *out = sample(catalog, now + HALF, Some("259:0 rios=80 wios=100\n259:2 rios=4 wios=3"), Some(75_000), false);
    });
    let whole = initial.pair(&latest, true);
    assert_eq!(
        whole.project(false),
        json!({
            "devices": [
                {"device":"nvme0n1", "read_tps":null, "write_tps":null, "tps":null},
                {"device":"nvme1n1", "read_tps":6, "write_tps":2, "tps":8},
            ],
            "stall_pct": 15.0,
        })
    );
    let mut evidence = Evidence::default();
    evidence.update(&whole, |_| ());
    assert_eq!(evidence.peak_tps, Some(8));
    let count = |number| whole.devices().find(|pair| pair.device.number == number).and_then(|pair| pair.delta());
    assert_eq!(count(Number(259, 0)), None);
    assert_eq!(count(Number(259, 2)), Some(Count { read: 3, write: 1 }));
}

#[test]
fn a_lost_generation_cannot_reconnect_whole_run_totals_when_identity_reappears() {
    let disks = DiskFixture::new("capture-identity-loss");
    let root = disks.root();
    let diskseq = root.join("nvme0n1/diskseq");
    fs::write(&diskseq, "19\n").unwrap();
    let now = Instant::now();
    let mut scratch = String::new();
    let mut initial = Snapshot::default();
    initial.capture(Some(&root), &mut scratch, |out, catalog, _| {
        *out = sample(catalog, now, Some(""), Some(0), false);
    });
    let mut latest = Snapshot::default();
    latest.capture(Some(&root), &mut scratch, |out, catalog, _| {
        fs::remove_file(&diskseq).unwrap();
        *out = sample(catalog, now + HALF, Some("259:0 rios=1 wios=2\n259:2 rios=1 wios=2"), Some(0), false);
    });
    initial.discard_unmatched(&latest.catalog);
    fs::write(&diskseq, "19\n").unwrap();
    latest.capture(Some(&root), &mut scratch, |out, catalog, _| {
        *out = sample(catalog, now + 2 * HALF, Some("259:0 rios=2 wios=3\n259:2 rios=2 wios=3"), Some(0), false);
    });
    let whole = initial.pair(&latest, true);
    let count = |number| whole.devices().find(|pair| pair.device.number == number).and_then(|pair| pair.delta());
    assert_eq!(count(Number(259, 0)), None);
    assert_eq!(count(Number(259, 2)), Some(Count { read: 2, write: 3 }));
}

fn status_capture(root: &Path, at: Instant, step: u64, between_jobs: impl FnOnce()) -> (Snapshot, [Sample; 2]) {
    let host = format!("259 0 nvme0n1 {} 0 0 0 6\n259 2 nvme1n1 {} 0 0 0 9", 100 * step, 7 * step);
    let first = format!("259:0 rios={} wios=6\n259:2 rios={} wios=9", 50 * step, 2 * step);
    let second = format!("259:0 rios={} wios=6\n259:2 rios={} wios=9", 80 * step, 3 * step);
    let total = Some(75_000 * step);
    Scan::capture(
        Some(root),
        &mut String::new(),
        |out, catalog, _| {
            *out = sample(catalog, at, Some(&host), total, true);
        },
        |catalog, _| {
            let early_job = sample(catalog, at, Some(&first), total, false);
            between_jobs();
            [early_job, sample(catalog, at, Some(&second), total, false)]
        },
    )
}

#[test]
fn a_hotplug_between_status_jobs_invalidates_that_disk_across_the_batch() {
    let disks = DiskFixture::new("status-inode");
    let root = disks.root();
    let now = Instant::now();
    let (before, before_jobs) = status_capture(&root, now, 1, || ());
    let (after, after_jobs) = status_capture(&root, now + HALF, 2, || disks.replace_first_without_diskseq());
    let host = before.pair(&after, false).project(true);
    assert_eq!(host["devices"][0]["tps"], Value::Null);
    assert_eq!(host["devices"][1]["tps"], json!(14));
    assert_eq!(host["stall_pct"], json!(15.0));
    let catalogs = (&before.catalog, &after.catalog);
    for (before, (after, unaffected_tps)) in before_jobs.iter().zip(after_jobs.iter().zip([4, 6])) {
        let job = Pair { samples: (before, after), catalogs, fresh: false }.project(false);
        assert_eq!(job["devices"][0]["tps"], Value::Null);
        assert_eq!(job["devices"][1]["tps"], json!(unaffected_tps));
        assert_eq!(job["stall_pct"], json!(15.0));
    }
}

#[test]
fn rates_keep_measured_zero_allow_fractional_combined_rates_and_drop_bad_intervals() {
    assert_eq!(rate(3, 3, HALF), Some(0));
    assert_eq!(rate(3, 2, HALF), None);
    assert_eq!(rate(0, 10, Duration::ZERO), None);
    assert_eq!(rate(0, 10, Duration::from_millis(1001)), None);
    assert_eq!(rate(0, u64::MAX, HALF), None);
    let dt = Duration::from_millis(750);
    assert_eq!(2 * rate(0, 2, dt).unwrap(), 4);
    assert_eq!((Count { read: 2, write: 2 }).tps(dt), Some(5));
}

#[test]
fn a_fresh_leaf_can_report_a_short_job_without_waiting_for_a_tick() {
    let catalog = catalog();
    let now = Instant::now();
    let time = Duration::from_millis(100);
    let earlier = now - Duration::from_secs(2);
    let mut empty = sample(&catalog, earlier, Some(""), Some(0), false);
    let mut missing = sample(&catalog, earlier, None, None, false);
    empty.at_gate(now);
    missing.at_gate(now);
    for (input, total, expected) in [("259:0 wios=70 rios=30", 15_000, 1000), ("259:0 wios=0 rios=0", 0, 0)] {
        let end = sample(&catalog, now + time, Some(input), Some(total), false);
        let mut evidence = Evidence::default();
        let p = Pair { fresh: true, ..pair(&catalog, &empty, &end) };
        evidence.update(&p, |_| ());
        assert_eq!(evidence.peak_tps, Some(expected));
        assert_eq!(evidence.stalled_once, Some(false));
        assert_eq!(p.pressure().unwrap().pct(), f64::from(total as u32) / 1000.0);
        assert!(pair(&catalog, &empty, &end).traffic(|_| ()).is_none());
        assert!(Pair { fresh: true, ..pair(&catalog, &missing, &end) }.traffic(|_| ()).is_none());
    }
    let end = sample(&catalog, now + time, Some(""), Some(0), false);
    assert!(Pair { fresh: true, ..pair(&catalog, &empty, &end) }.traffic(|_| ()).is_none());
}

fn replay(evidence: &mut Evidence, catalog: &Catalog, intervals: &[(Duration, u64, u64)], after: Instant) -> Vec<Option<bool>> {
    let mut at = after;
    let mut previous = sample(catalog, at, Some("259:0 rios=0 wios=0"), Some(0), false);
    let mut totals = (0, 0);
    let mut states = Vec::new();
    for &(dt, transfers, stall_us) in intervals {
        at += dt;
        totals.0 += transfers;
        totals.1 += stall_us;
        let input = format!("259:0 rios={} wios=0", totals.0);
        let next = sample(catalog, at, Some(&input), Some(totals.1), false);
        states.push(evidence.update(&pair(catalog, &previous, &next), |_| ()));
        previous = next;
    }
    states
}

#[test]
fn sustained_matched_stalls_trigger_but_high_throughput_or_unattributed_stalls_do_not() {
    let catalog = catalog();
    let now = Instant::now();
    let mut evidence = Evidence::default();
    assert_eq!(replay(&mut evidence, &catalog, &[(HALF, 10_000, 0); 4], now), [Some(false); 4]);
    assert_eq!(replay(&mut evidence, &catalog, &[(HALF, 0, 75_000); 4], now), [Some(false); 4]);
    assert_eq!(replay(&mut evidence, &catalog, &[(HALF, 500, 75_000); 4], now), [Some(false), Some(false), Some(false), Some(true)]);
    assert_eq!(evidence.stalled_once, Some(true));
    assert_eq!(evidence.peak_tps, Some(20_000));
    let short = Duration::from_millis(450);
    assert_eq!(replay(&mut Evidence::default(), &catalog, &[(short, 500, 75_000); 5], now), [Some(false), Some(false), Some(false), Some(false), Some(true)]);
}

#[test]
fn recovery_needs_four_low_intervals_but_loss_of_attribution_clears_immediately() {
    let catalog = catalog();
    let now = Instant::now();
    let mut evidence = Evidence::default();
    replay(&mut evidence, &catalog, &[(HALF, 500, 75_000); 4], now);
    assert_eq!(replay(&mut evidence, &catalog, &[(HALF, 0, 25_000); 4], now), [Some(true); 4]);
    assert_eq!(replay(&mut evidence, &catalog, &[(HALF, 0, 24_999); 4], now), [Some(true), Some(true), Some(true), Some(false)]);
    replay(&mut evidence, &catalog, &[(HALF, 500, 75_000); 4], now);
    let before = sample(&catalog, now, Some("259:0 rios=1 wios=0"), Some(0), false);
    let after = sample(&catalog, now + HALF, Some("253:0 rios=10000 wios=0"), Some(75_000), false);
    assert_eq!(evidence.update(&pair(&catalog, &before, &after), |_| ()), Some(false));
    assert_eq!(evidence.stalled_once, Some(true));
}

#[test]
fn valid_device_deltas_do_not_make_lost_job_psi_idle() {
    let catalog = catalog();
    let now = Instant::now();
    for (span, total) in [(HALF, None), (HALF, Some(299_999)), (Duration::from_secs(2), Some(300_000))] {
        let mut evidence = Evidence::default();
        replay(&mut evidence, &catalog, &[(HALF, 50, 75_000); 4], now);
        let before = sample(&catalog, now + 4 * HALF, Some("259:0 rios=200 wios=0"), Some(300_000), false);
        let gap_end = now + 4 * HALF + span;
        let after = sample(&catalog, gap_end, Some("259:0 rios=250 wios=0"), total, false);
        assert_eq!(evidence.update(&pair(&catalog, &before, &after), |_| ()), None);
        assert_eq!(evidence.stalled_once, Some(true));
        let recovered = sample(&catalog, gap_end + HALF, Some("259:0 rios=250 wios=0"), Some(300_000), false);
        let expected = total.map(|_| false);
        assert_eq!(evidence.update(&pair(&catalog, &after, &recovered), |_| ()), expected);
        let fresh = sample(&catalog, gap_end + 2 * HALF, Some("259:0 rios=250 wios=0"), Some(300_000), false);
        assert_eq!(evidence.update(&pair(&catalog, &recovered, &fresh), |_| ()), Some(false));
    }
}

#[test]
fn an_idle_disk_cannot_keep_a_lost_or_reset_stall_alive() {
    let mut disks = catalog();
    disks.devices.push(Device { number: Number(259, 2), name: "nvme1n1".into(), generation: Some(Generation { node: (7, 42), sequence: None }) });
    disks.reindex();
    let now = Instant::now();
    let reading = |i: u32, active: &str| {
        let text = format!("{active}\n259:2 rios=3 wios=0");
        sample(&disks, now + HALF * i, Some(&text), Some(75_000 * u64::from(i)), false)
    };
    for lost in ["", "259:0 rios=invalid wios=2", "259:0 rios=1 wios=0"] {
        let mut evidence = Evidence::default();
        let mut previous = reading(0, "259:0 rios=0 wios=0");
        for i in 1..=4 {
            let next = reading(i, &format!("259:0 rios={i} wios=0"));
            evidence.update(&pair(&disks, &previous, &next), |_| ());
            previous = next;
        }
        assert!(evidence.stalled);
        let idle = reading(5, "259:0 rios=4 wios=0");
        evidence.update(&pair(&disks, &previous, &idle), |_| ());
        assert!(evidence.stalled, "a valid zero delta is not loss of attribution");
        evidence.update(&pair(&disks, &idle, &reading(6, lost)), |_| ());
        assert!(!evidence.stalled, "{lost}");
        assert_eq!(evidence.stalled_once, Some(true));
    }
}

#[test]
fn a_reset_invalidates_whole_run_counts_even_if_final_counts_pass_the_baseline() {
    let initial_catalog = catalog();
    let now = Instant::now();
    let initial = sample(&initial_catalog, now, Some(""), Some(0), false);
    let mut initial = Snapshot { catalog: initial_catalog, sample: initial };
    let high = sample(&initial.catalog, now + HALF, Some("259:0 rios=50 wios=100"), Some(2000), false);
    let reset = sample(&initial.catalog, now + 2 * HALF, Some("259:0 rios=30 wios=200"), Some(1000), false);
    let catalog = catalog();
    assert!(pair(&catalog, &high, &reset).traffic(|device| initial.invalidate(device)).is_none());
    assert!(psi_regressed(high.psi, reset.psi));
    let latest = Snapshot { catalog, sample: reset };
    assert!(initial.pair(&latest, true).devices().next().unwrap().delta().is_none());
}

#[test]
fn long_gap_cannot_start_a_stall_but_whole_run_psi_is_integrated() {
    let catalog = catalog();
    let now = Instant::now();
    let mut evidence = Evidence::default();
    let gap = Duration::from_millis(1200);
    let intervals = [(HALF, 500, 75_000), (HALF, 500, 75_000), (gap, 500, 180_000), (HALF, 500, 75_000), (HALF, 500, 75_000)];
    assert_eq!(replay(&mut evidence, &catalog, &intervals, now), [Some(false), Some(false), None, Some(false), Some(false)]);
    let before = sample(&catalog, now, Some("259:0 rios=1 wios=0"), Some(0), false);
    let after = sample(&catalog, now + gap, Some("259:0 rios=2 wios=0"), Some(180_000), false);
    let p = pair(&catalog, &before, &after);
    assert_eq!(p.project(false)["stall_pct"], Value::Null);
    assert_eq!(p.pressure().unwrap().pct(), 15.0);
}
