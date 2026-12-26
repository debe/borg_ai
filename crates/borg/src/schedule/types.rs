//! Local scheduling vocabulary. A confirmed grant is never a proposed increase. Until a resize has
//! been read back, reservations cover both possibilities, including the union of their CPU IDs.

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

pub(super) type ProfileKey = String;

/// Guard: both decision cursors and completed profiles track only recent commands.
pub(super) const PROFILES: usize = 256;

pub(super) fn key_ok(key: &str) -> bool {
    key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Demand {
    pub cpu: u32,
    pub memory_mib: u64,
}

impl Demand {
    pub fn fits(self, total: Self) -> bool {
        self.cpu <= total.cpu && self.memory_mib <= total.memory_mib
    }

    pub fn valid(self) -> bool {
        self.cpu > 0 && self.cpu <= CpuSet::MAX && self.memory_mib > 0
    }

    pub fn max(self, other: Self) -> Self {
        Self { cpu: self.cpu.max(other.cpu), memory_mib: self.memory_mib.max(other.memory_mib) }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Capacity {
    pub cpu: u32,
    pub memory_mib: u64,
    /// Transient free space after headroom. Do not subtract reservations from it a second time.
    pub available_mib: Option<u64>,
}

impl Capacity {
    pub fn total(self) -> Demand {
        Demand { cpu: self.cpu, memory_mib: self.memory_mib }
    }
}

/// CPU IDs, not a count of consecutive processors. One Linux `cpu_set_t` worth of bits, with a
/// checked boundary rather than truncation. The wire representation is an increasing list of IDs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct CpuSet([u64; 16]);

impl CpuSet {
    /// Protocol: the bit width of `cpu_set_t` on the supported Linux targets.
    pub const MAX: u32 = 1024;

    pub fn insert(&mut self, id: u32) -> bool {
        let Some(word) = self.0.get_mut((id / 64) as usize) else { return false };
        let bit = 1_u64 << (id % 64);
        let new = *word & bit == 0;
        *word |= bit;
        new
    }

    /// Whether it was in there.
    #[cfg(target_os = "linux")]
    pub fn remove(&mut self, id: u32) -> bool {
        let Some(word) = self.0.get_mut((id / 64) as usize) else { return false };
        let bit = 1_u64 << (id % 64);
        let had = *word & bit != 0;
        *word &= !bit;
        had
    }

    pub fn len(&self) -> u32 {
        self.0.iter().map(|w| w.count_ones()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.0.iter().all(|&w| w == 0)
    }

    pub fn covers(&self, effective: &Self) -> bool {
        !effective.is_empty() && effective.difference(self).is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = u32> + '_ {
        self.0.iter().copied().zip(0_u32..).flat_map(|(mut bits, index)| {
            std::iter::from_fn(move || {
                if bits == 0 {
                    return None;
                }
                let id = index * u64::BITS + bits.trailing_zeros();
                bits &= bits - 1;
                Some(id)
            })
        })
    }

    pub fn difference(&self, other: &Self) -> Self {
        Self(std::array::from_fn(|i| self.0[i] & !other.0[i]))
    }

    pub fn union(&self, other: &Self) -> Self {
        Self(std::array::from_fn(|i| self.0[i] | other.0[i]))
    }

    pub fn intersection(&self, other: &Self) -> Self {
        Self(std::array::from_fn(|i| self.0[i] & other.0[i]))
    }

    pub fn lowest(&self, mut count: u32) -> Self {
        let mut result = Self::default();
        for (out, &word) in result.0.iter_mut().zip(&self.0) {
            if count == 0 {
                break;
            }
            let bits = word.count_ones();
            if count >= bits {
                *out = word;
                count -= bits;
            } else {
                let mut left = word;
                for _ in 0..count {
                    left &= left - 1;
                }
                *out = word ^ left;
                break;
            }
        }
        result
    }
}

impl FromIterator<u32> for CpuSet {
    fn from_iter<I: IntoIterator<Item = u32>>(iter: I) -> Self {
        let mut ids = Self::default();
        for id in iter {
            ids.insert(id);
        }
        ids
    }
}

impl Serialize for CpuSet {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.iter())
    }
}

impl<'de> Deserialize<'de> for CpuSet {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Ids;
        impl<'de> de::Visitor<'de> for Ids {
            type Value = CpuSet;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("distinct CPU IDs")
            }
            fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<CpuSet, A::Error> {
                let mut ids = CpuSet::default();
                while let Some(id) = seq.next_element()? {
                    if !ids.insert(id) {
                        return Err(de::Error::custom("invalid or repeated CPU ID"));
                    }
                }
                Ok(ids)
            }
        }
        d.deserialize_seq(Ids)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Limits {
    /// Effective capacity of this submitter, including its own affinity.
    pub capacity: Capacity,
    /// Online, quota and policy bound before this submitter's private mask.
    pub shared_cpu: u32,
    pub allowed: CpuSet,
    /// A running job's own hard limits restrict that job, not the shared pool.
    pub private: Option<Capacity>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Process {
    pub pid: u32,
    pub birth: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Backend {
    #[serde(rename = "cgroup+cpuset")]
    CgroupCpuset,
    Cpuset,
    #[serde(rename = "cgroup+affinity")]
    CgroupAffinity,
    Cgroup,
    Affinity,
    #[default]
    Advisory,
}

impl Backend {
    pub fn live_cpu(self) -> bool {
        matches!(self, Self::CgroupCpuset | Self::Cpuset)
    }
    pub fn live_memory(self) -> bool {
        matches!(self, Self::CgroupCpuset | Self::CgroupAffinity | Self::Cgroup)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Strategy {
    #[default]
    Cold,
    Baseline,
    Probe,
    Learned,
    Explicit,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Quality {
    Cgroup,
    Rusage,
    #[default]
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Grant {
    pub base: Demand,
    pub current: Demand,
    pub base_ids: CpuSet,
    pub cpu_ids: CpuSet,
    pub backend: Backend,
    pub fixed_cpu: bool,
    pub hold_cpu: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Target {
    Cpu(u32),
    MemoryMib(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Reason {
    MemoryPressure,
    CpuPressure,
    Waiting,
    Budget,
    Idle,
    Operator,
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Pool {
    pub spare: Demand,
    pub free_ids: CpuSet,
    pub waiting: bool,
    pub over_budget: bool,
    pub drift: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Hints {
    pub cpu: Option<u32>,
    pub memory_mib: Option<u64>,
    pub shared_daemon: bool,
    pub placement: bool,
    pub explore: bool,
    /// Number of previously reserved decisions modulo the cadence cycle.
    pub phase: Option<u8>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub(super) struct IoForecast {
    pub peak_device_tps: Option<u64>,
    pub io_heavy: Option<bool>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Forecast {
    pub demand: Demand,
    pub expected_ms: Option<u64>,
    pub samples: usize,
    pub policy: Strategy,
    pub feasible: bool,
    pub hold_cpu: bool,
    pub io: IoForecast,
}

/// An unconfirmed control excludes one comparison. A changed capacity also ends the context,
/// even if the previous total is restored or a later readback fails.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Stability {
    #[default]
    Stable,
    Uncertain,
    CapacityChanged,
}

impl Stability {
    pub fn invalidate(&mut self) {
        if *self == Self::Stable {
            *self = Self::Uncertain;
        }
    }
}

/// Measurements that can rule out a clean comparison without invalidating placement or exit status.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Caveats {
    /// The interval containing the exit is too wide to compare durations.
    pub timing_imprecise: bool,
    /// Sustained pressure can occur without a high or OOM event.
    pub memory_pressure: bool,
}

/// One completion. No paths, arguments, labels, kernel device names or environment values.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Observation {
    pub initial: Demand,
    pub maximum: Demand,
    pub lane_ms: u64,
    pub changes: u32,
    pub wall_ms: u64,
    #[serde(default)]
    pub caveats: Caveats,
    pub cpu_ms: Option<u64>,
    pub peak_mib: Option<u64>,
    pub high_mib: Option<u64>,
    pub oom_mib: Option<u64>,
    /// The job had a memory event, but no single threshold covered its measurement interval.
    #[serde(default)]
    pub pressure_unknown: bool,
    pub peak_device_tps: Option<u64>,
    pub io_stall_pct: Option<f64>,
    pub io_stalled_once: Option<bool>,
    pub capacity: Capacity,
    pub policy: Strategy,
    pub exit: i32,
    pub quality: Quality,
    pub placed: bool,
    pub shared_daemon: bool,
    pub stability: Stability,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Phase {
    #[default]
    Waiting,
    Starting,
    Running,
    Draining,
}

/// Only the publication that creates Issued can authorize I/O. Issued includes a lost reply;
/// Unresolved retains both possibilities; Fenced has already closed its mailbox.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Step {
    Issued,
    Unresolved,
    NotSent,
    Fenced,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Pending {
    pub revision: u64,
    pub from: Demand,
    pub to: Demand,
    pub cpu_ids: CpuSet,
    pub reason: Reason,
}

impl Grant {
    pub fn charged(&self, pending: Option<&Pending>) -> Demand {
        pending.map_or(self.current, |p| self.current.max(p.to))
    }

    pub fn charged_ids(&self, pending: Option<&Pending>) -> CpuSet {
        pending.map_or(self.cpu_ids, |p| self.cpu_ids.union(&p.cpu_ids))
    }

    /// Whether its CPUs can change while it runs.
    pub fn live_cpu(&self) -> bool {
        self.backend.live_cpu() && !self.fixed_cpu
    }

    /// Persistence and actuation enforce the same transition. A loan cannot move base IDs or
    /// hide a change in the other dimension.
    pub fn permits(&self, pending: &Pending) -> bool {
        let (from, to) = (pending.from, pending.to);
        if from != self.current || !self.base.fits(to) || !to.valid() {
            return false;
        }
        if from.cpu == to.cpu {
            return from.memory_mib != to.memory_mib && self.backend.live_memory() && pending.cpu_ids == self.cpu_ids;
        }
        from.memory_mib == to.memory_mib && self.permits_cpu(pending)
    }

    fn permits_cpu(&self, pending: &Pending) -> bool {
        let ids = &pending.cpu_ids;
        let keeps = if pending.to.cpu > self.current.cpu { self.cpu_ids.difference(ids) } else { ids.difference(&self.cpu_ids) };
        self.live_cpu() && ids.len() == pending.to.cpu && self.base_ids.difference(ids).is_empty() && keeps.is_empty()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Change {
    pub revision: u64,
    pub from: Demand,
    pub to: Demand,
    pub reason: Reason,
    pub elapsed_ms: u64,
}

/// Unavailable measurements must not become evidence of idleness. CPU, event and PSI counters
/// are cumulative, not deltas; the owner retains the previous reading in memory only.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Counters {
    pub current_bytes: Option<u64>,
    pub peak_bytes: Option<u64>,
    /// Peak since the previous control sample, not the high-water mark used for history.
    pub interval_peak_bytes: Option<u64>,
    /// Verified on both sides of the memory event read.
    pub high_bytes: Option<u64>,
    /// Only events at this threshold can justify increasing it.
    pub high: Option<u64>,
    /// Descendants can throttle at smaller thresholds of their own.
    pub tree_high: Option<u64>,
    /// Monotone evidence of an allocation OOM or a local victim, not a count of distinct incidents.
    pub oom: Option<u64>,
    pub memory_some_us: Option<u64>,
    pub cpu_usage_us: Option<u64>,
    pub cpu_some_us: Option<u64>,
}

/// A reader can retrace the cgroup under the visible mount without saving a path or service name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LeafId {
    pub device: u64,
    pub root: u64,
    pub parents: Vec<u64>,
    pub inode: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Mail {
    pub revision: u64,
    pub target: Target,
    pub expires: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Outcome {
    Applied,
    Unchanged,
    Refused,
    Unconfirmed,
}

/// Terminal replies are separate from leases so that an immediate child exit cannot eat the reply.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Receipt {
    pub ticket: u64,
    pub revision: u64,
    pub result: Outcome,
    pub reason: String,
    pub grant: Demand,
    pub expires: u64,
}

/// Operator preflight hints only. The owner checks its current window again when claiming mail.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Readiness {
    pub memory_ready: bool,
    pub cpu_blocked: bool,
}

/// How a job stands to the CPUs that others have reserved and leave idle (lend.rs). Only in a queue in memory:
/// Borg 0.17.1 reads a queue on the disk too, and refuses what it does not know.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Lend {
    #[default]
    No,
    /// It waits and may start on them.
    May,
    /// It runs on them and is in line for a share of its own.
    Borrows,
    /// It runs on them to its end: it could not take the share it was offered.
    Stays,
}

impl Lend {
    fn is_no(&self) -> bool {
        *self == Self::No
    }

    pub fn borrows(self) -> bool {
        matches!(self, Self::Borrows | Self::Stays)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Row {
    pub ticket: u64,
    pub owner: Process,
    pub child: Option<Process>,
    pub leaf: Option<LeafId>,
    pub phase: Phase,
    pub profile: ProfileKey,
    pub label: Option<String>,
    pub allowed: CpuSet,
    pub request: Demand,
    pub policy: Strategy,
    pub deadline: u64,
    pub bypasses: u8,
    pub grant: Grant,
    pub pending: Option<Pending>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<Step>,
    pub mailbox: Option<Mail>,
    pub readiness: Readiness,
    pub revision: u64,
    pub changes: u32,
    pub last_change: Option<Change>,
    pub control_drift: bool,
    /// A worker could have inherited an uncharged mask or left the tree. Only drain clears it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub escaped: bool,
    /// The admission forecast, unknown until there is attributable device evidence.
    pub io_heavy: Option<bool>,
    pub io_stalled: bool,
    pub io_hold_until: Option<u64>,
    #[serde(default, skip_serializing_if = "Lend::is_no")]
    pub lend: Lend,
    /// What was asked for, before sizing (sizing.rs). Only in a queue in memory, like [`Lend`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked: Option<Demand>,
    /// How long it ran on idle CPUs until it got a share of its own. Only in a queue in memory, like [`Lend`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub borrowed_ms: Option<u64>,
}

impl Row {
    pub fn grant(&mut self, ids: CpuSet) {
        self.grant.base = self.request;
        self.grant.current = self.request;
        self.grant.base_ids = ids;
        self.grant.cpu_ids = ids;
    }

    /// Starts without a CPU of its own.
    pub fn borrow(&mut self) {
        self.grant(CpuSet::default());
        self.lend = Lend::Borrows;
    }

    /// Whether it waits for a share: to start, or as a borrower for CPUs of its own.
    pub fn in_line(&self) -> bool {
        self.phase == Phase::Waiting || self.lend == Lend::Borrows && self.phase != Phase::Draining
    }

    /// What it still waits for. A borrower has its memory.
    pub fn lacks(&self) -> Demand {
        Demand { memory_mib: if self.phase == Phase::Waiting { self.request.memory_mib } else { 0 }, ..self.request }
    }

    /// A borrower has reserved its memory and no CPU.
    pub fn charged(&self) -> Demand {
        let charged = self.grant.charged(self.pending.as_ref());
        if self.lend.borrows() { Demand { cpu: 0, ..charged } } else { charged }
    }

    pub fn charged_ids(&self) -> CpuSet {
        self.grant.charged_ids(self.pending.as_ref())
    }
}
