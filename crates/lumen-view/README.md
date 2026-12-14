# lumen-view

View tree builders and server-side string rendering.

## Purpose

`lumen-view` defines the view tree for Lumen: plain data describing UI,
built with a readable builder API. A `View` is just data — there is no
virtual DOM. The WASM renderer (`lumen-web`) turns the tree into DOM nodes
once and then updates only signal-bound text and attribute nodes (one
effect per binding), while `render_to_string` turns the same tree into HTML
for SSR and tests. Both paths walk the same tree, so what you test is what
you ship. Components are plain functions returning a `View`:
`fn(...) -> View`.

## Example

```rust
use lumen_core::signal;
use lumen_view::{el, text, render_to_string};

let name = signal("Welt".to_string());
let v = el("p")
    .class("greeting")
    .child(text("Hallo "))
    .child(name.clone())
    .build();
assert_eq!(
    render_to_string(&v),
    "<p class=\"greeting\">Hallo Welt</p>"
);
```

Repeated `.class(...)` calls merge into a single `class` attribute, and
`.child(...)` accepts anything that converts into a `View` — fixed text,
a `Signal<String>` (rendered as a dynamic text node), or a built element.

## Lists: `each`, `fragment`, and `each_signal`

For static collections, `each(items, key, render)` builds one `View` per
item, in iteration order, and returns it as a fragment — no wrapper
element is added:

```rust
use lumen_view::{each, el, render_to_string};

let labels = ["Alpha", "Beta"];
let v = el("ul")
    .child(each(labels, |label| *label, |label| {
        el("li").child(label).build()
    }))
    .build();
assert_eq!(
    render_to_string(&v),
    "<ul><li>Alpha</li><li>Beta</li></ul>"
);
```

`fragment(children)` groups several views without a wrapper element, and
`each` is built on the same idea. Note the limits of the current API:
`each` takes a snapshot of `items` at call time — changing the source
collection afterwards requires rebuilding the view. Keys must be unique
within one call (checked in debug builds) but are not stored in the tree
or rendered into the HTML.

For reactive data, `each_signal(items)` takes a
`Signal<Vec<(String, View)>>` — `(key, row view)` entries in order — and
returns a `View::KeyedList`. The keys are identity only and are never
rendered; server-rendered output matches the equivalent `fragment`. Use
`each_signal` when the rows themselves come from a signal, and `each` /
`fragment` for static collections.

## Documentation

API documentation: <https://docs.rs/lumen-view>

## License

MIT — see [LICENSE](../../LICENSE).
