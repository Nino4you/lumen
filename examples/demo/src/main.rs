//! Demo: counter with a signal-bound label and M3 components.
//! Native run prints the SSR HTML page; the WASM build mounts the
//! same view into `#app` (see `lib.rs`).

use lumen::material::{
    app_bar, button, card, headline, ButtonVariant, Palette, Scheme, MATERIAL_CSS,
};
use lumen::{el, fragment, render_to_string, signal, Effect, Signal, View};

pub fn app() -> (View, Signal<i64>) {
    let count = signal(0i64);
    // Mirror the count into a string signal: the renderer binds this
    // to ONE text node (Dynamic), so a click rewrites only that node.
    let label = signal("Klicks: 0".to_string());
    let _counter_effect = Effect::new({
        let (c, l) = (count.clone(), label.clone());
        move || l.set(format!("Klicks: {}", c.get()))
    });
    // Keep the effect alive for the app's lifetime (scaffold: leak the
    // handle intentionally; a real root scope would own it).
    std::mem::forget(_counter_effect);

    let view = fragment([
        app_bar("Lumen Demo"),
        el("main")
            .attr("class", "page")
            .child(headline("Hallo von Lumen"))
            .child(card(el("p").child(label).build()))
            .child(button("Zähler erhöhen", ButtonVariant::Filled, {
                let c = count.clone();
                move || c.update(|n| *n += 1)
            }))
            .build(),
    ]);
    (view, count)
}

fn main() {
    let (view, _count) = app();
    let css = format!(
        "{}{}",
        Palette::for_scheme(Scheme::Light).to_css_vars(":root"),
        MATERIAL_CSS
    );
    println!(
        "<!DOCTYPE html><html lang=\"de\"><head><meta charset=\"utf-8\"><style>{css}</style></head><body><div id=\"app\">{}</div></body></html>",
        render_to_string(&view)
    );
}
