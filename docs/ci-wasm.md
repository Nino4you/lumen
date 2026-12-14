# CI: WASM (wasm32) build and size record

Specification for the wasm32 step in CI. It fills in step 4 of
`docs/ci-local.md` and the WASM steps of the draft in
`docs/github-actions-draft.md` (which is not enabled yet; this file
does not create `.github/workflows/ci.yml` -- that stays a separate
one-file ticket, AGENTS.md rule 1).

The size gate is budget #4 in `docs/perf-budget.md`; the last measured
values are in `docs/bundle-size.md`. Where this file and
`docs/perf-budget.md` disagree, `docs/perf-budget.md` wins.

## Steps (in order)

Run from the repo root. In CI these come after format check, clippy,
and tests (fail-fast order of `docs/ci-local.md`), either as the last
steps of the single draft job or as a separate job if WASM should not
block the native gate (decision noted in `docs/github-actions-draft.md`).

| # | Step | Command | Expected / notes |
| --- | --- | --- | --- |
| 1 | Install target | local: `rustup target add wasm32-unknown-unknown` -- CI: `targets: wasm32-unknown-unknown` on the toolchain step (see YAML below) | Locally verify with `rustup target list --installed`; it must list `wasm32-unknown-unknown`. Without the target the build dies with exit `101` (`can't find crate for std`) -- that is a missing-setup error, not a code error. |
| 2 | Build (release) | `cargo build -p lumen-demo --target wasm32-unknown-unknown --release` | Exit `0`, `Finished release`. Artifact: `target/wasm32-unknown-unknown/release/lumen_demo.wasm` (underscore: the cdylib). The `lumen-demo.wasm` binary next to it is **not** the budget artifact. This build is also the wasm compile check -- the native steps do not exercise the cfg(wasm32) paths in `lumen-web`/`lumen-router`/`lumen-demo`, and no separate `cargo check` step is needed. |
| 3 | Record size | `wc -c target/wasm32-unknown-unknown/release/lumen_demo.wasm` and `gzip -c target/wasm32-unknown-unknown/release/lumen_demo.wasm \| wc -c` | Raw byte count, then gzip byte count with default `gzip -c` (the budget method -- not `gzip -9`). Both values go into the job log / step summary and the PR (record format below). |
| 4 | Compare and upload | Compare step 3 against budget #4 and the baseline (below); upload the artifact | `actions/upload-artifact@v4`, name `lumen_demo-wasm`, `if-no-files-found: error`. A missing artifact must fail the job, never pass silently. |

Locally (per `docs/ci-local.md`) step 4 is **skipped, not passed**,
when `wasm32-unknown-unknown` is not installed. In CI the toolchain
step installs the target unconditionally, so the build always runs
and a WASM compile error fails the job.

## CI excerpt (WASM steps only)

```yaml
      - name: Install Rust (wasm32 target)
        uses: dtolnay/rust-toolchain@stable
        with:
          targets: wasm32-unknown-unknown

      - name: WASM build (lumen-demo, release)
        run: cargo build -p lumen-demo --target wasm32-unknown-unknown --release

      - name: Record WASM size (perf budget #4)
        run: |
          wc -c target/wasm32-unknown-unknown/release/lumen_demo.wasm
          gzip -c target/wasm32-unknown-unknown/release/lumen_demo.wasm | wc -c

      - name: Upload WASM artifact
        uses: actions/upload-artifact@v4
        with:
          name: lumen_demo-wasm
          path: target/wasm32-unknown-unknown/release/lumen_demo.wasm
          if-no-files-found: error
```

If this runs in the same job as the native steps, merge the toolchain
step into the single `dtolnay/rust-toolchain@stable` step of
`docs/github-actions-draft.md` (`components: rustfmt, clippy` plus
`targets: wasm32-unknown-unknown`) instead of adding a second one.
The toolchain pin (`stable` vs. MSRV 1.74 from `Cargo.toml`) is still
an open decision in the draft and is not settled here; a toolchain
change can shift sizes, so re-baselining after a pin change must be
explicit, never silent.

## Size record format

Every CI run that reaches step 3 records:

| Field | Value |
| --- | --- |
| Artifact | `target/wasm32-unknown-unknown/release/lumen_demo.wasm` |
| Raw bytes (`wc -c`) | measured value |
| Gzip bytes (`gzip -c \| wc -c`, default level) | measured value |
| Budget #4 (`docs/perf-budget.md`) | <= 524,288 raw, <= 204,800 gzip |
| Baseline (2026-12-14, `docs/bundle-size.md`) | 874,156 raw, 189,027 gzip |
| Delta vs. budget / vs. baseline | bytes and % for raw and gzip |
| Toolchain | `rustc --version` of the run |

The measured artifact is the raw Cargo cdylib `.wasm`. A later
`wasm-bindgen`-processed web bundle (.wasm + JS glue) is a separate,
not yet defined metric and must not be equated with these numbers
(`docs/perf-budget.md` #4, `docs/bundle-size.md`).

### Baseline verdict (2026-12-14, cargo/rustc 1.99.1)

| Metric | Measured | Budget #4 | Verdict |
| --- | ---: | ---: | --- |
| Raw | 874,156 | 524,288 | Exceeded (166.7 % of budget) |
| Gzip (default `gzip -c`) | 189,027 | 204,800 | Met (92.3 % of budget) |

## Pass / fail semantics

- **Build fails (exit != 0):** CI is red and there is no size verdict.
  No artifact, no measurement, no "passed" -- a failed or skipped
  build is never reported as budget-compliant.
- **Raw over budget #4 alone:** record it in the size table, but do
  not fail the job on this alone. Budget #4 is *aspirational* in
  `docs/perf-budget.md` ("aim for it, no automatic block").
- **> 20 % growth over the baseline** (874,156 raw or 189,027 gzip):
  merge-blocking per the regression rule in `docs/perf-budget.md`,
  even if the absolute budget still holds. The PR must carry
  before/after values and a justification; raising a budget is only
  allowed as an explicit, reviewed change in `docs/perf-budget.md`
  with before/after measurements -- never silently in a feature PR.
- **Any PR touching `lumen-web` or the demo WASM** includes the size
  record above (before/after), per `docs/perf-budget.md` rule 6.

## Notes

- Sizes are deterministic for a given toolchain/commit: `docs/bundle-size.md`
  recorded identical gzip values over repeated runs. Compare like
  with like (same artifact, `--release`, default gzip).
- Size levers and their measured state (LTO profile already set,
  strip experiments, `wasm-bindgen`/`wasm-opt` post-processing) are
  documented in `docs/bundle-size.md` and `docs/lto.md`; this file
  only defines how CI builds and records, not how to shrink.
