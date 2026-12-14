#![cfg(not(target_arch = "wasm32"))]

use lumivy::{render_to_string, testing, with_ssr_scope};
use lumivy_todo_app::app;

#[test]
fn remove_all_then_add_escaped_text() {
    with_ssr_scope(|| {
        let (page, rows) = app();
        testing::click(&page, "delete-1").unwrap();
        testing::click(&page, "delete-2").unwrap();
        assert!(render_to_string(&page).contains("Keine Aufgaben offen."));
        testing::input(&page, "draft", "   ").unwrap();
        testing::submit(&page, "todos").unwrap();
        assert!(rows.with(Vec::is_empty));
        testing::input(&page, "draft", "  Rust & <HTML>  ").unwrap();
        testing::submit(&page, "todos").unwrap();
        let html = render_to_string(&page);
        assert!(html.contains("Rust &amp; &lt;HTML&gt;"));
        assert!(html.contains("Aufgaben: 1"));
        assert!(html.contains("value=\"\""));
        testing::click(&page, "delete-3").unwrap();
        assert!(rows.with(Vec::is_empty));
    });
}
