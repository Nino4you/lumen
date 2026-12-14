# Route Priority: First-Match Today, Specificity Proposal

Status: design proposal only — no code change yet.
Scope: `crates/lumen-router/src/lib.rs` (`Router::resolve`, `Route::match_path`).

## 1. Current behavior: first-match wins

Priority today is purely the order in which patterns are registered.

- `Router::new(patterns)` stores the patterns in declaration order in
  `routes: Vec<Route>` (`lib.rs:77-82`).
- `Router::resolve(path)` (`lib.rs:84-88`) is a linear scan:
  `routes.iter().find_map(|r| r.match_path(path)...)`. The first route whose
  `match_path` returns `Some` wins; later routes are never tried.
- `Route::match_path` (`lib.rs:26-48`) is order-blind per segment:
  - a static segment must equal the path segment exactly,
  - a `:param` segment captures any single present segment,
  - a trailing `*` segment captures the rest as `*rest`.

Consequence: overlapping patterns are decided by registration order, not by
how specific they are. The existing test pins this down (`lib.rs:192-197`):

```rust
let r = Router::new(&["/", "/users/:id", "/users/new"]);
assert_eq!(r.resolve("/users/new").unwrap().0, "/users/:id"); // id = "new"
```

### Example: `/users/new` vs `/users/:id`

With `["/users/:id", "/users/new"]` in that order, resolving `/users/new`
returns `/users/:id` with `id = "new"` — the "new user" page is unreachable.
Registering the same routes as `["/users/new", "/users/:id"]` flips the
result. Correctness depends on every call site remembering to list specific
routes before generic ones, with no compiler or runtime hint when they don't.

## 2. Proposal: static > param > wildcard

Rank routes by specificity, independent of registration order:

- segment ranks: **static (2) > `:param` (1) > `*` wildcard (0)**.
- Compare two patterns **segment by segment, left to right** (lexicographic
  on the rank sequence). The first differing segment decides; the more
  specific pattern wins. Leftmost-first reflects URL hierarchy: in
  `/users/:id` vs `/:section/new` both match `/users/new`, and the static
  first segment `users` should win even though the second pattern has a
  static second segment.
- If one pattern is exhausted and the other continues with `*`, the
  exhausted (wildcard-free) pattern wins — e.g. `/` beats `/*` for `/`,
  `/files` beats `/files/*` for `/files`. (Exhausted vs static/param cannot
  both match the same path, so this case only arises against a wildcard.)
- **Tie-break:** equally specific patterns (e.g. `/users/:id` vs
  `/users/:name`) keep their relative registration order. Use a stable sort,
  so behavior only changes where specificity actually differs.

Result for the example above, under any registration order:

| Path | Winning route | Params |
|---|---|---|
| `/users/new` | `/users/new` (static > param) | — |
| `/users/42` | `/users/:id` | `id = "42"` |
| `/files/a/b.txt` | `/files/*` (only match) | `*rest = "a/b.txt"` |

Likewise `/users/:id` beats `/*` for `/users/42` (param > wildcard), so a
catch-all keeps working as a fallback no matter where it is registered.

### Implementation sketch

Sort once in `Router::new`, leave `resolve` untouched:

```rust
let mut routes: Vec<Route> = patterns.iter().map(|p| Route::new(p)).collect();
// stable sort by descending segment-rank sequence (static > param > wildcard)
routes.sort_by(|a, b| rank_seq(b).cmp(&rank_seq(a)));
```

Rank is derivable from the already-split `Route.segments`
(`seg == "*"` → 0, `seg.starts_with(':')` → 1, otherwise → 2), so no new
public API and no change to `Route::match_path`, `Params`, or `parse_query`
is needed. Precomputing a `Vec<u8>` rank per route at construction is
optional; deriving it during the one-time sort is simpler.

## 3. Cost: sorting is negligible, hot path unchanged

- Sorting runs **once at construction**: `O(N log N × S)` comparisons for
  `N` routes of `S` segments. The crate's own module doc (`lib.rs:1-3`)
  states the premise: "routes are few, pages are many; don't over-engineer
  the hot path." Real route tables are tens of routes, not thousands, so
  this is microseconds of one-time work.
- `resolve` stays a single linear scan, `O(N × S)` — identical to today.
  No per-navigation sorting, no trie, no extra allocation on the hot path.
- The sort cost is dwarfed by what `match_path` already does per resolve:
  `split()` allocates a `Vec<String>` and clones segment strings for every
  candidate route tried. One-time rank derivation does not register next
  to that.
- Rejected alternative: ranking/scoring on every `resolve` call — same
  asymptotic scan, but pays comparison/allocation cost repeatedly for a
  result that cannot change between calls.

## 4. Migration risk

This is a **behavioral, potentially breaking change with no API change**:
signatures (`Router::new`, `resolve`, `Route::new`, `match_path`) stay the
same, so nothing fails to compile — affected routes silently start
resolving differently. That is the main risk.

Who is affected:

- **Apps with overlapping generic-before-specific registrations that
  accidentally work today** (or intentionally shadow a specific route):
  e.g. `"/users/:id"` listed before `"/users/new"` where `id = "new"` was
  relied upon, or a `":param"`/`"*"` route registered first and expected to
  win. After the change the specific route wins and the shadowing breaks.
- **Apps with equal-specificity overlaps** (`/users/:id` vs `/users/:name`):
  unaffected — stable sort keeps registration order as tie-break.
- **Typical apps** (specific routes first, catch-all `/*` or `/files/*`
  last): unaffected — specificity order matches their current declaration
  order.

Mitigations:

1. Call it out in release notes as a behavior change; suggest auditing
   route tables for overlapping patterns where a generic route precedes a
   specific one.
2. Update the pinning test `router_resolves_first_match` (`lib.rs:192-197`)
   to expect `/users/new`, and add coverage before/with the change:
   static > param, param > wildcard, wildcard-as-fallback regardless of
   position, left-to-right specificity (`/users/:id` vs `/:section/new`),
   exhausted-vs-wildcard (`/` vs `/*`), and stable order for equal
   specificity.
3. Consider a one-release deprecation window only if real users are known
   to depend on shadowing — there is no in-repo evidence of deliberate
   shadowing, and an opt-in flag would add API surface for a case the
   stable-sort tie-break already covers conservatively.
