//! WASM entry: mounts the counter with a signal-bound text node, so
//! clicks update exactly one text node — no re-render.

#[cfg(target_arch = "wasm32")]
use lumen::material::{app_bar, button, headline, ButtonVariant};
#[cfg(target_arch = "wasm32")]
use lumen::{el, fragment, signal, Computed, View};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen(start)]
pub fn start() {
    let count = signal(0i64);
    let label = Computed::new({
        let c = count.clone();
        move || c.get().to_string()
    });
    // Computed<String> -> bind via a Signal<String> mirror is a known
    // scaffold simplification; Dynamic takes Signal<String>. Wrap:
    let label_sig = signal(label.get());
    let _mirror = lumen::Effect::new({
        let label = label;
        let out = label_sig.clone();
        move || out.set(label.get())
    });
    let view: View = fragment([
        app_bar("Lumen Demo"),
        el("main")
            .child(headline("Hallo von Lumen"))
            .child(el("p").child(label_sig.clone()).build())
            .child(button("Zähler erhöhen", ButtonVariant::Filled, {
                let c = count.clone();
                move || c.update(|n| *n += 1)
            }))
            .build(),
    ]);
    if let Some(window) = web_sys::window() {
        if let Some(doc) = window.document() {
            if let Some(app) = doc.get_element_by_id("app") {
                let _mount = lumen::mount(&view, &app);
                std::mem::forget(_mount); // keep bindings alive for page lifetime (scaffold)
            }
        }
    }
}
