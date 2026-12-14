# lumivy-web

WASM DOM renderer and cursor-based hydrator for Lumivy: mounts or hydrates a `View` once inside an owned `Scope`, updating only signal-bound text nodes, attributes, dynamic `class:`/`style:` bindings, `Show`/`DynamicView` branches, and keyed `KeyedList` rows.

Dropping the returned `Mount` disposes the root `Scope` and removes all effects, listeners, portals, and `NodeRef` handles. On native targets, `mount` and `hydrate` fall back to `lumivy_view::render_to_string`.

## Requirements

```sh
rustup target add wasm32-unknown-unknown
cargo build -p lumivy-web --target wasm32-unknown-unknown
```

## Example

```rust
use lumivy_view::{view, View};

fn app() -> View {
    view! { <p>"hi"</p> }
}

// On wasm32:
// let _mount = lumivy_web::mount(&app(), &container);
// or hydrate existing SSR HTML:
// let _mount = lumivy_web::hydrate(&app(), &container);

#[cfg(not(target_arch = "wasm32"))]
let _mount = lumivy_web::mount(&app(), "#app");
```

See [`docs/wasm-and-hydration.md`](../../docs/wasm-and-hydration.md).

## License

MIT
