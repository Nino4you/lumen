//! Final fix round: `&String` attributes, raw-string `type` literals for
//! `bind:checked`, and builder bool-class behaviour (documented there;
//! `view!` bool classes are compile errors, see macro_diagnostics.rs).

use lumen_core::{computed, signal};
use lumen_view::{el, render_to_string, view};
use std::fmt;

#[test]
fn string_reference_attributes_in_builder_and_view() {
    let name = String::from("ada");
    let v = el("div").attr("title", &name).build();
    assert_eq!(render_to_string(&v), r#"<div title="ada"></div>"#);

    let v = view! { <div title={&name}></div> };
    assert_eq!(render_to_string(&v), r#"<div title="ada"></div>"#);
}

#[test]
fn option_string_reference_attributes() {
    let name = String::from("ada");
    let v = el("div").attr("title", Some(&name)).build();
    assert_eq!(render_to_string(&v), r#"<div title="ada"></div>"#);
    let v = el("div").attr("title", None::<&String>).build();
    assert_eq!(render_to_string(&v), "<div></div>");

    let v = view! { <div title={Some(&name)}></div> };
    assert_eq!(render_to_string(&v), r#"<div title="ada"></div>"#);
    let v = view! { <div title={None::<&String>}></div> };
    assert_eq!(render_to_string(&v), "<div></div>");
}

#[test]
fn bind_checked_accepts_raw_string_type_literals() {
    let on = signal(true);
    let v = view! { <input type=r#"checkbox"# bind:checked={on} /> };
    assert_eq!(render_to_string(&v), r#"<input type="checkbox" checked>"#);
    let v = view! { <input type=r##"checkbox"## bind:checked={on} /> };
    assert_eq!(render_to_string(&v), r#"<input type="checkbox" checked>"#);
    let v = view! { <input type=r"checkbox" bind:checked={on} /> };
    assert_eq!(render_to_string(&v), r#"<input type="checkbox" checked>"#);
    let v = view! { <input type="checkbox" bind:checked={on} /> };
    assert_eq!(render_to_string(&v), r#"<input type="checkbox" checked>"#);
}

#[derive(Clone, PartialEq)]
struct Px(u32);

impl fmt::Display for Px {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}px", self.0)
    }
}

#[test]
fn text_class_expressions_still_compile_and_merge() {
    let extra = signal(String::from("dark"));
    let px = signal(Px(3));
    let n = signal(2i32);
    let owned = String::from("owned");
    let cpx = computed(move || Px(px.get().0 + 1));

    let v = view! { <div class="base" class={extra}></div> };
    assert_eq!(render_to_string(&v), r#"<div class="base dark"></div>"#);

    let v = view! { <div class="base" class={&owned}></div> };
    assert_eq!(render_to_string(&v), r#"<div class="base owned"></div>"#);

    let v = view! { <div class={px}></div> };
    assert_eq!(render_to_string(&v), r#"<div class="3px"></div>"#);

    let v = view! { <div class={cpx}></div> };
    assert_eq!(render_to_string(&v), r#"<div class="4px"></div>"#);

    let v = view! { <div class={move || n.get().to_string()}></div> };
    assert_eq!(render_to_string(&v), r#"<div class="2"></div>"#);

    let v = view! { <div class={move || Px(n.get() as u32)}></div> };
    assert_eq!(render_to_string(&v), r#"<div class="2px"></div>"#);

    let v = view! { <div class="base" class={7}></div> };
    assert_eq!(render_to_string(&v), r#"<div class="base 7"></div>"#);
}

#[test]
fn builder_bool_class_values_contribute_no_class_text() {
    // Documented builder behaviour (kept): unlike `view!`, where a
    // bool-valued `class={..}` is a compile error, the builder merges a
    // bool class value as "no class text".
    let active = signal(false);
    let v = el("div")
        .attr("class", "base")
        .attr("class", move || active.get())
        .build();
    assert_eq!(render_to_string(&v), r#"<div class="base"></div>"#);
    active.set(true);
    assert_eq!(render_to_string(&v), r#"<div class="base"></div>"#);

    let v = el("div")
        .attr("class", "base")
        .attr("class", active)
        .build();
    assert_eq!(render_to_string(&v), r#"<div class="base"></div>"#);
}
