# lumivy-router

Path-pattern routing with zero-allocation misses, specificity priority, percent-decoding, query parsing, navigation guards, and reactive SPA UI helpers (`link`, `nav_link`, `router_view`, `attach_popstate`).

## Usage

```rust
use lumivy_router::{percent_decode, Route, Router};

let route = Route::new("/users/:id");
let params = route.match_path("/users/42").unwrap();
assert_eq!(params["id"], "42");

let router = Router::with_path(&["/", "/users/:id", "/users/new"], "/");
assert_eq!(router.resolve("/users/new").unwrap().0, "/users/new");
router.navigate("/users/42");
assert_eq!(router.path(), "/users/42");
assert_eq!(percent_decode("hello%20world"), "hello world");
```

Features:
- **Specificity sorting**: `static > :param > *` wildcard.
- **Navigation guards**: `add_guard`, `add_route_guard`, `try_navigate`, redirect-loop detection (`NavOutcome`).
- **SPA UI**: `link`, `nav_link` (with active class toggle), `router_view`, `navigate_browser`, `attach_popstate`.
- **Nested routes**: `Routes` with layouts, `Outlet` and `routes_view`; layouts stay mounted while child pages change.

See [`docs/routing.md`](../../docs/routing.md).

## License

MIT
