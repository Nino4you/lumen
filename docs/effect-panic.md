# Panic inside `Effect` / `Computed`: current behaviour and isolation proposal

Status: analysis + proposal only. No code in this document is implemented yet.
All line references are to `crates/lumen-core/src/lib.rs` as of this writing
unless another file is named. Priorities follow `AGENTS.md`:
**Performance > Readability > Design**, and the existing public API
(`signal`, `Effect`, `Computed`, `batch`, …) must not be renamed or removed.

## TL;DR

There is exactly one place where effect/computed bodies run —
`run_registered` (lib.rs:45-54) — and it has **no panic protection at all**.
There is no `catch_unwind` anywhere in the workspace crates. A panic in a
user body therefore:

1. skips the cleanup lines after the call, leaking the thread-local
   tracker stack entry and leaving the computation's `running` flag stuck
   at `true` — the computation is **permanently dead afterwards, silently**;
2. skips every other pending notification of the current `set()` / batch
   flush — sibling effects stay stale until their next trigger;
3. if the panic happens inside a `batch()` closure, additionally leaks
   `BATCH_DEPTH`, after which **no effect ever runs again** on that thread
   (all notifications queue into `PENDING` forever);
4. in release builds (`panic = "abort"`, workspace `Cargo.toml:26`) does
   not unwind at all: the process aborts / the WASM module traps.

The fix proposed below is layered and cheap on the success path:
RAII guards that restore bookkeeping during unwinding (no `catch_unwind`
needed), plus per-subscriber isolation in the two fan-out loops
(`Signal::notify_all`, batch flush) via `catch_unwind` on
`panic = "unwind"` builds only, deactivating the panicking computation
and re-raising the first payload after all siblings ran.

## Evidence / method

Code-traced from `lib.rs`, then verified empirically with a scratch binary
outside the repo (path dependency on `lumen-core`, debug profile =
`panic = "unwind"`, the default). Each scenario ran in its own process and
caught the panic at the boundary with `catch_unwind(AssertUnwindSafe(..))`,
i.e. the most favourable case for the library — a cooperative caller who
recovers. Results:

| Scenario (panic caught outside) | Observed |
|---|---|
| Effect body panics on re-run (`s.set(1)`), then `s.set(2)` with the panic condition cleared | Effect never runs again (`runs` stays 2, `seen` stays stale) even though the signal value changed. |
| Effect body panics during `Effect::new` initial run, then the source is set twice | Body never runs again; no handle exists to dispose it. |
| Inner `Effect::new` panics, caught *inside* an outer effect; outer then reads a second signal | Outer effect never re-runs when that second signal changes — the read after the catch was attributed to the leaked inner computation, not the outer one. |
| Panic inside a `batch()` closure, then plain `set()` and another `batch()` | Nothing ever runs again (`runs` frozen); values still change. `BATCH_DEPTH` is stuck > 0. |
| Panic during batch flush (first of two pending effects) | Second effect does not run for that change (stale), but works again on the next `set()`. Pending queue for that round is lost. |
| Same without `batch` (two subscribers, first panics) | Second subscriber is skipped for that `set()` (`notify_all` loop), recovers on next `set()`. |
| `Computed` body panics on recompute, then source set to a good value | `Computed::get()` returns the stale pre-panic value forever; downstream never updates. |
| `Computed` succeeds but a *downstream* effect panics on the new value | `Computed` value updated (20), then source set again — `Computed` stays 20. The computed's own computation is dead too, killed by somebody else's panic. |
| `Computed::new` closure panics on its first (initial-value) call | Panic propagates out of `Computed::new`; nothing registered yet, no handle. Clean, except for nesting (see §3.4). |
| `Signal::update` closure writes then panics | Partial mutation is kept (`10 -> 99`), subscribers are *not* notified (`runs` unchanged); next `set()` notifies normally. |

Existing test suites still pass (`cargo test -p lumen-core`: 4 unit +
7 batch_nested + 4 computed_chain + 3 diamond + 4 dispose + 1 doc-test).

## 1. Where bodies run — the choke point

Every user body executes through `run_registered` (lib.rs:45-54),
except the very first value computation in `Computed::new`:

```text
lib.rs:45-54
fn run_registered(comp: &Rc<Computation>) {
    if !comp.active.get() || comp.running.get() { return; }   // (a)
    comp.running.set(true);                                    // (b)
    TRACKER.with(|t| t.borrow_mut().push(id));                 // (c)
    comp.body.borrow_mut()();                                  // (d) <-- panic here
    TRACKER.with(|t| t.borrow_mut().pop());                    // (e) skipped on unwind
    comp.running.set(false);                                   // (f) skipped on unwind
}
```

Callers of `run_registered`:

| Entry point | Line | When |
|---|---|---|
| `Effect::new` initial run | 203 | synchronous, at creation |
| `Computed::new` subscribing run | 169 | synchronous, at creation (the closure then runs a second time besides the initial-value call at line 156) |
| `Computed` recompute | via internal computation, 159-168 | on dependency `set()` |
| Re-run after `Signal::set`/`update` | `notify_all` 131-136 → `notify` 56-68 → `run_registered` | synchronous, on the setter's stack |
| Batch flush | 83-85 | at outermost `batch()` exit |

`Computed::new` additionally calls the user closure directly at line 156
(`let inner = signal(f());`) before any computation exists.

All reactor state is thread-local (`REGISTRY`, `TRACKER`, `BATCH_DEPTH`,
`PENDING`, lib.rs:30-35`; `Computation { body, active, running }`,
lib.rs:22-26), and computations are `Rc`-based single-threaded objects.
Panic damage below is therefore per-thread, but the UI thread is the only
thread that matters for this framework.

## 2. What a panic in the body actually does

### 2.1 `TRACKER` leaks — every later read on this thread is mis-tracked

Line (c) pushes the computation id; line (e) pops it. A panic at (d)
unwinds past both (e) and (f). The entry stays on the stack for the rest
of the thread's life. `current()` (37-43) always returns the *last*
entry, so:

- Reads performed **outside** any computation (event handlers...) after a
  caught panic silently subscribe the dead computation instead of nobody.
  Subscriber lists grow with phantom entries.
- Reads performed by an **outer** computation after catching an inner
  panic subscribe the leaked inner entry instead of the outer effect
  (verified in the table above). The outer effect then silently misses
  that dependency forever. This is the worst corruption mode because it
  breaks *unrelated, healthy* computations.
- Reads by a *new* computation created later still track correctly while
  it is on top of the stack (push/pop above the leaked entry balance
  out) — which makes the corruption intermittent and hard to debug.

### 2.2 `running` stays `true` — the panicking computation dies silently

Line (a) returns early when `running` is set. After a panic the flag is
never reset, so `run_registered` is a no-op for that computation forever,
indistinguishable from the legitimate re-entrancy skip. No error is
stored anywhere; later `set()` calls appear to succeed while the effect
or computed is frozen (verified for both `Effect` and `Computed`).

Note the asymmetry for `Computed`: its cached `inner` value is untouched
by a panicking recompute (lib.rs:163-166 computes `next = f()` *before*
comparing/setting), so it keeps serving the last good value — stale, but
not garbage. Downstream effects/computeds reading it are equally frozen.

### 2.3 Partial subscriptions and partial side effects are kept

Subscriptions are appended incrementally by `Signal::get` (106-113) as
reads happen, and are never pruned between runs (existing behaviour,
see `docs/signals.md`). A panicking run therefore leaves exactly the
subscriptions acquired up to the panic point — from this run and from all
previous runs. Signals the body would have read *after* the panic point
are not subscribed by this run.

Side effects are not transactional either: writes (`set`/`update`) done
before the panic have already synchronously run their own subscribers.
There is no rollback, and there cannot be one for arbitrary user
side effects (DOM writes in `lumen-web`, I/O, ...).

### 2.4 The fan-out loops abort mid-round — siblings lose that round

`notify_all` (131-136) clones the subscriber list and loops; a panic in
subscriber #1 unwinds out of the loop, so subscribers #2..n never run for
this change even though the signal value is already written (the write
at line 122 precedes notification). Same for the batch flush loop
(83-85): the pending queue was already `mem::take`n at line 82, so the
not-yet-run remainder is simply dropped on unwind.

The skipped computations are not themselves dead — they recover on the
next change (verified). But until then the UI is inconsistent: one
binding updated, its sibling showing the old value.

A panic can also cross *innocent* computations: if computed B's new value
makes a downstream effect panic, unwinding passes through B's
`run_registered` too, leaking B's tracker entry and setting B's
`running` flag forever (verified). The blast radius is "everything on
the stack", not just the code that panicked.

### 2.5 `batch()` closure panic freezes the whole thread

`batch` (73-87) increments `BATCH_DEPTH`, runs `f()`, then decrements
and flushes. A panic in `f()` skips the decrement: depth stays ≥ 1
forever. From then on `notify` (56-64) only enqueues into `PENDING`
(and dedupes with a linear scan, so the queue keeps costing time), and
the flush at depth 0 is never reached again — verified: neither a plain
`set()` nor a later well-formed `batch()` runs anything afterwards.

Contrast: a panic *during the flush* is benign for the counter, because
the decrement (76-80) already happened before the loop. The damage there
is only §2.4's lost remainder.

### 2.6 `Signal::update` partial mutation, no notification

`update` (126-129) holds `value.borrow_mut()` across `f(&mut T)`. If `f`
panics: the `RefMut` is dropped during unwind (borrow released, see §2.8),
mutations made before the panic **stay**, and `notify_all` never runs —
subscribers are stale until the next write (verified). The value may be
left violating whatever invariant `f` was in the middle of restoring.
There is no snapshot/rollback (`T: Clone` exists on this impl block but
rolling back would cost a clone per `update` — see §5.4).

Related library-originated panics take exactly the same path:
`BorrowMutError` from re-reading a signal inside its own `update`
closure (borrow held at line 127), a panicking `T::clone()` in `get`
(line 113 — note the subscription at 108-111 is already added by then),
arithmetic overflow in debug builds, `unwrap()` in user code, etc.
The body cannot distinguish "my panic" from "the framework's".

### 2.7 Initial-run panics leave undeletable zombies

`Effect::new` (201-205): `register(f)` inserts the computation into
`REGISTRY` (187-190), then `run_registered` panics, so `Self { comp }`
is never constructed and `Effect::drop` (213-220) — the only code that
removes the registry entry — never runs for it. The computation stays
registered, referenced by the registry and by every subscriber list it
joined, with `running == true` forever. The caller gets a panic and no
handle, so there is not even a way to call `dispose()`.

`Computed::new` is similar for its second (subscribing) run at line 169:
a panic there propagates before `Self` is built; the internal
computation remains registered (reachable via the registry and its
partial subscriptions). A panic in the *first* call (line 156) is the
clean case: nothing is registered yet — the `inner` signal and closure
are dropped during unwind (verified).

In `lumen-web`, `mount`/`build` create one `Effect` per dynamic text /
attribute binding (lumen-web lib.rs:52, 75). A renderer-body panic there
(a `sig.get()` clone panic is the realistic one; `set_data`/
`set_attribute` themselves return `Result`s that are ignored) unwinds out
of `mount`; the partially built `Vec<Effect>` is dropped, which *does*
dispose the already-created bindings via `Drop`. The panicking binding
itself leaves the §2.7 zombie, and `Mount` is never returned.

### 2.8 What does *not* break

- `RefCell` is not poisoned: the `body.borrow_mut()` guard (line 51) and
  all signal borrows are released during unwinding. Structurally, lists
  and values remain valid — the corruption is in the *protocol state*
  (`TRACKER`, `running`, `BATCH_DEPTH`, `PENDING`), not memory safety.
  No `unsafe` is involved; this is all logic-level corruption.
- Other threads' thread-locals are unaffected.
- A panic caught *inside* the body itself (`catch_unwind` around a
  nested `set()`) and then continuing normally behaves correctly for
  that computation: its own push/pop still balance. (The nested
  computation that panicked is still dead per §2.2.)
- `render_to_string` (SSR) never runs effect/computed bodies except at
  creation time; it reads with `get_untracked()`. SSR output code is not
  affected, only creation-time panics propagate.

### 2.9 `panic = "abort"` release profile: none of this is recoverable

The workspace sets `panic = "abort"` for release (Cargo.toml:26). Under
`abort` there is no unwinding: no guards, no `catch_unwind`, no cleanup —
the process dies (native) or the module traps (WASM). All of §2 only
matters for:

- debug/test builds (default `panic = "unwind"`), where panics are routine
  (tests use `#[should_panic]`, the test harness catches per-test), and
- downstream users of `lumen-core` as a library crate, whose own profile
  decides the panic strategy.

Any isolation design must therefore treat `catch_unwind` as available
only under `cfg(panic = "unwind")` (§5.5). On the current WASM target,
where unwinding is in practice unavailable, a GPU-style "boundary per
binding" cannot save the page from a panicking effect in a release build;
at best the guards keep unwind-profile builds consistent.

A secondary abort risk exists even under `unwind`: a panic *during*
unwinding (e.g. a panicking `Drop` of user captures, or `Effect::drop`
at line 216-218 touching `REGISTRY` while it is borrowed) aborts the
process immediately. In current code the registry/tracker borrows are
only held across short internal sections with no user code in between,
so this is a narrow, theoretical path today — but §5 must not lengthen
borrow scopes across user code.

## 3. Computed-specific notes

1. **Two user calls at creation.** Line 156 (initial value, untracked)
   and line 169 (subscribing run). A panic can come from either; only
   the first is clean (§2.7). The second call's panic leaves the
   registered-but-handleless internal computation described above.
2. **Stale-forever semantics.** After a recompute panic, `get()` returns
   the last good value nondeterministically-looking: correct for old
   inputs, wrong for new ones, with no error anywhere. Chains
   (`docs`/`tests/computed_chain.rs`) freeze at the break point.
3. **Untracked only if nobody is running.** The comment at line 157 says
   the initial call is untracked, but if `Computed::new` is created
   *inside* an effect body, `TRACKER`'s top is that outer effect, so the
   line-156 reads subscribe the **outer** effect. A panic there unwinds
   through the outer run (leaking its state per §2.1/2.2) and leaves the
   outer effect subscribed to whatever the computed read before dying.
   Creating computeds inside effects is already discouraged
   (`docs/signals.md`, pitfall 2) because there is no owner/disposal;
   panics make it worse, not better.
4. **No disposal path.** `Computed` has no `dispose()` and its internal
   computation is never unregistered (only `Effect::drop` removes from
   `REGISTRY`). After a panic there is therefore not even a manual
   recovery operation. (Adjacent pre-existing leak: dropping a
   `Computed` also leaves its computation in `REGISTRY` — the cleanup
   helper proposed in §5.3 can serve both.)

## 4. Risks, ranked

| # | Risk | Trigger | Impact |
|---|---|---|---|
| R1 | `TRACKER` leak mis-attributes later reads; healthy outer effects silently lose dependencies | Any panic in any body, caught anywhere | Wrong/stale UI, undebuggable without reading framework internals; affects code that never panicked |
| R2 | `BATCH_DEPTH` leak freezes all reactivity on the thread; `PENDING` grows unbounded (linear dedupe scan per notify) | Panic inside any `batch()` closure (including a panicking `set` target inside user `f`, or user `panic!`/`unwrap`) | Total, silent UI freeze + slow memory growth |
| R3 | Panicking computation (`Effect` or `Computed`) is permanently dead with stale output, no error surfaced | Any body panic on re-run | Silent wrong data; `Computed` poisons everything downstream |
| R4 | Sibling subscribers / rest of batch flush skipped for that round | Panic in one subscriber during `notify_all` or flush | Transiently inconsistent view (glitch beyond the diamond glitch in `tests/diamond.rs`) |
| R5 | Zombie registered computations from construction-time panics; no handle to dispose | Panic in initial run of `Effect::new` / subscribing run of `Computed::new` | Memory leak per incident; phantom subscriber-list entries forever |
| R6 | Partial `Signal::update` mutation kept, subscribers not notified | Panic in `update` closure after writes | Possibly invariant-breaking value + stale views |
| R7 | Release/WASM: panic = abort/trap; page/process dies with the first user panic | Any body panic in release | No isolation possible under current profile; crash-on-bug policy is implicit, not chosen |
| R8 | Panic-during-unwind (panicking `Drop` of captures) aborts even unwind builds | User captures with throwing destructors | Low probability, total impact; standard Rust caveat, not specific to Lumen |

Likelihood of *some* user body panicking is not exotic: `unwrap()` on
parsing, indexing, integer overflow (debug), or a `T::clone()` that
panics are all ordinary application bugs, and one panicking binding
currently degrades the whole reactive graph on that thread (R1–R3),
not just its own node.

## 5. Design proposal

### 5.0 Principles

- **Success path must stay free of allocations and near-free of logic**
  (`docs/perf-budget.md` #1: ≤ 1 µs per `set()→effect`, and the 20 %
  regression rule). Guards are stack values; `catch_unwind` on the
  success path is a single validation with no allocation.
- **Keep panics visible.** Isolation must not silently swallow bugs.
  Preserve fail-fast at the *boundary that already existed* (the caller
  of `set()`/`batch()`/`Effect::new` sees the panic, as today, and
  `#[should_panic]` tests keep working) while making the *blast radius*
  one computation instead of the whole thread.
- **No public API breakage** (AGENTS.md rule 7). Everything below is
  internal except the optional phase-2 additions (§5.6).
- **One choke point.** `run_registered` covers effect initial runs,
  effect re-runs, batch flush, and computed (re)computation. Put the
  machinery there and in the two fan-out loops, nowhere else.

### 5.1 Layer 1 (must): RAII guards restore bookkeeping during unwinding

Wrap the manual push/pop and flag resets in a guard whose `Drop` runs on
both paths. Sketch (illustrative, not to be pasted as-is):

```text
struct RunGuard { id: usize, comp: Rc<Computation>, tracker_len: usize }
impl Drop for RunGuard {
    fn drop(&mut self) {
        // pop only our entry; truncate defensively to the recorded len
        TRACKER.with(|t| { let mut t = t.borrow_mut();
            if t.last() == Some(&self.id) { t.pop(); }
            else { t.truncate(self.tracker_len); } });
        self.comp.running.set(false);
    }
}
```

`run_registered` becomes: check `(a)`, set `running`, push, create the
guard, call the body. Lines (e)/(f) move into the guard. This alone —
with **no** `catch_unwind` — fixes R1 and the `running` half of R3 in
every `unwind` build, and costs one stack struct + one compare per run.

Same pattern for `batch`: a depth guard whose `Drop` decrements
`BATCH_DEPTH`. The flush stays explicit code reachable only on the
normal path (`guard.commit()` after `f()` returns). Policy on unwind:
only the *outermost* guard, when dropping at depth 1 → 0 during unwind,
clears `PENDING` (drop the queued notifications for changes already
applied; values stay written, effects are stale until their next
trigger). Inner guards just decrement, so a panic caught *inside* an
outer `batch` closure leaves the outer queue intact and flushable.
This fixes R2. Flushing during unwinding is rejected: it would run user
code inside a `Drop`, inviting panic-during-unwind (R8).

`Signal::update` needs no guard for the borrow itself (the `RefMut`
already drops correctly); its semantics are a documented decision
(§5.4).

### 5.2 Layer 2 (should): isolate per computation in the fan-out loops

Guards fix state corruption but a panic still aborts the current
`notify_all`/flush round (R4) and the panicking computation would be
retried on every later change, panicking repeatedly. So:

- Change the (private) `run_registered` to return an outcome instead of
  propagating: internally `catch_unwind(AssertUnwindSafe(body))` under
  `cfg(panic = "unwind")`, plain call otherwise. The `RunGuard` drops
  when the `catch_unwind` scope ends, i.e. bookkeeping is restored
  before the outcome is inspected.
- On `Err(payload)` for a *re-run* (not construction): mark the
  computation `active = false` ("panic disposes the panicking
  computation" — quarantine, no retry loop, no repeated panic on every
  `set`). For a `Computed`'s internal computation this freezes it at
  its last good value but `get()` keeps working.
- `notify_all` and the batch flush loop *continue* over all remaining
  subscribers/pending entries, remember the **first** payload, and
  after the loop `resume_unwind(first)` exactly once. Observable
  change vs today: siblings now run *before* the panic reaches the
  caller of `set()`/`batch()`. Effects that ran may include ones that,
  today, would not have run at all that round (R4 fixed). Panic
  visibility, payload, and backtrace are preserved; subsequent payloads
  in the same round are lost (only the first is resumed) — acceptable,
  and worth a doc note.
- Construction stays fail-fast with no continuation semantics:
  `Effect::new` / `Computed::new` resume the payload immediately after
  cleanup (§5.3). A half-built handle is never returned, as today.

Trade-off accepted: "deactivate on panic" vs "retry on next change".
Retry recovers from transient panics (e.g. divide-by-zero for one
input) but re-panics on every `set()` for persistent bugs — a hot loop
of panics with backtraces through the event handler. Quarantine is
predictable, matches "broken node is disposed" intuition, and matches
the current *de facto* outcome (the computation never runs again today
either — R3 — just silently and with collateral damage). A future
explicit retry/reset API can be added (§5.6) without changing this.

### 5.3 Construction cleanup: no zombies

Extract the unregister logic from `Effect::drop` (lib.rs:216-218) into
a small helper `unregister(comp)` (set `active = false`, remove from
`REGISTRY`). In `Effect::new` and `Computed::new`, if the initial/
subscribing run returns `Err`, call `unregister` (for `Computed`, also
drop-don't-return as today) and then `resume_unwind(payload)`. This
fixes R5 and gives `Computed` its first unregistration path (usable
later for a real `Computed` drop/dispose, §3.4).

The line-156 initial `f()` call in `Computed::new` stays a plain call:
nothing is registered yet, so there is nothing to clean — except the
nesting caveat (§3.3), which belongs to the "don't create computeds
inside effects" rule already documented in `docs/signals.md`.

### 5.4 `Signal::update`: document, don't snapshot

Proposed contract: "*f* must not panic. If it does, mutations already
made stay applied and subscribers are not notified until the next
write." Rationale: snapshot-and-restore needs a `T::clone()` per
`update` on the success path (values can be `String`/large) — a real
cost against perf-budget #1 for a rare path; and partial side effects
inside `f` cannot be undone anyway (§2.3). If maintainers prefer
symmetry with `set`, the alternative is catching in `update`, restoring
a clone taken before `f`, and resuming — listed as an explicit decision
point (§7), default recommendation: document only.

### 5.5 `panic = "abort"` builds: degrade to today's behaviour, honestly

Gate layer 2 with `#[cfg(panic = "unwind")]`; under `abort` the plain
call path is used (layer 1 guards are still compiled — they cost ~zero
and protect unwind-profile/library consumers — but they will not run
when the process aborts). Documentation must state plainly: with the
workspace release profile (`panic = "abort"`), a panicking effect or
computed crashes the app/WASM module; isolation is a property of
unwind builds. Whether to drop `panic = "abort"` from the release
profile to gain isolation everywhere is a maintainer decision with
binary-size/startup trade-offs (§7) — out of scope for the code change
itself, and per AGENTS.md rule 1 the workspace `Cargo.toml` is not
touched by the implementing ticket without an explicit instruction.

### 5.6 Phase 2 (optional, additive API only)

Only if maintainers want renderer-level boundaries later:

- Store the payload per computation (`error: RefCell<Option<Box<dyn Any + Send>>>`
  in `Computation`) and expose additive getters, e.g.
  `Effect::take_error(&self) -> Option<Box<dyn Any + Send>>` and
  `Computed::failed(&self) -> bool`. Enables `lumen-web` to render a
  fallback node instead of resuming.
- Or an `on_panic` hook per effect/computed (builder-style, additive).
  More design surface; defer until a consumer exists.

Not proposed: transactional rollback of effects (§2.3 — impossible in
general), retry-on-next-change (§5.2), process/thread isolation
(incompatible with `Rc` single-thread design), swallowing panics by
default (hides bugs; breaks every `#[should_panic]` expectation).

### 5.7 Performance implications

- Layer 1: one stack guard + branch per run/depth change. No allocation,
  no extra `RefCell` traffic beyond today's push/pop.
- Layer 2: one `catch_unwind` wrapper per computation run. Success path:
  no allocation, no payload boxing (payload is only boxed by the panic
  runtime itself when a panic actually happens). `AssertUnwindSafe` is
  required because `Computation` is not `UnwindSafe` (interior
  `Cell`/`RefCell`) — sound here because the guard restores the exact
  invariants the flag/tracker represent before the payload is handled;
  this reasoning must be written in a comment at the call site.
- Must be validated against `docs/perf-budget.md` #1 before/after
  (median of 5 release runs, same machine; > 20 % latency regression
  blocks merge per that doc's rule). Note the bench harness does not
  exist yet — the implementing ticket should include the std-only
  `Instant` harness sketched in perf-budget.md or state why not.

## 6. Test plan for the implementing ticket

New file `crates/lumen-core/tests/effect_panic.rs` (per AGENTS.md rule 2;
whole file `#[cfg(panic = "unwind")]`), one scenario per test (libtest
gives each test its own thread, so thread-local leaks cannot cross
between tests while the bug exists):

1. Effect panics on re-run → panic surfaces from `set()`; effect
   deactivated; a sibling effect on the same signal *did* run in the
   same round; tracker clean afterwards (a new effect tracks and
   re-runs normally; a stray read outside effects subscribes nobody —
   observable via a fresh signal/effect pair).
2. Inner-effect panic caught inside an outer effect → outer effect's
   subsequent reads subscribe the outer (set on the outer's signal
   re-runs it).
3. Panic in `batch()` closure → panic surfaces; a later `set()` and a
   later well-formed `batch()` run effects normally (depth restored);
   no stale pending flush surprises (documented discard policy).
4. Panic during batch flush → remaining pending effects run; first
   payload surfaces from `batch()`; panicking effect deactivated.
5. `Computed` recompute panic → surfaces from the triggering `set()`;
   `get()` returns last good value; downstream effect not notified;
   further source changes do not re-panic (quarantined).
6. Downstream-effect panic during computed propagation → computed
   itself still recomputes on the next source change (only the
   panicking effect is deactivated) — regression test for §2.4's
   innocent-bystander case.
7. `Effect::new` / `Computed::new` initial panic → surfaces;
   computation unregistered (observable: source `set()` afterwards is
   a clean no-op, no runs, no panic); no zombie (second `set()` also
   clean).
8. `Signal::update` panic → whatever contract §5.4 chooses, pinned by
   test (default: partial write kept, no notify, next `set` notifies).
9. Success-path invariants unchanged: existing suites
   (`batch_nested`, `computed_chain`, `diamond`, `dispose`) pass
   unmodified — in particular `#[should_panic]`-style expectations and
   the diamond glitch order on the panic-free path.

## 7. Open decisions for maintainers

1. **Quarantine vs retry** for a panicking computation (§5.2).
   Recommendation: quarantine (`active = false`), revisit only with a
   concrete consumer for retry.
2. **`Computed` after failure**: keep serving last good value silently
   (recommendation, matches today's value behaviour) vs panic on every
   `get()` once failed. Silent stale data is the R3 risk; panicking
   `get()` spreads the failure to readers. Either way it must be
   documented; a `failed()` getter is phase 2.
3. **Batch pending policy on unwind-finalization**: discard (recommendation,
   §5.1) vs flush-then-resume. Discard risks one stale round; flushing
   during unwind risks R8.
4. **`update` snapshot** (§5.4): document-only (recommendation) vs
   clone-restore behind `catch_unwind`.
5. **Release panic strategy**: keep `panic = "abort"` (isolation only in
   unwind builds; smaller/faster release binaries) vs switch to
   `unwind` for recoverability (larger binary, slower panic path only).
   This is a workspace-profile decision, not a `lumen-core` code
   decision, and needs its own ticket + perf-budget measurement
   (WASM size budget #4 is aspirational today).

## Appendix: file/line index for the implementer

| What | Location |
|---|---|
| Choke point `run_registered` | `crates/lumen-core/src/lib.rs:45-54` |
| Thread-locals | `lib.rs:30-35` |
| `batch` depth/flush | `lib.rs:73-87` |
| `notify` / `PENDING` | `lib.rs:56-68` |
| `Signal::get` subscribe-then-clone | `lib.rs:106-114` |
| `Signal::set` / `update` | `lib.rs:121-129` |
| `notify_all` loop | `lib.rs:131-136` |
| `Computed::new` (initial call 156, subscribing run 169, body 162-166) | `lib.rs:154-174` |
| `register` / `REGISTRY` insert | `lib.rs:181-192` |
| `Effect::new` / `dispose` / `Drop` (unregister precedent 216-218) | `lib.rs:200-220` |
| Renderer binding effects | `crates/lumen-web/src/lib.rs:52, 75` |
| Release `panic = "abort"` | `Cargo.toml:26` |
| Perf budget #1 + 20 % regression rule | `docs/perf-budget.md` |
| Existing behaviour docs/tests to keep green | `docs/signals.md`, `crates/lumen-core/tests/{batch_nested,computed_chain,diamond,dispose}.rs` |
