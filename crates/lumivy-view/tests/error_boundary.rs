use lumivy_core::signal;
use lumivy_view::{error_boundary, render_to_string, view, View};
use std::fmt;

#[test]
fn plain_view_renders_content() {
    let v = error_boundary(|| view! { <p>"ok"</p> }, |e| view! { <b>{e}</b> });
    assert_eq!(render_to_string(&v), "<p>ok</p>");
}

#[test]
fn panic_is_caught_on_native() {
    let v = error_boundary(
        || -> View { panic!("kaputt") },
        |e| view! { <div class="err">{e}</div> },
    );
    assert_eq!(render_to_string(&v), r#"<div class="err">kaputt</div>"#);
}

#[test]
fn formatted_panic_message_is_passed_on() {
    let n = 3;
    let v = error_boundary(
        move || -> View { panic!("row {n} missing") },
        |e| view! { <i>{e}</i> },
    );
    assert_eq!(render_to_string(&v), "<i>row 3 missing</i>");
}

#[test]
fn panic_inside_result_closure_is_caught() {
    let v = error_boundary(
        || -> Result<View, String> { panic!("boom") },
        |e| view! { <i>{e}</i> },
    );
    assert_eq!(render_to_string(&v), "<i>boom</i>");
}

struct MyError(u16);

impl fmt::Display for MyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "status {}", self.0)
    }
}

#[test]
fn custom_display_error_goes_to_fallback() {
    let v = error_boundary(
        || -> Result<View, MyError> { Err(MyError(404)) },
        |e| view! { <p>{e}</p> },
    );
    assert_eq!(render_to_string(&v), "<p>status 404</p>");
}

#[test]
fn boundary_recovers_when_signals_change() {
    let fail = signal(true);
    let v = error_boundary(
        move || -> View {
            if fail.get() {
                panic!("down");
            }
            view! { <p>"up"</p> }
        },
        |e| view! { <p>{e}</p> },
    );
    assert_eq!(render_to_string(&v), "<p>down</p>");
    fail.set(false);
    assert_eq!(render_to_string(&v), "<p>up</p>");
    fail.set(true);
    assert_eq!(render_to_string(&v), "<p>down</p>");
}

#[test]
#[allow(deprecated)]
fn deprecated_reactive_variant_still_works() {
    let ok = signal(false);
    let v = lumivy_view::error_boundary_reactive(
        move || {
            if ok.get() {
                Ok(view! { <p>"good"</p> })
            } else {
                Err("oops".into())
            }
        },
        |e| view! { <p>{e}</p> },
    );
    assert_eq!(render_to_string(&v), "<p>oops</p>");
    ok.set(true);
    assert_eq!(render_to_string(&v), "<p>good</p>");
}
