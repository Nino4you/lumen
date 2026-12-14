//! One view for SSR, native interaction tests and the browser.

use lumivy::{for_each, show_or, signal, view, Signal, View};

#[derive(Clone)]
pub struct Todo {
    pub id: u64,
    pub text: String,
}

pub fn app() -> (View, Signal<Vec<Todo>>) {
    let next_id = signal(3u64);
    let todos = signal(vec![
        Todo {
            id: 1,
            text: "Milch kaufen".to_string(),
        },
        Todo {
            id: 2,
            text: "Lumivy-Beispiel lesen".to_string(),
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

    let view = view! {
        <header><span>"Lumivy Todo"</span></header>
        <main class="page">
            <h1>"Todos"</h1>
            <p class="count">{move || format!("Aufgaben: {}", todos.with(Vec::len))}</p>
            <form id="todos" class="todo-form" on:submit={add}>
                <input
                    id="draft"
                    type="text"
                    aria-label="Neue Aufgabe"
                    placeholder="Neue Aufgabe..."
                    bind:value={draft}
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
                                            id={format!("delete-{id}")}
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
    (view, todos)
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    lumivy::mount_app("app", || app().0)
        .unwrap_or_else(|message| panic!("{message}"))
        .forget();
}
