# Lumivy Lens

Lens shows what an interaction costs and where that work comes from. It
has two parts. Update contracts work in every native test. Traces need the
`lens` feature.

## Update contracts

`testing::mount` renders a view into a native DOM with the browser's
reconciler and counts every DOM operation. `assert_updates!` checks the
operations of one interaction. Every counter not named must stay 0.

```rust
use lumivy::{assert_updates, signal, testing, view};

let count = signal(0);
let ui = testing::mount(&view! {
    <button id="inc" on:click={move || count.update(|n| *n += 1)}>"+"</button>
    <p>{count}</p>
});
assert_updates!(ui, ui.click("inc").unwrap(), text_writes = 1);
```

The counters are `elements`, `texts`, `text_writes`, `attr_writes`,
`class_writes`, `style_writes`, `inserts` and `removes`. Update counts
match the browser. Creation counts can differ, because the browser clones
compiled templates where the native DOM builds plain elements.

## Traces

Enable the feature in tests only:

```toml
[dev-dependencies]
lumivy = { version = "0.3", features = ["lens"] }
```

With `lens`, `signal`, `effect`, `Effect::new`, `computed` and
`Computed::new` remember the source line that created them. Every element
built by `view!` remembers the line of its tag, and every element built
with `el` the line of that call. Renderer effects that keep a DOM node in
sync are reported as `binding` with the line of the element they belong
to.
`lens::trace` records which signals changed and which effects and
computeds ran. `TestMount::trace` returns the DOM operations and the trace
of one interaction together. A broken update contract prints the trace.

```text
update contract broken for `ui.click("inc").unwrap()`:
  text_writes: expected 0, got 1
reactive work (lens):
set  signal   tests/app.rs:5:17
run  binding  tests/app.rs:8:10
```

`Trace::to_json` writes a stable format for tools and coding agents:

```json
{"lens":1,"events":[
  {"event":"set","origin":"tests/app.rs:5:17"},
  {"event":"run","kind":"binding","origin":"tests/app.rs:8:10"}
]}
```

Element origins are recorded by the native renderer that tests use. The
browser renderer does not record them yet, so the overlay shows counts
and highlights but no source lines.

## Browser overlay

A browser build with `lens` shows an overlay after the first `mount_app`,
`hydrate_app`, `mount` or `hydrate`. Every element whose DOM changes
flashes, and a panel in the corner counts the DOM updates since the last
user input and in total. Alt+Shift+L hides and shows it. The overlay
watches the page with a `MutationObserver` and draws into its own fixed
layer, so it does not touch the app's DOM. Use it in development builds
only:

```sh
cargo build --target wasm32-unknown-unknown --features lumivy/lens
```

## Cost

Without the feature no Lens code is compiled, and CI fails if a default
build of the demo enables it. With the feature, each signal write and
each effect run checks one thread-local flag, every element stores its
origin, and `view!` skips its compact constructors for the three most
common element shapes. Recording happens only
inside `trace`. Leave the feature off in release builds.
