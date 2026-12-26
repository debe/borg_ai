//! The Cube: the collective live on a canvas. The core cube is the collective, the machines float
//! around it, the drones orbit their machine, and what moves between them plays as it happens: a
//! packet for every message, a flash where one was shown, a lesson, a sync, a hand-off. Opening the
//! tab replays the last day fast, so the view starts with what the collective did (not under reduced
//! motion: then it shows the state and lists the newest events).
//!
//! The world and its effects are scene.rs, the drawing paint.rs through canvas.rs; this is the glue:
//! the fetch (`/api/mesh`, from `since` on each change the stream names), the playback clock and the
//! frame loop, the input, and the text around the canvas in the DOM: the counters, the ticker (the
//! live region), the toasts, the legend chips that filter, the timeline that scrubs, the hover and
//! the selected machine, drone or lesson. What it names and counts is kinds.rs and tally.rs, pure.
//!
//! Round this machine's cube lies a ring of its CPUs with the local jobs that hold them (ring.rs), and their events
//! play with the others. What it knows of them it shares with the Scheduling tab (board.rs); which jobs there were
//! at the time the clock shows is jobs/replay.rs, what is said of them local.rs. The CPUs button or the R key
//! brings the ring near (`Scene::set_near`).
//!
//! The core holds the collective's lessons (volume.rs). The Knowledge button, the K key or a
//! double-click on the core dives into it (`Scene::set_dive`): the outside fades, a key line says how
//! the lessons are drawn, a hover names a lesson and a click opens it in the drawer.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::suboptimal_flops,
    clippy::while_float,
    reason = "f32 graphics and f64 times in ms; f32::mul_add is a libm call on wasm32 without FMA"
)]

mod kinds;
mod local;
mod tally;

use std::collections::{HashSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use leptos::prelude::*;
use leptos::task::spawn_local;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;

use crate::api::{self, Data, data};
use crate::canvas::Canvas;
use crate::jobs::record::Record;
use crate::jobs::replay::{Act, Event, Heard, Key, Look, Moment, Replay, Sums, key};
use crate::jobs::{Job, Machine};
use crate::model::{Ev, EvKind, Model, Node, Play};
use crate::paint::paint;
use crate::scene::{Anchor, Handed, Scene, Shown, Tone, ix};
use crate::util::{DAY_MS, ago, clock, day_label, keep, kept, local_midnight, now_ms, num, weekday};
use crate::views::board::{Looks, board, follow};
use crate::volume::{Item, Volume};

use kinds::{Cat, Filter};
use local::Line;
use tally::{Bin, HOUR_MS, HOURS, Hud, TL_H, WEEK_MS};

/// Display: the replay rates the timeline offers, fastest first: how many times the real clock (600×: ten
/// minutes of the store's time pass in each real second).
const RATES: [f64; 4] = [3600.0, 600.0, 60.0, 1.0];
/// Display: when the tab opens it replays this many real seconds at the fastest rate, then plays live.
const CATCHUP_S: f64 = 8.0;
/// Derived: the history that opening replay shows, `CATCHUP_S` × `RATES[0]` (8 hours).
const CATCHUP_MS: f64 = CATCHUP_S * 1000.0 * RATES[0];
/// Guard: a frame this long after the last (seconds: the tab was hidden) moves the clock all the same, but
/// plays only the newest events it passed, as the ticker lists them.
const GAP_S: f64 = 1.0;
/// Display: live events that arrive together play this far apart, seconds; closer when more wait than
/// `LAG_S` holds, so live plays at most this far behind what the ticker lists.
const STAGGER: f64 = 0.15;
const LAG_S: f64 = 1.0;
/// Display: how long a job runs is written anew no more often than this, seconds, however fast a replay is.
const TELL_S: f64 = 0.25;
/// Display: ticker lines shown, and toasts on screen at once and how long each stays.
const TICKER: usize = 7;
const TOASTS: usize = 3;
const TOAST_MS: u64 = 4000;
/// Display: during a replay only lessons toast, at most this often (seconds of the page's clock).
const TOAST_GAP: f64 = 1.5;
/// Derived: the playhead moves in steps of this much store time: a fraction of a pixel of the timeline.
const HEAD_STEP: f64 = WEEK_MS / 2000.0;
const FILTER_KEY: &str = "borg.cube.filter";
/// The height the bottom edge was dragged to, kept for the next visit.
const HEIGHT_KEY: &str = "borg.cube.height";
/// Display: the view is no lower than this (px), where the counters, ticker and timeline still fit,
/// and a key press on its bottom edge moves it `STEP_H`.
const MIN_H: f64 = 360.0;
const STEP_H: f64 = 40.0;
/// Display: the hover tip's widest (index.html `.cube-tip` max-width) and its gap from the pointer,
/// px (its margin there).
const TIP_W: f32 = 280.0;
const TIP_GAP: f32 = 14.0;

/// A number in words up to 99 ("Twenty-Five"), in digits from 100 on.
fn word(k: usize) -> String {
    const ONES: [&str; 20] = [
        "Zero",
        "One",
        "Two",
        "Three",
        "Four",
        "Five",
        "Six",
        "Seven",
        "Eight",
        "Nine",
        "Ten",
        "Eleven",
        "Twelve",
        "Thirteen",
        "Fourteen",
        "Fifteen",
        "Sixteen",
        "Seventeen",
        "Eighteen",
        "Nineteen",
    ];
    const TENS: [&str; 8] = ["Twenty", "Thirty", "Forty", "Fifty", "Sixty", "Seventy", "Eighty", "Ninety"];
    match (ONES.get(k), TENS.get((k / 10).wrapping_sub(2))) {
        (Some(w), _) => (*w).to_string(),
        (None, Some(t)) if k.is_multiple_of(10) => (*t).to_string(),
        (None, Some(t)) => format!("{t}-{}", ONES[k % 10]),
        (None, None) => k.to_string(),
    }
}

/// "Three of Nine": a drone's number among the collective's, in words.
pub fn of(n: u32, total: usize) -> String {
    format!("{} of {}", word(n as usize), word(total))
}

#[derive(Clone, Debug, PartialEq)]
struct Tick {
    id: u64,
    ms: f64,
    kind: &'static str,
    tone: &'static str,
    line: String,
    /// The lesson a lesson's line opens in the drawer.
    lesson: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
struct Toast {
    id: u64,
    tone: &'static str,
    text: String,
}

/// What a click selected, by the model's ids (a lesson by its own): the panel reads it anew from every
/// response and every change of the lessons.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Sel {
    Core,
    Node(u32),
    Drone(u32),
    Lesson(String),
    /// This machine's CPUs, and a job on them.
    Cpus,
    Job(Key),
}

/// The hover's tip: what it names. Where it is (`Ui::tip_at`) changes on every move, this only
/// with what is under the pointer.
#[derive(Clone, Debug, PartialEq)]
struct Pick {
    /// What is under the pointer, as a click would select it.
    sel: Sel,
    title: String,
    lines: Vec<String>,
}

impl Pick {
    /// Whether the tip shows while the panel shows `picked`: not for what the panel already names,
    /// since the pointer still on it would hold the tip over the panel.
    fn shows(&self, picked: Option<&Sel>) -> bool {
        picked != Some(&self.sel)
    }
}

/// What the panel shows of a selection.
#[derive(Clone, Debug, Default, PartialEq)]
struct Detail {
    title: String,
    facts: Vec<(&'static str, String)>,
    /// A drone's machine, to select it.
    machine: Option<(u32, String)>,
    /// A machine's drones, to select one.
    drones: Vec<(u32, String)>,
    messages: bool,
    /// The machine's jobs, to select one.
    jobs: Vec<(Key, String)>,
    /// A job, to open it in the Scheduling tab.
    job: Option<Arc<Job>>,
}

/// What a panel is made of: it is built anew only when this changes. The facts' values change in it, so that a click or
/// the focus in a panel that tells a running time is not lost.
#[derive(Clone, Debug, PartialEq)]
struct Shape {
    title: String,
    facts: Vec<&'static str>,
    machine: Option<(u32, String)>,
    drones: Vec<(u32, String)>,
    messages: bool,
    jobs: Vec<(Key, String)>,
    job: bool,
}

impl Detail {
    fn shape(&self) -> Shape {
        Shape {
            title: self.title.clone(),
            facts: self.facts.iter().map(|(name, _)| *name).collect(),
            machine: self.machine.clone(),
            drones: self.drones.clone(),
            messages: self.messages,
            jobs: self.jobs.clone(),
            job: self.job.is_some(),
        }
    }
}

/// What of the ring is under the pointer, so that it is found again on the next ring.
#[derive(Clone, Debug, PartialEq)]
enum Under {
    Job(Key),
    /// A place without a job, and the number of its CPU where that is known.
    Seat(u32, Option<u32>),
}

/// The playback clock: the store's time the view shows and how fast it runs; speed 0 is live, where
/// it follows the store's present and new events play as they arrive. A replay runs on the real
/// clock: its time is where it started plus the real time since, times its speed, so slow or dropped
/// frames never slow it down.
#[derive(Default)]
struct Clock {
    sim: f64,
    speed: f64,
    /// The frame time (seconds) and store time it runs from; `None`: from the next frame on.
    from: Option<(f64, f64)>,
}

impl Clock {
    const fn at(sim: f64, speed: f64) -> Self {
        Self { sim, speed, from: None }
    }

    fn live(&self) -> bool {
        self.speed <= 0.0
    }

    /// Moves a replay to frame time `t` (seconds), no later than `edge`.
    fn run(&mut self, t: f64, edge: f64) {
        let (t0, sim0) = *self.from.get_or_insert((t, self.sim));
        self.sim = (sim0 + (t - t0) * 1000.0 * self.speed).min(edge);
    }
}

/// What a frame or a response hands the DOM.
#[derive(Default)]
struct Out {
    /// Oldest first.
    ticks: Vec<Tick>,
    toasts: Vec<(&'static str, String)>,
    hud: Option<Hud>,
    /// The jobs' counters, when the jobs shown changed.
    jobs: Option<Line>,
}

/// A live event that waits its turn.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Due {
    Event(Play, Handed),
    Job { starts: bool, tone: Tone, seat: Option<u32> },
}

impl Due {
    const fn cat(self) -> Cat {
        match self {
            Self::Event(play, _) => Cat::of(play.kind),
            Self::Job { .. } => Cat::Jobs,
        }
    }
}

/// How far the full fetch got: until a full response is taken, the events from a `since` on would
/// all be new.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Got {
    #[default]
    Nothing,
    Asked,
    Held,
}

#[derive(Default)]
struct Live {
    model: Model,
    scene: Scene,
    canvas: Option<Canvas>,
    clock: Clock,
    /// Live events waiting their turn, and how far apart they play.
    pending: VecDeque<Due>,
    next_pop: f64,
    gap: f64,
    got: Got,
    /// The server's clock minus the browser's at the last response: the live edge is `now_ms() + skew`.
    skew: f64,
    /// Peers seen syncing in this view: a sync with another says a link was established.
    synced: HashSet<u32>,
    /// During a replay, the next lesson toasts no sooner than this (seconds of the frame clock).
    next_toast: f64,
    /// The local midnight the counters count from, and the next one, when they count anew.
    midnight: f64,
    day_end: f64,
    /// The timeline is being dragged: the clock holds still.
    scrubbing: bool,
    ids: u64,
    /// The last frame's time (seconds), and what the last painted frame showed.
    last_t: f64,
    /// The wall clock's minute at the last frame: the ticker's "ago" reads anew on each.
    minute: f64,
    /// The second of the playback clock that was told last, and the frame time then (`tells`).
    told: (f64, f64),
    shown: Shown,
    dirty: bool,
    drag: Option<(f32, f32, f32)>,
    hover: Option<Anchor>,
    /// This machine's jobs on the clock, and those of the time shown, if they are known.
    jobs: Replay,
    moment: Option<Moment>,
    /// The job events known at the last answer; None before the first.
    heard: Option<Heard>,
    /// The times of all events, for the pulse.
    times: Vec<f64>,
}

fn tick(m: &Model, total: usize, e: &Ev, id: u64) -> Tick {
    let k = e.play.kind;
    let lesson = if Cat::of(k) == Cat::Lessons { e.lesson.map(|l| m.str(l).to_owned()) } else { None };
    Tick { id, ms: e.ms, kind: k.label(), tone: kinds::tone(k), line: kinds::line(m, total, e), lesson }
}

fn job_tick(e: &Event, id: u64) -> Tick {
    let (kind, tone) = local::badge(e);
    Tick { id, ms: e.ms, kind, tone, line: local::line(e), lesson: None }
}

/// The newest `TICKER` of two lists of lines, the oldest first.
fn newest(mut ticks: Vec<Tick>) -> Vec<Tick> {
    ticks.sort_by(|a, b| a.ms.total_cmp(&b.ms));
    ticks.split_off(ticks.len().saturating_sub(TICKER))
}

/// How an event plays: a hand-off by how it went.
fn handed(e: &Ev) -> Handed {
    e.why.as_deref().map_or(Handed::Moves, Handed::parse)
}

/// Whether this frame paints: when the scene would look different from the last painted frame
/// (scene.rs weighs motion by the pixels it moves), or the view changed what it knows of itself
/// (new data, a resize, the camera by a key or the wheel).
fn needs_draw(l: &Live) -> bool {
    l.dirty || l.scene.needs_draw(&l.shown)
}

/// Where a frame left the clock, for the signals around the canvas: the replay's speed (None: live),
/// the playhead, the pulse, and the wall clock's minute when it turned.
struct Now {
    speed: Option<f64>,
    head: f64,
    pulse: usize,
    minute: Option<f64>,
}

impl Live {
    /// One animation frame at `t` seconds: the clock runs, what it passed and what waited plays, the
    /// day and the minute turn, and the scene advances; it is projected and painted only when it would
    /// look different.
    fn frame(&mut self, t: f64, f: Filter) -> (Out, Now) {
        let gap = t - self.last_t;
        self.last_t = t;
        let mut out = Out::default();
        self.run_clock(t, gap, f, &mut out);
        self.play_due(t, gap.clamp(0.0, 0.25));
        let minute = self.turn_clock(&mut out);
        // Every animation frame advances; only a frame that is drawn projects the lessons.
        self.scene.advance(t);
        if needs_draw(self) {
            self.draw();
        }
        let speed = (!self.clock.live()).then_some(self.clock.speed);
        let head = (self.clock.sim / HEAD_STEP).round() * HEAD_STEP;
        (out, Now { speed, head, pulse: tally::pulse(&self.times, self.clock.sim), minute })
    }

    /// Live, the clock is the store's present; replaying, it runs on (a gap longer than `GAP_S` plays
    /// as a burst) and stops at the present; held while the timeline is dragged.
    fn run_clock(&mut self, t: f64, gap: f64, f: Filter, out: &mut Out) {
        let edge = self.edge();
        if self.clock.live() {
            self.clock.sim = edge;
        } else if !self.scrubbing {
            let from = self.clock.sim;
            self.clock.run(t, edge);
            self.replay(from, f, t, gap > GAP_S, out);
            self.replay_jobs(from, f, out);
            if self.clock.sim >= edge {
                self.clock.speed = 0.0;
            }
            if self.clock.live() || self.jobs.turned(from, self.clock.sim) {
                self.show_jobs(f, out);
            }
        }
    }

    /// Whether a time that runs reads differently on the playback clock by now: each second, and not more often than
    /// every `TELL_S`.
    fn tells(&mut self, t: f64) -> bool {
        let second = (self.clock.sim / 1000.0).floor();
        let due = second.to_bits() != self.told.0.to_bits() && t - self.told.1 >= TELL_S;
        if due {
            self.told = (second, t);
        }
        due
    }

    /// Each waiting event on its turn, more than one a frame when they play close; no burst for the
    /// time nothing waited.
    fn play_due(&mut self, t: f64, dt: f64) {
        let mut due = self.next_pop.max(t - dt);
        while due <= t
            && let Some(next) = self.pending.pop_front()
        {
            match next {
                Due::Event(p, how) => self.scene.play_handed(p, how),
                Due::Job { starts, tone, seat } => self.scene.job(starts, tone, seat),
            }
            due += self.gap;
        }
        self.next_pop = due;
    }

    /// A new day resets the counters; returns the wall clock's minute when it turned (the ticker's
    /// "ago" reads anew).
    fn turn_clock(&mut self, out: &mut Out) -> Option<f64> {
        let wall = now_ms();
        if self.day_end > 0.0 && wall >= self.day_end {
            out.hud = Some(self.new_day());
        }
        let minute = (wall / 60_000.0).floor();
        let turned = minute.to_bits() != self.minute.to_bits();
        self.minute = minute;
        turned.then_some(minute)
    }

    /// Projects the scene and paints it, and keeps what it showed for `needs_draw`.
    fn draw(&mut self) {
        self.scene.prepare();
        if let Some(c) = self.canvas.as_mut() {
            paint(&self.scene, c);
        }
        self.shown = self.scene.shown();
        self.dirty = false;
    }

    fn edge(&self) -> f64 {
        now_ms() + self.skew
    }

    /// Where the timeline starts: the server's window back from its last response.
    fn start(&self) -> f64 {
        self.model.now - WEEK_MS
    }

    /// Where the timeline starts, and its hours by chip.
    fn hours(&self) -> (f64, Vec<Bin>) {
        let start = self.start();
        (start, tally::hours(&self.model.events, self.jobs.events(), start))
    }

    /// Counts from the viewer's local midnight anew.
    fn new_day(&mut self) -> Hud {
        self.midnight = local_midnight(now_ms());
        self.day_end = local_midnight(self.midnight + 1.5 * DAY_MS);
        tally::hud(&self.model, self.midnight)
    }

    /// The ticker as of the clock: the newest events shown, newest first.
    fn recent(&mut self, f: Filter) -> Vec<Tick> {
        let ev = &self.model.events;
        let b = ev.partition_point(|e| e.ms <= self.clock.sim);
        let total = kinds::total(&self.model);
        let mut out = Vec::with_capacity(TICKER);
        for e in ev[..b].iter().rev().filter(|e| f.shows(e.play.kind)).take(TICKER) {
            self.ids += 1;
            out.push(tick(&self.model, total, e, self.ids));
        }
        if f.has(Cat::Jobs) {
            for e in self.jobs.between(f64::NEG_INFINITY, self.clock.sim).iter().rev().take(TICKER) {
                self.ids += 1;
                out.push(job_tick(e, self.ids));
            }
        }
        out = newest(out);
        out.reverse();
        out
    }

    /// Plays the jobs' events the clock passed since `from`, the newest at least, and lists them.
    fn replay_jobs(&mut self, from: f64, f: Filter, out: &mut Out) {
        let events = self.jobs.between(from, self.clock.sim);
        if events.is_empty() || !f.has(Cat::Jobs) {
            return;
        }
        for e in &events[events.len().saturating_sub(TICKER)..] {
            if e.act != Act::Queued {
                self.scene.job(e.act == Act::Started, local::tone(e), e.seat.map(u32::from));
            }
            self.ids += 1;
            out.ticks.push(job_tick(e, self.ids));
        }
        out.ticks = newest(std::mem::take(&mut out.ticks));
    }

    fn under(&self) -> Option<Under> {
        match self.hover? {
            Anchor::Job(i) => self.job_key(i).map(Under::Job),
            Anchor::Seat(i) => self.scene.ring.seats.get(i as usize).map(|seat| Under::Seat(i, seat.cpu)),
            _ => None,
        }
    }

    /// Where on the ring as it is now that lies: a CPU that was free may have a job by now.
    fn found(&self, under: &Under) -> Option<Anchor> {
        let ring = &self.scene.ring;
        match under {
            Under::Job(wanted) => {
                let at = self.moment.as_ref()?.jobs.iter().position(|placed| key(&placed.job) == *wanted)?;
                (at < ring.spots.len()).then(|| Anchor::Job(ix(at)))
            }
            Under::Seat(i, cpu) => {
                let seat = ring.seats.get(*i as usize).filter(|seat| seat.cpu == *cpu)?;
                Some(seat.job.map_or(Anchor::Seat(*i), Anchor::Job))
            }
        }
    }

    /// Shows the jobs of the clock's time on the ring, what is under the pointer still there if it is.
    fn show_jobs(&mut self, f: Filter, out: &mut Out) {
        let under = self.under();
        let look = self.jobs.look((!self.clock.live()).then_some(self.clock.sim));
        out.jobs = Some(Line::of(&look));
        self.moment = if let Look::Known(moment) = look { Some(moment) } else { None };
        let model = &self.model;
        let loads = self.moment.as_ref().filter(|_| f.has(Cat::Jobs)).map(|moment| local::loads(moment, |s| model.id(s)));
        self.scene.jobs(loads);
        self.dirty = true;
        if matches!(self.hover, Some(Anchor::Job(_) | Anchor::Seat(_))) {
            self.hover = under.and_then(|under| self.found(&under));
            self.scene.ring.hot = job_of(self.hover);
        }
    }

    fn job_key(&self, i: u32) -> Option<Key> {
        self.moment.as_ref()?.jobs.get(i as usize).map(|placed| key(&placed.job))
    }

    /// Where a job sits on the ring, by the first of its CPUs.
    fn seat_of(&self, ticket: Option<u64>) -> Option<u32> {
        let at = self.moment.as_ref()?.jobs.iter().position(|placed| placed.job.ticket == ticket)?;
        self.scene.ring.seats.iter().position(|seat| seat.job == Some(ix(at))).map(ix)
    }

    /// Takes the newest answer about this machine's jobs. Live, what happened since the last one plays; in a replay
    /// the clock reaches it.
    fn take_jobs(&mut self, machine: Option<Arc<Machine>>, record: &Record, slot: impl Fn(&Job) -> usize, f: Filter) -> Out {
        let (mut out, live) = (Out::default(), self.clock.live());
        let since = self.jobs.machine().and_then(|machine| machine.now);
        self.jobs.take(machine, record, slot);
        self.times = tally::times(&self.model.events, self.jobs.events());
        let events = self.jobs.events();
        let new: Vec<Event> = match (&self.heard, since) {
            (Some(heard), Some(since)) if live && f.has(Cat::Jobs) => events.iter().filter(|e| heard.is_new(e, since)).cloned().collect(),
            _ => Vec::new(),
        };
        self.heard = Some(Heard::of(events));
        // A job that ended is on the ring only until the new answer is shown.
        let was: Vec<_> = new.iter().map(|e| self.seat_of(e.job.ticket)).collect();
        self.show_jobs(f, &mut out);
        for (e, was) in new.iter().zip(was).skip(new.len().saturating_sub(TICKER)) {
            if e.act != Act::Queued {
                let seat = self.seat_of(e.job.ticket).or(was);
                self.pending.push_back(Due::Job { starts: e.act == Act::Started, tone: local::tone(e), seat });
            }
            self.ids += 1;
            out.ticks.push(job_tick(e, self.ids));
        }
        self.gap = STAGGER.min(LAG_S / self.pending.len().max(1) as f64);
        out
    }

    /// Plays the events the clock passed since `from`; lists the newest; toasts lessons, spaced.
    fn replay(&mut self, from: f64, f: Filter, t: f64, burst: bool, out: &mut Out) {
        let Self { model, scene, clock, ids, next_toast, .. } = self;
        let ev = &model.events;
        let range = &ev[ev.partition_point(|e| e.ms <= from)..ev.partition_point(|e| e.ms <= clock.sim)];
        if range.is_empty() {
            return;
        }
        // After a hidden tab only the newest play: what the ticker lists.
        let skip = if burst { range.iter().filter(|e| f.shows(e.play.kind)).count().saturating_sub(TICKER) } else { 0 };
        for e in range.iter().filter(|e| f.shows(e.play.kind)).skip(skip) {
            scene.play_handed(e.play, handed(e));
            if e.play.kind == EvKind::Lesson
                && t >= *next_toast
                && let Some(s) = kinds::toast(e)
            {
                out.toasts.push(("lesson", s));
                *next_toast = t + TOAST_GAP;
            }
        }
        let total = kinds::total(model);
        let first = out.ticks.len();
        for e in range.iter().rev().filter(|e| f.shows(e.play.kind)).take(TICKER) {
            *ids += 1;
            out.ticks.push(tick(model, total, e, *ids));
        }
        out.ticks[first..].reverse();
    }

    /// A response: machines and drones anew, new events joined. On the first, the catch-up starts; on
    /// a later one, live, what is new plays, lists and toasts (a replay reaches it by the clock).
    fn take(&mut self, text: &str, full: bool, f: Filter, still: bool) -> Option<Out> {
        let before: HashSet<u32> = if full { HashSet::new() } else { self.model.drones.iter().map(|d| d.session).collect() };
        self.model.merge(text)?;
        if full {
            self.got = Got::Held;
        }
        self.skew = self.model.now - now_ms();
        self.scene.sync(&self.model);
        self.dirty = true;
        self.times = tally::times(&self.model.events, self.jobs.events());
        let mut out = Out { hud: Some(self.new_day()), ..Out::default() };
        if full {
            self.open(f, still, &mut out);
        }
        // The drones may have moved, and with them the lines to their jobs.
        self.show_jobs(f, &mut out);
        if !full {
            self.take_added(&before, f, &mut out);
        }
        Some(out)
    }

    /// The first response: where the clock starts, and what the ticker lists by then.
    fn open(&mut self, f: Filter, still: bool, out: &mut Out) {
        self.synced = self.model.events.iter().filter(|e| e.play.kind == EvKind::Sync).filter_map(|e| e.play.to_n).collect();
        self.pending.clear();
        let edge = self.edge();
        self.clock = if still { Clock::at(edge, 0.0) } else { Clock::at(edge - CATCHUP_MS, RATES[0]) };
        out.ticks = self.recent(f);
        out.ticks.reverse();
    }

    /// Live, what a later response brought waits for its turn, lists and toasts; `before` are the drones known then.
    fn take_added(&mut self, before: &HashSet<u32>, f: Filter, out: &mut Out) {
        let live = self.clock.live();
        let Self { model, synced, pending, ids, gap, .. } = self;
        let total = kinds::total(model);
        for e in model.added() {
            let new_link = e.play.kind == EvKind::Sync && e.play.to_n.is_some_and(|p| synced.insert(p));
            if !live || !f.shows(e.play.kind) {
                continue;
            }
            if new_link && let Some(p) = e.play.to_n {
                out.toasts.push(("sync", format!("Link established with {}", kinds::host(model, p))));
            }
            pending.push_back(Due::Event(e.play, handed(e)));
            *ids += 1;
            out.ticks.push(tick(model, total, e, *ids));
            if let Some(s) = kinds::toast(e) {
                out.toasts.push((kinds::tone(e.play.kind), s));
            }
        }
        // What waits plays within `LAG_S`, however much came at once (a sync's batch, a hidden tab).
        *gap = STAGGER.min(LAG_S / pending.len().max(1) as f64);
        if live {
            let joined = model.drones.iter().filter(|d| d.state != "ended" && !before.contains(&d.session));
            out.toasts.extend(joined.map(|d| ("join", format!("{} joined the collective", kinds::drone_name(d, total)))));
        }
    }

    /// Plays from `ms` at `rate`, or live from the store's present on; lists what was shown by then.
    fn seek(&mut self, ms: f64, rate: f64, f: Filter) -> (Vec<Tick>, Out) {
        let edge = self.edge();
        let ms = ms.clamp(self.start(), edge);
        self.pending.clear();
        self.clock = Clock::at(ms, if ms >= edge { 0.0 } else { rate });
        let mut out = Out::default();
        self.show_jobs(f, &mut out);
        (self.recent(f), out)
    }

    fn sel_of(&self, a: Anchor) -> Option<Sel> {
        match a {
            Anchor::Core => Some(Sel::Core),
            Anchor::Node(i) => self.scene.node_key.get(i as usize).map(|k| Sel::Node(*k)),
            Anchor::Drone(i) => self.scene.drone_session.get(i as usize).map(|s| Sel::Drone(*s)),
            Anchor::Lesson(i) => self.scene.vol.ids.get(i as usize).map(|id| Sel::Lesson(id.to_string())),
            Anchor::Awaited(_) => None,
            Anchor::Seat(_) => Some(Sel::Cpus),
            Anchor::Job(i) => self.job_key(i).map(Sel::Job),
        }
    }

    /// The CPUs and the jobs, as the keyboard selects them.
    fn jobs_on_ring(&self) -> impl Iterator<Item = Sel> {
        let jobs = self.moment.iter().flat_map(|moment| &moment.jobs).map(|placed| Sel::Job(key(&placed.job)));
        self.moment.iter().map(|_| Sel::Cpus).chain(jobs)
    }

    /// Takes the collective's lessons into the core. The lesson under the pointer follows its own;
    /// returns whether it is gone, so the view drops its tip.
    fn lessons(&mut self, items: &[Item]) -> bool {
        self.scene.lessons(items, &self.model);
        self.dirty = true;
        let on_lesson = matches!(self.hover, Some(Anchor::Lesson(_)));
        if on_lesson {
            self.hover = self.scene.hovered.map(Anchor::Lesson);
        }
        on_lesson && self.hover.is_none()
    }
}

/// Where a lesson opened from the cube (a click on its light, its line in the ticker) shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Opens {
    /// The page's drawer.
    Drawer,
    /// The cube's own panel: in full screen only the cube shows, and the drawer, outside it, would
    /// open unseen (and take the keys from the canvas).
    Panel,
}

impl Opens {
    /// Where a lesson shows, the cube in full screen (`full`) or not.
    const fn now(full: bool) -> Self {
        if full { Self::Panel } else { Self::Drawer }
    }

    /// What a click that hit `sel` selects, the selection being `was`: a lesson in the panel; a lesson
    /// the drawer opens leaves the selection as it was, so the lesson shows in one place.
    fn picks(self, sel: Option<Sel>, was: Option<Sel>) -> Option<Sel> {
        match (self, &sel) {
            (Self::Drawer, Some(Sel::Lesson(_))) => was,
            _ => sel,
        }
    }
}

/// What Escape closes, the innermost first: nothing while the drawer is open (it takes Escape), else
/// the lesson the panel shows, else the dive, else the selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Esc {
    Drawer,
    Lesson,
    Dive,
    Selection,
}

impl Esc {
    /// For the drawer open (`drawer`), a lesson selected (`lesson`), the scene heading into the core
    /// (`diving`).
    const fn of(drawer: bool, lesson: bool, diving: bool) -> Self {
        if drawer {
            Self::Drawer
        } else if lesson {
            Self::Lesson
        } else if diving {
            Self::Dive
        } else {
            Self::Selection
        }
    }
}

/// The selection kept out of a dive: a lesson's panel has no place there, its light out of reach.
fn out_of_dive(sel: Option<Sel>) -> Option<Sel> {
    sel.filter(|s| !matches!(s, Sel::Lesson(_)))
}

/// Whether the page shows the cube in full screen.
fn full_screen() -> bool {
    web_sys::window().and_then(|w| w.document()).is_some_and(|d| d.fullscreen_element().is_some())
}

/// The lesson an anchor names, by its index in the volume.
const fn lesson_of(a: Option<Anchor>) -> Option<u32> {
    if let Some(Anchor::Lesson(i)) = a { Some(i) } else { None }
}

/// The job an anchor names, by its index on the ring.
const fn job_of(a: Option<Anchor>) -> Option<u32> {
    if let Some(Anchor::Job(i)) = a { Some(i) } else { None }
}

/// "3m ago", or a dash for a time the server does not know (0).
fn when(ms: f64) -> String {
    if ms > 0.0 { ago(ms) } else { "—".into() }
}

/// The panel's facts of a selection, from the model and the lessons as they are now.
fn detail(l: &Live, ls: &[api::Lesson], sel: &Sel) -> Option<Detail> {
    let m = &l.model;
    match sel {
        Sel::Core => Some(core_detail(m)),
        Sel::Node(key) => node_detail(m, *key),
        Sel::Drone(session) => drone_detail(m, *session),
        Sel::Lesson(id) => lesson_detail(&l.scene.vol, ls, id),
        Sel::Cpus => l.moment.as_ref().map(cpus_detail),
        Sel::Job(wanted) => job_detail(l, wanted),
    }
}

fn cpus_detail(moment: &Moment) -> Detail {
    let jobs = moment.jobs.iter().map(|placed| (key(&placed.job), local::entry(placed))).collect();
    Detail { title: "This machine's CPUs".into(), facts: local::whole(moment), jobs, ..Detail::default() }
}

fn job_detail(l: &Live, wanted: &Key) -> Option<Detail> {
    let about = local::about(&l.jobs, l.moment.as_ref(), wanted, l.clock.sim, l.clock.live())?;
    Some(Detail { title: about.title, facts: about.facts, job: Some(about.job), ..Detail::default() })
}

/// The drones not ended, on the machine `on` or on all of them.
fn active(m: &Model, on: Option<u32>) -> usize {
    m.drones.iter().filter(|d| d.state != "ended" && on.is_none_or(|n| d.node == n)).count()
}

fn core_detail(m: &Model) -> Detail {
    Detail {
        title: "The collective".into(),
        facts: vec![("Machines", m.nodes.len().to_string()), ("Drones", format!("{} active of {}", active(m, None), m.drones.len()))],
        ..Detail::default()
    }
}

/// A machine's version as its sync says it.
fn version(node: &Node) -> String {
    match (&node.borg, node.protocol) {
        (Some(b), Some(p)) => format!("borg {b} · protocol {p}"),
        (None, Some(p)) => format!("borg before 0.7 · protocol {p}"),
        _ => "unknown".into(),
    }
}

/// When a machine last synced with this one, or why it never did.
fn last_sync(m: &Model, key: u32, me: bool) -> String {
    let links: Vec<_> = m.links.iter().filter(|l| l.a == key || l.b == key).collect();
    match links.iter().filter_map(|l| l.ms).reduce(f64::max) {
        Some(ms) => ago(ms),
        None if links.iter().any(|l| l.dial) => "dialled, never synced".into(),
        None if links.is_empty() && !me => "reached through the collective".into(),
        None => "never".into(),
    }
}

fn node_detail(m: &Model, key: u32) -> Option<Detail> {
    let node = m.node(key)?;
    let total = kinds::total(m);
    let mut facts = vec![("Role", if node.me { "this machine" } else { "a member" }.to_string())];
    if let Some(e) = &node.engineer {
        facts.push(("Engineer", e.clone()));
    }
    facts.push(("Version", version(node)));
    if !node.syncs {
        facts.push(("Protocol", "another one: nothing syncs".into()));
    }
    facts.push(("Last sync", last_sync(m, key, node.me)));
    let mut ds: Vec<_> = m.drones.iter().filter(|d| d.node == key).collect();
    ds.sort_by_key(|d| (d.state == "ended", d.number));
    let on = active(m, Some(key));
    facts.push(("Drones", format!("{on} active, {} ended", ds.len() - on)));
    Some(Detail {
        title: node.host.clone(),
        facts,
        drones: ds.into_iter().map(|d| (d.session, format!("{} · {}", kinds::drone_name(d, total), d.state))).collect(),
        ..Detail::default()
    })
}

fn drone_detail(m: &Model, session: u32) -> Option<Detail> {
    let d = m.drone(session)?;
    let or = |v: &str| if v.is_empty() { "—".to_string() } else { v.to_string() };
    Some(Detail {
        title: of(d.number, kinds::total(m)),
        facts: vec![
            ("Repo", or(&d.repo)),
            ("State", format!("{}{}", d.state, if d.paused { " · paused" } else { "" })),
            ("Harness", or(&d.harness)),
            ("Engineer", or(&d.engineer)),
            ("Started", when(d.started)),
            ("Last heard", when(d.ms)),
        ],
        machine: m.node(d.node).map(|n| (n.key, n.host.clone())),
        messages: true,
        ..Detail::default()
    })
}

/// The share of `n` lessons at least as strong as one of strength `s` (volume.rs: the rank of its
/// activation, 0 the weakest, 1 the strongest), in whole percent rounded up: 1 for the strongest of
/// many, 100 for the weakest.
fn top_share(s: f32, n: usize) -> u32 {
    let n = n.max(1) as f32;
    ((n - s * (n - 1.0)) / n * 100.0).ceil().clamp(1.0, 100.0) as u32
}

/// A lesson's states as the drawer's chips name them, or none.
fn states(l: &api::Lesson) -> Option<String> {
    let on = [(l.dormant, "dormant"), (l.consolidated, "long-term"), (l.absorbed.is_some(), "held elsewhere")];
    let words: Vec<&str> = on.iter().filter(|(b, _)| *b).map(|(_, w)| *w).collect();
    (!words.is_empty()).then(|| words.join(" · "))
}

/// The panel's facts of a lesson: its system and area, its strength as the volume ranks it, what
/// sessions did with it, and the times it was asked. The first two are the hover's. O(lessons): it
/// finds the lesson by id.
fn lesson_detail(vol: &Volume, ls: &[api::Lesson], id: &str) -> Option<Detail> {
    let l = ls.iter().find(|l| l.id == id)?;
    let it = item(l);
    let mut facts = vec![("Where", format!("{} · {}", it.system, it.area))];
    if let Some(s) = vol.find(id).and_then(|i| vol.strength.get(i as usize)) {
        facts.push(("Strength", format!("top {} % of {} by activation", top_share(*s, vol.len()), vol.len())));
    }
    facts.extend([
        ("Acted on", num(l.changed)),
        ("Ignored", num(l.ignored)),
        ("Corrected", num(l.corrected)),
        ("Vetoed", num(l.vetoed)),
        ("Asked", format!("{} times", num(l.asked()))),
    ]);
    if let Some(s) = states(l) {
        facts.push(("State", s));
    }
    Some(Detail { title: l.question.clone(), facts, ..Detail::default() })
}

/// A listener on the canvas: the element and its callback, to remove it again.
type Wheel = (web_sys::HtmlCanvasElement, Closure<dyn FnMut(web_sys::WheelEvent)>);

/// The frame loop's callback, its pending frame, the resize observer and the wheel listener,
/// dropped with the view.
#[derive(Default)]
struct Looper {
    frame: Option<Closure<dyn FnMut(f64)>>,
    raf: Option<i32>,
    ro: Option<web_sys::ResizeObserver>,
    on_resize: Option<Closure<dyn FnMut()>>,
    wheel: Option<Wheel>,
}

fn reduced_motion() -> bool {
    web_sys::window().and_then(|w| w.match_media("(prefers-reduced-motion: reduce)").ok().flatten()).is_some_and(|q| q.matches())
}

/// The rate a replay runs at, as the timeline's buttons say it.
fn rate_label(r: f64) -> String {
    format!("{r:.0}×")
}

/// The view's signals and state, all `Copy`: the canvas, the text around it and the frame loop
/// share them.
#[derive(Clone, Copy)]
struct Ui {
    d: Data,
    /// Motion is reduced: no catch-up, no count-up, toasts without animation.
    still: bool,
    st: StoredValue<Live, LocalStorage>,
    looper: StoredValue<Looper, LocalStorage>,
    hud: RwSignal<Hud>,
    jobs: RwSignal<Line>,
    /// The pulse now and the week's busiest minute.
    pulse: RwSignal<(usize, usize)>,
    ticker: RwSignal<Vec<Tick>>,
    toasts: RwSignal<Vec<Toast>>,
    toast_ids: StoredValue<u64>,
    hover: RwSignal<Option<Pick>>,
    /// Where the tip stands: its near edge from the canvas's left, or from its right when it opens to
    /// the left of the pointer (`tip_left`), its top, and whether it opens to the left.
    tip_at: RwSignal<(f32, f32, bool)>,
    /// The wall clock's minute, for the ticker's "ago".
    minute: RwSignal<f64>,
    /// A panel button changed the selection: the new panel takes the focus.
    refocus: StoredValue<bool>,
    /// The last press on the canvas hardly moved, so its click selects (`click`); the selection the
    /// last first click replaced, which a double-click puts back (`double`); and whether the canvas
    /// handed the keys to the drawer: they come back to it when the drawer closes.
    tap: StoredValue<bool>,
    before: StoredValue<Option<Sel>>,
    keys_away: StoredValue<bool>,
    picked: RwSignal<Option<Sel>>,
    /// Bumped on every response, every change of the lessons, and while a job's time runs: the panel reads them anew.
    rev: RwSignal<u32>,
    /// The scene heads into the core (`Scene::diving`), for the Knowledge button and the key line.
    diving: RwSignal<bool>,
    /// The same for this machine's ring (`Scene::set_near`).
    nearing: RwSignal<bool>,
    filter: RwSignal<Filter>,
    /// The rate a replay plays at; the clock's speed (None: live) and its playhead.
    rate: RwSignal<f64>,
    speed: RwSignal<Option<f64>>,
    head: RwSignal<f64>,
    /// The timeline's start and its hours by chip.
    hist: RwSignal<(f64, Vec<Bin>)>,
    canvas: NodeRef<leptos::html::Canvas>,
    strip: NodeRef<leptos::html::Div>,
    /// The band between the counters and the deck: a dive frames the core in it (`Camera::top`).
    mid: NodeRef<leptos::html::Div>,
    /// The view itself (resized and made full screen), the height its bottom edge was dragged to
    /// (`None`: the page's own), and where a drag of the edge started: pointer y and height.
    root: NodeRef<leptos::html::Section>,
    height: RwSignal<Option<f64>>,
    grip: StoredValue<Option<(f64, f64)>>,
}

impl Ui {
    fn new() -> Self {
        Self {
            d: data(),
            still: reduced_motion(),
            st: StoredValue::new_local(Live::default()),
            looper: StoredValue::new_local(Looper::default()),
            hud: RwSignal::new(Hud::default()),
            jobs: RwSignal::new(Line::Nothing),
            pulse: RwSignal::new((0, 0)),
            ticker: RwSignal::new(Vec::new()),
            toasts: RwSignal::new(Vec::new()),
            toast_ids: StoredValue::new(0),
            hover: RwSignal::new(None),
            tip_at: RwSignal::new((0.0, 0.0, false)),
            minute: RwSignal::new(0.0),
            refocus: StoredValue::new(false),
            tap: StoredValue::new(false),
            before: StoredValue::new(None),
            keys_away: StoredValue::new(false),
            picked: RwSignal::new(None),
            rev: RwSignal::new(0),
            diving: RwSignal::new(false),
            nearing: RwSignal::new(false),
            filter: RwSignal::new(Filter::from_stored(&kept(FILTER_KEY).unwrap_or_default())),
            rate: RwSignal::new(RATES[0]),
            speed: RwSignal::new(None),
            head: RwSignal::new(0.0),
            hist: RwSignal::new((0.0, Vec::new())),
            canvas: NodeRef::new(),
            strip: NodeRef::new(),
            mid: NodeRef::new(),
            root: NodeRef::new(),
            height: RwSignal::new(kept(HEIGHT_KEY).and_then(|h| h.parse::<f64>().ok()).filter(|h| *h >= MIN_H)),
            grip: StoredValue::new(None),
        }
    }

    /// Hands what a frame or a response made to the DOM: ticker lines, toasts, the counters.
    fn show(self, out: Out) {
        if !out.ticks.is_empty() {
            self.ticker.update(|v| {
                for t in out.ticks {
                    v.insert(0, t);
                }
                v.truncate(TICKER);
            });
        }
        for (tone, text) in out.toasts {
            self.toast(tone, text);
        }
        if let Some(h) = out.hud
            && self.hud.try_with_untracked(|v| *v != h).unwrap_or(false)
        {
            self.hud.set(h);
        }
        if let Some(line) = out.jobs {
            if self.jobs.with_untracked(|was| *was != line) {
                self.jobs.set(line);
            }
            self.rev.update(|r| *r = r.wrapping_add(1));
            self.retip();
        }
    }

    /// Builds the tip of a job or a CPU anew: it says how long, and who has the CPU.
    fn retip(self) {
        if !self.hover.with_untracked(|tip| tip.as_ref().is_some_and(|tip| matches!(tip.sel, Sel::Cpus | Sel::Job(_)))) {
            return;
        }
        let tip = self.st.try_with_value(|l| l.hover).flatten().and_then(|a| self.pick(a));
        if self.hover.with_untracked(|was| *was != tip) {
            self.hover.set(tip);
        }
    }

    /// The times of the jobs that are named go on with the playback clock.
    fn tell(self, t: f64) {
        let picked = self.picked.with_untracked(|sel| matches!(sel, Some(Sel::Job(_))));
        let hovered = self.hover.with_untracked(|tip| tip.as_ref().is_some_and(|tip| matches!(tip.sel, Sel::Job(_))));
        if (picked || hovered) && self.st.try_update_value(|l| l.tells(t)) == Some(true) {
            if picked {
                self.rev.update(|r| *r = r.wrapping_add(1));
            }
            self.retip();
        }
    }

    fn toast(self, tone: &'static str, text: String) {
        let Some(id) = self.toast_ids.try_update_value(|n| {
            *n += 1;
            *n
        }) else {
            return;
        };
        self.toasts.update(|v| {
            v.push(Toast { id, tone, text });
            if v.len() > TOASTS {
                v.remove(0);
            }
        });
        let toasts = self.toasts;
        set_timeout(
            move || {
                let _ = toasts.try_update(|v| v.retain(|t| t.id != id));
            },
            Duration::from_millis(TOAST_MS),
        );
    }

    /// The board has news of this machine's jobs.
    fn take_jobs(self, machine: Option<Arc<Machine>>) {
        let (b, Some(f)) = (board(), self.filter.try_get_untracked()) else { return };
        let news = self.st.try_update_value(|l| {
            let out = b.record.with_value(|record| l.take_jobs(machine, record, |job| b.slot(job), f));
            (out, tally::peak(&l.times), l.hours())
        });
        let Some((out, peak, hist)) = news else { return };
        self.show(out);
        self.pulse.update(|p| p.1 = peak);
        if hist.0 > 0.0 {
            self.hist.set(hist);
        }
    }

    /// A response. The view may be gone by when it came: its signals are disposed then, and the
    /// `try_` reads say so instead of panicking.
    fn take(self, text: &str, full: bool) {
        let Some(f) = self.filter.try_get_untracked() else { return };
        let still = self.still;
        let Some(Some((out, peak, hist))) = self.st.try_update_value(|l| {
            let out = l.take(text, full, f, still)?;
            Some((out, tally::peak(&l.times), l.hours()))
        }) else {
            return;
        };
        if full {
            self.ticker.set(Vec::new());
        }
        self.show(out);
        self.pulse.update(|p| p.1 = peak);
        self.hist.set(hist);
        self.rev.update(|r| *r = r.wrapping_add(1));
    }

    /// Fetches the Cube's data: all of it, or what reached the store since the last response (`since`
    /// is that response's `now`; the server filters by arrival, so an event synced late or stamped by a
    /// clock that runs ahead still comes, and a resent one is dropped by id in `merge`). Until a
    /// full response is taken a refetch is a full one, or none while one is out: a week of events
    /// would otherwise all play as new.
    fn fetch(self, full: bool) {
        let c = self.d.collective.get_untracked();
        if c.is_empty() {
            return;
        }
        let Some(Some(since)) = self.st.try_update_value(|l| match (full, l.got) {
            (false, Got::Held) => Some(Some(l.model.now)),
            (false, Got::Asked) => None,
            _ => {
                l.got = Got::Asked;
                Some(None)
            }
        }) else {
            return;
        };
        let full = since.is_none();
        spawn_local(async move {
            let url = since.map_or_else(|| format!("/api/mesh?c={c}"), |s| format!("/api/mesh?c={c}&since={s:.0}"));
            let text = api::text(url).await;
            if self.d.collective.get_untracked() != c {
                return;
            }
            if full {
                let _ = self.st.try_update_value(|l| {
                    if l.got == Got::Asked {
                        l.got = Got::Nothing;
                    }
                });
            }
            if let Some(text) = text {
                self.take(&text, full);
            }
        });
    }

    fn schedule(self) {
        let id = self
            .looper
            .try_with_value(|lp| lp.frame.as_ref().and_then(|f| web_sys::window()?.request_animation_frame(f.as_ref().unchecked_ref()).ok()))
            .flatten();
        if let Some(id) = id {
            self.looper.update_value(|lp| lp.raf = Some(id));
        }
    }

    /// The canvas is in the page: size it, listen to it, start the frame loop.
    fn start(self, el: web_sys::HtmlCanvasElement) {
        let st = self.st;
        let dpr = web_sys::window().map_or(1.0, |w| w.device_pixel_ratio());
        st.update_value(|l| {
            l.canvas = Canvas::new(&el, dpr);
            l.scene.still = self.still;
        });
        // Size the backing store to the element, in device pixels (a size set anew clears it, so only
        // when it changed), and measure the band the text over it leaves free.
        let mid = self.mid;
        let size = {
            let el = el.clone();
            move || {
                let (w, h) = (el.client_width().max(1), el.client_height().max(1));
                let dpr = web_sys::window().map_or(1.0, |w| w.device_pixel_ratio());
                let (bw, bh) = ((f64::from(w) * dpr) as u32, (f64::from(h) * dpr) as u32);
                if (el.width(), el.height()) != (bw, bh) {
                    el.set_width(bw);
                    el.set_height(bh);
                }
                let (top, bottom) = mid.get_untracked().map_or((0.0, 0.0), |m| {
                    let (c, b) = (el.get_bounding_client_rect(), m.get_bounding_client_rect());
                    ((b.top() - c.top()).max(0.0) as f32, (c.bottom() - b.bottom()).max(0.0) as f32)
                });
                st.update_value(|l| {
                    l.scene.cam.w = w as f32;
                    l.scene.cam.h = h as f32;
                    l.scene.cam.top = top;
                    l.scene.cam.bottom = bottom;
                    if let Some(c) = l.canvas.as_mut() {
                        c.set_dpr(dpr);
                    }
                    l.dirty = true;
                });
            }
        };
        size();
        let on_resize = Closure::<dyn FnMut()>::new(size);
        let ro = web_sys::ResizeObserver::new(on_resize.as_ref().unchecked_ref()).ok();
        if let Some(ro) = &ro {
            ro.observe(&el);
            // The band changes with the text over the canvas: the key line a dive shows, wrapped counters.
            if let Some(m) = self.mid.get_untracked() {
                ro.observe(&m);
            }
        }
        // The wheel on the canvas itself and not passive: leptos delegates `on:wheel` to the
        // document, where Chromium makes it passive and ignores the `preventDefault` that keeps the
        // page from scrolling while zooming.
        let wheel = Closure::<dyn FnMut(web_sys::WheelEvent)>::new(move |e: web_sys::WheelEvent| {
            e.prevent_default();
            // Lines and pages (Firefox) as pixels.
            let unit = match e.delta_mode() {
                1 => 16.0,
                2 => 400.0,
                _ => 1.0,
            };
            st.update_value(|l| {
                l.scene.cam.zoom *= (-(e.delta_y() * unit) as f32 * 0.0012).exp();
                l.scene.cam.clamp();
                l.dirty = true;
            });
        });
        let opts = web_sys::AddEventListenerOptions::new();
        opts.set_passive(false);
        let _ = el.add_event_listener_with_callback_and_add_event_listener_options("wheel", wheel.as_ref().unchecked_ref(), &opts);
        let frame = Closure::<dyn FnMut(f64)>::new(move |ts: f64| self.frame(ts / 1000.0));
        self.looper.update_value(|lp| *lp = Looper { frame: Some(frame), raf: None, ro, on_resize: Some(on_resize), wheel: Some((el, wheel)) });
        self.schedule();
    }

    /// A frame at `t` seconds: the clock runs, what it passed plays, the scene paints if it changed.
    fn frame(self, t: f64) {
        let Some(f) = self.filter.try_get_untracked() else { return };
        let Some((out, now)) = self.st.try_update_value(|l| l.frame(t, f)) else { return };
        self.show(out);
        self.publish(now);
        self.tell(t);
        self.schedule();
    }

    /// Hands what a frame reached to the signals around the canvas, each only when it changed.
    fn publish(self, now: Now) {
        if let Some(m) = now.minute {
            self.minute.set(m);
        }
        if self.speed.get_untracked() != now.speed {
            self.speed.set(now.speed);
        }
        if self.head.get_untracked().to_bits() != now.head.to_bits() {
            self.head.set(now.head);
        }
        if self.pulse.with_untracked(|p| p.0) != now.pulse {
            self.pulse.update(|p| p.0 = now.pulse);
        }
    }

    /// The view is gone. The pending frame is cancelled before its closure is dropped (a frame that
    /// fired after would call into a dropped closure), and so is the wheel listener.
    fn stop(self) {
        let _ = self.looper.try_update_value(|lp| {
            if let (Some(id), Some(w)) = (lp.raf.take(), web_sys::window()) {
                let _ = w.cancel_animation_frame(id);
            }
            if let Some(ro) = lp.ro.take() {
                ro.disconnect();
            }
            if let Some((el, wheel)) = lp.wheel.take() {
                let _ = el.remove_event_listener_with_callback("wheel", wheel.as_ref().unchecked_ref());
            }
            lp.frame = None;
            lp.on_resize = None;
        });
    }

    /// The tip of what `a` names: its title and its first two facts.
    fn pick(self, a: Anchor) -> Option<Pick> {
        let (sel, det) = self.d.lessons.with_untracked(|ls| {
            self.st.try_with_value(|l| {
                let sel = l.sel_of(a)?;
                detail(l, ls, &sel).map(|d| (sel, d))
            })
        })??;
        let title = match a {
            Anchor::Seat(i) => self.st.try_with_value(|l| l.scene.ring.seats.get(i as usize).map(local::seat)).flatten()?,
            _ => det.title,
        };
        let lines = det.facts.into_iter().take(2).map(|(k, v)| format!("{k}: {v}")).collect();
        Some(Pick { sel, title, lines })
    }

    fn pointer_down(self, e: &web_sys::PointerEvent) {
        if let Some(t) = e.target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()) {
            let _ = t.set_pointer_capture(e.pointer_id());
        }
        let (x, y) = point(e);
        self.st.update_value(|l| l.drag = Some((x, y, 0.0)));
    }

    /// A drag turns the cube; else the hover names what is under the pointer.
    fn pointer_move(self, e: &web_sys::PointerEvent) {
        let (x, y) = point(e);
        let dragging = self
            .st
            .try_update_value(|l| {
                let (px, py, dist) = l.drag?;
                l.scene.turn_by((x - px) * 0.008, (y - py) * 0.008);
                l.drag = Some((x, y, dist + (x - px).abs() + (y - py).abs()));
                Some(())
            })
            .flatten()
            .is_some();
        if dragging {
            self.leave();
            return;
        }
        let Some((a, w)) = self.st.try_with_value(|l| (l.scene.hit(x, y), l.scene.cam.w)) else { return };
        if self.st.try_with_value(|l| l.hover) != Some(a) {
            self.st.update_value(|l| {
                l.hover = a;
                l.scene.hovered = lesson_of(a);
                l.scene.ring.hot = job_of(a);
            });
            self.hover.set(a.and_then(|a| self.pick(a)));
        }
        if self.hover.with_untracked(Option::is_some) {
            let left = tip_left(x, w);
            self.tip_at.set((if left { w - x } else { x }, y, left));
        }
    }

    /// The pointer left the canvas or drags: nothing is hovered, so the same thing hovered again
    /// shows its tip again.
    fn leave(self) {
        let _ = self.st.try_update_value(|l| {
            l.hover = None;
            l.scene.hovered = None;
            l.scene.ring.hot = None;
        });
        if self.hover.with_untracked(Option::is_some) {
            self.hover.set(None);
        }
    }

    /// A press that hardly moved ends in a click (`click`); one that moved was a drag.
    fn pointer_up(self) {
        let drag = self.st.try_update_value(|l| l.drag.take()).flatten();
        self.tap.set_value(drag.is_some_and(|(_, _, dist)| dist < 5.0));
    }

    /// A click selects what is under it, or nothing, and opens a lesson at once where it shows
    /// (`Opens::picks`: in the drawer it leaves the selection as it was). It keeps the selection it
    /// replaced, for a double-click to put back (`double`). The browser counts the clicks (`detail`), so
    /// the second click of a double-click changes nothing.
    fn click(self, e: &web_sys::MouseEvent) {
        let tap = self.tap.try_update_value(std::mem::take).unwrap_or(false);
        if !tap || e.detail() > 1 {
            return;
        }
        let (x, y) = point(e);
        let sel = self.st.try_with_value(|l| l.scene.hit(x, y).and_then(|a| l.sel_of(a))).flatten();
        let was = self.picked.get_untracked();
        self.before.set_value(was.clone());
        if let Some(Sel::Lesson(id)) = &sel {
            self.open(id.clone(), true);
        }
        self.picked.set(Opens::now(full_screen()).picks(sel, was));
    }

    /// Opens the lesson `id` where it shows (`Opens::now`). In the drawer, which then takes the keys
    /// (Escape closes it) from the canvas when it had them (`keys`); they come back to the canvas when
    /// the drawer closes (`Cube`). A double-click's second click lands on the drawer's scrim, which lets
    /// it be (drawer.rs). In the panel, the keys stay where they are.
    fn open(self, id: String, keys: bool) {
        match Opens::now(full_screen()) {
            Opens::Panel => self.picked.set(Some(Sel::Lesson(id))),
            Opens::Drawer => {
                if keys {
                    if let Some(c) = self.canvas.get_untracked() {
                        let _ = c.blur();
                    }
                    self.keys_away.set_value(true);
                }
                self.d.open.set(Some(id));
            }
        }
    }

    /// Into the core (`true`) or back out, which drops a lesson's selection (`out_of_dive`).
    fn dive(self, on: bool) {
        self.st.update_value(|l| {
            l.scene.set_dive(on);
            l.dirty = true;
        });
        self.diving.set(on);
        if on {
            self.nearing.set(false);
        }
        if !on && matches!(self.picked.get_untracked(), Some(Sel::Lesson(_))) {
            self.picked.set(out_of_dive(self.picked.get_untracked()));
        }
        self.leave();
    }

    /// To this machine's ring of CPUs, or back.
    fn near(self, on: bool) {
        if on && self.heads_in() {
            self.dive(false);
        }
        self.st.update_value(|l| {
            l.scene.set_near(on);
            l.dirty = true;
        });
        self.nearing.set(on);
        self.leave();
    }

    fn toggle_near(self) {
        self.near(!self.nearing.get_untracked());
    }

    /// Whether the scene heads into the core: what `diving` shows.
    fn heads_in(self) -> bool {
        self.st.try_with_value(|l| l.scene.diving()).unwrap_or(false)
    }

    fn toggle_dive(self) {
        self.dive(!self.heads_in());
    }

    /// A double-click on the core goes into it or back out (`Scene::toggles_dive`: in a dive anywhere
    /// on it but a lesson, which a click opens); elsewhere it resets the camera. One that goes in or out
    /// leaves the selection as it was before its first click.
    fn double(self, e: &web_sys::MouseEvent) {
        let (x, y) = point(e);
        if self.st.try_with_value(|l| l.scene.toggles_dive(x, y)).unwrap_or(false) {
            self.picked.set(self.before.get_value());
            self.toggle_dive();
        } else if self.st.try_with_value(|l| matches!(l.scene.hit(x, y), Some(Anchor::Seat(_) | Anchor::Job(_)))).unwrap_or(false) {
            self.picked.set(self.before.get_value());
            self.toggle_near();
        } else {
            self.reset();
        }
    }

    /// Escape closes the innermost thing open (`Esc::of`): a lesson's panel, else the dive, else the
    /// selection; while the drawer is open it is the drawer's.
    fn escape(self) {
        let lesson = matches!(self.picked.get_untracked(), Some(Sel::Lesson(_)));
        match Esc::of(self.d.open.get_untracked().is_some(), lesson, self.heads_in() || self.nearing.get_untracked()) {
            Esc::Drawer => {}
            Esc::Lesson | Esc::Selection => self.picked.set(None),
            Esc::Dive => {
                self.dive(false);
                self.near(false);
            }
        }
    }

    fn reset(self) {
        self.st.update_value(|l| {
            l.scene.home();
            l.dirty = true;
        });
        self.nearing.set(false);
    }

    /// Selects the next (or the previous) of the collective, its machines and its drones, in the
    /// scene's order: the keyboard's way to what a click selects.
    fn cycle(self, forward: bool) {
        let Some(all) = self.st.try_with_value(|l| {
            let nodes = l.scene.node_key.iter().map(|k| Sel::Node(*k));
            std::iter::once(Sel::Core).chain(nodes).chain(l.scene.drone_session.iter().map(|s| Sel::Drone(*s))).chain(l.jobs_on_ring()).collect::<Vec<_>>()
        }) else {
            return;
        };
        let at = self.picked.with_untracked(|p| p.as_ref().and_then(|p| all.iter().position(|s| s == p)));
        let n = all.len();
        let next = match (at, forward) {
            (None, true) => 0,
            (None, false) => n.saturating_sub(1),
            (Some(i), true) => (i + 1) % n,
            (Some(i), false) => (i + n - 1) % n,
        };
        self.picked.set(all.get(next).cloned());
    }

    /// Keys on the focused canvas: arrows turn, + and - zoom, 0 resets, ] and [ select the next or
    /// the previous machine or drone, K goes into the core or back out, Escape leaves it or closes the
    /// panel. The page does not scroll under the keys the cube takes.
    fn key(self, e: &web_sys::KeyboardEvent) {
        let k = e.key();
        let step = 0.12;
        let turned = self
            .st
            .try_update_value(|l| {
                match k.as_str() {
                    "ArrowLeft" => l.scene.turn_by(-step, 0.0),
                    "ArrowRight" => l.scene.turn_by(step, 0.0),
                    "ArrowUp" => l.scene.turn_by(0.0, -step),
                    "ArrowDown" => l.scene.turn_by(0.0, step),
                    "+" | "=" => l.scene.cam.zoom *= 1.15,
                    "-" | "_" => l.scene.cam.zoom /= 1.15,
                    _ => return false,
                }
                l.scene.cam.clamp();
                l.dirty = true;
                true
            })
            .unwrap_or(false);
        let other = match k.as_str() {
            "0" => {
                self.reset();
                true
            }
            "Escape" => {
                self.escape();
                true
            }
            "r" | "R" => {
                self.toggle_near();
                true
            }
            "k" | "K" => {
                self.toggle_dive();
                true
            }
            "]" => {
                self.cycle(true);
                true
            }
            "[" => {
                self.cycle(false);
                true
            }
            _ => false,
        };
        if turned || other {
            e.prevent_default();
        }
    }

    /// Plays from `ms` at the chosen rate (live from the present on) and lists what was shown by then.
    fn seek(self, ms: f64, rate: f64) {
        let f = self.filter.get_untracked();
        if let Some((ticks, out)) = self.st.try_update_value(|l| l.seek(ms, rate, f)) {
            self.ticker.set(ticks);
            self.show(out);
        }
    }

    fn set_rate(self, r: f64) {
        self.rate.set(r);
        self.st.update_value(|l| {
            if !l.clock.live() {
                l.clock = Clock::at(l.clock.sim, r);
            }
        });
    }

    /// Dragging the bottom edge sets the view's height; letting go keeps it for the next visit.
    fn grip_down(self, e: &web_sys::PointerEvent) {
        if let Some(t) = e.target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()) {
            let _ = t.set_pointer_capture(e.pointer_id());
        }
        let h = self.root.get_untracked().map_or(MIN_H, |r| f64::from(r.offset_height()));
        self.grip.set_value(Some((f64::from(e.client_y()), h)));
    }

    fn grip_move(self, e: &web_sys::PointerEvent) {
        if let Some((y, h)) = self.grip.get_value() {
            self.height.set(Some((h + f64::from(e.client_y()) - y).max(MIN_H)));
        }
    }

    fn grip_up(self) {
        if self.grip.get_value().is_some() {
            self.grip.set_value(None);
            self.keep_height();
        }
    }

    /// The edge as a separator: arrows move it, Home goes back to the page's own height.
    fn grip_key(self, e: &web_sys::KeyboardEvent) {
        let h = self.root.get_untracked().map_or(MIN_H, |r| f64::from(r.offset_height()));
        let to = match e.key().as_str() {
            "ArrowUp" => Some((h - STEP_H).max(MIN_H)),
            "ArrowDown" => Some(h + STEP_H),
            "Home" => None,
            _ => return,
        };
        e.prevent_default();
        self.height.set(to);
        self.keep_height();
    }

    fn keep_height(self) {
        keep(HEIGHT_KEY, &self.height.get_untracked().map_or_else(String::new, |h| format!("{h:.0}")));
    }

    /// Full screen and back (Esc leaves it too); the canvas follows its new size.
    fn fullscreen(self) {
        let Some(doc) = web_sys::window().and_then(|w| w.document()) else { return };
        if doc.fullscreen_element().is_some() {
            doc.exit_fullscreen();
        } else if let Some(r) = self.root.get_untracked() {
            let _ = r.request_fullscreen();
        }
    }

    fn toggle(self, c: Cat) {
        self.filter.update(|f| *f = f.toggle(c));
        let f = self.filter.get_untracked();
        keep(FILTER_KEY, &f.stored());
        if let Some((ticks, out)) = self.st.try_update_value(|l| {
            l.pending.retain(|next| f.has(next.cat()));
            let mut out = Out::default();
            l.show_jobs(f, &mut out);
            (l.recent(f), out)
        }) {
            self.ticker.set(ticks);
            self.show(out);
        }
    }

    /// The store's time under the pointer on the timeline. The strip's children take no pointer, so
    /// the offset is the strip's own.
    fn strip_ms(self, e: &web_sys::MouseEvent) -> Option<f64> {
        let el = self.strip.get_untracked()?;
        let u = (f64::from(e.offset_x()) / f64::from(el.client_width().max(1))).clamp(0.0, 1.0);
        Some(u * WEEK_MS + self.hist.with_untracked(|h| h.0))
    }

    /// Dragging the timeline holds the clock where it is; letting go plays on from there.
    fn strip_down(self, e: &web_sys::PointerEvent) {
        if let Some(t) = e.target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()) {
            let _ = t.set_pointer_capture(e.pointer_id());
        }
        self.st.update_value(|l| l.scrubbing = true);
        if let Some(ms) = self.strip_ms(e) {
            self.seek(ms, self.rate.get_untracked());
        }
    }

    fn strip_move(self, e: &web_sys::PointerEvent) {
        if self.st.try_with_value(|l| l.scrubbing).unwrap_or(false)
            && let Some(ms) = self.strip_ms(e)
        {
            self.seek(ms, self.rate.get_untracked());
        }
    }

    /// The timeline as a slider: arrows an hour, pages a day, Home its start, End live.
    fn strip_key(self, e: &web_sys::KeyboardEvent) {
        let Some((sim, start)) = self.st.try_with_value(|l| (l.clock.sim, l.start())) else { return };
        let to = match e.key().as_str() {
            "ArrowLeft" | "ArrowDown" => sim - HOUR_MS,
            "ArrowRight" | "ArrowUp" => sim + HOUR_MS,
            "PageDown" => sim - DAY_MS,
            "PageUp" => sim + DAY_MS,
            "Home" => start,
            "End" => f64::INFINITY,
            _ => return,
        };
        e.prevent_default();
        self.seek(to, self.rate.get_untracked());
    }

    /// Where the playback clock is, as the timeline says it.
    fn at_text(self) -> String {
        self.speed.get().map_or_else(
            || "live".to_string(),
            |s| {
                let h = self.head.get();
                format!("{} {} · {}", day_label(h), clock(h), rate_label(s))
            },
        )
    }

    fn head_pct(self) -> f64 {
        ((self.head.get() - self.hist.with(|h| h.0)) / WEEK_MS * 100.0).clamp(0.0, 100.0)
    }

    fn canvas_view(self) -> impl IntoView {
        view! {
            <canvas
                node_ref=self.canvas
                class="cube-canvas"
                tabindex="0"
                role="img"
                aria-label=move || self.hud.with(|h| format!("{} machines, {} drones active, {} tells and asks today. Arrow keys turn, plus and minus zoom, 0 resets, ] and [ select a machine or drone, K goes into the core to its lessons and back, R to this machine's CPUs and jobs and back.", h.machines, h.drones, h.tx_today))
                on:pointerdown=move |e| self.pointer_down(&e)
                on:pointermove=move |e| self.pointer_move(&e)
                on:pointerup=move |_| self.pointer_up()
                on:pointercancel=move |_| self.st.update_value(|l| l.drag = None)
                on:click=move |e| self.click(&e)
                on:pointerleave=move |_| self.leave()
                on:dblclick=move |e| self.double(&e)
                on:keydown=move |e| self.key(&e)
            ></canvas>
        }
    }

    /// The counters. Each title says exactly what its number counts, also to a screen reader; the
    /// number counts up in CSS.
    fn hud_view(self) -> impl IntoView {
        let hud = self.hud;
        let tile = move |label: &'static str, title: &'static str, f: fn(&Hud) -> usize| {
            view! {
                <div class="cube-stat" title=title>
                    <b style=move || format!("--n:{}", hud.with(f)) aria-hidden="true"></b>
                    <span class="cube-vh">{move || hud.with(f)}</span>
                    <span>{label}</span>
                    <span class="cube-vh">{title}</span>
                </div>
            }
        };
        let pulse = self.pulse;
        let meter = move || pulse.with(|p| if p.1 == 0 { 0.0 } else { p.0 as f64 / p.1 as f64 * 100.0 });
        view! {
            <div class="cube-hud">
                <div class="cube-title">"UNIMATRIX · " {move || self.d.collective.get().to_uppercase()}</div>
                <div class="cube-stats">
                    {tile("machines", "machines in the collective: this one and every member it heard of", |h| h.machines)}
                    {tile("links", "machines this one dials or has synced with, on its protocol", |h| h.links)}
                    {tile("drones active", "drone sessions not ended, on every machine", |h| h.drones)}
                    {tile("working", "drone sessions working right now, on every machine", |h| h.working)}
                    {tile("sent today", "tells and asks sent since local midnight (today, your time), on every machine", |h| h.tx_today)}
                    {tile("received today", "times a session was shown a message since local midnight (today, your time)", |h| h.shown_today)}
                    {tile("lessons today", "new lessons written to the collective since local midnight (today, your time); a new version of a lesson is not counted", |h| h.lessons_today)}
                    <div class="cube-stat" title="events of every kind in the last minute of the playback clock; the bar is that against the busiest minute of the last 7 days">
                        <b style=move || format!("--n:{}", pulse.with(|p| p.0)) aria-hidden="true"></b>
                        <span class="cube-vh">{move || pulse.with(|p| p.0)}</span>
                        <span>"pulse / min"</span>
                        <span class="cube-vh">"events of every kind in the last minute of the playback clock, against the busiest minute of the last 7 days"</span>
                        <i class="cube-meter" aria-hidden="true"><i style=move || format!("width:{:.0}%", meter())></i></i>
                    </div>
                    {self.jobs_view()}
                </div>
            </div>
        }
    }

    /// This machine's jobs at the clock's time, or why they are not known; nothing where none are scheduled.
    fn jobs_view(self) -> impl IntoView {
        let shown = Memo::new(move |_| match self.jobs.get() {
            Line::Nothing => None,
            Line::Known(_) => Some(Ok(())),
            Line::Unknown(why) => Some(Err(why)),
        });
        move || match shown.get()? {
            Ok(()) => Some(self.job_tiles().into_any()),
            Err(why) => {
                Some(view! { <div class="cube-stat cube-why" title="local jobs of this machine"><span>"local jobs"</span><em>{why}</em></div> }.into_any())
            }
        }
    }

    fn sums(self) -> Sums {
        if let Line::Known(sums) = self.jobs.get() { sums } else { Sums::default() }
    }

    fn job_tile(self, label: &'static str, title: &'static str, f: fn(Sums) -> usize) -> impl IntoView {
        view! {
            <div class="cube-stat" title=title>
                <b style=move || format!("--n:{}", f(self.sums())) aria-hidden="true"></b>
                <span class="cube-vh">{move || f(self.sums())}</span>
                <span>{label}</span>
                <span class="cube-vh">{title}</span>
            </div>
        }
    }

    fn cpu_tile(self) -> impl IntoView {
        let cpus = move || local::cpus(self.sums());
        let of = move || format!("/{}", self.sums().of_cpu);
        view! {
            <div class="cube-stat" title="CPUs of this machine that Borg has reserved for jobs, of those it may give out">
                <b class="of" style=move || format!("--n:{}", self.sums().cpu.least) aria-hidden="true"><small>{of}</small></b>
                <span class="cube-vh">{move || cpus().said}</span>
                <span>{move || cpus().label}</span>
                <i class="cube-meter" aria-hidden="true"><i style=move || cpus().width()></i></i>
            </div>
        }
    }

    fn memory_tile(self) -> impl IntoView {
        let mib = move || local::mib(self.sums());
        view! {
            <div class="cube-stat" title="memory of this machine that Borg has reserved for jobs, of what it may give out">
                <b class="text">{move || mib().said}</b>
                <span>{move || mib().label}</span>
                <i class="cube-meter" aria-hidden="true"><i style=move || mib().width()></i></i>
            </div>
        }
    }

    fn job_tiles(self) -> impl IntoView {
        view! {
            {self.cpu_tile()}
            {self.memory_tile()}
            {self.job_tile("jobs running", "local jobs that run on this machine", |s| s.running)}
            {self.job_tile("jobs waiting", "local jobs that wait for their share on this machine", |s| s.waiting)}
        }
    }

    /// The middle: the ticker (a lesson's line opens it), the toasts, the panel. The ticker is the
    /// live region on the live clock only: a replay rewrites it every frame, too fast to announce.
    /// Its tones are prefixed (`tk-`, `toast-`): a bare `lesson` is the Knowledge view's card.
    fn mid_view(self) -> impl IntoView {
        let minute = self.minute;
        let since = move |ms: f64| {
            move || {
                minute.track();
                ago(ms)
            }
        };
        let shown = self.shown();
        let shape = Memo::new(move |_| shown.with(|det| det.as_ref().map(Detail::shape)));
        view! {
            <div node_ref=self.mid class=move || self.mid_class()>
                <ol class="cube-ticker" aria-live=move || if self.speed.get().is_some() { "off" } else { "polite" } aria-label="what moved, newest first">
                    <For each=move || self.ticker.get() key=|t| t.id let:t>
                        {match t.lesson.clone() {
                            Some(id) => view! {
                                <li class=format!("tk tk-{} open", t.tone)>
                                    <button on:click=move |_| self.open(id.clone(), false) title="open the lesson">
                                        <span class="tk-kind">{t.kind}</span>{t.line.clone()}<span class="tk-ago">{since(t.ms)}</span>
                                    </button>
                                </li>
                            }.into_any(),
                            None => view! {
                                <li class=format!("tk tk-{}", t.tone)><span class="tk-kind">{t.kind}</span>{t.line.clone()}<span class="tk-ago">{since(t.ms)}</span></li>
                            }.into_any(),
                        }}
                    </For>
                </ol>
                <div class="cube-toasts" aria-hidden="true">
                    <For each=move || self.toasts.get() key=|t| t.id let:t>
                        <div class=format!("cube-toast toast-{}", t.tone)>{t.text}</div>
                    </For>
                </div>
                {move || shape.get().map(|shape| self.panel_view(shape, shown))}
            </div>
        }
    }

    /// What the panel shows: the selection's detail, anew on every response. The lessons are read
    /// untracked: their Effect bumps `rev` once the volume holds them.
    fn shown(self) -> Memo<Option<Detail>> {
        Memo::new(move |_| {
            self.rev.track();
            let sel = self.picked.get()?;
            self.d.lessons.with_untracked(|ls| self.st.try_with_value(|l| detail(l, ls, &sel)))?
        })
    }

    /// The band's class: in a dive a phone hides the ticker there (index.html).
    fn mid_class(self) -> &'static str {
        if self.diving.get() { "cube-mid diving" } else { "cube-mid" }
    }

    /// The selected machine, drone or the collective; it links to what it names. Built anew only
    /// when it is made of something else (`Shape`), so the focus in it stays; a link in it
    /// that selects another hands the focus to the new panel's heading.
    fn panel_view(self, det: Shape, shown: Memo<Option<Detail>>) -> impl IntoView {
        let (picked, refocus) = (self.picked, self.refocus);
        let go = move |s: Sel| {
            refocus.set_value(true);
            picked.set(Some(s));
        };
        let head = NodeRef::<leptos::html::H3>::new();
        head.on_load(move |el| {
            if refocus.try_update_value(std::mem::take).unwrap_or(false) {
                let _ = el.focus();
            }
        });
        let label = format!("selected: {}", det.title);
        let value = move |i: usize| shown.with(|det| det.as_ref().and_then(|det| det.facts.get(i)).map(|(_, value)| value.clone()));
        view! {
            <aside class="cube-panel" aria-label=label>
                <button class="cube-close" on:click=move |_| picked.set(None) aria-label="close">"×"</button>
                <h3 node_ref=head tabindex="-1">{det.title}</h3>
                <dl>
                    {det.facts.into_iter().enumerate().map(|(i, name)| view! { <dt>{name}</dt><dd>{move || value(i)}</dd> }).collect_view()}
                    {det.machine.map(|(k, host)| view! {
                        <dt>"Machine"</dt>
                        <dd><button class="cube-link" on:click=move |_| go(Sel::Node(k))>{host}</button></dd>
                    })}
                </dl>
                {(!det.drones.is_empty()).then(|| view! {
                    <ul class="cube-drones" aria-label="its drones">
                        {det.drones.into_iter().map(|(s, name)| view! {
                            <li><button class="cube-link" on:click=move |_| go(Sel::Drone(s))>{name}</button></li>
                        }).collect_view()}
                    </ul>
                })}
                {(!det.jobs.is_empty()).then(|| view! {
                    <ul class="cube-drones" aria-label="its jobs">
                        {det.jobs.into_iter().map(|(job, name)| view! {
                            <li><button class="cube-link" on:click=move |_| go(Sel::Job(job.clone()))>{name}</button></li>
                        }).collect_view()}
                    </ul>
                })}
                {det.job.then(|| {
                    let b = board();
                    let job = move || shown.with_untracked(|det| det.as_ref().and_then(|det| det.job.clone()));
                    view! { <a class="cube-link" href="#scheduling" on:click=move |_| b.open.set(job())>"Open in Scheduling →"</a> }
                })}
                {det.messages.then(|| view! { <a class="cube-link" href="#messages">"Messages →"</a> })}
            </aside>
        }
    }

    /// The bottom: in a dive the key line, the legend chips that filter, the timeline that scrubs.
    fn deck_view(self) -> impl IntoView {
        let filter = self.filter;
        let rings = Memo::new(move |_| matches!(self.jobs.get(), Line::Known(_)) && filter.get().has(Cat::Jobs));
        view! {
            <div class="cube-deck">
                {move || self.diving.get().then(key_view)}
                <div class="cube-legend" role="group" aria-label="show">
                    {Cat::ALL.into_iter().map(|c| view! {
                        <button
                            class=move || format!("lg {}{}", c.key(), if filter.get().has(c) { "" } else { " off" })
                            aria-pressed=move || filter.get().has(c).to_string()
                            title=c.help()
                            on:click=move |_| self.toggle(c)
                        >{c.label()}</button>
                    }).collect_view()}
                    <span class="lg-help">"drag turns · scroll zooms · double-click goes in or out"</span>
                    <button
                        class="lg-fs lg-dive"
                        aria-pressed=move || self.diving.get().to_string()
                        on:click=move |_| self.toggle_dive()
                        title="into the core: the collective's lessons (K; Esc leaves)"
                    >"◈ knowledge"</button>
                    {move || rings.get().then(|| view! {
                        <button
                            class="lg-fs"
                            aria-pressed=move || self.nearing.get().to_string()
                            on:click=move |_| self.toggle_near()
                            title="to this machine's CPUs and the jobs on them (R; Esc leaves)"
                        >"◎ CPUs"</button>
                    })}
                    <button class="lg-fs" on:click=move |_| self.fullscreen() title="full screen (Esc leaves it)">"⛶ full screen"</button>
                </div>
                {self.timeline_view()}
            </div>
        }
    }

    /// The 7 days as hours stacked by chip, the local midnights, the playhead, and the rates.
    fn timeline_view(self) -> impl IntoView {
        let (speed, rate, hist) = (self.speed, self.rate, self.hist);
        let bars = Memo::new(move |_| hist.with(|h| tally::bars(&h.1, self.filter.get())));
        let days = Memo::new(move |_| midnights(hist.with(|h| h.0)));
        // The rate chosen stays lit, live or not: a click on the strip plays at it.
        let chosen = move |r: f64| rate.get().to_bits() == r.to_bits();
        view! {
            <div class="cube-tl">
                <div class="tl-btns" role="group" aria-label="playback">
                    {RATES.into_iter().map(|r| view! {
                        <button
                            on:click=move |_| self.set_rate(r)
                            aria-pressed=move || chosen(r).to_string()
                            title=format!("replays run at {} the real clock: click the timeline to play from there", rate_label(r))
                        >{rate_label(r)}</button>
                    }).collect_view()}
                    <button class="tl-live" on:click=move |_| self.seek(f64::INFINITY, 0.0) aria-pressed=move || speed.get().is_none().to_string() title="back to what happens now">"● LIVE"</button>
                </div>
                <div
                    node_ref=self.strip
                    class="tl-strip"
                    role="slider"
                    tabindex="0"
                    aria-label="playback time in the last 7 days"
                    aria-valuemin="0"
                    aria-valuemax=HOURS.to_string()
                    aria-valuenow=move || format!("{:.0}", self.head_pct() / 100.0 * HOURS as f64)
                    aria-valuetext=move || self.at_text()
                    on:pointerdown=move |e| self.strip_down(&e)
                    on:pointermove=move |e| self.strip_move(&e)
                    on:pointerup=move |_| self.st.update_value(|l| l.scrubbing = false)
                    on:pointercancel=move |_| self.st.update_value(|l| l.scrubbing = false)
                    on:keydown=move |e| self.strip_key(&e)
                >
                    <svg viewBox=format!("0 0 {HOURS} {TL_H}") preserveAspectRatio="none" aria-hidden="true">
                        {move || bars.get().into_iter().map(|(c, d)| view! { <path class=c.key() d=d /> }).collect_view()}
                    </svg>
                    {move || days.get().into_iter().map(|(x, w)| view! { <span class="tl-day" style=format!("left:{x:.2}%")>{w}</span> }).collect_view()}
                    <span class="tl-head" style=move || format!("left:{:.2}%", self.head_pct())></span>
                </div>
                <span class="tl-at" aria-hidden="true">{move || self.at_text()}</span>
            </div>
        }
    }

    /// The hover's tip: built when what is under the pointer changes or its time runs, moved by its style alone; none
    /// for what the panel shows (`Pick::shows`).
    fn tip_view(self) -> impl IntoView {
        let at = self.tip_at;
        move || {
            let hover = self.hover.get().filter(|h| self.picked.with(|p| h.shows(p.as_ref())));
            hover.map(|h| {
                view! {
                    <div
                        class=move || if at.with(|a| a.2) { "cube-tip flip" } else { "cube-tip" }
                        style=move || at.with(|a| format!("{}:{}px;top:{}px", if a.2 { "right" } else { "left" }, a.0 as i32, a.1 as i32))
                    >
                        <b>{h.title}</b>
                        {h.lines.into_iter().map(|l| view! { <div>{l}</div> }).collect_view()}
                    </div>
                }
            })
        }
    }
}

/// Whether the hover tip for a pointer at `x` on a canvas `w` wide opens to the left of it: where it
/// does not fit right of it at its widest (`TIP_W`) and the left has more room. The tip stands by its
/// near edge (index.html `.cube-tip`), so it narrows to the room on its side and stays on the canvas.
fn tip_left(x: f32, w: f32) -> bool {
    w - x < TIP_W + TIP_GAP && x > w - x
}

/// A pointer's place on the canvas: `offsetX` is in the canvas's own CSS pixels, what the camera's
/// `w` and `h` are, also under a CSS transform of it; nothing over the canvas takes the pointer.
fn point(e: &web_sys::MouseEvent) -> (f32, f32) {
    (e.offset_x() as f32, e.offset_y() as f32)
}

/// The local midnights within the timeline from `start`: where each sits (percent) and its weekday.
fn midnights(start: f64) -> Vec<(f64, &'static str)> {
    let mut out = Vec::new();
    if start <= 0.0 {
        return out;
    }
    // A day and a half on from a midnight is always in the next day, whatever DST does.
    let mut m = local_midnight(local_midnight(start) + 1.5 * DAY_MS);
    while m < start + WEEK_MS {
        out.push(((m - start) / WEEK_MS * 100.0, weekday(m)));
        m = local_midnight(m + 1.5 * DAY_MS);
    }
    out
}

/// Whether an `/api/lessons` answer holds the collective `c`'s lessons.
fn lessons_of(answer: &serde_json::Value, c: &str) -> bool {
    !c.is_empty() && answer["collective"].as_str() == Some(c)
}

/// A lesson as the core's volume reads it, borrowed.
fn item(l: &api::Lesson) -> Item<'_> {
    Item {
        id: &l.id,
        system: l.scope.first().map_or("general", String::as_str),
        area: if l.area.is_empty() { "other" } else { &l.area },
        activation: l.activation,
        changed: l.changed,
        ignored: l.ignored,
        corrected: l.corrected,
        vetoed: l.vetoed,
        dormant: l.dormant,
        consolidated: l.consolidated,
        absorbed: l.absorbed.is_some(),
    }
}

/// In a dive, how the lessons are drawn, over the canvas in two rows. First what is drawn: a bay per
/// concern area (volume.rs `nest`), built as one of the Borg kinds handed out by name (interior.rs
/// `kinds`) and sized by its lessons; a light per lesson (interior.rs `Seat`), brighter by its
/// activation rank (volume.rs `ranks`, paint.rs `light_of`), dormant ones at `LIGHT_DORMANT`; and what
/// hover, a click and the keys do (a phone hides that part). Then the colours of `Item::tone` in its
/// order as paint.rs draws them (`lesson_ink`: one an outside store holds in the dull green), each a
/// swatch in canvas.rs's palette and its meaning, and the halo of a consolidated lesson (paint.rs
/// `shine`). A phone shows only the colours, each in a word or two (its whole meaning as its title),
/// so the key takes a line or two of the band the core is framed in, not six.
fn key_view() -> impl IntoView {
    let swatch = |class: &'static str, long: &'static str, short: &'static str| {
        view! { <span title=long><i class=format!("ky {class}")></i><span class="ky-long">{long}</span><span class="ky-short">{short}</span></span> }
    };
    view! {
        <p class="cube-key" role="note" aria-label="how the lessons in the core are drawn">
            <span class="ky-what">"an area per concern, a Borg structure by name, size by lessons; a light per lesson, brighter = stronger, dim = dormant"</span>
            <span class="ky-help">"hover names · click opens · K or Esc leaves"</span>
            <b class="ky-br"></b>
            {swatch("ky-blue", "not judged yet", "not judged")}
            {swatch("ky-red", "corrected or vetoed more than acted on", "corrected")}
            {swatch("ky-green", "acted on in ≥ half of judged sessions", "acted on")}
            {swatch("ky-dull", "acted on in under half, or in an outside store", "seldom acted on")}
            {swatch("ky-halo", "halo: long-term", "halo: long-term")}
        </p>
    }
}

#[component]
pub fn Cube() -> impl IntoView {
    let u = Ui::new();
    // Another collective: start over.
    Effect::new(move |_| {
        let _ = u.d.collective.get();
        u.st.update_value(|l| {
            l.model.clear();
            l.pending.clear();
            l.synced.clear();
            l.scene.fx.clear();
            l.got = Got::Nothing;
        });
        u.ticker.set(Vec::new());
        u.toasts.set(Vec::new());
        u.picked.set(None);
        u.fetch(true);
    });
    // The collective's lessons, as the Knowledge tab has them, into the core, borrowed: only once the
    // lessons held are the shown collective's own (`/api/lessons` names it), so after a switch, or
    // while an answer for the one before is late, the core is empty. The borrow of the lessons ends
    // before the signals are set.
    let lessons = u.d.source("lessons").raw;
    let theirs = Memo::new(move |_| lessons.with(|v| u.d.collective.with(|c| lessons_of(v, c))));
    Effect::new(move |_| {
        let theirs = theirs.get();
        let gone = u.d.lessons.with(|ls| {
            let items: Vec<Item> = if theirs { ls.iter().map(item).collect() } else { Vec::new() };
            u.st.try_update_value(|l| l.lessons(&items))
        });
        if gone == Some(true) {
            u.hover.set(None);
        }
        u.rev.update(|r| *r = r.wrapping_add(1));
    });
    // The board has an answer about this machine's jobs.
    let b = board();
    follow(b, u.d, Looks::Replay);
    Effect::new(move |_| {
        b.recorded_at.track();
        u.take_jobs(b.machine.get());
    });
    // The drawer a click on the canvas opened has closed: the keys come back to the canvas.
    Effect::new(move |_| {
        if u.d.open.get().is_none()
            && u.keys_away.try_update_value(std::mem::take).unwrap_or(false)
            && let Some(c) = u.canvas.get_untracked()
        {
            let _ = c.focus();
        }
    });
    // The stream named the Cube's files.
    Effect::new(move |prev: Option<u32>| {
        let n = u.d.mesh.get();
        if prev.is_some() {
            u.fetch(false);
        }
        n
    });
    u.canvas.on_load(move |el| u.start(el));
    on_cleanup(move || u.stop());

    view! {
        <section
            node_ref=u.root
            class="cube"
            style=move || u.height.get().map(|h| format!("height:{h:.0}px")).unwrap_or_default()
            aria-label="The collective as a cube: machines, drones and what moves between them, live"
        >
            {u.canvas_view()}
            <div class="cube-ui">
                {u.hud_view()}
                {u.mid_view()}
                {u.deck_view()}
            </div>
            {u.tip_view()}
            <div
                class="cube-grip"
                role="separator"
                aria-orientation="horizontal"
                aria-label="the view's height: drag, or arrow keys; Home or a double-click for the default"
                title="drag to resize · double-click for the default height"
                tabindex="0"
                on:pointerdown=move |e| u.grip_down(&e)
                on:pointermove=move |e| u.grip_move(&e)
                on:pointerup=move |_| u.grip_up()
                on:pointercancel=move |_| u.grip_up()
                on:dblclick=move |_| {
                    u.height.set(None);
                    u.keep_height();
                }
                on:keydown=move |e| u.grip_key(&e)
            ></div>
        </section>
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{
        Anchor, Clock, Esc, Filter, Live, Opens, Out, Pick, RATES, Record, Sel, TIP_GAP, TIP_W, detail, item, lessons_of, of, out_of_dive, tip_left, top_share,
    };
    use crate::api::{Lesson, parse_lessons};
    use crate::volume::Item;

    fn lessons() -> Vec<Lesson> {
        let v = serde_json::json!({ "lessons": [
            { "id": "strong", "question": "Is the retry idempotent?", "scope": ["billing"], "area": "testing", "activation": 5.0,
              "changed": 3.0, "ignored": 1.0, "corrected": 1.0, "usage": { "block": 2.0, "live_ask": 1.0 }, "consolidated": true },
            { "id": "weak", "question": "Is the cache warm?", "activation": 1.0, "dormant": true },
        ]});
        parse_lessons(&v, &BTreeMap::new())
    }

    fn live(ls: &[Lesson]) -> Live {
        let mut l = Live::default();
        let items: Vec<Item> = ls.iter().map(item).collect();
        l.lessons(&items);
        l
    }

    #[test]
    fn a_lesson_ranks_as_the_share_of_lessons_at_least_as_strong() {
        assert_eq!(top_share(1.0, 340), 1, "the strongest of many");
        assert_eq!(top_share(0.0, 340), 100, "the weakest");
        assert_eq!(top_share(0.5, 3), 67, "two of three at least as strong");
        assert_eq!(top_share(0.0, 1), 100);
        assert_eq!(top_share(1.0, 0), 100);
    }

    /// The hover's two facts come first: where it sits and its strength as the volume ranks it.
    #[test]
    fn a_lesson_detail_says_where_it_sits_how_strong_and_what_sessions_did() {
        let ls = lessons();
        let l = live(&ls);
        let det = detail(&l, &ls, &Sel::Lesson("strong".into())).expect("a lesson in the store");
        assert_eq!(det.title, "Is the retry idempotent?");
        let facts: Vec<(&str, &str)> = det.facts.iter().map(|(k, v)| (*k, v.as_str())).collect();
        assert_eq!(
            facts,
            [
                ("Where", "billing · testing"),
                ("Strength", "top 50 % of 2 by activation"),
                ("Acted on", "3"),
                ("Ignored", "1"),
                ("Corrected", "1"),
                ("Vetoed", "0"),
                ("Asked", "3 times"),
                ("State", "long-term"),
            ]
        );
        let weak = detail(&l, &ls, &Sel::Lesson("weak".into())).expect("a lesson in the store");
        assert_eq!(weak.facts[0], ("Where", "general · other".to_string()));
        assert_eq!(weak.facts[1], ("Strength", "top 100 % of 2 by activation".to_string()));
        assert_eq!(weak.facts.last(), Some(&("State", "dormant".to_string())));
        assert_eq!(detail(&l, &ls, &Sel::Lesson("gone".into())), None);
    }

    #[test]
    fn a_lesson_under_the_pointer_selects_it_by_id() {
        let ls = lessons();
        let l = live(&ls);
        let i = l.scene.vol.find("weak").expect("in the volume");
        assert_eq!(l.sel_of(Anchor::Lesson(i)), Some(Sel::Lesson("weak".into())));
        assert_eq!(l.sel_of(Anchor::Lesson(99)), None);
    }

    /// A rebuild moves the hovered lesson to its new index; when it is gone the tip goes too.
    #[test]
    fn the_hover_follows_its_lesson_through_a_rebuild_and_ends_with_it() {
        let ls = lessons();
        let mut l = live(&ls);
        let i = l.scene.vol.find("weak").expect("in the volume");
        l.hover = Some(Anchor::Lesson(i));
        l.scene.hovered = Some(i);
        let only_weak: Vec<Item> = ls.iter().rev().map(item).collect();
        assert!(!l.lessons(&only_weak), "still there");
        let j = l.scene.vol.find("weak").expect("still in the volume");
        assert_ne!(i, j, "the order changed its index");
        assert_eq!((l.hover, l.scene.hovered), (Some(Anchor::Lesson(j)), Some(j)));
        assert!(l.lessons(&[item(&ls[0])]), "gone: the tip goes");
        assert_eq!((l.hover, l.scene.hovered), (None, None));
        l.hover = Some(Anchor::Core);
        assert!(!l.lessons(&[]), "a hover on the core stays");
        assert_eq!(l.hover, Some(Anchor::Core));
    }

    /// The view with the jobs of `ring.rs` as the queue has them now: job `t` on the CPUs of `cpus`.
    fn show(l: &mut Live, cpus: u32, jobs: &[(u64, &[u32])]) {
        let live = |(ticket, ids): &(u64, &[u32])| {
            let share = serde_json::json!({ "cpu": ids.len(), "cpu_ids": ids, "memory_mib": 1 });
            serde_json::json!({ "ticket": ticket, "phase": "running", "started_ms": 1000, "cpu": ids.len(), "memory_mib": 1, "reserved": share })
        };
        let all: Vec<u32> = jobs.iter().flat_map(|(_, ids)| ids.iter().copied()).collect();
        let answer = serde_json::json!({
            "now_ms": 100_000, "range": { "from_ms": 1, "to_ms": 100_000 }, "scheduling": "on",
            "capacity": { "cpu": cpus, "cpu_ids": (0..cpus).collect::<Vec<_>>(), "memory_mib": 9 },
            "queue": { "state": "ok", "reserved": { "cpu": all.len(), "cpu_ids": all, "memory_mib": 1 }, "jobs": jobs.iter().map(live).collect::<Vec<_>>() },
            "history": { "state": "empty" },
        });
        let machine = crate::jobs::parse(&answer.to_string()).expect("an answer").0;
        l.jobs.take(Some(std::sync::Arc::new(machine)), &Record::default(), |_| 0);
        l.show_jobs(Filter::from_stored(""), &mut Out::default());
    }

    /// Every answer builds the ring anew, and the pointer has not moved.
    #[test]
    fn what_is_under_the_pointer_stays_through_an_answer() {
        let mut l = Live::default();
        // The ring lies round this machine.
        (l.scene.node_me, l.scene.node_pos) = (vec![true], vec![[1.0, 0.0, 0.0]]);
        show(&mut l, 8, &[(1, &[0, 1])]);
        l.hover = Some(Anchor::Seat(5));
        show(&mut l, 8, &[(1, &[0, 1])]);
        assert_eq!(l.hover, Some(Anchor::Seat(5)), "it is still free");
        show(&mut l, 8, &[(1, &[0, 1]), (2, &[4, 5])]);
        assert_eq!((l.hover, l.scene.ring.hot), (Some(Anchor::Job(1)), Some(1)), "a job took it");
        show(&mut l, 8, &[(2, &[4, 5])]);
        assert_eq!(l.hover, Some(Anchor::Job(0)), "the same job, another index");
        show(&mut l, 8, &[]);
        assert_eq!((l.hover, l.scene.ring.hot), (None, None), "the job is gone");
        l.hover = Some(Anchor::Seat(5));
        show(&mut l, 4, &[]);
        assert_eq!(l.hover, None, "there is no such CPU any more");
        l.hover = Some(Anchor::Core);
        show(&mut l, 8, &[]);
        assert_eq!(l.hover, Some(Anchor::Core));
    }

    /// Between two events of the jobs a replay may pass hours: what is said of the job goes on.
    #[test]
    fn a_running_time_is_told_as_the_clock_goes_on() {
        let mut l = Live::default();
        show(&mut l, 8, &[(1, &[0])]);
        let runs = |l: &Live| detail(l, &[], &Sel::Job((Some(1), None))).map(|det| (det.facts[1].clone(), det.shape()));
        let told = |l: &mut Live, sim: f64, t: f64| {
            l.clock.sim = sim;
            l.tells(t)
        };
        assert!(told(&mut l, 61_000.0, 1.0));
        let (before, shape) = runs(&l).expect("a job on the ring");
        assert!(!told(&mut l, 61_900.0, 9.0), "the same second");
        assert!(!told(&mut l, 601_000.0, 1.1), "a fast replay, too soon for the eye");
        assert!(told(&mut l, 1_201_000.0, 1.3));
        let (after, same) = runs(&l).expect("a job on the ring");
        assert_eq!((before.1.as_str(), after.1.as_str()), ("1m00s", "20m00s"));
        assert_eq!(shape, same, "the panel and the focus in it stay");
    }

    /// A replay runs on the real clock: at 600× ten minutes pass in each real second, however the
    /// frames fall (uneven, dropped, a hidden tab's gap), and a new rate runs on from where it is.
    #[test]
    fn a_replay_keeps_the_real_clock() {
        let edge = f64::INFINITY;
        let mut c = Clock::at(0.0, 600.0);
        for t in [10.0, 10.016, 10.05, 10.3, 12.0, 16.0] {
            c.run(t, edge);
        }
        assert!((c.sim - 6.0 * 600_000.0).abs() < 1e-6, "{}", c.sim);
        c = Clock::at(c.sim, RATES[0]);
        c.run(16.5, edge);
        c.run(17.5, edge);
        assert!((c.sim - (3_600_000.0 + 3_600_000.0)).abs() < 1e-6, "{}", c.sim);
        c.run(1000.0, 5_000_000.0);
        assert!((c.sim - 5_000_000.0).abs() < 1e-6, "stops at the edge");
        assert_eq!(RATES, {
            let mut r = RATES;
            r.sort_by(|a, b| b.total_cmp(a));
            r
        });
    }

    #[test]
    fn the_core_takes_only_the_shown_collectives_own_lessons() {
        let answer = serde_json::json!({"collective": "team", "lessons": []});
        assert!(lessons_of(&answer, "team"));
        // The one before, while the new one's answer is out; none yet; no collective chosen.
        assert!(!lessons_of(&answer, "solo"));
        assert!(!lessons_of(&serde_json::Value::Null, "team"));
        assert!(!lessons_of(&serde_json::json!({"collective": ""}), ""));
    }

    #[test]
    fn in_full_screen_a_lesson_opens_in_the_cubes_panel_not_the_drawer_behind_it() {
        assert_eq!(Opens::now(true), Opens::Panel);
        assert_eq!(Opens::now(false), Opens::Drawer);
    }

    /// A lesson clicked outside full screen opens in the drawer alone: the panel keeps what it showed,
    /// so closing the drawer leaves no copy of the lesson behind.
    #[test]
    fn a_clicked_lesson_shows_in_one_place() {
        let lesson = Some(Sel::Lesson("strong".into()));
        assert_eq!(Opens::Drawer.picks(lesson.clone(), Some(Sel::Core)), Some(Sel::Core));
        assert_eq!(Opens::Drawer.picks(lesson.clone(), None), None);
        assert_eq!(Opens::Panel.picks(lesson.clone(), Some(Sel::Core)), lesson);
        // Anything else a click hits is selected wherever lessons open.
        assert_eq!(Opens::Drawer.picks(Some(Sel::Node(3)), Some(Sel::Core)), Some(Sel::Node(3)));
        assert_eq!(Opens::Drawer.picks(None, Some(Sel::Core)), None);
    }

    /// Escape closes the innermost thing first: a lesson's panel before the dive it lies in; and leaving
    /// the dive any way drops a lesson's panel, whose light is out of reach outside it.
    #[test]
    fn escape_closes_a_lessons_panel_before_the_dive() {
        assert_eq!(Esc::of(true, true, true), Esc::Drawer);
        assert_eq!(Esc::of(false, true, true), Esc::Lesson);
        assert_eq!(Esc::of(false, false, true), Esc::Dive);
        assert_eq!(Esc::of(false, false, false), Esc::Selection);
        assert_eq!(out_of_dive(Some(Sel::Lesson("strong".into()))), None);
        assert_eq!(out_of_dive(Some(Sel::Node(3))), Some(Sel::Node(3)));
    }

    #[test]
    fn a_drone_is_named_one_of_many() {
        assert_eq!(of(7, 9), "Seven of Nine");
        assert_eq!(of(25, 39), "Twenty-Five of Thirty-Nine");
        assert_eq!(of(20, 90), "Twenty of Ninety");
        assert_eq!(of(99, 100), "Ninety-Nine of 100");
    }

    #[test]
    fn the_hover_tip_opens_where_it_has_the_room() {
        for w in [373.0f32, 680.0, 1200.0] {
            for x in (0..w as u16).map(f32::from) {
                let (right, left) = (w - x - TIP_GAP, x - TIP_GAP);
                let room = if tip_left(x, w) { left } else { right };
                assert!(room >= TIP_W || room >= right.max(left), "x {x} on {w}: {room} px of room");
            }
        }
        // A wide canvas keeps the tip right of the pointer until it would not fit.
        assert!(!tip_left(900.0, 1200.0) && tip_left(1000.0, 1200.0));
    }

    #[test]
    fn the_tip_does_not_show_what_the_panel_shows() {
        let lesson = |id: &str| Sel::Lesson(id.into());
        let pick = Pick { sel: lesson("L1"), title: "Is the price read from the price table?".into(), lines: Vec::new() };
        // The lesson the panel shows, the pointer still on its light: the panel names it, no tip over it.
        assert!(!pick.shows(Some(&lesson("L1"))));
        assert!(pick.shows(Some(&lesson("L2"))) && pick.shows(Some(&Sel::Core)) && pick.shows(None));
    }
}
