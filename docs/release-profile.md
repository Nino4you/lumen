# Release profile audit

Audit of `[profile.release]` in the workspace root (`Cargo.toml:22-26`):

```toml
[profile.release]
opt-level = 3
lto = "thin"
codegen-units = 1
panic = "abort"
```

No code or `Cargo.toml` change is proposed by this document. It records what
the four settings do, what they cost, what they mean in particular for the
`wasm32-unknown-unknown` build, and under what conditions the profile should
be revisited. Priority rule (`AGENTS.md:3`): **Performance > readability >
design**. This profile is consistent with that priority, at a deliberate
build-time cost.

## Verdict in one paragraph

**Keep the profile as-is for now.** `opt-level = 3` is the Rust release
default made explicit; Thin LTO, one codegen unit and `panic = "abort"` are
the three deliberate deviations from the defaults, and together they trade
clean-build time for runtime speed and binary size in both native (SSR demo
binary) and wasm builds. The real risks are not in these four lines but
around them: (a) no wasm size/time has been measured yet, so the budget in
`docs/perf-budget.md` (#4: demo raw `.wasm` <= 512 KiB, gzip <= 200 KiB) is
unverified; (b) `panic = "abort"` makes panic-based error recovery
impossible in release builds, so a panicking effect or handler kills the
whole app instead of one binding; (c) the workspace profile does not
propagate to downstream users of the published `lumen-*` crates. Switching
to fat LTO, `opt-level = "s"/"z"`, or `panic = "unwind"` without measurements
would violate the regression rule in `docs/perf-budget.md` (no measurement,
no approval). Section 8 lists the evaluated-but-deferred alternatives.

## 1. Current settings vs. Rust release defaults

| Setting | Here | Rust release default | Effect class |
|---|---|---|---|
| `opt-level` | `3` | `3` | Explicit default: no behaviour change today, documents intent |
| `lto` | `"thin"` | `false` (off) | Cross-crate LLVM optimisation at final link |
| `codegen-units` | `1` | `16` | One codegen unit per crate instead of up to 16 parallel ones |
| `panic` | `"abort"` | `"unwind"` | Panic terminates the process/traps instead of unwinding |

Not set here, so release defaults apply: `debug = false`,
`debug-assertions = false`, `overflow-checks = false`,
`incremental = false`, `strip = false/none`. These interact with the audit
below: overflow checks and `debug_assert!` are off in release regardless of
the four lines (e.g. duplicate keys in `lumen-view`'s `each` are a
debug-only panic and first-wins in release,
`crates/lumen-view/src/each.rs:268-273`), and `strip` is the largest
remaining unexamined size lever (Section 8).

All four settings are long-stable Cargo profile options; nothing here needs
nightly `-Z` flags, and nothing strains `rust-version = "1.74"`
(`Cargo.toml:17`). Build scripts and proc-macros are still built for the
host with the host's own settings and are not optimised by this profile.

## 2. Setting by setting

### 2.1 `opt-level = 3`

- **Effect.** Maximum LLVM optimisation passes: inlining, loop transforms,
  dead-code and dead-branch elimination, vectorisation where legal. This is
  the main reason a signal `set()` -> effect dispatch loop and SSR string
  building are fast, and it enables meaningful LTO (below).
- **Cost.** Longest compile time of any opt-level, highest compiler memory
  use, and typically a *larger* binary than `opt-level = "s"` (optimise for
  size) or `"z"` (optimise for size, more than s). Aggressive inlining can
  also hurt instruction-cache behaviour in pathological cases; for this
  codebase's hot paths (small closures, effect runners, string pushes) that
  risk is theoretical.
- **Wasm.** LLVM optimises to wasm instructions the same way; execution
  speed in the browser engine benefits, while the raw `.wasm` tends to be
  bigger than with `"s"/"z"`. Dead-code elimination still removes unused
  functions, so `opt-level = 3` is not automatically the biggest-wasm
  choice once LTO and one codegen unit are also on — the combination is
  what the `docs/perf-budget.md` #4 measurement must confirm.
- **Verdict.** Keep `3`. It is the default, matches the performance-first
  priority, and `"s"/"z"` should only be adopted if a measured wasm size
  overrun is traced to code size rather than to std/wasm-bindgen/runtime
  overhead — and then prefer per-package overrides (Section 8) over
  slowing the framework's own hot crates.

### 2.2 `lto = "thin"`

- **Effect.** LLVM link-time optimisation across crates in the final
  binary/cdylib link: cross-crate inlining, whole-program dead-code
  elimination, and specialisation of generics/monormorphisations across
  crate boundaries. For Lumen this matters exactly at its seams:
  `lumen-core` signal/effect code inlined into `lumen-view` rendering and
  `lumen-web` DOM binding, and unused `web-sys` surface (already feature-
  trimmed in `crates/lumen-web/Cargo.toml:16`) stripped in the wasm link.
- **Thin vs. fat.** ThinLTO stores summaries/bitcode per codegen unit and
  optimises in parallel; it captures most of fat LTO's gains at a fraction
  of the link time and memory. Fat LTO (`lto = true`) can occasionally win
  a few more percent but serialises much more work and needs far more RAM
  at the link step. With the current small workspace the difference is
  unlikely to justify fat LTO; with a growing dependency tree thin is the
  safer default.
- **Cost.** A slower, more memory-hungry final link; less incremental
  benefit (a one-line change can re-run LTO for the final artifact);
  optimised-away frames make native crash backtraces and profiling less
  literal. LTO only runs at the final artifact link — it does nothing for
  `cargo test` library builds beyond the test binary itself.
- **Wasm.** LTO happens on LLVM bitcode before wasm code generation;
  `wasm-bindgen` post-processing and any `wasm-opt` pass afterwards are
  separate steps with separate effects (see `docs/perf-budget.md:93-95`:
  raw cargo `.wasm` and the final JS+wasm bundle are different numbers and
  must not be conflated). Both `lumen-web` and the demo declare
  `crate-type = ["cdylib", "rlib"]` (`examples/demo/Cargo.toml:7-8`), so
  LTO applies when the demo wasm is linked, which is the artifact that
  budget #4 measures.
- **Verdict.** Keep `"thin"`. Revisit only with before/after measurements
  (Section 7); fat LTO is a measurement question, not a default upgrade.

### 2.3 `codegen-units = 1`

- **Effect.** Each crate is compiled as a single codegen unit instead of
  being split into up to 16 independent units. The compiler sees the whole
  crate at once: cross-module inlining within the crate, better constant
  propagation, and no duplicated generic instantiations across units.
  Combined with explicit ThinLTO it is partly redundant for intra-crate
  optimisation (ThinLTO already merges units), but it still removes the
  unit-boundary losses that summaries cannot fully recover.
- **Cost.** This is the most expensive line for build time: codegen for a
  crate becomes essentially serial instead of parallel across cores, and
  peak rustc memory rises. It hurts clean builds and CI most, and in
  release builds incremental compilation is already off, so there is no
  incremental-compile loss to worsen — but every clean release build pays
  full serial codegen for every crate, including large generated ones
  (`web-sys` bindings are the obvious future candidate).
- **Tradeoff in this repo.** The workspace is small (7 members, small
  crates), so the absolute cost is tolerable today and the optimisation
  benefit is real for the signal/effect hot paths. As crates grow, this is
  the first setting to re-examine. Cargo allows per-package ceilings
  (`[profile.release.package.<crate>] codegen-units = N`): raising the cap
  for one heavy dependency restores parallel codegen there without giving
  up `1` for Lumen's own crates. That requires a `Cargo.toml` ticket;
  it is intentionally not done here.
- **Interaction with LTO.** With `lto` unspecified, rustc disables even
  local ThinLTO when `codegen-units = 1`; here `lto = "thin"` is explicit,
  so cross-crate ThinLTO stays active. The combination is coherent, not
  contradictory, but it is also why build times stack: serial codegen
  *plus* an LTO link is the slowest reasonable release configuration.

### 2.4 `panic = "abort"`

- **Effect (native SSR/tests).** A panic runs the panic hook and then aborts
  the process: no unwinding, no catchable panic, and destructors of live
  objects on the stack are *not* run. The compiler also drops unwinding
  tables/landing pads and may optimise more aggressively because a panic
  can no longer "return" into calling code. Binary size shrinks; runtime
  speed is equal or slightly better, mainly via smaller code.
- **Test consequence.** `cargo test --release` uses this profile, so a
  panicking test aborts the whole test binary instead of being reported and
  skipped, and `#[should_panic]` / `std::panic::catch_unwind` cannot work
  in release-mode tests. The codebase already follows the required pattern:
  the single `#[should_panic]` test is gated on `cfg(debug_assertions)` with
  an explanatory comment (`crates/lumen-view/src/each.rs:268-273`). Any new
  should-panic or catch-unwind test must be debug-gated the same way, or
  `--release` test runs will abort. There is currently no `catch_unwind`
  anywhere in `crates/` or `examples/`.
- **Recovery consequence.** Because release cannot catch panics, there is
  no "isolate a panicking effect and keep the page alive" strategy in
  release builds: a user closure passed to `Effect::new`, a click handler,
  or an `unwrap()` inside the framework terminates the app. Reachable
  framework panics include `crates/lumen-web/src/lib.rs:25`
  (`web_sys::window().unwrap()`, `.document().unwrap()`) and `:65`
  (`create_element(...).unwrap()`). On the native SSR path that is a
  process abort (no partial output flush guarantees); in wasm it is a trap
  (Section 3). If effect-panic isolation becomes a requirement (see
  `docs/ROADMAP_100.md` #5), this setting is the thing that must change —
  for native at least — and a split profile (Section 8) is the mechanism.
  Until then, the design rule is: framework and handler code must not
  panic on user input; use `Result`/fallbacks at the boundaries.
- **Effect (wasm).** See Section 3: for the target and flags used here,
  abort is effectively the only available strategy, so this line mainly
  makes the native build match the wasm build instead of vice versa.

## 3. Wasm implications (target: `wasm32-unknown-unknown`)

Relevant facts: the demo and renderer are `cdylib`+`rlib` crates using
`wasm-bindgen` 0.2 / `web-sys` 0.3 (`examples/demo/Cargo.toml:13-15`,
`crates/lumen-web/Cargo.toml:15-17`); builds are
`cargo build -p lumen-demo --target wasm32-unknown-unknown --release`
(`README.md:41-42`). There are no wasm exception-handling flags anywhere in
the repo.

1. **Panic strategy is not really a choice on this target.** With the
   stable toolchain and no wasm-exceptions flags, Rust code for
   `wasm32-unknown-unknown` cannot unwind across wasm frames or across the
   JS boundary; a panic becomes an `unreachable` trap. The JS host sees a
   `RuntimeError` trap propagating out of the exported call (e.g. out of
   `#[wasm_bindgen(start)]` or out of an event closure in
   `crates/lumen-web/src/lib.rs:87-89`), code after it does not run, and no
   Rust destructors run. Setting `panic = "abort"` therefore costs nothing
   on wasm and avoids a native/wasm semantic mismatch where native SSR
   could catch panics that wasm never could. If wasm exception handling is
   adopted in a future toolchain/configuration change, this whole section
   must be re-audited.
2. **Size benefit on wasm is smaller than on native.** There are no native
   `.eh_frame`/personality tables to remove in wasm output. The remaining
   wins are real but second-order: no landing-pad code, and LLVM may assume
   the post-panic path is unreachable. The dominant wasm size components
   are likely std, `core::fmt` machinery retained by panic messages and
   formatting, wasm-bindgen/js-sys glue, and the framework code itself —
   which is why `strip`, `wasm-opt`, and keeping `web-sys` features minimal
   are probably larger size levers than the panic setting (Section 8).
3. **LTO + one codegen unit do help wasm size**, via the same cross-crate
   dead-code elimination as native: unused `web-sys` functions and unused
   framework components never reach the final `.wasm`. This is the
   mechanism that makes budget #4 (<= 512 KiB raw) plausible at all; it is
   not evidence that the budget is met.
4. **Build time is the wasm-specific cost.** A release wasm build compiles
   the large generated `web-sys`/`js-sys` bindings plus the workspace with
   serial codegen (1 unit) and then a ThinLTO link. Clean wasm builds in
   CI will be minutes-class as dependencies grow; that is the price of the
   current profile and should be tracked as a CI-time budget alongside the
   size budget, not discovered by surprise.
5. **Diagnostics are poor by default.** A wasm trap shows the JS engine's
   generic trap message, not a Rust backtrace, and release has no debuginfo
   (`debug = false` default). A `panic` hook that logs to `console.error`
   before aborting would be a code-level mitigation (not a profile change)
   if trap diagnostics become a support problem.

## 4. Scope limit: the profile does not travel with the crates

Cargo profiles are a property of the *building* workspace's final artifact.
If `lumen`, `lumen-core`, `lumen-view`, `lumen-web` etc. are published as
library crates, downstream consumers' own profiles govern their builds:
their `opt-level`, LTO, codegen-units and panic strategy apply, and this
file's settings have no effect on them. Consequences:

- This audit's performance/size claims apply to artifacts built from this
  workspace: the SSR demo binary, the demo wasm, internal release tests
  and any future benchmarks/benches in this repo.
- If Lumen is published, the README/docs should carry a short "recommended
  release profile" snippet for app authors (the four lines above) so that
  wasm app authors get the audited configuration instead of defaults.
  That is a docs ticket; not done here.
- A consumer building with `panic = "unwind"` links Lumen's generic code
  under unwind; nothing in this codebase currently relies on abort-only
  semantics (no `catch_unwind`, no abort-dependent code), so the library
  stays correct under either consumer setting. Abort-only
  *optimisations* (e.g. assuming a panic never returns) are compiler-level
  and remain valid per-crate.

## 5. Combined interactions

| Combination effect | Consequence |
|---|---|
| `opt-level 3` + `lto thin` + `codegen-units 1` | Maximum optimisation surface; slowest clean builds in the repo; the intended perf-first trade (`AGENTS.md:3`) |
| `panic abort` + LTO/codegen-units 1 | Smaller code (no landing pads) feeds LTO better dead-code elimination |
| `panic abort` + release tests | Panicking tests abort the harness; `#[should_panic]` must be debug-gated (existing pattern, `each.rs:268-273`) |
| Release defaults (`debug-assertions`, `overflow-checks` off) + `panic abort` | Programmer-error checks (duplicate keys, overflow) silently change meaning in release; documented per-feature, not a profile bug |
| Workspace profile + published crates | Settings apply only to this workspace's final artifacts (Section 4) |

## 6. Risks and failure modes

1. **Unrecoverable panics in handlers/effects (release).** A panicking user
   closure kills the whole app/page (native abort; wasm trap). Mitigation
   today: code discipline (no panics on user input), `unwrap()` only where
   the invariant is truly guaranteed. Structural fix requires
   `unwind` on native and/or a non-panic error channel — a design ticket,
   not a profile tweak.
2. **Release-test fragility.** New `#[should_panic]`/`catch_unwind` tests
   will abort `cargo test --release` unless debug-gated. CI must keep
   running debug tests as the invariant gate (`cargo test -p <crate>`,
   per `AGENTS.md` rule 4) and treat `--release` tests as perf-profile
   checks, not panic-semantics checks.
3. **Build-time growth.** Serial codegen + ThinLTO link scales with the
   largest dependency (`web-sys`). Symptom: CI minutes climbing with no
   code change. First remedy is a per-package `codegen-units` ceiling
   (Section 8), not lowering optimisation for Lumen's own crates.
4. **Debugging opacity.** Optimised-away frames, no debuginfo, no symbols
   stripped discussion yet: native crashes and wasm traps are hard to
   attribute. Acceptable for a demo-stage framework; revisit with
   `strip` + symbol uploads if the demo ships to users.
5. **Unmeasured wasm budget.** Budget #4 is aspirational and, per
   `docs/perf-budget.md:38-39` and `docs/wasm-build-check.md`, no release
   wasm artifact had been measured when those were written (the wasm build
   itself was failing at the time on an unrelated import). This audit does
   not change that status: **size and wasm-speed claims remain unverified
   until measured.**

## 7. Measurement gaps and how to close them (without editing `Cargo.toml`)

Cargo profiles can be overridden per-invocation via environment, which
makes a proper A/B matrix possible in a measurement ticket without touching
the profile:

```bash
# Baseline (current profile), native signal/SSR timings per docs/perf-budget.md
cargo test --release -p lumen-core -- --nocapture

# Variants: LTO off / fat, codegen-units 16, unwind, opt-level s
CARGO_PROFILE_RELEASE_LTO=false       cargo build --release
CARGO_PROFILE_RELEASE_LTO=fat         cargo build --release
CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 cargo build --release
CARGO_PROFILE_RELEASE_PANIC=unwind    cargo build --release
CARGO_PROFILE_RELEASE_OPT_LEVEL=s     cargo build --release

# Wasm size (budget #4), raw .wasm then gzip; final wasm-bindgen bundle separately
cargo build -p lumen-demo --target wasm32-unknown-unknown --release
wc -c target/wasm32-unknown-unknown/release/lumen_demo.wasm
gzip -c target/wasm32-unknown-unknown/release/lumen_demo.wasm | wc -c
```

Record per variant: clean-build wall time, native artifact size, signal
latency (perf-budget #1 method), raw/gzip wasm size. Apply the existing
rule: > 20% regression vs. baseline blocks; no measurement, no change.
Note `CARGO_PROFILE_RELEASE_PANIC=unwind` variants only make sense for the
native target — see Section 3.1 for wasm.

## 8. Recommendation

1. **Keep all four settings unchanged.** They are coherent, stable, and
   match the performance-first priority; the deviations from Rust defaults
   (thin LTO, 1 codegen unit, abort) are exactly the ones a small,
   perf-first wasm framework should make, and their costs (build time,
   unrecoverable panics) are understood and currently acceptable.
2. **Measure before tuning.** First close the measurement gap: green
   release wasm build, then the Section 7 matrix once, with results filed
   against `docs/perf-budget.md` budgets #1 and #4. Only a measured
   overrun justifies touching the profile.
3. **Evaluate next, in order, as separate measured tickets** (each needs a
   `Cargo.toml`/config ticket; none is done here):
   a. `strip = "symbols"` in `[profile.release]` — likely the cheapest
      native/wasm size win; check interaction with wasm name section and
      with `wasm-bindgen` output before adopting.
   b. `wasm-opt` / `wasm-bindgen` optimisation flags in the wasm pipeline —
      typically a larger wasm-size lever than any profile line; keep raw
      `.wasm` and final bundle numbers separate.
   c. Per-package `[profile.release.package.web-sys]` (and future large
      deps) `codegen-units` ceiling and/or `opt-level = "s"` — only if CI
      build time becomes the binding constraint.
   d. Fat LTO — only if the Section 7 matrix shows a > 20%-class runtime
      or size win that thin misses, accepting the link-time/memory cost.
   e. A split profile (`[profile.release-wasm]` inheriting release, built
      with `--profile`) — only if native SSR ever needs `panic = "unwind"`
      for effect-panic isolation while wasm stays abort; today there is no
      such requirement and one shared profile is simpler.
4. **Document for downstream users** (future docs ticket): recommended
   consumer release-profile snippet, per Section 4.
5. **Revisit triggers.** Re-audit this file when any of these becomes true:
   release wasm size exceeds budget #4 on a measurement; clean CI build
   time is dominated by serial codegen/LTO; effect-panic isolation is
   designed (`docs/ROADMAP_100.md` #5); wasm exception handling is adopted;
   or the workspace publishes crates.

## Appendix: sources checked for this audit

- `Cargo.toml:22-26` (profile), `:13-17` (workspace package, MSRV 1.74)
- `AGENTS.md:3` (priorities), `:11-15` (parallel/test rules) — this ticket
  touches exactly one docs file and changes no code/`Cargo.toml`
- `docs/perf-budget.md:16-25, 38-39, 84-95` (budgets, wasm measurement)
- `docs/wasm-build-check.md` (last recorded wasm build state: failure on an
  unrelated `lumen-web` import, no artifact)
- `crates/lumen-web/src/lib.rs:25, 65, 87-89` (reachable panics, handler closure)
- `crates/lumen-view/src/each.rs:268-273` (debug-only duplicate-key panic test)
- `examples/demo/Cargo.toml`, `crates/lumen-web/Cargo.toml` (cdylib/rlib,
  wasm-bindgen/web-sys features)
- No `catch_unwind` and no other `should_panic` tests exist in
  `crates/`/`examples/` (searched); no code was executed or measured for
  this audit — it is a static audit, and all runtime/size statements above
  are mechanism claims to be confirmed by the Section 7 measurements.
