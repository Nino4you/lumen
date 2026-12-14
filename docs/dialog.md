# Dialog design — Material 3 modal dialog for Lumen

Status: **design only, nothing implemented** (roadmap ticket #37,
`docs/ROADMAP_100.md`). This file is the contract for the follow-up
implementation tickets in §11; each of those is exactly one file, per
`AGENTS.md`. Priorities: **Performance > Readability > Design**
(Material 3, seed `#4F5BD5`, `SchemeTonalSpot`).

Scope: the M3 *basic* dialog (modal, centred, scrim, headline,
supporting text, actions) as required v1, plus the *full-screen*
dialog as a designed stretch variant. Menus, bottom sheets, and
snackbars are separate components (`docs/a11y.md` flags dialog/list/
snackbar as roadmap #35–39 work that must be designed before coding).

## 1. Current state and the gap

Verified against the code this design must fit:

| Piece | Where | Consequence for a dialog |
|---|---|---|
| `View` / `Element` / `ElementBuilder` | `crates/lumen-view/src/lib.rs:48-165` | The only handler slot is `on_click: Option<Rc<dyn Fn()>>` (`.onclick(...)`, line 134). No keydown, close, cancel, focus, or blur handler exists — noted in `docs/a11y.md:148-155`. Bound attributes take `Signal<String>` only (`bound_attr`, line 130; `AttrValue::Bound`). |
| Conditional rendering | `when(cond: bool, …)` and `.child_opt(...)`, `lumen-view/src/lib.rs:149-170` | Both are **build-time snapshots**. Under mount-once rendering they cannot open/close anything after mount. |
| Components are pure `fn(...) -> View` | `crates/lumen-material/src/components.rs`; `AGENTS.md` | `switch`/`checkbox` stubs take a caller-owned `bool` snapshot because state can only be read at build time today. A `dialog(open: bool, …)` in that shape would be frozen at page load. |
| WASM renderer | `crates/lumen-web/src/lib.rs:44-99` | Builds DOM once, one `Effect` per bound text/attribute, wires `click` only (with the `cb.forget()` scaffold lifetime, line 89). web-sys features are `Window, Document, Element, Node, Text, HtmlElement, Event, EventTarget` (`crates/lumen-web/Cargo.toml:16`) — no `HtmlDialogElement`. |
| Signals | `crates/lumen-core/src/lib.rs` | `Signal::get()` tracked / `get_untracked()` untracked; `set` **always notifies**, even for an unchanged value (line 121-124); `batch()` coalesces; a running effect cannot re-enter itself (lines 45-54). No `Effect` may be created in a component body — it would leak and multiply (pitfall documented in `docs/signals.md`). |
| Tokens / CSS | `crates/lumen-material/src/palette.rs`, `…/src/lib.rs:20-44` | `--md-scrim` already exists: `#000000` in both schemes (`palette.rs:96,132`, emitted at line 189). `MATERIAL_CSS` has no dialog rules yet; the only scrim use is the card shadow. `button` has no `:focus-visible` rule (`docs/a11y.md:170-175`) — dialog actions will need one. |
| A11y baseline | `docs/a11y.md:179-182,278-281` | No focus management exists today; dialogs must move focus in, contain it, and return it on close, without obscuring focus (WCAG 2.4.11). |

**Consequence:** a dialog cannot be a pure function of a `bool`. It
needs (a) a caller-owned `Signal<bool>` as the single source of truth
for openness, (b) one small generic extension to the view tree so the
renderer can bind a boolean attribute, and (c) renderer-side handling
for the dialog element that a plain attribute write cannot express
(`showModal()`, backdrop clicks, the `close` event). Everything else —
scrim painting, inert background, focus containment, Escape, focus
restoration — is delegated to the native `<dialog>` element.

## 2. Decision summary

| Decision | Choice | Why |
|---|---|---|
| Element | Native `<dialog>` + `showModal()` / `close()` | Top layer (no z-index fights with `app_bar`), `::backdrop` scrim, inert background, Tab containment, Escape with `cancel`/`close`, and focus restoration are browser behaviour — zero per-keystroke Rust work and no focusable-element bookkeeping in the renderer. |
| Open state | Caller-owned `Signal<bool>`, bound via a new generic `BoundBool` attribute value on `open` | Mount-once rendering (§1); one effect per binding is the house perf model, so toggling costs O(1) effect runs, not a rebuild. |
| Mounting | Dialog subtree is **always mounted**; closed = no `open` attribute (`display:none` by UA stylesheet) | No structural/reactive view variant exists (§1); inner bindings stay subscribed while closed and are ready on open. Conditional mounting is rejected in §12. |
| Scrim | `::backdrop` styled from the existing `--md-scrim` token at M3's 32 % opacity | No extra DOM node, paints in the top layer, themeable by palette class swap like every other component. |
| Roles | Native implicit `dialog` role; `aria-labelledby` → title heading id; **no** explicit `aria-modal` (see §6) | House rule is no redundant ARIA on native elements (`docs/a11y.md:133-134`). |
| Focus trap / Escape / restore | Native modal-dialog behaviour; renderer only syncs `open`, forwards backdrop clicks, and writes dismissal back to the signal via a new typed `on_close` slot | Replacement would need keydown/focusin slots, live focusable queries, an inert stack, and scroll locking in `lumen-web` — most of the feature's code, in the hottest path (§8, §12). |
| Actions | Caller passes ordinary `View`s (normally `button(...)`) that set the signal themselves | Reuses the existing component and its `Fn() + 'static` handler pattern; the dialog never needs to know what "confirm" means. |
| Variants | `DialogVariant::{Basic, FullScreen}` mirroring `ButtonVariant`; Basic is v1, FullScreen is a stretch ticket | Same roles/focus/Escape contract, different CSS and actions placement (§9). |
| Explicitly not in v1 | Generic event enum, effects created inside `dialog()`, a `View::Dialog` variant, a portal, manual focus trap, entry animation, non-dismissible (cancel-veto) dialogs | §12 and §13. |

## 3. Proposed API (sketch, not implemented)

Following the existing shapes — plain function returning `View`,
caller-owned state, `'static` closures, variants as an enum next to
the function (`button` + `ButtonVariant` in `components.rs:9-35`):

```rust
pub enum DialogVariant { Basic, FullScreen }

pub fn dialog(
    open: Signal<bool>,                  // caller-owned source of truth
    variant: DialogVariant,
    title_id: &str,                      // caller-supplied, unique, stable (§6)
    title: impl Into<View>,              // text or Signal<String>
    content: impl Into<View>,            // supporting text / a form / any View
    actions: impl IntoIterator<Item = View>, // normally button(...)s
) -> View
```

Contract points:

- **`open` is the only state.** The component stores a clone of it in
  an internal `on_close` handler (§5) so Escape/scrim dismissal writes
  `false` back. There is deliberately **no `on_close` parameter in
  v1**: the caller owns the signal and can observe dismissal with a
  setup-time `Effect` (the documented pattern in `docs/signals.md`);
  confirm/cancel actions are the caller's own buttons. Adding a
  notification callback later is an additive new function, not a
  signature change.
- **`title_id`** is required, not auto-generated. A global counter
  would make SSR output depend on build order/count (breaking the
  "what you test is what you ship" snapshot property of
  `render_to_string`) and would poison any future hydration
  (roadmap #46). The caller owns uniqueness, exactly as with ids in
  hand-written HTML. Duplicate ids across two dialogs are a caller
  bug; the component cannot detect them without a global registry,
  which this design rejects (§13).
- **`title` as `impl Into<View>`** allows a `Signal<String>` caption,
  like `button`'s label. The component renders it inside its own
  `<h2>` (see §6) — it must not reuse `headline()`, which emits the
  page's only `<h1>` (`components.rs:90-92`).
- **`actions` order is DOM order = visual order** (flex row, §9):
  dismissive action first, confirming action last, per M3. This also
  makes the browser's default initial focus land on the safe action
  (§8).
- No `Effect`, `Computed`, or signal is created inside `dialog()`.
  The function only builds plain data; the renderer creates the one
  binding effect for `open` at mount, as it does for every other
  bound attribute (`docs/signals.md`, pitfall 2).

Call-site shape (illustrative):

```rust
let confirm_open = signal(false);
let trigger = button("Delete note", ButtonVariant::Text, {
    let o = confirm_open.clone();
    move || o.set(true)
});
let dlg = dialog(
    confirm_open.clone(),
    DialogVariant::Basic,
    "delete-note-title",
    "Delete this note?",
    "This cannot be undone.",
    [
        button("Cancel", ButtonVariant::Text, {
            let o = confirm_open.clone();
            move || o.set(false)
        }),
        button("Delete", ButtonVariant::Filled, {
            let o = confirm_open.clone();
            move || { /* app work, then */ o.set(false) }
        }),
    ],
);
```

## 4. Markup produced

One `<dialog>` node; slots are plain `<div>`s. Attribute presence —
never `open="false"` — carries the boolean (§5).

Closed (initial page load, `open == false`):

```html
<dialog class="md-dialog" aria-labelledby="delete-note-title" tabindex="-1">
  <h2 id="delete-note-title" class="md-dialog-headline">Delete this note?</h2>
  <div class="md-dialog-content">This cannot be undone.</div>
  <div class="md-dialog-actions">
    <button type="button" class="md-btn md-btn-text">Cancel</button>
    <button type="button" class="md-btn md-btn-filled">Delete</button>
  </div>
</dialog>
```

Open snapshot (`render_to_string` with `open == true`) adds exactly
`open=""` to the `<dialog>` tag and is otherwise identical. That
snapshot is the native-test path and only that: in the browser the
renderer promotes the element to a modal dialog with `showModal()`
(§5), which an `open` attribute alone does not do — a static
`dialog[open]` is shown non-modally, is not inert behind, and does
not respond to Escape. SSR-first/no-JS rendering of an initially-open
dialog inherits the same caveat `docs/forms.md` already accepts for
native forms: SSR output is for tests/snapshots, the WASM mount is
the product path. Exact attribute order is for the implementation
ticket to pin in tests (existing component tests pin exact strings,
e.g. `filled_button_markup`).

## 5. Open/close mechanics and signals

### 5.1 The boolean binding (new, generic)

Add one `AttrValue` variant in `lumen-view` — the boolean counterpart
of `Bound(Signal<String>)`:

- Builder: `.bound_bool_attr("open", sig)` next to the existing
  `.bound_attr(...)` (`lumen-view/src/lib.rs:130`), storing
  `AttrValue::BoundBool(Signal<bool>)`.
- SSR (`render_to_string`): `true` → `open=""`; `false` → attribute
  **omitted entirely**. `open="false"` would still open the dialog —
  the same boolean-attribute trap `docs/forms.md` flags for
  `disabled`. The generic rule also serves future `hidden` /
  `disabled` / `checked` bindings.
- WASM renderer: one `Effect` per bound attribute, as today. `true`
  → `set_attribute(name, "")`, `false` → `remove_attribute(name)` —
  **except** `(tag == "dialog", name == "open")`, which instead calls
  `showModal()` / `close()` on the `HtmlDialogElement` and never
  touches the attribute. This special case is contained in
  `lumen-web`'s `build()`, the same place `docs/forms.md` proposes
  special-casing `value` on inputs; builders and SSR see no
  difference. Setting the attribute on a dialog element would produce
  a non-modal dialog and lose inert/Escape/backdrop behaviour.

Adding a variant to the public `AttrValue` enum is additive (no
existing name removed — `AGENTS.md` rule 7); exhaustive matches in
`lumen-view`/`lumen-web` gain one arm in their own tickets (§11).

### 5.2 Sync guards (required, not optional)

`Signal::set` notifies unconditionally, and the renderer's effect
runs once immediately at mount. The sync effect must therefore be
idempotent:

- `true` and `!el.open()` → `showModal()`. Calling `showModal()` on
  an already-open dialog throws `InvalidStateError`; a double
  `set(true)` (handler bug, batched re-set) must be a no-op — and
  must not steal/re-move focus either.
- `false` and `el.open()` → `close()`. `close()` on a closed dialog
  is harmless, but guarding keeps the "already closed" dismissal path
  (§5.3) uniform.

### 5.3 Dismissal write-back (new `on_close` slot)

Add a second typed handler slot to `Element`, mirroring `on_click`
exactly (the pattern `docs/forms.md` §3.1 establishes for
`on_input`/`on_submit`): `on_close: Option<Rc<dyn Fn()>>` +
`.onclose(...)`. No event object leaks into `lumen-view`; the tree
stays plain, target-independent data.

Renderer wiring for a `<dialog>` element, alongside the existing
click wiring (same `cb.forget()` scaffold lifetime — listener
disposal is roadmap #43, not this work):

1. **`close` event → invoke the `on_close` slot**, if present.
   `dialog()` always installs one: it clones `open` and does
   `open.set(false)`.
2. **`click` event where `event.target === dialog element` →
   `close()`** (scrim click, §7). The renderer adds this listener
   only for `dialog` elements.
3. **`cancel` event → attached nowhere.** Escape is allowed to
   proceed natively, which fires `close` (§8).

Full transition table — every path ends with signal and DOM agreeing,
and the `close`-event write-back terminating instead of looping
because the bound effect is guarded (§5.2) and a running effect
cannot re-enter itself (`lumen-core` re-entrancy protection):

| Cause | DOM effect | `close` event | Signal write-back |
|---|---|---|---|
| Action button / app code: `open.set(false)` | effect: `close()` | fires → slot runs `open.set(false)` again (same value; subscribers re-run once, effect no-ops) | already `false` |
| Escape key | browser fires `cancel`, then closes | fires → slot `open.set(false)` → effect sees already-closed, no-op | `true → false` |
| Scrim click | renderer listener: `close()` | fires → as above | `true → false` |
| App code: `open.set(true)` while closed | effect: `showModal()` (focus moves in, §8) | — | — |
| App code: `open.set(true)` while open | guarded no-op (no throw, no refocus) | — | — |
| Mount with `open == true` | initial effect run: `showModal()` | — | — |

Multi-signal actions (do work + close) should use `batch(...)` so
subscribers observe one consistent state; deferred notifications
flush once, and the dialog effect then closes exactly once
(`docs/signals.md` §`batch`).

Handlers read/write with `get_untracked()` / `set()` only — never a
tracked read in a handler (§3 contract, `docs/signals.md` pitfall 1).

### 5.4 What stays mounted

Because the subtree is always mounted (§2), its inner bindings
(dynamic text, the `text_field` value, …) keep their subscriptions
while closed. Cost: one effect per binding alive during closed
periods — the same cost any always-mounted page content pays, and
`display:none` keeps it out of layout, tab order, and the
accessibility tree at zero runtime branches. Benefit: opening is a
single attribute-effect run; inner state (draft text, scroll) is
preserved across open/close cycles; nothing is rebuilt or re-created
per opening. That is the mount-once perf model applied unchanged.

## 6. Roles and accessible names

| Aspect | Design | Rationale |
|---|---|---|
| Role | Native `<dialog>` → implicit `dialog` role. **No `role` attribute.** | Redundant ARIA on native elements is a house anti-pattern (`docs/a11y.md:133-134`). |
| Modality | **No explicit `aria-modal`** in v1. `showModal()` puts the dialog in the top layer and inerts the background; that modal state is what the browser exposes. | `aria-modal="true"` is required on a `div`-based dialog, redundant on a native modal `<dialog>`. This is a verify-don't-assume item: the manual screen-reader pass in §10 must confirm a modal context announcement in at least one AT/browser pair; if it fails, adding the static attribute is a one-attribute follow-up that changes nothing else. |
| Accessible name | `aria-labelledby="{title_id}"` → the `<h2 id="{title_id}">` rendered by the component. Always present; the dialog is never unnamed. | APG pattern for modal dialogs; name from visible text, so sighted and AT users get the same label. `aria-label` with duplicated string text is rejected (drift risk, §12). |
| Description | None wired in v1. Supporting text stays plain content; the browser exposes it as static text inside the dialog. | A `content_id`/`aria-describedby` parameter can be added when a real call site needs the description announced as part of the name calculation context; guessing it now adds API surface without a consumer. Listed in §13. |
| Closed dialog | No `aria-hidden`: closed dialogs are `display:none` (UA stylesheet), hence absent from tab order and the accessibility tree. | Manual `aria-hidden` on a focusable subtree is a known focus-trap bug source; the platform rule avoids it entirely. |
| Background while open | Inert (native modal): not focusable, not clickable, removed from sequential navigation. Some screen readers can still browse it in virtual-cursor mode — a known native-dialog platform limitation, accepted in v1, noted for the SR pass. | Reimplementing stronger isolation would mean managing `inert` on the app root by hand (§12). |
| Scrim | No node, no role — it is the `::backdrop` pseudo-element (§7). | Nothing for AT to announce, nothing to focus, nothing to trap. |
| Title heading level | `<h2>` always. | Dialogs sit inside a page whose `<h1>` is `headline()`; an `<h2>` keeps the outline valid. `docs/a11y.md:241-256` already flags the missing h2–h6 helpers — the dialog emits its own internal heading rather than growing that API in this ticket. |
| Actions | Existing `button()` → native `<button type="button">`, name from content. | Already the accessible pattern; icon-only actions remain the caller's `aria-label` obligation the a11y checklist already documents. |

## 7. Scrim

- **Painting:** one CSS rule (§9) — `background: var(--md-scrim)` at
  M3's 32 % opacity. `--md-scrim` is `#000000` in both schemes
  (`palette.rs:96,132`), so opacity, not a second token, produces the
  M3 scrim. Palette swaps (light/dark/seed) restyle it with no
  component re-render, consistent with every other `MATERIAL_CSS`
  rule.
- **Click dismissal:** a click on the backdrop is delivered to the
  `<dialog>` element itself (`event.target === dialog`); clicks on
  headline/content/actions target those descendants and never
  dismiss. Clicks on the dialog's own padding also target the dialog
  element and therefore dismiss — that padding region is part of the
  "outside the content" area in M3 terms and is the accepted area
  (`1.5rem` around the slots, §9). The renderer implements exactly
  this one target check (§5.3); no geometry math.
- **Dismissibility:** v1 basic dialogs are always dismissible by
  scrim and Escape, per M3 (both gestures mean "cancel"). This
  includes destructive confirmations: dismissing *is* the safe
  default action, and the confirming button is the only destructive
  path. A non-dismissible variant (required-action, in-progress)
  needs a veto on the native `cancel` event (the handler must be
  able to `preventDefault`) plus scrim-click suppression — deferred
  to §13 rather than half-built here.
- **No separate scrim `<div>`:** a hand-rolled scrim would sit under
  the top layer, double-paint with `::backdrop`, and need its own
  z-index/extent management. The pseudo-element is one rule and zero
  nodes.

## 8. Focus trap, initial focus, Escape, focus return

All four behaviours are the native modal-dialog contract; the
component's job is only to guarantee the conditions they need
(focusable fallback, sane action order, no trapped-focus theft) and
to state the honest limits.

| Behaviour | Mechanism | Design obligation |
|---|---|---|
| **Trap** | `showModal()`: sequential focus (Tab / Shift+Tab) is contained in the dialog and wraps; background is inert. The browser evaluates focusability live at each Tab, so dynamically added/removed controls need no re-registration. | None in Rust code — and that is the point. No `keydown`/`focusin` slots, no focusable-element query, no wrap-around arithmetic in `lumen-web` (which would run on every Tab press and need the same maintenance a browser already does). |
| **Initial focus** | Browser modal focus algorithm on `showModal()`: an `autofocus` descendant wins if present, else the first focusable descendant, else the dialog itself. | (1) The component sets `tabindex="-1"` on the `<dialog>` so the fallback target always exists — a dialog with no focusable descendants (empty `actions`, all-disabled) still receives focus and still announces its name. (2) **Never autofocus a destructive action.** Callers order actions dismissive-first (§3), so the default landing is the safe button. (3) A caller wanting a field focused passes `.attr("autofocus", "")` on a raw builder control today; an `autofocus` parameter on `button()`/`text_field()` is an existing a11y gap (`docs/a11y.md:122-129`), not dialog work. SSR passes the attribute through unchanged. |
| **Escape** | Native: Escape on a modal dialog fires `cancel`, then (not prevented in v1) closes it, firing `close`. Only the topmost of stacked modal dialogs receives it. | Renderer attaches no `cancel` listener (§5.3); the `close` → `on_close` → `open.set(false)` chain is the write-back. A plain non-modal `<dialog open>` created by raw `el(...)` does **not** respond to Escape — the distinction is precisely why §5.1 syncs via `showModal()` and never via the attribute in the browser. |
| **Focus return** | Native on close: focus returns to the element focused before `showModal()` (normally the trigger button). | Free for the common path. Limit: if the trigger was removed from the DOM while the dialog was open (e.g. its list row was deleted), the browser falls back to `<body>`; there is no `focus()` API in `lumen-view` today to do better, and inventing one for this edge is out of scope (§13). Callers who must refocus programmatically need that API first. |
| **Visible focus** | `.md-dialog:focus-visible` (§9) for the container fallback; actions/fields need their own rings. | Prerequisite CSS ticket adds `.md-btn:focus-visible` (2 px `primary` outline, reserved space, mirroring `.md-field-input:focus` — the one themed focus style that exists) since dialog actions are buttons and `docs/a11y.md:170-175` already marks this missing. Without it, a trapped-but-invisible focus would fail WCAG 2.4.7 inside the dialog. Container outline uses `outline-offset` so it never clips under the dialog's rounded corners; focus must also not be obscured by the app bar behind the scrim (WCAG 2.4.11) — the dialog is centred in the top layer with internal scrolling (§9), and the manual pass (§10) checks it at 200 % zoom. |

Stacked dialogs (a dialog opening another): native `showModal()`
supports a modal stack — only the topmost is focusable/Escape-target,
each close restores focus into the dialog beneath. Each dialog keeps
its own `Signal<bool>` and `title_id`; no stack bookkeeping in
Lumen. Opening dialog B from an action in dialog A: set A `false`
and B `true` inside one `batch(...)`; effects flush once each, focus
restores through the stack natively. To be verified manually (§10),
not by string tests.

## 9. Visual / CSS design (`MATERIAL_CSS` additions)

All values are M3 dialog specs expressed with existing tokens
(`var(--md-*)` only, so palette class swaps restyle the dialog with
no re-render — the invariant in `crates/lumen-material/src/lib.rs:18-19`).
Draft rules for the CSS ticket; exact shadow tuning is a visual
check in that ticket, listed here as token-bound, not pixel-bound:

| Selector | Rule essence |
|---|---|
| `.md-dialog` | `background:var(--md-surface-container-high);color:var(--md-on-surface);border:none` (kills UA dialog border) `;border-radius:1.75rem` (M3 extra-large, 28 dp) `;padding:0` (slots own padding) `;width:max-content;max-width:min(35rem,calc(100vw - 3rem))` (M3 max 560 dp, 24 dp viewport margins) `;max-height:calc(100dvh - 3rem);box-shadow:0 1px 3px var(--md-scrim)` (card's scrim-shadow idiom; elevation tuning in-ticket) |
| `.md-dialog::backdrop` | `background:var(--md-scrim);opacity:.32` (M3 scrim 32 %) |
| `.md-dialog:focus-visible` | `outline:2px solid var(--md-primary);outline-offset:2px` |
| `.md-dialog-headline` | headline-small grade: `font-size:1.5rem;line-height:2rem;font-weight:400;color:var(--md-on-surface);margin:0;padding:1.5rem 1.5rem 0` (`margin:0` is load-bearing — the component emits an `<h2>`, whose UA margins `MATERIAL_CSS` does not reset today) |
| `.md-dialog-content` | `font-size:1rem;line-height:1.5rem;color:var(--md-on-surface-variant);padding:1.5rem;overflow:auto` (long content scrolls inside; the container and its focus targets never clip) |
| `.md-dialog-actions` | `display:flex;justify-content:flex-end;gap:.5rem;padding:0 1.5rem 1.5rem` |
| `.md-dialog-full` (stretch) | full-screen variant: `width:100vw;height:100dvh;max-width:none;max-height:none;border-radius:0;background:var(--md-surface)` with actions rendered in a header row instead of the footer (structure branch in the component, identical roles/focus/Escape behaviour) |
| `.md-btn:focus-visible` (prerequisite) | `outline:2px solid var(--md-primary);outline-offset:2px` — same treatment the field input already has (`docs/a11y.md:166-169`) |

Rules deliberately absent in v1: entry/exit animation or transitions
(`MATERIAL_CSS` has none anywhere today, so reduced-motion risk is
nil per `docs/a11y.md:268-270`; any future animation must be gated
behind `prefers-reduced-motion`), an icon slot (M3 basic dialogs may
show a centred icon above the headline; Lumen has no icon
infrastructure and decorative-icon `aria-hidden` conventions are
unsettled — §13), and width breakpoints beyond the `max-width`
clamp above (the clamp already yields full-bleed-with-margins on
small viewports).

## 10. Composition guidance and acceptance

Placement and usage rules the component doc (follow-up ticket, §11)
must state:

- Mount the dialog **once near the end of the root fragment** — after
  main content, never inside a `<button>`/`<label>` (invalid nesting)
  and never behind `when(open)` (§12). DOM position does not affect
  painted order (top layer), but reading/focus order in the document
  stays sane.
- Trigger: an existing `button(...)` whose handler does
  `open.set(true)` with a cloned signal. Actions: caller's
  `button(...)`s; do app work, then `open.set(false)` (or both in
  `batch(...)`).
- Form dialogs compose `text_field(...)` etc. as `content`; the
  known `on_input` wiring gap (`docs/forms.md` §1) is inherited, not
  fixed here. Autofocus a field via raw `.attr("autofocus", "")`
  (§8).

Automated (native, per `AGENTS.md` rule 2 — new test file in
`crates/lumen-material/tests/dialog.rs`):

- [ ] Closed snapshot: no `open` attribute at all (guards the
  `open="false"` trap); `aria-labelledby` present.
- [ ] Open snapshot: `open=""` present, everything else identical.
- [ ] Title pairing: the rendered `id` equals `aria-labelledby`;
  title is an `<h2>`, not `<h1>`.
- [ ] Actions render in caller order with their `md-btn` classes;
  empty `actions` still renders a valid named dialog.
- [ ] `DialogVariant::FullScreen` adds `md-dialog-full` (stretch
  ticket).
- [ ] CSS canary: `MATERIAL_CSS` contains `.md-dialog::backdrop`
  bound to `var(--md-scrim)` and no hard-coded scrim hex — palette
  swaps must keep working.
- [ ] `cargo test -p lumen-view -p lumen-web -p lumen-material`
  green (component + view/renderer tickets), result reported in the
  implementing ticket, per `AGENTS.md` rule 4.

Manual (WASM, documented not automated in v1 — native string tests
cannot observe modal behaviour and must not pretend to):

- [ ] Keyboard-only: Tab from trigger opens via Enter/Space;
  focus lands in dialog (safe action or autofocus target);
  Tab/Shift+Tab cycle inside, never reaching the page; Escape
  closes and focus returns to the trigger.
- [ ] Scrim click closes; click on content/actions does not.
- [ ] Double `open.set(true)` while open: no throw, no refocus.
  Programmatic close, reopen after close, close-while-closed: all
  no-ops, no console errors.
- [ ] Dynamic content: a `Signal<String>` title/content bound inside
  the dialog updates while closed and while open; inner field state
  survives a close/reopen cycle.
- [ ] Stacked dialogs: B over A, Escape closes only B, focus returns
  into A, then to the page trigger.
- [ ] 200 % zoom / long content: content scrolls internally, focused
  control never obscured; light and dark schemes both pass contrast
  for headline (`on-surface` on `surface-container-high`) and
  supporting text (`on-surface-variant` on the same).
- [ ] One screen-reader pass (§6 `aria-modal` verification item).

## 11. Implementation tickets (one file each, `AGENTS.md` rule 1)

Order matters: 1–3 are prerequisites for 5; 4 is independent.

| # | File | Change |
|---|---|---|
| D1 | `crates/lumen-view/src/lib.rs` | `AttrValue::BoundBool(Signal<bool>)` + `.bound_bool_attr(...)`; `Element.on_close` + `.onclose(...)`; SSR rule (set `""` / omit). Unit tests in-file for both snapshots. |
| D2 | `crates/lumen-web/Cargo.toml` | Add `HtmlDialogElement` to the web-sys feature list (explicit Cargo exception, as in `docs/forms.md` F2). |
| D3 | `crates/lumen-web/src/lib.rs` | In `build()`: bound-`open`-on-`dialog` → guarded `showModal()`/`close()` effect (never attribute); `close` event → `on_close` slot; click with `target === dialog` → `close()`. Native `mount` fallback unchanged. |
| D4 | `crates/lumen-material/src/lib.rs` | §9 rules appended to `MATERIAL_CSS`, including the `.md-btn:focus-visible` prerequisite. |
| D5 | `crates/lumen-material/src/dialog.rs` | New unwired stub with `dialog()` + `DialogVariant` (file first, per `AGENTS.md` rule 3 — the `switch.rs`/`checkbox.rs` precedent). |
| D6 | `crates/lumen-material/tests/dialog.rs` | §10 native tests. |
| D7 | integration (explicit ticket) | `mod` + re-export in `crates/lumen-material/src/lib.rs`; section in `docs/components.md`; dialog row in `docs/a11y.md`. Each sub-item is its own one-file ticket if split. |

## 12. Alternatives considered

- **Custom `<div role="dialog" aria-modal="true">` + scrim `<div>` +
  hand-rolled trap/inert/scroll-lock.** Rejected for v1: it is the
  only variant that puts real work on every Tab press (focusable
  query + wrap logic in `lumen-web`), needs keydown/focusin view
  slots that do not exist, needs an inert/stack manager for the app
  root, and needs z-index discipline against `app_bar`. It remains
  the documented fallback if a target platform lacks modal
  `<dialog>` — at which point it is a renderer feature, not a
  component variant, and should be designed as such.
- **Conditional mount** (`when(open.get_untracked(), …)` at build
  time, or rebuilding the whole `Mount` per toggle). Rejected: the
  first is a snapshot that cannot react (§1); the second rebuilds
  the page and destroys inner state/focus/effects on every open —
  the exact cost the no-VDOM model exists to avoid.
- **A `View::Dialog` variant / reactive-structural fragment.**
  Rejected for v1: plumbing a new variant through SSR + both
  renderers for one component, when a bound boolean attribute plus
  a tag-scoped renderer special case (the `docs/forms.md` precedent)
  achieves the same with one additive enum variant. Revisit if the
  keyed/reactive-structural work (roadmap #16) lands a general
  mechanism this could ride on.
- **Mirror `open` into a `Signal<String>`** (`"true"`/`""`) via a
  `Computed` + mirror `Effect` (the workaround in `docs/signals.md`
  for `Computed` bindings). Rejected: boilerplate at every call
  site, stringly-typed state, and it walks straight into the
  boolean-attribute trap (`"false"` still opens). The generic
  `BoundBool` (§5.1) is smaller and reusable.
- **Generic event slot** (`Rc<dyn Fn(Event)>` with
  `KeyDown`/`FocusIn`/`Close` variants). Rejected: leaks
  browser-event concepts into the target-independent view tree;
  typed slots (`on_close`, like `on_click`/`on_input`) keep
  `lumen-view` plain data.
- **`aria-label` (string title) instead of `aria-labelledby`.**
  Rejected: duplicates the visible headline as a second source of
  truth that drifts when the title is a signal.
- **Portal rendered at body end by the renderer.** Unnecessary:
  `showModal()`'s top layer makes DOM position irrelevant to
  painting; a portal would add renderer parent-surgery for no
  observable gain.

## 13. Deferred / open questions

- **Non-dismissible dialogs** (scrim/Escape veto): needs an
  `on_cancel` slot whose handler can veto (`Fn() -> bool` — allow
  close or not) in both `lumen-view` and `lumen-web`, plus
  scrim-click suppression. Design when a real call site appears;
  v1 basic dialogs are always dismissible (§7).
- **`open` initial-focus niceties:** an `autofocus` parameter on
  `button()`/`text_field()` (existing a11y gap), and programmatic
  refocus when the trigger vanished while open (§8). Both need
  small view/renderer API that this ticket should not invent
  sideways.
- **Icon slot, `aria-describedby` content id, full-screen header
  layout details, entry/exit animation** (with
  `prefers-reduced-motion` gating): additive later; none changes
  the signal/role/focus contract above.
- **Duplicate `title_id` detection:** deliberately caller-owned
  (§3). A debug-only registry was rejected for the same
  determinism/global-state reasons as auto-generated ids.
- **Listener lifetime:** dialog listeners inherit the renderer's
  `cb.forget()` scaffold (roadmap #43). If listener disposal lands
  first, D3 should use it; the contract above does not depend on
  either choice.
