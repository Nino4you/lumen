//! `render_to_string` must escape markup-significant characters in
//! text, attribute values, and signal-bound (`Dynamic`) values, while
//! leaving other characters (including unicode) unchanged.

use lumen_core::signal;
use lumen_view::{el, render_to_string, text};

#[test]
fn escapes_script_tag_in_text() {
    let v = el("div").child(text("<script>alert(1)</script>")).build();
    let html = render_to_string(&v);
    assert_eq!(html, "<div>&lt;script&gt;alert(1)&lt;/script&gt;</div>");
    assert!(!html.contains("<script>"));
}

#[test]
fn escapes_ampersand_in_text_and_attributes() {
    let v = el("p")
        .attr("title", "fish & chips")
        .child(text("A & B &amp; C"))
        .build();
    assert_eq!(
        render_to_string(&v),
        r#"<p title="fish &amp; chips">A &amp; B &amp;amp; C</p>"#
    );

    let link = el("a").attr("href", "?a=1&b=2").child(text("x")).build();
    assert_eq!(render_to_string(&link), r#"<a href="?a=1&amp;b=2">x</a>"#);
}

#[test]
fn escapes_quotes_in_attributes() {
    let v = el("p").attr("title", "\"x\" 'y'").child(text("hi")).build();
    assert_eq!(
        render_to_string(&v),
        r#"<p title="&quot;x&quot; &#39;y&#39;">hi</p>"#
    );

    // A quote must not be able to break out of the attribute.
    let v = el("p")
        .attr("title", "\" onclick=\"alert(1)")
        .child(text("hi"))
        .build();
    let html = render_to_string(&v);
    assert_eq!(html, r#"<p title="&quot; onclick=&quot;alert(1)">hi</p>"#);
    assert!(!html.contains("\" onclick=\""));
}

#[test]
fn unicode_text_is_unchanged() {
    let v = el("p")
        .attr("title", "café — 日本語")
        .child(text("Grüße, Welt — café ✓ こんにちは"))
        .build();
    assert_eq!(
        render_to_string(&v),
        r#"<p title="café — 日本語">Grüße, Welt — café ✓ こんにちは</p>"#
    );
}

#[test]
fn dynamic_signal_values_are_escaped() {
    let s = signal("<script>&\"'".to_string());
    let v = el("p").child(s.clone()).build();
    assert_eq!(
        render_to_string(&v),
        "<p>&lt;script&gt;&amp;&quot;&#39;</p>"
    );

    // Re-rendering after a change uses (and escapes) the current value.
    s.set("a & <b>".to_string());
    assert_eq!(render_to_string(&v), "<p>a &amp; &lt;b&gt;</p>");
}

#[test]
fn bound_signal_attribute_values_are_escaped() {
    let s = signal("\"<>&".to_string());
    let v = el("div").bound_attr("title", s.clone()).build();
    assert_eq!(
        render_to_string(&v),
        r#"<div title="&quot;&lt;&gt;&amp;"></div>"#
    );

    s.set("ok".to_string());
    assert_eq!(render_to_string(&v), r#"<div title="ok"></div>"#);
}
