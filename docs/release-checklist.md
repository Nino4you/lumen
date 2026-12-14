# 0.1 Release Checklist

Gate for the first `0.1.0` release of Lumen (`Cargo.toml`:
`[workspace.package] version = "0.1.0"`, MSRV `rust-version = "1.74"`,
edition 2021). Priorities still apply: Performance > Lesbarkeit > Design
(`AGENTS.md`, Material 3 seed `#4F5BD5`). Budgets are defined in
`docs/perf-budget.md`; this checklist measures against them, it does not
raise them — a budget change is a separate, reviewed edit to that file
with before/after values.

All commands run from the repo root (`/root/projects/lumen`). Record the
exact commit, date, machine, and `rustc --version` / `cargo --version`
in the sign-off table at the end. A step that was skipped is **not**
passed. No measurement, no claim of compliance (`docs/perf-budget.md`).

## 0. Preparation

- [ ] Release commit frozen; no unrelated changes afterwards (any fix
      after this point re-runs sections 1–5 on the new commit).
- [ ] `version = "0.1.0"` confirmed in `[workspace.package]` and every
      crate/example inherits it (`version.workspace = true`); no crate
      pins its own divergent version.
- [ ] Toolchain present: `rustfmt`, `clippy`, and (for section 4)
      `rustup target list --installed` shows `wasm32-unknown-unknown`
      (install if missing: `rustup target add wasm32-unknown-unknown` —
      a build failing with exit 101 "can't find crate for std" is a
      missing target, not a code failure).

## 1. Format

Canonical sequence and expectations: `docs/ci-local.md` step 1,
`docs/formatting.md`.

```bash
cargo fmt --all -- --check
```

- [ ] Exit `0`, no output (no diffs). Exit `1` with a diff per site is a
      fail. Fix with `cargo fmt --all` (without `--check`) in its own
      commit before the freeze — not as a side effect of another change.

## 2. Clippy

`docs/ci-local.md` step 2, `docs/linting.md`.

```bash
cargo clippy --workspace --all-targets
# Supplementary: also lint the wasm32 cfg paths the native run cannot see
cargo clippy --workspace --target wasm32-unknown-unknown
```

- [ ] Exit `0`, `Finished`, no compile errors (exit `101` = incomplete
      run, release blocked).
- [ ] 0 warnings for the release. The workspace sets clippy `all = "warn"`
      (warnings do not fail the command), so check the output text, not
      only the exit code; a cached run printing only `Finished` proves
      nothing — re-run on a fresh build if in doubt. Any warning kept
      needs an explicit waiver in the sign-off table.

## 3. Tests

`AGENTS.md` rule 4; `docs/ci-local.md` step 3.

```bash
cargo test --workspace
cargo test -p lumen-core   # signal invariants, also part of the workspace run
```

- [ ] Exit `0`; every binary reports `test result: ok. ... 0 failed`,
      including doc-tests. Failures are reported honestly with counts,
      never dropped from the record.
- [ ] Sanity: `cargo run -p lumen-demo` prints the complete HTML page
      (exit `0`), as in `README.md`.

## 4. WASM build

`README.md`, `docs/ci-local.md` step 4, `docs/wasm-build-check.md`.

```bash
cargo build -p lumen-demo --target wasm32-unknown-unknown --release
```

- [ ] Exit `0`, `Finished release`. Artifact of record is the cdylib
      `target/wasm32-unknown-unknown/release/lumen_demo.wasm`
      (underscore) — not the sibling `lumen-demo.wasm` binary.
- [ ] Target was installed before building; a skipped build blocks the
      bundle measurement in section 5 and must be recorded as skipped.

## 5. Budgets (`docs/perf-budget.md`)

General rules for all values (`perf-budget.md`, "Regressionsregel"):

- [ ] `--release` only (workspace profile: `opt-level = 3`, Thin-LTO);
      debug values are invalid. Time values: median of 5 runs, same
      machine as the baseline.
- [ ] **> 20 % over baseline blocks the release**, for every metric —
      even when the absolute budget is still met.
- [ ] Budgets are not raised inside the release change; an increase is
      its own visible edit to `docs/perf-budget.md` with before/after
      measurements and a reason.
- [ ] Record before/after table (metric, previous, release value,
      machine/mode) for anything touched in `lumen-core`, `lumen-view`,
      `lumen-material`, `lumen-web`/demo WASM. Signal latency (#1,
      <= 1 us per `set()`) and SSR allocations (#2) keep their
      deterministic invariants green via section 3; full latency/SSR
      numbers only where a harness exists — no harness, no claim.

### 5.1 CSS size — budget #3 (hard cap)

Reference, in this order: `MATERIAL_CSS` +
`LIGHT.to_css_vars(":root")` + `DARK.to_css_vars(".dark")` from
`lumen-material`. Measure the concatenated reference (gzip of the parts
is not additive), e.g. via a small test/example emitting exactly that
concatenation, then:

```bash
<programm> | wc -c
<programm> | gzip -c | wc -c
cargo run --release -p lumen-demo | wc -c   # whole page: orientation only
```

- [ ] Raw `<= 6'144` bytes **and** gzip `<= 1'536` bytes. Hard cap:
      exceeding either blocks the release.
- [ ] Last recorded baseline (`docs/css-size.md`, 2026-12-14): 4'649 raw
      / 1'205 gzip (1'206 gzip-9). Note the older estimate in
      `perf-budget.md` (4'027 / ~757) is stale vs. that measurement;
      re-measure, do not reuse it. The > 20 % rule applies against the
      measured baseline (5'578 raw / 1'447 gzip-9 would already block).

### 5.2 WASM bundle — budget #4 (aspirational absolute, hard > 20 % rule)

```bash
wc -c target/wasm32-unknown-unknown/release/lumen_demo.wasm
gzip -c target/wasm32-unknown-unknown/release/lumen_demo.wasm | wc -c
```

- [ ] Raw `<= 524'288` bytes (512 KiB) and gzip `<= 204'800` bytes.
      The absolute raw value is aspirational (no automatic block), but
      > 20 % over baseline blocks, and any exceedance needs a written
      justification in the release notes.
- [ ] Last recorded baseline (`docs/bundle-size.md`, 2026-12-14):
      874'156 raw (**exceeds** the 524'288 budget, 166.7 %) /
      189'027 gzip (**meets** the 204'800 budget). Do not claim budget
      #4 met for 0.1 unless a fresh measurement says so; either the
      overage is accepted as a documented known issue in the changelog
      or it is fixed before tagging. > 20 % over 874'156 / 189'027
      blocks regardless.
- [ ] The raw Cargo `.wasm` is the budget metric. A later
      `wasm-bindgen`-CLI web bundle (`.wasm` + JS glue) is a separate,
      not-yet-defined value — never silently equated with this number.

## 6. Changelog

There is no `CHANGELOG.md` yet; create it for this release (separate
ticket/file from this checklist).

- [ ] New `CHANGELOG.md` with a `## 0.1.0 - <YYYY-MM-DD>` entry:
  - crates in scope (`lumen-core`, `lumen-view`, `lumen-web`,
    `lumen-router`, `lumen-material`, `lumen` facade, `examples/demo`)
    per the `README.md` structure table;
  - highlights: no VDOM / one effect per binding, `batch()`, shared
    SSR/WASM view tree (`render_to_string`), Material 3 palette/components;
  - public API as documented (`signal`, `Effect`, `el`,
    `render_to_string`, `Palette`, `button`, ...) — initial release,
    no renames/removals promised beyond what the entry states;
  - MSRV 1.74, wasm32 build command from `README.md`;
  - known limitations, honestly: budget #4 raw WASM size overage
    (section 5.2) if still present, no bench harness yet so budgets
    #1/#2 are targets/invariants rather than measured latency/SSR
    numbers, `wasm-bindgen` web bundle is a separate future metric;
  - links to `docs/perf-budget.md` and the measurement docs
    (`docs/css-size.md`, `docs/bundle-size.md`).
- [ ] `README.md` quickstart still matches reality (test/demo/WASM
      commands verified in sections 3–4); move an "Unreleased" section
      into `0.1.0` if one has been started by then.

## 7. Tag and sign-off

- [ ] All sections above green (or waived in writing below) on the exact
      commit being tagged; the tag is created only after the re-run.
- [ ] Annotated tag `v0.1.0` on that commit; no post-tag fixes without
      a new measurement round and a corrected tag/release.
- [ ] Sign-off recorded:

| Item | Result | Value / count | Notes / waivers |
|---|---|---|---|
| Commit / date / machine / toolchain | | | |
| `cargo fmt --all -- --check` | | exit code | |
| `cargo clippy --workspace --all-targets` (+ wasm32) | | warnings | |
| `cargo test --workspace` | | passed / failed | |
| WASM build (`lumen-demo`, release) | | exit code | installed? |
| CSS budget #3 | | raw / gzip vs. 6'144 / 1'536 | |
| WASM budget #4 | | raw / gzip vs. 524'288 / 204'800 | baseline 874'156 / 189'027 |
| Changelog `0.1.0` entry | | | |
