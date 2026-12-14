# Error boundaries given `panic = "abort"` in release WASM

- Status: design only. Nothing in this document is implemented, and this
  document contains no code. As of this writing there is no error-boundary
  type, `View` variant, handler hook, or mount error return anywhere in
  `crates/` (searched): `mount` is infallible, `View` (`crates/lumen-view/
  src/lib.rs:57-67`) has no boundary case, and components are plain
  functions returning `View`.
- Inputs: `AGENTS.md` (priorities **Performance > Readability > Design**;
  existing public API must not be renamed or removed), `docs/effect-panic.md`
  (panic behaviour in `Effect`/`Computed`), `docs/wasm-errors.md` (DOM
  `Result` handling in `lumen-web`), `docs/release-profile.md` (release
  profile; WASM target limits), `docs/scope-design.md` (effect ownership;
  `Mount` today is one flat list), and `docs/wasm-events.md` (listener
  lifetime). Line references are to the files as read for this document.

## TL;DR verdict

A React-style error boundary — catch a panic thrown while rendering a
subtree, dispose that subtree, render a fallback, keep the rest of the
page alive — **cannot exist in the release WASM build**, and this document
does not pretend otherwise. In that build every panic traps the WASM
module: no unwinding, no destructors, no `catch_unwind`, no cleanup, and
the Rust state of that module instance must be treated as poisoned
afterwards (§1, §5).

What *can* be built, honestly named, is a stack of three different
mechanisms that are often conflated under the word "boundary":

| Layer | Mechanism | Works in release WASM? | Catches panics? |
|---|---|---|---|
| A. Host boundary | Page/JS loader outside the module: static fallback markup, error reporting, discard instance, fresh instance | Yes — the only layer that survives a trap | Observes a trap at coarse granularity; does not recover the instance |
| B. Mount boundary | `Result` propagation through `build`/`mount`, detached build, dispose partial work on the ordinary `Err` return path | Yes, for errors returned as values | No — `Err` path only |
| C. Error-as-state boundary | Fallible app operations modelled as `Result` values in signals; the view renders fallback for the `Err` case through the normal reactive path | Yes — the only in-app "fallback UI" mechanism that works under abort | No — only failures the app channelled into a value instead of a panic |
| D. Panic isolation | RAII guards + per-computation catch, quarantine, resume first payload (proposal in `docs/effect-panic.md` §5.1–5.3) | No | Only in `panic = "unwind"` builds (debug/native/downstream), never on the current WASM target |

The design consequence is blunt: **in release WASM, an error boundary is
mostly a discipline for never panicking on survivable failures** (return
`Err`, store `Err` in a signal, validate before recursing into `Effect`),
plus a host-owned fallback for the failures that still trap. Any document,
demo, or API name that implies layer D behaviour in release WASM would be
false advertising. Layer D remains worth building for debug/native, but
as a diagnostic safety net — not as the user-facing recovery story.

## 1. The hard constraint

Three independent facts stack; each alone would be enough to rule out
panic-catching boundaries in release WASM:

1. **Workspace release profile sets abort.** `Cargo.toml:22-26` sets
   `panic = "abort"` (with `opt-level = 3`, `lto = "thin"`,
   `codegen-units = 1`). Under abort there is no unwinding: no guards run,
   no `catch_unwind` exists, no `Drop` impls run on the way out
   (`docs/effect-panic.md` §2.9, §5.5; `docs/release-profile.md` §2.4).
2. **The WASM target cannot unwind today anyway.** On stable
   `wasm32-unknown-unknown` with no WASM exception-handling flags, Rust
   panics become `unreachable` traps that the JS host sees as a generic
   trap/`RuntimeError`, not a Rust payload; destructors do not run
   (`docs/release-profile.md` §3.1). So even hypothetical
   `panic = "unwind"` for the WASM artifact would not, on the current
   toolchain/target, buy catchable panics across WASM frames or the JS
   boundary. The `cfg(panic = "unwind")` gate proposed in
   `docs/effect-panic.md` §5.5 must therefore not be read as "available on
   WASM if the profile changes"; target support must be re-verified before
   anyone claims otherwise. If WASM exception handling is ever adopted,
   `docs/release-profile.md` §3 requires a full re-audit.
3. **Even the JS host cannot resume the instance.** A trap unwinds the
   WASM stack to the JS boundary, but everything the panic skipped —
   `TRACKER` pop, `running` reset, `BATCH_DEPTH` decrement, `RefCell`
   borrow releases in `run_registered` and friends (state machine in
   `docs/effect-panic.md` §2.1–2.8) — stays skipped in the module's
   memory. The host page itself generally survives an uncaught trap
   reported from a listener, but the *module instance* does not: it must
   be treated as dead and discarded, not disposed, retried, or rendered
   into. (Whether a given trap surfaces to host code depends on the entry
   point — a loader awaiting start-up vs. a browser-dispatched listener —
   and is **unverified in this repo**: there is no browser trap test; see
   §8. The safe design assumption is "host may observe and report; host
   cannot continue this instance".)

Profile/target matrix for every claim below:

| Build | Panic behaviour | Panic boundary possible? |
|---|---|---|
| Debug/native tests (default unwind) | Unwinds; catchable; guards can run | Yes — layer D design applies (`docs/effect-panic.md` §5) |
| Release/native SSR binary (`panic = "abort"`) | Process aborts; destructors do not run | No |
| Release WASM (`wasm32-unknown-unknown`, abort) | Module traps; instance poisoned | No — layers A/B/C only |
| Downstream consumer's own profile | Consumer's `panic` strategy governs; workspace profile does not travel (`docs/release-profile.md` §4) | Whatever the consumer's native target allows; WASM still no |

## 2. Where failures actually occur in Lumen today

"Render" in Lumen is not one moment. Failures by phase, and what a
boundary could even attach to:

| Phase | What runs | Realistic failures today | Boundary attachment point |
|---|---|---|---|
| App construction | User component functions build a `View` eagerly, before `mount` ever sees the tree; `Computed::new` first call; user-created effects | `unwrap` on parse/index, clone panic, overflow (debug) | None inside the framework: the panic happens before any renderer code runs. Prevention (§4, layer E) plus host fallback (layer A) only |
| Mount/build (`lumen-web`, WASM only, `crates/lumen-web/src/lib.rs:24-99`) | DOM creation, static/bound attributes, one `Effect` per `View::Dynamic` (`:52`) and bound attribute (`:75`) | `window()`/`document()`/`create_element` unwraps (`:25`, `:65`); swallowed `let _ =` on append/set-attribute/add-listener (`:29`, `:69`, `:72`, `:78`, `:88`, `:93`) — audit in `docs/wasm-errors.md` §1 | Layer B: reachable `Err` values from web-sys calls, *once* unwraps/swallows are replaced (prerequisite, §9 item 1) |
| Reactive re-runs | Effect/computed bodies via `run_registered` (`crates/lumen-core/src/lib.rs:45-54`) on `set`/`batch` flush | User body panics; `Signal::get` clone panics after subscribing (`:106-114`); downstream panic crossing innocent computations | Release WASM: none (trap). Unwind builds: layer D. Release-safe substitute: layer C (body returns `Err` value instead of panicking) |
| Event handlers | Click closures wrapping user handlers (`lumen-web:84-90`; one handler slot, no event argument — `docs/wasm-events.md` §1) | User handler panics/`unwrap`s on input; handler escapes as forgotten closure | Release WASM: none in-module. Handler must be total and write failures into an error signal (layer C); host observes trap (layer A) |
| SSR/native render | `render_to_string` walks the same `View`, reading signals untracked (`lumen-view:195-235`); native `mount` discards the string | No effect/computed bodies run here except at creation; residual panic source is a panicking clone while reading a value untracked | A native server *could* isolate per request under an unwind profile, but the API is infallible (`String` return) today; out of scope here except parity: SSR must never be cited as evidence WASM recovers |

Two structural facts limit every layer below:

- **No runtime subtree lifecycle exists.** `Mount` is one flat
  `Vec<Effect>` for the whole tree (`lumen-web:19-21`); there is no
  per-subtree disposal, and conditional/list children are built once at
  mount (`docs/scope-design.md` §1, §5.4). A boundary that *swaps* a
  failed subtree for a fallback subtree at runtime therefore has no
  ownership mechanism to build on yet. Per-subtree scopes are future work
  in that document, not a shipped prerequisite.
- **Bindings are string-typed.** `View::Dynamic` and bound attributes
  carry `Signal<String>` only (`lumen-view:28-31`, `:64`). A
  `Computed` producing a `Result` cannot bind directly; today's only
  shape is an app-level mirror (as in `examples/demo/src/lib.rs:19-26`)
  that converts a value into a display string. Layer C must be honest
  about that starting point.

## 3. Terminology rule

To keep the honest limits enforceable in reviews:

- Reserve "**error boundary**" for layers A–C: boundaries that consume
  `Err` values or host-observed traps. They render fallbacks for failures
  that arrive as data.
- Call layer D "**panic isolation**", never "error boundary" without the
  qualifier "unwind builds only". A boundary demo that works in
  `cargo test` (debug, unwind) and traps in release WASM is the central
  failure mode this document exists to prevent.
- A layer-C boundary "catches" only the errors the app chose to model as
  values. A panic inside the code that was supposed to produce the `Err`
  still traps. There is no partial credit.

## 4. Proposed layers

### Layer A — Host boundary (outermost; the only trap survivor)

The host page/loader owns everything that must survive a trap, because
nothing inside the module runs after one:

- **Pre-rendered fallback markup in the host HTML**, visible before WASM
  loads and left in place (or restored by host JS) if start-up fails.
  Fallback rendered *by the module* does not count: the code that would
  render it belongs to the dead instance.
- **Loader-level observation**: the JS that instantiates/starts the
  module and reports failures (console/network reporting, user-visible
  message, reload affordance). Exact surfacing (rejected initialisation
  vs. reported uncaught listener error) depends on entry point and
  browser; it must be verified in a real browser per §8, never asserted
  from native tests.
- **Discard, don't reuse**: after a trap the host discards the instance
  and container contents; recovery means a *fresh* instance remounted
  from state the host/server still holds. The framework cannot snapshot
  app state for this: signals are opaque `Rc` values with no enumeration
  API, so "restore previous UI state" is an app-level serialisation
  decision (host-held snapshot or server re-render), not a boundary
  feature. Unsaved in-module state is lost. Stated plainly, every host
  fallback demo must say which of those two the app does.
- **Listener caveat**: today click closures are `forget()`en
  (`lumen-web:89`, `docs/wasm-events.md` §2), so dropping a `Mount` does
  not unregister them and a "remount after trap" story is not clean
  until that lifecycle ticket lands. Layer A verification must therefore
  use a fresh page/instance and must not claim listener teardown.

### Layer B — Mount boundary (framework `Err` channel)

Prerequisite and scope are already specified in `docs/wasm-errors.md`
§3; this document only fixes the boundary semantics:

- `mount`/`build` propagate DOM failures as `Err` with operation and
  name context; the container stays untouched on build failure because
  the tree is built detached and appended once, after success
  (phase 2 of that proposal). On the ordinary `Err` return path,
  destructors *do* run, so partially built effects dispose via the
  existing drop path — cleanup the abort path never gets.
- Atomicity claim, scoped precisely: atomic with respect to returned
  errors. A panic during build (realistically a clone panic in an
  initial binding effect, `signal.get()` at `lumen-core:113`) still
  traps; detached building then only guarantees the container was not
  yet touched — the instance is still dead and layer A owns recovery.
- This layer covers framework DOM failures (invalid tag is the realistic
  one). It covers no user-body panic, at mount or later.

### Layer C — Error-as-state boundary (the release-WASM fallback UI)

- **Contract**: fallible work that can fail on data (parsing, lookup,
  validation, conversion) returns a `Result` **value** stored in a
  signal/computed. The boundary is ordinary reactive rendering of that
  value: `Ok` renders primary content, `Err` renders fallback content.
  Transitions both ways are normal effect runs — no catch, no replay, no
  special runtime state. Panics are excluded by construction: the
  producing code must be total (checked operations, no `unwrap` on the
  failing input), because the moment it panics it has left layer C for
  layer A.
- **Granularity today**: one dynamic text/attribute binding (the only
  reactive leaves that exist), via an app-level mirror from the
  `Result`-carrying signal/computed to the string the binding displays.
  A framework-level boundary *node* that swaps whole subtrees is a
  larger feature gated on runtime subtree lifecycle (per-subtree scopes
  and disposal, `docs/scope-design.md` §5.4) plus SSR parity; it is a
  separate design decision (§7), not assumed by this stack.
- **Fallback requirements**: the fallback must not read the failing
  computation, must itself be total, and should be static/simple. A
  fallback that recomputes the failing value through another path
  reintroduces the trap it was meant to avoid.
- **Cost**: on the `Ok` path this is whatever the app already pays to
  carry a `Result` in its signals; the boundary adds no per-effect
  wrapper, no catch, and no allocation in the framework hot path
  (perf-budget discipline, `AGENTS.md` rule: Performance first). Error
  text is only materialised on the `Err` branch the app chooses to
  render.

### Layer D — Panic isolation (unwind builds only)

As proposed in `docs/effect-panic.md` §5.1–5.3 and §5.6: RAII guards
restore tracker/running/batch bookkeeping during unwinding;
per-computation catching in the fan-out loops continues siblings,
quarantines the panicking computation, and resumes the first payload;
construction failures unregister instead of zombifying. Only the optional
phase 2 there (storing an error per computation for a renderer fallback)
would turn this into a visual boundary — and only where unwinding exists.
Under `panic = "abort"` the guards compile but never run on a panic
(`docs/effect-panic.md` §5.5); in release WASM layer D is absent, full
stop. Its value is real but different: debug/tests and downstream unwind
consumers get a consistent reactor and visible panics instead of silent
thread-wide corruption (risks R1–R6 there). It must be documented and
tested as such, with the divergence risk named: **behaviour proven only
under layer D is not proven for release WASM** (§8 requires the same
scenarios through layers A–C).

### Layer E (cross-cutting) — Totality discipline

Under abort, prevention is not a soft guideline; it is the boundary
mechanism for everything layers A–C cannot reach (construction,
handlers, computed bodies):

- Framework code: no reachable panic on user input — the `unwrap` sites
  (`lumen-web:25`, `:65`) and swallowed-`Result` sites are the known
  list (`docs/wasm-errors.md` §1); new DOM/event surface must return or
  explicitly store `Err`.
- Handler/computed/effect bodies in app code: parse and validate into
  `Result`/error signals (layer C); checked arithmetic and indexing;
  treat `Signal::update` closures per the contract decision in
  `docs/effect-panic.md` §5.4 (partial mutation is kept, no rollback).
- Diagnostics are the one legal post-panic action inside the module: a
  panic hook that logs before trapping improves attribution (release
  WASM traps otherwise surface as generic engine messages,
  `docs/release-profile.md` §3.5). Logging is observation, not recovery,
  and enabling console facilities is its own dependency ticket
  (`docs/wasm-errors.md` §3.3).

## 5. Honest limits (non-negotiable claims)

1. **No catch after a panic, same instance, release WASM.** No fallback
   rendering, sibling continuation, or cleanup runs after the trap.
2. **No destructors on the abort path.** `Effect`/`Mount` drop-disposal,
   listener removal, and DOM detachment do not happen; already-applied
   DOM writes, signal writes, and partial subscriptions stay as they
   were (`docs/effect-panic.md` §2.3–2.4). There is no rollback, in any
   layer, for arbitrary side effects.
3. **Instance presumed poisoned.** Borrow flags, tracker stack,
   `running` flags, and batch depth are left mid-operation (§1.3); the
   design rule is discard-and-fresh-instance. Calling back into a trapped
   instance to "dispose" or "retry" is not a supported recovery path.
4. **No structured error reaches a boundary from a trap.** Hosts get at
   most a generic trap/`RuntimeError` and whatever the panic hook logged;
   no Rust payload, no reliable backtrace in release. Fallback *content*
   per error kind is only possible on layers B/C, where the error is a
   value.
5. **Construction-time code is outside every in-module boundary.**
   Component functions run before `mount`; a panic there has no subtree
   to fall back from inside the module (layer A/E only).
6. **Layer C catches only modelled errors.** Unmodelled failure in the
   producing code still traps; modelled errors a user forgets to model
   still trap. Coverage is a code-review property, not a runtime one.
7. **No subtree swap yet.** Flat `Mount` ownership and once-at-mount
   conditional building mean there is no supported "replace this subtree
   with fallback, keep siblings" operation today, in any profile.
8. **State does not survive a trap unless the app externalises it.**
   Signals/computeds live in the dead instance; host recovery is fresh
   state or host/server-held snapshot. The framework offers no snapshot
   mechanism to promise.
9. **Listener teardown is not yet real.** Forgotten closures survive
   `Mount` drop (`docs/wasm-events.md` §2); remount-after-error semantics
   stay caveated until that ticket lands, and the demo's
   forget-the-`Mount` scaffold (`examples/demo/src/lib.rs:42`) is not a
   recovery pattern to copy.
10. **Unverified in a browser today.** The recorded WASM build check
    (`docs/wasm-build-check.md`, dated) failed before producing an
    artifact, and no trap/host-fallback behaviour has been exercised in a
    browser in this repo. Every host-visible claim in layer A is a
    hypothesis to verify per §8, not a result.
11. **Downstream profiles differ.** Published-crate consumers get their
    own panic strategy (`docs/release-profile.md` §4); docs must state
    recommended profiles instead of assuming this workspace's.

## 6. Alternatives considered

| Alternative | Verdict |
|---|---|
| React-style boundary catching panics per subtree in release WASM | Rejected: impossible under abort + no WASM unwinding (§1). This is the variant users will ask for by name; the answer must be layers A–C. |
| Switch workspace release to `panic = "unwind"` | Does not enable WASM boundaries on the current target (§1.2); native-only benefit at binary-size cost, needs measurement per `docs/release-profile.md` §7. A split native-unwind profile is conceivable for SSR servers (that document §8) — separate measured ticket, and it still leaves WASM at layers A–C. |
| Isolate risky subtrees in separate WASM instances / workers / iframes | True trap isolation in principle, rejected for v1: signals are instance-local `Rc` state with no sharing, workers have no DOM, and iframe state/DOM bridging dwarfs the framework. Revisit only for genuinely untrusted plugins, as host architecture, not as a Lumen boundary. |
| Log-and-continue inside the same instance after a panic | Rejected: after a trap nothing runs; "continue" in unwind builds without quarantine re-panics per change (`docs/effect-panic.md` §5.2). |
| Retry the failed computation/subtree | Rejected even under unwind (quarantine is the recommendation there); under abort there is nothing to retry with. Recovery is fresh instance (layer A) or `Err`→`Ok` state transition (layer C). |
| JS try/catch around each dispatch | No per-effect JS dispatch seam exists for the host to wrap; listeners are browser-dispatched. Host wrapping is necessarily coarse (start-up/whole app), which is layer A as designed. |
| Transactional rollback of effects/DOM on failure | Rejected: arbitrary side effects cannot be undone (`docs/effect-panic.md` §2.3); layer B's detached build is the limited, honest form (nothing attaches before success). |

## 7. Open decisions for maintainers

1. **Naming/sign-off on §3**: adopt "error boundary = layers A–C,
   panic isolation = layer D (unwind only)" in all docs/demos, so no
   future ticket quietly promises release-WASM panic recovery.
2. **Mount `Err` API**: the signature decision already open in
   `docs/wasm-errors.md` §3.1 (direct change vs. temporary wrapper).
   Layer B depends on it.
3. **Boundary node vs. pattern**: is layer C permanently an app-level
   pattern (mirror signal + conditional static fallback), or does it
   graduate to a framework `View` boundary node once per-subtree scopes
   exist? The node additionally owes: disposal/replacement semantics for
   the swapped subtree's effects and listeners, SSR parity
   (`render_to_string` is infallible today), and behaviour under
   `View` remount. Do not approve the node before the lifecycle exists.
4. **Host contract**: static fallback markup vs. loader-reported error
   vs. automatic fresh-instance remount — and who owns state restoration
   (§4 layer A). Automatic remount must not be promised while listeners
   are forgotten (§5.9).
5. **Release profile**: keep abort everywhere (current recommendation in
   `docs/release-profile.md` §8), or split a native unwind profile for
   SSR servers that want layer D? Measurement-gated, own ticket; WASM
   unaffected either way.
6. **Diagnostics**: panic-hook logging to the console (needs the console
   feature decision in `docs/wasm-errors.md` §3.3) — observation only,
   explicitly not recovery.

## 8. Verification plan for the implementing tickets

No behaviour in layers A–D is implemented by this document; the following
is the acceptance bar any implementation must meet before docs may claim
it. Native tests cannot observe WASM traps or listener teardown
(`docs/wasm-errors.md` §3.5, `docs/wasm-events.md` §7), so:

- **Layer D (unwind)**: debug-gated scenario tests exactly as specified
  in `docs/effect-panic.md` §6 (whole file unwind-gated; release test
  runs abort — `docs/release-profile.md` §2.4). Passing these proves
  nothing about release WASM and must be labelled so.
- **Layers B/C (native)**: mount returns `Ok` on the native path with
  unchanged SSR output; error-variant formatting/copying unit-tested
  with constructed values; an error-as-state scenario transitions
  fallback ↔ primary in both directions through normal signal updates.
- **Release WASM (browser, manual or harness — new harness is its own
  ticket/dependency decision)**: (i) invalid tag at mount → host fallback
  visible, container untouched, error reported with context, page JS
  alive; (ii) deliberate panic in an effect/handler → trap observed,
  instance discarded, fresh instance renders the host fallback story —
  recorded as *trap + host fallback*, never as in-module recovery;
  (iii) error-as-state fallback swaps both ways with siblings updating
  normally; (iv) green release WASM build artifact recorded with size
  (`docs/wasm-build-check.md` gate), closing the §5.10 gap for the
  scenarios actually run. Unrun scenarios stay listed as unverified.

## 9. Recommended sequencing (one file per ticket, per `AGENTS.md`)

1. `docs/wasm-errors.md` decisions → layer B: `Result` mount/build with
   detached atomic append (`crates/lumen-web`), callers updated in the
   integration ticket.
2. `docs/wasm-events.md` lifecycle: owned listeners in `Mount` —
   prerequisite for any honest remount-after-error claim (layer A).
3. `docs/effect-panic.md` layers 1–2: guards + unwind-only isolation in
   `lumen-core`, documented as debug/native diagnostics, with release
   WASM explicitly excluded.
4. Layer C pattern: documented app-level error-as-state example +
   host-shell fallback in the demo entry (static fallback, visible
   failure instead of the current silent lookup chain,
   `examples/demo/src/lib.rs:38-45`); framework boundary node only via
   decision §7.3 after subtree lifecycle lands.
5. Browser verification ticket (§8) before any layer-A claim is upgraded
   from hypothesis to result in user-facing docs.

## Appendix: evidence index

| Claim | Source |
|---|---|
| Release `panic = "abort"`; test consequence | `Cargo.toml:22-26`; `docs/release-profile.md` §2.4 |
| No unwinding/catch on stable WASM; re-audit trigger | `docs/release-profile.md` §3.1, §8 item 5 |
| Unwind-only isolation design; guards inert under abort | `docs/effect-panic.md` §2.9, §5.1-5.3, §5.5-5.6 |
| Corruption/partial-effect detail skipped by a panic | `docs/effect-panic.md` §2.1-2.8 (`run_registered` at `crates/lumen-core/src/lib.rs:45-54`) |
| DOM `unwrap`/swallow inventory; mount `Result` proposal | `docs/wasm-errors.md` §1, §3; sites in `crates/lumen-web/src/lib.rs:24-99` |
| Flat `Mount`, no subtree disposal; scopes are future work | `docs/scope-design.md` §1, §5; `lumen-web:19-21` |
| Forgotten listeners survive `Mount` drop | `docs/wasm-events.md` §1-2; `crates/lumen-web/src/lib.rs:84-90` |
| String-only reactive bindings; infallible SSR walk | `crates/lumen-view/src/lib.rs:25-67`, `:195-235` |
| Silent host lookup chain; forgotten mount scaffold | `examples/demo/src/lib.rs:12-45` |
| No browser trap verification; dated build failure | `docs/wasm-build-check.md` (whole file) |
| Downstream profile does not travel | `docs/release-profile.md` §4 |

No code was changed for this document, and no test suite was run for it:
it touches exactly one docs file and affects no crate.
