# Views, `view!` Macro & SSR (`lumen-view`, `lumen-macros`)

`View` is plain data describing UI. Both SSR (`render_to_string`, `render_to_writer`, `render_into_buf`) and DOM rendering/hydration (`lumen-web`) walk the same tree.

## Declarative `view!` Macro

Backed by zero-dependency proc-macro `crates/lumen-macros`:

- **Static literals without view-build allocations**: text literals emit `View::StaticText(&'static str)` and static attributes (including merged `class="..."` attributes) emit `AttrValue::StaticStr(&'static str)`.
- **Fragments & multi-root**: `<><span>"a"</span><span>"b"</span></>` or implicit multi-root inside `view!`.
- **Single-evaluation `{expr}` via 4-tier autoref specialization**:
  1. `T: Into<View>` (`View`, `&str`, `String`, `Signal<String>`, `Computed<String>`, `Option<View>`, `Vec<View>`, `ElementBuilder`, primitive `Signal<i32..bool>` / `Computed<...>`)
  2. `Signal<T: Display + 'static>` -> `View::DynamicText`
  3. `Computed<T: Display + Clone + PartialEq + 'static>` -> `View::DynamicText`
  4. `Fn() -> R + 'static` (`R: Display`) -> `View::DynamicText`
- **Reactive `class:` & `style:`**:
  - `class:active={cond}` accepts `bool`, `Signal<bool>`, `Computed<bool>`, or `Fn() -> bool + 'static`.
  - `style:opacity={val}` / `style:background-color="red"` accepts `&'static str`, `String`, `Signal<String>`, `Computed<String>`, or `Fn() -> String + 'static`. Empty string omits the property.
- **Events**: `on:mount`, `on:click`, `on:input`, `on:submit`, `on:change`, `on:keydown`, `on:blur`, `on:focus`.
- **Refs**: `ref={node_ref}` or `node_ref={node_ref}`.
- **PascalCase components**: `<Card title="Hi"><p>"Body"</p></Card>` or `<ui::Box flag>{child}</ui::Box>` expands to a function call `Card("Hi", child).into()`.

## Builder API (`el`) & HTML Tag Helpers (`html::*`)

`el("button").class("btn").attr("type", "button").bound_bool_attr("disabled", sig).class_toggle("on", move || ok.get()).style_prop("color", move || c.get()).node_ref(nr).on_mount(|| ...).on_click(|| ...).child("OK").build()`

Concise tag shorthands live in `lumen::html::{div, span, p, button, input, ...}`.

## Control Flow, Async, Errors & Portals

- **Conditional**: `show(cond, render)`, `show_or(cond, when_true, when_false)` — memoizes branch bool and disposes old branch `Scope` before removing DOM nodes.
- **Keyed lists**:
  - `for_each(items: Signal<Vec<T>>, key, render)`
  - `keyed_list(rows: Signal<Vec<Signal<T>>>, key, row)` — O(1) per-row updates; minimal DOM moves, preserves node identity and child state across reorders/inserts/deletes.
  - Static lists: `each(items, key, render)`, `fragment(...)`, `when(cond, f)`.
- **Dynamic subtree**: `dyn_view(|| ...)` — replaces subtree and disposes old child `Scope` on signal change.
- **Suspense**: `suspense(is_loading, fallback, content)` and `suspense_resource(resource, fallback, on_error, content)`.
- **Error boundaries**:
  - `error_boundary(render, fallback)` — catches unwinding panics on native/SSR targets.
  - `try_view(Result<View, E>, fallback)` and `error_boundary_reactive(|| -> Result<View, String>, fallback)` — recoverable error UI on both SSR and `wasm32` (`panic = "abort"`).
- **Portals**: `portal(target_selector, child)` — mounts `child` into `target_selector` (e.g. `"#modal-root"`, fallback `body`) on WASM and cleans it up on `Scope::dispose()`; renders inline in SSR.

## Server-Side Rendering (SSR)

- `render_to_string(&view) -> String` (pre-sizes buffer via `estimate_capacity`, escapes text/attrs, skips closing tags on void elements, merges `dyn_classes`/`dyn_styles`).
- `render_to_writer(&view, &mut writer) -> std::io::Result<()>` (streaming writer, byte-identical output to `render_to_string`).
- `render_into_buf(&view, &mut String)` (appends into caller-owned reusable buffer).
- Zero-allocation misses & single-allocation 100-dynamic-node SSR verified by [ssr_alloc_count.rs](../crates/lumen-view/tests/ssr_alloc_count.rs).
