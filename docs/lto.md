# LTO and codegen-units (release / WASM)

Current workspace release profile (`Cargo.toml`): `opt-level = 3`,
`lto = "thin"`, `codegen-units = 1`, `panic = "abort"`. This note states
what those two settings do and how a change would be justified. It does
not change the profile.

## Thin vs. fat LTO

LTO (link-time optimisation) lets LLVM optimise across crate boundaries:
cross-crate inlining, dead-code and constant elimination over the whole
dependency graph instead of per crate.

| | Thin | Fat |
|---|---|---|
| Input to the optimiser | Summarised per-crate IR; cross-crate decisions from summaries | Full merged bitcode of all crates |
| Optimisation scope | Cross-crate, but with less information than fat | Full whole-program analysis |
| Link / codegen time | Substantially less than fat; parts run in parallel | Longest; largely serial, highest memory use |
| Typical code quality | Similar to fat in most cases; occasionally better on large graphs | Best achievable in principle, marginal gain over thin in practice |
| Incremental rebuilds | Cost paid at final link of the top-level crate | Same, but larger |

Disabling LTO entirely is the third option: fastest release link,
largest and slowest code, because cross-crate inlining and dead-code
elimination are lost.

## codegen-units

`codegen-units` is the maximum number of pieces a crate is split into
for parallel LLVM code generation (default 16 for non-incremental
release builds).

- `1`: one LLVM module per crate. More in-crate optimisation and
  inlining opportunities, potentially smaller/faster code; slower
  compile, less parallelism, more memory.
- Higher values: LLVM runs in parallel, builds are faster, but
  optimisation stops at unit boundaries, which can mean slightly
  larger/slower code.

## Expected effect for this repo (WASM)

Expectations to be verified by measurement, not facts:

- Thin LTO vs. no LTO: modest bundle reduction (low single-digit up to
  roughly ten percent on the raw WASM) plus small runtime gains;
  release link time increases, dependent crates are unaffected.
- Thin vs. fat: expected delta near noise to low single-digit percent
  in size, at a multiple of the link time. The crate graph here is
  small (six workspace crates plus the demo and wasm-bindgen), which
  favours thin; fat would only pay off with a much larger graph.
- `codegen-units = 1` vs. 16: small possible size/runtime gain, paid
  with slower clean builds. With LTO on, cross-crate optimisation
  already happens at link time, so the unit boundary matters less
  than without LTO.

## How to measure

Vary one setting at a time; keep toolchain, lockfile, machine and
flags otherwise identical. Suggested matrix: LTO off / thin / fat,
each with codegen-units 1 and 16, everything else unchanged.

1. Clean release build of the demo for `wasm32-unknown-unknown`;
   record wall-clock time. Repeat and take the median of 5 runs
   (clean builds, since LTO cost lands at link time; a warm
   incremental number hides it).
2. Record the raw `.wasm` size and its gzip size, per budget #4 in
   `docs/perf-budget.md` (raw Cargo artifact, before any
   wasm-bindgen JS glue — that is a separate value).
3. Optionally record a runtime figure from existing harnesses;
   size and build time are the primary signals for this choice.

Decision rule: keep thin + `codegen-units = 1` unless fat (or a
different unit count) shows a reproducible benefit clearly above
noise — as a guide, more than about 5 % on raw and gzip size —
that justifies its clean-build time. A change is adopted with
before/after numbers in the PR, per the regression rule in
`docs/perf-budget.md`.
