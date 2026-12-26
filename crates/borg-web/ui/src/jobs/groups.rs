//! Finished jobs summed by who ran them, where and what: the server's sums, which cover every job of the
//! range, with those that ended since added. It sends none by harness: that one is summed from the loaded jobs.

use std::sync::Arc;

use serde::Deserialize;

use super::{Job, Past, State};

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
pub struct Waited {
    pub jobs: u64,
    pub ms: f64,
}

/// CPU time used and reserved, over the jobs of which both are known.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
pub struct CpuTime {
    pub jobs: u64,
    pub used_ms: f64,
    pub reserved_ms: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Totals {
    pub jobs: u64,
    pub failed: u64,
    pub waited: Option<Waited>,
    pub cpu: Option<CpuTime>,
}

/// A local day of the server's machine, `YYYY-MM-DD`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Day {
    pub day: String,
    pub jobs: u64,
    pub failed: u64,
    pub waited: Option<Waited>,
    pub cpu: Option<CpuTime>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Group {
    pub name: Option<String>,
    pub session: Option<String>,
    pub totals: Totals,
}

/// The groups the server does not name, together.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Rest {
    pub groups: usize,
    pub totals: Totals,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Groups {
    pub top: Vec<Group>,
    pub rest: Option<Rest>,
}

/// What jobs are grouped by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Drone,
    Harness,
    Repo,
    Job,
}

impl By {
    pub const ALL: [(By, &'static str); 4] = [(By::Drone, "drone"), (By::Harness, "harness"), (By::Repo, "repository"), (By::Job, "job")];

    /// What tells a group from another: two drones may be called the same. Empty for a job without one.
    pub fn key(self, job: &Job) -> String {
        match self {
            By::Drone => drone_key(job),
            By::Harness => job.harness.clone().unwrap_or_default(),
            By::Repo => job.repo.clone().unwrap_or_default(),
            By::Job => job.label.as_ref().or(job.program.as_ref()).cloned().unwrap_or_default(),
        }
    }

    pub fn name(self, job: &Job) -> String {
        match self {
            By::Drone => job.who(),
            _ => self.named(&self.key(job)),
        }
    }

    fn named(self, key: &str) -> String {
        let none = match self {
            By::Drone => "no drone known",
            By::Harness => "no harness known",
            By::Repo => "no repository",
            By::Job => "command unknown",
        };
        if key.is_empty() { none.to_owned() } else { key.to_owned() }
    }
}

/// The session of a drone that still shows, else its repository and harness.
pub fn drone_key(job: &Job) -> String {
    match (&job.drone, &job.session) {
        (Some(_), Some(session)) => session.clone(),
        _ => job.whereabouts().unwrap_or_default(),
    }
}

/// Tells a drone that still shows from the sessions of its repository and harness that no longer do: the two
/// can have one name. `names` gives the key and the name of each entry.
pub fn tell_apart<'a>(names: impl Iterator<Item = (&'a str, &'a mut String)>) {
    let mut all: Vec<_> = names.collect();
    let others: Vec<usize> =
        (0..all.len()).filter(|at| all[*at].0 == *all[*at].1 && all.iter().filter(|(_, name)| **name == *all[*at].1).count() > 1).collect();
    for at in others {
        all[at].1.push_str(" · other sessions");
    }
}

/// One group with its sums.
#[derive(Clone, Debug, PartialEq)]
pub struct Slice {
    pub key: String,
    pub name: String,
    pub totals: Totals,
}

impl Totals {
    fn of(job: &Job) -> Self {
        let waited = job.waited(0.0).map(|ms| Waited { jobs: 1, ms });
        // As the server counts: only a job that always held the same CPUs, and gave them back itself.
        let held = job.released.zip(job.started).filter(|_| job.steady);
        let reserved = held.zip(job.share).map(|((end, start), share)| (end - start).max(0.0) * f64::from(share.cpu));
        let cpu = job.cpu_ms.zip(reserved).map(|(used_ms, reserved_ms)| CpuTime { jobs: 1, used_ms, reserved_ms });
        Totals { jobs: 1, failed: u64::from(job.state == State::Failed), waited, cpu }
    }

    pub fn add(&mut self, other: &Totals) {
        self.jobs += other.jobs;
        self.failed += other.failed;
        self.waited = either(self.waited, other.waited, |a, b| Waited { jobs: a.jobs + b.jobs, ms: a.ms + b.ms });
        self.cpu =
            either(self.cpu, other.cpu, |a, b| CpuTime { jobs: a.jobs + b.jobs, used_ms: a.used_ms + b.used_ms, reserved_ms: a.reserved_ms + b.reserved_ms });
    }

    pub fn reserved_ms(&self) -> f64 {
        self.cpu.map_or(0.0, |cpu| cpu.reserved_ms)
    }

    /// The part of the reserved CPU time that was used.
    pub fn use_share(&self) -> Option<f64> {
        self.cpu.filter(|cpu| cpu.reserved_ms > 0.0).map(|cpu| cpu.used_ms / cpu.reserved_ms)
    }

    pub fn mean_wait(&self) -> Option<f64> {
        self.waited.filter(|waited| waited.jobs > 0).map(|waited| waited.ms / waited.jobs as f64)
    }
}

fn either<T>(a: Option<T>, b: Option<T>, sum: impl Fn(T, T) -> T) -> Option<T> {
    match (a, b) {
        (Some(a), Some(b)) => Some(sum(a, b)),
        (one, other) => one.or(other),
    }
}

impl Past {
    /// The sums of the range with the jobs that ended since.
    pub fn sums(&self) -> Totals {
        let mut all = self.totals;
        self.fresh.iter().for_each(|job| all.add(&Totals::of(job)));
        all
    }
}

fn put<'a>(slices: &mut Vec<Slice>, by: By, jobs: impl IntoIterator<Item = &'a Arc<Job>>) {
    for job in jobs {
        let key = by.key(job);
        match slices.iter_mut().find(|slice| slice.key == key) {
            Some(slice) => slice.totals.add(&Totals::of(job)),
            None => slices.push(Slice { name: by.name(job), key, totals: Totals::of(job) }),
        }
    }
}

/// The groups of the range, the most CPU time first, and those the server only counted.
pub fn slices(past: &Past, by: By) -> (Vec<Slice>, Option<Rest>) {
    let known = match by {
        By::Drone => Some(&past.by_drone),
        By::Repo => Some(&past.by_repo),
        By::Job => Some(&past.by_job),
        By::Harness => None,
    };
    let slice = |group: &Group| {
        let name = group.name.clone().unwrap_or_default();
        Slice { key: group.session.clone().unwrap_or_else(|| name.clone()), name: by.named(&name), totals: group.totals }
    };
    let mut all: Vec<Slice> = known.into_iter().flat_map(|groups| &groups.top).map(slice).collect();
    put(&mut all, by, &past.fresh);
    if known.is_none() {
        put(&mut all, by, &past.jobs);
    }
    all.sort_by(|a, b| {
        b.totals.reserved_ms().total_cmp(&a.totals.reserved_ms()).then_with(|| b.totals.jobs.cmp(&a.totals.jobs)).then_with(|| a.key.cmp(&b.key))
    });
    tell_apart(all.iter_mut().map(|slice| (slice.key.as_str(), &mut slice.name)));
    (all, known.and_then(|groups| groups.rest))
}

/// Which finished jobs are listed.
#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    Group {
        by: By,
        key: String,
        name: String,
    },
    /// Those of none of these groups.
    Rest {
        by: By,
        named: Vec<String>,
    },
}

impl Pick {
    pub fn holds(&self, job: &Job) -> bool {
        match self {
            Pick::Group { by, key, .. } => by.key(job) == *key,
            Pick::Rest { by, named } => !named.contains(&by.key(job)),
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Pick::Group { name, .. } => name,
            Pick::Rest { .. } => "the other groups",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{finished, ran};
    use super::*;

    fn past() -> Past {
        let group = |name: Option<&str>, session: Option<&str>, jobs, reserved_ms| Group {
            name: name.map(str::to_owned),
            session: session.map(str::to_owned),
            totals: Totals { jobs, cpu: Some(CpuTime { jobs, used_ms: 1.0, reserved_ms }), ..Totals::default() },
        };
        Past {
            totals: Totals { jobs: 5, ..Totals::default() },
            by_drone: Groups {
                top: vec![group(Some("shop · claude"), None, 3, 10.0), group(Some("api · codex"), Some("s-9"), 1, 500.0), group(None, None, 1, 0.0)],
                rest: Some(Rest { groups: 7, ..Rest::default() }),
            },
            jobs: vec![Arc::new(ran(1, 0, 100, 2, 50)), Arc::new(finished(r#"{"ms":5,"harness":"codex","outcome":"refused"}"#))],
            ..Past::default()
        }
    }

    #[test]
    fn groups_are_the_servers_and_take_the_fresh_jobs() {
        let mut past = past();
        past.fresh = vec![Arc::new(ran(2, 1000, 2000, 4, 1000))];
        let (all, rest) = slices(&past, By::Drone);
        let seen: Vec<_> = all.iter().map(|s| (s.key.as_str(), s.name.as_str(), s.totals.jobs, s.totals.reserved_ms())).collect();
        assert_eq!(seen, [("shop · claude", "shop · claude", 4, 4010.0), ("s-9", "api · codex", 1, 500.0), ("", "no drone known", 1, 0.0)]);
        assert_eq!((rest.map(|r| r.groups), past.sums().jobs), (Some(7), 6));
    }

    /// The server sums none by harness.
    #[test]
    fn a_harness_is_summed_from_the_loaded_jobs() {
        let (all, rest) = slices(&past(), By::Harness);
        let seen: Vec<_> = all.iter().map(|s| (s.name.as_str(), s.totals.jobs, s.totals.use_share())).collect();
        assert_eq!((seen, rest), (vec![("claude", 1, Some(0.25)), ("codex", 1, None)], None));
    }

    /// As the server: a job whose share changed has no known reserved time, a refused one none either.
    #[test]
    fn a_sum_leaves_out_what_is_not_known() {
        let cpu = |largest: &str| {
            Totals::of(&finished(&format!(r#"{{"ms":100,"started_ms":0,"released_ms":100,"share":{{"cpu":2,"memory_mib":1000}},"cpu_ms":50{largest}}}"#))).cpu
        };
        assert_eq!(cpu(r#","largest":{"cpu":4,"memory_mib":1000}"#), None);
        assert_eq!(cpu(""), None, "whether it changed is not on record");
        assert_eq!(cpu(r#","largest":{"cpu":2,"memory_mib":3000}"#), Some(CpuTime { jobs: 1, used_ms: 50.0, reserved_ms: 200.0 }), "only its memory grew");
        let never = finished(r#"{"ms":900,"queued_ms":100,"outcome":"timed_out"}"#);
        assert_eq!((Totals::of(&never).waited, Totals::of(&never).mean_wait()), (Some(Waited { jobs: 1, ms: 800.0 }), Some(800.0)));
    }

    #[test]
    fn a_pick_lists_the_jobs_of_its_group_and_the_rest_the_others() {
        let job = ran(1, 0, 100, 2, 50);
        let pick = |key: &str| Pick::Group { by: By::Job, key: key.into(), name: key.into() };
        assert!(pick("unit").holds(&job) && !pick("cargo").holds(&job), "the label names it, not the program");
        assert!(Pick::Rest { by: By::Repo, named: vec!["api".into()] }.holds(&job));
        assert!(!Pick::Rest { by: By::Repo, named: vec!["shop".into()] }.holds(&job));
    }

    #[test]
    fn a_drone_and_older_sessions_of_one_name_are_told_apart() {
        let mut all = [("s-1", "docs · claude".to_owned()), ("docs · claude", "docs · claude".to_owned()), ("api · codex", "api · codex".to_owned())];
        tell_apart(all.iter_mut().map(|(key, name)| (*key, name)));
        assert_eq!(all.map(|(_, name)| name), ["docs · claude", "docs · claude · other sessions", "api · codex"]);
    }
}
