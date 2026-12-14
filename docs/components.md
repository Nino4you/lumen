# Components — `lumen-material`

Source: `crates/lumen-material/src/components.rs`. All components are plain
functions returning `View` (no VDOM; SSR and WASM rendering walk the same
tree). They emit semantic CSS classes only — styling lives in
`lumen_material::MATERIAL_CSS` (CSS variables from `Palette`), so switching
the palette never touches component code.

Re-exported at the crate root (`lumen_material::{app_bar, body, button, card,
chip, headline, text_field, ButtonVariant}`) and also available under
`lumen_material::components::…`.

Rendered HTML below is `render_to_string` output (current signal values
included, text/attribute values escaped).

## `button` + `ButtonVariant`

```rust
pub enum ButtonVariant { Filled, Tonal, Outlined, Text }

pub fn button(
    label: impl Into<View>,
    variant: ButtonVariant,
    on_click: impl Fn() + 'static,
) -> View
```

`label` is anything `Into<View>`: `&str`/`String` (static text) or
`Signal<String>` (dynamic caption). The handler is stored on the element,
not rendered as an HTML attribute; the element always gets
`type="button"`.

| Variant | CSS class (on `<button>`) |
| --- | --- |
| `Filled` | `md-btn md-btn-filled` |
| `Tonal` | `md-btn md-btn-tonal` |
| `Outlined` | `md-btn md-btn-outlined` |
| `Text` | `md-btn md-btn-text` |

```rust
button("Speichern", ButtonVariant::Filled, || {})
```

```html
<button type="button" class="md-btn md-btn-filled">Speichern</button>
```

The other variants render identically except for the second class, e.g.
`button("Abbrechen", ButtonVariant::Text, || {})` →
`<button type="button" class="md-btn md-btn-text">Abbrechen</button>`.

## `card`

```rust
pub fn card(child: View) -> View
```

Takes a `View` directly (not `Into<View>`), so compose it from other
components. CSS class: `md-card` on a `<div>`.

```rust
card(body("Text"))
```

```html
<div class="md-card"><p class="md-body">Text</p></div>
```

## `app_bar`

```rust
pub fn app_bar(title: impl Into<String>) -> View
```

CSS classes: `md-app-bar` on `<header>`, `md-app-bar-title` on the inner
`<span>`.

```rust
app_bar("Lumen")
```

```html
<header class="md-app-bar"><span class="md-app-bar-title">Lumen</span></header>
```

## `chip`

```rust
pub fn chip(label: impl Into<String>, selected: bool) -> View
```

CSS class: `md-chip` on a `<span>`, plus `md-chip-selected` when `selected`.
Selected state is also exposed as `aria-selected`.

```rust
chip("Mathe", true)   // selected
chip("Mathe", false)  // unselected
```

```html
<span class="md-chip md-chip-selected" aria-selected="true">Mathe</span>
<span class="md-chip" aria-selected="false">Mathe</span>
```

## `text_field`

```rust
pub fn text_field(label: &str, value: Signal<String>, on_input: impl Fn(String) + 'static) -> View
```

CSS classes: `md-field` on `<label>`, `md-field-label` on the `<span>`,
`md-field-input` on `<input type="text">`. The `value` is a bound attribute
rendered from the signal's current value; `<input>` is a void element, so it
has no closing tag.

```rust
use lumen_core::signal;
let name = signal("Ada".to_string());
text_field("Name", name, |v| { /* handle input */ })
```

```html
<label class="md-field"><span class="md-field-label">Name</span><input class="md-field-input" type="text" value="Ada"></label>
```

Caveat (as in the source): `on_input` is currently accepted but dropped
(`let _ = on_input;`) — the renderer dispatch for typing is a scaffold TODO
(see `docs/ROADMAP_100.md`). The value binding itself works server- and
DOM-side; do not rely on the callback firing yet.

## `headline`

```rust
pub fn headline(s: impl Into<String>) -> View
```

CSS class: `md-headline` on an `<h1>`.

```rust
headline("Willkommen")
```

```html
<h1 class="md-headline">Willkommen</h1>
```

## `body`

```rust
pub fn body(s: impl Into<String>) -> View
```

CSS class: `md-body` on a `<p>`.

```rust
body("Ein Absatz Text.")
```

```html
<p class="md-body">Ein Absatz Text.</p>
```
