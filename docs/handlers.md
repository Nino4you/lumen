# Experimental handler-level resumability

Handler regions are an experimental, opt-in alternative to islands for small
interactions. They avoid re-running a component on the client: the page ships
only explicitly serializable state, and the handler code loads from its own
split chunk on the first event.

```rust
use lumivy::{handler, lazy, handlers, view, View};

#[lazy]
pub fn greet_handler(state: String) -> View {
    view! { <p class="greeting">"Hallo "{state}"!"</p> }
}

fn page() -> View {
    handler(
        "greet",
        "Welt".to_string(),
        view! { <button>"Begrüßen"</button> },
    )
}
```

`handler(name, state, child)` renders a `<lumivy-handler>` region that listens
for `click`; `handler_on(name, event, state, child)` selects another DOM event.
The state is encoded with `Transfer` into `data-state`. Register the matching
handler in the browser entry:

```rust,ignore
#[wasm_bindgen(start)]
pub fn start() {
    lumivy::handlers().add_lazy("greet", greet_handler).start();
}
```

In a `--split` build the `#[lazy]` handler body lives in
`chunks/greet_handler.wasm` and is requested only on the first event. The
event is prevented from reaching the old markup, a loading attribute is set on
the marker, and the handler's returned view replaces the marker's children.

Limitations of this prototype:

- Handler mounts stay alive until page unload; there is no removal cleanup yet.
- Event replay while the chunk loads is limited to the triggering event.
- Use islands when you need reactive signals, cleanup, or multiple events.
