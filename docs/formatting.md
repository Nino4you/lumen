# Formatting

- Date: 2026-12-14
- Toolchain: `cargo 1.99.1 (5f94df478 2026-08-27)`, `rustc 1.99.1 (58cf8f9c3 2026-10-13)`
- Result: **PASS** — exit code `0`, no output, no files listed.

## Check

Working directory: `/root/projects/lumen`

```sh
cargo fmt --all -- --check
```

Verified by running the command twice. Both runs exited with code `0`
and produced no output (0 bytes), so there are no unformatted files to
list. This was a read-only `--check` run: `cargo fmt` without `--check`
was not run, and no source file was modified.

Note: this differs from the snapshot in `docs/ci-local.md` (also dated
2026-12-14), which recorded `cargo fmt --check` as RED with 14 diffs in
8 test files. The current `--all -- --check` run passes, so those diffs
no longer exist at check time; the reason for the change (e.g. a later
formatting fix by another ticket) was not investigated here.

## Policy

- **Check command:** `cargo fmt --all -- --check` from the repo root
  covers all workspace members declared in `Cargo.toml`
  (`crates/lumen-core`, `crates/lumen-view`, `crates/lumen-router`,
  `crates/lumen-material`, `crates/lumen-web`, `crates/lumen`,
  `examples/demo`). Pass = exit `0` with no output. Fail = exit `1`
  with a diff per offending location.
- **No custom rustfmt configuration:** neither `rustfmt.toml` nor
  `.rustfmt.toml` exists anywhere in the repo, so plain upstream
  `rustfmt` defaults apply (workspace edition `2021`, MSRV `1.74` per
  `Cargo.toml`). Introducing a config file would be a separate ticket.
- **Fixing diffs:** `cargo fmt --all` (without `--check`) rewrites files
  in place and can touch many files at once. Per AGENTS.md rule 1 (each
  task touches exactly one file), do not fix formatting as a side effect
  of an unrelated ticket; schedule it as its own explicit formatting
  ticket, then review the diff (`git diff`) before committing.
- **In CI / local gate:** formatting is step 1 (fastest, fail-fast)
  before clippy and tests; see `docs/ci-local.md`.
