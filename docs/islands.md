# Islands

An island is an interactive part of a page that is otherwise static HTML.
The server renders the whole page; the browser hydrates only the islands.
Text, layout and everything else around them never runs as WebAssembly,
and the bundle contains only the components you register.

Use islands for content pages (docs, blogs, shops, landing pages) with a
few interactive widgets. For an app where most of the page reacts to
state, hydrate the whole app with `hydrate_app` instead.

## Server

Wrap each interactive component with `island(name, props, component)`.
`props` is any [`Transfer`](../crates/lumivy-core/src/transfer.rs) value;
the server writes it into the page and the browser reads it back.

```rust
use lumivy::{island, island_with, render_to_string, signal, view, HydrateOn, View};

fn counter(start: i64) -> View {
    let n = signal(start);
    view! { <button on:click={move || n.update(|v| *v += 1)}>{n}</button> }
}

let page = view! {
    <article>
        <h1>"Static heading"</h1>
        {island("counter", 5i64, counter)}
        {island_with("counter", 10i64, HydrateOn::Visible, counter)}
    </article>
};
let html = render_to_string(&page);
assert!(html.contains(r#"<lumivy-island data-island="counter" data-props="5" style="display:contents">"#));
```

The marker is a `<lumivy-island>` element with `display:contents`, so it
does not change the layout.

## Browser

Register the same components by name and start:

```rust,ignore
#[wasm_bindgen(start)]
pub fn start() {
    lumivy::islands().add("counter", counter).start();
}
```

`start` returns how many markers it found. Markers added later, for
example by streamed chunks, are picked up by `lumivy::rescan_islands()`.
An unknown name or props that do not decode leave the island as static
HTML and print a warning in the console.

## When an island hydrates

| `HydrateOn` | `data-hydrate` | Hydrates |
| --- | --- | --- |
| `Load` (default) | none | right after `start` |
| `Idle` | `idle` | when the browser is idle (`requestIdleCallback`) |
| `Visible` | `visible` | when the island comes within 200 px of the viewport |
| `Interaction` | `interaction` | on the first pointer, focus, key or input event inside it |

With `Interaction` the event that triggers hydration still reaches the new
handlers: hydration runs synchronously in a capturing listener, before the
event arrives at its target. After hydration the marker gets a
`data-hydrated` attribute, which tests and CSS can use.

## Lazy islands

`add_lazy(name, factory)` takes an async factory instead of a component:
`Fn(Props) -> impl Future<Output = View>`. Use it for a component whose
code loads on first use, such as a `#[lumivy::lazy]` function from code
splitting, or one that needs data before it can hydrate.

```rust,ignore
async fn chart(points: Vec<f64>) -> View { /* ... */ }

lumivy::islands().add_lazy("chart", chart).start();
```

While the future runs, the island holds `click`, `dblclick`, `input`,
`change`, `keydown`, `keyup` and `submit` events that happen inside it.
Once the island is hydrated they are replayed in order, so a click during
loading is not lost. Held clicks and submits have their default action
prevented and run it once on replay. Signals and effects the future
creates belong to the island.

Combine it with `HydrateOn::Interaction` or `HydrateOn::Visible` so the
code loads only when someone needs it.

## Rules

- Each island has its own root scope. Islands do not share context; pass
  what they need as props, or read transferred data with `read_ssr_data`.
- An island inside another island is hydrated by the outer one.
- The component must build the same initial view on server and client,
  as with any hydration.
- Apps that do not use islands pay nothing: the browser code is only
  linked when `islands()` is called.

## Next

Islands are the base for resumability (see the [roadmap](ROADMAP.md)):
the next steps resume serialized signal state instead of re-running
components and bind event handlers from their own code chunks.
