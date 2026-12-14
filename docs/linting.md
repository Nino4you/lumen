# Linting, Clippy, and Formatting

Policy for this workspace, and the current measured state. Performance has
priority over readability over design (`AGENTS.md`), but a lint or format
finding is not noise to be ignored silently: it is either fixed or recorded
as an explicit, counted exception (see "Warning budget").

Snapshot date: 2026-12-14. Toolchain on the checking machine:
`rustc 1.99.1`, `cargo 1.99.1`, `clippy 0.1.99`, `rustfmt 1.10.0-stable`.
The workspace declares `rust-version = "1.74"` and `edition = "2021"`
(root `Cargo.toml`, `[workspace.package]`). There is no
`rust-toolchain.toml`, so nothing pins the tooling actually used.

## What is configured today (source of truth)

| File | Setting | Effect |
| --- | --- | --- |
| `Cargo.toml` (root, lines 19-20) | `[workspace.lints.clippy] all = "warn"` | The *intended* lint level. This is the only lint table in the repo: no `pedantic`, `nursery`, `perf`, `style`, or `correctness` group is set explicitly, and there is no `[workspace.lints.rust]` table. |
| Any member `Cargo.toml` | (nothing) | **Gap:** none of the 7 workspace packages (`lumen`, `lumen-core`, `lumen-demo`, `lumen-material`, `lumen-router`, `lumen-view`, `lumen-web`) declares `[lints] workspace = true`. A workspace lint table only takes effect in a package that opts in, so today the root table is defined but not inherited anywhere. The clean result below therefore rests on Clippy's own defaults (`clippy::all` is warn-by-default in the tool), not on proven workspace inheritance. Wiring `[lints] workspace = true` into the member manifests is a separate, explicit ticket: `AGENTS.md` rule 1 forbids touching workspace/manifest files in an unrelated task, and it touches more than one file. |
| `rustfmt.toml` / `clippy.toml` | absent | Formatting and Clippy thresholds (e.g. `max-width`, `too-many-arguments-threshold`, Clippy's `msrv`) all use the installed tool's defaults. A future tool upgrade can therefore change findings without any commit in this repo. |
| Source-level `#[allow(...)]` | 0 in workspace targets | No `#[allow]`/`#[deny]`/`#[forbid]`/`#[warn]` attributes exist under `crates/`. The single occurrence in the repo is `#[allow(dead_code)]` in `examples/store.rs:59`, and top-level `examples/*.rs` files are not workspace packages or targets, so that file is not checked by the commands below at all. |

## What runs where

There is **no CI in this repo**: no `.github/workflows`, no other CI
configuration. Every check below runs locally, on a developer or agent
machine, exactly as documented in `docs/ci-local.md`. Nothing remote
enforces this policy today; the commands are the gate, whoever runs them
is the enforcement.

| Check | Command (from repo root) | Where / when | Failure behaviour |
| --- | --- | --- | --- |
| Format | `cargo fmt --check` | Local, first step of the full check (`docs/ci-local.md` step 1) | Exit `1` with one diff per site. This is a fail, not a warning. |
| Clippy (native) | `cargo clippy --workspace --all-targets` | Local, step 2. `--all-targets` covers libs, tests, examples-as-targets (`lumen-demo`), and benches if any existed | Warnings do **not** fail the run (level is `warn`, no `-D warnings` anywhere). Compile errors exit `101` and make the run incomplete. |
| Clippy (per crate, quick) | `cargo clippy -p <crate> --all-targets` | Local, during work on one crate | Same as above, for that crate only. It does not check dependents, so it is a progress check, not the gate. |
| Tests | `cargo test -p <crate>` before reporting done (`AGENTS.md` rule 4); `cargo test --workspace` for the full gate | Local, step 3 | Any failing test fails. This document's snapshot (below) ran Clippy and fmt only; test results are not part of the lint counts. |
| WASM build (optional) | `cargo build -p lumen-demo --target wasm32-unknown-unknown --release` | Local, step 4, only if the target is installed (`rustup target list --installed`) | Exit `101` if the target is missing is an environment problem, not a code failure. Skipped is not passed. |
| Clippy (WASM, supplementary) | `cargo clippy --workspace --target wasm32-unknown-unknown` | Local, optional; not yet part of the `ci-local.md` sequence | Needed to see the `cfg(target_arch = "wasm32")` code in `lumen-web`, `lumen-router`, and `lumen-demo`, which the native run compiles only in its `cfg(not(wasm32))` form. Library/bin targets only in the snapshot below; WASM test targets were not run. |

Not covered by any of the above, stated plainly:

- Top-level `examples/*.rs` (`form.rs`, `store.rs`, `theme-toggle.rs`,
  `todo.rs`): not workspace packages, so neither fmt nor Clippy sees them.
- MSRV: no run on Rust 1.74 exists. Findings on 1.99.1 do not prove the
  declared MSRV is clean, and newer lints may simply not exist on 1.74.
- `pedantic` / `nursery` / `perf` Clippy groups: not enabled, so their
  findings are out of scope until a ticket enables them with a re-baseline
  (see budget rules).

## Formatting policy

- `cargo fmt --check` must exit `0` (empty output) at the gate. Budget:
  **0 diffs**. There is no allowance for "mostly formatted".
- Fixing is `cargo fmt` (whole workspace) or `cargo fmt -p <crate>`.
  Per `AGENTS.md` rule 1 (one file per task) and the note in
  `docs/ci-local.md`: do not run a workspace-wide reformat as a side
  effect of an unrelated ticket. If `fmt --check` fails in files outside
  your ticket, report it; the reformat is its own ticket.
- No custom `rustfmt.toml` settings are sanctioned by accident: adding
  one changes formatting repo-wide and is a deliberate, separate change.

## Clippy policy

- Intended level: `clippy::all = "warn"` (root `Cargo.toml`). Warnings are
  visible but not fatal; compile errors are fatal.
- Both Clippy lints and `rustc` warnings surfaced by the Clippy run
  (unused imports, dead code, ...) count against the budget. There is no
  separate allowance for "only rustc warnings".
- Suppressing instead of fixing is allowed only narrowly:
  - item-level `#[allow(<specific lint>)]` with a short reason comment
    (comments stay short, `AGENTS.md` rule 6; no emojis in code);
  - never blanket `#[allow(clippy::all)]`, crate-level, or module-level
    allows to make the count pass;
  - every suppression counts against the budget exactly like an unsuppressed
    warning, so "0 warnings" achieved by hiding findings is a budget breach
    that must be recorded, not a pass. (Today: 0 suppressions to account for.)

## Warning budget

Budget is a ratchet, measured on the gate command
`cargo clippy --workspace --all-targets` with a fresh build (see below):

| Budget item | Limit |
| --- | --- |
| New Clippy/rustc warnings introduced by a change | **0** |
| Total warnings, workspace `--all-targets`, current toolchain | **0** (see snapshot) |
| Suppressions (`#[allow(...)]` in workspace targets) | **0** unrecorded; each recorded one must name lint, site, reason, and removal condition |
| `cargo fmt --check` diffs | **0** |
| Native Clippy errors | 0 (any error is a failed gate, not a budgeted warning) |

Rules:

1. The budget only ever goes down. Raising it requires editing this file
   in its own ticket with the reason stated.
2. A temporary exception is an entry in this file: lint name, file/line,
   why it cannot be fixed now, and what removes it. Exceptions without a
   removal condition are just unbudgeted warnings.
3. Re-baselining after a toolchain upgrade is allowed and expected
   (record toolchain + date), but a re-baseline may not quietly absorb
   warnings that existed before the upgrade: they stay counted until fixed.
4. Enabling additional lint groups (`pedantic`, `nursery`, ...) or fixing
   the `[lints] workspace = true` inheritance gap is a separate ticket
   with its own before/after counts. Both will likely change the numbers;
   that is the point of measuring first.

### Current state (measured 2026-12-14, honest counts)

Commands were run read-only with respect to sources, in a fresh target
directory (`CARGO_TARGET_DIR=/tmp/opencode/clippy-target ...`) so Cargo
cached results from earlier runs could not hide warnings behind a bare
`Finished`. A cached `cargo clippy` that prints only `Finished` proves
nothing about the count; force a fresh check (`cargo clean -p <crate>`
or a scratch `CARGO_TARGET_DIR`) when counting.

| Check | Result |
| --- | --- |
| `cargo clippy --workspace --all-targets` (native, fresh target dir) | Exit `0`, **0 warnings, 0 errors** across all 7 packages including test targets |
| `cargo clippy --workspace --target wasm32-unknown-unknown` (fresh target dir, supplementary) | Exit `0`, **0 warnings, 0 errors** for library/bin targets; WASM test targets not run |
| `cargo fmt --check` | Exit `0`, **0 diffs** |

So the current total is **0 of a 0 budget**, with 0 recorded exceptions
and 0 suppressions in workspace targets. The next warning anyone
introduces is automatically over budget.

Discrepancy note: the snapshot in `docs/ci-local.md` (also dated
2026-12-14, but from an earlier state of the tree) records 14 fmt diffs
in 8 test files, a compile error E0597 in
`crates/lumen-core/tests/diamond.rs:49`, `clippy::let_unit_value` in
`crates/lumen-core/src/lib.rs:51`, and unused imports in
`crates/lumen-web/src/lib.rs`. None of that reproduces now: the imports
in `lumen-web` are `cfg`-gated, line 51 of `lumen-core` is a plain
statement, and the workspace compiles clean under Clippy. Those findings
were fixed by intervening work; trust the fresh counts above over the
older snapshot. `docs/ci-local.md` was not edited here (one file per
ticket); updating its snapshot is a follow-up.

## Reproducing the counts

```bash
cd /root/projects/lumen
cargo fmt --check                                            # expect: exit 0, no output
CARGO_TARGET_DIR=/tmp/opencode/clippy-target \
  cargo clippy --workspace --all-targets                     # expect: exit 0, no "warning:" lines
CARGO_TARGET_DIR=/tmp/opencode/clippy-wasm-target \
  cargo clippy --workspace --target wasm32-unknown-unknown   # optional, needs the wasm32 target installed
```

Toolchain prerequisites (`rustfmt`, `clippy` components installed) are
listed in `docs/ci-local.md`. If a future run disagrees with the snapshot
above, the run wins: update this file's numbers and date in the ticket
that changed them, and say so in the report (`AGENTS.md` rule 4: report
failures honestly, do not round them away).
