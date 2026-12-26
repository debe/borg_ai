//! The machine now: what stands in the way, what is reserved and used, and the jobs that run and wait.

use std::sync::Arc;

use leptos::html;
use leptos::prelude::*;

use super::super::ranking::width_of;
use super::{Board, pager};
use crate::api::Miss;
use crate::jobs::groups::{drone_key, tell_apart};
use crate::jobs::timeline::COLOURS;
use crate::jobs::{Fault, Job, Machine, Pool, Queue, Reading, Setting, State, count, cpu_text, cpus, lasting, memory, memory_text, waits_for};
use crate::util::moment;

pub(super) const GONE: &str = "borg web does not answer. Start it again with `borg web`; this page then goes on by itself.";

/// Display: the live jobs listed at first.
const LIVE: usize = 20;

/// What to know before the numbers: a title, what it means and what to do.
type Notice = (&'static str, String);

fn setting(m: &Machine) -> Option<Notice> {
    match m.scheduling {
        Setting::Off => Some((
            "Scheduling is off.",
            "Agents start their builds and tests without it. Jobs you start with `borg schedule run` still show here. To switch it on: \
             `borg evolution --features messaging,learning,scheduling --apply`. List every feature you want: this replaces the selection."
                .into(),
        )),
        Setting::Unreadable => Some((
            "Borg cannot read its settings.",
            "Until it can, it starts no job. Run `borg evolution`: it says what is wrong with `~/.config/borg/evolution.json`.".into(),
        )),
        Setting::On | Setting::Unknown => None,
    }
}

fn queue(q: &Queue) -> Option<Notice> {
    if let Some(ticket) = q.missing {
        return Some((
            "The queue was lost and is filling again.",
            format!(
                "J{ticket} still runs but is not back in it. Until it is, or ends, no job starts. This takes about a second. If it stays, J{ticket} may be stopped with Ctrl-Z: let it go on or end it."
            ),
        ));
    }
    if q.readable {
        return None;
    }
    Some(match q.fault {
        Some(Fault::Unreachable) => (
            "The queue is out of reach.",
            "Jobs may be running that this page cannot see. `borg web` probably runs in a sandbox, as another user, or with a copied home. Start it outside the sandbox, as yourself, in your own home.".into(),
        ),
        Some(Fault::Damaged) => (
            "The queue is damaged.",
            "No new job starts. Wait until no job runs any more, then delete `~/.local/state/borg/schedule/queue.json`. The finished jobs stay.".into(),
        ),
        Some(Fault::Other) | None => ("The queue cannot be read.", "What runs and waits is not known. `borg schedule status` says why.".into()),
    })
}

fn history(m: &Machine) -> Option<Notice> {
    if m.history == Reading::Unreadable {
        let what = "What runs now still shows. Check that `~/.local/state/borg/schedule/jobs.jsonl` is a file that you may read.";
        return Some(("The finished jobs cannot be read.", what.into()));
    }
    let lines = usize::try_from(m.skipped).unwrap_or(usize::MAX);
    (lines > 0).then(|| {
        (
            "Some finished jobs are missing here.",
            format!("{} of `jobs.jsonl` cannot be read: damaged, or written by a newer Borg. The others show.", count(lines, "line")),
        )
    })
}

fn left_over(m: &Machine) -> Option<Notice> {
    let left: Vec<_> = m.queue.jobs.iter().filter(|job| job.state == State::LeftOver).collect();
    let cpu: u32 = left.iter().filter(|job| !job.borrows).filter_map(|job| job.share).map(|share| share.cpu).sum();
    let names = left.iter().map(|job| format!("{} ({})", job.what(), job.name())).collect::<Vec<_>>().join(", ");
    (!left.is_empty()).then(|| {
        let what =
            format!("{names}: the command ended, but processes it left behind still hold {cpu} CPU. Borg ends them within seconds, then the share is free.");
        ("A job left something behind.", what)
    })
}

fn gone(b: Board) -> Option<Notice> {
    match b.miss.get()? {
        Miss::Gone => Some(("This borg web is older than the page.", "It has no view of the local jobs. Reload the page.".into())),
        Miss::Failed => Some(("No answer.", format!("{GONE} What you see is from {}.", moment(b.clock.get())))),
    }
}

/// A text with its commands and paths, between backticks, set as code. Job names in it are text either way.
pub(super) fn coded(text: &str) -> impl IntoView + use<> {
    let part = |(i, part): (usize, &str)| if i % 2 == 1 { view! { <code>{part.to_owned()}</code> }.into_any() } else { part.to_owned().into_any() };
    text.split('`').enumerate().map(part).collect_view()
}

pub(super) fn notices(b: Board) -> impl IntoView {
    let all = Memo::new(move |_| {
        let machine = b.machine.with(|m| m.as_ref().map(|m| [setting(m), queue(&m.queue), history(m), left_over(m)]));
        [gone(b)].into_iter().chain(machine.into_iter().flatten()).flatten().collect::<Vec<Notice>>()
    });
    // The region is there before its text, so that a screen reader says what appears in it.
    view! { <div class="jb-notes" role="status">{move || all.get().into_iter().map(|(title, what)| view! { <p class="jb-note"><b>{title}</b>" "{coded(&what)}</p> }).collect_view()}</div> }
}

/// One job's part of a bar: how much it holds and how much of that it uses, in the bar's unit.
#[derive(Clone, PartialEq)]
struct Part {
    job: Arc<Job>,
    slot: usize,
    holds: f64,
    uses: Option<f64>,
    text: String,
}

/// A resource: what is reserved of it by whom.
#[derive(Clone, PartialEq)]
struct Meter {
    parts: Vec<Part>,
    all: f64,
    free: String,
}

fn holders(m: &Machine) -> impl Iterator<Item = (&Arc<Job>, u32, u64)> {
    m.queue.jobs.iter().filter_map(|job| {
        let share = job.share?;
        let reserved = job.reserved.as_ref();
        Some((job, reserved.map_or(share.cpu, |r| r.cpu), reserved.and_then(|r| r.memory_mib).unwrap_or(share.memory_mib)))
    })
}

fn cpu_meter(b: Board, m: &Machine, pool: &Pool) -> Meter {
    // One that borrows holds none: it runs on whichever are idle.
    let parts = holders(m).filter(|(_, cpu, _)| *cpu > 0).map(|(job, cpu, _)| {
        let uses = job.used.cpu_milli.map(|milli| milli as f64 / 1000.0);
        Part { job: job.clone(), slot: b.slot(job), holds: f64::from(cpu), uses, text: cpu_text(job) }
    });
    let left = pool.cpu.saturating_sub(m.queue.reserved.cpu);
    Meter { parts: parts.collect(), all: f64::from(pool.cpu), free: format!("{left} free") }
}

fn memory_meter(b: Board, m: &Machine, pool: &Pool) -> Meter {
    let parts = holders(m).map(|(job, _, mib)| {
        let uses = job.used.memory_mib.map(|mib| mib as f64);
        Part { job: job.clone(), slot: b.slot(job), holds: mib as f64, uses, text: memory_text(job) }
    });
    let left = memory(pool.memory_mib.saturating_sub(m.queue.reserved.memory_mib.unwrap_or(0)));
    let available = pool.available_mib.map(|mib| format!(" · {} really free now", memory(mib))).unwrap_or_default();
    Meter { parts: parts.collect(), all: pool.memory_mib as f64, free: format!("{left} not reserved{available}") }
}

fn meter(b: Board, meter: Memo<Option<Meter>>, width: Signal<f64>) -> impl IntoView {
    let part = move |part: Part, all: f64| {
        let Part { job, slot, holds, uses, text } = part;
        let share = holds / all;
        let used = uses.map(|uses| view! { <i style=format!("width:{:.1}%", (uses / holds.max(1e-9)).min(1.0) * 100.0)></i> });
        // Display: about 6.8 px per letter; a name that does not fit is in the hover text and the list.
        let fits = job.what().chars().count() as f64 * 6.8 + 16.0 <= share * width.get();
        let label = fits.then(|| view! { <span>{job.what().to_owned()}</span> });
        let title = format!("{} ({}), {}: {text}", job.what(), job.name(), job.who());
        let left = job.state == State::LeftOver;
        view! {
            <button class=format!("jb-part d{slot}") class:left=left class:unknown=uses.is_none() style=format!("flex-basis:{:.2}%", share * 100.0)
                aria-label=title.clone() title=title on:click=move |_| b.open.set(Some(job.clone()))>
                {used}{label}
            </button>
        }
    };
    move || {
        let Some(m) = meter.get() else {
            return view! { <p class="how">"How much Borg may hand out is not known."</p> }.into_any();
        };
        {
            let held: f64 = m.parts.iter().map(|part| part.holds).sum();
            // Settings that were lowered can leave more reserved than there is.
            let all = m.all.max(held).max(1.0);
            let free = (held < all).then(|| view! { <div class="jb-free">{m.free}</div> });
            view! { <div class="jb-meter">{m.parts.into_iter().map(|p| part(p, all)).collect_view()}{free}</div> }.into_any()
        }
    }
}

/// What all jobs use together, or of how many that is not known.
fn use_line(used: Option<String>, unknown: usize, holding: usize) -> String {
    match used {
        _ if holding == 0 => "no job holds any".into(),
        Some(used) => format!("{used} used"),
        None if unknown == holding => "use not known yet".into(),
        None => format!("use of {unknown} of {holding} jobs not known"),
    }
}

fn cpu_figure(m: &Machine) -> (String, String, String) {
    let holding = holders(m).count();
    let unknown = m.queue.jobs.iter().filter(|job| job.share.is_some() && job.used.cpu_milli.is_none()).count();
    let of = m.capacity.as_ref().map_or_else(String::new, |pool| format!(" of {}", pool.cpu));
    let lent = if m.queue.lent > 0 { format!(" · {} more borrowed", m.queue.lent) } else { String::new() };
    let load = m.load.map_or_else(String::new, |load| format!(" · load {load:.1}"));
    (format!("{}{of}", m.queue.reserved.cpu), "CPUs reserved".into(), format!("{}{lent}{load}", use_line(m.queue.used.cpu_milli.map(cpus), unknown, holding)))
}

fn memory_figure(m: &Machine) -> (String, String, String) {
    let holding = holders(m).count();
    let unknown = m.queue.jobs.iter().filter(|job| job.share.is_some() && job.used.memory_mib.is_none()).count();
    let of = m.capacity.as_ref().map_or_else(String::new, |pool| format!("of {} ", memory(pool.memory_mib)));
    let reserved = m.queue.reserved.memory_mib.map_or_else(|| "?".into(), memory);
    (reserved, format!("{of}memory reserved"), use_line(m.queue.used.memory_mib.map(memory), unknown, holding))
}

/// The drones whose jobs are drawn, each with its colour.
pub(super) fn legend(b: Board, jobs: &[Arc<Job>]) -> impl IntoView + use<> {
    let mut drones: Vec<(String, usize, String)> = Vec::new();
    for job in jobs {
        let key = drone_key(job);
        if !drones.iter().any(|(known, ..)| *known == key) {
            drones.push((key, b.slot(job), job.who()));
        }
    }
    tell_apart(drones.iter_mut().map(|(key, _, who)| (key.as_str(), who)));
    drones.sort_by_key(|(_, slot, _)| *slot);
    // The drones past the last colour are one entry: each of them is named in the lists.
    let others = drones.iter().filter(|(_, slot, _)| *slot >= COLOURS).count();
    if others > 1 {
        drones.retain(|(_, slot, _)| *slot < COLOURS);
        drones.push((String::new(), COLOURS, count(others, "other drone")));
    }
    drones.into_iter().map(|(_, slot, who)| view! { <span><i class=format!("d{slot}")></i>{who}</span> }).collect_view()
}

pub(super) fn resources(b: Board) -> impl IntoView {
    let host = NodeRef::<html::Div>::new();
    let width = width_of(host);
    let of = move |make: fn(Board, &Machine, &Pool) -> Meter| {
        Memo::new(move |_| b.machine.with(|m| m.as_ref().and_then(|m| Some(make(b, m, m.capacity.as_ref()?)))))
    };
    let (cpu, mem) = (of(cpu_meter), of(memory_meter));
    let figure = move |make: fn(&Machine) -> (String, String, String)| {
        move || {
            b.machine.with(|m| m.as_deref().filter(|m| m.queue.readable).map(make)).map(|(big, what, used)| {
                view! { <b>{big}</b><span>{what}</span><span class="jb-used">{used}</span> }
            })
        }
    };
    let readable = Memo::new(move |_| b.machine.with(|m| m.as_ref().is_some_and(|m| m.queue.readable)));
    let holds = move || b.machine.with(|m| m.as_ref().map(|m| holders(m).map(|(job, ..)| job.clone()).collect::<Vec<_>>())).unwrap_or_default();
    let body = move || {
        if !readable.get() {
            return view! { <p class="empty">"What is reserved is not known."</p> }.into_any();
        }
        view! {
            <div class="jb-res">
                <div class="jb-figure">{figure(cpu_figure)}</div>
                <div node_ref=host>{meter(b, cpu, width)}</div>
                <div class="jb-figure">{figure(memory_figure)}</div>
                <div class="jb-low">{meter(b, mem, width)}</div>
            </div>
            <div class="jb-legend">
                {move || legend(b, &holds())}
                {move || (!holds().is_empty()).then(|| view! { <span class="jb-key">"pale: reserved · solid: used · dotted: use not known"</span> })}
            </div>
        }
        .into_any()
    };
    view! { <section class="panel"><h2>"Resources now"<small>"this machine, shared by all its collectives"</small></h2>{body}</section> }
}

/// A job's state as a sign and a word.
pub(super) fn pill(job: &Job) -> impl IntoView + use<> {
    let (sign, word) = job.state.label();
    let class = match job.state {
        State::Running => "run",
        State::Waiting => "wait",
        State::LeftOver | State::Failed | State::Lost => "bad",
        _ => "",
    };
    view! { <span class=format!("jb-pill {class}")><span aria-hidden="true">{sign}</span>" "{word}</span> }
}

/// The time cell of a job: how long, and what that means.
fn time_text(b: Board, job: &Job) -> (String, String) {
    let known = |ms: Option<f64>| ms.map_or_else(|| "not known".into(), lasting);
    match job.state {
        State::Waiting => {
            let why = b.machine.with(|m| m.as_ref().and_then(|m| waits_for(job, m)));
            (format!("waits {}", known(job.waited(b.clock.get()))), why.unwrap_or_default())
        }
        State::Running => (known(job.ran(b.clock.get())), job.expected.map(|ms| format!("usually {}", lasting(ms))).unwrap_or_default()),
        State::LeftOver => ("command ended".into(), "its share is not free yet".into()),
        _ => {
            // A row stays when a new day begins, and then has to name the day.
            b.today.track();
            let at = job.ended.or(job.ms).map(|ms| format!("ended {}", moment(ms)));
            let exit = job.exit.filter(|code| *code != 0).map(|code| format!("exit {code}"));
            let ran = job.ran(0.0).map_or_else(|| "did not run".into(), lasting);
            (ran, at.into_iter().chain(exit).collect::<Vec<_>>().join(" · "))
        }
    }
}

/// How far a running job is, by how long it usually takes.
fn progress(b: Board, job: &Job) -> Option<impl IntoView + use<>> {
    let part = job.ran(b.clock.get()).filter(|_| job.state == State::Running)? / job.expected.filter(|ms| *ms > 0.0)?;
    Some(view! { <span class="jb-progress"><i style=format!("width:{:.0}%", part.min(1.0) * 100.0)></i></span> })
}

/// A job in a list: a button that opens its details. `None` once it left the list.
pub(super) fn row(b: Board, job: Signal<Option<Arc<Job>>>) -> AnyView {
    let what = move |job: Arc<Job>| {
        let command = job.command.clone().or_else(|| job.label.as_ref().and(job.program.clone())).unwrap_or_default();
        view! { <b>{job.what().to_owned()}</b><small>{job.name()}" "{command}</small> }
    };
    let who = move |job: Arc<Job>| view! { <i class=format!("jb-dot d{}", b.slot(&job))></i>{job.who()} };
    let time = move |job: Arc<Job>| {
        let (long, note) = time_text(b, &job);
        view! { {long}<small>{note}</small>{progress(b, &job)} }
    };
    let share = |job: Arc<Job>| view! { {cpu_text(&job)}<small>{memory_text(&job)}</small> };
    let slot = move || format!("jb-row d{}", job.with(|job| job.as_ref().map_or(COLOURS, |job| b.slot(job))));
    view! {
        <button class=slot on:click=move |_| b.open.set(job.get_untracked())>
            <span class="jb-state">{move || job.get().map(|job| pill(&job))}</span>
            <span class="jb-what">{move || job.get().map(what)}</span>
            <span class="jb-who">{move || job.get().map(who)}</span>
            <span class="jb-time">{move || job.get().map(time)}</span>
            <span class="jb-share">{move || job.get().map(share)}</span>
        </button>
    }
    .into_any()
}

fn numbers(m: &Machine) -> String {
    let of = |state| m.queue.jobs.iter().filter(|job| job.state == state).count();
    let left = of(State::LeftOver);
    let left = if left > 0 { format!(" · {left} left over") } else { String::new() };
    format!("{} running · {} waiting{left}", of(State::Running), of(State::Waiting))
}

fn none(m: &Machine) -> impl IntoView + use<> {
    if !m.queue.readable {
        return view! { <p class="empty">"What runs and waits is not known."</p> }.into_any();
    }
    let never = m.history == Reading::Empty;
    let text = if never {
        "No job has run here yet. An agent, or you, hands a build or test to Borg, which starts it when there is room:"
    } else {
        "No job right now. This starts one:"
    };
    view! { <div class="explain"><p class="empty">{text}</p><pre>"borg schedule run --label unit-tests -- cargo test"</pre></div> }.into_any()
}

pub(super) fn live(b: Board) -> impl IntoView {
    let shown = RwSignal::new(LIVE);
    let jobs = Memo::new(move |_| b.machine.with(|m| m.as_ref().map(|m| m.queue.jobs.clone()).unwrap_or_default()));
    let total = Signal::derive(move || jobs.with(Vec::len));
    let tickets = move || jobs.with(|jobs| jobs.iter().take(shown.get()).filter_map(|job| job.ticket).collect::<Vec<_>>());
    let one = move |ticket: u64| {
        let job = Memo::new(move |_| jobs.with(|jobs| jobs.iter().find(|job| job.ticket == Some(ticket)).cloned()));
        view! { <li>{row(b, job.into())}</li> }
    };
    let empty = move || (total.get() == 0).then(|| b.machine.with(|m| m.as_deref().map(none)));
    let small = move || b.machine.with(|m| m.as_deref().filter(|m| m.queue.readable).map(numbers));
    view! {
        <section class="panel">
            <h2>"Running and waiting"<small>{small}</small></h2>
            <ul class="jb-list"><For each=tickets key=|ticket| *ticket children=one /></ul>
            {empty}
            {pager(shown, LIVE, total, "job")}
        </section>
    }
}
