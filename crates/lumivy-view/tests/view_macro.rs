//! Tests for the declarative `view!` macro, `DynamicText`, SSR parity,
//! and XSS escaping.

use lumivy_core::{computed, signal};
use lumivy_view::{each, render_into_buf, render_to_string, render_to_writer, view, when, View};
use std::fmt;

#[test]
fn view_macro_nested_same_tags_and_self_closing() {
    let v = view! {
        <div class="outer">
            <div class="inner">
                <input type="text" disabled />
                <br />
                <span>"hi"</span>
            </div>
        </div>
    };
    assert_eq!(
        render_to_string(&v),
        r#"<div class="outer"><div class="inner"><input type="text" disabled=""><br><span>hi</span></div></div>"#
    );
}

#[test]
fn view_macro_fragments_and_empty() {
    let empty = view! {};
    assert!(matches!(empty, View::Empty));
    assert_eq!(render_to_string(&empty), "");

    let frag = view! {
        <>
            <span>"a"</span>
            <span>"b"</span>
        </>
    };
    assert_eq!(render_to_string(&frag), "<span>a</span><span>b</span>");

    let multi_root = view! {
        <p>"one"</p>
        <p>"two"</p>
    };
    assert_eq!(render_to_string(&multi_root), "<p>one</p><p>two</p>");
}

#[test]
fn view_macro_hyphenated_attrs_keywords_and_class_merging() {
    let v = view! {
        <label for="email" aria-label="Email input" data-test-id="e1" class="a" class="b">
            "Email"
        </label>
    };
    assert_eq!(
        render_to_string(&v),
        r#"<label class="a b" for="email" aria-label="Email input" data-test-id="e1">Email</label>"#
    );
}

#[test]
fn view_macro_bound_attrs_and_bound_bool() {
    let val = signal("hello".to_string());
    let disabled = signal(true);
    let v = view! {
        <button type="button" value={val} disabled={disabled}>"Go"</button>
    };
    assert_eq!(
        render_to_string(&v),
        r#"<button type="button" value="hello" disabled>Go</button>"#
    );
    val.set("world".to_string());
    disabled.set(false);
    assert_eq!(
        render_to_string(&v),
        r#"<button type="button" value="world">Go</button>"#
    );
}

#[test]
fn view_macro_event_handlers_wired() {
    let clicked = signal(false);
    let inputted = signal(String::new());
    let submitted = signal(false);

    let v = view! {
        <form on:submit={move || submitted.set(true)}>
            <input on:input={move |s| inputted.set(s)} />
            <button on:click={move || clicked.set(true)}>"OK"</button>
        </form>
    };

    let View::Element(form) = &v else {
        panic!("expected form");
    };
    form.on_submit.as_ref().unwrap()();
    assert!(submitted.get_untracked());

    let View::Element(input) = &form.children[0] else {
        panic!("expected input");
    };
    input.on_input.as_ref().unwrap()("abc".to_string());
    assert_eq!(inputted.get_untracked(), "abc");

    let View::Element(btn) = &form.children[1] else {
        panic!("expected button");
    };
    btn.on_click.as_ref().unwrap()();
    assert!(clicked.get_untracked());
}

#[derive(Clone, PartialEq)]
struct CustomLabel(&'static str);

impl fmt::Display for CustomLabel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "custom:{}", self.0)
    }
}

#[test]
fn view_macro_autoref_conversions_and_reactive_closures() {
    let name = signal("Lumivy".to_string());
    let count = signal(7i64);
    let doubled = computed(move || count.get() * 2);
    let custom = signal(CustomLabel("<x>"));
    let custom_comp = computed(move || custom.get());
    let show = true;

    let v = view! {
        <div>
            <p>{name}</p>
            <p>{count}</p>
            <p>{doubled}</p>
            <p>{custom}</p>
            <p>{custom_comp}</p>
            <p>{move || format!("n={}", count.get())}</p>
            {when(show, || view! { <span>"yes"</span> })}
            {each(["a", "b"], |x| *x, |x| view! { <li>{x}</li> })}
        </div>
    };
    assert_eq!(
        render_to_string(&v),
        "<div><p>Lumivy</p><p>7</p><p>14</p><p>custom:&lt;x&gt;</p><p>custom:&lt;x&gt;</p><p>n=7</p><span>yes</span><li>a</li><li>b</li></div>"
    );

    count.set(10);
    assert_eq!(
        render_to_string(&v),
        "<div><p>Lumivy</p><p>10</p><p>20</p><p>custom:&lt;x&gt;</p><p>custom:&lt;x&gt;</p><p>n=10</p><span>yes</span><li>a</li><li>b</li></div>"
    );
}

#[test]
fn ssr_parity_across_string_writer_and_buf_including_escaping() {
    let dangerous = signal("<script>alert(\"x\")&'</script>".to_string());
    let n = signal(42u32);
    let v = view! {
        <div title={dangerous}>
            <span>{dangerous}</span>
            <span>{n}</span>
            <span>{move || format!("<{}>", n.get())}</span>
        </div>
    };

    let s = signal("x".to_string());
    assert!(matches!(view! { {s} }, View::Dynamic(_)));

    let s = render_to_string(&v);
    let mut writer_out = Vec::new();
    render_to_writer(&v, &mut writer_out).unwrap();
    let mut buf_out = String::new();
    render_into_buf(&v, &mut buf_out);

    assert_eq!(s.as_bytes(), writer_out.as_slice());
    assert_eq!(s, buf_out);
    assert!(!s.contains("<script>"));
    assert!(s.contains("&lt;42&gt;"));
}
