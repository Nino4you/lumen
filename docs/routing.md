# Routing & SPA UI (`lumivy-router`)

`lumivy-router` provides pattern matching, specificity ordering, percent-decoding, query parsing, typed params, navigation guards, and reactive SPA UI helpers.

## Patterns & Specificity

- Static segments (`/users/new`), named params (`/users/:id`), trailing wildcards (`/files/*` capturing `*rest`).
- Specificity priority (left to right): `static > :param > *`. Exhausted routes beat wildcard continuations (`/` over `/*`).
- Matching parses segments onto a stack-allocated `[&str; 16]` (`StackSegs`), so unmatched `resolve()` scans take **0 heap allocations**.
- Percent-decoding (`percent_decode`) handles `%XX` once (`+` stays literal); malformed escapes fall back safely.
- `parse_query("?a=1&b=two")` yields `Params` (`BTreeMap<String, String>`); `TypedParams` exposes `get_str`, `get_i64`, `get_bool`.

## Reactive `Router` & Navigation Guards

`Router` (`Clone`) holds `routes: Rc<Vec<Route>>`, `current: Signal<String>`, and shared guard state:

- `Router::new(&[...])` / `Router::with_path(&[...], "/initial")`
- `resolve(path)` / `resolve_current()`
- `add_guard(|req: &NavRequest<'_>| GuardDecision)` — global guard evaluated before per-route guards
- `add_route_guard("/pattern", |req| GuardDecision)` — runs when resolved pattern matches
- `GuardDecision::{Allow, Block, Redirect(next)}` — multi-hop redirects are evaluated up to `MAX_REDIRECTS = 8` before committing a single `current.set(final_path)` (loops return `NavOutcome::RedirectLoop`)
- `try_navigate(to) -> NavOutcome::{Allowed(String), Blocked, RedirectLoop}`
- `navigate(to)` / `navigate_browser(to)` (on `wasm32`, plans guards first, then calls `history.pushState`)
- `attach_popstate(scope)` — registers browser `popstate` handler (guarded via `replaceState`) and removes it on `scope.dispose()`

## SPA UI Helpers

- `link(&router, "/about", "About")` — renders `<a href="/about" data-lumivy-link="">About</a>`; `lumivy-web` prevents full-page reload on click and calls `router.navigate_browser`.
- `nav_link(&router, "/users/42", "active", "Ada")` — like `link`, plus reactively toggles `active` class and `aria-current="page"`.
- `router_view(&router, |matched| ...)` — mounts the active route view inside a child `Scope` and disposes the previous page's `Scope` on navigation.
