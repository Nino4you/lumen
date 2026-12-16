# lumivy-view

Declarative `view!` macro, view tree data structures, reactive control flow, and fast SSR rendering.

Both WASM DOM mounting/hydration (`lumivy-web`) and server rendering (`render_to_string`, `render_to_writer`, `render_into_buf`) walk the same `View` tree.

## Example

```rust
use lumivy_core::signal;
use lumivy_view::{render_to_string, view};

let name = signal("Welt".to_string());
let v = view! { <p class="greeting">"Hallo " {name}</p> };
assert_eq!(render_to_string(&v), "<p class=\"greeting\">Hallo Welt</p>");
```

## Reactive Helpers

- Conditional: `show(cond, || ...)` and `show_or(cond, || ..., || ...)`
- Keyed lists: `for_each(items, key, render)` and `keyed_list(rows, key, render)` (plus static `each`, `fragment`, `when`)
- Dynamic subtrees: `dyn_view(|| ...)`, `suspense`, `suspense_resource`, `error_boundary` (panics and `Result`s, reactive), `try_view`
- Async SSR streaming: `suspense_future`, `render_to_async_writer` over `AsyncWrite`
- Refs & portals: `NodeRef`, `portal(selector, child)`

See [`docs/views.md`](../../docs/views.md) and <https://docs.rs/lumivy-view>.

## License

MIT — see [LICENSE](../../LICENSE).
