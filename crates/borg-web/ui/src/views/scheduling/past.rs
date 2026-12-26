//! What ran in the chosen period: who used the machine, and the finished jobs.

use std::sync::Arc;

use leptos::prelude::*;

use super::now::row;
use super::{Board, pager};
use crate::jobs::groups::{By, Pick, Slice, Totals, slices};
use crate::jobs::timeline::COLOURS;
use crate::jobs::{Job, Reading, count, lasting};
use crate::util::moment;

/// Display: the groups and the finished jobs listed at first.
const GROUPS: usize = 8;
const FINISHED: usize = 10;

fn number(n: u64) -> usize {
    usize::try_from(n).unwrap_or(usize::MAX)
}

/// `12 jobs · 1 failed · waited 40s on average · 34% of it used`.
pub(super) fn facts(t: &Totals) -> String {
    let mut facts = vec![count(number(t.jobs), "job")];
    if t.failed > 0 {
        facts.push(format!("{} failed", t.failed));
    }
    if let Some(ms) = t.mean_wait().filter(|ms| *ms >= 1000.0) {
        facts.push(format!("waited {} on average", lasting(ms)));
    }
    if let Some(part) = t.use_share() {
        facts.push(format!("{:.0}% of it used", part * 100.0));
    }
    if let Some(known) = t.cpu.map(|cpu| cpu.jobs).filter(|known| *known < t.jobs) {
        facts.push(format!("CPU time measured for {known}"));
    }
    facts.join(" · ")
}

fn slice(b: Board, by: By, s: Slice, most: f64) -> impl IntoView {
    let pick = Pick::Group { by, key: s.key.clone(), name: s.name.clone() };
    // Only a drone has a colour of its own.
    let slot = if by == By::Drone { format!("d{}", b.slot_of(&s.key)) } else { "accent".into() };
    let wide = |ms: f64| format!("width:{:.1}%", ms / most.max(1.0) * 100.0);
    let bars = s.totals.cpu.map(|cpu| view! { <i style=wide(cpu.reserved_ms)></i><i style=wide(cpu.used_ms.min(cpu.reserved_ms))></i> });
    let value = s.totals.cpu.map_or_else(|| "not known".into(), |cpu| lasting(cpu.reserved_ms));
    group(b, pick, slot, s.name, bars, value, facts(&s.totals))
}

fn group(b: Board, pick: Pick, slot: String, name: String, bars: impl IntoView, value: String, facts: String) -> impl IntoView {
    let mine = pick.clone();
    let on = move || b.pick.with(|p| p.as_ref() == Some(&mine));
    let pressed = on.clone();
    let choose = move |_| b.pick.update(|p| *p = if p.as_ref() == Some(&pick) { None } else { Some(pick.clone()) });
    view! {
        <li><button class=format!("jb-slice {slot}") class:on=on aria-pressed=move || pressed().to_string() title="List its finished jobs" on:click=choose>
            <span class="jb-name">{name}</span><span class="jb-track">{bars}</span><span class="jb-value">{value}</span><small>{facts}</small>
        </button></li>
    }
}

fn rest_row(b: Board, by: By, all: &[Slice], rest: crate::jobs::groups::Rest) -> impl IntoView + use<> {
    let pick = Pick::Rest { by, named: all.iter().map(|s| s.key.clone()).collect() };
    let value = rest.totals.cpu.map_or_else(|| "not known".into(), |cpu| lasting(cpu.reserved_ms));
    group(b, pick, format!("d{COLOURS}"), format!("{} with fewer jobs", count(rest.groups, "group")), (), value, facts(&rest.totals))
}

pub(super) fn who(b: Board) -> impl IntoView {
    let shown = RwSignal::new(GROUPS);
    let all = Memo::new(move |_| b.past.with(|p| p.as_ref().map(|p| slices(p, b.by.get())).unwrap_or_default()));
    let total = Signal::derive(move || all.with(|(all, _)| all.len()));
    let list = move || {
        let (all, rest) = all.get();
        let (by, most) = (b.by.get(), all.first().map_or(0.0, |s| s.totals.reserved_ms()));
        let rest = rest.filter(|_| shown.get() >= all.len()).map(|rest| rest_row(b, by, &all, rest));
        view! { {all.into_iter().take(shown.get()).map(|s| slice(b, by, s, most)).collect_view()}{rest} }
    };
    // The server sends no sums by harness: those are of the loaded jobs only.
    let part = move || {
        let loaded = b.past.with(|p| p.as_ref().filter(|p| p.omitted > 0).map(|p| (p.list().count(), p.count())));
        loaded
            .filter(|_| b.by.get() == By::Harness)
            .map(|(n, of)| view! { <p class="how">{format!("Of the newest {n} of {of} jobs. Load older jobs in Finished to count more.")}</p> })
    };
    let sums = move || {
        let sums = b.past.with(|p| p.as_ref().map(|p| p.sums()));
        sums.map(|sums| if b.recorded() && sums.jobs > 0 { facts(&sums) } else { nothing(b).to_owned() })
    };
    view! {
        <section class="panel">
            <h2>"Who used the machine"<small>"CPU time of finished jobs · pale: reserved · solid: used"</small></h2>
            <p class="how">{sums}</p>
            <ul class="jb-list">{list}</ul>
            {pager(shown, GROUPS, total, "group")}
            {part}
        </section>
    }
}

fn older(b: Board) -> impl IntoView {
    let edge = Memo::new(move |_| b.past.with(|p| p.as_ref().and_then(|p| Some((p.complete_from()?, p.omitted)))));
    move || {
        edge.get().map(|(ms, omitted)| {
            let text = move || {
                b.today.track();
                if b.older.get() { "Loading…".into() } else { format!("Load older jobs ({omitted} before {})", moment(ms)) }
            };
            view! { <button class="more" prop:disabled=move || b.older.get() on:click=move |_| b.load_older()>{text}</button> }
        })
    }
}

fn nothing(b: Board) -> &'static str {
    let state = b.machine.with(|m| m.as_ref().map(|m| m.history));
    match state {
        Some(Reading::Unreadable) => "The finished jobs cannot be read.",
        Some(Reading::Empty) => "No job has finished here yet.",
        _ if b.pick.with(Option::is_some) => "None of the loaded jobs belongs to this group.",
        _ => "Nothing finished in this period.",
    }
}

pub(super) fn finished(b: Board) -> impl IntoView {
    let shown = RwSignal::new(FINISHED);
    let jobs = Memo::new(move |_| {
        let pick = b.pick.get();
        let holds = |job: &&Arc<Job>| pick.as_ref().is_none_or(|pick| pick.holds(job));
        b.past.with(|p| p.as_ref().map(|p| p.list().filter(holds).cloned().collect::<Vec<_>>()).unwrap_or_default())
    });
    let total = Signal::derive(move || jobs.with(Vec::len));
    let page = move || jobs.with(|jobs| jobs.iter().take(shown.get()).cloned().collect::<Vec<_>>());
    let key = |job: &Arc<Job>| (job.ticket, job.ms.map(f64::to_bits), job.queued.map(f64::to_bits));
    let count = move || b.past.with(|p| p.as_ref().filter(|_| b.recorded()).map(|p| format!("{} in this period", p.count())));
    let chip = move || {
        b.pick.get().map(|pick| {
            let text = format!("{} of {} ×", total.get(), pick.name());
            view! { <button class="jb-chip" title="Show the jobs of all groups" on:click=move |_| b.pick.set(None)>{text}</button> }
        })
    };
    view! {
        <section class="panel">
            <h2>"Finished"<small>{count}</small>{chip}</h2>
            <ul class="jb-list"><For each=page key=key children=move |job| view! { <li>{row(b, Signal::stored(Some(job)))}</li> } /></ul>
            {move || (total.get() == 0).then(|| view! { <p class="empty">{nothing(b)}</p> })}
            {pager(shown, FINISHED, total, "finished job")}
            {older(b)}
        </section>
    }
}
