# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Initial workspace scaffold (workspace version `0.1.0`, edition 2021,
  rust-version 1.74, MIT license) with six crates under `crates/` plus the
  `examples/demo` counter demo; no release has been tagged yet.
- `lumen-core` — fine-grained reactivity without a virtual DOM:
  `signal()`/`Signal` (`get`, `get_untracked`, `set`, `update`), `Effect`
  (`new`, `dispose`; dropping an effect stops it), `Computed`, and `batch()`
  to coalesce bursts of notifications into one run per effect. Update cost
  is O(affected), not O(page).
- `lumen-view` — the `View` tree (`Element`, `Text`, `Dynamic`, `Fragment`,
  `Empty`) shared by SSR and WASM rendering, with the `el(tag)` builder
  (`attr`, `class`, `bound_attr`, `onclick`, `child`, `children`,
  `child_opt`, `build`), plus `text()`, `fragment()`, `when()`, the `each()`
  snapshot list helper, and `interpolate()`/`TextPart` for mixing static and
  signal-bound text parts. `render_to_string()` renders the tree to HTML
  with escaping and void-element handling.
- `lumen-web` — WASM DOM renderer: `mount()` builds the DOM once, then one
  effect per signal-bound text node or attribute updates only that
  node/attribute (click handlers wired via `wasm-bindgen` closures). On
  native targets `mount()` falls back to `render_to_string()` so the same
  code path is testable without a browser.
- `lumen-router` — path-pattern routing: `Route` with `:param` segments and
  a trailing `*` wildcard capturing `*rest`, query parsing via
  `parse_query()`, a first-match `Router` with a reactive `current` path
  signal (`resolve`, `navigate`, `path`), `MemoryHistory`, and typed
  parameter accessors (`TypedParams`, `get_str`, `get_i64`, `get_bool`).
  On `wasm32` the `browser` module adds pushState navigation and popstate
  handling (`navigate_browser`, `on_popstate`).
- `lumen-material` — Material 3 tokens and components generated from the
  Mitschrift seed `#4F5BD5` (`BRAND_SEED`, `SchemeTonalSpot`): static
  light/dark `Palette` tables covering all 33 colour roles, emitted as
  `--md-*` CSS variables via `Palette::to_css_vars()`, layered surfaces
  (screen/item/raised) via `surfaces()`, and the `SUCCESS_SEED` (`#2E7D4F`),
  `MARKER_SEED` (`#E8A317`) and `SUBJECT_COLORS` constants. Components
  `button()`/`ButtonVariant` (filled, tonal, outlined, text), `card()`,
  `chip()`, `app_bar()`, `text_field()`, `headline()`, `body()`,
  `checkbox()`, `switches()`, `list()`/`list_item()`, styled by
  `MATERIAL_CSS` using only `var(--md-*)` tokens.
- `lumen` — facade crate re-exporting the public API (`signal`, `Signal`,
  `Effect`, `Computed`, `batch`, `el`, `text`, `fragment`, `when`, `each`,
  `render_to_string`, `AttrValue`, `ElementBuilder`, `View`, `mount`) plus
  the `material` and `router` crate namespaces.
- `examples/demo` (`lumen-demo`) — counter demo with a signal-bound label
  and M3 components (`app_bar`, `headline`, `card`, filled `button`):
  `cargo run -p lumen-demo` prints the complete HTML page via SSR, and the
  `wasm32` library entry mounts the same view into `#app`.
- WASM build support: `cargo build -p lumen-demo --target
  wasm32-unknown-unknown --release` (after `rustup target add
  wasm32-unknown-unknown`), with `cdylib`/`rlib` crate types for
  `lumen-web` and `lumen-demo` and `web-sys`/`wasm-bindgen` dependencies
  gated behind `cfg(target_arch = "wasm32")`.
- Forms wiring (`lumen-view`, `lumen-web`, `lumen-material`):
  `ElementBuilder::oninput(...)`/`onsubmit(...)` store `on_input`/
  `on_submit` handlers on the `Element` (SSR output is unaffected).
  The WASM renderer wires `input` events (reading the target
  `HtmlInputElement`/`HtmlTextAreaElement` value) and `submit` events
  (calling `prevent_default()` first). `text_field(label, value, on_input)`
  forwards its handler via `.oninput(on_input)`; new
  `bound_text_field(label, value: Signal<String>)` is the two-way
  variant — the signal drives `value` and typing writes back into the
  signal — and new `submit_button(label, variant, on_click)` renders
  `type="submit"` (vs. `button()`'s `type="button"`). Both
  `bound_text_field` and `submit_button` are re-exported from
  `lumen-material`.
- Percent-decoding (`lumen-router`): new public `percent_decode()`
  decodes one component exactly once — `%XX` with case-insensitive hex
  becomes that byte, `+` stays literal, a malformed `%` passes through
  literally with scanning resuming right after it, and a component
  whose decoded bytes are not valid UTF-8 is returned unchanged
  (internal `Cow` fast path allocates only at the first valid escape).
  `Route::match_path()` applies it per segment after raw splitting to
  `:param` values, to each `*rest` segment before joining, and to both
  sides of static-segment comparison; `parse_query()` percent-decodes
  keys and values after splitting on the raw `&`/`=` separators.
- `lumen-material` snackbar: `snackbar(message, action_label, on_action)`
  renders a `role="status"` `md-snackbar` view with an optional
  `md-snackbar-action` button wired to `on_action`;
  `snackbar_host()` renders the always-mounted empty
  `aria-live="polite"` placeholder for a future queue-driven host.
  Timer/queue behaviour is follow-up work per `docs/snackbar.md`.
- `lumen-material` dialog: `dialog(title, title_id, content, actions)`
  renders a native `<dialog class="md-dialog">` with
  `aria-labelledby="{title_id}"`, an `<h2 id="{title_id}">` headline,
  the caller-supplied content, and an `md-dialog-actions` row.
  Pending: dialog `showModal()`/`close()` sync (open state/binding),
  scrim dismissal, and focus trap/entry/return are not yet
  implemented — `dialog()` emits markup only.
- `lumen-material` layout: `page(content)` renders the single
  `<main id="md-main" class="md-page">` (with `tabindex="-1"`),
  `sidebar(label, items)` renders an `<aside>`/`<nav aria-label>`/
  `<ul class="md-sidebar-list">` navigation pane, and
  `sidebar_item(label, href, active)` renders a list item whose link
  gets `md-sidebar-item-active` and `aria-current="page"` only when
  active; these three are re-exported from `lumen-material`. The
  `layout(LayoutParts)` shell (skip link, optional header/sidebar
  slots, `page(content)`) exists in the `layout` module but is not
  re-exported at the crate root, and its `md-skip-link`/
  `md-layout-body` classes are not yet in `MATERIAL_CSS`.
- CI workflow: `.github/workflows/ci.yml` (`ci` job on
  `ubuntu-latest`, triggered by `push`/`pull_request` with
  `contents: read` permissions and cancel-in-progress concurrency)
  installs stable Rust with `rustfmt`, `clippy`, and the
  `wasm32-unknown-unknown` target, then runs `cargo fmt --check`,
  `cargo clippy --workspace --all-targets`, `cargo test --workspace`,
  and a release WASM build of `lumen-demo`, uploading
  `lumen_demo.wasm` as the `lumen_demo-wasm` artifact.
- Serve script: `scripts/serve-demo.sh` builds `lumen-demo` for
  `wasm32-unknown-unknown` in release mode, requires the
  `wasm-bindgen` CLI (exiting with an install hint if missing),
  generates the web bundle into `dist/` together with
  `examples/demo/index.html`, and serves it via
  `python3 -m http.server` on `${PORT:-8080}`.

### Fixed

- Diamond dependencies are now glitch-free (`lumen-core`):
  computeds settle immediately during propagation while leaf effects
  are queued (deduped) and flushed only once after propagation
  settles, so an effect reading two computeds derived from the same
  signal never observes a new/stale mix; `batch()` flushes queued
  computeds first, then the queued effects, coalescing repeated sets
  in one batch into a single recompute/flush.
