# WASM event listeners: lifetime problem and disposal design

Status: B + C implemented in `crates/lumen-web/src/lib.rs` (roadmap
0.2, #43); browser verification and the §5 self-disposal edge remain
open — see "Implementation status" below.
Scope: the listener sites in the WASM renderer —
`crates/lumen-web/src/lib.rs` (`click`, `input`, `submit`, all routed
through the guard below). Anything about *adding* event types
(`input`, `submit`, …) is out of scope except where a disposal design
must not block them.

Priorities per `AGENTS.md`: performance > readability > design. This
note therefore prefers a boring, zero-cost-at-event-time fix over a
clever dispatch architecture.

## Implementation status

Verified against `crates/lumen-web/src/lib.rs`:

- **B + C implemented.** A private `ListenerGuard` (target element,
  event type, owned `Closure`) is stored in `Mount` as
  `_listeners: Vec<ListenerGuard>` (`#[cfg(target_arch = "wasm32")]`;
  native `Mount` unchanged). `build()` collects guards via
  `add_listener` beside the effects, and `mount()` stores the list in
  the returned `Mount`.
- **Removal on `Drop`, before closure release.** `ListenerGuard`'s
  `Drop` impl calls `remove_event_listener_with_callback(event, cb)`
  best-effort (`let _ =`, never panics) while its `cb` field is still
  alive; the closure is released only after the `Drop` body runs —
  the remove-before-drop ordering of §3.2/§6 by construction.
- **No `forget()` remains.** Grep for `forget()` in
  `crates/lumen-web/src` returns no matches. (The word "forgetting"
  survives only in prose in `Mount`'s doc: page-lifetime listeners are
  expressed by forgetting/owning the `Mount`, never an individual
  closure — the §6 rule.)
- **Remaining TODO — self-disposal edge (§5).** A handler that drops
  its own `Mount` mid-dispatch would drop its `Closure` on-stack;
  whether wasm-bindgen tolerates that (deferred invalidation vs.
  panic/abort) is unverified on wasm32. `ListenerGuard::drop` carries
  this caveat in-source. If it does not tolerate it, disposal during
  dispatch needs deferral before self-disposal can be relied on.
- **Remaining TODO — browser verification (§7).** Listener removal is
  unobservable on the native test path, so the wasm32 release build
  plus the manual/browser scenario (click increments → drop `Mount` →
  dispatch again: signal unchanged, no "closure invoked after being
  dropped" console error → re-mount: exactly one increment per click)
  is still outstanding.

## 1. Current state (verified in source)

- `crates/lumen-view/src/lib.rs:52` — an element description carries at
  most one handler: `on_click: Option<Rc<dyn Fn()>>`, set via the
  `onclick` builder (`:134`). There is no event argument and no other
  event slot.
- `crates/lumen-web/src/lib.rs:84-90` — on wasm32, `build()` wraps a
  clone of that handler in a `Closure<dyn FnMut()>`, registers it on the
  element with `add_event_listener_with_callback("click", …)`, then
  calls `cb.forget()` (comment: "scaffold: listeners live with the page").
  The `Closure` handle is owned by nothing after that line.
- `crates/lumen-web/src/lib.rs:17-21` — `Mount` documents "Dropping the
  returned `Mount` disposes all bindings (effects stop)" and stores
  only `Vec<Effect>`. That statement is currently **false for event
  listeners**: effects are disposed on drop (`Effect`'s `Drop` in
  `crates/lumen-core/src/lib.rs:213-220` deactivates and unregisters the
  computation), listeners are not and cannot be — nothing retains the
  information needed to remove them.
- SSR/native: `render_to_string` ignores handlers (correct), and the
  native `mount` fallback stores an empty `Mount`. Listener disposal
  must therefore be a wasm32-only concern inside the same `Mount` type.
- Contrast, the one correct pattern in the tree:
  `crates/lumen-router/src/lib.rs:149-160` (`on_popstate`) returns the
  `Closure` to the caller with the comment "keep alive at the call
  site". Lifetime is explicit and the caller can drop it. The renderer
  site does the opposite: it consumes the handle itself via `forget()`.

## 2. The problem: three objects, one leaked handle

A registered DOM listener in this stack is three linked objects, and
each has its own lifetime:

1. **The Rust `Closure`** (`wasm_bindgen::closure::Closure`) owning the
   boxed `FnMut` and its captures — here the cloned handler `Rc` and
   whatever that handler captured (signals, a router, app state).
2. **The JS function object** created for that closure, which the
   browser invokes on each event.
3. **The DOM registration** on the target element (type + JS function
   identity, i.e. what `remove_event_listener` must match exactly).

Three facts (wasm-bindgen guide, "Closures" / todomvc example) drive
everything below:

- **Dropping the Rust `Closure` invalidates the JS function.** If the
  browser still holds the registration and the event fires, invocation
  raises "closure invoked … after being dropped". Keeping the handle
  but never removing the registration is therefore *worse* than
  leaking: it converts a leak into a crash-on-click.
- **`forget()` skips invalidation by leaking.** It consumes the handle
  without running the destructor, so objects 1–3 live forever. There is
  no remaining Rust value from which the JS function identity (object 2)
  could be recovered, so removal (object 3) becomes impossible, not
  merely untidy.
- **Removal must precede the drop.** Teardown order is fixed: remove
  the registration with the *same* target, type string, and callback
  identity it was added with; only then may the `Closure` drop and
  invalidate/free objects 2 and 1.

### Consequences today

- **Contract mismatch.** `Mount`'s doc promises disposal; listeners
  ignore it. Callers that drop/replace a `Mount` (route change, dialog,
  remount) reasonably expect handlers to stop. They do not.
- **Unbounded wasm heap growth.** Every mount leaks one `Closure`: the
  JS function, the boxed `FnMut`, the handler `Rc`, and all handler
  captures. Page-lifetime apps (the demo forgets its `Mount` at
  `examples/demo/src/lib.rs:42`) never notice; any mount–unmount cycle
  accumulates permanently. Detaching an element does not help: the
  browser may GC the element, but the leaked Rust allocation is never
  freed.
- **Stale firing.** A forgotten handler remains callable for as long as
  something can dispatch to its element: a retained element reference,
  programmatic dispatch, or an event captured before disposal by other
  JS. It then mutates signals whose effects are already disposed —
  invisible state changes, wasted work, and surprising behaviour if the
  same signals are later remounted with fresh nodes.
- **Copied pattern risk.** `docs/forms.md` (§6) already plans `input`/
  `submit` listeners mirroring this exact `forget()` shape. Fixing the
  pattern *before* forms multiply it is much cheaper than fixing N
  call sites afterwards.

### Non-problems (keep in proportion)

- A single mount that lives for the whole page (current demos) works
  correctly today; the leak is one small closure per handler.
- Listener count is tiny (one optional `click` per element, built once
  at mount; Lumen has no re-render). Disposal cost is mount-lifetime
  bookkeeping, not per-event cost — this is why the simple options
  below are acceptable under the performance-first rule.

## 3. Requirements for any disposal design

1. **Store the triple.** Each registration must be recoverable as
   (target, type, callback). Target: a clone of the element/`EventTarget`
   (already retained by bound-attribute effects today, so little new
   retention). Callback: the un-forgotten `Closure` value itself.
2. **Remove before drop.** Registration removal must complete before
   the owning `Closure` is dropped/invalidated (§2). A guard whose
   `Drop` impl performs removal while the `Closure` is still a field
   satisfies this by construction.
3. **Mount-scoped at minimum.** Today there is exactly one ownership
   scope: the whole mounted tree (`Mount`). There is no runtime subtree
   removal (conditional/list children are built once at mount), so
   per-subtree disposal is future-proofing, not a v1 requirement.
4. **No per-event cost.** Disposal machinery must not wrap, gate, or
   re-check the handler on the hot path beyond what already exists.
5. **No new dependency or feature by default.** `EventTarget` (which
   provides both add and remove) is already an enabled web-sys feature
   (`crates/lumen-web/Cargo.toml:16`). Adding a crate such as
   `gloo-events` for this would need separate justification (bundle
   size, the #48 feature audit) and buys little over a small local guard.
6. **Native path untouched.** Non-wasm32 `Mount` keeps its empty shape;
   disposal types are `cfg(target_arch = "wasm32")`-only, like `build()`.
7. **Best-effort in `Drop`.** Removal happens during drop, possibly
   during unwinding; it must not panic. Failure is ignored, matching
   today's `let _ =` on add — but this should be a stated rule, not an
   accident.
8. **Public API preserved** (`AGENTS.md` rule 7): `mount`/`Mount` keep
   their names and signatures. Disposal rides on the existing
   drop-the-`Mount` contract; an explicit `dispose()` method is
   optional sugar, not a prerequisite.

## 4. Options

### Option A — Keep `forget()`, document page lifetime (status quo, formalised)

Change `Mount`'s doc to admit listeners live with the page; keep the
leak as a stated contract.

- Pros: zero code, zero risk, honest for single-mount apps.
- Cons: contract stays broken for remounting/SPA use; leak grows with
  every future event type and every remount; `Mount` drop becomes a
  half-disposal that callers cannot reason about.
- Verdict: acceptable only as a temporary label. This note exists
  because it was already flagged as scaffold (roadmap #43).

### Option B — Mount-owned listener registry (flat list, removed on `Mount` drop)

`build()` collects, next to the existing `Vec<Effect>`, one record per
listener: target clone + type string + the still-owned `Closure`.
`Mount` stores the records; dropping `Mount` removes every registration
(then the closures drop and free). This mirrors exactly how effects are
already collected and owned.

- Pros: smallest diff that makes the documented contract true; one
  owner, one scope, no new types exposed; removal order is irrelevant
  across distinct elements; reuses the `Mount` drop the API already
  promises. Per-event cost: unchanged (zero).
- Cons: granularity is the whole mount (matches today's tree lifetime,
  but if dynamic subtrees arrive, the flat list must be regrouped);
  `Mount` now retains a target-element clone per handler until drop —
  bounded and consistent with what effects already retain for
  attributes, but it does pin those elements for the mount's lifetime;
  an explicit iteration in `Mount`'s drop path must be ordered before
  the closure fields are released.
- Verdict: **recommended storage design for v1.**

### Option C — RAII listener guard (one record that removes itself on drop)

A private guard value per listener — target, type, `Closure` — whose
`Drop` impl calls remove-first using its still-alive fields; the
`Closure` field is released only after its own `Drop` body ran, which
gives the §3.2 ordering for free. Guards are stored wherever their
scope lives (in v1: `Mount`'s list, i.e. Option B's storage; later: a
per-subtree scope if conditional/list rendering gains runtime removal).

- Pros: ordering rule enforced by the type, not by convention at every
  call site; composes — the same guard serves `click` today and
  `input`/`submit` from forms tomorrow without new disposal logic;
  dropping a scope *is* disposal, no explicit traverse code to forget
  a case. This is also the shape the wasm-bindgen guide's todomvc
  example uses (stored callbacks removed in `Drop`).
- Cons: a new private type in `lumen-web` and a `Drop` impl to reason
  about (must never panic, §3.7); if made public it becomes API surface
  to maintain — keep it private until a second crate needs it (the
  router's caller-owned `Closure` return is the existing precedent for
  that day, and changing it is its own ticket).
- Verdict: **recommended mechanism**, combined with B: guards in
  `Mount`'s list. B without C risks an ordering bug in hand-written
  teardown; C without B has nowhere to live yet.

### Option D — One delegated listener on the container

Register a single listener per event type on the mount container.
Handlers move into a mount-owned map keyed by element identity; on an
event, walk from `event.target` up to the container and invoke the
matching handler. Disposal = remove the container listeners and drop
the map.

- Pros: O(1) DOM registrations regardless of handler count; disposal is
  trivially complete; no per-element target retention.
- Cons: largest change by far. `View`/`Element` have no handler
  identity today (would need ids stored per element — a `lumen-view`
  change, SSR must ignore them consistently); bubbling semantics leak
  in (non-bubbling events such as `focus`/`blur` need capture-phase
  workarounds, `stopPropagation` behaviour must be redefined);
  per-event cost becomes a target→container walk plus map lookup —
  small, but paid on every click forever, against the
  performance-first rule, to save bookkeeping that options B/C already
  make cheap; detaching a subtree no longer naturally detaches its
  handlers (the map must be pruned separately).
- Verdict: reject for now. Revisit only if handler counts become large
  (e.g. long keyed lists) *and* profiling shows registration/memory —
  not dispatch — dominating. Note disposal (this note's subject) is
  already solved by B/C without it.

### Option E — Tombstone flag instead of removal ("disposed" check in the handler)

Keep `forget()`, but each closure also captures a shared disposed flag
owned by `Mount`; dropping `Mount` sets the flags, and the handler
body returns immediately when set.

- Pros: tiny change; stale firing becomes a harmless no-op even if a
  registration somehow survives; also covers the re-entrancy edge in
  §5 partially.
- Cons: solves firing, not lifetime — the leak, the retained captures,
  and the per-click JS→Rust crossing all remain forever; adds a flag
  check per event (violates §3.4 in miniature). It is a safety net,
  not disposal.
- Verdict: not a standalone design. Optional belt-and-braces only if
  the §5 re-entrancy case proves real in practice.

### Option F — Rely on DOM detachment + browser GC

Remove nothing; when a subtree leaves the document, trust the browser
to collect element, registration, and JS function together.

- Cons: non-deterministic (an element referenced anywhere — a retained
  `web_sys` handle, a test, a handler capture — keeps firing); and if
  the Rust `Closure` was dropped rather than forgotten, the still-
  registered JS function is invalidated (§2) — GC does not rescue that
  ordering. With `forget()` the Rust side leaks even when GC reclaims
  the JS side.
- Verdict: reject as a mechanism. Detachment remains a useful
  complement (it is what makes a correctly removed listener's element
  collectable), never the disposal itself.

### Comparison

| Option | Disposal complete? | Leak after unmount | Cost per event | Change size | API change |
|---|---|---|---|---|---|
| A. Document the leak | No | Forever | None | Doc only | Doc only |
| B. Mount registry | Yes, mount-wide | None | None | Small (`lumen-web` only) | None |
| C. RAII guard (+B storage) | Yes, scope-wide | None | None | Small (`lumen-web` only) | None (private type) |
| D. Delegation | Yes | None | Walk + lookup | Large (`lumen-view` + renderer) | Internal ids |
| E. Tombstone flag | Firing only | Forever | Flag check | Tiny | None |
| F. GC on detach | No (nondeterministic) | Rust side forever | None | None | None |

## 5. Edge cases the implementation must decide

- **Disposal from inside a handler.** A click handler that (directly,
  or via navigation) drops the owning `Mount` removes its own
  registration mid-dispatch — legal for the DOM — but then drops the
  `Closure` whose body is currently on the stack. Whether wasm-bindgen
  tolerates that (deferred invalidation vs. panic/abort) must be
  verified on wasm32 before relying on it; if it does not, disposal
  triggered during dispatch needs deferral (e.g. teardown queued until
  the handler returns). This is the one genuinely uncertain point in
  options B/C and should be a named acceptance test, not a surprise.
- **DOM nodes are a separate question.** Dropping today's `Mount` stops
  effects but does not remove appended nodes from the container.
  Removing listeners does not require removing nodes, and conflating
  the two expands this ticket. Recommendation: a follow-up decides
  whether `Mount` should also detach its root nodes (needs the
  container + roots stored); until then the rule is "drop `Mount` to
  stop bindings and handlers; clearing the container is the caller's
  DOM operation".
- **Re-mount of the same `View`.** A `View` is plain data and can be
  mounted twice; each mount builds fresh elements and fresh closures,
  so with B/C the two mounts are independent and each disposes cleanly.
  Nothing in the design may assume one mount per `View`.
- **Future event types.** Forms will add `input`/`submit` records to
  the same registry/guard unchanged (type string is already data).
  Event-argument handlers later change the closure signature
  (`FnMut(Event)`-shaped), not the guard.
- **Order among listeners on one element.** Removal in any order is
  correct; reverse-registration order is the natural, readable choice
  and costs nothing.

## 6. Recommendation and cleanup rule

Adopt **B + C**: a private RAII listener guard (target + type +
owned `Closure`, removing its registration in `Drop` before the
closure is released), collected during `build()` beside the effects
and stored in `Mount`. When runtime subtree removal ever lands,
promote `Mount`'s flat list to per-subtree scopes reusing the same
guard — no disposal redesign needed. No new dependency, no public API
change, no per-event cost; the wasm32 `Mount` gains a field, the
native `Mount` stays empty.

The cleanup rule, to be stated in `Mount`'s doc when implemented:

> A listener lives exactly as long as its `Mount`. Dropping the
> `Mount` removes every registration first and only then releases the
> closures; after that, no handler of that mount can fire. Page-lifetime
> listeners are expressed by forgetting (or otherwise owning) the
> `Mount` itself — never by forgetting an individual closure.

## 7. Verification (for the implementation ticket, not this note)

Listener removal is unobservable on the native test path (native
`mount` is a string-render no-op), so acceptance needs the wasm32
build plus a manual/browser check, in line with
`docs/wasm-build-check.md`:

- `cargo build --target wasm32-unknown-unknown --release` green;
  `cargo test -p lumen-web` (native) still green.
- Manual scenario: mount a button whose handler increments a signal;
  click → increments. Drop the `Mount`; dispatch a click at the
  (detached) element → signal unchanged **and** no "closure invoked
  after being dropped" exception in the console. Re-mount the same
  `View` → exactly one increment per click (no double-firing).
- The §5 self-disposal scenario (handler drops its own mount) is
  exercised explicitly, or recorded as a known limitation with the
  reason.

## 8. Follow-up tickets (one file each, per `AGENTS.md`)

| # | File | Change |
|---|---|---|
| W1 | `crates/lumen-web/src/lib.rs` | Guard type + registry in `Mount` + collection in `build()`; `Mount` doc states the §6 rule. Native path unchanged. |
| W2 | `docs/wasm-events.md` | This file: replace "design note" status with the implemented rule + the §7 results. |
| — | (separate decision) | Whether `Mount` drop also detaches root DOM nodes (§5); router `on_popstate` adopting the guard type (public-API change, own ticket). |

Non-goals: event delegation (Option D), tombstone flags (Option E),
new event types, and any change to `lumen-view`'s `Element` shape.
