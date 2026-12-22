//! Host completions and cgroup-accounted requests are separate observations. Only the latter,
//! matched to a visible non-rotational disk and backed by PSI, can influence a job's control.

mod counters;
mod files;

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::fmt::{self, Display};
use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::leaf::Leaf;
use super::{LeafId, Observation, Phase, Process, Row, report};
use counters::{Catalog, Cell, Count, Device, Number, Pressure, TimedPsi, diskstats, iostat, psi, rate, valid_gap};

/// Baseline: four intervals are needed to distinguish sustained stalls from a transient burst.
const STREAK: u8 = 4;
/// Guard: clustered fast samples cannot classify a job as stalled before two seconds.
const SUSTAINED: Duration = Duration::from_secs(2);
/// Baseline: at least ten percent of the interval stalled is material, only with matched activity.
const STALL_PCT: u128 = 10;
/// Baseline: require stalls below five percent to recover, so noisy signal does not flap.
const RECOVER_PCT: u128 = 5;

#[derive(Clone, Copy)]
enum Source<'a> {
    Host,
    Job(&'a Leaf),
}

impl Source<'_> {
    fn read(self, buffer: &mut String, pressure: bool) -> bool {
        match self {
            Self::Host if cfg!(target_os = "linux") => {
                let file = if pressure { "/proc/pressure/io" } else { "/proc/diskstats" };
                files::read(file, buffer).is_ok()
            }
            Self::Host => false,
            Self::Job(leaf) => leaf.read(if pressure { "io.pressure" } else { "io.stat" }, buffer).is_ok(),
        }
    }
}

#[derive(Default)]
struct Sample {
    cells: Vec<Cell>,
    at: Option<Instant>,
    psi: Option<TimedPsi>,
}

impl Sample {
    fn capture_host(&mut self, catalog: &Catalog, scratch: &mut String) {
        self.capture(Source::Host, catalog, scratch);
    }

    /// Empty-leaf counts are the baseline, but the time spent waiting for placement and durable
    /// admission is not part of either rate. Do not turn an absent interface into a reading.
    fn at_gate(&mut self, started: Instant) {
        self.at = self.at.map(|_| started);
        if let Some(psi) = &mut self.psi {
            psi.at = started;
        }
    }

    fn capture(&mut self, source: Source<'_>, catalog: &Catalog, scratch: &mut String) {
        self.at = (catalog.available && source.read(scratch, false)).then(Instant::now);
        self.cells.clear();
        self.cells.resize(catalog.devices.len(), Cell::Absent);
        if self.at.is_some() {
            match source {
                Source::Host => diskstats(scratch, catalog, &mut self.cells),
                Source::Job(_) => iostat(scratch, catalog, &mut self.cells),
            }
        }
        self.psi = source.read(scratch, true).then(|| timed_psi(scratch)).flatten();
    }
}

fn timed_psi(text: &str) -> Option<TimedPsi> {
    Some(TimedPsi { at: Instant::now(), total: psi(text)? })
}

#[derive(Default)]
struct Snapshot {
    catalog: Catalog,
    sample: Sample,
}

impl Snapshot {
    fn capture<T, F>(&mut self, root: Option<&Path>, scratch: &mut String, collect: F) -> T
    where
        F: FnOnce(&mut Sample, &Catalog, &mut String) -> T,
    {
        files::capture(&mut self.catalog, root, scratch, |catalog, scratch| collect(&mut self.sample, catalog, scratch))
    }

    fn capture_job(&mut self, leaf: &Leaf, scratch: &mut String) {
        self.capture(files::block_devices(), scratch, |sample, catalog, scratch| sample.capture(Source::Job(leaf), catalog, scratch));
    }

    fn pair<'a>(&'a self, after: &'a Self, fresh: bool) -> Pair<'a> {
        Pair { samples: (&self.sample, &after.sample), catalogs: (&self.catalog, &after.catalog), fresh }
    }

    fn invalidate(&mut self, device: &Device) {
        if let Some(i) = self.catalog.same(device) {
            self.sample.cells[i] = Cell::Invalid;
        }
    }

    // Whole-run totals cannot span a lost generation even if the device later looks the same.
    fn discard_unmatched(&mut self, latest: &Catalog) {
        for (device, cell) in self.catalog.devices.iter().zip(&mut self.sample.cells) {
            if *cell != Cell::Invalid && latest.same(device).is_none() {
                *cell = Cell::Invalid;
            }
        }
    }
}

struct DevicePair<'a> {
    device: &'a Device,
    before: Option<Cell>,
    after: Cell,
    fresh: bool,
}

impl DevicePair<'_> {
    fn counts(&self) -> Option<(Count, Count)> {
        Some((self.before?.count(self.fresh)?, self.after.count(false)?))
    }

    fn delta(&self) -> Option<Count> {
        let (before, after) = self.counts()?;
        before.delta(after)
    }

    fn project(&self, elapsed: Option<Duration>) -> Value {
        let delta = elapsed.zip(self.delta());
        json!({
            "device": self.device.name,
            "read_tps": delta.and_then(|(dt, d)| rate(0, d.read, dt)),
            "write_tps": delta.and_then(|(dt, d)| rate(0, d.write, dt)),
            "tps": delta.and_then(|(dt, d)| d.tps(dt)),
        })
    }

    fn exposed(&self) -> bool {
        self.after != Cell::Absent || self.before.is_some_and(|cell| cell != Cell::Absent)
    }
}

struct Pair<'a> {
    samples: (&'a Sample, &'a Sample),
    catalogs: (&'a Catalog, &'a Catalog),
    fresh: bool,
}

#[derive(Default)]
struct Traffic {
    active: bool,
    peak_tps: Option<u64>,
}

impl Pair<'_> {
    fn devices(&self) -> impl Iterator<Item = DevicePair<'_>> {
        let (before, after) = self.samples;
        let (old_catalog, new_catalog) = self.catalogs;
        new_catalog.devices.iter().zip(&after.cells).map(move |(device, &value)| DevicePair {
            device,
            before: before.at.and_then(|_| old_catalog.same(device)).map(|i| before.cells[i]),
            after: value,
            fresh: self.fresh,
        })
    }

    fn elapsed(&self) -> Option<Duration> {
        let elapsed = self.samples.1.at?.checked_duration_since(self.samples.0.at?)?;
        valid_gap(elapsed).then_some(elapsed)
    }

    fn still_measured(&self, number: Number) -> bool {
        let (before, after) = self.catalogs;
        let Some(&i) = before.index.get(&number) else { return false };
        let Some(j) = after.same(&before.devices[i]) else { return false };
        let counts = self.samples.0.cells[i].count(false).zip(self.samples.1.cells[j].count(false));
        counts.is_some_and(|(old, new)| old.delta(new).is_some())
    }

    fn pressure(&self) -> Option<Pressure> {
        Pressure::new(self.samples.0.psi?, self.samples.1.psi?)
    }

    fn interval_pressure(&self) -> Option<Pressure> {
        self.pressure().filter(|p| valid_gap(p.elapsed))
    }

    fn traffic(&self, mut reset: impl FnMut(&Device)) -> Option<Traffic> {
        let elapsed = self.elapsed();
        let mut result = None;
        for device in self.devices() {
            let Some((before, after)) = device.counts() else { continue };
            let Some(delta) = before.delta(after) else {
                reset(device.device);
                continue;
            };
            if let Some(elapsed) = elapsed {
                let traffic = result.get_or_insert_with(Traffic::default);
                traffic.active |= delta.active();
                traffic.peak_tps = traffic.peak_tps.max(delta.tps(elapsed));
            }
        }
        result
    }

    fn project(&self, host: bool) -> Value {
        let elapsed = self.elapsed();
        let devices = if self.catalogs.1.available && (host || self.samples.1.at.is_some()) {
            let mut disks: Vec<_> = self.devices().filter(|pair| host || pair.exposed()).collect();
            disks.sort_unstable_by(|a, b| a.device.name.cmp(&b.device.name));
            Some(disks.iter().map(|pair| pair.project(elapsed)).collect::<Vec<_>>())
        } else {
            None
        };
        json!({"devices": devices, "stall_pct": self.interval_pressure().map(Pressure::pct)})
    }
}

#[derive(Default)]
struct Evidence {
    // Only disks that contributed when the stall was established can keep that stall alive.
    backing: Vec<Number>,
    streak: u8,
    span: Duration,
    stalled: bool,
    stalled_once: Option<bool>,
    peak_tps: Option<u64>,
}

impl Evidence {
    fn update(&mut self, pair: &Pair<'_>, reset: impl FnMut(&Device)) -> Option<bool> {
        let traffic = pair.traffic(reset);
        self.peak_tps = self.peak_tps.max(traffic.as_ref().and_then(|traffic| traffic.peak_tps));
        if self.stalled {
            self.backing.retain(|&number| pair.still_measured(number));
            if self.backing.is_empty() {
                self.stalled = false;
                self.reset_streak();
            }
        }
        let was_stalled = self.stalled;
        let pressure = pair.interval_pressure();
        self.hysteresis(traffic, pressure);
        if self.stalled && !was_stalled {
            self.backing.clear();
            self.backing.extend(pair.devices().filter_map(|disk| disk.delta()?.active().then_some(disk.device.number)));
        }
        pressure.map(|_| self.stalled)
    }

    fn reset_streak(&mut self) {
        self.streak = 0;
        self.span = Duration::ZERO;
    }

    fn hysteresis(&mut self, traffic: Option<Traffic>, pressure: Option<Pressure>) {
        let (Some(traffic), Some(pressure)) = (traffic, pressure) else {
            self.stalled = false;
            self.reset_streak();
            return;
        };
        self.stalled_once.get_or_insert(false);
        let qualifies = if self.stalled { !pressure.at_least(RECOVER_PCT) } else { traffic.active && pressure.at_least(STALL_PCT) };
        if !qualifies {
            self.reset_streak();
            return;
        }
        self.streak = self.streak.saturating_add(1);
        self.span += pressure.elapsed;
        if self.streak >= STREAK && (self.stalled || self.span >= SUSTAINED) {
            self.stalled = !self.stalled;
            if self.stalled {
                self.stalled_once = Some(true);
            }
            self.reset_streak();
        }
    }
}

/// Private-leaf telemetry retained only in the owning supervisor.
pub(super) struct Tracker {
    initial: Snapshot,
    previous: Option<Snapshot>,
    latest: Snapshot,
    scratch: String,
    fresh: bool,
    evidence: Evidence,
}

impl Tracker {
    /// Call on the newly created leaf before placing the gated child.
    pub(super) fn new(leaf: &Leaf) -> Self {
        let mut initial = Snapshot::default();
        let mut scratch = String::new();
        let fresh = leaf.empty();
        initial.capture_job(leaf, &mut scratch);
        Self { initial, previous: None, latest: Snapshot::default(), scratch, fresh, evidence: Evidence::default() }
    }

    pub(super) fn start(&mut self, started: Instant) {
        self.initial.sample.at_gate(started);
    }

    fn capture(&mut self, leaf: &Leaf) -> Option<bool> {
        self.latest.capture_job(leaf, &mut self.scratch);
        self.initial.discard_unmatched(&self.latest.catalog);
        let (psi, stalled) = if let Some(previous) = &self.previous {
            let stalled = self.evidence.update(&previous.pair(&self.latest, false), |device| self.initial.invalidate(device));
            (previous.sample.psi, stalled)
        } else {
            let stalled = self.evidence.update(&self.initial.pair(&self.latest, self.fresh), |_| ());
            (self.initial.sample.psi, stalled)
        };
        if psi_regressed(psi, self.latest.sample.psi) {
            self.initial.sample.psi = None;
        }
        stalled
    }

    /// Missing, reset or stale job PSI cannot certify absence of a stall.
    pub(super) fn sample(&mut self, leaf: &Leaf) -> Option<bool> {
        let stalled = self.capture(leaf);
        std::mem::swap(self.previous.get_or_insert_with(Snapshot::default), &mut self.latest);
        stalled
    }

    pub(super) fn finish(mut self, leaf: &Leaf, ticket: u64, observation: &mut Observation) {
        let _ = self.capture(leaf);
        let whole = self.initial.pair(&self.latest, self.fresh);
        let mut accounted = false;
        for device in whole.devices() {
            if let Some(delta) = device.delta() {
                accounted = true;
                report(format_args!("J{ticket} I/O {} accounted_reads={} accounted_writes={}", device.device.name, delta.read, delta.write));
            }
        }
        observation.peak_device_tps = self.evidence.peak_tps;
        observation.io_stall_pct = whole.pressure().map(Pressure::pct);
        observation.io_stalled_once = self.evidence.stalled_once;
        let (peak, stall) = (observation.peak_device_tps, observation.io_stall_pct);
        let counts = if accounted { "matched" } else { "unavailable" };
        report(format_args!("J{ticket} I/O peak_dev_tps={} stall_pct={:.2} accounted_requests={counts}", Metric(peak), Metric(stall)));
    }
}

struct Metric<T>(Option<T>);

impl<T: Display> Display for Metric<T> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            Some(value) => value.fmt(out),
            None => out.write_str("unavailable"),
        }
    }
}

fn psi_regressed(before: Option<TimedPsi>, after: Option<TimedPsi>) -> bool {
    before.zip(after).is_some_and(|(a, b)| b.total < a.total)
}

fn unavailable() -> Value {
    json!({"devices": null, "stall_pct": null})
}

struct JobSample {
    owner: Process,
    child: Process,
    id: LeafId,
    sample: Sample,
}

impl JobSample {
    fn capture(row: &Row, catalog: &Catalog, scratch: &mut String) -> Option<Self> {
        if !matches!(row.phase, Phase::Running | Phase::Draining) {
            return None;
        }
        let child = row.child?;
        let leaf = Leaf::open(row).ok()?;
        let mut sample = Sample::default();
        sample.capture(Source::Job(&leaf), catalog, scratch);
        Some(Self { owner: row.owner, child, id: leaf.id().clone(), sample })
    }

    fn refresh(&self, row: &Row, catalog: &Catalog, scratch: &mut String) -> Option<(&Sample, Sample)> {
        if row.owner != self.owner || row.child != Some(self.child) || row.leaf.as_ref() != Some(&self.id) {
            return None;
        }
        let leaf = Leaf::open(row).ok()?;
        if leaf.id() != &self.id {
            return None;
        }
        let mut after = Sample::default();
        after.capture(Source::Job(&leaf), catalog, scratch);
        Some((&self.sample, after))
    }
}

/// A read-only probe; the caller sleeps once and refreshes the visible rows before finishing.
pub(super) struct Scan {
    host: Snapshot,
    jobs: BTreeMap<u64, JobSample>,
    scratch: String,
}

impl Scan {
    fn capture<T, H, J>(root: Option<&Path>, scratch: &mut String, read_host: H, read_jobs: J) -> (Snapshot, T)
    where
        H: FnOnce(&mut Sample, &Catalog, &mut String),
        J: FnOnce(&Catalog, &mut String) -> T,
    {
        let mut host = Snapshot::default();
        let jobs = host.capture(root, scratch, |sample, catalog, scratch| {
            read_host(sample, catalog, scratch);
            read_jobs(catalog, scratch)
        });
        (host, jobs)
    }

    pub(super) fn begin(rows: &[Row]) -> Self {
        let mut scratch = String::new();
        let (host, jobs) = Self::capture(files::block_devices(), &mut scratch, Sample::capture_host, |catalog, scratch| {
            rows.iter().filter_map(|row| JobSample::capture(row, catalog, scratch).map(|job| (row.ticket, job))).collect()
        });
        Self { host, jobs, scratch }
    }

    pub(super) fn finish(mut self, rows: &[Row]) -> (Value, BTreeMap<u64, Value>) {
        let (host, jobs) = Self::capture(files::block_devices(), &mut self.scratch, Sample::capture_host, |catalog, scratch| {
            rows.iter()
                .filter(|row| row.phase != Phase::Waiting)
                .map(|row| (row.ticket, self.jobs.get(&row.ticket).and_then(|before| before.refresh(row, catalog, scratch))))
                .collect::<Vec<_>>()
        });
        let catalogs = (&self.host.catalog, &host.catalog);
        let jobs = jobs
            .into_iter()
            .map(|(ticket, samples)| {
                let summary = samples.map(|(before, after)| Pair { samples: (before, &after), catalogs, fresh: false }.project(false));
                (ticket, summary.unwrap_or_else(unavailable))
            })
            .collect();
        (self.host.pair(&host, false).project(true), jobs)
    }
}

/// Prepare representative Linux diskstats and cgroup snapshots outside benchmark timing.
pub(super) fn bench(n: usize) -> impl FnMut() -> u64 {
    use std::{fmt::Write as _, hint::black_box};

    /// Method: use the same half-second interval as the supervisor's sampling cadence.
    const INTERVAL: Duration = Duration::from_millis(500);
    let mut catalog = Catalog::default();
    let mut disk = String::new();
    let mut cgroup = String::new();
    for i in 0..n {
        let minor = u32::try_from(i).unwrap_or_default();
        let number = Number(259, minor);
        let name = format!("nvme{i}n1");
        let _ = writeln!(disk, "259 {minor} {name} 600 0 5570 17 400 0 1253 11 0 19 14 0 0 0 0 0 0");
        let _ = writeln!(cgroup, "259:{minor} rbytes=32768 wbytes=4096 rios=398 wios=221 dbytes=0 dios=0");
        catalog.devices.push(Device { number, name, ..Device::default() });
    }
    catalog.reindex();
    let mut host = vec![Cell::Absent; n];
    let mut job = vec![Cell::Absent; n];
    move || {
        host.fill(Cell::Absent);
        job.fill(Cell::Absent);
        diskstats(black_box(&disk), &catalog, &mut host);
        iostat(black_box(&cgroup), &catalog, &mut job);
        host.iter().chain(&job).filter_map(|cell| cell.count(false)?.tps(INTERVAL)).fold(0, u64::saturating_add)
    }
}
