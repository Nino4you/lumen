# GitHub Actions draft (not enabled)

Status: **draft only**. No `.github/` workflow exists yet; this file is the
proposal to review. If adopted, save the YAML below as
`.github/workflows/ci.yml` in a separate, explicit ticket (AGENTS.md rule 1:
one file per ticket).

The step order and commands mirror `docs/ci-local.md` (fail-fast, fast to
slow): format check, clippy, tests, then the WASM build.

## Proposed workflow

```yaml
name: CI

on:
  push:
  pull_request:

permissions:
  contents: read

concurrency:
  group: ci-${{ github.ref }}
  cancel-in-progress: true

env:
  CARGO_TERM_COLOR: always

jobs:
  ci:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4

      - name: Install Rust (rustfmt, clippy, wasm32 target)
        uses: dtolnay/rust-toolchain@stable
        with:
          components: rustfmt, clippy
          targets: wasm32-unknown-unknown

      - name: Format check
        run: cargo fmt --check

      - name: Clippy
        run: cargo clippy --workspace --all-targets

      - name: Tests
        run: cargo test --workspace

      - name: WASM build (lumen-demo)
        run: cargo build -p lumen-demo --target wasm32-unknown-unknown --release

      - name: Upload WASM artifact
        uses: actions/upload-artifact@v4
        with:
          name: lumen_demo-wasm
          path: target/wasm32-unknown-unknown/release/lumen_demo.wasm
          if-no-files-found: error
```

## Notes / decisions before enabling

- **Commands match local CI exactly** (`docs/ci-local.md`): no extra flags
  were invented. In particular clippy runs without `-D warnings`, matching
  `[workspace.lints.clippy] all = "warn"` in `Cargo.toml` -- warnings stay
  visible but do not fail the job. Tightening that is a separate decision.
- **Toolchain: `stable`, not MSRV.** `Cargo.toml` declares
  `rust-version = "1.74"` (edition 2021), but the draft uses `stable` like
  the proven local snapshot (1.99.1). Before enabling, decide: pin `1.74`
  (true MSRV gate; may be too old for current dependencies), pin a dated
  stable, or add a second MSRV job/matrix entry instead of replacing stable.
- **WASM is always built in CI.** Locally the wasm step is skipped when
  `wasm32-unknown-unknown` is not installed; the toolchain step above
  installs it unconditionally, so a WASM compile error fails this job.
  If WASM should not block the native gate, split it into its own job.
  The artifact upload is optional and can be dropped.
- **No caching in the draft.** Keep v1 minimal; add a Rust cache
  (e.g. `Swatinem/rust-cache`) only if runtimes hurt. Note the native and
  wasm builds share `target/` with different target directories.
- **Triggers/permissions are minimal:** all pushes/PRs, read-only token,
  superseded PR runs are cancelled. Branch filters or scheduled runs can
  be added later if needed.
- **Not green yet -- do not enable as a required check until fixed.**
  Per the 2026-12-14 snapshot in `docs/ci-local.md`, local fmt has 14 diffs
  in test files and clippy/test fail to compile (`E0597` in
  `crates/lumen-core/tests/diamond.rs:49`). Per
  `docs/wasm-build-check.md` the WASM build also failed in `lumen-web`
  (`unchecked_ref` without `JsCast` in scope). Enabling this workflow
  today would correctly report red; fix those in their own one-file
  tickets first (AGENTS.md rules 1 and 4).
- **Adoption checklist:** re-run the four commands locally, follow the
  separate ticket that creates `.github/workflows/ci.yml` with exactly
  this YAML, then confirm the first Actions run is green before marking
  it required in branch protection.
