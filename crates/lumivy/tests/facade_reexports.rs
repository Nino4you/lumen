//! Facade re-exports: a crate depending only on `lumivy` can name `AttrOutput`
//! (to opt a `Display` type into builder attr closures) and `DynamicText`.

use lumivy::{el, render_to_string, AttrOutput, DynamicText};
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

#[test]
fn render_app_isolates_each_request_and_disposes_the_scope() {
    use lumivy::{
        current_scope, interpolate, provide_context, render_app, signal, use_context, TextPart,
    };
    use std::cell::Cell;
    use std::rc::Rc;
    let cleanups = Rc::new(Cell::new(0));
    for name in ["Ada", "Lin"] {
        let done = Rc::clone(&cleanups);
        let html = render_app(|| {
            assert!(use_context::<&str>().is_none());
            provide_context(name);
            current_scope()
                .unwrap()
                .on_cleanup(move || done.set(done.get() + 1));
            let who = signal(use_context::<&str>().unwrap().to_owned());
            interpolate([TextPart::from("Hi "), TextPart::from(who)])
        });
        assert_eq!(html, format!("Hi {name}"));
        assert!(current_scope().is_none());
    }
    assert_eq!(cleanups.get(), 2);
}
