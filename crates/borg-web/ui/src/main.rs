//! The borg web page: the collective's knowledge and what it did, live. Data comes from borg-web's
//! JSON API; a server-sent event stream names the views whose files changed, and only those are
//! fetched again. Tabs follow the URL hash, so a view can be linked (`#conscience/list-order`: a tab at
//! one of its sections). A banner over the tabs says when borg itself has news: a newer release, or a
//! member on another mesh protocol (banner.rs).

mod api;
mod banner;
mod canvas;
mod charts;
mod drawer;
mod feed;
mod interior;
mod jobs;
mod model;
mod paint;
mod ring;
mod scene;
mod treemap;
mod util;
mod views;
mod volume;

use leptos::prelude::*;

use crate::banner::Banner;
use crate::drawer::Drawer;
use crate::views::{
    board::Board, conscience::Conscience, cost::Cost, cube::Cube, drones::Drones, handoffs::HandOffs, knowledge::Knowledge, learning::Learning,
    messages::Messages, overview::Overview, queen::Queen, scheduling::Scheduling, steering::Steering,
};

const TABS: [(&str, &str); 12] = [
    ("overview", "Overview"),
    ("cube", "Cube"),
    ("scheduling", "Scheduling"),
    ("knowledge", "Knowledge"),
    ("conscience", "Conscience"),
    ("learning", "Learning"),
    ("steering", "Steering"),
    ("messages", "Messages"),
    ("queen", "Queen"),
    ("cost", "Cost"),
    ("drones", "Drones"),
    ("handoffs", "Hand-offs"),
];

/// The tab the hash names and the section in it (`#conscience/list-order`), if any.
fn route() -> (String, Option<String>) {
    route_of(&location_hash().unwrap_or_default())
}

/// `route` of a hash (without its `#`): an unknown tab is the Overview, without a section.
fn route_of(h: &str) -> (String, Option<String>) {
    let (tab, section) = h.split_once('/').map_or((h, None), |(t, s)| (t, Some(s.to_string())));
    if TABS.iter().any(|(k, _)| *k == tab) { (tab.to_string(), section) } else { ("overview".into(), None) }
}

/// Scrolls the hash's section into view once the tab has rendered it.
fn show_section(section: Option<String>) {
    let Some(id) = section.filter(|s| !s.is_empty()) else { return };
    request_animation_frame(move || {
        if let Some(el) = document().get_element_by_id(&id) {
            el.scroll_into_view();
        }
    });
}

#[component]
fn App() -> impl IntoView {
    let d = api::provide();
    provide_context(Board::new());
    let (first, section) = route();
    let tab = RwSignal::new(first);
    show_section(section);
    // A new tab closes the lesson drawer.
    let _route = window_event_listener(leptos::ev::hashchange, move |_| {
        let (now, section) = route();
        // A section of the open tab only scrolls: the tab is not drawn again.
        if tab.get_untracked() != now {
            tab.set(now);
        }
        d.open.set(None);
        show_section(section);
    });
    let working = move || d.drones.with(|ds| ds.iter().filter(|x| x.state == "working").count());

    view! {
        <header class="top">
            <div class="brand">
                <svg viewBox="0 0 24 24" class="logo" aria-hidden="true">
                    <path d="M12 2 21 7v10l-9 5-9-5V7z" class="logo-cube" />
                    <path d="M12 12 21 7M12 12v10M12 12 3 7" class="logo-edge" />
                    <circle cx="12" cy="12" r="2.2" class="logo-core" />
                </svg>
                <h1>"Borg Collective"</h1>
            </div>
            <select on:change=move |e| d.collective.set(event_target_value(&e)) prop:value=move || d.collective.get()>
                {move || d.collectives.get().into_iter().map(|(n, s)| view! { <option value=n.clone()>{format!("{n} · {s}")}</option> }).collect_view()}
            </select>
            <span class="grow"></span>
            <span class="drones-now" title="drones working right now">{move || format!("{} working", working())}</span>
            <span class=move || if d.live.get() { "live on" } else { "live" } title="live updates from the store">
                <i></i>{move || if d.live.get() { "live" } else { "offline" }}
            </span>
        </header>
        <Banner />
        <nav class="tabs">
            {TABS.iter().map(|(k, label)| {
                let k = *k;
                view! { <a href=format!("#{k}") class:on=move || tab.get() == k>{*label}</a> }
            }).collect_view()}
        </nav>
        <main>
            {move || match tab.get().as_str() {
                "cube" => view! { <Cube /> }.into_any(),
                "scheduling" => view! { <Scheduling /> }.into_any(),
                "knowledge" => view! { <Knowledge /> }.into_any(),
                "conscience" => view! { <Conscience /> }.into_any(),
                "learning" => view! { <Learning /> }.into_any(),
                "steering" => view! { <Steering /> }.into_any(),
                "messages" => view! { <Messages /> }.into_any(),
                "queen" => view! { <Queen /> }.into_any(),
                "cost" => view! { <Cost /> }.into_any(),
                "drones" => view! { <Drones /> }.into_any(),
                "handoffs" => view! { <HandOffs /> }.into_any(),
                _ => view! { <Overview /> }.into_any(),
            }}
        </main>
        <Drawer />
    }
}

fn main() {
    console_error_panic_hook::set_once();
    leptos::mount::mount_to_body(App);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A hash names a tab and, after a slash, a section in it; anything else opens the Overview.
    #[test]
    fn a_hash_names_a_tab_and_a_section() {
        assert_eq!(route_of("conscience/list-order"), ("conscience".to_string(), Some("list-order".to_string())));
        assert_eq!(route_of("conscience"), ("conscience".to_string(), None));
        assert_eq!(route_of("nowhere/list-order"), ("overview".to_string(), None));
        assert_eq!(route_of(""), ("overview".to_string(), None));
    }
}
