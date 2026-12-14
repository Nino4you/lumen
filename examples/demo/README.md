# Lumen Demo

A counter demonstrating Lumen signals and Material 3 components. A
signal holds the count; clicking the filled button increments it, and an
`Effect` mirrors the count into a label signal bound to a single text
node — a click rewrites only that node, with no re-render (no VDOM).

The rendered page contains:

- an app bar titled `Lumen Demo` (`app_bar`),
- a headline `Hallo von Lumen` (`headline`),
- the current count (see the SSR/WASM differences in the file map below),
- a filled button `Zähler erhöhen` (`button`, `ButtonVariant::Filled`)
  that increments the count by 1.

## Native (SSR) run

From the repository root:

```sh
cargo run -p lumen-demo
```

`-q` suppresses Cargo's own progress messages so stdout is pure HTML:

```sh
cargo run -q -p lumen-demo
```

`main()` prints one complete HTML document to stdout (no server, no
interactivity — the button is a static snapshot and the count is always
`0`). Expected output fragments, verified against the current code:

Start of the document (light-scheme CSS variables, then `MATERIAL_CSS`,
inlined in a `<style>` element):

```html
<!DOCTYPE html><html lang="de"><head><meta charset="utf-8"><style>:root{
--md-primary:#545A92;
--md-on-primary:#FFFFFF;
```

End of the style block and the rendered body:

```html
</style></head><body><div id="app"><header class="md-app-bar"><span class="md-app-bar-title">Lumen Demo</span></header><main class="page"><h1 class="md-headline">Hallo von Lumen</h1><div class="md-card"><p>Klicks: 0</p></div><button type="button" class="md-btn md-btn-filled">Zähler erhöhen</button></main></div></body></html>
```

## WASM build and serve

Prerequisites (not installed by the script): the
`wasm32-unknown-unknown` Rust target
(`rustup target add wasm32-unknown-unknown`), the `wasm-bindgen` CLI
(`cargo install wasm-bindgen-cli`), and `python3`.

From the repository root:

```sh
./scripts/serve-demo.sh           # serves on port 8080 (default)
PORT=1234 ./scripts/serve-demo.sh # custom port
```

Then open <http://localhost:8080> (or the chosen port). The button is
interactive there: each click increments the displayed number.

What the script does, in order:

1. `cd`s to the repository root (relative to the script's location).
2. Builds the demo for WASM:
   `cargo build -p lumen-demo --target wasm32-unknown-unknown --release`
3. Checks for the `wasm-bindgen` CLI; if missing it prints
   `wasm-bindgen CLI not found. Install it with: cargo install wasm-bindgen-cli`
   to stderr and exits with status 1.
4. Generates the JS glue into `dist/`:
   `wasm-bindgen --target web --out-dir dist target/wasm32-unknown-unknown/release/lumen_demo.wasm`
5. Copies the static shell: `cp examples/demo/index.html dist/index.html`
6. Serves `dist/` in the foreground (blocks until interrupted):
   `python3 -m http.server ${PORT:-8080} -d dist`

## File map

| File | Role |
| --- | --- |
| `src/main.rs` | Native/SSR entry point. `app()` builds the view (app bar, `main.page` with headline, a `card` wrapping the `Klicks: N` label, and the increment button) and returns it with the count signal; an `Effect` mirrors the count into the label signal. `main()` prints a full HTML page to stdout: the inline `<style>` (`Palette::for_scheme(Scheme::Light).to_css_vars(":root")` + `MATERIAL_CSS`) plus `render_to_string(&view)` inside `<div id="app">`. |
| `src/lib.rs` | WASM entry point, entirely behind `#[cfg(target_arch = "wasm32")]` (the library is an empty stub on native targets). `#[wasm_bindgen(start)] pub fn start()` builds its own counter view — a `Computed` count string mirrored into a signal via an `Effect` — and mounts it into the `#app` element with `lumen::mount`, leaking the mount handle so bindings stay alive for the page's lifetime. Note it differs slightly from the SSR view: no `card`, no `page` class, and the label starts as a bare `0` (no `Klicks: ` prefix). |
| `index.html` | Static shell served in the WASM build (copied to `dist/index.html`). Contains a pre-generated `<style>` block (light palette variables + `MATERIAL_CSS`; the comment at the top of the file describes regenerating it from `cargo run -q -p lumen-demo`), an empty `<div id="app">`, and a module script that loads the generated glue and starts the app: `import init from "./lumen_demo.js"; init();` — this triggers `start()` in `lib.rs`, which fills `#app`. |
| `Cargo.toml` | Package `lumen-demo`, `publish = false`. The lib target is `crate-type = ["cdylib", "rlib"]` (cdylib for the WASM build); `web-sys` and `wasm-bindgen` are `wasm32`-only dependencies. |
| `../../scripts/serve-demo.sh` | Build-and-serve script described above (lives at the repository root, not in this directory). |
