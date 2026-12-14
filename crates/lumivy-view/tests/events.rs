//! Generic `on:<event>` handlers, the `Event` type and `current_event()`.

use lumivy_core::signal;
use lumivy_view::{
    current_event, el, event::with_current_event, render_to_string, view, Element, Event,
    EventSource, View,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

#[derive(Default)]
struct Fake {
    key: &'static str,
    ctrl: bool,
    data: RefCell<Option<String>>,
    prevented: Cell<bool>,
}

impl EventSource for Fake {
    fn key(&self) -> Option<String> {
        Some(self.key.to_string())
    }
    fn ctrl_key(&self) -> bool {
        self.ctrl
    }
    fn data(&self, _format: &str) -> Option<String> {
        self.data.borrow().clone()
    }
    fn set_data(&self, _format: &str, data: &str) {
        *self.data.borrow_mut() = Some(data.to_string());
    }
    fn prevent_default(&self) {
        self.prevented.set(true);
    }
}

fn elem(v: &View) -> &Element {
    let View::Element(e) = v else {
        panic!("expected element view");
    };
    e
}

fn fire(e: &Element, name: &str, ev: &Event) {
    let (_, h) = e
        .events
        .iter()
        .find(|(n, _)| *n == name)
        .unwrap_or_else(|| panic!("no `{name}` handler"));
    with_current_event(ev, || h(ev));
}

#[test]
fn view_macro_collects_dom_and_custom_events() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let (l1, l2, l3) = (log.clone(), log.clone(), log.clone());
    let v = view! {
        <div draggable="true"
             on:dragstart={move |ev| { ev.set_data("text/plain", "row-1"); l1.borrow_mut().push("dragstart") }}
             on:contextmenu={move |ev| { ev.prevent_default(); l2.borrow_mut().push("contextmenu") }}
             on:my-event={move |_| l3.borrow_mut().push("my-event")}>
            "x"
        </div>
    };
    let e = elem(&v);
    let names: Vec<&str> = e.events.iter().map(|(n, _)| *n).collect();
    assert_eq!(names, ["dragstart", "contextmenu", "my-event"]);

    let fake = Rc::new(Fake::default());
    let ev = Event::new(FakeRef(fake.clone()));
    fire(e, "dragstart", &ev);
    assert_eq!(ev.data("text/plain").as_deref(), Some("row-1"));
    fire(e, "contextmenu", &ev);
    assert!(fake.prevented.get());
    fire(e, "my-event", &ev);
    assert_eq!(*log.borrow(), ["dragstart", "contextmenu", "my-event"]);

    // SSR ignores handlers.
    assert_eq!(render_to_string(&v), r#"<div draggable="true">x</div>"#);
}

// Shares one `Fake` between the test and the event.
struct FakeRef(Rc<Fake>);

impl EventSource for FakeRef {
    fn key(&self) -> Option<String> {
        self.0.key()
    }
    fn ctrl_key(&self) -> bool {
        self.0.ctrl_key()
    }
    fn data(&self, f: &str) -> Option<String> {
        self.0.data(f)
    }
    fn set_data(&self, f: &str, d: &str) {
        self.0.set_data(f, d);
    }
    fn prevent_default(&self) {
        self.0.prevent_default();
    }
}

#[test]
fn keyboard_shortcut_via_keyup_event() {
    let saved = signal(false);
    let v = view! {
        <input on:keyup={move |ev| if ev.ctrl_key() && ev.key().as_deref() == Some("s") { saved.set(true) }} />
    };
    let e = elem(&v);
    fire(
        e,
        "keyup",
        &Event::new(Fake {
            key: "s",
            ..Fake::default()
        }),
    );
    assert!(!saved.get_untracked(), "no Ctrl");
    fire(
        e,
        "keyup",
        &Event::new(Fake {
            key: "s",
            ctrl: true,
            ..Fake::default()
        }),
    );
    assert!(saved.get_untracked());
}

#[test]
fn builder_on_registers_handler() {
    let hits = Rc::new(Cell::new(0));
    let h = hits.clone();
    let v = el("li")
        .on("dblclick", move |_| h.set(h.get() + 1))
        .child("row")
        .build();
    let e = elem(&v);
    fire(e, "dblclick", &Event::new(Fake::default()));
    assert_eq!(hits.get(), 1);
}

#[test]
fn current_event_in_fixed_signature_handlers() {
    // `on:keydown` keeps `Fn(String)`; modifiers come from current_event().
    let combo = signal(String::new());
    let v = view! {
        <input on:keydown={move |key| {
            let ctrl = current_event().is_some_and(|ev| ev.ctrl_key());
            combo.set(format!("{}{key}", if ctrl { "Ctrl+" } else { "" }));
        }} />
    };
    let h = elem(&v).on_keydown.clone().unwrap();
    let ev = Event::new(Fake {
        key: "k",
        ctrl: true,
        ..Fake::default()
    });
    with_current_event(&ev, || h("k".to_string()));
    assert_eq!(combo.get_untracked(), "Ctrl+k");

    // Outside a dispatch there is no current event.
    assert!(current_event().is_none());
    h("k".to_string());
    assert_eq!(combo.get_untracked(), "k");
}

#[test]
fn current_event_nests_and_restores() {
    let outer = Event::new(Fake {
        key: "a",
        ..Fake::default()
    });
    let inner = Event::new(Fake {
        key: "b",
        ..Fake::default()
    });
    with_current_event(&outer, || {
        with_current_event(&inner, || {
            assert_eq!(current_event().unwrap().key().as_deref(), Some("b"));
        });
        assert_eq!(current_event().unwrap().key().as_deref(), Some("a"));
    });
    assert!(current_event().is_none());
}
