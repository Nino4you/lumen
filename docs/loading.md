# Loading states: suspense-like boundaries, spinner and skeleton (M3)

Status: **design only, nothing implemented. There is no async runtime
yet**, and this document deliberately does not invent one. It splits
"loading" into three separable pieces, says which of them can ship
today with the synchronous signal model, and defers the rest behind
explicit prerequisites:

1. **`LoadState<T>` — the data.** An enum held in a signal, written by
   whoever loads (today: app code in handlers/callbacks; tomorrow: a
   future executor). Pure state, no runtime assumptions. (§3)
2. **A boundary — the structure.** "Show fallback while pending, swap
   in content when ready." This needs a live conditional in the
   renderer that does not exist today. Designed in §4, phased as
   Phase B; Phase A states its limits honestly instead of faking it.
3. **Spinner and skeleton — the visuals.** Ordinary `fn(...) -> View`
   components in `lumen-material`, skin via `MATERIAL_CSS`, seed
   `#4F5BD5` / `SchemeTonalSpot` only. (§5) These can ship first.

Priorities per `AGENTS.md`: **Performance > Readability > Design**.
No existing public API is renamed or removed by anything here.

## 1. Current state (verified constraints)

| Piece | Where | Consequence for loading |
|---|---|---|
| `View` variants: `Element`, `Text`, `Dynamic(Signal<String>)`, `Fragment`, `Empty` | `crates/lumen-view/src/lib.rs:58-67` | The tree is complete plain data. There is no conditional, lazy, or pending variant. |
| `when(cond, ..)` / `child_opt(..)` | `lumen-view/src/lib.rs:151-172` | Resolved **at build time**. `when(false, ..)` at build stays empty forever; nothing re-evaluates it when a signal changes. |
| Components are `fn(...) -> View` | `AGENTS.md`, `docs/components.md` | A component body runs once. Reading a signal there is a snapshot (`get_untracked()` in SSR, `docs/signals.md`), not a subscription. |
| `render_to_string` walks once, `get_untracked()` everywhere | `lumen-view/src/lib.rs:195-235` | SSR can only ever show the branch that is true at snapshot time. |
| WASM `build()` creates DOM once; one `Effect` per `Dynamic`/bound attr | `crates/lumen-web/src/lib.rs:45-99` | No subtree can be inserted, removed, or swapped after mount. |
| `Mount` owns one flat `Vec<Effect>` | `lumen-web/src/lib.rs:19-21` | No per-subtree disposal exists yet — the prerequisite `docs/keyed-lists.md` §4 already identified (`build()` must return per-subtree effects). A boundary swap needs exactly that. |
| Signals are single-threaded (`Rc<RefCell<T>>`, `thread_local!` registry); synchronous effects; `batch()` coalesces | `crates/lumen-core/src/lib.rs:30-35,70-87,104-145` | No future can be spawned or awaited anywhere today. Producers are synchronous closures (handlers, app callbacks, SSR prefill). |
| `Signal::set` always notifies, even for equal values; `Computed` gates on `PartialEq` | `lumen-core/src/lib.rs:121-124,154-167; docs/signals.md` pitfall 4 | A boundary effect re-run must not rebuild a subtree when the same state is re-set. Branch-identity comparison is part of the design (§4.2), not an optimisation afterthought. |
| No timers, no executor, no fetch seam in any crate | grep over `crates/` (cf. `docs/snackbar.md` §2) | "Loads later" today means *app code calls `set()` later* (e.g. from a `wasm-bindgen` callback it owns). The framework can only offer the state shape and the visuals; the producer is the caller's. |
| `MATERIAL_CSS` has no animation, no visually-hidden utility, no disabled styles | `crates/lumen-material/src/lib.rs:22-46; docs/a11y.md` | Spinner/skeleton CSS is the first animation in the stylesheet → `prefers-reduced-motion` handling (§5.1, §6) is in scope from the first ticket, not retrofitted. |
| Streaming-SSR boundaries already designed (fallback now, segment later) | `docs/ssr-streaming.md` §5 | The client-side boundary in §4 is the same seam, viewed from the browser. Neither design pre-commits the other's wire format. |

## 2. Terminology: three problems, not one

| Situation | Correct presentation | Why |
|---|---|---|
| First load, layout roughly known (list, card, article) | **Skeleton** in a boundary fallback | Reserves layout → no content shift (CLS) when content lands; user sees the *shape* of what is coming. |
| First load, no known layout / short wait / inline spot (button, small region) | **Circular spinner** (indeterminate progress) | One small node; a skeleton would invent a layout that may not exist. |
| Refresh with data already on screen | **Keep the content**, small spinner/linear indicator nearby + `aria-busy` on the region | Blanking to a skeleton destroys focus, scroll, and readable content the user may be reading (§3.2, §6). |
| Action in flight (submit, save) | Busy control: spinner **and** disabled, so the action cannot fire twice | Needs a `disabled` parameter `button()` does not have yet (§5.4) — a dependency, not part of this design. |
| Known progress fraction (upload 40 %) | **Determinate** progress indicator | Out of scope: no producer can supply a fraction today. Never fake it by animating a determinate bar. |
| Load finished, result is empty | Content branch; the *empty* presentation is the caller's view | `Ready(empty)` is not `Pending`. Collapsing them is how "0 results" briefly flashes a skeleton (or vice versa). |
| Load failed, nothing shown yet | Error view with a retry affordance | Retry wiring (re-run producer) is app code; the boundary only selects the branch (§4.2). |
| Load failed, previous data shown | Keep previous content + inline error | Same rule as refresh: do not blank what the user already has. |

Non-goals: an async runtime/executor, data fetching, caching,
request deduplication, route-transition loading (the router resolves
synchronously today; a boundary belongs around the *page content
region*, never around `app_bar`/shell chrome, which must stay mounted
and interactive), and hydration of a pending boundary beyond the
snapshot rules in §4.3.

## 3. Phase A (now): `LoadState<T>` as signal data

### 3.1 Shape

Lean: a plain enum in `lumen-core` (next to `Signal`, no view
dependency, testable natively on day one), held as
`Signal<LoadState<T>>`:

```rust
// Sketch only — ticket L1 (§8). Not implemented.
pub enum LoadState<T> {
    /// A load is running. `previous` is set when re-loading with
    /// data already worth showing (refresh / refetch).
    Pending { previous: Option<T> },
    /// Load finished. `Ready(vec![])` is a genuine result, not loading.
    Ready(T),
    /// Load failed. Keeps `previous` for the same reason as above.
    /// `message` is producer-mapped display text (decision D2).
    Failed { message: String, previous: Option<T> },
}
```

Deliberate choices:

- **No `Idle` variant in v1.** "Not requested yet" is the caller's
  pre-load presentation (often `View::Empty` or a start screen), not
  a load result. Every variant added here multiplies boundary
  branches in §4; `Idle` can be added later if a real call site
  needs it (decision D1).
- **No separate `Refreshing` variant.** `Pending { previous: Some(..) }`
  *is* refreshing; the boundary decides fallback-vs-content from
  `previous.is_some()` (§4.2). One pending concept, one less branch.
- **Error is `String`, not a generic `E`.** `Signal<T>` reads already
  require `T: Clone`; a generic error would leak into every
  `Computed<LoadState<T>>` bound and the boundary's error closure.
  Structured errors stay producer-side (logging, retry policy) and
  are mapped to display text at `fail()` time.
- No `#[derive(PartialEq)]` promise on the enum itself: storage must
  not require it. The *boundary helper* (§4.2) adds a `T: PartialEq`
  bound, mirroring `Computed`'s precedent, only where it compares.

Helpers (methods on the enum; pure transitions, no I/O):

| Helper | Meaning |
|---|---|
| `is_pending()` / `value()` / `error()` | Branch tests. `value()` returns `Ready` data **or** `previous` — "what can be shown now", never `None` while refreshable data exists. |
| `begin(&mut self)` | Any state → `Pending`, preserving `Ready`/`previous` into `previous`. No-op-value (`Pending → Pending`) still re-sets the signal if the caller writes it back — see the guard rule in §3.3. |
| `succeed(&mut self, v)` | Any state → `Ready(v)`, dropping `previous` (it is either superseded or was `None`). |
| `fail(&mut self, message)` | Any state → `Failed`, preserving whatever was showable. |

### 3.2 Transition rules (the contract producers must keep)

```
            begin()                succeed(v)
  (any) ──────────────► Pending ──────────────► Ready(v)
                          │  ▲                     │
                          │  └────── begin() ──────┘   (previous = old Ready)
                          │ fail(m)
                          ▼
                       Failed { message, previous }
                          │  begin()                     (retry)
                          └──────► Pending { previous }
```

1. `begin()` is the **only** way into `Pending`, and it is called when
   a load actually starts — not at signal creation. A signal created
   as `Pending { previous: None }` at setup *is* "first load running"
   and will correctly show a skeleton in SSR; if nothing is loading
   yet, the caller simply has not built that view yet.
2. `previous` is never discarded except by `succeed()`. Refresh and
   failed-refresh both keep showing it (§2).
3. Completions are generation-checked (§3.3); a stale completion
   performs **no** write at all.
4. Writing state and everything derived from it (busy label, class,
   mirror signals) happens inside one `batch()` — the snackbar
   precedent (`docs/snackbar.md` §5.5): observers see one consistent
   snapshot, never "spinner gone, content still pending".

### 3.3 Stale completions and duplicate writes

Two hazards exist even without an executor (overlapping manual
triggers, callbacks from app-owned fetches):

- **Stale writer wins the race.** Load A starts, user retriggers,
  load B starts, slow A finishes last and overwrites B. Defence is
  the snackbar generation pattern (`docs/snackbar.md` §5.3), kept
  **producer-side in v1**: the producer handle owns a monotonic
  counter; every `begin()` increments it and returns the token;
  `succeed`/`fail` write only if their token is still current.
  `LoadState` itself carries no token (decision D3 revisits once a
  real runtime assigns generations).
- **Duplicate `set` rebuilds.** `Signal::set` always notifies
  (pitfall above), so `Pending → Pending` re-runs every subscriber,
  including a future boundary — which compares branch identity and
  no-ops (§4.2). Producers should still guard obvious duplicates
  with `get_untracked()` in handlers (`if !state.is_pending() { … }`);
  that is one comparison in the handler, cheaper than waking effects.

Cancellation is explicitly **not** promised in Phase A: dropping a
view/boundary disposes its effects, so a late completion writes to a
signal with no boundary subscriber — harmless, but the underlying
fetch (if the app owns one) is the app's to abort. A future runtime
design owns real cancellation.

## 4. Rendering: what Phase A can and cannot do

### 4.1 Phase A reality check (read this before promising a demo)

With build-once mounting (§1), Phase A can deliver:

- **SSR / first paint:** the caller builds the fallback *or* the
  content based on the state snapshot at build time (skeleton for
  `Pending{None}`, content for `Ready`, error view for `Failed`).
  Correct and useful for server-rendered first paint.
- **Leaf-level busy indicators that never change structure:** a
  button whose bound label/class signals toggle, an always-mounted
  spinner span shown/hidden by a bound class (the snackbar host
  pattern, `docs/snackbar.md` §5.1-5.2). The view is built once;
  only bound text/attrs change. This covers "save button busy" and
  "refresh indicator next to existing content" today.
- **The visuals themselves** (§5), as static views.

Phase A **cannot** swap a skeleton subtree for a content subtree
after mount, and no helper can pretend otherwise: a helper returning
a `View` built once has nowhere to put the second branch's effects
(a mirror `Effect` created in a component body is disposed when its
handle drops — `docs/signals.md` pitfall 2). The always-mounted
two-branch trick (build both, toggle visibility) is restricted to
small leaves: hidden branches still run their binding effects,
still occupy tab order unless carefully hidden, and double the
subtree cost permanently. It is a legitimate pattern for a button;
it is not a suspense boundary.

### 4.2 Phase B: the boundary (designed, blocked on prerequisites)

User-facing sketch (name is decision D4; `suspense` is the lean for
recognisability — Solid/Leptos/React users already know the word):

```rust
// Sketch only — ticket L7 (§8). Not implemented.
pub fn suspense<T: Clone + PartialEq + 'static>(
    state: Signal<LoadState<T>>,
    fallback: View,
    content: impl Fn(T) -> View + 'static,
    error: impl Fn(String) -> View + 'static,
) -> View
```

Behind the helper, `View` gains one variant (conceptually
`Boundary { … }`, type-erased like `on_click: Rc<dyn Fn()>`:
the helper captures `state` + both closures in one
`Rc<dyn Fn() -> View>` branch renderer). Both renderers must handle
it in the same step or the workspace stops compiling — the one
deliberate exception to the one-file rule, already sanctioned for
the streaming-SSR variant (`docs/ssr-streaming.md` §9 step 3).

**Branch selection.** `Pending{previous: None}` → fallback;
`Pending{previous: Some(v)}` → content(v); `Ready(v)` → content(v);
`Failed{message, previous: Some(v)}` → content(v) (the error is
surfaced by the content region itself, e.g. an inline banner the
caller composes — the boundary must not blank good data to show an
error); `Failed{message, previous: None}` → error(message).

**Renderer protocol (WASM).** Prerequisites first: per-subtree
build results (L6, shared with keyed lists) and an untracked-call
seam (L5, §4.2 last bullet).

1. `build()` reads the state with `get_untracked()`, builds the
   selected branch, and leaves an empty text-node **anchor** after
   the branch's nodes (same uniform-cursor trick as empty keyed
   rows, `docs/keyed-lists.md` §4). Exactly one boundary `Effect`
   is registered; its first run compares equal to the initial
   branch and does nothing (the hydration first-run-no-write
   pattern, `docs/hydration.md` §4).
2. The boundary effect reads **only** the state signal (tracked
   `get()`). It computes the branch key — fallback / content(value) /
   error(message, previous) — and rebuilds **iff the key changed**.
   `Ready(v)` re-set with an equal `v`, and `Ready(v) → Pending{Some(v)}`
   (refresh with identical data), are therefore no-ops: no DOM
   churn, focus preserved. This comparison is the §1
   always-notify mitigation, and it is why the helper needs
   `T: PartialEq`.
3. On a real change: **dispose the old branch's effects first**
   (drop its subtree mount), then remove its nodes, then build and
   insert the new branch before the anchor. Disposal-before-removal
   matters under `batch()`: a still-live effect must never write to
   a detached node (`docs/keyed-lists.md` §4).
4. Dropping the outer `Mount` disposes the boundary effect and the
   current branch's mount with it. Nested boundaries compose by the
   same rules (inner boundary is just a subtree of the outer branch).
5. **Untracked closure contract.** The branch renderer closure is
   invoked by the boundary effect, i.e. inside a tracked
   computation. Any `state.get()` / data `get()` inside `content`
   beyond the passed `T` would subscribe the *boundary* to that
   signal and rebuild the whole branch on every change — the exact
   cost this framework exists to avoid. Contract: `content` receives
   the state value as its argument and uses `get_untracked()` for
   any other signal it must snapshot at build time; live values
   inside the branch flow through ordinary `Dynamic`/bound-attr
   bindings as everywhere else. Defence in depth: ticket L5 adds a
   small `untracked(f)` helper in `lumen-core` (additive) so the
   renderer can call the branch closure with tracking suspended
   instead of relying on every caller behaving. `LoadState` is for
   load *completion*, not live data — content that updates per
   keystroke belongs in inner signals, and a producer that signals
   `Ready` on every poll is misusing the boundary (documented, not
   policed).

**What a swap costs semantically.** A branch rebuild creates fresh
DOM nodes: focus, selection, and uncontrolled-input state inside
the old branch are destroyed. That is acceptable for a loading
region (its whole point is that the real content did not exist yet)
and explicitly **not** acceptable around an interactive form the
user is already editing — hence rule §2: refresh keeps the content
branch (and, with an equal value, does not even rebuild it).

### 4.3 SSR, hydration, streaming, keyed lists

- **SSR (`render_to_string`):** snapshot branch selection with
  `get_untracked()`, emitting exactly the selected branch's markup
  — byte-identical to the caller hand-picking that branch today.
  Zero new bytes, no markers in v1. Snapshot tests stay meaningful.
- **Hydration:** the client boundary must snapshot-select the same
  branch the server rendered; a state divergence is a value
  mismatch → whole-root fallback per `docs/hydration.md` §8.
  Nothing about the boundary weakens that policy.
- **Streaming SSR:** when `docs/ssr-streaming.md` Phase 2 lands, a
  `Pending{None}` boundary is the natural client of its
  template+swap segments. This document fixes no wire format; the
  boundary variant is the seam both designs share.
- **Keyed lists inside a branch:** branch disposal disposes row
  mounts through the same per-subtree handle (L6). Skeleton rows
  are **not** keyed data rows — they carry no keys, no effects, and
  a caller-chosen count (§5.3); they must never be reconciled
  against real rows.

## 5. M3 visuals: spinner and skeleton

House rules (from `docs/components.md` / `docs/a11y.md`): plain
`fn(...) -> View` in `lumen-material`, semantic `md-*` classes only,
colours exclusively via `var(--md-*)` so light/dark is a class swap,
no new design language, singular-noun component names
(`docs/api-naming.md` §4), real text where state must be conveyed.

### 5.1 Circular spinner (indeterminate)

Lean API — one component, required accessible name, no size enum
until a call site needs one (decision D5):

```rust
// Sketch only — ticket L3 (§8). Not implemented.
pub fn circular_progress(label: &str) -> View
```

Markup contract (illustrative; the ticket pins exact bytes):

```html
<span class="md-progress" role="progressbar" aria-label="Wird geladen">
  <svg class="md-progress-svg" aria-hidden="true" viewBox="0 0 48 48">
    <circle class="md-progress-circle" cx="24" cy="24" r="20"></circle>
  </svg>
</span>
```

- **ARIA:** `role="progressbar"` with **no** `aria-valuenow`/
  `valuemin`/`valuemax` — that triple is what makes a progressbar
  determinate; omitting it is the correct indeterminate exposure.
  The label is the accessible name (required parameter, localised by
  the caller — "Wird geladen" follows the copy conventions in
  `docs/snackbar.md` §1). The SVG is decorative (`aria-hidden`).
  A spinner with an empty label is a caller bug; the signature
  makes emptiness visible at review, not at runtime.
- **Colour (tokens only):** active arc `var(--md-primary)`, track
  `var(--md-surface-container-highest)`. `primary` on `surface`
  passes AA non-text in both schemes (6.14 / 10.87,
  `docs/a11y.md`); the track-vs-screen pairings are decorative
  (the arc carries the meaning) but must be added to the contrast
  canary proposed in `docs/a11y.md` (§9).
- **Motion:** pure CSS, compositor-only properties (`transform`
  rotation of the SVG, stroke-dashoffset arc variation), no JS, no
  `Effect`, no per-frame signal writes — the spinner is a static
  view with zero reactive cost. It is the first animation in
  `MATERIAL_CSS`, so `@media (prefers-reduced-motion: reduce)`
  disables rotation and leaves a static arc segment visible
  (`docs/a11y.md` cross-cutting rule). Exact M3 metrics
  (diameter/track width/speeds) are verified against the M3 spec in
  ticket L3; the design here fixes only tokens and behaviour. Lean
  default size: 2.5 rem (40 dp) diameter, track 0.25 rem — aligned
  with the `md-btn` row height so an inline spinner does not shift
  layout next to a heading or button.
- **Determinate** (`aria-valuenow` + arc fraction) is deferred
  until a producer can supply a fraction (§2). Same component,
  later ticket, new decision — not a boolean parameter now.

A linear indicator (full-width bar under the app bar, the classic
refresh cue) is the same behaviour with a different box; it is
**not** in v1 scope. Add `linear_progress(label)` only when a real
refresh surface needs it, reusing the role/label/motion rules above.

### 5.2 Skeleton (layout placeholder)

Skeleton is **not an M3 component** — M3 standardises progress
indicators, not shimmer blocks. In Lumen it is a house pattern built
from existing tokens, stated plainly so nobody invents a colour:

- **Fill:** `var(--md-surface-container-highest)` — the highest
  fill token already used for field backgrounds. It is deliberately
  low-contrast against the screen (1.17–1.50, flagged in
  `docs/a11y.md`): a skeleton is decorative shape, not a UI
  component boundary, so the 3:1 non-text rule is not the bar —
  but it must never be the *only* loading cue. Every skeleton
  region pairs with a text status (§6).
- **Shape:** radii reuse existing values — `0.5rem` (chip) for
  blocks/lines, `50%` for circles, `0.75rem` (card) at card level.
- **Motion:** CSS opacity pulse between the fill token and
  `var(--md-surface-container-high)` — `opacity` only, no layout
  properties, disabled (static fill) under `prefers-reduced-motion`.

Lean primitive set (composable, no fake content):

```rust
// Sketch only — ticket L3 (§8). Not implemented.
pub fn skeleton_line() -> View    // text-line bar, 0.75rem tall
pub fn skeleton_circle() -> View  // avatar/disc, 2.5rem, round
pub fn skeleton_block() -> View   // media/card body block
pub fn skeleton_card(label: &str) -> View
    // md-card-shaped composite: circle + two lines inside the
    // §6 status wrapper. The one composite, because "card loading"
    // is the demonstrated shape; list-row composites wait for the
    // list component (`docs/components.md` has no list yet).
```

Every primitive is one element with `aria-hidden="true"`, no text,
no effects, no focusable descendants — a skeleton must never be
reachable by Tab or readable as content. Bars are bars, never
greyed-out fake words.

### 5.3 Layout reservation duty

A skeleton only earns its keep if its box matches the content box.
That includes the *count* problem: `skeleton_card` ×3 asserts
"about three cards", and the swap will shift if wrong. Guidance,
not enforcement: mirror the real content's container (`md-card`,
same padding/gap) and approximate the row count from what the
producer knows (page size, previous `Ready` length for refreshes).
The framework cannot measure content ahead of time, and this design
does not pretend to.

### 5.4 Busy button (dependency, not this ticket set)

In-flight actions want spinner + disabled on the control itself.
Today `button()` has neither a `disabled` parameter nor a way to
swap its label subtree after mount (`docs/a11y.md`: no disabled
state; `docs/components.md`: label is built once). Interim, callers
can compose a static busy button for SSR/first paint. The real
fix — `disabled` (+ M3 disabled colours from the palette) on
`button()` and a label-signal/boundary story — is its own ticket
against `docs/a11y.md`'s button gaps; this design records the
dependency so nobody builds a loading API that encourages
clickable spinners (double-submit by design).

## 6. Accessibility and timing rules

- **Name the wait.** Every spinner carries its `aria-label`
  (§5.1). Every skeleton region is wrapped by the caller (or
  `skeleton_card`) in:

  ```html
  <div role="status">
    <span class="md-visually-hidden">Wird geladen</span>
    <div aria-hidden="true">…skeleton…</div>
  </div>
  ```

  `md-visually-hidden` (clipped, not `display:none` — the
  `docs/snackbar.md` §5.2 lesson: hidden live regions miss
  announcements) is new CSS in ticket L4. Verify with a real
  screen reader before calling it done (`docs/a11y.md`
  verification rule); markup tests alone cannot prove announcement.
- **`aria-busy`:** set `"true"` on the loading region's wrapper
  while `Pending` (including refresh-over-content), removed/false
  when the branch settles. In Phase A the caller binds it from a
  mirrored `Signal<String>` (signals.md `Computed` mirror pattern,
  effect handle owned by the setup struct); Phase B does not
  auto-apply it, because a boundary may have several roots and no
  wrapper element to carry the attribute (§4.2). Recorded as a
  known limitation, decision D6.
- **Never steal focus.** Fallback appearing, content arriving, and
  spinner stopping move no focus. The one unavoidable focus event
  is a branch *rebuild* destroying a focused node (§4.2) — another
  reason refresh must not blank.
- **No colour-only state.** Pending vs ready is structure/text,
  never merely a recoloured container (WCAG 1.4.1, `docs/a11y.md`).
- **Flash policy is producer/timer territory.** Showing a spinner
  for a 30 ms load, or a skeleton that vanishes before it reads as
  layout, is a flicker bug — but there is no scheduler today to
  implement "delay fallback by *n* ms" or "minimum display *m* ms"
  with. The injected-timer seam from `docs/snackbar.md` §5.3 is the
  precedent when one exists. Until then: skeleton-on-SSR and
  leaf-busy patterns (§4.1) show immediately, producers that
  complete synchronously never enter `Pending` at all during a
  handler (write `Ready` directly inside `batch()`), and any
  threshold constant is a future ticket's judgement call — not an
  M3 token, and not to be invented here.
- **Retry must be reachable.** `Failed{previous: None}` views
  should offer a real `<button>` (native keyboard activation for
  free) whose handler calls `begin()` and re-runs the producer.
  The boundary selects the branch; it never invents the retry.

## 7. Performance notes

- **Visuals are free at runtime.** Spinner/skeleton views contain
  zero signals and zero effects; their CSS animations run on the
  compositor (`transform`/`opacity` only) with no JS frames and no
  `Effect` wakeups. Cost is a few static nodes + SSR bytes, in the
  same class as `card`/`chip` today. Skeleton node count is the
  only knob: keep bars few (one node per line/block — no nested
  wrapper per bar).
- **State writes are O(affected).** `begin`/`succeed`/`fail` are
  one signal write each (inside `batch()` with any derived busy
  signals). No producer path touches the tree.
- **Phase B boundary is O(branch) on transitions only.** One effect
  + one anchor per boundary; a swap builds/disposes exactly one
  branch. Steady-state updates inside the content branch remain
  one-effect-per-binding. The equality check that suppresses
  rebuilds is one `PartialEq` on the state payload per state write
  — bounded by producer write rate, not by page size. (If `T` is
  huge and writes are frequent, that producer wants inner signals,
  §4.2 — the check is the symptom, not the cause.)
- **No whole-page spinner.** A global overlay would wake effects
  across the tree and block independent regions; per-region
  boundaries keep cost and blast radius local (§2).
- Budgets: `docs/perf-budget.md` SSR allocation budget covers the
  added static markup trivially; no allocation is added to any
  existing path in Phase A.

## 8. Phasing (one file per ticket, per `AGENTS.md`)

| # | File | Change |
|---|---|---|
| L1 | `crates/lumen-core/src/load_state.rs` | New, unwired (§3): `LoadState<T>`, transitions, `value()`/`is_pending()`; in-file unit tests (transition table incl. previous preservation, `Ready(vec![])` ≠ pending, fail-after-ready keeps previous). No `lib.rs` edit. |
| L2 | `crates/lumen-core/src/lib.rs` | Integration: `pub mod load_state;` + re-export; facade re-export rides its own ticket (rule 1). |
| L3 | `crates/lumen-material/src/progress.rs` | New, unwired (§5): `circular_progress`, skeleton primitives + `skeleton_card`; in-file markup tests (role/label/indeterminate attrs, `aria-hidden` primitives, SSR snapshot). No `lib.rs` edit. |
| L4 | `crates/lumen-material/src/lib.rs` | Integration: module + re-exports; `MATERIAL_CSS` additions — `.md-progress*`, `.md-skeleton*`, `.md-visually-hidden`, both `@keyframes` and the `prefers-reduced-motion` block. `var(--md-*)` only. |
| L5 | `crates/lumen-core/src/lib.rs` | Additive `untracked(f)` (tracking suspension for §4.2 step 5) with a test that a read inside `f` subscribes nothing. Independent of L1/L2; needed only for Phase B. |
| L6 | `crates/lumen-web/src/lib.rs` | Per-subtree build results / subtree mount handle (shared prerequisite with `docs/keyed-lists.md` §4). Behaviour-preserving for existing `mount`. |
| L7 | `crates/lumen-view/src/lib.rs` **and** `crates/lumen-web/src/lib.rs` | The one sanctioned two-file ticket (§4.2): `View::Boundary` variant + `suspense()` helper + SSR snapshot branch in `lumen-view`; anchor/branch/build/dispose protocol (§4.2) in `lumen-web`. Native stub path falls back to SSR snapshot. |
| L8 | `crates/lumen/src/lib.rs` | Facade re-exports (`LoadState`, `suspense`, if names survive D4) — explicit integration ticket. |
| L9 | `crates/lumen-material/tests/loading.rs`, `crates/lumen-view/tests/loading.rs` | Public-API tests (§9). Separate files/tickets per rule 2. |
| L10 | `docs/components.md` | Component catalogue entries for the §5 visuals (separate docs ticket). |

Phase A = L1–L4 (+L9/L10). Phase B = L5–L8 (+browser tests, §9),
and only starts when a producer beyond manual `set()` exists —
building the boundary before anything can be pending asynchronously
would leave it testable only by hand-flipping signals, which the
native snapshot tests in §9 already cover for branch selection.

## 9. Acceptance tests (for the implementation tickets)

Phase A:

- `LoadState` transitions: every cell of the §3.2 table; previous
  survives `begin` and `fail`, is dropped by `succeed`;
  `value()` in each state; generation guard (stale token writes
  nothing — producer pattern test at the call-site level used by
  the demo/example).
- Markup (`render_to_string`, the existing pinning style):
  spinner carries `role="progressbar"` + the given `aria-label`
  and **no** `aria-value*`; decorative SVG hidden; skeleton
  primitives carry `aria-hidden="true"` and no text; `skeleton_card`
  contains the visually-hidden status text.
- Contrast canary rows (§5.1): arc `primary` and fill
  `surface-container-highest` pairings computed from `LIGHT`/`DARK`
  per the `docs/a11y.md` method, added when the canary lands.

Phase B:

- SSR snapshot: each state renders byte-identically to the
  hand-picked branch (fallback / content / error / content-with-
  previous); `Pending{Some}` and `Failed{Some}` render content.
- Native `mount` stub: no panic, effects empty (SSR fallback).
- Browser tests — **blocked on the hydration harness (H0,
  `docs/hydration.md` §11)**; native tests cannot observe DOM swap
  or disposal and must not be mistaken for coverage. Required
  identity assertions: fallback→content swap creates new nodes and
  disposes fallback effects (later writes to fallback-only signals
  run nothing); equal `Ready` re-set and `Ready→Pending{Some(same)}`
  create/dispose **nothing** (node identity preserved);
  `Ready(a)→Ready(b)` rebuilds content exactly once; nested
  boundaries; error branch; dropping the outer `Mount` disposes
  the live branch.
- Manual passes before Phase A is called done: keyboard-only
  (retry button reachable, skeleton/spinner never focusable),
  one screen-reader pass (progressbar named, status announced),
  reduced-motion check (static arc/fill, layout intact),
  light + dark.

## 10. Open decisions (for the tickets named)

| # | Decision | Lean |
|---|---|---|
| D1 | `Idle` variant in `LoadState`? | No in v1 (§3.1); add only on a demonstrated call site. |
| D2 | Error payload: display `String` vs generic `E` vs structured type | `String`, mapped producer-side (§3.1). |
| D3 | Staleness token: producer-side counter vs version field in the enum | Producer-side in Phase A (§3.3); revisit when a runtime assigns generations. The Phase B equality rule (§4.2) must be re-checked against whichever wins. |
| D4 | Boundary name: `suspense` vs `when_loaded`/`switch_on`; error branch as `Fn(String) -> View` vs static `View` | `suspense` + closure (message interpolation is the common case); static view is the fallback if the signature reads badly in the demo. Names are free now, expensive after wiring. |
| D5 | Spinner size/variant surface: single default vs size enum; SVG arc vs CSS border segment | Single default (2.5 rem) + SVG (faithful arc + dash animation, one element); CSS-segment is the fallback if SVG markup proves heavy in SSR snapshots. Metrics verified against M3 in L3. |
| D6 | Who applies `aria-busy` — caller wrapper vs boundary host element | Caller wrapper in v1 (§6); a host element changes SSR bytes/layout and is rejected unless a11y testing shows caller binding is missed in practice. |
| D7 | Fallback delay / minimum-display thresholds, and their timer seam | Deferred until a scheduler exists (§6); constants then are judgement calls in the producer/boundary ticket, never M3 tokens. |

## 11. Alternatives considered and rejected

- **Separate `is_loading: Signal<bool>` + `data: Signal<Option<T>>`** —
  the impossible-states machine: loading-with-no-data and
  failed-with-data both become representable-but-unhandled, and
  every call site re-derives the §3.2 table. One enum, one transition
  set, is the whole point of §3.
- **`Option<T>` where `None` means pending** — conflates idle,
  pending, failed, and genuinely-empty results (§2). Rejected by
  the `Ready(vec![])` test case alone.
- **Throwing/suspending reads** (React-style): a `get()` that throws
  a promise into a boundary. The tracker stack
  (`lumen-core/src/lib.rs:30-54`) has no unwinding discipline for
  this, effects must never be left half-subscribed, and there is no
  promise/future type to throw. Explicit state is the honest model
  for a synchronous core.
- **Always-mounted both branches, generalised** — fine for a button
  leaf (§4.1), rejected as *the* boundary: permanent double effects,
  hidden-focusable hazards, and double subtree cost on every page.
- **Global loading overlay / whole-page spinner** — blocks regions
  that are ready, couples unrelated loads, and contradicts the
  O(affected) model (§7). Route-level loading, if ever needed, is
  one boundary around the content region — still not an overlay.
- **JS-driven spinner/skeleton animation** (rAF/interval updating a
  signal): burns effect runs to animate what CSS does on the
  compositor for free, and creates the first animation loop in the
  framework (§5.1). Rejected.
- **Skeleton text** (grey bars shaped as fake words, or actual
  placeholder copy): bars are `aria-hidden` decoration (§5.2);
  fake words invite reading, and real placeholder copy leaks into
  search/AT as if it were content.

## 12. Summary

Ship the state and the pictures first: `LoadState<T>` (§3) plus the
M3 spinner and skeleton visuals (§5) need no runtime, no renderer
change, and no new dependency, and they make SSR/first-paint and
leaf busy states correct today. The suspense-like boundary (§4.2)
is designed against the renderer's known gaps — per-subtree
disposal (L6), untracked closure calls (L5), branch-identity
comparison — and lands when a real async producer exists to be
pending *for*. Throughout, the fine-grained contract is untouched:
loading is a signal write, a swap is one branch build, and steady
state remains one effect per binding.
