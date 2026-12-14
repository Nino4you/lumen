use lumivy::{computed, provide_context, signal, use_context, view, Signal, View};

#[derive(Clone, Copy, Default)]
struct State {
    clicks: i64,
    dark: bool,
}

#[derive(Clone, Copy)]
struct Store(Signal<State>);

impl Store {
    fn step(self, delta: i64) {
        self.0.update(|state| state.clicks += delta);
    }

    fn reset(self) {
        self.0.update(|state| state.clicks = 0);
    }

    fn toggle(self) {
        self.0.update(|state| state.dark = !state.dark);
    }
}

fn controls() -> View {
    let store = use_context::<Store>().expect("Store provided by app");
    view! {
        <button id="plus" type="button" on:click={move || store.step(1)}>"Increment"</button>
        <button id="minus" type="button" on:click={move || store.step(-1)}>"Decrement"</button>
        <button id="reset" type="button" on:click={move || store.reset()}>"Reset"</button>
        <button id="mode" type="button" on:click={move || store.toggle()}>"Toggle theme"</button>
    }
}

pub fn app() -> View {
    let state = signal(State::default());
    provide_context(Store(state));
    let clicks = computed(move || state.get().clicks);
    let mode = computed(move || if state.get().dark { "dark" } else { "light" });
    view! {
        <main style:color-scheme={mode}>
            <h1>"Shared state"</h1>
            <p aria-live="polite">"Clicks: " {clicks} " (" {mode} " mode)"</p>
            {controls()}
        </main>
    }
}
