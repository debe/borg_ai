//! Sums over finished jobs: of the range, by day, and by who ran them, where and what.
//!
//! A sum says over how many jobs it goes, since not every job has every number. Reserved CPU time is the share
//! times the time it was held, from the command's start to the share's return. It is known only of a job
//! that gave its share back itself, held the same CPUs all the time and never ran on idle ones without a share of its
//! own (lend.rs): the file does not say for how long it held more or fewer.
//!
//! Costs: O(jobs) with three look-ups each, and a sum per group and day while it runs.

use std::collections::HashMap;

use serde::Serialize;

use crate::clock::DAY_MS;
use crate::schedule::journal::{Name, Outcome, Record, Share, whereabouts};
use crate::stats;

/// Guard: the groups of a kind listed by name. Labels are free text, so there may be one per job.
pub(super) const GROUPS: usize = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub(super) struct Waited {
    /// The jobs whose wait is known.
    pub jobs: u64,
    pub ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub(super) struct CpuTime {
    /// The jobs of which both are known.
    pub jobs: u64,
    pub used_ms: u64,
    pub reserved_ms: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub(super) struct Totals {
    pub jobs: u64,
    /// The command itself ended with another exit code than 0.
    pub failed: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waited: Option<Waited>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cpu: Option<CpuTime>,
}

fn either<T>(a: Option<T>, b: Option<T>, sum: impl Fn(T, T) -> T) -> Option<T> {
    match (a, b) {
        (Some(a), Some(b)) => Some(sum(a, b)),
        (one, other) => one.or(other),
    }
}

impl Totals {
    pub fn of(job: &Record) -> Self {
        Self {
            jobs: 1,
            failed: u64::from(job.outcome == Outcome::Finished && job.exit.is_some_and(|code| code != 0)),
            waited: waited(job).map(|ms| Waited { jobs: 1, ms }),
            cpu: job.cpu_ms.zip(reserved(job)).map(|(used_ms, reserved_ms)| CpuTime { jobs: 1, used_ms, reserved_ms }),
        }
    }

    fn add(&mut self, other: Self) {
        self.jobs += other.jobs;
        self.failed += other.failed;
        self.waited = either(self.waited, other.waited, |a, b| Waited { jobs: a.jobs + b.jobs, ms: a.ms.saturating_add(b.ms) });
        self.cpu = either(self.cpu, other.cpu, |a, b| CpuTime {
            jobs: a.jobs + b.jobs,
            used_ms: a.used_ms.saturating_add(b.used_ms),
            reserved_ms: a.reserved_ms.saturating_add(b.reserved_ms),
        });
    }
}

/// Until the command started, or for a job that never got a share until it gave up. Of one that got its
/// share and could not start, nobody wrote down when its turn came.
fn waited(job: &Record) -> Option<u64> {
    let until = job.started_ms.or_else(|| job.share.is_none().then_some(job.ms))?;
    Some(until.saturating_sub(job.queued_ms?))
}

fn reserved(job: &Record) -> Option<u64> {
    if job.borrowed_ms.is_some() {
        return None;
    }
    let same = |share: &Share| job.largest.is_some_and(|most| most.cpu == share.cpu) && job.smallest.is_none_or(|least| least.cpu == share.cpu);
    let share = job.share.filter(same)?;
    let held = job.released_ms?.saturating_sub(job.started_ms?);
    Some(held.saturating_mul(share.cpu.into()))
}

/// Each day as `YYYY-MM-DD` with its sums.
fn days<S: serde::Serializer>(sums: &[(i64, Totals)], serializer: S) -> Result<S::Ok, S::Error> {
    #[derive(Serialize)]
    struct Day {
        day: String,
        #[serde(flatten)]
        totals: Totals,
    }
    serializer.collect_seq(sums.iter().map(|&(day, totals)| Day { day: stats::day(day.saturating_mul(DAY_MS)), totals }))
}

#[derive(Clone, Debug, Default, Serialize)]
pub(super) struct Sums {
    pub totals: Totals,
    /// In order. A day without jobs is left out.
    #[serde(serialize_with = "days")]
    pub days: Vec<(i64, Totals)>,
}

impl Sums {
    /// Jobs come nearly in order, so their day is mostly the last one added.
    fn add(&mut self, day: i64, totals: Totals) {
        self.totals.add(totals);
        match self.days.iter_mut().rev().find(|(known, _)| *known == day) {
            Some((_, sum)) => sum.add(totals),
            None => self.days.push((day, totals)),
        }
    }

    fn merge(&mut self, other: &Self) {
        other.days.iter().for_each(|&(day, totals)| self.add(day, totals));
    }

    fn sorted(mut self) -> Self {
        self.days.sort_unstable_by_key(|(day, _)| *day);
        self
    }
}

/// What a group's jobs have in common.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Key<'a> {
    /// The session of a drone that still shows. Two drones may be called the same.
    Drone(&'a str),
    /// The repo and the harness of drones that no longer do.
    Gone(Option<&'a str>, Option<&'a str>),
    Named(Option<&'a str>),
}

#[derive(Debug, Serialize)]
pub(super) struct Group {
    /// None for the jobs that have none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Of a drone that still shows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    #[serde(flatten)]
    pub sums: Sums,
}

/// The groups past [`GROUPS`], together.
#[derive(Debug, Serialize)]
pub(super) struct Rest {
    pub groups: usize,
    #[serde(flatten)]
    pub sums: Sums,
}

#[derive(Debug, Serialize)]
pub(super) struct Groups {
    /// Those with the most jobs first.
    pub top: Vec<Group>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rest: Option<Rest>,
}

impl Groups {
    fn of(sums: HashMap<Key<'_>, Sums>, labels: &HashMap<String, Name>) -> Self {
        let mut all: Vec<_> = sums.into_iter().collect();
        all.sort_unstable_by_key(|(key, sums)| (std::cmp::Reverse(sums.totals.jobs), *key));
        let tail = all.split_off(all.len().min(GROUPS));
        let rest = (!tail.is_empty()).then(|| {
            let mut sums = Sums::default();
            tail.iter().for_each(|(_, more)| sums.merge(more));
            Rest { groups: tail.len(), sums: sums.sorted() }
        });
        let group = |(key, sums): (Key<'_>, Sums)| {
            let (name, session) = match key {
                Key::Drone(session) => (labels.get(session).map(|name| name.as_str().to_owned()), Some(session.to_owned())),
                Key::Gone(repo, harness) => (whereabouts(repo, harness), None),
                Key::Named(name) => (name.map(str::to_owned), None),
            };
            Group { name, session, sums: sums.sorted() }
        };
        Self { top: all.into_iter().map(group).collect(), rest }
    }
}

/// The sums of a range, over every job in it.
#[derive(Debug, Serialize)]
pub(super) struct Report {
    #[serde(flatten)]
    pub all: Sums,
    pub by_drone: Groups,
    pub by_repo: Groups,
    /// By label, or by program for a job without one.
    pub by_job: Groups,
}

impl Report {
    pub fn of(jobs: &[&Record], labels: &HashMap<String, Name>, day: impl Fn(u64) -> i64) -> Self {
        let mut all = Sums::default();
        let (mut drones, mut repos, mut names) = (HashMap::new(), HashMap::new(), HashMap::new());
        for job in jobs {
            let (day, totals) = (day(job.ms), Totals::of(job));
            all.add(day, totals);
            let repo = Key::Named(job.repo.as_ref().map(Name::as_str));
            let name = Key::Named(job.label.as_ref().or(job.program.as_ref()).map(Name::as_str));
            for (sums, key) in [(&mut drones, whose(job, labels)), (&mut repos, repo), (&mut names, name)] {
                sums.entry(key).or_insert_with(Sums::default).add(day, totals);
            }
        }
        Self { all: all.sorted(), by_drone: Groups::of(drones, labels), by_repo: Groups::of(repos, labels), by_job: Groups::of(names, labels) }
    }
}

fn whose<'a>(job: &'a Record, labels: &HashMap<String, Name>) -> Key<'a> {
    match job.session.as_ref().map(Name::as_str) {
        Some(session) if labels.contains_key(session) => Key::Drone(session),
        _ => Key::Gone(job.repo.as_ref().map(Name::as_str), job.harness.as_ref().map(Name::as_str)),
    }
}
