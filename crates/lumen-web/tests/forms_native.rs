#![cfg(not(target_arch = "wasm32"))]

//! Native forms contract via `lumen-material` components: the
//! `input` handler extracted from the built `View` tree writes back
//! into the bound signal, and a re-render shows the new value.

use lumen_core::signal;
use lumen_material::{bound_text_field, submit_button, ButtonVariant};
use lumen_view::{render_to_string, Element, View};

fn find_input(view: &View) -> &Element {
    find_input_opt(view).expect("input element in view tree")
}

fn find_input_opt(view: &View) -> Option<&Element> {
    match view {
        View::Element(e) if e.tag == "input" => Some(e),
        View::Element(e) => e.children.iter().find_map(find_input_opt),
        View::Fragment(cs) => cs.iter().find_map(find_input_opt),
        _ => None,
    }
}

#[test]
fn bound_text_field_on_input_updates_signal_and_rerender() {
    let value = signal("Ada".to_string());
    let v = bound_text_field("Name", value.clone());
    assert!(render_to_string(&v).contains(r#"value="Ada""#));

    let handler = find_input(&v).on_input.as_ref().expect("on_input wired");
    handler("Bob".to_string());

    assert_eq!(value.get_untracked(), "Bob");
    let html = render_to_string(&v);
    assert!(html.contains(r#"value="Bob""#), "got: {html}");
}

#[test]
fn submit_button_renders_type_submit() {
    let v = submit_button("Speichern", ButtonVariant::Filled, || {});
    let html = render_to_string(&v);
    assert!(html.contains(r#"type="submit""#), "got: {html}");
}
