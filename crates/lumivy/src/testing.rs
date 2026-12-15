//! Native handler tests against a current snapshot of a view.
//!
//! Pass an HTML id without a leading `#`. Each call resolves exactly one
//! element, then invokes its handler after releasing list borrows. Like SSR,
//! lookup rebuilds dynamic branches. Keep state that must survive a lookup
//! outside the branch. This does not simulate browser defaults, bubbling,
//! disabled controls, focus, layout, or a mounted DOM.
//!
//! ```rust
//! use lumivy::{render_to_string, signal, testing, view, with_ssr_scope};
//!
//! with_ssr_scope(|| {
//!     let name = signal(String::new());
//!     let form = view! {
//!         <input id="name" bind:value={name} />
//!         <p>{name}</p>
//!     };
//!     testing::input(&form, "name", "Ada & Lin").unwrap();
//!     assert!(render_to_string(&form).contains("<p>Ada &amp; Lin</p>"));
//! });
//! ```

use crate::{untrack, Element, Event, EventSource, View};
use lumivy_view::{__view_convert::with_event_checked, event::with_current_event};

#[derive(Default)]
struct Lookup<'a> {
    id: &'a str,
    matches: usize,
    event: Option<&'a str>,
    handler: Option<Handler>,
    text: String,
}

impl<'a> Lookup<'a> {
    fn find(view: &View, id: &'a str, event: Option<&'a str>) -> Result<Self, String> {
        let mut lookup = Self {
            id,
            event,
            ..Self::default()
        };
        untrack(|| lookup.visit(view, false));
        if lookup.matches != 1 {
            return Err(format!(
                "expected one element with id {id:?}, found {}",
                lookup.matches
            ));
        }
        Ok(lookup)
    }

    // One traversal both detects duplicate ids and reads the selected subtree.
    // Rebuilding a dynamic branch twice could observe two different snapshots.
    fn visit(&mut self, view: &View, mut collect: bool) {
        match view {
            View::Element(el) => {
                if el.attrs.iter().any(|(key, attr)| {
                    key == "id" && attr.text_untracked().as_deref() == Some(self.id)
                }) {
                    self.matches += 1;
                    if let Some(name) = self.event {
                        self.handler = handler(el, name);
                    } else {
                        collect = true;
                    }
                }
                for child in &el.children {
                    self.visit(child, collect);
                }
            }
            View::Fragment(children) => {
                for child in children {
                    self.visit(child, collect);
                }
            }
            View::Template(t) => {
                for hole in t.holes.iter() {
                    if let lumivy_view::TemplateHole::Slot(sub) = hole {
                        self.visit(sub, collect);
                    }
                }
            }
            // Portal children have their own physical parent but remain addressable.
            View::Portal { child, .. } => self.visit(child, false),
            View::Show(show) => self.visit(&show.build_branch(show.eval_cond_untracked()), collect),
            View::DynamicView(dynamic) => self.visit(&dynamic.build_untracked(), collect),
            View::KeyedList(list) => list.for_each_ssr(&mut |row| self.visit(&row, collect)),
            View::StaticText(s) if collect => self.text.push_str(s),
            View::Text(s) if collect => self.text.push_str(s),
            View::Dynamic(s) if collect => s.with_untracked(|v| self.text.push_str(v)),
            View::DynamicText(t) if collect => self.text.push_str(&t.to_string_untracked()),
            _ => {}
        }
    }
}

/// Read the concatenated, unescaped text nodes below a unique HTML id.
/// Includes dynamic branches and list rows in tree order. Excludes attributes
/// (including input values), portal contents rendered elsewhere and CSS.
pub fn text(view: &View, id: &str) -> Result<String, String> {
    Ok(Lookup::find(view, id, None)?.text)
}

type Handler = Box<dyn FnOnce(&Event)>;

fn typed_handler(el: &Element, name: &str) -> Option<Handler> {
    match name {
        "click" | "submit" | "focus" | "blur" => {
            let f = match name {
                "click" => &el.on_click,
                "submit" => &el.on_submit,
                "focus" => &el.on_focus,
                _ => &el.on_blur,
            }
            .clone()?;
            Some(Box::new(move |_| f()))
        }
        "input" | "change" | "keydown" => {
            let f = match name {
                "input" => &el.on_input,
                "change" => &el.on_change,
                _ => &el.on_keydown,
            }
            .clone()?;
            let key = name == "keydown";
            Some(Box::new(move |ev| {
                let value = if key { ev.key() } else { ev.value() };
                f(value.unwrap_or_default());
            }))
        }
        _ => None,
    }
}

fn handler(el: &Element, name: &str) -> Option<Handler> {
    let typed = typed_handler(el, name);
    let listeners: Vec<_> = el
        .events
        .iter()
        .filter(|(kind, _)| *kind == name)
        .map(|(_, f)| f.clone())
        .collect();
    if listeners.is_empty() {
        return typed;
    }
    // Typed clicks are delegated to the document. Other typed handlers
    // are installed on the element before generic listeners.
    let delegated = name == "click";
    Some(Box::new(move |ev| {
        let mut typed = typed;
        if !delegated {
            if let Some(run) = typed.take() {
                run(ev);
            }
        }
        for f in listeners {
            f(ev);
        }
        if let Some(run) = typed {
            run(ev);
        }
    }))
}

/// Deliver an event, including custom events created with [Event::new].
/// Missing and duplicate ids or missing handlers return an error before dispatch.
pub fn dispatch(view: &View, id: &str, event: Event) -> Result<(), String> {
    let name = event.event_type();
    let found = Lookup::find(view, id, Some(&name))?.handler;
    let run = found.ok_or_else(|| format!("element {id:?} has no on:{name} handler"))?;
    with_current_event(&event, || {
        with_event_checked(event.checked(), || run(&event))
    });
    Ok(())
}

#[derive(Default)]
struct TestEvent {
    kind: &'static str,
    value: Option<String>,
    key: Option<String>,
    checked: Option<bool>,
}

impl EventSource for TestEvent {
    fn event_type(&self) -> String {
        self.kind.to_owned()
    }
    fn value(&self) -> Option<String> {
        self.value.clone()
    }
    fn key(&self) -> Option<String> {
        self.key.clone()
    }
    fn checked(&self) -> Option<bool> {
        self.checked
    }
}

/// Call `on:click`.
pub fn click(view: &View, id: &str) -> Result<(), String> {
    dispatch(
        view,
        id,
        Event::new(TestEvent {
            kind: "click",
            ..Default::default()
        }),
    )
}

/// Call `on:submit`.
pub fn submit(view: &View, id: &str) -> Result<(), String> {
    dispatch(
        view,
        id,
        Event::new(TestEvent {
            kind: "submit",
            ..Default::default()
        }),
    )
}

/// Send text through `on:input`, including `bind:value` on text fields.
pub fn input(view: &View, id: &str, value: &str) -> Result<(), String> {
    dispatch(
        view,
        id,
        Event::new(TestEvent {
            kind: "input",
            value: Some(value.into()),
            ..Default::default()
        }),
    )
}

/// Send a value through `on:change`.
pub fn change(view: &View, id: &str, value: &str) -> Result<(), String> {
    dispatch(
        view,
        id,
        Event::new(TestEvent {
            kind: "change",
            value: Some(value.into()),
            ..Default::default()
        }),
    )
}

/// Send a checkbox change with explicit checked state and default value `on`.
pub fn set_checked(view: &View, id: &str, checked: bool) -> Result<(), String> {
    dispatch(
        view,
        id,
        Event::new(TestEvent {
            kind: "change",
            checked: Some(checked),
            value: Some("on".into()),
            ..Default::default()
        }),
    )
}

/// Send a key name through `on:keydown`.
pub fn keydown(view: &View, id: &str, key: &str) -> Result<(), String> {
    dispatch(
        view,
        id,
        Event::new(TestEvent {
            kind: "keydown",
            key: Some(key.into()),
            ..Default::default()
        }),
    )
}
