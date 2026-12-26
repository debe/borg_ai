//! What sizing (sizing.rs) would have done to the memory of jobs that already ran. It reads a copy or the original of a
//! scheduler directory, writes nothing, and says only how many: no command, key, label or path.
//!
//! The jobs of one command are taken in order, and each is given what the production code decides from those
//! before it, as they would have looked with the shares that it gave them. `history.json` holds the last 32 runs
//! of each exact command but not its kind, and a peak
//! that on most machines is that of the largest process. `jobs.jsonl` holds the peak of the whole job, but not the
//! command: repository and program stand in for its kind. A job is in both files, so they are not added up.
//!
//! So this shows how much is reserved for nothing, and how often the rules go below a peak that was really there.

use std::collections::BTreeMap;
use std::fmt;
use std::io;
use std::path::Path;

use super::gauge::{Extent, PeakBy};
use super::history::History;
use super::journal::{Outcome, Share};
use super::protocol::{self, Sizing, Spent};
use super::sizing::{Ask, Size};
use super::usage::{Evidence, RUNS, Run};
use super::{Capacity, Demand, Forecast, Hints, Observation, Quality, Strategy, journal, turns};

/// One job that ran, with the share it had.
#[derive(Clone, Copy, Debug)]
pub(super) struct Job {
    pub run: Run,
    pub wall_ms: u64,
    pub policy: Strategy,
    pub capacity: Capacity,
    pub shared_daemon: bool,
}

#[derive(Debug, Default)]
struct Totals {
    jobs: u64,
    smaller: u64,
    unknown: u64,
    full_turns: u64,
    mib_ms: [u128; 2],
    /// Its peak was above its reservation, before and after.
    above: [u64; 2],
    /// Memory that was used beyond the reservation, over all jobs of `above`.
    beyond_mib: [u64; 2],
}

impl Totals {
    fn add(&mut self, &Job { ref run, wall_ms, .. }: &Job, size: &Size) {
        let ms = u128::from(wall_ms);
        self.jobs += 1;
        self.smaller += u64::from(size.given.memory_mib < run.given.memory_mib);
        self.unknown += u64::from(size.sizing == Sizing::Unknown);
        self.full_turns += u64::from(size.sizing == Sizing::Refresh);
        for (i, mib) in [run.given.memory_mib, size.given.memory_mib].into_iter().enumerate() {
            self.mib_ms[i] += u128::from(mib) * ms;
            let beyond = run.peak_mib.unwrap_or(0).saturating_sub(mib);
            self.above[i] += u64::from(beyond > 0);
            self.beyond_mib[i] += beyond;
        }
    }
}

impl fmt::Display for Totals {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Milliseconds.
        const HOUR: u128 = 3_600_000;
        let tenths = |ms: u128| format!("{}.{}", ms / HOUR, ms % HOUR * 10 / HOUR);
        let saved = |[before, after]: [u128; 2]| (before.saturating_sub(after) * 100).checked_div(before).unwrap_or(0);
        let [mib, less_mib] = self.mib_ms;
        writeln!(f, "  {} jobs: {} get less, {} too few runs, {} full turns", self.jobs, self.smaller, self.unknown, self.full_turns)?;
        writeln!(f, "  reserved GiB hours: {} before, {} after ({}% less)", tenths(mib / 1024), tenths(less_mib / 1024), saved(self.mib_ms))?;
        let ([above, more], [mib, more_mib]) = (self.above, self.beyond_mib);
        write!(f, "  peak above the reservation: {above} before ({mib} MiB in all), {more} after ({more_mib} MiB in all)")
    }
}

/// What the run would have left in `usage.json` with `given` instead.
fn seen(run: &Run, size: &Size) -> Run {
    Run { asked_mib: Some(size.asked().memory_mib), given: size.given.into(), ..*run }
}

/// `by_kind`: the jobs share a kind and nothing is known of their commands.
fn follow(jobs: &[Job], by_kind: bool, totals: &mut Totals) -> io::Result<()> {
    let (mut past, mut turn): (Vec<Run>, _) = (Vec::new(), Spent::default());
    for job in jobs {
        let runs = past.get(past.len().saturating_sub(RUNS)..).unwrap_or_default().to_vec();
        let evidence = if by_kind { Evidence { command: Vec::new(), kind: runs } } else { Evidence { command: runs, kind: Vec::new() } };
        let demand = Demand { cpu: job.run.given.cpu, memory_mib: job.run.given.memory_mib };
        let flags = Hints { cpu: Some(demand.cpu), memory_mib: Some(demand.memory_mib), ..Hints::default() };
        let hints = Hints { shared_daemon: job.shared_daemon, ..if job.policy == Strategy::Explicit { flags } else { Hints::default() } };
        let forecast = Forecast { demand, policy: job.policy, ..Forecast::default() };
        let ask = Ask { command: "", kind: None, hints, capacity: job.capacity, forecast, pressure_mib: 0 };
        let size = Size::decide(&ask, &evidence, |_, judged| protocol::size(judged, Some(turn)))?;
        turn = turns::next(turn, size.sizing);
        totals.add(job, &size);
        past.push(seen(&job.run, &size));
    }
    Ok(())
}

/// A row of history.json.
fn observed(sample: &Observation) -> Job {
    let run = Run {
        outcome: Outcome::Finished,
        exit: Some(sample.exit),
        asked_mib: None,
        given: sample.initial.into(),
        peak_mib: sample.peak_mib,
        peak_by: sample.peak_mib.map(|_| if sample.quality == Quality::Cgroup { PeakBy::Cgroup } else { PeakBy::Processes }),
        measured: Some(Extent::Whole),
        client: false,
        borrowed: false,
    };
    Job { run, wall_ms: sample.wall_ms, policy: sample.policy, capacity: sample.capacity, shared_daemon: sample.shared_daemon }
}

fn commands(path: &Path) -> io::Result<Vec<Vec<Job>>> {
    Ok(History::read(path)?.profiles().map(|profile| profile.samples().map(observed).collect()).collect())
}

fn kinds(path: &Path) -> io::Result<Vec<Vec<Job>>> {
    let bytes = std::fs::read(path)?;
    let mut kinds = BTreeMap::<_, Vec<Job>>::new();
    for line in bytes.split(|&b| b == b'\n').filter_map(journal::parse) {
        if let Some(((kind, run), wall_ms)) = line.ran().zip(line.took_ms()) {
            // The machine's size is not on record: at least what the job got.
            let Share { cpu, memory_mib } = run.given;
            let capacity = Capacity { cpu, memory_mib: memory_mib.max(run.peak_mib.unwrap_or(0).saturating_mul(2)), available_mib: None };
            let job = Job { run, wall_ms, policy: Strategy::Explicit, capacity, shared_daemon: run.measured != Some(Extent::Whole) };
            kinds.entry(kind).or_default().push(job);
        }
    }
    Ok(kinds.into_values().collect())
}

type Read = fn(&Path) -> io::Result<Vec<Vec<Job>>>;

/// The report over the scheduler directory `dir`.
pub(super) fn report(dir: &Path) -> io::Result<String> {
    let mut text = String::new();
    let files: [(&str, &str, bool, Read); 2] = [("history.json", "exact commands", false, commands), ("jobs.jsonl", "repository and program", true, kinds)];
    for (name, what, by_kind, read) in files {
        let groups = match read(&dir.join(name)) {
            Ok(groups) => groups,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                text.push_str(&format!("{name}: not there\n"));
                continue;
            }
            Err(e) => return Err(e),
        };
        let mut totals = Totals::default();
        for jobs in &groups {
            follow(jobs, by_kind, &mut totals)?;
        }
        text.push_str(&format!("{name}, {} groups by {what}\n{totals}\n", groups.len()));
    }
    Ok(text)
}

#[cfg(test)]
mod tests;
