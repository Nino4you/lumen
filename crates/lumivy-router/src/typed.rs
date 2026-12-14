//! Typed readers for [`Params`]: look a key up once, parse on demand.
//!
//! # Contract
//!
//! - Missing key -> `None` for every reader.
//! - [`get_str`] borrows the stored value (no allocation); a present
//!   empty value is `Some("")`.
//! - [`get_i64`] / [`get_bool`] delegate to `str::parse`, so they accept
//!   exactly what the standard parser accepts and return `None` for
//!   everything else — no trimming, no case folding, no `1`/`yes`
//!   booleans, no overflow wrap-around. In particular `" 42"`, `"42 "`,
//!   `"1_000"`, `"3.0"`, `"True"`, `"1"` and `""` are all `None`.
//! - The free functions are the primitives; the [`TypedParams`] trait
//!   is sugar over them for `params.get_i64("id")` call sites.
//!
//! # Performance
//!
//! One `BTreeMap` lookup per call (`O(log n)` in the param count, which
//! is tiny for route params), zero allocation except inside `parse`.

use crate::Params;

/// Borrow the value stored under `key`, or `None` if absent.
///
/// ```rust
/// use lumivy_router::typed::get_str;
/// use lumivy_router::Params;
///
/// let mut p = Params::new();
/// p.insert("id".into(), "42".into());
/// assert_eq!(get_str(&p, "id"), Some("42"));
/// assert_eq!(get_str(&p, "missing"), None);
/// ```
pub fn get_str<'a>(params: &'a Params, key: &str) -> Option<&'a str> {
    params.get(key).map(String::as_str)
}

/// Parse the value under `key` as `i64` (`str::parse` semantics).
///
/// ```rust
/// use lumivy_router::typed::get_i64;
/// use lumivy_router::Params;
///
/// let mut p = Params::new();
/// p.insert("id".into(), "42".into());
/// p.insert("slug".into(), "hello".into());
/// assert_eq!(get_i64(&p, "id"), Some(42));
/// assert_eq!(get_i64(&p, "slug"), None);
/// assert_eq!(get_i64(&p, "missing"), None);
/// ```
pub fn get_i64(params: &Params, key: &str) -> Option<i64> {
    get_str(params, key)?.parse().ok()
}

/// Parse the value under `key` as `bool`: only `"true"` / `"false"`.
///
/// ```rust
/// use lumivy_router::typed::get_bool;
/// use lumivy_router::Params;
///
/// let mut p = Params::new();
/// p.insert("flag".into(), "true".into());
/// assert_eq!(get_bool(&p, "flag"), Some(true));
/// assert_eq!(get_bool(&p, "missing"), None);
/// ```
pub fn get_bool(params: &Params, key: &str) -> Option<bool> {
    get_str(params, key)?.parse().ok()
}

/// Extension trait sugar over the free functions above; import it to
/// call `params.get_i64("id")` instead of `get_i64(&params, "id")`.
pub trait TypedParams {
    fn get_str(&self, key: &str) -> Option<&str>;
    fn get_i64(&self, key: &str) -> Option<i64>;
    fn get_bool(&self, key: &str) -> Option<bool>;
}

impl TypedParams for Params {
    fn get_str(&self, key: &str) -> Option<&str> {
        crate::typed::get_str(self, key)
    }

    fn get_i64(&self, key: &str) -> Option<i64> {
        crate::typed::get_i64(self, key)
    }

    fn get_bool(&self, key: &str) -> Option<bool> {
        crate::typed::get_bool(self, key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{parse_query, Route};

    fn sample() -> Params {
        Params::from([
            ("id".to_string(), "42".to_string()),
            ("neg".to_string(), "-7".to_string()),
            ("zero".to_string(), "0".to_string()),
            ("plus".to_string(), "+3".to_string()),
            ("flag".to_string(), "true".to_string()),
            ("off".to_string(), "false".to_string()),
            ("name".to_string(), "hello".to_string()),
            ("empty".to_string(), String::new()),
            ("float".to_string(), "3.0".to_string()),
            ("big".to_string(), "9999999999999999999999".to_string()),
            ("space".to_string(), " 42".to_string()),
            ("yes".to_string(), "yes".to_string()),
        ])
    }

    #[test]
    fn get_str_present_missing_and_empty() {
        let p = sample();
        assert_eq!(get_str(&p, "name"), Some("hello"));
        assert_eq!(get_str(&p, "empty"), Some(""));
        assert_eq!(get_str(&p, "missing"), None);
        assert_eq!(get_str(&Params::new(), "name"), None);
    }

    #[test]
    fn get_i64_parses_valid_integers() {
        let p = sample();
        assert_eq!(get_i64(&p, "id"), Some(42));
        assert_eq!(get_i64(&p, "neg"), Some(-7));
        assert_eq!(get_i64(&p, "zero"), Some(0));
        assert_eq!(get_i64(&p, "plus"), Some(3));
    }

    #[test]
    fn get_i64_rejects_unparsable_values() {
        let p = sample();
        // Non-numeric, float, overflow, untrimmed whitespace, empty.
        for key in ["name", "flag", "float", "big", "space", "empty"] {
            assert_eq!(get_i64(&p, key), None, "key {key}");
        }
        assert_eq!(get_i64(&p, "missing"), None);
    }

    #[test]
    fn get_i64_accepts_range_extremes() {
        let p = Params::from([
            ("min".to_string(), i64::MIN.to_string()),
            ("max".to_string(), i64::MAX.to_string()),
        ]);
        assert_eq!(get_i64(&p, "min"), Some(i64::MIN));
        assert_eq!(get_i64(&p, "max"), Some(i64::MAX));
    }

    #[test]
    fn get_bool_accepts_only_true_and_false() {
        let p = sample();
        assert_eq!(get_bool(&p, "flag"), Some(true));
        assert_eq!(get_bool(&p, "off"), Some(false));
    }

    #[test]
    fn get_bool_rejects_unparsable_values() {
        let p = sample();
        // "yes" (and any non-"true"/"false" spelling) is unparsable.
        for key in ["yes", "id", "name", "empty"] {
            assert_eq!(get_bool(&p, key), None, "key {key}");
        }
        assert_eq!(get_bool(&p, "missing"), None);
        let p = Params::from([("one".to_string(), "1".to_string())]);
        assert_eq!(get_bool(&p, "one"), None);
    }

    #[test]
    fn trait_methods_match_free_functions() {
        let p = sample();
        assert_eq!(p.get_str("name"), get_str(&p, "name"));
        assert_eq!(p.get_i64("id"), get_i64(&p, "id"));
        assert_eq!(p.get_i64("float"), None);
        assert_eq!(p.get_bool("flag"), get_bool(&p, "flag"));
        assert_eq!(p.get_bool("missing"), None);
    }

    #[test]
    fn reads_route_match_params() {
        let p = Route::new("/users/:id").match_path("/users/42").unwrap();
        assert_eq!(p.get_i64("id"), Some(42));
        assert_eq!(p.get_str("id"), Some("42"));
    }

    #[test]
    fn reads_parsed_query_params() {
        let q = parse_query("?page=3&flag=true&broken=x");
        assert_eq!(q.get_i64("page"), Some(3));
        assert_eq!(q.get_bool("flag"), Some(true));
        assert_eq!(q.get_i64("broken"), None);
        assert_eq!(q.get_str("missing"), None);
    }
}
