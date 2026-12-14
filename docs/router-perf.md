# Router performance audit: hot path, allocations, no-break optimisations

Status: audit only — no code change in this ticket.
Scope: `crates/lumen-router/src/lib.rs` (198 lines), plus its documented
call pattern (`docs/tutorial.md`) and the signal costs it inherits from
`crates/lumen-core` (see `docs/perf-model.md` §5).

Priority per `AGENTS.md`: performance > readability > design.

## 0. How to read the numbers

There is **no benchmark harness in the repo yet** (`docs/perf-budget.md`:
no `benches/`, no Criterion), so no timing is quoted here. Every figure
below is an analytic count derived from the source: logical heap
allocations (`String`/`Vec`/`BTreeMap` node) and payload bytes copied,
per `resolve` call. Counts are lower bounds where an implementation
detail can only add more:

- `Vec` growth: `split()` below collects into a `Vec<String>`; that is
  **at least one** buffer allocation per call with ≥1 segment (empty
  result: zero), plus any growth reallocations the collector performs.
- `BTreeMap`: `Params::new()` allocates nothing; the first insert
  allocates at least one leaf node, later inserts may reuse it or split
  nodes. Counted as ≥1 node allocation per map that receives ≥1 entry,
  typically exactly 1 for the small param counts real routes have.
- `String`: every non-empty `to_string()`/clone allocates once. Empty
  strings (e.g. an empty `*rest` value, a `":"` param name) allocate
  nothing — a corner-case correction of at most a few per call.
- Every temporary freed inside the call is a matching free; the
  relevant cost is allocation churn (cumulative allocations per call),
  not peak residency. Peak extra memory during one `resolve` is roughly
  one `split` result plus the current candidate's params, because each
  failed candidate's temporaries are dropped before the next is tried.

Frequency context, honestly: `resolve` runs per navigation / per SSR
request, or per effect run if an application calls it inside an effect —
not per pixel or per frame. For a route table of a few dozen routes
(the premise in the module doc, `lib.rs:1-3`: "routes are few, pages are
many") the whole route lookup is small next to building the `View` tree
for the matched page. The problem is not the absolute cost; it is that
the current implementation spends `O(routes_tried × path_segments)`
allocations to answer a question whose answer is a few borrowed string
slices, and that the **miss (404) path is the most expensive path** —
which is the path untrusted input takes on a server.

## 1. The hot path today

```
Router::resolve(path)                                    lib.rs:84-88
  routes.iter().find_map(|r| r.match_path(path)          linear scan,
                                                              first match wins
    .map(|p| (r.pattern.clone(), p)))                    pattern clone only
                                                         on success (good)
  Route::match_path(path)                                lib.rs:26-48
    clean = path.split('?').next()                       borrowed slice, 0 alloc
    have  = split(clean)                                 ★ all allocations below
    params = Params::new()                               0 alloc until insert
    loop over pattern segments:
      "*"        → insert "*rest" = have[i..].join("/")  allocs, then return
      ":name"    → insert name → have[i].clone()         allocs
      static     → compare seg == have[i]                0 alloc
      mismatch/short path → return None (params dropped)
    after loop → Some(params) iff pattern consumed exactly the path

  fn split(p)                                            lib.rs:51-57
    p.trim_matches('/').split('/').filter(!empty)
      .map(str::to_string).collect::<Vec<String>>()      Vec + 1 String/segment
```

Three structural facts drive all the cost:

1. **`split()` runs in full, per candidate route, before any
   comparison.** The path is re-split from scratch for every route
   tried (`K` times), every segment is copied into a fresh `String`,
   and only then does the loop compare the first segment. A route that
   mismatches on segment 1 has already paid for allocating and copying
   *all* `H` segments. The split result is then dropped.
2. **Params are materialised eagerly during the scan.** Each `:param`
   (and the wildcard) inserts an owned key and value into the
   candidate's `BTreeMap` as the loop goes. If a later segment
   mismatches, those allocations are thrown away with the `None`.
3. **Nothing is reused across candidates.** The `?`-strip scan, the
   segment scan, and the segment copies are repeated identically for
   each of the `K` routes tried. `resolve` re-derives nothing once —
   `match_path` does all of it per call.

What is already fine: `resolve` clones the winning pattern exactly
once and only on success (`.map` after `match_path`); static matches
allocate no params; `parse_query` (§4.2) uses borrowed slices until
the final collect. The fix is to make the *candidate scan* borrowed
and to materialise owned output only for the winner (§5).

## 2. Quantified cost per `resolve`

Notation:

| Symbol | Meaning |
|---|---|
| `R` | routes in the table |
| `K` | routes tried until first match inclusive (`K = R` on a miss) |
| `H` | non-empty path segments after `?`-strip and `/`-splitting |
| `L` | payload bytes of those `H` segments summed |
| `P` | param entries inserted by the winning route (wildcard counts 1) |
| `P_fail` | param entries inserted by failed routes before failing, summed |

Source-level allocation count per `resolve` (lower bound, §0 rules):

```
String allocs  = K·H                 split(): one per segment per candidate
               + 2·(P + P_fail)      param key + value clones per insert
               + 1                   winning pattern clone (0 on miss)
Vec buffers    ≥ K                   split() result per candidate (H > 0)
BTree nodes    ≥ 1 per tried route   with ≥1 insert (winner incl.)
               that inserted ≥1
```

Payload bytes copied (segment/key/value/pattern bytes only, excluding
allocator bookkeeping and any `Vec` growth copies):

```
copies = K·L                        split copies the whole path per candidate
       + Σ captured value lengths   + Σ param-name lengths (+6 for "*rest")
       + |winning pattern|          on success
```

Worked scenarios. "After" = the §5 proposals P0+P1+P2 (borrowed scan,
params built only for the winner, segment-count pre-check), same
public signatures, same owned return values.

| Scenario | Today (allocs ≥) | After | Δ |
|---|---|---|---|
| Root, first route: `["/", …]`, path `/` (`K=1,H=0,P=0`) | 1 (pattern clone only; empty split allocates no strings) | 1 | — already optimal under this API |
| Static first hit: `/about` (`K=1,H=1,P=0`) | 3 (1 split string + 1 Vec + pattern) | 1 (pattern) | −67 % |
| Tutorial shape: `["/", "/users/:id"]`, path `/users/42` (`K=2,H=2,P=1`) | 10 (4 split strings + 2 Vec + 2 param strings + pattern + 1 BTree) | 4 (2 param + pattern + BTree) | −60 % |
| Mid-table hit: 20 routes, winner 3rd, `/users/42/posts/7` vs `/users/:id/posts/:post` (`K=3,H=4,P=2`) | 21 (12 split + 3 Vec + 4 param + pattern + 1 BTree) | 6 (4 param + pattern + 1 BTree) | −71 % |
| Late wildcard: winner 10th is `/files/*`, path `/files/a/b.txt` (`K=10,H=3,P=1`) | 44 (30 split + 10 Vec + key/join + pattern + 1 BTree) | 4 (key + joined rest + pattern + BTree) | −91 % |
| Partial-param waste: 10 routes `/users/:id/posts/:post/comments` vs `/users/1/posts/2/likes` — all insert 2 params, then fail on last segment (`K=10,H=5,P_fail=20`) | 110 (50 split strings + 40 param strings + 10 Vec + ≥10 BTree) for a `None` | 0 | −100 % |
| Plain miss: 50 routes, path `/no/such/page/here` (`K=50,H=4,P=0`) | 250 (200 split strings + 50 Vec) for a `None` | 0 | −100 % |

Payload copies for the same rows (today → after): root 1→1 B;
`/about` 11→6 B; tutorial 28→14 B (split re-copies 7 B ×2 today);
mid-table 70→31 B (split 39 B of it); late wildcard 131→21 B
(split 110 B); partial-waste miss 250 B→0 (170 B split + 60 B keys +
20 B values, all discarded); 50-route miss 700 B→0 (50 × 14 B).

Reading of the table:

- Cost scales with `K·H`, i.e. with table position of the winner and
  path depth — both unrelated to how much work matching logically
  needs (comparing `min(S,H)` borrowed slices per candidate).
- The mandatory floor under the **current signatures** is visible in
  the "After" column: a hit must allocate the returned pattern `String`
  (1), each param key+value (2 per entry; wildcard rest is 1 join
  allocation), and the winner's `BTreeMap` node(s). That is the
  minimum only an API change could go below (§5, P3).
- Attack-shaped input: a server-side caller resolving an untrusted
  ~8 kB path with ~200 segments against `R=50` routes pays today
  ≥10 000 segment-`String` allocations and ~390 kB of payload copies
  before returning `None` (50 candidates × full split). After P0–P2
  the same call is one 8 kB scan plus ≤50 cheap rejections, 0 allocs.

## 3. Why the waste happens (detail, not just `split`)

- **Split-before-compare** (`lib.rs:28` before `:31`): allocation is
  unconditional on the outcome. Even the cheapest possible rejection —
  segment-count mismatch, e.g. pattern `/` vs path `/a/b` — pays for
  the full `Vec<String>` materialisation first.
- **Eager param inserts** (`lib.rs:34,41`): insert cost is paid at
  capture time, before the route is known to win. Failed routes with a
  long common prefix are the worst case (partial-waste row above).
  Note `Params::new()` itself is free; the cost is per insert.
- **Repeated identical scans**: `split('?')`, the `/`-scan and the
  copies repeat `K` times over the same bytes. Byte scanning is cheap
  (no allocation, `str::split` on a `char` pattern is a memchr-class
  search for ASCII `/`); the copies are the problem, and they also
  defeat the early exit the segment loop would otherwise get from a
  first-segment mismatch.
- **Wildcard**: `have[i..].join("/")` (`lib.rs:34`) allocates the
  joined value — but only on the route that returns `Some`, so the
  join is *not* wasted work. Its cost today is dwarfed by the split
  that preceded it. Any rewrite must keep reproducing the join
  semantics (remaining non-empty segments rejoined with single `/`),
  not slice the raw path (§6).

## 4. Secondary paths

### 4.1 Construction (cold, but memory-relevant)

`Route::new` (`lib.rs:19-24`) stores the pattern twice over: the
public `pattern: String` plus `segments: Vec<String>` with one owned
`String` per segment. Per route that is ≥ `2 + S` one-time allocations
and, resident, pattern bytes + Σ segment bytes of duplicated payload,
plus `24 B` per segment `String` header and the `Vec` buffer
(`S × 24 B` at capacity, 64-bit). Example `/users/:id/posts/:post`:
6 allocs once, 22 B pattern + 18 B segment payloads duplicated.
For tens of routes this is a few KB — negligible, and it amortises
after a handful of resolves against §2. Worth fixing only as a memory
tidy-up, and it carries a compatibility caveat (§5, rejected list).

### 4.2 `parse_query` — the model the hot path should copy

`parse_query` (`lib.rs:61-68`) iterates borrowed `&str` slices
(`split('&')`, `split_once('=')`) and allocates only at `collect`:
per `k=v` pair exactly 2 `String`s (minus empty-value corners) plus
the shared `BTreeMap` node(s) — e.g. `?a=1&b=two&empty=` is ≥6 allocs
for 3 pairs (5 strings: the empty value allocates nothing; the scan
itself touches 17 input bytes). No intermediate `Vec<String>`.
Remaining waste is inherent to the owned `Params` return: duplicate
keys allocate a key+value that the overwrite then drops
(`a=1&a=2`: 4 strings for a 1-entry map), and building the whole map
is paid even if the caller looks up one key (§5, P3). `resolve` never
calls `parse_query` (the query is stripped and ignored), so this is
secondary — but it shows the borrowed-then-collect shape already
exists in this file.

### 4.3 Caller-side path clones and `navigate`

The documented call shape `router.resolve(&router.path())`
(`docs/tutorial.md:103,117`) adds 1 allocation before `resolve` even
starts: `path()` is `Signal::get()` (`lib.rs:96-98`), which clones the
path `String` (and subscribes if called inside an effect;
`lumen-core` `Signal::get`). `navigate(path)` (`lib.rs:92-94`) costs
1 `to_string` plus `Signal::set`'s subscriber-vector clone and one
value clone per notified effect (cost model in `docs/perf-model.md`
§1.2, §5.1–5.2) — i.e. per navigation the signal machinery may already
have allocated ~3+ times before matching begins. A same-path
`navigate` is not short-circuited (`Signal::set` has no equality
guard), so duplicate navigations re-pay notification + any effect
that re-resolves. These are cross-crate costs: from `lumen-router`
alone there is no borrow-returning read API to avoid the `path()`
clone, so §5 keeps this as an optional follow-up, not part of the
router-only change. Today's remaining in-repo router use is
effect-free (the demo does not use the router), so per-navigation —
not per-tick — frequency is the realistic baseline.

### 4.4 Cold/event paths, for completeness

`Router::new` → `current_browser_path()` allocates once (WASM
`pathname()` conversion). `browser::on_popstate` allocates the path
string per popstate event, then `navigate` clones it again — event
frequency, negligible. `MemoryHistory::push` mirrors `navigate`.

## 5. Optimisation proposals (no API break)

All of P0–P2 keep every public item and signature unchanged:
`Params` alias, `Route { pub pattern, new, match_path }`,
`parse_query`, `Router { pub current, new, resolve, navigate, path }`,
`MemoryHistory`, `browser` module. `Route.segments` stays
`Vec<String>`; only private fields/helpers may be added (external
struct literals are already impossible due to the private field).
First-match order is unchanged (the specificity sort in
`docs/route-priority.md` is a separate, behavioural proposal and is
not assumed here).

### P0 — Borrowed segment scan instead of `split()` (the big one)

Replace the per-candidate `have = split(clean)` with a lazy iterator
over borrowed slices of `clean`: `clean.split('/').filter(|s|
!s.is_empty())`. This is semantically identical to `split()` —
`trim_matches('/')` at the ends is subsumed by dropping empty
segments everywhere (pinned by `tests/root.rs` and
`tests/trailing_slash.rs`: `/`, `""`, `//`, `///users///42///`).
The matching loop is already sequential, so the scanner only needs
`next()` (next segment or end-of-path) and, for `*`, the remaining
segments to `join("/")`. Pattern side is untouched.

Effect: eliminates all `K·H` split `String`s and `K` `Vec` buffers
per resolve, and with them `K·L` copied bytes. Failed candidates cost
comparisons only (plus any eager param inserts, addressed by P1).
This alone takes the mid-table row 21→6 allocs (its failed routes
insert no params) and the 50-route miss 250→0; the partial-waste row
still needs P1, going 110→50 here and →0 there.

### P1 — Materialise `Params` only for the winning route

Two-phase matching with one shared segment-walk helper:

1. *Validate* (borrowed, §P0): walk pattern vs path segments, record
   nothing. Wildcard reached ⇒ match. Exhaustion must coincide
   exactly (no wildcard) ⇒ match.
2. *Build* (winner only, or the single route in `match_path`):
   re-walk the same segments — creating a fresh borrowed iterator
   over the same `clean` slice costs no allocation — and now insert
   owned key/value pairs, including the wildcard join.

Re-walking the winner costs one extra pass over ≤ `S` borrowed
segments and zero allocations. Effect: eliminates every failed
insert — `2·P_fail` strings and ≥1 `BTreeMap` node per partially
matching loser (partial-waste row: the remaining 50 allocs after P0).
End state meets the §2 floor: failed attempts allocate 0; a hit
allocates `1 + 2·P` strings (pattern + params; wildcard entry counts
in `P`) plus the winner's `BTreeMap` node(s) — `match_path` alone
saves the pattern clone, so `2·P`.

### P2 — Decide cheap rejections before walking segments

Compute `clean` and the segment count `H` **once** per `resolve`
(one borrowed scan of the path, no allocation) and pass both into the
internal matcher; `match_path` computes them once per call. Precompute
at `Route::new` (cold) the index of the first `"*"` segment, if any —
segment count itself is `segments.len()`, O(1). Then per candidate,
before any segment comparison:

- no wildcard and `segments.len() != H` ⇒ reject;
- wildcard at position `w` and `H < w` ⇒ reject (the `w` segments
  before `*` must all be present; the current code agrees — it only
  reaches `*` after consuming them).

Effect is CPU-only after P0/P1 (allocations already 0 on failure):
routes of the wrong depth cost one integer compare instead of a
segment walk. Biggest win when many same-prefix routes differ in
depth (`/users/:id` vs `/users/42/posts/x`); nil when all candidates
share `H`, where the sequential scan's own first-mismatch exit
applies. Cost: one extra O(path) scan per resolve, traded against
`K` avoided walks in the mismatch case.

### P3 — Optional, additive only (defer unless profiling asks)

These change no existing signature, but they expand API surface, so
they are proposals for a later ticket, not part of P0–P2:

- **Borrowed result API**, e.g. a resolve variant returning the
  matched pattern as `&str` and params as borrowed `(&str, &str)`
  pairs tied to the path/pattern lifetimes. Brings a hit to 0 allocs
  for callers that only dispatch on the pattern or read one param —
  below the current-API floor. Lifetime design needs care; the
  two-phase walk already produces exactly these slices internally.
- **Borrowed query lookup** for `parse_query` callers that need one
  key: scanning pairs until match costs 0 allocs vs `2·Q` for
  building the whole map (duplicate-key last-wins semantics must be
  preserved by scanning to the end or tracking the last hit).
- **Clone-free current path**: a `resolve_current`-style entry point
  or a borrow-read on `Signal` would remove the §4.3 `path()` clone
  (1 alloc per call — minor today, dominant for static first-hit
  after P0–P2: 1 path clone + 1 pattern clone). This needs a
  `lumen-core` change, outside this crate's single-file scope.

### Rejected / deferred (with reasons)

- **Trie or first-segment hash index**: reduces `K` to a bucket, but
  (a) the crate premise is few routes; after P0–P2 a rejected
  candidate costs ~1 count compare + first-segment compare, so an
  index only pays at hundreds–thousands of routes; (b) preserving
  first-match order across static/`:param`/`*` buckets requires
  merging candidate lists by registration index per resolve;
  (c) keying by borrowed pattern slices into owned `Route`s needs
  index/range bookkeeping. Revisit only with a measured `R` problem.
- **Result cache keyed by path**: `resolve` is called once per
  navigation in realistic flows; a cache trades the §2 floor for a
  hash lookup plus key-clone on insert and invalidation questions.
- **Changing `Params` away from `BTreeMap<String,String>`** (Vec,
  hash map, small-string types): breaks the public type alias and
  indexing/ordering behaviour for every caller. Also unnecessary:
  after P1 the only `BTreeMap` built is the winner's, ~1 node alloc
  for realistic `P`, dwarfed by the mandatory `2·P` strings.
- **Segment storage as ranges into `pattern`** instead of
  `Vec<String>` (§4.1): source-compatible (struct literal already
  impossible), but `pattern` is a pub field — external code mutating
  it after construction currently desynchronises `segments` benignly
  (matching uses segments, `resolve` returns the mutated pattern);
  ranges would slice the mutated string and could panic on
  non-boundary offsets. Construction is cold and resident saving is
  ~KB; not worth the semantic risk now.
- **Percent-decoding, query handling inside `resolve`**: behaviour
  changes, explicitly out of scope (decoding is documented as the
  caller's job, `lib.rs:59-60`).

## 6. Semantics any rewrite must preserve

P0–P2 are only "no-break" if these behaviours — all pinned by
existing tests in `crates/lumen-router/tests/` plus the `lib.rs` unit
tests — stay identical:

- Empty segments are dropped everywhere: leading/trailing/duplicate
  slashes (`root.rs`, `trailing_slash.rs`: `//users//42//` ≡
  `/users/42`); `""` and `/` are the zero-segment path.
- Query is stripped at the **first** `?` for matching; the rest is
  ignored by `resolve`/`match_path` (`parse_query` is separate).
- First-match wins in registration order; no specificity sorting.
- `*` is a wildcard only as a whole segment, and the code treats
  **any** `*` segment as terminal (returns immediately, ignoring
  pattern segments after it) — the P2 prefix index must be the
  *first* `*`. `*rest` = remaining non-empty segments joined with
  single `/`, `""` when none remain (`wildcard.rs`); segment-boundary
  prefix matching (`/filesXYZ` does not match `/files/*`).
- `:param` only when the segment starts with `:`; the remainder is
  the name, including `":"` → empty name. Duplicate param names:
  later insert overwrites (build phase uses plain `insert`).
- Params values/keys are raw (no percent-decoding), owned `String`s
  in a `BTreeMap` (sorted iteration), exactly as today.
- Slice boundaries: segments split at ASCII `/` and names sliced
  after ASCII `:` are valid UTF-8 boundaries by construction.

## 7. Expected end state and how to verify (follow-up ticket)

Per `resolve` after P0+P1+P2:

| Outcome | Allocations |
|---|---|
| Miss (any `K`,`H`) | 0 |
| Hit, static route | 1 (pattern clone) |
| Hit with `P` param entries | `1 + 2·P` strings + winner `BTreeMap` node(s) ≥1 |
| `match_path` direct hit | one less string than `resolve` (no pattern clone) |
| `parse_query` (unchanged) | `2·Q` strings (± empty corners) + map node(s) ≥1 |

Verification plan for the implementation ticket (per
`docs/perf-budget.md` method, since no harness exists yet):

1. Deterministic: a counting-allocator test/binary (the
   `#[global_allocator]` wrapper sketched in `perf-budget.md` §2)
   asserting the table above on the §2 scenarios — root, static,
   tutorial, mid-table, late wildcard, partial-waste, 50-route miss.
   Allocation counts are implementation-stable across debug/release
   and catch regressions without timing noise. (This doc's counts
   are source-level logical allocations; the harness confirms the
   allocator-call reality, including the §0 `Vec`-growth caveat.)
2. Behaviour: existing `cargo test -p lumen-router` suite passes
   unchanged — it already pins every §6 rule.
3. Timing (once the harness from `perf-budget.md` exists):
   `--release`, median of 5 runs, reporting `K`/`H`/`R` per scenario
   alongside ns/resolve; absolute budget proposal for a future
   `perf-budget.md` row: miss = 0 allocs, hit ≤ formula above.

Order of work when picked up: P0+P1 as one internal rewrite of
`match_path`/`resolve` in `lib.rs` (they compose; the two-phase walk
needs the borrowed scanner), then P2's metadata as a tiny follow-up
in the same file. P3 only on measured caller demand.
