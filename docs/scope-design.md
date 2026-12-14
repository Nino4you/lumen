# Owner/Scope: automatic effect disposal

Status: design only, nothing implemented (ROADMAP #10). No code in this
document is compiled; signatures are the proposed contract for the
implementation tickets. Fits the current architecture: fine-grained
signals in `crates/lumen-core`, one effect per text/attribute binding in
the renderer (`crates/lumen-web`), components are functions returning a
`View`, no VDOM (`AGENTS.md`). Priorities stay **performance >
readability > design**.

## 1. Problem today

Lifetime management is manual and all-or-nothing:

- `Effect::new(f)` (`lumen-core`) runs `f` immediately and returns a
  handle. Dropping the handle disposes the effect; `dispose()` stops it
  explicitly. `let _ = Effect::new(...)` kills the effect at the end of
  the statement — keeping it alive means finding somewhere to store the
  handle (`let _e = ...`, a struct field, or `mem::forget` for
  page-lifetime effects; see `docs/signals.md`, "Effect disposal").
- `Computed::new(f)` has no `dispose` at all. Its internal computation
  is kept alive by the `REGISTRY` and by subscriber lists, so dropping
  the `Computed` handle does not stop recomputation.
- The WASM renderer collects every binding effect into one flat
  `Vec<Effect>` inside the returned `Mount`
  (`crates/lumen-web/src/lib.rs`, `build(view, doc, &mut effects)`).
  Dropping `Mount` drops the vec and disposes everything — the whole
  tree at once. There is no way to dispose one subtree (one list row,
  one conditional branch) without dropping the entire `Mount`, which
  `docs/keyed-lists.md` §4 already flags as a renderer prerequisite.
- Effects created inside another effect, or inside a component body
  that runs repeatedly, accumulate: each creation runs immediately and
  subscribes, and nothing cleans up the previous generation
  (`docs/signals.md`, pitfall 2). Symptoms are duplicate runs and
  memory growth, with no error.

The missing concept is an **owner**: a node that knows every computation
created under it, so disposing the owner disposes them all, recursively.

## 2. Concept

**Owner** is the concept; **`Scope`** is the proposed public Lumen type
for it (one type, not two). A scope forms a tree:

```text
root Scope (e.g. one Mount, or one user scope)
├── computations created directly under it (effects, computeds)
└── child Scopes
    ├── computations …
    └── computations created during a parent computation's run
        (per-run frame, see lifetime rule 5)
```

- A scope owns **computations** — the internal `Rc<Computation>` behind
  `Effect` and `Computed`. It does not own signal values (§6, rule 8)
  and does not own DOM nodes (that stays renderer state, §5).
- Ownership is assigned **at creation time**, in `register()` inside
  `lumen-core`, based on the innermost current frame — never at signal
  read time. `get()` subscription and owner assignment are separate
  mechanisms that happen to both live in thread-local stacks today
  (`TRACKER` for subscription, the proposed owner stack for disposal).
- Registration is cheap: one `Rc` clone pushed onto a `Vec`, at creation
  only. The hot path (`get`/`set`/notify) never consults the owner, so
  the O(affected) update cost is unchanged.

## 3. API sketch

Additive only: existing public API (`signal`, `Effect`, `Computed`,
`batch`, `mount`, …) is unchanged in name and signature (AGENTS.md
rule 7). `Scope` lives in `lumen-core` and is re-exported by the
`lumen` facade in the integration ticket.

```rust
// lumen-core (proposed)
#[derive(Clone)]                    // cheap Rc handle, like Signal
pub struct Scope { /* Rc<ScopeInner> */ }

impl Scope {
    /// A detached root scope: no parent, disposed only explicitly
    /// (or by an integration point such as Mount, see §5).
    pub fn new() -> Scope;

    /// A child scope registered with this parent. Disposing the
    /// parent cascades into the child (rule 6).
    pub fn child(&self) -> Scope;

    /// Install this scope as the current owner frame while `f` runs,
    /// restore the previous frame afterwards. Nesting is allowed,
    /// like `batch`. Computations created during `f` — directly or
    /// via nested closures that run synchronously inside `f` — are
    /// registered here unless an inner frame takes precedence (rule 2).
    pub fn run<R>(&self, f: impl FnOnce() -> R) -> R;

    /// Dispose this scope and everything under it. Idempotent.
    pub fn dispose(&self);

    pub fn is_disposed(&self) -> bool;
}

// Explicit registration without relying on the current frame
// (e.g. creation inside an event handler that captured the scope):
impl Effect {
    pub fn new_in(scope: &Scope, f: impl FnMut() + 'static) -> Self;
}
impl<T> Computed<T> {
    pub fn new_in(scope: &Scope, f: impl FnMut() -> T + 'static) -> Self;
}
```

Usage shapes:

```rust
// User code: no handles to store, disposal cascades.
let scope = Scope::new();
let view = scope.run(|| {
    let label = Computed::new(|| count.get().to_string()); // owned by scope
    Effect::new({ let label = label.clone(); move || label_sig.set(label.get()) });
    //      ^ handle discarded: still alive, scope owns the computation
    el("p").child(label_sig.clone()).build()
});
scope.dispose(); // stops the mirror effect and freezes the Computed

// Renderer: Mount owns a root scope (see §5); dropping Mount disposes it.
```

Two deliberate choices:

- **Cloneable handle, explicit `dispose()`, dropping a clone is a
  no-op.** Scope clones will be captured by `'static` closures, so
  `Rc::strong_count` is not a reliable "last owner" signal, and
  auto-disposing when one clone drops would dispose early and
  unpredictably. RAII is provided where it is reliable: at
  integration points that hold the single root handle (`Mount`, §5).
- **`new_in` as the explicit escape hatch.** `run` is ambient
  (thread-local current frame, like `batch`); `new_in` states the
  owner at the call site for readability when no frame is current.

Deferred, not in the sketch: `on_cleanup(f)` hooks (run once at
disposal). They are the natural future home for releasing the WASM
click `Closure`s the renderer currently `forget()`s, but they are a
separate ticket (ROADMAP #43) and not needed for effect disposal.

## 4. Lifetime rules

1. **Registration at creation.** `Effect::new` / `Computed::new`
   (and the `new_in` variants) register the computation with the
   current frame after creating it. Signals are never registered.
   With no current frame and no `new_in`, the computation is
   **detached** and behaves exactly as today: the `Effect` handle's
   drop/`dispose()` is the only lifetime control. There is no implicit
   global/root scope — that would silently change the meaning of every
   existing discarded handle.
2. **Innermost frame wins.** Precedence: a running computation's
   per-run frame > enclosing `Scope::run` frame > detached. A
   computation created while an effect/computed body runs belongs to
   that run, even inside a `scope.run(...)`.
3. **Handle ownership transfers to the scope.** For a
   scope-registered effect, dropping the returned `Effect` handle no
   longer disposes; the scope retains the `Rc<Computation>`.
   `Effect::dispose()` still stops it immediately. For detached
   effects, drop = dispose, unchanged. (Implementation consequence:
   `register()` marks the computation scope-owned and `Drop for
   Effect` only deactivates detached computations.) This is the one
   intended semantic change, and it applies only inside a scope.
4. **Disposal is idempotent and cascading.** `dispose()` first marks
   the scope disposed (so re-entrant creation during disposal is
   inert, rule 7), then disposes child scopes and own computations in
   reverse creation order, then clears the lists. A computation that
   is currently running finishes its current run but never runs again;
   one queued in `batch`'s pending list is skipped at flush (the
   existing `active` check already guarantees this). Disposing twice,
   or disposing a computation that was already manually disposed, is
   a no-op — same guarantee the existing `dispose` tests pin.
5. **Per-run frames fix nested creation.** Computations created
   during a run of effect/computed *C* are disposed **before *C*'s
   next run** (and when *C* itself is disposed). Re-running an outer
   effect therefore never accumulates inner effects from the previous
   run — the direct fix for `docs/signals.md` pitfall 2. Computations
   created directly under a scope (not during a run) persist until
   that scope is disposed.
6. **Child scopes.** Disposing a parent cascades to children even if
   child handles/clones are still alive; disposing a child affects
   neither parent nor siblings. Dropping a child handle does not
   dispose it. No detach/reparent in v1 — reparenting is a new scope
   plus recreation.
7. **Creation under a disposed scope is inert, not an error.**
   `Effect` body does not run (the returned handle is valid but
   already disposed); `Computed` seeds its initial value with one
   untracked run and then never recomputes. `debug_assert!` in both
   cases, defined behaviour in release — the same policy as duplicate
   keys in `docs/keyed-lists.md` §6. `Scope::run` on a disposed scope
   still executes the closure (view building is harmless); only
   computation creation is inert.
8. **Signals are not owned.** A `Signal` created inside a scope may
   escape, be set, and be read after the scope is disposed; disposal
   never invalidates signal clones. What ends is only the reaction:
   disposed effects stop running, and a `Computed` whose owner was
   disposed returns its last cached value forever (frozen, readable).
9. **No revival.** A disposed scope or computation cannot be
   reactivated; create a new scope/computation. There is no
   "re-run this scope" operation.
10. **Single-threaded, like everything else in `lumen-core`.** All
    reactivity state is thread-local `Rc` state today; `Scope` is
    likewise `!Send` and its current-frame stack is per-thread.

**Disposal ≠ memory reclamation (known limitation, inherited).**
Subscriber lists are append-only today (`docs/perf-model.md` §5.2):
disposal — manual or via scope — deactivates the computation and
removes it from the registry, but the signal's subscriber vec still
holds an `Rc<Computation>` until the signal itself is dropped, and for
renderer bindings the closure captures (signal clone, DOM node) form a
reference cycle. Scope disposal therefore guarantees "never runs
again", not "freed while the signal lives". Pruning subscriber lists
on dispose requires recording each computation's dependencies (a
change to `get()`), which is a separate, later ticket; scope disposal
is designed so that pruning can be added inside the dispose path
without API changes.

## 5. Renderer integration (`Mount` today)

Current WASM path: `mount(view, container) -> Mount` walks the tree in
`build(view, doc, &mut effects)`, pushing one `Effect` per
`View::Dynamic` / `AttrValue::Bound` into `Mount._effects: Vec<Effect>`;
dropping `Mount` disposes all of them. Native `mount` renders to a
discarded string and owns no effects.

Proposed, signature-compatible migration (implementation tickets, one
file each per AGENTS.md):

1. `Mount { _effects: Vec<Effect> }` becomes `Mount { scope: Scope }`
   (private field, no public break). `mount` creates a root
   `Scope::new()` and builds inside `root.run(|| build(...))`; each
   binding's `Effect::new(...)` auto-registers (rule 3 lets the
   renderer discard the handle). `build` drops its `&mut Vec<Effect>`
   parameter.
2. `Mount` gets an explicit `Drop` impl calling `scope.dispose()`, so
   dropping `Mount` keeps today's semantics exactly: all bindings
   stop. Disposal, not scope-handle drop, does the work (§3).
3. Native `mount` is unchanged in behaviour: snapshot via
   `render_to_string`, no effects created, empty scope. SSR creates no
   computations and needs no scope.
4. **Per-subtree scopes are the follow-up, not v1.** Only node types
   where the renderer must later remove a subtree get their own child
   scope: list rows (`RowMount { scope, nodes }` in
   `docs/keyed-lists.md` §4 — dispose the row scope before removing its
   nodes), and any future live conditional/route region (dropping the
   old page's `Mount` then disposes exactly that page). A scope per
   element/fragment during ordinary `build` would allocate a
   `ScopeInner` per node for no disposal benefit today — rejected for
   v1 on performance grounds; the root scope keeps registration cost
   identical to today's `Vec<Effect>` pushes (one `Rc` push per
   binding).

`lumen-core` stays DOM-free: scopes know computations only. DOM nodes
remain renderer state paired with their scope by the renderer
(`RowMount`), never stored in core.

## 6. Migration and compatibility

- Nothing is renamed or removed. `Effect::dispose()`, drop semantics
  for detached effects, the `mount(...) -> Mount` signatures, and SSR
  output are unchanged. The facade gains one re-export (`Scope`).
- Existing manual code outside any `scope.run(...)` is untouched
  (detached, rule 1). Code moved inside a scope changes only where
  discarded handles previously died immediately — they now live until
  scope disposal. That is the feature; `docs/signals.md` pitfall 2 and
  the disposal section should be updated in the implementation ticket.
- Phasing (one ticket/file each, tests in
  `crates/<crate>/tests/<name>.rs` per AGENTS.md; `lib.rs` wiring in a
  separate integration ticket):
  1. `lumen-core`: `Scope`, owner stack, registration + transfer
     (rule 3), per-run frames (rule 5), `Computed` registration and
     freeze-on-dispose (rules 4, 8).
  2. `lumen-web`: `Mount` over a root scope (§5.1–5.3).
  3. Subtree scopes for keyed-list rows once that renderer lands.
  4. Later/separate: subscriber pruning on dispose (§4 note),
     `on_cleanup` for listener disposal (§3).

## 7. Acceptance tests for the implementation tickets

- Scope disposal stops multiple effects and computeds created inside
  it; effects outside it (or detached) keep running.
- Discarded `Effect` handle inside a scope lives until disposal;
  discarded handle outside any scope still dies immediately (legacy
  pin).
- Child scope: parent disposal cascades; child disposal leaves
  parent/siblings running; double dispose is safe.
- Nested creation: an effect created inside another effect is disposed
  before the outer effect's next run (run counter does not accumulate
  across N outer runs).
- During `batch`: computations queued when their scope is disposed are
  skipped at flush; an effect disposing its own scope mid-run finishes
  that run and never re-runs.
- Creation under a disposed scope: effect body never runs, computed
  returns its seed value and stays frozen; signals remain readable and
  settable after disposal.
- Renderer: dropping `Mount` stops all bindings (later `set()` runs
  nothing); with row scopes, removing a row disposes only that row's
  effects. Native `mount`/`render_to_string` output unchanged.
