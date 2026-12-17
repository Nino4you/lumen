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

## Resumable signals

Use `resumable_signal(initial)` instead of `signal(initial)` for state
that should survive from server rendering into hydration. The server writes
the current values, in creation order, into the marker's `data-state`
attribute as a JSON array of JSON-encoded values. In the browser the island
component runs with those values instead of the initial fallbacks.

```rust
use lumivy::{island, render_to_string, resumable_signal, view, View};

fn counter(start: i64) -> View {
    let initial = if cfg!(target_arch = "wasm32") { 0 } else { start };
    let n = resumable_signal(initial);
    view! { <button on:click={move || n.update(|v| *v += 1)}>{n}</button> }
}

let page = view! { <main>{island("counter", 5i64, counter)}</main> };
let html = render_to_string(&page);
assert!(html.contains(r#"data-state="[&quot;5&quot;]"#));
```

`T` must implement `Transfer`. Only resumable signals in islands get a
`data-state` attribute; plain `signal` values stay client-local. Values
are captured when the component returns, so create resumable signals
directly while building the component and finish mutating them before
returning. Signals created inside deferred view closures (`show`,
`dyn_view`, keyed lists) are not captured.

Nested islands share the outer island's state sequence and only the outer
marker carries `data-state`. Lazy islands restore state across the async
factory and across future polls, so a `#[lumivy::lazy]` component in its
own chunk resumes after its code and data have loaded. Malformed `data-state` arrays log a warning and start from the initial
values; a single entry that does not decode for its signal silently falls
back to that signal's initial value.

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
Each held event remembers the target's state at event time, and replay
restores it before dispatching: `value` for form controls except file
inputs, `checked` for checkboxes and radios, and the full selected flags
for `<select multiple>`. Checkbox, radio and file clicks through the input,
its `<label>`, or descendants of the label run natively so the checked state
or file chooser works; their `change`/`input` event is held and replayed.
Held clicks and submits have
their default action prevented and run it once on replay. The queue is
bounded to 64 events; when full, the oldest event is dropped and one
warning is printed. Signals and effects the future creates belong to the
island.

Removing or replacing an island marker disposes its root scope, releasing
its effects, event listeners, observers and cleanup callbacks. Moving a
mounted island within the document keeps it alive. A pending lazy load is
cancelled and its held events are discarded. Dropping the Rust task also
drops any pending `fetch_text` future, which aborts its HTTP request with
`AbortController`. A failed interaction island retries on the next interaction;
other strategies are picked up again by `rescan_islands()`.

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

Resumability is experimental in 0.4: islands can resume serialized signal
state and load their component code from split chunks. See the
[roadmap](ROADMAP.md) for what remains before 1.0.
