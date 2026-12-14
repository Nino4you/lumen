# Contributing to Lumen

Contributions follow the rules in [`AGENTS.md`](AGENTS.md). This file
summarises the setup, test commands, and workflow for contributors and
parallel agents. Where this file and `AGENTS.md` disagree, `AGENTS.md`
wins.

## Priorities

**Performance > Readability > Design**

Every change is judged in that order: do not trade away performance for
readability, or readability for design. Design is Material 3 with seed
`#4F5BD5` — do not introduce a new design language. The architecture is
fixed: no VDOM, one effect per text/attribute node, components are
`fn(...) -> View`, and SSR and WASM rendering share the same view tree.
Do not rename or remove the existing public API (`signal`, `Effect`,
`el`, `render_to_string`, `Palette`, `button`, …). No emojis in code;
keep comments short.

## Development setup

Prerequisites, from the repo root:

- Rust at or above the workspace MSRV (`rust-version = "1.74"` in
  `Cargo.toml`, edition 2021), with the `rustfmt` and `clippy`
  components installed.
- Optional, only for WASM work: the `wasm32-unknown-unknown` target.

```bash
rustup target add wasm32-unknown-unknown   # optional, WASM builds only
cargo test --workspace                     # smoke-check a fresh clone
cargo run -p lumen-demo                    # print the demo HTML page
```

Workspace crates: `lumen-core`, `lumen-view`, `lumen-web`,
`lumen-router`, `lumen-material`, and the `lumen` facade, plus
`examples/demo` (`lumen-demo`). See `README.md` for what each crate does.

## Test commands

Before reporting a ticket as done, run the tests for the affected crate
and name the result in your report — report failures honestly, never
claim a pass you did not see:

```bash
cargo test -p <affected-crate>   # minimum gate for every ticket
cargo test --workspace           # full gate before finishing
cargo fmt --check
cargo clippy --workspace --all-targets
```

Clippy warnings are tolerated (`all = "warn"` in `Cargo.toml`); only
errors fail the run. The full local-CI order, expected output, and exit
codes are documented in [`docs/ci-local.md`](docs/ci-local.md).

WASM build, only if the target is installed (check with
`rustup target list --installed`); if it is missing, report the WASM
build as skipped, not passed:

```bash
cargo build -p lumen-demo --target wasm32-unknown-unknown --release
```

## One file per ticket

Parallel agents work in this repo, so each task touches **exactly one
file** — the one named in the ticket:

- Never edit `Cargo.toml`, workspace files, or any `lib.rs` unless the
  ticket says so explicitly; that is where parallel work collides.
- New tests go in `crates/<crate>/tests/<name>.rs`; Cargo finds them
  automatically, so no `lib.rs` edit is needed.
- New module: create the file first. Wiring it in (the `mod`
  declaration) is a separate, explicit integration ticket afterwards.
- Run formatting fixes as their own ticket when they would touch files
  outside your ticket's scope.

## Pull requests

Use the PR checklist in
[`docs/perf-checklist.md`](docs/perf-checklist.md) (with the budgets in
[`docs/perf-budget.md`](docs/perf-budget.md)): tick only the sections
your change actually touches, mark untouched sections with a reason,
and include the before/after measurement table in the PR description
for any affected area. A value without a measurement counts as not met,
and a regression of more than 20% against the baseline blocks the merge.
