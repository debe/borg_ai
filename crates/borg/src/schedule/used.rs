//! What the scheduler's jobs use right now, for the views: read from each job's cgroup by whoever looks, so
//! nothing is written for it. CPU is the time counted since the look before, divided by the time between
//! them; without an earlier look it is not known. A job that started since then has used all of its CPU time
//! since then. Memory needs one look: the cgroup's own count where the memory controller is there, else the
//! resident memory of all its processes, as gauge.rs counts it. On macOS both are asked of each process of the job
//! (leaf/darwin.rs).
//!
//! What cannot be read is absent, never 0, and leaves the total absent too: a sum without it would look small.
//!
//! Costs: per job a walk to its cgroup and one or two small reads, without the memory controller also one per
//! process of the job, and at most 2% of the time for its shared memory (`Share`). On macOS per job a list of the
//! machine's processes, well under a millisecond.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde::Serialize;

use super::leaf::Sight;
use super::{Row, Store, platform};

/// Method: the shortest time that says how busy a job is: many times the scheduler tick of any kernel.
const LEAST: Duration = Duration::from_millis(200);
/// Display: an average over more than this is not "now".
const LONGEST: Duration = Duration::from_secs(60);

/// What is used at the moment: thousandths of a CPU, and MiB.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub(super) struct Used {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cpu_milli: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_mib: Option<u64>,
}

/// By ticket the jobs whose command was started, and all of them together.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Now {
    pub jobs: BTreeMap<u64, Used>,
    pub total: Used,
}

/// The CPU time a job had used at one time.
#[derive(Clone, Copy, Debug)]
struct Reading {
    begun: Instant,
    done: Instant,
    used_us: u64,
}

struct Look {
    begun: Instant,
    /// None for a job that could not be read.
    jobs: BTreeMap<u64, Option<Reading>>,
    /// What this look showed.
    rates: BTreeMap<u64, Option<u32>>,
}

/// The last look, for a view that looks again.
#[derive(Default)]
pub(crate) struct Watch {
    last: Option<Look>,
    /// By ticket, what the last look left for this one.
    sights: BTreeMap<u64, Sight>,
}

impl Watch {
    /// With a first look taken now.
    pub fn begun() -> Self {
        let (mut watch, begun) = (Self::default(), Instant::now());
        if let Ok(rows) = Store::open().and_then(|store| store.visible()) {
            watch.look(begun, &rows);
        }
        watch
    }

    /// Waits until a second look can tell how busy the jobs are. No wait if there is nothing to tell.
    pub fn settle(&self) {
        if let Some(look) = &self.last
            && look.jobs.values().any(Option::is_some)
        {
            std::thread::sleep(LEAST.saturating_sub(look.begun.elapsed()));
        }
    }

    /// What the jobs of `rows` use now. `begun` is from before the rows were read.
    pub(super) fn look(&mut self, begun: Instant, rows: &[Row]) -> Now {
        let started = rows.iter().filter(|row| row.child.is_some());
        let seen: Vec<_> = started.map(|row| (row.ticket, read(row, self.sights.entry(row.ticket).or_default()))).collect();
        self.sights.retain(|ticket, _| seen.iter().any(|(there, _)| there == ticket));
        let rates = self.compare(begun, seen.iter().map(|&(ticket, (reading, _))| (ticket, reading)).collect());
        let jobs = seen.iter().map(|&(ticket, (_, memory_mib))| (ticket, Used { cpu_milli: rates.get(&ticket).copied().flatten(), memory_mib })).collect();
        Now { total: total(&jobs), jobs }
    }

    /// Keeps the older look if it is too fresh to compare with: many viewers may share this one.
    fn compare(&mut self, begun: Instant, jobs: BTreeMap<u64, Option<Reading>>) -> BTreeMap<u64, Option<u32>> {
        let age = |look: &Look| begun.saturating_duration_since(look.begun);
        let before = self.last.take_if(|look| age(look) >= LEAST);
        if let Some(fresh) = &self.last {
            return fresh.rates.clone();
        }
        let before = before.filter(|look| age(look) <= LONGEST);
        let rates = jobs.iter().map(|(&ticket, &now)| (ticket, before.as_ref().zip(now).and_then(|(before, now)| rate(before, ticket, now)))).collect();
        self.last = Some(Look { begun, jobs, rates });
        self.last.as_ref().map(|look| look.rates.clone()).unwrap_or_default()
    }
}

fn rate(before: &Look, ticket: u64, now: Reading) -> Option<u32> {
    let (since, used_us) = match before.jobs.get(&ticket) {
        Some(earlier) => earlier.map(|earlier| (earlier.begun, earlier.used_us))?,
        None => (before.begun, 0),
    };
    let time = now.done.saturating_duration_since(since).as_micros();
    let used = now.used_us.checked_sub(used_us)?;
    u32::try_from((u128::from(used) * 1000).checked_div(time)?).ok()
}

fn read(row: &Row, sight: &mut Sight) -> (Option<Reading>, Option<u64>) {
    let Some(look) = sight.look(row) else { return (None, None) };
    let reading = look.cpu_used_us.map(|used_us| Reading { begun: look.begun, done: look.done, used_us });
    (reading, look.memory_bytes.map(|bytes| bytes.div_ceil(platform::MIB)))
}

fn total(jobs: &BTreeMap<u64, Used>) -> Used {
    Used {
        cpu_milli: jobs.values().try_fold(0_u32, |sum, job| sum.checked_add(job.cpu_milli?)),
        memory_mib: jobs.values().try_fold(0_u64, |sum, job| sum.checked_add(job.memory_mib?)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schedule::Phase;

    const JOB: u64 = 7;

    fn reading(at: Instant, used_ms: u64) -> Option<Reading> {
        Some(Reading { begun: at, done: at, used_us: used_ms * 1000 })
    }

    fn looks(looks: &[(u64, Option<u64>)]) -> Vec<Option<u32>> {
        let (mut watch, start) = (Watch::default(), Instant::now());
        let look = |&(ms, used): &(u64, Option<u64>)| {
            let at = start + Duration::from_millis(ms);
            watch.compare(at, BTreeMap::from([(JOB, used.and_then(|used| reading(at, used)))])).get(&JOB).copied().flatten()
        };
        looks.iter().map(look).collect()
    }

    #[test]
    fn cpu_is_what_was_used_between_two_looks() {
        assert_eq!(looks(&[(0, Some(9000)), (1000, Some(10_500)), (3000, Some(10_500))]), [None, Some(1500), Some(0)]);
        assert_eq!(looks(&[(0, Some(9000)), (1000, Some(10)), (2000, Some(1010))]), [None, None, Some(1000)], "a counter that went back");
        assert_eq!(looks(&[(0, Some(0)), (1000, None), (2000, Some(5000)), (3000, Some(5500))]), [None, None, None, Some(500)], "not read in between");
    }

    #[test]
    fn a_look_right_after_another_repeats_it_and_one_long_after_starts_again() {
        let shown = looks(&[(0, Some(0)), (1000, Some(1000)), (1199, Some(9000)), (1200, Some(1400)), (61_200, Some(61_400)), (121_201, Some(99_000))]);
        assert_eq!(shown, [None, Some(1000), Some(1000), Some(2000), Some(1000), None]);
    }

    #[test]
    fn a_job_that_is_new_used_all_of_its_time_since_the_look_before() {
        let (mut watch, start) = (Watch::default(), Instant::now());
        assert!(watch.compare(start, BTreeMap::new()).is_empty());
        let later = start + Duration::from_secs(2);
        assert_eq!(watch.compare(later, BTreeMap::from([(JOB, reading(later, 1000))])), BTreeMap::from([(JOB, Some(500))]));
    }

    #[test]
    fn a_job_nobody_can_read_leaves_the_total_unknown() {
        let used = |cpu_milli, memory_mib| Used { cpu_milli, memory_mib };
        let of = |jobs: &[Used]| total(&(1..).zip(jobs.iter().copied()).collect());
        assert_eq!(of(&[used(Some(1500), Some(10)), used(Some(200), Some(5))]), used(Some(1700), Some(15)));
        assert_eq!(of(&[used(Some(1500), Some(10)), used(None, Some(5))]), used(None, Some(15)));
        assert_eq!(of(&[]), used(Some(0), Some(0)), "no job uses nothing, and that is known");
        let me = crate::schedule::Process::current().unwrap();
        let rows = [
            Row { ticket: 1, phase: Phase::Running, child: Some(me), ..Row::default() },
            Row { ticket: 2, phase: Phase::Starting, ..Row::default() },
            Row { ticket: 3, ..Row::default() },
        ];
        let now = Watch::default().look(Instant::now(), &rows);
        assert_eq!(now.jobs.keys().collect::<Vec<_>>(), [&1], "one that has not started counts for nothing");
        // On macOS this process can be looked at as well as any.
        let seen = Used { cpu_milli: None, memory_mib: now.jobs[&1].memory_mib.filter(|_| cfg!(target_os = "macos")) };
        assert_eq!((now.jobs[&1], now.total, seen.memory_mib.is_some()), (seen, seen, cfg!(target_os = "macos")), "without a cgroup");
    }
}
