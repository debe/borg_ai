//! The harness chooses a ready command; Borg holds its local grant from admission through group drain.
//! No daemon, collective state, shell interception or output capture is involved.

mod admit;
#[cfg(all(borg_scheduler_test, target_os = "linux"))]
mod barriers;
#[doc(hidden)]
pub mod bench;
mod cadence;
mod cli;
mod control;
mod history;
mod io;
mod job;
mod leaf;
mod model;
mod platform;
mod protocol;
mod queue;
mod reconcile;
mod resize;
mod run;
mod store;
mod types;
mod view;

use std::ffi::OsString;
use std::io::{self as sys, Write as _};

use admit::{Award, Lease, Request};
use cli::{Command, Spec};
use store::Store;
use types::{
    Backend, Capacity, Change, Counters, CpuSet, Demand, Forecast, Grant, Hints, IoForecast, LeafId, Limits, Mail, Observation, Outcome, Pending, Phase, Pool,
    Process, ProfileKey, Quality, Reason, Receipt, Row, Stability, Step, Strategy, Target,
};

/// The unfiltered text screen reads the same leases as status, never its slow I/O sample.
#[must_use]
pub fn top_lines() -> Vec<String> {
    /// Display: leave room for the collective and message rows even on a small terminal.
    const TOP_JOBS: usize = 3;
    let Ok(rows) = Store::open().and_then(|state| state.visible()) else { return vec!["LOCAL JOBS unavailable".into()] };
    if rows.is_empty() {
        return Vec::new();
    }
    let waiting = rows.iter().filter(|r| r.phase == Phase::Waiting).count();
    let mut lines = vec![format!("LOCAL JOBS  {} running  {waiting} waiting", rows.len() - waiting)];
    lines.extend(rows.iter().take(TOP_JOBS).map(view::line));
    if rows.len() > TOP_JOBS {
        lines.push(format!("+{} more", rows.len() - TOP_JOBS));
    }
    lines
}

fn report(text: std::fmt::Arguments<'_>) {
    // Diagnostics must not turn a successful child into a broken-pipe failure.
    let _ = writeln!(sys::stderr().lock(), "borg schedule: {text}");
}

fn limits() -> sys::Result<Limits> {
    limits_for(0, None)
}

fn limits_for(pid: u32, leaf: Option<&leaf::Leaf>) -> sys::Result<Limits> {
    let policy = crate::evolution::load().map_err(sys::Error::other)?;
    #[cfg(target_os = "linux")]
    if let Some(leaf) = leaf {
        return leaf.limits(&policy, pid);
    }
    #[cfg(target_os = "macos")]
    let _ = leaf;
    platform::limits(&policy, pid)
}

/// Command entry point. Called before the ordinary UTF-8 command table or its help scan.
#[must_use]
pub fn main(args: &[OsString]) -> i32 {
    if let Some((flag, rest)) = args.split_first()
        && flag == "--launch"
    {
        return run::launch(rest);
    }
    let command = match cli::parse(args) {
        None => {
            eprintln!("{}", cli::HELP);
            return 2;
        }
        Some(Command::Help) => {
            println!("{}", cli::HELP);
            return 0;
        }
        Some(command) => command,
    };
    dispatch(command).unwrap_or_else(|error| {
        report(format_args!("{error}"));
        run::cancelled().map_or(125, |signal| 128 + signal)
    })
}

fn dispatch(command: Command<'_>) -> sys::Result<i32> {
    if matches!(command, Command::Run(..)) && std::env::var_os("BORG_SCHEDULE_TICKET").is_some() {
        return Err(sys::Error::other("nested schedule run refused"));
    }
    let state = Store::open()?;
    match command {
        Command::Run(spec, seconds) => execute(&state, &spec, seconds),
        Command::Estimate(spec, json) => view::estimate(&state, &spec, json).map(|()| 0),
        Command::Status(json) => view::status(&state, json).map(|()| 0),
        Command::Resize(ticket, target, json) => Ok(resize::command(&state, ticket, target, json)),
        Command::Help => Ok(0),
    }
}

fn identity(spec: &Spec<'_>) -> sys::Result<ProfileKey> {
    let cwd = std::env::current_dir()?.canonicalize()?;
    Ok(model::profile_key(&cwd, spec.argv))
}

fn execute(store: &Store, spec: &Spec<'_>, seconds: u64) -> sys::Result<i32> {
    run::trap();
    let deadline = admit::deadline(seconds)?;
    // Refuse invalid configuration before even creating a state directory or a lock. Admission
    // checks it again alongside current machine limits inside the queue transaction.
    crate::evolution::load().map_err(sys::Error::other)?;
    let key = identity(spec)?;
    let request = Request { key: &key, hints: spec.hints, label: spec.label, deadline };
    let (lease, award, generation) = Lease::acquire(store, &request)?;
    let ticket = lease.ticket;
    let (status, sample) = job::execute(lease, &award, spec)?;
    if let Some(sample) = sample
        && let Err(e) = history::record_in_context(store, &key, generation, sample)
    {
        report(format_args!("J{ticket} could not record feedback: {e}"));
    }
    Ok(status)
}
