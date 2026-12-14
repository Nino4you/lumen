# Code coverage: options, effort, staged recommendation

Status: **idea/proposal only** (ROADMAP_100 #75) — nothing is installed,
configured, or gated by this document. No `Cargo.toml`, lib, or CI file
changes belong to this ticket (`AGENTS.md` rule 1: one file per ticket;
each stage below is its own follow-up ticket).

Goal: find untested lines/branches in the native code before adding
tooling weight. Priorities stay **Performance > Readability > Design** —
coverage runs are optional, manual, and never part of the default
`cargo test` path in `docs/ci-local.md`.

## Current state (verified 2026-12-14)

| Fact | Evidence |
|---|---|
| No coverage tooling yet | `cargo llvm-cov` and `cargo tarpaulin` both report `no such command`; the `llvm-tools` rustup component is not installed; no coverage config, no `.github/workflows/`, no `.gitignore` in the repo |
| Toolchain | Local `rustc`/`cargo` 1.99.1 (LLVM 23.1.1), host `aarch64-unknown-linux-gnu`; workspace MSRV `rust-version = "1.74"`, edition 2021 (`Cargo.toml`) |
| Size | 6 workspace crates + `examples/demo` (`lumen-demo`); ~1,698 lines under `crates/*/src/` |
| Tests today | 169 `#[test]` total: 137 integration tests in `crates/*/tests/` + 32 inline in `src/`. Per crate: `lumen-view` 70, `lumen-router` 34, `lumen-material` 30, `lumen-core` 22, `lumen-web` 11, `lumen` 1 |

Per-crate table (src lines / test functions):

| Crate | `src/` lines | Tests (integration + inline) | Native-coverage caveat |
|---|---:|---:|---|
| `lumen-core` | 295 | 18 + 4 | none — pure native logic, best first candidate |
| `lumen-view` | 563 (`lib.rs` + `each.rs`) | 55 + 15 | generics/macros inflate instantiation counts |
| `lumen-router` | 198 | 30 + 4 | `#[cfg(target_arch = "wasm32")]` location helpers never run natively |
| `lumen-material` | 509 (4 files) | 22 + 8 | none significant |
| `lumen-web` | 112 | 11 + 1 | most of the file is `cfg(wasm32)` DOM code; its tests run against the `cfg(not(wasm32))` native stubs, so a low number here is expected, not a bug |
| `lumen` (facade) | 21 | 1 + 0 | re-exports only |

Consequence of the last column: **never gate on one workspace-wide
percentage.** WASM-only lines depress any native number structurally.
Report per crate, and treat `lumen-web`'s WASM branches as "not
measurable natively", not "untested" (they are exercised, if at all, by
the WASM build in `docs/wasm-build-check.md`).

## Options compared

Effort key: XS < 1 h, S 1–4 h, M 0.5–1 day, L > 1 day (setup + first
trustworthy run, one-time; per-run cost listed separately).

| # | Option | Extra install | Accuracy | Setup effort | Per-run cost | Verdict |
|---|---|---|---|---|---|---|
| A | Test inventory only (`cargo test -- --list` counts per crate) | none | counts tests, not executed lines | XS (~0.5 h) | ~1 min | **Stage 0 — do now** |
| B | Manual `-C instrument-coverage` + `llvm-profdata`/`llvm-cov` from the `llvm-tools` rustup component | rustup component only (ships with the toolchain version, no crates.io binary to compile or pin) | same LLVM source-based engine as `cargo-llvm-cov`: line/region/function | S (2–4 h) | instrumented rebuild dominates; minutes on this codebase | **Stage 1 — first real numbers** |
| C | `cargo-llvm-cov` wrapper | `cargo install cargo-llvm-cov --locked` (compile it; current releases need a recent rustc to *install*, e.g. 1.87+) | same engine as B, plus HTML/LCOV/Cobertura export, `--fail-under-lines/-functions`, per-file thresholds, `cfg(coverage)` handling, test-binary discovery | S–M (3–6 h incl. install + config) | minutes | **Stage 2 — adopt when B is run more than once or twice** |
| D | `cargo-tarpaulin` | `cargo install cargo-tarpaulin --locked` (heaviest install of the list) | line coverage via tracing; ptrace engine is Linux/x86_64, LLVM engine elsewhere | M–L | slow: ptrace tracing serialises execution; can also need ptrace permissions in containers | **Rejected for now** (see below) |
| E | Hosted upload (Codecov uploader etc.) on top of C's Cobertura/LCOV | CI + external account/service | same data, adds PR comments/dashboards | M (0.5–1 d, and there is no CI workflow in the repo yet) | upload per run | **Stage 3, optional, deferred** |
| F | Nightly-only levers (`#[coverage(off)]`, doc-test coverage via `-Z persist-doctests`) | nightly toolchain | — | — | — | **Not now**: MSRV/stable policy; revisit only if a specific file needs exclusion |

Why D is out on this machine specifically: the local host is
`aarch64-unknown-linux-gnu`. Tarpaulin's default ptrace backend targets
Linux x86_64; on aarch64 it falls back to its LLVM engine — i.e. the
heavy tracing tool collapses into option B/C's engine without B's
simplicity. It becomes interesting again only on an x86_64 Linux CI
runner where LLVM tools are unavailable, which is not the plan.

Why B before C: B reuses the exact LLVM engine C wraps. The work C
saves is mechanical (finding test binaries, merging `.profraw` files,
separate target dir) — worth paying for only once the manual run has
proven anyone looks at the numbers. B also has no version to pin:
the `llvm-tools` component is version-matched to the installed rustc
(the rustc book requires `llvm-cov`'s LLVM version to match the
compiler's), whereas a `--locked` `cargo-llvm-cov` install must be
rebumped alongside future toolchains and cannot be installed by the
MSRV 1.74 toolchain at all (coverage would run on the current
toolchain only, never in an MSRV job).

## Option details

### A. Test inventory (Stage 0, no tooling)

```bash
cargo test --workspace -- --list   # count per crate/binary
grep -rn '#[test]' crates/*/tests crates/*/src | wc -l   # today's 169
```

What it buys: a baseline "where are the tests" map (the table above),
and the cheapest regression signal — a new `src/` file with zero tests
in its crate stands out in review. What it does not buy: executed-line
truth (a test can run without asserting on a branch; 169 tests over
~1,700 lines says nothing about branch coverage). Zero installs,
zero files changed if run by hand.

### B. Manual LLVM source-based coverage (Stage 1)

Per the rustc book, `RUSTFLAGS="-C instrument-coverage"` makes rustc
emit profile counters; `llvm-profdata merge` indexes the `.profraw`
files; `llvm-cov report/show/export` renders summaries, per-line
detail, or LCOV. Sketch of the first manual run (a follow-up ticket
turns this into a checked-in script; this doc changes no code):

```bash
rustup component add llvm-tools-preview   # `llvm-tools-<host>` on current toolchains; not installed here yet
LLVM_BIN="$(rustc --print sysroot)/lib/rustlib/$(rustc -vV | awk '/^host:/{print $2}')/bin"

export CARGO_TARGET_DIR="$PWD/target/coverage"          # never mix with normal builds
export RUSTFLAGS="-C instrument-coverage --cfg coverage"
export LLVM_PROFILE_FILE="$PWD/target/coverage/profraw/%m_%p.profraw"

cargo test -p lumen-core --tests   # --tests excludes doc-tests (see pitfalls)
"$LLVM_BIN/llvm-profdata" merge -sparse target/coverage/profraw/*.profraw \
    -o target/coverage/coverage.profdata
"$LLVM_BIN/llvm-cov" report --summary-only --ignore-filename-regex='/.cargo/registry' \
    --instr-profile=target/coverage/coverage.profdata \
    --object <test-binaries-from-the-"Running"-lines>   # automate via `cargo test --message-format=json | jq` later
"$LLVM_BIN/llvm-cov" show ...      # same objects + --show-line-counts-or-regions for per-line detail
```

Effort honesty: the commands are short, but the first run is not
"5 minutes" — expect 2–4 h for choosing the object list, excluding
registry/demo sources, separating the profile dir, and sanity-checking
that numbers move when a test is deleted. Runs after that are minutes
(one full instrumented rebuild per `CARGO_TARGET_DIR`).

### C. cargo-llvm-cov (Stage 2, the "heavy" wrapper — deferred, not rejected)

```bash
cargo +stable install cargo-llvm-cov --locked
cargo llvm-cov --workspace --lcov --output-path lcov.info   # or --html
cargo llvm-cov --workspace --fail-under-lines <baseline>    # ratchet, see below
```

What the install buys over B: automatic target-dir isolation and
rustc-wrapper bookkeeping, test-binary discovery for every target
kind, `.profraw` merging, one-flag LCOV/HTML/Cobertura/JSON export,
and built-in `--fail-under-lines/-functions/-file-lines` gates.
Cost: a compiled external binary to keep current, and it must be
installed with a recent toolchain (not MSRV 1.74). That is a fair
price — once B has shown the report is actually read.

### D/E/F

Covered in the table above; no further detail needed until their
stage triggers fire.

## Recommendation: staged

**Stage 0 — inventory only (now, XS).** This document is the deliverable.
Optionally, a follow-up one-file ticket adds the per-crate test-count
table to the PR checklist habit: "new code in `crates/<x>/src` — which
test in `crates/<x>/tests/` exercises it?" No percentage, no gate.

**Stage 1 — manual LLVM numbers, per crate (S, 2–4 h, one follow-up
ticket for script + baseline).** Run option B first for `lumen-core`
and `lumen-view` (pure native logic, most tests, no `cfg(wasm32)`
distortion). Record the resulting per-crate line percentages as a
baseline table in this file. Exclusions from day one: registry
dependencies (`--ignore-filename-regex='/.cargo/registry'`), the demo
example, and doc-tests. No failure gate yet — a number nobody has
baselined must not block merges.

**Stage 2 — automate the proven run (S–M, 3–6 h, its own ticket).**
Trigger: Stage 1 has been run at least twice, or the manual object
list annoyed someone once. Switch to option C pinned with `--locked`,
emit LCOV, and gate as a **ratchet, not an absolute**: fail only when
a touched crate drops below its recorded baseline (adjusted by
explicit baseline edits in review). Absolute targets like "80 %"
would punish `lumen-web` for its WASM-only lines and invite
test-padding; a ratchet forbids silent backsliding without either
problem. This stage also needs its own tickets for a `.gitignore`
entry (`target/` is currently unignored — `.profraw`/HTML artifacts
must never be committed by accident) and, eventually, a CI workflow
(none exists yet; `docs/ci-local.md` is local-only).

**Stage 3 — hosted dashboard (M, optional).** Trigger: a CI workflow
exists and somebody wants PR-level coverage comments. Upload C's
Cobertura/LCOV to a hosted service. Deferred until then: it uploads
source-derived reports to a third party and adds an account to
maintain, for data Stage 2 already produces locally.

Explicitly not recommended at any stage: installing tarpaulin here
(option D), naming a workspace-wide percentage, or adding coverage
to the default `cargo test` / `ci-local.md` sequence — instrumented
builds are slower and live in a separate target dir by design.

## Pitfalls to keep in the baseline honest

- **Coverage ≠ quality.** 169 tests can still assert weakly. A high
  percentage only proves lines ran. Pair Stage-1 numbers with review,
  not with a target value.
- **WASM-only code reads as uncovered natively** (`lumen-web` DOM code,
  `lumen-router` location helpers). Per-crate reporting (above) is the
  mitigation; do not "fix" it by deleting tests or excluding files
  silently — if a file is excluded, the exclusion is written here.
- **Generics/macros:** functions instantiate per concrete type.
  Summary mode (`--summary-only`) for the headline number;
  `--show-instantiations` only for drill-down in `lumen-view`.
- **Doc-tests excluded in Stage 1:** including them needs nightly
  `-Z unstable-options --persist-doctests`; not worth a second
  toolchain for doctest coverage.
- **Toolchain/version match:** `llvm-cov`/`llvm-profdata` must match
  rustc's LLVM (check `rustc --verbose --version`); another reason
  the rustup component (option B) beats a distro LLVM package.
- **`#[coverage(off)]` is nightly-only** (`#![feature(coverage)]`), so
  there is currently no stable per-function exclusion lever; if a
  false-positive-heavy helper appears, the Stage-1 mitigation is the
  ignore-regex, recorded in this file.
- **Artifacts:** `.profraw`, `.profdata`, `lcov.info`, HTML reports
  stay under `target/coverage/` (untracked); nothing coverage-related
  is committed until the Stage-2 `.gitignore` ticket lands.

## Suggested follow-up tickets (not done here)

1. Stage 1 script (one new file, e.g. `scripts/coverage.sh`) + first
   `lumen-core`/`lumen-view` run; baseline table appended to this doc.
2. `.gitignore` for coverage artifacts (one file).
3. Stage 2 adoption: pinned `cargo-llvm-cov` run + ratchet rule
   documented here; CI workflow is a separate ticket whenever CI
   itself gets one.
