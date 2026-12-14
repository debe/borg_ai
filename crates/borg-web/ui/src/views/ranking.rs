//! The list order (borg rank.rs): the order each check fills its list of lessons in, whether the
//! collective's learned order beats today's (the off-policy estimate of rank_ope.rs, which values an
//! order on the checks another one filled through the random draws past each list), one check under
//! both orders, what the learned order rewards, and which lessons it moves. The data is `/api/ranking`;
//! the lessons' questions come from `/api/lessons`, and a click on a lesson opens it in the drawer.
//! Every chart is SVG drawn here in CSS pixels of its measured box, so its text keeps its size at any
//! width (a viewBox scaled to the box would shrink it).

use leptos::html;
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;

use crate::api::{Data, Factor, Place, PoolCheck, PoolMember as Member, Ranking, RankingView, Source, data};
use crate::charts::Help;
use crate::util::{ago, clock, day_of_ms, days_from_civil, local_day_key, num, pct, short_day, trunc};

/// Display: the lessons each of the moved-up and moved-down lists shows.
const MOVES_SHOWN: usize = 8;
/// Method: a factor's learned effect differs from today's when the two lie further apart than this
/// many of its standard deviations (two-sided 95%).
const Z95: f64 = 1.96;
/// Display: a chart's width before its box is measured, px.
const START_W: f64 = 560.0;
/// Display: the height of the cumulative and the weekly chart, px.
const TIME_H: f64 = 230.0;
/// Display: the height of the one-check chart, px.
const SLOPE_H: f64 = 560.0;
/// Display: a lesson block's width in the one-check chart, px.
const BLOCK_W: f64 = 18.0;
/// Display: the room one label (two text lines) takes beside the one-check chart, px.
const LABEL_ROOM: f64 = 26.0;
/// Display: how far a label's second text line reaches below its row, px, so the lowest row keeps it
/// inside the chart.
const LABEL_BELOW: f64 = 20.0;
/// Display: the width a character of a label takes, px, to cut a question to the room it has.
const CHAR_W: f64 = 6.2;
/// Display: the least room beside the one-check chart for its labels, px; a narrower screen leaves them
/// to the tooltip (the budget stays named over the chart).
const LABEL_MIN: f64 = 110.0;
/// Display: a hover takes the line nearest the pointer within this many px.
const HOVER_PX: f64 = 7.0;
/// Display: the tooltip's widest (`.ro-tip` max-width), px.
const TIP_W: f64 = 360.0;
/// Display: the tooltip's gap to the pointer, px.
const TIP_GAP: f64 = 14.0;
/// Display: the least gap between two date labels on a time axis, px, so they never overlap.
const AXIS_GAP: f64 = 48.0;
/// Display: a factor row's height in the factor chart, px.
const FACTOR_ROW: f64 = 40.0;
/// Display: the place scatter's tallest, px (it is square while narrower).
const PLACES_H: f64 = 380.0;

/// Display: the section's element id, which `#conscience/list-order` scrolls to.
pub const SECTION: &str = "list-order";

/// Scrolls the section into view (a link to it from the same tab, or the data that pushed it down came
/// in).
pub fn scroll_to_section() {
    if let Some(el) = document().get_element_by_id(SECTION) {
        el.scroll_into_view();
    }
}

/// How far the page has `/api/ranking` (api.rs `Source`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Load {
    /// No answer yet: nothing is claimed.
    Waiting,
    /// The server answered 404: it is older than the page.
    Old,
    /// Every GET so far failed otherwise (a read error on the server, or it restarting).
    Failed,
    /// An answer is in; a later failed GET keeps it shown.
    Got,
}

impl Load {
    /// Read from the source, tracked: an answer for another collective than the selected one (one asked
    /// before a switch, or a late one) counts as none, so the section waits for its own.
    pub fn of(src: Source, collective: RwSignal<String>) -> Self {
        let answered = collective.with(|c| src.raw.with(|v| answers(v, c)));
        Load::from(src.missing.get(), answered, src.failed.get())
    }

    fn from(missing: bool, answered: bool, failed: bool) -> Self {
        match (missing, answered, failed) {
            (true, ..) => Load::Old,
            (false, true, _) => Load::Got,
            (false, false, true) => Load::Failed,
            (false, false, false) => Load::Waiting,
        }
    }
}

/// Whether `v` is an answer of `/api/ranking` for the collective `collective`.
fn answers(v: &serde_json::Value, collective: &str) -> bool {
    !v.is_null() && v["collective"].as_str() == Some(collective)
}

/// What fills the lists now, as the section's head names it.
#[derive(Clone, Debug, PartialEq)]
enum State {
    /// The server sends no ranking view (older than the page).
    Old,
    /// The ranking view did not load (`Load::Failed`).
    Failed,
    /// No model yet: today's order.
    NoModel,
    /// Today's order: the store's model file is refused, and why (borg top.rs `ranking_line`).
    Refused(String),
    Learned,
    /// Today's order, and why (borg top.rs `today_because`).
    Today(String),
    /// Today's order again: the learned one measured worse.
    Reverted(String),
}

impl State {
    fn of(r: Option<&Ranking>, refused: Option<&str>, load: Load) -> Self {
        match r {
            _ if load == Load::Old => State::Old,
            _ if load == Load::Failed => State::Failed,
            None => refused.map_or(State::NoModel, |why| State::Refused(why.to_string())),
            Some(r) if r.learned => State::Learned,
            Some(r) => {
                let why = r.because.clone().unwrap_or_else(|| "no learned order in use".into());
                if r.reverted { State::Reverted(why) } else { State::Today(why) }
            }
        }
    }

    /// The pill (its class, icon and label: never colour alone) and the line after it.
    fn words(&self) -> (&'static str, &'static str, &'static str, String) {
        match self {
            State::Old => ("today", "○", "Not shown by this server", "This borg web sends no ranking view yet: update borg.".into()),
            State::Failed => (
                "warn",
                "⚠",
                "Not loaded",
                "The ranking view did not load from this server (see its log); the page asks again on the next change.".into(),
            ),
            State::NoModel => (
                "today",
                "○",
                "Today's order",
                "Each check fills its list in today's order (word match × weight × trust). No model yet: borg learn fits one at a session end once checks log their lists.".into(),
            ),
            State::Refused(why) => (
                "warn",
                "⚠",
                "Today's order",
                format!("Each check fills its list in today's order (word match × weight × trust): the model file is refused: {why}; the next borg learn writes a new one."),
            ),
            State::Learned => (
                "ok",
                "✓",
                "Learned order in use",
                "Each check fills its list of lessons in this collective's own learned order; today's order comes back on its own if the learned one measures worse.".into(),
            ),
            State::Today(why) => ("today", "○", "Today's order", format!("Each check fills its list in today's order (word match × weight × trust): {why}.")),
            State::Reverted(why) => ("warn", "⚠", "Reverted to today's order", format!("Each check fills its list in today's order again: {why}.")),
        }
    }
}

/// The Overview tile's number and note: the learned order's value per check against today's, or
/// which order fills the lists and why; nothing claimed before the answer is in.
pub fn headline(v: &RankingView, load: Load) -> (String, String) {
    if load == Load::Waiting {
        return ("…".into(), "loading".into());
    }
    match State::of(v.ranking.as_ref(), v.ranking_refused.as_deref(), load) {
        State::Old => ("–".into(), "this server sends no ranking view".into()),
        State::Failed => ("–".into(), "the ranking view did not load: see the server log".into()),
        State::NoModel => ("today's order".into(), "no model yet".into()),
        State::Refused(_) => ("today's order".into(), "the model file is refused: the next borg learn writes a new one".into()),
        State::Learned => match &v.value {
            Some(x) => (
                format!("{}/check", signed(x.gain.mean, 2)),
                format!("learned order against today's · 95% {} to {}", signed(x.gain.lo, 2), signed(x.gain.hi, 2)),
            ),
            None if v.since_ms.is_some() => ("learned order".into(), "no learned check in the newest sessions to value".into()),
            None => ("learned order".into(), "its value shows once it has filled a list".into()),
        },
        State::Today(why) => ("today's order".into(), why),
        State::Reverted(_) => ("today's order".into(), "reverted: the learned order measured worse".into()),
    }
}

/// "+0.23", "−0.10": signed, with a true minus sign; a value that rounds to zero is "+0".
fn signed(v: f64, dec: usize) -> String {
    let a = format!("{:.*}", dec, v.abs());
    let zero = a.chars().all(|c| c == '0' || c == '.');
    format!("{}{a}", if v < 0.0 && !zero { "−" } else { "+" })
}

/// An axis label: signed, "0" without a sign.
fn tick_label(v: f64, dec: usize) -> String {
    if v.abs() < 1e-9 { "0".into() } else { signed(v, dec) }
}

/// The decimals an axis label needs so ticks `step` apart read apart: none for a step of 1 or more,
/// else as many as the step's first significant digit (0.5 → 1, 0.05 → 2).
fn tick_decimals(step: f64) -> usize {
    if step >= 1.0 { 0 } else { (-step.log10() - 1e-9).ceil().max(0.0) as usize }
}

/// A tick step of 1, 2 or 5 × 10^k that cuts `span` into at most `most` steps.
fn tick_step(span: f64, most: f64) -> f64 {
    let raw = (span / most).max(1e-9);
    let p = 10f64.powf(raw.log10().floor());
    [1.0, 2.0, 5.0, 10.0].into_iter().map(|m| m * p).find(|s| *s >= raw).unwrap_or(10.0 * p)
}

/// "Dec 14": the viewer's local day of a time.
fn local_day(ms: f64) -> String {
    let (y, m, d) = local_day_key(ms);
    short_day(days_from_civil(i64::from(y), i64::from(m) + 1, i64::from(d)))
}

/// "Dec 14 17:15": the viewer's local time.
fn local_time(ms: f64) -> String {
    format!("{} {}", local_day(ms), clock(ms))
}

/// A lesson's question, or its id while the lessons are not loaded (or it is not among them).
fn question(d: &Data, id: &str) -> String {
    d.question(id).filter(|q| !q.is_empty()).unwrap_or_else(|| id.to_string())
}

fn px(v: f64) -> String {
    format!("{v:.1}")
}

/// The pixel width of a chart's box, followed while the page resizes.
fn width_of(host: NodeRef<html::Div>) -> Signal<f64> {
    let w = RwSignal::new(START_W);
    let held = StoredValue::new_local(None::<(web_sys::ResizeObserver, Closure<dyn FnMut()>)>);
    Effect::new(move |_| {
        let Some(el) = host.get() else { return };
        let el: web_sys::Element = el.into();
        let measure = {
            let el = el.clone();
            move || {
                let cw = f64::from(el.client_width());
                if cw > 0.0 && w.try_get_untracked().is_some_and(|old| (old - cw).abs() >= 1.0) {
                    _ = w.try_set(cw);
                }
            }
        };
        measure();
        let cb = Closure::<dyn FnMut()>::new(measure);
        let ro = web_sys::ResizeObserver::new(cb.as_ref().unchecked_ref()).ok();
        held.update_value(|h| {
            if let Some((old, _)) = h.take() {
                old.disconnect();
            }
            if let Some(ro) = ro {
                ro.observe(&el);
                *h = Some((ro, cb));
            }
        });
    });
    on_cleanup(move || {
        _ = held.try_update_value(|h| {
            if let Some((ro, _)) = h.take() {
                ro.disconnect();
            }
        });
    });
    w.into()
}

/// The pointer's place in a chart's box.
fn pointer(host: NodeRef<html::Div>, e: &web_sys::MouseEvent) -> Option<(f64, f64)> {
    let r = host.get_untracked()?.get_bounding_client_rect();
    Some((f64::from(e.client_x()) - r.left(), f64::from(e.client_y()) - r.top()))
}

/// A tooltip beside the pointer at (x, y) in a box `w` wide: right of it, or, where the right has no
/// room for the widest and the left has more, with its right edge left of it (so a narrow one stays
/// beside the pointer too).
fn tip_style(x: f64, y: f64, w: f64) -> String {
    let side = if x + TIP_GAP + TIP_W > w && x > w - x { format!("right:{:.0}px", w - x + TIP_GAP) } else { format!("left:{:.0}px", x + TIP_GAP) };
    format!("{side};top:{:.0}px", y + 10.0)
}

/// A panel's title, its hover help and its unit.
fn head(title: &'static str, help: String, sub: String) -> impl IntoView {
    view! { <h2>{title}<Help text=Signal::derive(move || help.clone()) />{(!sub.is_empty()).then(|| view! { <small>{sub}</small> })}</h2> }
}

/// A legend key drawn as its marks are: a short line in their colour, dash and opacity.
fn key(color: &'static str, dash: &'static str, opacity: f64) -> impl IntoView {
    view! {
        <svg class="ro-key" width="22" height="8" aria-hidden="true">
            <line x1="1" x2="21" y1="4" y2="4" style=format!("stroke:{color};stroke-width:2.2;stroke-dasharray:{dash};opacity:{opacity}") />
        </svg>
    }
}

/// A headline number in the tiles' style, with a unit after it and a note that may hold bold parts.
fn tile(label: &'static str, help: String, value: String, unit: &'static str, sub: AnyView) -> impl IntoView {
    let tip = help.clone();
    view! {
        <div class="tile" title=tip>
            <div class="tile-top"><span class="l">{label}<Help text=Signal::derive(move || help.clone()) quiet=true /></span></div>
            <span class="v">{value}{(!unit.is_empty()).then(|| view! { " "<small>{unit}</small> })}</span>
            <span class="s">{sub}</span>
        </div>
    }
}

#[component]
pub fn ListOrder() -> impl IntoView {
    let d = data();
    let src = d.source("ranking");
    let r = d.ranking;
    let load = Memo::new(move |_| Load::of(src, d.collective));
    let loaded = Memo::new(move |_| load.get() != Load::Waiting);
    let state = Memo::new(move |_| r.with(|v| State::of(v.ranking.as_ref(), v.ranking_refused.as_deref(), load.get())));
    let shown = Memo::new(move |_| load.get() == Load::Got);
    // A link to the section (`#conscience/list-order`) scrolled before the data came in, and what
    // came in above it pushed it down: scroll again once, when the answer is in.
    let scrolled = StoredValue::new(false);
    Effect::new(move |_| {
        if loaded.get() && !scrolled.get_value() {
            scrolled.set_value(true);
            if location_hash().is_some_and(|h| h.split_once('/').is_some_and(|(_, s)| s == SECTION)) {
                request_animation_frame(scroll_to_section);
            }
        }
    });
    let better = Memo::new(move |_| r.with(|v| !v.weeks.is_empty() || !v.cumulative.is_empty()));
    let checks = Memo::new(move |_| r.with(|v| !v.checks.is_empty()));
    let factors = Memo::new(move |_| r.with(|v| !v.factors.is_empty()));
    let lessons = Memo::new(move |_| r.with(|v| !v.lessons.is_empty()));
    let verdict = move || {
        loaded.get().then(|| {
            let (class, icon, label, line) = state.get().words();
            view! { <span class=format!("ro-pill {class}")>{icon}" "{label}</span><span>{line}</span> }
        })
    };
    view! {
        <section class="ro" id=SECTION>
            <div class="section-head">
                <h1>"How the list is ordered"</h1>
                <p class="verdict ro-verdict">{verdict}</p>
            </div>
            {move || shown.get().then(|| view! {
                <div class="tiles">{move || r.with(tiles)}</div>
                {move || better.get().then(|| view! { <Better /> })}
                {move || checks.get().then(|| view! { <TwoOrders /> })}
                {move || (factors.get() || lessons.get()).then(|| view! {
                    <div class="two">
                        {move || factors.get().then(|| view! { <Factors /> })}
                        {move || lessons.get().then(|| view! { <Places /> })}
                    </div>
                })}
                {move || lessons.get().then(|| view! { <Moves /> })}
                {move || (!better.get() && !checks.get() && !factors.get()).then(|| view! {
                    <div class="panel"><p class="empty">"No check has logged its list yet: the charts fill in once checks log the lists they fill."</p></div>
                })}
            })}
        </section>
    }
}

fn tiles(v: &RankingView) -> impl IntoView + use<> {
    let value = match &v.value {
        Some(x) => {
            let over = (x.today > 0.0).then(|| {
                view! { " · "<b>{format!("{}%", signed(100.0 * x.gain.mean / x.today, 0))}</b>{format!(" over today's {:.2}", x.today)} }
            });
            tile(
                "Value against today's order",
                format!(
                    "Changes to the work per check of the lists the learned order filled, minus what today's order would have changed on the same checks: the random draws past each list let borg value both orders on one check. Over the {} checks a learned order filled in the newest sessions the fit reads ({} sessions, {} of them where the two orders' values differ); 95% interval over sessions. Today's order changed the work {:.2} times per check there. Where the learned lists measure worse (the interval below 0, over at least 4 sessions whose values differ, so one unlucky draw does not decide), today's order comes back while that evidence stays in those sessions.{} (raw: view value mean, lo, hi, today, checks, sessions, differed)",
                    num(x.checks),
                    num(x.sessions),
                    num(x.differed),
                    x.today,
                    v.ranking.as_ref().and_then(|r| r.value.as_ref()).map_or(String::new(), |e| format!(
                        " The last refit measured {} [{}, {}] over {} checks.",
                        signed(e.mean, 2),
                        signed(e.lo, 2),
                        signed(e.hi, 2),
                        num(e.n)
                    ))
                ),
                signed(x.gain.mean, 2),
                "changes / check",
                view! { {format!("95% {} to {}", signed(x.gain.lo, 2), signed(x.gain.hi, 2))}{over} }.into_any(),
            )
            .into_any()
        }
        None => {
            // Learned checks in the log, none of them in the newest sessions the fit reads.
            let (help, note) = if v.since_ms.is_some() {
                (
                    "Changes to the work per check of the lists the learned order filled, minus what today's order would have changed on the same checks, over the newest sessions the fit reads. No learned order filled a list there; the running sum beside it covers every check since it first did. (raw: view value, since_ms)",
                    "no learned check in the newest sessions",
                )
            } else {
                (
                    "Changes to the work per check of the lists the learned order filled, minus what today's order would have changed on the same checks. Measured once a learned order fills a list. (raw: view value)",
                    "measured once a learned order fills a list",
                )
            };
            tile("Value against today's order", help.into(), "–".into(), "", view! { {note} }.into_any()).into_any()
        }
    };
    let extra = match v.cumulative.last() {
        Some(p) => tile(
            "Extra changes to the work",
            "The changes the learned lists made beyond what today's order would have, summed over every check a learned order filled since it first did; 95% interval over sessions. (raw: view cumulative, one point per session)".into(),
            signed(p.v, 0),
            "",
            // One point per session: the sessions the sum runs over.
            view! {
                {format!(
                    "95% {} to {} · over {} checks in {} sessions since it took over{}",
                    signed(p.lo, 0),
                    signed(p.hi, 0),
                    num(p.n),
                    num(v.cumulative.len() as f64),
                    v.since_ms.map_or(String::new(), |ms| format!(" on {}", local_day(ms)))
                )}
            }
            .into_any(),
        )
        .into_any(),
        None => tile(
            "Extra changes to the work",
            "The changes the learned lists made beyond what today's order would have, summed over every check a learned order filled. (raw: view cumulative)".into(),
            "–".into(),
            "",
            view! { "none yet: no check has used the learned order" }.into_any(),
        )
        .into_any(),
    };
    let all = v.ranking.as_ref().filter(|r| r.checks > 0.0).map_or(String::new(), |r| {
        format!(" All time, {} of the {} checks a learned order filled did. (raw: ranking differs / checks)", num(r.differs), num(r.checks))
    });
    let changed = if v.checks.is_empty() {
        tile(
            "Lists it changed",
            format!("The share of the checks a learned order filled whose list starts with other lessons than today's order would pick.{all}"),
            "–".into(),
            "",
            view! { "no check has used the learned order yet" }.into_any(),
        )
        .into_any()
    } else {
        let moved = v.checks.iter().filter(|c| c.moved).count() as f64;
        let n = v.checks.len() as f64;
        tile(
            "Lists it changed",
            format!("Of the newest {} checks a learned order filled, those whose list starts with other lessons than today's order would pick.{all}", num(n)),
            pct(moved, n),
            "",
            view! { {format!("of the newest {} checks start with other lessons than today's order would pick", num(n))} }.into_any(),
        )
        .into_any()
    };
    let fit = match &v.ranking {
        Some(r) => {
            let half = r.half_life.map_or("every session counts the same".to_string(), |h| format!("recent sessions count most (half-life {})", num(h)));
            let when = if r.at_ms > 0.0 { format!(" · fit {}", ago(r.at_ms)) } else { String::new() };
            tile(
                "Learned from",
                format!(
                    "The model behind the learned order: which shown lessons changed the work, in the newest {} sessions. It fit {} rows (every change and a sample of the rest){}; {} of its {} factors moved off today's order. (raw: ranking positives, shown, sessions, rows, converged, moved / features, half_life, at_ms)",
                    num(r.sessions),
                    num(r.rows),
                    if r.converged { "" } else { ", without converging" },
                    num(r.moved),
                    num(r.features)
                ),
                num(r.positives),
                "changes",
                view! { {format!("in {} shown lessons, {} sessions · {half}{when}", num(r.shown), num(r.sessions))} }.into_any(),
            )
            .into_any()
        }
        None => match &v.ranking_refused {
            Some(why) => tile(
                "Learned from",
                format!("The model behind the learned order: its file is refused ({why}), so today's order fills the lists; the next borg learn writes a new one. (raw: ranking_refused)"),
                "–".into(),
                "",
                view! { "model file refused" }.into_any(),
            )
            .into_any(),
            None => tile(
                "Learned from",
                "The model behind the learned order: borg learn fits it at a session end once checks log their lists. (raw: ranking)".into(),
                "–".into(),
                "",
                view! { "no model yet" }.into_any(),
            )
            .into_any(),
        },
    };
    view! { {value}{extra}{changed}{fit} }
}

/// "Is it better?": the learned order's gain summed since it took over, and both orders per week.
#[component]
fn Better() -> impl IntoView {
    let d = data();
    let how = move || {
        d.ranking.with(|v| match &v.value {
            Some(x) => {
                let (more, by) = if x.gain.mean >= 0.0 { ("more", signed(x.gain.mean, 2)) } else { ("fewer", format!("{:.2}", x.gain.mean.abs())) };
                view! {
                    "Each check also shows a few lessons past its list, drawn at random. Those draws let borg value an order it did not use: here today's order, on the very checks the learned order filled. "
                    {format!("On the {} checks it filled in the newest sessions the fit reads ({} sessions), the learned lists changed the work ", num(x.checks), num(x.sessions))}
                    <b>{by}</b>{format!(" times {more} per check (95% {} to {}). ", signed(x.gain.lo, 2), signed(x.gain.hi, 2))}
                    "Before it took over, the two lines are one: the lists were today's."
                }
                .into_any()
            }
            None if v.since_ms.is_some() => view! {
                "Each check also shows a few lessons past its list, drawn at random. Those draws let borg value an order it did not use. No learned order filled a list in the newest sessions the fit reads; the left chart sums its checks since it first did. Weeks without a learned check show one line: the lists were today's."
            }
            .into_any(),
            None => view! {
                "Each check also shows a few lessons past its list, drawn at random. Those draws let borg value an order it did not use. No learned order has filled a list yet, so the two lines are one: the lists were today's."
            }
            .into_any(),
        })
    };
    view! {
        <div class="panel">
            {head(
                "Is it better?",
                "Both orders valued on the same checks by inverse-probability weighting of the lessons shown past each list at random (borg rank_ope.rs). Left: the learned lists' changes minus today's, summed check by check since a learned order first filled one, with a 95% interval from resampling sessions. Right: per UTC week, the changes per check of the order that filled the lists and of today's order on the same checks. (raw: view cumulative, weeks)".into(),
                String::new(),
            )}
            <p class="how">{how}</p>
            <div class="two">
                <div>
                    <h3>"Extra changes to the work since it took over"</h3>
                    <div class="ro-legend">
                        <span><i style="background:var(--r-learned)"></i>"changes the learned lists made beyond today's order, summed over checks"</span>
                        <span>"band: 95% interval over sessions"</span>
                    </div>
                    <CumChart />
                </div>
                <div>
                    <h3>"Changes per check, by week"</h3>
                    <div class="ro-legend">
                        <span>{key("var(--r-learned)", "none", 1.0)}"the order that filled the lists"</span>
                        <span>{key("var(--r-today)", TODAY_DASH, 1.0)}"today's order, dashed"</span>
                    </div>
                    <WeekChart />
                </div>
            </div>
        </div>
    }
}

/// A plot's box in px: its size, its margins (left, right, top, bottom), the value range on y and the
/// points on x.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Frame {
    w: f64,
    h: f64,
    m: (f64, f64, f64, f64),
    lo: f64,
    hi: f64,
    n: usize,
}

impl Frame {
    fn x(&self, i: usize) -> f64 {
        let (l, r, ..) = self.m;
        if self.n <= 1 { l + (self.w - l - r) / 2.0 } else { l + (self.w - l - r) * i as f64 / (self.n - 1) as f64 }
    }

    fn y(&self, v: f64) -> f64 {
        let (.., t, b) = self.m;
        t + (self.h - t - b) * (1.0 - (v - self.lo) / (self.hi - self.lo).max(1e-9))
    }

    /// The point nearest a pointer at `px`.
    fn index(&self, px: f64) -> usize {
        let (l, r, ..) = self.m;
        let f = ((px - l) / (self.w - l - r).max(1.0) * self.n.saturating_sub(1) as f64).round();
        (f.max(0.0) as usize).min(self.n.saturating_sub(1))
    }
}

#[component]
fn CumChart() -> impl IntoView {
    let d = data();
    let pts = Memo::new(move |_| d.ranking.with(|v| v.cumulative.clone()));
    let host = NodeRef::<html::Div>::new();
    let w = width_of(host);
    let hover = RwSignal::new(None::<usize>);
    let frame = Memo::new(move |_| {
        pts.with(|ps| {
            let hi = ps.iter().map(|p| p.hi.max(p.v)).fold(0.0, f64::max) * 1.08;
            let lo = ps.iter().map(|p| p.lo.min(p.v)).fold(0.0, f64::min);
            Frame { w: w.get(), h: TIME_H, m: (40.0, 70.0, 12.0, 26.0), lo, hi: if hi - lo < 1e-9 { lo + 1.0 } else { hi }, n: ps.len() }
        })
    });
    let plot = move || {
        let ps = pts.get();
        let Some(last) = ps.last().copied() else {
            return view! { <p class="empty">"No check has used the learned order yet."</p> }.into_any();
        };
        let f = frame.get();
        let (l, r, t, b) = f.m;
        let step = tick_step(f.hi - f.lo, 6.0);
        let dec = tick_decimals(step);
        let mut grid = Vec::new();
        let mut v = (f.lo / step).ceil() * step;
        while v <= f.hi + 1e-9 {
            grid.push(v);
            v += step;
        }
        let grid = grid
            .into_iter()
            .map(|v| {
                let y = f.y(v);
                view! {
                    <line x1=px(l) x2=px(f.w - r) y1=px(y) y2=px(y) class=if v.abs() < 1e-9 { "zero" } else { "grid" } />
                    <text x=px(l - 6.0) y=px(y + 4.0) text-anchor="end">{tick_label(v, dec)}</text>
                }
            })
            .collect_view();
        // A day tick where the day changes and the last one is far enough away.
        let mut days = Vec::new();
        let (mut last_day, mut last_x) = (String::new(), f64::MIN);
        for (i, p) in ps.iter().enumerate() {
            let day = local_day(p.ms);
            if day != last_day && f.x(i) - last_x > AXIS_GAP {
                last_x = f.x(i);
                last_day = day.clone();
                days.push((last_x, day));
            }
        }
        let days = days
            .into_iter()
            .map(|(x, day)| {
                view! {
                    <line x1=px(x) x2=px(x) y1=px(f.h - b) y2=px(f.h - b + 4.0) style="stroke:var(--rule)" />
                    <text x=px(x + 2.0) y=px(f.h - 8.0)>{day}</text>
                }
            })
            .collect_view();
        let upper: Vec<String> = ps.iter().enumerate().map(|(i, p)| format!("{:.1},{:.1}", f.x(i), f.y(p.hi))).collect();
        let lower: Vec<String> = ps.iter().enumerate().rev().map(|(i, p)| format!("{:.1},{:.1}", f.x(i), f.y(p.lo))).collect();
        let band = format!("{} {}", upper.join(" "), lower.join(" "));
        let line: String = ps.iter().enumerate().map(|(i, p)| format!("{:.1},{:.1} ", f.x(i), f.y(p.v))).collect();
        let (ex, ey) = (f.x(ps.len() - 1), f.y(last.v));
        view! {
            <svg width=px(f.w) height=px(f.h) viewBox=format!("0 0 {:.1} {:.1}", f.w, f.h) role="img" aria-label="extra changes to the work, summed over checks">
                {grid}
                {days}
                <polygon points=band style="fill:var(--r-learned);opacity:.14" />
                <polyline points=line style="fill:none;stroke:var(--r-learned);stroke-width:2" />
                <circle cx=px(ex) cy=px(ey) r="4" style="fill:var(--r-learned);stroke:var(--panel);stroke-width:2" />
                <text x=px(ex + 8.0) y=px(ey + 4.0) class="big">{signed(last.v, 0)}</text>
                <text x=px(ex + 8.0) y=px(ey + 18.0)>{format!("{} to {}", signed(last.lo, 0), signed(last.hi, 0))}</text>
                {move || hover.get().map(|i| {
                    let f = frame.get();
                    view! { <line x1=px(f.x(i)) x2=px(f.x(i)) y1=px(f.m.2) y2=px(f.h - f.m.3) style="stroke:var(--muted)" /> }
                })}
                <rect x=px(l) y=px(t) width=px((f.w - l - r).max(0.0)) height=px(f.h - t - b) class="ro-hit"
                    on:mousemove=move |e| if let Some((x, _)) = pointer(host, &e) { hover.set(Some(frame.get_untracked().index(x))) } />
            </svg>
        }
        .into_any()
    };
    let tip = move || {
        let i = hover.get()?;
        let p = pts.with(|ps| ps.get(i).copied())?;
        let f = frame.get();
        Some(view! {
            <div class="ro-tip" style=tip_style(f.x(i), f.y(p.v), f.w)>
                <div class="q"><b>{signed(p.v, 1)}</b>{format!(" changes after {} checks", num(p.n))}</div>
                <div class="r">{format!("95% {} to {} · {}", signed(p.lo, 1), signed(p.hi, 1), local_time(p.ms))}</div>
            </div>
        })
    };
    view! { <div class="ro-plot" node_ref=host on:mouseleave=move |_| hover.set(None)>{plot}{tip}</div> }
}

/// Display: the dash of today's order's line in the week chart.
const TODAY_DASH: &str = "5 4";

/// The weeks the axis labels: about six evenly spaced, and always the newest, which drops a regular
/// label too close to it (`AXIS_GAP`).
fn week_labels(f: &Frame) -> Vec<usize> {
    let Some(last) = f.n.checked_sub(1) else { return Vec::new() };
    let every = f.n.div_ceil(6).max(1);
    (0..f.n).filter(|&i| i == last || (i % every == 0 && f.x(last) - f.x(i) >= AXIS_GAP)).collect()
}

/// Where the learned order filled lists: runs of weeks `(first, last)` with a learned check.
fn learned_runs(learned: &[f64]) -> Vec<(usize, usize)> {
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for (i, n) in learned.iter().enumerate() {
        if *n <= 0.0 {
            continue;
        }
        match runs.last_mut() {
            Some(run) if run.1 + 1 == i => run.1 = i,
            _ => runs.push((i, i)),
        }
    }
    runs
}

#[component]
fn WeekChart() -> impl IntoView {
    let d = data();
    let weeks = Memo::new(move |_| d.ranking.with(|v| v.weeks.clone()));
    let host = NodeRef::<html::Div>::new();
    let w = width_of(host);
    let hover = RwSignal::new(None::<usize>);
    let frame = Memo::new(move |_| {
        weeks.with(|ws| {
            let top = ws.iter().map(|x| x.used.mean.max(x.today.mean)).fold(0.0, f64::max);
            let hi = ((top * 1.25 * 4.0).ceil() / 4.0).max(0.25);
            Frame { w: w.get(), h: TIME_H, m: (36.0, 26.0, 12.0, 26.0), lo: 0.0, hi, n: ws.len() }
        })
    });
    let plot = move || {
        let ws = weeks.get();
        if ws.is_empty() {
            return view! { <p class="empty">"No check has logged its list yet."</p> }.into_any();
        }
        let f = frame.get();
        let (l, r, t, b) = f.m;
        let step = if f.hi <= 1.5 { 0.25 } else { tick_step(f.hi, 6.0) };
        let grid = (0..=((f.hi / step + 1e-9).floor() as usize))
            .map(|k| {
                let v = k as f64 * step;
                let y = f.y(v);
                view! {
                    <line x1=px(l) x2=px(f.w - r) y1=px(y) y2=px(y) class="grid" />
                    <text x=px(l - 6.0) y=px(y + 4.0) text-anchor="end">{format!("{v:.2}")}</text>
                }
            })
            .collect_view();
        let labels = week_labels(&f)
            .into_iter()
            .filter_map(|i| ws.get(i).map(|x| (i, x)))
            .map(|(i, x)| view! { <text x=px(f.x(i)) y=px(f.h - 8.0) text-anchor="middle">{short_day(day_of_ms(x.start_ms))}</text> })
            .collect_view();
        // Shaded from halfway to the week before a run to halfway to the week after it.
        let half = |i: usize| if ws.len() > 1 { (f.x(i.min(ws.len() - 1)) - f.x(i.saturating_sub(1))).abs() / 2.0 } else { (f.w - l - r) / 2.0 };
        let runs = learned_runs(&ws.iter().map(|x| x.learned).collect::<Vec<_>>());
        let shade = runs
            .iter()
            .enumerate()
            .map(|(k, (a, z))| {
                let x0 = if *a == 0 { l.min(f.x(0)) } else { f.x(*a) - half(*a) };
                let x1 = if *z + 1 >= ws.len() { f.w - r } else { f.x(*z) + half(*z + 1) };
                view! {
                    <rect x=px(x0) y=px(t) width=px((x1 - x0).max(1.0)) height=px(f.h - t - b) style="fill:var(--accent-soft);opacity:.6" />
                    {(k == 0).then(|| view! { <text x=px(x0 + 6.0) y=px(t + 12.0) class="ink">"learned order on"</text> })}
                }
            })
            .collect_view();
        let series = |pick: fn(&crate::api::Week) -> f64, color: &'static str, dash: &'static str| {
            let pts: String = ws.iter().enumerate().map(|(i, x)| format!("{:.1},{:.1} ", f.x(i), f.y(pick(x)))).collect();
            let dots = ws
                .iter()
                .enumerate()
                .map(|(i, x)| view! { <circle cx=px(f.x(i)) cy=px(f.y(pick(x))) r="3.5" style=format!("fill:{color};stroke:var(--panel);stroke-width:2") /> })
                .collect_view();
            view! { <polyline points=pts style=format!("fill:none;stroke:{color};stroke-width:2;stroke-dasharray:{dash}") />{dots} }
        };
        let today = series(|x| x.today.mean, "var(--r-today)", TODAY_DASH);
        let used = series(|x| x.used.mean, "var(--r-learned)", "none");
        view! {
            <svg width=px(f.w) height=px(f.h) viewBox=format!("0 0 {:.1} {:.1}", f.w, f.h) role="img" aria-label="changes per check, by week">
                {grid}
                {labels}
                {shade}
                {today}
                {used}
                {move || hover.get().map(|i| {
                    let f = frame.get();
                    view! { <line x1=px(f.x(i)) x2=px(f.x(i)) y1=px(f.m.2) y2=px(f.h - f.m.3) style="stroke:var(--muted)" /> }
                })}
                <rect x=px(l) y=px(t) width=px((f.w - l - r).max(0.0)) height=px(f.h - t - b) class="ro-hit"
                    on:mousemove=move |e| if let Some((x, _)) = pointer(host, &e) { hover.set(Some(frame.get_untracked().index(x))) } />
            </svg>
        }
        .into_any()
    };
    let tip = move || {
        let i = hover.get()?;
        let x = weeks.with(|ws| ws.get(i).copied())?;
        let f = frame.get();
        let filled = if x.learned > 0.0 { format!(", {} in the learned order", num(x.learned)) } else { ", all in today's order".into() };
        Some(view! {
            <div class="ro-tip" style=tip_style(f.x(i), f.y(x.used.mean), f.w)>
                <div class="q"><b>{format!("Week of {}", short_day(day_of_ms(x.start_ms)))}</b>{format!(" · {} checks, {} sessions{filled}", num(x.checks), num(x.sessions))}</div>
                <div class="r"><span style="color:var(--r-learned)">"━"</span>" order used "<b>{format!("{:.2}", x.used.mean)}</b>{format!(" (95% {:.2} to {:.2})", x.used.lo, x.used.hi)}</div>
                <div class="r"><span style="color:var(--r-today)">"╍"</span>" today's order "<b>{format!("{:.2}", x.today.mean)}</b>{format!(" (95% {:.2} to {:.2})", x.today.lo, x.today.hi)}</div>
            </div>
        })
    };
    view! { <div class="ro-plot" node_ref=host on:mouseleave=move |_| hover.set(None)>{plot}{tip}</div> }
}

/// How a lesson stands between the two lists of a check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// Brought into the list by the learned order.
    Into,
    /// Pushed out of the list by it.
    Out,
    Both,
    /// In neither list: shown by a random draw past it.
    Draw,
}

impl Kind {
    fn of(m: &Member) -> Self {
        match (m.in_today, m.in_learned) {
            (false, true) => Kind::Into,
            (true, false) => Kind::Out,
            (true, true) => Kind::Both,
            (false, false) => Kind::Draw,
        }
    }

    fn color(self) -> &'static str {
        match self {
            Kind::Into => "var(--r-learned)",
            Kind::Out => "var(--r-out)",
            Kind::Both | Kind::Draw => "var(--r-today)",
        }
    }

    /// The line's dash, so the kinds that share a colour differ in more than it.
    fn dash(self) -> &'static str {
        match self {
            Kind::Into | Kind::Both => "none",
            Kind::Out => "4 3",
            Kind::Draw => "1 3",
        }
    }

    /// A line's opacity when it neither changed the work nor applied.
    fn faint(self) -> f64 {
        match self {
            Kind::Both => 0.3,
            Kind::Into | Kind::Out | Kind::Draw => 0.42,
        }
    }

    /// Drawn later lies on top: the draws first, the lessons it brought in last.
    fn layer(self) -> u8 {
        match self {
            Kind::Draw => 0,
            Kind::Both => 1,
            Kind::Out => 2,
            Kind::Into => 3,
        }
    }
}

/// One lesson of the one-check chart: its member, how it stands, and where its block starts in each
/// order, in tokens (the lessons before it in that order).
#[derive(Clone, Debug, PartialEq)]
struct Line {
    m: Member,
    kind: Kind,
    t0: f64,
    l0: f64,
}

impl Line {
    /// Changed the work, or the grader found it applying: drawn strong and labelled.
    fn strong(&self) -> bool {
        self.m.changed || self.m.grade > 0
    }
}

/// A check's lessons in both lists, plus those shown past them, stacked by tokens in each order (so
/// both lists end at the budget), in drawing order; and the taller stack's tokens.
fn slope(c: &PoolCheck) -> (Vec<Line>, f64) {
    let ms: Vec<&Member> = c.members.iter().filter(|m| m.in_today || m.in_learned || m.role > 0).collect();
    let stack = |key: fn(&Member) -> f64| {
        let mut order: Vec<usize> = (0..ms.len()).collect();
        order.sort_by(|a, b| key(ms[*a]).total_cmp(&key(ms[*b])));
        let mut at = vec![0.0; ms.len()];
        let mut acc = 0.0;
        for i in order {
            at[i] = acc;
            acc += ms[i].tokens;
        }
        (at, acc)
    };
    let (t0, tt) = stack(|m| m.today);
    let (l0, tl) = stack(|m| m.learned);
    let mut lines: Vec<Line> = ms.iter().enumerate().map(|(i, m)| Line { m: (*m).clone(), kind: Kind::of(m), t0: t0[i], l0: l0[i] }).collect();
    lines.sort_by_key(|x| (x.m.changed, x.m.grade > 0, x.kind.layer()));
    (lines, tt.max(tl))
}

/// Label rows beside a chart between `top` and `bottom`: each wanted y (ascending, with its priority)
/// moved down until it clears the label above, then up where that ran past `bottom`. Where they cannot
/// all fit, the labels of the lowest priority drop first, of one priority the lowest on the chart;
/// None for a dropped one. O(n log n).
fn label_slots(wanted: &[(f64, u8)], top: f64, bottom: f64) -> Vec<Option<f64>> {
    let fit = if bottom < top { 0 } else { ((bottom - top) / LABEL_ROOM + 1e-9).floor() as usize + 1 };
    let mut keep = vec![true; wanted.len()];
    if wanted.len() > fit {
        let mut order: Vec<usize> = (0..wanted.len()).collect();
        order.sort_by(|&a, &b| wanted[a].1.cmp(&wanted[b].1).then(wanted[b].0.total_cmp(&wanted[a].0)));
        for &i in order.iter().take(wanted.len() - fit) {
            keep[i] = false;
        }
    }
    let kept: Vec<usize> = (0..wanted.len()).filter(|&i| keep[i]).collect();
    let mut rows = vec![None; wanted.len()];
    let mut last = f64::MIN;
    for &i in &kept {
        let at = wanted[i].0.max(top).max(last + LABEL_ROOM);
        rows[i] = Some(at);
        last = at;
    }
    let mut next = f64::MAX;
    for &i in kept.iter().rev() {
        if let Some(at) = rows[i] {
            let up = at.min(bottom).min(next - LABEL_ROOM);
            rows[i] = Some(up);
            next = up;
        }
    }
    rows
}

/// The check the chart opens on: the newest whose list moved and holds a change, else the newest.
fn pick_default(checks: &[PoolCheck]) -> Option<usize> {
    checks.iter().rposition(|c| c.moved && c.members.iter().any(|m| m.changed)).or(checks.len().checked_sub(1))
}

/// The check to show, by id: the chosen one (the engineer's pick, or the default once fixed) while it is
/// still among `checks`, else the default (`pick_default`).
fn keep_check(checks: &[PoolCheck], chosen: Option<&str>) -> Option<String> {
    chosen
        .filter(|id| checks.iter().any(|c| c.check == *id))
        .map(str::to_string)
        .or_else(|| pick_default(checks).and_then(|i| checks.get(i)).map(|c| c.check.clone()))
}

/// "One check, two orders": a check's lessons in today's order and in the learned one.
#[component]
fn TwoOrders() -> impl IntoView {
    let d = data();
    let checks = Memo::new(move |_| d.ranking.with(|v| v.checks.clone()));
    // The chosen check by id, so a reload that adds a newer check keeps it; the default is fixed once
    // chosen, so a reload keeps the shown check unless it left the list.
    let chosen = RwSignal::new(None::<String>);
    Effect::new(move |_| {
        let keep = checks.with(|cs| chosen.with_untracked(|c| keep_check(cs, c.as_deref())));
        if keep != chosen.get_untracked() {
            chosen.set(keep);
        }
    });
    let at =
        Memo::new(move |_| checks.with(|cs| chosen.with(|c| c.as_ref().and_then(|id| cs.iter().position(|x| &x.check == id))).or_else(|| pick_default(cs))));
    let go = move |step: isize| {
        let n = checks.with(Vec::len);
        if let Some(i) = at.get_untracked() {
            let j = i.saturating_add_signed(step).min(n.saturating_sub(1));
            chosen.set(checks.with(|cs| cs.get(j).map(|c| c.check.clone())));
        }
    };
    // The buttons and the select are drawn once and only their state follows the choice, so a key
    // press on one keeps its focus: only the options follow the checks.
    let options = move || {
        checks.with(|cs| {
            cs.iter()
                .enumerate()
                .rev()
                .map(|(i, c)| {
                    let n = c.members.iter().filter(|m| m.in_learned).count();
                    let note = if c.members.iter().any(|m| m.changed) { " · changed the work" } else { "" };
                    view! { <option value=c.check.clone() prop:selected=move || at.get() == Some(i)>{format!("{} · {n} lessons{note}", local_time(c.ms))}</option> }
                })
                .collect_view()
        })
    };
    let budget = move || at.get().and_then(|i| checks.with(|cs| cs.get(i).map(|c| format!("budget {} tokens", num(c.budget))))).unwrap_or_default();
    let picker = view! {
        <button on:click=move |_| go(-1) disabled=move || at.get() == Some(0)>"‹ older"</button>
        <select aria-label="check" on:change=move |e| chosen.set(Some(event_target_value(&e)))>{options}</select>
        <button on:click=move |_| go(1) disabled=move || at.get().is_some_and(|i| i + 1 >= checks.with(Vec::len))>"newer ›"</button>
        <span>{budget}</span>
    };
    let check = Memo::new(move |_| at.get().and_then(|i| checks.with(|cs| cs.get(i).cloned())));
    view! {
        <div class="panel">
            {head(
                "One check, two orders",
                "One pool check a learned order filled. Each lesson is a block as tall as its tokens, stacked in today's order (left) and in the learned order (right); a line joins its two places. Above the dashed line: the lessons each order fits into the check's token budget, its list. Lessons past both lists were shown by a random draw. (raw: view checks members today, learned, tokens, role, grade, changed, in_today, in_learned)".into(),
                "each line is a lesson: its place in today's order (left) and in the learned order (right)".into(),
            )}
            <div class="ro-picker">{picker}</div>
            <div class="ro-legend">
                <span>{key(Kind::Into.color(), Kind::Into.dash(), 1.0)}"brought into the list by the learned order"</span>
                <span>{key(Kind::Out.color(), Kind::Out.dash(), 1.0)}"pushed out (dashed)"</span>
                <span>{key(Kind::Both.color(), Kind::Both.dash(), 0.6)}"in both lists"</span>
                <span>{key(Kind::Draw.color(), Kind::Draw.dash(), 1.0)}"in neither: shown by a random draw (dotted)"</span>
                <span><b style="color:var(--r-changed)">"✓"</b>" changed the work"</span>
                <span><b style="color:var(--ink)">"○"</b>" the grader found it applying"</span>
            </div>
            {move || check.get().map(|c| view! { <Slope check=c /> })}
        </div>
    }
}

/// The y of a token count in the one-check chart.
#[derive(Clone, Copy)]
struct Scale {
    top: f64,
    bottom: f64,
    total: f64,
}

impl Scale {
    fn y(&self, t: f64) -> f64 {
        self.top + (SLOPE_H - self.top - self.bottom) * t / self.total.max(1.0)
    }

    /// The y of a lesson block's middle in today's column and in the learned one.
    fn mid(&self, x: &Line) -> (f64, f64) {
        (self.y(x.t0 + x.m.tokens / 2.0), self.y(x.l0 + x.m.tokens / 2.0))
    }
}

/// One label beside the one-check chart (`label_rows`): the index of its line, the y its leader leaves
/// the block at and the y of its row, the x of its leader's start, bend and end, of its mark and of its
/// text, the text's anchor, and how many characters of the question fit.
#[derive(Clone, Debug, PartialEq)]
struct LabelRow {
    line: usize,
    from: f64,
    row: f64,
    x0: f64,
    bend: f64,
    x1: f64,
    mark_x: f64,
    text_x: f64,
    anchor: &'static str,
    chars: usize,
}

/// The labels of the lessons that changed the work or that the grader found applying, on the chart's
/// outer sides: a lesson the learned order pushed out on the left, at its place today; the rest on the
/// right, at their learned place; each row cleared of the one above and kept above the plot's bottom
/// (`label_slots`), those that changed the work kept first where not all fit. A side with less than
/// `LABEL_MIN` of room is left to the tooltip. `xl` and `xr` are the columns, `w` the chart's
/// width. O(n log n).
fn label_rows(lines: &[Line], sc: Scale, xl: f64, xr: f64, w: f64) -> Vec<LabelRow> {
    let mut out = Vec::new();
    for left in [false, true] {
        let (x0, x1) = if left { (xl - BLOCK_W / 2.0 - 2.0, xl - 44.0) } else { (xr + BLOCK_W / 2.0 + 2.0, xr + 44.0) };
        let (bend, mark_x, text_x, anchor) = if left { (x1 + 6.0, x1 - 2.0, x1 - 16.0, "end") } else { (x1 - 6.0, x1 + 2.0, x1 + 16.0, "start") };
        let room = if left { x1 - 16.0 } else { w - x1 - 16.0 };
        if room < LABEL_MIN {
            continue;
        }
        let chars = (room / CHAR_W).floor().max(4.0) as usize;
        let mut side: Vec<(f64, u8, usize)> = lines
            .iter()
            .enumerate()
            .filter(|(_, x)| x.strong() && (x.kind == Kind::Out) == left)
            .map(|(i, x)| {
                let (y1, y2) = sc.mid(x);
                (if left { y1 } else { y2 }, u8::from(x.m.changed), i)
            })
            .collect();
        side.sort_by(|a, b| a.0.total_cmp(&b.0));
        let bottom = (SLOPE_H - sc.bottom).min(SLOPE_H - LABEL_BELOW);
        let slots = label_slots(&side.iter().map(|s| (s.0, s.1)).collect::<Vec<_>>(), sc.top, bottom);
        out.extend(
            side.into_iter()
                .zip(slots)
                .filter_map(|((from, _, line), row)| row.map(|row| LabelRow { line, from, row, x0, bend, x1, mark_x, text_x, anchor, chars })),
        );
    }
    out
}

/// The y on a line from (`xl`, `y1`) to (`xr`, `y2`) at `x`: the curve eases out of one column into
/// the other, near enough to a smoothstep.
fn along(x: f64, xl: f64, xr: f64, y1: f64, y2: f64) -> f64 {
    let f = ((x - xl) / (xr - xl).max(1.0)).clamp(0.0, 1.0);
    y1 + (y2 - y1) * f * f * (3.0 - 2.0 * f)
}

#[component]
fn Slope(check: PoolCheck) -> impl IntoView {
    let d = data();
    let host = NodeRef::<html::Div>::new();
    let w = width_of(host);
    let (lines, total) = slope(&check);
    let lines = StoredValue::new(lines);
    let sc = Scale { top: 34.0, bottom: 14.0, total };
    let hot = RwSignal::new(None::<(usize, f64, f64)>);
    let cols = move || {
        let w = w.get();
        ((w * 0.33).round(), (w * 0.67).round())
    };
    let path = move |x: &Line, xl: f64, xr: f64| {
        let (y1, y2) = sc.mid(x);
        let cx = (xl + xr) / 2.0;
        format!("M{:.1},{y1:.1} C{cx:.1},{y1:.1} {cx:.1},{y2:.1} {:.1},{y2:.1}", xl + BLOCK_W / 2.0, xr - BLOCK_W / 2.0)
    };
    // The line nearest the pointer, within reach.
    let nearest = move |x: f64, y: f64| {
        let (xl, xr) = cols();
        lines.with_value(|ls| {
            ls.iter()
                .enumerate()
                .map(|(i, l)| {
                    let (y1, y2) = sc.mid(l);
                    (i, (along(x, xl, xr, y1, y2) - y).abs())
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .filter(|(_, dist)| *dist < HOVER_PX)
                .map(|(i, _)| i)
        })
    };
    let budget = check.budget;
    let chart = move || {
        let w = w.get();
        let (xl, xr) = cols();
        let drawn = lines.with_value(|ls| {
            ls.iter()
                .map(|x| {
                    let (color, strong) = (x.kind.color(), x.strong());
                    let opacity = if strong { 1.0 } else { x.kind.faint() };
                    let dash = x.kind.dash();
                    let block = |cx: f64, t0: f64, inside: bool| {
                        let (y0, y1) = (sc.y(t0), sc.y(t0 + x.m.tokens));
                        let (fill, op) = if inside { (color, if strong { 1.0 } else { 0.75 }) } else { ("var(--rule)", 0.9) };
                        view! { <rect x=px(cx - BLOCK_W / 2.0) y=px(y0 + 0.5) width=px(BLOCK_W) height=px((y1 - y0 - 1.0).max(1.0)) style=format!("fill:{fill};opacity:{op}") /> }
                    };
                    view! {
                        <path d=path(x, xl, xr) style=format!("fill:none;stroke:{color};stroke-width:{};opacity:{opacity};stroke-dasharray:{dash}", if strong { 2.2 } else { 1.0 }) />
                        {block(xl, x.t0, x.m.in_today)}
                        {block(xr, x.l0, x.m.in_learned)}
                    }
                })
                .collect_view()
        });
        let by = sc.y(budget);
        let band = (budget < total).then(|| {
            view! {
                <rect x=px(xl - 60.0) y=px(by) width=px(xr - xl + 120.0) height=px((SLOPE_H - sc.bottom - by).max(0.0)) style="fill:var(--panel-2)" />
                <line x1=px(xl - 60.0) x2=px(xr + 60.0) y1=px(by) y2=px(by) style="stroke:var(--ink);stroke-dasharray:4 3" />
                {(xl - 64.0 >= LABEL_MIN).then(|| view! {
                    <text x=px(xl - 64.0) y=px(by + 4.0) text-anchor="end" class="ink">{format!("budget {} tokens", num(budget))}</text>
                    <text x=px(xl - 64.0) y=px(by + 18.0) text-anchor="end">"below: left out of the list"</text>
                })}
            }
        });
        // The labels' places are geometry (`label_rows`); here they get their words.
        let labels = lines.with_value(|ls| {
            label_rows(ls, sc, xl, xr, w)
                .into_iter()
                .filter_map(|r| ls.get(r.line).map(|x| (r, x)))
                .map(|(r, x)| {
                    let q = trunc(&question(&d, &x.m.id), r.chars.saturating_sub(1));
                    let (mark, mark_color) = if x.m.changed { ("✓", "var(--r-changed)") } else { ("○", "var(--ink)") };
                    let what = if x.m.changed { "changed the work" } else { "grader: applies" };
                    let LabelRow { from, row, x0, bend, x1, mark_x, text_x, anchor, .. } = r;
                    view! {
                        <path d=format!("M{x0:.1},{from:.1} L{bend:.1},{row:.1} L{x1:.1},{row:.1}") style="fill:none;stroke:var(--muted);stroke-width:.8" />
                        <text x=px(mark_x) y=px(row + 4.0) text-anchor=anchor style=format!("fill:{mark_color};font-weight:700")>{mark}</text>
                        <text x=px(text_x) y=px(row + 4.0) text-anchor=anchor class="ink">{q}</text>
                        <text x=px(text_x) y=px(row + 16.0) text-anchor=anchor class="small">
                            {format!("place {} → {} · {} tokens · {what}", x.m.today + 1.0, x.m.learned + 1.0, num(x.m.tokens))}
                        </text>
                    }
                })
                .collect_view()
        });
        let overlay = move || {
            let (i, ..) = hot.get()?;
            let (xl, xr) = cols();
            lines.with_value(|ls| {
                ls.get(i).map(|x| {
                    view! { <path d=path(x, xl, xr) style=format!("fill:none;stroke:{};stroke-width:3.5;stroke-dasharray:{}", x.kind.color(), x.kind.dash()) /> }
                })
            })
        };
        view! {
            <svg width=px(w) height=px(SLOPE_H) viewBox=format!("0 0 {w:.1} {SLOPE_H}") role="img" aria-label="one check's lessons in today's order and in the learned order">
                <text x=px(xl) y="16" text-anchor="middle" class="strong">"today's order"</text>
                <text x=px(xr) y="16" text-anchor="middle" class="strong">"learned order"</text>
                {band}
                <g>{drawn}</g>
                {labels}
                {overlay}
                <rect x=px(xl - BLOCK_W) y=px(sc.top) width=px(xr - xl + 2.0 * BLOCK_W) height=px(SLOPE_H - sc.top - sc.bottom) class="ro-hit pick"
                    on:mousemove=move |e| {
                        let Some((x, y)) = pointer(host, &e) else { return };
                        hot.set(nearest(x, y).map(|i| (i, x, y)));
                    }
                    on:click=move |e| {
                        let Some((x, y)) = pointer(host, &e) else { return };
                        if let Some(id) = nearest(x, y).and_then(|i| lines.with_value(|ls| ls.get(i).map(|l| l.m.id.clone()))) {
                            d.open.set(Some(id));
                        }
                    } />
            </svg>
        }
    };
    let tip = move || {
        let (i, x, y) = hot.get()?;
        let l = lines.with_value(|ls| ls.get(i).cloned())?;
        let m = &l.m;
        let how = match l.kind {
            Kind::Into => "brought into the list by the learned order",
            Kind::Out => "pushed out of the list by the learned order",
            Kind::Draw if m.role > 1 => "in neither list: shown by a random draw past it",
            Kind::Draw => "in neither list",
            Kind::Both => "in both lists",
        };
        let shown = if m.role > 0 { " · shown" } else { "" };
        let graded = if m.grade > 0 { " · grader: applies" } else { "" };
        Some(view! {
            <div class="ro-tip" style=tip_style(x, y, w.get())>
                <div class="q">{question(&d, &m.id)}</div>
                <div class="r">"place "<b>{num(m.today + 1.0)}</b>" today → "<b>{num(m.learned + 1.0)}</b>" learned · "<b>{num(m.tokens)}</b>" tokens"</div>
                <div class="r">{format!("{how}{shown}{graded}")}{m.changed.then(|| view! { " · "<b style="color:var(--r-changed)">"changed the work"</b> })}</div>
                <div class="r" style="margin-top:3px">"click to open the lesson"</div>
            </div>
        })
    };
    let summary = lines.with_value(|ls| {
        let n = |k: Kind| ls.iter().filter(|x| x.kind == k).count();
        let list = |inside: fn(&Line) -> bool| {
            let (k, t) = ls.iter().filter(|x| inside(x)).fold((0usize, 0.0), |(k, t), x| (k + 1, t + x.m.tokens));
            (k, if k > 0 { t / k as f64 } else { 0.0 })
        };
        let (cut_l, mean_l) = list(|x| x.m.in_learned);
        let (cut_t, mean_t) = list(|x| x.m.in_today);
        let changed = check.members.iter().filter(|m| m.changed).count();
        view! {
            "Each block is a lesson, as tall as its tokens; both lists fill the same budget. The learned order fits "
            <b>{cut_l}</b>{format!(" lessons (mean {} tokens) where today's fits ", num(mean_l.round()))}
            <b>{cut_t}</b>{format!(" (mean {}): it brings in ", num(mean_t.round()))}
            <b>{n(Kind::Into)}</b>" and leaves out "<b>{n(Kind::Out)}</b>". "
            {if changed > 0 { view! { <b>{changed}</b>" changed the work." }.into_any() } else { view! { "None changed the work at this check." }.into_any() }}
            " Hover a line for its lesson; click it to open the lesson."
        }
    });
    view! {
        <div class="ro-plot" node_ref=host on:mouseleave=move |_| hot.set(None)>{chart}{tip}</div>
        <p class="how">{summary}</p>
    }
}

/// A factor's plain words: its name, what it measures, a high value's reading, and for the sentence
/// what it no longer rewards (`dropped`) or, for a factor today's order ignores, the opposite end the
/// learned order may favour (`low`).
struct Words {
    name: &'static str,
    what: &'static str,
    high: &'static str,
    dropped: &'static str,
    low: &'static str,
}

fn words(name: &str) -> Words {
    let w = |name, what, high, dropped, low| Words { name, what, high, dropped, low };
    match name {
        "ln_bm25" => w("Word match", "how well its words match the work", "a strong word match", "raw word match", "a weak word match"),
        "ln_w" => w("Lesson weight", "how often it was confirmed (weight)", "a high lesson weight", "a high lesson weight", "a low lesson weight"),
        "ln_trust" => w("Trust", "trust in its author for the area", "trusted authors", "trust", "less trusted authors"),
        "ln_tokens" => w("Length", "its tokens: shorter fits more lessons in the list", "long lessons", "long lessons", "short lessons"),
        "relative" => w(
            "Closeness to the best match",
            "its score against the best lesson of the check",
            "a match close to the best one",
            "a match close to the best one",
            "a match far from the best",
        ),
        "vector" => w("Found by meaning", "found by the vector search", "lessons found by meaning", "lessons found by meaning", "lessons found by words alone"),
        "act" => w("Recently active", "used recently and often (activation)", "recently active lessons", "recently active lessons", "inactive lessons"),
        "q" => w("Track record", "its past verdicts (+ changed, − ignored)", "a good track record", "a good track record", "a poor track record"),
        _ => w("Other factor", "a factor this page does not know yet", "it", "it", "its low end"),
    }
}

/// One clause of the factor sentence: its lead words and the factors, joined.
#[derive(Debug, PartialEq)]
struct Clause {
    lead: &'static str,
    what: String,
    tail: &'static str,
}

fn join(parts: &[&str]) -> String {
    match parts {
        [] => String::new(),
        [one] => (*one).to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// What the learned order does differently from today's, factor by factor where the two differ beyond
/// the learned effect's 95% interval: it favours a factor's high end (or, for one today's order ignores,
/// its low end), rewards one less, or no longer rewards it at all.
fn clauses(fs: &[Factor]) -> Vec<Clause> {
    let mut moved: Vec<&Factor> = fs.iter().filter(|f| (f.learned - f.today).abs() > Z95 * f.sd).collect();
    moved.sort_by(|a, b| (b.learned - b.today).abs().total_cmp(&(a.learned - a.today).abs()));
    let ignored = |f: &Factor| f.today.abs() < 1e-9;
    let (mut favours, mut less, mut gone) = (Vec::new(), Vec::new(), Vec::new());
    for f in moved {
        let w = words(&f.name);
        if f.learned > f.today {
            favours.push(w.high);
        } else if ignored(f) {
            favours.push(w.low);
        } else if f.learned > 0.0 {
            less.push(w.high);
        } else {
            gone.push(w.dropped);
        }
    }
    [("favours ", favours, ""), ("rewards ", less, " less"), ("no longer rewards ", gone, "")]
        .into_iter()
        .filter(|(_, v, _)| !v.is_empty())
        .map(|(lead, v, tail)| Clause { lead, what: join(&v), tail })
        .collect()
}

/// The ticks of the factor axis: the effect multiplies a lesson's priority by ×1/8 to ×8.
fn factor_ticks(lim: f64) -> Vec<(f64, String)> {
    [(0.125, "×1/8"), (0.25, "×1/4"), (0.5, "×1/2"), (1.0, "×1"), (2.0, "×2"), (4.0, "×4"), (8.0, "×8")]
        .into_iter()
        .filter(|(m, _)| f64::ln(*m).abs() <= lim + 1e-9)
        .map(|(m, l)| (f64::ln(m), l.to_string()))
        .collect()
}

/// "What the order rewards": each factor's effect on a lesson's priority per token, today's against
/// the learned one.
#[component]
fn Factors() -> impl IntoView {
    let d = data();
    let fs = Memo::new(move |_| {
        let mut fs = d.ranking.with(|v| v.factors.clone());
        fs.sort_by(|a, b| (b.learned - b.today).abs().total_cmp(&(a.learned - a.today).abs()));
        fs
    });
    let host = NodeRef::<html::Div>::new();
    let w = width_of(host);
    let hover = RwSignal::new(None::<(usize, f64, f64)>);
    let (left, right, top, bottom) = (170.0, 16.0, 20.0, 26.0);
    let lim = Memo::new(move |_| {
        let lim = fs.with(|fs| fs.iter().map(|f| f.today.abs().max(f.learned.abs() + Z95 * f.sd)).fold(0.0, f64::max));
        (std::f64::consts::LN_2 + 0.05).max(lim * 1.08)
    });
    let x = move |v: f64| {
        let l = lim.get();
        left + (w.get() - left - right) * (v + l) / (2.0 * l)
    };
    let fact = move || {
        let cs = fs.with(|fs| clauses(fs));
        if cs.is_empty() {
            return view! { "In this collective the learned order weighs every factor as today's order does, within its 95% interval." }.into_any();
        }
        let n = cs.len();
        let parts = cs
            .into_iter()
            .enumerate()
            .map(|(i, c)| {
                let sep = match i {
                    0 => "",
                    _ if i + 1 == n => ", and ",
                    _ => ", ",
                };
                view! { {sep}{c.lead}<b>{c.what}</b>{c.tail} }
            })
            .collect_view();
        view! { "In this collective the learned order "{parts}"." }.into_any()
    };
    let chart = move || {
        let fs = fs.get();
        let w = w.get();
        let h = top + bottom + fs.len() as f64 * FACTOR_ROW;
        let l = lim.get();
        let ticks = factor_ticks(l)
            .into_iter()
            .map(|(t, label)| {
                view! {
                    <line x1=px(x(t)) x2=px(x(t)) y1=px(top - 6.0) y2=px(h - bottom) class=if t.abs() < 1e-9 { "zero" } else { "grid" } />
                    <text x=px(x(t)) y=px(h - 8.0) text-anchor="middle">{label}</text>
                }
            })
            .collect_view();
        let rows = fs
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let y = top + i as f64 * FACTOR_ROW + FACTOR_ROW / 2.0;
                view! {
                    <g>
                        <text x="0" y=px(y - 2.0) class="nm">{words(&f.name).name}</text>
                        <text x="0" y=px(y + 12.0) class="small">{format!("×{:.2} today → ×{:.2}", f.today.exp(), f.learned.exp())}</text>
                        <line x1=px(x(f.learned - Z95 * f.sd)) x2=px(x(f.learned + Z95 * f.sd)) y1=px(y) y2=px(y)
                            style="stroke:var(--r-learned);stroke-width:6;opacity:.22;stroke-linecap:round" />
                        <line x1=px(x(f.today)) x2=px(x(f.learned)) y1=px(y) y2=px(y) style="stroke:var(--muted);stroke-width:1.5" />
                        <circle cx=px(x(f.today)) cy=px(y) r="5" style="fill:var(--panel);stroke:var(--r-today);stroke-width:2" />
                        <circle cx=px(x(f.learned)) cy=px(y) r="5.5" style="fill:var(--r-learned);stroke:var(--panel);stroke-width:2" />
                        <rect x="0" y=px(y - FACTOR_ROW / 2.0) width=px(w) height=px(FACTOR_ROW) class="ro-hit"
                            on:mousemove=move |e| if let Some((cx, cy)) = pointer(host, &e) { hover.set(Some((i, cx, cy))) } />
                    </g>
                }
            })
            .collect_view();
        view! {
            <svg width=px(w) height=px(h) viewBox=format!("0 0 {w:.1} {h:.1}") role="img" aria-label="what the order rewards">
                {ticks}
                // A narrow plot has room for the arrows' short words only.
                <text x=px(x(-l)) y="10">{if w - left - right < 240.0 { "← lowers" } else { "← lowers priority" }}</text>
                <text x=px(x(l)) y="10" text-anchor="end">{if w - left - right < 240.0 { "raises →" } else { "raises priority →" }}</text>
                {rows}
            </svg>
        }
    };
    let tip = move || {
        let (i, cx, cy) = hover.get()?;
        let f = fs.with(|fs| fs.get(i).cloned())?;
        let wd = words(&f.name);
        Some(view! {
            <div class="ro-tip" style=tip_style(cx, cy, w.get())>
                <div class="q"><b>{wd.name}</b>{format!(": {}", wd.what)}</div>
                <div class="r">
                    "A typical step in it multiplies the priority by "<b>{format!("×{:.2}", f.today.exp())}</b>" today and "<b>{format!("×{:.2}", f.learned.exp())}</b>
                    {format!(" in the learned order (95% ×{:.2} to ×{:.2}).", (f.learned - Z95 * f.sd).exp(), (f.learned + Z95 * f.sd).exp())}
                </div>
            </div>
        })
    };
    view! {
        <div class="panel">
            {head(
                "What the order rewards",
                "A lesson's priority is its chance to change the work per token it costs. Per factor, how much a typical step in it (one standard deviation over the lessons shown in the newest sessions the fit reads) multiplies that priority: in today's order (circle) and in the learned one (dot), with the learned effect's 95% interval. (raw: view factors today, learned, sd, step)".into(),
                "how much a typical step in each factor raises a lesson's priority per token".into(),
            )}
            <p class="ro-fact">{fact}</p>
            <div class="ro-legend">
                <span><b style="color:var(--r-today)">"○"</b>" today's order"</span>
                <span><b style="color:var(--r-learned)">"●"</b>" learned, with its 95% interval"</span>
            </div>
            <div class="ro-plot" node_ref=host on:mouseleave=move |_| hover.set(None)>{chart}{tip}</div>
            <p class="how">
                "A lesson's priority is its chance to change the work per token it costs. Today's order multiplies word match, weight and trust; the learned order weighs every factor by what changed the work in this collective. Bars: the learned effect's 95% interval."
            </p>
        </div>
    }
}

/// The style of a lesson's dot in the place scatter, by whether it changed the work: a filled dot with
/// an ink ring, else an open circle (so the two differ in more than their colour); the legend draws its
/// keys with it.
fn place_dot(changed: bool) -> &'static str {
    if changed {
        "fill:var(--r-changed);stroke:var(--ink);stroke-width:1.2;opacity:.9"
    } else {
        "fill:transparent;stroke:var(--r-today);stroke-width:1.4;opacity:.75"
    }
}

/// A legend key of the place scatter, drawn as its dots are (`place_dot`).
fn dot_key(changed: bool) -> impl IntoView {
    view! {
        <svg class="ro-key" width="12" height="12" aria-hidden="true">
            <circle cx="6" cy="6" r="4.2" style=place_dot(changed) />
        </svg>
    }
}

/// The place ticks of the scatter: 1, then every `step`th place up to `places`.
fn place_ticks(places: f64) -> Vec<f64> {
    let step = [5.0, 10.0, 25.0, 50.0, 100.0, 250.0, 500.0].into_iter().find(|s| places / s <= 6.0).unwrap_or(1000.0);
    std::iter::once(0.0).chain((1..).map(|k| k as f64 * step - 1.0).take_while(|t| *t <= places)).collect()
}

/// "Every lesson's place": each lesson's mean place in both orders.
#[component]
fn Places() -> impl IntoView {
    let d = data();
    let ls = Memo::new(move |_| {
        let mut ls = d.ranking.with(|v| v.lessons.clone());
        // The lessons that changed the work on top.
        ls.sort_by(|a, b| a.changed.total_cmp(&b.changed));
        ls
    });
    let checks = Memo::new(move |_| d.ranking.with(|v| v.checks.len()));
    let host = NodeRef::<html::Div>::new();
    let w = width_of(host);
    let hover = RwSignal::new(None::<(usize, f64, f64)>);
    let (left, right, top, bottom) = (44.0, 12.0, 12.0, 34.0);
    let chart = move || {
        let ls = ls.get();
        let w = w.get();
        let h = w.min(PLACES_H);
        let places = ls.iter().map(|l| l.today.max(l.learned)).fold(0.0, f64::max) + 1.0;
        let x = move |v: f64| left + (w - left - right) * v / places;
        let y = move |v: f64| top + (h - top - bottom) * v / places;
        let ticks = place_ticks(places)
            .into_iter()
            .map(|t| {
                view! {
                    <line x1=px(x(t)) x2=px(x(t)) y1=px(top) y2=px(h - bottom) class="grid" />
                    <line x1=px(left) x2=px(w - right) y1=px(y(t)) y2=px(y(t)) class="grid" />
                    <text x=px(x(t)) y=px(h - bottom + 14.0) text-anchor="middle">{num(t + 1.0)}</text>
                    <text x=px(left - 6.0) y=px(y(t) + 4.0) text-anchor="end">{num(t + 1.0)}</text>
                }
            })
            .collect_view();
        let dots = ls
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let id = l.id.clone();
                view! {
                    <circle cx=px(x(l.today)) cy=px(y(l.learned)) r=px(2.0 + l.shown.sqrt() * 0.7) class="pick"
                        style=place_dot(l.changed > 0.0)
                        on:mousemove=move |e| if let Some((cx, cy)) = pointer(host, &e) { hover.set(Some((i, cx, cy))) }
                        on:mouseleave=move |_| hover.set(None)
                        on:click=move |_| d.open.set(Some(id.clone())) />
                }
            })
            .collect_view();
        let (mx, my) = ((left + w - right) / 2.0, (top + h - bottom) / 2.0);
        view! {
            <svg width=px(w) height=px(h) viewBox=format!("0 0 {w:.1} {h:.1}") role="img" aria-label="every lesson's mean place in both orders">
                {ticks}
                <polygon points=format!("{:.1},{:.1} {:.1},{:.1} {:.1},{:.1}", x(0.0), y(0.0), x(places), y(0.0), x(places), y(places)) style="fill:var(--accent-soft);opacity:.55" />
                <line x1=px(x(0.0)) y1=px(y(0.0)) x2=px(x(places)) y2=px(y(places)) class="zero" />
                <text x=px(mx) y=px(h - 4.0) text-anchor="middle">"place in today's order →"</text>
                // Read top down, the arrow pointing down the axis, as the places run.
                <text x="12" y=px(my) text-anchor="middle" transform=format!("rotate(90 12 {my:.1})")>"place in the learned order →"</text>
                <text x=px(x(places) - 6.0) y=px(y(0.0) + 16.0) text-anchor="end" style="fill:var(--r-learned)">"earlier in the learned order"</text>
                {dots}
            </svg>
        }
    };
    let tip = move || {
        let (i, cx, cy) = hover.get()?;
        let l = ls.with(|ls| ls.get(i).cloned())?;
        Some(view! {
            <div class="ro-tip" style=tip_style(cx, cy, w.get())>
                <div class="q">{question(&d, &l.id)}</div>
                <div class="r">
                    "mean place "<b>{num((l.today + 1.0).round())}</b>" today → "<b>{num((l.learned + 1.0).round())}</b>
                    {format!(" learned, over {} checks · shown {}×", num(l.checks), num(l.shown))}
                    {(l.changed > 0.0).then(|| view! { " · "<b style="color:var(--r-changed)">{format!("changed the work {}×", num(l.changed))}</b> })}
                </div>
                <div class="r" style="margin-top:3px">"click to open the lesson"</div>
            </div>
        })
    };
    view! {
        <div class="panel">
            {move || head(
                "Every lesson's place",
                "Each dot is a lesson seen in at least 3 of the newest checks a learned order filled: its mean place in today's order (across) and in the learned order (down). Above the diagonal the learned order puts it earlier. Click a dot to open the lesson. (raw: view lessons today, learned, checks, shown, changed)".into(),
                format!("mean over the newest {} checks; above the line: the learned order puts it earlier", checks.get()),
            )}
            <div class="ro-legend">
                <span>{dot_key(true)}" changed the work at least once"</span>
                <span>{dot_key(false)}" not yet (open)"</span>
                <span>"size: times shown"</span>
            </div>
            <div class="ro-plot" node_ref=host>{chart}{tip}</div>
        </div>
    }
}

/// The lessons the learned order moved furthest up and down, by their mean places (0-based).
fn moves(ls: &[Place]) -> (Vec<Place>, Vec<Place>) {
    let by = |up: bool| {
        let mut v: Vec<Place> = ls.iter().filter(|l| if up { l.today > l.learned } else { l.today < l.learned }).cloned().collect();
        v.sort_by(|a, b| (b.today - b.learned).abs().total_cmp(&(a.today - a.learned).abs()));
        v.truncate(MOVES_SHOWN);
        v
    };
    (by(true), by(false))
}

/// "Lessons it values most and least".
#[component]
fn Moves() -> impl IntoView {
    let d = data();
    let lists = Memo::new(move |_| d.ranking.with(|v| moves(&v.lessons)));
    let checks = move || d.ranking.with(|v| v.checks.len());
    let row = move |l: Place, up: bool| {
        let q = question(&d, &l.id);
        let id = l.id.clone();
        let title = format!("{q}\nbrought into the list {}× · pushed out {}× · in {} checks", num(l.into), num(l.out), num(l.checks));
        view! {
            <button class="ro-lrow" title=title on:click=move |_| d.open.set(Some(id.clone()))>
                <span class="qq">{q}</span>
                <span class="mv" style=if up { "color:var(--r-learned)" } else { "color:var(--r-out)" }>
                    {format!("{} → {}", num((l.today + 1.0).round()), num((l.learned + 1.0).round()))}
                </span>
                <span class="ct">
                    {(l.changed > 0.0).then(|| view! { <b style="color:var(--r-changed)">{format!("✓ {}", num(l.changed))}</b>" · " })}
                    {format!("shown {}×", num(l.shown))}
                </span>
            </button>
        }
    };
    let list = move |up: bool| {
        let ls = lists.with(|(u, dn)| if up { u.clone() } else { dn.clone() });
        if ls.is_empty() {
            return view! { <p class="empty">"None."</p> }.into_any();
        }
        ls.into_iter().map(|l| row(l, up)).collect_view().into_any()
    };
    view! {
        <div class="panel">
            {move || head(
                "Lessons it values most and least",
                "The lessons whose mean place moved most between today's order and the learned one over the newest checks a learned order filled (lessons seen in at least 3). Click a row to open the lesson. (raw: view lessons today, learned, shown, changed, into, out)".into(),
                format!("the largest moves, in places, over the newest {} checks", checks()),
            )}
            <div class="ro-cols">
                <div><h3>"Moved up"</h3>{move || list(true)}</div>
                <div><h3>"Moved down"</h3>{move || list(false)}</div>
            </div>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{Band, OrderValue};

    fn member(id: &str, today: f64, learned: f64, tokens: f64, role: u8, in_today: bool, in_learned: bool) -> Member {
        Member { id: id.into(), today, learned, tokens, role, grade: 0, changed: false, in_today, in_learned }
    }

    /// Each lesson stacks under the lessons before it in each order, so both lists end at the budget;
    /// a lesson in neither list and never shown is left out, a random draw kept.
    #[test]
    fn a_check_stacks_its_lessons_by_tokens_in_each_order() {
        let mut changed = member("C", 2.0, 0.0, 50.0, 1, false, true);
        changed.changed = true;
        let c = PoolCheck {
            check: "k".into(),
            budget: 150.0,
            moved: true,
            members: vec![
                member("A", 0.0, 1.0, 100.0, 1, true, true),
                member("B", 1.0, 3.0, 80.0, 0, true, false),
                changed,
                member("D", 3.0, 2.0, 30.0, 2, false, false),
                member("E", 4.0, 4.0, 10.0, 0, false, false),
            ],
            ..PoolCheck::default()
        };
        let (lines, total) = slope(&c);
        assert_eq!(total, 260.0, "E (not shown, in neither list) is left out");
        let at = |id: &str| lines.iter().find(|l| l.m.id == id).map(|l| (l.kind, l.t0, l.l0));
        assert_eq!(at("A"), Some((Kind::Both, 0.0, 50.0)));
        assert_eq!(at("B"), Some((Kind::Out, 100.0, 180.0)));
        assert_eq!(at("C"), Some((Kind::Into, 180.0, 0.0)));
        assert_eq!(at("D"), Some((Kind::Draw, 230.0, 150.0)));
        assert_eq!(at("E"), None);
        assert_eq!(lines.last().map(|l| l.m.id.as_str()), Some("C"), "the lesson that changed the work is drawn on top");
        assert_eq!(lines.first().map(|l| l.m.id.as_str()), Some("D"), "the draws lie at the bottom");
    }

    /// The chart opens on the newest check whose list moved and holds a change, else the newest.
    #[test]
    fn the_chart_opens_on_the_newest_check_that_moved_and_changed_the_work() {
        let check = |moved: bool, changed: bool| PoolCheck {
            moved,
            members: vec![Member { changed, ..member("A", 0.0, 0.0, 1.0, 1, true, true) }],
            ..PoolCheck::default()
        };
        assert_eq!(pick_default(&[check(true, true), check(true, false), check(false, true), check(false, false)]), Some(0));
        assert_eq!(pick_default(&[check(true, false), check(false, true)]), Some(1), "none moved and changed: the newest");
        assert_eq!(pick_default(&[]), None);
    }

    /// Labels keep a label's room between them, move up where they would run past the bottom, and
    /// where not all fit the lowest priority drops first, of one priority the lowest on the chart.
    #[test]
    fn labels_clear_the_one_above_and_stay_above_the_bottom() {
        let all = |ys: &[f64]| ys.iter().map(|y| (*y, 1)).collect::<Vec<_>>();
        let some = |ys: &[f64]| ys.iter().map(|y| Some(*y)).collect::<Vec<_>>();
        assert_eq!(label_slots(&all(&[100.0, 110.0, 120.0, 300.0]), 0.0, 500.0), some(&[100.0, 126.0, 152.0, 300.0]));
        assert_eq!(label_slots(&[], 0.0, 500.0), Vec::<Option<f64>>::new());
        // Three near the bottom: pushed down past it, then up so the last sits on it.
        assert_eq!(label_slots(&all(&[480.0, 490.0, 495.0]), 0.0, 500.0), some(&[448.0, 474.0, 500.0]));
        // Room for three rows (0, 26, 52 within 0..=60): of five, the two lowest of priority 0 drop.
        let ys = [(10.0, 1), (20.0, 0), (30.0, 1), (40.0, 0), (50.0, 0)];
        assert_eq!(label_slots(&ys, 0.0, 60.0), vec![Some(8.0), Some(34.0), Some(60.0), None, None]);
        let ys = [(10.0, 0), (20.0, 0), (30.0, 0), (40.0, 1)];
        assert_eq!(label_slots(&ys, 0.0, 60.0), vec![Some(8.0), Some(34.0), None, Some(60.0)], "a change is kept over a lower grader label");
        for n in 0..40 {
            let ys: Vec<(f64, u8)> = (0..n).map(|i| (500.0 - f64::from(i % 3), u8::from(i % 2 == 0))).collect();
            let mut ys = ys;
            ys.sort_by(|a, b| a.0.total_cmp(&b.0));
            let rows: Vec<f64> = label_slots(&ys, 34.0, 540.0).into_iter().flatten().collect();
            assert!(rows.iter().all(|r| (34.0..=540.0).contains(r)), "{n}: {rows:?}");
            assert!(rows.windows(2).all(|w| w[1] - w[0] >= LABEL_ROOM - 1e-9), "{n}: {rows:?}");
        }
    }

    /// The chart keeps the check it shows across reloads: the default is fixed once chosen, a newer
    /// check that would be the default does not move it, and only a check that left the list does.
    #[test]
    fn a_reload_keeps_the_shown_check() {
        let check = |id: &str, moved: bool| PoolCheck {
            check: id.into(),
            moved,
            members: vec![Member { changed: true, ..member("A", 0.0, 0.0, 1.0, 1, true, true) }],
            ..PoolCheck::default()
        };
        let first = vec![check("c1", true), check("c2", false)];
        let shown = keep_check(&first, None);
        assert_eq!(shown.as_deref(), Some("c1"), "the default: the newest that moved and changed");
        let reloaded = vec![check("c1", true), check("c2", false), check("c3", true)];
        assert_eq!(keep_check(&reloaded, shown.as_deref()).as_deref(), Some("c1"), "a newer default does not move it");
        assert_eq!(keep_check(&reloaded, None).as_deref(), Some("c3"));
        let dropped = vec![check("c2", false), check("c3", true)];
        assert_eq!(keep_check(&dropped, Some("c1")).as_deref(), Some("c3"), "left the list: the default again");
        assert_eq!(keep_check(&[], Some("c1")), None);
    }

    /// The section reads only an answer for the selected collective: one for another (asked before a
    /// switch, or late) counts as none, so it waits (or shows the failure) instead of the other's data.
    #[test]
    fn an_answer_for_another_collective_counts_as_none() {
        let v = serde_json::json!({"collective": "team", "ranking": null, "view": {}});
        assert!(answers(&v, "team"));
        assert!(!answers(&v, "mine"));
        assert!(!answers(&serde_json::Value::Null, "team"), "no answer yet");
        assert!(!answers(&serde_json::json!({"ranking": null}), "team"), "an answer naming no collective");
        assert_eq!(Load::from(false, answers(&v, "mine"), false), Load::Waiting);
        assert_eq!(Load::from(false, answers(&v, "mine"), true), Load::Failed);
        assert_eq!(Load::from(false, answers(&v, "team"), true), Load::Got);
    }

    /// A changed lesson's dot and a not-yet one differ in fill and ring, not only in colour.
    #[test]
    fn place_dots_differ_beyond_colour() {
        let (on, off) = (place_dot(true), place_dot(false));
        assert!(on.contains("fill:var(--r-changed)") && on.contains("stroke:var(--ink)"), "{on}");
        assert!(off.contains("fill:transparent") && off.contains("stroke:var(--r-today)"), "{off}");
    }

    /// The lessons that changed the work or applied get a label: one the learned order pushed out on the
    /// left at its place today, the rest on the right at their learned place, top down; a lesson that
    /// did neither gets none, and a chart too narrow for the room gets none at all.
    #[test]
    fn the_one_check_labels_go_to_their_side_and_row() {
        let mut out = member("B", 1.0, 3.0, 80.0, 0, true, false);
        out.changed = true;
        let mut into = member("C", 2.0, 0.0, 50.0, 1, false, true);
        into.changed = true;
        let mut both = member("A", 0.0, 1.0, 100.0, 1, true, true);
        both.grade = 2;
        let c = PoolCheck { budget: 150.0, members: vec![both, out, into, member("D", 3.0, 2.0, 30.0, 2, false, false)], ..PoolCheck::default() };
        let (lines, total) = slope(&c);
        let sc = Scale { top: 34.0, bottom: 14.0, total };
        let rows = label_rows(&lines, sc, 198.0, 402.0, 600.0);
        let side: Vec<(&str, &str)> = rows.iter().map(|r| (lines[r.line].m.id.as_str(), r.anchor)).collect();
        assert_eq!(side, [("C", "start"), ("A", "start"), ("B", "end")], "D, a draw that did neither, has no label");
        let right: Vec<&LabelRow> = rows.iter().filter(|r| r.anchor == "start").collect();
        assert!(right[0].row < right[1].row && right[1].row - right[0].row >= LABEL_ROOM, "{right:?}");
        assert!(rows.iter().all(|r| r.row >= r.from && r.row <= SLOPE_H - LABEL_BELOW), "a row moves down only, inside the chart");
        let b = rows.iter().find(|r| r.anchor == "end").unwrap();
        assert_eq!((b.from, b.text_x < 198.0), (sc.mid(&lines[b.line]).0, true), "at its place today, left of today's column");
        assert!(label_rows(&lines, sc, 99.0, 201.0, 300.0).is_empty(), "no room: the tooltip names them");
    }

    /// Kinds that share a colour differ in their dash, and the legend draws each as its lines are.
    #[test]
    fn each_kind_of_line_has_its_own_look() {
        let looks: Vec<(&str, &str)> = [Kind::Into, Kind::Out, Kind::Both, Kind::Draw].iter().map(|k| (k.color(), k.dash())).collect();
        for (i, a) in looks.iter().enumerate() {
            assert!(looks[i + 1..].iter().all(|b| b != a), "{looks:?}");
        }
    }

    /// The week axis labels about six weeks and always the newest, never two too close.
    #[test]
    fn week_labels_never_crowd_the_newest() {
        let frame = |n: usize, w: f64| Frame { w, h: TIME_H, m: (36.0, 26.0, 12.0, 26.0), lo: 0.0, hi: 1.0, n };
        // 14 weeks: every third, and 12 is one week before the newest: dropped.
        let f = frame(14, 560.0);
        assert_eq!(week_labels(&f), vec![0, 3, 6, 9, 13]);
        for n in 1..60 {
            let f = frame(n, 360.0);
            let ls = week_labels(&f);
            assert_eq!(ls.last(), Some(&(n - 1)));
            assert!(ls.windows(2).all(|p| f.x(p[1]) - f.x(p[0]) >= AXIS_GAP), "{n}: {ls:?}");
        }
        assert!(week_labels(&frame(0, 560.0)).is_empty());
    }

    /// The page tells an older server (404) from a failed read, and keeps an answer once in.
    #[test]
    fn the_load_tells_an_older_server_from_a_failed_read() {
        assert_eq!(Load::from(false, false, false), Load::Waiting);
        assert_eq!(Load::from(true, false, false), Load::Old);
        assert_eq!(Load::from(false, false, true), Load::Failed);
        assert_eq!(Load::from(false, true, true), Load::Got, "a failed refetch keeps what was shown");
        assert_eq!(State::of(None, None, Load::Failed), State::Failed);
        assert!(!State::Failed.words().3.contains("update borg"), "a read error is no reason to update");
    }

    fn factor(name: &str, today: f64, learned: f64, sd: f64) -> Factor {
        Factor { name: name.into(), today, learned, sd, step: 1.0 }
    }

    /// The sentence names only factors that differ beyond their interval, largest first: a high end
    /// favoured, an ignored factor's low end favoured, a rewarded one rewarded less or no longer.
    #[test]
    fn the_factor_sentence_says_what_the_learned_order_does_differently() {
        let fs = [
            factor("ln_bm25", 0.66, -0.01, 0.12),
            factor("ln_w", 0.42, -0.91, 0.4),
            factor("ln_tokens", 0.0, -0.43, 0.1),
            factor("act", 0.0, 0.86, 0.2),
            factor("relative", 0.0, 0.42, 0.1),
            factor("ln_trust", 0.12, -0.07, 0.1),
            factor("q", 0.0, 0.05, 0.1),
        ];
        let cs = clauses(&fs);
        assert_eq!(
            cs,
            vec![
                Clause { lead: "favours ", what: "recently active lessons, short lessons and a match close to the best one".into(), tail: "" },
                Clause { lead: "no longer rewards ", what: "a high lesson weight and raw word match".into(), tail: "" },
            ]
        );
        let less = clauses(&[factor("ln_w", 0.8, 0.3, 0.1)]);
        assert_eq!(less, vec![Clause { lead: "rewards ", what: "a high lesson weight".into(), tail: " less" }]);
        assert!(clauses(&[factor("ln_w", 0.4, 0.5, 0.1)]).is_empty(), "within the interval: nothing to say");
    }

    /// The factor axis shows the multiples that fit its range, ×1 at 0.
    #[test]
    fn factor_ticks_fit_the_range() {
        let ticks = factor_ticks(std::f64::consts::LN_2 + 0.05);
        assert_eq!(ticks.iter().map(|t| t.1.as_str()).collect::<Vec<_>>(), ["×1/2", "×1", "×2"]);
        assert_eq!(ticks[1].0, 0.0);
        assert_eq!(factor_ticks(1.5).len(), 5);
    }

    /// The moved lists: the largest moves first, up where the learned place is earlier, at most
    /// `MOVES_SHOWN` each; a lesson that did not move is in neither.
    #[test]
    fn moves_rank_the_largest_shifts() {
        let place = |id: &str, today: f64, learned: f64| Place { id: id.into(), today, learned, ..Place::default() };
        let mut ls: Vec<Place> = (0..12).map(|i| place(&format!("U{i}"), 100.0 + f64::from(i), 10.0)).collect();
        ls.push(place("D", 5.0, 200.0));
        ls.push(place("S", 7.0, 7.0));
        let (up, down) = moves(&ls);
        assert_eq!(up.len(), MOVES_SHOWN);
        assert_eq!(up[0].id, "U11");
        assert_eq!(down.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(), ["D"]);
    }

    /// The Overview tile: the value per check while the learned order is in use, else the order and why.
    #[test]
    fn the_headline_names_the_value_or_the_order() {
        let learned = Ranking { learned: true, ..Ranking::default() };
        let value = OrderValue { gain: Band { mean: 0.23, lo: 0.1, hi: 0.46 }, today: 0.55, ..OrderValue::default() };
        let v = RankingView { ranking: Some(learned.clone()), value: Some(value), ..RankingView::default() };
        assert_eq!(headline(&v, Load::Got), ("+0.23/check".to_string(), "learned order against today's · 95% +0.10 to +0.46".to_string()));
        let v = RankingView { ranking: Some(learned.clone()), ..RankingView::default() };
        assert_eq!(headline(&v, Load::Got), ("learned order".to_string(), "its value shows once it has filled a list".to_string()));
        let v = RankingView { ranking: Some(learned), since_ms: Some(1.0), ..RankingView::default() };
        assert_eq!(headline(&v, Load::Got).1, "no learned check in the newest sessions to value", "learned checks, all older than the window");
        let why = "no change label to learn from yet";
        let v = RankingView { ranking: Some(Ranking { because: Some(why.into()), ..Ranking::default() }), ..RankingView::default() };
        assert_eq!(headline(&v, Load::Got), ("today's order".to_string(), why.to_string()));
        let v = RankingView {
            ranking: Some(Ranking { reverted: true, because: Some("the learned order measured worse".into()), ..Ranking::default() }),
            ..RankingView::default()
        };
        assert_eq!(headline(&v, Load::Got).1, "reverted: the learned order measured worse");
        assert_eq!(headline(&RankingView::default(), Load::Got), ("today's order".to_string(), "no model yet".to_string()));
        assert_eq!(headline(&RankingView::default(), Load::Waiting), ("…".to_string(), "loading".to_string()), "no answer yet: nothing claimed");
        assert_eq!(headline(&RankingView::default(), Load::Old).0, "–", "an older server: nothing claimed");
        assert_eq!(headline(&RankingView::default(), Load::Failed).1, "the ranking view did not load: see the server log");
    }

    /// The head's state: the pill says which order fills the lists with an icon and a word, and a
    /// revert's reason is shown as borg gives it.
    #[test]
    fn the_state_names_the_order_in_use() {
        let r = Ranking { reverted: true, because: Some("the learned order measured worse: -0.30".into()), ..Ranking::default() };
        let s = State::of(Some(&r), None, Load::Got);
        let (class, icon, label, line) = s.words();
        assert_eq!((class, icon, label), ("warn", "⚠", "Reverted to today's order"));
        assert!(line.contains("measured worse: -0.30"));
        assert_eq!(State::of(Some(&Ranking { learned: true, ..Ranking::default() }), None, Load::Got), State::Learned);
        assert_eq!(State::of(None, None, Load::Got), State::NoModel);
        assert_eq!(State::of(None, None, Load::Old), State::Old);
        // A refused model file is no "no model yet": today's order, and why, in top.rs's words.
        let why = "/s/ranking.json: version 2 (this binary reads 1)";
        let s = State::of(None, Some(why), Load::Got);
        assert_eq!(s, State::Refused(why.into()));
        let (class, icon, label, line) = s.words();
        assert_eq!((class, icon, label), ("warn", "⚠", "Today's order"));
        assert!(line.contains(&format!("the model file is refused: {why}; the next borg learn writes a new one")), "{line}");
        let v = RankingView { ranking_refused: Some(why.into()), ..RankingView::default() };
        assert_eq!(headline(&v, Load::Got), ("today's order".to_string(), "the model file is refused: the next borg learn writes a new one".to_string()));
    }

    #[test]
    fn signs_and_ticks_read_plainly() {
        assert_eq!((signed(0.226, 2), signed(-0.1, 2), signed(-0.001, 2), signed(23.4, 0)), ("+0.23".into(), "−0.10".into(), "+0.00".into(), "+23".into()));
        assert_eq!((tick_label(0.0, 0), tick_label(10.0, 0), tick_label(-5.0, 0)), ("0".into(), "+10".into(), "−5".into()));
        assert_eq!((tick_step(54.0, 6.0), tick_step(3.0, 6.0), tick_step(0.9, 6.0)), (10.0, 0.5, 0.2));
        let decimals: Vec<usize> = [10.0, 1.0, 0.5, 0.2, 0.1, 0.05, 0.02, 0.01, 0.005].iter().map(|s| tick_decimals(*s)).collect();
        assert_eq!(decimals, [0, 0, 1, 1, 1, 2, 2, 2, 3]);
        // A span of 0.3: ticks 0.05 apart, each label its own.
        let step = tick_step(0.3, 6.0);
        let labels: Vec<String> = (0..=6).map(|k| tick_label(f64::from(k) * step, tick_decimals(step))).collect();
        assert_eq!(labels, ["0", "+0.05", "+0.10", "+0.15", "+0.20", "+0.25", "+0.30"]);
        assert_eq!(place_ticks(251.0), vec![0.0, 49.0, 99.0, 149.0, 199.0, 249.0]);
        assert_eq!(place_ticks(12.0), vec![0.0, 4.0, 9.0]);
        assert_eq!(learned_runs(&[0.0, 0.0, 3.0, 5.0, 0.0, 1.0]), vec![(2, 3), (5, 5)]);
        let f = Frame { w: 200.0, h: 100.0, m: (10.0, 10.0, 0.0, 0.0), lo: 0.0, hi: 1.0, n: 5 };
        assert_eq!((f.x(0), f.x(4), f.index(105.0), f.index(-50.0), f.index(900.0)), (10.0, 190.0, 2, 0, 4));
    }
}
