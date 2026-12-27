//! What one job really used, from the counters its owner reads anyway: the most CPUs over about five
//! seconds, the most memory of all its processes together, and whether its share held it back. Each value
//! says how it was found ([`CpuBy`], [`PeakBy`], [`Extent`]), and one that nobody measured is absent, never 0.
//!
//! **CPU.** The kernel counts the CPU time of the job's cgroup, delegated controllers or not. A rate is the
//! difference of two readings over the time from before the first to after the second, so a slow or late
//! reading can only make it smaller: an average over a longer time is never above the busiest part of it.
//! A counter that goes back starts afresh and marks the run as partly measured.
//! A short command that leaves processes behind is judged at its own end too: the time Borg gives those to
//! end is idle, and would make its need look smaller. Work they still do can only raise the value.
//!
//! **Memory** is the cgroup's own peak where the memory controller is there. Else it is the largest sum over
//! all processes of the job, looked at once a second: the memory of their own, the files of the one that has most of
//! them, and the shared memory. Adding up the resident memory (RSS) would count such a page once for each
//! process: ten Lean compilers that map the same proof files came to 25.8 GB where the job needed 7.5. The
//! proportional size (PSS) is exact, but the kernel walks all page tables for it: over process trees of 1 to 7.5 GB on
//! a desktop it took 13 to 109 ms a look against 0.1 to 1.7 ms. Different files in different processes are
//! missed, but the kernel can drop most of those.
//!
//! Shared memory it cannot drop, and it is the same in each process of a database server but another in each JVM with
//! ZGC, whose heap it is. So PSS is read for it, if it matters for the sum: 2 to 4 ms for a JVM with 600 MB. Where that
//! takes long, it is done less often, and in between the same part of the shared memory counts ([`Share`]). Memory that
//! processes outside the job have too counts in part. What a fork shares with its parent still counts for each.
//!
//! A peak between two looks is missed, but never the one of the largest process, which the kernel keeps. That one is
//! never under some 10 MB, the size of the borg that became the command.
//!
//! **On macOS** there is no cgroup. Both come from the job's processes, looked at once a second and when the command ends
//! (leaf/darwin.rs): the CPU time of those that are there and of the children they waited for, and the memory the system
//! charges each for. Nothing says how long the job waited for a CPU.
//!
//! Costs: a reading is O(1) and allocates nothing.

use std::collections::VecDeque;
use std::time::Duration;

use serde::{Deserialize, Serialize};

#[cfg(target_os = "linux")]
use super::leaf::Share;
use super::{Counters, platform, run};

#[cfg(test)]
mod tests;

/// Baseline: the time over which a job counts as busy: longer than one burst, short beside a build.
const WINDOW: Duration = Duration::from_secs(5);
/// Guard: the memory of all processes, and their names, are looked at no more often than this.
const LOOK: Duration = Duration::from_secs(1);
/// Derived: the readings of a window, one per tick, and those at both ends.
#[allow(clippy::cast_possible_truncation, reason = "a handful")]
const POINTS: usize = (WINDOW.as_millis() / run::TICK.as_millis()) as usize + 2;
/// Baseline: this much of its share in use, or a process waiting for a CPU this much of the time, holds a job
/// back. The values with which control.rs decides that a job wants more CPUs.
pub(super) const CLOSE_PCT: u128 = 85;
const WAITING_PCT: u128 = 10;

/// How the busiest time was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum CpuBy {
    /// From the cgroup, or on macOS from its processes, over about five seconds.
    Window,
    /// From the same, over a shorter run: up to the end of the command, or of what it left behind.
    Life,
    /// Over a run as short, without a cgroup: only processes that ended and were waited for.
    Reaped,
}

/// How the memory of the whole job was looked at. Whichever way, the peak is never below that of the largest
/// process, so for a tiny job it is the size of the borg that became the command.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum PeakBy {
    /// The kernel's own peak of the whole job.
    Cgroup,
    /// The largest sum over all processes, looked at once a second.
    Processes,
    /// Only the largest process: the whole job may have used more.
    Largest,
}

/// What kept the job from using more CPU, in the order of how sure it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Held {
    No,
    /// Its processes waited for a CPU, though the share was not used up: other work, or bursts.
    Pressure,
    /// It used about all of its share.
    Share,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Extent {
    /// The CPU time of the whole job from its start to its end.
    Whole,
    /// A part of the job or of its time was not seen, or a daemon outside may have done its work: it needed
    /// at least this much.
    Partial,
}

/// What a run used, as far as it was measured.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Usage {
    /// In thousandths of a CPU.
    pub busiest: Option<(u32, CpuBy)>,
    pub peak_mib: Option<(u64, PeakBy)>,
    pub held: Option<Held>,
    pub measured: Option<Extent>,
    /// One of its processes was seen to let a daemon outside do its work (daemon.rs).
    pub client: bool,
}

/// When a reading began and when it was done, since the job's start.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Span {
    pub begun: Duration,
    pub done: Duration,
}

#[derive(Clone, Copy, Debug)]
struct Point {
    at: Span,
    used_us: u64,
    waited_us: Option<u64>,
    /// The CPU time of the share up to here.
    share_us: u128,
}

#[derive(Debug)]
pub(super) struct Gauge {
    /// The newest reading that is a window old, and all since.
    points: VecDeque<Point>,
    busiest: Option<(u32, CpuBy)>,
    held: Option<Held>,
    /// The whole share so far, whether or not a counter could be read.
    share_us: u128,
    until: Duration,
    /// Some of the run is missing, or the last reading is.
    cut: bool,
    blind: bool,
    peak_bytes: Option<u64>,
    summed_bytes: Option<u64>,
    /// How much of its shared memory is there.
    #[cfg(target_os = "linux")]
    pub share: Share,
    looked: Option<Duration>,
    named: Option<Duration>,
    /// A process of the job let a daemon outside do its work.
    client: bool,
    /// When the command ended, if it left processes behind.
    ended: Option<Duration>,
}

impl Gauge {
    /// `baseline` is from after the job was placed: until the start its process only waits.
    pub fn start(baseline: &Counters) -> Self {
        let mut gauge = Self {
            points: VecDeque::with_capacity(POINTS),
            busiest: None,
            held: None,
            share_us: 0,
            until: Duration::ZERO,
            cut: baseline.cpu_usage_us.is_none(),
            blind: false,
            peak_bytes: None,
            summed_bytes: None,
            looked: None,
            #[cfg(target_os = "linux")]
            share: Share::default(),
            named: None,
            client: false,
            ended: None,
        };
        gauge.read(Span::default(), 0, baseline);
        gauge
    }

    /// Takes in one reading. The job held `cpus` since the last one.
    pub fn read(&mut self, at: Span, cpus: u32, counters: &Counters) {
        let passed = at.done.saturating_sub(self.until);
        self.share_us = self.share_us.saturating_add(passed.as_micros().saturating_mul(cpus.into()));
        self.until = at.done;
        self.peak_bytes = self.peak_bytes.max(counters.peak_bytes.filter(|&bytes| bytes > 0));
        self.blind = counters.cpu_usage_us.is_none();
        let Some(used_us) = counters.cpu_usage_us else { return };
        if self.points.back().is_some_and(|last| last.used_us > used_us) {
            self.points.clear();
            self.cut = true;
        }
        self.points.push_back(Point { at, used_us, waited_us: counters.cpu_some_us, share_us: self.share_us });
        while self.points.get(1).is_some_and(|next| at.done.saturating_sub(next.at.begun) >= WINDOW) {
            self.points.pop_front();
        }
        self.judge(CpuBy::Window);
    }

    /// Takes in a reading from when the command ended while processes it left behind go on.
    pub fn command_ended(&mut self, at: Span, cpus: u32, counters: &Counters) {
        self.read(at, cpus, counters);
        self.judge_life();
        self.ended = Some(at.done);
    }

    /// The whole run so far, if it has no window yet and nothing of it is missing.
    fn judge_life(&mut self) {
        if !self.cut && !matches!(self.busiest, Some((_, CpuBy::Window))) {
            self.judge(CpuBy::Life);
        }
    }

    /// The time from the first reading kept to the last: with `Window` only if it is one.
    fn judge(&mut self, by: CpuBy) {
        let (Some(first), Some(last)) = (self.points.front(), self.points.back()) else { return };
        let time = last.at.done.saturating_sub(first.at.begun);
        if by == CpuBy::Window && time < WINDOW {
            return;
        }
        let used = u128::from(last.used_us.saturating_sub(first.used_us));
        let Some(rate) = (used * 1000).checked_div(time.as_micros()) else { return };
        let rate = u32::try_from(rate).unwrap_or(u32::MAX);
        if self.busiest.is_none_or(|(most, _)| rate > most) {
            self.busiest = Some((rate, by));
        }
        let share = last.share_us.saturating_sub(first.share_us);
        let waited = last.waited_us.zip(first.waited_us).and_then(|(last, first)| last.checked_sub(first));
        let held = if used * 100 >= share * CLOSE_PCT {
            Some(Held::Share)
        } else {
            waited.map(|us| if u128::from(us) * 100 >= time.as_micros() * WAITING_PCT { Held::Pressure } else { Held::No })
        };
        self.held = self.held.max(held);
    }

    /// Whether the memory of all processes should be looked at now.
    pub fn wants_memory(&self, now: Duration) -> bool {
        self.peak_bytes.is_none() && self.looked.is_none_or(|last| now.saturating_sub(last) >= LOOK)
    }

    pub fn memory(&mut self, now: Duration, bytes: Option<u64>) {
        self.looked = Some(now);
        self.summed_bytes = self.summed_bytes.max(bytes);
    }

    /// Whether the names of all processes should be looked at now: until one of them says enough.
    #[cfg(any(test, target_os = "linux"))]
    pub fn wants_names(&self, now: Duration) -> bool {
        !self.client && self.named.is_none_or(|last| now.saturating_sub(last) >= LOOK)
    }

    pub fn names(&mut self, now: Duration, client: bool) {
        self.named = Some(now);
        self.client |= client;
    }

    /// What the run used, after its last reading. `inside` is whether all its work was in the
    /// cgroup, as far as Borg knows.
    pub fn finish(mut self, exit: &run::Exit, inside: bool) -> Usage {
        self.judge_life();
        let whole = inside && !self.client && !self.cut && !self.blind;
        let busiest = self.busiest.or_else(|| reaped(exit.cpu_ms?, self.ended.unwrap_or(Duration::from_millis(exit.wall_ms))));
        let measured = Some(if whole { Extent::Whole } else { Extent::Partial });
        Usage { busiest, peak_mib: self.peak(exit), held: self.held, measured, client: self.client }
    }

    fn peak(&self, exit: &run::Exit) -> Option<(u64, PeakBy)> {
        let by = match (self.peak_bytes, self.summed_bytes) {
            (Some(_), _) => PeakBy::Cgroup,
            (None, Some(_)) => PeakBy::Processes,
            (None, None) => PeakBy::Largest,
        };
        let seen = self.peak_bytes.max(self.summed_bytes).map(|bytes| bytes.div_ceil(platform::MIB));
        seen.max(exit.peak_mib).map(|mib| (mib, by))
    }
}

/// Without a cgroup only the total is known, which says how busy a job was only if it was short.
fn reaped(cpu_ms: u64, wall: Duration) -> Option<(u32, CpuBy)> {
    if wall >= WINDOW {
        return None;
    }
    let rate = (u128::from(cpu_ms) * 1_000_000).checked_div(wall.as_micros())?;
    Some((u32::try_from(rate).unwrap_or(u32::MAX), CpuBy::Reaped))
}

/// Ticks of a busy job on two CPUs, with everything a tick notes down.
pub(super) fn bench() -> impl FnMut() -> u64 {
    let mut counters = Counters { cpu_usage_us: Some(0), cpu_some_us: Some(0), ..Counters::default() };
    let mut gauge = Gauge::start(&counters);
    let mut now = Duration::ZERO;
    move || {
        now += run::TICK;
        counters.cpu_usage_us = counters.cpu_usage_us.map(|us| us + 900_000);
        gauge.read(Span { begun: now, done: now + Duration::from_micros(80) }, 2, &counters);
        if gauge.wants_memory(now) {
            gauge.memory(now, Some(platform::MIB));
        }
        gauge.busiest.map_or(0, |(rate, _)| rate.into())
    }
}
