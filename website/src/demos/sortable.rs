//! A list you can reorder by dragging, with Alt and the arrow keys, or with
//! the move buttons. Rows are keyed, so a move is a DOM move.

use crate::platform;
use lumivy::{current_event, for_each, signal, view, Signal, View};

#[derive(Clone, PartialEq)]
struct Task {
    id: u32,
    title: &'static str,
}

fn index_of(tasks: &[Task], id: u32) -> Option<usize> {
    tasks.iter().position(|t| t.id == id)
}

/// Moves task `id` to position `to` and announces the result.
fn move_to(tasks: Signal<Vec<Task>>, status: Signal<String>, id: u32, to: usize) {
    let mut moved = None;
    tasks.update(|list| {
        if let Some(from) = index_of(list, id) {
            let to = to.min(list.len() - 1);
            if from != to {
                let task = list.remove(from);
                list.insert(to, task);
                moved = Some((list[to].title, to + 1, list.len()));
            }
        }
    });
    if let Some((title, pos, len)) = moved {
        status.set(format!(
            "Moved \u{201c}{title}\u{201d} to position {pos} of {len}."
        ));
        platform::focus_id(&format!("task-{id}"));
    }
}

fn shift(tasks: Signal<Vec<Task>>, status: Signal<String>, id: u32, by: isize) {
    let Some(from) = tasks.with_untracked(|l| index_of(l, id)) else {
        return;
    };
    let to = from as isize + by;
    if to >= 0 {
        move_to(tasks, status, id, to as usize);
    }
}

pub fn demo() -> View {
    let tasks = signal(vec![
        Task {
            id: 1,
            title: "Sketch the layout",
        },
        Task {
            id: 2,
            title: "Write the copy",
        },
        Task {
            id: 3,
            title: "Build the islands",
        },
        Task {
            id: 4,
            title: "Check it on a phone",
        },
        Task {
            id: 5,
            title: "Ship it",
        },
    ]);
    let dragging = signal(None::<u32>);
    let over = signal(None::<u32>);
    let status = signal(String::from(
        "Drag a row, or focus it and press Alt with an arrow key.",
    ));

    let row = move |task: Task| {
        let id = task.id;
        let position = move || {
            let pos = tasks.with(|l| index_of(l, id).map_or(0, |i| i + 1));
            format!("{pos}")
        };
        let on_key = move |key: String| {
            let alt = current_event().is_some_and(|ev| ev.alt_key());
            let by = match key.as_str() {
                "ArrowUp" if alt => -1,
                "ArrowDown" if alt => 1,
                _ => return,
            };
            if let Some(ev) = current_event() {
                ev.prevent_default();
            }
            shift(tasks, status, id, by);
        };
        view! {
            <li id={format!("task-{id}")} class="task" draggable="true" tabindex="0"
                class:dragging={move || dragging.get() == Some(id)}
                class:over={move || over.get() == Some(id) && dragging.get() != Some(id)}
                on:dragstart={move |ev| {
                    ev.set_data("text/plain", &id.to_string());
                    dragging.set(Some(id));
                }}
                on:dragover={move |ev| {
                    ev.prevent_default();
                    if over.get_untracked() != Some(id) {
                        over.set(Some(id));
                    }
                }}
                on:drop={move |ev| {
                    ev.prevent_default();
                    if let Some(from) = dragging.get_untracked() {
                        if let Some(to) = tasks.with_untracked(|l| index_of(l, id)) {
                            move_to(tasks, status, from, to);
                        }
                    }
                    dragging.set(None);
                    over.set(None);
                }}
                on:dragend={move |_| {
                    dragging.set(None);
                    over.set(None);
                }}
                on:keydown={on_key}>
                <span class="task-pos" aria-hidden="true">{position}</span>
                <span class="task-title">{task.title}</span>
                <span class="task-moves">
                    <button type="button" class="icon-btn small" aria-label={format!("Move \u{201c}{}\u{201d} up", task.title)}
                        on:click={move || shift(tasks, status, id, -1)}>"\u{2191}"</button>
                    <button type="button" class="icon-btn small" aria-label={format!("Move \u{201c}{}\u{201d} down", task.title)}
                        on:click={move || shift(tasks, status, id, 1)}>"\u{2193}"</button>
                </span>
            </li>
        }
    };

    view! {
        <div class="sortable">
            <ol class="tasks" aria-label="Launch checklist">
                {for_each(tasks, |t| t.id, row)}
            </ol>
            <p class="demo-status" aria-live="polite">{move || status.get()}</p>
        </div>
    }
}
