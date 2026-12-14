use lumivy_router::Route;

#[test]
fn trailing_slash_on_path_matches() {
    let r = Route::new("/users/:id");
    assert_eq!(r.match_path("/users/42").unwrap()["id"], "42");
    assert_eq!(r.match_path("/users/42/").unwrap()["id"], "42");
}

#[test]
fn trailing_slash_on_pattern_matches() {
    // split() trims '/' from both pattern and path, so both forms match.
    let r = Route::new("/users/:id/");
    assert_eq!(r.match_path("/users/42").unwrap()["id"], "42");
    assert_eq!(r.match_path("/users/42/").unwrap()["id"], "42");
}

#[test]
fn multiple_trailing_slashes_match() {
    let r = Route::new("/users/:id");
    assert_eq!(r.match_path("/users/42//").unwrap()["id"], "42");
}

#[test]
fn root_pattern_matches_only_root_paths() {
    let r = Route::new("/");
    assert!(r.match_path("/").unwrap().is_empty());
    // Actual behavior: "" and "//" split to zero segments, like "/".
    assert!(r.match_path("").unwrap().is_empty());
    assert!(r.match_path("//").unwrap().is_empty());
    assert!(r.match_path("/users").is_none());
    assert!(r.match_path("/users/42").is_none());
    assert!(r.match_path("/users/42/").is_none());
}

#[test]
fn param_route_does_not_match_root() {
    let r = Route::new("/users/:id");
    assert!(r.match_path("/").is_none());
    assert!(r.match_path("").is_none());
    assert!(r.match_path("//").is_none());
}

#[test]
fn double_slashes_are_tolerated() {
    // Actual behavior: split() filters empty segments, so runs of '/'
    // collapse in both the pattern and the path.
    let r = Route::new("/users/:id");
    assert_eq!(r.match_path("//users/42").unwrap()["id"], "42");
    assert_eq!(r.match_path("/users//42").unwrap()["id"], "42");
    assert_eq!(r.match_path("/users/42//").unwrap()["id"], "42");
    assert_eq!(r.match_path("///users///42///").unwrap()["id"], "42");

    let r = Route::new("//users//:id//");
    assert_eq!(r.match_path("/users/42").unwrap()["id"], "42");
    assert_eq!(r.match_path("/users/42/").unwrap()["id"], "42");
}

#[test]
fn trailing_slash_does_not_supply_missing_param() {
    let r = Route::new("/users/:id");
    assert!(r.match_path("/users").is_none());
    assert!(r.match_path("/users/").is_none());
    assert!(r.match_path("/users//").is_none());
}

#[test]
fn trailing_slash_does_not_hide_extra_segments() {
    let r = Route::new("/users/:id");
    assert!(r.match_path("/users/42/extra").is_none());
    assert!(r.match_path("/users/42/extra/").is_none());
}
