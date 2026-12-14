//! `render_to_writer`: streamed output must be byte-identical to
//! `render_to_string`, append to the writer, flush once on success,
//! and stop at the first writer error.

use lumen_core::signal;
use lumen_view::{el, fragment, render_to_string, render_to_writer, text, View};
use std::io::{self, Write};

fn to_vec(view: &View) -> Vec<u8> {
    let mut buf = Vec::new();
    render_to_writer(view, &mut buf).unwrap();
    buf
}

fn assert_identical(view: &View) {
    let expected = render_to_string(view);
    assert_eq!(to_vec(view), expected.as_bytes());
}

#[test]
fn byte_identical_simple_and_escaped() {
    assert_identical(
        &el("button")
            .class("md-btn")
            .attr("title", "\"x\" & 'y'")
            .child(text("<script>alert(1)</script>"))
            .build(),
    );
    assert_identical(&el("p").child(text("café — 日本語 ✓")).build());
    assert_identical(&text("a & <b>"));
    assert_identical(&View::Empty);
}

#[test]
fn byte_identical_void_fragment_and_nested() {
    assert_identical(
        &el("div")
            .child(el("input").attr("type", "text").build())
            .child(el("br").build())
            .child(el("span").child("in").build())
            .build(),
    );
    assert_identical(&fragment([
        text("a"),
        el("b").child("c").build(),
        View::Empty,
        el("hr").build(),
    ]));
    // Children of void elements are not rendered by either path.
    assert_identical(&el("img").attr("src", "x.png").child("ignored").build());
}

#[test]
fn byte_identical_dynamic_and_bound_current_values() {
    let name = signal("Welt".to_string());
    let title = signal("a & b".to_string());
    let v = el("p")
        .bound_attr("title", title.clone())
        .child(text("Hallo "))
        .child(name.clone())
        .build();
    assert_identical(&v);
    assert_eq!(
        String::from_utf8(to_vec(&v)).unwrap(),
        r#"<p title="a &amp; b">Hallo Welt</p>"#
    );

    name.set("<b>".to_string());
    title.set("\"q\"".to_string());
    assert_identical(&v);
    assert_eq!(
        String::from_utf8(to_vec(&v)).unwrap(),
        r#"<p title="&quot;q&quot;">Hallo &lt;b&gt;</p>"#
    );
}

#[test]
fn byte_identical_bound_bool_true_and_false() {
    let disabled = signal(true);
    let hidden = signal(false);
    let v = el("button")
        .bound_bool_attr("disabled", disabled.clone())
        .bound_bool_attr("hidden", hidden.clone())
        .child("OK")
        .build();
    assert_identical(&v);
    disabled.set(false);
    hidden.set(true);
    assert_identical(&v);
    assert_eq!(
        String::from_utf8(to_vec(&v)).unwrap(),
        "<button hidden>OK</button>"
    );
}

#[test]
fn appends_without_truncating_existing_content() {
    let v = el("p").child("hi").build();
    let mut buf = b"<html><body>".to_vec();
    render_to_writer(&v, &mut buf).unwrap();
    assert_eq!(String::from_utf8(buf).unwrap(), "<html><body><p>hi</p>");
}

#[test]
fn works_with_cursor_writer() {
    let v = el("p").child("hi").build();
    let mut cur = io::Cursor::new(Vec::new());
    render_to_writer(&v, &mut cur).unwrap();
    assert_eq!(cur.into_inner(), b"<p>hi</p>".to_vec());
}

/// Writer that accepts everything and counts flushes.
#[derive(Default)]
struct CountingWriter {
    buf: Vec<u8>,
    flushes: usize,
    writes: usize,
}

impl Write for CountingWriter {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.writes += 1;
        self.buf.extend_from_slice(data);
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        self.flushes += 1;
        Ok(())
    }
}

#[test]
fn flushes_once_at_end_on_success() {
    let v = fragment([el("p").child("a").build(), el("p").child("b").build()]);
    let mut w = CountingWriter::default();
    render_to_writer(&v, &mut w).unwrap();
    assert_eq!(w.flushes, 1);
    assert_eq!(w.buf, b"<p>a</p><p>b</p>".to_vec());
    assert!(w.writes > 0);
}

/// Writer that fails on the very first write and records attempts.
#[derive(Default)]
struct FailingWriter {
    attempts: usize,
}

impl Write for FailingWriter {
    fn write(&mut self, _data: &[u8]) -> io::Result<usize> {
        self.attempts += 1;
        Err(io::Error::new(io::ErrorKind::BrokenPipe, "nope"))
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn first_error_aborts_walk_and_is_returned() {
    let v = el("div")
        .child(el("p").child("one").build())
        .child(el("p").child("two").build())
        .build();
    let mut w = FailingWriter::default();
    let err = render_to_writer(&v, &mut w).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::BrokenPipe);
    // Stopped at the first failing piece; nothing further attempted.
    assert_eq!(w.attempts, 1);
}

#[test]
fn render_to_string_presizes_buffer() {
    // P1: capacity matches the exact estimate for static, dynamic,
    // bound and bound-bool parts combined.
    let dyn_text = signal("Welt".to_string());
    let v = el("p")
        .attr("title", "a & b")
        .bound_bool_attr("hidden", signal(false))
        .child(text("Hallo "))
        .child(dyn_text)
        .build();
    let s = render_to_string(&v);
    assert_eq!(s, r#"<p title="a &amp; b">Hallo Welt</p>"#);
    assert_eq!(s.capacity(), s.len());

    let bare = el("input")
        .bound_bool_attr("disabled", signal(true))
        .build();
    let s = render_to_string(&bare);
    assert_eq!(s, "<input disabled>");
    assert_eq!(s.capacity(), s.len());
}
