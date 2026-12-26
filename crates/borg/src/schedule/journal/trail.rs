//! What happens to one run, noted as it happens. Every way out of a run passes parts of it by, so each part
//! is set where it becomes true and stays unknown otherwise. Setting one costs a clock read at most.

use std::borrow::Cow;
use std::cell::{Cell, OnceCell};
use std::io;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use super::{Line, Text, VERSION, platform, program, repo, session};
use crate::schedule::describe::{self, Caller};
use crate::schedule::gauge::Usage;
use crate::schedule::usage::Run;
use crate::schedule::{Demand, Keys, Spec, run};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(in crate::schedule) enum Outcome {
    /// The command ran and ended by itself, with any exit code. Without one, borg lost it.
    Finished,
    /// A stop signal reached borg before the command ended.
    Cancelled,
    /// Borg did not start it.
    Refused,
    /// No capacity within `--wait-seconds`.
    TimedOut,
    /// Its turn came, but the program could not be executed.
    NotStarted,
}

/// How the launch and the command ended, when borg saw it.
#[derive(Clone, Copy, Debug)]
pub(in crate::schedule) struct Ending {
    pub status: i32,
    pub launched: bool,
    pub cancelled: bool,
    pub cpu_ms: Option<u64>,
    pub usage: Usage,
}

/// Times are on the clock since boot, which no one sets, and become wall clock times all at once: a clock
/// step during the job changes neither their order nor their distance.
#[derive(Debug, Default)]
pub(in crate::schedule) struct Trail {
    caller: Option<Caller>,
    asked: Option<u64>,
    /// Both from before the command ran: it may rename or remove the directory it was started in.
    repo: Option<String>,
    keys: OnceCell<Keys>,
    ticket: Cell<Option<u64>>,
    admitted: Cell<bool>,
    requested: Cell<Option<Demand>>,
    share: Cell<Option<Demand>>,
    largest: Cell<Option<Demand>>,
    smallest: Cell<Option<Demand>>,
    started: Cell<Option<u64>>,
    ended: Cell<Option<u64>>,
    freed: OnceLock<u64>,
    stopped: Cell<bool>,
    ending: Cell<Option<Ending>>,
    borrowed_ms: Cell<Option<u64>>,
}

impl Trail {
    /// Before the job queues: a shell that called borg in the background may soon be gone, and with it the
    /// ancestors that tell nested harnesses apart.
    pub fn begin() -> Self {
        let repo = std::env::current_dir().ok().and_then(|dir| repo(&dir));
        Self { caller: describe::own(), asked: now(), repo, ..Self::default() }
    }

    /// The keys of this run's command, as it was started.
    pub fn identified(&self, keys: Keys) -> &Keys {
        self.keys.get_or_init(|| keys)
    }

    pub fn keys(&self) -> Option<&Keys> {
        self.keys.get()
    }

    pub fn queued(&self, ticket: u64, asked: Demand) {
        self.ticket.set(Some(ticket));
        self.requested.set(Some(asked));
    }

    pub fn granted(&self, share: Demand) {
        self.share.set(Some(share));
        self.largest.set(Some(share));
        self.smallest.set(Some(share));
    }

    /// The wait is over: what fails from here on is no timeout.
    pub fn admitted(&self) {
        self.admitted.set(true);
    }

    /// It could not start on idle CPUs of others and waits for a share. What it was given is no longer true.
    pub fn waits_again(&self) {
        self.admitted.set(false);
        self.share.set(None);
        self.largest.set(None);
        self.smallest.set(None);
    }

    pub fn resized(&self, share: Demand) {
        self.largest.set(self.largest.get().map(|most| most.max(share)));
        self.smallest.set(self.smallest.get().map(|least| Demand { cpu: least.cpu.min(share.cpu), memory_mib: least.memory_mib.min(share.memory_mib) }));
    }

    pub fn launched(&self) {
        self.started.set(now());
    }

    pub fn exited(&self, stopped: bool) {
        self.ended.set(now());
        self.stopped.set(stopped);
    }

    pub fn ending(&self, ending: Ending) {
        self.ending.set(Some(ending));
    }

    /// It ran `ms` on idle CPUs of others until it got a share of its own or ended.
    pub fn borrowed(&self, ms: u64) {
        self.borrowed_ms.set(Some(ms));
    }

    /// For the lease to note when it gave the job's place in the queue back itself.
    pub fn freed(&self) -> &OnceLock<u64> {
        &self.freed
    }

    pub fn outcome(&self, failure: Option<&io::Error>) -> Outcome {
        if let Some(end) = self.ending.get() {
            return match (end.launched, end.launched && self.stopped.get() || !end.launched && end.cancelled) {
                (_, true) => Outcome::Cancelled,
                (true, false) => Outcome::Finished,
                (false, false) => Outcome::NotStarted,
            };
        }
        if run::cancelled().is_some() {
            return Outcome::Cancelled;
        }
        if self.started.get().is_some() {
            return Outcome::Finished;
        }
        let late = failure.is_some_and(|e| e.kind() == io::ErrorKind::TimedOut);
        if late && !self.admitted.get() { Outcome::TimedOut } else { Outcome::Refused }
    }

    pub(super) fn line<'a>(&'a self, spec: &Spec<'a>, outcome: Outcome, wall: u64) -> Line<'a> {
        let clock = now();
        let at = |time: Option<u64>| Some(wall.saturating_sub(clock?.saturating_sub(time?)));
        let ending = self.ending.get();
        let used = ending.map(|e| e.usage).unwrap_or_default();
        // A launch that ended before the program ran has a start and an end, but not the command's.
        let ran = self.started.get().is_some() && ending.is_none_or(|e| e.launched);
        let exit = ending.filter(|e| e.launched || outcome == Outcome::NotStarted).map(|e| e.status);
        let owned = |text: String| Text(Cow::Owned(text));
        let caller = self.caller.as_ref().and_then(|(id, harness)| Some((session(id)?, *harness)));
        Line {
            v: VERSION,
            ms: wall,
            ticket: self.ticket.get(),
            session: caller.map(|(id, _)| Text(id.into())),
            harness: caller.map(|(_, harness)| Text(harness.into())),
            repo: self.repo.as_deref().map(|name| Text(name.into())),
            label: spec.label.map(|label| Text(label.into())),
            program: spec.argv.first().and_then(|word| program(word, ending.is_some_and(|e| e.launched))).map(owned),
            queued_ms: at(self.asked),
            started_ms: at(self.started.get()).filter(|_| ran),
            ended_ms: at(self.ended.get()).filter(|_| ran),
            released_ms: at(self.freed.get().copied()).filter(|_| self.share.get().is_some()),
            asked: self.requested.get().map(Into::into),
            share: self.share.get().map(Into::into),
            largest: self.largest.get().map(Into::into),
            smallest: self.smallest.get().filter(|_| self.smallest.get() != self.share.get()).map(Into::into),
            cpu_ms: ending.and_then(|e| e.cpu_ms),
            busiest_milli: used.busiest.map(|(milli, _)| milli),
            busiest_by: used.busiest.map(|(_, by)| by),
            peak_mib: used.peak_mib.map(|(mib, _)| mib),
            peak_by: used.peak_mib.map(|(_, by)| by),
            held_back: used.held,
            measured: used.measured,
            borrowed_ms: self.borrowed_ms.get().filter(|_| ran),
            exit,
            outcome,
        }
    }

    /// What to keep for the next run of the command: None if this one did not run, or nobody saw how it ended.
    pub fn run(&self, spec: &Spec<'_>, outcome: Outcome) -> Option<Run> {
        let ending = self.ending.get().filter(|e| e.launched)?;
        let given = self.share.get()?;
        let other = self.requested.get().filter(|&asked| asked != given);
        let Usage { peak_mib, measured, client, .. } = ending.usage;
        Some(Run {
            outcome,
            exit: Some(ending.status),
            asked_mib: spec.hints.memory_mib.or(other.map(|asked| asked.memory_mib)),
            given: given.into(),
            peak_mib: peak_mib.map(|(mib, _)| mib),
            peak_by: peak_mib.map(|(_, by)| by),
            measured,
            client,
            borrowed: self.borrowed_ms.get().is_some(),
        })
    }
}

fn now() -> Option<u64> {
    platform::now_ms().ok()
}
