//! Tiny, dependency-light routing: pattern matching + a reactive
//! current-path signal. Matching is a single linear scan over segments —
//! routes are few, pages are many; don't over-engineer the hot path.

use lumen_core::{signal, Signal};
use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::BTreeMap;

pub type Params = BTreeMap<String, String>;

pub mod typed;
pub use typed::{get_bool, get_i64, get_str, TypedParams};

/// `"/users/:id"` matches `"/users/42"` with `id=42`.
/// A trailing `"*"` segment captures the rest as `"*rest"`.
#[derive(Clone, Debug)]
pub struct Route {
    pub pattern: String,
    segments: Vec<String>,
}

impl Route {
    pub fn new(pattern: &str) -> Self {
        Self {
            pattern: pattern.to_string(),
            segments: split(pattern),
        }
    }

    pub fn match_path(&self, path: &str) -> Option<Params> {
        let clean = path.split('?').next().unwrap_or(path);
        let have = split(clean);
        let mut params = Params::new();
        let mut i = 0;
        while i < self.segments.len() {
            let seg = &self.segments[i];
            if seg == "*" {
                let rest = &have[i.min(have.len())..];
                let joined = if rest.iter().any(|s| s.as_bytes().contains(&b'%')) {
                    // Decode each segment individually, then join.
                    let cap = rest.iter().map(|s| s.len() + 1).sum();
                    let mut joined = String::with_capacity(cap);
                    for (n, raw) in rest.iter().enumerate() {
                        if n > 0 {
                            joined.push('/');
                        }
                        joined.push_str(&percent_decode_cow(raw));
                    }
                    joined
                } else {
                    rest.join("/")
                };
                params.insert("*rest".into(), joined);
                return Some(params);
            }
            if i >= have.len() {
                return None;
            }
            if let Some(name) = seg.strip_prefix(':') {
                // Branch and name are from the raw pattern; only the value decodes.
                params.insert(name.to_string(), percent_decode_cow(&have[i]).into_owned());
            } else if seg != &have[i] {
                // Static: compare decoded on both sides (raw equality fast path above).
                if !seg.as_bytes().contains(&b'%') && !have[i].as_bytes().contains(&b'%') {
                    return None;
                }
                let pattern = percent_decode_cow(seg);
                let path = percent_decode_cow(&have[i]);
                if pattern != path {
                    return None;
                }
            }
            i += 1;
        }
        (i == have.len()).then_some(params)
    }
}

fn segment_rank(seg: &str) -> u8 {
    if seg == "*" {
        0
    } else if seg.starts_with(':') {
        1
    } else {
        2
    }
}

/// Specificity ordering (greater = more specific): segment ranks
/// compared lexicographically left to right: static (2), then param
/// (1), then wildcard (0). An exhausted pattern beats a wildcard
/// continuation (`/` over `/*`, `/files` over `/files/*`) but not a
/// static/param continuation.
fn specificity_cmp(a: &Route, b: &Route) -> Ordering {
    let n = a.segments.len().max(b.segments.len());
    for i in 0..n {
        match (a.segments.get(i), b.segments.get(i)) {
            (Some(x), Some(y)) => {
                let ord = segment_rank(x).cmp(&segment_rank(y));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (None, Some(y)) => {
                return if segment_rank(y) == 0 {
                    Ordering::Greater
                } else {
                    Ordering::Less
                };
            }
            (Some(x), None) => {
                return if segment_rank(x) == 0 {
                    Ordering::Less
                } else {
                    Ordering::Greater
                };
            }
            (None, None) => return Ordering::Equal,
        }
    }
    Ordering::Equal
}

fn split(p: &str) -> Vec<String> {
    p.trim_matches('/')
        .split('/')
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Core decoder. Zero-allocation when there is no `%` (and when no valid
/// escape exists): the scan discovers this before allocating. The buffer
/// is allocated lazily at the first valid escape, seeded with the prefix.
fn percent_decode_cow(component: &str) -> Cow<'_, str> {
    let bytes = component.as_bytes();
    if !bytes.contains(&b'%') {
        return Cow::Borrowed(component);
    }
    let mut out: Option<Vec<u8>> = None;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let decoded = if i + 2 < bytes.len() {
                match (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                    (Some(h), Some(l)) => Some((h << 4) | l),
                    _ => None,
                }
            } else {
                None
            };
            match decoded {
                Some(byte) => {
                    let buf = out.get_or_insert_with(|| {
                        let mut v = Vec::with_capacity(bytes.len());
                        v.extend_from_slice(&bytes[..i]);
                        v
                    });
                    buf.push(byte);
                    i += 3;
                }
                // Malformed escape: literal '%', resume right after it.
                None => {
                    if let Some(buf) = out.as_mut() {
                        buf.push(b'%');
                    }
                    i += 1;
                }
            }
            continue;
        }
        if let Some(buf) = out.as_mut() {
            buf.push(bytes[i]);
        }
        i += 1;
    }
    match out {
        None => Cow::Borrowed(component),
        // Valid hex but invalid UTF-8: whole component falls back to raw.
        Some(buf) => match String::from_utf8(buf) {
            Ok(s) => Cow::Owned(s),
            Err(_) => Cow::Borrowed(component),
        },
    }
}

/// Percent-decode one component exactly once: `%XX` (case-insensitive hex)
/// becomes that byte; `+` stays literal. A malformed `%` passes through
/// literally and scanning resumes after it. If the decoded bytes are not
/// valid UTF-8, the original component is returned unchanged.
pub fn percent_decode(component: &str) -> String {
    percent_decode_cow(component).into_owned()
}

/// Parse `a=1&b=two`, percent-decoding keys and values (after splitting on
/// raw `&`/`=`). `+` stays literal. Duplicate keys: last value wins.
pub fn parse_query(qs: &str) -> Params {
    qs.trim_start_matches('?')
        .split('&')
        .filter(|s| !s.is_empty())
        .filter_map(|pair| pair.split_once('='))
        .map(|(k, v)| (percent_decode(k), percent_decode(v)))
        .collect()
}

/// A route table. `resolve` returns the first matching pattern + params.
pub struct Router {
    routes: Vec<Route>,
    pub current: Signal<String>,
}

impl Router {
    pub fn new(patterns: &[&str]) -> Self {
        Self::with_path(patterns, &current_browser_path())
    }

    /// Router starting at `initial` instead of the browser path (tests/SSR).
    pub fn with_path(patterns: &[&str], initial: &str) -> Self {
        let mut routes: Vec<Route> = patterns.iter().map(|p| Route::new(p)).collect();
        // Most specific first; stable sort keeps registration order on ties.
        routes.sort_by(|a, b| specificity_cmp(b, a));
        Self {
            routes,
            current: signal(initial.to_string()),
        }
    }

    pub fn resolve(&self, path: &str) -> Option<(String, Params)> {
        self.routes
            .iter()
            .find_map(|r| r.match_path(path).map(|p| (r.pattern.clone(), p)))
    }

    /// Navigate (memory mode). On WASM with `browser` feature paths this
    /// also pushes history — see `navigate_browser` in `browser` module.
    pub fn navigate(&self, path: &str) {
        self.current.set(path.to_string());
    }

    pub fn path(&self) -> String {
        self.current.get()
    }
}

/// In-memory history: perfect for tests, SSR, and embeddable apps.
#[derive(Clone)]
pub struct MemoryHistory {
    pub current: Signal<String>,
}

impl MemoryHistory {
    pub fn new(initial: &str) -> Self {
        Self {
            current: signal(initial.to_string()),
        }
    }
    pub fn push(&self, path: &str) {
        self.current.set(path.to_string());
    }
    pub fn back(&self) {
        // Real back stacks live in the browser; memory history keeps
        // only the current entry in this scaffold.
    }
}

#[cfg(target_arch = "wasm32")]
fn current_browser_path() -> String {
    web_sys::window()
        .and_then(|w| w.location().pathname().ok())
        .unwrap_or_else(|| "/".into())
}

#[cfg(not(target_arch = "wasm32"))]
fn current_browser_path() -> String {
    "/".to_string()
}

/// Browser integration (WASM only): pushState navigation + popstate.
#[cfg(target_arch = "wasm32")]
pub mod browser {
    use super::Router;
    use wasm_bindgen::prelude::*;

    pub fn navigate_browser(router: &Router, path: &str) {
        if let Some(w) = web_sys::window() {
            let _ = w
                .history()
                .and_then(|h| h.push_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(path)));
        }
        router.navigate(path);
    }

    pub fn on_popstate(router: Router) -> Closure<dyn FnMut()> {
        let cb = Closure::wrap(Box::new(move || {
            let p = web_sys::window()
                .and_then(|w| w.location().pathname().ok())
                .unwrap_or_else(|| "/".into());
            router.navigate(&p);
        }) as Box<dyn FnMut()>);
        if let Some(w) = web_sys::window() {
            let _ = w.add_event_listener_with_callback("popstate", cb.as_ref().unchecked_ref());
        }
        cb // keep alive at the call site
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn params_and_static() {
        let r = Route::new("/users/:id/posts/:post");
        let m = r.match_path("/users/42/posts/7").unwrap();
        assert_eq!(m["id"], "42");
        assert_eq!(m["post"], "7");
        assert!(r.match_path("/users/42").is_none());
        assert!(r.match_path("/users/42/posts/7/x").is_none());
    }

    #[test]
    fn wildcard_captures_rest() {
        let r = Route::new("/files/*");
        assert_eq!(r.match_path("/files/a/b.txt").unwrap()["*rest"], "a/b.txt");
    }

    #[test]
    fn query_parsing() {
        let q = parse_query("?a=1&b=two&empty=");
        assert_eq!(q["a"], "1");
        assert_eq!(q["b"], "two");
        assert_eq!(q["empty"], "");
    }

    #[test]
    fn router_resolves_most_specific() {
        let r = Router::new(&["/", "/users/:id", "/users/new"]);
        assert_eq!(r.resolve("/users/new").unwrap().0, "/users/new");
        assert_eq!(r.resolve("/users/42").unwrap().0, "/users/:id");
        assert_eq!(r.resolve("/").unwrap().0, "/");
        assert!(r.resolve("/nope").is_none());
    }
}
