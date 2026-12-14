//! Snapshot test for the demo app view.
//!
//! Replicates `app()` from `examples/demo/src/main.rs` through the
//! `lumen` facade (`lumen::material` re-exports `lumen-material`)
//! instead of shelling out to the demo binary.

use lumen::material::{app_bar, button, card, headline, ButtonVariant};
use lumen::{el, fragment, render_to_string, signal, Effect, Signal, View};

/// Faithful replica of `app()` in `examples/demo/src/main.rs`.
fn app() -> (View, Signal<i64>) {
    let count = signal(0i64);
    // Mirror the count into a string signal: the renderer binds this
    // to ONE text node (Dynamic), so a click rewrites only that node.
    let label = signal("Klicks: 0".to_string());
    let _counter_effect = Effect::new({
        let (c, l) = (count.clone(), label.clone());
        move || l.set(format!("Klicks: {}", c.get()))
    });
    // Keep the effect alive for the app's lifetime (scaffold: leak the
    // handle intentionally; a real root scope would own it).
    std::mem::forget(_counter_effect);

    let view = fragment([
        app_bar("Lumen Demo"),
        el("main")
            .attr("class", "page")
            .child(headline("Hallo von Lumen"))
            .child(card(el("p").child(label).build()))
            .child(button("Zähler erhöhen", ButtonVariant::Filled, {
                let c = count.clone();
                move || c.update(|n| *n += 1)
            }))
            .build(),
    ]);
    (view, count)
}

#[test]
fn demo_snapshot_renders_initial_html() {
    let (view, _count) = app();
    let html = render_to_string(&view);

    // Key fragments: app-bar title, counter label, filled button.
    assert!(
        html.contains(r#"<span class="md-app-bar-title">Lumen Demo</span>"#),
        "missing app-bar title in: {html}"
    );
    assert!(
        html.contains("Klicks: 0"),
        "missing counter label in: {html}"
    );
    assert!(
        html.contains(
            r#"<button type="button" class="md-btn md-btn-filled">Zähler erhöhen</button>"#
        ),
        "missing button in: {html}"
    );

    // Full snapshot of the initial render.
    assert_eq!(
        html,
        r#"<header class="md-app-bar"><span class="md-app-bar-title">Lumen Demo</span></header><main class="page"><h1 class="md-headline">Hallo von Lumen</h1><div class="md-card"><p>Klicks: 0</p></div><button type="button" class="md-btn md-btn-filled">Zähler erhöhen</button></main>"#
    );
}

#[test]
fn demo_snapshot_counter_updates_label() {
    let (view, count) = app();
    assert_eq!(count.get(), 0);

    // Same increment the demo button's on_click performs.
    count.update(|n| *n += 1);

    let html = render_to_string(&view);
    assert!(
        html.contains("Klicks: 1"),
        "missing updated label in: {html}"
    );
    assert!(!html.contains("Klicks: 0"), "stale label in: {html}");
}
