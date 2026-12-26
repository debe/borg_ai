//! This machine's local jobs for the Scheduling tab: `/api/schedule` (borg-web schedule.rs, docs/statistics.md)
//! parsed into one type for live and finished jobs, and the words the tab says about them. No web-sys here,
//! so all of it is tested natively. What the server leaves out is not known: it stays `None` and is said so.

pub mod groups;
pub mod pace;
pub mod record;
pub mod replay;
pub mod timeline;

use std::sync::Arc;

use serde::Deserialize;

/// CPUs and memory a job asked for or got.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct Share {
    pub cpu: u32,
    pub memory_mib: u64,
}

/// The most a job held. What nobody wrote down is absent.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
struct Most {
    cpu: Option<u32>,
    memory_mib: Option<u64>,
}

/// How much a job held, or several together. Where `least` and `most` differ, nobody wrote down when it was how much.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span<T> {
    pub least: T,
    /// The most on record.
    pub most: T,
    /// It may have been more than `most`: that is not on record.
    pub open: bool,
}

impl<T: Copy + Ord> Span<T> {
    pub fn just(value: T) -> Self {
        Self { least: value, most: value, open: false }
    }

    /// Of a share that is known at one time, with the `least` and the `most` that are on record.
    fn around(value: T, least: Option<T>, most: Option<T>) -> Self {
        let known = [least, most].into_iter().flatten();
        Self { least: known.clone().fold(value, T::min), most: known.fold(value, T::max), open: most.is_none() }
    }

    /// Whether it may have been more than `least`.
    pub fn varied(self) -> bool {
        self.open || self.least != self.most
    }

    /// `3`, `2 to 8` where it is one of these, or `3 or more`.
    pub fn text(self, name: impl Fn(T) -> String) -> String {
        let (least, most) = (name(self.least), name(self.most));
        match () {
            () if self.open => format!("{least} or more"),
            () if least == most => least,
            () => format!("{least} to {most}"),
        }
    }
}

impl<T: Default + std::ops::Add<Output = T>> std::iter::Sum for Span<T> {
    fn sum<I: Iterator<Item = Self>>(all: I) -> Self {
        all.fold(Self::default(), |a, b| Self { least: a.least + b.least, most: a.most + b.most, open: a.open || b.open })
    }
}

/// What a job held from the time it had a share.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bounds {
    pub cpu: Span<u32>,
    pub memory_mib: Span<u64>,
}

/// What is held, by one job or by all.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Reserved {
    pub cpu: u32,
    #[serde(default)]
    pub cpu_ids: Vec<u32>,
    pub memory_mib: Option<u64>,
}

/// What is used now, or was used at most.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Used {
    /// Thousandths of a CPU.
    pub cpu_milli: Option<u64>,
    pub memory_mib: Option<u64>,
}

/// What jobs may use on this machine.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Pool {
    pub cpu: u32,
    /// The CPUs jobs are placed on: by default one more than `cpu`, since Borg leaves one free.
    #[serde(default)]
    pub cpu_ids: Vec<u32>,
    pub memory_mib: u64,
    pub available_mib: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Setting {
    On,
    Off,
    Unreadable,
    #[default]
    #[serde(other)]
    Unknown,
}

/// Whether a part of the answer could be read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reading {
    Ok,
    Empty,
    #[default]
    #[serde(other)]
    Unreadable,
}

/// Why the queue cannot be read, if the server knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fault {
    Unreachable,
    Damaged,
    #[serde(other)]
    Other,
}

/// Where a job stands or how it ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Waiting,
    Running,
    /// The command ended; what it left behind holds the share.
    LeftOver,
    Finished,
    Failed,
    /// It ended without an exit code that Borg saw.
    Lost,
    Cancelled,
    Refused,
    TimedOut,
    NotStarted,
    /// It was live when last seen, and is neither in the queue now nor on record as ended.
    Unseen,
    /// A word of a later Borg.
    Unknown,
}

impl State {
    /// A sign and a word, so that a colour is never the only difference.
    pub fn label(self) -> (&'static str, &'static str) {
        match self {
            State::Waiting => ("◌", "waiting"),
            State::Running => ("▶", "running"),
            State::LeftOver => ("!", "left over"),
            State::Finished => ("✓", "finished"),
            State::Failed => ("✕", "failed"),
            State::Lost => ("?", "lost"),
            State::Cancelled => ("■", "cancelled"),
            State::Refused => ("⊘", "refused"),
            State::TimedOut => ("⧖", "timed out"),
            State::NotStarted => ("⊘", "not started"),
            State::Unseen => ("?", "not known now"),
            State::Unknown => ("?", "state unknown"),
        }
    }

    pub fn live(self) -> bool {
        matches!(self, State::Waiting | State::Running | State::LeftOver)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Phase {
    Waiting,
    Starting,
    Running,
    Draining,
    #[serde(other)]
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Outcome {
    Finished,
    Cancelled,
    Refused,
    TimedOut,
    NotStarted,
    #[serde(other)]
    Other,
}

/// What kept a finished job from using more CPU.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HeldBack {
    Share,
    Pressure,
    #[serde(other)]
    No,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Extent {
    Partial,
    #[serde(other)]
    Whole,
}

/// How the memory of a finished job was looked at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum PeakBy {
    /// Only its largest process was measured.
    Largest,
    #[serde(other)]
    Whole,
}

/// A job as the server writes it, live or finished: their fields have different names.
#[derive(Deserialize)]
struct JobIn {
    ticket: Option<u64>,
    drone: Option<String>,
    session: Option<String>,
    harness: Option<String>,
    repo: Option<String>,
    label: Option<String>,
    queued_ms: Option<f64>,
    started_ms: Option<f64>,
    // live
    phase: Option<Phase>,
    dir: Option<String>,
    command: Option<String>,
    cpu: Option<u32>,
    memory_mib: Option<u64>,
    reserved: Option<Reserved>,
    used: Option<Used>,
    #[serde(default)]
    held_after_end: bool,
    #[serde(default)]
    borrows: bool,
    #[serde(default)]
    in_line: bool,
    expected_ms: Option<f64>,
    // finished
    ms: Option<f64>,
    program: Option<String>,
    ended_ms: Option<f64>,
    released_ms: Option<f64>,
    asked: Option<Share>,
    share: Option<Share>,
    cpu_ms: Option<f64>,
    busiest_milli: Option<u64>,
    peak_mib: Option<u64>,
    peak_by: Option<PeakBy>,
    held_back: Option<HeldBack>,
    measured: Option<Extent>,
    exit: Option<i32>,
    outcome: Option<Outcome>,
    largest: Option<Most>,
    smallest: Option<Share>,
    borrowed_ms: Option<f64>,
}

/// One job, live or finished. Times are Unix milliseconds of the server.
#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub ticket: Option<u64>,
    pub state: State,
    pub drone: Option<String>,
    pub session: Option<String>,
    pub harness: Option<String>,
    pub repo: Option<String>,
    pub label: Option<String>,
    /// The file name of what runs.
    pub program: Option<String>,
    /// The whole command, of a live job only: Borg does not keep it.
    pub command: Option<String>,
    pub dir: Option<String>,
    pub queued: Option<f64>,
    pub started: Option<f64>,
    /// When the command ended.
    pub ended: Option<f64>,
    /// When its share was free again.
    pub released: Option<f64>,
    /// When a finished job was written down: the time it belongs to.
    pub ms: Option<f64>,
    pub asked: Option<Share>,
    /// What a waiting job gets once it starts: its memory may be another than it asked for.
    pub wants: Option<Share>,
    /// What it holds or got.
    pub share: Option<Share>,
    /// The least and the most it held once it started.
    pub bounds: Option<Bounds>,
    /// Whether a finished job is known to have held the CPUs of `share` all the time.
    pub steady: bool,
    /// It runs on idle CPUs without a share of its own: those of `share` are none of the reserved ones.
    pub borrows: bool,
    /// It is in line for a share: a waiting job, or one that borrows until it gets CPUs of its own.
    pub in_line: bool,
    /// How long a finished job ran like that, from its start.
    pub borrowed: Option<f64>,
    /// What it is charged for now, and where.
    pub reserved: Option<Reserved>,
    /// Now, for a live job; at most, for a finished one.
    pub used: Used,
    /// `used` is only a part of what a finished job used.
    pub partly: bool,
    /// The memory in `used` is only that of a finished job's largest process.
    pub largest_only: bool,
    pub cpu_ms: Option<f64>,
    pub held_back: Option<HeldBack>,
    pub expected: Option<f64>,
    pub exit: Option<i32>,
}

fn state(raw: &JobIn) -> State {
    match raw.phase {
        Some(Phase::Waiting) => State::Waiting,
        Some(_) if raw.held_after_end => State::LeftOver,
        Some(Phase::Starting | Phase::Running) => State::Running,
        Some(Phase::Draining) => State::LeftOver,
        Some(Phase::Other) => State::Unknown,
        None => ended(raw.outcome, raw.exit),
    }
}

fn ended(outcome: Option<Outcome>, exit: Option<i32>) -> State {
    match (outcome, exit) {
        (Some(Outcome::Finished), Some(0)) => State::Finished,
        (Some(Outcome::Finished), Some(_)) => State::Failed,
        (Some(Outcome::Finished), None) => State::Lost,
        (Some(Outcome::Cancelled), _) => State::Cancelled,
        (Some(Outcome::Refused), _) => State::Refused,
        (Some(Outcome::TimedOut), _) => State::TimedOut,
        (Some(Outcome::NotStarted), _) => State::NotStarted,
        (Some(Outcome::Other) | None, _) => State::Unknown,
    }
}

/// The file name of a command's first word.
fn first_word(command: &str) -> Option<String> {
    let word = command.split_whitespace().next()?;
    word.rsplit('/').find(|part| !part.is_empty()).map(str::to_owned)
}

/// Of a live job the server says the least and the most that are on record; of a finished one the most, and the least
/// if that was less than at first.
fn bounds(raw: &JobIn, share: Option<Share>) -> Option<Bounds> {
    let (share, least, most) = (share?, raw.smallest, raw.largest.unwrap_or_default());
    Some(Bounds {
        cpu: Span::around(share.cpu, least.map(|least| least.cpu), most.cpu),
        memory_mib: Span::around(share.memory_mib, least.map(|least| least.memory_mib), most.memory_mib),
    })
}

impl From<JobIn> for Job {
    fn from(raw: JobIn) -> Self {
        let state = state(&raw);
        let now = raw.cpu.zip(raw.memory_mib).map(|(cpu, memory_mib)| Share { cpu, memory_mib });
        // A waiting job holds nothing: its numbers are the share it waits for.
        let (wants, share) = if state == State::Waiting { (now, None) } else { (None, now.or(raw.share)) };
        let bounds = bounds(&raw, share);
        Job {
            state,
            wants,
            bounds,
            share,
            asked: raw.asked,
            ticket: raw.ticket,
            // As the server counts: a share that grew in memory only is still steady, a borrowed one is none.
            steady: raw.borrowed_ms.is_none() && bounds.is_some_and(|held| !held.cpu.varied()),
            borrows: raw.borrows,
            in_line: raw.in_line || state == State::Waiting,
            borrowed: raw.borrowed_ms,
            used: raw.used.unwrap_or(Used { cpu_milli: raw.busiest_milli, memory_mib: raw.peak_mib }),
            program: raw.program.or_else(|| first_word(raw.command.as_deref()?)),
            partly: raw.measured == Some(Extent::Partial),
            largest_only: raw.peak_by == Some(PeakBy::Largest),
            drone: raw.drone,
            session: raw.session,
            harness: raw.harness,
            repo: raw.repo,
            label: raw.label,
            command: raw.command,
            dir: raw.dir,
            queued: raw.queued_ms,
            started: raw.started_ms,
            ended: raw.ended_ms,
            released: raw.released_ms,
            ms: raw.ms,
            reserved: raw.reserved,
            cpu_ms: raw.cpu_ms,
            held_back: raw.held_back,
            expected: raw.expected_ms,
            exit: raw.exit,
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct QueueIn {
    state: Reading,
    reason: Option<Fault>,
    reserved: Reserved,
    lent: u32,
    used: Used,
    jobs: Vec<JobIn>,
    missing: Option<u64>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct PastIn {
    state: Reading,
    since_ms: Option<f64>,
    skipped: u64,
    jobs: Vec<JobIn>,
    omitted: usize,
    totals: groups::Totals,
    days: Vec<groups::Day>,
    by_drone: groups::Groups,
    by_repo: groups::Groups,
    by_job: groups::Groups,
}

#[derive(Deserialize)]
struct RangeIn {
    from_ms: f64,
    to_ms: f64,
}

#[derive(Deserialize)]
struct Body {
    now_ms: Option<f64>,
    range: RangeIn,
    #[serde(default)]
    scheduling: Setting,
    capacity: Option<Pool>,
    load: Option<f64>,
    queue: QueueIn,
    history: PastIn,
}

/// The machine at one time.
#[derive(Clone, Debug, PartialEq)]
pub struct Machine {
    pub now: Option<f64>,
    pub scheduling: Setting,
    pub capacity: Option<Pool>,
    pub load: Option<f64>,
    pub queue: Queue,
    /// Whether the finished jobs could be read, the first one kept, and the lines that are damaged.
    pub history: Reading,
    pub since: Option<f64>,
    pub skipped: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Queue {
    pub readable: bool,
    pub fault: Option<Fault>,
    pub reserved: Reserved,
    /// The CPUs that borrowers were told to use, on top of `reserved`: they run on whichever are idle.
    pub lent: u32,
    pub used: Used,
    /// Those that hold a share first, then the waiting ones, each by ticket.
    pub jobs: Vec<Arc<Job>>,
    pub missing: Option<u64>,
}

/// The finished jobs of a range of time.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Past {
    pub from: f64,
    pub to: f64,
    /// Newest first. Those that ended after `to` are in `fresh`.
    pub jobs: Vec<Arc<Job>>,
    pub fresh: Vec<Arc<Job>>,
    /// Of a day that is over: jobs that began before its end and ended after it. The day's sums and list leave
    /// them out, since a job belongs to the time it ended; the timeline draws them.
    pub later: Vec<Arc<Job>>,
    /// Jobs of the range that are in the sums but not in `jobs`.
    pub omitted: usize,
    pub totals: groups::Totals,
    pub days: Vec<groups::Day>,
    pub by_drone: groups::Groups,
    pub by_repo: groups::Groups,
    pub by_job: groups::Groups,
}

/// One answer of the server; None when it is not what this page can read.
pub fn parse(text: &str) -> Option<(Machine, Past)> {
    let body: Body = serde_json::from_str(text).ok()?;
    let shared = |jobs: Vec<JobIn>| jobs.into_iter().map(|job| Arc::new(Job::from(job))).collect::<Vec<_>>();
    let (queue, history) = (body.queue, body.history);
    let mut jobs = shared(queue.jobs);
    jobs.sort_by_key(|job| (job.state == State::Waiting, job.ticket));
    let machine = Machine {
        now: body.now_ms,
        scheduling: body.scheduling,
        capacity: body.capacity,
        load: body.load,
        queue: Queue {
            readable: queue.state == Reading::Ok,
            fault: queue.reason,
            reserved: queue.reserved,
            lent: queue.lent,
            used: queue.used,
            jobs,
            missing: queue.missing,
        },
        history: history.state,
        since: history.since_ms,
        skipped: history.skipped,
    };
    let past = Past {
        from: body.range.from_ms,
        to: body.range.to_ms,
        jobs: shared(history.jobs),
        fresh: Vec::new(),
        later: Vec::new(),
        omitted: history.omitted,
        totals: history.totals,
        days: history.days,
        by_drone: history.by_drone,
        by_repo: history.by_repo,
        by_job: history.by_job,
    };
    Some((machine, past))
}

impl Past {
    /// All loaded jobs, newest first.
    pub fn list(&self) -> impl Iterator<Item = &Arc<Job>> {
        self.fresh.iter().chain(&self.jobs)
    }

    /// How many jobs ended in the range, loaded or not.
    pub fn count(&self) -> usize {
        self.fresh.len() + self.jobs.len() + self.omitted
    }

    /// The time from which on every job is loaded; None when all are.
    pub fn complete_from(&self) -> Option<f64> {
        if self.omitted == 0 { None } else { self.jobs.last()?.ms }
    }

    /// Adds the jobs of `older` after the loaded ones and says how many; None if the two do not meet. `older`
    /// holds the newest jobs before its `to`: with the edge at that time or after it, jobs between the two may
    /// be in neither. Both are newest first, and jobs of the edge's own millisecond may be in both: the server
    /// lists those in one order, so as many as are loaded are left out.
    fn join(&mut self, older: &Past) -> Option<usize> {
        let edge = self.complete_from().filter(|edge| older.to > *edge)?;
        let mut known = self.jobs.iter().rev().take_while(|job| job.ms == Some(edge)).count();
        let before = self.jobs.len();
        for job in &older.jobs {
            match job.ms {
                Some(ms) if ms == edge && known > 0 => known -= 1,
                Some(ms) if ms <= edge && ms >= self.from => self.jobs.push(job.clone()),
                _ => {}
            }
        }
        Some(self.jobs.len() - before)
    }

    /// Keeps what an earlier answer for the same period had loaded further back.
    pub fn keep(&mut self, held: &Past) {
        if let Some(added) = self.join(held) {
            self.omitted = self.omitted.saturating_sub(added);
        }
    }

    /// Adds the next page of older jobs. How many are left is what the page says: a period that ends now has
    /// moved on since its own count, and jobs that left it never come.
    pub fn load(&mut self, page: &Past) {
        if self.join(page).is_some() {
            self.omitted = page.omitted;
        }
    }

    /// Those of `jobs` that began before the end of this period and ended after it, but for the known ones.
    pub fn crossing(&self, jobs: &[Arc<Job>]) -> Vec<Arc<Job>> {
        let crosses = |job: &Job| job.queued.or(job.started).is_some_and(|ms| ms < self.to) && job.ms.is_some_and(|ms| ms >= self.to);
        let known = |job: &Job| self.later.iter().any(|other| (other.ticket, other.ms) == (job.ticket, job.ms));
        jobs.iter().filter(|job| crosses(job) && !known(job)).cloned().collect()
    }
}

/// The finished job that the live job `open` became, if it is among `jobs`.
pub fn ended_as<'a>(open: &Job, jobs: &'a [Arc<Job>]) -> Option<&'a Arc<Job>> {
    // Tickets begin again when the queue is lost: an older job may have had the same.
    let since = |job: &Job| job.ms.zip(open.queued).is_none_or(|(ended, queued)| ended >= queued);
    jobs.iter().find(|job| open.state.live() && job.is(open) && since(job))
}

/// The newest sight of the job `open`, if this answer has one: its end, else the job in the queue.
pub fn sighted(open: &Job, queue: &Queue, ended: Option<&Arc<Job>>) -> Option<Arc<Job>> {
    ended.and_then(|job| ended_as(open, std::slice::from_ref(job))).or_else(|| queue.find(open).filter(|_| open.state.live())).cloned()
}

/// The job `open`, as last seen, as it stands now. A live one that is in no list any more is not said to run
/// on: its state is not known, and what was last seen of it stays.
pub fn as_now(open: &Arc<Job>, queue: &Queue) -> Arc<Job> {
    if !open.state.live() {
        return open.clone();
    }
    if let Some(job) = queue.find(open) {
        return job.clone();
    }
    let state = match open.state {
        // One that is not back in a lost queue still runs, though it may have waited when last seen.
        State::Waiting if queue.awaits(open) => State::Running,
        state if queue.awaits(open) => state,
        _ => State::Unseen,
    };
    Arc::new(Job { state, wants: None, used: Used::default(), reserved: None, ..(**open).clone() })
}

/// Why the state of a job is not known.
pub fn why_unseen(job: &Job, machine: &Machine) -> Option<&'static str> {
    if job.state != State::Unseen {
        return None;
    }
    Some(match (&machine.queue, machine.history) {
        (queue, _) if !queue.readable => "The queue cannot be read, so whether it still runs is not known.",
        (queue, _) if queue.missing.is_some() => "The queue was lost and is filling again: the job may not be back in it yet.",
        (_, Reading::Unreadable) => "It is no longer in the queue. How it ended is not known: the finished jobs cannot be read.",
        _ => "It is no longer in the queue. How it ended is not on record.",
    })
}

/// A job that left the queue, and the time up to which its end was looked for.
pub type Sought = (Arc<Job>, f64);

/// From when on the end of the job `open` is to be looked for: since `held`, the answer before this one, if
/// the job was live in it, else from where the last search stopped.
pub fn seek_from(open: &Job, held: Option<&Machine>, sought: Option<&Sought>) -> Option<f64> {
    let seen = held.filter(|m| m.queue.find(open).is_some()).and_then(|m| m.now);
    let searched = || sought.filter(|(job, _)| job.is(open)).map(|(_, to)| *to);
    seen.or_else(searched).or(open.queued)
}

/// Reads the finished jobs of a time from its end back: an answer lists only the newest ones.
#[derive(Clone, Copy, Debug)]
pub struct Back {
    from: f64,
    to: f64,
}

impl Back {
    pub fn new(from: f64, to: f64) -> Self {
        Self { from, to }
    }

    /// The time to ask for next; None when all is read.
    pub fn next(&self) -> Option<(f64, f64)> {
        (self.to - self.from >= 1.0).then_some((self.from, self.to))
    }

    /// Goes on before the oldest job of `page`, with the others of its millisecond.
    pub fn read(&mut self, page: &Past) {
        self.to = page.complete_from().map(|edge| edge + 1.0).filter(|to| *to < self.to).unwrap_or(self.from);
    }
}

impl Queue {
    pub fn find(&self, job: &Job) -> Option<&Arc<Job>> {
        self.jobs.iter().find(|other| other.is(job))
    }

    /// The queue was lost, and `job` runs but is not back in it.
    pub fn awaits(&self, job: &Job) -> bool {
        self.missing.is_some() && self.missing == job.ticket
    }
}

impl Job {
    fn is(&self, other: &Job) -> bool {
        self.ticket == other.ticket && self.session == other.session
    }

    /// Its label, else its program.
    pub fn what(&self) -> &str {
        self.label.as_deref().or(self.program.as_deref()).unwrap_or("command unknown")
    }

    /// Its drone, or the repository and the harness of one that no longer shows.
    pub fn who(&self) -> String {
        self.drone.clone().or_else(|| self.whereabouts()).unwrap_or_else(|| "no drone known".to_owned())
    }

    /// `repo · harness`, as the server names the drones that no longer show.
    pub fn whereabouts(&self) -> Option<String> {
        let parts: Vec<&str> = self.repo.as_deref().into_iter().chain(self.harness.as_deref()).collect();
        (!parts.is_empty()).then(|| parts.join(" · "))
    }

    pub fn name(&self) -> String {
        self.ticket.map(|n| format!("J{n}")).unwrap_or_else(|| "no ticket".to_owned())
    }

    /// Until it started or gave up, so far for one that waits.
    pub fn waited(&self, now: f64) -> Option<f64> {
        let until = match self.state {
            State::Waiting => Some(now),
            // Of a job that got a share and could not start nobody wrote down when its turn came.
            _ => self.started.or(if self.share.is_none() { self.ms } else { None }),
        };
        Some((until? - self.queued?).max(0.0))
    }

    /// How long the command ran, so far for one that runs. When a left over one ended is not recorded.
    pub fn ran(&self, now: f64) -> Option<f64> {
        let until = match self.state {
            State::Running => Some(now),
            _ => self.ended,
        };
        Some((until? - self.started?).max(0.0))
    }

    /// From when on it held CPUs of its own: one that borrowed ran before that. The whole time borrowed: at its end.
    pub fn held_from(&self) -> Option<f64> {
        Some(self.started? + self.borrowed.unwrap_or(0.0))
    }

    /// How long what the command left behind kept the share.
    pub fn outlived(&self) -> Option<f64> {
        // Display: Borg needs up to a second to give any share back.
        Some(self.released? - self.ended?).filter(|ms| *ms >= 1000.0)
    }
}

/// `45s`, `4m12s`, `3h05m`, `2d03h`: as `borg top` writes a duration.
pub fn lasting(ms: f64) -> String {
    // Checked: a duration of the page, 0 or more; `as` saturates.
    let s = (ms.max(0.0) / 1000.0) as u64;
    match s {
        0..60 => format!("{s}s"),
        60..3600 => format!("{}m{:02}s", s / 60, s % 60),
        3600..86_400 => format!("{}h{:02}m", s / 3600, s % 3600 / 60),
        _ => format!("{}d{:02}h", s / 86_400, s % 86_400 / 3600),
    }
}

/// `512 MB`, `1.5 GB`, `50 GB`.
pub fn memory(mib: u64) -> String {
    // Derived: 1,024 MiB per GiB.
    match mib {
        0..1024 => format!("{mib} MB"),
        1024..10_240 => format!("{:.1} GB", mib as f64 / 1024.0),
        _ => format!("{:.0} GB", mib as f64 / 1024.0),
    }
}

/// Thousandths of a CPU as `1.2`.
pub fn cpus(milli: u64) -> String {
    format!("{:.1}", milli as f64 / 1000.0)
}

/// `1 job`, `3 jobs`.
pub fn count(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

/// One resource of a job in words: what it asked for, waits for, got and used.
struct Amounts {
    asked: Option<String>,
    wants: Option<String>,
    got: Option<String>,
    used: Option<String>,
}

impl Amounts {
    fn text(self, state: State, partly: bool) -> String {
        let Amounts { asked, wants, got, used } = self;
        let Some(got) = got else {
            return match (asked, wants) {
                (Some(asked), Some(wants)) if asked != wants => format!("asks {asked}, gets {wants}"),
                (_, Some(wants)) => format!("waits for {wants}"),
                (Some(asked), None) => format!("asked {asked}"),
                (None, None) => "share not known".to_owned(),
            };
        };
        let share = match asked {
            Some(asked) if asked != got => format!("asked {asked}, got {got}"),
            _ => got,
        };
        let used = match used {
            None => "use not known".to_owned(),
            Some(used) if state.live() => format!("uses {used}"),
            Some(used) if partly => format!("used {used} or more"),
            Some(used) => format!("used up to {used}"),
        };
        format!("{share}, {used}")
    }
}

/// `4 CPU, uses 1.2`; `waits for 1 CPU`; `asked 4 CPU, got 5 CPU, uses 4.8`; `borrows 2 CPU, uses 1.9`.
pub fn cpu_text(job: &Job) -> String {
    let share = |share: Option<Share>| share.map(|share| format!("{} CPU", share.cpu));
    let used = job.used.cpu_milli.map(cpus);
    if job.borrows {
        let got = share(job.share).map(|share| format!("borrows {share}"));
        return Amounts { asked: None, wants: None, got, used }.text(job.state, job.partly);
    }
    Amounts { asked: share(job.asked), wants: share(job.wants), got: share(job.share), used }.text(job.state, job.partly)
}

/// The same for memory.
pub fn memory_text(job: &Job) -> String {
    let share = |share: Option<Share>| share.map(|share| memory(share.memory_mib));
    Amounts { asked: share(job.asked), wants: share(job.wants), got: share(job.share), used: job.used.memory_mib.map(memory) }
        .text(job.state, job.partly || job.largest_only)
}

/// What of it is free for the next job.
struct Free {
    cpu: u32,
    memory_mib: u64,
}

fn free(pool: &Pool, reserved: &Reserved) -> Free {
    let unreserved = pool.memory_mib.saturating_sub(reserved.memory_mib.unwrap_or(0));
    Free { cpu: pool.cpu.saturating_sub(reserved.cpu), memory_mib: unreserved.min(pool.available_mib.unwrap_or(u64::MAX)) }
}

/// Why a waiting job waits, worked out from what is free and who is before it. The server does not say.
pub fn waits_for(job: &Job, machine: &Machine) -> Option<String> {
    if job.state != State::Waiting {
        return None;
    }
    if let Some(ticket) = machine.queue.missing {
        return Some(format!("no job starts until J{ticket} is back in the queue"));
    }
    let (wants, pool) = job.wants.zip(machine.capacity.as_ref())?;
    let free = free(pool, &machine.queue.reserved);
    let mut short = Vec::new();
    if wants.cpu > free.cpu {
        short.push(format!("{} CPU, {} free", wants.cpu, free.cpu));
    }
    if wants.memory_mib > free.memory_mib {
        short.push(format!("{}, {} free", memory(wants.memory_mib), memory(free.memory_mib)));
    }
    if !short.is_empty() {
        return Some(format!("needs {}", short.join(" and ")));
    }
    let before = machine.queue.jobs.iter().filter(|other| other.in_line && other.ticket < job.ticket).min_by_key(|other| other.ticket);
    Some(before.map_or_else(|| "there is room: it starts soon, or waits for a busy disk".to_owned(), |other| format!("comes after {}", other.name())))
}

/// Why a job's share differs from what it asked for, as far as Borg changes one. Before the start it sets only the
/// memory, by earlier runs; while a job runs, it or `borg schedule resize` may change either. A finished job's share is
/// the one it started with.
pub fn why_share(job: &Job) -> Option<String> {
    let (asked, got) = job.asked.zip(job.share.or(job.wants))?;
    let runs = matches!(job.state, State::Running | State::LeftOver);
    let mut why = Vec::new();
    if got.cpu > asked.cpu {
        why.push("More CPUs than asked for: its share was raised while it ran.");
    }
    if got.cpu < asked.cpu {
        why.push("Fewer CPUs than asked for: its share was lowered while it ran.");
    }
    if got.memory_mib < asked.memory_mib {
        why.push(if runs {
            "Less memory than asked for: earlier runs needed less, or its share was lowered while it ran."
        } else {
            "Less memory than asked for: earlier runs needed less."
        });
    }
    if got.memory_mib > asked.memory_mib {
        why.push(if runs {
            "More memory than asked for: earlier runs needed more, or its share was raised while it ran."
        } else {
            "More memory than asked for: earlier runs needed more."
        });
    }
    (!why.is_empty()).then(|| why.join(" "))
}

/// Said of a job whose share changed while it ran.
pub fn why_varied(job: &Job) -> Option<String> {
    let Bounds { cpu, memory_mib } = job.bounds?;
    let cpu = cpu.varied().then(|| format!("{} CPUs", cpu.text(|cpu| cpu.to_string())));
    let mib = memory_mib.varied().then(|| format!("{} of memory", memory_mib.text(memory)));
    let held: Vec<_> = cpu.into_iter().chain(mib).collect();
    (!held.is_empty()).then(|| format!("Its share changed while it ran: it held {}. For how long is not on record.", held.join(" and ")))
}

/// Why what a finished job used may have been more than what is shown.
pub fn why_more(job: &Job) -> Option<&'static str> {
    match (job.partly, job.largest_only) {
        (true, _) => Some("Borg could not measure all of it."),
        (false, true) => Some("Of its memory only the largest process was measured: together they may have used more."),
        (false, false) => None,
    }
}

/// All that is to be said of a job's share.
pub fn why(job: &Job) -> Vec<String> {
    [why_share(job), why_varied(job), why_borrowed(job)].into_iter().flatten().collect()
}

/// On whose CPUs a job runs or ran, if it had none of its own.
fn why_borrowed(job: &Job) -> Option<String> {
    if job.borrows {
        let then = match job.state {
            _ if job.in_line => " It gets its own when there is room.",
            State::Running => " It could not take a share of its own, so it stays on them to its end.",
            _ => "",
        };
        return Some(format!("It runs on idle CPUs, none of them reserved for it.{then}"));
    }
    let ms = job.borrowed?;
    let whole = !job.state.live() && job.ran(0.0).is_some_and(|ran| ms >= ran);
    let long = if whole { "all the time".to_owned() } else { format!("for the first {}", lasting(ms)) };
    Some(format!("It ran {long} on idle CPUs, none of them reserved for it."))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub const LIVE: &str = r#"{"now_ms":100000,"range":{"from_ms":1,"to_ms":100000},"scheduling":"on",
        "capacity":{"cpu":15,"cpu_ids":[0,1],"memory_mib":51200,"available_mib":18432},"load":3.5,
        "queue":{"state":"ok","reserved":{"cpu":14,"cpu_ids":[0,1],"memory_mib":14336},"used":{"cpu_milli":4100},"jobs":[
            {"ticket":3,"phase":"waiting","label":"bench","command":"cargo bench","queued_ms":40000,"cpu":4,"memory_mib":2048,"held_after_end":false},
            {"ticket":1,"phase":"running","drone":"shop · claude","session":"s-1","harness":"claude","repo":"shop","dir":"shop","command":"/usr/bin/npx e2e","queued_ms":10000,
             "started_ms":20000,"cpu":10,"memory_mib":8192,"reserved":{"cpu":10,"cpu_ids":[0,1],"memory_mib":8192},"smallest":{"cpu":10,"memory_mib":8192},"largest":{"cpu":10,"memory_mib":8192},"used":{"cpu_milli":300},"held_after_end":false,"expected_ms":60000},
            {"ticket":2,"phase":"draining","queued_ms":1,"started_ms":2,"cpu":4,"memory_mib":6144,"smallest":{"cpu":4,"memory_mib":6144},"largest":{"cpu":4,"memory_mib":6144},"used":{},"held_after_end":true}]},
        "history":{"state":"empty","skipped":0}}"#;

    pub fn finished(json: &str) -> Job {
        serde_json::from_str::<JobIn>(json).unwrap().into()
    }

    /// A finished job that ran on `cpu` CPUs from `started` to `ms`, with the CPU time `cpu_ms`.
    pub fn ran(ticket: u64, started: u64, ms: u64, cpu: u32, cpu_ms: u64) -> Job {
        finished(&format!(
            r#"{{"ms":{ms},"ticket":{ticket},"session":"s-{ticket}","repo":"shop","harness":"claude","label":"unit","program":"cargo","queued_ms":{},"started_ms":{started},
            "ended_ms":{ms},"released_ms":{ms},"asked":{{"cpu":{cpu},"memory_mib":1}},"share":{{"cpu":{cpu},"memory_mib":1}},"largest":{{"cpu":{cpu},"memory_mib":1}},
            "cpu_ms":{cpu_ms},"exit":0,"outcome":"finished"}}"#,
            started.saturating_sub(10)
        ))
    }

    #[test]
    fn a_live_answer_is_read_and_running_jobs_come_first() {
        let (m, past) = parse(LIVE).unwrap();
        assert_eq!((m.scheduling, m.history, m.queue.readable, m.queue.missing), (Setting::On, Reading::Empty, true, None));
        let tickets: Vec<_> = m.queue.jobs.iter().map(|j| (j.ticket.unwrap(), j.state)).collect();
        assert_eq!(tickets, [(1, State::Running), (2, State::LeftOver), (3, State::Waiting)]);
        let job = &m.queue.jobs[0];
        assert_eq!((job.what(), job.who().as_str(), job.program.as_deref()), ("npx", "shop · claude", Some("npx")));
        assert_eq!((job.waited(1e6), job.ran(100_000.0)), (Some(10_000.0), Some(80_000.0)));
        assert_eq!(m.queue.jobs[1].ran(1e6), None, "when it ended is not recorded");
        assert_eq!((past.count(), past.complete_from()), (0, None));
    }

    /// What is not known is said, never shown as 0.
    #[test]
    fn shares_say_what_was_asked_given_and_used() {
        let (m, _) = parse(LIVE).unwrap();
        let cpu: Vec<_> = m.queue.jobs.iter().map(|j| cpu_text(j)).collect();
        assert_eq!(cpu, ["10 CPU, uses 0.3", "4 CPU, use not known", "waits for 4 CPU"]);
        assert_eq!(memory_text(&m.queue.jobs[0]), "8.0 GB, use not known");
        let less = finished(
            r#"{"ms":9,"asked":{"cpu":4,"memory_mib":1000},"share":{"cpu":4,"memory_mib":2000},"busiest_milli":300,"peak_mib":1600,"exit":3,"outcome":"finished","measured":"whole"}"#,
        );
        assert_eq!((less.state, cpu_text(&less).as_str()), (State::Failed, "4 CPU, used up to 0.3"));
        assert_eq!(memory_text(&less), "asked 1000 MB, got 2.0 GB, used up to 1.6 GB");
        assert_eq!(why_share(&less).unwrap(), "More memory than asked for: earlier runs needed more.");
        let partly = finished(r#"{"ms":9,"share":{"cpu":2,"memory_mib":1},"busiest_milli":300,"outcome":"cancelled","measured":"partial"}"#);
        assert_eq!((cpu_text(&partly).as_str(), why_share(&partly)), ("2 CPU, used 0.3 or more", None));
        assert!(why_more(&partly).is_some() && why_more(&less).is_none());
        // Its CPU time is whole, its memory a lower bound.
        let largest = |by| {
            finished(&format!(
                r#"{{"ms":9,"share":{{"cpu":2,"memory_mib":2048}},"busiest_milli":300,"peak_mib":310,"peak_by":"{by}","outcome":"finished","exit":0,"measured":"whole"}}"#
            ))
        };
        let job = largest("largest");
        assert_eq!((cpu_text(&job).as_str(), memory_text(&job).as_str()), ("2 CPU, used up to 0.3", "2.0 GB, used 310 MB or more"));
        assert!(why_more(&job).unwrap().contains("largest process"));
        for by in ["processes", "cgroup"] {
            assert_eq!((memory_text(&largest(by)).as_str(), why_more(&largest(by))), ("2.0 GB, used up to 310 MB", None));
        }
        let refused = finished(r#"{"ms":9,"outcome":"refused"}"#);
        assert_eq!((cpu_text(&refused).as_str(), refused.what(), refused.who().as_str()), ("share not known", "command unknown", "no drone known"));
    }

    #[test]
    fn a_waiting_job_says_what_it_waits_for() {
        let (mut m, _) = parse(LIVE).unwrap();
        let waiting = m.queue.jobs[2].clone();
        assert_eq!(waits_for(&waiting, &m).unwrap(), "needs 4 CPU, 1 free");
        assert_eq!(waits_for(&m.queue.jobs[0], &m), None);
        m.queue.reserved.cpu = 2;
        assert!(waits_for(&waiting, &m).unwrap().starts_with("there is room"));
        let later = Arc::new(Job { ticket: Some(9), ..(*waiting).clone() });
        assert_eq!(waits_for(&later, &m).unwrap(), "comes after J3");
        // One that borrows is in line too, though it runs; one that left the line holds up nobody.
        let borrower = Job { state: State::Running, ticket: Some(2), borrows: true, in_line: true, ..(*waiting).clone() };
        m.queue.jobs[1] = Arc::new(borrower.clone());
        assert_eq!([&waiting, &later].map(|job| waits_for(job, &m).unwrap()), ["comes after J2", "comes after J2"]);
        m.queue.jobs[1] = Arc::new(Job { in_line: false, ..borrower });
        assert!(waits_for(&waiting, &m).unwrap().starts_with("there is room"));
        // Memory that is not reserved but in use elsewhere is not free.
        m.capacity.as_mut().unwrap().available_mib = Some(512);
        assert_eq!(waits_for(&waiting, &m).unwrap(), "needs 2.0 GB, 512 MB free");
        m.queue.missing = Some(5);
        assert_eq!(waits_for(&waiting, &m).unwrap(), "no job starts until J5 is back in the queue");
        m.queue.missing = None;
        m.capacity = None;
        assert_eq!(waits_for(&waiting, &m), None, "unreadable settings: nobody knows what is free");
    }

    #[test]
    fn states_and_words_of_a_later_borg_do_not_break_the_page() {
        let odd = r#"{"range":{"from_ms":1,"to_ms":2,"x":1},"scheduling":"maybe","queue":{"state":"unreadable","reason":"asleep"},"history":{"state":"paused"},"new":{}}"#;
        let (m, _) = parse(odd).unwrap();
        assert_eq!((m.scheduling, m.queue.readable, m.queue.fault, m.history), (Setting::Unknown, false, Some(Fault::Other), Reading::Unreadable));
        assert_eq!(finished(r#"{"ms":1,"outcome":"evaporated"}"#).state, State::Unknown);
        assert_eq!(finished(r#"{"phase":"dreaming"}"#).state, State::Unknown);
        assert!(parse("{}").is_none() && parse("<html>").is_none());
    }

    #[test]
    fn older_jobs_join_without_doubles_at_the_edge() {
        let job = |ticket, ms| Arc::new(ran(ticket, 1, ms, 1, 1));
        let tickets = |past: &Past| past.list().map(|j| j.ticket.unwrap()).collect::<Vec<_>>();
        let mut past = Past { from: 20.0, to: 95.0, jobs: vec![job(9, 90), job(8, 80), job(7, 80)], omitted: 3, ..Past::default() };
        assert_eq!(past.complete_from(), Some(80.0));
        // The server's page up to the edge, included: 8 and 7 again, then a third of that millisecond.
        let held = Past { to: 81.0, jobs: vec![job(8, 80), job(7, 80), job(6, 80), job(5, 50), job(4, 10)], ..Past::default() };
        past.keep(&held);
        assert_eq!((tickets(&past), past.omitted), (vec![9, 8, 7, 6, 5], 1));
        past.fresh = vec![job(10, 100)];
        assert_eq!((tickets(&past)[0], past.count()), (10, 7));
    }

    /// More jobs ended between two answers than one lists: what lies between is in neither.
    #[test]
    fn a_list_that_does_not_reach_the_new_one_is_dropped() {
        let job = |ticket, ms| Arc::new(ran(ticket, 1, ms, 1, 1));
        let held = Past { to: 35.0, jobs: vec![job(3, 30), job(2, 20)], ..Past::default() };
        let page = |edge| Past { to: 100.0, jobs: vec![job(9, 90), job(5, edge)], omitted: 4, ..Past::default() };
        let mut apart = page(50);
        apart.keep(&held);
        assert_eq!((apart.jobs.len(), apart.omitted, apart.complete_from()), (2, 4, Some(50.0)));
        let mut meets = page(34);
        meets.keep(&held);
        assert_eq!((meets.jobs.len(), meets.omitted), (4, 2));
    }

    /// Jobs that left a period which ends now are still in its count, but no page brings them.
    #[test]
    fn after_the_last_page_no_older_job_is_left() {
        let job = |ticket, ms| Arc::new(ran(ticket, 1, ms, 1, 1));
        let mut past = Past { to: 95.0, jobs: vec![job(9, 90)], omitted: 7, ..Past::default() };
        past.load(&Past { from: 40.0, to: 91.0, jobs: vec![job(9, 90), job(8, 80)], omitted: 0, ..Past::default() });
        assert_eq!((past.jobs.len(), past.omitted, past.complete_from()), (2, 0, None));
    }

    #[test]
    fn a_day_keeps_the_jobs_that_ended_after_it() {
        let job = |ticket, start, ms| Arc::new(ran(ticket, start, ms, 12, 1));
        let mut day = Past { from: 1000.0, to: 2000.0, ..Past::default() };
        let found = [job(1, 1500, 2500), job(2, 2100, 2200), job(3, 1200, 1900)];
        day.later = day.crossing(&found);
        assert_eq!(day.later.iter().map(|job| job.ticket.unwrap()).collect::<Vec<_>>(), [1]);
        assert!(day.crossing(&found).is_empty(), "known already");
        assert_eq!((day.count(), day.list().count()), (0, 0), "it belongs to the day it ended on");
    }

    #[test]
    fn an_open_job_that_left_the_queue_does_not_run_on() {
        let (m, _) = parse(LIVE).unwrap();
        let open = m.queue.jobs[0].clone();
        let mut queue = m.queue.clone();
        assert_eq!(as_now(&open, &queue), open);
        queue.jobs.clear();
        let seen = as_now(&open, &queue);
        assert_eq!((seen.state, seen.ran(1e9), cpu_text(&seen).as_str()), (State::Unseen, None, "10 CPU, use not known"));
        queue.missing = open.ticket;
        assert_eq!(as_now(&open, &queue).state, State::Running, "it is the one the lost queue waits for");
        let end = |ms: u64| Arc::new(Job { session: open.session.clone(), ..ran(1, 1, ms, 1, 1) });
        let (old, new) = ([end(5000)], [end(90_000)]);
        assert_eq!((ended_as(&open, &old), ended_as(&open, &new)), (None, Some(&new[0])), "an older job had this ticket too");
        assert_eq!(as_now(&new[0], &queue), new[0]);
    }

    /// Its details were opened while it waited, then it ran, then the queue was lost.
    #[test]
    fn an_open_job_that_a_lost_queue_waits_for_is_shown_as_last_seen() {
        let (mut m, _) = parse(LIVE).unwrap();
        let waiting = m.queue.jobs[2].clone();
        let running = Arc::new(Job { state: State::Running, wants: None, share: waiting.wants, started: Some(50_000.0), ..(*waiting).clone() });
        m.queue.jobs[2] = running.clone();
        let open = sighted(&waiting, &m.queue, None).unwrap();
        assert_eq!(open, running, "the details follow the job");
        m.queue.jobs.clear();
        m.queue.missing = waiting.ticket;
        assert_eq!(sighted(&open, &m.queue, None), None);
        let now = as_now(&open, &m.queue);
        assert_eq!((now.state, now.waited(1e6), now.ran(60_000.0)), (State::Running, Some(10_000.0), Some(10_000.0)));
        // It started between two looks: a job that the queue waits for runs, so it does not wait for itself.
        let unseen_start = as_now(&waiting, &m.queue);
        assert_eq!((unseen_start.state, waits_for(&unseen_start, &m)), (State::Running, None));
        let left = Arc::new(Job { state: State::LeftOver, ..(*running).clone() });
        assert_eq!(as_now(&left, &m.queue).state, State::LeftOver);
    }

    #[test]
    fn a_job_that_is_nowhere_says_why_that_is_all_that_is_known() {
        let (mut m, _) = parse(LIVE).unwrap();
        let open = m.queue.jobs[0].clone();
        assert_eq!(why_unseen(&open, &m), None);
        m.queue.jobs.clear();
        let gone = as_now(&open, &m.queue);
        assert!(why_unseen(&gone, &m).unwrap().ends_with("not on record."));
        m.history = Reading::Unreadable;
        assert!(why_unseen(&gone, &m).unwrap().ends_with("cannot be read."));
        m.queue.missing = Some(77);
        assert!(why_unseen(&gone, &m).unwrap().contains("may not be back"));
        m.queue.readable = false;
        assert!(why_unseen(&gone, &m).unwrap().contains("whether it still runs"));
    }

    /// The page was hidden for longer than the period: the job ended before the period begins.
    #[test]
    fn the_end_of_an_open_job_is_looked_for_since_it_was_last_live() {
        let (held, _) = parse(LIVE).unwrap();
        let open = held.queue.jobs[0].clone();
        let other = held.queue.jobs[2].clone();
        assert_eq!(seek_from(&open, Some(&held), None), Some(100_000.0));
        assert_eq!(seek_from(&open, Some(&held), Some(&(open.clone(), 5e6))), Some(100_000.0), "it is back in the queue");
        let mut later = held.clone();
        (later.now, later.queue.jobs) = (Some(9e6), Vec::new());
        assert_eq!(seek_from(&open, Some(&later), Some(&(open.clone(), 5e6))), Some(5e6), "not from the start again");
        assert_eq!(seek_from(&open, Some(&later), Some(&(other, 5e6))), open.queued, "that search was for another job");
    }

    #[test]
    fn looking_back_reads_page_after_page_until_the_job_is_found() {
        let (held, _) = parse(LIVE).unwrap();
        let open = held.queue.jobs[0].clone();
        let end = Arc::new(Job { session: open.session.clone(), ..ran(1, 20_000, 160_000, 1, 1) });
        let mut all: Vec<_> = (0..25).map(|i| Arc::new(ran(100 + i, 1, 900_000 - i * 1000, 1, 1))).collect();
        all.push(end.clone());
        // The server: the newest 10 of the time asked for.
        let answer = |(from, to): (f64, f64)| {
            let mut jobs: Vec<_> = all.iter().filter(|job| job.ms.is_some_and(|ms| ms >= from && ms < to)).cloned().collect();
            let omitted = jobs.len().saturating_sub(10);
            jobs.truncate(10);
            Past { from, to, jobs, omitted, ..Past::default() }
        };
        let search = |from: f64| {
            let (mut back, mut asked) = (Back::new(from, 1e6), 0);
            while let Some(time) = back.next() {
                asked += 1;
                let page = answer(time);
                if let Some(job) = ended_as(&open, &page.jobs) {
                    return (Some(job.clone()), asked);
                }
                back.read(&page);
            }
            (None, asked)
        };
        assert_eq!(search(100_000.0), (Some(end), 3));
        assert_eq!(search(200_000.0), (None, 3), "it ends when all is read");
        assert_eq!(Back::new(5.0, 5.0).next(), None);
    }

    #[test]
    fn durations_and_sizes_read_as_in_borg_top() {
        assert_eq!(
            [lasting(-5.0), lasting(59_999.0), lasting(252_000.0), lasting(11_100_000.0), lasting(183_600_000.0)],
            ["0s", "59s", "4m12s", "3h05m", "2d03h"]
        );
        assert_eq!([memory(512), memory(1536), memory(51_200)], ["512 MB", "1.5 GB", "50 GB"]);
        assert_eq!([cpus(0), cpus(4149), count(1, "job"), count(2, "job")], ["0.0", "4.1", "1 job", "2 jobs"]);
    }

    #[test]
    fn a_share_kept_after_the_end_is_told_from_the_usual_second() {
        assert_eq!(finished(r#"{"ms":9000,"ended_ms":1000,"released_ms":1400,"outcome":"finished"}"#).outlived(), None);
        assert_eq!(finished(r#"{"ms":9000,"ended_ms":1000,"released_ms":5000,"outcome":"finished"}"#).outlived(), Some(4000.0));
    }

    #[test]
    fn a_waiting_job_asks_only_for_what_the_server_says_it_asked_for() {
        let waiting = |more: &str| finished(&format!(r#"{{"ticket":1,"phase":"waiting","cpu":4,"memory_mib":14{more}}}"#));
        assert_eq!([cpu_text(&waiting("")), memory_text(&waiting(""))], ["waits for 4 CPU", "waits for 14 MB"]);
        let sized = waiting(r#","asked":{"cpu":4,"memory_mib":512}"#);
        assert_eq!([cpu_text(&sized), memory_text(&sized)], ["waits for 4 CPU", "asks 512 MB, gets 14 MB"]);
        assert_eq!(why_share(&sized).unwrap(), "Less memory than asked for: earlier runs needed less.");
        let never = finished(r#"{"ms":9,"asked":{"cpu":4,"memory_mib":512},"outcome":"cancelled"}"#);
        assert_eq!(cpu_text(&never), "asked 4 CPU");
    }

    /// Borg starts a job with the CPUs it asked for: more or fewer it has only if they changed while it ran.
    #[test]
    fn a_running_job_can_hold_more_or_less_than_it_asked_for() {
        let grown = finished(r#"{"ticket":1,"phase":"running","cpu":5,"memory_mib":2048,"asked":{"cpu":4,"memory_mib":1024},"used":{"cpu_milli":4800}}"#);
        assert_eq!(cpu_text(&grown), "asked 4 CPU, got 5 CPU, uses 4.8");
        let why = why_share(&grown).unwrap();
        assert!(why.starts_with("More CPUs than asked for: its share was raised") && why.contains("or its share was raised"), "{why}");
        let lowered = finished(r#"{"ticket":1,"phase":"running","cpu":2,"memory_mib":512,"asked":{"cpu":8,"memory_mib":1024}}"#);
        let why = why_share(&lowered).unwrap();
        assert!(why.starts_with("Fewer CPUs than asked for: its share was lowered") && why.contains("or its share was lowered"), "{why}");
    }

    /// The share of the record is the first one. What came after it is known only by its bounds.
    #[test]
    fn a_share_that_changed_says_between_what() {
        let ended = |more: &str| {
            finished(&format!(r#"{{"ms":9,"asked":{{"cpu":8,"memory_mib":1024}},"share":{{"cpu":8,"memory_mib":1024}}{more},"exit":0,"outcome":"finished"}}"#))
        };
        let lowered = ended(r#","largest":{"cpu":8,"memory_mib":2048},"smallest":{"cpu":2,"memory_mib":1024}"#);
        assert_eq!(why(&lowered), ["Its share changed while it ran: it held 2 to 8 CPUs and 1.0 GB to 2.0 GB of memory. For how long is not on record."]);
        let same = ended(r#","largest":{"cpu":8,"memory_mib":1024}"#);
        assert_eq!((lowered.steady, same.steady, why(&same)), (false, true, Vec::new()));
    }

    /// Raised and taken back: its share of now is what it asked for. Only the server knows that it was another one.
    #[test]
    fn a_live_share_that_came_back_is_not_said_to_be_all_it_held() {
        let live = |held: &str| {
            finished(&format!(
                r#"{{"ticket":1,"phase":"running","cpu":4,"memory_mib":1024,"asked":{{"cpu":4,"memory_mib":1024}},"smallest":{{"cpu":4,"memory_mib":1024}}{held}}}"#
            ))
        };
        let same = live(r#","largest":{"cpu":4,"memory_mib":1024}"#);
        assert_eq!((same.bounds, why(&same)), (Some(Bounds { cpu: Span::just(4), memory_mib: Span::just(1024) }), Vec::new()));
        let said = |held: &str| why(&live(held)).remove(0);
        assert_eq!(said(r#","largest":{"cpu":5,"memory_mib":1024}"#), "Its share changed while it ran: it held 4 to 5 CPUs. For how long is not on record.");
        assert_eq!(said(r#","largest":{"memory_mib":1024}"#), "Its share changed while it ran: it held 4 or more CPUs. For how long is not on record.");
        let both = "Its share changed while it ran: it held 4 or more CPUs and 1.0 GB or more of memory. For how long is not on record.";
        assert_eq!([said(r#","largest":{}"#), said("")], [both, both]);
    }

    #[test]
    fn a_borrowed_cpu_is_said_to_be_one() {
        let live = r#"{"ticket":2,"phase":"running","cpu":2,"memory_mib":64,"asked":{"cpu":2,"memory_mib":64},"borrows":true,"in_line":true,
            "reserved":{"cpu":0,"cpu_ids":[],"memory_mib":64},"used":{"cpu_milli":1900}}"#;
        let stays = finished(&live.replace(r#""in_line":true"#, r#""in_line":false"#));
        let live = finished(live);
        assert_eq!((cpu_text(&live).as_str(), why_share(&live)), ("borrows 2 CPU, uses 1.9", None));
        assert!(why_borrowed(&live).unwrap().ends_with("It gets its own when there is room."));
        assert!(why_borrowed(&stays).unwrap().ends_with("it stays on them to its end."), "it left the line");
        let ended = |ms: u32| {
            finished(&format!(
                r#"{{"ms":9000,"started_ms":1000,"ended_ms":9000,"released_ms":9000,"share":{{"cpu":2,"memory_mib":1}},"largest":{{"cpu":2,"memory_mib":1}},
                "cpu_ms":5,"borrowed_ms":{ms},"exit":0,"outcome":"finished"}}"#
            ))
        };
        assert_eq!(why_borrowed(&ended(3000)).unwrap(), "It ran for the first 3s on idle CPUs, none of them reserved for it.");
        assert!(why_borrowed(&ended(8000)).unwrap().contains("all the time"));
        assert_eq!((ended(3000).held_from(), ended(3000).steady, why_borrowed(&ran(1, 1, 2, 1, 1))), (Some(4000.0), false, None));
        let promoted = finished(
            r#"{"ticket":2,"phase":"running","started_ms":1000,"cpu":2,"memory_mib":64,"borrows":false,"borrowed_ms":3000,"reserved":{"cpu":2,"cpu_ids":[1,2],"memory_mib":64}}"#,
        );
        assert_eq!((promoted.held_from(), promoted.steady), (Some(4000.0), false), "it still runs, on CPUs of its own by now");
        assert_eq!(why_borrowed(&promoted), why_borrowed(&ended(3000)));
        let (m, _) = parse(&LIVE.replace(r#""used":{"cpu_milli":4100}"#, r#""lent":2,"used":{}"#)).unwrap();
        assert_eq!((m.queue.lent, m.queue.reserved.cpu, m.capacity.unwrap().cpu_ids), (2, 14, vec![0, 1]));
    }
}
