//! A scheduler's files in a home of their own, for benches and for the tests of the page's crate, which can
//! reach neither the queue's format nor a process's start time.

use std::io;
use std::path::Path;

use super::{Monitor, Range};
use crate::procs;
use crate::schedule::journal::bench::Files;
use crate::schedule::{Demand, Phase, Process, Row, Store, journal, store};

/// A job of the process `pid`, which stands for its `borg schedule run` and its command.
pub struct Job<'a> {
    pub pid: u32,
    pub label: Option<&'a str>,
    pub running: bool,
}

/// Makes `jobs` the queue in `home`, with tickets from 1 on. A running one holds one CPU and 16 MiB.
///
/// # Errors
/// A process is gone, or the queue cannot be written.
pub fn queue(home: &Path, jobs: &[Job<'_>]) -> io::Result<()> {
    let rows = (0..).zip(jobs).map(|(cpu, job)| row(cpu, job)).collect::<io::Result<_>>()?;
    Store::of(home)?.fill(rows)
}

fn row(cpu: u32, job: &Job<'_>) -> io::Result<Row> {
    let (_, _, birth) = procs::stat(job.pid).ok_or_else(|| io::Error::other("no such process"))?;
    let process = Process { pid: job.pid, birth };
    let allowed = [cpu].into_iter().collect();
    let mut row = Row {
        ticket: u64::from(cpu) + 1,
        owner: process,
        profile: "0".repeat(64),
        label: job.label.map(str::to_owned),
        allowed,
        request: Demand { cpu: 1, memory_mib: 16 },
        deadline: u64::MAX,
        ..Row::default()
    };
    if job.running {
        row.phase = Phase::Running;
        row.child = Some(process);
        row.grant(allowed);
    }
    Ok(row)
}

/// The finished jobs of a busy month in `home`: 9,000 lines, up to now.
///
/// # Errors
/// They cannot be written.
pub fn month(home: &Path) -> io::Result<()> {
    let state = store::directory_in(home);
    std::fs::create_dir_all(&state)?;
    journal::bench::fill(&store::journal(&state)).map(|_| ())
}

/// Every job is this very process: what a look reads of it is as much as of a job of its own.
pub(in crate::schedule) fn bench(jobs: usize, first: bool) -> io::Result<impl FnMut() -> u64> {
    let home = Files(std::env::temp_dir().join(format!("borg-bench-overview-{jobs}-{first}-{}", std::process::id())));
    month(&home.0)?;
    let pid = std::process::id();
    queue(&home.0, &(0..jobs).map(|i| Job { pid, label: Some("integration"), running: i % 2 == 0 }).collect::<Vec<_>>())?;
    let to = journal::wall_ms()? + 1;
    let range = Range::new(to - journal::KEEP_MS, to).map_err(io::Error::other)?;
    let fresh = move |home: &Files| Monitor::new(Some(home.0.clone()));
    let mut monitor = fresh(&home);
    Ok(move || {
        if first {
            monitor = fresh(&home);
        }
        serde_json::to_vec(&monitor.overview(range, &[])).map_or(0, |json| json.len() as u64)
    })
}
