# Cargo metadata audit — `description` / `license` / `version` / `edition`

Date: 2026-12-14. Scope: every `Cargo.toml` in the workspace (8 manifests:
1 workspace root + 7 packages). Method: read each manifest directly and
cross-checked the effective values with read-only
`cargo metadata --no-deps --format-version 1` (cargo/rustc 1.99.1).
No `Cargo.toml` was edited (per `AGENTS.md` rule 1) — this file only
records findings and the fixes a follow-up integration ticket should apply.

## Workspace defaults (`/Cargo.toml`, `[workspace.package]`)

| Key | Value | Notes |
|---|---|---|
| `version` | `0.1.0` | Single lockstep version for all packages |
| `edition` | `2021` | Uniform across the workspace |
| `license` | `MIT` | SPDX identifier; root `/LICENSE` present (MIT, "Lumen contributors") |
| `rust-version` | `1.74` | Defined here but inherited by **no** package (see Adjacent findings) |

The root manifest has no `[package]` section, so it has no description of
its own (N/A, not a defect) — each package carries its own `description`.

## Audit table (effective values, as reported by `cargo metadata`)

`*.workspace = true` means the value is inherited from `[workspace.package]`
above; `literal` means written directly in the package manifest.

| Manifest | Package | `description` | `license` | `version` | `edition` | Verdict |
|---|---|---|---|---|---|---|
| `Cargo.toml` | — (workspace) | N/A (no `[package]`) | `MIT` (defines default) | `0.1.0` (defines default) | `2021` (defines default) | OK — defaults only |
| `crates/lumen-core/Cargo.toml` | `lumen-core` | "Fine-grained reactive signals: effects update only what changed." (64 chars, literal) | `MIT` (`license.workspace`) | `0.1.0` (`version.workspace`) | `2021` (`edition.workspace`) | Pass |
| `crates/lumen-view/Cargo.toml` | `lumen-view` | "View tree builders and server-side string rendering." (52 chars, literal) | `MIT` (workspace) | `0.1.0` (workspace) | `2021` (workspace) | Pass |
| `crates/lumen-router/Cargo.toml` | `lumen-router` | "Path-pattern routing with params and query parsing." (51 chars, literal) | `MIT` (workspace) | `0.1.0` (workspace) | `2021` (workspace) | Pass |
| `crates/lumen-material/Cargo.toml` | `lumen-material` | "Material Design 3 tokens and components (seed #4F5BD5, from Mitschrift)." (72 chars, literal) | `MIT` (workspace) | `0.1.0` (workspace) | `2021` (workspace) | Pass, wording polish suggested |
| `crates/lumen-web/Cargo.toml` | `lumen-web` | "WASM DOM renderer: mounts a View with fine-grained updates." (59 chars, literal) | `MIT` (workspace) | `0.1.0` (workspace) | `2021` (workspace) | Pass |
| `crates/lumen/Cargo.toml` | `lumen` | "Lumen: a performance-first Rust web frontend framework." (55 chars, literal) | `MIT` (workspace) | `0.1.0` (workspace) | `2021` (workspace) | Pass, wording polish suggested |
| `examples/demo/Cargo.toml` | `lumen-demo` | **missing** (`description: null` in metadata) | `MIT` (workspace) | `0.1.0` (workspace) | `2021` (workspace) | **Fail — description missing** |

Score for the four audited fields: 27 of 28 package fields present
(7 packages × 4 fields); the only gap is `lumen-demo`'s description.

## Per-field findings

- **version** — All 7 packages use `version.workspace = true` → `0.1.0`.
  One bump point at the workspace root; appropriate lockstep for a facade
  crate plus its subcrates, and `0.1.0` is correct pre-1.0. No fix needed.
- **edition** — All 7 packages use `edition.workspace = true` → `2021`,
  uniformly (metadata confirms `2021` for every target). No fix needed.
  Do **not** bump to edition 2024 on its own: that requires rustc ≥ 1.85,
  which conflicts with the declared `rust-version = "1.74"`; edition and
  MSRV must be revisited together, if ever.
- **license** — All 7 packages use `license.workspace = true` → `MIT`
  (valid SPDX expression; `license_file` is `null`, i.e. SPDX-style, not
  file-style). The workspace root `/LICENSE` contains the matching MIT
  text. No inconsistency. One packaging risk to verify before publishing
  (see Fixes, item 3).
- **description** — 6 of 7 packages have a short, accurate, literal
  description consistent with the crate table in `README.md`. Only
  `lumen-demo` has none.

## Fixes needed (not applied — for a follow-up ticket)

### P1 — publishing blockers

1. **`lumen-demo` has no `description`.**
   `examples/demo/Cargo.toml` is the only package without one, and
   `cargo metadata` reports `description: null`. crates.io requires a
   description to publish, so `cargo publish -p lumen-demo` would fail.
   Recommended: since it is an example, mark it non-publishable instead of
   inventing marketing copy —
   `publish = false` in its `[package]` section (note: `publish` is
   currently `null`/default for **all** packages, i.e. everything is
   publishable by default). If it should stay publishable, add e.g.
   `description = "Example counter application built with lumen."`

2. **Declared MSRV is not inherited by any package** *(adjacent to the
   four audited fields, but affects `edition` consistency).*
   `[workspace.package]` sets `rust-version = "1.74"`, yet no package has
   `rust-version.workspace = true`, so `cargo metadata` reports
   `rust_version: null` for all 7 packages: the MSRV is neither enforced
   nor advertised/published. Fix: add `rust-version.workspace = true` to
   each package's `[package]` section.

### P2 — verify before publishing

3. **License text packaging for subcrates.** The only `LICENSE` file is at
   the workspace root; no crate directory carries its own, and no package
   sets `license-file`. Before publishing any subcrate, verify with
   `cargo package --list -p <crate>` that the MIT text is actually included
   in that crate's tarball; if it is not, give each publishable crate its
   own `LICENSE` copy (the `license = "MIT"` SPDX field itself is fine).

4. **Adjacent publish metadata is empty everywhere** *(outside the four
   audited fields, recorded for completeness).* `cargo metadata` reports
   `authors: []`, `repository/homepage/documentation: null`,
   `readme: null`, and `keywords/categories: []` for all 7 packages, and
   `git remote -v` is empty, so no repository URL can be derived locally.
   Fill these in (ideally via `[workspace.package]`) if crates.io
   publishing is intended; subcrates also have no `README.md` of their own
   (only the workspace-root one exists).

### P3 — optional description polish

5. **`lumen-material` leaks an internal reference**: "(seed #4F5BD5, from
   Mitschrift)" names another local project that means nothing to external
   users. Suggested: `"Material Design 3 tokens and components for Lumen."`
   (keep the seed mention only if it is wanted as a design identifier).
6. **`lumen` repeats its name**: "Lumen: a performance-first …" — the name
   is already shown by cargo/docs.rs/crates.io. Optional simplification:
   `"A performance-first Rust web frontend framework."`

## Not done

- No `Cargo.toml` (or any file other than this one) was changed.
- `cargo test` was not run: this ticket touches docs only, no crate, and
  was restricted to read-only `cargo metadata` inspection.
