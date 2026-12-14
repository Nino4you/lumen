use lumivy::{signal, view, View};

pub fn app() -> View {
    let count = signal(0i64);
    view! {
        <main>
            <h1>"Hello Lumivy"</h1>
            <p id="count" aria-live="polite">"Count: " {count}</p>
            <button id="increment" type="button" on:click={move || count.update(|n| *n += 1)}>
                "Increment"
            </button>
        </main>
    }
}
