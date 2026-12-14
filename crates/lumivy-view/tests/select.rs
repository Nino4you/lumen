//! `<select>` value in SSR: HTML ignores `value` on `<select>`, so the
//! first matching `<option>` is rendered `selected`.

use lumivy_core::signal;
use lumivy_view::{el, for_each, render_to_string, render_to_writer, view, View};

fn both(v: &View) -> String {
    let s = render_to_string(v);
    let mut w = Vec::new();
    render_to_writer(v, &mut w).unwrap();
    assert_eq!(
        String::from_utf8(w).unwrap(),
        s,
        "writer and string SSR agree"
    );
    s
}

#[test]
fn literal_value_selects_matching_option() {
    let v = view! {
        <select value="b">
            <option value="a">"A"</option>
            <option value="b">"B"</option>
        </select>
    };
    assert_eq!(
        both(&v),
        r#"<select value="b"><option value="a">A</option><option value="b" selected>B</option></select>"#
    );
}

#[test]
fn bound_value_and_keyed_options() {
    let choice = signal("y".to_string());
    let opts = signal(vec!["x", "y", "z"]);
    let v = view! {
        <select bind:value={choice}>
            {for_each(opts, |o| *o, |o| view! { <option value={o}>{o}</option> })}
        </select>
    };
    let html = both(&v);
    assert!(
        html.contains(r#"<option value="y" selected>y</option>"#),
        "{html}"
    );
    assert_eq!(html.matches("selected").count(), 1, "{html}");
}

#[test]
fn option_without_value_matches_collapsed_text() {
    let v = view! {
        <select value="Big Apple">
            <option>"  Big   Apple "</option>
        </select>
    };
    assert_eq!(
        both(&v),
        r#"<select value="Big Apple"><option selected>  Big   Apple </option></select>"#
    );
}

#[test]
fn only_first_match_inside_optgroups() {
    let v = view! {
        <select value="b">
            <optgroup label="g1"><option value="b">"1"</option></optgroup>
            <optgroup label="g2"><option value="b">"2"</option></optgroup>
        </select>
    };
    let html = both(&v);
    assert_eq!(html.matches("selected").count(), 1, "{html}");
    assert!(
        html.contains(r#"<option value="b" selected>1</option>"#),
        "{html}"
    );
}

#[test]
fn explicit_selected_is_kept_and_not_duplicated() {
    let v = view! {
        <select value="b">
            <option value="b" selected>"B"</option>
        </select>
    };
    // A bare attribute in `view!` renders as `selected=""`; no second one.
    assert_eq!(
        both(&v),
        r#"<select value="b"><option value="b" selected="">B</option></select>"#
    );
}

#[test]
fn no_select_value_or_no_select_marks_nothing() {
    let v = view! {
        <div>
            <select><option value="a">"A"</option></select>
            <option value="a">"loose"</option>
        </div>
    };
    assert!(!both(&v).contains("selected"));
}

#[test]
fn state_does_not_leak_between_selects() {
    let v = view! {
        <div>
            <select value="zzz"><option value="a">"A"</option></select>
            <select><option value="zzz">"Z"</option></select>
        </div>
    };
    assert!(
        !both(&v).contains("selected"),
        "unmatched value must not carry over"
    );
}

#[test]
fn builder_select_value() {
    let v = el("select")
        .attr("value", "2")
        .child(el("option").attr("value", 1).child("one").build())
        .child(el("option").attr("value", 2).child("two").build())
        .build();
    assert_eq!(
        both(&v),
        r#"<select value="2"><option value="1">one</option><option value="2" selected>two</option></select>"#
    );
}
