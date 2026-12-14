use lumivy::{batch, for_each, show, signal, view, View};

pub fn app() -> View {
    let draft = signal(String::new());
    let tasks = signal(Vec::<(u64, String)>::new());
    let next_id = signal(1u64);
    let add = move || {
        let label = draft.with_untracked(|s| s.trim().to_owned());
        if !label.is_empty() {
            let id = next_id.get_untracked();
            batch(|| {
                next_id.set(id + 1);
                tasks.update(|items| items.push((id, label)));
                draft.set(String::new());
            });
        }
    };
    view! {
        <main>
            <h1>"Tasks"</h1>
            <form id="tasks" on:submit={add}>
                <label>"New task" <input id="draft" bind:value={draft} /></label>
                <button type="submit">"Add"</button>
            </form>
            {show(move || tasks.with(Vec::is_empty),
                || view! { <p>"No tasks yet."</p> })}
            <ul>{for_each(tasks, |row| row.0, move |(id, label)| {
                let action = format!("Remove {label}");
                view! {
                    <li>{label}
                        <button id={format!("remove-{id}")} type="button" aria-label={action}
                            on:click={move || tasks.update(|items| items.retain(|row| row.0 != id))}>
                            "Remove"
                        </button>
                    </li>
                }
            })}</ul>
        </main>
    }
}
