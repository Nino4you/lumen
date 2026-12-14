//! `render_to_string` must escape markup-significant characters in
//! text, attribute values, and signal-bound (`Dynamic`) values, while
//! leaving other characters (including unicode) unchanged.

use lumivy_core::signal;
use lumivy_view::{el, render_to_string, text};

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
    let v = el("p").child(s).build();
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
    let v = el("div").bound_attr("title", s).build();
    assert_eq!(
        render_to_string(&v),
        r#"<div title="&quot;&lt;&gt;&amp;"></div>"#
    );

    s.set("ok".to_string());
    assert_eq!(render_to_string(&v), r#"<div title="ok"></div>"#);
}

#[test]
fn simd_swar_escaping_at_all_offsets_and_stack_spill_parity() {
    use lumivy_view::{fragment, render_to_writer};

    for len in 0..=64 {
        let base = "a".repeat(len);
        let v = el("p").child(text(base.clone())).build();
        assert_eq!(render_to_string(&v), format!("<p>{base}</p>"));
    }

    for pos in 0..32 {
        for (ch, ent) in [
            ('&', "&amp;"),
            ('<', "&lt;"),
            ('>', "&gt;"),
            ('"', "&quot;"),
            ('\'', "&#39;"),
        ] {
            let mut s = "x".repeat(40);
            s.replace_range(pos..pos + 1, &ch.to_string());
            let mut expected = "x".repeat(40);
            expected.replace_range(pos..pos + 1, ent);
            let v = el("span").child(text(s)).build();
            assert_eq!(render_to_string(&v), format!("<span>{expected}</span>"));
        }
    }

    // Multibyte UTF-8 combined with HTML specials across 16-byte SIMD boundaries.
    let utf8 = "äöüß_日本語_𝄞_0123456789_<tag>&\"'";
    let v_utf8 = el("div").attr("data-x", utf8).child(text(utf8)).build();
    let mut streamed = Vec::new();
    render_to_writer(&v_utf8, &mut streamed).unwrap();
    assert_eq!(render_to_string(&v_utf8).as_bytes(), streamed.as_slice());

    // Exceed 8 KiB stack SSR buffer to verify stack-to-heap spill matches render_to_writer.
    let large = fragment((0..300).map(|i| {
        el("li")
            .attr("data-i", i.to_string())
            .child(text(format!("item-{i} <ok> & café")))
            .build()
    }));
    let rendered = render_to_string(&large);
    assert!(rendered.len() > 8192);
    let mut writer_buf = Vec::new();
    render_to_writer(&large, &mut writer_buf).unwrap();
    assert_eq!(rendered.as_bytes(), writer_buf.as_slice());
}
