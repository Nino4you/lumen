//! `/islands`: a static page with three interactive islands. The browser
//! hydrates only the islands; the article around them stays plain HTML.

use lumivy::{island, island_with, signal, view, HydrateOn, Islands, View};

/// Counter island. Props: the start value.
pub fn counter(start: i64) -> View {
    let n = signal(start);
    view! {
        <button class="island-counter" on:click={move || n.update(|v| *v += 1)}>
            "Zähler: " {n}
        </button>
    }
}

/// Text field island that echoes its input. Props: the label.
pub fn echo(label: String) -> View {
    let text = signal(String::new());
    view! {
        <label class="island-echo">
            {label}
            <input bind:value={text}/>
            <output>{text}</output>
        </label>
    }
}

/// Every island the page uses, for the browser entry.
pub fn registry() -> Islands {
    lumivy::islands().add("counter", counter).add("echo", echo)
}

/// The page body. Static parts never run in the browser.
pub fn islands_page() -> View {
    view! {
        <main class="islands">
            <h1>"Islands"</h1>
            <p class="static">"Dieser Text ist reines HTML ohne WASM-Code."</p>
            {island("counter", 5i64, counter)}
            {island_with("echo", "Echo".to_string(), HydrateOn::Interaction, echo)}
            <div style="height:2000px"></div>
            {island_with("counter", 100i64, HydrateOn::Visible, counter)}
        </main>
    }
}
