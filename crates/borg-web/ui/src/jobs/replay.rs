//! This machine's jobs at any time, for the Cube: who held how many CPUs, who waited, and what happened when.
//! Now it is what the queue says. An earlier time is worked out from the finished jobs: how many CPUs each held is
//! on record, which ones is not, so there each job is given places of its own and nothing says they were these CPUs.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use super::record::Record;
use super::{Job, Machine, Queue, Reading, Setting, Span, State, ended_as};
use crate::ring::Stand;

/// Display: a job that waited less than this is not said to have been queued, ms.
const QUEUED_MS: f64 = 1000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Act {
    Queued,
    Started,
    Ended,
}

/// Something that happened to a job.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub ms: f64,
    pub act: Act,
    pub job: Arc<Job>,
    /// The first place its CPUs have in a replay, if it had any.
    pub seat: Option<u16>,
    pub slot: usize,
    /// From when on it can be known: a job is on record only once its share was given back.
    known: f64,
}

impl Event {
    pub fn failed(&self) -> bool {
        self.act == Act::Ended && self.job.state != State::Finished
    }

    #[cfg(test)]
    pub fn of(job: Arc<Job>) -> Self {
        Self { ms: 0.0, act: Act::Queued, job, seat: None, slot: 0, known: 0.0 }
    }
}

/// Guard: a job is on record a moment after the time it carries, and that time may differ by a moment from the one it
/// had while it ran, ms.
const LATE_MS: f64 = 10_000.0;

/// What tells an event from the others, but for a later one with the same ticket: tickets begin again when the queue
/// is lost. A job that was refused before it queued has none. It never was live, so its times stay as they are.
struct Told {
    job: Arc<Job>,
    act: Act,
}

impl Told {
    fn of(event: &Event) -> Self {
        Self { job: event.job.clone(), act: event.act }
    }

    fn id(&self) -> impl Hash + PartialEq {
        let Job { ticket, session, queued, ms, .. } = &*self.job;
        (self.act, *ticket, session.as_deref(), ticket.is_none().then(|| [*queued, *ms].map(|ms| ms.map(f64::to_bits))))
    }
}

impl PartialEq for Told {
    fn eq(&self, other: &Self) -> bool {
        self.id() == other.id()
    }
}

impl Eq for Told {}

impl Hash for Told {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id().hash(state);
    }
}

/// The events told so far, each job's newest.
pub struct Heard(HashMap<Told, f64>);

impl Heard {
    /// `events` as they come, the oldest first.
    pub fn of(events: &[Event]) -> Self {
        Self(events.iter().map(|event| (Told::of(event), event.ms)).collect())
    }

    /// Whether `event` is news after an answer of the time `since`. Older jobs come later than newer ones, when the
    /// Cube asks for them: those are none.
    pub fn is_new(&self, event: &Event, since: f64) -> bool {
        event.known > since - LATE_MS && self.0.get(&Told::of(event)).is_none_or(|told| event.ms > told + LATE_MS)
    }
}

/// A job at one time.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub job: Arc<Job>,
    pub stand: Stand,
    pub slot: usize,
    /// Its CPUs by number now, its places in a replay. Fewer than `cpu` if they are not known.
    pub cpus: Vec<u32>,
    /// What it may have held then.
    pub cpu: Span<u32>,
    pub memory_mib: Span<u64>,
    /// CPUs in use. Not known of an earlier time.
    pub used: Option<f64>,
}

/// The machine's jobs at one time.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Moment {
    pub jobs: Vec<Placed>,
    /// The CPUs jobs are placed on, by number, and how many of them Borg leaves free.
    pub ids: Vec<u32>,
    /// `ids` are the CPUs' numbers, not just places.
    pub exact: bool,
    /// CPUs held by jobs that the queue does not list one by one.
    pub taken: Vec<u32>,
    pub spare: usize,
    pub sums: Sums,
}

/// The counters. All of them are the scheduler's own numbers, or sums over the jobs that ran then.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sums {
    pub cpu: Span<u32>,
    pub of_cpu: u32,
    pub memory_mib: Span<u64>,
    pub of_mib: u64,
    pub running: usize,
    pub waiting: usize,
    pub left: usize,
    /// The CPUs that borrowers were told to use, on top of `cpu`.
    pub lent: u32,
}

/// What can be said of the jobs at a time.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Look {
    /// No answer yet, or scheduling is off and nothing runs: the Cube is as it is without jobs.
    #[default]
    Nothing,
    Known(Moment),
    /// A share would be a guess: why.
    Unknown(&'static str),
}

/// When a finished or running job took and gave back what it had.
struct Stay {
    job: Arc<Job>,
    slot: usize,
    queued: f64,
    started: f64,
    /// When it got CPUs of its own.
    own: f64,
    end: f64,
    seats: Vec<u16>,
}

/// What tells a job from the others.
pub type Key = (Option<u64>, Option<String>);

pub fn key(job: &Job) -> Key {
    (job.ticket, job.session.clone())
}

/// The jobs of the record and of the queue on one clock.
#[derive(Default)]
pub struct Replay {
    machine: Option<Arc<Machine>>,
    slots: Vec<usize>,
    stays: Vec<Stay>,
    /// In order of time.
    events: Vec<Event>,
    /// When anything about the jobs changes, in order.
    turns: Vec<f64>,
    span: Option<(f64, f64)>,
}

fn stay(job: &Arc<Job>, slot: usize) -> Option<Stay> {
    let end = if job.state.live() { f64::INFINITY } else { job.released.or(job.ended).or(job.ms)? };
    // One that never started waited until it gave up.
    let started = job.started.unwrap_or(end);
    let own = if job.borrows { end } else { job.held_from().unwrap_or(end).min(end) };
    Some(Stay { job: job.clone(), slot, queued: job.queued.unwrap_or(started), started, own, end, seats: Vec::new() })
}

/// Gives each stay places for the time it held CPUs: the lowest ones that are free then.
fn seat(stays: &mut [Stay]) {
    let mut turns: Vec<(f64, bool, usize)> = Vec::new();
    for (i, stay) in stays.iter().enumerate().filter(|(_, stay)| stay.own < stay.end) {
        turns.extend([(stay.own, true, i), (stay.end, false, i)]);
    }
    // At one time, places are given back first.
    turns.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let (mut free, mut next) = (BinaryHeap::new(), 0u16);
    for (_, takes, i) in turns {
        let stay = &mut stays[i];
        if !takes {
            free.extend(stay.seats.iter().copied().map(Reverse));
            continue;
        }
        // A place it may have had is not shown as a free one.
        let count = stay.job.bounds.map_or(0, |held| held.cpu.most);
        for _ in 0..count {
            let seat = free.pop().map(|Reverse(seat)| seat).or_else(|| {
                let new = next;
                next = next.checked_add(1)?;
                Some(new)
            });
            stay.seats.extend(seat);
        }
        stay.seats.sort_unstable();
    }
}

fn events(stays: &[Stay]) -> Vec<Event> {
    let mut all = Vec::new();
    for stay in stays {
        let mut add = |ms: f64, act: Act| {
            let known = if act == Act::Ended { stay.job.ms.map_or(ms, |at| at.max(ms)) } else { ms };
            all.push(Event { ms, act, known, job: stay.job.clone(), seat: stay.seats.first().copied(), slot: stay.slot });
        };
        let live = stay.job.state.live();
        if stay.job.queued.is_some() && (stay.job.state == State::Waiting || stay.started.min(stay.end) - stay.queued >= QUEUED_MS) {
            add(stay.queued, Act::Queued);
        }
        if stay.job.started.is_some() {
            add(stay.started, Act::Started);
        }
        if !live {
            add(stay.job.ended.unwrap_or(stay.end), Act::Ended);
        }
    }
    all.sort_by(|a, b| a.ms.total_cmp(&b.ms));
    all
}

impl Replay {
    /// Takes the newest answers; `slot` is the colour of a job's drone.
    pub fn take(&mut self, machine: Option<Arc<Machine>>, record: &Record, slot: impl Fn(&Job) -> usize) {
        let queue = machine.as_ref().map(|m| m.queue.jobs.as_slice()).unwrap_or_default();
        self.slots = queue.iter().map(|job| slot(job)).collect();
        let ended = |job: &Job| ended_as(job, record.jobs()).is_some();
        let live = queue.iter().zip(&self.slots).filter(|(job, _)| !ended(job)).filter_map(|(job, slot)| stay(job, *slot));
        self.stays = record.jobs().iter().filter_map(|job| stay(job, slot(job))).chain(live).collect();
        seat(&mut self.stays);
        self.events = events(&self.stays);
        self.turns = self.stays.iter().flat_map(|stay| [stay.queued, stay.started, stay.own, stay.job.ended.unwrap_or(stay.end), stay.end]).collect();
        self.turns.sort_by(f64::total_cmp);
        self.span = record.span();
        self.machine = machine;
    }

    pub fn events(&self) -> &[Event] {
        &self.events
    }

    /// Whether the jobs at `to` may differ from those at `from`.
    pub fn turned(&self, from: f64, to: f64) -> bool {
        let at = |ms: f64| self.turns.partition_point(|turn| *turn <= ms);
        at(from) != at(to)
    }

    /// The newest event of a job.
    pub fn find(&self, wanted: &Key) -> Option<&Arc<Job>> {
        self.events.iter().rev().map(|event| &event.job).find(|job| key(job) == *wanted)
    }

    pub fn machine(&self) -> Option<&Arc<Machine>> {
        self.machine.as_ref()
    }

    /// Those after `from`, up to `to`.
    pub fn between(&self, from: f64, to: f64) -> &[Event] {
        let at = |ms: f64| self.events.partition_point(|event| event.ms <= ms);
        self.events.get(at(from)..at(to)).unwrap_or_default()
    }

    /// The jobs of now, or of the time `at`.
    pub fn look(&self, at: Option<f64>) -> Look {
        let Some(machine) = &self.machine else { return Look::Nothing };
        match at {
            None => now(machine, &self.slots),
            Some(ms) => self.then(machine, ms),
        }
    }

    fn then(&self, machine: &Machine, ms: f64) -> Look {
        // A job that runs now may have held a share then, and only the queue knows it.
        if let Some(why) = unreadable(&machine.queue) {
            return Look::Unknown(why);
        }
        let Some(pool) = &machine.capacity else { return Look::Unknown(SETTINGS) };
        if machine.history == Reading::Unreadable {
            return Look::Unknown("the finished jobs cannot be read");
        }
        if self.stays.is_empty() && machine.scheduling != Setting::On {
            return Look::Nothing;
        }
        if self.span.is_none_or(|(from, _)| ms < from) {
            return Look::Unknown("the jobs of this time are not loaded");
        }
        let jobs: Vec<_> = self.stays.iter().filter_map(|stay| placed(stay, ms)).collect();
        // Places are the first ones of the ring, whatever the numbers of its CPUs.
        let most = jobs.iter().flat_map(|job| &job.cpus).max().map_or(0, |seat| seat + 1);
        let places = u32::try_from(pool.cpu_ids.len()).unwrap_or(u32::MAX).max(pool.cpu).max(most);
        // One that borrows reserves its memory like any other, and no CPU.
        let own = || jobs.iter().filter(|job| job.stand != Stand::Borrows);
        let sums = Sums {
            cpu: own().map(|job| job.cpu).sum(),
            of_cpu: pool.cpu,
            memory_mib: jobs.iter().map(|job| job.memory_mib).sum(),
            of_mib: pool.memory_mib,
            lent: jobs.iter().filter(|job| job.stand == Stand::Borrows).map(|job| job.cpu.most).sum(),
            ..count(&jobs)
        };
        let spare = pool.cpu_ids.len().saturating_sub(pool.cpu as usize);
        Look::Known(Moment { jobs, ids: (0..places).collect(), exact: false, taken: Vec::new(), spare, sums })
    }
}

const SETTINGS: &str = "how much Borg may hand out is not known";

/// Why nothing can be said of the jobs that run now.
fn unreadable(queue: &Queue) -> Option<&'static str> {
    match queue.missing {
        _ if !queue.readable => Some("the queue cannot be read"),
        Some(_) => Some("the queue was lost and is filling again"),
        None => None,
    }
}

/// How many jobs stand how.
fn count(jobs: &[Placed]) -> Sums {
    let of = |stand: Stand| jobs.iter().filter(move |job| job.stand == stand);
    Sums {
        running: of(Stand::Holds).chain(of(Stand::Borrows)).count(),
        waiting: of(Stand::Waits).count(),
        left: of(Stand::LeftOver).count(),
        ..Sums::default()
    }
}

/// What a job did at `ms`, if it was there.
fn placed(stay: &Stay, ms: f64) -> Option<Placed> {
    if ms < stay.queued || ms >= stay.end {
        return None;
    }
    let left = stay.job.ended.is_some_and(|ended| ms >= ended) && stay.job.outlived().is_some();
    let stand = match () {
        () if ms < stay.started => Stand::Waits,
        () if ms < stay.own => Stand::Borrows,
        () if left => Stand::LeftOver,
        () => Stand::Holds,
    };
    let bounds = stay.job.bounds.filter(|_| stand != Stand::Waits).unwrap_or_default();
    let holds = matches!(stand, Stand::Holds | Stand::LeftOver);
    Some(Placed {
        job: stay.job.clone(),
        stand,
        slot: stay.slot,
        cpus: if holds { stay.seats.iter().copied().map(u32::from).collect() } else { Vec::new() },
        cpu: bounds.cpu,
        memory_mib: bounds.memory_mib,
        used: None,
    })
}

/// A job of the queue as it stands.
fn standing(job: &Arc<Job>, slot: usize) -> Placed {
    let stand = match job.state {
        State::Waiting => Stand::Waits,
        _ if job.borrows => Stand::Borrows,
        State::LeftOver => Stand::LeftOver,
        _ => Stand::Holds,
    };
    let held = job.reserved.as_ref().filter(|_| stand != Stand::Borrows);
    let cpu = held.map(|held| held.cpu).or(job.share.map(|share| share.cpu)).unwrap_or(0);
    let memory_mib = job.reserved.as_ref().and_then(|held| held.memory_mib).unwrap_or(0);
    Placed {
        job: job.clone(),
        stand,
        slot,
        cpus: held.map(|held| held.cpu_ids.clone()).unwrap_or_default(),
        cpu: Span::just(cpu),
        memory_mib: Span::just(memory_mib),
        used: job.used.cpu_milli.map(|milli| milli as f64 / 1000.0),
    }
}

/// The queue as it is. A ring is drawn only where every CPU's state is known.
fn now(machine: &Machine, slots: &[usize]) -> Look {
    let queue = &machine.queue;
    if let Some(why) = unreadable(queue) {
        return Look::Unknown(why);
    }
    if queue.jobs.is_empty() && machine.scheduling != Setting::On {
        return Look::Nothing;
    }
    let Some(pool) = &machine.capacity else { return Look::Unknown(SETTINGS) };
    let jobs: Vec<_> = queue.jobs.iter().zip(slots).map(|(job, slot)| standing(job, *slot)).collect();
    // A job may hold a CPU that the settings no longer give out.
    let mut ids: Vec<u32> = pool.cpu_ids.iter().chain(&queue.reserved.cpu_ids).chain(jobs.iter().flat_map(|job| &job.cpus)).copied().collect();
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() {
        return Look::Unknown("no CPU may be given to jobs");
    }
    let taken = queue.reserved.cpu_ids.iter().filter(|id| !jobs.iter().any(|job| job.cpus.contains(id))).copied().collect();
    let (cpu, memory_mib) = (queue.reserved.cpu, queue.reserved.memory_mib.unwrap_or(0));
    let sums = Sums { cpu: Span::just(cpu), of_cpu: pool.cpu, memory_mib: Span::just(memory_mib), of_mib: pool.memory_mib, lent: queue.lent, ..count(&jobs) };
    let spare = pool.cpu_ids.len().saturating_sub(pool.cpu as usize);
    Look::Known(Moment { jobs, ids, exact: true, taken, spare, sums })
}

#[cfg(test)]
mod tests {
    use super::super::tests::{LIVE, finished, ran};
    use super::super::{Bounds, Past, parse};
    use super::*;

    fn record(jobs: Vec<Job>) -> Record {
        let mut record = Record::default();
        record.take(&Past { from: 0.0, to: 100_000.0, jobs: jobs.into_iter().rev().map(Arc::new).collect(), ..Past::default() });
        record
    }

    fn replay(json: &str, jobs: Vec<Job>) -> Replay {
        let mut replay = Replay::default();
        replay.take(Some(Arc::new(parse(json).unwrap().0)), &record(jobs), |job| usize::from(job.ticket == Some(2)));
        replay
    }

    fn known(look: Look) -> Moment {
        match look {
            Look::Known(moment) => moment,
            other => panic!("{other:?}"),
        }
    }

    fn seats(moment: &Moment) -> Vec<(u64, Stand, Vec<u32>)> {
        moment.jobs.iter().map(|job| (job.job.ticket.unwrap(), job.stand, job.cpus.clone())).collect()
    }

    const IDLE: &str = r#"{"now_ms":100000,"range":{"from_ms":1,"to_ms":100000},"scheduling":"on",
        "capacity":{"cpu":3,"cpu_ids":[0,1,8,9],"memory_mib":100},"queue":{"state":"ok"},"history":{"state":"ok"}}"#;

    #[test]
    fn now_is_what_the_queue_says() {
        let live = LIVE.replace(r#""cpu_ids":[0,1],"memory_mib":51200"#, r#""cpu_ids":[0,1,2,3],"memory_mib":51200"#);
        let moment = known(replay(&live, Vec::new()).look(None));
        assert_eq!(seats(&moment), [(1, Stand::Holds, vec![0, 1]), (2, Stand::LeftOver, vec![]), (3, Stand::Waits, vec![])]);
        assert_eq!((moment.ids, moment.jobs[0].used), (vec![0, 1, 2, 3], Some(0.3)));
        let sums = moment.sums;
        assert_eq!((sums.cpu, sums.of_cpu, sums.running, sums.left, sums.waiting, sums.lent), (Span::just(14), 15, 1, 1, 1, 0));
    }

    #[test]
    fn a_borrower_adds_to_no_sum_of_what_is_reserved() {
        let borrows = r#"{"range":{"from_ms":1,"to_ms":2},"scheduling":"on","capacity":{"cpu":3,"cpu_ids":[0,1,2,3],"memory_mib":100},
            "queue":{"state":"ok","reserved":{"cpu":2,"cpu_ids":[1,2],"memory_mib":20},"lent":2,"jobs":[
                {"ticket":1,"phase":"running","cpu":2,"memory_mib":10,"reserved":{"cpu":2,"cpu_ids":[1,2],"memory_mib":10}},
                {"ticket":2,"phase":"running","cpu":2,"memory_mib":10,"borrows":true,"reserved":{"cpu":0,"cpu_ids":[],"memory_mib":10}}]},
            "history":{"state":"empty"}}"#;
        let moment = known(replay(borrows, Vec::new()).look(None));
        assert_eq!(seats(&moment), [(1, Stand::Holds, vec![1, 2]), (2, Stand::Borrows, vec![])]);
        assert_eq!((moment.sums.cpu, moment.sums.lent, moment.sums.running, moment.jobs[1].cpu), (Span::just(2), 2, 2, Span::just(2)));
        let mut then = finished(
            r#"{"ms":9000,"ticket":5,"queued_ms":0,"started_ms":1000,"ended_ms":9000,"released_ms":9000,"share":{"cpu":2,"memory_mib":7},"largest":{"cpu":2,"memory_mib":7},"borrowed_ms":3000,"exit":0,"outcome":"finished"}"#,
        );
        let at = |job: &Job, ms: f64| known(replay(IDLE, vec![job.clone()]).look(Some(ms)));
        assert_eq!(seats(&at(&then, 2000.0)), [(5, Stand::Borrows, vec![])]);
        assert_eq!((at(&then, 2000.0).sums.cpu, at(&then, 2000.0).sums.lent, at(&then, 2000.0).sums.memory_mib), (Span::just(0), 2, Span::just(7)));
        assert_eq!((seats(&at(&then, 5000.0)), at(&then, 5000.0).sums.cpu), (vec![(5, Stand::Holds, vec![0, 1])], Span::just(2)));
        then.borrowed = Some(8000.0);
        assert_eq!(at(&then, 8999.0).sums.cpu, Span::just(0), "it never had its own");
    }

    #[test]
    fn an_earlier_time_gives_each_job_places_of_its_own() {
        let replay = replay(IDLE, vec![ran(1, 1000, 3000, 2, 1), ran(2, 2000, 5000, 1, 1), ran(3, 3000, 6000, 2, 1)]);
        let at = |ms: f64| known(replay.look(Some(ms)));
        assert_eq!(seats(&at(2500.0)), [(1, Stand::Holds, vec![0, 1]), (2, Stand::Holds, vec![2])]);
        assert_eq!(seats(&at(3000.0)), [(2, Stand::Holds, vec![2]), (3, Stand::Holds, vec![0, 1])], "given back before it is taken");
        assert_eq!((at(2500.0).sums.cpu, at(2500.0).sums.memory_mib, at(2500.0).jobs[1].slot), (Span::just(3), Span::just(2), 1));
        assert_eq!((at(2500.0).ids, at(2500.0).spare), (vec![0, 1, 2, 3], 1), "places, not CPU numbers");
        assert_eq!(seats(&at(995.0)), [(1, Stand::Waits, vec![])]);
        assert!(at(7000.0).jobs.is_empty());
        assert!(replay.turned(1500.0, 2000.0) && !replay.turned(2000.0, 2500.0));
    }

    /// The settings gave out more CPUs then.
    #[test]
    fn a_ring_grows_with_what_was_held() {
        let moment = known(replay(IDLE, vec![ran(1, 1000, 3000, 6, 1)]).look(Some(2000.0)));
        assert_eq!((moment.ids.len(), moment.sums.cpu, moment.sums.of_cpu), (6, Span::just(6), 3));
    }

    /// For how long it held how many is not on record: neither number is said to be the one of this time, and no CPU it
    /// may have held is shown as a free one.
    #[test]
    fn a_share_that_changed_is_shown_between_its_bounds() {
        fn span<T>(least: T, most: T) -> Span<T> {
            Span { least, most, open: false }
        }
        let changed = Job { bounds: Some(Bounds { cpu: span(2, 8), memory_mib: span(1, 4) }), ..ran(1, 1000, 3000, 8, 1) };
        let moment = known(replay(IDLE, vec![changed, ran(2, 1500, 4000, 1, 1)]).look(Some(2000.0)));
        assert_eq!((moment.sums.cpu, moment.sums.memory_mib), (span(3, 9), span(2, 5)));
        assert_eq!((moment.jobs[0].cpus.len(), moment.jobs[1].cpus.as_slice()), (8, [8].as_slice()));
        // A job that still runs, raised from 4 to 10: the queue knows only what it holds now.
        let raised = LIVE
            .replace(r#""cpu":10,"memory_mib":8192,"reserved""#, r#""cpu":10,"memory_mib":8192,"asked":{"cpu":4,"memory_mib":1},"reserved""#)
            .replace(r#""smallest":{"cpu":10,"#, r#""smallest":{"cpu":4,"#);
        let replay = replay(&raised, vec![ran(9, 1000, 3000, 1, 1)]);
        assert_eq!((known(replay.look(Some(30_000.0))).jobs[0].cpu, known(replay.look(None)).jobs[0].cpu), (span(4, 10), span(10, 10)));
    }

    /// Raised for a while and back at what it asked for: a replay says neither that it held just that, nor that a CPU it
    /// may have held was free. Now it is known.
    #[test]
    fn a_live_share_that_came_back_is_open_in_a_replay() {
        let live = |largest: &str| {
            let mut replay = Replay::default();
            let json = LIVE.replace(r#""largest":{"cpu":10,"memory_mib":8192}"#, &format!(r#""largest":{largest}"#));
            replay.take(Some(Arc::new(parse(&json).unwrap().0)), &record(vec![ran(9, 1000, 3000, 1, 1)]), |_| 0);
            [Some(30_000.0), None].map(|at| known(replay.look(at)).sums)
        };
        let open = |sums: &Sums| (sums.cpu.open, sums.memory_mib.open);
        let [then, now] = live("{}");
        assert_eq!((open(&then), open(&now), then.cpu.least, now.cpu), ((true, true), (false, false), 14, Span::just(14)));
        assert_eq!(open(&live(r#"{"cpu":10}"#)[0]), (false, true), "each for itself");
        assert_eq!(open(&live(r#"{"cpu":10,"memory_mib":8192}"#)[0]), (false, false));
    }

    #[test]
    fn what_happened_is_in_order_of_time() {
        let mut waited = ran(1, 5000, 9000, 1, 1);
        (waited.queued, waited.state) = (Some(2000.0), State::Failed);
        let replay = replay(IDLE, vec![ran(2, 3000, 6000, 1, 1), waited]);
        let all: Vec<_> = replay.events().iter().map(|e| (e.ms, (e.job.ticket, e.act), e.failed())).collect();
        let id = |ticket: u64, act| (Some(ticket), act);
        assert_eq!(
            all,
            [
                (2000.0, id(1, Act::Queued), false),
                (3000.0, id(2, Act::Started), false),
                (5000.0, id(1, Act::Started), false),
                (6000.0, id(2, Act::Ended), false),
                (9000.0, id(1, Act::Ended), true)
            ]
        );
        assert_eq!(replay.between(3000.0, 6000.0).len(), 2, "after the first, up to the last");
        assert_eq!(replay.between(6000.0, 3000.0).len(), 0);
    }

    /// The answer with its end came before the one without it in the queue.
    #[test]
    fn a_job_that_ended_is_not_there_twice() {
        let end = Job { session: Some("s-1".into()), ..ran(1, 20_000, 90_000, 2, 1) };
        let replay = replay(LIVE, vec![end]);
        assert_eq!(replay.events().iter().filter(|e| (e.job.ticket, e.act) == (Some(1), Act::Started)).count(), 1);
    }

    #[test]
    fn a_share_that_would_be_a_guess_is_not_shown() {
        let look = |json: &str, at: Option<f64>| replay(json, Vec::new()).look(at);
        let unknown = |json: String, at| matches!(look(&json, at), Look::Unknown(_));
        assert_eq!(Replay::default().look(None), Look::Nothing);
        // A job that runs now may have held CPUs at any earlier time.
        for (queue, at) in [r#"{"state":"unreadable"}"#, r#"{"state":"ok","missing":7}"#].into_iter().flat_map(|queue| [(queue, None), (queue, Some(5.0))]) {
            assert!(unknown(IDLE.replace(r#""queue":{"state":"ok"}"#, &format!(r#""queue":{queue}"#)), at), "{queue} {at:?}");
        }
        assert!(unknown(IDLE.replace("capacity", "nothing"), None) && unknown(IDLE.replace("capacity", "nothing"), Some(5.0)));
        assert!(unknown(IDLE.replace(r#""history":{"state":"ok"}"#, r#""history":{"state":"unreadable"}"#), Some(5.0)));
        assert!(unknown(IDLE.to_owned(), Some(-5.0)), "before the jobs that are loaded");
        assert!(unknown(IDLE.replace("[0,1,8,9]", "[]").replace(r#""cpu":3"#, r#""cpu":0"#), None), "no CPU at all");
        let off = IDLE.replace(r#""scheduling":"on""#, r#""scheduling":"off""#);
        assert_eq!([look(&off, None), look(&off, Some(5.0))], [Look::Nothing, Look::Nothing]);
        let free = known(look(IDLE, None));
        assert_eq!((free.ids, free.spare, free.sums.cpu), (vec![0, 1, 8, 9], 1, Span::just(0)));
    }

    #[test]
    fn a_job_that_starts_is_news_also_with_a_ticket_an_older_one_had() {
        let of = |job: Job| {
            let mut replay = Replay::default();
            replay.take(None, &record(vec![job]), |_| 0);
            replay.events().to_vec()
        };
        let old = of(ran(9, 100_000, 160_000, 1, 1));
        let heard = Heard::of(&old);
        let news = |events: &[Event], since: f64| events.iter().filter(|event| heard.is_new(event, since)).count();
        assert_eq!(news(&old, 160_000.0), 0, "told already");
        let moved = of(ran(9, 100_900, 160_000, 1, 1));
        assert_eq!(news(&moved, 100_000.0), 0, "the same job, its start a moment off");
        let again = of(ran(9, 900_000, 960_000, 1, 1));
        assert_eq!(news(&again, 900_000.0), 2, "started and ended");
        assert_eq!(news(&again, 990_000.0), 0, "an older job that was asked for later");
        // What it left behind held the share for 40 s more: its end is on record only then. Its start was told when it began.
        let mut left = ran(10, 900_000, 1_000_000, 1, 1);
        (left.ended, left.state) = (Some(960_000.0), State::Failed);
        let ended: Vec<_> = of(left).into_iter().filter(|event| heard.is_new(event, 995_000.0)).map(|event| (event.act, event.ms)).collect();
        assert_eq!(ended, [(Act::Ended, 960_000.0)]);
    }

    /// Two that were refused have no ticket, and after a loss of the queue two drones may have had the same one.
    #[test]
    fn jobs_that_end_close_together_are_each_news() {
        let refused = |session: &str, ms: u64| finished(&format!(r#"{{"ms":{ms},"session":"{session}","queued_ms":{},"outcome":"refused"}}"#, ms - 5));
        let of = |jobs: Vec<Job>| {
            let mut replay = Replay::default();
            replay.take(None, &record(jobs), |_| 0);
            replay.events().to_vec()
        };
        let one = |session: &str| Job { session: Some(session.into()), ..ran(1, 49_000, 52_000, 1, 1) };
        let heard = Heard::of(&of(vec![refused("s-1", 50_000), one("s-1")]));
        let all = of(vec![refused("s-1", 50_000), refused("s-2", 53_000), one("s-1"), one("s-2"), refused("s-1", 56_000)]);
        let mut news: Vec<_> = all.iter().filter(|event| heard.is_new(event, 50_500.0)).map(|e| (e.job.session.as_deref(), e.job.ticket, e.act)).collect();
        news.sort_by_key(|(session, ticket, act)| (*ticket, *session, *act == Act::Ended));
        let (a, b) = (Some("s-1"), Some("s-2"));
        assert_eq!(news, [(a, None, Act::Ended), (b, None, Act::Ended), (b, Some(1), Act::Started), (b, Some(1), Act::Ended)]);
    }
}
