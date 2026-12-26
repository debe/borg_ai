//! Local numeric feedback; command identity is opaque and resource evidence has separate rules.

use std::collections::VecDeque;
use std::ffi::OsString;
use std::hint::black_box;
use std::io;
use std::num::{NonZeroU32, NonZeroU64};
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::protocol::{self, Due, Known, Width};
use super::{Capacity, Demand, Forecast, Hints, IoForecast, Observation, ProfileKey, Quality, Stability, Strategy};

/// Protocol: changing this domain or its byte framing starts a different history namespace.
const KEY_DOMAIN: &[u8] = b"borg-schedule-v1";
/// Guard: bound local storage and the work of one forecast.
const SAMPLES: usize = 32;
const _: () = assert!(SAMPLES == u32::BITS as usize); // one CPU eligibility bit per observation
/// Baseline: starting width before comparable measurements exist.
const COLD_CPU: u32 = 2;
/// Baseline: starting RAM before clean full-tree measurements exist.
const COLD_MIB: u64 = 1024;
/// Method: keep the prior until five full-tree samples and a pressure floor for five such samples.
const MEMORY_CLEAN: usize = 5;
/// Method: nearest-rank tail of clean full-tree peaks.
const PEAK_PERCENTILE: usize = 95;
/// Method: give a measured peak or a throttled grant 25% margin (the ratio is 5:4).
const PEAK_MARGIN: (u32, u32) = (5, 4);
/// Method: give a confirmed OOM grant 50% margin (the ratio is 3:2).
const OOM_MARGIN: (u32, u32) = (3, 2);
/// Method: use only the last eight valid I/O summaries to describe this profile.
const IO_SAMPLES: usize = 8;
/// Method: require repeated stalls before staggering an otherwise admissible job.
const IO_STALLS: usize = 2;
/// Method: get five clean measurements at the reference width before exploring.
const BASELINE_CLEAN: usize = 5;
/// Method: three clean results minimum before using a neighbor in normal operation.
const ARM_CLEAN: usize = 3;
/// Method: one exploratory neighbor per four eligible decisions.
const PROBE_EVERY: u8 = 4;
/// Method: every fifth eligible decision refreshes the baseline instead of probing/exploiting.
const REFRESH_EVERY: u8 = 5;
/// Derived: least common multiple of the two cadences, independent of sample eviction.
pub(super) const CYCLE: u8 = PROBE_EVERY * REFRESH_EVERY;
/// Method: look for unsafe or very slow outcomes in an arm's three most recent decisions.
const ARM_RECENT: usize = 3;
/// Method: let eight more comparable completions pass before trying a disqualified arm again.
const ARM_COOLDOWN: u8 = 8;
/// Method: an arm over twice the baseline median is unsafe to exploit.
const SLOW_FACTOR: u128 = 2;
/// Method: the cost weight trades one baseline width of lane-time against four parts wall time.
const WALL_WEIGHT: u128 = 4;
/// Method: a neighbor needs at least a 5% cost improvement over the baseline.
const GAIN_BAR: u128 = 95;
/// Derived: fixed bandwidth of the experiment, baseline and its immediate neighbors.
const ARMS: usize = 3;

pub(super) fn hash_field(hash: &mut blake3::Hasher, bytes: &[u8]) {
    hash.update(&(bytes.len() as u64).to_le_bytes());
    hash.update(bytes);
}

/// `cwd` is already resolved by the caller; an unresolved cwd must not get a profile.
pub(super) fn profile_key(cwd: &Path, argv: &[OsString]) -> ProfileKey {
    let mut hash = blake3::Hasher::new();
    hash_field(&mut hash, KEY_DOMAIN);
    if let Some((root, common)) = crate::worktree::git_dirs(cwd)
        && let Ok(relative) = cwd.strip_prefix(root)
        && let Ok(common) = common.canonicalize()
        && common.join("objects").is_dir()
    {
        hash_field(&mut hash, b"git");
        hash_field(&mut hash, common.as_os_str().as_encoded_bytes());
        hash_field(&mut hash, relative.as_os_str().as_encoded_bytes());
    } else {
        hash_field(&mut hash, b"dir");
        hash_field(&mut hash, cwd.as_os_str().as_encoded_bytes());
    }
    for arg in argv {
        hash_field(&mut hash, arg.as_encoded_bytes());
    }
    hash.finalize().to_hex().as_str().to_owned()
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Profile {
    recent: VecDeque<Observation>,
    memory: Memory,
    cpu: CpuHistory,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    generation: Option<NonZeroU64>,
    /// Bit zero is the newest observation; late feedback still informs RAM and I/O.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cpu_ignored: Option<NonZeroU32>,
}

impl Profile {
    pub(super) fn len(&self) -> usize {
        self.recent.len()
    }

    /// Oldest first.
    pub(super) fn samples(&self) -> impl Iterator<Item = &Observation> {
        self.recent.iter()
    }

    pub(super) fn valid(&self) -> bool {
        self.len() <= SAMPLES
            && self.memory.clean <= MEMORY_CLEAN
            && self.cpu.phase < CYCLE
            && self.cpu.cooldown.iter().all(|&age| age <= ARM_COOLDOWN)
            && self.cpu_ignored.is_none_or(|mask| usize::try_from(mask.ilog2()).is_ok_and(|index| index < self.len()))
            && self.recent.iter().all(valid_sample)
    }

    pub(super) fn generation(&self) -> Option<NonZeroU64> {
        self.generation
    }

    /// The memory that throttling or a kill in earlier runs asks for.
    pub(super) fn pressure_mib(&self) -> u64 {
        self.memory.pressure()
    }

    pub(super) fn phase(&self, capacity: Capacity) -> u8 {
        if self.context(capacity).next().is_some() { self.cpu.phase } else { 0 }
    }

    pub(super) fn comparison_total(&self) -> Option<Demand> {
        let sample = self.cpu_samples().next()?;
        (sample.stability != Stability::CapacityChanged).then(|| sample.capacity.total())
    }

    fn cpu_samples(&self) -> impl Iterator<Item = &Observation> {
        let ignored = self.cpu_ignored.map_or(0, NonZeroU32::get);
        self.recent.iter().rev().enumerate().filter_map(move |(age, sample)| (ignored & (1 << age) == 0).then_some(sample))
    }

    fn context(&self, capacity: Capacity) -> impl Iterator<Item = &Observation> {
        // A confirmed change interrupts the comparison even if capacity later returns to its old
        // value. Available memory fluctuates on every run; only effective totals identify an arm.
        self.cpu_samples().take_while(move |sample| sample.stability != Stability::CapacityChanged && sample.capacity.total() == capacity.total())
    }

    pub(super) fn feedback(&mut self, sample: Observation, origin: Option<NonZeroU64>, successor: NonZeroU64) {
        if origin < self.generation || sample.policy == Strategy::Explicit || sample.shared_daemon {
            self.remember(sample, true);
        } else if sample.stability == Stability::CapacityChanged {
            self.advance_generation(Some(successor));
            self.remember(sample, true);
        } else {
            self.advance_generation(origin);
            observe(self, sample);
        }
    }

    fn advance_generation(&mut self, generation: Option<NonZeroU64>) {
        if generation > self.generation {
            self.generation = generation;
            self.cpu = CpuHistory::default();
            self.cpu_ignored = NonZeroU32::new(self.recent.iter().fold(0, |mask, _| (mask << 1) | 1));
        }
    }

    fn remember(&mut self, sample: Observation, ignored: bool) {
        if self.recent.len() == SAMPLES {
            self.recent.pop_front();
        }
        self.recent.push_back(sample);
        self.cpu_ignored = NonZeroU32::new((self.cpu_ignored.map_or(0, NonZeroU32::get) << 1) | u32::from(ignored));
        self.memory.record(&self.recent, &sample);
    }

    fn io(&self) -> IoForecast {
        let summaries = self.recent.iter().rev().filter(|s| s.peak_device_tps.is_some() || s.io_stalled_once.is_some());
        let (mut peak, mut stalls, mut measured) = (None, 0, false);
        for sample in summaries.take(IO_SAMPLES) {
            peak = peak.max(sample.peak_device_tps);
            if let Some(stalled) = sample.io_stalled_once {
                measured = true;
                stalls += usize::from(stalled);
            }
        }
        IoForecast { peak_device_tps: peak, io_heavy: measured.then_some(stalls >= IO_STALLS) }
    }
}

fn valid_sample(sample: &Observation) -> bool {
    sample.capacity.total().valid()
        && sample.initial.valid()
        && sample.maximum.valid()
        && sample.initial.fits(sample.capacity.total())
        && sample.initial.fits(sample.maximum)
        && u8::try_from(sample.exit).is_ok()
        && sample.high_mib != Some(0)
        && sample.oom_mib != Some(0)
        && sample.io_stall_pct.is_none_or(|pct| (0.0..=100.0).contains(&pct))
}

fn scaled(value: u64, ratio: (u32, u32)) -> u64 {
    let value = (u128::from(value) * u128::from(ratio.0)).div_ceil(u128::from(ratio.1));
    u64::try_from(value).unwrap_or(u64::MAX)
}

/// What to reserve for a peak.
pub(super) fn with_margin(peak_mib: u64) -> u64 {
    scaled(peak_mib, PEAK_MARGIN)
}

/// Where the nearest-rank tail of `len` sorted values is.
pub(super) fn tail_rank(len: usize) -> usize {
    (len * PEAK_PERCENTILE).div_ceil(100).saturating_sub(1)
}

fn clean_outcome(sample: &Observation) -> bool {
    sample.exit == 0 && !sample.caveats.memory_pressure && !sample.pressure_unknown && sample.high_mib.is_none() && sample.oom_mib.is_none()
}

fn clean_peak(sample: &Observation) -> Option<u64> {
    if sample.quality == Quality::Cgroup && clean_outcome(sample) { sample.peak_mib } else { None }
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Memory {
    clean: usize,
    measured_floor: u64,
    // Pressure ages in clean completions, not in rows of the ring. A burst of failed, partial or
    // unmeasured jobs must not erase a known pressure floor.
    pressure: [u64; MEMORY_CLEAN],
}

impl Memory {
    fn demand(&self, capacity: Capacity, hint: Option<u64>) -> u64 {
        let prior = if self.clean < MEMORY_CLEAN { COLD_MIB.min(capacity.memory_mib) } else { 1 };
        hint.unwrap_or(prior).max(self.measured_floor).max(self.pressure())
    }

    fn pressure(&self) -> u64 {
        self.pressure.iter().copied().max().unwrap_or_default()
    }

    fn record(&mut self, recent: &VecDeque<Observation>, sample: &Observation) {
        if let Some(peak) = clean_peak(sample) {
            self.clean = (self.clean + 1).min(MEMORY_CLEAN);
            self.pressure.rotate_right(1);
            self.pressure[0] = 0;
            self.measured_floor = peak_floor(recent, peak);
        } else if let Some(peak) = sample.peak_mib {
            self.measured_floor = self.measured_floor.max(scaled(peak, PEAK_MARGIN));
        }
        let high = scaled(sample.high_mib.unwrap_or_default(), PEAK_MARGIN);
        let oom = scaled(sample.oom_mib.unwrap_or_default(), OOM_MARGIN);
        self.pressure[0] = self.pressure[0].max(high).max(oom);
    }
}

fn peak_floor(recent: &VecDeque<Observation>, latest: u64) -> u64 {
    let mut peaks = Values::default();
    let mut upward_only = 0;
    for sample in recent {
        if let Some(peak) = clean_peak(sample) {
            peaks.push(peak);
        } else if let Some(peak) = sample.peak_mib {
            upward_only = upward_only.max(peak);
        }
    }
    let rank = tail_rank(peaks.len);
    let (_, tail, _) = peaks.as_mut().select_nth_unstable(rank);
    scaled(latest.max(*tail).max(upward_only), PEAK_MARGIN)
}

#[derive(Default)]
struct Values {
    items: [u64; SAMPLES],
    len: usize,
}

impl Values {
    fn push(&mut self, value: u64) {
        self.items[self.len] = value;
        self.len += 1;
    }

    fn as_mut(&mut self) -> &mut [u64] {
        &mut self.items[..self.len]
    }

    fn twice_median(&mut self) -> Option<u128> {
        let len = self.len;
        if len == 0 {
            return None;
        }
        let (lower, upper, _) = self.as_mut().select_nth_unstable(len / 2);
        let upper = u128::from(*upper);
        if len.is_multiple_of(2) { Some(upper + u128::from(*lower.iter().max()?)) } else { Some(upper * 2) }
    }
}

/// Reject timings whose final observation interval alone could account for the entire gain bar.
/// This includes short commands and an exit during a slow supervisor tick. Memory is independent.
pub(super) fn resolved_time(last_live_ms: u64, wall_ms: u64) -> bool {
    wall_ms > 0 && u128::from(last_live_ms) * 100 >= u128::from(wall_ms) * GAIN_BAR
}

fn placed_width(sample: &Observation) -> bool {
    sample.placed && sample.stability == Stability::Stable && sample.policy != Strategy::Explicit && sample.changes == 0 && sample.initial == sample.maximum
}

fn verified_cpu(sample: &Observation) -> bool {
    placed_width(sample) && sample.quality != Quality::Unknown && sample.cpu_ms.is_some() && !sample.shared_daemon && sample.io_stalled_once != Some(true)
}

/// An imprecise finish can establish a failure or pressure, but not a speed comparison.
fn cpu_evidence(sample: &Observation) -> bool {
    verified_cpu(sample) && (!sample.caveats.timing_imprecise || !clean_outcome(sample))
}

/// Derived: the reference width is the middle slot between its two neighbors.
const BASELINE: usize = ARMS / 2;

fn arm_index(base: u32, width: u32) -> Option<usize> {
    let index = usize::try_from(width.checked_sub(base.checked_sub(1)?)?).ok()?;
    (index < ARMS).then_some(index)
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CpuHistory {
    phase: u8,
    cooldown: [u8; ARMS],
}

impl CpuHistory {
    /// Completion-based cadence is a seed for an absent admission cursor and sequential replay.
    /// A probe lost to a resize or a stall still used a decision slot.
    fn advance(&mut self, sample: &Observation) {
        if sample.policy == Strategy::Probe || (sample.placed && sample.policy != Strategy::Explicit && !sample.shared_daemon) {
            self.phase = (self.phase + 1) % CYCLE;
        }
    }

    // An adverse outcome can start a cooldown, but only comparable timings age it.
    fn record(&mut self, index: usize, bad: bool, timed: bool) {
        if timed {
            for remaining in &mut self.cooldown {
                *remaining = remaining.saturating_sub(1);
            }
        }
        if index != BASELINE && bad {
            self.cooldown[index] = ARM_COOLDOWN;
        }
    }
}

#[derive(Clone, Copy)]
struct Recent {
    wall: u64,
    dirty: bool,
    age: usize,
}

impl Recent {
    fn new(sample: &Observation, age: usize) -> Self {
        Self { wall: sample.wall_ms, dirty: !clean_outcome(sample), age }
    }

    fn bad(self, baseline: Option<u128>) -> bool {
        self.dirty || baseline.is_some_and(|twice_ms| 2 * u128::from(self.wall) > SLOW_FACTOR * twice_ms)
    }
}

#[derive(Default)]
struct Arm {
    observed: usize,
    times: Values,
    median: Option<u128>,
    recent: [Option<Recent>; ARM_RECENT],
}

impl Arm {
    fn record(&mut self, result: Recent) {
        if let Some(recent) = self.recent.get_mut(self.observed) {
            *recent = Some(result);
        }
        self.observed += 1;
        if !result.dirty {
            self.times.push(result.wall);
        }
    }

    fn twice_median(&mut self) -> Option<u128> {
        if self.median.is_none() {
            self.median = self.times.twice_median();
        }
        self.median
    }

    fn rejected(&self, baseline: Option<u128>, age_limit: usize) -> bool {
        self.recent.iter().flatten().any(|outcome| outcome.age < age_limit && outcome.bad(baseline))
    }
}

fn arms(profile: &Profile, capacity: Capacity, base: u32) -> [Arm; ARMS] {
    let mut arms = std::array::from_fn(|_| Arm::default());
    let evidence = profile.context(capacity).filter(|sample| cpu_evidence(sample));
    let mut age = 0;
    for (index, sample) in evidence.filter_map(|sample| Some((arm_index(base, sample.initial.cpu)?, sample))) {
        arms[index].record(Recent::new(sample, age));
        age += usize::from(!sample.caveats.timing_imprecise);
    }
    arms
}

fn width_median(profile: &Profile, capacity: Capacity, width: u32) -> Option<u128> {
    let mut times = Values::default();
    for sample in profile.context(capacity).filter(|s| s.initial.cpu == width && !s.caveats.timing_imprecise && verified_cpu(s) && clean_outcome(s)) {
        times.push(sample.wall_ms);
    }
    times.twice_median()
}

fn observe_cpu(profile: &mut Profile, sample: &Observation) {
    if sample.stability == Stability::CapacityChanged {
        profile.cpu = CpuHistory::default();
        return;
    }
    if profile.cpu_samples().next().is_some_and(|prev| prev.capacity.total() != sample.capacity.total()) {
        profile.cpu = CpuHistory::default();
    }
    profile.cpu.advance(sample);
    let base = COLD_CPU.min(sample.capacity.cpu);
    if cpu_evidence(sample)
        && let Some(index) = arm_index(base, sample.initial.cpu)
    {
        let outcome = Recent::new(sample, 0);
        let reference = if index == BASELINE || outcome.dirty { None } else { width_median(profile, sample.capacity, base) };
        profile.cpu.record(index, outcome.bad(reference), !sample.caveats.timing_imprecise);
    }
}

pub(super) fn observe(profile: &mut Profile, sample: Observation) {
    observe_cpu(profile, &sample);
    profile.remember(sample, false);
}

#[derive(Clone, Copy)]
struct Pick {
    width: u32,
    policy: Strategy,
    hold: bool,
}

impl Pick {
    fn baseline(base: u32, cold: bool) -> Self {
        Self { width: base, policy: if cold { Strategy::Cold } else { Strategy::Baseline }, hold: false }
    }
}

fn candidates(base: u32, capacity: Capacity, memory: u64) -> impl Iterator<Item = (usize, u32)> {
    [base - 1, base, base + 1]
        .into_iter()
        .enumerate()
        .filter(move |&(slot, width)| slot != BASELINE && width != 0 && width <= capacity.cpu && memory_for(memory, base, width) <= capacity.memory_mib)
}

fn memory_for(memory: u64, base: u32, width: u32) -> u64 {
    if width > base { scaled(memory, (width, base)) } else { memory }
}

fn cost(twice_ms: u128, base: u32, width: u32) -> u128 {
    twice_ms * (WALL_WEIGHT * u128::from(base) + u128::from(width))
}

fn explore(profile: &Profile, capacity: Capacity, memory: u64, bandit: &[Arm; ARMS], median: Option<u128>) -> Option<u32> {
    let base = COLD_CPU.min(capacity.cpu);
    candidates(base, capacity, memory)
        .filter(|&(slot, _)| profile.cpu.cooldown[slot] == 0 && !bandit[slot].rejected(median, usize::from(ARM_COOLDOWN)))
        .min_by_key(|&(slot, width)| (bandit[slot].observed, width))
        .map(|(_, width)| width)
}

fn exploit(capacity: Capacity, memory: u64, bandit: &mut [Arm; ARMS], base: u32, median: u128) -> Option<u32> {
    let baseline_cost = cost(median, base, base);
    candidates(base, capacity, memory)
        .filter_map(|(slot, width)| {
            let arm = &mut bandit[slot];
            if arm.times.len < ARM_CLEAN || arm.rejected(Some(median), usize::MAX) {
                return None;
            }
            let cost = cost(arm.twice_median()?, base, width);
            (cost * 100 <= baseline_cost * GAIN_BAR && cost < baseline_cost).then_some((cost, width))
        })
        .min()
        .map(|(_, width)| width)
}

/// What each kind of slot could buy, before the net decides which kind this one is.
struct Options {
    fallback: Pick,
    neighbor: Option<u32>,
    gain: Option<u32>,
    phase: u8,
    facts: Known,
}

impl Options {
    fn measure(profile: &Profile, capacity: Capacity, hints: Hints, memory: u64, bandit: &mut [Arm; ARMS]) -> Self {
        let base = COLD_CPU.min(capacity.cpu);
        let reference = &mut bandit[BASELINE];
        let fallback = Pick::baseline(base, reference.observed == 0);
        let known = reference.times.len >= BASELINE_CLEAN && memory <= capacity.memory_mib;
        let median = reference.twice_median();
        let phase = hints.phase.unwrap_or_else(|| profile.phase(capacity));
        let neighbor = explore(profile, capacity, memory, bandit, median);
        let gain = median.and_then(|m| exploit(capacity, memory, bandit, base, m));
        let facts = Known { reference: known, due: due(phase), permit: hints.explore, neighbor: neighbor.is_some(), gain: gain.is_some() };
        Self { fallback, neighbor, gain, phase, facts }
    }

    fn pick(self, width: Width) -> io::Result<Pick> {
        let pick = match width {
            Width::Reference => Some(self.fallback),
            Width::HeldReference => Some(Pick { hold: true, ..self.fallback }),
            Width::Neighbor => self.neighbor.map(|width| Pick { width, policy: Strategy::Probe, hold: true }),
            Width::Learned => self.gain.map(|width| Pick { width, policy: Strategy::Learned, hold: false }),
        };
        pick.ok_or_else(|| super::store::invalid("chosen width was never measured"))
    }
}

/// Refreshing the reference wins the slot both cadences share.
fn due(phase: u8) -> Due {
    let next = phase + 1;
    if next.is_multiple_of(REFRESH_EVERY) {
        Due::Refresh
    } else if next.is_multiple_of(PROBE_EVERY) {
        Due::Probe
    } else {
        Due::Nothing
    }
}

fn display_ms(twice_ms: u128) -> Option<u64> {
    u64::try_from(twice_ms / 2).ok()
}

fn plan_cpu(profile: &Profile, capacity: Capacity, hints: Hints, memory: u64, comparable: bool) -> io::Result<(Pick, Option<u64>)> {
    let base = COLD_CPU.min(capacity.cpu);
    let measured = comparable && base != 0 && hints.placement && !hints.shared_daemon;
    if let Some(width) = hints.cpu {
        let median = if measured && arm_index(base, width).is_some() { width_median(profile, capacity, width) } else { None };
        return Ok((Pick { width, policy: Strategy::Explicit, hold: false }, median.and_then(display_ms)));
    }
    if !measured {
        return Ok((Pick::baseline(base, !comparable || profile.recent.is_empty()), None));
    }
    let mut bandit = arms(profile, capacity, base);
    let options = Options::measure(profile, capacity, hints, memory, &mut bandit);
    let width = protocol::explore(capacity.total(), options.phase, options.facts)?;
    let pick = options.pick(width)?;
    let expected_ms = arm_index(base, pick.width).and_then(|slot| bandit[slot].twice_median()).and_then(display_ms);
    Ok((pick, expected_ms))
}

#[cfg(test)]
pub(super) fn estimate(profile: &Profile, capacity: Capacity, hints: Hints) -> Forecast {
    estimate_in_context(profile, capacity, hints, true).unwrap()
}

pub(super) fn estimate_in_context(profile: &Profile, capacity: Capacity, hints: Hints, comparable: bool) -> io::Result<Forecast> {
    let memory = profile.memory.demand(capacity, hints.memory_mib);
    let (pick, expected_ms) = plan_cpu(profile, capacity, hints, memory, comparable)?;
    let base = COLD_CPU.min(capacity.cpu);
    let memory_mib = if hints.cpu.is_none() && base != 0 { memory_for(memory, base, pick.width) } else { memory };
    let demand = Demand { cpu: pick.width, memory_mib };
    Ok(Forecast {
        demand,
        expected_ms,
        samples: profile.len(),
        policy: pick.policy,
        feasible: demand.valid() && demand.fits(capacity.total()),
        hold_cpu: pick.hold,
        io: profile.io(),
    })
}

const BENCH_CAPACITY: Capacity = Capacity { cpu: 4, memory_mib: 8192, available_mib: Some(4096) };

fn bench_profile(n: usize) -> (Profile, Hints) {
    let mut profile = Profile::default();
    let capacity = BENCH_CAPACITY;
    for i in 0..n {
        let cpu = if i.is_multiple_of(4) { 3 } else { 2 };
        let grant = Demand { cpu, memory_mib: 1280 };
        observe(
            &mut profile,
            Observation {
                initial: grant,
                maximum: grant,
                capacity,
                placed: true,
                quality: Quality::Cgroup,
                wall_ms: if cpu == 3 { 780 } else { 1200 },
                cpu_ms: Some(1700),
                peak_mib: Some(860),
                peak_device_tps: Some(240),
                io_stalled_once: Some(false),
                ..Observation::default()
            },
        );
    }
    (profile, Hints { placement: true, explore: true, ..Hints::default() })
}

pub(super) fn bench(n: usize) -> impl FnMut() -> u64 {
    let (profile, hints) = bench_profile(n);
    move || black_box(estimate_in_context(black_box(&profile), black_box(BENCH_CAPACITY), black_box(hints), true)).map_or(0, |f| f.demand.memory_mib)
}

/// The same measurements and the I/O summary without the net's choice of width.
pub(super) fn bench_options(n: usize) -> impl FnMut() -> u64 {
    let (profile, hints) = bench_profile(n);
    move || {
        let (profile, capacity) = (black_box(&profile), black_box(BENCH_CAPACITY));
        let memory = profile.memory.demand(capacity, None);
        let options = Options::measure(profile, capacity, black_box(hints), memory, &mut arms(profile, capacity, COLD_CPU));
        black_box(profile.io());
        memory + u64::from(black_box(options).fallback.width)
    }
}

#[cfg(test)]
mod tests;
