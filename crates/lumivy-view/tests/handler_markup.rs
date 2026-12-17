use lumivy_view::{handler, handler_on};

#[test]
fn handler_renders_explicit_state_and_event() {
    let view = handler("greet", "Welt".to_string(), lumivy_view::static_text("Hi"));
    let html = lumivy_view::render_to_string(&view);
    assert!(html.contains("data-lumivy-handler=\"greet\""), "{html}");
    assert!(html.contains("data-lumivy-event=\"click\""), "{html}");
    assert!(html.contains("data-state=\"&quot;Welt&quot;\""), "{html}");
    assert!(html.contains("style=\"display:contents\""), "{html}");

    let submit = handler_on("save", "submit", 3i64, lumivy_view::View::Empty);
    let html = lumivy_view::render_to_string(&submit);
    assert!(html.contains("data-lumivy-event=\"submit\""), "{html}");
    assert!(html.contains("data-state=\"3\""), "{html}");
}
