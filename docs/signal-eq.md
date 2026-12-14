# Evaluation: PartialEq guard in `Signal::set` (skip notify when equal)

Status: evaluation only (ROADMAP #4 in `docs/roadmap-0.2.md`). No code change
in this ticket. Priorities per `AGENTS.md`: **Performance > Readability >
Design**, and existing public API (`signal`, `Effect`, `el`,
`render_to_string`, `Palette`, `button`, ...) must not be renamed/removed
without an explicit decision.

## Question

Should `Signal::set(v)` skip subscriber notification when `v` equals the
value already stored, instead of always assigning and notifying?

## Current behaviour (verified in `crates/lumen-core/src/lib.rs`)

- `Signal::set` (lines 121-124) unconditionally assigns and calls
  `notify_all()`. `Signal::update` (lines 126-129) unconditionally mutates
  in place and notifies. Neither compares values.
- `notify_all()` clones the subscriber `Vec<Rc<Computation>>` (`O(S)`),
  then each subscriber re-runs synchronously: a tracked `get()` (dedup
  scan `O(S)` plus a full clone of `T`), then typically one DOM write
  (`set_data` / `set_attribute`, one effect per binding, no VDOM). See
  `docs/perf-model.md` sections 1.2 and 5.2.
- Inside `batch()`, an equal-value `set` still pays the subscriber-vector
  clone and the pending-list dedup scan (`O(P)` per notification), even
  though the coalesced effect run is what is saved.
- `Computed` is the existing exception: its internal effect compares with
  `!=` before calling `inner.set(next)` (lines 163-166), and it requires
  `T: Clone + PartialEq + 'static` for exactly this reason. Note it
  compares via `get_untracked()`, which clones the whole `T` just to
  compare it — an allocation a borrowed comparison inside `set` would
  not need.
- Documented today as a pitfall (`docs/signals.md`, "Expecting `set` to
  skip unchanged values"): callers must guard manually with
  `get_untracked()`, which clones `T` per check.

## Options considered

### A. Guarded `set` by default (split impl blocks) — recommended, see below

Rust cannot offer the same method name twice with and without a
`PartialEq` bound, and there is no stable specialization. So default-on
guard requires splitting definitions:

```rust
impl<T: Clone> Signal<T> {
    pub fn get(&self) -> T { /* unchanged */ }
    pub fn get_untracked(&self) -> T { /* unchanged */ }
    pub fn update(&self, f: impl FnOnce(&mut T)) { /* unchanged: always notifies */ }
    pub fn set_always(&self, v: T) { /* assign + notify, unconditional */ }
}

impl<T: Clone + PartialEq> Signal<T> {
    /// Assign + notify only if `v != current`.
    pub fn set(&self, v: T) { /* borrowed compare, early return */ }
}
```

Both paths delegate to one private `set_inner(v, force)` helper so the
assign/notify logic exists once. `set` keeps its `()` return type.

Consequences:

- `T: PartialEq` types (all current in-repo uses: `i32`/`i64`/`u32`,
  `String`, `bool`, `Vec<String>` in router, view bindings, forms
  sketches, tests) compile unchanged and gain the skip.
- Non-`PartialEq` types lose the name `set` (compile error at the call
  site — loud, migratable) and must use `set_always`. That is a
  rename-shaped breaking change for those types only; see Cons.
- `update` stays in the `Clone`-only block, name and unconditional
  semantics unchanged for every `T`.

### B. Keep `set` unconditional, add `set_if_changed(&self, v) -> bool`

Additive `impl<T: Clone + PartialEq>` method returning whether it stored
and notified. Fully non-breaking, and `Computed` internals could adopt it
immediately (borrowed compare instead of `get_untracked()` clone).

Rejected as the primary design: the perf trap stays the default. Every
existing call site (router `current.set(path.to_string())`, the
Computed-to-Signal mirror effect, form input echo handlers, derived
signals set from effects) keeps paying full notification for equal
values until someone migrates it site by site. The benefit this ticket
is about would not materialize by default.

Kept as the fallback if the bench gate below fails: it is the same
borrowed-compare code with a different default.

### C. Opt-in equality at construction (`signal_with_eq(initial, eq)`)

Store a type-erased `Rc<dyn Fn(&T, &T) -> bool>` in `Signal`, defaulting
to "never equal" so `signal()` keeps today's semantics for all `T`, and
guarded behaviour is opt-in (custom equality, identity equality, types
without `PartialEq`).

Rejected for now: every `Signal` gains a third `Rc` (creation allocation,
clone cost, larger handle) plus a dyn call per `set`, for a flexibility
nobody has requested yet. It also leaves the unguarded default in place
(same adoption problem as B) with more moving parts. Revisit only if a
concrete custom-equality use case appears. A `force` escape hatch (A)
covers the simpler "always notify" need.

### D. Status quo + documented manual guard

`if sig.get_untracked() != v { sig.set(v) }` at each call site.

Rejected as the sole answer: the check clones the whole `T` (allocation
+ copy for `String`/`Vec`), is boilerplate every writer must remember,
and is already flagged as a pitfall in `docs/signals.md`. Zero API cost
is its only advantage.

## Pros of a guard in `set`

- **Direct notify-cost saving on equal writes.** Skip = no subscriber
  vector clone, no effect runs, no value clones in `get()`, no DOM write
  (and no browser style/layout invalidation a redundant `set_data` can
  trigger), no pending-scan inside `batch()`. This is exactly the
  `O(affected)` path in `docs/perf-model.md` not taken when nothing
  changed.
- **Cascades stop at settled values.** Mirror/derived effects
  (`seen.set(a.get())`, Computed-to-Signal mirrors, formatted label
  strings) often re-set the value already downstream; the guard prunes
  the rest of the chain instead of re-running every binding below it.
- **Consistency with `Computed`.** Today the same logical operation
  (propagate a possibly-unchanged value) is guarded for derived values
  and unguarded for plain signals, which `docs/signals.md` must explain
  as a pitfall. One rule is easier to teach: "equal `set` is a no-op;
  `set_always`/`update` force it."
- **Known in-repo hot spots benefit without call-site changes:** router
  duplicate navigation to the current path, form input echo per
  keystroke (`docs/forms.md` section 2.1 — an identical string echoed
  back currently re-runs the value effect), clearing an already-empty
  draft via `set(String::new())`, and the mirror effect in the demo.
- **`Computed` gets cheaper.** Its manual `get_untracked() != next`
  guard clones `T` per recomputation; delegating to a guarded `set`
  compares by reference under the borrow (no allocation) and deletes
  the special case.

## Cons and risks

- **Breaking for non-`PartialEq` `T`.** The name `set` disappears there
  (option A). In-repo counterexample-in-waiting: the keyed-lists design
  (`docs/keyed-lists.md`) sketches `Signal<Vec<Signal<T>>>` and a `Todo`
  struct holding `Signal<String>` fields; `Signal` has no `PartialEq`,
  so such a `Vec` is not `PartialEq` and its writes would need
  `set_always` (or an id-based equality, a design decision for that
  ticket, not this one). User types without a `PartialEq` derive, types
  containing `Rc<dyn Trait>`/closures/DOM handles, hit the same
  compile error. It is loud, not silent, but it is a break — acceptable
  only as an explicit, documented decision, and it must be called out
  in the implementing ticket.
- **Loss of the "poke" idiom.** `set(same_value)` is today a way to
  force a refresh: revalidate a form, re-sync a DOM node that diverged
  externally, or notify after mutating interior state
  (`Signal<Rc<RefCell<Vec<_>>>>`: setting the same `Rc` clone after
  interior mutation compares equal-by-value and would now be skipped,
  leaving stale bindings). Mitigation: `set_always` escape hatch, plus
  documentation. This is the main semantic regression to weigh.
- **Equality is not identity.** Types whose `PartialEq` ignores fields
  (timestamps, caches, counters excluded from `eq`), or floats
  (`-0.0 == 0.0` skips though bits differ; `NaN != NaN` never skips, so
  NaN writes always notify — safe but inconsistent), can lose updates
  an effect actually reads. Again: `set_always` is the documented
  answer, and the implementing ticket should pin the NaN behaviour in a
  test.
- **Custom `PartialEq` runs under a `RefCell` borrow.** The compare must
  borrow (not `borrow_mut`), drop the borrow before assigning/notifying
  (effects must remain free to re-enter signals, as `notify_all`'s
  clone-then-run design guarantees), and must never hold a borrow across
  `notify_all()`. A pathological `eq` impl that touches the same signal
  would panic on borrow — exotic, but the hazard is new versus
  `Computed`'s clone-then-compare (no borrow held during `eq`). Note it
  in the code comment / rustdoc.
- **Invariant wording changes.** `docs/perf-budget.md` budget #1 states
  "effect runs exactly 1x per `set()` outside `batch()`". Under a guard
  that becomes "1x per *changed* `set()`" (its `s.set(i)` reference loop
  uses distinct values, so the measurement itself is unaffected). The
  budget doc, `docs/signals.md` pitfall 4, and `docs/perf-model.md`
  sections 3/5.4 must be updated by the implementing ticket — not here.

## Perf cost analysis (analytic; no bench exists yet)

There is no bench harness in the repo (`docs/perf-budget.md`: "noch kein
Bench-Harness"), so all numbers below are `O()` reasoning from the
current code, not measurements. Per `docs/perf-budget.md` rule 6, the
flip must be gated on the #7 bench before adoption is claimed as a win.

Let `S` = subscriber count (append-only, includes disposed entries),
`|T|` = size/compare cost of the value, `E` = one effect run (dedup scan
+ `get()` clone of `T` + body + DOM write).

- **Equal write, guarded:** `O(eq)` only. Primitives/`bool`: one compare.
  `String`: length check, then `memcmp` over the bytes — no allocation.
  Saves `O(S)` subscriber clone + `S x E` minus nothing. For a bound
  text node that is one whole effect run and one DOM write saved per
  no-op set.
- **Changed write, guarded:** `O(eq)` *plus* today's full cost — pure
  overhead in the common case, and its size is the whole question:
  - `u32`/`i32` (budget #1 reference shape): a single compare against a
    `<= 1 us` per-`set` budget measured over `>= 100'000` calls. Expected
    negligible, but that is a prediction to verify, not a result.
  - `String` (every view binding): bytewise compare. Typing appends at
    the end, so the compared prefix is `O(n)` with `n` = current length;
    still no allocation, and the subsequent effect `get()` clones the
    string (allocation + copy) regardless. Compare bandwidth is cheap
    next to that clone; expected small relative overhead when changed,
    large win when equal.
  - Large/deep `T` (`Vec<_>`, user structs): deep elementwise compare
    can be `O(|T|)` with pointer chasing. Worst case is a signal with
    **zero live subscribers**: today's cost is cloning an empty/short
    vector, while the guard pays full `eq` for nothing. Optional
    mitigation (only if bench shows it matters — it costs readability):
    check `subs.is_empty()` before comparing. Note the vector is
    append-only, so "non-empty" includes disposed effects; the fast
    path only helps pre-mount/unbound signals.
- **`update` must NOT get the same treatment (now).** `update` mutates
  in place; comparing afterwards requires cloning `T` *before* the
  closure runs — an unconditional extra allocation + copy + compare on
  every `update`, including the counter idiom `update(|n| *n += 1)`
  (cheap there, but `Vec::push`/`String::push_str` updates would pay a
  full snapshot copy per call, possibly more than the notification it
  saves when `S` is small). A closure returning a `changed: bool` would
  avoid the snapshot but adds a footgun (callers can lie) and API
  surface. Decision: leave `update` unconditional; callers needing a
  guarded mutation can compute the next value and call guarded `set`,
  or keep using `Computed` for derived values.
- **`batch()` interplay:** an equal `set` inside a batch also skips the
  pending-list scan/push. Sequence `A -> B -> A` inside one batch still
  queues the effect once (each step differs from the stored value) and
  the flush reads the final `A` — semantics unchanged. Only truly
  no-change writes are dropped, which is precisely the coalesced-run
  outcome `batch()` already produces for them.
- **`Computed`:** delegating its guard to `set` removes one full
  `get_untracked()` clone per recomputation — a saving independent of
  the new semantics, measurable by the same bench.

Bench gate for the implementing ticket (per `docs/perf-budget.md` rules
2 and 6, `--release`, median of 5 runs): changed-value `Signal<u32>`
loop must not regress > 20% vs baseline; equal-value `Signal<String>`
loop must show the expected saving; include a zero-subscriber and a
deep-`Vec` changed case so the overhead side is measured, not assumed.
If the changed case regresses > 20%, fall back to option B
(`set_if_changed`) instead of flipping the default.

## Recommendation

**Adopt option A: guard `set` by default for `T: Clone + PartialEq`,
keep `update` unconditional, and provide `set_always` (in the
`Clone`-only impl) as the force-notify escape hatch — gated on the #7
bench meeting the gate above.** Rationale, in `AGENTS.md` priority
order:

1. *Performance:* the guard removes provably wasted work (subscriber
   clone, effect runs, value clones, DOM writes) in the equal case that
   already occurs in router/forms/mirror code paths, at an overhead in
   the changed case that is `O(1)` for primitives and allocation-free
   for `String`. Leaving the waste as the default (B/D) contradicts the
   perf-first priority; C pays per-signal overhead for unused
   flexibility.
2. *Readability:* one rule for `set` (no-op when equal), matching
   `Computed`'s existing gated propagation; `update` keeps meaning
   "I mutated it, notify". The cost is one new name (`set_always`) that
   replaces a currently implicit idiom with an explicit one.
3. *Compatibility risk is contained and loud:* all in-repo signal types
   are `PartialEq` today; affected outsiders get compile errors pointing
   at `set_always`, never silent behaviour change. The known
   design-stage exception (`Vec<Signal<T>>` in `docs/keyed-lists.md`)
   must be noted in the implementing ticket so that design picks
   `set_always` or id-equality explicitly.

Explicitly rejected for this decision: guarding `update` via snapshot
clone (cost paid on every call, defeats the purpose), returning `bool`
from `set` (signature churn for no proven need), and the
zero-subscriber fast path (add branch only if the bench demands it).

## Follow-up implementation ticket (not this one; for later)

Single file `crates/lumen-core/src/lib.rs` plus tests in
`crates/lumen-core/tests/signal_eq.rs` (per `AGENTS.md` rules 1-2, no
`Cargo.toml`/`lib.rs` wiring beyond the one file):

1. Split impls as in option A; shared private assign/notify helper;
   borrowed compare, borrow dropped before notify.
2. `Computed` internal effect delegates to guarded `set`.
3. Tests: equal `set` does not re-run effects; changed `set` does;
   `set_always` re-runs on equal; `update` still notifies when the
   closure changes nothing (pin the asymmetry); equal `set` inside
   `batch()` does not queue; `f64::NAN` writes notify (pin `!=`
   semantics); mirror-effect cascade stops on equal value.
4. Bench per gate above; report numbers in the ticket result.
5. Doc updates in their own tickets: `docs/signals.md` pitfall 4,
   `docs/perf-model.md` sections 3/5.4, `docs/perf-budget.md` invariant
   wording, rustdoc on `set`/`set_always`/`update`.
