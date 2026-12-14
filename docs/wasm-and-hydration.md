# WASM, Hydration, `lumen-cli` & Size Optimization (`lumen-web`)

`lumen-web` mounts or hydrates a `View` once inside an owned `Scope`, binding one `Effect` per reactive node or attribute. Dropping the returned `Mount` disposes the root `Scope` and removes all effects, DOM event listeners, portals, and `NodeRef` handles.

## Mounting vs. Hydrating

- **`mount(view, &container) -> Mount`** (`wasm32`; native takes `container_selector: &str` and exercises `render_to_string`):
  - Builds DOM elements/text nodes, attaches listeners and reactive effects, appends to `container`, and flushes queued `on_mount` callbacks after DOM insertion.
- **`hydrate(view, &container) -> Mount`**:
  - Walks existing SSR child nodes inside `container` using a sibling cursor (`first_child` / `next_sibling`):
    - Matching `Element` tags are reused in place (attaching dynamic bindings, `class:`, `style:`, listeners, `NodeRef`, and `on_mount`).
    - Merged SSR text nodes (e.g. `"prefix: 5"` rendered for `"prefix: " {count}`) are split with `Text::split_text` so the dynamic suffix binds cleanly without recreating nodes.
    - `Show`, `DynamicView`, and `KeyedList` hydrate their initial SSR branch/rows from the cursor, insert a thin text anchor, and attach their reconcilers pre-seeded with the hydrated state. Subsequent keyed list updates use longest-increasing-subsequence (LIS) reconciliation for minimal DOM moves (e.g. `swap(1, 998)` across 1,000 rows performs only 2 `insertBefore` calls).
    - Any mismatched subtree falls back to fresh DOM creation at the cursor.

## SSR Data Transfer (`SsrData` + Hydrated Resources)

Skip duplicate initial client fetches after SSR by serializing preloaded payloads into HTML (`examples/fullstack-app` demonstrates the full flow):

- **Server**: populate `SsrData::new()` (`insert(key, value)`), provide it inside `with_ssr_scope(|| { provide_ssr_data(ssr.clone()); ... })`, and embed `ssr.to_script_tag()` (`<script id="__lumen_ssr_data__" type="application/json">...</script>` with `<`/`>`/`&` JSON-escaped against `</script>` breakout).
- **Client**: read with `lumen::read_ssr_data()`, call `provide_ssr_data(ssr)` in the hydration `Scope`, and create resources via `create_hydrated_resource(key, source, decode, fetcher)` (or `create_resource_with_initial`). The first read consumes the entry and skips `fetcher`, while subsequent `source` changes or `.refetch()` fetch normally.

## DOM Features

- **`NodeRef` + `on:mount`**:
  - Attach via `view! { <input ref={nr} on:mount={...} /> }` or `ElementBuilder`.
  - On `wasm32`: `node_ref_element(&nr) -> Option<web_sys::Element>`, `node_ref_focus(&nr) -> bool`.
  - `on:mount` fires after elements are attached to the container/parent; `Scope::dispose()` clears `NodeRef`.
- **Portals**: `portal("#modal-root", child)` mounts `child` into the matching selector (or `body`), flushes its `on_mount` hooks, and removes portaled nodes when the owning `Scope` disposes.
- **Controlled Elements**:
  - `<input>`, `<textarea>`, `<select>` support `value` two-way sync via a bound `value` attribute plus `on:input` / `on:change` handlers, or `bind:value={sig}` (`<input>`/`<textarea>`/`<select>`, `Signal<String>` only), which writes the signal on each input event and syncs the `value` property on updates.
  - `<input type="checkbox">` supports `bind:checked={sig}` (`Signal<bool>` only): the signal drives the `checked` attribute and the `checked` property, and each `change` event toggles the signal. A bound `checked` attribute (`checked={sig}`) also syncs the `checked` property on every update, so programmatic changes apply after user interaction and after `form.reset()`.
  - `<dialog>` with `BoundBool` `"open"` syncs via `showModal()` / `close()`.
  - `<a data-lumen-link>` (from `lumen::router::link` / `nav_link`) automatically calls `prevent_default()` on click.

## Rust CLI (`lumen-cli`) & Dev-Server

Requires `wasm32-unknown-unknown` target and `wasm-bindgen-cli`:

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli

# Built-in zero-dependency Rust CLI (new / dev / build):
cargo run -p lumen-cli -- new my-app
cargo run -p lumen-cli -- dev --example todo-app --port 8080
cargo run -p lumen-cli -- build --example demo --release

# Or run the fullstack SSR + Hydration showcase:
cargo run -p lumen-cli -- build --example fullstack-app --release
cargo run --manifest-path examples/fullstack-app/Cargo.toml -- --port 8090
```

Passing `--release` uses `[profile.wasm-release]` (`opt-level = "z"`, `lto = true`, `strip = true`, `panic = "abort"` — shrinking `lumen_demo_bg.wasm` to **87,341 bytes raw / 32,482 bytes gzip**) and automatically runs `wasm-opt -Oz` with before/after byte savings when installed on `PATH` (pass `--no-opt` to skip). `lumen dev` uses Server-Sent Events (`/__lumen_events` with `/__lumen_version` polling fallback) for instant browser reload after rebuilds.

`lumen build` and `lumen dev` copy static assets into the output folder: files next to `index.html` with an asset extension (`style.css`, images, fonts, `.webmanifest`, `.txt`, `.xml`) and everything in a `public/` folder, keeping its subfolders. Link them as usual, e.g. `<link rel="stylesheet" href="style.css">`; changes to them trigger a live reload.

The standalone Python wrapper (`scripts/dev_server.py`, `scripts/dev.ps1`, `scripts/dev.sh`) remains available with the same `--example`, `--port`, and `--release` flags.
