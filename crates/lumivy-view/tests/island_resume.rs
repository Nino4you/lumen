//! Server-rendered island state markers.

use lumivy_core::{resumable_signal, signal};
use lumivy_view::{island, render_to_string, view, View};

fn counter(start: i64) -> View {
    let n = resumable_signal(start);
    view! { <button on:click={move || n.update(|v| *v += 1)}>{n}</button> }
}

fn plain(start: i64) -> View {
    let n = signal(start);
    view! { <span>{n}</span> }
}

#[test]
fn resumable_island_emits_data_state() {
    let page = view! { <main>{island("counter", 5i64, counter)}</main> };
    let html = render_to_string(&page);
    assert!(
        html.contains(r#"data-island="counter" data-props="5" data-state="[&quot;5&quot;]""#),
        "{html}"
    );
    assert!(html.contains("<lumivy-island"), "{html}");
}

#[test]
fn plain_island_keeps_marker_without_state() {
    let page = view! { <main>{island("plain", 5i64, plain)}</main> };
    let html = render_to_string(&page);
    assert!(!html.contains("data-state"), "{html}");
}
