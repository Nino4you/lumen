//! Todo-Skizze — unverdrahtet, integration pending.
//! Nicht ins Workspace verdrahtet (kein Cargo-Eintrag, wird von Cargo
//! nicht gebaut); Verdrahtung folgt in einem Integrations-Ticket.
//! Die Liste ist eine Momentaufnahme (noch keine Listen-Bindung im
//! Renderer); der Zähler ist wie im Demo signal-gebunden.

use lumen::material::{
    app_bar, button, card, headline, text_field, ButtonVariant, Palette, Scheme, MATERIAL_CSS,
};
use lumen::{el, fragment, render_to_string, signal, text, Effect, Signal, View};

pub fn app() -> (View, Signal<Vec<String>>) {
    let todos = signal(vec![
        "Milch kaufen".to_string(),
        "Lumen-Beispiel lesen".to_string(),
    ]);
    let draft = signal(String::new());

    // Mirror the list length into a string signal, as in examples/demo:
    // the renderer binds it to ONE text node (Dynamic).
    let count_label = signal(format!("Aufgaben: {}", todos.get_untracked().len()));
    let _count_effect = Effect::new({
        let (t, l) = (todos.clone(), count_label.clone());
        move || l.set(format!("Aufgaben: {}", t.get().len()))
    });
    // Keep the effect alive for the app's lifetime (scaffold, as in demo).
    std::mem::forget(_count_effect);

    // Each entry: a card built from a fragment (text + delete button).
    let items: Vec<View> = todos
        .get_untracked()
        .into_iter()
        .enumerate()
        .map(|(index, item)| {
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
        })
        .collect();

    let view = fragment([
        app_bar("Lumen Todo"),
        el("main")
            .attr("class", "page")
            .child(headline("Todos"))
            .child(el("p").child(count_label).build())
            .child(text_field("Neue Aufgabe", draft.clone(), {
                let d = draft.clone();
                move |value: String| d.set(value)
            }))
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
            .child(fragment(items))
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
