use lumivy::{signal, view, View};

pub fn counter() -> View {
    let count = signal(0);

    view! {
        <p>"Clicked " {count} " times"</p>
        <button type="button" on:click={move || count.update(|n| *n += 1)}>
            "Click me"
        </button>
    }
}
