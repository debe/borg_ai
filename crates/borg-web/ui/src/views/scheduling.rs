//! Scheduling: this machine's local jobs, whatever the collective (borg-web `/api/schedule`). What is
//! reserved and used now, what runs and waits and why, and what ran over time and by whom.
//!
//! The Cube and this tab share what they know and the loop that asks for it (board.rs). Times count on between two answers, by the server's clock, and stand still
//! while the server is gone. Everything a job brings (label, command, names) is set as text, never as HTML.

mod details;
mod now;
mod past;
mod time;

use leptos::prelude::*;

use super::board::{Board, Looks, MINUTE_MS, MOST_MS, Range, board, follow};
use crate::api::data;
use crate::jobs::groups::By;
use crate::util::DAY_MS;

const RANGES: [(f64, &str); 6] =
    [(15.0 * MINUTE_MS, "15m"), (60.0 * MINUTE_MS, "1h"), (360.0 * MINUTE_MS, "6h"), (DAY_MS, "24h"), (7.0 * DAY_MS, "7d"), (MOST_MS, "30d")];

/// The chosen range and grouping of everything below it.
fn controls(b: Board) -> impl IntoView {
    let ranges = RANGES.map(|(ms, label)| {
        let on = move || b.range.get() == Range::Last(ms);
        view! { <button class:on=on aria-pressed=move || on().to_string() on:click=move |_| b.choose(Range::Last(ms))>{label}</button> }
    });
    let groups = By::ALL.map(|(by, label)| {
        let on = move || b.by.get() == by;
        let choose = move |_| {
            b.by.set(by);
            b.pick.set(None);
        };
        view! { <button class:on=on aria-pressed=move || on().to_string() on:click=choose>{label}</button> }
    });
    let day = move || match b.range.get() {
        Range::Day(n) => Some(view! { <span class="group-count">{crate::util::long_day(n)}</span> }),
        Range::Last(_) => None,
    };
    view! {
        <div class="jb-bar">
            <div class="seg" role="group" aria-label="Period"><span class="seg-l">"last"</span>{ranges.collect_view()}</div>
            {day}
            <div class="seg" role="group" aria-label="Grouped by"><span class="seg-l">"by"</span>{groups.collect_view()}</div>
        </div>
    }
}

/// How many of a list show, with the buttons that open the rest.
fn pager(shown: RwSignal<usize>, first: usize, total: Signal<usize>, one: &'static str) -> AnyView {
    // Display: what one press adds.
    const STEP: usize = 50;
    let more = move || {
        let left = total.get().saturating_sub(shown.get());
        (left > 0).then(|| {
            let step = left.min(STEP);
            view! { <button class="more" on:click=move |_| shown.update(|n| *n += STEP)>{format!("Show {step} more ({left} left)")}</button> }
        })
    };
    let fewer =
        move || (shown.get() > first && total.get() > first).then(|| view! { <button class="more" on:click=move |_| shown.set(first)>"Show fewer"</button> });
    view! { <div class="jb-pager" role="group" aria-label=format!("More {one}s")>{more}{fewer}</div> }.into_any()
}

#[component]
pub fn Scheduling() -> impl IntoView {
    let b = board();
    follow(b, data(), Looks::Lists);
    on_cleanup(move || b.open.set(None));
    let ready = Memo::new(move |_| b.machine.with(Option::is_some));
    let stale = move || b.range.get() != b.shown.get();
    move || {
        if !ready.get() {
            let text = move || now::coded(if b.miss.get().is_some() { now::GONE } else { "Loading…" });
            return view! { <p class="empty panel" role="status">{text}</p> }.into_any();
        }
        view! {
            {now::notices(b)}
            {now::resources(b)}
            {now::live(b)}
            {controls(b)}
            <div class="stack" class:jb-stale=stale aria-busy=move || stale().to_string()>
                {time::panel(b)}
                {past::who(b)}
                {past::finished(b)}
            </div>
            {details::dialog(b)}
        }
        .into_any()
    }
}

#[cfg(test)]
mod tests {
    type Rgb = [f64; 3];

    const PAGE: &str = include_str!("../../index.html");

    fn after<'a>(text: &'a str, start: &str) -> &'a str {
        text.split_once(start).unwrap().1
    }

    /// `var(--x)` or `color-mix(in srgb, var(--x) N%, var(--y))` in a theme's variables.
    fn colour(theme: &str, value: &str) -> Rgb {
        let var = |text: &str| {
            let name = after(text, "var(").split(')').next().unwrap();
            let hex = &after(theme, &format!("{name}: #"))[..6];
            [0, 2, 4].map(|at| f64::from(u8::from_str_radix(&hex[at..at + 2], 16).unwrap()) / 255.0)
        };
        let Some((first, second)) = value.split_once('%') else { return var(value) };
        let part = first.rsplit(' ').next().unwrap().parse::<f64>().unwrap() / 100.0;
        let (a, b) = (var(first), var(second));
        [0, 1, 2].map(|i| a[i] * part + b[i] * (1.0 - part))
    }

    /// Method: the contrast ratio of WCAG 2.
    fn contrast(a: Rgb, b: Rgb) -> f64 {
        let light = |c: Rgb| {
            let [r, g, b] = c.map(|v| if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) });
            0.2126 * r + 0.7152 * g + 0.0722 * b
        };
        let (a, b) = (light(a), light(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// The small text of a state is readable (WCAG AA, 4.5:1) in both themes.
    #[test]
    fn the_states_can_be_read_in_light_and_dark() {
        let (light, dark) = PAGE.split_once("@media (prefers-color-scheme: dark)").unwrap();
        for (theme, vars) in [("light", light), ("dark", dark)] {
            for state in ["", ".run", ".wait", ".bad"] {
                let rule = after(PAGE, &format!(".jb-pill{state} {{")).split('}').next().unwrap();
                let (back, text) = (after(rule, "background: ").split(';').next().unwrap(), after(rule, "; color: ").split(';').next().unwrap());
                let ratio = contrast(colour(vars, back), colour(vars, text));
                assert!(ratio >= 4.5, "{theme} {state}: {ratio:.2}");
            }
        }
    }
}
