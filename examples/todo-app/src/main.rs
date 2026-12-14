//! Todo-App: live reactive list + two-way bound input using `view!`,
//! `for_each`, `show_or`, and `Copy` signals.

use lumen::{for_each, render_to_string, show_or, signal, view, Signal, View};

const APP_CSS: &str = "\
body{font-family:system-ui,sans-serif;margin:0;background:#f7f8fa;color:#18181b}\
header{padding:.85rem 1.25rem;background:#fff;border-bottom:1px solid #e4e4e7;font-weight:600}\
.page{max-width:36rem;margin:0 auto;padding:1.5rem 1rem;display:flex;flex-direction:column;gap:1rem}\
.todo-form{display:flex;gap:.75rem}\
.todo-form input{flex:1;font:inherit;padding:.6rem .85rem;border:1px solid #d4d4d8;border-radius:.5rem}\
.todo-list{display:flex;flex-direction:column;gap:.6rem}\
.todo-row{display:flex;justify-content:space-between;align-items:center;padding:.75rem 1rem;background:#fff;border:1px solid #e4e4e7;border-radius:.65rem}\
.btn-primary{font:inherit;padding:.6rem 1.1rem;border:none;border-radius:.5rem;background:#18181b;color:#fff;cursor:pointer}\
.btn-ghost{font:inherit;padding:.4rem .75rem;border:none;border-radius:.4rem;background:transparent;color:#52525b;cursor:pointer}";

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

    let view = view! {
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
    (view, todos)
}

fn main() {
    let (view, _todos) = app();
    println!(
        "<!DOCTYPE html><html lang=\"de\"><head><meta charset=\"utf-8\"><style>{APP_CSS}</style></head><body><div id=\"app\">{}</div></body></html>",
        render_to_string(&view)
    );
}
