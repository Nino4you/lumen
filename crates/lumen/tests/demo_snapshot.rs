//! Snapshot test for the demo app view.

use lumen::{render_to_string, signal, view, Signal, View};

fn app() -> (View, Signal<i64>) {
    let count = signal(0i64);

    let view = view! {
        <header><span>"Lumen Demo"</span></header>
        <main class="page">
            <h1>"Hallo von Lumen"</h1>
            <div class="card">
                <p>{move || format!("Klicks: {}", count.get())}</p>
            </div>
            <button type="button" on:click={move || count.update(|n| *n += 1)}>
                "Zähler erhöhen"
            </button>
        </main>
    };
    (view, count)
}

#[test]
fn demo_snapshot_renders_initial_html() {
    let (view, _count) = app();
    let html = render_to_string(&view);

    assert!(
        html.contains(r#"<header><span>Lumen Demo</span></header>"#),
        "missing app-bar title in: {html}"
    );
    assert!(
        html.contains("Klicks: 0"),
        "missing counter label in: {html}"
    );
    assert!(
        html.contains(r#"<button type="button">Zähler erhöhen</button>"#),
        "missing button in: {html}"
    );

    assert_eq!(
        html,
        r#"<header><span>Lumen Demo</span></header><main class="page"><h1>Hallo von Lumen</h1><div class="card"><p>Klicks: 0</p></div><button type="button">Zähler erhöhen</button></main>"#
    );
}

#[test]
fn demo_snapshot_counter_updates_label() {
    let (view, count) = app();
    assert_eq!(count.get(), 0);

    count.update(|n| *n += 1);

    let html = render_to_string(&view);
    assert!(
        html.contains("Klicks: 1"),
        "missing updated label in: {html}"
    );
    assert!(!html.contains("Klicks: 0"), "stale label in: {html}");
}
