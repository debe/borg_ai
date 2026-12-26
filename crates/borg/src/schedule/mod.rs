//! The harness chooses a ready command; Borg holds its local grant from admission through group drain.
//! No daemon, collective state, shell interception or output capture is involved.

mod admit;
#[cfg(all(borg_scheduler_test, target_os = "linux"))]
mod barriers;
#[doc(hidden)]
pub mod bench;
mod board;
mod cadence;
mod claims;
mod cli;
mod control;
mod daemon;
mod describe;
mod gauge;
mod history;
mod io;
mod job;
mod journal;
mod kind;
mod late;
mod leaf;
mod lend;
mod model;
mod overview;
mod place;
mod platform;
mod protocol;
mod queue;
mod reconcile;
mod replay;
mod resize;
mod run;
mod seat;
mod sizing;
mod store;
mod turns;
mod types;
mod usage;
mod used;
mod view;

use std::ffi::OsString;
use std::io::{self as sys, Write as _};

use admit::{Award, Lease, Request};
use cli::{Command, Spec};
use history::Feedback;
use journal::Trail;
use late::Desk;
use place::PlaceError;
use store::Store;
use types::{
    Backend, Capacity, Change, Counters, CpuSet, Demand, Forecast, Grant, Hints, IoForecast, LeafId, Lend, Limits, Mail, Observation, Outcome, Pending, Phase,
    Pool, Process, ProfileKey, Quality, Reason, Receipt, Row, Stability, Step, Strategy, Target,
};

pub(crate) use board::{Board, Meter, board};
pub(crate) use journal::{Past, Recent};
pub use overview::{Monitor, Overview, Range, RangeError};
pub(crate) use used::Watch;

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
    if args == [late::FLAG] {
        return late::write();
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
    verdict(dispatch(command))
}

/// The exit code of a command, and on stderr why borg itself failed.
fn verdict(result: sys::Result<i32>) -> i32 {
    result.unwrap_or_else(|error| {
        report(format_args!("{error}"));
        run::cancelled().map_or(125, |signal| 128 + signal)
    })
}

fn dispatch(command: Command<'_>) -> sys::Result<i32> {
    let state = Store::open()?;
    match command {
        Command::Run(spec, seconds) => Ok(recorded(&state, &spec, seconds)),
        Command::Estimate(spec, json) => view::estimate(&state, &spec, json).map(|()| 0),
        Command::Status(json) => view::status(&state, json).map(|()| 0),
        Command::Resize(ticket, target, json) => Ok(resize::command(&state, ticket, target, json)),
        Command::Help => Ok(0),
    }
}

/// What a command's earlier runs are found by.
#[derive(Debug)]
struct Keys {
    command: ProfileKey,
    kind: Option<ProfileKey>,
}

/// Asked before the command runs: it may rename or remove the directory it was started in.
fn identity(spec: &Spec<'_>) -> sys::Result<Keys> {
    let cwd = std::env::current_dir()?.canonicalize()?;
    Ok(Keys { command: model::profile_key(&cwd, spec.argv), kind: kind::key(&cwd, spec.argv) })
}

/// Runs the command, then leaves how that went for the disk (late.rs), when its share is given back and its exit code
/// is settled.
fn recorded(store: &Store, spec: &Spec<'_>, seconds: u64) -> i32 {
    run::trap();
    let trail = Trail::begin();
    let mut taught = None;
    let result = execute(store, spec, seconds, &trail, &mut taught);
    let outcome = trail.outcome(result.as_ref().err());
    let code = verdict(result);
    if matches!(store.own(), Err(PlaceError::NotYours { .. })) {
        // The refusal said so, and nothing is kept in the folder of another user.
        return code;
    }
    let desk = Desk::open(store);
    if let Some((ticket, feedback)) = taught
        && let Err(e) = history::hand_over(store, &desk, &feedback)
    {
        report(format_args!("J{ticket} could not record feedback: {e}"));
    }
    usage::hand_over(store, &desk, spec, &trail, outcome);
    journal::hand_over(store, &desk, spec, &trail, outcome);
    late::wake(store);
    code
}

/// `taught` is what the job taught, by its ticket, for a command that ran.
fn execute<'t>(store: &Store, spec: &Spec<'_>, seconds: u64, trail: &'t Trail, taught: &mut Option<(u64, Feedback<'t>)>) -> sys::Result<i32> {
    if std::env::var_os("BORG_SCHEDULE_TICKET").is_some() {
        return Err(sys::Error::other("nested schedule run refused"));
    }
    let deadline = admit::deadline(seconds)?;
    // Refuse invalid configuration before even creating a state directory or a lock. Admission
    // checks it again alongside current machine limits inside the queue transaction.
    crate::evolution::load().map_err(sys::Error::other)?;
    let keys = trail.identified(identity(spec)?);
    let key = &keys.command;
    let may_borrow = !spec.no_borrow && lend::chosen() && lend::possible();
    let request = Request { key, kind: keys.kind.as_deref(), hints: spec.hints, label: spec.label, deadline, may_borrow };
    let (lease, award, generation) = Lease::acquire(store, &request, trail)?;
    let (status, sample) = started(&lease, award, spec, trail)?;
    *taught = sample.map(|sample| (lease.ticket(), Feedback { key: key.into(), origin: generation, sample }));
    Ok(status)
}

/// Runs the job, once more with a share of its own if it could not start on the idle CPUs of others.
fn started(lease: &Lease<'_>, mut award: Award, spec: &Spec<'_>, trail: &Trail) -> sys::Result<(i32, Option<Observation>)> {
    loop {
        trail.admitted();
        match job::execute(lease, award, spec, trail) {
            Err(e) if job::NotLent::is(&e) => {
                report(format_args!("J{} {e}; it waits for a share", lease.ticket()));
                award = lease.again(trail)?;
            }
            ended => return ended,
        }
    }
}
