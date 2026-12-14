//! Actual behavior of `Route::new("/files/*")`:
//! splitting is segment-based (`split` drops empty segments), so the
//! trailing `*` captures zero or more remaining segments as `"*rest"`.
//! In particular `/files` and `/files/` both match with `*rest == ""`,
//! while `/filesXYZ` does not match (prefix must end on a segment boundary).

use lumivy_router::Route;

#[test]
fn empty_rest_with_trailing_slash() {
    let r = Route::new("/files/*");
    let m = r
        .match_path("/files/")
        .expect("trailing slash: wildcard captures zero segments");
    assert_eq!(m["*rest"], "");
}

#[test]
fn exact_prefix_without_slash_segment() {
    // No slash and no segment after the prefix: still matches, empty rest.
    let r = Route::new("/files/*");
    let m = r
        .match_path("/files")
        .expect("exact prefix: wildcard captures zero segments");
    assert_eq!(m["*rest"], "");
}

#[test]
fn nested_path_captures_rest_joined_by_slash() {
    let r = Route::new("/files/*");
    let m = r.match_path("/files/a/b.txt").unwrap();
    assert_eq!(m["*rest"], "a/b.txt");
    let m = r.match_path("/files/a/b/c/d").unwrap();
    assert_eq!(m["*rest"], "a/b/c/d");
}

#[test]
fn string_prefix_without_segment_boundary_does_not_match() {
    // Segment-wise, not string-prefix, matching.
    let r = Route::new("/files/*");
    assert!(r.match_path("/filesXYZ").is_none());
    assert!(r.match_path("/filesXYZ/a").is_none());
    assert!(r.match_path("/file").is_none());
    assert!(r.match_path("/other/a/b").is_none());
}
