# Miri check

- Date: 2026-12-14 (checked 2026-12-14T12:32:20Z)
- Toolchain: `cargo 1.99.1 (5f94df478 2026-08-27)`, `rustc 1.99.1 (58cf8f9c3 2026-10-13)`
- Host / default toolchain: `stable-aarch64-unknown-linux-gnu`
- Result: **NOT AVAILABLE — Miri tests NOT RUN** (not passed; no test was executed under Miri)

## Exact commands

Working directory: `/root/projects/lumen`

```sh
rustup component list --installed
cargo miri --version
cargo miri test -p lumen-core
rustup component list | grep -i miri
rustup toolchain list
```

## `rustup component list --installed`

Exit code: `0`. Output:

```text
cargo-aarch64-unknown-linux-gnu
clippy-aarch64-unknown-linux-gnu
rust-analyzer-aarch64-unknown-linux-gnu
rust-src
rust-std-aarch64-unknown-linux-gnu
rust-std-wasm32-unknown-unknown
rustc-aarch64-unknown-linux-gnu
rustfmt-aarch64-unknown-linux-gnu
```

No `miri` component is installed. `rustup component list | grep -i miri`
produced no line. `rustup toolchain list` shows only
`stable-aarch64-unknown-linux-gnu (active, default)` — no nightly toolchain
is installed.

## `cargo miri --version`

Exit code: `1`. Output (verbatim):

```text
error: the 'miri' component which provides the command 'cargo-miri' is not available for the 'stable-aarch64-unknown-linux-gnu' toolchain
```

## `cargo miri test -p lumen-core`

Exit code: `1`. Output (verbatim), identical to the `--version` probe:

```text
error: the 'miri' component which provides the command 'cargo-miri' is not available for the 'stable-aarch64-unknown-linux-gnu' toolchain
```

The command fails before any compilation or test execution, so there is no
Miri pass/fail result for `lumen-core` to report. Per the ticket scope
("try `cargo miri test -p lumen-core` ONLY if quick/available"), nothing was
installed to make it available.

## How to run it when available (not verified here)

Miri is normally used with a nightly toolchain. On a machine where that is
intended, the expected setup/run would be:

```sh
rustup toolchain install nightly
rustup +nightly component add miri rust-src
cargo +nightly miri test -p lumen-core
```

These commands were **not** run in this check (no nightly toolchain is
installed and installing one was out of scope), so the exact component
availability and test outcome remain unverified.

## Native sanity check (not a Miri substitute)

Per AGENTS.md rule 4, the affected crate was also checked natively:

```sh
cargo test -p lumen-core
```

The first attempt failed with exit `101` on a shared-`target/` incremental
error (`failed to move dependency graph ... dep-graph.part.bin ... No such
file or directory`), consistent with concurrent builds sharing `target/`.
The immediate retry passed with exit `0` (`Finished test profile`, all
`lumen-core` unit, integration, and doc tests `ok`).

This only confirms the native test suite passes; it performs no Miri
undefined-behaviour checking and does not change the result above.

## Scope

No code was changed for this check; the only file added is this document.
