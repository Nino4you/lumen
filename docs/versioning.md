# Versioning — SemVer policy for 0.x

Policy for the Lumen workspace while it is pre-1.0. Current state:
workspace version `0.1.0`, edition 2021, MSRV Rust `1.74` (root
`Cargo.toml`, `[workspace.package]`). No release has been tagged yet
(`CHANGELOG.md`, `[Unreleased]`). This document governs `0.x.y` only;
leaving 0.x is a separate decision (see "Towards 1.0").

Priorities remain **Performance > Readability > Design** (`AGENTS.md`).
Nothing here licenses renaming or removing public API outside an
intentional breaking release (`AGENTS.md` rule 7).

## 1. Version numbers in 0.x

Semantic Versioning for `0.y.z`: the minor component `y` carries the
breaking-change signal, the patch component `z` carries compatible
fixes. This is also how Cargo interprets a caret requirement on a 0.x
version: `"0.1"` admits `>=0.1.0, <0.2.0`, so a downstream crate can
take `0.1.9` automatically but never `0.2.0`.

| Bump | Meaning | Allowed contents |
| --- | --- | --- |
| `0.y.z -> 0.(y+1).0` (minor) | Breaking release | Any breaking change (Section 3), headline features and new public API, MSRV raise, edition change. Prereleases of the milestone (`0.2.0-alpha.1`, ...) belong here. |
| `0.y.z -> 0.y.(z+1)` (patch) | Compatible fix release | Bug fixes, security fixes, performance work with unchanged documented semantics and output, documentation. No new public API, no MSRV raise, no observable behaviour change. |
| `0.y.z -> 1.0.0` | Exit from 0.x | Separate explicit decision, not a routine bump (see "Towards 1.0"). |

Rules that apply to every bump:

- **No new public API in a patch release.** Additions, however small,
  wait for the next minor bump, where they can be reviewed and
  changelogged as one milestone. (Purely additive *and* needed to fix a
  security hole is the only exception, and it is still a minor bump
  with a changelog entry.)
- **A released version number is never reused or redefined.** A yanked
  or withdrawn `0.y.z` stays withdrawn; the fix ships as `0.y.(z+1)`
  (or the next minor, if it breaks anything).
- **Effect beats intent when classifying.** A bug fix that changes
  observable behaviour downstream code could rely on is a breaking
  change, however wrong the old behaviour was. It ships as a minor
  bump with a `BREAKING` changelog entry.
- Prerelease suffixes (`-alpha`, `-beta`, `-rc`) sort before the
  release and are matched by Cargo only when the requirement names a
  prerelease; do not pin end-user applications to them. Build metadata
  (`+...`) carries no precedence and is not used.

Downstream guidance that follows from the table: pin `"0.1"` (or
whatever the current minor is) to absorb patches automatically, and
treat every minor upgrade as a review step, not an automatic one.

## 2. Workspace version sync

### Current state (verified)

All seven workspace packages inherit their version from the single
source in the root manifest: root `Cargo.toml` sets
`[workspace.package] version = "0.1.0"`, and every member manifest
declares `version.workspace = true` (plus `edition` and `license`
inherited the same way):

| Package | Manifest | Published API promise |
| --- | --- | --- |
| `lumen` | `crates/lumen/Cargo.toml` | Yes — facade re-exports (Section 3.1) |
| `lumen-core` | `crates/lumen-core/Cargo.toml` | Yes |
| `lumen-view` | `crates/lumen-view/Cargo.toml` | Yes |
| `lumen-router` | `crates/lumen-router/Cargo.toml` | Yes |
| `lumen-material` | `crates/lumen-material/Cargo.toml` | Yes |
| `lumen-web` | `crates/lumen-web/Cargo.toml` | Yes |
| `lumen-demo` | `examples/demo/Cargo.toml` | No — example application; inherits the version only so the whole workspace builds in lockstep |

Lockstep is not cosmetic: `lumen` re-exports types from the other
crates (e.g. `lumen::Signal` *is* `lumen_core::Signal`), so mixing
`lumen 0.2.0` with `lumen-core 0.1.0` downstream would produce two
incompatible copies of the same type. One version for the whole
workspace keeps type identity unambiguous.

### Rules

1. **One source of truth.** The version lives only in root
   `Cargo.toml` under `[workspace.package]`. No member manifest may
   hardcode its own `version = "..."` while the workspace is in 0.x.
2. **A bump is its own change.** Editing the version line is a
   release action performed in a dedicated release ticket that touches
   the root manifest, `Cargo.lock`, and `CHANGELOG.md` — never bundled
   silently into a feature or fix ticket (`AGENTS.md` rule 1 forbids
   touching `Cargo.toml` outside an explicit ticket).
3. **Intra-workspace dependencies must carry a matching version at
   publication time.** Today every internal dependency is path-only
   (e.g. `lumen-core = { path = "../lumen-core" }` in
   `crates/lumen-view/Cargo.toml`), which is correct for local
   development but is **not publishable**: a published manifest needs
   `version = "0.y"` next to the path so the registry resolves the
   matching sibling crate. Adding those requirements is part of the
   first publication/release ticket, not a side effect of this
   document. Until that ticket lands, do not claim crates.io readiness.
4. **Verify sync at release time**, e.g. from the repo root:

   ```bash
   grep -R "version.workspace" crates/*/Cargo.toml examples/demo/Cargo.toml
   cargo test --workspace
   ```

   Every member manifest must appear in the grep output, and the test
   run must be green (plus the wasm32 build from `docs/ci-local.md`
   when that target is installed). At publication time also run each
   crate's dry-run publish check.

## 3. Breaking changes in 0.x

Breaking changes are **allowed and expected** before 1.0 — that is
what the minor bump is for — but they are never silent, never in a
patch release, and never smuggled into an unrelated ticket.

### Release obligations for a breaking change

- Ship in a minor bump `0.(y+1).0` (Section 1).
- Changelog entry under the new version, marked `BREAKING`, with a
  migration note where a mechanical upgrade path exists.
- If an item must be removed rather than changed in place, deprecate
  first (Section 3.2).

### 3.1 What counts as breaking

Both the origin crates and the `lumen` facade re-exports are public
API; breaking either breaks downstream code.

| Category | Breaking examples in this workspace |
| --- | --- |
| Names and signatures | Renaming, removing, or changing the signature/generics/trait bounds of `signal`, `Effect`, `el`, `render_to_string`, `Palette`, `button`, `mount`, `each`, and every other `pub` item re-exported from `crates/lumen/src/lib.rs` or reachable as `lumen_<crate>::...` |
| Types | Removing/renaming/retyping a `pub` field; adding/removing/renaming a variant of a `pub` enum (`View`, `AttrValue`, `ButtonVariant`, `Scheme`, `TextPart`); adding a trait method without a default implementation; changing `Send`/`Sync`/auto-trait properties. No `#[non_exhaustive]` is used anywhere today, so every `pub` struct/enum is fully fragile: even *adding* a field or variant is breaking |
| Observable behaviour | `Signal` set/notify semantics (including same-value suppression), `batch` nesting, `Computed` chain propagation, `Effect` dispose/panic behaviour; SSR output of `render_to_string` (escaping, void elements, attribute order where observable); router match priority, trailing-slash and percent-decoding semantics; Material CSS class names and token values emitted from `Palette` (a visual change is still a break); `mount` panicking where it previously returned an error, or vice versa |
| Cargo-level | Raising the MSRV (Section 4), changing the edition, removing/renaming a feature flag once features exist, or raising a dependency floor (`wasm-bindgen`, `web-sys`) in a way that forces a downstream MSRV or API break |

Not breaking: private/internal refactors, documentation and comments,
tests and CI changes, performance work that preserves documented
semantics and output, deprecation warnings by themselves, and bug
fixes that restore documented behaviour without changing anything
observable (subject to the effect-beats-intent rule in Section 1).

Cheap classification check before any release: *Does downstream code
still compile unchanged? Does it produce the same output/behaviour?
Does it still build on the old MSRV?* One "no" means minor bump.

### 3.2 Deprecation in 0.x

Because a minor bump is cheap in 0.x, the deprecation cycle is short
but still two-step: mark the item `#[deprecated(since = "0.y.z", note =
"...")]` in one minor release, pointing at its replacement, and remove
it no earlier than the next minor release. Skipping the deprecation
step is reserved for soundness/security fixes and must be flagged
`BREAKING` in the changelog. Deprecating without a replacement is
allowed pre-1.0 only if the changelog says so explicitly.

## 4. MSRV — Rust 1.74 and bump rules

### Current state (verified, with gaps)

- Root `Cargo.toml` declares `rust-version = "1.74"` and
  `edition = "2021"` in `[workspace.package]`; documents such as
  `docs/ci-local.md` and `docs/linting.md` cite 1.74 as the MSRV.
- **Gap 1:** no member manifest inherits it. Members declare
  `version`/`edition`/`license` `.workspace = true` but *not*
  `rust-version.workspace = true`, so the 1.74 floor is a workspace
  declaration of intent, not an inherited per-crate setting. (Same
  shape as the `[lints] workspace = true` gap in `docs/linting.md`.)
- **Gap 2:** no recorded build or test run on toolchain 1.74 exists;
  snapshots were taken on `rustc 1.99.1`
  (`docs/linting.md`, `docs/coverage.md`). A green run on a newer
  toolchain proves nothing about 1.74.

### Rules

1. **Raising the MSRV is a breaking change.** It ships only in a
   minor bump, with a changelog entry naming the old and new floor.
   It never happens silently — including indirectly: updating a
   dependency (`wasm-bindgen`, `web-sys`, future crates) to a release
   that itself needs a newer Rust effectively raises our MSRV and
   follows this same procedure, even if the `rust-version` line is
   untouched. Verify by building on the MSRV toolchain, not by
   reading the lockfile.
2. **Lowering the MSRV is non-breaking** and may ship in a patch or
   minor release, but only with a documented green build+test run on
   the lowered toolchain. Never lower the declared floor on paper
   alone.
3. **A bump needs a written reason** in the changelog/release ticket:
   a dependency floor, a standard-library/language feature actually
   used, or a security/toolchain-support concern. "The development
   machine moved on" is not a reason; the toolchain used for
   development is not the MSRV.
4. **Code must stay within 1.74.** Library code (native and
   `cfg(target_arch = "wasm32")` paths in `lumen-web`/`lumen-router`)
   may only use language and standard-library features stabilised in
   Rust 1.74 or earlier. Post-1.74 features require the bump procedure
   below, in a minor release.
5. **Reconsider at every minor release; bump only when justified.**
   There is no automatic cadence tying the MSRV to current stable.
   1.74 dates from December 2023, so dependency pressure will grow;
   when it bites, procedure 6 turns it into an explicit, changelogged
   decision instead of silent drift.
6. **Bump procedure** (dedicated ticket, per `AGENTS.md` rule 1):
   1. Change `rust-version` in root `[workspace.package]` — and, to
      close Gap 1, add `rust-version.workspace = true` to every
      member manifest (six crates plus `lumen-demo`). This is the one
      sanctioned multi-manifest change, because a release ticket is
      explicit about it.
   2. Update every document that cites 1.74 (search first:
      `grep -Rn "1.74" docs/ README.md Cargo.toml`).
   3. Changelog entry: `BREAKING` / MSRV raised from X to Y, with the
      reason from rule 3.
   4. Ship as a minor bump `0.(y+1).0`.
   5. Verify and record the result: tests on the new MSRV toolchain
      *and* on current stable, plus the wasm32 build
      (`docs/ci-local.md` step 4). Example shape, after
      `rustup toolchain install <MSRV>`:

      ```bash
      cargo +<MSRV> test --workspace
      cargo build -p lumen-demo --target wasm32-unknown-unknown --release
      ```

7. **Edition changes ride along formally, not silently.** Moving off
   edition 2021 is also a minor-bump decision, changelogged
   separately from a numeric MSRV bump even if both land in the same
   minor release.

Until Gap 2 is closed by a real MSRV run (separate CI/tooling ticket —
see `docs/github-actions-draft.md`), treat 1.74 as *declared but
unverified*: do not use post-1.74 features, but do not claim the MSRV
is CI-enforced either.

## 5. Release checklist (0.x)

For every release, in order:

- [ ] Classify the diff per Sections 3.1/4: breaking? MSRV change?
      If either applies, this is a minor bump; otherwise patch.
- [ ] Bump only the `version` line in root `[workspace.package]`
      (minor bump resets patch to `0`). No hardcoded member versions.
- [ ] Refresh `Cargo.lock` (`cargo test --workspace` does this) and
      commit it with the bump.
- [ ] `CHANGELOG.md`: move `[Unreleased]` entries under
      `[0.y.z] - <date>`; mark breaking items and any MSRV change
      explicitly; note the deprecation target release if anything was
      deprecated.
- [ ] Gates from `docs/ci-local.md`: `cargo fmt --check`,
      `cargo clippy --workspace --all-targets`,
      `cargo test --workspace`, wasm32 build if the target is
      installed. Skipped is not passed — record what actually ran.
- [ ] Sync check from Section 2 rule 4; at publication time, add the
      matching `version = "0.y"` requirements to intra-workspace
      dependencies and run dry-run publish checks.

## 6. Towards 1.0

`1.0.0` is not a routine bump. It requires its own decision covering:
a public-API freeze/audit of all six library crates (ideally
with automated semver checking, which is not configured today), a
final MSRV decision with a verified MSRV run, and migration notes
from the last 0.x minor. From 1.0.0 the ordinary SemVer rules apply
(major = breaking, minor = additive, patch = fixes) and this document
is superseded. Until then: downstream treats minor upgrades as
review-required, and maintainers treat every minor bump as the
breaking-change vehicle defined above.

## Known gaps / follow-up tickets

This document changes no code (one file per ticket). Open follow-ups,
each its own ticket:

1. Inherit `rust-version.workspace = true` in all member manifests
   (Gap 1, Section 4) — naturally bundled with the next MSRV change
   or the first publication.
2. Add matching `version` requirements to intra-workspace
   dependencies so the crates are publishable (Section 2 rule 3).
3. Add a real MSRV CI/local gate that builds and tests on Rust 1.74
   (Gap 2, Section 4); until then the MSRV is declared, not enforced.
4. Configure automated public-API diffing (e.g. `cargo-semver-checks`)
   so the classification check in Section 3.1 is machine-verified
   instead of manual.
