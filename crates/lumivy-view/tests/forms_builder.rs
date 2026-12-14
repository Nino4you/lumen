use lumivy_view::{el, render_to_string, View};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

#[test]
fn oninput_handler_is_stored_and_delivers_string() {
    let received = Rc::new(RefCell::new(None::<String>));
    let sink = Rc::clone(&received);
    let v = el("input")
        .attr("type", "text")
        .oninput(move |value| *sink.borrow_mut() = Some(value))
        .build();
    let View::Element(element) = &v else {
        panic!("expected element view");
    };
    let handler = element
        .on_input
        .as_ref()
        .expect("oninput should store a handler");
    handler("hello".to_string());
    assert_eq!(*received.borrow(), Some("hello".to_string()));
}

#[test]
fn onsubmit_handler_is_stored_and_callable() {
    let calls = Rc::new(Cell::new(0usize));
    let counter = Rc::clone(&calls);
    let v = el("form")
        .onsubmit(move || counter.set(counter.get() + 1))
        .build();
    let View::Element(element) = &v else {
        panic!("expected element view");
    };
    let handler = element
        .on_submit
        .as_ref()
        .expect("onsubmit should store a handler");
    handler();
    handler();
    assert_eq!(calls.get(), 2);
}

#[test]
fn handlers_default_to_none() {
    let v = el("input").attr("type", "text").build();
    let View::Element(element) = &v else {
        panic!("expected element view");
    };
    assert!(element.on_input.is_none());
    assert!(element.on_submit.is_none());
}

#[test]
fn handlers_do_not_affect_ssr_output() {
    let with_handlers = el("form")
        .onsubmit(|| {})
        .child(
            el("input")
                .attr("type", "text")
                .attr("value", "hi")
                .oninput(|_| {})
                .build(),
        )
        .build();
    let without_handlers = el("form")
        .child(el("input").attr("type", "text").attr("value", "hi").build())
        .build();
    assert_eq!(
        render_to_string(&with_handlers),
        render_to_string(&without_handlers)
    );
    assert_eq!(
        render_to_string(&with_handlers),
        r#"<form><input type="text" value="hi"></form>"#
    );
}
