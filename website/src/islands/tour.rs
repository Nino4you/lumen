//! Tabs with the four code snippets on the start page.

use super::Props;
use crate::highlight::code_block;
use crate::platform;
use lumivy::{fragment, signal, view, Signal, View};

const SNIPPETS: [&str; 4] = [
    include_str!("../snippets/counter.rs"),
    include_str!("../snippets/list.rs"),
    include_str!("../snippets/form.rs"),
    include_str!("../snippets/routing.rs"),
];

fn select(active: Signal<usize>, i: usize) {
    active.set(i);
    platform::focus_id(&format!("tour-tab-{i}"));
}

pub fn tour(props: &Props) -> View {
    let t = props.lang.text();
    let active = signal(0usize);
    let n = SNIPPETS.len();

    let tabs = fragment(t.tour_tabs.iter().enumerate().map(|(i, (label, _))| {
        let on_key = move |key: String| {
            let to = match key.as_str() {
                "ArrowRight" => (i + 1) % n,
                "ArrowLeft" => (i + n - 1) % n,
                "Home" => 0,
                "End" => n - 1,
                _ => return,
            };
            if let Some(ev) = lumivy::current_event() {
                ev.prevent_default();
            }
            select(active, to);
        };
        view! {
            <button type="button" role="tab" id={format!("tour-tab-{i}")} aria-controls={format!("tour-panel-{i}")}
                aria-selected={move || if active.get() == i { "true" } else { "false" }}
                tabindex={move || if active.get() == i { "0" } else { "-1" }}
                on:click={move || active.set(i)} on:keydown={on_key}>
                {*label}
            </button>
        }
    }));

    let panels = fragment(t.tour_tabs.iter().enumerate().map(|(i, (_, desc))| {
        let code = SNIPPETS[i].replace("\r\n", "\n");
        view! {
            <div class="tour-panel" role="tabpanel" id={format!("tour-panel-{i}")} aria-labelledby={format!("tour-tab-{i}")}
                hidden={move || active.get() != i}>
                <p class="tour-desc">{*desc}</p>
                {code_block("rust", code.trim_end(), t.copy)}
            </div>
        }
    }));

    view! {
        <div class="tour">
            <div class="tour-tabs" role="tablist" aria-label={t.tour_title}>{tabs}</div>
            {panels}
        </div>
    }
}
