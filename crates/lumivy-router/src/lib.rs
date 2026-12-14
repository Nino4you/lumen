#![cfg_attr(doctest, doc = include_str!("../README.md"))]

//! Tiny, dependency-light routing: pattern matching + a reactive
//! current-path signal. Matching scans borrowed segments with zero
//! allocations on misses and allocates `Params` only for the winner.

use lumivy_core::{signal, Scope, Signal};
use lumivy_view::{dyn_view, el, View};
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::mem::MaybeUninit;
use std::rc::Rc;

pub type Params = BTreeMap<String, String>;

pub mod typed;
pub use typed::{get_bool, get_i64, get_str, TypedParams};

#[derive(Clone, Debug)]
enum Segment {
    Static {
        raw: String,
        decoded: Option<String>,
    },
    Param(String),
    Wildcard,
}

impl Segment {
    fn from_raw(seg: &str) -> Self {
        if seg == "*" {
            Self::Wildcard
        } else if let Some(name) = seg.strip_prefix(':') {
            Self::Param(name.to_string())
        } else {
            let decoded = if seg.as_bytes().contains(&b'%') {
                let d = percent_decode(seg);
                (d != seg).then_some(d)
            } else {
                None
            };
            Self::Static {
                raw: seg.to_string(),
                decoded,
            }
        }
    }

    #[inline]
    fn rank(&self) -> u8 {
        match self {
            Self::Wildcard => 0,
            Self::Param(_) => 1,
            Self::Static { .. } => 2,
        }
    }
}

#[allow(clippy::large_enum_variant)]
enum StackSegs<'a> {
    Inline {
        buf: [MaybeUninit<&'a str>; 16],
        len: usize,
    },
    Heap(Vec<&'a str>),
}

impl<'a> StackSegs<'a> {
    #[inline]
    fn parse_with_prefix(first: Option<&'a str>, rest: &'a str) -> Self {
        let mut buf: [MaybeUninit<&'a str>; 16] = [const { MaybeUninit::uninit() }; 16];
        let mut len = 0usize;
        if let Some(f) = first {
            buf[0].write(f);
            len = 1;
        }
        let mut heap: Option<Vec<&'a str>> = None;
        let bytes = rest.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            while i < bytes.len() && bytes[i] == b'/' {
                i += 1;
            }
            if i >= bytes.len() {
                break;
            }
            let start = i;
            while i < bytes.len() && bytes[i] != b'/' {
                i += 1;
            }
            let seg = unsafe { rest.get_unchecked(start..i) };
            if let Some(ref mut v) = heap {
                v.push(seg);
            } else if len < 16 {
                buf[len].write(seg);
                len += 1;
            } else {
                let mut v = Vec::with_capacity(24);
                let init =
                    unsafe { std::slice::from_raw_parts(buf.as_ptr() as *const &'a str, 16) };
                v.extend_from_slice(init);
                v.push(seg);
                heap = Some(v);
            }
        }

        match heap {
            Some(v) => Self::Heap(v),
            None => Self::Inline { buf, len },
        }
    }

    #[inline]
    fn parse(path: &'a str) -> Self {
        let clean = match path.as_bytes().iter().position(|&b| b == b'?') {
            Some(q) => unsafe { path.get_unchecked(..q) },
            None => path,
        };
        Self::parse_with_prefix(None, clean)
    }

    #[inline]
    fn as_slice(&self) -> &[&'a str] {
        match self {
            Self::Inline { buf, len } => unsafe {
                std::slice::from_raw_parts(buf.as_ptr() as *const &'a str, *len)
            },
            Self::Heap(v) => v.as_slice(),
        }
    }
}

/// `"/users/:id"` matches `"/users/42"` with `id=42`.
/// A trailing `"*"` segment captures the rest as `"*rest"`.
#[derive(Clone, Debug)]
pub struct Route {
    pub pattern: String,
    segments: Vec<Segment>,
    wildcard_pos: Option<usize>,
}

impl Route {
    pub fn new(pattern: &str) -> Self {
        let segments: Vec<Segment> = pattern
            .trim_matches('/')
            .split('/')
            .filter(|s| !s.is_empty())
            .map(Segment::from_raw)
            .collect();
        let wildcard_pos = segments.iter().position(|s| matches!(s, Segment::Wildcard));
        Self {
            pattern: pattern.to_string(),
            segments,
            wildcard_pos,
        }
    }

    #[inline]
    fn matches_segs(&self, have: &[&str]) -> bool {
        let limit = match self.wildcard_pos {
            Some(w) => {
                if have.len() < w {
                    return false;
                }
                w
            }
            None => {
                if self.segments.len() != have.len() {
                    return false;
                }
                self.segments.len()
            }
        };

        for i in 0..limit {
            if let Segment::Static { raw, decoded } = &self.segments[i] {
                let h = have[i];
                if raw == h {
                    continue;
                }
                if decoded.is_none() && !h.as_bytes().contains(&b'%') {
                    return false;
                }
                let pat = decoded.as_deref().unwrap_or(raw.as_str());
                if pat != percent_decode_cow(h) {
                    return false;
                }
            }
        }
        true
    }

    fn extract_params(&self, have: &[&str]) -> Params {
        let mut params = Params::new();
        for (i, seg) in self.segments.iter().enumerate() {
            match seg {
                Segment::Wildcard => {
                    let rest = &have[i.min(have.len())..];
                    let joined = if rest.iter().any(|s| s.as_bytes().contains(&b'%')) {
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
                    return params;
                }
                Segment::Param(name) => {
                    params.insert(name.clone(), percent_decode_cow(have[i]).into_owned());
                }
                Segment::Static { .. } => {}
            }
        }
        params
    }

    pub fn match_path(&self, path: &str) -> Option<Params> {
        let segs = StackSegs::parse(path);
        let have = segs.as_slice();
        if self.matches_segs(have) {
            Some(self.extract_params(have))
        } else {
            None
        }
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
                let ord = x.rank().cmp(&y.rank());
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (None, Some(y)) => {
                return if y.rank() == 0 {
                    Ordering::Greater
                } else {
                    Ordering::Less
                };
            }
            (Some(x), None) => {
                return if x.rank() == 0 {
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

const HEX_LUT: [u8; 256] = {
    let mut lut = [0xFFu8; 256];
    let mut i = b'0';
    while i <= b'9' {
        lut[i as usize] = i - b'0';
        i += 1;
    }
    let mut i = b'a';
    while i <= b'f' {
        lut[i as usize] = i - b'a' + 10;
        i += 1;
    }
    let mut i = b'A';
    while i <= b'F' {
        lut[i as usize] = i - b'A' + 10;
        i += 1;
    }
    lut
};

#[inline(always)]
fn hex_val(b: u8) -> Option<u8> {
    let v = HEX_LUT[b as usize];
    if v != 0xFF {
        Some(v)
    } else {
        None
    }
}

/// Decode `component` into stack buffer `buf` when `component.len() <= buf.len()`,
/// avoiding heap allocation. Returns `None` if `component` is longer than `buf`
/// (caller falls back to `percent_decode_cow`).
#[inline]
fn percent_decode_stack<'a>(component: &'a str, buf: &'a mut [u8; 256]) -> Option<&'a str> {
    let bytes = component.as_bytes();
    if bytes.len() > buf.len() {
        return None;
    }
    let mut out_len = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 < bytes.len() {
                let h = HEX_LUT[bytes[i + 1] as usize];
                let l = HEX_LUT[bytes[i + 2] as usize];
                if h != 0xFF && l != 0xFF {
                    buf[out_len] = (h << 4) | l;
                    out_len += 1;
                    i += 3;
                    continue;
                }
            }
            buf[out_len] = b'%';
            out_len += 1;
            i += 1;
            continue;
        }
        buf[out_len] = bytes[i];
        out_len += 1;
        i += 1;
    }
    match std::str::from_utf8(&buf[..out_len]) {
        Ok(s) => Some(s),
        Err(_) => Some(component),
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

/// Decision of a guard for one hop of a navigation attempt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GuardDecision {
    Allow,
    Block,
    Redirect(String),
}

/// Snapshot handed to guards for one hop of an attempt. `from` is the
/// committed path of the original attempt on every hop; `to` is this
/// hop's target (may carry a query string).
#[derive(Clone, Debug)]
pub struct NavRequest<'a> {
    pub from: &'a str,
    pub to: &'a str,
    pub pattern: Option<String>,
    pub params: Params,
    pub query: Params,
}

/// Outcome of one guarded navigation attempt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NavOutcome {
    /// Final committed path (post-redirect).
    Allowed(String),
    /// A guard blocked the attempt; nothing was committed.
    Blocked,
    /// Redirect cycle or hop cap; nothing was committed.
    RedirectLoop,
}

type GuardFn = Rc<dyn Fn(&NavRequest<'_>) -> GuardDecision + 'static>;

#[derive(Default)]
struct Guards {
    global: Vec<GuardFn>,
    by_pattern: BTreeMap<String, Vec<GuardFn>>,
}

/// Max redirects per attempt before declaring a loop.
const MAX_REDIRECTS: usize = 8;

/// Clears the re-entrancy flag on drop, including panic unwind.
struct NavReset<'a>(&'a Cell<bool>);

impl Drop for NavReset<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

const INVALID_IDX: u32 = u32::MAX;

#[inline]
fn hash_seg(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in s.as_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h ^ (h >> 32)
}

enum StaticChildren {
    Empty,
    Small(Box<[(Box<str>, u32)]>),
    Map {
        entries: Box<[(u64, Box<str>, u32)]>,
        slots: Box<[u32]>,
    },
}

impl StaticChildren {
    #[inline]
    fn get(&self, seg: &str) -> Option<u32> {
        match self {
            Self::Empty => None,
            Self::Small(items) => {
                let len = seg.len();
                for (k, child) in items.iter() {
                    if k.len() == len && k.as_ref() == seg {
                        return Some(*child);
                    }
                }
                None
            }
            Self::Map { entries, slots } => {
                let h = hash_seg(seg);
                let mask = slots.len() - 1;
                let mut idx = (h as usize) & mask;
                loop {
                    let e_idx = slots[idx];
                    if e_idx == INVALID_IDX {
                        return None;
                    }
                    let (eh, ref k, child) = entries[e_idx as usize];
                    if eh == h && k.as_ref() == seg {
                        return Some(child);
                    }
                    idx = (idx + 1) & mask;
                }
            }
        }
    }

    fn from_pairs(pairs: Vec<(String, u32)>) -> Self {
        if pairs.is_empty() {
            return Self::Empty;
        }
        if pairs.len() <= 4 {
            let items: Vec<(Box<str>, u32)> = pairs
                .into_iter()
                .map(|(k, v)| (k.into_boxed_str(), v))
                .collect();
            return Self::Small(items.into_boxed_slice());
        }
        let slot_count = (pairs.len() * 2).next_power_of_two().max(8);
        let mask = slot_count - 1;
        let mut slots = vec![INVALID_IDX; slot_count];
        let mut entries = Vec::with_capacity(pairs.len());
        for (i, (k, v)) in pairs.into_iter().enumerate() {
            let h = hash_seg(&k);
            let mut idx = (h as usize) & mask;
            while slots[idx] != INVALID_IDX {
                idx = (idx + 1) & mask;
            }
            slots[idx] = i as u32;
            entries.push((h, k.into_boxed_str(), v));
        }
        Self::Map {
            entries: entries.into_boxed_slice(),
            slots: slots.into_boxed_slice(),
        }
    }
}

struct TrieNode {
    static_children: StaticChildren,
    param_child: u32,
    terminal: u32,
    wildcard: u32,
}

struct BuildNode {
    static_edges: Vec<(String, u32)>,
    param_child: u32,
    terminal: u32,
    wildcard: u32,
}

impl BuildNode {
    fn new() -> Self {
        Self {
            static_edges: Vec::new(),
            param_child: INVALID_IDX,
            terminal: INVALID_IDX,
            wildcard: INVALID_IDX,
        }
    }
}

struct RouteTrie {
    nodes: Vec<TrieNode>,
}

impl RouteTrie {
    fn build(routes: &[Route]) -> Self {
        let mut build_nodes = vec![BuildNode::new()];
        for (route_idx, route) in routes.iter().enumerate() {
            let r_idx = route_idx as u32;
            let mut cur = 0usize;
            let mut terminated_by_wildcard = false;
            for seg in &route.segments {
                match seg {
                    Segment::Static { raw, decoded } => {
                        let key = decoded.as_deref().unwrap_or(raw.as_str());
                        if let Some(&next) = build_nodes[cur]
                            .static_edges
                            .iter()
                            .find(|(k, _)| k == key)
                            .map(|(_, c)| c)
                        {
                            cur = next as usize;
                        } else {
                            let next = build_nodes.len() as u32;
                            build_nodes.push(BuildNode::new());
                            build_nodes[cur].static_edges.push((key.to_owned(), next));
                            cur = next as usize;
                        }
                    }
                    Segment::Param(_) => {
                        if build_nodes[cur].param_child == INVALID_IDX {
                            let next = build_nodes.len() as u32;
                            build_nodes.push(BuildNode::new());
                            build_nodes[cur].param_child = next;
                            cur = next as usize;
                        } else {
                            cur = build_nodes[cur].param_child as usize;
                        }
                    }
                    Segment::Wildcard => {
                        if build_nodes[cur].wildcard == INVALID_IDX {
                            build_nodes[cur].wildcard = r_idx;
                        }
                        terminated_by_wildcard = true;
                        break;
                    }
                }
            }
            if !terminated_by_wildcard && build_nodes[cur].terminal == INVALID_IDX {
                build_nodes[cur].terminal = r_idx;
            }
        }
        let nodes = build_nodes
            .into_iter()
            .map(|b| TrieNode {
                static_children: StaticChildren::from_pairs(b.static_edges),
                param_child: b.param_child,
                terminal: b.terminal,
                wildcard: b.wildcard,
            })
            .collect();
        Self { nodes }
    }

    #[inline(always)]
    fn lookup_static(&self, node_idx: usize, raw_seg: &str) -> Option<u32> {
        let node = &self.nodes[node_idx];
        if matches!(node.static_children, StaticChildren::Empty) {
            return None;
        }
        if !raw_seg.as_bytes().contains(&b'%') {
            return node.static_children.get(raw_seg);
        }
        self.lookup_static_pct(node, raw_seg)
    }

    #[cold]
    fn lookup_static_pct(&self, node: &TrieNode, raw_seg: &str) -> Option<u32> {
        let mut stack_buf = [0u8; 256];
        if let Some(decoded) = percent_decode_stack(raw_seg, &mut stack_buf) {
            node.static_children.get(decoded)
        } else {
            let cow = percent_decode_cow(raw_seg);
            node.static_children.get(&cow)
        }
    }

    fn resolve_segs(&self, mut node_idx: usize, have: &[&str], mut depth: usize) -> Option<u32> {
        loop {
            let node = &self.nodes[node_idx];
            if depth == have.len() {
                if node.terminal != INVALID_IDX {
                    return Some(node.terminal);
                }
                if node.wildcard != INVALID_IDX {
                    return Some(node.wildcard);
                }
                return None;
            }

            if let Some(child) = self.lookup_static(node_idx, have[depth]) {
                if node.param_child == INVALID_IDX && node.wildcard == INVALID_IDX {
                    node_idx = child as usize;
                    depth += 1;
                    continue;
                }
                if let Some(found) = self.resolve_segs(child as usize, have, depth + 1) {
                    return Some(found);
                }
            }

            if node.param_child != INVALID_IDX {
                if node.wildcard == INVALID_IDX {
                    node_idx = node.param_child as usize;
                    depth += 1;
                    continue;
                }
                if let Some(found) = self.resolve_segs(node.param_child as usize, have, depth + 1) {
                    return Some(found);
                }
            }

            if node.wildcard != INVALID_IDX {
                return Some(node.wildcard);
            }

            return None;
        }
    }
}

/// A route table. `resolve` returns the most specific matching pattern
/// (see `specificity_cmp`) + params.
///
/// Guards live behind `Rc<RefCell<_>>` so registration takes `&self` and
/// cloned `Router` handles (e.g. inside `link`/`nav_link`) share them.
#[derive(Clone)]
pub struct Router {
    routes: Rc<Vec<Route>>,
    trie: Rc<RouteTrie>,
    pub current: Signal<String>,
    guards: Rc<RefCell<Guards>>,
    navigating: Rc<Cell<bool>>,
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
        let trie = Rc::new(RouteTrie::build(&routes));
        Self {
            routes: Rc::new(routes),
            trie,
            current: signal(initial.to_string()),
            guards: Rc::new(RefCell::new(Guards::default())),
            navigating: Rc::new(Cell::new(false)),
        }
    }

    pub fn resolve(&self, path: &str) -> Option<(String, Params)> {
        let root = &self.trie.nodes[0];
        if root.param_child == INVALID_IDX && root.wildcard == INVALID_IDX {
            let clean = match path.as_bytes().iter().position(|&b| b == b'?') {
                Some(q) => unsafe { path.get_unchecked(..q) },
                None => path,
            };
            let trimmed = clean.trim_start_matches('/');
            if trimmed.is_empty() {
                return (root.terminal != INVALID_IDX).then(|| {
                    let r = &self.routes[root.terminal as usize];
                    (r.pattern.clone(), Params::new())
                });
            }
            if let Some(slash) = trimmed.as_bytes().iter().position(|&b| b == b'/') {
                let first_seg = unsafe { trimmed.get_unchecked(..slash) };
                let child_node = self.trie.lookup_static(0, first_seg)?;
                let rest = unsafe { trimmed.get_unchecked(slash + 1..) };
                let segs = StackSegs::parse_with_prefix(Some(first_seg), rest);
                let have = segs.as_slice();
                let route_idx = self.trie.resolve_segs(child_node as usize, have, 1)?;
                let r = &self.routes[route_idx as usize];
                return Some((r.pattern.clone(), r.extract_params(have)));
            } else {
                let child_node = self.trie.lookup_static(0, trimmed)?;
                let single = [trimmed];
                let route_idx = self.trie.resolve_segs(child_node as usize, &single, 1)?;
                let r = &self.routes[route_idx as usize];
                return Some((r.pattern.clone(), r.extract_params(&single)));
            }
        }

        let segs = StackSegs::parse(path);
        let have = segs.as_slice();
        let route_idx = self.trie.resolve_segs(0, have, 0)?;
        let r = &self.routes[route_idx as usize];
        Some((r.pattern.clone(), r.extract_params(have)))
    }

    /// Resolve `self.current` without cloning the path string first.
    /// Subscribes if called inside an `Effect` or `Computed`.
    pub fn resolve_current(&self) -> Option<(String, Params)> {
        self.current.with(|p| self.resolve(p))
    }

    /// Register a global guard: runs for every hop of every attempt, in
    /// registration order, before any per-pattern guards. Takes `&self`.
    pub fn add_guard(&self, guard: impl Fn(&NavRequest<'_>) -> GuardDecision + 'static) {
        self.guards.borrow_mut().global.push(Rc::new(guard));
    }

    /// Register a guard for one resolved pattern (matched by equality
    /// with the pattern `resolve` returns, so it follows specificity
    /// priority). Runs after all global guards, in registration order.
    /// A pattern not in the route table is inert.
    pub fn add_route_guard(
        &self,
        pattern: &str,
        guard: impl Fn(&NavRequest<'_>) -> GuardDecision + 'static,
    ) {
        self.guards
            .borrow_mut()
            .by_pattern
            .entry(pattern.to_string())
            .or_default()
            .push(Rc::new(guard));
    }

    fn plan_navigate(&self, to: &str) -> NavOutcome {
        if self.navigating.get() {
            return NavOutcome::Blocked;
        }
        self.navigating.set(true);
        let _reset = NavReset(&self.navigating);
        let from = self.current.get_untracked();
        let mut chain: Vec<String> = vec![to.to_string()];
        let mut target = to.to_string();
        loop {
            let (pattern, params) = match self.resolve(&target) {
                Some((p, params)) => (Some(p), params),
                None => (None, Params::new()),
            };
            let (global, routed) = {
                let guards = self.guards.borrow();
                let routed = pattern
                    .as_deref()
                    .and_then(|p| guards.by_pattern.get(p))
                    .cloned()
                    .unwrap_or_default();
                (guards.global.clone(), routed)
            };
            let query = parse_query(target.split_once('?').map(|(_, q)| q).unwrap_or(""));
            let req = NavRequest {
                from: &from,
                to: &target,
                pattern,
                params,
                query,
            };
            let mut redirect: Option<String> = None;
            for guard in global.iter().chain(routed.iter()) {
                match guard(&req) {
                    GuardDecision::Allow => {}
                    GuardDecision::Block => return NavOutcome::Blocked,
                    GuardDecision::Redirect(next) => {
                        redirect = Some(next);
                        break;
                    }
                }
            }
            match redirect {
                None => return NavOutcome::Allowed(target),
                Some(next) => {
                    if chain.contains(&next) || chain.len() > MAX_REDIRECTS {
                        return NavOutcome::RedirectLoop;
                    }
                    chain.push(next.clone());
                    target = next;
                }
            }
        }
    }

    /// Guarded navigation (memory mode): plan, then exactly one
    /// `current.set(final)` on `Allowed`.
    pub fn try_navigate(&self, to: &str) -> NavOutcome {
        match self.plan_navigate(to) {
            NavOutcome::Allowed(final_path) => {
                self.current.set(final_path.clone());
                NavOutcome::Allowed(final_path)
            }
            other => other,
        }
    }

    /// Navigate (memory mode), guarded: delegates to [`Router::try_navigate`].
    pub fn navigate(&self, path: &str) {
        let _ = self.try_navigate(path);
    }

    /// Navigate and synchronize browser `history.pushState` on `wasm32`
    /// (on native behaves identically to [`Router::navigate`]).
    pub fn navigate_browser(&self, path: &str) {
        #[cfg(target_arch = "wasm32")]
        browser::navigate_browser(self, path);
        #[cfg(not(target_arch = "wasm32"))]
        self.navigate(path);
    }

    /// Register the `popstate` browser history listener inside `scope`,
    /// automatically removing the listener when `scope` is disposed.
    /// No-op on non-`wasm32` targets.
    pub fn attach_popstate(&self, scope: Scope) {
        #[cfg(target_arch = "wasm32")]
        {
            use wasm_bindgen::JsCast;
            let cb = browser::on_popstate(self.clone());
            scope.on_cleanup(move || {
                if let Some(w) = web_sys::window() {
                    let _ = w.remove_event_listener_with_callback(
                        "popstate",
                        cb.as_ref().unchecked_ref(),
                    );
                }
                drop(cb);
            });
        }
        #[cfg(not(target_arch = "wasm32"))]
        let _ = scope;
    }

    pub fn path(&self) -> String {
        self.current.get()
    }
}

/// SPA anchor link: renders `<a href="{to}" data-lumivy-link="">{label}</a>` and
/// navigates via `router.navigate_browser(to)` on click (preventing full page reload in `lumivy-web`).
pub fn link(router: &Router, to: &str, label: impl Into<View>) -> View {
    let r = router.clone();
    let dest = to.to_string();
    el("a")
        .attr("href", to)
        .attr("data-lumivy-link", "")
        .on_click(move || r.navigate_browser(&dest))
        .child(label.into())
        .build()
}

/// Like [`link`], toggling `active_class` (and `aria-current="page"`) reactively
/// whenever `router.current` matches `to`.
pub fn nav_link(router: &Router, to: &str, active_class: &str, label: impl Into<View>) -> View {
    let r = router.clone();
    let dest = to.to_string();
    let dest_match = dest.clone();
    let dest_aria = dest.clone();
    let cur = router.current;
    let is_active = lumivy_core::computed(move || {
        if cur.with(|p| p == &dest_aria) {
            "page".to_string()
        } else {
            String::new()
        }
    });
    el("a")
        .attr("href", to)
        .attr("data-lumivy-link", "")
        .attr("aria-current", is_active)
        .class_toggle(active_class, move || cur.with(|p| p == &dest_match))
        .on_click(move || r.navigate_browser(&dest))
        .child(label.into())
        .build()
}

/// Reactive route outlet: re-evaluates `render(router.resolve_current())` and
/// disposes the previous route's child [`Scope`] whenever `router.current` changes.
pub fn router_view(
    router: &Router,
    render: impl Fn(Option<(String, Params)>) -> View + 'static,
) -> View {
    let r = router.clone();
    dyn_view(move || render(r.resolve_current()))
}

/// In-memory history: perfect for tests, SSR, and embeddable apps.
#[derive(Clone, Copy)]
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
    use super::{NavOutcome, Router};
    use wasm_bindgen::prelude::*;

    pub fn navigate_browser(router: &Router, path: &str) {
        if let NavOutcome::Allowed(final_path) = router.plan_navigate(path) {
            if let Some(w) = web_sys::window() {
                let _ = w.history().and_then(|h| {
                    h.push_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&final_path))
                });
            }
            router.current.set(final_path);
        }
    }

    pub fn on_popstate(router: Router) -> Closure<dyn FnMut()> {
        let cb = Closure::wrap(Box::new(move || {
            let p = web_sys::window()
                .and_then(|w| w.location().pathname().ok())
                .unwrap_or_else(|| "/".into());
            let from = router.current.get_untracked();
            let replace = |url: &str| {
                if let Some(w) = web_sys::window() {
                    let _ = w.history().and_then(|h| {
                        h.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(url))
                    });
                }
            };
            match router.plan_navigate(&p) {
                NavOutcome::Allowed(final_path) => {
                    if final_path != p {
                        replace(&final_path);
                    }
                    router.current.set(final_path);
                }
                _ => replace(&from),
            }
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
