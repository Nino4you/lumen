# lumen

Facade crate for Lumen, a performance-first web frontend framework in Rust.
It adds no runtime logic of its own: it re-exports the workspace crates
behind a single dependency, so applications import everything from `lumen`
instead of depending on each crate directly:

- `lumen_core` — `signal`, `Signal`, `Computed`, `Effect`, `Scope`, `Resource`, `batch`, `provide_context`, `use_context`
- `lumen_view` — `view!`, `View`, `el`, `text`, `show`, `for_each`, `keyed_list`, `error_boundary`, `portal`, `NodeRef`, `render_to_string` / `render_to_writer`
- `lumen_web` — `mount`, `hydrate`, `Mount`
- `lumen_router` as `lumen::router` and `lumen_i18n` as `lumen::i18n`

Lumen uses fine-grained signals instead of a virtual DOM: the renderer
binds one effect per text/attribute node, so an update rewrites only the
nodes that read the changed signal. The same view tree renders on the
server (SSR string rendering) and in the browser (WASM).

## Example

```rust
use lumen::{signal, view};

let count = signal(0i64);

let ui = view! {
    <main>
        <p>{move || format!("Clicked {} times", count.get())}</p>
        <button type="button" on:click={move || count.update(|n| *n += 1)}>
            "Increment"
        </button>
    </main>
};
```

Components are plain functions returning a `View`; see the root
[`README.md`](../../README.md) and [`docs/`](../../docs/) for the full
workspace layout, routing, hydration, and i18n primitives.
