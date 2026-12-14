# web-sys feature-audit

Audit only — no `Cargo.toml` or code was changed for this document.
Versions in `Cargo.lock`: `web-sys 0.3.107`, `wasm-bindgen 0.2.130`,
`js-sys 0.3.107` (transitive via `web-sys`; no crate depends on
`js-sys` directly, and no `.rs` file uses `js_sys::`).

## Method (grep commands run)

```sh
grep -rn --include='*.toml' --include='*.rs' \
  -E 'web-sys|web_sys|wasm-bindgen|wasm_bindgen|js-sys|js_sys' \
  Cargo.toml crates examples
grep -rn --include='*.rs' -E 'HtmlElement|PopStateEvent|web_sys::Event|\
web_sys::Node|web_sys::Element|web_sys::Document|CharacterData' crates examples
cargo tree --target wasm32-unknown-unknown -e features -i web-sys
cargo check -p lumen-web -p lumen-router -p lumen-demo \
  --target wasm32-unknown-unknown   # passes (exit 0), pre-change state
```

Feature-to-feature deps below are from the resolved
`web-sys-0.3.107/Cargo.toml` in the cargo registry, and method gates
from its `src/features/gen_*.rs` doc comments.

## Inventory: every `Cargo.toml`

| Manifest | web-sys declared? |
|---|---|
| `Cargo.toml` (workspace) | No dependencies at all (members, lints, release profile only) |
| `crates/lumen-web/Cargo.toml:16` | wasm32-only: `Window, Document, Element, Node, Text, HtmlElement, Event, EventTarget` (8) |
| `crates/lumen-router/Cargo.toml:12` | wasm32-only: `Window, History, Location, PopStateEvent, EventTarget` (5) |
| `examples/demo/Cargo.toml:14` | wasm32-only: `web-sys = "0.3"`, **no features** (= `default = ["std"]` only in web-sys 0.3.107) |
| `crates/lumen/Cargo.toml` | None (path deps only; re-exports `lumen_web::mount`, `crates/lumen/src/lib.rs:21`) |
| `crates/lumen-core/Cargo.toml` | None |
| `crates/lumen-view/Cargo.toml` | None |
| `crates/lumen-material/Cargo.toml` | None |

All three web-sys/wasm-bindgen deps are already correctly scoped to
`[target.'cfg(target_arch = "wasm32")'.dependencies]`, so native
builds/tests never compile them. `lumen-core`, `lumen-view`,
`lumen-material` contain zero `wasm32`-cfg and zero `web_sys` tokens
— keep it that way (`lumen-view` must stay web-sys-free for SSR).

Directly named union across the workspace (11):
`Window, Document, Element, Node, Text, HtmlElement, Event,
EventTarget, History, Location, PopStateEvent`.

## Code grep: actual usage

Only three `.rs` files use `web_sys` (9 hits incl. 1 comment in
`crates/lumen-web/tests/native_mount.rs:3`):

| File | Explicit tokens | Implicit (method receivers/returns) |
|---|---|---|
| `crates/lumen-web/src/lib.rs` | `Element` :24, `Document` :45, `Node` :45, `window()` :25 | `Document`/`Text`/`CharacterData`/`Node`/`EventTarget` methods (below) |
| `crates/lumen-router/src/lib.rs` | `window()` :124,141,151,156 only | `Location` (`.location().pathname()`), `History` (`.history().push_state_with_url()`), `EventTarget` (`.add_event_listener_with_callback`) |
| `examples/demo/src/lib.rs` | `window()` :38 only | `Document` (`.document()`), `Element` (`.get_element_by_id()` :40 → `Option<Element>`, fed to `lumen::mount(&view, &app)` :41) |

Zero occurrences in any `.rs` file: `HtmlElement`,
`PopStateEvent`, `web_sys::Event`, `CharacterData`, `CssStyleDeclaration`.

### `crates/lumen-web/src/lib.rs` — feature → API

| Feature | Needed for | Lines |
|---|---|---|
| `Window` | `web_sys::window()` (free fn is `cfg(feature = "Window")`); `.document()` receiver | 25 |
| `Document` | `&web_sys::Document` param; `window().document()` (`cfg(feature = "Document")`); `create_element`/`create_text_node` receivers | 25, 45, 48, 50, 65 |
| `Element` | `&web_sys::Element` pub param of `mount`; `create_element` return (`Document+Element`); `el.set_attribute(...)` | 24, 65, 69, 72, 78 |
| `Text` | `doc.create_text_node(...)` return (`Document+Text`); `.set_data()` via `Text: CharacterData` | 48, 50, 55 |
| `Node` | `Vec<web_sys::Node>` return ("named" type); `append_child(&n)` on `Node`; `Text`/`Element → Node` via `.into()` | 45, 29, 48, 58, 93, 96 |
| *(transitive)* `CharacterData` | `text.set_data(&sig.get())` — pulled by `Text` (`Text => CharacterData, Node, EventTarget`) | 55 |
| *(transitive)* `EventTarget` | `el.add_event_listener_with_callback("click", …)` — `Element extends EventTarget`; pulled by `Window`/`Document`/`Element`/`Node`/`Text` | 88 |
| `HtmlElement` | **nothing** — no named type, no `dyn_into::<HtmlElement>`, `create_element` returns `Element` | — |
| `Event` | **nothing** — click closure is `Box<dyn FnMut()>` with no event argument (:87); `unchecked_ref()` (wasm-bindgen `JsCast`) bypasses the event type | 87–88 |

### `crates/lumen-router/src/lib.rs` — feature → API

| Feature | Needed for | Lines |
|---|---|---|
| `Window` | `web_sys::window()` | 124, 141, 151, 156 |
| `Location` | `w.location()` (`cfg(feature = "Location")`) then `.pathname()` | 125, 152 |
| `History` | `w.history()` (`cfg(feature = "History")`) then `.push_state_with_url(&JsValue::NULL, "", Some(path))` | 143–144 |
| *(transitive)* `EventTarget` | `w.add_event_listener_with_callback("popstate", …)` — `Window extends EventTarget`; pulled by `Window` itself | 157 |
| `PopStateEvent` | **nothing** — listener registered by the string `"popstate"` with a `FnMut()` closure (:149–155); the type is never named, never cast to, `.state()` never read | 149–157 |
| `EventTarget` (explicit) | redundant — already transitive via `Window` | — |

### `examples/demo/src/lib.rs` — feature → API

| Feature | Needed for | Lines |
|---|---|---|
| `Window` | `web_sys::window()` | 38 |
| `Document` | `window.document()` (`cfg(feature = "Document")`) | 39 |
| `Element` | `doc.get_element_by_id("app")` returns `Option<Element>` (`Document+Element`); passed to `lumen::mount` whose wasm signature takes `&web_sys::Element` | 40–41 |

**Finding (main risk):** the demo declares *no* features, so
`Window`/`Document`/`Element` reach it only through Cargo feature
unification with `lumen-web`/`lumen-router` (visible in
`cargo tree -e features -i web-sys`: demo is a *consumer* of
features declared by `lumen-web`/`lumen-router`, never a source).
It compiles today only because `lumen` re-exports both crates.
If those manifests were trimmed differently, or the demo's mount
call changed, this breaks silently at the integration point.

## Transitive feature deps (web-sys 0.3.107)

```
Window        => EventTarget
Document      => EventTarget, Node
Element       => EventTarget, Node
Node          => EventTarget
Text          => CharacterData, EventTarget, Node
CharacterData => EventTarget, Node
HtmlElement   => Element, EventTarget, Node
PopStateEvent => Event
History, Location, Event => (none)
default       => std        (no API types)
```

So `EventTarget` is already implied by every crate that declares
any of `Window`/`Document`/`Element`/`Node`/`Text`.

## Minimization proposal (NOT applied — needs an integration ticket)

```toml
# crates/lumen-web/Cargo.toml  (drop HtmlElement, Event, explicit EventTarget)
web-sys = { version = "0.3", features = ["Window", "Document", "Element", "Node", "Text"] }

# crates/lumen-router/Cargo.toml  (drop PopStateEvent, explicit EventTarget)
web-sys = { version = "0.3", features = ["Window", "History", "Location"] }

# examples/demo/Cargo.toml  (add the features it actually uses)
web-sys = { version = "0.3", features = ["Window", "Document", "Element"] }
```

Result: named union 11 → 7 (`Window, Document, Element, Node, Text,
History, Location`). Absolute transitive minimum is 6 — `Node` could
also go in `lumen-web` (implied by `Document`/`Element`/`Text`), but
`build()` names `Vec<web_sys::Node>` (lib.rs:45), so keeping it
explicit is the readable choice (repo priority: performance >
readability; a redundant-but-named feature costs nothing at runtime).

Expected benefit is compile time / rmeta size and a smaller
accidental API surface, **not** binary size: unused web-sys types
are extern bindings that dead-code elimination already drops.

### When to add features back (do not pre-declare)

| Future code | Add |
|---|---|
| Handler receives the event (`FnMut(Event)`, `MouseEvent`, …) | `Event` (+ that event type) |
| `on_popstate` reads `event.state()` | `PopStateEvent` |
| `el.style()`, `.focus()`, `dyn_into::<HtmlElement>` | `HtmlElement` (+ `CssStyleDeclaration` for style) |
| Forms (planned in `docs/forms.md`, not in code today) | `HtmlInputElement`, `HtmlTextAreaElement` (+ `Event` for `dyn_into`) |

## Verification for the integration ticket

Feature unification can mask a too-small list when building the
whole workspace, so check each crate alone:

```sh
cargo check -p lumen-web    --target wasm32-unknown-unknown
cargo check -p lumen-router --target wasm32-unknown-unknown
cargo check -p lumen-demo   --target wasm32-unknown-unknown
cargo tree --target wasm32-unknown-unknown -e features -i web-sys
cargo test  -p lumen-web -p lumen-router   # native path unaffected (cfg-gated deps)
```

This audit itself only ran the pre-change wasm `cargo check`
above (exit 0) plus greps/`cargo tree`; the proposed lists are
derived from web-sys' own `cfg(feature = …)` gates, not yet
compile-verified. Per `AGENTS.md` rule 1, the `Cargo.toml` edits
above must be their own ticket — they were not made here.
