//! How much of the memory that a run asked for it gets. `--memory-mib`, or without it Borg's own estimate (model.rs), is
//! the request. If the last runs needed less (usage.json), the next one gets less. CPUs are never sized: commands
//! differ too often to learn from, so idle ones are lent while jobs run (lend.rs).
//!
//! **Which runs count.** Those of the exact command, if at least [`ENOUGH`] of them are usable, else those of its
//! kind, else the request counts. A run is usable if it was measured whole, had its CPUs from its start to its end and
//! ended by itself with exit code 0: a build that fails at once would teach a tiny need. Any other run can only
//! raise a need. The need is the nearest-rank 95th percentile, and never less than the latest run's: the runs kept
//! are the last 20, so a command that needs more now gets it at once, and one that needs less when its big runs are
//! no longer among them. It is the peak and a quarter more, up as well as down.
//! - Less is only a reservation: such a job has no soft limit (`Award::soft_limit`), so nothing throttles it earlier
//!   than before. If it uses more, the next run gets more, and nobody starts beside it without memory that is
//!   really free (queue.rs, `available_mib`). Without a limit there is also none to move: `resize --memory-mib`
//!   answers `unsupported` for it. A kernel limit above the reservation would look like a job that broke out of it.
//! - More than the request is never waited for ([`Size::least`]): a job starts as soon as it would without sizing, and
//!   then gets as much more as is free. The sum over processes counts what forks share often, so a need may be more
//!   than the machine ever has free. What other commands of the kind needed raises only Borg's own estimate,
//!   not a `--memory-mib`.
//!
//! **What corrects it.** Every fifth smaller share is the full request (protocol/sizing.rs, turns.rs): a program
//! that goes by `BORG_SCHEDULE_MEMORY_MIB` would hide a need.
//!
//! **Beside the older learner** (model.rs), which times neighbouring widths where a cpuset holds jobs to them: a
//! command that it has timed keeps its estimate as a whole. Sizing takes the others: with `--cpu`, or not timed yet.
//! A client of a daemon is not sized, as its work is done outside (daemon.rs): by its command line, or if one was
//! seen in any of the last runs of the exact command. If one was seen in the last runs of the kind, the kind says
//! nothing: any command of it may start one, and one that differs each time has no runs of its own. Whether a request
//! can ever fit is asked of the request, not of the smaller share.
//!
//! Costs: one bounded read of usage.json before the job queues, without a lock; the rest allocates only in the net.

use std::hint::black_box;
use std::io;

use super::gauge::{Extent, PeakBy};
use super::journal::Outcome;
use super::model::{self, Profile};
use super::protocol::{self, Need, Sizing};
use super::store::Store;
use super::usage::{self, Evidence, RUNS, Run};
use super::{Capacity, Demand, Forecast, Hints, Strategy, history, report, turns};

/// Method: fewer runs than this say nothing about a need.
const ENOUGH: usize = 3;

/// What one run says about a need.
#[derive(Clone, Copy)]
struct Seen {
    /// In MiB.
    value: u64,
    /// Otherwise it may raise the need, but not lower it.
    usable: bool,
}

fn whole(run: &Run) -> bool {
    run.outcome == Outcome::Finished && run.exit == Some(0) && run.measured == Some(Extent::Whole) && !run.borrowed
}

/// Whether one of the last runs was seen to let a daemon outside do its work. Its own use then says nothing about
/// the next one, nor do runs in which the client was too short to be seen.
fn outside(runs: &[Run]) -> bool {
    runs.iter().rev().take(RUNS).any(|run| run.client)
}

/// The peak of the largest process alone may miss most of the job.
fn seen(run: &Run) -> Option<Seen> {
    let value = run.peak_mib?;
    Some(Seen { value, usable: whole(run) && matches!(run.peak_by, Some(PeakBy::Cgroup | PeakBy::Processes)) })
}

/// What the runs of one key say.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Tail {
    value: u64,
    runs: usize,
    /// How many of them needed no more than `value`.
    within: usize,
    usable: usize,
    /// Runs of other commands of the kind said so.
    others: bool,
}

impl Tail {
    fn of(runs: &[Run]) -> Self {
        let seen = || runs.iter().rev().take(RUNS).filter_map(seen);
        let (mut all, mut usable) = (Ranked::default(), Ranked::default());
        for run in seen() {
            all.push(run.value);
            if run.usable {
                usable.push(run.value);
            }
        }
        let latest = seen().next().map_or(0, |run| run.value);
        let value = latest.max(all.tail()).max(usable.tail());
        Self { value, runs: all.len, within: seen().filter(|run| run.value <= value).count(), usable: usable.len, others: false }
    }

    /// Whether these are runs enough to go by them alone.
    fn enough(&self) -> bool {
        self.usable >= ENOUGH
    }

    /// The need by the exact command's own runs or, if they are too few, by those of its kind and never less than
    /// by its own. One that only others of the kind had is no reason for more than a flag says.
    fn choose(ask: &Ask<'_>, evidence: &Evidence) -> Option<Self> {
        let (own, kind) = (Self::of(&evidence.command), Self::of(&evidence.kind));
        if own.enough() {
            return Some(own);
        }
        if !kind.enough() || outside(&evidence.kind) {
            return None;
        }
        let raises = model::with_margin(own.value) > ask.forecast.demand.memory_mib;
        let mine = own.value > kind.value || ask.hints.memory_mib.is_some() && raises;
        Some(if mine { own } else { Self { others: true, ..kind } })
    }

    fn text(&self) -> String {
        if self.within < self.runs {
            format!("used at most {} MiB in {} of {} runs", self.value, self.within, self.runs)
        } else {
            format!("used at most {} MiB in {} runs", self.value, self.runs)
        }
    }
}

/// Values of at most the runs kept, without an allocation.
#[derive(Default)]
struct Ranked {
    items: [u64; RUNS],
    len: usize,
}

impl Ranked {
    fn push(&mut self, value: u64) {
        if let Some(slot) = self.items.get_mut(self.len) {
            *slot = value;
            self.len += 1;
        }
    }

    fn tail(&mut self) -> u64 {
        let rank = model::tail_rank(self.len);
        let items = self.items.get_mut(..self.len).unwrap_or_default();
        items.sort_unstable();
        items.get(rank).copied().unwrap_or(0)
    }
}

/// What a run asked for, as the older learner sees it before it queues.
#[derive(Clone, Copy)]
pub(super) struct Ask<'a> {
    pub command: &'a str,
    pub kind: Option<&'a str>,
    pub hints: Hints,
    pub capacity: Capacity,
    pub forecast: Forecast,
    /// What memory pressure in earlier runs said was too little, which no peak shows.
    pub pressure_mib: u64,
}

impl<'a> Ask<'a> {
    pub fn new((command, kind): (&'a str, Option<&'a str>), hints: Hints, profile: &Profile, capacity: Capacity) -> io::Result<Self> {
        let forecast = model::estimate_in_context(profile, capacity, hints, true)?;
        Ok(Self { command, kind, hints, capacity, forecast, pressure_mib: profile.pressure_mib() })
    }

    fn key(&self, by_kind: bool) -> &'a str {
        self.kind.filter(|_| by_kind).unwrap_or(self.command)
    }

    fn sizable(&self) -> bool {
        !self.hints.shared_daemon && matches!(self.forecast.policy, Strategy::Explicit | Strategy::Cold)
    }
}

/// What the earlier runs say, before the net decides whether this one goes by it.
struct Plan {
    need: Option<Tail>,
    less: u64,
    /// The request, or more if that was needed.
    full: u64,
    /// The runs of the kind decided: the turns are the kind's too, or commands that run once never had a full one.
    by_kind: bool,
}

impl Plan {
    fn new(ask: &Ask<'_>, evidence: &Evidence) -> Self {
        let request = ask.forecast.demand.memory_mib;
        let need = Tail::choose(ask, evidence);
        let less = need.map_or(request, |need| fitted_mib(ask, need));
        Self { need, less, full: less.max(request), by_kind: !Tail::of(&evidence.command).enough() }
    }

    fn judged(&self) -> Need {
        match self.need {
            None => Need::Unknown,
            Some(_) if self.less == self.full => Need::Reached,
            Some(_) => Need::Below,
        }
    }
}

/// The need and its margin: never more than the machine has, nor than a flag says if only others needed more.
fn fitted_mib(ask: &Ask<'_>, need: Tail) -> u64 {
    let request = ask.forecast.demand.memory_mib;
    let most = if need.others && ask.hints.memory_mib.is_some() { request } else { ask.capacity.memory_mib.max(request) };
    model::with_margin(need.value).max(ask.pressure_mib).clamp(1, most)
}

/// The share of one run, and why.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Size {
    /// What it would get without sizing.
    pub request: Demand,
    pub given: Demand,
    pub sizing: Sizing,
    hints: Hints,
    policy: Strategy,
    /// Whether sizing had a say at all.
    sized: bool,
    need: Option<Tail>,
    by_kind: bool,
}

impl Size {
    fn requested(ask: &Ask<'_>) -> Self {
        Self::unsized_at(ask.forecast.demand, ask.forecast.policy, ask.hints)
    }

    #[cfg(test)]
    pub fn fixed(request: Demand) -> Self {
        Self::unsized_at(request, Strategy::Explicit, Hints::default())
    }

    #[cfg(test)]
    pub fn giving(self, given: Demand) -> Self {
        Self { given, ..self }
    }

    fn unsized_at(request: Demand, policy: Strategy, hints: Hints) -> Self {
        Self { request, given: request, sizing: Sizing::Unknown, hints, policy, sized: false, need: None, by_kind: false }
    }

    /// Asks for a turn only if the share would be smaller.
    pub fn decide(ask: &Ask<'_>, evidence: &Evidence, turn: impl FnOnce(&str, Need) -> io::Result<Sizing>) -> io::Result<Self> {
        let request = Self::requested(ask);
        if !ask.sizable() {
            return Ok(request);
        }
        if outside(&evidence.command) {
            return Ok(Self { hints: Hints { shared_daemon: true, ..ask.hints }, ..request });
        }
        let plan = Plan::new(ask, evidence);
        let judged = plan.judged();
        let sizing = if judged.shrinks() { turn(ask.key(plan.by_kind), judged)? } else { protocol::size(judged, None)? };
        let memory_mib = if matches!(sizing, Sizing::Less(_)) { plan.less } else { plan.full };
        Ok(Self { given: Demand { memory_mib, ..request.request }, sizing, sized: true, need: plan.need, by_kind: plan.by_kind, ..request })
    }

    /// The size of a run that `forecast` was made for under the queue lock. It may see another request, if the
    /// limits or the older learner's turn changed since: then that counts.
    pub fn under(self, forecast: &Forecast) -> Self {
        let (request, policy) = (forecast.demand, forecast.policy);
        if (self.policy, self.request) == (policy, request) { self } else { Self::unsized_at(request, policy, self.hints) }
    }

    /// What has to be free before the run starts: more memory than the request is not waited for.
    pub fn least(&self) -> Demand {
        Demand { memory_mib: self.given.memory_mib.min(self.request.memory_mib), ..self.given }
    }

    /// One short line for a run that got `granted`, if that is more memory than its flag asked for.
    pub fn more(&self, granted: Demand) -> Option<String> {
        let asked = self.hints.memory_mib.filter(|&asked| granted.memory_mib > asked.max(self.request.memory_mib))?;
        Some(format!("requested {asked} MiB, gets {}: {}", granted.memory_mib, self.need?.text()))
    }

    /// One short line for a run that gets less than its flag asked for.
    pub fn less(&self) -> Option<String> {
        self.text().filter(|_| self.hints.memory_mib.is_some_and(|asked| self.given.memory_mib < asked))
    }

    /// Why this share: in one sentence.
    pub fn why(&self) -> String {
        if matches!(self.sizing, Sizing::Less(_))
            && let Some(text) = self.text()
        {
            return text;
        }
        let asked = self.asked();
        format!("requested {} CPU {} MiB, gets {} CPU {} MiB: {}", asked.cpu, asked.memory_mib, self.given.cpu, self.given.memory_mib, self.reason())
    }

    /// What the run asked for: by its flags, or by Borg's own estimate.
    pub fn asked(&self) -> Demand {
        Demand { memory_mib: self.hints.memory_mib.unwrap_or(self.request.memory_mib), ..self.request }
    }

    fn text(&self) -> Option<String> {
        let asked = self.asked().memory_mib;
        let need = self.need.filter(|_| self.given.memory_mib != asked)?;
        Some(format!("requested {asked} MiB, gets {}: {}", self.given.memory_mib, need.text()))
    }

    fn reason(&self) -> &'static str {
        match self.sizing {
            _ if !self.sized => not_sized(self.hints, self.policy),
            Sizing::Unknown => "too few earlier runs to go by",
            Sizing::Needed | Sizing::Less(_) => "earlier runs needed it",
            Sizing::Refresh => "every fifth smaller share is the full request",
        }
    }
}

/// Why sizing had no say.
fn not_sized(hints: Hints, policy: Strategy) -> &'static str {
    match policy {
        _ if hints.shared_daemon => "its work is done by a shared daemon",
        Strategy::Explicit | Strategy::Cold => "what it may get has just changed",
        Strategy::Baseline | Strategy::Probe | Strategy::Learned => "this command was timed with more and fewer CPUs",
    }
}

/// The share of a run about to queue. Takes the command's turn if it needs one. Any failure means that the request
/// counts. usage.json is reported on once, when the run is written there.
pub(super) fn take(store: &Store, ask: &Ask<'_>) -> Size {
    let evidence = if ask.sizable() { usage::evidence(store, ask.command, ask.kind).unwrap_or_default() } else { Evidence::default() };
    let turn = |key: &str, judged| turns::take(store, key, |turn| protocol::size(judged, Some(turn)));
    Size::decide(ask, &evidence, turn).unwrap_or_else(|e| {
        report(format_args!("the request counts, not what earlier runs used: {e}"));
        Size::requested(ask)
    })
}

/// What a run would get now, decided as a run does it before and then under the queue lock. Takes nothing.
pub(super) fn now(store: &Store, keys: (&str, Option<&str>), hints: Hints, capacity: Capacity) -> io::Result<(Forecast, Size)> {
    let queue = store.visible_queue()?;
    let profile = history::profile(store, keys.0);
    let (forecast, _) = queue.forecast(keys.0, &profile, capacity, hints)?;
    let size = peek(store, &Ask::new(keys, hints, &profile, capacity)?)?.under(&forecast);
    Ok((forecast, size))
}

fn peek(store: &Store, ask: &Ask<'_>) -> io::Result<Size> {
    let evidence = usage::evidence(store, ask.command, ask.kind).unwrap_or_else(|e| {
        report(format_args!("the request counts, not what earlier runs used: {e}"));
        Evidence::default()
    });
    Size::decide(ask, &evidence, |key, judged| protocol::size(judged, Some(turns::peek(store, key))))
}

/// For a run that got no share: if it had the turn of the full request, the next one has it.
pub(super) fn give_back(store: &Store, ask: &Ask<'_>, size: &Size) {
    if size.sizing == Sizing::Refresh
        && let Err(e) = turns::give_back(store, ask.key(size.by_kind))
    {
        report(format_args!("a turn for the full request is lost: {e}"));
    }
}

/// The arithmetic of one decision, over all the runs that are kept.
pub(super) fn bench() -> io::Result<impl FnMut() -> u64> {
    let evidence = usage::bench_runs()?;
    let demand = Demand { cpu: 8, memory_mib: 8192 };
    let capacity = Capacity { cpu: 16, memory_mib: 32_768, available_mib: None };
    let hints = Hints { cpu: Some(demand.cpu), memory_mib: Some(demand.memory_mib), ..Hints::default() };
    let forecast = Forecast { demand, policy: Strategy::Explicit, ..Forecast::default() };
    let ask = Ask { command: "command", kind: Some("kind"), hints, capacity, forecast, pressure_mib: 0 };
    Ok(move || {
        let plan = Plan::new(black_box(&ask), black_box(&evidence));
        plan.less + u64::from(plan.judged().shrinks())
    })
}

#[cfg(test)]
mod tests;
