# Fuzzing Plan: `Route::match_path` and `parse_query`

Status: plan only — no code, no new dependencies, no harness yet.
Scope: `crates/lumen-router/src/lib.rs` (`Route::match_path`, lines 26-48;
`parse_query`, lines 61-68; private helper `split`, lines 51-57).
Priorities follow `AGENTS.md`: **Performance > Readability > Design**.
Related decisions that can change the semantics fuzzed here:
`docs/percent-decoding.md` (not yet implemented in `lib.rs`) and
`docs/route-priority.md` (proposal only, concerns `Router::resolve`, not
this plan's scope).

## 1. Current surface (verified against `lib.rs`)

Both functions are pure functions of `&str` input. The crate contains no
`unsafe` (checked: no matches in `crates/lumen-router/`), so the realistic
risk classes are not memory safety but:

- panics on attacker-controlled strings (indexing, slicing on non-ASCII
  boundaries, future percent-decoder arithmetic),
- hangs or disproportionate allocation on very large inputs,
- silent semantic surprises (collapsed slashes, ignored pattern segments,
  duplicate-key overwrites) that callers may rely on or be bitten by.

| Function | Input trust | Output | Allocates today |
|---|---|---|---|
| `Route::new(pattern)` + `match_path(path)` | Pattern is developer-controlled (startup); path is attacker/browser-controlled (every request) | `Option<Params>` (`BTreeMap<String, String>`) | `split()` clones every segment of pattern and path into owned `String`s, even for static segments that mismatch immediately |
| `parse_query(qs)` | Attacker-controlled (query string) | `Params` | One owned `String` per key and value; duplicates are inserted then overwritten in order |

Current semantics the generators must be able to reach (`lib.rs:26-68`):

- `match_path` strips everything from the first `?` in the **path** only.
  `#` fragments are not stripped anywhere.
- `split()` trims `/` from both ends, splits on `/`, and drops empty
  segments. Leading, trailing, and repeated slashes therefore collapse on
  both pattern and path (`//users//42//` == `/users/42`).
- A pattern segment exactly equal to `*` captures all remaining path
  segments joined with `/` under the key `*rest` and returns immediately.
- A pattern segment starting with `:` captures exactly one present path
  segment under the name after the `:`.
- Any other pattern segment must equal the path segment exactly
  (case-sensitive, no percent-decoding, no `+`-to-space, `.`/`..`/backslash
  are ordinary characters). Without a wildcard, segment counts must match
  exactly after splitting, or the result is `None`.
- `parse_query` strips **all** leading `?` characters, splits on `&`,
  drops empty pieces, drops pieces without `=`, splits survivors on the
  **first** `=` only, and collects into a `BTreeMap` (sorted keys; for
  duplicate keys the last value wins). `;` is not a separator.

## 2. Goals and non-goals

Goals:

1. No panic, hang, or input-disproportionate allocation for any valid
   UTF-8 pattern, path, or query string, including empty strings, lone
   separators, NUL characters, and multi-byte characters.
2. Semantic invariants (Section 5) hold under generated inputs, so future
   work (percent-decoding, route priorities, the matcher rewrite sketched
   in `docs/router-perf.md`) cannot silently change routing behaviour.
3. Minimal counterexamples are captured as deterministic regression tests
   in `crates/lumen-router/tests/` (per `AGENTS.md` rule 2) before any fix.

Non-goals (separate tickets, separate plans):

- `Router::resolve` ordering and first-match semantics
  (`docs/route-priority.md`); fuzzing multi-pattern tables is deferred
  until that decision lands.
- Browser/WASM history code (`browser` module, `wasm32`-only).
- Deciding the quirks listed in Section 5.3/5.5. Fuzzing pins current
  behaviour; adjudicating whether a quirk is a bug is a design decision.
- Adding input length limits to the public API. None exist today; whether
  giant inputs are the caller's problem is an API decision, not a fuzz
  finding by itself.

## 3. `cargo-fuzz` vs `proptest`: decision

There is an important asymmetry. For 40 lines of safe, deterministic,
pure string code, the likely bugs are **wrong results and panics from
future edits**, not memory corruption. That favours property-based testing
with a semantic oracle first, and coverage-guided fuzzing second, as a
long-running panic/hang net and as a regression guard for the future
percent-decoder (a classic panic spot: `%` escapes and invalid UTF-8
sequences after decoding).

| Criterion | `proptest` | `cargo-fuzz` (libFuzzer) |
|---|---|---|
| Toolchain | Stable; runs under plain `cargo test` | Sanitizer builds need a nightly-capable toolchain (re-verify exact requirements at integration time); separate fuzz crate outside the workspace |
| Feedback | Random generation from strategies; no coverage guidance, so reach into deep branches depends on strategy design | Coverage-guided: mutations that reach new code are kept and combined; explores edge combinations humans did not enumerate |
| Strength | Semantic invariants and model-based oracles are first-class; failures shrink automatically to minimal cases | Finds panics, hangs, OOM, and (with sanitizers) memory errors over long campaigns; semantic assertions must be hand-coded inside the harness |
| Weakness here | Fixed case count per run; will miss rare crashes a guided fuzzer finds in hours | Per-run results are probabilistic and hard to gate in CI; minutes-long smoke runs catch little; seed corpus is opaque binary for structured inputs |
| CI fit | Merge-gating tier: deterministic seeds, bounded runtime, regression file committed to the repo | Scheduled/manual tier: nightly runs of tens of minutes per target, persisted corpus, not merge-blocking initially |
| Workspace impact | One dev-dependency in `crates/lumen-router/Cargo.toml` plus a test file | New `fuzz/` crate that must be excluded from the workspace; its `Cargo.toml` cannot be a member of the main workspace (which pins `rust-version = "1.74"` and a release profile with `panic = "abort"` — the fuzz build profile must be verified not to inherit abort-on-panic behaviour that would hide test failures) |

**Recommendation: phased hybrid.**

- **Phase 1 (do first): `proptest`** in `crates/lumen-router/tests/`.
  It fits `AGENTS.md` rule 2 without new modules, runs on stable in every
  `cargo test -p lumen-router`, and is where the invariant oracle
  (Section 5) gets written, adjudicated, and kept. If only one tool is
  ever adopted, it is this one.
- **Phase 2 (add later): `cargo-fuzz`** with one target per function
  (Section 7), reusing the same input shapes. Its job is explicitly
  narrower: panic/hang/OOM hunting over long nightly campaigns, plus a
  smoke check that the Phase-1 invariants still hold under mutated
  inputs. Corpus minimisation (`tmin`/`cmin` in cargo-fuzz) feeds
  Phase 1 regression tests.
- Rejected: `cargo-fuzz` only. Without the Phase-1 oracle it reduces to
  "does not crash", which is a weak claim for code whose failure mode is
  silently capturing the wrong parameter. Rejected: `proptest` only,
  forever. It cannot substitute for coverage-guided exploration once a
  percent-decoder adds byte-level branching.

## 4. Input model and generators

Pure-random strings are a poor primary generator here: most random paths
simply do not match any pattern, collapsing coverage to the first static
mismatch. Both phases therefore generate **structured strings from a
weighted token pool**, plus one dumb-string generator kept at low weight
purely as a no-panic smoke check.

### 4.1 Pattern generator (developer-controlled, still fuzzed)

A pattern is a sequence of 0-8 segments joined by `/`, with random
leading/trailing/repeated slashes. Segment kinds, weighted so the
interesting ones dominate:

- static words from a small pool (`users`, `new`, `files`, `a`, `42`,
  `a.txt`, `..`, `.`, `%2F`, `%00`, `a b`, `a+b`, a non-ASCII word),
- parameters: `:id`, `:name`, and the hostile variants `:`, `::id`,
  `:id:extra`, `:*rest` (lower weight),
- wildcards: `*` (mostly terminal, sometimes mid-pattern), `**`,
  `*rest` as literal segment text (lower weight).

Note the trust asymmetry: patterns are written by developers, so hostile
patterns matter mainly for "must not panic at startup with a weird route
table". Volume should favour hostile **paths** against sane patterns.

### 4.2 Path generator (attacker-controlled, fuzzed hardest)

Same segment pool as 4.1 but biased to static/parameter-shaped values,
plus: empty path, slashes-only, missing leading slash, trailing slash,
repeated slashes, a `?query` suffix (with `?`, `&`, `=` inside it),
`#fragment` suffix, percent escapes (`%`, `%2`, `%zz`, `%C3%28`), control
characters including NUL (U+0000 is legal in a Rust `String`), and
multi-byte characters at every position. Paths are generated
independently of patterns (to exercise `None` paths) and, in the
round-trip properties of Section 5.4, derived from the pattern and a
parameter assignment (to exercise `Some` paths).

### 4.3 Query generator

A sequence of 0-8 `&`-joined pieces, each piece being one of: `k=v` from
small key/value pools (keys deliberately repeated to force duplicate-key
cases; values containing `=`, `?`, `%2F`, `+`, spaces, non-ASCII),
a flag piece without `=`, an empty piece (leading/trailing/doubled `&`),
`=v` and `=` (empty key), with a random count (0-3) of leading `?`.

### 4.4 Sane subsets

Two generators are restricted to well-formed inputs for the round-trip
invariants (Section 5.4): patterns with unique non-empty parameter names,
`*` only as the final segment, no `?`/`#`/`%` anywhere; queries whose keys
contain no `&`, `=`, and do not start the string with `?`, and whose
values contain no `&`. Hostile generators (Sections 4.1-4.3 unrestricted)
serve the no-panic and characterisation invariants.

### 4.5 Size discipline

Default generated components are capped at roughly 1 KiB total so each
case is cheap and minimisation converges fast. Oversized-input behaviour
(hundreds of segments, 100k-char segments, thousands of duplicate query
keys) is a separate, manually seeded tier (Section 6.3), never the
default corpus: wall-clock assertions belong in benchmarks, not in
merge-gating tests, where they flake.

## 5. Invariants

Invariants are split into two tiers. **Intended** invariants describe the
documented contract (`lib.rs` doc comments, `docs/tutorial.md`, existing
tests); a failure is a bug. **Characterisation** invariants pin today's
actual behaviour where the contract is silent or surprising; a failure
means "behaviour changed — adjudicate", not automatically "fix the code".
Encoding the implementation's own logic as the oracle would make every
property tautological, so oracles must be written from the contract
(segment lists, first-`=` split, last-value-wins) independently of the
implementation's loop structure.

### 5.1 Universal (both functions)

- U1. No panic for any generated valid UTF-8 input, including empty
  strings, strings of only separators, NUL/control characters, and
  multi-byte characters adjacent to `/`, `?`, `&`, `=`, `:`, `*`, `%`.
- U2. Determinism and purity: identical inputs give identical outputs on
  repeated calls; one `Route` reused across many paths behaves exactly
  like a fresh `Route` per path (`match_path` mutates nothing).
- U3. Output keys and values contain no invented characters: parameter
  values are verbatim path segments; query keys/values are verbatim
  substrings of the input (the only synthesised strings are parameter
  names from the pattern and the `*rest` key).

### 5.2 `match_path` — intended

- M1. Static fidelity: if the result is `Some`, every non-parameter,
  non-wildcard pattern segment equals the corresponding (post-split)
  path segment exactly, case-sensitively.
- M2. Parameter fidelity: a `:name` segment captures exactly one present
  path segment; the captured value is non-empty and contains no `/`.
- M3. Length rule: without a `*` segment, `Some` requires the pattern and
  path segment counts (after empty-segment removal) to be equal; a
  missing segment or an extra segment yields `None`.
- M4. Terminal wildcard: for a pattern ending in `/*` (or a lone `*`
  segment at the end), the result is `Some` iff all segments before the
  wildcard match; `*rest` equals the remaining path segments joined with
  `/`, and is empty when no segments remain (path ends exactly at the
  prefix, with or without trailing slash).
- M5. Query stripping: for any path without `?` and any suffix `s`,
  matching `path + "?" + s` gives exactly the result of matching `path`;
  query content never appears in captured values (e.g. `/users/42?x=1`
  still yields `id = "42"`).
- M6. Slash collapsing: inserting or removing empty segments (extra
  leading/trailing/repeated `/`) in either pattern or path does not
  change the result, including the joined `*rest` value.
- M7. Key set: for sane patterns (Section 4.4), result keys are exactly
  the pattern's parameter names, plus `*rest` iff a terminal wildcard was
  reached. Static-only and root matches yield empty params.
- M8. Root equivalence: patterns and paths that split to zero segments
  (`""`, `"/"`, `"///"`) match each other with empty params, and match
  nothing with a non-empty segment list (already pinned by
  `crates/lumen-router/tests/root.rs`).

### 5.3 `match_path` — characterisation (today's behaviour, pin, do not silently "fix")

- C1. A `*` segment **anywhere** terminates matching: pattern segments
  after `*` are dead. `/files/*/edit` behaves like `/files/*`. (Contract
  documents `*` as trailing; this is the sharpest quirk to adjudicate.)
- C2. `:` alone captures under the empty-string key `""`.
- C3. Duplicate parameter names: the last capture wins (`/:id/:id` on
  `/a/b` yields `id = "b"`), and a parameter literally named `*rest`
  collides with the wildcard key — whichever is inserted last wins.
- C4. `?` inside the **pattern** is literal segment text (a parameter
  name may contain it); only the path is query-stripped. Asymmetry is
  pinned, not endorsed.
- C5. `.` and `..` segments are **not** normalised away: `/files/*`
  captures `../etc` verbatim as `*rest`. Callers must not treat `*rest`
  as a safe filesystem path. Fuzzing pins this so a future
  "helpful normalisation" cannot slip in unnoticed.
- C6. Only an exact `*` segment is a wildcard and only a leading `:` is a
  parameter marker: `**`, `*rest`, `a:b`, `a*` are literal static
  segments. `%2F` does not split a segment, `#` is not stripped, `+` and
  `\` are ordinary characters (all subject to revision if
  `docs/percent-decoding.md` is implemented — see Section 10).

### 5.4 `match_path` — round-trip (sane subset only)

- R1. Build a path from a sane pattern by substituting generated values
  for parameters and a generated segment list for a terminal `*`;
  matching it must return `Some` with exactly those values (`*rest` is
  the substituted list joined with `/`).
- R2. Conversely, for any `Some` result on a sane pattern, rebuilding a
  path from pattern + params and re-matching reproduces the same params.
  (Excluded for hostile patterns: duplicate names, empty names, and
  mid-pattern `*` legitimately break round-tripping — that exclusion is
  itself documented behaviour, per C1-C3.)

### 5.5 `parse_query` — intended and characterisation

- Q1. Only `&`-separated pieces containing `=` survive; each survivor is
  split on the **first** `=` (value may contain further `=`, `?`, `;`).
- Q2. Duplicate keys: the last value wins; other keys are unaffected
  (already pinned by `crates/lumen-router/tests/query_edge.rs`).
- Q3. Leading `?` characters are all stripped (`?a=1`, `??a=1` and `a=1`
  agree); a `?` elsewhere is ordinary value text.
- Q4. Empty pieces from leading/trailing/doubled `&` change nothing;
  flag pieces without `=` change nothing; `""`, `"?"`, `"&&&"` all yield
  empty params.
- Q5. Characterisation: `=v` yields `{"": "v"}` and `=` yields `{"": ""}`
  — empty keys are kept today (no test currently pins this; adjudicate).
- Q6. No trimming, no percent-decoding, no `+`-to-space, `;` is not a
  separator (`a=1;b=2` is one pair). Values/keys are verbatim.
- Q7. Permuting pieces with distinct keys does not change the result;
  with duplicate keys, order matters only through last-wins (Q2).
- Q8. Round-trip (sane subset): joining a `Params` map's `k=v` pairs with
  `&` and re-parsing reproduces the map. Hostile keys (containing `&` or
  `=`, or a leading `?` on the first key) are excluded by construction.

### 5.6 Cross-function

- X1. `match_path` ignores the query suffix completely (M5), while
  `parse_query` on that same suffix is independent: no key from the query
  can appear in match params, and vice versa. This pins the current
  composition that `Router::resolve` relies on.
- X2. Combined fuzz target (Section 7): for generated `(pattern, path,
  qs)`, `match_path(pattern, path + "?" + qs)` equals
  `match_path(pattern, path)`, and `parse_query(qs)` never panics —
  one assertion joining both halves of the ticket.

### 5.7 Size and performance bounds (campaign tier, not merge-gating)

- P1. No superlinear blow-up is expected from either algorithm (linear
  segment scan; `BTreeMap` insertion is `O(log n)` per pair). Long
  `cargo-fuzz` campaigns use `-timeout`-style limits per input and
  overall input caps; a timeout is a finding, not a flaky test.
- P2. Characterisation: `match_path` pays full `split()` clones of the
  whole path before the first comparison, so a huge path against a
  non-matching route still allocates proportionally to the path.
  Recorded here so fuzz timeouts on giant inputs are interpreted
  correctly; fixing it belongs to `docs/router-perf.md`, not this plan.
- P3. Wall-clock scaling assertions (doubling input size roughly doubles
  time) are evaluated from `cargo-fuzz` corpora/manual runs only, never
  as `cargo test` assertions.

## 6. Corpus and seeds

### 6.1 Seed inputs (from existing tests, no new behaviour invented)

Every case below already exists as a deterministic test; seeds reuse
them so the corpus starts at full current coverage:

| Source | Seed cases |
|---|---|
| `crates/lumen-router/tests/root.rs` | `/`, `""`, `//`, `///`, `/?a=1`, `?a=1` vs root; `/a`, `a`, `/a/b` non-matches; empty pattern |
| `crates/lumen-router/tests/trailing_slash.rs` | `/users/42/`, pattern `/users/:id/`, `42//`, `//users//42`, `///users///42///`, missing/extra segments |
| `crates/lumen-router/tests/wildcard.rs` | `/files/*` vs `/files`, `/files/`, `/files/a/b.txt`, `/filesXYZ`, `/file`, `/other/a/b` |
| `crates/lumen-router/tests/notfound.rs` | `/*` catch-all incl. root, `/notfound/*` prefix-only, fallback ordering |
| `crates/lumen-router/tests/query_edge.rs` | `""`, `?`, `flag`, `flag&b=2`, `a=`, `a=1&a=2&a=3`, `a=b=c`, `a==` |
| `crates/lumen-router/tests/invalid.rs` | bare `:` (empty param name), bare `*`, literal `**`/`***`/`*rest`, `:*` vs `*rest` key collision, duplicate param names (last wins), mid-pattern `*` ignoring following segments (`/files/*/edit`, `/*/:id`), param + trailing wildcard |
| inline tests in `lib.rs` | `/users/:id/posts/:post` full/partial/extra; `?a=1&b=two&empty=` |

### 6.2 Corpus mechanics

- `proptest`: failing cases shrink automatically; the committed
  regression-seed file next to the test file is the durable corpus.
  New failures are added by committing the shrunk seed, then a plain
  deterministic regression test reproducing it (same pattern as the
  existing `tests/*.rs` files).
- `cargo-fuzz`: one corpus directory per target, seeded with the
  Section 6.1 strings encoded for the target's input type, plus a small
  dictionary of separator/structure tokens (`/`, `//`, `?`, `&`, `=`,
  `:`, `*`, `%2F`, `%00`, `..`) so mutations recombine structure instead
  of corrupting it into noise. Structured (`Arbitrary`) corpus entries
  are opaque binary; keep the human-readable seed list in the test file
  as the source of truth and treat the fuzz corpus as a cache, not
  documentation.
- Growth rules: add only (a) minimised crashers/timeouts, (b) inputs
  exercising a quirk class in Section 5.3/5.5 not already represented,
  (c) inputs reaching new branches after a future percent-decoder lands.
  Cap individual corpus files (Section 4.5 sizes); prune duplicates via
  corpus minimisation rather than by hand.
- Neither corpus is committed as bulk binary artifacts generated by the
  thousands; the regression-seed file and targeted test cases are the
  reviewed, durable record.

### 6.3 Oversized tier (manual seeds, not generated by default)

Handful of fixed large cases run only in long campaigns: a path with
10,000 segments, a single 100k-char segment, a pattern of 1,000 `:param`
segments with duplicate names, a query with 10,000 duplicate keys, a
wildcard capture over 10,000 segments. Purpose: confirm linear-ish time
and proportional memory (P1/P2), and flush out any accidental quadratic
behaviour in a future rewrite.

## 7. Fuzz targets (shapes only; drives are future tickets)

1. **Match hostile** — `(pattern, path)` both unrestricted: asserts U1,
   U2, M1-M6, M8, C1-C6. The main `match_path` target.
2. **Match sane round-trip** — sane pattern (Section 4.4) plus generated
   parameter assignment: asserts R1, R2, M7. Kept separate so legitimate
   hostile-pattern quirks do not produce false failures here.
3. **Query hostile** — unrestricted query string: asserts U1, U3,
   Q1-Q7.
4. **Query sane round-trip** — asserts Q8 and Q7 permutation invariance.
5. **Combined** — `(pattern, path, qs)`: asserts X1, X2 (M5 under
   fuzzing, with `parse_query` exercised on the same suffix).
6. Deferred: multi-pattern `Router::resolve` tables — after
   `docs/route-priority.md` is decided, since ordering invariants are
   exactly what is undecided there.

For `cargo-fuzz`, targets 1 and 3 are also run in a dumb raw-string form
(no structured input type) so libFuzzer's byte mutations are not filtered
by a deserialiser; structured forms reuse the Section 4 generators.
WASM/native split: all targets run on the native target only; the pure
`&str` functions have no browser dependency, while the `wasm32`-gated
browser module is out of scope.

## 8. Execution tiers

| Tier | When | What | Gate? |
|---|---|---|---|
| 0 | Every change today | Existing unit/integration tests (`cargo test -p lumen-router`) | Yes (already) |
| 1 | Phase 1, every `cargo test` | `proptest` cases with a CI-bounded case count and capped input sizes; regression seeds committed | Yes |
| 2 | Manual, before a matcher/decoder change | Raised `proptest` case counts locally; oversized tier (Section 6.3) | Manual sign-off |
| 3 | Phase 2, scheduled nightly | `cargo-fuzz` smoke (short) on demand; long campaigns (tens of minutes per target) weekly, corpus persisted between runs, coverage reviewed when targets change | No, until a clean baseline exists; then a short smoke run may gate |

Failure workflow, both phases: minimise (shrinker / `tmin`) → reproduce
as a deterministic test in `crates/lumen-router/tests/` → classify as bug
vs characterisation change → fix in a separate ticket touching only
`lib.rs` (plus its test) → re-run Tier 0+1 and report honestly per
`AGENTS.md` rule 4. A fuzz failure is never fixed by deleting the
invariant without an adjudication note in this document's favour of an
explicit decision (see Section 10).

## 9. Rollout respecting `AGENTS.md`

Each step is its own ticket; the one-file rule (rule 1) needs explicit
exceptions noted, because fuzz wiring inherently touches manifests:

1. **This document** — only `docs/fuzz-router.md` (this ticket).
2. **Phase 1 integration ticket** — explicitly authorised to touch two
   files: `crates/lumen-router/Cargo.toml` (dev-dependency only; the
   shipped crate stays dependency-light) and the new test file
   `crates/lumen-router/tests/fuzz_router.rs` (rule 2 location, no
   `lib.rs` edit, no module wiring). Verify `cargo test -p lumen-router`
   stays fast and green on stable, and that dev-dependencies do not leak
   into the WASM build.
3. **Phase 2 integration ticket** — explicitly authorised to create the
   separate fuzz crate (manifest plus target files) and to exclude it
   from the workspace without touching workspace members. Verify the
   fuzz build does not inherit the workspace release profile's
   `panic = "abort"`, does not break the `rust-version = "1.74"` MSRV
   claim of the shipped crates, and builds only on a nightly toolchain
   in CI where required.
4. **Fix tickets** — one per finding, `lib.rs` only (plus regression
   test), public API unchanged (rule 7).

## 10. Risks and open questions

- **Oracle tautology.** The easiest failure mode is re-implementing
  `split` + the match loop as the "model" and fuzzing code against
  itself. Mitigation: oracles derived from the contract statements in
  Section 5, written segment-list-first; characterisation quirks (C1-C6,
  Q5) reviewed by a human before being pinned.
- **Undecided quirks.** Adjudicate before or during Phase 1, in order of
  caller impact: mid-pattern `*` silently discarding the rest of the
  pattern (C1); empty parameter names and duplicate names (C2/C3);
  empty query keys (Q5); literal `?` in patterns (C4); un-normalised
  `..` captures (C5, security-relevant if `*rest` reaches a filesystem).
- **Percent-decoding flips invariants.** If `docs/percent-decoding.md`
  is implemented, C6/Q6 invert (no longer verbatim), `%2F` may or may
  not become a segment boundary after decoding, and invalid sequences
  (`%`, `%zz`, `%C3%28`) need a defined non-panicking fall-back. Phase 1
  invariants must be updated in the same ticket series, and the decoder
  itself becomes the highest-value fuzz target (byte-boundary panics).
  Fuzzing before that lands is still worthwhile: it locks in today's
  behaviour so the decoder change is a deliberate, visible diff.
- **Value-for-effort on safe code.** Today there is no `unsafe` and no
  unchecked slicing obvious in `lib.rs:26-68`; a fuzzer may run for a
  long time finding nothing. That is the expected outcome, not a reason
  to skip Phase 1: the oracle is a permanent regression net for the
  planned matcher rewrite (`docs/router-perf.md`) and decoder, which is
  where these bugs would actually be introduced.
- **No length limits.** A 100 MB path will allocate proportionally
  today (P2). Fuzz timeouts on such inputs are characterised, not
  automatically bugs; imposing limits is an API decision out of scope
  here (Section 2).
- **Toolchain/version drift.** Exact `cargo-fuzz` nightly requirements
  and `proptest` versions compatible with `rust-version = "1.74"` must
  be re-verified at integration time; this plan deliberately pins no
  versions.

## 11. Acceptance criteria for the follow-up tickets

Phase 1 is done when: `proptest` targets 1-5 run under
`cargo test -p lumen-router` on stable within the existing CI budget;
every Section 6.1 seed is covered by a generated or explicit case; all
intended invariants pass; every characterisation invariant either passes
or has a written adjudication; and a forced-fault experiment (temporary
deliberate mutation, reverted) demonstrates the shrinker produces a
minimal repro.

Phase 2 is done when: both `cargo-fuzz` targets build on the pinned
nightly toolchain without disturbing the workspace or MSRV, a smoke run
and one long campaign complete with no findings (or findings converted
to regression tests), and the nightly schedule plus corpus persistence
are documented where CI is configured.

This plan itself is complete when Sections 3-8 can be executed without
further design questions beyond the adjudications in Section 10.
