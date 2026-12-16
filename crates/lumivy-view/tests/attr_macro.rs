//! `view!` attribute expressions: autoref tiers and class merge.

use lumivy_core::{computed, signal};
use lumivy_view::{render_into_buf, render_to_string, render_to_writer, view, AttrValue, View};
use std::fmt;

fn kind(v: &View, name: &str) -> &'static str {
    let View::Element(e) = v else {
        panic!("expected element view");
    };
    let (_, value) = e
        .attrs
        .iter()
        .find(|(n, _)| n == name)
        .unwrap_or_else(|| panic!("no attribute {name}"));
    match value {
        AttrValue::Static(_) => "Static",
        AttrValue::StaticStr(_) => "StaticStr",
        AttrValue::Bound(_) => "Bound",
        AttrValue::BoundBool(_) => "BoundBool",
        AttrValue::Dynamic(_) => "Dynamic",
        AttrValue::DynamicBool(_) => "DynamicBool",
        AttrValue::StaticBool(_) => "StaticBool",
        AttrValue::Omitted => "Omitted",
        AttrValue::DynamicOption(_) => "DynamicOption",
        _ => "unknown",
    }
}

#[derive(Clone, PartialEq)]
struct Px(u32);

impl fmt::Display for Px {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}px", self.0)
    }
}

#[test]
fn user_display_types_bind_in_attributes() {
    let count = signal(3i32);
    let px = signal(Px(4));
    let cpx = computed(move || Px(px.get().0 * 2));
    let v = view! { <p a={px} b={cpx} c={move || Px(count.get() as u32)}></p> };
    assert_eq!(render_to_string(&v), r#"<p a="4px" b="8px" c="3px"></p>"#);
    assert_eq!(kind(&v, "a"), "Dynamic");
    assert_eq!(kind(&v, "b"), "Dynamic");
    assert_eq!(kind(&v, "c"), "Dynamic");
    px.set(Px(5));
    assert_eq!(render_to_string(&v), r#"<p a="5px" b="10px" c="3px"></p>"#);
}

#[test]
fn fast_paths_survive_the_wrapper() {
    let name = signal("ada".to_string());
    let on = signal(true);
    let cs = computed(move || name.get());
    let cb = computed(move || on.get());
    let v = view! { <p a={name} b={on} c={cs} d={cb} e="lit"></p> };
    assert_eq!(
        (
            kind(&v, "a"),
            kind(&v, "b"),
            kind(&v, "c"),
            kind(&v, "d"),
            kind(&v, "e"),
        ),
        ("Bound", "BoundBool", "Bound", "BoundBool", "StaticStr")
    );
}

#[test]
fn closure_kinds_in_attributes() {
    let count = signal(3i32);
    let on = signal(true);
    let v = view! { <button disabled={move || count.get() > 2} data-n={move || count.get() * 2} data-s={move || if on.get() { "y" } else { "n" }} data-l={|| 5}></button> };
    assert_eq!(
        render_to_string(&v),
        r#"<button disabled data-n="6" data-s="y" data-l="5"></button>"#
    );
    assert_eq!(kind(&v, "disabled"), "DynamicBool");
}

#[test]
fn static_values_in_attributes() {
    let owned = String::from("own");
    let v = view! { <p a={owned.as_str()} b={owned.clone()} c={7} d={1.5} e={'x'} f={None::<&str>} g={Some("de")} h={true} i={false}></p> };
    assert_eq!(
        render_to_string(&v),
        r#"<p a="own" b="own" c="7" d="1.5" e="x" g="de" h></p>"#
    );
}

#[test]
fn class_literals_merge_with_one_dynamic_class() {
    let theme = signal("dark".to_string());
    let n = signal(2);
    let v = view! { <div class="card" class={theme} class="wide"></div> };
    assert_eq!(
        render_to_string(&v),
        r#"<div class="card wide dark"></div>"#
    );
    let View::Element(e) = &v else {
        panic!("expected element view");
    };
    assert_eq!(e.attrs.len(), 1);
    assert_eq!(kind(&v, "class"), "Dynamic");
    theme.set("light".into());
    assert_eq!(
        render_to_string(&v),
        r#"<div class="card wide light"></div>"#
    );

    let v = view! { <div class="card" class={move || format!("n{}", n.get())} class:on={move || n.get() > 1}></div> };
    assert_eq!(render_to_string(&v), r#"<div class="card n2 on"></div>"#);

    let v = view! { <div class="card" class={"x"}></div> };
    assert_eq!(render_to_string(&v), r#"<div class="card x"></div>"#);

    let v = view! { <div class={theme}></div> };
    assert_eq!(kind(&v, "class"), "Bound");
    assert_eq!(render_to_string(&v), r#"<div class="light"></div>"#);
}

#[test]
fn merged_class_matches_in_all_renderers() {
    let theme = signal("dark".to_string());
    let v = view! { <div class="card" class={theme} class="wide"></div> };
    let expected = render_to_string(&v);
    assert_eq!(expected, r#"<div class="card wide dark"></div>"#);

    let mut buf = Vec::new();
    render_to_writer(&v, &mut buf).unwrap();
    assert_eq!(buf, expected.as_bytes());

    let mut out = String::new();
    render_into_buf(&v, &mut out);
    assert_eq!(out, expected);
}
