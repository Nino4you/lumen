# lumen-router

Path-pattern routing with params and query parsing: pattern matching
plus a reactive current-path signal (`Router::current`, backed by
`lumen-core`).

Routes are few and pages are many, so matching is a single linear scan
over path segments — no dependency-heavy route tree.

## Usage

```rust
use lumen_router::{percent_decode, Route, Router};

// A single route: ":id" captures one segment as a named param.
let route = Route::new("/users/:id");
let params = route.match_path("/users/42").unwrap();
assert_eq!(params["id"], "42");
assert!(route.match_path("/users/42/extra").is_none());

// A trailing "*" segment captures the rest as "*rest".
let files = Route::new("/files/*");
assert_eq!(files.match_path("/files/a/b.txt").unwrap()["*rest"], "a/b.txt");

// A route table. `with_path` starts at a given path (tests/SSR);
// `Router::new` starts at the browser path on WASM, "/" otherwise.
let router = Router::with_path(&["/", "/users/:id", "/users/new"], "/");
assert_eq!(router.resolve("/users/new").unwrap().0, "/users/new");
let (pattern, params) = router.resolve("/users/42").unwrap();
assert_eq!(pattern, "/users/:id");
assert_eq!(params["id"], "42");
assert!(router.resolve("/nope").is_none());

// Navigation updates the reactive current path.
router.navigate("/users/42");
assert_eq!(router.path(), "/users/42");

// Percent-decoding a single component, exactly once:
// "%XX" (case-insensitive hex) decodes, "+" stays literal.
assert_eq!(percent_decode("hello%20world"), "hello world");
assert_eq!(percent_decode("a+b"), "a+b");
```

`Route::match_path` ignores any `?query` suffix; use the exported
`parse_query` to parse a query string (`a=1&b=two`) into the same
`Params` map type (`BTreeMap<String, String>`), percent-decoding keys
and values.

## Specificity

`Router` sorts its routes most-specific first (stable sort, so
registration order breaks ties) and `resolve` returns the first match
in that order — registration order alone does not decide precedence.

Specificity compares segments lexicographically, left to right:
static segment ranks highest, then `:param`, then the `*` wildcard.
An exhausted pattern beats a wildcard continuation (`/` over `/*`,
`/files` over `/files/*`) but not a static/param continuation. So
`/users/new` beats `/users/:id` for the path `/users/new`, regardless
of the order they were registered in.

## License

MIT
