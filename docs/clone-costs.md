# Clone costs on `Signal::get()` — String / Vec

Status: analysis only. No API is changed or implemented by this document.
It quantifies the clone that `get()` performs today, compares two
candidate alternatives (`with` closure reads and a hypothetical
`ItemRef` handle), and ends with a staged recommendation.

Sources: `crates/lumen-core/src/lib.rs` (`Signal::get` /
`get_untracked`, lines 104–119; `Computed`, lines 149–179), the call
sites in `crates/lumen-view/src/lib.rs` and `crates/lumen-web/src/lib.rs`,
`docs/perf-model.md` (§5.1), and `docs/perf-budget.md`. Roadmap 0.2 #67
requires the outcome of this analysis to keep `signal`/`get` semantics
unchanged (`docs/roadmap-0.2.md`, line 36): whatever is added must be
additive, not a replacement.

All quantities below are cost-model formulas and byte arithmetic derived
from the source, **not measurements**. The repo has no bench harness yet
(`docs/perf-budget.md`, verified there), so no nanosecond figures are
quoted; the measurement procedure in §5 says how each claim here is to be
verified before it is relied on.

## 1. Where the clone happens

Both read paths return the stored value by value:

- `Signal::get()` (tracked): subscribe the running computation if any,
  then `self.value.borrow().clone()`.
- `Signal::get_untracked()`: the same `clone()`, minus subscription.
- `Computed::get()` delegates to its inner signal's `get()`, so it
  clones too. Additionally, `Computed::new` clones its cached value once
  per recomputation just to compare it against the new value
  (`inner.get_untracked() != next`, line 164) — a full clone spent on an
  equality test.

Two distinct costs are packed into a tracked `get()`:

| Part | Cost | Paid by `get_untracked()`? |
|---|---|---|
| Tracking: thread-local tracker + registry lookup, `Rc` clone of the computation, linear dedup scan of the subscriber vector | O(S), S = subscriber count | No |
| Value clone: `T::clone()` on the stored value | O(\|T\|), see §2 | **Yes — identical** |

This document is about the second row. `get_untracked()` avoids the
bookkeeping but never the clone.

Cloning a `Signal` handle itself is not part of the problem: it bumps
two `Rc`s, allocates nothing, and all clones share the value cell
(`lib.rs`, lines 95–102). The problem is only cloning the *payload* `T`
on every read, which the `T: Clone` bound on the `Signal` impl forces on
every caller whether they need an owned value or not.

Note also that the `T: Clone` bound means a `Signal<T>` whose payload is
not `Clone` cannot be read at all today — even for a transient
inspection such as checking `len()`.

## 2. Cost model

Notation: `L` = byte length of a `String`; `n` = element count of a
`Vec<T>`; `r` = number of reads of the signal per triggering `set`
(across all effects/bindings).

### 2.1 `String`

std `String` has no small-string optimization, so per read of a
non-empty string:

```
1 heap allocation (L bytes)  +  L-byte copy  +  1 deallocation of the temporary
```

(An empty string clone is the exception: no allocation.) The allocation
usually dominates the copy at UI text sizes — copying 20 bytes is
trivial, malloc/free pairs are not free — but both scale linearly in
`L`, and both are paid **regardless of how little of the string the
caller uses**. Reading one character, the length, or escaping the
string into an existing output buffer pays for the whole buffer.

Illustrative arithmetic (model, not measured):

| Payload | Per single read | Per 100 reads |
|---|---|---|
| `String`, L = 20 | 1 alloc, 20 B copy | 100 allocs, 2 000 B |
| `String`, L = 2 000 | 1 alloc, 2 000 B copy | 100 allocs, 200 000 B |

### 2.2 `Vec<T>`

`Vec::clone` allocates one buffer of `n * size_of::<T>()` bytes, copies
the elements, and clones each element in turn. Per read:

```
1 buffer allocation (n * size_of::<T>())  +  Σ clone cost of each element
```

For heap-owning elements the sum multiplies: `Vec<String>` with `n`
elements costs `n + 1` allocations and `Σ Lᵢ` bytes of string copies
per read. Even a `Vec<u32>` with n = 10 000 copies 40 000 bytes (and one
allocation) per read — to answer, say, `len()` or to look at element 3.

| Payload | Per single read |
|---|---|
| `Vec<u32>`, n = 10 000 | 1 alloc (40 000 B), 40 000 B copy |
| `Vec<String>`, n = 100, avg L = 20 | 101 allocs, ~2 000 B string copy + buffer copy |
| `Vec<String>`, n = 1 000, avg L = 20 | 1 001 allocs, ~20 000 B string copy + buffer copy |

There is no current `Signal<Vec<T>>` call site in the crates (lists are
snapshot-built via `each`, see `crates/lumen-view/src/each.rs`), so the
`Vec` rows are a forward-looking cost: they apply the moment a reactive
list holds `Signal<Vec<T>>` and any effect reads it with `get()` to
touch one row. That is exactly the design pressure behind §3.2 and the
signal-per-row pattern in `docs/keyed-lists.md`.

By contrast, `Copy` scalars (`u32`, `bool`, … — most current tests and
`Computed` chains) clone for a register copy: no allocation, no
`O(|T|)` term. Everything below concerns heap payloads only.

### 2.3 Multipliers: reads, not signals

The per-read clone is multiplied by `r`, the number of reads triggered:

- **k bindings on one signal.** Every bound text node / attribute is its
  own effect doing `sig.get()` per `set` (`lumen-web`, lines 55 and 78),
  so one `set` on a `Signal<String>` bound to k nodes costs k clones —
  plus k DOM writes, whose internal copy into the DOM is unavoidable and
  separate from the framework's temporary `String` on top of it.
- **Mount.** Each dynamic binding clones twice at mount: once via
  `get_untracked()` for the initial DOM node/attribute
  (`lumen-web`, lines 50 and 72) and again via `get()` in the effect's
  immediate first run.
- **SSR.** `render_to_string` clones each dynamic string via
  `get_untracked()` and *then* escapes it into the output buffer
  (`lumen-view`, lines 203 and 218): one transient allocation plus a
  second copy per dynamic node, on top of the one copy into the output
  that is actually necessary. For the reference tree R in
  `docs/perf-budget.md` budget #2 (100 dynamic nodes), that is 100
  avoidable transient allocations per render.
- **Repeated reads in one effect run.** Reading the same signal m times
  in one effect body pays m clones (and m dedup scans). Binding the
  result to a local once is free and already possible.
- **`batch()`** reduces effect runs, hence reads, but does not remove
  the clone from each remaining read.

Total framework clone cost per update is therefore
`r × clone(|T|)` — small while `r` and `|T|` are small (the common
counter/label case), and the first term to grow when a long string is
bound widely or a `Vec` signal is read to reach one element.

## 3. Alternatives

### 3.1 `with` / `with_untracked` — borrowed closure read (recommended)

Add two read methods alongside the existing ones (signatures are a
design sketch, not implemented):

- `with<R>(&self, f: impl FnOnce(&T) -> R) -> R` — tracked: subscribes
  the running computation exactly like `get()`, then lends `&T` to the
  closure for the duration of the call.
- `with_untracked<R>(&self, f: impl FnOnce(&T) -> R) -> R` — same
  without subscribing, the counterpart of `get_untracked()`.

Cost per read: tracking (tracked variant only) + one `RefCell` borrow
and release, O(1); **zero allocation and zero copy for any `|T|`**. The
caller gets everything a transient read actually needs: `len()`,
`contains`, indexing, iteration, comparison, escaping into an existing
buffer, `text.set_data(s)` / `set_attribute(name, s)` with the borrowed
str directly.

The return value `R` cannot borrow from `T` (no escaping reference) —
that is the deliberate trade: ownership stays available via `get()`
where the caller genuinely needs to keep or move the value (e.g.
`Router::path()` returning an owned `String`, `lumen-router` line 97,
is a legitimate owned read and stays as is).

Hazards, which are the real cost of this API:

- **Re-entrant mutation panics.** While the closure runs, the value is
  borrowed immutably. Calling `set`/`update` on the *same* signal
  inside the closure — directly, or indirectly via a nested effect
  notification — hits `RefCell`'s "already borrowed" panic instead of
  silently cloning a snapshot like `get()` does. Callers must finish
  the borrowed inspection before writing. (Nested `with` on the same
  signal is fine: shared borrows coexist.)
- **No holding across runs.** A reference cannot be stored in a struct
  or carried into the next effect run; data that must outlive the read
  must be copied by the caller explicitly (which is then a visible,
  intentional clone, not a hidden one).
- Subscription must happen *before* the closure runs, so the effect is
  subscribed even if the closure panics or reads conditionally.

Bonus: the `with` variants need no `T: Clone` bound, so they also make
non-`Clone` payloads readable for inspection — a capability `get()`
cannot offer at any price.

### 3.2 `ItemRef` — cheap handle to one `Vec` element (defer)

`ItemRef` (hypothetical; no such type exists in the repo) would solve
the specific `Vec` pathology: reading one element of a
`Signal<Vec<T>>` today clones all `n` elements (§2.2). The sketch:
creating an `ItemRef` from a `Signal<Vec<T>>` plus an index (or key)
costs O(1) — two `Rc` bumps plus the index, no allocation — and each
access re-borrows the live vector to either lend the single element
(`with`-style, O(1)) or clone just that element (`get`-style,
O(|item|)). Lookup by index is O(1); lookup by stable key is an O(n)
scan over keys only, still clone-free.

This is only worth building if its semantics are pinned first, because
the obvious design has a correctness trap:

- **Live vs snapshot.** `get()` returns a snapshot; an `ItemRef` handle
  kept in a variable would re-resolve against the *current* vector on
  each access. That is a different, surprising contract, and it must be
  documented as such.
- **Stale indices.** After insert/remove/reorder, an index handle
  silently points at a different row — the same failure mode
  `docs/keyed-lists.md` (§1) rejects for index-based DOM reuse. A safe
  `ItemRef` needs a generation counter on the signal, bumped by
  `set`/`update`, and a defined stale-access behaviour (panic vs
  `None`) — an API decision, not an implementation detail.
- **Subscription granularity.** Accessing an item through a tracked
  `ItemRef` subscribes to the whole `Vec` signal: any change to the
  vector re-runs the effect, even a change to a different element.
  Per-item granularity only exists if the items are themselves signals.

Verdict: defer. The already-designed answer for reactive lists —
`Signal<Vec<Signal<T>>>`, one signal per row (`docs/keyed-lists.md`,
§3) — gets per-row granularity and cheap `Rc` handle clones with today's
API, no `ItemRef` needed. `ItemRef` becomes interesting only if a real
`Signal<Vec<T>>` workload shows up in a bench; per
`docs/perf-budget.md` there is no such measurement yet.

### 3.3 Shaping the payload instead of the API (available today)

No core change, usable at call sites now:

- **Store `Rc` payloads**: `Signal<Rc<str>>` or `Signal<Rc<[T]>>`-style
  values turn the `get()` clone into an `Rc` bump. Writes go through
  `update` with `Rc::make_mut`, so the deep copy is paid once per write
  when shared, not once per read. Downsides: `Rc` leaks into the
  caller's types, and `make_mut`'s copy-on-write behaviour surprises
  when it triggers. A workaround, not the framework answer.
- **One signal per item/field** (§3.2): the structural fix for lists;
  a row rename then never touches the list signal.
- **Read once per effect run** and reuse the local binding (§2.3).
- **`Computed` does not fix clone cost.** It caches the *computation*
  and gates propagation on equality, but `Computed::get()` still clones
  the cached value per read, and its internal equality check clones
  once per recomputation (§1). Routing through a `Computed` is not a
  substitute for a borrow-based read.

### 3.4 Comparison

| Approach | Alloc + copy per read (`String`) | Per read touching one `Vec` element | Owned value returned? | Risks |
|---|---|---|---|---|
| `get()` / `get_untracked()` (today) | 1 alloc + L copy | whole-`Vec` clone | Yes | none; cost scales with \|T\| and r |
| `with` / `with_untracked` (proposed) | none | none (borrowed element via closure over the whole `Vec`) | No | re-entrant `set` panics; ref cannot escape |
| `ItemRef` (hypothetical, defer) | n/a | none, or one element clone | Optional per access | stale index, live-vs-snapshot semantics, coarse subscription |
| `Rc` payload / signal-per-row (today) | Rc bump / Rc bump | Rc bump per row signal | `Rc` handle | copy-on-write surprises; more signals to manage |

## 4. Recommendation

In priority order (Performance > Readability > Design, `AGENTS.md`):

1. **Keep `get()` / `get_untracked()` exactly as they are** — semantics,
   signatures, and `T: Clone` bound unchanged (roadmap 0.2 #67). They
   remain the right read for `Copy` payloads, small values, and every
   call site that needs to own the result.
2. **Add `with` / `with_untracked` to `lumen-core` as a follow-up
   ticket** (one file, additive API), and migrate the internal
   transient-read sites first — they are the ones paying clone cost on
   every binding, render, and recomputation:
   - `lumen-view` SSR escaping (lines 203, 218): escape straight from
     the borrowed string into the output buffer;
   - `lumen-web` binding effects and mount writes (lines 50, 55, 72,
     78): pass the borrowed `&str` to `set_data` / `set_attribute`;
   - `Computed::new` equality check (line 164): compare through a
     borrow instead of cloning the cached value.
   Expected effect (model predictions to verify, §5): SSR transient
   allocations per dynamic node 1 → 0; per-binding temporary `String`
   per `set` k → 0 for the framework side (the DOM's own copy remains,
   unavoidably); one full-value clone per `Computed` recomputation
   eliminated.
3. **Do not build `ItemRef` now.** For lists, adopt the signal-per-row
   shape from `docs/keyed-lists.md`. Revisit `ItemRef` only with a
   measured `Signal<Vec<T>>` workload and after fixing its
   stale-index/subscription semantics (§3.2).
4. **Until `with` lands**, call sites that read large strings on hot
   paths may use the §3.3 shaping (`Rc` payloads, per-field signals,
   read-once-per-run). Note the ordinary case — short label strings
   bound once or twice — does not need any of this; the clone cost
   there is one small allocation per update and is not worth API
   complexity on its own. The case for `with` rests on the accumulated
   hot paths in step 2, not on micro-optimising every read.

## 5. How to verify (when the follow-up ticket lands)

Per `docs/perf-budget.md` (no value counts as met without a
measurement; `--release`, median of 5 runs, >20 % regression blocks):

1. **SSR allocations** (budget #2): counting-allocator harness over
   reference tree R (100 dynamic `Signal<String>` nodes), before/after.
   Prediction: transient per-node allocations drop from 100/render to
   0; total allocations approach the output-buffer growth only.
2. **Signal set → effect** (budget #1): `Signal<String>` bound to one
   text node, and a `Signal<Vec<String>>` variant read once per effect
   run, before/after. Prediction: the marginal cost of string length
   disappears from the `with` path; tracking overhead (unchanged) is
   the remaining floor.
3. **Invariants stay green**: `cargo test -p lumen-core` (effect runs
   exactly once per `set` outside `batch`, coalescing, disposal) —
   `with` must subscribe identically to `get()`.
4. **Panic behaviour is tested, not discovered**: a `with` closure
   that calls `set` on the same signal panics; document this in the
   method's doc comment, mirroring how `RefCell` documents borrowing.
