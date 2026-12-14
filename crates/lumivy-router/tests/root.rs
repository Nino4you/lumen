//! Actual behavior of the root route `Route::new("/")`:
//! `split` drops empty segments, so `"/"`, `""` (and any slashes-only
//! path) all split to zero segments and match each other with empty
//! params. A non-empty path does not match root.

use lumivy_router::{Params, Route, Router};

#[test]
fn root_matches_slash() {
    let r = Route::new("/");
    assert_eq!(r.pattern, "/");
    assert_eq!(r.match_path("/"), Some(Params::new()));
}

#[test]
fn root_matches_empty_string() {
    let r = Route::new("/");
    assert_eq!(r.match_path(""), Some(Params::new()));
}

#[test]
fn root_matches_slashes_only_and_query() {
    let r = Route::new("/");
    // Slashes-only paths also split to zero segments.
    assert_eq!(r.match_path("//"), Some(Params::new()));
    assert_eq!(r.match_path("///"), Some(Params::new()));
    // Query is stripped before matching, so root still matches.
    assert_eq!(r.match_path("/?a=1"), Some(Params::new()));
    assert_eq!(r.match_path("?a=1"), Some(Params::new()));
}

#[test]
fn root_does_not_match_nonempty_path() {
    let r = Route::new("/");
    assert_eq!(r.match_path("/a"), None);
    assert_eq!(r.match_path("a"), None);
    assert_eq!(r.match_path("/a/b"), None);
}

#[test]
fn empty_pattern_behaves_like_root() {
    // `""` splits to zero segments, same as `"/"`.
    let r = Route::new("");
    assert_eq!(r.match_path("/"), Some(Params::new()));
    assert_eq!(r.match_path(""), Some(Params::new()));
    assert_eq!(r.match_path("/a"), None);
}

#[test]
fn router_resolves_root_for_slash_and_empty() {
    let router = Router::new(&["/", "/a"]);
    assert_eq!(router.resolve("/"), Some(("/".to_string(), Params::new())));
    assert_eq!(router.resolve(""), Some(("/".to_string(), Params::new())));
}

#[test]
fn router_root_does_not_swallow_other_paths() {
    let router = Router::new(&["/", "/a"]);
    assert_eq!(
        router.resolve("/a"),
        Some(("/a".to_string(), Params::new()))
    );
    assert_eq!(router.resolve("/nope"), None);
    assert_eq!(router.resolve("/a/b"), None);
}
