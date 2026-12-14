# Signals, Effects, and Computed

Lumen is fine-grained reactive: there is no virtual DOM and no whole-tree
re-render on change. Instead, an effect reads signals while it runs, and
those signals remember the effect. When a value is later set, only the
effects that read it run again — in the built-in renderer, one effect per
text node or bound attribute.

This guide covers the reactive API from `lumen-core` (also re-exported by
the `lumen` facade crate):

| API | Purpose |
|---|---|
| `signal(initial)` | Create a `Signal<T>`. |
| `Signal::get()` | Read the value; subscribes the currently running effect/computed. |
| `Signal::get_untracked()` | Read the value without subscribing anything. |
| `Signal::set(v)` / `Signal::update(f)` | Replace / mutate the value and notify subscribers. |
| `Effect::new(f)` | Run `f` now and re-run it whenever a signal it read changes. |
| `Effect::dispose()` | Stop an effect from running again. |
| `batch(f)` | Defer computed and effect notifications until `f` returns; computeds flush before effects. |
| `Computed::new(f)` / `Computed::get()` | A cached derived value built from other signals. |

Cloning a `Signal` is cheap (it clones an `Rc`) and all clones share the
same value and subscriber list, so pass clones into closures:

```rust
use lumen_core::{signal, Effect};

let count = signal(0);
let label = signal(String::new());

let _counter_effect = Effect::new({
    let count = count.clone();
    let label = label.clone();
    move || label.set(count.get().to_string())
});

count.set(41); // effect has re-run before `set` returns; label is now "41"
```

## `get()` vs `get_untracked()`

Both return a clone of the current value (`T: Clone` is required). The
only difference is subscription:

- **`get()` — tracked read.** If an effect (or a `Computed` body) is
  currently running, that computation is added to the signal's subscriber
  list. Future `set`/`update` calls will re-run it. Outside any running
  computation there is nothing to subscribe, so `get()` is simply a plain
  read of the current value.
- **`get_untracked()` — untracked read.** Never subscribes anything, even
  inside an effect. Use it when you need the current value but do not want
  changes to re-trigger the surrounding computation — event handlers
  (see Pitfalls), assertions, initial snapshots.

```rust
use lumen_core::{signal, Effect};

let a = signal(1);
let b = signal(10);
let seen = signal(0);
let runs = signal(0);

let _e = Effect::new({
    let (a, b, seen, runs) = (a.clone(), b.clone(), seen.clone(), runs.clone());
    move || {
        seen.set(a.get());            // tracked: changes to `a` re-run this effect
        runs.update(|n| *n += 1);
        let _ = b.get_untracked();     // untracked: changes to `b` do not
    }
});

b.set(99); // effect does NOT re-run (runs is still 1)
a.set(2);  // effect DOES re-run (seen is now 2)
```

Rule of thumb: use `get()` inside `Effect::new(...)` and `Computed::new(...)`
bodies for values the computation should react to; use `get_untracked()`
everywhere else you just need a one-off current value.

## When subscriptions happen

Subscriptions are created **at read time, while a computation runs** — not
when a signal is created, cloned, or set:

1. `Effect::new(f)` runs `f` immediately and synchronously, once. Every
   `get()` during that run subscribes the effect to that signal.
2. Each later re-run re-executes the body, and reads during that run are
   tracked the same way (the innermost running computation is the one
   subscribed; nested effects/`Computed`s track independently).
3. `set`/`update` propagate in two phases (see *Propagation scheduling*
   below): computeds notified outside a batch recompute immediately,
   while leaf effects are queued (deduped) and flushed once propagation
   settles. At the top level that flush still happens before the
   outermost `set` returns (unless batched). Setting a signal does not
   itself subscribe the caller.

Two consequences worth knowing:

- **Reading during view construction is a snapshot, not a subscription.**
  Building a `View` and formatting `count.get()` into a `String` captures
  the value at build time. To get a live binding, hand the `Signal` itself
  to the view (e.g. as a child so it becomes a dynamic text node, or as a
  bound attribute) and let the renderer create its one effect per binding,
  which reads with `get()`. String rendering (`render_to_string`) reads
  with `get_untracked()` — it is a one-off snapshot and subscribes nothing.
- **Subscriptions are not pruned between runs (current behaviour).** If an
  effect reads signal `x` on one run but a later run takes a branch that
  no longer reads `x`, the effect stays subscribed to `x` and will still
  re-run when `x` changes. Conditional reads therefore tend to re-run more
  often than a freshly-subscribed computation would — they do not produce
  stale output, just extra runs.

## Propagation scheduling

Propagation is two-phase, so leaf `Effect`s never observe a half-settled
graph (a "glitch"):

1. **Computeds recompute immediately (outside `batch`).** A notified
   computed re-runs during propagation. If its value changed, it sets
   its inner signal, which immediately notifies downstream computeds —
   they cascade and settle before any leaf effect runs. (The equality
   gate still applies: an unchanged computed does not notify readers.)
2. **Leaf effects are queued, deduped, and flushed once.** An `Effect`
   is not run in the middle of propagation. Its first notification
   enqueues it (queue order is the order effects are first notified);
   further notifications in the same propagation do not add a duplicate
   entry. When the outermost `set`/`update` propagation finishes, the
   queue is flushed once, in queue order. So at the top level effects
   have still re-run before `set` returns — but only after every
   computed they read has settled.

### Glitch-free diamonds

A diamond — one signal feeding two computeds that one effect reads —
therefore produces one consistent observation per top-level change:

```rust
use lumen_core::{signal, Computed, Effect};

let a = signal(1);
let b = Computed::new({ let a = a.clone(); move || a.get() * 2 });
let c = Computed::new({ let a = a.clone(); move || a.get() * 100 });
let seen = signal(Vec::<i32>::new());
let _effect = Effect::new({
    let seen = seen.clone();
    move || seen.update(|v| v.push(b.get() + c.get()))
});

a.set(2);
assert_eq!(seen.get_untracked(), vec![102, 204]);
```

One computed recomputes and queues the effect; the other recomputes
while the effect is still queued (its duplicate notification is
ignored). The effect flushes only after propagation settles, so it
sees `4 + 200 = 204` — never an intermediate glitch value such as
`104` (new `b` + stale `c`). This holds with or without `batch` for a
single `set`; `batch` additionally coalesces several sets (below).

Two limits to that guarantee:

- Separate unbatched `set`s are separate propagations: `a.set(2);
  a.set(3);` outside `batch` flushes the effect after each set (with
  the consistent value for that set). Use `batch` to observe only the
  final state.
- `Computed::get()` never forces a recompute. Inside a `batch`, after
  setting a source signal, it still returns the cached pre-batch value
  until the batch flush recomputes it.

### Batch flush order

Inside `batch`, neither notified computeds nor notified effects run:
both are queued (deduped) while signal values themselves change right
away. When the outermost `batch` returns, the flush runs in this order:

1. **Queued computeds first**, in notification order. A computed run
   may cascade-run a downstream computed immediately; that downstream
   entry is then removed from the pending queue instead of running
   again *from that entry*. Because a pending entry is deduped,
   repeatedly setting the same source inside one batch coalesces to a
   single recompute (reading the final value) for each directly
   notified computed, and a single effect flush (in the diamond above,
   `batch(|| { a.set(2); a.set(3); })` yields `vec![102, 306]`, with no
   intermediate observation). A downstream computed fed by several
   computeds may still recompute as each upstream settles during the
   flush — leaf effects remain queued until settlement completes.
2. **Queued leaf effects after**, in queue order. Effects still pending
   are transferred (deduped against effects already queued by computed
   cascades during step 1) to the effect queue and flushed once every
   computed has settled.

Effects that write signals while flushing extend the same loop:
computeds they notify settle immediately, and further affected leaf
effects are queued (deduped) for that loop rather than triggering a
re-entrant flush. A `batch` ending inside an already-running flush is
likewise picked up by the outer flush loop. A self-notification while
an effect is running is dropped (see Pitfall 5).

## `batch()`

```rust
use lumen_core::{batch, signal, Effect};

let a = signal(0);
let b = signal(0);
let runs = signal(0);

let _e = Effect::new({
    let (a, b, runs) = (a.clone(), b.clone(), runs.clone());
    move || {
        let _ = a.get() + b.get();
        runs.update(|n| *n += 1);
    }
});

batch(|| {
    a.set(1);
    b.set(2);
});
// Without batch the effect would have run twice (once per set);
// with batch it runs once: runs is now 2 (initial run + one coalesced run).
```

Semantics:

- `batch(f)` runs `f` immediately. `set`/`update` still change plain
  signal values right away — reads after a `set` inside the batch see
  the new value. Notifications to both computeds and effects are
  deferred; `Computed::get()` returns its cached pre-batch value until
  the flush (it does not force a recompute).
- Affected computeds and effects are queued (each at most once) and do
  not run until the **outermost** `batch` returns. Nested `batch` calls
  are fine: inner calls do not flush early.
- Flush order at the outermost return: queued computeds first (in
  notification order, cascading), then queued effects (in queue order)
  — see *Propagation scheduling* above. Repeated sets of the same
  source coalesce (deduped pending entries) to one recompute of each
  directly notified computed with the final value, and one effect flush.
- After the flush, notifications follow the usual unbatched scheduling
  again: computeds immediately, effects queued until propagation
  settles (but before the outermost `set` returns at the top level).
- `batch` takes `impl FnOnce()` and returns nothing.

Use `batch` when one logical action updates several signals (e.g. a store
update or a handler that changes form state), so observers see one final
consistent change instead of the intermediate state after each `set`.
(A single diamond-shaped `set` through computeds is already glitch-free
without `batch`; `batch` is what coalesces *several* sets.)

## `Computed`

`Computed::new(f)` derives a cached value from other signals:

```rust
use lumen_core::{signal, Computed};

let n = signal(2);
let doubled = Computed::new({
    let n = n.clone();
    move || n.get() * 2 // tracked read: re-computed when `n` changes
});

assert_eq!(doubled.get(), 4);
n.set(5);
assert_eq!(doubled.get(), 10);
```

Behaviour, based on the actual implementation:

- The closure runs once at creation to get the initial value, then an
  internal tracked computation re-runs it whenever a dependency changes.
  Outside `batch` that re-run is immediate during propagation (see
  *Propagation scheduling*); inside `batch` the computed is queued
  (deduped) and recomputes at flush, before any queued effect.
  `Computed::get()` returns the cached value (delegating to an inner
  `Signal`); it does not re-run your closure per read, and inside a
  `batch` returns the pre-batch cached value until the flush.
- Downstream propagation is gated by equality: the internal computation
  only notifies effects that read the `Computed` if the new value differs
  from the old one. That is why `T: Clone + PartialEq + 'static` is
  required. Reads of unchanged derived values therefore do not re-trigger
  effects.
- `Computed` exposes only `get()` — there is no `set` and no
  `get_untracked()`. Inside an effect, `computed.get()` subscribes that
  effect (and only re-runs it when the derived value actually changes).
  Outside any effect, `get()` is a plain read of the cached value.
- Keep the `Computed` handle alive for as long as effects read it, in the
  same scope that owns the source signals. There is no `dispose` method
  for `Computed` in the current API.

Binding a `Computed` to a view: dynamic text nodes and bound attributes
take a `Signal<String>`, not a `Computed<String>`. The demo mirrors a
`Computed` into a signal with an effect for exactly this reason:

The mirror looks like this (keeping the mirror effect alive for the
view's lifetime):

```rust
use lumen_core::{signal, Computed, Effect};

let count = signal(0i64);
let label = Computed::new({
    let c = count.clone();
    move || c.get().to_string()
});

let label_sig = signal(label.get());
let _mirror_effect = Effect::new({
    let label = label;
    let out = label_sig.clone();
    move || out.set(label.get()) // subscribes to the Computed
});
// Bind `label_sig.clone()` into the view; keep `_mirror_effect` alive.
```

(There is no untracked read on `Computed`, so the initial mirror value is
taken with a plain `label.get()` outside any effect, as above.)

## Effect disposal (and keeping effects alive)

`Effect::new(f)` returns an `Effect` handle. The effect stays alive only
as long as the handle is reachable:

- **Dropping the handle disposes the effect.** `Drop` deactivates the
  computation and removes it from the registry, so it never runs again.
- **`dispose()` stops future runs explicitly** while the handle still
  exists: `effect.dispose();` sets the computation inactive; later signal
  changes skip it.

```rust
use lumen_core::{signal, Effect};

let s = signal(0);
let runs = signal(0);

let e = Effect::new({
    let (s, runs) = (s.clone(), runs.clone());
    move || {
        let _ = s.get();
        runs.update(|n| *n += 1);
    }
});

s.set(1);       // effect re-runs        (runs == 2)
e.dispose();
s.set(2);       // effect does NOT run   (runs is still 2)
```

Ownership patterns used in this codebase:

- Bindings created by the WASM renderer are stored in the returned
  `Mount` value. Dropping the `Mount` drops all those effects and thus
  disposes every binding — keep the `Mount` alive for the mounted tree's
  lifetime, drop it to tear the tree down.
- Top-level demo code stores the handle in a long-lived variable
  (`let _counter_effect = Effect::new(...)`) or, where the effect must
  live for the whole page lifetime, deliberately leaks it with
  `std::mem::forget(...)`. Prefer an owning variable/struct/`Mount`;
  reserve `mem::forget` for genuine root-lifetime effects.
- Note the bind-vs-discard distinction: `let _effect = Effect::new(...)`
  keeps the handle until end of scope, but `let _ = Effect::new(...)` (or
  a bare `Effect::new(...);` statement) drops the temporary immediately
  and the effect runs only its initial pass.

## Common pitfalls

### 1. Reading signals in event handlers

Handlers are plain closures (e.g. the `Fn() + 'static` passed to
`button(...)` or `.onclick(...)`). They are invoked by events, not by the
reactivity system, and no computation is running when they execute — so
`get()` there subscribes nothing and simply returns the current value.
Writing `count.get()` in a handler *works* today, but it misleads readers
into expecting reactive behaviour, and it silently becomes a tracked read
if that code is ever moved inside an effect/`Computed` body. Use
`get_untracked()` in handlers to state the intent, or avoid the read
entirely with `update`:

```rust
// Handler: one-off current value, no subscription intended.
let on_click = {
    let count = count.clone();
    move || {
        let n = count.get_untracked();
        // ... use `n` ...
        count.set(n + 1);
    }
};

// Equivalent, without an explicit read:
let on_click = {
    let count = count.clone();
    move || count.update(|n| *n += 1)
};
```

Handlers update the UI by *setting* signals that bindings read with
`get()` — they never re-run because a signal changed.

### 2. Creating effects (or computeds) in render/component bodies

Components here are plain functions returning a `View`. If the component
body calls `Effect::new(...)` — or `Computed::new(...)`, or is itself
invoked repeatedly — every invocation creates a brand-new computation
that runs immediately, subscribes to whatever it reads, and is never
cleaned up automatically (there is no owner/scope disposal in the current
API). The same applies to creating an effect inside another effect: each
outer run adds another inner effect. Symptoms: effects accumulate, a
single `set` triggers duplicate/stale work, and memory grows — with no
error.

Do this instead:

- Create signals, computeds, and hand-written effects **once**, during
  setup/root construction, and store their handles (`Effect` values,
  `Computed` values) in the owning scope or struct for the intended
  lifetime.
- In the view, bind `Signal`s (children, bound attributes) and let the
  renderer create exactly one effect per binding; those are owned by
  `Mount` and disposed when it is dropped.
- If an effect genuinely must be created conditionally, keep its handle
  and call `dispose()` (or drop it) when its lifetime ends — explicitly,
  since nothing does it for you.

### 3. Losing the `Effect` handle

`let _ = Effect::new(...)` disposes the effect as soon as the statement
ends. Bind the handle to a named variable that lives as long as the
effect should run (`let _my_effect = ...` keeps it until end of scope),
move it into the struct/`Mount` that owns the subtree, or `dispose()` it
deliberately at teardown.

### 4. Expecting `set` to skip unchanged values

Unlike `Computed`, `Signal::set`/`update` always notify subscribers — even
if you set the same value. An effect reading that signal re-runs. If
re-runs are expensive, gate the write yourself (`if current != next {
sig.set(next) }`, comparing with `get_untracked()`), or route the value
through a `Computed`, which already applies that equality check.

### 5. Effects that write to a signal they read

Re-entrancy protection prevents infinite loops: while an effect is running
it is marked as such, and a notification arriving during its own run is
skipped rather than re-entering it. So `sig.set(sig.get() + 1)` inside an
effect that reads `sig` will not cascade — the effect will not re-run from
its own write. Derive such values with a `Computed`, or write from a
different effect/handler.

## Checklist

- React to changes: `get()` inside `Effect::new` / `Computed::new` bodies.
- One-off current value (handlers, setup): `get_untracked()`.
- Live text/attribute: bind the `Signal` itself; mirror a `Computed` into
  a signal if the view needs a `Signal<String>`.
- Several signals changing for one action: wrap the writes in `batch(...)`.
- Derived value read by many effects: `Computed` (cached, notifies only
  on actual change).
- Lifetime: keep `Effect`/`Mount` handles alive while the UI should react;
  `dispose()` or drop them to stop.
