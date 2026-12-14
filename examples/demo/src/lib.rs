//! WASM entry: mounts the counter with a fine-grained reactive text node,
//! so clicks update exactly one text node — no re-render.

#[cfg(target_arch = "wasm32")]
use lumen::{signal, view, View};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen(start)]
pub fn start() {
    let count = signal(0i64);
    let view: View = view! {
        <header><span>"Lumen Demo"</span></header>
        <main class="page">
            <h1>"Hallo von Lumen"</h1>
            <p>{move || format!("Klicks: {}", count.get())}</p>
            <button type="button" on:click={move || count.update(|n| *n += 1)}>
                "Zähler erhöhen"
            </button>
        </main>
    };
    if let Some(window) = web_sys::window() {
        if let Some(doc) = window.document() {
            if let Some(app) = doc.get_element_by_id("app") {
                let _mount = lumen::mount(&view, &app);
                std::mem::forget(_mount);
            }
        }
    }
}
