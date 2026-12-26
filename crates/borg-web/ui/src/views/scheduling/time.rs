//! Jobs over time: up to a day a bar per job in rows by group with the CPUs reserved below, longer periods a
//! column per day. Bars are paths of an SVG, a few per row, so the number of jobs makes no nodes. The keyboard
//! and a screen reader reach each job in the lists.

use std::sync::Arc;

use leptos::html;
use leptos::prelude::*;

use super::super::ranking::{pointer, tip_style, width_of};
use super::now::legend;
use super::past::facts;
use super::{Board, Range, pager};
use crate::jobs::groups::{Day, Totals};
use crate::jobs::timeline::{Axis, Held, LANE, Row, drawn, held, hit, labels, paths, rows, ticks};
use crate::jobs::{Job, State, count, cpu_text, lasting};
use crate::util::{DAY_MS, clock, day_num, day_of_ms, moment, short_day, zone_ms};

/// Display: the groups shown at first, and the lanes of each.
const ROWS: usize = 8;
const LANES: usize = 6;
/// Display: the height of the CPU chart, px, and the width of one of its steps.
const CPU_H: f64 = 120.0;
const PART_W: f64 = 4.0;

/// What the pointer is on, and where in the chart's box.
type Hover = RwSignal<Option<(f64, f64, Arc<Job>)>>;

#[derive(Clone, Copy)]
struct Chart {
    b: Board,
    host: NodeRef<html::Div>,
    axis: Memo<Axis>,
    now: Memo<f64>,
    hover: Hover,
}

impl Chart {
    fn new(b: Board, host: NodeRef<html::Div>) -> Self {
        let wide = width_of(host);
        // The clock in steps of a pixel, so that a day is not drawn each second.
        let now = Memo::new(move |_| {
            let (from, to) = b.shown.get().bounds(b.clock.get());
            let step = ((to - from) / wide.get().max(1.0)).max(1000.0);
            (b.clock.get() / step).ceil() * step
        });
        let axis = Memo::new(move |_| {
            let (from, to) = b.shown.get().bounds(now.get());
            Axis { from, to, width: wide.get() }
        });
        Self { b, host, axis, now, hover: RwSignal::new(None) }
    }
}

/// Where the pointer is in the element that listens.
fn inside(e: &web_sys::MouseEvent) -> Option<(f64, f64)> {
    use wasm_bindgen::JsCast;
    let r = e.current_target()?.dyn_into::<web_sys::Element>().ok()?.get_bounding_client_rect();
    Some((f64::from(e.client_x()) - r.left(), f64::from(e.client_y()) - r.top()))
}

fn say(row: &Row) -> String {
    let of = |state| row.bars.iter().filter(|bar| bar.job.state == state).count();
    let more = [(State::Running, "running"), (State::Waiting, "waiting"), (State::Failed, "failed"), (State::LeftOver, "left over")];
    let more: String = more.into_iter().filter(|(state, _)| of(*state) > 0).map(|(state, word)| format!(", {} {word}", of(state))).collect();
    format!("{}: {}{more}", row.name, count(row.bars.len(), "job"))
}

/// The bars of a row as SVG.
fn bars(c: Chart, row: &Row, lanes: usize) -> impl IntoView + use<> {
    let p = paths(row, lanes, |job| c.b.slot(job));
    let colours = p.colours.into_iter().map(|(slot, wait, run)| {
        view! { <g class=format!("d{slot}")><path class="jb-wait" d=wait /><path class="jb-run" d=run /></g> }
    });
    let names = labels(row, lanes)
        .into_iter()
        .map(|(x, lane, text)| view! { <text x=format!("{:.1}", x + 6.0) y=format!("{:.1}", lane as f64 * LANE + 12.0)>{text}</text> });
    view! { {colours.collect_view()}<path class="jb-left" d=p.left /><path class="jb-failed" d=p.failed />{names.collect_view()} }
}

/// The name of a row, how many jobs it has, and the button for the lines that do not show.
fn row_name(row: Memo<Option<Row>>, open: RwSignal<bool>) -> impl IntoView {
    let name = move || row.with(|row| row.as_ref().map(|row| view! { {row.name.clone()}<small>{count(row.bars.len(), "job")}</small> }));
    let more = move || {
        row.with(|row| row.as_ref().map(|row| row.lanes)).filter(|lanes| *lanes > LANES).map(|lanes| {
            let text = if open.get() { "Fewer lines".into() } else { format!("{} more", count(lanes - LANES, "line")) };
            view! { <button class="more" aria-expanded=open.get().to_string() on:click=move |_| open.update(|open| *open = !*open)>{text}</button> }
        })
    };
    view! { <div class="jb-tname">{name}{more}</div> }
}

/// The job under the pointer in a row.
fn under(row: Memo<Option<Row>>, e: &web_sys::MouseEvent) -> Option<Arc<Job>> {
    let (x, y) = inside(e)?;
    row.with_untracked(|row| hit(row.as_ref()?, x, y).cloned())
}

fn time_row(c: Chart, all: Memo<Vec<Row>>, key: String) -> impl IntoView {
    let row = Memo::new(move |_| all.with(|all| all.iter().find(|row| row.key == key).cloned()));
    let open = RwSignal::new(false);
    let lanes = move || row.with(|row| row.as_ref().map_or(1, |row| if open.get() { row.lanes } else { row.lanes.min(LANES) }));
    let moved = move |e: web_sys::MouseEvent| c.hover.set(under(row, &e).and_then(|job| pointer(c.host, &e).map(|(x, y)| (x, y, job))));
    let clicked = move |e: web_sys::MouseEvent| {
        if let Some(job) = under(row, &e) {
            c.b.open.set(Some(job));
        }
    };
    let height = move || format!("{:.0}", lanes() as f64 * LANE);
    let shape = move || row.with(|row| row.as_ref().map(|row| bars(c, row, lanes())));
    view! {
        <div class="jb-trow">
            {row_name(row, open)}
            <svg role="img" class:pick=move || c.hover.with(Option::is_some) height=height aria-label=move || row.with(|row| row.as_ref().map(say))
                on:mousemove=moved on:mouseleave=move |_| c.hover.set(None) on:click=clicked>{shape}</svg>
        </div>
    }
}

fn axis(c: Chart) -> impl IntoView {
    move || {
        let axis = c.axis.get();
        // Display: a time every 110 px at most.
        let most = ((axis.width / 110.0) as usize).max(2);
        let marks = ticks(axis, most, zone_ms(axis.to)).into_iter().map(|ms| (axis.x(ms), clock(ms)));
        let ends = !c.b.shown.get().fixed(c.now.get());
        // Display: no time so close to the end that it runs into "now".
        let room = move |x: &f64| *x >= 18.0 && *x <= axis.width - if ends { 48.0 } else { 18.0 };
        view! {
            <div class="jb-axis" aria-hidden="true">
                {marks.filter(|(x, _)| room(x)).map(|(x, text)| view! { <span style=format!("left:{x:.0}px")>{text}</span> }).collect_view()}
                {ends.then(|| view! { <span class="now">"now"</span> })}
            </div>
        }
    }
}

fn tip(c: Chart) -> impl IntoView {
    move || {
        let (x, y, job) = c.hover.get()?;
        let now = c.b.clock.get();
        let long = match job.state {
            State::Waiting => job.waited(now).map(|ms| format!("waits {}", lasting(ms))),
            State::Running => job.ran(now).map(|ms| format!("runs {}", lasting(ms))),
            _ => job.ran(now).map(|ms| format!("ran {}", lasting(ms))),
        };
        let (_, word) = job.state.label();
        let waited = job.waited(now).filter(|ms| job.state != State::Waiting && *ms >= 1000.0).map(|ms| format!(" · waited {}", lasting(ms)));
        let style = tip_style(x, y, c.host.get_untracked().map_or(0.0, |el| f64::from(el.client_width())));
        Some(view! {
            <div class="ro-tip" style=style>
                <b>{job.what().to_owned()}</b>" "{job.name()}<div>{word}{long.map(|long| format!(" · {long}"))}{waited}</div>
                <div>{cpu_text(&job)}</div><div class="r">{job.who()}</div>
            </div>
        })
    }
}

fn most_cpu(b: Board) -> Option<f64> {
    b.machine.with(|m| m.as_ref().and_then(|m| m.capacity.as_ref()).map(|pool| f64::from(pool.cpu)))
}

/// The jobs that held CPUs at a time, for the CPU chart's reading.
fn holding(b: Board, ms: f64, now: f64) -> Vec<String> {
    let held = |job: &&Arc<Job>| {
        let end = if job.state.live() { Some(now) } else { job.released };
        !job.borrows && job.held_from().is_some_and(|start| start <= ms) && end.is_some_and(|end| ms < end)
    };
    b.jobs()
        .iter()
        .filter(held)
        .map(|job| format!("{} {}", job.bounds.map_or_else(|| "?".into(), |held| held.cpu.text(|cpu| cpu.to_string())), job.what()))
        .collect()
}

/// The reading of one step of the CPU chart.
fn reading(c: Chart, all: &Held, part: usize, parts: usize) -> impl IntoView + use<> {
    // Display: more would cover the chart.
    const NAMED: usize = 8;
    let axis = c.axis.get();
    let ms = axis.at((part as f64 + 0.5) / parts as f64 * axis.width);
    let jobs = holding(c.b, ms, c.now.get());
    let rest = jobs.len().saturating_sub(NAMED);
    let rest = (rest > 0).then(|| view! { <div class="r">{format!("and {}, in the rows above", count(rest, "job"))}</div> });
    let of = most_cpu(c.b).map(|cpu| format!(" of {cpu:.0}")).unwrap_or_default();
    let style = tip_style(axis.x(ms), 4.0, axis.width);
    view! {
        <span class="jb-hair" style=format!("left:{:.1}px", axis.x(ms))></span>
        <div class="ro-tip" style=style role="status">
            <b>{format!("{} · {:.1}{of} CPUs", moment(ms), all.total(part))}</b>
            {jobs.into_iter().take(NAMED).map(|job| view! { <div>{job}</div> }).collect_view()}{rest}
        </div>
    }
}

/// The step an arrow key moves to.
fn step(key: &str, at: Option<usize>, parts: usize) -> Option<usize> {
    let last = parts.saturating_sub(1);
    match key {
        "ArrowLeft" => Some(at.unwrap_or(parts).saturating_sub(1)),
        "ArrowRight" => Some(at.map_or(0, |at| at + 1).min(last)),
        "Home" => Some(0),
        "End" => Some(last),
        _ => None,
    }
}

fn cpu_chart(c: Chart) -> impl IntoView {
    let parts = Memo::new(move |_| ((c.axis.get().width / PART_W) as usize).max(1));
    let all = Memo::new(move |_| held(&c.b.jobs(), c.axis.get(), c.now.get(), parts.get(), |job| c.b.slot(job)));
    // The highest step if the settings do not say how many CPUs there are.
    let most = Memo::new(move |_| {
        let top = all.with(|all| (0..parts.get()).map(|part| all.total(part)).fold(1.0, f64::max));
        most_cpu(c.b).map_or(top, |cpu| cpu.max(top))
    });
    let at = RwSignal::new(None::<usize>);
    let moved = move |e: web_sys::MouseEvent| at.set(inside(&e).map(|(x, _)| ((x.max(0.0) / PART_W) as usize).min(parts.get_untracked().saturating_sub(1))));
    let key = move |e: web_sys::KeyboardEvent| {
        if let Some(to) = step(&e.key(), at.get_untracked(), parts.get_untracked()) {
            e.prevent_default();
            at.set(Some(to));
        }
    };
    let areas = move || {
        let areas = all.with(|all| all.areas(c.axis.get().width, CPU_H, most.get()));
        areas.into_iter().map(|(slot, d)| view! { <path class=format!("jb-area d{slot}") d=d /> }).collect_view()
    };
    let queue = move || c.b.machine.with(|m| m.as_ref().is_none_or(|m| m.queue.readable && m.queue.missing.is_none()));
    let unknown = move || all.with(|all| all.lacks(queue())).map(|lacks| format!(" · {lacks}"));
    let read = move || at.get().map(|part| all.with(|all| reading(c, all, part.min(parts.get().saturating_sub(1)), parts.get())));
    let shape = move || view! { <svg height=format!("{CPU_H:.0}") aria-hidden="true">{areas}</svg> };
    view! {
        <div class="jb-trow jb-cpu">
            <div class="jb-tname">"CPUs reserved"<small>{move || format!("top line: {:.0}", most.get())}{unknown}</small></div>
            <div class="jb-plot" tabindex="0" role="group" aria-label="CPUs reserved over time. The arrow keys read it." on:mousemove=moved on:mouseleave=move |_| at.set(None)
                on:blur=move |_| at.set(None) on:keydown=key>{shape}{read}</div>
        </div>
    }
}

/// Said when a list or a chart does not hold the whole period.
fn gaps(b: Board) -> impl IntoView {
    move || {
        let (range, now) = (b.shown.get(), b.clock.get());
        let (from, to) = range.bounds(now);
        let since = b.machine.with(|m| m.as_ref().and_then(|m| m.since)).filter(|since| *since > from + 60_000.0);
        let loaded = b.past.with(|p| p.as_ref().and_then(|p| p.complete_from())).filter(|_| !range.long());
        let since = since.map(|ms| format!("The first job on record ended {}. ", moment(ms)));
        let crossed = (range.fixed(now) && to + DAY_MS < now).then_some("A job that ended more than a day after this one is not drawn. ");
        let loaded = loaded.map(|ms| view! { {format!("Before {} not all jobs are drawn. ", moment(ms))}<button class="more" on:click=move |_| b.load_older()>"Load older jobs"</button> });
        (since.is_some() || crossed.is_some() || loaded.is_some()).then(|| view! { <p class="how">{since}{crossed}{loaded}</p> })
    }
}

fn day_text(day: &Day) -> String {
    let totals = Totals { jobs: day.jobs, failed: day.failed, waited: day.waited, cpu: day.cpu };
    let name = day_num(&day.day).map_or_else(|| day.day.clone(), short_day);
    let cpu = day.cpu.map_or_else(|| "CPU time not known".into(), |cpu| format!("{} CPU time reserved", lasting(cpu.reserved_ms)));
    format!("{name}: {cpu} · {}", facts(&totals))
}

/// A column per day of the period, also for a day without jobs.
fn calendar(b: Board) -> Vec<(i64, Day)> {
    let (from, to) = b.shown.get().bounds(b.clock.get_untracked());
    let local = |ms: f64| day_of_ms(ms + zone_ms(ms));
    let days = b.past.with(|p| p.as_ref().map(|p| p.days.clone()).unwrap_or_default());
    let find = |n: i64| days.iter().find(|day| day_num(&day.day) == Some(n)).cloned();
    (local(from)..=local(to)).map(|n| (n, find(n).unwrap_or_default())).collect()
}

fn column(b: Board, read: RwSignal<Option<String>>, n: i64, day: Day, most: f64, labelled: bool) -> impl IntoView {
    let high = |ms: f64| format!("height:{:.1}%", ms / most.max(1.0) * 100.0);
    let bars = day.cpu.map(|cpu| view! { <i style=high(cpu.reserved_ms)></i><i style=high(cpu.used_ms.min(cpu.reserved_ms))></i> });
    let text = if day.jobs == 0 { format!("{}: no finished job", short_day(n)) } else { day_text(&day) };
    let (hovered, focused) = (text.clone(), text.clone());
    view! {
        <button class="jb-day" aria-label=text on:mouseenter=move |_| read.set(Some(hovered.clone())) on:focus=move |_| read.set(Some(focused.clone())) on:click=move |_| b.choose(Range::Day(n))>
            <span class="jb-column">{bars}</span><small>{labelled.then(|| short_day(n))}</small>
        </button>
    }
}

fn by_day(b: Board) -> impl IntoView {
    let read = RwSignal::new(None::<String>);
    let columns = move || {
        let days = calendar(b);
        let most = days.iter().filter_map(|(_, day)| day.cpu).map(|cpu| cpu.reserved_ms).fold(0.0, f64::max);
        // Display: at most eight names under the columns.
        let every = days.len().div_ceil(8).max(1);
        let last = days.len().saturating_sub(1);
        days.into_iter().enumerate().map(|(i, (n, day))| column(b, read, n, day, most, (last - i).is_multiple_of(every))).collect_view()
    };
    let line = move || read.get().unwrap_or_else(|| "Point at a day for its numbers. Press it to see its jobs.".into());
    view! { <div class="jb-days" on:mouseleave=move |_| read.set(None)>{columns}</div><p class="how" role="status">{line}</p> }
}

/// Why there is no bar: none ran, or what ran cannot be read.
fn none_text(b: Board) -> &'static str {
    let readable = b.recorded() && b.machine.with(|m| m.as_ref().is_some_and(|m| m.queue.readable));
    if readable { "No job in this period." } else { "No job to show: not all of them can be read." }
}

fn by_job(b: Board) -> impl IntoView {
    let host = NodeRef::<html::Div>::new();
    let tracks = NodeRef::<html::Div>::new();
    let c = Chart { host, ..Chart::new(b, tracks) };
    let all = Memo::new(move |_| rows(&b.jobs(), b.by.get(), c.axis.get(), c.now.get()));
    let shown = RwSignal::new(ROWS);
    let total = Signal::derive(move || all.with(Vec::len));
    let keys = move || all.with(|all| all.iter().take(shown.get()).map(|row| row.key.clone()).collect::<Vec<_>>());
    let none = move || (total.get() == 0).then(|| view! { <p class="empty">{none_text(b)}</p> });
    let key = move || legend(b, &all.with(|all| drawn(all)));
    view! {
        <div class="jb-chart" node_ref=host>
            <div class="jb-measure"><div node_ref=tracks></div></div>
            <For each=keys key=Clone::clone children=move |key| time_row(c, all, key) />
            {none}
            {pager(shown, ROWS, total, "row")}
            {move || (total.get() > 0).then(|| view! { {axis(c)}{cpu_chart(c)}<div class="jb-legend">{key}</div> })}
            {tip(c)}
        </div>
    }
}

pub(super) fn panel(b: Board) -> impl IntoView {
    let long = Memo::new(move |_| b.shown.get().long());
    let small =
        move || if long.get() { "CPU time by day · pale: reserved · solid: used" } else { "pale: waiting · striped: left over · ✕ and frame: failed" };
    view! {
        <section class="panel">
            <h2>"Timeline"<small>{small}</small></h2>
            {move || if long.get() { by_day(b).into_any() } else { by_job(b).into_any() }}
            {gaps(b)}
            <svg width="0" height="0" class="jb-defs" aria-hidden="true">
                <pattern id="jb-stripes" width="8" height="8" patternUnits="userSpaceOnUse" patternTransform="rotate(45)"><rect width="4" height="8" /></pattern>
            </svg>
        </section>
    }
}
