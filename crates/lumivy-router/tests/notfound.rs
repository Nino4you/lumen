//! Not-found fallback as a user would wire it: a trailing wildcard
//! route in `Router::new`. Actual behavior: `resolve` returns the
//! first matching pattern, so `"/*"` listed last catches every
//! otherwise-unmatched path, while `"/notfound/*"` only matches
//! paths under `/notfound/` and is not a global fallback.

use lumivy_router::{Route, Router};

#[test]
fn slash_star_fallback_catches_unknown_paths_via_resolve() {
    let r = Router::new(&["/", "/users/:id", "/*"]);

    let (pattern, params) = r.resolve("/nope").expect("unknown path falls back");
    assert_eq!(pattern, "/*");
    assert_eq!(params["*rest"], "nope");

    let (pattern, params) = r
        .resolve("/deeply/nested/nope")
        .expect("unknown nested path falls back");
    assert_eq!(pattern, "/*");
    assert_eq!(params["*rest"], "deeply/nested/nope");

    // Query string is stripped before matching.
    let (pattern, params) = r.resolve("/nope?x=1").expect("fallback with query");
    assert_eq!(pattern, "/*");
    assert_eq!(params["*rest"], "nope");
}

#[test]
fn earlier_routes_take_precedence_over_fallback() {
    let r = Router::new(&["/", "/users/:id", "/*"]);

    let (pattern, params) = r.resolve("/").expect("root matches first route");
    assert_eq!(pattern, "/");
    assert!(params.is_empty());

    let (pattern, params) = r.resolve("/users/42").expect("known route matches");
    assert_eq!(pattern, "/users/:id");
    assert_eq!(params["id"], "42");
}

#[test]
fn slash_star_route_matches_everything_including_root() {
    let r = Route::new("/*");
    assert_eq!(
        r.match_path("/anything/here").unwrap()["*rest"],
        "anything/here"
    );
    assert_eq!(r.match_path("/").unwrap()["*rest"], "");

    // With no earlier route, the fallback also claims the root.
    let router = Router::new(&["/*"]);
    let (pattern, params) = router.resolve("/").expect("root falls back");
    assert_eq!(pattern, "/*");
    assert_eq!(params["*rest"], "");
}

#[test]
fn fallback_listed_first_shadows_later_routes() {
    // Specificity priority (static > param > wildcard) beats registration
    // order: /users/:id wins over /* even when /* is listed first. The
    // wildcard still catches everything else.
    let r = Router::new(&["/*", "/users/:id"]);
    let (pattern, params) = r.resolve("/users/42").unwrap();
    assert_eq!(pattern, "/users/:id");
    assert_eq!(params["id"], "42");
    let (pattern, params) = r.resolve("/other").unwrap();
    assert_eq!(pattern, "/*");
    assert_eq!(params["*rest"], "other");
}

#[test]
fn notfound_prefixed_wildcard_is_not_a_global_fallback() {
    let r = Router::new(&["/", "/users/:id", "/notfound/*"]);

    // Unknown paths outside /notfound/ do not resolve at all.
    assert!(r.resolve("/nope").is_none());
    assert!(r.resolve("/deeply/nope").is_none());
    assert!(r.resolve("/notfoundXYZ").is_none());

    // Only paths under /notfound/ reach the wildcard route.
    let (pattern, params) = r.resolve("/notfound").expect("exact prefix matches");
    assert_eq!(pattern, "/notfound/*");
    assert_eq!(params["*rest"], "");

    let (pattern, params) = r.resolve("/notfound/nope").expect("under /notfound/");
    assert_eq!(pattern, "/notfound/*");
    assert_eq!(params["*rest"], "nope");
}
