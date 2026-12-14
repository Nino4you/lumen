# Percent-decoding design: params, wildcard, static segments, and query

Status: design proposal only — no code change in this ticket.
Scope: `crates/lumen-router/src/lib.rs` (`Route::match_path`, `parse_query`,
`Params`), in the context of `AGENTS.md` priorities
(Performance > Readability > Design) and the crate's stated premise of a
tiny, dependency-light, single linear scan over segments (`lib.rs:1-3`).

## 1. Current state and the gap

Today nothing is decoded anywhere in `lumen-router`:

| Piece | Location | Behaviour today |
|---|---|---|
| `:param` capture | `lib.rs:40-41` | Inserts the raw segment string (`have[i].clone()`), e.g. `/users/Jos%C3%A9` yields `id = "Jos%C3%A9"`. |
| `*` wildcard capture | `lib.rs:33-35` | Joins the remaining raw segments with `/` as `*rest`, still encoded. |
| Static segment compare | `lib.rs:42` | Raw string equality: pattern `/café` does not match path `/caf%C3%A9`, pattern `/new` does not match `/n%65w`. |
| Query parsing | `lib.rs:59-68` | Doc comment explicitly says "already-decoded, no percent-decoding — keep it fast and predictable; decode at the call site if you need it". Keys and values are copied raw. |
| `Router::resolve` | `lib.rs:84-88` | First-match linear scan over routes; does **not** call `parse_query` internally. The query string is stripped inside `match_path` (`lib.rs:27`) and otherwise left to the caller. |
| Browser entry point | `lib.rs:122-127, 149-160` | WASM initial/popstate path comes from `location.pathname()`, which browsers generally return still percent-encoded. `location.search` is never read by the crate; query extraction stays with the caller. |
| Dependencies | `Cargo.toml` | Only `lumen-core` (plus WASM-only `web-sys`/`wasm-bindgen`). No percent-encoding crate. |

Consequences:

- A browser-driven app that never hand-decodes shows encoded text
  (`Jos%C3%A9`, `hello%20world`) in captured params and query values.
- The documented workaround ("decode at the call site") has no helper to
  call: the user must add a dependency or hand-roll decoding at every
  call site, including awkward cases like decoding each wildcard
  segment before the `*rest` join.
- Behaviour differs by input source for no principled reason: a
  programmatic `navigate("/café")` (memory history, SSR, tests) works,
  a browser URL for the same resource does not.

## 2. Decision summary (recommendation)

1. **Decode once, per component, after all raw splitting.** Path is
   split on raw `/` and query on raw `&`/`=`/`?` first; decoding happens
   afterwards, per segment / per key / per value. Encoded delimiters
   (`%2F`, `%26`, `%3D`, `%3F`) therefore become data inside a value,
   never new structure.
2. **Where values are produced:** `:param` captures, `*rest`
   (segment-wise), static-segment comparison, and `parse_query`
   keys and values.
3. **Signature-preserving lossless failure:** malformed escapes and
   non-UTF-8 byte results never turn a match into `None` and never
   drop a query pair; they fall back to the original raw string
   (see §4). `Params`, `Option<Params>`, and `parse_query`'s
   `Params` return type stay unchanged.
4. **`+` is literal everywhere** (path and query). Only `%XX` is
   decoded; form-style `+`-as-space is a separate encoding and is
   rejected for v1 (§5).
5. **No new dependency, no feature flag, no `Router` config.** A small
   hand-rolled decoder lives in `lumen-router` itself; the existing
   entry points decode by default (§6).
6. **Decode exactly once.** `%252F` decodes to `%2F`, not `/`.
   Callers that already decode manually must stop (§6.3).

## 3. Specification

### 3.1 Decoding primitive (conceptual contract)

The core helper takes one component (a single path segment, query key,
or query value — never a whole path or query string) and returns the
decoded text:

- Scan bytes left to right.
- `%` followed by two hex digits (case-insensitive) becomes the single
  byte with that value; scanning continues after the three bytes.
- Every other byte is copied verbatim, including raw non-ASCII UTF-8
  bytes already present in the input `&str` and including `+`.
- After assembly, the resulting bytes must be valid UTF-8; if they are
  not, the whole component falls back to its original raw text (§4.2).
- If the component contains no valid escape at all, the result is the
  original text unchanged (this is also the zero-cost fast path, §7).

No Unicode normalization (no NFC/NFD folding), no case folding, and no
trimming: `%65%301` (e + combining acute) stays decomposed, `%41`
decodes to `A` and still compares unequal to `a`.

### 3.2 Path matching order

`match_path` keeps its current overall shape (`lib.rs:26-48`) and
only changes what gets compared/captured per segment:

1. Strip the query at the first **raw** `?` (unchanged, `lib.rs:27`).
   A `%3F` inside a segment is not a delimiter and will decode to a
   literal `?` inside the captured value.
2. Split the remaining path into raw segments with the existing
   `split` (`lib.rs:51-57`): trim `/`, split on `/`, drop empty
   segments. Trailing-slash and double-slash tolerance pinned by
   `tests/trailing_slash.rs` is unaffected, because splitting still
   happens on the raw text before any decoding.
3. For each position, branch on the **raw** pattern segment, exactly
   as today, before any decoding is considered:
   - raw `*`: wildcard capture (§3.3).
   - raw `:name`: parameter capture; the name is taken from the raw
     pattern segment and is never decoded (pattern names are trusted
     literals; a pattern segment `%3Aid` is a static segment, not a
     parameter named `id`).
   - otherwise: static comparison with decoding (§3.4).
4. Insert/capture only decoded text; segment boundaries established
   in step 2 never move afterwards.

### 3.3 Param and wildcard captures

- `:param`: insert the decoded segment. Example: route
  `/users/:id`, path `/users/Jos%C3%A9` → `id = "José"`.
- `*rest`: decode **each remaining raw segment individually**, then
  join with `/` exactly as today. Example: route `/files/*`, path
  `/files/a%20b/c%2Fd` → `*rest = "a b/c/d"`. Per-segment decoding
  keeps the invalid-fallback granular (one bad segment stays raw, the
  rest still decode) and consistent with the `:param` rule. Note the
  inherent ambiguity this creates: a decoded `%2F` is indistinguishable
  from a real separator in the joined string. That is accepted — the
  segment boundary was already consumed; `*rest` is a joined string
  today as well.
- Zero remaining segments still yields `*rest = ""` (unchanged;
  `tests/wildcard.rs` semantics preserved).
- A segment that decodes to something containing `/`, `..`, or control
  characters is still one captured value: `/users/%2E%2E%2Fsecret`
  captures `id = "../secret"` as a single param. Routing does not
  re-split and does not sanitize; see §8.

### 3.4 Static segment comparison

Static segments are compared **after decoding both sides**,
per segment:

- If the raw pattern segment and raw path segment are already equal,
  the segment matches (fast path; also means identical-but-malformed
  text like `%FF` on both sides matches itself).
- Else, if either side can contain `%`, compare decoded(pattern)
  with decoded(path). If neither side contains `%` and the raw
  strings differ, the segment does not match.
- Otherwise no match (`None`), as today.

Examples: pattern `/café` matches path `/caf%C3%A9`; pattern
`/caf%C3%A9` also matches `/caf%C3%A9` and `/café` (both sides decode
to `café`); pattern `/new` matches `/n%65w`. Pattern authors should
normally write patterns decoded (`/café`, `/users/:id`); writing a
segment encoded is tolerated because both sides pass through the same
decoder.

This deliberately does **not** change route priority: first-match
wins still applies (`Router::resolve`, `lib.rs:84-88`). With
`["/users/:id", "/users/new"]`, path `/users/n%65w` still resolves to
the param route with `id = "new"`. Specificity ranking is the
separate proposal in `docs/route-priority.md` and is out of scope
here.

### 3.5 Query parsing order

`parse_query` keeps its current pipeline (`lib.rs:61-68`) and adds
decoding as the last step per component:

1. Strip leading `?` characters (unchanged `trim_start_matches`).
2. Split on raw `&`; drop empty pieces (unchanged).
3. `split_once` on the first raw `=`; drop pieces without `=`
   (unchanged, pinned by `tests/query_edge.rs`: `flag` in `flag&b=2`
   is dropped, `a=b=c` keeps value `b=c`, `a=` keeps empty value).
4. Decode the raw key and the raw value separately with the same
   primitive as path segments (but see §5: no `+` handling).
5. Collect into `Params` (`BTreeMap`): duplicates are resolved
   **after** decoding, last value wins, as today. New consequence:
   `a=1&%61=2` now collides on key `a` (`%61` decodes to `a`) and
   yields `a = "2"`. This is the consistent extension of the current
   duplicate rule; it is not a new special case.

Encoded delimiters inside a value stay data because splitting
happened first: `a=x%26y%3Db` yields `a = "x&y=b"`, and `%3D=v`
yields key `=`.

### 3.6 Worked examples

| Context | Input | Result |
|---|---|---|
| Param | `/users/Jos%C3%A9` (`/users/:id`) | `id = "José"` |
| Param | `/users/a%20b`, `/users/a+b`, `/users/a%2Bb` | `id = "a b"`, `"a+b"`, `"a+b"` |
| Param | `/users/%252F` | `id = "%2F"` (decoded exactly once) |
| Param | `/users/%2e%2e` (lowercase hex) | `id = ".."` |
| Wildcard | `/files/a%20b/c%2Fd` (`/files/*`) | `*rest = "a b/c/d"` |
| Static | `/caf%C3%A9` vs pattern `/café` | matches |
| Query | `?q=hello%20world&lang=de` | `q = "hello world"`, `lang = "de"` |
| Query | `?a=x%26y%3Db` | `a = "x&y=b"` |
| Query | `?a=1&%61=2` | `a = "2"` (post-decode duplicate, last wins) |
| Query | `?a=b+c` | `a = "b+c"` (`+` literal, §5) |

## 4. Invalid sequences

Two different failure classes need two different rules. Both rules are
lossless, keep the public signatures (`Option<Params>` / `Params`)
intact, and never panic.

### 4.1 Malformed escapes (no two hex digits after `%`): local pass-through

If `%` is not followed by two hex digits, the `%` is copied literally
and scanning resumes **immediately after that `%`** — the following
bytes are reconsidered normally and may themselves start a valid
escape later in the string. No bytes are consumed by a failed escape.

| Input | Output | Why |
|---|---|---|
| `100%` | `100%` | Trailing `%` has nothing after it. |
| `a%2` | `a%2` | Only one char left. |
| `a%2Gb` | `a%2Gb` | `2G` is not a hex pair; `%` literal, `2G` copied. |
| `a%GGb` | `a%GGb` | Neither char is hex. |
| `%2G%20` | `%2G ` | First escape fails locally; the later valid `%20` still decodes. |
| `%%20` | `% ` | First `%` sees `%2` (not hex) → literal `%`; second `%20` decodes to space. |
| `%u0041` | `%u0041` | Old `%uXXXX` JS escaping is not supported; `%` literal, rest copied. |

Rationale: hex validity is a *local* property of three bytes, so a
local fallback is deterministic, streaming-friendly, and keeps valid
escapes elsewhere in the same component working.

### 4.2 Valid hex, invalid UTF-8 result: whole-component raw fallback

Decoded bytes are validated as UTF-8 as a whole. If the assembled
byte string is not valid UTF-8, the **entire component** is returned
in its original raw form — no partial decoding, no replacement
characters.

| Input | Output | Why |
|---|---|---|
| `%FF`, `%FE` | `%FF`, `%FE` | Lone bytes are never valid UTF-8; each keeps its distinct raw form instead of collapsing to the same replacement character. |
| `%C3%28` | `%C3%28` | `C3` expects a continuation byte; `28` (`(`) is one byte too wrong. |
| `%C0%AF` | `%C0%AF` | Overlong encoding of `/`; strict UTF-8 rejects overlong forms and surrogates (`%ED%A0%80` likewise), so there is no smuggled slash. |
| `caf%C3%A9%FF` | `caf%C3%A9%FF` | One bad byte poisons the component atomically; the valid `é` escape is *not* partially applied. |
| `%E9` (Latin-1 `é`) | `%E9` | Single-byte Latin-1 is not UTF-8; percent-encoding is defined over UTF-8 bytes here. |

Rationale: UTF-8 validity is a *global* property of the assembled
bytes, so the fallback unit is the whole component. Returning the raw
text is lossless (round-trippable, distinguishable in logs and
comparisons, and re-encodable), whereas replacement-character lossy
conversion would silently merge distinct inputs (`%FF` and `%FE` both
become U+FFFD) and destroy exactly the information a router param
often carries (opaque ids, tokens).

Control bytes that *are* valid UTF-8 decode normally, including
`%00` → `'\0'` and `%0A` → newline. Rust `String` holds them fine;
whether a decoded `'\0'` or newline is acceptable is an
application-level validation decision, not the router's (§8).

### 4.3 Rejected alternatives

| Alternative | Why rejected |
|---|---|
| Route does not match (`None`) / query pair dropped on bad escape | A malformed param would 404 a route that structurally matched, and `parse_query` has no error channel; signature changes to `Result` would break existing API (`AGENTS.md` rule 7) for a case raw pass-through handles losslessly. |
| `String::from_utf8_lossy` (U+FFFD substitution) | Lossy and colliding (see §4.2); also allocates/special-cases the failure path. |
| Partial decode on UTF-8 failure (decode the good escapes, keep the bad ones raw) | Two different fallback granularities in one component make behaviour hard to reason about and to test; the atomic rule is one sentence: "a component is decoded, or it is untouched". |
| Error type / `Option<String>` per value | Public `Params = BTreeMap<String, String>` is established API; changing the value type cascades to every consumer. No in-repo consumer needs to distinguish "decoded" from "fell back to raw". |

## 5. The `+` question: literal, not space

Percent-decoding (`%XX`, RFC 3986) and
`application/x-www-form-urlencoded` decoding are different encodings:
only the latter treats `+` as space (and encodes space as `+`).
This design covers the former — the ticket, the browser `pathname`
source, and hand-built URLs all speak `%XX`.

Decision for v1: **`+` is an ordinary literal character in path
segments, query keys, and query values.** `%2B` and a bare `+` both
decode to `+`; only `%20` produces a space.

Reasons, in priority order:

- One decoder rule for every component (path = query) keeps the
  implementation and the spec to a single left-to-right scan (§3.1)
  — readability and the cheap fast path (§7) both benefit.
- It is the only non-breaking choice for `parse_query("a=b+c")`,
  which today yields `b+c`.
- It is predictable for the common literal-plus cases (`C++`,
  `a+b` search terms, base64-ish tokens): a form encoder that wants a
  literal plus already emits `%2B`, which decodes correctly here.

Accepted cost: query strings produced by HTML form submission or
`URLSearchParams` (which encode space as `+`) will keep their `+`
until the caller addresses it. Escape hatch without new API: since
`+` has no delimiter role, a caller feeding form-encoded input to
`parse_query` can substitute `+` → space on the raw query string
beforehand; `%2B` in the input is unaffected by that substitution and
still decodes to a literal `+` afterwards. If a form-mode variant is
ever added, it should be a query-specific wrapper decided then, not a
flag smeared over path decoding now (see §10 open questions).

## 6. API placement

### 6.1 Options considered

| Option | Shape | Verdict |
|---|---|---|
| **A. Decode inside existing entry points** (recommended) | Private core decoder in `lib.rs`; `Route::match_path` and `parse_query` decode their components; one new public helper at crate root for stand-alone use. No signature changes. | Correct default for browser-sourced paths; zero new configuration; existing tests for non-`%` inputs unchanged. Behaviour-changing for inputs containing valid `%XX` (migration, §6.3). |
| B. Keep raw core, helper only | Existing functions stay raw (status-quo comment at `lib.rs:59-60`); users call a decode helper per value at each call site. | Non-breaking and zero-cost by default, but perpetuates the footgun: every param/wildcard value needs a manual, forgettable step, and the `*rest` join makes "just decode the value" ill-defined. Rejected as the *sole* mechanism; the helper from A still exists for manual cases. |
| C. Opt-in config | A decode flag on `Router` (and, for consistency, on `Route`). | API proliferation: `Router`/`Route` have no config surface today (`lib.rs:13-16, 71-74`), `Route::match_path` is used stand-alone (`crates/lumen/tests/smoke.rs`), so two surfaces must agree or pairs of Router/Route diverge in behaviour. A flag also fragments tests. Rejected for v1; can be revisited only with evidence of a real raw-mode need. |
| D. `*_decoded` method variants | Duplicate `match_path_decoded` / `parse_query_decoded` API. | Doubles the surface that must stay consistent (including the wildcard/static rules of §3) for a distinction §4's lossless fallback mostly erases. Rejected. |

### 6.2 Recommended placement (detail)

- **Core decoder: private, in `crates/lumen-router/src/lib.rs`**,
  next to `split`/`parse_query`. The crate is one 198-line `lib.rs`
  today; a separate module file for one small helper would require
  `mod` wiring (a separate integration ticket under `AGENTS.md`
  rule 3) for no benefit. If the helper later grows (encoding,
  modes), extracting a module is a mechanical follow-up.
- **Public helper: crate root, beside `parse_query`** — the router's
  other free string function. Name: `percent_decode`, taking a
  component `&str` and returning a borrowed-or-owned string
  (`Cow<str>` shape): borrowed when nothing validly decodes (no
  escape, malformed escapes only, or UTF-8 fallback), owned when
  decoding actually happened. Its documented contract is exactly
  §3.1 + §4: `%XX` only, `+` literal, malformed hex passes through
  locally, invalid UTF-8 returns the input untouched. Callers that
  need an owned `String` (e.g. inserting into `Params`) convert once.
- **Wiring: inside `Route::match_path` and `parse_query` only.**
  `Router::resolve` needs no change beyond benefiting via
  `match_path`. The `browser` submodule is untouched: decoding is
  target-independent and must work identically for native/SSR/memory
  inputs, so it cannot live in the `wasm32`-only module; by the same
  token it does not belong in `lumen-core`/`lumen-view` (URL
  semantics are the router's).
- **No new dependency.** Hex-digit conversion is a small
  constant table or range checks over bytes; adding
  `percent-encoding` (or `url`) to `Cargo.toml` would violate the
  dependency-light premise (`lib.rs:1-3`) and `AGENTS.md` rule 1
  (a `Cargo.toml` edit needs its own explicit ticket) to save a
  handful of lines.
- **No encoding (reverse) direction in this design.** There is no
  path-building API to encode into (`navigate` takes a raw path
  string as-is, `lib.rs:92-94`); encoding is a follow-up only if a
  builder API appears.
- **Raw values are not preserved as a separate channel.** The raw,
  still-encoded path remains available exactly where it is today —
  the `Router.current` signal / `Router::path()` (`lib.rs:73, 96-98`)
  is never rewritten by decoding. Decoded params are lossy w.r.t.
  the original spelling (`%41` and `A` both capture as `A`), which is
  precisely what decoding means; a raw-param accessor is deferred
  until a consumer demonstrates the need (§10).

### 6.3 Compatibility and migration

Signatures do not change; behaviour changes for inputs containing
valid `%XX` sequences (and, for static segments, for newly-matching
encoded spellings). Non-`%` inputs — including every existing test in
`tests/root.rs`, `tests/trailing_slash.rs`, `tests/wildcard.rs`,
`tests/notfound.rs`, and `tests/query_edge.rs` — are unaffected
(`+` included, per §5).

Who is affected and what to do:

- **Apps displaying/comparing raw params that contain `%XX`**
  (e.g. an id literally stored as `%41`): values now arrive decoded.
  URLs that mean a literal `%` must encode it as `%25` — which is
  already correct URL practice and now actually works.
- **Apps already hand-decoding** at call sites per the old
  `lib.rs:59-60` guidance: remove the manual step, or values
  double-decode (`%2520` → ` ` instead of `%20`). This is the main
  migration hazard and belongs in release notes.
- **Pattern authors:** write patterns decoded; encoded static
  segments now match both spellings (§3.4) instead of only their own
  raw spelling.

The implementation ticket must update the now-false doc comment at
`lib.rs:59-60` ("already-decoded, no percent-decoding") and the
matching row in `docs/tutorial.md:150`.

## 7. Performance

Baseline honesty: `match_path` already allocates a `Vec<String>`
plus one clone per segment **per candidate route tried**
(`split`, `lib.rs:51-57`), and `resolve` repeats that per route
until first match. Routes are few (`lib.rs:3` premise), but the
design rule is that decoding must add nothing measurable to the
common path and at most one allocation to the rare path.

### 7.1 Fast path (no valid escape): cost = one byte scan, zero extra allocation

- Before decoding a component, the scan itself discovers whether any
  valid `%XX` exists. Components without `%` (the overwhelming
  majority: ids, slugs) never allocate in the decoder; the result is
  the borrowed original.
- Param capture then clones exactly as today (one `String` into
  `Params`); query parsing calls `to_string` exactly as today.
  Allocation counts for `%`-free inputs are identical to current
  code — the only added work is one `O(len)` byte scan per component,
  the same order as the copy `match_path`/`parse_query` already pay.
- Static comparison: raw equality is tried first (§3.4), so the
  common static case does not even decode; the "does either side
  contain `%`" check short-circuits the unequal case.

### 7.2 Slow path (valid escapes present): one scan, one allocation

For a component containing valid escapes:

- Single left-to-right byte scan. Non-escape bytes are copied as
  bytes (no per-`char` decoding of already-valid UTF-8 input); each
  valid escape emits one byte via a hex lookup (constant table,
  case-insensitive) — no per-escape allocation, no `char` machinery.
- The output buffer is allocated **once**, lazily at the first valid
  escape (seeded with the already-scanned prefix, capacity bounded
  by the input length — decoded output is never longer than the
  input). Malformed-escape-only components (§4.1) therefore stay
  allocation-free too.
- One `String::from_utf8` validation over the assembled bytes,
  `O(len)`, converting the same buffer without a second copy.
  On UTF-8 failure the buffer is discarded and the original borrowed
  component is used — one wasted allocation on that component, no
  replacement-char conversion pass.
- Per component, decoding replaces the `to_string`/`clone` the
  caller would have paid anyway; it does not add a second copy of
  the decoded text. (Wildcard `*rest` is the one exception: each
  encoded segment is decoded to its own string, then joined — an
  extra small allocation per *encoded* wildcard segment. Accepted
  for v1 simplicity; the no-`%` wildcard case still allocates only
  the final joined string, as today.)

### 7.3 Repeated work across candidate routes

- Decoding happens per `match_path` call, so a segment may be
  decoded once per candidate route tried before a match — the same
  repetition `split` already imposes today (asymptotics unchanged,
  `O(routes × segments × bytes)` worst case, with routes ≪ pages).
- Captured params are decoded as they are captured, including for
  routes that ultimately fail on a later segment (discarded, like
  today's clones). Deferring decode-until-success would need raw
  segment positions carried through matching — more state and
  worse readability for a saving that only matters when *both*
  encoded segments and many failing routes coincide. Revisit only
  with a benchmark (§10).
- Static pattern segments are decoded on demand per comparison.
  Patterns containing `%` are the rare case; if profiling ever
  indicts it, pre-decoding static segments once in `Route::new`
  (stored segments are already owned `String`s) is the obvious
  follow-up — but branch detection (`*`, `:param`) must stay on the
  raw segment (§3.2), so that optimization is deliberately not in
  v1.
- Query decoding runs once per `parse_query` call (the function is
  not called inside `resolve` today), each key/value exactly once,
  on top of the existing `BTreeMap` collect cost.

### 7.4 Size and dependency cost

Hand-rolled decoding adds a few hundred bytes of code (plus a
256-entry lookup table if table-driven) and **zero dependencies** —
relevant for the WASM payload and for keeping `Cargo.toml`
untouched. No benchmarks are quoted in this document (none exist
for the router today); the acceptance bar for the implementation
ticket is §7.1's allocation parity on `%`-free inputs, checkable by
construction rather than by measurement.

## 8. Security and robustness notes

- **Structure before decoding** (§3.1–3.5) is the security-critical
  property: `%2F`, `%26`, `%3D`, `%3F` can never create segments,
  pairs, or a query split, because delimiters were consumed raw
  first. The mirror image also holds: a decoded param may *contain*
  `/`, `..`, `'\0'`, or newlines as data. The router is not a
  filesystem sandbox — handlers must not use a param as a path,
  SQL fragment, or header value without their own validation.
  Decoding does not widen this beyond what a raw `../` segment
  already allowed; it only makes encoded spellings equally visible.
- **Exactly one decode** (§2): any downstream second decode would
  resurrect `%252F`-style smuggling. Consumers must not re-decode
  params (§6.3).
- **Strict UTF-8 with raw fallback** (§4.2) rejects overlong and
  surrogate encodings, so `%C0%AF` cannot become a slash and `%FF`
  cannot masquerade as a replacement char. The raw attacker string
  remains visible in the param/log instead of being laundered.
- **No panics, no indexing on untrusted length:** malformed escapes
  at end-of-input are ordinary scan outcomes (§4.1), and the
  decoder works on bytes with bounds-checked lookahead.
- Nothing here parses fragments (`#`): `match_path` has never
  stripped them and the browser module never supplies them
  (`pathname` excludes the fragment). `%23` decodes to a literal `#`
  inside a captured value. Fragment handling is out of scope (§10).

## 9. Test and acceptance plan (for the implementation tickets)

New coverage belongs in a new integration file,
`crates/lumen-router/tests/percent_decoding.rs` (found automatically;
no `lib.rs` edit needed for registration), plus helper unit tests
in `lib.rs` if the implementer prefers. Minimum case groups:

- **Params:** `%C3%A9`, `%20`, `%2F` stays one segment, `%252F`
  decodes once, lowercase hex, literal `+` vs `%2B`, raw non-ASCII
  pass-through, `%00` yields an embedded NUL of length 3 in `a%00b`.
- **Wildcard:** per-segment decode + join (`a%20b/c%2Fd`), empty
  rest unchanged, one invalid segment raw among decoded ones.
- **Static:** encoded path vs decoded pattern and vice versa
  (`/caf%C3%A9`), digit-encoded static (`/n%65w`), first-match
  priority unchanged (`/users/n%65w` still hits `:id` listed first),
  raw-equal malformed pair (`%FF` vs `%FF`) matches.
- **Query:** encoded key and value, `%26`/`%3D` as data,
  post-decode duplicate collision (`a=1&%61=2`), `+` literal,
  existing `tests/query_edge.rs` expectations all still green
  (`flag` dropped, empty value kept, `a=b=c` intact, last-wins).
- **Invalid §4.1:** `100%`, `a%2`, `a%2Gb`, `%2G%20`, `%%20`,
  `%u0041` — exact outputs from the table.
- **Invalid §4.2:** `%FF`, `%C3%28`, `%C0%AF`, `caf%C3%A9%FF`,
  `%E9` return the raw component **and the route still matches /
  the pair is still present**.
- **Regression:** all pre-existing router tests pass unmodified
  (`root`, `trailing_slash`, `wildcard`, `notfound`, `query_edge`)
  and `cargo test -p lumen-router` is green, per `AGENTS.md` rule 4.

## 10. Follow-up tickets and open questions

Suggested sequence (one file per ticket, per `AGENTS.md` rule 1):

| # | File | Change |
|---|---|---|
| P1 | `crates/lumen-router/src/lib.rs` | Private decoder + public `percent_decode` at crate root; wire into `match_path` (param, wildcard, static compare) and `parse_query`; fix the `lib.rs:59-60` doc comment. |
| P2 | `crates/lumen-router/tests/percent_decoding.rs` | Integration tests per §9. |
| P3 | `docs/tutorial.md` | Update the `parse_query` row (~line 150) to say it now percent-decodes; note the remove-your-manual-decode migration. |

No `Cargo.toml` change, no new module, no `lib.rs` re-export ticket
is needed (same file as P1).

Open questions deliberately deferred (none blocks P1/P2):

1. **Form-style query mode** (`+` → space, §5): add a query-specific
   wrapper only if a real form GET consumer appears.
2. **Raw param access** alongside decoded params (§6.2): the raw
   path stays available via `Router::path()` today; a raw channel
   needs a demonstrating consumer first.
3. **Pre-decoded static segments / decode-until-success /
   slice-based `split`** (§7.3): perf refinements to consider only
   against a benchmark showing encoded-segment-heavy routing.
4. **Fragment (`#`) stripping** in `match_path` and reading
   `location.search` in the browser module: adjacent gaps, not
   percent-decoding; separate designs.
5. **Percent-encoding (output direction)** if a path-building API
   is ever added (§6.2).
