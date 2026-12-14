# API Naming Audit — Public Names Across Crates

Status: audit only. No code was changed for this document.
Snapshot: 2026-12-14, during parallel work in the same checkout.
Scope: all crates in the workspace (`lumen-core`, `lumen-view`,
`lumen-router`, `lumen-material`, `lumen-web`, facade `lumen`),
plus the workspace example `examples/demo`. Unwired stub files and
unwired example sketches found in the tree are inventoried
separately (§1.7) because parallel tickets were adding them while
this audit ran; re-check before acting on any proposal here.

Constraints taken as given:

- Priorities: Performance > Readability > Design (`AGENTS.md`).
  A shorter name wins only where it is used constantly and its
  meaning is unambiguous at the call site (`el`, `text`, `signal`).
- `AGENTS.md` rule 7: existing public API (`signal`, `Effect`,
  `el`, `render_to_string`, `Palette`, `button`, …) must not be
  renamed or removed by ordinary tickets. Every proposal below is
  therefore classified as **keep**, **add alias**, **deprecate**,
  or **rename only in an intentional breaking release** — never
  "just rename it".

## How breaking-change cost is rated

Cost = internal call sites (best available proxy) × external risk.

Internal counts were taken with a word-boundary grep over `*.rs`
at audit time. They count definitions, comments, tests, and docs
examples, so treat them as upper bounds, not exact call sites.

| Rating | Meaning |
|---|---|
| None | Additive only (new alias/fn/method/re-export). No call site changes. |
| Low | < ~15 `.rs` occurrences, or name is not wired/released yet. Mechanical. |
| Medium | ~15–80 occurrences or common in tests/examples. Needs a codemod pass plus a deprecation cycle if external users exist. |
| High | > ~80 occurrences, core vocabulary, or exhaustive `match` breakage. Do not rename; document or alias. |

External risk is unknown from the repo alone: the workspace is
`0.1.0` with no commits/tags in this checkout, which suggests a
pre-publication scaffold. If any crate is in fact published,
raise every rename by one level and use the alias-then-deprecate
path in §5 instead of a hard rename.

## 1. Inventory of public names

### 1.1 `lumen-core` (`crates/lumen-core/src/lib.rs`)

| Kind | Names |
|---|---|
| Types | `Signal<T>`, `Computed<T>`, `Effect` |
| Free fns | `signal(initial) -> Signal<T>`, `batch(f)` |
| `Signal` methods | `get()` (tracked), `get_untracked()`, `set(v)`, `update(f)` |
| `Computed` methods | `new(f)`, `get()` — no `get_untracked`, no setter |
| `Effect` methods | `new(f)`, `dispose()`; dropping also disposes (`Drop`) |

### 1.2 `lumen-view` (`crates/lumen-view/src/lib.rs`, `each.rs`)

| Kind | Names |
|---|---|
| Types | `View` (`Element`, `Text`, `Dynamic`, `Fragment`, `Empty`), `Element` (public fields `tag`, `attrs`, `children`, `on_click`), `AttrValue` (`Static`, `Bound`), `ElementBuilder` |
| Free fns | `el(tag)`, `text(s)`, `fragment(children)`, `when(cond, f)`, `each(items, key, render)`, `render_to_string(view)` |
| `ElementBuilder` methods | `attr`, `class`, `bound_attr`, `onclick`, `child`, `children`, `child_opt`, `build()` |
| Conversions | `From<&str/String/Signal<String>>` for both `View` and `AttrValue`; this is what makes `.child("hi")`, `.child(sig.clone())`, and `.attr("value", sig)` work |

Note the shape: `el("p").child(..).build()` returns a `View`
(`View::Element(Element { .. })`), not an `Element`. `element()`
as a word appears only in the type names `Element`/`ElementBuilder`.

### 1.3 `lumen-router` (`crates/lumen-router/src/lib.rs`)

| Kind | Names |
|---|---|
| Types | `Params` (= `BTreeMap<String,String>`), `Route` (public `pattern`), `Router` (public `current: Signal<String>`), `MemoryHistory` (public `current`) |
| Free fn | `parse_query(qs) -> Params` |
| `Route` methods | `new(pattern)`, `match_path(path) -> Option<Params>` |
| `Router` methods | `new(patterns)`, `resolve(path) -> Option<(String, Params)>`, `navigate(path)`, `path()` |
| `MemoryHistory` methods | `new(initial)`, `push(path)`, `back()` (no-op stub) |
| `browser` module (wasm32) | `navigate_browser(router, path)`, `on_popstate(router)` |

The same `Params` type is returned for both path params and query
params. There are three verbs for "change the current path":
`Router::navigate`, `MemoryHistory::push`, and direct
`current.set(..)` — plus `browser::navigate_browser`.

### 1.4 `lumen-material` (`crates/lumen-material/src/lib.rs`)

| Kind | Names |
|---|---|
| Modules (all public) | `checkbox`, `components`, `palette`, `switch` |
| Root re-exports | `checkbox`, `switches`, `app_bar`, `body`, `button`, `card`, `chip`, `headline`, `text_field`, `ButtonVariant`, `Palette`, `Scheme`, `surfaces`, `BRAND_SEED`, `SUCCESS_SEED`, `MARKER_SEED`, `SUBJECT_COLORS`, `LIGHT`, `DARK` |
| Const | `MATERIAL_CSS` |
| Components | `button(label, variant, on_click)`, `card(child)`, `app_bar(title)`, `chip(label, selected)`, `text_field(label, value, on_input)`, `headline(s)`, `body(s)`, `checkbox(checked, on_click)`, `switches(checked, on_click)` |
| Enum | `ButtonVariant::{Filled, Tonal, Outlined, Text}` |
| Palette fns/methods | `Palette::for_scheme(scheme)`, `Palette::to_css_vars(selector)`, free fn `surfaces(palette, scheme) -> (&str,&str,&str)` |

Every component is a singular noun function returning `View`,
except `switches` (plural). Every component takes its click
handler as a parameter named `on_click` — but the view builder
method is spelled `onclick` (§3, F6).

### 1.5 `lumen-web` (`crates/lumen-web/src/lib.rs`)

| Kind | Names |
|---|---|
| Type | `Mount` (opaque handle, private fields) |
| Fn | `mount(view, container) -> Mount` — `container: &web_sys::Element` on wasm32, `container: &str` on native (discards the SSR string) |

Same name, target-dependent signature. The native form is a
test/SSR fallback, which the name `mount` does not say.

### 1.6 Facade `lumen` (`crates/lumen/src/lib.rs`)

```rust
pub use lumen_core::{batch, signal, Computed, Effect, Signal};
pub use lumen_material as material;
pub use lumen_router as router;
pub use lumen_view::{each, el, fragment, render_to_string, text, when, AttrValue, ElementBuilder, View};
pub use lumen_web::mount;
```

Import shape is split three ways, and this is the everyday
surface users actually learn:

- flat: `use lumen::{el, signal, render_to_string, Effect, View}`
- namespaced: `use lumen::material::{button, Palette};`
- namespaced: `use lumen::router::Route;`

Two returned/public types are **not reachable through the
facade at all**: `lumen_view::Element` (the payload inside
`View::Element`) and `lumen_web::Mount` (the return type of
`lumen::mount`). Users must keep the `_mount` binding unnameable
or import `lumen_web` directly — exactly what
`examples/demo/src/lib.rs` avoids only by leaking the handle.

### 1.7 Unwired stubs (not yet public API — decide names *before* wiring)

These files exist in the tree but are not declared in their
crate's `lib.rs` (per their own headers). Renaming them now
costs ~nothing; renaming after wiring costs a breaking change.

| File | Proposed names | Status |
|---|---|---|
| `crates/lumen-view/src/interpolate.rs` | `interpolate(parts)`, `TextPart::{Static, Bound}` | Not wired. Mirrors `AttrValue::{Static, Bound}` deliberately; maps `Bound` → `View::Dynamic`. |
| `crates/lumen-view/src/each.rs` | `each(items, key, render)` | **Header is stale**: says "NOT wired yet" but `lib.rs` already has `pub mod each;` + re-export. |
| `crates/lumen-router/src/typed.rs` | `get_str/get_i64/get_bool` free fns plus `TypedParams` trait with the same method names | Not wired. Dual free-fn + trait surface over `Params`. |
| `crates/lumen-material/src/list.rs` | `list(items)`, `list_item(title, subtitle, leading)` | Not wired (not in material `lib.rs`). |
| `crates/lumen-material/src/checkbox.rs`, `switch.rs` | `checkbox`, `switches` | **Headers stale**: say "unwired stub", but both modules *are* declared in `lib.rs`. |
| `examples/todo.rs`, `form.rs`, `store.rs`, `theme-toggle.rs` | sketches using existing names (`Store`, `AppState` are example-local) | Not workspace members; not API, but they show intended usage. |

## 2. What is already consistent (keep, do not "fix")

- **Types are PascalCase, functions snake_case, constants
  SCREAMING_SNAKE** throughout, with documented exceptions only
  (`el`, `LIGHT`/`DARK`). No `camelCase` anywhere.
- **Components are plain functions `fn(...) -> View`** in
  `lumen-material`, named with the singular M3 noun:
  `button`, `card`, `chip`, `checkbox`, `app_bar`, `text_field`,
  `headline`, `body`. This matches `AGENTS.md` ("Komponenten
  sind Funktionen").
- **Private-by-name, public-by-field is limited**: `Palette`'s
  33 role fields and `Element`'s fields are public data types;
  everything with behaviour (`Signal`, `Effect`, `Router`)
  hides its fields except the deliberate `Router.current` /
  `MemoryHistory.current` signals.
- **`when` + `child_opt`, `each`, `fragment`, `text`** form a
  small, learnable DSL-word set. Their parts of speech differ
  (noun/conjunction/determiner) but they read as markup-building
  words at the call site. Keep as a documented exception class
  ("view DSL words") rather than forcing uniform verbs.
- **`signal`/`batch` lowercase factories vs `Effect::new` /
  `Computed::new`** is a real split (§3, F3) but both halves are
  protected/entrenched. Document, don't rename.

## 3. Findings

Each finding: evidence, issue, proposal, breaking-change cost.
"Proposal" always starts with the additive step; a hard rename
is listed only where it is worth a breaking release.

### F1 — `switches` is the only plural component name

- **Evidence**: `pub fn switches(checked, on_click)` in
  `crates/lumen-material/src/switch.rs`, re-exported from
  `lib.rs:16`. Siblings: `checkbox`, `button`, `card`, `chip`.
  Module is `switch`, CSS class is `.md-switch` (singular).
  Likely origin: avoiding the `switch::switch` stutter — but
  `checkbox::checkbox` kept exactly that stutter, so the two
  components follow opposite rules.
- **Proposal**: canonical name `switch`. Additive step:
  `pub fn switch(..)` delegating to `switches`, deprecate
  `switches`. Users import from the crate root
  (`lumen_material::switch` / `lumen::material::switch`), so
  the module stutter never appears at call sites.
- **Cost**: **Low**. `switches` occurs 4 times in `.rs` (its
  definition, its tests, one re-export) in 2 files at audit
  time. Do it while the component is new.

### F2 — One binding concept, three names: `Bound` / `Dynamic` / implicit

- **Evidence**: `AttrValue::Bound(Signal<String>)` and builder
  `bound_attr(..)` vs `View::Dynamic(Signal<String>)` for the
  same idea in text position. A third path is implicit:
  `.child(signal.clone())` via `From<Signal<String>> for View`,
  with no named constructor. The unwired `interpolate.rs`
  already picked a side: `TextPart::Bound` mirrors `AttrValue`
  and converts to `View::Dynamic`.
- **Issue**: new users must learn that Bound (attributes) and
  Dynamic (text) are synonyms, and that the common text case
  has no constructor while the attribute case has `bound_attr`.
- **Proposal**: canonical word is **`bound`** (already in
  `AttrValue::Bound`, `bound_attr`, `TextPart::Bound`).
  Additive: add `bound_text(sig: Signal<String>) -> View`
  next to `text(..)` in `lumen-view`, symmetric with
  `text()`/`bound_attr()`. Document `View::Dynamic` as the
  legacy variant name meaning "bound text".
  Hard rename `Dynamic` → `BoundText`: **not recommended**
  (see cost).
- **Cost**: alias constructor **None**. Variant rename
  **Medium–High**: `Dynamic` occurs 23 times in `.rs` across
  10 files (including 11 in the `interpolate` stub), and
  renderers in `lumen-view`/`lumen-web` match it exhaustively;
  external matchers would break silently at compile time
  (good) but everywhere. Defer indefinitely; the alias plus a
  glossary entry removes the readability problem.

### F3 — Constructors split: free fn vs `::new` vs `::for_scheme` vs builder `build()`

- **Evidence**: `signal(..)`, `el(..)`, `text(..)`,
  `fragment(..)`, `mount(..)` are free functions;
  `Effect::new`, `Computed::new`, `Route::new`, `Router::new`,
  `MemoryHistory::new` are associated fns; `Palette` uses
  `for_scheme(..)` plus the bare consts `LIGHT`/`DARK`;
  `ElementBuilder` is created by `el()` and frozen by
  `build() -> View` (not `-> Element`).
- **Issue**: not uniform, but each half is idiomatic Rust:
  free fns for high-frequency short constructions, `::new` for
  type-owned constructors, `for_*` for a named variant of a
  default constructor. The one genuine surprise is
  `build() -> View` when the builder is named `ElementBuilder`.
- **Proposal**: keep all of it; document the rule
  ("free fn = short/high-frequency or returns `View`;
  `::new` = owns its type; `build()` = freeze builder into
  `View`"). Do **not** add an `element()` alias for `el()`:
  two names for one factory creates more confusion than it
  removes, and `el` is explicitly protected.
- **Cost**: document-only **None**. Any rename here is
  **High** (`el` alone: ~197 `.rs` occurrences).

### F4 — Facade gaps: `Element` and `Mount` unreachable via `lumen`

- **Evidence**: §1.6. `lumen_view::Element` exists but is not
  re-exported by the facade; `lumen_web::Mount` likewise.
  Matching `View::Element(e)` forces users to either avoid
  naming the type or depend on `lumen_view`/`lumen-web`
  directly, defeating the facade (which the smoke test and
  demo otherwise use exclusively).
- **Proposal**: additive facade re-exports in a future
  integration ticket (one-line `lib.rs` change, explicitly
  ticketed per `AGENTS.md` rule 1):
  `Element` alongside `View`/`ElementBuilder`, and `Mount`
  alongside `mount`. Keep `material::`/`router::`
  namespacing as-is (F8).
- **Cost**: **None**.

### F5 — `text` family asymmetry and the missing dynamic-text helper

- **Evidence**: static text has three spellings — `text("hi")`,
  `"hi".into()`, `.child("hi")` — while signal text has only
  the implicit conversion. Material adds two more text-ish
  names that are easy to confuse in imports:
  `material::text_field` (an input) and `material::body`
  (a `<p>`), plus `ButtonVariant::Text`.
- **Proposal**: keep `text` (protected, ~108 `.rs` occurrences).
  Add `bound_text` per F2. Document in the `lumen` crate docs
  that `text`/`body`/`headline`/`text_field`/`ButtonVariant::Text`
  are five different concepts that happen to share a word
  family; the `material::` namespace (F8) is what keeps them
  apart. No renames.
- **Cost**: alias **None**; renaming `text` **High**.

### F6 — Handler spelling: `onclick` vs `on_click` vs `on_input`

- **Evidence**: builder method `ElementBuilder::onclick`
  (no underscore) vs parameter names `on_click` in
  `button`/`checkbox`/`switches` and field `Element::on_click`,
  vs the future input handler parameter `on_input` in
  `text_field`. `onclick` is also the only multiword public fn
  not spelled in snake_case segments (`app_bar`, `text_field`,
  `render_to_string` all split words).
- **Proposal**: canonical spelling **`on_*` with underscore**
  (`on_click`, `on_input`). Additive: `ElementBuilder::on_click`
  delegating to `onclick`; deprecate `onclick`. Any future
  builder input handler is `on_input`, never `oninput`.
  `on_popstate` in the router already follows the rule.
- **Cost**: additive **None**; deprecating the old spelling
  **Low** (`onclick`: 11 `.rs` occurrences in 6 files, mostly
  tests and the material components themselves).

### F7 — Three ways to change the current path: `navigate` / `push` / `current.set`

- **Evidence**: `Router::navigate(path)` sets its
  `current` signal and (doc comment) pushes browser history;
  `MemoryHistory::push(path)` sets its `current`;
  `browser::navigate_browser(router, path)` does pushState then
  `router.navigate`. `Router::path()` reads tracked;
  `MemoryHistory` has no `path()` reader. `navigate_browser`
  inside module `browser` inside crate `router` is a triple
  stutter (`lumen::router::browser::navigate_browser`).
- **Proposal**: canonical app-level verb is **`navigate`**;
  `push` stays as the history-stack word (it mirrors
  `history.pushState`). Additive steps:
  1. `MemoryHistory::navigate(path)` alias for `push`,
     and `MemoryHistory::path()` mirroring `Router::path()`
     (document that it subscribes, like `Signal::get`).
  2. `browser::navigate(router, path)` as the primary name;
     keep `navigate_browser` as deprecated alias.
  Document direct `current.set(..)` as the low-level escape
  hatch both types expose on purpose.
- **Cost**: **None–Low** (`navigate_browser`: 2 `.rs`
  occurrences, definition only; `MemoryHistory` itself is
  barely used yet — 2 occurrences — so fix now or pay later).

### F8 — Facade import shape: flat vs `material::` vs `router::`

- **Evidence**: §1.6. Core/view names are flat at `lumen::`;
  material and router are namespaces. This looks inconsistent
  until you list the collisions a flat facade would create:
  `material::body` vs HTML/body concepts, `material::text_field`
  vs `view::text`, `material::list` (stub) vs generic words,
  `router::Route`/`Router`.
- **Proposal**: **keep the split and document it** as the
  canonical import idiom:
  `lumen::{signal, el, View, …}`, `lumen::material::{button, Palette, …}`,
  `lumen::router::{Route, Router, …}`. Namespacing is this
  project's collision-avoidance mechanism; per-crate roots
  (`lumen_material::button`, `lumen_view::el`) remain valid
  for crate-level users.
- **Cost**: document-only **None**. Flattening the facade
  would be **High** churn for negative benefit.

### F9 — `Computed` lacks `get_untracked` (and an `as_signal` accessor)

- **Evidence**: `Signal` offers `get()`/`get_untracked()`;
  `Computed` offers only tracked `get()`. Reading a `Computed`
  in an event handler therefore subscribes unexpectedly, and
  binding a `Computed<String>` to text requires the hand-rolled
  mirror-`Signal` + `Effect` hack repeated in
  `examples/demo/src/lib.rs`, `examples/demo/src/main.rs`,
  `examples/todo.rs`, and called out as impossible-cleanly in
  `interpolate.rs` ("`Computed` has no public accessor for its
  inner signal").
- **Proposal**: additive `Computed::get_untracked()` mirroring
  `Signal`'s contract. Separately (API-shape, but naming-adjacent):
  consider `Computed::as_signal(&self) -> Signal<T>` so a
  computed can bind directly where `View::Dynamic`/`bound_attr`
  expect a `Signal`. Name it `as_signal`, not `signal()`, to
  avoid implying ownership transfer.
- **Cost**: **None** (additive). This is the highest-value
  additive change in core readability terms.

### F10 — Palette dual vocabulary: `Scheme` + `LIGHT`/`DARK` + `for_scheme` + free `surfaces()`

- **Evidence**: three ways to get a palette —
  `LIGHT`/`DARK` consts, `Palette::for_scheme(Scheme::Light)`.
  `surfaces(palette, scheme)` is a free function returning an
  unnamed `(&str, &str, &str)` tuple (screen, item, raised),
  while the same derivation is inlined inside
  `Palette::to_css_vars`. Field names (`surface`,
  `surface_container_*`) vs function `surfaces` vs CSS
  `--md-surface-screen/item/raised` are near-identical words
  for different things.
- **Proposal**: keep `LIGHT`/`DARK` and `for_scheme` (both
  entrenched; `for_*` is the standard Rust named-constructor
  shape). Additive: a named `LayeredSurfaces { screen, item,
  raised }` struct returned by a new
  `Palette::surfaces(&self, scheme)` method; keep the free
  `surfaces()` tuple fn as a delegating shim. Document the
  equivalence `Scheme::Light == LIGHT == for_scheme(Light)`
  in one table in `palette.rs` docs.
- **Cost**: additive **None–Low**. Changing the tuple return
  type in place would be **Medium** (`surfaces`: 11 `.rs`
  occurrences in 4 files, but external users of a 3-tuple CSS
  helper are plausible) — don't break it, wrap it.

### F11 — Conditional and list helpers: `when`/`child_opt`/`Empty`, `each` vs `list`

- **Evidence**: conditional UI has three mechanisms —
  `when(cond, || view) -> Option<View>`, pairing it with
  `.child_opt(..)`, and returning `View::Empty` directly.
  Lists have two: view-level `each(items, key, render)`
  (keyed, fragment result) and material-level stub
  `list(items)`/`list_item(..)` (semantic `<ul>/<li>`, no key).
- **Proposal**: keep all names. Document one canonical idiom
  pair: `when`+`child_opt` for conditionals (`Empty` is the
  fragment-level equivalent), `each` for data-driven children
  inside any element, `material::list` only when the M3
  `<ul>` styling is wanted. If a future ticket adds a
  `View`-returning conditional constructor, name it
  `when_view` (returns `View::Empty`) rather than overloading
  `when`. Wire `list`/`list_item` under their current names —
  they are singular and consistent with F1's rule.
- **Cost**: document-only **None**; `list`/`list_item` naming
  is free while unwired (**Low**).

### F12 — Parameter names: same role, different words

- **Evidence**: the "content string" role is `s` in
  `headline(s)`/`body(s)`/`text(s)`, `title` in
  `app_bar(title)`/`list_item(title)`, `label` in
  `button(label)`/`chip(label)`/`text_field(label)`,
  `child` in `card(child)`. Closure params are uniformly `f`.
  Abbreviated params appear in signatures: `cls` in
  `class(cls)`, `qs` in `parse_query(qs)`, `sig` in
  `bound_attr(..., sig)`. Positional booleans:
  `chip(label, selected)`, `checkbox(checked, ..)`,
  `switches(checked, ..)` — readable in signatures, opaque at
  call sites (`chip("Mathe", true)`).
- **Proposal**: parameter names are not breaking API in Rust
  (they show in docs only), so a signature-doc tidy is
  **None** cost and can ride along with any other edit to the
  file: prefer `text`/`title`/`label` over `s` where the role
  differs by component (keep each component's domain word),
  spell `sig`→`signal` and `cls`→`class_name` in signatures,
  keep `f` for closures. Do not introduce options structs for
  `chip`/`checkbox` booleans now; revisit only if a component
  grows a third/fourth flag.
- **Cost**: **None** (docs-visible only).

### F13 — `mount` name hides a target-dependent signature

- **Evidence**: §1.5. On native targets `mount(view, "#app")`
  discards its rendered string; on wasm32 the second argument
  is an `Element`. Tests must remember which world they are in
  (`crates/lumen-web/tests/native_mount.rs`).
- **Proposal**: keep `mount`. Document in `lumen-web` rustdoc
  (next ticket touching that file) that native `mount` is the
  SSR/test fallback and `render_to_string` is the way to get
  the string; rename the native parameter in docs from
  `container` to `container_selector` (param-name only, F12).
  No `mount_str`/`mount_into` proliferation.
- **Cost**: **None**.

### F14 — Stale "unwired" headers contradict `lib.rs`

- **Evidence**: §1.7 — `each.rs`, `checkbox.rs`, `switch.rs`
  headers say "NOT wired yet" / "integration pending" while
  their modules are declared and re-exported. `interpolate.rs`,
  `list.rs`, `typed.rs` headers are accurate.
- **Proposal**: docs-only cleanup in the next ticket that
  touches each file (per `AGENTS.md` one-file rule): state
  wired vs unwired accurately, and for the three unwired stubs
  make the wiring ticket explicitly confirm the names in §1.7
  before adding the `mod` declaration. Naming decisions are
  cheapest at exactly that moment.
- **Cost**: **None**.

### F15 — Things that look inconsistent but should stay

Explicit non-proposals, so they are not re-litigated:

- `el` (abbreviation for element): protected, ~197 uses,
  and the whole builder DSL (`el("button").class(..)`) reads
  better with it. `attr`/`bound_attr` abbreviations are the
  same class of exception and are paired consistently.
- `batch(f)`: verb-noun package; renaming to `batched`/`in_batch`
  would trade a known ecosystem word (Solid/Leptos use `batch`)
  for nothing. Keep.
- `dispose()` plus `Drop` doing the same thing: explicit
  early-stop plus automatic stop is idiomatic RAII. Keep both;
  do not add a `stop()` alias (alias proliferation is its own
  inconsistency).
- `resolve` (`Router`) vs `match_path` (`Route`): different
  levels (table vs single pattern) with different returns.
  Keep both verbs; document that `resolve` returns the matched
  pattern string, which is why it is not also called `match_path`.
- `Params` for both path and query params: one map type is a
  deliberate simplification. If a future ticket needs the
  distinction in signatures, add `pub type QueryParams = Params;`
  (additive alias, **None** cost) rather than a newtype.
- `LIGHT`/`DARK` bare const names: short, paired, and read as
  the two schemes. Keep (F10).

## 4. Proposed naming conventions (for future tickets)

Distilled from the findings; Performance > Readability still
governs exceptions.

1. **Types** PascalCase; **functions/methods** snake_case;
   **constants** SCREAMING_SNAKE. Multiword names split every
   word: `on_click`, never `onclick`; `text_field`, never
   `textfield` (DOM spellings do not carry over).
2. **Components are singular nouns** (`button`, `checkbox`,
   `switch`, `list_item`). No plural function names. A module
   named like its main function (`checkbox::checkbox`) is fine
   when the crate root re-exports it.
3. **Signal-bound helpers take the `bound_` prefix**:
   `bound_attr`, `bound_text`, `AttrValue::Bound`,
   `TextPart::Bound`. The word "dynamic" is reserved for the
   existing `View::Dynamic` variant in docs ("legacy name for
   bound text").
4. **Tracked vs untracked reads are explicit where both exist**:
   `get()` subscribes, `get_untracked()` does not — every
   readable type (`Signal`, `Computed`, router path readers)
   that offers one should offer the other, or document why not.
5. **Navigation verb is `navigate`** for app-level path
   changes; `push` only for history-stack operations;
   `set` only on the underlying signal.
6. **Constructors**: free fn for short/high-frequency or
   `View`-returning helpers (`signal`, `el`, `text`,
   `fragment`, `mount`); `Type::new` for owned types;
   `Type::for_<arg>` for named variants (`for_scheme`);
   builder `build()` freezes into `View`.
7. **Handlers are `on_<event>`** in every position: builder
   method, component parameter, `Element` field, callback
   registration (`on_click`, `on_input`, `on_popstate`).
8. **Facade shape is fixed**: flat for core/view,
   `lumen::material::`, `lumen::router::`. New crates joining
   the facade get a namespace if their root names could
   collide with view/core vocabulary.
9. **Parameter names in public signatures are documentation**:
   use the domain word (`title`, `label`, `checked`,
   `selected`), spell out `signal` over `sig`; `f` for
   closures and `s` only where the string is truly anonymous
   (`text(s)`).
10. **Identifiers are English** even where docs/prose examples
    are German (current state; keep it). Comments may be
    German or English, but a name's meaning must not depend
    on the reader's language.

## 5. Prioritized migration plan (future tickets, one file each)

All steps respect `AGENTS.md` rules 1 and 7: no renames of
protected names, no un-ticketed `lib.rs` edits.

**Phase 0 — Freeze list (document only, None cost)**
Record as doctrinal for this project: `signal`, `Effect`, `el`,
`text`, `render_to_string`, `Palette`, `button`, `batch`,
`Computed`, `fragment`, `when`, `each`, `mount`, `View`,
`LIGHT`/`DARK`, `for_scheme`, `navigate`, `resolve`,
`match_path`, `child`/`children`/`child_opt`, `attr`/`class`.
Add the §4 conventions and the F2/F5/F8 glossaries to crate
rustdoc in whichever ticket touches those files next.

**Phase 1 — Additive aliases (None–Low cost, do first)**
1. `switch(..)` singular alias; deprecate `switches` (F1).
2. `ElementBuilder::on_click`; deprecate `onclick` (F6).
3. `bound_text(..)` in `lumen-view` (F2/F5), before
   `interpolate` is wired so its docs can reference it.
4. `Computed::get_untracked()`; evaluate `Computed::as_signal()` (F9).
5. Facade re-exports: `Element`, `Mount` (F4).
6. `MemoryHistory::navigate` + `::path()`; `browser::navigate`
   primary name with `navigate_browser` deprecated (F7).
7. `Palette::surfaces` method + `LayeredSurfaces` struct (F10).
8. Fix stale unwired headers (F14) as each file is next touched.

**Phase 2 — Wire the stubs under decided names (Low cost, pre-release)**
`interpolate`/`TextPart`, `list`/`list_item`, `typed::TypedParams`
(keep free fns as documented primitives, trait as sugar).
Confirm names in the wiring ticket; after wiring they become
ordinary public API under rule 7.

**Phase 3 — Breaking release only (0.2+ decision, not recommended now)**
Candidates if a major cleanup is ever scheduled:
remove deprecated `switches`/`onclick`/`navigate_browser`
aliases; rename `View::Dynamic` → `BoundText`.
Explicitly **not** candidates: anything in the Phase 0 freeze
list. Each Phase 3 item needs its own ticket with a codemod
note and the `.rs` occurrence counts from §3 re-measured.

## 6. Summary decision table

| Name today | Canonical proposal | Action | Cost |
|---|---|---|---|
| `switches` | `switch` | Add alias, deprecate plural (F1) | Low |
| `onclick` (builder) | `on_click` | Add alias, deprecate (F6) | Low |
| `View::Dynamic` | `bound` (concept); `bound_text()` helper | Alias + document; variant rename deferred (F2) | None / Medium–High |
| `signal` text binding (implicit) | `bound_text(sig)` | Add constructor (F2/F5) | None |
| `Computed::get` only | `get_untracked()` (+ maybe `as_signal()`) | Add methods (F9) | None |
| `Element`, `Mount` (missing in facade) | `lumen::Element`, `lumen::Mount` | Add re-exports (F4) | None |
| `MemoryHistory::push`, no reader | `navigate` alias + `path()` | Add aliases (F7) | None–Low |
| `browser::navigate_browser` | `browser::navigate` | Add alias, deprecate stutter (F7) | Low |
| free `surfaces()` tuple | `Palette::surfaces()` + `LayeredSurfaces` | Add method/struct, keep fn (F10) | None–Low |
| `effect`/`signal`/`el`/`text`/`render_to_string`/`Palette`/`button`/`batch` | unchanged | Keep (protected, F3/F15) | — |
| `when`/`child_opt`/`each`/`list` | unchanged names, documented idioms (F11) | Document | None |
| param names `s`/`cls`/`qs`/`sig` | domain words in signatures | Doc tidy with next edit (F12) | None |
| stub headers in `each`/`checkbox`/`switch` | accurate wired/unwired status | Docs fix (F14) | None |

Bottom line: the vocabulary is mostly coherent — PascalCase
types, snake_case functions, singular M3 component nouns,
a small DSL word set for the view builders. The real defects
are narrow and fixable without breaking anyone: one plural
(`switches`), one misspelling against the project's own snake
rule (`onclick`), one synonym pair (`Bound`/`Dynamic`) that
needs a `bound_text` constructor and a glossary, two facade
gaps (`Element`, `Mount`), and a `Computed` read-accessor gap.
Everything else is documentation: record the conventions in
§4 so the next hundred tickets do not re-decide them.
