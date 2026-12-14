# Breaking Changes in 0.x: Announcement and Migration

Status: policy for all future releases. No code is changed by this
document.

Snapshot: workspace version `0.1.0` (`Cargo.toml`,
`[workspace.package]`), shared by every crate via
`version.workspace = true`. This checkout has no `CHANGELOG.md`, no
git tags, and no `#[deprecated]` uses yet, so the channels below are
prescribed from now on, not descriptions of existing files. Sources:
`AGENTS.md` rules 1–4 and 7, `docs/api-naming.md` (cost ratings and
the phased migration plan in §5), `docs/wasm-errors.md` (the
`try_mount` bridge), `docs/roadmap-0.2.md` (release-infra scope).

## 1. Versioning rule in 0.x

Cargo's 0.x semantics apply: while the major version is `0`, a
**minor bump may break** and a **patch bump must not**.

| Change | Bump | Example in this codebase |
|---|---|---|
| Remove or rename a public item | minor | removing `switches`, `onclick` |
| Change a public signature, return type, or trait bound | minor | `mount(...) -> Mount` becoming `-> Result<...>` |
| Add a variant to a public enum matched exhaustively downstream | minor | new `View` / `ButtonVariant` variant |
| Change observable behaviour with no signature change | minor | router percent-decoding, SSR output strings, signal notify semantics |
| Remove/rename a Cargo feature, raise MSRV (`rust-version = "1.74"`) | minor | dropping a feature flag |
| Add a fn/method/type/alias, deprecate without removing | patch or minor | adding `switch`, `on_click`, `bound_text` |
| Fix a bug to match the documented contract | patch | escaping fix where docs already promised it |
| Parameter-name tidy in a pub signature | patch | `sig` → `signal` (names are docs, not API) |

When in doubt, classify as breaking. A behavioural change that
existing tests, snapshots, or user code visibly depend on is
breaking even if the signature is untouched.

Not public API, therefore cheap to change: unwired stub files
(`docs/api-naming.md` §1.7) before their `mod` wiring ticket. The
moment a stub is wired it becomes ordinary public API under this
policy and `AGENTS.md` rule 7.

Protected names (`signal`, `Effect`, `el`, `text`,
`render_to_string`, `Palette`, `button`, `batch`, and the freeze
list in `docs/api-naming.md` §5 Phase 0) are not rename/removal
candidates in ordinary tickets. Changing one needs an explicit,
separately ticketed breaking release that overrides rule 7 for
that item, with the migration documented before removal (§3).

## 2. Default migration path: alias, deprecate, then remove

Hard renames in a single step are not the default. The default is
the three-step path already used in `docs/api-naming.md` §5:

1. **Add** the canonical replacement (new name, new method, or a
   fallible/`try_*` bridge such as `try_mount` next to a panicking
   `mount`). The old item keeps working unchanged.
2. **Deprecate** the old item in a published release: it becomes a
   thin delegating shim marked
   `#[deprecated(since = "0.N", note = "use <replacement>")]`, and
   internal call sites, `examples/demo`, and doc examples migrate
   to the new spelling.
3. **Remove** the old item in a later minor release — never in the
   same release that deprecated it, and only after it has been
   deprecated for at least one intervening minor release.

Each step is its own ticket touching one file (`AGENTS.md` rule 1);
wiring (`mod`, re-exports in `lib.rs`) is an explicit integration
ticket (rule 3), never bundled into the additive step.

**Exception:** where no shim is possible (renaming an enum variant
such as `View::Dynamic`, changing a payload type), the change may
land directly in a minor release, but only with the full
announcement and migration entry in §3 written in the same release
— including a before/after snippet per call-site shape and a
search pattern (grep terms) for finding affected code.

**Shortened window:** if the old API is unsound or actively wrong
(incorrect escaping, silent data corruption), the deprecation
window may be shortened, but the bump stays minor, the changelog
entry is prominent, and the rationale is stated. Silent fixes are
not permitted at any bump level.

## 3. Announcement channels

The canonical announcement lives in-repo, in this order:

1. **`CHANGELOG.md`** (repo root; created by the first ticket that
   deprecates or breaks anything): an entry under the target
   version, in a `### Breaking changes` or `### Deprecated`
   section, using the template in §4.
2. **Rustdoc:** `#[deprecated(since, note)]` on the item itself, so
   the compiler warns at every affected call site.
3. **Docs:** any page in `docs/` or `README.md` that shows the old
   spelling is updated or carries a migration note in the same
   release cycle.

GitHub Releases/tags, if they exist by then, mirror the changelog;
they are never the only announcement. Because all crates share one
workspace version, a minor bump moves every crate's version even
when only one breaks — the changelog entry must name the affected
crates explicitly.

## 4. Changelog entry template

One entry per breaking or deprecated item; no entry, no release.

```markdown
### Breaking changes

- **`lumen-material::switches` removed** (deprecated in 0.2).
  Use `switch` instead: `use lumen::material::switch;`
  Migration: replace `switches(` with `switch(`; signatures are
  identical, so this is a mechanical rename. Affected crates:
  `lumen-material`, `lumen` (re-export).
```

Required fields per entry: item (full path), since/deprecated-in
version, replacement, concrete migration steps (or "no workaround;
the change is …"), and affected crates. For behavioural breaks,
state the old and new behaviour in one sentence each.

## 5. Release checklist

### Classify (before any code ticket)

- [ ] Change classified per §1 (breaking / deprecation / additive /
      patch) and the classification written into the ticket.
- [ ] Occurrence count re-measured (word-boundary grep over `*.rs`,
      as in `docs/api-naming.md`) and cost rated; high-cost items
      get the alias path, not a hard rename.
- [ ] Bridge possible? If yes, removal is scheduled for a minor
      release after an intervening deprecation release (§2).
- [ ] If the item is on the rule-7/Phase-0 freeze list, an explicit
      override decision is recorded in the ticket.

### Implement (additive step)

- [ ] Replacement added without changing the old item's behaviour.
- [ ] Tests for the new item in `crates/<crate>/tests/<name>.rs`
      (rule 2); `cargo test -p <crate>` green and reported (rule 4).
- [ ] Wiring (`mod`/re-export) done only in its own integration
      ticket (rules 1, 3).

### Announce (deprecation or breaking release)

- [ ] `#[deprecated(since = "0.N", note = …)]` on the old item, or
      the breaking entry in `CHANGELOG.md` if no shim is possible.
- [ ] Changelog entry per §4 naming affected crates and migration.
- [ ] Internal call sites, `examples/demo`, and doc examples
      migrated; no remaining internal uses of the deprecated item.
- [ ] Version bumped accordingly: minor for breaking/deprecation
      releases, patch only for non-breaking. Workspace version is
      the single source — no per-crate version edits.

### Remove (later minor release)

- [ ] At least one minor release has shipped with the deprecation.
- [ ] Occurrences re-counted; only the deprecated shim remains.
- [ ] Item removed; `CHANGELOG.md` "Breaking changes" entry with
      the completed migration path (§4).
- [ ] `cargo test --workspace` green; wasm32 build checked if
      `lumen-view`/`lumen-web` public API changed
      (`docs/wasm-build-check.md`); failures reported honestly
      (rule 4).

## 6. Summary

In 0.x, breaking changes ride minor bumps, are announced in
`CHANGELOG.md` plus rustdoc deprecation warnings, and normally
follow add → deprecate → remove across at least two minor
releases. Hard breaks without a shim are the exception and carry
a written migration path in the breaking release itself.
