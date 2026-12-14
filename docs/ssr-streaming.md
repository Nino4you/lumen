# Streaming SSR: design

Status: design only, nothing implemented. Fits the current architecture:
`View` is plain data (`crates/lumen-view/src/lib.rs`), components are
functions `fn(...) -> View`, and SSR (`render_to_string`) and WASM
(`lumen-web::mount`) walk the same tree. Priorities per `AGENTS.md`:
Performance > Readability > Design.

Two different things are both called "streaming SSR", and the current
tree only supports the first one without changes:

- **Chunked writing** — the existing synchronous walk writes into a
  caller-owned sink and flushes at chosen points instead of building
  one whole-document `String` first. No tree change, no async.
- **Deferred boundaries with fallbacks** — a subtree whose data is not
  ready yet is sent as fallback markup now and replaced in the browser
  when its data arrives. The current tree has no async boundary, so
  this needs a new `View` variant (§5) and a server/receiver that does
  not exist yet (§6).

This document specifies both, in that order, and phase 1 can ship
without phase 2.

## 1. Where we start

`render_to_string(&View) -> String` creates an empty `String` and
`render_into` recurses over the tree once, depth-first, in document
order, appending escaped fragments:

| `View` variant | Today (sync walk) |
|---|---|
| `Empty` | nothing |
| `Text(s)` | `escape_html(s)` into the buffer |
| `Dynamic(sig)` | `escape_html(&sig.get_untracked())` — snapshot at walk time |
| `Fragment(children)` | each child, in order |
| `Element(e)` | `<tag attrs…>`, children, `</tag>`; void tags (`VOID` list) get no children and no closing tag |

Bound attributes read `get_untracked()` the same way. `on_click` is
silently ignored. There is no output-size reserving, no writer, no
error channel, and no flush: the caller gets the complete document or
nothing, and the peak memory of a render is the whole output.

Facts that constrain everything below:

- **The tree is fully built before rendering starts.** Component
  functions already ran; `when()` / `child_opt()` / `each()` were
  already resolved at build time. Nothing in `View` can suspend,
  block, or arrive late. Streaming chunk boundaries therefore cannot
  make data arrive sooner — in phase 1 they only change *when bytes
  leave the process* and *how much memory is held*.
- **Signals are single-threaded.** `Signal<T>` is `Rc<RefCell<T>>` and
  the effect registry in `lumen-core` is `thread_local!`; `View`
  carries `Rc<dyn Fn()>` handlers. Nothing in the tree is
  `Send`/`Sync`. A streaming renderer cannot move a `View` or its
  pending futures onto a thread pool.
- **There is no server crate and no async dependency.** `lumen-view`
  depends only on `lumen-core` (std only). The demo's native `main`
  wraps `render_to_string` in `<!DOCTYPE html><html><head>…<body><div
  id="app">…` itself — document shell ownership is the caller's today,
  and stays the caller's (§4).
- **WASM walks the same tree.** `lumen-web`'s `build()` matches
  exhaustively on `View`. Any new variant must be handled there too,
  in the same ticket, or the workspace stops compiling.

## 2. Phase 1: chunked writing over `std::io::Write`

### 2.1 Shape

Generalise `render_into` from `&mut String` to a buffered writer
adaptor (internal), and add one public entry point next to
`render_to_string` (name is an implementation-ticket detail;
`render_to_string` itself is **not** renamed or removed, per
`AGENTS.md` rule 7). The new entry point takes a `&mut dyn
std::io::Write` (or generic `W: Write`) and the `&View`, walks in the
same order with the same escaping and the same `get_untracked()`
reads, and returns `std::io::Result<()>`.

`render_to_string` becomes a thin wrapper that renders into an
in-memory buffer and returns the `String`. Every existing snapshot
test (escaping, void, edge tags, lists, conditional) must pass
unchanged — byte-identical output is the contract, not a hope.

Why `std::io::Write` and not an async sink trait: it adds **zero new
dependencies** to `lumen-view`, matches the sync renderer it replaces,
and lets any server crate adapt its async body to a blocking writer
on its own thread (§6). The buffer lives inside the renderer:

- One reusable buffer, reserved once (proposed default capacity
  8 KiB, a single named constant; see open decision D1). Fragments are
  appended to it; it is flushed as one `write_all` when full.
- This bounds peak memory at O(buffer + largest single tag/escape
  run) instead of O(document), and a blocking socket write gives
  backpressure for free: a slow client slows the walk, nothing
  allocates unboundedly in between.
- Flush points are defined in §3. Everything that is not a flush
  point appends to the buffer, however small the piece.

### 2.2 Per-variant chunking

Pieces are appended to the buffer in walk order; "chunk" below always
means "whatever the buffer holds at the next flush", never a per-node
write:

| Variant / part | Appended to buffer | Flush behaviour |
|---|---|---|
| `Empty` | nothing | — |
| `Text`, `Dynamic` | escaped text (dynamic value cloned once via `get_untracked()`, as today) | only via buffer-full rule |
| `Fragment` | children, in order | transparent — a fragment is **not** a flush point by itself |
| Element open tag + attrs | the whole `<tag …="…">` run, built completely before appending | never split inside a tag |
| Element children | in order | buffer-full only |
| Element close tag | `</tag>` appended directly after last child | buffered with it; void tags: neither children nor close tag, exactly as today |

Rules that keep this simple and fast:

- **Never flush per node, per attribute, or per text run.** The
  pieces are often a few bytes; a syscall per piece would dominate
  the render cost. The buffer-full rule is the only automatic flush
  inside a tree walk.
- **Flushes may split the byte stream anywhere the buffer happens to
  be full** — including mid-text — because the receiver sees a byte
  stream, not messages. They must not split a multi-byte UTF-8
  character at the `&str` level (flush whole `&str` pieces only), and
  an escape sequence is appended as one piece so it can never be
  torn in half.
- **Snapshot semantics are unchanged but time-stretched.**
  `render_to_string` reads each bound signal at the moment the walk
  reaches it. Streaming preserves the read-at-reach rule; with
  backpressure the wall-clock gap between first and last read can
  grow. A signal mutated mid-render by other server code can
  therefore produce a mix of old/new values across siblings — already
  possible today in principle, now easier to hit. Document (do not
  fix) in phase 1: server signals in a rendered tree are treated as
  read-only for the duration of one render.
- **Errors abort.** The first `io::Error` stops the walk and is
  returned. Bytes already flushed cannot be retracted — the HTTP
  status on the wire is already committed (see §4). This is the
  fundamental behavioural difference from `render_to_string`'s
  all-or-nothing `String`.

## 3. Flush points

Flush = `write_all` of the buffered bytes to the sink, plus a
`flush()` on the sink where the sink distinguishes the two. The
complete list; anything not listed here does not flush.

| # | Point | Why |
|---|---|---|
| F0 | After the document shell (doctype, `<head>` with CSS, opening `<body>`/container) — **caller-owned**, renderer exposes the buffer flush so the caller can trigger it | Browser can parse, fetch CSS/fonts and start painting the shell before the body tree is walked |
| F1 | Buffer reaches capacity (D1) | Bounds memory; natural chunk size for socket/compression writes |
| F2 | Before awaiting a pending boundary (phase 2) | Everything before the boundary — including its fallback — must reach the browser so it can paint the shell + fallback instead of a blank page |
| F3 | A boundary resolves (phase 2): its segment is written and flushed immediately, without waiting for later siblings | Later siblings may themselves be pending; holding a resolved segment behind them re-creates the blocking this design exists to remove |
| F4 | End of the `View` tree | Caller then writes the closing shell (`</div></body></html>`) and flushes once more |

Explicit non-flush-points: inside a tag, between `<` and the tag name,
per element, per fragment, per text node. Note that "flush" is a
hint at exactly one layer: TCP Nagle, TLS record sizing, gzip
buffering and proxies between server and browser can all re-buffer
after our flush. We control *when bytes are offered*, not when they
arrive; tests must therefore assert flush offer-points at the sink,
never network timing.

## 4. Document shell, headers, status

The renderer streams a `View` (in practice a `Fragment`); it does not
own `<!DOCTYPE html>`, `<head>`, stylesheet, or the `#app` container —
the demo's native `main` already assembles those around
`render_to_string`, and a server caller does the same around the
streaming entry point: write shell (F0) → stream tree → write tail
(F4).

Consequences the server caller owns:

- **Headers and status are decided before F0.** Once the shell is
  flushed the status is committed; a failure in a late boundary can
  no longer produce a 500. Phase 2 errors degrade inside the page
  (§5.3), never via status.
- **CSS in `<head>` ships in the F0 chunk.** Fallback markup (§5)
  must be paintable from that CSS alone; no per-boundary style
  arrives late.
- Content type / chunked transfer encoding belong to the HTTP layer
  (the future server crate, §6), not to `lumen-view`.

## 5. Phase 2: boundaries and fallbacks

### 5.1 Why a new variant is unavoidable

A fallback only helps if the *fallback* can be sent while the real
content does not exist yet. Today "not ready" cannot be expressed:
every `View` is complete data, and `when(cond, …)` was decided when
the component ran. Phase 2 therefore adds one variant, conceptually:

- a **fallback** `View` (ordinary view, rendered synchronously at
  shell time), and
- a **pending computation** producing the real `View` later,
  type-erased in the house style of `on_click: Option<Rc<dyn Fn()>>`
  — a single-threaded erased future returning `View`, with an
  explicit error channel. Exact erased signature (closure form vs.
  boxed future, naming, whether the future is created eagerly at
  build time or on first poll) is an implementation-ticket decision;
  this document fixes only the wire behaviour and constraints (§6).

Both renderers must learn the variant: SSR per §5.2, WASM: mount the
fallback immediately and swap in the resolved view when the future
completes. How a future is driven on wasm32 (there is no executor in
`lumen-web` today) is open decision D4 — the variant must not be
`cfg`-gated, or the "same tree" property breaks.

### 5.2 Wire format

Boundaries are numbered per render in walk-encounter order
(`b0`, `b1`, … — a counter in the renderer, never signal-derived,
deterministic for a given tree and readiness pattern). Two paths:

**Fast path — ready at encounter.** The renderer polls the pending
computation once when the walk reaches the boundary. If it is ready,
the resolved `View` is rendered inline at that position. **Zero
extra bytes**: no placeholder, no script. A fully-resolved page
streams byte-identically to `render_to_string`, which is what makes
phase 2 regression-testable against the entire existing suite.

**Pending path.** Readiness is checked exactly once at encounter
(the race where it resolves microseconds later still takes this path
— acceptable, deterministic, and simpler than re-polling):

1. Flush everything buffered so far (F2).
2. Write the fallback wrapped in a placeholder element carrying the
   boundary id, e.g. (illustrative markup):

   ```text
   <div id="lm-b0">…fallback…</div>
   ```

3. Continue the walk with following siblings — they are **not**
   blocked behind this boundary. When the computation completes
   (whenever that is), write (F3), in completion order:

   ```text
   <template id="lm-s0">…resolved…</template>
   <script>lmSwap(0)</script>
   ```

   `lmSwap` is a small fixed function emitted once in the F0 shell
   chunk; it moves the template's content over the placeholder
   element, removes the template, and does nothing if either node is
   already gone. The resolved view streams straight into the
   template — no segment-sized buffer is needed.

Properties of this format, deliberately chosen:

- **Out-of-order completion is free.** Segments are self-identifying
  (`lm-s0` pairs with `lm-b0`); the byte stream order is completion
  order, the DOM order is fixed by the placeholders. An in-order
  design (wait for each boundary before writing later siblings)
  would need no script but would surrender the main benefit and
  still could not retract a fallback already flushed — rejected.
- **No JavaScript ⇒ degraded, not broken.** The fallback stays
  visible; the `<template>` content is inert and invisible. The page
  is complete-but-stale rather than blank or half-replaced. This
  must be stated to users: a boundary without JS never upgrades.
- **Replacement is all-or-nothing per boundary.** The template is
  fully streamed before its script tag, so the swap never exposes a
  half-rendered subtree.
- Nested boundaries (a boundary inside a fallback or inside resolved
  content) work by the same rules with their own ids; a fallback
  that itself contains a pending boundary renders that boundary's
  placeholder inside the outer placeholder.
- Inline swap scripts need a Content-Security-Policy decision:
  either a per-page nonce on each `<script>` (shell knows it, swap
  chunks repeat it) or an external script the shell references.
  Open decision D5; the format above reserves the nonce as a
  renderer parameter supplied by the caller, defaulting to none.

### 5.3 Fallback and error rules

- The fallback is an ordinary `View`: same builders, same escaping,
  same signal reads (`get_untracked()` at shell time). `View::Empty`
  is a legal fallback (nothing painted, layout shifts — caller's
  choice). Guidance, not enforcement: fallbacks should reserve
  roughly the layout of the resolved content (skeleton markup with
  the shell CSS) to avoid content shift when the swap lands.
- A fallback must be renderable synchronously at encounter time. It
  may contain *further boundaries* (§5.2) but must not itself await.
- **Errors:** a failed computation can no longer change the HTTP
  status (§4). The segment for a failed boundary swaps in an
  **error view if the API provides one, else `Empty`** — i.e. the
  fallback is replaced by nothing (or by caller-supplied error
  markup rendered through the same escaping path). The error itself
  is logged/notified server-side by the caller; error text never
  reaches the page unless the caller's error view contains it.
  Whether the error view is a second `View` on the variant or a
  caller-side convention is open decision D6.
- **Timeouts/disconnects:** a per-boundary deadline and client
  disconnect both resolve to the same outcome — pending computations
  are dropped, their segment never written, the fallback (or
  already-swapped content) stands, and the walk ends. Dropping must
  actually cancel: signal clones captured by the future are released
  with it (the `Rc` cycles noted in `docs/perf-model.md` §5.2 make
  "forgotten but alive" futures a real leak risk — completion and
  abandon both drop the future value).

### 5.4 Signal timing under suspension

Fallback signals are read at shell time; resolved-content signals
are read when the segment renders at completion time (§2.2's
read-at-reach, stretched further). Server code must treat signals
captured by a pending boundary as frozen between build and
completion, or accept that the streamed HTML shows the later value
while a future client mount starts from its own initial value. This
is a documentation contract for phase 2, not something the renderer
can enforce without snapshotting signal values into the future —
explicitly out of scope.

## 6. Runtime constraints (the load-bearing part)

Phase 2's executor choice is dictated by §1's single-threadedness:

- Pending computations **cannot be spawned onto a thread pool**:
  the erased future captures `Rc` signals/handlers, and `View` is
  not `Send`. Any design that moves rendering across threads first
  requires an `Arc`-based signal redesign — a perf-model change,
  out of scope here.
- Viable shapes, both single-threaded per request:
  1. **In-order blocking poll** — drive each boundary to completion
     at its encounter point (like `block_on` per boundary). Fallbacks
     still help paint order (fallback flushed first, segment later),
     siblings after a slow boundary wait. Simplest, no executor
     dependency; parallelism, if wanted, happens *inside* the
     caller's future.
  2. **Local interleaved loop** — while the sink is writable, poll
     all outstanding boundaries with a no-op/manual waker (or a small
     local executor crate), writing segments as they complete (F3).
     True out-of-order streaming; needs an executor decision and
     careful fairness so one ready boundary cannot starve the walk.
- Recommendation: phase 2 implements shape 1 behind the switch that
  shape 2 can later replace, since the wire format (§5.2) is
  identical either way. Driving futures *concurrently with socket
  writes* is the server crate's business; `lumen-view` should expose
  only the synchronous segment primitives (render fallback segment,
  render resolved segment for an id) plus the boundary variant, and
  stay dependency-free. Open decision D3 records where the executor
  lives.

## 7. Performance notes

- Costs that do **not** change: one `String` clone per dynamic
  binding (`get_untracked()`), escaping per text/attr run, whole-tree
  walk. Streaming is not an optimisation of the walk; `docs/perf-budget.md`
  budget #2 (SSR allocations) still applies to the `render_to_string`
  wrapper path.
- Costs that improve: peak memory O(document) → O(buffer + one open
  tag run); time-to-first-byte gated only by shell build + F0 flush,
  not by the slowest or largest subtree (phase 2: not by pending
  data at all).
- Costs that are added: per pending boundary only — placeholder tags,
  template tags, one short script call, one id. The fast path adds
  zero bytes. Flush syscalls are bounded by output size ÷ buffer
  capacity, never by node count.
- The 8 KiB default (D1) trades syscall rate against how much html
  sits in the buffer unsent; it is a server-tunable constant, not a
  per-node knob, and chunk-boundary invariance (§8) makes it safe to
  retune without output changes.

## 8. Equivalence invariants

1. **Byte identity (no pending boundary):** concatenated phase-1
   output, and concatenated phase-2 output when every boundary is
   ready at encounter, both equal `render_to_string(&view)` exactly.
2. **Chunk invariance:** output is identical for any buffer capacity
   (test with capacity 1 and with a huge one; capacity must never
   change bytes, only flush timing).
3. **DOM identity (pending boundary):** after its swap script runs,
   the document equals the fully-resolved tree rendered inline; the
   placeholder element itself is replaced, not emptied.
4. **No-JS identity:** with scripts disabled, the document equals
   the tree with each pending boundary replaced by its fallback.

## 9. Phasing and migration

One ticket per step (per `AGENTS.md`, including the one deliberate
exception: step 3 touches both renderers because the variant is
shared):

1. **Sync writer in `lumen-view`.** Refactor `render_into` onto the
   buffered-writer adaptor; `render_to_string` reimplemented on top;
   new streaming entry point. No `View` change, no `lumen-web`
   change, no new dependency. Existing snapshot tests unchanged and
   green.
2. **Server-shaped adapter (outside `lumen-view`).** First consumer
   (new server crate or example — ticket decision, D3) writes shell
   + F0, streams the tree, writes tail. Proves F0/F1/F4 against a
   real socket before any boundary exists.
3. **Boundary variant.** Add the variant, teach both renderers
   (§5.1–5.2), add the swap function to shells. WASM semantics per
   D4 land in the same ticket.
4. **Executor.** Shape 1 first (§6), shape 2 as a follow-up only if
   a bench or a real page shows in-order waiting matters.

Explicit non-goals: hydration of streamed boundaries (separate
roadmap item; the placeholder is the natural seam, nothing here
pre-commits to a hydration design), multi-threaded rendering,
compression awareness, streaming *into* `lumen-web` mount, and any
change to signal semantics.

## 10. Acceptance tests (for the implementation tickets)

Per `AGENTS.md`: tests in `crates/lumen-view/tests/<name>.rs`, one
file per ticket, run with `cargo test -p lumen-view`.

Phase 1:

- Concatenated output equals `render_to_string` for every existing
  fixture tree (escaping, void elements, edge-case tags, lists,
  conditional children, dynamic text/attrs changing between renders).
- Chunk invariance: identical bytes at buffer capacities 1, small,
  and oversized.
- Flush accounting with a counting fake writer: no flush inside a
  tag or per element; flush offered at buffer-full and at end;
  shell flush point (F0) observable before the tree is walked.
- Error propagation: a failing writer stops the walk, surfaces the
  error, and writes nothing further.

Phase 2:

- Ready boundary: output byte-identical to the same tree with the
  boundary manually replaced by its resolved view.
- Pending boundary: fallback placeholder appears before the resolved
  segment on the wire; segment + swap call follow; following
  siblings are not blocked behind the pending boundary.
- Out-of-order completion swaps the correct ids; nested boundaries;
  `Empty` fallback; two boundaries completing in one poll round.
- Failed boundary: error/empty segment, fallback replaced, siblings
  unaffected; abandoned (dropped) boundary writes no segment.
- No-JS fixture: document with scripts stripped equals the
  fallback-substituted tree (invariant 4).

## 11. Open decisions for the implementation tickets

| # | Decision | Lean |
|---|---|---|
| D1 | Buffer capacity default (8 KiB proposed) and whether it is a constant or a caller parameter | Constant in `lumen-view`, retunable per measurement |
| D2 | Erased future shape for pending computations: creation timing, error type, needs a `Future` bound but **no** `Send` bound (§6) | Closure producing a boxed `dyn Future` under `Rc`, mirroring `on_click` |
| D3 | Where async driving lives: new server crate vs. a module in `lumen-view`; sync writer must not gain async dependencies either way | Server-side crate owns executor + sink; `lumen-view` gains only the variant and sync segment rendering |
| D4 | WASM semantics for the boundary variant: which executor drives its future on wasm32, and what happens before first poll | Mount fallback immediately, swap on completion; driver TBD — must be decided before step 3 starts |
| D5 | CSP for swap scripts: per-page nonce parameter vs. external script | Nonce parameter on the renderer, shell-defined `lmSwap` function emitted once at F0 |
| D6 | Error view: field on the variant vs. caller convention; per-boundary timeout value/location | Field on the variant, optional; timeout owned by the server caller |

## 12. Summary

Streaming SSR for the current tree is two separable steps. First,
teach the existing depth-first walk to write into a buffered sink
with flush points F0/F1/F4 — no tree change, no dependency, output
byte-identical, peak memory bounded. Second, add one boundary
variant whose fallback is flushed immediately (F2) and whose
resolved segment is swapped in on completion (F3) via
template-plus-script, with a zero-cost fast path when data is already
ready. The single-threaded `Rc` signal model rules out thread-pool
rendering and shapes the executor choice, but neither phase requires
touching signals, the WASM renderer's update model, or any existing
public API.
