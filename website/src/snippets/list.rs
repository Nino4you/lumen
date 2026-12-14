use lumivy::{for_each, signal, view, View};

pub fn todo_list() -> View {
    let todos = signal(vec![(1u32, "Write the docs"), (2, "Ship 0.1")]);
    let next_id = signal(3u32);

    view! {
        <ul>
            {for_each(todos, |todo| todo.0, move |(id, text)| view! {
                <li>
                    {text}
                    <button type="button"
                        on:click={move || todos.update(|list| list.retain(|t| t.0 != id))}>
                        "Done"
                    </button>
                </li>
            })}
        </ul>
        <button type="button" on:click={move || {
            let id = next_id.get();
            next_id.set(id + 1);
            todos.update(|list| list.push((id, "New task")));
        }}>"Add a task"</button>
    }
}
