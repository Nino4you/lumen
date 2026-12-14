# WASM DOM Rendering, Hydration & Dev-Server (`lumen-web`)

`lumen-web` mounts or hydrates a `View` once inside an owned `Scope`, binding one `Effect` per reactive node or attribute. Dropping the returned `Mount` disposes the root `Scope` and removes all effects, DOM event listeners, portals, and `NodeRef` handles.

## Mounting vs. Hydrating

- **`mount(view, &container) -> Mount`** (`wasm32`; native takes `container_selector: &str` and exercises `render_to_string`):
  - Builds DOM elements/text nodes, attaches listeners and reactive effects, appends to `container`, and flushes queued `on_mount` callbacks after DOM insertion.
- **`hydrate(view, &container) -> Mount`**:
  - Walks existing SSR child nodes inside `container` using a sibling cursor (`first_child` / `next_sibling`):
    - Matching `Element` tags are reused in place (attaching dynamic bindings, `class:`, `style:`, listeners, `NodeRef`, and `on_mount`).
    - Merged SSR text nodes (e.g. `"prefix: 5"` rendered for `"prefix: " {count}`) are split with `Text::split_text` so the dynamic suffix binds cleanly without recreating nodes.
    - `Show`, `DynamicView`, and `KeyedList` hydrate their initial SSR branch/rows from the cursor, insert a thin text anchor, and attach their reconcilers pre-seeded with the hydrated state.
    - Any mismatched subtree falls back to fresh DOM creation at the cursor.

## DOM Features

- **`NodeRef` + `on:mount`**:
  - Attach via `view! { <input ref={nr} on:mount={...} /> }` or `ElementBuilder`.
  - On `wasm32`: `node_ref_element(&nr) -> Option<web_sys::Element>`, `node_ref_focus(&nr) -> bool`.
  - `on:mount` fires after elements are attached to the container/parent; `Scope::dispose()` clears `NodeRef`.
- **Portals**: `portal("#modal-root", child)` mounts `child` into the matching selector (or `body`), flushes its `on_mount` hooks, and removes portaled nodes when the owning `Scope` disposes.
- **Controlled Elements**:
  - `<input>`, `<textarea>`, `<select>` support `value` two-way sync via `on:input` / `on:change`.
  - `<dialog>` with `BoundBool` `"open"` syncs via `showModal()` / `close()`.
  - `<a data-lumen-link>` (from `lumen::router::link` / `nav_link`) automatically calls `prevent_default()` on click.

## Dev-Server (`scripts/dev_server.py`)

Requires `wasm32-unknown-unknown` target and `wasm-bindgen-cli`:

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli

# POSIX
./scripts/dev.sh --example todo-app --port 8080

# Windows PowerShell
.\scripts\dev.ps1 -Example todo-app -Port 8080
```

Options:
- `--example <name>` (`-Example` in PowerShell): directory under `examples/` (default `todo-app`).
- `--port <n>` (`-Port`): localhost port (default `8080`).
- `--release` (`-Release`): builds with `--release` and runs `wasm-opt -Oz` automatically if present on `PATH`.
- Serves `target/dist-<example>` with `application/wasm` MIME type, SPA fallback to `index.html`, and auto-reload via `/__lumen_version`.
