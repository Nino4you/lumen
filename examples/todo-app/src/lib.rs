//! WASM entry: mounts the todo view into `#app`, mirroring the demo
//! scaffold with the counter replaced by a bound input + add button.
//! Adding happens on form submit (the submit button or Enter).

#[cfg(target_arch = "wasm32")]
use lumen::material::{app_bar, bound_text_field, card, headline, submit_button, ButtonVariant};
#[cfg(target_arch = "wasm32")]
use lumen::{each, el, fragment, signal, text, View};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen(start)]
pub fn start() {
    let todos = signal(vec![
        "Milch kaufen".to_string(),
        "Lumen-Beispiel lesen".to_string(),
    ]);
    let draft = signal(String::new());

    // Honest snapshot, as in `main.rs`: the list below is rendered
    // once from the current todos. Submitting appends to the signal
    // and clears the (live, two-way bound) field, but the new entry
    // does not appear in the list until a reactive list binding
    // exists.
    let snapshot: Vec<(usize, String)> = todos.get_untracked().into_iter().enumerate().collect();
    let list = each(
        snapshot,
        |(_, item)| item.clone(),
        |(_, item)| card(text(item)),
    );

    let add = {
        let (t, d) = (todos.clone(), draft.clone());
        move || {
            let next = d.get_untracked().trim().to_string();
            if !next.is_empty() {
                t.update(|v| v.push(next));
                d.set(String::new());
            }
        }
    };

    let view: View = fragment([
        app_bar("Lumen Todo"),
        el("main")
            .child(headline("Todos"))
            .child(
                el("form")
                    .onsubmit(add)
                    .child(bound_text_field("Neue Aufgabe", draft.clone()))
                    .child(submit_button("Hinzufügen", ButtonVariant::Filled, || {}))
                    .build(),
            )
            .child(list)
            .build(),
    ]);
    if let Some(window) = web_sys::window() {
        if let Some(doc) = window.document() {
            if let Some(app) = doc.get_element_by_id("app") {
                let _mount = lumen::mount(&view, &app);
                std::mem::forget(_mount); // keep bindings alive for page lifetime (scaffold)
            }
        }
    }
}
