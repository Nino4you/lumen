use lumivy::render_to_string;
use lumivy_demo::app;

#[test]
fn demo_snapshot_renders_initial_html() {
    let (view, _count) = app();
    let html = render_to_string(&view);

    assert!(
        html.contains(r#"<header><span>Lumivy Demo</span></header>"#),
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
        r#"<header><span>Lumivy Demo</span></header><main class="page"><h1>Hallo von Lumivy</h1><div class="card"><p>Klicks: 0</p></div><button type="button">Zähler erhöhen</button></main>"#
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
