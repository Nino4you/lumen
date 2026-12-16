//! One view for SSR, native interaction tests and the browser.

use lumivy::{signal, view, Signal, View};

pub fn app() -> (View, Signal<i64>) {
    let count = signal(0i64);

    let view = view! {
        <header><span>"Lumivy Demo"</span></header>
        <main class="page">
            <h1>"Hallo von Lumivy"</h1>
            <div class="card">
                <p>"Klicks: " {count}</p>
            </div>
            <button type="button" on:click={move || count.update(|n| *n += 1)}>
                "Zähler erhöhen"
            </button>
        </main>
    };
    (view, count)
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    lumivy::mount_app("app", || app().0)
        .unwrap_or_else(|message| wasm_bindgen::throw_str(&message))
        .forget();
}

// Repository guides belong to this unpublished crate. Packaged libraries
// can run their doctests without any files outside the crate archive.
#[cfg(doctest)]
#[doc = include_str!("../../../README.md")]
pub struct ReadmeDoctests;

#[cfg(doctest)]
#[doc = include_str!("../../../docs/syntax.md")]
pub struct SyntaxGuideDoctests;

#[cfg(doctest)]
#[doc = include_str!("../../../crates/lumivy-cli/guide.md")]
pub struct AgentGuideDoctests;

#[cfg(doctest)]
#[doc = include_str!("../../../docs/streaming.md")]
pub struct StreamingDoctests;

#[cfg(doctest)]
#[doc = include_str!("../../../docs/forms.md")]
pub struct FormsDoctests;

#[cfg(doctest)]
#[doc = include_str!("../../../docs/server-functions.md")]
pub struct ServerFunctionsDoctests;

#[cfg(doctest)]
#[doc = include_str!("../../../docs/islands.md")]
pub struct IslandsDoctests;

#[cfg(doctest)]
#[doc = include_str!("../../../docs/code-splitting.md")]
pub struct CodeSplittingDoctests;

#[cfg(doctest)]
#[doc = include_str!("../../../docs/tutorial.md")]
pub struct TutorialDeDoctests;

#[cfg(doctest)]
#[doc = include_str!("../../../website/content/tutorial.en.md")]
pub struct TutorialEnDoctests;
