# docs.rs readiness

Status: **NOT READY — one hard publish blocker, documentation builds
clean.** Audit only (2026-12-14): this file is the sole deliverable; no
`Cargo.toml`/`lib.rs`/code edits belong to this ticket (`AGENTS.md`
rule 1), so every fix below is a follow-up ticket.

Toolchain: `cargo 1.99.1 (5f94df478 2026-08-27)`,
`rustc 1.99.1 (58cf8f9c3 2026-10-13)`, working dir
`/root/projects/lumen`. Note: parallel tickets were landing in the tree
during the audit (e.g. `lumen-material::list`); counts below are the
snapshot at audit time.

## Verdict in one line

The Rustdoc itself is healthy — every crate documents with **zero
warnings and zero broken intra-doc links** — but nothing can appear on
docs.rs until the crates are publishable to crates.io, and today they
are not: all intra-workspace dependencies are path-only, with no
`version`, which `cargo package` rejects outright (issue 1).

## Verified: doc build and links (PASS)

| Check | Command | Result |
|---|---|---|
| Facade docs (ticket command) | `cargo doc -p lumen --no-deps` | exit 0, no warnings, `target/doc/lumen/index.html` generated |
| Whole workspace, strict | `RUSTDOCFLAGS="-D warnings -D rustdoc::broken_intra_doc_links" cargo doc --workspace --no-deps` | exit 0, no warnings (6 crates + `lumen-demo`) |
| Facade doctest | `cargo test -p lumen --doc` | 1 passed (`crates/lumen/src/lib.rs` line 7) |
| Full facade tests (`AGENTS.md` rule 4) | `cargo test -p lumen` | exit 0: 2 integration + 1 smoke + 1 doctest passed, 0 failed |
| Crate-level docs | every `crates/*/src/lib.rs` and every submodule file starts with `//!` docs | present in all 14 source files checked |
| Nightly features | grep for `#![feature(`, `cfg_attr(docsrs`, `nightly` in `crates/`, `examples/`, root `Cargo.toml` | none — stable-only code, no docs.rs nightly config needed |
| Intra-doc links present | e.g. `[Signal]` (`lumen-core`), `[render_to_string]` (`lumen-view`), `[lumen_view::render_to_string]` (`lumen-web`), `[Params]`/`[get_i64]`/`[TypedParams]` (`lumen-router`), `[super::Palette]` (`lumen-material`) | all resolve under `-D rustdoc::broken_intra_doc_links` above |

Caveats on the strict run: it covers the **native** target only (the
host/default docs.rs-style Linux build). The `cfg(wasm32)` code paths
were not doc-built in this audit, and the one cross-crate link
(`lumen-web` → `lumen_view::render_to_string`) resolved against local
path dependencies — after issue 1 is fixed it must be re-checked
against the published versions.

## Crate metadata inventory

All six library crates (`lumen`, `lumen-core`, `lumen-view`,
`lumen-router`, `lumen-material`, `lumen-web`) have identical metadata
shape in their `crates/<name>/Cargo.toml`:

| Field | Present? | How |
|---|---|---|
| `name`, `description` | yes | per-crate, e.g. facade: "Lumen: a performance-first Rust web frontend framework." |
| `version` (0.1.0), `edition` (2021), `license` (MIT) | yes | inherited: `*.workspace = true` from `[workspace.package]` in root `Cargo.toml`; `LICENSE` file exists at workspace root |
| `rust-version` ("1.74") | **no (per crate)** | defined in `[workspace.package]` but **no crate inherits it** — each crate inherits only version/edition/license |
| `repository`, `homepage`, `documentation` | **no** | absent in all 6; `git remote -v` is also empty, so a real URL cannot be filled in yet |
| `readme` | **no** | no field, and no `crates/*/README.md`; root `README.md` sits outside every package directory |
| `keywords`, `categories`, `authors` | **no** | absent in all 6 |
| `[package.metadata.docs.rs]`, `docs.rs.toml` | **no** | absent everywhere (no [package.metadata.docs.rs] in any `Cargo.toml`, no `docs.rs.toml` at root) |
| features | none defined | only `web-sys` dependency features in `lumen-router`/`lumen-web` (`cfg(wasm32)` deps with versions `0.3`/`0.2` — those are fine) |
| `publish` | not set anywhere | incl. `examples/demo` (`lumen-demo`, binary/`cdylib` example crate — see issue 7) |

`cargo package` confirms the gap verbatim:

```text
warning: manifest has no documentation, homepage or repository
  |
  = note: see https://doc.rust-lang.org/cargo/reference/manifest.html#package-metadata for more info
```

Packaged file lists (`cargo package -p lumen-core --list` and
`-p lumen --list`, both exit 0) contain `Cargo.toml`, `src/lib.rs` and
tests — **no `README.md` and no `LICENSE`** in the tarball, because
both live at the workspace root, outside the package directories.

## Issues list

### Blockers

1. **Path-only dependencies make every crate except `lumen-core`
   unpublishable (hard blocker).** `lumen` depends on all five sibling
   crates with `{ path = "../…" }` and no `version`; `lumen-view`,
   `lumen-material`, `lumen-router`, `lumen-web` likewise depend on
   path-only siblings. Verified:
   `cargo package -p lumen --allow-dirty --no-verify` → exit 101:

   ```text
   error: failed to verify manifest at `/root/projects/lumen/crates/lumen/Cargo.toml`
     Caused by:
       all dependencies must have a version requirement specified when packaging.
       dependency `lumen-core` does not specify a version
   ```

   docs.rs only documents crates that exist on crates.io, so until
   each dependency gains `version = "0.1.0"` next to its `path` (and
   the crates are published bottom-up: core → view/router/material/web
   → facade), there is nothing for docs.rs to build. Fix is a
   `Cargo.toml`-touching follow-up ticket per `AGENTS.md` rule 1.

2. **No repository URL exists to publish with.** `git remote -v` is
   empty and `repository`/`homepage`/`documentation` are unset in all
   six manifests (cargo warning above). Not a compile blocker, but
   crates.io/docs.rs pages would ship without source links, and the
   values cannot be invented in a ticket — they wait on the repo
   actually being hosted.

### Medium

3. **docs.rs will document the native stub, not the WASM API.**
   `lumen-web::mount` has two `cfg` variants: the real WASM signature
   `mount(view, container: &web_sys::Element)` (`crates/lumen-web/src/lib.rs:24`,
   `cfg(target_arch = "wasm32")`) and the native fallback
   `mount(view, _container: &str)` (line 35). A default Linux doc build
   therefore shows facade users the `&str` signature — misleading for a
   framework whose renderer is WASM-only, and the facade re-exports it
   as `lumen::mount`. There is no `[package.metadata.docs.rs]` config
   anywhere (and no `docs.rs.toml`) to state targets explicitly.
   Follow-up options: accept and document the divergence in the
   `lumen-web` crate docs, or pin an explicit docs.rs target config in
   a ticket that also verifies the WASM doc build (not run here).

4. **No per-crate READMEs → empty crates.io/docs.rs landing pages.**
   `description` and the MIT SPDX license are present (good), but the
   packaged tarballs contain no `README.md`/`LICENSE` (verified via
   `cargo package --list` above), so the rendered crate pages would
   show no overview text. The root `README.md` is a good text — it
   just is not inside any package. Follow-up: per-crate `README.md`
   (or a `readme =` path that survives packaging — verify with
   `cargo package --list` in that ticket, do not assume).

5. **MSRV is declared but never inherited.** `[workspace.package]`
   sets `rust-version = "1.74"`, yet no crate's `[package]` table has
   `rust-version.workspace = true` (checked all six). Result: no MSRV
   on the published metadata. One-line-per-crate follow-up; note this
   is a `Cargo.toml` ticket like issue 1 and can ride along with it.

6. **~45 public items have no doc comment; no `missing_docs` lint.**
   Heuristic scan (public item whose preceding lines carry no `///`):
   `lumen-router` 12, `lumen-view` 11, `lumen-material` 11 across its
   files, `lumen-core` 5, `lumen-web` 2 (the two `mount` variants),
   facade 0 — e.g. `Signal::set`/`update`, `Computed::new`, `Params`,
   `Router::resolve`/`push`/`back`, most `lumen-view` builders, `card`,
   `app_bar`, `chip`. No `lib.rs` sets `#![warn(missing_docs)]`, so
   nothing flags new undocumented API. Not a docs.rs blocker (the
   strict build above passes because the lint is off), but it is the
   difference between "builds" and "readable on docs.rs". Follow-up
   per crate file (one-file rule), enabling the lint crate by crate.

### Low

7. **`lumen-demo` would be swept into a workspace publish.**
   `examples/demo/Cargo.toml` has no `description` and no
   `publish = false`; a future `cargo publish --workspace` would try
   to publish the demo. Set `publish = false` in a Cargo.toml ticket.

8. **Three module docs are stale ("unwired stub") while the modules
   are wired.** `crates/lumen-material/src/checkbox.rs:1` ("no `mod`
   declaration in `lib.rs` yet"), `switch.rs:1-2` ("not yet declared"),
   and `crates/lumen-view/src/each.rs:1-5` ("NOT wired yet … Cargo does
   not compile this file") all contradict their `lib.rs`, which declare
   `pub mod checkbox;` / `pub mod switch;` / `pub mod each;`. These
   texts would be published verbatim on docs.rs. One doc-comment edit
   per file, each its own ticket.

9. **Facade doctest bypasses the facade.** The example in
   `crates/lumen/src/lib.rs:7-13` imports `lumen_core::signal` and
   `lumen_view::{el, render_to_string}` instead of the re-exported
   `lumen::{signal, el, render_to_string}` (root `README.md` shows the
   facade form). It passes everywhere today, but on docs.rs it only
   works once issue 1 is fixed and the siblings are real published
   dependencies — and as the landing-page example it undersells the
   facade. Rewrite in a `lib.rs` doc ticket.

### Informational (no action needed)

- `lumen-web` sets `crate-type = ["cdylib", "rlib"]`; the `rlib` keeps
  rustdoc working (verified: workspace doc build generated its pages).
- Every crate-level and submodule file already has `//!` docs, and
  the facade's 21-line `lib.rs` documents priorities/API in one
  doctest-backed example — a sound landing page once publishable.
- `web-sys`/`wasm-bindgen` deps in `lumen-router`/`lumen-web` are
  properly versioned and `cfg(wasm32)`-gated, so they do not obstruct
  the native docs.rs build (verified by the strict workspace build).

## Suggested follow-up ticket order (none done here)

1. **Publishability (Cargo.toml ticket):** add `version = "0.1.0"`
   beside every intra-workspace `path` dep (5 in `lumen`, 1–2 in each
   sibling) + `rust-version.workspace = true` per crate (issue 5) +
   `publish = false` for `lumen-demo` (issue 7). Gate:
   `cargo package -p lumen --allow-dirty --no-verify` exits 0.
2. **Metadata (same or next Cargo.toml ticket):** `repository`/
   `homepage`/`documentation` once a remote exists (issue 2),
   `keywords`/`categories` (e.g. GUI/framework categories — pick in
   that ticket), per-crate `README.md` (issue 4).
3. **Doc honesty (one file per ticket):** `mount` cfg divergence note
   (issue 3), stale stub headers (issue 8), facade example via
   `lumen::` (issue 9), then `missing_docs` per crate (issue 6).
4. **First publish, bottom-up:** `lumen-core` → `lumen-view`,
   `lumen-router`, `lumen-material`, `lumen-web` → `lumen`; then
   re-run the strict commands in the table above against the
   published versions and confirm docs.rs builds each page.
