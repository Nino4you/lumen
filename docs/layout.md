# Layout: `page` / `layout` / `sidebar` components

Status: **design only — nothing implemented.** No code in this document is
compiled; the signatures in §3 are the proposed contract for the
implementation tickets in §9. Fits the current architecture: components are
functions `fn(...) -> View` built with `el(...).class(...).attr(...).child(...).build()`,
no VDOM, SSR (`render_to_string`) and WASM (`lumen-web::mount`) walk the same
tree (`AGENTS.md`). Priorities stay **performance > readability > design**
(Material 3, seed `#4F5BD5`). Existing public API is unchanged — `app_bar`,
`card`, `button`, `chip`, `headline`, `body`, `Palette`, `MATERIAL_CSS` keep
their names and behaviour (rule 7).

## 1. What exists today

Verified against the current tree:

- There is **no page/layout/sidebar component and no `main`/`nav`/`footer`
  helper**. App shells are hand-rolled: the demo composes
  `fragment([app_bar("Lumen Demo"), el("main").attr("class", "page")...])`
  (`examples/demo/src/main.rs:23-34`) — with a `page` class that has no rule
  in `MATERIAL_CSS` anywhere. `docs/a11y.md` already flags this gap
  ("document the required page shell", landmarks section).
- `app_bar(title)` renders only `<header class="md-app-bar">` with a `<span>`
  title — no actions/toggle slot, title is not a heading.
- `MATERIAL_CSS` (`crates/lumen-material/src/lib.rs:20-44`) has no layout grid,
  no sidebar/nav rules, and no media queries. Its `body{...}` rule sets
  `margin:0` and the screen surface (`var(--md-surface-screen)`).
- The closest precedent for a list-shaped component is the **unwired stub**
  `crates/lumen-material/src/list.rs`: `list(items)` owns the `<ul>`,
  `list_item(title, subtitle: Option<_>, leading: Option<View>)` returns one
  `<li>`, omitting optional slots entirely when `None`. §3 follows that shape
  for `sidebar`/`sidebar_item` so the two list patterns read alike once both
  are wired.
- CSS delivery is the caller's job (inline `<style>`, palette vars +
  `MATERIAL_CSS`, `docs/css-delivery.md`); the library never emits a
  document. Dark mode is a `dark` class on an ancestor, not a re-render.

## 2. Constraints from the View builders (why the design looks this way)

These are hard limits of `lumen-view`/`lumen-web` today, not choices.
Every decision in §3–§6 follows from one of them:

| Constraint (source) | Consequence for layout |
|---|---|
| Tree is built **once**; `mount` walks it once, afterwards only one effect per bound text/attribute node (`lumen-web/src/lib.rs:45-99`) | Layout chrome is a static tree. Layout itself needs **zero effects** in v1. |
| Only dynamic bindings exist: `View::Dynamic(Signal<String>)` and `AttrValue::Bound(Signal<String>)` via `bound_attr` — **String signals only** (`lumen-view/src/lib.rs:26-81,130-132`) | A dynamic class (e.g. collapsed) must ride a caller-owned `Signal<String>` holding the *whole* class string, mirrored from a `Computed` by an `Effect` (the demo's pattern, `examples/demo/src/lib.rs:19-26`) — or, simpler, toggled directly between two static strings in an `onclick`. `.class()` merges only into a *static* class attr, so a bound class must be the sole class attribute, set via `bound_attr("class", ...)`. |
| The builder exposes **only `onclick`** — no key, focus, blur, or input handlers (`ElementBuilder`, `lumen-view/src/lib.rs:84-165`) | Interactive layout elements must be native `<button>`/`<a>`/`<input>`. No Esc-close, no outside-click, no arrow keys, no focus trap is expressible today (same rule as `docs/a11y.md`). |
| `when(cond, f)` / `child_opt(Option<View>)` evaluate **at build time** (`lumen-view/src/lib.rs:150-170`, tests in `crates/lumen-view/tests/conditional.rs`) | Optional slots are `Option<View>` decided when the tree is built — there is no reactive subtree swap, so route changes cannot rebuild the shell or move an "active" marker without a remount (see §6). |
| `each(items, key, render)` is a **snapshot** into a bare `View::Fragment`; keys are never rendered and lists are not live (`lumen-view/src/each.rs`) | Sidebar items are a snapshot list taken at build time; changing them means rebuilding the view, exactly like `list`. |
| `fragment(children)` adds **no wrapper element** (`lumen-view/src/lib.rs:104-106`) | `layout` still needs wrapper `<div>`s for grid/stacking — those are real elements with classes, chosen deliberately in §4, not fragments. |
| Text/attribute values are escaped by `render_to_string` (and text nodes are safe in the WASM renderer) | Labels and `href`s passed to components cannot break out of their attribute/text context — but escaping is **not** URL validation (§7, security note). |

## 3. Proposed API (additive, `lumen-material`)

New file `crates/lumen-material/src/layout.rs`, **unwired first** (no `mod`
declaration — the integration ticket in §9 wires it, per `AGENTS.md` rule 3),
re-exported from the crate root in that ticket like the existing components
(`lumen_material::{app_bar, ...}`). The `lumen` facade needs no edit: it
already re-exports the whole crate as `lumen::material`
(`crates/lumen/src/lib.rs:16`), and no material component is re-exported at
the facade root today.

```rust
// Proposed contract — not implemented. Illustrative signatures only.

// Slots for layout(). Named fields, not positionals: `sidebar` and
// `header` would both be `Option<View>`, and two adjacent same-typed
// positional parameters can be swapped silently at a call site.
// `content` is required; everything else is optional.
pub struct LayoutParts {
    pub skip_label: Option<String>, // skip-link text; None = no skip link
    pub sidebar: Option<View>,      // typically sidebar(...); any View works
    pub header: Option<View>,       // typically app_bar(...); any View works
    pub content: View,              // wrapped by page() internally
}

pub fn layout(parts: LayoutParts) -> View;

/// The single <main> of a tree: content column + skip-link target.
pub fn page(content: View) -> View;

/// Navigation pane: <aside><nav aria-label=label><ul>…items…</ul></nav></aside>.
/// Every item is expected to be a sidebar_item() view (an <li>).
pub fn sidebar(label: &str, items: impl IntoIterator<Item = View>) -> View;

/// One navigation entry: <li><a href=…>…label…</a></li>.
/// `leading` is a decorative icon slot (see §5); None omits it entirely.
pub fn sidebar_item(
    label: impl Into<String>,
    href: &str,
    active: bool,
    leading: Option<View>,
) -> View
```

Design notes, following existing conventions:

- **Positional where types differ, struct where they don't.** `page(content)`
  mirrors `card(child)`; `sidebar_item`'s parameters are all distinct types
  (`String`, `&str`, `bool`, `Option<View>`) in the style of
  `list_item(title, subtitle, leading)`. Only `layout` gets a struct,
  because of the two adjacent `Option<View>` slots. No builder methods, no
  defaults machinery — a struct literal at the call site is the readable form.
- **`layout` does not construct the app bar or the sidebar.** It accepts
  them as `View` slots, so `app_bar(title)` is reused unchanged (no new
  app-bar signature, no toggle built in) and callers can pass any custom
  header/sidebar view. Composition over coupling, same as `card(body(...))`.
- **`page()` is not a document.** It renders inside `#app`, never `<html>`/
  `<head>`/`<title>`. Document assembly (doctype, `lang`, inline
  palette-vars + `MATERIAL_CSS` `<style>`) stays with the caller exactly as
  in the demo and `docs/css-delivery.md`. The name is defined here once to
  kill the ambiguity: *page = the one `<main>` content region*, formalising
  the demo's hand-rolled `el("main").attr("class", "page")`.
- **`layout` owns exactly one `<main>`** by calling `page(content)`
  internally, so the common shell cannot accidentally produce two mains (or
  zero). Standalone `page(content)` serves shell-less pages. Contract,
  stated in both doc comments: *exactly one `page()`/`layout()` per tree.*
  The components cannot enforce this (same posture as the heading rule in
  `docs/a11y.md`); a duplicate-id/duplicate-main tree is a caller bug, not a
  panic — library components never panic on input.
- **All strings come from the caller** (`skip_label`, `label`, item labels),
  matching `button`/`app_bar`/`text_field`: no hardcoded UI text, no locale
  assumption in the library. `sidebar`'s `label: &str` is *required*, not
  `Option`, so a navigation landmark can never be rendered unlabelled by
  accident (see §5).
- **Optional slots render nothing when `None`** — no placeholder nodes, no
  empty wrappers (the `list_item` leading/subtitle precedent; `child_opt`
  at build time). One deliberate exception: `layout` always renders the
  column `<div>` (§4), because the header/main stacking needs it whether or
  not a sidebar is present; only its grid class changes.

Target rendered shape of a full shell (fragment inside `#app`, i.e.
`render_to_string` output — spec, not a second implementation):

```html
<div class="md-layout">
  <a class="md-skip-link" href="#md-main">Skip to content</a>
  <aside class="md-sidebar"><nav class="md-sidebar-nav" aria-label="Primary"><ul class="md-sidebar-list">
    <li><a class="md-sidebar-item md-sidebar-item-active" href="/" aria-current="page"><span class="md-sidebar-label">Home</span></a></li>
    <li><a class="md-sidebar-item" href="/notes"><span class="md-sidebar-leading" aria-hidden="true">N</span><span class="md-sidebar-label">Notes</span></a></li>
  </ul></nav></aside>
  <div class="md-layout-column">
    <header class="md-app-bar"><span class="md-app-bar-title">App</span></header>
    <main class="md-page" id="md-main" tabindex="-1">…content…</main>
  </div>
</div>
```

## 4. Structure, landmarks, and CSS classes

Element/landmark choices (implicit roles, no explicit `role=` anywhere —
the `a11y.md` rule that native elements need no redundant ARIA):

| Piece | Element | Class(es) | Landmark / notes |
|---|---|---|---|
| Shell | `<div>` | `md-layout` (or `md-layout-single` without sidebar) | Grid container; wrapper is unavoidable because grid needs an element (§2). |
| Skip link | `<a href="#md-main">` | `md-skip-link` | First focusable in DOM order; visually hidden until focused (§5). Rendered iff `skip_label` is `Some`. |
| Sidebar | `<aside>` | `md-sidebar` | Complementary region. |
| Navigation | `<nav aria-label="…">` | `md-sidebar-nav` | The labelled navigation landmark (label is a required parameter). |
| Item list | `<ul>` | `md-sidebar-list` | Resets UA list styling; owned by `sidebar`, items by `sidebar_item` (the `list`/`list_item` split). |
| Item | `<li>` → `<a>` | `md-sidebar-item`, + `md-sidebar-item-active` when active | Native link: Tab + Enter for free; `aria-current="page"` **only** when active (absent otherwise — deliberately unlike `chip`'s always-emitted `aria-selected` on a role-less span, which `a11y.md` flags as unreliable). |
| Leading icon | `<span aria-hidden="true">` | `md-sidebar-leading` | Decorative slot only; omitted entirely when `leading` is `None`. |
| Item label | `<span>` | `md-sidebar-label` | Carries the accessible name (link text content). Always rendered. |
| Column | `<div>` | `md-layout-column` | Stacks header above main; `min-width: 0` so wide content cannot blow out the grid track. |
| Header slot | caller's view (typically `app_bar(...)`) | (theirs) | `layout` adds no header markup of its own. |
| Content | `<main id="md-main" tabindex="-1">` | `md-page` | The one `<main>`; fixed id is the skip-link target; `tabindex="-1"` makes it a programmatic focus target without entering the tab order. |

`aside` + `nav` nesting: both are meaningful here — `aside` is the visual
pane (surface, divider, sticky behaviour in §8), `nav` is the labelled
navigation landmark inside it. A shell with exactly one sidebar (the
contract above) gets one complementary region, which is acceptable; the
*labelled* landmark screen-reader users navigate by is the `nav`.
Do not render two `sidebar()`s in one tree.

New CSS classes (appended to the existing `MATERIAL_CSS` const, one rule per
line, `var(--md-*)` only, no `var()` fallbacks, no new hex values — the
stylesheet's existing rules, §1):

`md-layout`, `md-layout-single`, `md-layout-column`, `md-page`,
`md-skip-link`, `md-sidebar`, `md-sidebar-nav`, `md-sidebar-list`,
`md-sidebar-item`, `md-sidebar-item-active`, `md-sidebar-leading`,
`md-sidebar-label`. Twelve classes, all following the `md-*` naming of the
existing stylesheet. No global reset (`* { box-sizing: ... }`) is introduced —
that would silently change how every existing component (`.md-btn` heights,
`.md-card` padding) renders; the new rules set `box-sizing: border-box` on
their own elements only.

Behaviour the classes must provide (declaration-level sketch for the
implementation ticket, not final CSS — sizing in `rem` like every existing
rule, so 200 % zoom reflows into the stacked mode instead of clipping,
per `docs/a11y.md`):

- Wide mode: `.md-layout` is a two-track grid — sidebar track `17.5rem`,
  content track `minmax(0, 1fr)` — with `min-height: 100dvh`. The grid (not
  floats/flex wrapping) is what makes the single-column variant a class swap
  (`md-layout-single`: one `minmax(0, 1fr)` track) decided at build time by
  choosing between two static strings — the same match/if-on-statics pattern
  as `button`'s variants and `chip`'s selected class.
- `.md-sidebar` is `position: sticky; top: 0; height: 100dvh;
  overflow-y: auto` in wide mode: the nav pane stays put while the *page*
  scrolls in its column (the drawer's own scroll, independent of window
  scroll — no JS scroll listeners, no scroll restoration interaction;
  cf. `docs/scroll.md`, whose nested-scroller deferral this matches).
- `.md-page` is plain content padding (`padding: 1rem`, `1.5rem` in wide
  mode) and `width: 100%`. **No `max-width`/centring**: the library does not
  impose a text measure on dashboards and admin shells; a caller wanting a
  measure wraps content in their own `el("div")`. (Rejected alternative in §10.)
- `.md-sidebar-item` is a full-width flex row, `min-height: 3.5rem`,
  `align-items: center`, `gap: .75rem`, pill radius (`border-radius: 2rem`
  on the link, inside the item's horizontal padding) — the M3 navigation-item
  shape at the project's rem scale. `.md-sidebar-list` resets `ul` defaults
  (`list-style: none; margin: 0; padding: .5rem`).

## 5. Material 3 token mapping

Only `var(--md-*)` roles from `Palette` (`LIGHT`/`DARK`, seed `#4F5BD5`,
`SchemeTonalSpot`) — components emit classes, never colours, so light/dark
switching remains the ancestor `dark`-class swap of `docs/css-delivery.md`
§5 with zero component changes and zero re-render:

| Element | Background | Foreground | Why this pairing (contrast measured in `docs/a11y.md`) |
|---|---|---|---|
| Layout / page area | (inherited) `--md-surface-screen` from the existing `body` rule | `--md-on-surface` | No new background: the screen layer already exists. |
| Sidebar pane | `--md-surface-item` (project layered surface: light `surface-container-lowest`, dark `surface-container`) | `--md-on-surface` | Uses the project's own screen/item/raised layering (`palette.rs:190-207`, `surfaces()`) instead of inventing a shade: the pane is one layer above the screen in both schemes, so it separates from the content area without a shadow. Divider: `border-inline-end: 1px solid var(--md-outline-variant)` (decorative boundary; same 1.62/1.98 non-text caveat as the chip border in `a11y.md` — the item labels, not the divider, identify the navigation). |
| Nav item, inactive | transparent | `--md-on-surface-variant` (label), leading icon inherits | 8.88 light / 10.87 dark — AAA. |
| Nav item, active | `--md-secondary-container` (pill on the link) | `--md-on-secondary-container` | The exact pairing already used by `.md-chip-selected` (7.24 in both schemes). Active state is **not colour alone**: `aria-current="page"` carries it (§4). |
| Nav item, hover | `--md-surface-container-highest` (state layer, inactive items only) | unchanged | Pure colour swap, no opacity math (the static-tables philosophy); visible against `--md-surface-item` in both schemes, unlike the selected-chip fill gap flagged in `a11y.md`. |
| Focus ring | — | `outline: 2px solid var(--md-primary)` | The `text_field` template from `a11y.md`: `:focus-visible` on sidebar items and the skip link, reserved space so focus causes no layout shift; `primary` on surface passes 3:1 in both schemes. |
| Skip link | `--md-primary` | `--md-on-primary` | Filled-button pairing (6.45 / 7.70, AA). Visually hidden (`position:absolute`, clipped/1px) until `:focus`, when it is shown at the top-left above the shell (`position: fixed` avoids grid placement entirely). |
| App bar (slot) | existing `--md-surface` | existing `--md-on-surface` | Unchanged component, unchanged rule. |

No motion in v1: `MATERIAL_CSS` declares no transitions/animations today, so
`prefers-reduced-motion` risk stays nil (the `a11y.md` position). A future
drawer transition is a separate decision that must ship its reduced-motion
fallback in the same ticket.

## 6. Dynamic behaviour — what v1 deliberately does not do

Everything dynamic about a shell (collapse toggle, live active item, route
swap) collides with a §2 constraint. The design makes those limits explicit
instead of papering over them with hidden effects:

| Wish | Blocker today | v1 decision |
|---|---|---|
| **Live active highlight** when the route changes in an SPA | The tree is built once (`mount`); `when`/`each` are build-time snapshots. Keeping the highlight live would need one `Effect`+mirror `Signal<String>` per item (class *and* `aria-current`), with handles nobody owns — the leak the demo accepts by `mem::forget` and `docs/scope-design.md` exists to fix. | `active: bool` is a **build-time snapshot** (the `chip(label, selected)` precedent). Correct for SSR/full renders, which is how the demo and every native test run. SPA route-driven shells wait for the subtree-swap/scoped-disposal prerequisite (`docs/scroll.md` §7.2, `docs/scope-design.md` §5.4) — a renderer ticket, not a layout ticket. |
| **Collapsible drawer / hamburger toggle** | Only `onclick` exists: no Esc, no outside click, no focus move/trap (`ElementBuilder`). A modal drawer cannot be made keyboard-safe through the current builder. | **No toggle in v1.** Responsiveness is CSS-only (§8). The seam for v2 is already builder-expressible (caller-owned `Signal<String>` class on the wrapper + a native `<button>` toggle whose `onclick` swaps two static strings inside `batch()`), but it must not land before keyboard/focus handling exists to build on. Class names for the future state are *not* pre-invented. |
| **Route-driven page swap** inside `layout` | Same mount-once limit; `Router.current` is a `Signal<String>` but there is no live conditional-View primitive. | Out of scope. `content` is whatever `View` the caller built; swapping pages is app/renderer code (memory-mode `navigate` in the tutorial is the current pattern). |
| **Items changing at runtime** (badges, permission-filtered nav) | `each` is a snapshot; a `Signal<Vec<_>>` list would need a signal-aware renderer variant (the `each` stub says so explicitly). | Items are a snapshot `IntoIterator<View>` at build time, like `list`. Filtering happens before the call, in ordinary Rust. |

The performance consequence is the point: **v1 layout creates zero signals,
zero effects, and zero `Computed`s.** Toggling dark mode touches no layout
state (CSS vars only); navigation between routes in an SSR shell rebuilds
the whole tree server-side as every other component already does. Update
cost of the shell itself is O(0) — the one-effect-per-binding model is
inherited unchanged for whatever bindings the *content* contains.

## 7. Accessibility contract (extends `docs/a11y.md`, does not relitigate it)

- **Landmarks:** one labelled `<nav>` (label required by the signature), one
  `<main>` (owned by `page()`/`layout()`), `<header>` banner only via the
  caller's `app_bar` slot. No explicit roles anywhere.
- **Skip link:** `LayoutParts.skip_label: Some(text)` renders
  `<a class="md-skip-link" href="#md-main">text</a>` as the layout's first
  child — before sidebar links and before the header slot — targeting the
  fixed `id="md-main"` that `page()` emits with `tabindex="-1"` (focus lands
  on `<main>` in browsers that honour it; the link never enters the tab
  order itself afterwards). `None` renders no link. This closes the
  "one `<main>`, skip link before `app_bar`" item `a11y.md` left to future
  components, without hardcoding any UI string in the library.
- **Keyboard:** sidebar items are native `<a href>` — Tab order follows DOM
  order (skip link → nav items → header controls → content), Enter activates.
  No `tabindex` values are emitted except `main`'s `-1`; no positive
  `tabindex`, ever. Arrow-key/roving-tabindex navigation is a non-goal
  (needs key handlers the builder does not have, §2).
- **Focus visible:** `:focus-visible` 2 px `primary` outline on
  `.md-sidebar-item` and `.md-skip-link` (§5), copying the resting-outline
  trick of `.md-field-input:focus` so there is no layout shift. This does
  **not** fix `button`'s missing `:focus-visible` (`a11y.md`) — that stays
  its own ticket; layout does not smuggle it in.
- **Target size:** item `min-height: 3.5rem` (56 px) clears the 44 px AAA aim
  and improves on the known 40 px button / 32 px chip values.
- **Headings:** layout adds none. The `app_bar` title remains a `<span>`
  (existing behaviour, unchanged); the page's first `headline()` (`<h1>`)
  remains the caller's responsibility, as today. Documented here so the
  shell is never mistaken for heading structure.
- **Leading slot is decorative:** `sidebar_item` wraps `leading` in
  `<span aria-hidden="true">`, so an icon glyph/text initial is not read out
  twice. Callers must not put meaningful text there — the label is the name.
  (There is no icon system in the repo; `leading` accepts any `View`, which
  is all v1 needs.)
- **Security note (not a11y, same paragraph in spirit):** `href` is emitted
  through the renderer's attribute escaping, so quotes/`<>` cannot break
  out — but a `javascript:` href is still a live link. `sidebar_item`
  performs no scheme validation (the builder has no URL type); callers pass
  only trusted/internal paths, exactly as they already do with raw
  `el("a").attr("href", ...)`.
- **Mobile/stacked mode keeps items reachable:** below the breakpoint the
  sidebar stacks (§8) instead of hiding — `display:none` would remove the
  nav from the accessibility tree and tab order with no way back in v1.
  This is the honest v1 trade-off, stated rather than hidden.

## 8. Responsive behaviour (CSS only, one breakpoint)

Existing `MATERIAL_CSS` has no media queries; v1 adds exactly one,
following the M3 window-size intuition (navigation drawer on expanded
widths, stacked navigation below) at the project's `rem` scale:

- **Above `52.5rem` viewport:** grid shell (§4) — sticky sidebar pane +
  scrolling column. `layout-single` is the same single track at every width.
- **At/below `52.5rem`:** `.md-layout` becomes one column; the sidebar is a
  static horizontal strip above the column (`position: static`, auto height,
  its `<ul>` a single-row flex with `overflow-x: auto` and no wrap, items
  `flex: none`). Every item stays focusable and announced; the strip scrolls
  sideways instead of the drawer sliding (no toggle state exists to slide
  with, §6). `md-page` padding drops to `1rem`.
- No intermediate "rail" (icon-only) mode: hiding item labels at a medium
  breakpoint while keeping links named correctly needs either visually-hidden
  text technique or per-item `aria-label`s — real work the builder cannot
  express per-item today, and a second breakpoint buys little for a v1 whose
  `leading` slot is usually empty. Revisit with the v2 toggle (§6), not now.

CSS size discipline: the additions are ~12 short rules in the existing
one-line-per-rule style. The hard cap in `docs/perf-budget.md` (budget #3:
`MATERIAL_CSS` + both palette blocks ≤ 6'144 B raw / ≤ 1'536 B gzip) is the
guardrail — the implementation ticket measures with the `docs/css-delivery.md`
§3 method (extract from the demo render, gzip-9) and reports the new number;
if the rules would break the cap, they are shortened, not the cap raised
silently. (Note `css-delivery.md` §3 already records that `perf-budget.md`'s
quoted byte counts are stale; the implementation ticket updates whichever
doc its measurement contradicts.)

## 9. Implementation tickets (one file each, per `AGENTS.md`)

Tests at `crates/<crate>/tests/<name>.rs` (rule 2); the new module file is
created unwired first and wired by an explicit integration ticket (rule 3);
no `Cargo.toml`/`lib.rs` edits outside the ticket that owns them (rule 1).

1. **L1 — `crates/lumen-material/src/layout.rs`** (new file, unwired):
   `LayoutParts`, `layout`, `page`, `sidebar`, `sidebar_item` per §3,
   built only from `el`/`text`/`fragment` and static class strings
   (variant-match style; `child_opt`/Option handling for slots like
   `list_item`). No signals, no effects (§6).
2. **L2 — `crates/lumen-material/tests/layout.rs`** (new file): native
   `render_to_string` assertions (§10), reusing the `assert_classes` pattern
   of `crates/lumen-material/tests/components.rs` (every emitted class is
   defined in `MATERIAL_CSS` and vice versa for the rendered samples) —
   extend that file's exact-set test in the same ticket if it renders layout
   samples, and add the layout classes to its expected set there.
3. **L3 — `crates/lumen-material/src/lib.rs`** (integration): the §4/§5/§8
   rules appended to `MATERIAL_CSS` (var-only, measured against the §8 cap);
   the `layout` module declaration (placement is this ticket's choice, as
   with the unwired `list.rs` stub today); plus root re-exports
   `layout, page, sidebar, sidebar_item, LayoutParts` beside the existing
   component re-exports. No facade (`crates/lumen/src/lib.rs`) change needed
   (§3). `docs/components.md` gains layout sections in this ticket, and this
   file's status line flips to implemented-by-L3.
4. **L4 (docs, optional) — `examples/demo`**: switch the demo shell from the
   hand-rolled fragment to `layout(… app_bar(…), page-headline/card/button …)`
   so the shipped example exercises the shell. Separate ticket/file; not
   required for L1–L3 acceptance.

Deferred, explicitly separate tickets (not L1–L4 scope): collapsible/modal
drawer + toggle (needs builder keyboard/focus support first, §6), live
active-item/route swap (needs subtree swap + scoped disposal, §6),
icon set for `leading` (no icon system exists), app-bar actions slot
(`app_bar` signature change — rule 7 caution, its own design).

## 10. Rejected alternatives (recorded so they are not re-litigated)

| Alternative | Why rejected |
|---|---|
| `<div>` soup with `role="navigation"` etc. | Native `aside/nav/main/header` give implicit landmarks free; explicit roles duplicate them and drift (the `chip` `aria-selected` lesson). |
| Clickable `<li>`/`<div>` items with `onclick` | Only `onclick` exists; a clickable `div` is not keyboard-operable (`a11y.md` rule). Native `<a href>` is operable today and degrades to real navigation without JS. |
| `layout(sidebar, header, content)` positionally | Two adjacent `Option<View>` params swap silently. Named struct fields cost one type and read at the call site. |
| Hidden-state component (layout owns a collapsed `Signal`, toggle inside `app_bar`) | `app_bar(title)` has no slot for it and changing its signature touches shipped API; internally-created mirror effects leak handles (demo `mem::forget` posture; `docs/scope-design.md`). Caller-owned signals are the established pattern (`text_field`). |
| Per-item `Signal<String>` for class/`aria-current` (live active) | N effects + N leaked mirror handles per failed optimisation (§6); build-time `bool` costs nothing and is correct for SSR. |
| Mobile: `display:none` sidebar (rail/drawer look) | Navigation becomes unreachable in v1 — no toggle exists to reveal it, and the links leave the a11y tree. Stacked strip (§8) is less M3-drawer-like but functional. |
| `md-page` with `max-width` + centring | Imposes one layout opinion on every app (dashboards, data tables). Padding-only keeps the shell neutral; measures belong to content. |
| A `document(...)`/`shell(...)` full-HTML component | The library never assembles documents or delivers CSS (`css-delivery.md`); `<html lang>`, `<head>`, the `<style>` block and `#app` are host/demo responsibilities. A document component would fight that split and duplicate the demo's `main`. |
| Sticky app bar inside the column | Changes `app_bar`'s current static rendering for every existing user. If stickiness is wanted it is an app-bar ticket (possibly `position: sticky` in `.md-app-bar` with a scroll-margin audit à la `docs/scroll.md` §5.4) — stated here only so nobody assumes layout provides it. |

## 11. Acceptance tests for the implementation tickets

Native, via `render_to_string` (SSR and WASM share the tree, so string
assertions are meaningful — the `components.rs` test precedent), run as
`cargo test -p lumen-material` and reported per `AGENTS.md` rule 4:

- `page` alone → exactly
  `<main class="md-page" id="md-main" tabindex="-1">…</main>`; content
  passed through untouched.
- `layout` full shell → order skip-link, sidebar, header slot, main;
  `aria-label` from `sidebar(...)` present; exactly **one** `<main` and one
  `id="md-main"` in the string; the header slot renders byte-identically to
  a standalone `app_bar(...)` (slot is passed through, not rebuilt).
- `layout` without sidebar → wrapper class is `md-layout-single`, no
  `<aside>`/`<nav>`/`<ul>` in output; without header → no `<header>`;
  `skip_label: None` → no `md-skip-link` anywhere; `Some` → link present
  first, `href="#md-main"`.
- `sidebar` → `<aside><nav aria-label="…"><ul>` nesting; items rendered in
  order; empty item list renders an empty `<ul>` and does not panic.
- `sidebar_item` active → `md-sidebar-item-active` **and**
  `aria-current="page"`; inactive → neither (no `aria-current` substring at
  all — the `chip` contrast case); `leading: None` → no `md-sidebar-leading`
  span; `Some(view)` → span with `aria-hidden="true"` wrapping it; label and
  `href` with `<`, `>`, `"` are escaped in output (existing renderer escaping).
- Class/CSS closure: every class emitted by the samples above is defined in
  `MATERIAL_CSS`, and every `md-*` class in `MATERIAL_CSS` is accounted for
  (extend `rendered_classes_are_defined_in_material_css`).
- Token discipline: the new rules contain no hex colours — every colour
  declaration is a `var(--md-*)` reference (assertable by scanning the added
  rule text, or by the existing dark/light same-var-names test staying green:
  light/dark switching must require no layout change).
- CSS budget: measured per §8 and reported in the L3 ticket; ≤ cap.
- Regression: full `cargo test -p lumen-material` green, including the
  pre-existing component/palette suites unchanged (existing markup strings
  in `components.rs`/`tests/components.rs` must not move — `app_bar` output
  in particular).

Manual/browser checks belong to L4 (demo on both breakpoints, keyboard-only
pass, skip-link focus landing, 200 % zoom stacking) — recorded there, not
claimed by the native suite.
