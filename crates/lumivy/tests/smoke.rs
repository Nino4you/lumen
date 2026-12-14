//! End-to-end smoke test through the `lumivy` facade only.

use lumivy::router::Route;
use lumivy::{el, render_to_string, signal, text};

#[test]
fn smoke_page_renders_expected_html() {
    let greeting = signal("Hallo Welt".to_string());
    let count = signal("0".to_string());

    let route = Route::new("/users/:id");
    let params = route.match_path("/users/42").expect("route matches");
    let user_id = params["id"].clone();
    assert!(route.match_path("/users").is_none());

    let page = el("main")
        .class("page")
        .child(el("h1").child(text("Lumivy Smoke")).build())
        .child(el("p").child(text("User: ")).child(text(user_id)).build())
        .child(el("p").child(greeting).build())
        .child(el("p").class("count").child(count).build())
        .child(
            el("button")
                .attr("type", "button")
                .on_click(|| {})
                .child("Speichern")
                .build(),
        )
        .build();

    assert_eq!(
        render_to_string(&page),
        r#"<main class="page"><h1>Lumivy Smoke</h1><p>User: 42</p><p>Hallo Welt</p><p class="count">0</p><button type="button">Speichern</button></main>"#
    );

    // Same view tree reflects current signal values on re-render.
    count.set("1".to_string());
    assert_eq!(
        render_to_string(&page),
        r#"<main class="page"><h1>Lumivy Smoke</h1><p>User: 42</p><p>Hallo Welt</p><p class="count">1</p><button type="button">Speichern</button></main>"#
    );
}
