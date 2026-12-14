# CSS delivery: CSS variables + `MATERIAL_CSS`

How the Material 3 stylesheet and palette variables reach the browser:
currently **inline in the HTML `<style>` element, never as a separate file**.
This document describes the code as it is; anything labelled "not present"
does not exist in the repo today.

## 1. The two inputs

| Piece | Defined in | Runtime form |
|---|---|---|
| `MATERIAL_CSS` | `crates/lumen-material/src/lib.rs:20` (`pub const MATERIAL_CSS: &str`) | Compile-time string constant, baked into the binary. One rule per line: `.md-btn`, `.md-card`, `.md-app-bar`, `.md-chip`, `.md-field*`, `.md-switch*`, `.md-checkbox*`, `.md-headline`, `.md-body`, plus a `body{...}` rule. |
| Palette variables | `crates/lumen-material/src/palette.rs:146` (`Palette::to_css_vars(selector)`) | A freshly allocated `String` built per call: `selector{ --md-primary:...; ... }` with **36 variables** — the 33 M3 colour roles (`LIGHT`/`DARK` tables, `palette.rs:63` and `:99`) plus 3 layered surfaces (`--md-surface-screen`, `--md-surface-item`, `--md-surface-raised`). Select a table with `Palette::for_scheme(Scheme::Light \| Scheme::Dark)` (`palette.rs:136`). |

Key properties of `MATERIAL_CSS`:

- It references **only `var(--md-*)`** and never defines the variables
  itself, so it is scheme-agnostic: one copy serves light, dark, or a
  custom palette (doc comment, `lib.rs:18`).
- It uses **no `var()` fallbacks** (no `var(--md-x, ...)` anywhere). If a
  variable is undefined at use time, the declaration is invalid at
  computed-value time and the property falls back to inherited/initial —
  the component loses that styling silently.
- Components in `crates/lumen-material/src/components.rs` emit **semantic
  classes only** (`md-btn md-btn-filled`, `md-card`, ...); there are no
  inline `style="..."` attributes. Without the stylesheet delivered
  alongside, components render unstyled.

## 2. Current delivery: inline `<style>` (no file)

There is **no `.css` file, no `<link rel="stylesheet">`, and no
`include_str!` of a stylesheet anywhere in the repo**, and no HTTP server
or static-asset serving code (crates are `lumen-core`, `lumen-view`,
`lumen-material`, `lumen-router`, `lumen-web`). The library crates never
inject a stylesheet themselves: `lumen-web::mount`
(`crates/lumen-web/src/lib.rs:24`) only builds the `View` tree into DOM
nodes (or, on native targets, renders a string that it discards).

Delivery is the **caller's** job, and both examples do it the same way —
concatenate the generated variables block and `MATERIAL_CSS` into one
string and interpolate it into a `<style>` element in `<head>`
(`examples/demo/src/main.rs:40`, identical pattern in the unwired
`examples/todo.rs:79`):

```rust
let css = format!(
    "{}{}",
    Palette::for_scheme(Scheme::Light).to_css_vars(":root"),
    MATERIAL_CSS
);
println!("<!DOCTYPE html><html ...><head>...<style>{css}</style></head>...");
```

Consequences of this delivery form:

- **One request, no extra round-trip** for CSS, and no FOUC risk from a
  late stylesheet — the style is in the first HTML bytes.
- The CSS is **rebuilt per page render**: `to_css_vars` allocates a new
  `String` on every call (no memoisation/`OnceLock`), and `format!` copies
  both parts again into the page string. At ~3.6 KB this is trivial, but a
  real server should generate the string once and reuse it.
- Order in the examples is variables first, then `MATERIAL_CSS`. For
  `var()` resolution the order between these two does not matter.

### WASM path: the host page must supply the CSS

The WASM entry point (`examples/demo/src/lib.rs:13`) imports only
components, mounts the view into `#app`, and injects **no stylesheet at
all** — neither `MATERIAL_CSS` nor any palette variables. There is no
`index.html` in the repo. So a WASM deployment only works if the host
HTML page (outside this repo) contains the same inline `<style>` block,
or an equivalent stylesheet, before/with the mount.

## 3. Sizes (measured)

Measured 2026-12-14: light block extracted from `cargo run -p lumen-demo`
output (`<style>` content); dark block produced by the same
`to_css_vars` logic; gzip = gzip-9.

| Content | Raw | gzip |
|---|---:|---:|
| `MATERIAL_CSS` alone | 2'517 B | 707 B |
| One palette block (`LIGHT` under `:root`, or `DARK` under `.dark`) | 1'066 B | 364–369 B |
| **Delivered by the demo** (light vars + `MATERIAL_CSS`) | **3'583 B** | **1'002 B** |
| Both schemes + `MATERIAL_CSS` (budget reference, see §5) | 4'649 B | 1'194 B |

Budget #3 in `docs/perf-budget.md` caps exactly the last row at
**<= 6'144 B raw and <= 1'536 B gzip** — currently complied with.

> Discrepancy: `docs/perf-budget.md` still quotes `MATERIAL_CSS` = 1'895 B
> and ~757 B gzip for both schemes. The measured values above supersede
> those (the stylesheet has grown since that note was written).

Note the demo ships **light only** (3'583 B). Delivering both schemes up
front costs an extra 1'066 B raw (~190 B gzip) but is what makes the
`dark` class swap in §5 possible without a second request or re-render.

## 4. Caching

- **Inline CSS has no cache entry of its own.** There is no separate
  stylesheet URL, hence no `Cache-Control`, `ETag`, or fingerprint
  handling anywhere in the repo (there is no server code that could set
  them). The CSS is reused across visits only insofar as the host's
  caching of the **whole HTML document** applies; every uncached page
  view re-downloads and re-parses the same ~3.6 KB.
- Content changes only when the binary is rebuilt: `MATERIAL_CSS` and the
  `LIGHT`/`DARK` tables are compile-time constants. There is no runtime
  theming input (no seed/config parameter reaches `to_css_vars` other than
  the palette and selector), so the generated string is deterministic —
  a host *can* safely cache the generated CSS string itself, but the
  repo code does not do that for you.
- Extracting the CSS to a separate file with long-lived caching is
  **not implemented** (no such file, server, or build step exists). It
  would add a request (and potential FOUC) in exchange for cross-page
  reuse; with inline delivery the trade-off currently chosen is
  simplicity and first-paint safety, per the project's
  performance-first priorities.

## 5. Dark mode: the `dark` class convention

`to_css_vars` takes an arbitrary selector string, so the palette block
can be emitted under any selector. The convention used in tests
(`crates/lumen-material/tests/dark_css.rs`) and in `docs/perf-budget.md`:

- Light: `LIGHT.to_css_vars(":root")`
- Dark: `DARK.to_css_vars(".dark")`

Both blocks expose **exactly the same 36 variable names** (enforced by
`dark_and_light_css_expose_same_var_names`), and `MATERIAL_CSS` is
emitted **once**. Intended switching mechanism (stated in
`palette.rs:143`): *"light/dark switching is a class swap, not a
re-render."*

To deliver a switchable theme with the current primitives, a page must:

1. Emit **both** blocks in the one `<style>`, light first and dark
   second: `:root{...light vars...}` then `.dark{...dark vars...}`.
   `:root` (pseudo-class) and `.dark` (class) have equal specificity, so
   **source order decides** — `.dark` must come later to override.
2. Put `class="dark"` on an ancestor of everything to be themed —
   typically `<html class="dark">` for the whole page, or a wrapper
   element to theme only a subtree (custom properties inherit, so the
   swap affects the element and all descendants).
3. Toggle that one class at runtime (however the host app chooses) — no
   component changes, no re-render, no second stylesheet.

What is **not present** anywhere in the repo:

- No code sets, toggles, or removes a `dark` class (no match for
  `dark` as a class, `classList`, or toggle logic outside the palette
  tests and docs). The `Scheme`/`for_scheme` API is only used with
  `Scheme::Light` in the examples.
- No `@media (prefers-color-scheme: dark)` query anywhere — the
  stylesheet layer has no automatic OS-theme detection.
- No persistence (e.g. `localStorage`) of a theme choice.

Failure mode to be aware of: if only the `.dark` block is emitted but no
element carries the class — or the light `:root` block is omitted —
every `var(--md-*)` reference in `MATERIAL_CSS` resolves to nothing
(no fallbacks, §1) and components lose their colours.

One fragility in variable generation: `to_css_vars` decides the layered
surfaces (`--md-surface-screen/item/raised`) by comparing
`self.primary == LIGHT.primary` (`palette.rs:191`), not by an explicit
`Scheme`. The standalone `surfaces()` helper does take `Scheme`
explicitly. A custom palette whose `primary` happens to equal LIGHT's
`#545A92` would silently get the light layered-surface mapping even
under `.dark`.

## 6. Summary

| Aspect | Current state |
|---|---|
| File vs inline | **Inline** `<style>` in the HTML, assembled by the caller; no `.css` file, no `<link>` |
| Who ships it | Nobody in the library crates — the examples (or the host page for WASM) must include it |
| Variables | Generated `String` per call via `Palette::to_css_vars(selector)`, 36 `--md-*` vars |
| `MATERIAL_CSS` | `&'static str` constant, 2'517 B, scheme-agnostic, `var()`-only, no fallbacks |
| Sizes | Demo delivers 3'583 B raw / 1'002 B gzip (light only); both schemes 4'649 B / 1'194 B, under the 6'144 B / 1'536 B cap |
| Caching | None for CSS itself (no server, no headers, no fingerprinting); only whole-document HTTP caching could reuse it; generated string is deterministic and host-cacheable |
| Dark class | Convention only: `DARK.to_css_vars(".dark")` after `LIGHT.to_css_vars(":root")`, toggled by putting `class="dark"` on `<html>`/ancestor; no toggling, media-query, or persistence code exists |

Sources: `crates/lumen-material/src/lib.rs`, `crates/lumen-material/src/palette.rs`,
`crates/lumen-material/src/components.rs`, `crates/lumen-web/src/lib.rs`,
`examples/demo/src/main.rs`, `examples/demo/src/lib.rs`, `docs/perf-budget.md`.
