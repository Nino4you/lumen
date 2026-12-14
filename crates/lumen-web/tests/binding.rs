#![cfg(not(target_arch = "wasm32"))]

//! Native renderer contract for signal bindings.
//!
//! On wasm32 `mount` builds DOM nodes once, then one effect per
//! `Dynamic` text node / `Bound` attribute updates just that node.
//! On native there is no DOM: `mount` discards its string render and
//! `render_to_string` is the snapshot callers/tests get instead.
//! So the contract tested here is temporal: after `Signal::set`,
//! calling `render_to_string` again must show the new value in every
//! `Dynamic` text node and `Bound` attribute, while static text and
//! attributes render exactly as before.

use lumen_core::signal;
use lumen_view::{el, render_to_string};

#[test]
fn dynamic_text_reflects_each_signal_change_on_rerender() {
    let label = signal("one".to_string());
    let v = el("p").child(label.clone()).build();
    assert_eq!(render_to_string(&v), "<p>one</p>");

    label.set("two".to_string());
    assert_eq!(render_to_string(&v), "<p>two</p>");

    label.update(|s| s.push('!'));
    assert_eq!(render_to_string(&v), "<p>two!</p>");

    label.set(String::new());
    assert_eq!(render_to_string(&v), "<p></p>");

    label.set("three".to_string());
    assert_eq!(render_to_string(&v), "<p>three</p>");
}

#[test]
fn bound_attribute_reflects_each_signal_change_on_rerender() {
    let title = signal("first".to_string());
    let v = el("div")
        .bound_attr("title", title.clone())
        .child("body")
        .build();
    assert_eq!(render_to_string(&v), r#"<div title="first">body</div>"#);

    title.set("second".to_string());
    assert_eq!(render_to_string(&v), r#"<div title="second">body</div>"#);

    title.set(String::new());
    assert_eq!(render_to_string(&v), r#"<div title="">body</div>"#);

    title.set("third".to_string());
    assert_eq!(render_to_string(&v), r#"<div title="third">body</div>"#);
}

#[test]
fn one_signal_can_drive_dynamic_text_and_bound_attribute_together() {
    let value = signal("a".to_string());
    let v = el("span")
        .bound_attr("data-value", value.clone())
        .child(value.clone())
        .build();
    assert_eq!(render_to_string(&v), r#"<span data-value="a">a</span>"#);

    // A single set is visible in both bindings on the next render.
    value.set("b".to_string());
    assert_eq!(render_to_string(&v), r#"<span data-value="b">b</span>"#);
}

#[test]
fn dynamic_and_bound_changes_leave_each_other_and_static_parts_alone() {
    let text_sig = signal("hello".to_string());
    let title_sig = signal("greeting".to_string());
    let v = el("p")
        .class("msg")
        .bound_attr("title", title_sig.clone())
        .child("status: ")
        .child(text_sig.clone())
        .build();
    assert_eq!(
        render_to_string(&v),
        r#"<p class="msg" title="greeting">status: hello</p>"#
    );

    // Only the dynamic text changes.
    text_sig.set("bye".to_string());
    assert_eq!(
        render_to_string(&v),
        r#"<p class="msg" title="greeting">status: bye</p>"#
    );

    // Only the bound attribute changes.
    title_sig.set("farewell".to_string());
    assert_eq!(
        render_to_string(&v),
        r#"<p class="msg" title="farewell">status: bye</p>"#
    );
}

#[test]
fn bound_value_on_void_element_reflects_signal_changes() {
    let value = signal("x".to_string());
    let v = el("input")
        .attr("type", "text")
        .bound_attr("value", value.clone())
        .build();
    assert_eq!(render_to_string(&v), r#"<input type="text" value="x">"#);

    value.set("y".to_string());
    assert_eq!(render_to_string(&v), r#"<input type="text" value="y">"#);

    value.set(String::new());
    assert_eq!(render_to_string(&v), r#"<input type="text" value="">"#);
}

#[test]
fn changed_dynamic_and_bound_values_are_escaped_on_rerender() {
    let text_sig = signal("plain".to_string());
    let title_sig = signal("plain".to_string());
    let v = el("p")
        .bound_attr("title", title_sig.clone())
        .child(text_sig.clone())
        .build();
    assert_eq!(render_to_string(&v), r#"<p title="plain">plain</p>"#);

    text_sig.set("<b>&".to_string());
    title_sig.set("\"x\"".to_string());
    assert_eq!(
        render_to_string(&v),
        r#"<p title="&quot;x&quot;">&lt;b&gt;&amp;</p>"#
    );

    text_sig.set("ok".to_string());
    title_sig.set("ok".to_string());
    assert_eq!(render_to_string(&v), r#"<p title="ok">ok</p>"#);
}

#[test]
fn native_mount_does_not_freeze_later_string_renders() {
    // Native mount falls back to a throwaway string render; it must
    // not capture values. Later signals still show on re-render.
    let value = signal("before".to_string());
    let v = el("p")
        .bound_attr("title", value.clone())
        .child(value.clone())
        .build();
    let _mount = lumen_web::mount(&v, "#app");
    assert_eq!(render_to_string(&v), r#"<p title="before">before</p>"#);

    value.set("after".to_string());
    assert_eq!(render_to_string(&v), r#"<p title="after">after</p>"#);

    let _remount = lumen_web::mount(&v, "#app");
    assert_eq!(render_to_string(&v), r#"<p title="after">after</p>"#);
}
