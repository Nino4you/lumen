# Clippy Report

- Date: 2026-12-14
- Command: `cargo clippy --workspace --all-targets`
- Working directory: `/root/projects/lumen`
- Exit code: 0
- Toolchain:
  - `clippy 0.1.99 (58cf8f9c35 2026-10-13)`
  - `rustc 1.99.1 (58cf8f9c35 2026-10-13)`
- Method note: The recorded run was preceded by `cargo clean`
  (`Removed 4288 files, 697.3MiB total`), so every crate below was
  freshly checked rather than served from a cached Clippy result.
  The verbatim block below is the output of the Clippy run itself.

## Summary

| Metric | Count |
| --- | --- |
| Errors | 0 |
| Warnings | 0 |
| Warning/error locations | none |

No `warning:` or `error:` lines were emitted. There are therefore
no warning/error locations to list.

Crates/packages checked (7):

- `lumen-core v0.1.0 (/root/projects/lumen/crates/lumen-core)`
- `lumen-view v0.1.0 (/root/projects/lumen/crates/lumen-view)`
- `lumen-router v0.1.0 (/root/projects/lumen/crates/lumen-router)`
- `lumen-material v0.1.0 (/root/projects/lumen/crates/lumen-material)`
- `lumen-web v0.1.0 (/root/projects/lumen/crates/lumen-web)`
- `lumen v0.1.0 (/root/projects/lumen/crates/lumen)`
- `lumen-demo v0.1.0 (/root/projects/lumen/examples/demo)`

Context: the workspace root `Cargo.toml` sets
`[workspace.lints.clippy] all = "warn"`.

## Verbatim output

```text
    Checking lumen-core v0.1.0 (/root/projects/lumen/crates/lumen-core)
    Checking lumen-view v0.1.0 (/root/projects/lumen/crates/lumen-view)
    Checking lumen-router v0.1.0 (/root/projects/lumen/crates/lumen-router)
    Checking lumen-material v0.1.0 (/root/projects/lumen/crates/lumen-material)
    Checking lumen-web v0.1.0 (/root/projects/lumen/crates/lumen-web)
    Checking lumen v0.1.0 (/root/projects/lumen/crates/lumen)
    Checking lumen-demo v0.1.0 (/root/projects/lumen/examples/demo)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 4.05s
```
