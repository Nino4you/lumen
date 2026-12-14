//! Demo: counter with a reactive label using pure `view!` HTML + signals.
//! Native run prints the SSR HTML page; the WASM build mounts the
//! same view into `#app` (see `lib.rs`).

use lumen::{render_to_string, signal, view, Signal, View};

const APP_CSS: &str = "\
body{font-family:system-ui,sans-serif;margin:0;background:#f7f8fa;color:#18181b}\
header{padding:.85rem 1.25rem;background:#fff;border-bottom:1px solid #e4e4e7;font-weight:600}\
.page{max-width:34rem;margin:2rem auto;padding:0 1rem;display:grid;gap:1rem}\
.card{background:#fff;border:1px solid #e4e4e7;border-radius:.75rem;padding:1rem}\
button{font:inherit;padding:.6rem 1.1rem;border:none;border-radius:.5rem;background:#18181b;color:#fff;cursor:pointer}\
button:hover{opacity:.88}";

pub fn app() -> (View, Signal<i64>) {
    let count = signal(0i64);

    let view = view! {
        <header><span>"Lumen Demo"</span></header>
        <main class="page">
            <h1>"Hallo von Lumen"</h1>
            <div class="card">
                <p>{move || format!("Klicks: {}", count.get())}</p>
            </div>
            <button type="button" on:click={move || count.update(|n| *n += 1)}>
                "Zähler erhöhen"
            </button>
        </main>
    };
    (view, count)
}

fn main() {
    let (view, _count) = app();
    println!(
        "<!DOCTYPE html><html lang=\"de\"><head><meta charset=\"utf-8\"><style>{APP_CSS}</style></head><body><div id=\"app\">{}</div></body></html>",
        render_to_string(&view)
    );
}
