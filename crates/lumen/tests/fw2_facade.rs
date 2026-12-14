//! Facade re-exports promised by the view-polish spec: a crate depending
//! only on `lumen` can name `AttrOutput` (to opt a `Display` type into
//! builder attr closures) and `DynamicText`.

use lumen::{el, render_to_string, AttrOutput, DynamicText};
use std::fmt;

struct Widget(u32);

impl fmt::Display for Widget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "W{}", self.0)
    }
}

impl AttrOutput for Widget {}

#[test]
fn facade_reexports_attr_output_and_dynamic_text() {
    let _none: Option<DynamicText> = None;
    let v = el("div").attr("title", move || Widget(3)).build();
    assert_eq!(render_to_string(&v), r#"<div title="W3"></div>"#);
}

#[test]
fn facade_string_reference_attribute() {
    let name = String::from("ada");
    let v = el("div").attr("title", &name).build();
    assert_eq!(render_to_string(&v), r#"<div title="ada"></div>"#);
}
