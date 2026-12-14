//! `bind_value` / `bind_checked` builders, the `__view_convert`
//! bind helpers, and the `<textarea>` `value`-as-content SSR rule.
//! Includes the `view! { bind:.. }` syntax tests.

use lumivy_core::signal;
use lumivy_view::{
    __view_convert, el, render_into_buf, render_to_string, render_to_writer, view, AttrValue,
    Element, View,
};
use std::cell::RefCell;
use std::rc::Rc;

fn elem(v: &View) -> &Element {
    let View::Element(e) = v else {
        panic!("expected element view");
    };
    e
}

#[test]
fn bind_value_renders_and_writes_back() {
    let draft = signal("Ada".to_string());
    let v = view! { <input type="text" bind:value={draft} /> };
    assert_eq!(render_to_string(&v), r#"<input type="text" value="Ada">"#);
    let e = elem(&v);
    assert_eq!(e.attrs[1].0, "value");
    assert!(matches!(e.attrs[1].1, AttrValue::Bound(_)));
    e.on_input.as_ref().expect("on_input")("Bob".to_string());
    assert_eq!(draft.get_untracked(), "Bob");
    assert_eq!(render_to_string(&v), r#"<input type="text" value="Bob">"#);
}

#[test]
fn bind_value_composes_with_on_input() {
    let draft = signal("Ada".to_string());
    let log = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&log);
    let v = view! { <input bind:value={draft} on:input={move |s| sink.borrow_mut().push((s.len(), draft.get_untracked()))} /> };
    elem(&v).on_input.as_ref().expect("on_input")("abc".to_string());
    assert_eq!(*log.borrow(), vec![(3, "abc".to_string())]);
}

#[test]
fn bind_checked_toggles_signal() {
    let done = signal(false);
    let v = view! { <input type="checkbox" bind:checked={done} /> };
    assert_eq!(render_to_string(&v), r#"<input type="checkbox">"#);
    elem(&v).on_change.as_ref().expect("on_change")("on".to_string());
    assert_eq!(render_to_string(&v), r#"<input type="checkbox" checked>"#);
    elem(&v).on_change.as_ref().expect("on_change")("on".to_string());
    assert_eq!(render_to_string(&v), r#"<input type="checkbox">"#);
}

#[test]
fn bind_checked_composes_with_on_change() {
    let done = signal(false);
    let seen = signal(false);
    let v = view! { <input type="checkbox" bind:checked={done} on:change={move |_| seen.set(done.get_untracked())} /> };
    elem(&v).on_change.as_ref().expect("on_change")("on".to_string());
    assert!(done.get_untracked());
    assert!(seen.get_untracked());
}

#[test]
fn nested_bound_inputs_stay_separate() {
    let a = signal("a".to_string());
    let b = signal("b".to_string());
    let v = view! { <label><input bind:value={a} /><span><input bind:value={b} /></span></label> };
    assert_eq!(
        render_to_string(&v),
        r#"<label><input value="a"><span><input value="b"></span></label>"#
    );
    let View::Element(label) = &v else {
        panic!("expected element view");
    };
    let View::Element(span) = &label.children[1] else {
        panic!("expected element view");
    };
    let View::Element(inner) = &span.children[0] else {
        panic!("expected element view");
    };
    inner.on_input.as_ref().expect("on_input")("z".to_string());
    assert_eq!(a.get_untracked(), "a");
    assert_eq!(b.get_untracked(), "z");
}

#[test]
fn builder_bind_value_is_order_independent() {
    // bind_value after oninput.
    let draft = signal("Ada".to_string());
    let log = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&log);
    let seen = draft;
    let v = el("input")
        .attr("type", "text")
        .oninput(move |s| sink.borrow_mut().push((s.len(), seen.get_untracked())))
        .bind_value(draft)
        .build();
    assert_eq!(render_to_string(&v), r#"<input type="text" value="Ada">"#);
    elem(&v).on_input.as_ref().expect("on_input")("Bob".to_string());
    assert_eq!(draft.get_untracked(), "Bob");
    assert_eq!(*log.borrow(), vec![(3, "Bob".to_string())]);
    assert_eq!(render_to_string(&v), r#"<input type="text" value="Bob">"#);

    // bind_value before on_input.
    let draft = signal("Ada".to_string());
    let log = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&log);
    let seen = draft;
    let v = el("input")
        .attr("type", "text")
        .bind_value(draft)
        .on_input(move |s| sink.borrow_mut().push((s.len(), seen.get_untracked())))
        .build();
    assert_eq!(render_to_string(&v), r#"<input type="text" value="Ada">"#);
    elem(&v).on_input.as_ref().expect("on_input")("Bob".to_string());
    assert_eq!(draft.get_untracked(), "Bob");
    assert_eq!(*log.borrow(), vec![(3, "Bob".to_string())]);
}

#[test]
fn builder_bind_checked() {
    let done = signal(false);
    let v = el("input")
        .attr("type", "checkbox")
        .bind_checked(done)
        .build();
    assert_eq!(render_to_string(&v), r#"<input type="checkbox">"#);
    elem(&v).on_change.as_ref().expect("on_change")("on".to_string());
    assert!(done.get_untracked());
    assert_eq!(render_to_string(&v), r#"<input type="checkbox" checked>"#);
    elem(&v).on_change.as_ref().expect("on_change")("on".to_string());
    assert!(!done.get_untracked());
    assert_eq!(render_to_string(&v), r#"<input type="checkbox">"#);
}

#[test]
fn builder_bind_checked_composes_with_on_change() {
    let done = signal(false);
    let seen = signal(false);
    let s = seen;
    let v = el("input")
        .attr("type", "checkbox")
        .bind_checked(done)
        .on_change(move |_| s.set(done.get_untracked()))
        .build();
    elem(&v).on_change.as_ref().expect("on_change")("on".to_string());
    assert!(done.get_untracked());
    assert!(seen.get_untracked());
}

#[test]
fn textarea_value_renders_as_content() {
    // Static value, then children appended after it.
    let v = el("textarea").attr("value", "x").build();
    assert_eq!(render_to_string(&v), "<textarea>\nx</textarea>");

    let v = el("textarea").attr("value", "a").child("b").build();
    assert_eq!(render_to_string(&v), "<textarea>\nab</textarea>");

    // Dynamic (closure) value.
    let n = signal(2);
    let v = el("textarea")
        .attr("rows", "3")
        .attr("value", move || format!("n{}", n.get()))
        .build();
    assert_eq!(render_to_string(&v), "<textarea rows=\"3\">\nn2</textarea>");

    // Bound signal value (the bind:value shape), escaped as text content.
    let s = signal("a<b".to_string());
    let v = el("textarea").bind_value(s).build();
    assert_eq!(render_to_string(&v), "<textarea>\na&lt;b</textarea>");
    assert!(matches!(elem(&v).attrs[0].1, AttrValue::Bound(_)));

    // The macro form renders identically (and through all renderers).
    let v = view! { <textarea bind:value={s}></textarea> };
    assert_eq!(render_to_string(&v), "<textarea>\na&lt;b</textarea>");
    let mut buf = Vec::new();
    render_to_writer(&v, &mut buf).expect("writer");
    assert_eq!(buf, render_to_string(&v).as_bytes());
    let mut sbuf = String::new();
    render_into_buf(&v, &mut sbuf);
    assert_eq!(sbuf, render_to_string(&v));

    // render_to_writer and render_into_buf agree with render_to_string.
    let expected = render_to_string(&v);
    let mut buf = Vec::new();
    render_to_writer(&v, &mut buf).expect("writer");
    assert_eq!(buf, expected.as_bytes());
    let mut sbuf = String::new();
    render_into_buf(&v, &mut sbuf);
    assert_eq!(sbuf, expected);

    // No value attribute: unchanged.
    let v = el("textarea").build();
    assert_eq!(render_to_string(&v), "<textarea></textarea>");

    // Non-textarea `value` stays an attribute.
    let v = el("input").attr("value", "x").build();
    assert_eq!(render_to_string(&v), r#"<input value="x">"#);
}

#[test]
fn bind_helpers() {
    // Identity helpers pass the signal through.
    let s = signal("Ada".to_string());
    assert_eq!(__view_convert::bind_value_signal(s).get_untracked(), "Ada");
    let b = signal(true);
    assert!(__view_convert::bind_checked_signal(b).get_untracked());

    // bind_value writes the delivered string.
    let s = signal(String::new());
    let h = __view_convert::bind_value(s);
    h("Bob".to_string());
    assert_eq!(s.get_untracked(), "Bob");

    // bind_value_with sets the signal before the user handler runs.
    let s = signal(String::new());
    let log = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&log);
    let seen = s;
    let h = __view_convert::bind_value_with(s, move |v: String| {
        sink.borrow_mut().push((v.len(), seen.get_untracked()));
    });
    h("abc".to_string());
    assert_eq!(s.get_untracked(), "abc");
    assert_eq!(*log.borrow(), vec![(3, "abc".to_string())]);

    // bind_checked toggles.
    let b = signal(false);
    let h = __view_convert::bind_checked(b);
    h("on".to_string());
    assert!(b.get_untracked());
    h("on".to_string());
    assert!(!b.get_untracked());

    // bind_checked_with toggles before the user handler runs.
    let b = signal(false);
    let seen_b = b;
    let observed = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&observed);
    let h = __view_convert::bind_checked_with(b, move |_: String| {
        sink.borrow_mut().push(seen_b.get_untracked());
    });
    h("on".to_string());
    assert!(b.get_untracked());
    assert_eq!(*observed.borrow(), vec![true]);
}

#[test]
fn builder_bind_replaces_existing_value_and_checked() {
    let draft = signal("Ada".to_string());
    let v = el("input").attr("value", "x").bind_value(draft).build();
    assert_eq!(render_to_string(&v), r#"<input value="Ada">"#);

    let done = signal(false);
    let v = el("input")
        .attr("type", "checkbox")
        .attr("checked", true)
        .bind_checked(done)
        .build();
    assert_eq!(render_to_string(&v), r#"<input type="checkbox">"#);
}

#[test]
fn bind_checked_follows_event_checked_state() {
    // Signal and DOM out of sync (e.g. after `form.reset()`): the event's
    // real `checked` wins instead of a blind toggle.
    let b = signal(true);
    let h = __view_convert::bind_checked(b);
    __view_convert::with_event_checked(Some(true), || h("on".to_string()));
    assert!(b.get_untracked());
    __view_convert::with_event_checked(Some(false), || h("on".to_string()));
    assert!(!b.get_untracked());

    // The user handler sees the synced value.
    let b = signal(false);
    let seen = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&seen);
    let h = __view_convert::bind_checked_with(b, move |_: String| {
        sink.borrow_mut().push(b.get_untracked());
    });
    __view_convert::with_event_checked(Some(false), || h("on".to_string()));
    assert_eq!(*seen.borrow(), vec![false]);

    // State is scoped to the call: outside it, toggling applies again.
    let h = __view_convert::bind_checked(b);
    h("on".to_string());
    assert!(b.get_untracked());
}
