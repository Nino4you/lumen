# Performance model: signal updates without a VDOM

This document describes the update cost model of the current code in
`crates/lumen-core`, `crates/lumen-view`, and `crates/lumen-web`. It is a
description of what the code does today, including the synchronous
propagation scheduler in `lumen-core` (thread-locals `BATCH_DEPTH`,
`PENDING`, `PROPAGATION_DEPTH`, `FLUSHING`, and `EFFECT_QUEUE` — see
§1.2 and §2). Measured signal latency from `docs/perf-budget.md`
(budget #1 reference: 1× `Signal<u32>`, 1× `Effect`, `--release`,
median): **44.6 ns/`set` (median) before** the diamond-scheduling
fix and **63.8 ns/`set` after** it (single run, same machine/method) —
scheduling costs ~19 ns, still ~15× under the 1 µs budget.

## 1. The update path

### 1.1 One binding = one effect = one node write

Components are plain functions returning a `View`. Dynamic content exists
in exactly two forms (`View::Dynamic(Signal<String>)` and
`AttrValue::Bound(Signal<String>)` in `lumen-view`):

- a text child bound to a signal (`View::Dynamic`), and
- an attribute bound to a signal (`AttrValue::Bound`).

On wasm32, `lumen_web::mount` walks the `View` tree once (`build`) and
creates the DOM nodes. For each dynamic text it creates **one text node**
and pushes **one `Effect`** whose body is effectively
`text.set_data(&sig.get())`. For each bound attribute it sets the
attribute once and pushes **one `Effect`** whose body is
`el.set_attribute(name, &sig.get())`. The returned `Mount` keeps all
these effects alive in a `Vec<Effect>`. Static text and static attributes
get no effect and are written only at mount time.

The effect's first run happens immediately inside `Effect::new`. That
run is also what subscribes it: while an effect body runs, a
thread-local tracker stack holds the running computation, and
`Signal::get()` registers that computation in the signal's subscriber
list if it is not already there.

### 1.2 `set` → subscribers → one DOM write per binding

`Signal::set` (for `T: PartialEq`) first compares by borrow: an equal
write is a no-op and never enters the scheduler — no `notify_all`, no
queueing, also inside a `batch` (`NaN != NaN`, so NaN writes always
proceed). Otherwise `set`, and unconditionally `set_always` /
`Signal::update`, assign the new value and then call `notify_all`
(see §5.4). `notify_all` increments the thread-local
`PROPAGATION_DEPTH`, clones the signal's subscriber vector, notifies
each subscriber via `notify`, decrements the depth, and — only at the
outermost unbatched propagation (`depth == 0`, `BATCH_DEPTH == 0`,
not `FLUSHING`) — calls `flush_effects()` before returning. So a
top-level `set` is still synchronous from the caller's point of view,
but leaf effects do not run inline in the notify loop; computeds and
leaves are treated differently (`notify` branches on the computation's
`is_computed` flag, set by `register(.., true)` for `Computed` bodies
and `false` for leaf `Effect`s):

- **Computed: settles immediately.** Outside a `batch`, `notify`
  removes any batched entry for it (`remove_pending`, an `O(P)`
  `retain` scan of `PENDING`) and runs it inline (`run_registered`),
  even while a propagation or flush is in progress. A computed that
  cascades into a downstream computed therefore settles it depth-first,
  nested inside the current run, before any queued leaf runs.
- **Leaf effect: queued, deduped, flushed once propagation settles.**
  While `PROPAGATION_DEPTH > 0` or `FLUSHING` is set — which, since
  `notify` is only called from `notify_all` after the depth increment,
  is the case on the whole `set` path — `notify` appends the effect to
  the thread-local `EFFECT_QUEUE` (`Vec<Rc<Computation>>`) if not
  already present (linear `Rc::ptr_eq` dedup scan, `O(Q)`, plus an
  `Rc` clone on push; see §1.3). The outermost `notify_all` then calls
  `flush_effects()`, which pops the front of the queue
  (`Vec::remove(0)`, `O(Q)` shift per pop) and runs each effect in
  queue order. Sets made by an effect during the flush queue further
  leaf effects for the same flush loop (computeds they notify still
  run immediately, nested); the loop ends only when the queue is
  empty, and nested flush attempts are deferred via `FLUSHING`.

Each effect run then re-reads its signal(s) and performs its single DOM
write (`set_data` on its text node, or `set_attribute` on its element)
as before. The same text node / element is reused; no DOM node is
created, moved, or replaced during an update. Because computeds settle
before the queued leaf flush, a leaf reading several computeds derived
from one source never observes a mix of new and stale computed values
(the diamond case, `crates/lumen-core/tests/diamond.rs`).

So the chain for one bound text node is:

```
sig.set(v)
  -> notify_all(): PROPAGATION_DEPTH++ (now >= 1), clone subs Vec<Rc<Computation>>   (O(S))
  -> for each subscriber:
       computed:      remove_pending + run now (cascades depth-first)
       leaf effect:   enqueue EFFECT_QUEUE if absent         (O(Q) dedup scan)
  -> outermost notify_all only: flush_effects() pops front (O(Q) shift) and runs queued leaves in order
       effect body: sig.get()                            (subscribe-check + clone value)
       text.set_data(..)  /  el.set_attribute(..)        (one DOM write)
     sets made by a flushed effect enqueue more leaves for this same loop;
     computeds they notify run immediately, nested
```

If the same signal is bound to *k* text nodes/attributes, there are *k*
effects and therefore *k* DOM writes per `set` — still independent of
the size of the rest of the page. Effects that only read other signals
(in event handlers, in SSR) are not in any subscriber list and cost
nothing here.

### 1.3 Cost notation

Let:

- `S` = length of the affected signal's subscriber vector (see §5.2 —
  this includes stale/disposed entries, so `S` can exceed the number of
  live bindings),
- `T` = the value type (`String` for all view bindings),
- `N` = number of nodes in the view tree,
- `P` = number of distinct computations queued in `PENDING` during a
  `batch` (computeds and leaf effects),
- `Q` = length of `EFFECT_QUEUE` (queued leaf effects awaiting the
  current propagation/flush drain).

Unbatched `set`/`update` on one signal costs, in the framework's own
code (an equal `PartialEq` `set` costs only the equality compare —
none of this applies):

```
O(S)                 clone the subscriber Vec (Rc bumps)
+ Σ over notified computeds:  O(P) remove_pending retain scan (usually P ~ 0 outside batch)
                              + immediate run (cascades depth-first)
+ Σ over notified leaves:     O(Q) dedup scan + Rc clone on enqueue
                              + O(Q) Vec::remove(0) shift per pop at flush
+ Σ over flushed effects:     O(S) dedup scan inside get()      (per get call)
                              + O(|T|) value clone in get()     (String: allocation + copy)
                              + 1 DOM write (text) or set_attribute
                              + cost of any user effect body / cascaded sets
```

Queue dedup means a leaf notified several times before the flush runs
once for those notifications (a leaf re-notified after it has already
been popped can be queued and run again in the same flush). At the
minimal bench reference (1 signal, 1 subscriber, §6) `Q`/`P` are ~0–1,
so the added scheduling work there is just the queue push/pop and the
depth/flag thread-local accesses — consistent with the ~19 ns/`set`
measured delta in §6.

In the common case of one signal bound to one text node, that is one
effect run and one `set_data`. The cost is `O(affected)`, not
`O(page)`: ancestors, siblings, and static subtrees are not visited.

One-time costs, for contrast:

- **Mount (wasm32)** is `O(N)` plus one effect creation (HashMap
  insert in the registry) per binding. Each binding is written twice at
  mount: once untracked when the node/attribute is created, and once
  again by the effect's immediate first run.
- **SSR** (`render_to_string` in `lumen-view`) is always a whole-tree
  walk, `O(N + output size)`, reading dynamic values via
  `get_untracked()` (no subscription). It is a snapshot: calling it
  again after a `set` re-walks the tree and re-escapes everything. The
  native `mount` fallback likewise just renders to a discarded string
  and creates no effects.

## 2. `batch()` coalescing

`batch(f)` (in `lumen-core`) increments the thread-local `BATCH_DEPTH`,
runs `f`, decrements, and — only when the outermost batch exits
(previous depth 0) — calls `flush_batch()`. While `BATCH_DEPTH > 0`,
`notify` enqueues both computeds and leaf effects (deduped) into the
thread-local `PENDING` list instead of running/queuing them as in §1.2.

Semantics and costs:

- **Values are updated immediately; only notification is deferred.**
  `set` inside a batch writes the new value at once; computeds and
  effects simply do not run until the flush, then read the final values.
- **One run per computation per outermost batch.** While depth > 0,
  `notify` appends the computation to `PENDING` *if not already present*
  (linear scan over pending including computeds, `O(P)` per
  notification, plus an `Rc` clone on push). An effect subscribed to
  two signals that are both set inside one batch therefore runs once
  at flush, instead of twice; a computed whose dependencies change
  several times recomputes once, for the final values.
- **Flush order: computeds first, then leaves.** `flush_batch()` sets
  `FLUSHING`, then repeatedly takes the *first computed* in `PENDING`
  (`position(..is_computed)` scan + `remove(i)`, `O(P)` each) and runs
  it. A computed run may cascade: a downstream computed notified
  outside the batch removes its own `PENDING` entry and runs
  immediately (so the loop does not run it again), while leaf effects
  notified by a cascade go straight to `EFFECT_QUEUE` (because
  `FLUSHING` is set). Only when no computeds remain does `flush_batch`
  move the remaining `PENDING` entries (leaves, in first-notification
  order) into `EFFECT_QUEUE`, deduped against leaves already queued
  by cascades — those cascade-queued leaves therefore flush *before*
  the batch-pending ones. It then restores the previous `FLUSHING`
  value and, only if it was not already flushing and
  `PROPAGATION_DEPTH == 0`, calls `flush_effects()`; if the batch ran
  inside a flush or an outer propagation, that outer owner drains the
  queue instead.
- **Nesting:** inner `batch` calls only move the depth counter; they do
  not flush.
- **What batch does not save:** `notify_all` still runs per `set`
  inside the batch, so the subscriber-vector clone (`O(S)`) and the
  pending dedup scans still happen per `set`. Batch saves computation
  runs — and with them the value clones and DOM writes inside each
  run — not the notification bookkeeping.
- **During the flush the batch depth is already 0, but `FLUSHING`
  owns settlement.** Notifications caused by computations that run
  while draining are not re-batched into `PENDING`: computeds run
  immediately (nested, depth-first, removing any stale `PENDING`
  entry), leaf effects are appended (deduped) to `EFFECT_QUEUE` and
  run in the same `flush_effects()` loop, after the currently running
  effect returns.
- Without `batch`, each top-level `set` flushes its queued leaves
  before returning, so an effect depending on two plain signals runs
  twice for two sequential `set`s and observes the intermediate state
  in between. (An effect reading *computeds* derived from one source
  is the exception: the queue dedupes it and the computeds settle
  first, so it runs once per top-level `set`, glitch-free — §4.) The
  `batch_coalesces` test in `lumen-core` pins the coalesced behaviour.

`Computed` fits the same model with one privilege: it is a signal plus
an internal computation (`is_computed`) that recomputes when its
dependencies notify and calls `inner.set(f())` — itself the
`PartialEq` guard of §5.4, so an unchanged value propagates no
further. Downstream effects are therefore skipped when
a recomputation yields an unchanged value — a guard that plain
`Signal::set` does **not** have (see §5.4). Outside a `batch` it
recomputes immediately during propagation (§1.2); under `batch`, dep
changes coalesce into one recomputation at flush, ahead of every leaf
effect.

## 3. What is NOT done

The O(affected) property comes from work that is simply absent:

- **No VDOM.** There is no virtual tree mirroring the DOM, no
  old-vs-new tree comparison, and no diff/patch step on update.
- **No whole-tree re-render on update.** A signal `set` never walks the
  view tree, never re-runs component functions, and never touches
  siblings, parents, or static nodes. (Whole-tree walks exist only at
  initial mount and in explicit `render_to_string` calls.)
- **No DOM node creation/replacement for value changes.** Text updates
  reuse the node created at mount (`set_data`); attribute updates reuse
  the element (`set_attribute`).
- **No reactive structure.** Tags, tree shape, conditional children
  (`when`/`child_opt` are evaluated once at build time), and lists are
  plain data; changing structure means building/mounting a new `View`,
  it is outside this cost model. Only text values and attribute values
  are reactive.
- **No equality check in `Signal::update`/`set_always`.** Those always
  notify, even for an unchanged value. `Signal::set` *does* check
  (for `T: PartialEq`, by borrow, no clone): an equal write is a
  no-op that never reaches the scheduler (§5.4).
- **No microtask queue or async rendering.** There *is* a scheduler —
  the synchronous, single-threaded one in §1.2/§2 (`PROPAGATION_DEPTH`,
  `EFFECT_QUEUE`, `FLUSHING`, `PENDING`/`BATCH_DEPTH`): computeds run
  immediately during propagation, leaf effects are queued deduped and
  flushed when propagation settles. Nothing is deferred to a later
  turn; a top-level `set`/`batch` returns only after the queue drains.
  All reactivity state (registry, tracker, batch depth, pending list,
  effect queue) is `thread_local!` with `Rc` handles, i.e.
  single-threaded by construction.
- **No subscription cleanup on re-run or dispose** (see §5.2): the
  subscriber list is append-only.

Note the boundary of the model: it counts framework code and DOM API
calls (`set_data`/`set_attribute`). What the browser then does with a
DOM write (style recalculation, layout, paint) is outside the
framework; Lumen schedules the effect runs that produce the writes
(§1.2/§2), not the browser's own recalculation/layout/paint work.

## 4. Worked examples

| Scenario | Framework work per update |
|---|---|
| Counter text bound to one `Signal<String>` | 1 subscriber cloned, 1 effect run, 1 `String` clone, 1 `set_data`. Page size irrelevant. |
| Same signal bound to *k* nodes | *k* effects, *k* clones, *k* DOM writes. |
| Effect reads two plain signals; both set sequentially | 2 effect runs (intermediate state visible); each top-level `set` flushes its queue before returning. |
| Same, inside one `batch` | 1 effect run at flush; still 2 subscriber-vector clones + pending scans. |
| Diamond: source feeds 2 `Computed`s, effect reads both | Per top-level `set`: both computeds settle immediately, effect queued once (deduped) and runs once after them — consistent values only, no glitch (`tests/diamond.rs`). Inside one `batch`: computeds settle first at flush, then the effect runs once. |
| Static page (no bound signals) | `set` on an unbound signal clones an empty subscriber vector and notifies nobody. |
| SSR snapshot after a change | Full `O(N)` re-walk + escaping; no subscriptions created. |

## 5. Known costs in the current implementation

### 5.1 `Signal::get()` clones the value

`get()` and `get_untracked()` both return `T` by value:
`self.value.borrow().clone()`. For the `String` values used by every
view binding, **every read allocates and copies the whole string** —
in each effect run, at mount, and again in SSR, where the clone is
then escaped into the output buffer. `get_untracked()` avoids the
subscriber bookkeeping but not the clone. Reading a signal for one
character via `get()` still clones all of it. The borrowed
`with`/`with_untracked` reads (`f(&T)`, no clone, same subscribe
scan for `with`; the closure runs under the borrow, so it must not
`set`/`update` the same signal) avoid the clone, but the view
bindings in `lumen-web` still read via `get()`/`get_untracked()`.
(Cloning the `Signal` handle itself is cheap: two `Rc` bumps, and all
clones share the same value cell.)

### 5.2 The subscriber vector is append-only and linear

Each signal holds `Rc<RefCell<Vec<Rc<Computation>>>>`:

- **Subscribe** (`get` inside an effect): linear dedup scan,
  `O(S)`, then push if new. This scan repeats on *every* `get` call in
  *every* run, even when the effect is already subscribed.
- **Notify**: `notify_all` clones the entire vector (`O(S)` `Rc`
  clones + allocation) on every notifying write — every `set`
  inside a `batch` that passes the equality guard, and every
  `set_always`/`update` even with an unchanged value. An equal
  `PartialEq` `set` never reaches `notify_all` (§5.4). The clone
  releases the borrow before effects run, which is what allows
  effects to read/set signals re-entrantly.
- **Never pruned.** Nothing removes a computation from a subscriber
  vector: not when an effect stops reading a signal on a later run
  (conditional dependencies stay subscribed and can cause extra runs),
  and not on `dispose()`/drop. Disposed effects are still cloned and
  iterated on every `set`; `run_registered` then returns early via the
  `active` flag. `S` therefore grows monotonically over a signal's
  lifetime, and an `Rc<Computation>` (with its closure captures) is
  retained by the signal even after its `Effect`/`Mount` is dropped —
  for renderer bindings the effect closure captures the signal and DOM
  node, forming a reference cycle
  (signal.subs → computation → closure → signal).
- **Scale shape:** cost per `set` grows with the number of bindings
  *ever* attached to that signal, with linear scans in subscribe,
  linear scan of pending in batch mode, and a full vector clone per
  notification. The scheduler queues have the same shape: `enqueue`
  dedup is a linear `Rc::ptr_eq` scan of `PENDING`/`EFFECT_QUEUE`
  (`O(P)`/`O(Q)` per notification) with an `Rc` clone on push,
  `flush_effects` shifts the queue with `Vec::remove(0)` (`O(Q)` per
  pop), `flush_batch` searches for the first computed and removes it
  by index (`O(P)` per computed), and a computed settling outside a
  batch pays an `O(P)` `retain` in `remove_pending`. There is no
  indexing by subscriber anywhere.

### 5.3 Registry and tracker lookups

Subscribing resolves the currently running effect through a
thread-local stack (`TRACKER: Vec<usize>`) and a thread-local
`HashMap<usize, Rc<Computation>>` keyed by the computation's pointer
address: each tracked `get` does a map lookup and an `Rc` clone before
the subscriber scan. `Effect::new` inserts into this map; dropping an
`Effect` removes it (and marks it inactive). Effects and computations
are `'static`, `Rc`-owned, single-threaded state.

### 5.4 Same-value guard on `set` (not on `set_always`/`update`)

For `T: Clone + PartialEq`, `Signal::set` compares the candidate
value against the current one by borrow (no clone) and returns
without assigning or notifying when they are equal — the scheduler
(`PROPAGATION_DEPTH`, queues) is never entered, batched or not.
`NaN != NaN`, so NaN writes always notify. `set_always` (the only
named write besides `update` for non-`PartialEq` `T`) and `update`
assign and notify unconditionally, even if nothing changed, so a
forced refresh still costs the full §1.3 path. `Computed` guards
propagation through the same mechanism: its body calls
`inner.set(f())`, which notifies downstream only on a real change.

### 5.5 Synchronous cascades, queueing, and the re-entrancy guard

Cascades split by computation kind (§1.2): a computed notified during
propagation — including by a `set` made inside a running effect —
runs inline, nested depth-first, before propagation settles; a leaf
effect notified that way is only *queued* in `EFFECT_QUEUE` and runs
after the currently running effect returns, still inside the same
top-level `set`/`batch` drain. Leaf flush order is thus queue
(insertion) order, not notification-nesting order, and a leaf
notified repeatedly before its turn runs once. The price of the
glitch-freedom this buys (leaves only run once every computed they
read has settled) is the queue bookkeeping in §5.2 plus the measured
~19 ns/`set` at the minimal reference (§6).

Re-entrancy: `run_registered` skips computations that are inactive —
and also computations already running (`running` flag), so an effect
that (directly or indirectly) sets a signal it itself depends on does
not re-enter itself. For leaf effects `notify` drops a notification
whose computation is running before any queueing; for computeds the
same guard applies inside `run_registered`. Nested flush attempts
are deferred by the `FLUSHING` flag rather than recursing: the
outermost propagation/flush loop owns draining `EFFECT_QUEUE`.

### 5.6 Small constant-factor costs at mount / construction

- Per binding at mount: untracked initial write + effect's first run
  ⇒ the initial string is cloned twice and the DOM value written
  twice, plus one `Effect` registration per binding.
- `Computed::new` evaluates the user closure twice at construction
  (once for the initial inner value, once in the registering effect's
  first run, which then compares equal and does not propagate).

## 6. Summary

Update cost is proportional to the subscribers of the signal that
changed — per binding: linear dedup bookkeeping, one full value clone
(a string copy for view bindings), and one DOM write — because there
is no VDOM diff and no re-render of anything else. The scheduler
adds a constant-factor queue step on top: computeds settle
immediately during propagation, leaf effects are deduped into
`EFFECT_QUEUE` and flushed once propagation settles (or, under
`batch()`, computeds settle first at the flush and leaves after),
so leaves never observe half-settled computed graphs. Measured at
the budget-#1 reference (1× `Signal<u32>`, 1× `Effect`, `--release`):
44.6 ns/`set` before this scheduling, 63.8 ns/`set` after
(`docs/perf-budget.md`; ~19 ns delta, still ~15× under the 1 µs
budget) — the queue is `O(1)` at that size, so this is the floor
cost of the depth/flag checks and queue push/pop, not a scaling
result. `batch()` trades intermediate computation runs for one
coalesced run per computation at the end of the outermost batch,
without removing the per-`set` subscriber clones/scans. The known
ceilings are all in the subscription/scheduler bookkeeping:
clone-on-read in `get()`/view bindings (borrowed `with()` reads
avoid it), an append-only linearly-scanned subscriber vector
that is cloned on every notification and never pruned, linear
dedup/remove scans on `PENDING`/`EFFECT_QUEUE`, and unconditional
notification in `set_always`/`update` (plain `set` skips equal
`PartialEq` writes).
