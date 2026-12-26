//! What the page knows of this machine's local jobs, and the one loop that asks for it. The Scheduling tab and the
//! Cube share it, so there is one request at a time whichever of them is open, at the pace of jobs/pace.rs: none
//! while the page is hidden, or while neither is open. The tab asks for the lists and sums of its range, the Cube
//! for the finished jobs of the last days that it plays again (jobs/record.rs); each keeps what the other loads.

use std::sync::Arc;
use std::time::Duration;

use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::api::{Data, Miss, body};
use crate::jobs::groups::{By, Pick, drone_key};
use crate::jobs::pace::{Ask, Pace, Shown};
use crate::jobs::record::Record;
use crate::jobs::timeline::COLOURS;
use crate::jobs::{Back, Job, Machine, Past, Reading, Sought, ended_as, parse, seek_from, sighted};
use crate::util::{DAY_MS, day_start, local_day_key, now_ms};

pub const MINUTE_MS: f64 = 60_000.0;
/// Protocol: the server takes at most 30 days, so a minute less, for the time the request takes.
pub const MOST_MS: f64 = 30.0 * DAY_MS - MINUTE_MS;
/// Display: the finished jobs the Cube asks for first, ms: what it plays when it opens (views/cube.rs `CATCHUP_MS`).
const FIRST_MS: f64 = 8.0 * 60.0 * MINUTE_MS;
/// Display: how far back the Cube then asks for them, ms: its timeline.
const WEEK_MS: f64 = 7.0 * DAY_MS;
/// Guard: a job is on record a moment after the time it carries.
const OVERLAP_MS: f64 = 10_000.0;

/// The time the lists, sums and charts of the tab cover.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Range {
    /// Up to now, this many ms.
    Last(f64),
    /// One local day, by its number.
    Day(i64),
}

impl Range {
    pub fn bounds(self, now: f64) -> (f64, f64) {
        match self {
            Range::Last(ms) => (now - ms, now),
            Range::Day(n) => (day_start(n), day_start(n + 1).min(now)),
        }
    }

    /// It ended before now, so no job is added to it.
    pub fn fixed(self, now: f64) -> bool {
        matches!(self, Range::Day(n) if day_start(n + 1) <= now)
    }

    /// Too long for a bar per job: shown by day.
    pub fn long(self) -> bool {
        matches!(self, Range::Last(ms) if ms > DAY_MS)
    }

    fn query(self, now: f64) -> String {
        let (from, to) = self.bounds(now);
        if self.fixed(now) { between(from, to) } else { format!("?from={from:.0}") }
    }
}

async fn fetch(query: String) -> Result<(Machine, Past), Miss> {
    body(format!("/api/schedule{query}")).await.and_then(|text| parse(&text).ok_or(Miss::Failed))
}

/// A range that is over, with the jobs that began in it and ended up to a day later: the server lists a job
/// where it ended.
async fn fetch_over(query: String, now: f64) -> Result<(Machine, Past), Miss> {
    let (machine, mut past) = fetch(query).await?;
    let mut back = Back::new(past.to, (past.to + DAY_MS).min(now));
    while let Some((from, to)) = back.next() {
        let (_, page) = fetch(between(from, to)).await?;
        past.later.extend(past.crossing(&page.jobs));
        back.read(&page);
    }
    Ok((machine, past))
}

fn between(from: f64, to: f64) -> String {
    format!("?from={from:.0}&to={to:.0}")
}

/// What one look at the server brought.
struct Answer {
    machine: Machine,
    past: Past,
    /// How the open job ended, if it did.
    ended: Option<Arc<Job>>,
    sought: Option<Sought>,
}

/// Which view looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Looks {
    /// At the lists and sums of a range.
    Lists,
    /// At the jobs of now and the last days.
    Replay,
}

/// What the two views show and how it is asked for.
#[derive(Clone, Copy)]
pub struct Board {
    pub machine: RwSignal<Option<Arc<Machine>>>,
    pub past: RwSignal<Option<Arc<Past>>>,
    /// The range `past` is of, and the one that is wanted.
    pub shown: RwSignal<Range>,
    pub range: RwSignal<Range>,
    /// Why the last request got no answer.
    pub miss: RwSignal<Option<Miss>>,
    /// The server's time, ms, set each second.
    pub clock: RwSignal<f64>,
    /// The day it is, for texts that leave it out.
    pub today: Memo<(u32, u32, u32)>,
    /// The server's time of the last answer that held the finished jobs.
    looked: StoredValue<Option<f64>>,
    /// What to add to the browser's clock for the server's.
    skew: StoredValue<f64>,
    pace: StoredValue<Pace>,
    /// Which view is open, if one is.
    looks: StoredValue<Option<Looks>>,
    /// The finished jobs up to now, for the Cube, and a number that grows when they change.
    pub record: StoredValue<Record>,
    pub recorded_at: RwSignal<u32>,
    pub by: RwSignal<By>,
    pub pick: RwSignal<Option<Pick>>,
    /// The job whose details are open.
    /// As last seen: a live one is replaced by each answer that has it.
    pub open: RwSignal<Option<Arc<Job>>>,
    /// How far its end was looked for, once it left the queue.
    sought: StoredValue<Option<Sought>>,
    /// Older jobs of the range are on their way.
    pub older: RwSignal<bool>,
    /// Drones in the order they were first seen: a drone keeps its colour while the page is open.
    drones: StoredValue<Vec<String>>,
}

impl Board {
    pub fn new() -> Self {
        let first = Range::Last(60.0 * MINUTE_MS);
        let clock = RwSignal::new(now_ms());
        Self {
            machine: RwSignal::new(None),
            past: RwSignal::new(None),
            shown: RwSignal::new(first),
            range: RwSignal::new(first),
            miss: RwSignal::new(None),
            clock,
            today: Memo::new(move |_| local_day_key(clock.get())),
            looked: StoredValue::new(None),
            skew: StoredValue::new(0.0),
            pace: StoredValue::new(Pace::default()),
            looks: StoredValue::new(None),
            record: StoredValue::new(Record::default()),
            recorded_at: RwSignal::new(0),
            by: RwSignal::new(By::Drone),
            pick: RwSignal::new(None),
            open: RwSignal::new(None),
            sought: StoredValue::new(None),
            older: RwSignal::new(false),
            drones: StoredValue::new(Vec::new()),
        }
    }

    /// The colour of a job's drone.
    pub fn slot(self, job: &Job) -> usize {
        self.slot_of(&drone_key(job))
    }

    pub fn slot_of(self, key: &str) -> usize {
        self.drones.with_value(|known| known.iter().position(|drone| drone == key)).map_or(COLOURS, |at| at.min(COLOURS))
    }

    fn meet(self, keys: impl Iterator<Item = String>) {
        self.drones.update_value(|known| {
            for key in keys {
                if !known.contains(&key) {
                    known.push(key);
                }
            }
        });
    }

    /// What the timeline draws: live jobs, then the finished ones that are loaded.
    pub fn jobs(self) -> Vec<Arc<Job>> {
        let mut jobs = self.machine.with(|m| m.as_ref().map(|m| m.queue.jobs.clone()).unwrap_or_default());
        self.past.with(|p| jobs.extend(p.iter().flat_map(|p| p.list().chain(&p.later)).cloned()));
        jobs
    }

    /// The finished jobs can be read: without them a count of 0 would be a guess.
    pub fn recorded(self) -> bool {
        self.machine.with(|m| m.as_ref().is_some_and(|m| m.history != Reading::Unreadable))
    }

    pub fn server_now(self) -> f64 {
        now_ms() + self.skew.get_value()
    }

    /// Once a second: the clock goes on, and what is due is asked for. Nothing while the page is hidden.
    fn beat(self) {
        if document().hidden() {
            return;
        }
        if self.miss.get_untracked().is_none() {
            self.clock.set(self.server_now());
        }
        if self.pace.try_update_value(|pace| pace.give_up(now_ms())) == Some(true) {
            self.miss.set(Some(Miss::Failed));
        }
        self.ask();
    }

    fn state(self) -> Shown {
        let range = self.range.get_untracked();
        Shown {
            busy: self.machine.with_untracked(|m| m.as_ref().is_some_and(|m| !m.queue.jobs.is_empty())),
            fresh: self.past.with_untracked(|p| p.as_ref().is_some_and(|p| !p.fresh.is_empty())),
            long: range.long(),
            bare: self.looks.get_value() != Some(Looks::Lists),
            back: self.older_wanted().is_some(),
            fixed: range == self.shown.get_untracked() && self.closed(),
        }
    }

    /// The range shown is over, and was read after it was: no job is added to it any more.
    fn closed(self) -> bool {
        let (range, now) = (self.shown.get_untracked(), self.server_now());
        range.fixed(now) && self.past.with_untracked(|p| p.as_ref().is_some_and(|p| p.to >= range.bounds(now).1))
    }

    /// The older jobs the Cube still wants.
    fn older_wanted(self) -> Option<(f64, f64)> {
        let start = self.server_now() - WEEK_MS;
        self.looks.get_value().filter(|looks| *looks == Looks::Replay).and_then(|_| self.record.with_value(|record| record.wants(start)))
    }

    /// Every request but "Load older jobs" starts here, so none starts while the page is hidden or no view shows jobs.
    fn ask(self) {
        let Some(looks) = self.looks.get_value().filter(|_| !document().hidden()) else { return };
        let (now, shown) = (now_ms(), self.state());
        let next = self.pace.try_update_value(|pace| pace.next(now, shown).map(|ask| (ask, pace.begin(now, ask))));
        let Some(Some((ask, number))) = next else { return };
        let (range, server) = (self.range.get_untracked(), self.server_now());
        let query = match ask {
            Ask::Range => range.query(server),
            Ask::Now if looks == Looks::Replay => self.since_record(),
            Ask::Now => self.since(),
            Ask::Back => {
                let Some((from, to)) = self.older_wanted() else { return };
                between(from, to)
            }
        };
        let over = ask == Ask::Range && range.fixed(server);
        spawn_local(async move {
            let answer = self.look(query, over.then_some(server)).await;
            if self.pace.try_update_value(|pace| pace.end(number, answer.is_ok())) != Some(true) {
                return;
            }
            match answer {
                Ok(answer) => self.take(ask, (looks == Looks::Lists).then_some(range), answer),
                Err(miss) => self.miss.set(Some(miss)),
            }
            self.ask();
        });
    }

    /// One answer, with the end of the open job. `over` is the time now for a range that is over. The page may
    /// close the tab while it waits, so its values are only tried for.
    async fn look(self, query: String, over: Option<f64>) -> Result<Answer, Miss> {
        let (machine, past) = match over {
            Some(now) => fetch_over(query, now).await?,
            None => fetch(query).await?,
        };
        let (mut ended, mut sought) = (None, None);
        if let Some(open) = self.open.try_get_untracked().flatten().filter(|open| open.state.live()) {
            ended = ended_as(&open, &past.jobs).cloned();
            if ended.is_none() && machine.queue.find(&open).is_none() {
                (ended, sought) = self.seek(open, &machine).await?;
            }
        }
        Ok(Answer { machine, past, ended, sought })
    }

    /// Looks for the end of a job that left the queue. It may lie before the range, or behind more jobs than
    /// one answer lists.
    async fn seek(self, open: Arc<Job>, machine: &Machine) -> Result<(Option<Arc<Job>>, Option<Sought>), Miss> {
        let held = self.machine.try_get_untracked().flatten();
        let from = self.sought.try_with_value(|sought| seek_from(&open, held.as_deref(), sought.as_ref())).flatten();
        let Some((from, now)) = from.zip(machine.now) else { return Ok((None, None)) };
        // Not to be found yet: the next search starts at the same time.
        if machine.history == Reading::Unreadable || machine.queue.awaits(&open) {
            return Ok((None, Some((open, from))));
        }
        let mut back = Back::new((from - OVERLAP_MS).max(now - MOST_MS), now);
        while let Some((start, end)) = back.next() {
            let (then, page) = fetch(between(start, end)).await?;
            if then.history == Reading::Unreadable {
                return Ok((None, Some((open, from))));
            }
            if let Some(job) = ended_as(&open, &page.jobs) {
                return Ok((Some(job.clone()), None));
            }
            back.read(&page);
        }
        Ok((None, Some((open, now))))
    }

    /// Only the jobs that ended since the range was read, or since the last look if the range is over: one of
    /// them may have begun in it. A range long gone before the first list.
    fn since(self) -> String {
        let read = self.past.with_untracked(|p| p.as_ref().map(|p| p.to));
        let from = if self.closed() { self.looked.get_value().map(|ms| ms - OVERLAP_MS) } else { read };
        from.map_or_else(|| "?from=1&to=2".to_owned(), |from| format!("?from={:.0}", from.max(self.server_now() - MOST_MS)))
    }

    /// Only what ended since the Cube's jobs were read.
    fn since_record(self) -> String {
        let read = self.record.with_value(Record::span).map(|(_, to)| to - OVERLAP_MS);
        let first = self.server_now() - FIRST_MS;
        format!("?from={:.0}", read.unwrap_or(first).max(self.server_now() - WEEK_MS))
    }

    fn take_time(self, machine: &Machine) {
        let Some(now) = machine.now else { return };
        let skew = now - now_ms();
        // Display: the time an answer takes is no reason to let the clock jump.
        if (skew - self.skew.get_value()).abs() > 1000.0 {
            self.skew.set_value(skew);
        }
        if machine.history != Reading::Unreadable {
            self.looked.set_value(Some(now));
        }
    }

    /// `range` is the tab's, if the tab asked.
    fn take(self, ask: Ask, range: Option<Range>, answer: Answer) {
        let Answer { machine, past, ended, sought } = answer;
        self.take_time(&machine);
        self.meet(machine.queue.jobs.iter().map(|job| drone_key(job)));
        self.miss.set(None);
        // Finished jobs that cannot be read are none that did not run.
        let more = machine.history != Reading::Unreadable && self.record.try_update_value(|record| record.take(&past)) == Some(true);
        if more {
            self.meet(past.jobs.iter().map(|job| drone_key(job)));
        }
        batch(|| {
            if more {
                self.recorded_at.update(|n| *n = n.wrapping_add(1));
            }
            // Once the open job has ended, its details are those on record.
            let seen = self.open.with_untracked(|open| sighted(open.as_ref()?, &machine.queue, ended.as_ref()));
            if seen.is_some() {
                self.open.set(seen);
            }
            self.sought.set_value(sought);
            self.machine.set(Some(Arc::new(machine)));
            self.clock.set(self.server_now());
        });
        if let Some(range) = range {
            self.take_past(ask, range, past);
        }
    }

    fn take_past(self, ask: Ask, range: Range, past: Past) {
        match ask {
            Ask::Range if range == self.range.get_untracked() => self.take_range(range, past),
            Ask::Range | Ask::Back => {}
            // More ended than one answer lists, so jobs are missing between these and the list.
            Ask::Now if past.omitted > 0 => self.pace.update_value(Pace::range_changed),
            Ask::Now if self.closed() => self.take_crossing(&past.jobs),
            Ask::Now => self.take_fresh(past.jobs),
        }
    }

    fn take_range(self, range: Range, mut past: Past) {
        let top = past.by_drone.top.iter().map(|group| group.session.clone().or_else(|| group.name.clone()).unwrap_or_default());
        self.meet(top.collect::<Vec<_>>().into_iter());
        let same = range == self.shown.get_untracked();
        // What was loaded further back stays.
        if let Some(held) = self.past.get_untracked().filter(|_| same) {
            past.keep(&held);
        }
        batch(|| {
            self.shown.set(range);
            self.past.set(Some(Arc::new(past)));
        });
    }

    fn take_fresh(self, fresh: Vec<Arc<Job>>) {
        self.meet(fresh.iter().map(|job| drone_key(job)));
        self.past.maybe_update(|past| match past {
            Some(past) if past.fresh != fresh => {
                Arc::make_mut(past).fresh = fresh;
                true
            }
            _ => false,
        });
    }

    fn take_crossing(self, ended: &[Arc<Job>]) {
        self.past.maybe_update(|past| {
            let Some(past) = past else { return false };
            let more = past.crossing(ended);
            let any = !more.is_empty();
            if any {
                Arc::make_mut(past).later.extend(more);
            }
            any
        });
    }

    pub fn choose(self, range: Range) {
        if self.range.get_untracked() != range {
            self.range.set(range);
            self.pace.update_value(Pace::range_changed);
            self.ask();
        }
    }

    /// The next page of older jobs, up to and with the oldest one's own millisecond.
    pub fn load_older(self) {
        let edge = self.past.with_untracked(|p| p.as_ref().and_then(|p| p.complete_from()));
        let (Some(edge), false) = (edge, self.older.get_untracked()) else { return };
        let range = self.shown.get_untracked();
        let from = range.bounds(self.server_now()).0;
        self.older.set(true);
        spawn_local(async move {
            let answer = fetch(format!("?from={from:.0}&to={:.0}", edge + 1.0)).await;
            if self.older.try_set(false).is_some() {
                return;
            }
            match answer {
                Ok((_, page)) if self.shown.get_untracked() == range => self.past.update(|past| {
                    if let Some(past) = past {
                        Arc::make_mut(past).load(&page);
                    }
                }),
                Ok(_) => {}
                Err(miss) => self.miss.set(Some(miss)),
            }
        });
    }
}

/// The board of the page.
pub fn board() -> Board {
    expect_context::<Board>()
}

/// A view that shows jobs is open: it follows the change stream and the page's visibility, and beats once a second.
pub fn follow(b: Board, d: Data, looks: Looks) {
    b.looks.set_value(Some(looks));
    if looks == Looks::Lists {
        // What ended while the lists were not looked at is not in them.
        b.pace.update_value(Pace::range_changed);
    }
    let changed = move || _ = b.pace.try_update_value(Pace::changed);
    Effect::new(move |_| {
        d.schedule.track();
        d.live.track();
        changed();
    });
    let seen = window_event_listener_untyped("visibilitychange", move |_| {
        changed();
        b.beat();
    });
    let beat = set_interval_with_handle(move || b.beat(), Duration::from_secs(1));
    on_cleanup(move || {
        seen.remove();
        if let Ok(beat) = beat {
            beat.clear();
        }
        // The next view may be open already.
        _ = b.looks.try_update_value(|open| {
            if *open == Some(looks) {
                *open = None;
            }
        });
    });
    b.beat();
}
