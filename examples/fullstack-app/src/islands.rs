//! `/islands`: a static page with three interactive islands. The browser
//! hydrates only the islands; the article around them stays plain HTML.

use lumivy::{island, island_with, lazy, resumable_signal, signal, view, HydrateOn, Islands, View};

/// Counter island. Props: the start value. The server computes the start;
/// the browser resumes it from `data-state` instead of using its fallback 0.
pub fn counter(start: i64) -> View {
    let initial = if cfg!(target_arch = "wasm32") {
        0
    } else {
        start
    };
    let n = resumable_signal(initial);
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

/// The view code of the slow counter, in its own split chunk. It increments
/// by two so the browser test also proves the deferred code ran; only its
/// body and state setup live here.
#[lazy]
pub fn lazy_counter(start: i64) -> View {
    let initial = if cfg!(target_arch = "wasm32") {
        0
    } else {
        start
    };
    let n = resumable_signal(initial);
    view! {
        <button class="island-counter lazy" data-lazy="1" on:click={move || n.update(|v| *v += 2)}>
            "Zähler: " {n}
        </button>
    }
}

/// The counter behind a loading step, like a component whose code
/// arrives in its own chunk. In the browser it waits for `/api/notes`,
/// then loads `lazy_counter` from its chunk and binds its events.
pub async fn slow_counter(start: i64) -> View {
    #[cfg(target_arch = "wasm32")]
    let _ = lumivy::fetch_text("GET", "/api/notes", None, "").await;
    lazy_counter(start).await
}

/// Every island the page uses, for the browser entry.
pub fn registry() -> Islands {
    lumivy::islands()
        .add("counter", counter)
        .add("echo", echo)
        .add_lazy("slow-counter", slow_counter)
}

/// The page body. Static parts never run in the browser.
pub fn islands_page() -> View {
    view! {
        <main class="islands">
            <h1>"Islands"</h1>
            <p class="static">"Dieser Text ist reines HTML ohne WASM-Code."</p>
            {island("counter", 5i64, counter)}
            {island_with("echo", "Echo".to_string(), HydrateOn::Interaction, echo)}
            <div class="slow">{island_with("slow-counter", 20i64, HydrateOn::Interaction, counter)}</div>
            <div style="height:2000px"></div>
            {island_with("counter", 100i64, HydrateOn::Visible, counter)}
        </main>
    }
}
