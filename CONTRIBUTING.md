# Contributing to Lumivy

Contributions follow the rules in [`AGENTS.md`](AGENTS.md). This file
summarises the setup, test commands, and workflow for contributors and
parallel agents. Where this file and `AGENTS.md` disagree, `AGENTS.md`
wins.

## Priorities

**Performance > Readability > Design**

Every change is judged in that order: do not trade away performance for
readability, and keep Lumivy completely design-agnostic (no built-in CSS or
component theme). The architecture is fixed: no VDOM, one effect per
text/attribute node, components are `fn(...) -> View`, and SSR and WASM
rendering share the same view tree. Do not rename or remove the existing
public API (`signal`, `Effect`, `el`, `render_to_string`, …). No emojis
in code; keep comments short.

## Development setup

Prerequisites, from the repo root:

- Rust at or above the workspace MSRV (`rust-version = "1.81"` in
  `Cargo.toml`, edition 2021), with the `rustfmt` and `clippy`
  components installed.
- Optional, for WASM work: `wasm32-unknown-unknown` target (and
  `wasm-bindgen-cli` for browser dev server).

```bash
rustup target add wasm32-unknown-unknown   # optional, WASM builds only
cargo test --workspace                     # smoke-check a fresh clone
cargo run -p lumivy-demo                    # print the demo HTML page
```

Workspace crates: `lumivy-core`, `lumivy-macros`, `lumivy-view`,
`lumivy-web`, `lumivy-router`, `lumivy-i18n`, `lumivy-cli`, the `lumivy` facade
and `examples/demo` (`lumivy-demo`). The Todo, Fullstack and DOM benchmark
apps and `website` are separate workspaces. See
[`README.md`](README.md) and [`docs/README.md`](docs/README.md).

## Test commands

Before reporting a task as done, run the checks for the affected crate
and workspace:

```bash
cargo test -p <affected-crate>
cargo test --workspace
cargo fmt --all --check
cargo clippy --workspace --all-targets
```

See [`docs/ci-local.md`](docs/ci-local.md) for the full local CI matrix
and WASM commands:

```bash
cargo build -p lumivy-demo --lib --target wasm32-unknown-unknown --release
cargo check --manifest-path examples/todo-app/Cargo.toml --target wasm32-unknown-unknown
```

## Pull requests

Keep changes scoped and verify performance against
[`docs/perf-budget.md`](docs/perf-budget.md). A latency or allocation
regression of more than 20% against the `main` `--release` baseline
blocks the merge.
