//! WASM entry: mounts the live reactive Todo app into `#app`.

#[cfg(target_arch = "wasm32")]
use lumen::{for_each, show_or, signal, view, View};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

#[cfg(target_arch = "wasm32")]
#[derive(Clone)]
struct Todo {
    id: u64,
    text: String,
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen(start)]
pub fn start() {
    let next_id = signal(3u64);
    let todos = signal(vec![
        Todo {
            id: 1,
            text: "Milch kaufen".to_string(),
        },
        Todo {
            id: 2,
            text: "Lumen-Beispiel lesen".to_string(),
        },
    ]);
    let draft = signal(String::new());

    let add = move || {
        let next = draft.get_untracked().trim().to_string();
        if !next.is_empty() {
            let id = next_id.get_untracked();
            next_id.set(id + 1);
            todos.update(|v| v.push(Todo { id, text: next }));
            draft.set(String::new());
        }
    };

    let view: View = view! {
        <header><span>"Lumen Todo"</span></header>
        <main class="page">
            <h1>"Todos"</h1>
            <p class="count">{move || format!("Aufgaben: {}", todos.with(Vec::len))}</p>
            <form class="todo-form" on:submit={add}>
                <input
                    type="text"
                    placeholder="Neue Aufgabe..."
                    value={draft}
                    on:input={move |s| draft.set(s)}
                />
                <button type="submit" class="btn-primary">"Hinzufügen"</button>
            </form>
            {show_or(
                move || todos.with(Vec::is_empty),
                || view! { <p class="empty">"Keine Aufgaben offen."</p> },
                move || {
                    view! {
                        <div class="todo-list">
                            {for_each(todos, |t| t.id, move |item| {
                                let id = item.id;
                                view! {
                                    <div class="todo-row">
                                        <span>{item.text}</span>
                                        <button
                                            type="button"
                                            class="btn-ghost"
                                            on:click={move || todos.update(|v| v.retain(|t| t.id != id))}
                                        >
                                            "Löschen"
                                        </button>
                                    </div>
                                }
                            })}
                        </div>
                    }
                },
            )}
        </main>
    };
    if let Some(window) = web_sys::window() {
        if let Some(doc) = window.document() {
            if let Some(app) = doc.get_element_by_id("app") {
                let _mount = lumen::mount(&view, &app);
                std::mem::forget(_mount);
            }
        }
    }
}
