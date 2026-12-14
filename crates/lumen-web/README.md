# lumen-web

WASM DOM renderer for Lumen: mounts a `View` once, then updates only
signal-bound text nodes and attributes (one effect per binding, no VDOM).

On native targets, `mount` falls back to `lumen_view::render_to_string`
(SSR/tests), so the same view tree is testable without a browser.

## Requirements

Building the browser renderer requires the WebAssembly target:

```sh
rustup target add wasm32-unknown-unknown
cargo build -p lumen-web --target wasm32-unknown-unknown
```

## Example

The real `mount` signature differs per target (`#[cfg(target_arch = "wasm32")]`):

```rust
fn view() -> lumen_view::View {
    lumen_view::el("p").child("hi").build()
}

// wasm32: mount(view: &View, container: &web_sys::Element) -> Mount
#[cfg(target_arch = "wasm32")]
fn mount_in_browser() {
    let doc = web_sys::window().unwrap().document().unwrap();
    let container = doc.get_element_by_id("app").unwrap();
    // Keep the returned `Mount` alive for the tree's lifetime:
    // dropping it disposes all effects and (on wasm32) all listeners.
    let _mount = lumen_web::mount(&view(), &container);
}

// native: mount(view: &View, container: &str) -> Mount
// Falls back to lumen_view::render_to_string (SSR/tests); the string
// is discarded here, callers needing it use `render_to_string` directly.
#[cfg(not(target_arch = "wasm32"))]
fn mount_native() {
    let _mount = lumen_web::mount(&view(), "#app");
}
```

## License

MIT
