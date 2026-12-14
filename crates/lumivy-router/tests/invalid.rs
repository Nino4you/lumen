//! Invalid/edge patterns: `Route::new` performs no validation, so these
//! are accepted silently and `match_path` behavior follows mechanically
//! from `split` (drop empty segments) and the segment scan:
//! - `""` (and slashes-only patterns) split to zero segments, like `"/"`.
//! - `":"` is a param whose name is `""` (`strip_prefix(':')`).
//! - `"*"` as a whole segment is the wildcard: it captures the rest as
//!   `"*rest"` and returns immediately, ignoring later pattern segments.
//! - `"**"` is not special: it is a literal segment.
//! - Duplicate param names overwrite in the `Params` map: last wins.

use lumivy_router::{Params, Route, Router};

fn params(pairs: &[(&str, &str)]) -> Params {
    pairs
        .iter()
        .map(|&(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

#[test]
fn empty_pattern_matches_only_empty_paths() {
    // "", "/" and "///" all split to zero segments.
    for pattern in ["", "/", "///"] {
        let r = Route::new(pattern);
        assert_eq!(r.pattern, pattern);
        assert_eq!(r.match_path(""), Some(Params::new()), "pattern {pattern:?}");
        assert_eq!(
            r.match_path("/"),
            Some(Params::new()),
            "pattern {pattern:?}"
        );
        assert_eq!(
            r.match_path("//"),
            Some(Params::new()),
            "pattern {pattern:?}"
        );
        assert_eq!(
            r.match_path("/?q=1"),
            Some(Params::new()),
            "pattern {pattern:?}"
        );
        assert_eq!(r.match_path("/a"), None, "pattern {pattern:?}");
        assert_eq!(r.match_path("/a/b"), None, "pattern {pattern:?}");
    }
}

#[test]
fn bare_colon_captures_under_empty_name() {
    // ":" and "/:" split to [":"], a param named "".
    for pattern in [":", "/:", "/:/"] {
        let r = Route::new(pattern);
        assert_eq!(
            r.match_path("/x"),
            Some(params(&[("", "x")])),
            "pattern {pattern:?}"
        );
        assert_eq!(
            r.match_path("x"),
            Some(params(&[("", "x")])),
            "pattern {pattern:?}"
        );
        // Query is stripped before matching.
        assert_eq!(
            r.match_path("/x?q=1"),
            Some(params(&[("", "x")])),
            "pattern {pattern:?}"
        );
        assert_eq!(r.match_path(""), None, "pattern {pattern:?}");
        assert_eq!(r.match_path("/"), None, "pattern {pattern:?}");
        assert_eq!(r.match_path("/x/y"), None, "pattern {pattern:?}");
    }
}

#[test]
fn bare_colon_in_context_still_requires_a_segment() {
    let r = Route::new("/users/:");
    assert_eq!(r.match_path("/users/42"), Some(params(&[("", "42")])));
    // An empty param name does not make the segment optional.
    assert_eq!(r.match_path("/users"), None);
    assert_eq!(r.match_path("/users/"), None);
    assert_eq!(r.match_path("/users/42/extra"), None);
    assert_eq!(r.match_path("/groups/42"), None);
}

#[test]
fn bare_star_matches_every_path() {
    // "*", "/*" and "/*/" all split to ["*"].
    for pattern in ["*", "/*", "/*/"] {
        let r = Route::new(pattern);
        assert_eq!(
            r.match_path(""),
            Some(params(&[("*rest", "")])),
            "pattern {pattern:?}"
        );
        assert_eq!(
            r.match_path("/"),
            Some(params(&[("*rest", "")])),
            "pattern {pattern:?}"
        );
        assert_eq!(
            r.match_path("/a"),
            Some(params(&[("*rest", "a")])),
            "pattern {pattern:?}"
        );
        assert_eq!(
            r.match_path("/a/b/c"),
            Some(params(&[("*rest", "a/b/c")])),
            "pattern {pattern:?}"
        );
        assert_eq!(
            r.match_path("a/b"),
            Some(params(&[("*rest", "a/b")])),
            "pattern {pattern:?}"
        );
        // Empty path segments collapse before the rest is joined.
        assert_eq!(
            r.match_path("//a//b//"),
            Some(params(&[("*rest", "a/b")])),
            "pattern {pattern:?}"
        );
        assert_eq!(
            r.match_path("/a?q=1"),
            Some(params(&[("*rest", "a")])),
            "pattern {pattern:?}"
        );
    }
}

#[test]
fn double_star_is_a_literal_segment_not_a_wildcard() {
    for pattern in ["**", "/**"] {
        let r = Route::new(pattern);
        // Only the literal segment "**" matches, with no params.
        assert_eq!(
            r.match_path("/**"),
            Some(Params::new()),
            "pattern {pattern:?}"
        );
        assert_eq!(
            r.match_path("**"),
            Some(Params::new()),
            "pattern {pattern:?}"
        );
        assert_eq!(r.match_path(""), None, "pattern {pattern:?}");
        assert_eq!(r.match_path("/"), None, "pattern {pattern:?}");
        assert_eq!(r.match_path("/*"), None, "pattern {pattern:?}");
        assert_eq!(r.match_path("/a"), None, "pattern {pattern:?}");
        assert_eq!(r.match_path("/**/a"), None, "pattern {pattern:?}");
        assert_eq!(r.match_path("/a/**"), None, "pattern {pattern:?}");
    }
}

#[test]
fn double_star_in_longer_pattern_is_literal() {
    let r = Route::new("/files/**");
    assert_eq!(r.match_path("/files/**"), Some(Params::new()));
    // Trailing slash on the pattern splits away to the same segments.
    assert_eq!(
        Route::new("/files/**/").match_path("/files/**"),
        Some(Params::new())
    );
    assert_eq!(r.match_path("/files/*"), None);
    assert_eq!(r.match_path("/files/a"), None);
    assert_eq!(r.match_path("/files/a/b"), None);
    assert_eq!(r.match_path("/files"), None);

    // "***" is likewise a literal segment.
    let r = Route::new("/***");
    assert_eq!(r.match_path("/***"), Some(Params::new()));
    assert_eq!(r.match_path("/a"), None);
    assert_eq!(r.match_path("/**"), None);
}

#[test]
fn double_star_before_real_wildcard_gates_the_wildcard() {
    // "/**/*": literal "**" first, then the real "*" wildcard.
    let r = Route::new("/**/*");
    assert_eq!(r.match_path("/**"), Some(params(&[("*rest", "")])));
    assert_eq!(r.match_path("/**/a/b"), Some(params(&[("*rest", "a/b")])));
    assert_eq!(r.match_path("/a/b"), None);
    assert_eq!(r.match_path("/*"), None);
}

#[test]
fn star_prefixed_segment_is_literal_not_wildcard() {
    // Only a segment that is exactly "*" is the wildcard.
    let r = Route::new("/files/*rest");
    assert_eq!(r.match_path("/files/*rest"), Some(Params::new()));
    assert_eq!(r.match_path("/files/*"), None);
    assert_eq!(r.match_path("/files/a"), None);
    assert_eq!(r.match_path("/files/a/b"), None);
}

#[test]
fn param_plus_trailing_wildcard() {
    let r = Route::new("/users/:id/*");
    // Wildcard captures zero segments when nothing follows the param.
    assert_eq!(
        r.match_path("/users/42"),
        Some(params(&[("id", "42"), ("*rest", "")]))
    );
    assert_eq!(
        r.match_path("/users/42/"),
        Some(params(&[("id", "42"), ("*rest", "")]))
    );
    assert_eq!(
        r.match_path("/users/42/posts/7"),
        Some(params(&[("id", "42"), ("*rest", "posts/7")]))
    );
    // Segments before the wildcard are still checked normally.
    assert_eq!(r.match_path("/users"), None);
    assert_eq!(r.match_path("/groups/42/x"), None);

    let r = Route::new("/:lang/files/*");
    assert_eq!(
        r.match_path("/en/files/a/b"),
        Some(params(&[("lang", "en"), ("*rest", "a/b")]))
    );
    assert_eq!(r.match_path("/en/other/a"), None);
}

#[test]
fn wildcard_in_middle_ignores_following_pattern() {
    // The scan returns at "*", so "edit" is never checked literally.
    let r = Route::new("/files/*/edit");
    assert_eq!(
        r.match_path("/files/a/edit"),
        Some(params(&[("*rest", "a/edit")]))
    );
    assert_eq!(
        r.match_path("/files/a/b"),
        Some(params(&[("*rest", "a/b")]))
    );
    assert_eq!(r.match_path("/files"), Some(params(&[("*rest", "")])));
    assert_eq!(r.match_path("/other/a/edit"), None);
}

#[test]
fn wildcard_first_makes_following_params_unreachable() {
    let r = Route::new("/*/:id");
    let m = r.match_path("/x/y").expect("wildcard matches everything");
    assert_eq!(m, params(&[("*rest", "x/y")]));
    assert_eq!(m.get("id"), None);
    assert_eq!(r.match_path(""), Some(params(&[("*rest", "")])));
}

#[test]
fn param_named_rest_collides_with_wildcard_capture() {
    // "/:*rest/*": the param writes "*rest" first, then the wildcard
    // inserts over it, so the first segment's value is lost.
    let r = Route::new("/:*rest/*");
    let m = r.match_path("/first/a/b").unwrap();
    assert_eq!(m.len(), 1);
    assert_eq!(m["*rest"], "a/b");
    // Even the would-be param value is overwritten by the empty rest.
    assert_eq!(r.match_path("/first"), Some(params(&[("*rest", "")])));

    // Reverse order: the wildcard returns before ":*rest" is reached.
    let r = Route::new("/*/:*rest");
    assert_eq!(r.match_path("/a/b"), Some(params(&[("*rest", "a/b")])));
}

#[test]
fn param_named_star_is_distinct_from_wildcard() {
    // ":*" captures under the key "*"; only a bare "*" segment wildcards.
    let r = Route::new("/:*/*");
    assert_eq!(
        r.match_path("/a/b/c"),
        Some(params(&[("*", "a"), ("*rest", "b/c")]))
    );
    let r = Route::new("/:*");
    assert_eq!(r.match_path("/v"), Some(params(&[("*", "v")])));
    assert_eq!(r.match_path("/v/w"), None);
}

#[test]
fn duplicate_param_names_last_wins() {
    let r = Route::new("/users/:id/posts/:id");
    let m = r.match_path("/users/42/posts/7").unwrap();
    // BTreeMap insert overwrites: second "id" replaces the first.
    assert_eq!(m.len(), 1);
    assert_eq!(m, params(&[("id", "7")]));
    assert_eq!(
        r.match_path("/users/42/posts/42"),
        Some(params(&[("id", "42")]))
    );
    // Both occurrences must still be present in the path.
    assert_eq!(r.match_path("/users/42/posts"), None);
    assert_eq!(r.match_path("/users/42"), None);
}

#[test]
fn duplicate_param_names_nonadjacent_and_repeated() {
    let r = Route::new("/:a/:b/:a");
    let m = r.match_path("/1/2/3").unwrap();
    assert_eq!(m.len(), 2);
    assert_eq!(m, params(&[("a", "3"), ("b", "2")]));

    let r = Route::new("/:id/:id/:id");
    assert_eq!(r.match_path("/a/b/c"), Some(params(&[("id", "c")])));
}

#[test]
fn duplicate_empty_param_names_last_wins() {
    // ":" twice: both capture under "", last wins.
    let r = Route::new("/:/:");
    let m = r.match_path("/a/b").unwrap();
    assert_eq!(m.len(), 1);
    assert_eq!(m, params(&[("", "b")]));

    let r = Route::new("/:x/:/:x");
    assert_eq!(
        r.match_path("/a/b/c"),
        Some(params(&[("", "b"), ("x", "c")]))
    );
}

#[test]
fn invalid_patterns_are_accepted_without_panic_or_normalization() {
    // Route::new never rejects a pattern; `pattern` keeps the input as-is.
    for pattern in [
        "",
        ":",
        "*",
        "**",
        "***",
        "/:id/:id",
        "/files/*/edit",
        "/:*rest/*",
        "/**/*",
    ] {
        let r = Route::new(pattern);
        assert_eq!(r.pattern, pattern);
    }
}

#[test]
fn router_resolves_invalid_patterns_by_same_rules() {
    // First match wins: literal "**" beats the later "*" catch-all there,
    // and "*" swallows everything else.
    let router = Router::new(&["**", "*"]);
    assert_eq!(
        router.resolve("/**"),
        Some(("**".to_string(), Params::new()))
    );
    assert_eq!(
        router.resolve("/other/path"),
        Some(("*".to_string(), params(&[("*rest", "other/path")])))
    );
}
