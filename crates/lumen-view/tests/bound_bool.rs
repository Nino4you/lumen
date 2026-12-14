//! `AttrValue::BoundBool`: SSR renders the bare attribute name when
//! the signal is `true` and omits it when `false` — never a
//! `"true"`/`"false"` value (HTML boolean attrs are presence-based).

use lumen_core::signal;
use lumen_view::{el, render_to_string, AttrValue};

#[test]
fn true_renders_bare_name_false_omits() {
    let on = signal(true);
    let v = el("button")
        .attr("type", "button")
        .bound_bool_attr("disabled", on.clone())
        .child("OK")
        .build();
    assert_eq!(
        render_to_string(&v),
        r#"<button type="button" disabled>OK</button>"#
    );

    let off = signal(false);
    let v = el("button")
        .attr("type", "button")
        .bound_bool_attr("disabled", off.clone())
        .child("OK")
        .build();
    assert_eq!(render_to_string(&v), r#"<button type="button">OK</button>"#);
}

#[test]
fn toggling_signal_between_renders() {
    let disabled = signal(false);
    let v = el("input")
        .attr("type", "text")
        .bound_bool_attr("disabled", disabled.clone())
        .bound_bool_attr("readonly", signal(true))
        .build();
    // False one omitted (no double space), true one of the other kept.
    assert_eq!(render_to_string(&v), r#"<input type="text" readonly>"#);

    disabled.set(true);
    assert_eq!(
        render_to_string(&v),
        r#"<input type="text" disabled readonly>"#
    );

    disabled.set(false);
    assert_eq!(render_to_string(&v), r#"<input type="text" readonly>"#);
}

#[test]
fn never_renders_a_value() {
    for value in [true, false] {
        let v = el("button")
            .bound_bool_attr("disabled", signal(value))
            .child("x")
            .build();
        let html = render_to_string(&v);
        assert!(!html.contains("disabled="), "got: {html}");
        assert!(!html.contains("true"), "got: {html}");
        assert!(!html.contains("false"), "got: {html}");
    }
}

#[test]
fn works_for_other_boolean_names_and_direct_variant() {
    let checked = signal(true);
    let v = el("input")
        .attr("checked", AttrValue::BoundBool(checked))
        .build();
    assert_eq!(render_to_string(&v), "<input checked>");

    // `From<Signal<bool>>` goes through `.attr(...)` the same way.
    let hidden = signal(false);
    let v = el("div").attr("hidden", hidden.clone()).child("hi").build();
    assert_eq!(render_to_string(&v), "<div>hi</div>");
    hidden.set(true);
    assert_eq!(render_to_string(&v), "<div hidden>hi</div>");

    let open = signal(true);
    let v = el("details")
        .bound_bool_attr("open", open)
        .child("x")
        .build();
    assert_eq!(render_to_string(&v), "<details open>x</details>");
}

#[test]
fn independent_signals_and_surrounding_attrs_unaffected() {
    let a = signal(true);
    let b = signal(false);
    let label = signal("hi".to_string());
    let v = el("button")
        .bound_bool_attr("disabled", a.clone())
        .attr("title", "a & b")
        .bound_bool_attr("hidden", b.clone())
        .bound_attr("data-label", label.clone())
        .child("go")
        .build();
    assert_eq!(
        render_to_string(&v),
        r#"<button disabled title="a &amp; b" data-label="hi">go</button>"#
    );

    a.set(false);
    b.set(true);
    label.set("\"x\"".to_string());
    assert_eq!(
        render_to_string(&v),
        r#"<button title="a &amp; b" hidden data-label="&quot;x&quot;">go</button>"#
    );
}

#[test]
fn void_element_with_bound_bool() {
    let v = el("input")
        .bound_bool_attr("disabled", signal(true))
        .build();
    assert_eq!(render_to_string(&v), "<input disabled>");

    let v = el("br").bound_bool_attr("hidden", signal(false)).build();
    assert_eq!(render_to_string(&v), "<br>");
}
