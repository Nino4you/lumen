//! Todo-App: SSR demo with a signal-bound text field and a todo list.
//! Native run prints the SSR HTML page; the WASM build mounts a view
//! with the same bound field into `#app` (see `lib.rs`).

use lumen::material::{
    app_bar, bound_text_field, button, card, headline, ButtonVariant, Palette, Scheme, MATERIAL_CSS,
};
use lumen::{each, el, fragment, render_to_string, signal, text, Signal, View};

pub fn app() -> (View, Signal<Vec<String>>) {
    let todos = signal(vec![
        "Milch kaufen".to_string(),
        "Lumen-Beispiel lesen".to_string(),
    ]);
    let draft = signal(String::new());

    // Honest snapshot: `each` renders the current todos once, at build
    // time. Later pushes to `todos` do not re-render this list (there
    // is no reactive list binding yet). The field is bound two-way via
    // `bound_text_field`, but its `input` events only fire live in the
    // WASM mount — in this SSR output it shows the signal's value.
    let snapshot: Vec<(usize, String)> = todos.get_untracked().into_iter().enumerate().collect();
    let list = each(
        snapshot,
        |(_, item)| item.clone(),
        |(index, item)| {
            card(fragment([
                text(item),
                button("Löschen", ButtonVariant::Text, {
                    let t = todos.clone();
                    move || {
                        t.update(|v| {
                            if index < v.len() {
                                v.remove(index);
                            }
                        })
                    }
                }),
            ]))
        },
    );

    let view = fragment([
        app_bar("Lumen Todo"),
        el("main")
            .attr("class", "page")
            .child(headline("Todos"))
            .child(bound_text_field("Neue Aufgabe", draft.clone()))
            .child(
                el("p")
                    .child(text("Klick auf Hinzufügen, um eine Aufgabe hinzuzufügen."))
                    .build(),
            )
            .child(button("Hinzufügen", ButtonVariant::Filled, {
                let (t, d) = (todos.clone(), draft.clone());
                move || {
                    let next = d.get_untracked().trim().to_string();
                    if !next.is_empty() {
                        t.update(|v| v.push(next));
                        d.set(String::new());
                    }
                }
            }))
            .child(list)
            .build(),
    ]);
    (view, todos)
}

fn main() {
    let (view, _todos) = app();
    let css = format!(
        "{}{}",
        Palette::for_scheme(Scheme::Light).to_css_vars(":root"),
        MATERIAL_CSS
    );
    println!(
        "<!DOCTYPE html><html lang=\"de\"><head><meta charset=\"utf-8\"><style>{css}</style></head><body><div id=\"app\">{}</div></body></html>",
        render_to_string(&view)
    );
}
