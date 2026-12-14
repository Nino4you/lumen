use lumivy::{signal, view, View};

pub fn app() -> View {
    let dark = signal(false);
    view! {
        <main class:dark={dark}
            style:background-color={move || if dark.get() { "#171717" } else { "#fff" }}
            style:color={move || if dark.get() { "#fff" } else { "#171717" }}>
            <h1>"Appearance"</h1>
            <button type="button" id="theme" aria-pressed={move || dark.get().to_string()}
                on:click={move || dark.update(|on| *on = !*on)}>
                "Dark mode"
            </button>
        </main>
    }
}
