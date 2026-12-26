//! One job in full. A native dialog: it takes the focus, closes with Escape and gives the focus back.

use std::sync::Arc;

use leptos::html;
use leptos::prelude::*;

use super::now::pill;
use super::{Board, pager};
use crate::jobs::{HeldBack, Job, State, as_now, cpu_text, lasting, memory_text, waits_for, why, why_more, why_unseen};
use crate::util::{clock, day_label};

/// Display: the earlier runs listed at first.
const RUNS: usize = 8;

type Fact = (&'static str, String);

fn at(ms: Option<f64>) -> String {
    ms.map_or_else(|| "not known".into(), |ms| format!("{}, {}", day_label(ms), clock(ms)))
}

fn long(ms: Option<f64>) -> String {
    ms.map_or_else(|| "not known".into(), lasting)
}

fn identity(job: &Job) -> Vec<Fact> {
    let known = |text: &Option<String>| text.clone().unwrap_or_else(|| "not known".into());
    // Only a job with a session can have had a drone; one started by hand has none.
    let none = if job.session.is_some() { "does not show in borg top" } else { "none known" };
    let mut facts = vec![
        ("Drone", job.drone.clone().unwrap_or_else(|| none.into())),
        ("Harness", known(&job.harness)),
        ("Repository", job.repo.clone().unwrap_or_else(|| "none".into())),
        ("Label", job.label.clone().unwrap_or_else(|| "none".into())),
        ("Program", known(&job.program)),
    ];
    facts.extend(job.dir.clone().map(|dir| ("Directory", dir)));
    facts.extend(job.session.clone().map(|id| ("Session", id)));
    facts
}

fn times(b: Board, job: &Job) -> Vec<Fact> {
    let now = b.clock.get();
    let mut facts = vec![("Queued", at(job.queued)), (if job.state == State::Waiting { "Waits" } else { "Waited" }, long(job.waited(now)))];
    let why = b.machine.with(|m| m.as_ref().and_then(|m| waits_for(job, m)));
    facts.extend(why.map(|why| ("Why", why)));
    if job.started.is_some() {
        facts.push(("Started", at(job.started)));
        facts.push((if job.state == State::Running { "Runs" } else { "Ran" }, long(job.ran(now))));
    }
    facts.extend(job.expected.map(|ms| ("Usually takes", lasting(ms))));
    facts.extend(job.ended.map(|ms| ("Ended", at(Some(ms)))));
    facts.extend(job.outlived().map(|ms| ("Share kept", format!("{} longer, by processes it left behind", lasting(ms)))));
    facts.extend(job.exit.map(|code| ("Exit code", code.to_string())));
    facts
}

/// Said of a share: why it is what it is, and how the job got on with it.
fn note(job: &Job) -> Option<String> {
    let held = match job.held_back {
        Some(HeldBack::Share) => Some("It used nearly all its CPUs."),
        Some(HeldBack::Pressure) => Some("Its processes had to wait for a CPU."),
        Some(HeldBack::No) | None => None,
    };
    let live = (job.state.live() && job.asked.is_none()).then_some("What it asked for is not known.");
    let all: Vec<String> = why(job).into_iter().chain([held, live, why_more(job)].into_iter().flatten().map(str::to_owned)).collect();
    (!all.is_empty()).then(|| all.join(" "))
}

fn share(job: &Job) -> Vec<Fact> {
    let mut facts = vec![("CPU", cpu_text(job)), ("Memory", memory_text(job))];
    let ids = job.reserved.as_ref().map(|r| r.cpu_ids.iter().map(u32::to_string).collect::<Vec<_>>().join(", ")).filter(|ids| !ids.is_empty());
    facts.extend(ids.map(|ids| ("On CPUs", ids)));
    facts.extend(job.cpu_ms.map(|ms| ("CPU time", lasting(ms))));
    facts
}

fn list(facts: Vec<Fact>) -> impl IntoView {
    view! { <dl class="facts-dl">{facts.into_iter().map(|(name, value)| view! { <dt>{name}</dt><dd>{value}</dd> }).collect_view()}</dl> }
}

fn command(job: &Job) -> impl IntoView + use<> {
    let text = job.command.clone().map(|command| view! { <pre class="jb-command">{command}</pre> });
    let none = if job.ms.is_none() { "not known" } else { "Borg does not keep the command of a finished job, only its program." };
    let none = text.is_none().then(|| view! { <p class="empty">{none}</p> });
    view! { <div class="drawer-sec"><div class="k">"Command"</div>{text}{none}</div> }
}

/// Finished runs of the same job in the same repository, newest first.
fn earlier(b: Board, job: &Job) -> Vec<Arc<Job>> {
    let same = |other: &&Arc<Job>| {
        other.what() == job.what() && other.repo == job.repo && other.ran(0.0).is_some() && (other.ticket, other.ms) != (job.ticket, job.ms)
    };
    b.past.with(|p| p.as_ref().map(|p| p.list().filter(same).cloned().collect()).unwrap_or_default())
}

/// The head of the dialog.
#[derive(Clone, Copy)]
struct Head {
    dialog: NodeRef<html::Dialog>,
    title: NodeRef<html::H3>,
}

impl Head {
    /// Another job is shown: its name comes into view, and a screen reader reads it.
    fn show(self) {
        if let (Some(dialog), Some(title)) = (self.dialog.get_untracked(), self.title.get_untracked()) {
            // It fails only for an element that is not in the page.
            _ = title.focus();
            dialog.set_scroll_top(0);
        }
    }
}

fn run(b: Board, head: Head, job: Arc<Job>, most: f64) -> impl IntoView {
    let ran = job.ran(0.0).unwrap_or(0.0);
    let when = job.started.map(|ms| format!("{} {}", day_label(ms), clock(ms))).unwrap_or_default();
    let (sign, word) = job.state.label();
    let (slot, width) = (b.slot(&job), format!("width:{:.1}%", ran / most.max(1.0) * 100.0));
    let choose = move |_| {
        b.open.set(Some(job.clone()));
        head.show();
    };
    view! {
        <li><button class=format!("jb-slice d{slot}") on:click=choose>
            <span class="jb-name">{when}</span><span class="jb-track"><i></i><i style=width></i></span>
            <span class="jb-value"><span title=word aria-label=word role="img">{sign}</span>" "{lasting(ran)}</span>
        </button></li>
    }
}

fn runs(b: Board, head: Head, job: Memo<Option<Arc<Job>>>) -> impl IntoView {
    let shown = RwSignal::new(RUNS);
    let all = Memo::new(move |_| job.get().map(|job| earlier(b, &job)).unwrap_or_default());
    let total = Signal::derive(move || all.with(Vec::len));
    let list = move || {
        let all = all.get();
        let most = all.iter().filter_map(|job| job.ran(0.0)).fold(0.0, f64::max);
        all.into_iter().take(shown.get()).map(|job| run(b, head, job, most)).collect_view()
    };
    view! {
        <div class="drawer-sec">
            <div class="k">"Other runs of this job in the period"</div>
            {move || (total.get() == 0).then(|| view! { <p class="empty">"None. A longer period may have some."</p> })}
            <ul class="jb-list">{list}</ul>
            {pager(shown, RUNS, total, "run")}
        </div>
    }
}

fn body(b: Board, head: Head, job: Memo<Option<Arc<Job>>>) -> impl IntoView {
    let of = move |facts: fn(&Job) -> Vec<Fact>| move || job.get().map(|job| list(facts(&job)));
    view! {
        <div class="drawer-top">
            <h3 class="drawer-q" id="jb-title" tabindex="-1" node_ref=head.title>{move || job.get().map(|job| view! { {job.what().to_owned()}" "<small>{job.name()}</small> })}</h3>
            <button class="x" aria-label="Close" on:click=move |_| b.open.set(None)>"×"</button>
        </div>
        <div>{move || job.get().map(|job| pill(&job))}{move || job.get().and_then(|job| b.machine.with(|m| why_unseen(&job, m.as_ref()?))).map(|why| view! { <p class="how">{why}</p> })}</div>
        {move || job.get().map(|job| command(&job))}
        <div class="drawer-sec"><div class="k">"Share"</div>{of(share)}{move || job.get().and_then(|job| note(&job)).map(|note| view! { <p class="how">{note}</p> })}</div>
        <div class="drawer-sec"><div class="k">"Time"</div>{move || job.get().map(|job| list(times(b, &job)))}</div>
        <div class="drawer-sec"><div class="k">"Who and where"</div>{of(identity)}</div>
        {runs(b, head, job)}
    }
}

pub(super) fn dialog(b: Board) -> impl IntoView {
    let node = NodeRef::<html::Dialog>::new();
    let head = Head { dialog: node, title: NodeRef::new() };
    let job = Memo::new(move |_| {
        let open = b.open.get()?;
        b.machine.with(|m| m.as_ref().map(|m| as_now(&open, &m.queue)))
    });
    let open = Memo::new(move |_| b.open.with(Option::is_some));
    Effect::new(move |_| {
        let Some(node) = node.get() else { return };
        match (open.get(), node.open()) {
            // It fails only for a dialog that is open already or not in the page.
            (true, false) => _ = node.show_modal(),
            (false, true) => node.close(),
            _ => {}
        }
    });
    // The dialog itself is hit only beside its content: on the backdrop.
    let outside = move |e: web_sys::MouseEvent| {
        if e.target() == e.current_target() {
            b.open.set(None);
        }
    };
    view! {
        <dialog class="drawer jb-details" aria-labelledby="jb-title" node_ref=node on:close=move |_| b.open.set(None) on:click=outside>
            {move || open.get().then(|| view! { <div class="jb-inner">{body(b, head, job)}</div> })}
        </dialog>
    }
}
