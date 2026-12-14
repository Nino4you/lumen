use lumivy_view::{el, fragment, render_to_string, text, when, View};

#[test]
fn when_true_yields_view() {
    let v = when(true, || text("shown"));
    assert!(v.is_some());
    let v = v.expect("when(true, ..) must yield a view");
    assert_eq!(render_to_string(&v), "shown");
}

#[test]
fn when_false_yields_none() {
    let v = when(false, || text("hidden"));
    assert!(v.is_none());
}

#[test]
fn when_false_does_not_evaluate_closure() {
    // A panicking closure proves the thunk is not run when cond is false.
    let v = when(false, || -> View { panic!("must not be evaluated") });
    assert!(v.is_none());
}

#[test]
fn child_opt_some_renders_child() {
    let v = el("div")
        .child(text("a"))
        .child_opt(Some(text("b")))
        .child(text("c"))
        .build();
    assert_eq!(render_to_string(&v), "<div>abc</div>");
}

#[test]
fn child_opt_none_renders_no_child() {
    let v = el("div")
        .child(text("a"))
        .child_opt(None::<View>)
        .child(text("c"))
        .build();
    assert_eq!(render_to_string(&v), "<div>ac</div>");
}

#[test]
fn child_opt_with_when_true_renders() {
    let show = true;
    let v = el("p").child_opt(when(show, || text("hi"))).build();
    assert_eq!(render_to_string(&v), "<p>hi</p>");
}

#[test]
fn child_opt_with_when_false_renders_nothing() {
    let show = false;
    let v = el("p")
        .child(text("a"))
        .child_opt(when(show, || text("hi")))
        .build();
    assert_eq!(render_to_string(&v), "<p>a</p>");
}

#[test]
fn empty_renders_nothing() {
    assert_eq!(render_to_string(&View::Empty), "");
}

#[test]
fn empty_as_child_renders_nothing() {
    let v = el("div")
        .child(text("a"))
        .child(View::Empty)
        .child(text("b"))
        .build();
    assert_eq!(render_to_string(&v), "<div>ab</div>");

    let v = fragment([text("x"), View::Empty, text("y")]);
    assert_eq!(render_to_string(&v), "xy");
}
