#![cfg_attr(doctest, doc = include_str!("../README.md"))]

//! DOM renderer. Mounts or hydrates a `View` once inside a [`Scope`];
//! afterwards only signal-bound text nodes, attributes, dynamic classes/styles,
//! [`Show`](View::Show) regions, [`DynamicView`](View::DynamicView) outlets, and
//! [`KeyedList`](View::KeyedList) rows are touched.
//! On native targets `mount` and `hydrate` fall back to
//! [`lumivy_view::render_to_string`] so the same code path is testable without a browser.

use lumivy_core::Scope;
#[cfg(any(target_arch = "wasm32", test))]
use lumivy_core::{untrack, Effect, Signal};
#[cfg(not(target_arch = "wasm32"))]
use lumivy_view::render_to_string;
#[cfg(target_arch = "wasm32")]
use lumivy_view::AttrValue;
use lumivy_view::View;
#[cfg(any(target_arch = "wasm32", test))]
use lumivy_view::{DynamicText, DynamicView, Element, Key, KeyedListView, ShowView};
#[cfg(target_arch = "wasm32")]
use std::cell::Cell;
#[cfg(any(target_arch = "wasm32", test))]
use std::cell::RefCell;
#[cfg(test)]
use std::collections::HashMap;
#[cfg(any(target_arch = "wasm32", test))]
use std::rc::Rc;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsCast;

#[cfg(any(target_arch = "wasm32", test))]
mod fx {
    use std::collections::{HashMap, HashSet};
    use std::hash::{BuildHasherDefault, Hasher};

    #[derive(Default)]
    pub struct FxHasher(u64);

    impl Hasher for FxHasher {
        #[inline]
        fn finish(&self) -> u64 {
            self.0
        }

        #[inline]
        fn write(&mut self, bytes: &[u8]) {
            let mut h = self.0;
            for &b in bytes {
                h = (h.rotate_left(5) ^ (b as u64)).wrapping_mul(0x517c_c1b7_2722_0a95);
            }
            self.0 = h;
        }

        #[inline]
        fn write_u8(&mut self, i: u8) {
            self.0 = (self.0.rotate_left(5) ^ (i as u64)).wrapping_mul(0x517c_c1b7_2722_0a95);
        }

        #[inline]
        fn write_u64(&mut self, i: u64) {
            self.0 = (self.0.rotate_left(5) ^ i).wrapping_mul(0x517c_c1b7_2722_0a95);
        }

        #[inline]
        fn write_usize(&mut self, i: usize) {
            self.write_u64(i as u64);
        }
    }

    pub type FxBuildHasher = BuildHasherDefault<FxHasher>;
    pub type FxHashMap<K, V> = HashMap<K, V, FxBuildHasher>;
    pub type FxHashSet<K> = HashSet<K, FxBuildHasher>;
}

#[cfg(any(target_arch = "wasm32", test))]
use fx::{FxHashMap, FxHashSet};

/// Handle kept alive for the mounted tree's lifetime. Dropping the
/// returned `Mount` disposes its root [`Scope`], which stops all binding
/// effects, child scopes, portals, and (on wasm32) removes every DOM event listener.
#[must_use = "dropping Mount stops updates. Keep the handle or call .forget() for a page root"]
pub struct Mount {
    scope: Scope,
}

impl Mount {
    fn new() -> Self {
        Self {
            scope: lumivy_core::current_scope()
                .map(|s| s.child())
                .unwrap_or_default(),
        }
    }

    /// Keep a page root live for its parent's lifetime, or until page unload
    /// if it has no parent. Keep the handle instead for removable widgets.
    pub fn forget(self) {
        std::mem::forget(self);
    }
}

impl Drop for Mount {
    fn drop(&mut self) {
        self.scope.dispose();
    }
}

#[cfg(target_arch = "wasm32")]
pub fn node_ref_element(nr: &lumivy_view::NodeRef) -> Option<web_sys::Element> {
    nr.get_raw()
        .and_then(|any| any.downcast_ref::<web_sys::Element>().cloned())
}

#[cfg(target_arch = "wasm32")]
pub fn node_ref_focus(nr: &lumivy_view::NodeRef) -> bool {
    node_ref_element(nr)
        .and_then(|el| el.dyn_into::<web_sys::HtmlElement>().ok())
        .map(|html| html.focus().is_ok())
        .unwrap_or(false)
}

#[cfg(any(target_arch = "wasm32", test))]
type HydrateCursor<N> = Rc<RefCell<Option<(N, Option<N>)>>>;
#[cfg(any(target_arch = "wasm32", test))]
type MountQueue = Rc<RefCell<Vec<Rc<dyn Fn()>>>>;

#[cfg(any(target_arch = "wasm32", test))]
struct RowEntry<N> {
    key: Key,
    scope: Scope,
    nodes: Vec<N>,
}

/// SVG namespace of a new `tag` element inside the current context, and
/// the context for its children (`foreignObject` switches back to HTML).
#[cfg(any(target_arch = "wasm32", test))]
#[inline]
fn svg_ns_for(tag: &str, in_svg: bool) -> (bool, bool) {
    let is_svg = in_svg || tag == "svg";
    (is_svg, is_svg && !tag.eq_ignore_ascii_case("foreignObject"))
}

// Enters a namespace context and restores the previous one on drop.
// Regions rebuild later, outside their parent's build, so each region
// re-enters the context it was created in.
#[cfg(any(target_arch = "wasm32", test))]
struct NsGuard<'a, B: DomBackend> {
    backend: &'a B,
    prev: bool,
}

#[cfg(any(target_arch = "wasm32", test))]
impl<'a, B: DomBackend> NsGuard<'a, B> {
    #[inline]
    fn enter(backend: &'a B, svg: bool) -> Self {
        let prev = backend.set_svg_ns(svg);
        Self { backend, prev }
    }
}

#[cfg(any(target_arch = "wasm32", test))]
impl<B: DomBackend> Drop for NsGuard<'_, B> {
    #[inline]
    fn drop(&mut self) {
        self.backend.set_svg_ns(self.prev);
    }
}

#[cfg(any(target_arch = "wasm32", test))]
#[inline]
fn finish_region_update<B: DomBackend>(backend: &B, anchor: &B::Node) {
    backend.region_updated(anchor);
    backend.flush_mounts();
}

#[cfg(any(target_arch = "wasm32", test))]
trait DomBackend: Clone + 'static {
    type Node: Clone + PartialEq;
    type BatchFrag;
    fn create_text(&self, text: &str) -> Self::Node;
    fn has_parent(&self, node: &Self::Node) -> bool;
    fn next_sibling_is(&self, node: &Self::Node, expected: &Self::Node) -> bool;
    fn insert_before_anchor(&self, anchor: &Self::Node, node: &Self::Node, ref_node: &Self::Node);
    fn remove_node(&self, node: &Self::Node);
    fn clear_list_nodes(&self, rows: &[RowEntry<Self::Node>], anchor: &Self::Node);
    fn begin_batch_fragment(&self, mounted: bool) -> Option<Self::BatchFrag>;
    fn build_row_for_batch(
        &self,
        view: &View,
        scope: Scope,
        frag: Option<&Self::BatchFrag>,
    ) -> Vec<Self::Node>;
    fn append_to_batch_fragment(&self, frag: &Self::BatchFrag, node: &Self::Node);
    fn commit_batch_fragment(
        &self,
        frag: Option<Self::BatchFrag>,
        anchor: &Self::Node,
        ref_node: &Self::Node,
        rows: &[RowEntry<Self::Node>],
    );
    fn build_view(&self, view: &View, scope: Scope) -> Vec<Self::Node>;
    fn mount_portal(&self, target: &str, child: &View, scope: Scope);
    fn queue_mount(&self, cb: Rc<dyn Fn()>);
    fn flush_mounts(&self);
    /// `true` while building inside `<svg>`: new elements get the SVG namespace.
    fn svg_ns(&self) -> bool;
    /// Set the namespace context; returns the previous one.
    fn set_svg_ns(&self, svg: bool) -> bool;
    /// A region inserted fresh nodes before `anchor` (e.g. `<option>`s).
    fn region_updated(&self, _anchor: &Self::Node) {}

    // Hydration cursor helpers
    fn first_child(&self, node: &Self::Node) -> Option<Self::Node>;
    fn next_sibling(&self, node: &Self::Node) -> Option<Self::Node>;
    fn is_element_tag(&self, node: &Self::Node, tag: &str) -> bool;
    fn is_text_node(&self, node: &Self::Node) -> bool;
    fn split_text_if_prefix(&self, node: &Self::Node, prefix: &str) -> bool;
    /// Split `node` after `prefix` (or after `"\n" + prefix`). Outer
    /// `None` means neither prefix matched (cursor unchanged). On a
    /// match, `Some(inner)` is the node children should start at: the
    /// remainder node after a split, or `node`'s next sibling when the
    /// prefix consumes the whole text node (value node left untouched).
    fn split_text_after_prefix(
        &self,
        node: &Self::Node,
        prefix: &str,
    ) -> Option<Option<Self::Node>>;
    fn insert_before_in_parent(
        &self,
        parent: &Self::Node,
        new_node: &Self::Node,
        ref_node: Option<&Self::Node>,
    );
    fn bind_existing_text_dyn(&self, node: &Self::Node, sig: Signal<String>, scope: Scope);
    fn bind_existing_text_dt(&self, node: &Self::Node, dt: &DynamicText, scope: Scope);
    fn hydrate_existing_element(&self, node: &Self::Node, el: &Element, scope: Scope);
}

#[cfg(any(target_arch = "wasm32", test))]
fn mount_show<B: DomBackend>(backend: &B, sv: &ShowView, scope: Scope) -> Vec<B::Node> {
    let sv = sv.clone();
    let backend = backend.clone();
    let svg = backend.svg_ns();
    let anchor = backend.create_text("");
    let anchor_ref = anchor.clone();

    struct ShowState<N> {
        last_branch: Option<bool>,
        branch_scope: Option<Scope>,
        nodes: Vec<N>,
    }

    let state = Rc::new(RefCell::new(ShowState {
        last_branch: None,
        branch_scope: None,
        nodes: Vec::new(),
    }));
    let state_eff = state.clone();

    let _ = Effect::new_in(scope, move || {
        let _ns = NsGuard::enter(&backend, svg);
        let next = sv.eval_cond_tracked();
        let (old_scope, old_nodes) = {
            let mut st = state_eff.borrow_mut();
            if st.last_branch == Some(next) {
                return;
            }
            st.last_branch = Some(next);
            (st.branch_scope.take(), std::mem::take(&mut st.nodes))
        };

        if let Some(sc) = old_scope {
            sc.dispose();
        }
        for n in old_nodes {
            backend.remove_node(&n);
        }

        let next_scope = scope.child();
        let sub_view = next_scope.run(|| sv.build_branch(next));
        let new_nodes = next_scope.run(|| backend.build_view(&sub_view, next_scope));

        let attached = backend.has_parent(&anchor_ref);
        if attached {
            for n in &new_nodes {
                backend.insert_before_anchor(&anchor_ref, n, &anchor_ref);
            }
            finish_region_update(&backend, &anchor_ref);
        }

        let mut st = state_eff.borrow_mut();
        st.branch_scope = Some(next_scope);
        st.nodes = new_nodes;
    });

    let mut out = state.borrow().nodes.clone();
    out.push(anchor);
    out
}

#[cfg(any(target_arch = "wasm32", test))]
fn mount_dynamic_view<B: DomBackend>(backend: &B, dv: &DynamicView, scope: Scope) -> Vec<B::Node> {
    let dv = dv.clone();
    let backend = backend.clone();
    let svg = backend.svg_ns();
    let anchor = backend.create_text("");
    let anchor_ref = anchor.clone();

    struct DynViewState<N> {
        branch_scope: Option<Scope>,
        nodes: Vec<N>,
    }

    let state = Rc::new(RefCell::new(DynViewState {
        branch_scope: None,
        nodes: Vec::new(),
    }));
    let state_eff = state.clone();

    let _ = Effect::new_in(scope, move || {
        let _ns = NsGuard::enter(&backend, svg);
        let (old_scope, old_nodes) = {
            let mut st = state_eff.borrow_mut();
            (st.branch_scope.take(), std::mem::take(&mut st.nodes))
        };

        if let Some(sc) = old_scope {
            sc.dispose();
        }
        for n in old_nodes {
            backend.remove_node(&n);
        }

        let next_scope = scope.child();
        let sub_view = next_scope.run(|| dv.build());
        let new_nodes = next_scope.run(|| backend.build_view(&sub_view, next_scope));

        if backend.has_parent(&anchor_ref) {
            for n in &new_nodes {
                backend.insert_before_anchor(&anchor_ref, n, &anchor_ref);
            }
            finish_region_update(&backend, &anchor_ref);
        }

        let mut st = state_eff.borrow_mut();
        st.branch_scope = Some(next_scope);
        st.nodes = new_nodes;
    });

    let mut out = state.borrow().nodes.clone();
    out.push(anchor);
    out
}

#[cfg(any(target_arch = "wasm32", test))]
struct ListState<N> {
    rows: Vec<RowEntry<N>>,
    keys_buf: Vec<Key>,
}

#[cfg(any(target_arch = "wasm32", test))]
fn compute_lis_flags(existing: &[(usize, usize)], plan_len: usize) -> Vec<bool> {
    let mut flags = vec![false; plan_len];
    if existing.is_empty() {
        return flags;
    }
    let mut tails: Vec<usize> = Vec::with_capacity(existing.len());
    let mut tail_pos: Vec<usize> = Vec::with_capacity(existing.len());
    let mut prev = vec![usize::MAX; existing.len()];

    for (ei, &(_, old_idx)) in existing.iter().enumerate() {
        let pos = tails.partition_point(|&v| v < old_idx);
        if pos > 0 {
            prev[ei] = tail_pos[pos - 1];
        }
        if pos == tails.len() {
            tails.push(old_idx);
            tail_pos.push(ei);
        } else {
            tails[pos] = old_idx;
            tail_pos[pos] = ei;
        }
    }

    let mut cur = *tail_pos.last().expect("existing non-empty");
    while cur != usize::MAX {
        flags[existing[cur].0] = true;
        cur = prev[cur];
    }
    flags
}

#[cfg(any(target_arch = "wasm32", test))]
fn reconcile_keyed_rows<B: DomBackend>(
    backend: &B,
    kl: &KeyedListView,
    scope: Scope,
    anchor_ref: &B::Node,
    state_eff: &Rc<RefCell<ListState<B::Node>>>,
) {
    let (mut old_rows, mut keys_buf) = {
        let mut st = state_eff.borrow_mut();
        (
            std::mem::take(&mut st.rows),
            std::mem::take(&mut st.keys_buf),
        )
    };
    kl.keys_tracked(&mut keys_buf);

    // Fast path 1: clear all rows.
    if keys_buf.is_empty() {
        if !old_rows.is_empty() {
            for r in &old_rows {
                r.scope.dispose();
            }
            if backend.has_parent(anchor_ref) {
                backend.clear_list_nodes(&old_rows, anchor_ref);
            }
            old_rows.clear();
        }
        let mut st = state_eff.borrow_mut();
        st.rows = old_rows;
        st.keys_buf = keys_buf;
        return;
    }

    let old_len = old_rows.len();
    let new_len = keys_buf.len();

    // Trim matching prefix.
    let mut prefix = 0usize;
    while prefix < old_len && prefix < new_len && old_rows[prefix].key == keys_buf[prefix] {
        prefix += 1;
    }
    if prefix == old_len && prefix == new_len {
        let mut st = state_eff.borrow_mut();
        st.rows = old_rows;
        st.keys_buf = keys_buf;
        return;
    }

    // Trim matching suffix.
    let mut old_end = old_len;
    let mut new_end = new_len;
    while old_end > prefix && new_end > prefix && old_rows[old_end - 1].key == keys_buf[new_end - 1]
    {
        old_end -= 1;
        new_end -= 1;
    }

    // Fast path 2: pure delete (nothing inserted or reordered).
    if prefix == new_end && old_end > prefix {
        let mounted = backend.has_parent(anchor_ref);
        for old in old_rows.drain(prefix..old_end) {
            old.scope.dispose();
            if mounted {
                for n in old.nodes {
                    backend.remove_node(&n);
                }
            }
        }
        let mut st = state_eff.borrow_mut();
        st.rows = old_rows;
        st.keys_buf = keys_buf;
        return;
    }

    // Fast path 3: pure insert / append.
    if prefix == old_end && new_end > prefix {
        let mounted = backend.has_parent(anchor_ref);
        let mut seen = FxHashSet::with_capacity_and_hasher(new_len, Default::default());
        for r in &old_rows {
            seen.insert(r.key.clone());
        }
        let mut new_entries = Vec::with_capacity(new_end - prefix);
        let frag = backend.begin_batch_fragment(mounted);
        for (i, k) in keys_buf[..new_end].iter().enumerate().skip(prefix) {
            if !seen.insert(k.clone()) {
                debug_assert!(false, "keyed_list/for_each: duplicate key");
                continue;
            }
            let row_scope = scope.child();
            let row_view = row_scope.run(|| kl.build_row_at(i));
            let mut nodes =
                row_scope.run(|| backend.build_row_for_batch(&row_view, row_scope, frag.as_ref()));
            if nodes.is_empty() {
                let placeholder = backend.create_text("");
                if let Some(ref f) = frag {
                    backend.append_to_batch_fragment(f, &placeholder);
                }
                nodes.push(placeholder);
            }
            new_entries.push(RowEntry {
                key: k.clone(),
                scope: row_scope,
                nodes,
            });
        }
        if mounted && !new_entries.is_empty() {
            let ref_node = if old_end < old_rows.len() {
                &old_rows[old_end].nodes[0]
            } else {
                anchor_ref
            };
            backend.commit_batch_fragment(frag, anchor_ref, ref_node, &new_entries);
        }
        let any_new = !new_entries.is_empty();
        if prefix == old_rows.len() {
            old_rows.extend(new_entries);
        } else {
            old_rows.splice(prefix..prefix, new_entries);
        }
        let mut st = state_eff.borrow_mut();
        st.rows = old_rows;
        st.keys_buf = keys_buf;
        drop(st);
        if mounted && any_new {
            finish_region_update(backend, anchor_ref);
        }
        return;
    }

    // General middle diff: map only the mismatched middle slice.
    let suffix_rows = old_rows.split_off(old_end);
    let old_mid = old_rows.split_off(prefix);

    let mut seen = FxHashSet::with_capacity_and_hasher(new_len, Default::default());
    for r in &old_rows {
        seen.insert(r.key.clone());
    }
    for r in &suffix_rows {
        seen.insert(r.key.clone());
    }

    let mut old_mid_map: FxHashMap<Key, usize> =
        FxHashMap::with_capacity_and_hasher(old_mid.len(), Default::default());
    let mut old_mid_opt: Vec<Option<RowEntry<B::Node>>> = Vec::with_capacity(old_mid.len());
    for (idx, row) in old_mid.into_iter().enumerate() {
        old_mid_map.insert(row.key.clone(), idx);
        old_mid_opt.push(Some(row));
    }

    enum PendingRow<N> {
        Existing(RowEntry<N>),
        New { key: Key, list_idx: usize },
    }

    let mid_cap = new_end - prefix;
    let mut plan = Vec::with_capacity(mid_cap);
    let mut existing_pairs: Vec<(usize, usize)> = Vec::with_capacity(mid_cap);
    for (i, k) in keys_buf[..new_end].iter().enumerate().skip(prefix) {
        if !seen.insert(k.clone()) {
            debug_assert!(false, "keyed_list/for_each: duplicate key");
            continue;
        }
        if let Some(&old_idx) = old_mid_map.get(k) {
            if let Some(existing) = old_mid_opt[old_idx].take() {
                let plan_idx = plan.len();
                existing_pairs.push((plan_idx, old_idx));
                plan.push(PendingRow::Existing(existing));
                continue;
            }
        }
        plan.push(PendingRow::New {
            key: k.clone(),
            list_idx: i,
        });
    }

    // Dispose deleted rows BEFORE moving/inserting DOM nodes so active
    // effects cannot touch detached nodes under `batch()`.
    for old in old_mid_opt.into_iter().flatten() {
        old.scope.dispose();
        for n in old.nodes {
            backend.remove_node(&n);
        }
    }

    let mounted = backend.has_parent(anchor_ref);
    let in_lis = if mounted {
        compute_lis_flags(&existing_pairs, plan.len())
    } else {
        Vec::new()
    };

    let mut cursor = if let Some(first_suffix) = suffix_rows.first() {
        first_suffix.nodes[0].clone()
    } else {
        anchor_ref.clone()
    };

    let mut mid_out: Vec<Option<RowEntry<B::Node>>> = Vec::with_capacity(plan.len());
    mid_out.resize_with(plan.len(), || None);
    let mut any_new = false;

    for (i, item) in plan.into_iter().enumerate().rev() {
        let entry = match item {
            PendingRow::Existing(row) => {
                if mounted {
                    if !in_lis[i] {
                        let last_node = row.nodes.last().expect("row always has >= 1 node");
                        if !backend.next_sibling_is(last_node, &cursor) {
                            for n in &row.nodes {
                                backend.insert_before_anchor(anchor_ref, n, &cursor);
                            }
                        }
                    }
                    cursor = row.nodes[0].clone();
                }
                row
            }
            PendingRow::New { key, list_idx } => {
                any_new = true;
                let row_scope = scope.child();
                let row_view = row_scope.run(|| kl.build_row_at(list_idx));
                let mut nodes = row_scope.run(|| backend.build_view(&row_view, row_scope));
                if nodes.is_empty() {
                    nodes.push(backend.create_text(""));
                }
                if mounted {
                    for n in &nodes {
                        backend.insert_before_anchor(anchor_ref, n, &cursor);
                    }
                    cursor = nodes[0].clone();
                }
                RowEntry {
                    key,
                    scope: row_scope,
                    nodes,
                }
            }
        };
        mid_out[i] = Some(entry);
    }

    old_rows.reserve(mid_out.len() + suffix_rows.len());
    old_rows.extend(mid_out.into_iter().flatten());
    old_rows.extend(suffix_rows);

    let mut st = state_eff.borrow_mut();
    st.rows = old_rows;
    st.keys_buf = keys_buf;
    drop(st);

    if mounted && any_new {
        finish_region_update(backend, anchor_ref);
    }
}

#[cfg(any(target_arch = "wasm32", test))]
fn mount_keyed_list<B: DomBackend>(backend: &B, kl: &KeyedListView, scope: Scope) -> Vec<B::Node> {
    let kl = kl.clone();
    let backend = backend.clone();
    let svg = backend.svg_ns();
    let anchor = backend.create_text("");
    let anchor_ref = anchor.clone();

    let state: Rc<RefCell<ListState<B::Node>>> = Rc::new(RefCell::new(ListState {
        rows: Vec::new(),
        keys_buf: Vec::new(),
    }));
    let state_eff = state.clone();

    let _ = Effect::new_in(scope, move || {
        let _ns = NsGuard::enter(&backend, svg);
        reconcile_keyed_rows(&backend, &kl, scope, &anchor_ref, &state_eff);
    });

    let st = state.borrow();
    let mut out = Vec::with_capacity(st.rows.len() + 1);
    for row in &st.rows {
        out.extend(row.nodes.iter().cloned());
    }
    out.push(anchor);
    out
}

#[cfg(any(target_arch = "wasm32", test))]
fn hydrate_static_text<B: DomBackend>(
    backend: &B,
    s: &str,
    parent: &B::Node,
    cursor: &mut Option<B::Node>,
) -> Vec<B::Node> {
    if s.is_empty() {
        return Vec::new();
    }
    if let Some(cur) = cursor.as_ref().filter(|n| backend.is_text_node(n)).cloned() {
        let _ = backend.split_text_if_prefix(&cur, s);
        *cursor = backend.next_sibling(&cur);
        vec![cur]
    } else {
        let t = backend.create_text(s);
        backend.insert_before_in_parent(parent, &t, cursor.as_ref());
        vec![t]
    }
}

#[cfg(any(target_arch = "wasm32", test))]
fn hydrate_show<B: DomBackend>(
    backend: &B,
    sv: &ShowView,
    parent: &B::Node,
    cursor: &mut Option<B::Node>,
    scope: Scope,
) -> Vec<B::Node> {
    let sv = sv.clone();
    let backend = backend.clone();
    let svg = backend.svg_ns();
    let branch = untrack(|| sv.eval_cond_tracked());
    let init_scope = scope.child();
    let sub_view = init_scope.run(|| sv.build_branch(branch));
    let init_nodes =
        init_scope.run(|| hydrate_view(&backend, &sub_view, parent, cursor, init_scope));
    let anchor = backend.create_text("");
    backend.insert_before_in_parent(parent, &anchor, cursor.as_ref());
    let anchor_ref = anchor.clone();

    struct ShowState<N> {
        last_branch: Option<bool>,
        branch_scope: Option<Scope>,
        nodes: Vec<N>,
    }

    let state = Rc::new(RefCell::new(ShowState {
        last_branch: Some(branch),
        branch_scope: Some(init_scope),
        nodes: init_nodes.clone(),
    }));
    let state_eff = state.clone();

    let _ = Effect::new_in(scope, move || {
        let _ns = NsGuard::enter(&backend, svg);
        let next = sv.eval_cond_tracked();
        let (old_scope, old_nodes) = {
            let mut st = state_eff.borrow_mut();
            if st.last_branch == Some(next) {
                return;
            }
            st.last_branch = Some(next);
            (st.branch_scope.take(), std::mem::take(&mut st.nodes))
        };

        if let Some(sc) = old_scope {
            sc.dispose();
        }
        for n in old_nodes {
            backend.remove_node(&n);
        }

        let next_scope = scope.child();
        let sub_view = next_scope.run(|| sv.build_branch(next));
        let new_nodes = next_scope.run(|| backend.build_view(&sub_view, next_scope));

        if backend.has_parent(&anchor_ref) {
            for n in &new_nodes {
                backend.insert_before_anchor(&anchor_ref, n, &anchor_ref);
            }
            finish_region_update(&backend, &anchor_ref);
        }

        let mut st = state_eff.borrow_mut();
        st.branch_scope = Some(next_scope);
        st.nodes = new_nodes;
    });

    let mut out = init_nodes;
    out.push(anchor);
    out
}

#[cfg(any(target_arch = "wasm32", test))]
fn hydrate_dynamic_view<B: DomBackend>(
    backend: &B,
    dv: &DynamicView,
    parent: &B::Node,
    cursor: &mut Option<B::Node>,
    scope: Scope,
) -> Vec<B::Node> {
    let dv = dv.clone();
    let backend = backend.clone();
    let svg = backend.svg_ns();
    let anchor = backend.create_text("");
    let anchor_ref = anchor.clone();

    struct DynViewState<N> {
        branch_scope: Option<Scope>,
        nodes: Vec<N>,
    }

    let state = Rc::new(RefCell::new(DynViewState {
        branch_scope: None,
        nodes: Vec::new(),
    }));
    let state_eff = state.clone();
    let hydrate_cursor: HydrateCursor<B::Node> =
        Rc::new(RefCell::new(Some((parent.clone(), cursor.take()))));
    let hydrate_cursor_eff = hydrate_cursor.clone();

    let _ = Effect::new_in(scope, move || {
        let _ns = NsGuard::enter(&backend, svg);
        let first_init = hydrate_cursor_eff.borrow_mut().take();
        if let Some((init_parent, mut init_cur)) = first_init {
            let next_scope = scope.child();
            let sub_view = next_scope.run(|| dv.build());
            let new_nodes = next_scope
                .run(|| hydrate_view(&backend, &sub_view, &init_parent, &mut init_cur, next_scope));
            backend.insert_before_in_parent(&init_parent, &anchor_ref, init_cur.as_ref());
            let mut st = state_eff.borrow_mut();
            st.branch_scope = Some(next_scope);
            st.nodes = new_nodes;
            *hydrate_cursor_eff.borrow_mut() = Some((init_parent, init_cur));
            return;
        }

        let (old_scope, old_nodes) = {
            let mut st = state_eff.borrow_mut();
            (st.branch_scope.take(), std::mem::take(&mut st.nodes))
        };
        if let Some(sc) = old_scope {
            sc.dispose();
        }
        for n in old_nodes {
            backend.remove_node(&n);
        }

        let next_scope = scope.child();
        let sub_view = next_scope.run(|| dv.build());
        let new_nodes = next_scope.run(|| backend.build_view(&sub_view, next_scope));
        if backend.has_parent(&anchor_ref) {
            for n in &new_nodes {
                backend.insert_before_anchor(&anchor_ref, n, &anchor_ref);
            }
            finish_region_update(&backend, &anchor_ref);
        }

        let mut st = state_eff.borrow_mut();
        st.branch_scope = Some(next_scope);
        st.nodes = new_nodes;
    });

    if let Some((_, updated_cur)) = hydrate_cursor.borrow_mut().take() {
        *cursor = updated_cur;
    }

    let mut out = state.borrow().nodes.clone();
    out.push(anchor);
    out
}

#[cfg(any(target_arch = "wasm32", test))]
fn hydrate_keyed_list<B: DomBackend>(
    backend: &B,
    kl: &KeyedListView,
    parent: &B::Node,
    cursor: &mut Option<B::Node>,
    scope: Scope,
) -> Vec<B::Node> {
    let kl = kl.clone();
    let backend = backend.clone();
    let svg = backend.svg_ns();
    let anchor = backend.create_text("");
    let anchor_ref = anchor.clone();

    let state: Rc<RefCell<ListState<B::Node>>> = Rc::new(RefCell::new(ListState {
        rows: Vec::new(),
        keys_buf: Vec::new(),
    }));
    let state_eff = state.clone();
    let hydrate_cursor: HydrateCursor<B::Node> =
        Rc::new(RefCell::new(Some((parent.clone(), cursor.take()))));
    let hydrate_cursor_eff = hydrate_cursor.clone();

    let _ = Effect::new_in(scope, move || {
        let _ns = NsGuard::enter(&backend, svg);
        let first_init = hydrate_cursor_eff.borrow_mut().take();
        if let Some((init_parent, mut init_cur)) = first_init {
            let mut keys = Vec::new();
            kl.keys_tracked(&mut keys);
            let mut seen = FxHashSet::with_capacity_and_hasher(keys.len(), Default::default());
            let mut new_rows = Vec::with_capacity(keys.len());
            for (i, k) in keys.iter().enumerate() {
                if !seen.insert(k.clone()) {
                    debug_assert!(false, "keyed_list/for_each: duplicate key");
                    continue;
                }
                let row_scope = scope.child();
                let row_view = row_scope.run(|| kl.build_row_at(i));
                let mut nodes = row_scope.run(|| {
                    hydrate_view(&backend, &row_view, &init_parent, &mut init_cur, row_scope)
                });
                if nodes.is_empty() {
                    let placeholder = backend.create_text("");
                    backend.insert_before_in_parent(&init_parent, &placeholder, init_cur.as_ref());
                    nodes.push(placeholder);
                }
                new_rows.push(RowEntry {
                    key: k.clone(),
                    scope: row_scope,
                    nodes,
                });
            }
            backend.insert_before_in_parent(&init_parent, &anchor_ref, init_cur.as_ref());
            let mut st = state_eff.borrow_mut();
            st.rows = new_rows;
            st.keys_buf = keys;
            *hydrate_cursor_eff.borrow_mut() = Some((init_parent, init_cur));
            return;
        }

        reconcile_keyed_rows(&backend, &kl, scope, &anchor_ref, &state_eff);
    });

    if let Some((_, updated_cur)) = hydrate_cursor.borrow_mut().take() {
        *cursor = updated_cur;
    }

    let st = state.borrow();
    let mut out = Vec::with_capacity(st.rows.len() + 1);
    for row in &st.rows {
        out.extend(row.nodes.iter().cloned());
    }
    out.push(anchor);
    out
}

/// Byte length of the leading segment of `data` that SSR wrote for a
/// `<textarea>` `value`: the value itself, or `"\n"` + value when the
/// newline survived (a browser parser normally strips it).
#[cfg(any(target_arch = "wasm32", test))]
fn text_prefix_len(data: &str, prefix: &str) -> Option<usize> {
    if !prefix.is_empty() && data.starts_with(prefix) {
        Some(prefix.len())
    } else if data
        .strip_prefix('\n')
        .is_some_and(|rest| rest.starts_with(prefix))
    {
        Some(prefix.len() + 1)
    } else {
        None
    }
}

/// The string a `<textarea>` `value` attribute rendered as leading text
/// content during SSR (last `value` attribute wins, as in SSR); `None`
/// for bool kinds, which render nothing there.
#[cfg(any(target_arch = "wasm32", test))]
fn textarea_value_prefix(e: &Element) -> Option<String> {
    e.attrs
        .iter()
        .rev()
        .find(|(name, _)| name == "value")
        .and_then(|(_, value)| value.text_untracked())
}

#[cfg(any(target_arch = "wasm32", test))]
fn hydrate_view<B: DomBackend>(
    backend: &B,
    view: &View,
    parent: &B::Node,
    cursor: &mut Option<B::Node>,
    scope: Scope,
) -> Vec<B::Node> {
    match view {
        View::Empty => Vec::new(),
        View::Text(s) => hydrate_static_text(backend, s, parent, cursor),
        View::StaticText(s) => hydrate_static_text(backend, s, parent, cursor),
        View::Dynamic(sig) => {
            if let Some(cur) = cursor.as_ref().filter(|n| backend.is_text_node(n)).cloned() {
                *cursor = backend.next_sibling(&cur);
                backend.bind_existing_text_dyn(&cur, *sig, scope);
                vec![cur]
            } else {
                let nodes = backend.build_view(view, scope);
                for n in &nodes {
                    backend.insert_before_in_parent(parent, n, cursor.as_ref());
                }
                nodes
            }
        }
        View::DynamicText(dt) => {
            if let Some(cur) = cursor.as_ref().filter(|n| backend.is_text_node(n)).cloned() {
                *cursor = backend.next_sibling(&cur);
                backend.bind_existing_text_dt(&cur, dt, scope);
                vec![cur]
            } else {
                let nodes = backend.build_view(view, scope);
                for n in &nodes {
                    backend.insert_before_in_parent(parent, n, cursor.as_ref());
                }
                nodes
            }
        }
        View::Fragment(cs) => {
            let mut out = Vec::new();
            for c in cs {
                out.extend(hydrate_view(backend, c, parent, cursor, scope));
            }
            out
        }
        View::Portal { target, child } => {
            backend.mount_portal(target, child, scope);
            Vec::new()
        }
        View::Element(e) => {
            if let Some(cur) = cursor
                .as_ref()
                .filter(|n| backend.is_element_tag(n, &e.tag))
                .cloned()
            {
                *cursor = backend.next_sibling(&cur);
                backend.hydrate_existing_element(&cur, e, scope);
                if !e.children.is_empty() {
                    let (_, child_svg) = svg_ns_for(&e.tag, backend.svg_ns());
                    let _ns = NsGuard::enter(backend, child_svg);
                    let mut child_cursor = backend.first_child(&cur);
                    // A `<textarea>` `value` rendered as leading text
                    // content merged into the first text node; split it
                    // off so children adopt only their own text.
                    if e.tag == "textarea" {
                        if let Some(prefix) = textarea_value_prefix(e) {
                            if let Some(first) = child_cursor
                                .as_ref()
                                .filter(|n| backend.is_text_node(n))
                                .cloned()
                            {
                                if let Some(rest) = backend.split_text_after_prefix(&first, &prefix)
                                {
                                    child_cursor = rest;
                                }
                            }
                        }
                    }
                    for ch in &e.children {
                        let _ = hydrate_view(backend, ch, &cur, &mut child_cursor, scope);
                    }
                }
                vec![cur]
            } else {
                let nodes = backend.build_view(view, scope);
                for n in &nodes {
                    backend.insert_before_in_parent(parent, n, cursor.as_ref());
                }
                nodes
            }
        }
        View::Show(sv) => hydrate_show(backend, sv, parent, cursor, scope),
        View::DynamicView(dv) => hydrate_dynamic_view(backend, dv, parent, cursor, scope),
        View::KeyedList(kl) => hydrate_keyed_list(backend, kl, parent, cursor, scope),
    }
}

#[cfg(target_arch = "wasm32")]
mod delegated_click {
    use std::cell::RefCell;
    use std::rc::Rc;
    use wasm_bindgen::prelude::*;
    use wasm_bindgen::JsCast;

    #[wasm_bindgen(inline_js = "
export function set_click_id(el, id) { el.__lc = id; }
export function clear_click_id(el) { el.__lc = 0; }
export function get_click_id(node) { return node.__lc || 0; }
export function next_click_node(node) {
    let cur = node;
    while (cur) {
        if (cur.__lc > 0) return cur;
        cur = cur.parentNode;
    }
    return null;
}
")]
    extern "C" {
        fn set_click_id(el: &web_sys::Element, id: u32);
        fn clear_click_id(el: &web_sys::Element);
        fn get_click_id(node: &web_sys::Node) -> u32;
        fn next_click_node(node: Option<&web_sys::Node>) -> Option<web_sys::Node>;
    }

    struct ClickEntry {
        is_spa_link: bool,
        handler: Rc<dyn Fn()>,
    }

    #[derive(Default)]
    struct ClickRegistry {
        entries: Vec<Option<ClickEntry>>,
        free: Vec<u32>,
        installed: bool,
    }

    thread_local! {
        static REGISTRY: RefCell<ClickRegistry> = RefCell::new(ClickRegistry::default());
    }

    fn ensure_installed(doc: &web_sys::Document) {
        let need_install = REGISTRY.with(|reg| {
            let mut reg = reg.borrow_mut();
            if reg.installed {
                false
            } else {
                reg.installed = true;
                if reg.entries.is_empty() {
                    reg.entries.push(None);
                }
                true
            }
        });
        if !need_install {
            return;
        }
        let cb = Closure::wrap(Box::new(move |ev: web_sys::Event| {
            let mut cur: Option<web_sys::Node> =
                ev.target().and_then(|t| t.dyn_into::<web_sys::Node>().ok());
            let mut first: Option<(bool, Rc<dyn Fn()>)> = None;
            let mut rest: Vec<(bool, Rc<dyn Fn()>)> = Vec::new();
            while let Some(node) = next_click_node(cur.as_ref()) {
                let id = get_click_id(&node);
                if id > 0 {
                    REGISTRY.with(|reg| {
                        let reg = reg.borrow();
                        if let Some(Some(entry)) = reg.entries.get(id as usize) {
                            let item = (entry.is_spa_link, Rc::clone(&entry.handler));
                            if first.is_none() {
                                first = Some(item);
                            } else {
                                rest.push(item);
                            }
                        }
                    });
                }
                cur = node.parent_node();
            }
            let Some(first) = first else {
                return;
            };
            super::with_dom_event(&ev, || {
                for (is_spa_link, handler) in std::iter::once(first).chain(rest) {
                    if is_spa_link {
                        ev.prevent_default();
                    }
                    handler();
                    // `stop_propagation()` in a handler also stops the
                    // delegated bubbling to outer Lumivy click handlers.
                    if ev.cancel_bubble() {
                        break;
                    }
                }
            });
        }) as Box<dyn FnMut(web_sys::Event)>);
        let _ = doc.add_event_listener_with_callback("click", cb.as_ref().unchecked_ref());
        cb.forget();
    }

    pub(super) fn register(
        doc: &web_sys::Document,
        scope: lumivy_core::Scope,
        el: &web_sys::Element,
        is_spa_link: bool,
        handler: Rc<dyn Fn()>,
    ) {
        ensure_installed(doc);
        let id = REGISTRY.with(|reg| {
            let mut reg = reg.borrow_mut();
            if reg.entries.is_empty() {
                reg.entries.push(None);
            }
            let entry = Some(ClickEntry {
                is_spa_link,
                handler,
            });
            if let Some(id) = reg.free.pop() {
                reg.entries[id as usize] = entry;
                id
            } else {
                let id = reg.entries.len() as u32;
                reg.entries.push(entry);
                id
            }
        });
        set_click_id(el, id);
        let el_drop = el.clone();
        scope.on_cleanup(move || {
            clear_click_id(&el_drop);
            let _ = REGISTRY.try_with(|reg| {
                let mut reg = reg.borrow_mut();
                if let Some(slot) = reg.entries.get_mut(id as usize) {
                    *slot = None;
                    reg.free.push(id);
                }
            });
        });
    }
}

#[cfg(target_arch = "wasm32")]
#[derive(Clone)]
struct WebDom {
    doc: web_sys::Document,
    post_mounts: MountQueue,
    svg: Rc<Cell<bool>>,
}

#[cfg(target_arch = "wasm32")]
const SVG_NS: &str = "http://www.w3.org/2000/svg";

#[cfg(target_arch = "wasm32")]
impl WebDom {
    fn new(doc: web_sys::Document) -> Self {
        Self {
            doc,
            post_mounts: Rc::new(RefCell::new(Vec::new())),
            svg: Rc::new(Cell::new(false)),
        }
    }

    // Create `tag` in the current namespace; returns the element and the
    // namespace context for its children.
    fn create_element(&self, tag: &str) -> (web_sys::Element, bool) {
        let (is_svg, child_svg) = svg_ns_for(tag, self.svg.get());
        let el = if is_svg {
            self.doc.create_element_ns(Some(SVG_NS), tag)
        } else {
            self.doc.create_element(tag)
        };
        (el.unwrap(), child_svg)
    }
}

// `select.value` only sticks once the matching `<option>` exists: apply
// the value recorded in the `value` attribute again after options change.
// Whether children of `el` belong in the SVG namespace (mount or portal
// target inside an `<svg>`, but not in a `<foreignObject>`).
#[cfg(target_arch = "wasm32")]
fn is_svg_parent(el: &web_sys::Element) -> bool {
    el.namespace_uri().as_deref() == Some(SVG_NS)
        && !el.tag_name().eq_ignore_ascii_case("foreignObject")
}

#[cfg(target_arch = "wasm32")]
fn resync_select(el: &web_sys::Element) {
    if let Some(sel) = el.dyn_ref::<web_sys::HtmlSelectElement>() {
        if let Some(v) = sel.get_attribute("value") {
            if sel.value() != v {
                sel.set_value(&v);
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
impl DomBackend for WebDom {
    type Node = web_sys::Node;
    type BatchFrag = web_sys::DocumentFragment;

    fn create_text(&self, text: &str) -> Self::Node {
        self.doc.create_text_node(text).into()
    }

    fn has_parent(&self, node: &Self::Node) -> bool {
        node.parent_node().is_some()
    }

    fn next_sibling_is(&self, node: &Self::Node, expected: &Self::Node) -> bool {
        node.next_sibling().as_ref() == Some(expected)
    }

    fn insert_before_anchor(&self, anchor: &Self::Node, node: &Self::Node, ref_node: &Self::Node) {
        if let Some(parent) = anchor.parent_node() {
            let _ = parent.insert_before(node, Some(ref_node));
        }
    }

    fn remove_node(&self, node: &Self::Node) {
        if let Some(parent) = node.parent_node() {
            let _ = parent.remove_child(node);
        }
    }

    fn clear_list_nodes(&self, rows: &[RowEntry<Self::Node>], anchor: &Self::Node) {
        if rows.is_empty() {
            return;
        }
        let Some(parent) = anchor.parent_node() else {
            return;
        };
        if parent.first_child().as_ref() == rows[0].nodes.first() && anchor.next_sibling().is_none()
        {
            parent.set_text_content(Some(""));
            let _ = parent.append_child(anchor);
            return;
        }
        for r in rows {
            for n in &r.nodes {
                let _ = parent.remove_child(n);
            }
        }
    }

    fn begin_batch_fragment(&self, mounted: bool) -> Option<Self::BatchFrag> {
        mounted.then(|| self.doc.create_document_fragment())
    }

    fn build_row_for_batch(
        &self,
        view: &View,
        scope: Scope,
        frag: Option<&Self::BatchFrag>,
    ) -> Vec<Self::Node> {
        let nodes = build_web(view, self, scope);
        if let Some(f) = frag {
            for n in &nodes {
                let _ = f.append_child(n);
            }
        }
        nodes
    }

    fn append_to_batch_fragment(&self, frag: &Self::BatchFrag, node: &Self::Node) {
        let _ = frag.append_child(node);
    }

    fn commit_batch_fragment(
        &self,
        frag: Option<Self::BatchFrag>,
        anchor: &Self::Node,
        ref_node: &Self::Node,
        rows: &[RowEntry<Self::Node>],
    ) {
        if let Some(f) = frag {
            if let Some(parent) = anchor.parent_node() {
                let _ = parent.insert_before(&f, Some(ref_node));
            }
        } else if let Some(parent) = anchor.parent_node() {
            for r in rows {
                for n in &r.nodes {
                    let _ = parent.insert_before(n, Some(ref_node));
                }
            }
        }
    }

    fn build_view(&self, view: &View, scope: Scope) -> Vec<Self::Node> {
        build_web(view, self, scope)
    }

    fn mount_portal(&self, target: &str, child: &View, scope: Scope) {
        let target_el = self
            .doc
            .query_selector(target)
            .ok()
            .flatten()
            .or_else(|| self.doc.body().map(Into::into));
        let Some(target_el) = target_el else {
            return;
        };
        let target_svg = is_svg_parent(&target_el);
        let portal_scope = scope.child();
        let nodes = {
            let _ns = NsGuard::enter(self, target_svg);
            portal_scope.run(|| build_web(child, self, portal_scope))
        };
        for n in &nodes {
            let _ = target_el.append_child(n);
        }
        self.flush_mounts();
        scope.on_cleanup(move || {
            portal_scope.dispose();
            for n in nodes {
                if let Some(p) = n.parent_node() {
                    let _ = p.remove_child(&n);
                }
            }
        });
    }

    fn queue_mount(&self, cb: Rc<dyn Fn()>) {
        self.post_mounts.borrow_mut().push(cb);
    }

    fn flush_mounts(&self) {
        let cbs = std::mem::take(&mut *self.post_mounts.borrow_mut());
        for cb in cbs {
            cb();
        }
    }

    #[inline]
    fn svg_ns(&self) -> bool {
        self.svg.get()
    }

    #[inline]
    fn set_svg_ns(&self, svg: bool) -> bool {
        self.svg.replace(svg)
    }

    fn region_updated(&self, anchor: &Self::Node) {
        if let Some(parent) = anchor.parent_element() {
            resync_select(&parent);
        }
    }

    fn first_child(&self, node: &Self::Node) -> Option<Self::Node> {
        node.first_child()
    }

    fn next_sibling(&self, node: &Self::Node) -> Option<Self::Node> {
        node.next_sibling()
    }

    fn is_element_tag(&self, node: &Self::Node, tag: &str) -> bool {
        node.dyn_ref::<web_sys::Element>()
            .is_some_and(|el| el.tag_name().eq_ignore_ascii_case(tag))
    }

    fn is_text_node(&self, node: &Self::Node) -> bool {
        node.node_type() == web_sys::Node::TEXT_NODE
    }

    fn split_text_if_prefix(&self, node: &Self::Node, prefix: &str) -> bool {
        let Some(text) = node.dyn_ref::<web_sys::Text>() else {
            return false;
        };
        let data = text.data();
        if data.len() > prefix.len() && data.starts_with(prefix) {
            let utf16_offset = prefix.encode_utf16().count() as u32;
            let _ = text.split_text(utf16_offset);
            return true;
        }
        false
    }

    fn split_text_after_prefix(
        &self,
        node: &Self::Node,
        prefix: &str,
    ) -> Option<Option<Self::Node>> {
        let text = node.dyn_ref::<web_sys::Text>()?;
        let data = text.data();
        let consumed = text_prefix_len(&data, prefix)?;
        if consumed >= data.len() {
            return Some(node.next_sibling());
        }
        let utf16_offset = data[..consumed].encode_utf16().count() as u32;
        let rest = text
            .split_text(utf16_offset)
            .ok()
            .map(web_sys::Node::from)
            .or_else(|| node.next_sibling());
        Some(rest)
    }

    fn insert_before_in_parent(
        &self,
        parent: &Self::Node,
        new_node: &Self::Node,
        ref_node: Option<&Self::Node>,
    ) {
        let _ = parent.insert_before(new_node, ref_node);
    }

    fn bind_existing_text_dyn(&self, node: &Self::Node, sig: Signal<String>, scope: Scope) {
        if let Some(text) = node.dyn_ref::<web_sys::Text>().cloned() {
            let _ = Effect::new_in(scope, move || {
                sig.with(|s| {
                    if text.data() != *s {
                        text.set_data(s);
                    }
                });
            });
        }
    }

    fn bind_existing_text_dt(&self, node: &Self::Node, dt: &DynamicText, scope: Scope) {
        if let Some(text) = node.dyn_ref::<web_sys::Text>().cloned() {
            let dt = dt.clone();
            let mut buf = String::new();
            let _ = Effect::new_in(scope, move || {
                buf.clear();
                dt.fmt_tracked(&mut buf);
                if text.data() != buf {
                    text.set_data(&buf);
                }
            });
        }
    }

    fn hydrate_existing_element(&self, node: &Self::Node, e: &Element, scope: Scope) {
        if let Some(el) = node.dyn_ref::<web_sys::Element>() {
            wire_element_bindings(self, el, e, scope, false);
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn add_listener(
    scope: Scope,
    el: &web_sys::Element,
    event: &'static str,
    cb: wasm_bindgen::closure::Closure<dyn FnMut(web_sys::Event)>,
) {
    let _ = el.add_event_listener_with_callback(event, cb.as_ref().unchecked_ref());
    let target = el.clone();
    scope.on_cleanup(move || {
        let _ = target.remove_event_listener_with_callback(event, cb.as_ref().unchecked_ref());
        drop(cb);
    });
}

#[cfg(target_arch = "wasm32")]
fn attach<const REUSE: bool>(view: &View, container: &web_sys::Element, scope: Scope) {
    let doc = container
        .owner_document()
        .expect("mount container needs a document");
    let backend = WebDom::new(doc);
    backend.set_svg_ns(is_svg_parent(container));
    if REUSE {
        let parent: web_sys::Node = container.clone().into();
        let mut cursor = parent.first_child();
        scope.run(|| {
            let _ = hydrate_view(&backend, view, &parent, &mut cursor, scope);
        });
    } else {
        for node in scope.run(|| build_web(view, &backend, scope)) {
            let _ = container.append_child(&node);
        }
    }
    backend.flush_mounts();
}

/// Mount an existing view into a browser element. Keep the returned handle alive.
#[cfg(target_arch = "wasm32")]
pub fn mount(view: &View, container: &web_sys::Element) -> Mount {
    let root = Mount::new();
    attach::<false>(view, container, root.scope);
    root
}

/// Native fallback that exercises SSR. Use `render_to_string` to obtain the HTML.
#[cfg(not(target_arch = "wasm32"))]
pub fn mount(view: &View, _container_selector: &str) -> Mount {
    let _ = render_to_string(view);
    Mount::new()
}

/// Attach bindings to existing SSR DOM, reusing matching nodes.
#[cfg(target_arch = "wasm32")]
pub fn hydrate(view: &View, container: &web_sys::Element) -> Mount {
    let root = Mount::new();
    attach::<true>(view, container, root.scope);
    root
}

/// Native fallback for hydration.
#[cfg(not(target_arch = "wasm32"))]
pub fn hydrate(view: &View, container_selector: &str) -> Mount {
    mount(view, container_selector)
}

#[cfg(target_arch = "wasm32")]
fn attach_app<const REUSE: bool>(id: &str, build: impl FnOnce() -> View) -> Result<Mount, String> {
    let container = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id(id))
        .ok_or_else(|| format!("Lumivy could not find a root element with id '{id}'"))?;
    let root = Mount::new();
    let view = root.scope.run(build);
    attach::<REUSE>(&view, &container, root.scope);
    Ok(root)
}

/// Build and mount an app under one scope. Pass an HTML id without `#`.
/// Context and effects created by `build` belong to the returned [`Mount`].
/// For a page root, call `mount_app("app", app).unwrap().forget()`.
#[cfg(target_arch = "wasm32")]
pub fn mount_app(id: &str, build: impl FnOnce() -> View) -> Result<Mount, String> {
    attach_app::<false>(id, build)
}

/// Like [`mount_app`], reusing matching SSR nodes. The builder should return
/// the same initial tree as the server. Provide any transferred data inside it.
#[cfg(target_arch = "wasm32")]
pub fn hydrate_app(id: &str, build: impl FnOnce() -> View) -> Result<Mount, String> {
    attach_app::<true>(id, build)
}

/// Read serialized SSR transfer data embedded by [`lumivy_core::SsrData::to_script_tag`].
/// Falls back to an empty store when absent or invalid.
#[cfg(target_arch = "wasm32")]
pub fn read_ssr_data() -> lumivy_core::SsrData {
    let raw = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id(lumivy_core::SSR_DATA_SCRIPT_ID))
        .and_then(|el| el.text_content());
    raw.and_then(|json| lumivy_core::SsrData::from_json(&json).ok())
        .unwrap_or_default()
}

/// Native fallback for [`read_ssr_data`].
#[cfg(not(target_arch = "wasm32"))]
pub fn read_ssr_data() -> lumivy_core::SsrData {
    lumivy_core::SsrData::new()
}

// Browser event behind `lumivy_view::Event`; data is read on demand.
#[cfg(target_arch = "wasm32")]
struct WebEvent(web_sys::Event);

#[cfg(target_arch = "wasm32")]
impl WebEvent {
    fn keyboard(&self) -> Option<&web_sys::KeyboardEvent> {
        self.0.dyn_ref()
    }

    // Mouse, pointer, drag and wheel events all are `MouseEvent`s.
    fn mouse(&self) -> Option<&web_sys::MouseEvent> {
        self.0.dyn_ref()
    }

    fn transfer(&self) -> Option<web_sys::DataTransfer> {
        self.0
            .dyn_ref::<web_sys::DragEvent>()
            .and_then(web_sys::DragEvent::data_transfer)
    }

    fn modifier(
        &self,
        key: fn(&web_sys::KeyboardEvent) -> bool,
        mouse: fn(&web_sys::MouseEvent) -> bool,
    ) -> bool {
        self.keyboard()
            .map(key)
            .or_else(|| self.mouse().map(mouse))
            .unwrap_or(false)
    }
}

#[cfg(target_arch = "wasm32")]
impl lumivy_view::EventSource for WebEvent {
    fn event_type(&self) -> String {
        self.0.type_()
    }
    fn key(&self) -> Option<String> {
        self.keyboard().map(web_sys::KeyboardEvent::key)
    }
    fn code(&self) -> Option<String> {
        self.keyboard().map(web_sys::KeyboardEvent::code)
    }
    fn ctrl_key(&self) -> bool {
        self.modifier(
            web_sys::KeyboardEvent::ctrl_key,
            web_sys::MouseEvent::ctrl_key,
        )
    }
    fn shift_key(&self) -> bool {
        self.modifier(
            web_sys::KeyboardEvent::shift_key,
            web_sys::MouseEvent::shift_key,
        )
    }
    fn alt_key(&self) -> bool {
        self.modifier(
            web_sys::KeyboardEvent::alt_key,
            web_sys::MouseEvent::alt_key,
        )
    }
    fn meta_key(&self) -> bool {
        self.modifier(
            web_sys::KeyboardEvent::meta_key,
            web_sys::MouseEvent::meta_key,
        )
    }
    fn client_x(&self) -> f64 {
        self.mouse().map_or(0.0, |m| f64::from(m.client_x()))
    }
    fn client_y(&self) -> f64 {
        self.mouse().map_or(0.0, |m| f64::from(m.client_y()))
    }
    fn button(&self) -> i16 {
        self.mouse().map_or(0, web_sys::MouseEvent::button)
    }
    fn value(&self) -> Option<String> {
        read_target_value(&self.0)
    }
    fn checked(&self) -> Option<bool> {
        read_target_checked(&self.0)
    }
    fn data(&self, format: &str) -> Option<String> {
        self.transfer()?.get_data(format).ok()
    }
    fn set_data(&self, format: &str, data: &str) {
        if let Some(t) = self.transfer() {
            let _ = t.set_data(format, data);
        }
    }
    fn prevent_default(&self) {
        self.0.prevent_default();
    }
    fn stop_propagation(&self) {
        self.0.stop_propagation();
    }
    fn raw(&self) -> Option<&dyn std::any::Any> {
        Some(&self.0)
    }
}

// Run a fixed-signature handler with `ev` as `lumivy_view::current_event()`.
#[cfg(target_arch = "wasm32")]
fn with_dom_event<R>(ev: &web_sys::Event, f: impl FnOnce() -> R) -> R {
    let lev = lumivy_view::Event::new(WebEvent(ev.clone()));
    lumivy_view::event::with_current_event(&lev, f)
}

#[cfg(target_arch = "wasm32")]
fn read_target_value(ev: &web_sys::Event) -> Option<String> {
    let target = ev.target()?;
    if let Some(input) = target.dyn_ref::<web_sys::HtmlInputElement>() {
        Some(input.value())
    } else if let Some(area) = target.dyn_ref::<web_sys::HtmlTextAreaElement>() {
        Some(area.value())
    } else {
        target
            .dyn_ref::<web_sys::HtmlSelectElement>()
            .map(web_sys::HtmlSelectElement::value)
    }
}

// `checked` of a checkbox/radio event target; `None` for anything else.
#[cfg(target_arch = "wasm32")]
fn read_target_checked(ev: &web_sys::Event) -> Option<bool> {
    let target = ev.target()?;
    let input = target.dyn_ref::<web_sys::HtmlInputElement>()?;
    matches!(input.type_().as_str(), "checkbox" | "radio").then(|| input.checked())
}

// Inline style of an HTML or SVG element.
#[cfg(target_arch = "wasm32")]
fn inline_style(el: &web_sys::Element) -> Option<web_sys::CssStyleDeclaration> {
    if let Some(h) = el.dyn_ref::<web_sys::HtmlElement>() {
        Some(h.style())
    } else {
        el.dyn_ref::<web_sys::SvgElement>().map(|s| s.style())
    }
}

#[cfg(target_arch = "wasm32")]
fn sync_value_prop(el: &web_sys::Element, v: &str) {
    if let Some(input) = el.dyn_ref::<web_sys::HtmlInputElement>() {
        if input.value() != v {
            input.set_value(v);
        }
    } else if let Some(area) = el.dyn_ref::<web_sys::HtmlTextAreaElement>() {
        if area.value() != v {
            area.set_value(v);
        }
    } else if let Some(sel) = el.dyn_ref::<web_sys::HtmlSelectElement>() {
        if sel.value() != v {
            sel.set_value(v);
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn bind_bool_attr(
    el: &web_sys::Element,
    tag: &str,
    name: &str,
    scope: Scope,
    guard_first: bool,
    read: impl Fn() -> bool + 'static,
) {
    if tag == "dialog" && name == "open" {
        let el2 = el.clone();
        let _ = Effect::new_in(scope, move || {
            let is_open = read();
            if let Some(dlg) = el2.dyn_ref::<web_sys::HtmlDialogElement>() {
                if is_open {
                    if !dlg.open() {
                        let _ = dlg.show_modal();
                    }
                } else if dlg.open() {
                    dlg.close();
                }
            }
        });
    } else {
        let el2 = el.clone();
        let name = name.to_string();
        let is_checked = name == "checked";
        let mut first = guard_first;
        let _ = Effect::new_in(scope, move || {
            let on = read();
            let is_first = first;
            first = false;
            if on {
                if !(is_first && el2.get_attribute(&name).as_deref() == Some("")) {
                    let _ = el2.set_attribute(&name, "");
                }
            } else if !(is_first && el2.get_attribute(&name).is_none()) {
                let _ = el2.remove_attribute(&name);
            }
            if is_checked {
                if let Some(input) = el2.dyn_ref::<web_sys::HtmlInputElement>() {
                    if input.checked() != on {
                        input.set_checked(on);
                    }
                }
            }
        });
    }
}

#[cfg(target_arch = "wasm32")]
type DynClassState = Rc<RefCell<Vec<(String, bool)>>>;

#[cfg(target_arch = "wasm32")]
type DynStyleState = Rc<RefCell<Vec<(String, String)>>>;

// Shared class/style re-apply state for one dynamic attribute binding.
#[cfg(target_arch = "wasm32")]
#[derive(Clone)]
struct DynAttrReapply {
    class_state: Option<DynClassState>,
    class_list: Option<web_sys::DomTokenList>,
    style_state: Option<DynStyleState>,
    style_decl: Option<Option<web_sys::CssStyleDeclaration>>,
}

#[cfg(target_arch = "wasm32")]
impl DynAttrReapply {
    fn for_attr(
        el: &web_sys::Element,
        name: &str,
        class_state: &Option<DynClassState>,
        style_state: &Option<DynStyleState>,
    ) -> Self {
        let class_state = (name == "class").then(|| class_state.clone()).flatten();
        let style_state = (name == "style").then(|| style_state.clone()).flatten();
        let class_list = class_state.as_ref().map(|_| el.class_list());
        let style_decl = style_state.as_ref().map(|_| inline_style(el));
        Self {
            class_state,
            class_list,
            style_state,
            style_decl,
        }
    }

    fn apply(&self, el: &web_sys::Element, name: &str, v: &str, is_first: bool, is_value: bool) {
        if !(is_first && el.get_attribute(name).as_deref() == Some(v)) {
            let _ = el.set_attribute(name, v);
            if let (Some(state), Some(list)) = (&self.class_state, &self.class_list) {
                for (cls, active) in state.borrow().iter() {
                    if *active {
                        let _ = list.toggle_with_force(cls, true);
                    }
                }
            }
            if let (Some(state), Some(Some(style))) = (&self.style_state, &self.style_decl) {
                for (prop, val) in state.borrow().iter() {
                    if !val.is_empty() {
                        let _ = style.set_property(prop, val);
                    }
                }
            }
        }
        if is_value {
            sync_value_prop(el, v);
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn wire_element_bindings(
    backend: &WebDom,
    el: &web_sys::Element,
    e: &Element,
    scope: Scope,
    set_static_attrs: bool,
) {
    let mut is_spa_link = if !set_static_attrs && e.on_click.is_some() {
        el.has_attribute("data-lumivy-link")
    } else {
        false
    };
    // Shared with the class/style attribute effects below: a dynamic
    // `class`/`style` write replaces the whole attribute, so those effects
    // re-apply the toggles/props recorded here by their own effects.
    let is_dyn_attr = |n: &str, v: &AttrValue| {
        matches!(v, AttrValue::Bound(_) | AttrValue::Dynamic(_))
            && ((n == "class" && !e.dyn_classes.is_empty())
                || (n == "style" && !e.dyn_styles.is_empty()))
    };
    let has_dyn_class = e
        .attrs
        .iter()
        .any(|(n, v)| is_dyn_attr(n, v) && n == "class");
    let has_dyn_style = e
        .attrs
        .iter()
        .any(|(n, v)| is_dyn_attr(n, v) && n == "style");
    let dyn_class_state: Option<DynClassState> = has_dyn_class.then(|| {
        Rc::new(RefCell::new(
            e.dyn_classes
                .iter()
                .map(|(cls, _)| (cls.clone(), false))
                .collect(),
        ))
    });
    let dyn_style_state: Option<DynStyleState> = has_dyn_style.then(|| {
        Rc::new(RefCell::new(
            e.dyn_styles
                .iter()
                .map(|(prop, _)| (prop.clone(), String::new()))
                .collect(),
        ))
    });
    for (name, value) in &e.attrs {
        if name == "data-lumivy-link" {
            is_spa_link = true;
        }
        match value {
            AttrValue::Static(s) => {
                if set_static_attrs {
                    let _ = el.set_attribute(name, s);
                }
            }
            AttrValue::StaticStr(s) => {
                if set_static_attrs {
                    let _ = el.set_attribute(name, s);
                }
            }
            AttrValue::BoundBool(sig) => {
                let sig = *sig;
                bind_bool_attr(el, &e.tag, name, scope, !set_static_attrs, move || {
                    sig.get()
                });
            }
            AttrValue::DynamicBool(f) => {
                let f = f.clone();
                bind_bool_attr(el, &e.tag, name, scope, !set_static_attrs, move || f());
            }
            AttrValue::Bound(sig) => {
                let sig = *sig;
                let el2 = el.clone();
                let name = name.clone();
                let is_value = name == "value";
                let reapply =
                    DynAttrReapply::for_attr(el, &name, &dyn_class_state, &dyn_style_state);
                let mut first = !set_static_attrs;
                let _ = Effect::new_in(scope, move || {
                    let is_first = first;
                    first = false;
                    sig.with(|v| reapply.apply(&el2, &name, v, is_first, is_value));
                });
            }
            AttrValue::Dynamic(dt) => {
                let dt = dt.clone();
                let el2 = el.clone();
                let name = name.clone();
                let is_value = name == "value";
                let reapply =
                    DynAttrReapply::for_attr(el, &name, &dyn_class_state, &dyn_style_state);
                let mut buf = String::new();
                let mut first = !set_static_attrs;
                let _ = Effect::new_in(scope, move || {
                    let is_first = first;
                    first = false;
                    buf.clear();
                    dt.fmt_tracked(&mut buf);
                    reapply.apply(&el2, &name, &buf, is_first, is_value);
                });
            }
            AttrValue::StaticBool(b) => {
                if set_static_attrs && *b {
                    let _ = el.set_attribute(name, "");
                }
            }
        }
    }

    if set_static_attrs {
        for (idx, (cls, cond)) in e.dyn_classes.iter().enumerate() {
            let cls = cls.clone();
            let cond = cond.clone();
            let el2 = el.clone();
            let state = dyn_class_state.clone();
            let mut prev = false;
            let _ = Effect::new_in(scope, move || {
                let active = cond();
                if let Some(state) = &state {
                    state.borrow_mut()[idx].1 = active;
                }
                if active != prev {
                    prev = active;
                    let _ = el2.class_list().toggle_with_force(&cls, active);
                }
            });
        }
    } else {
        for (idx, (cls, cond)) in e.dyn_classes.iter().enumerate() {
            let cls = cls.clone();
            let cond = cond.clone();
            let class_list = el.class_list();
            let state = dyn_class_state.clone();
            let _ = Effect::new_in(scope, move || {
                let active = cond();
                if let Some(state) = &state {
                    state.borrow_mut()[idx].1 = active;
                }
                let _ = class_list.toggle_with_force(&cls, active);
            });
        }
    }

    if !e.dyn_styles.is_empty() {
        if let Some(style) = inline_style(el) {
            for (idx, (prop, val_fn)) in e.dyn_styles.iter().enumerate() {
                let prop = prop.clone();
                let val_fn = val_fn.clone();
                let st = style.clone();
                let state = dyn_style_state.clone();
                let _ = Effect::new_in(scope, move || {
                    let v = val_fn();
                    if v.is_empty() {
                        let _ = st.remove_property(&prop);
                    } else {
                        let _ = st.set_property(&prop, &v);
                    }
                    if let Some(state) = &state {
                        state.borrow_mut()[idx].1 = v;
                    }
                });
            }
        }
    }

    if let Some(nr) = &e.node_ref {
        nr.set_raw(Rc::new(el.clone()));
        let nr_drop = nr.clone();
        scope.on_cleanup(move || nr_drop.clear());
    }
    if let Some(cb) = &e.on_mount {
        backend.queue_mount(cb.clone());
    }

    if let Some(handler) = &e.on_click {
        delegated_click::register(&backend.doc, scope, el, is_spa_link, Rc::clone(handler));
    }
    if let Some(handler) = &e.on_input {
        let h = handler.clone();
        let cb = wasm_bindgen::closure::Closure::wrap(Box::new(move |ev: web_sys::Event| {
            if let Some(val) = read_target_value(&ev) {
                with_dom_event(&ev, || h(val));
            }
        }) as Box<dyn FnMut(web_sys::Event)>);
        add_listener(scope, el, "input", cb);
    }
    if let Some(handler) = &e.on_submit {
        let h = handler.clone();
        let cb = wasm_bindgen::closure::Closure::wrap(Box::new(move |ev: web_sys::Event| {
            ev.prevent_default();
            with_dom_event(&ev, || h());
        }) as Box<dyn FnMut(web_sys::Event)>);
        add_listener(scope, el, "submit", cb);
    }
    if let Some(handler) = &e.on_change {
        let h = handler.clone();
        let cb = wasm_bindgen::closure::Closure::wrap(Box::new(move |ev: web_sys::Event| {
            if let Some(val) = read_target_value(&ev) {
                let checked = read_target_checked(&ev);
                with_dom_event(&ev, || {
                    lumivy_view::__view_convert::with_event_checked(checked, || h(val))
                });
            }
        }) as Box<dyn FnMut(web_sys::Event)>);
        add_listener(scope, el, "change", cb);
    }
    if let Some(handler) = &e.on_keydown {
        let h = handler.clone();
        let cb = wasm_bindgen::closure::Closure::wrap(Box::new(move |ev: web_sys::Event| {
            if let Some(ke) = ev.dyn_ref::<web_sys::KeyboardEvent>() {
                with_dom_event(&ev, || h(ke.key()));
            }
        }) as Box<dyn FnMut(web_sys::Event)>);
        add_listener(scope, el, "keydown", cb);
    }
    if let Some(handler) = &e.on_blur {
        let h = handler.clone();
        let cb = wasm_bindgen::closure::Closure::wrap(Box::new(move |ev: web_sys::Event| {
            with_dom_event(&ev, || h())
        }) as Box<dyn FnMut(web_sys::Event)>);
        add_listener(scope, el, "blur", cb);
    }
    if let Some(handler) = &e.on_focus {
        let h = handler.clone();
        let cb = wasm_bindgen::closure::Closure::wrap(Box::new(move |ev: web_sys::Event| {
            with_dom_event(&ev, || h())
        }) as Box<dyn FnMut(web_sys::Event)>);
        add_listener(scope, el, "focus", cb);
    }
    for (name, handler) in &e.events {
        let h = handler.clone();
        let cb = wasm_bindgen::closure::Closure::wrap(Box::new(move |ev: web_sys::Event| {
            let lev = lumivy_view::Event::new(WebEvent(ev));
            lumivy_view::event::with_current_event(&lev, || h(&lev));
        }) as Box<dyn FnMut(web_sys::Event)>);
        add_listener(scope, el, name, cb);
    }
}

#[cfg(target_arch = "wasm32")]
fn build_web_into(view: &View, backend: &WebDom, scope: Scope, parent: &web_sys::Node) {
    let doc = &backend.doc;
    match view {
        View::Empty => {}
        View::Text(s) => {
            let _ = parent.append_child(&doc.create_text_node(s));
        }
        View::StaticText(s) => {
            let _ = parent.append_child(&doc.create_text_node(s));
        }
        View::Dynamic(sig) => {
            let sig = *sig;
            let node = sig.with_untracked(|s| doc.create_text_node(s));
            let _ = parent.append_child(&node);
            let mut first = true;
            let _ = Effect::new_in(scope, move || {
                if first {
                    first = false;
                    sig.with(|_| ());
                    return;
                }
                sig.with(|s| node.set_data(s));
            });
        }
        View::DynamicText(dt) => {
            let dt = dt.clone();
            let node = doc.create_text_node("");
            let _ = parent.append_child(&node);
            let mut buf = String::new();
            let _ = Effect::new_in(scope, move || {
                buf.clear();
                dt.fmt_tracked(&mut buf);
                if !buf.is_empty() || node.length() != 0 {
                    node.set_data(&buf);
                }
            });
        }
        View::DynamicView(dv) => {
            for n in mount_dynamic_view(backend, dv, scope) {
                let _ = parent.append_child(&n);
            }
        }
        View::Show(sv) => {
            for n in mount_show(backend, sv, scope) {
                let _ = parent.append_child(&n);
            }
        }
        View::KeyedList(kl) => {
            for n in mount_keyed_list(backend, kl, scope) {
                let _ = parent.append_child(&n);
            }
        }
        View::Portal { target, child } => {
            backend.mount_portal(target, child, scope);
        }
        View::Fragment(children) => {
            for c in children {
                build_web_into(c, backend, scope, parent);
            }
        }
        View::Element(e) => {
            let el = build_web_element(e, backend, scope);
            let _ = parent.append_child(&el);
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn build_web_element(e: &Element, backend: &WebDom, scope: Scope) -> web_sys::Element {
    let (el, child_svg) = backend.create_element(&e.tag);
    wire_element_bindings(backend, &el, e, scope, true);
    if !e.children.is_empty() {
        let _ns = NsGuard::enter(backend, child_svg);
        let el_node: &web_sys::Node = el.as_ref();
        for child in &e.children {
            build_web_into(child, backend, scope, el_node);
        }
        if e.tag == "select" {
            resync_select(&el);
        }
    }
    el
}

#[cfg(target_arch = "wasm32")]
fn build_web(view: &View, backend: &WebDom, scope: Scope) -> Vec<web_sys::Node> {
    let doc = &backend.doc;
    match view {
        View::Empty => vec![],
        View::Text(s) => vec![doc.create_text_node(s).into()],
        View::StaticText(s) => vec![doc.create_text_node(s).into()],
        View::Dynamic(sig) => {
            let sig = *sig;
            let node = sig.with_untracked(|s| doc.create_text_node(s));
            let text = node.clone();
            let mut first = true;
            let _ = Effect::new_in(scope, move || {
                if first {
                    first = false;
                    sig.with(|_| ());
                    return;
                }
                sig.with(|s| text.set_data(s));
            });
            vec![node.into()]
        }
        View::DynamicText(dt) => {
            let dt = dt.clone();
            let node = doc.create_text_node("");
            let text = node.clone();
            let mut buf = String::new();
            let _ = Effect::new_in(scope, move || {
                buf.clear();
                dt.fmt_tracked(&mut buf);
                if !buf.is_empty() || text.length() != 0 {
                    text.set_data(&buf);
                }
            });
            vec![node.into()]
        }
        View::DynamicView(dv) => mount_dynamic_view(backend, dv, scope),
        View::Show(sv) => mount_show(backend, sv, scope),
        View::KeyedList(kl) => mount_keyed_list(backend, kl, scope),
        View::Portal { target, child } => {
            backend.mount_portal(target, child, scope);
            vec![]
        }
        View::Fragment(children) => {
            let mut nodes = Vec::new();
            for c in children {
                nodes.extend(build_web(c, backend, scope));
            }
            nodes
        }
        View::Element(e) => vec![build_web_element(e, backend, scope).into()],
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[cfg(test)]
mod tests {
    use super::*;
    use lumivy_core::signal;
    use lumivy_view::{dyn_view, el, for_each, keyed_list, portal, show, show_or, view, NodeRef};
    use std::cell::Cell;

    #[derive(Clone, PartialEq, Eq, Debug)]
    struct MockNode(usize);

    struct MockNodeData {
        is_text: bool,
        tag_or_text: String,
        classes: Vec<String>,
        styles: Vec<(String, String)>,
        parent: Option<usize>,
        children: Vec<usize>,
        clicks: usize,
        on_click: Option<Rc<dyn Fn()>>,
    }

    #[derive(Default)]
    struct MockDomState {
        nodes: Vec<MockNodeData>,
        elements_created: usize,
        insert_moves: usize,
        removals: usize,
        portals: HashMap<String, usize>,
        mount_events: Rc<RefCell<Vec<&'static str>>>,
        svg_elements: Vec<usize>,
    }

    #[derive(Clone)]
    struct MockDom {
        state: Rc<RefCell<MockDomState>>,
        post_mounts: MountQueue,
        svg: Rc<Cell<bool>>,
    }

    impl MockDom {
        fn new() -> (Self, MockNode) {
            let mut st = MockDomState::default();
            st.nodes.push(MockNodeData {
                is_text: false,
                tag_or_text: "root".into(),
                classes: Vec::new(),
                styles: Vec::new(),
                parent: None,
                children: Vec::new(),
                clicks: 0,
                on_click: None,
            });
            (
                Self {
                    state: Rc::new(RefCell::new(st)),
                    post_mounts: Rc::new(RefCell::new(Vec::new())),
                    svg: Rc::new(Cell::new(false)),
                },
                MockNode(0),
            )
        }

        fn add_portal_target(&self, selector: &str) -> MockNode {
            let mut st = self.state.borrow_mut();
            let id = st.nodes.len();
            st.nodes.push(MockNodeData {
                is_text: false,
                tag_or_text: "div".into(),
                classes: Vec::new(),
                styles: Vec::new(),
                parent: None,
                children: Vec::new(),
                clicks: 0,
                on_click: None,
            });
            st.portals.insert(selector.to_string(), id);
            MockNode(id)
        }

        fn alloc_el(&self, tag: String) -> MockNode {
            let mut st = self.state.borrow_mut();
            let id = st.nodes.len();
            st.elements_created += 1;
            st.nodes.push(MockNodeData {
                is_text: false,
                tag_or_text: tag,
                classes: Vec::new(),
                styles: Vec::new(),
                parent: None,
                children: Vec::new(),
                clicks: 0,
                on_click: None,
            });
            MockNode(id)
        }

        fn alloc_text(&self, text: String) -> MockNode {
            let mut st = self.state.borrow_mut();
            let id = st.nodes.len();
            st.nodes.push(MockNodeData {
                is_text: true,
                tag_or_text: text,
                classes: Vec::new(),
                styles: Vec::new(),
                parent: None,
                children: Vec::new(),
                clicks: 0,
                on_click: None,
            });
            MockNode(id)
        }

        fn append_to_root(&self, root: &MockNode, children: Vec<MockNode>) {
            for c in children {
                self.detach(c.0);
                let mut st = self.state.borrow_mut();
                st.nodes[c.0].parent = Some(root.0);
                st.nodes[root.0].children.push(c.0);
            }
            self.flush_mounts();
        }

        fn detach(&self, id: usize) {
            let mut st = self.state.borrow_mut();
            if let Some(old_p) = st.nodes[id].parent.take() {
                st.nodes[old_p].children.retain(|&x| x != id);
            }
        }

        fn child_ids(&self, parent: &MockNode) -> Vec<usize> {
            self.state.borrow().nodes[parent.0]
                .children
                .iter()
                .copied()
                .filter(|&id| !self.state.borrow().nodes[id].tag_or_text.is_empty())
                .collect()
        }

        fn wire_mock_element(&self, node: &MockNode, e: &Element, scope: Scope) {
            for (cls, cond) in &e.dyn_classes {
                let cls = cls.clone();
                let cond = cond.clone();
                let st = self.state.clone();
                let id = node.0;
                let _ = Effect::new_in(scope, move || {
                    let active = cond();
                    let mut guard = st.borrow_mut();
                    let list = &mut guard.nodes[id].classes;
                    if active {
                        if !list.contains(&cls) {
                            list.push(cls.clone());
                        }
                    } else {
                        list.retain(|c| c != &cls);
                    }
                });
            }
            for (prop, val_fn) in &e.dyn_styles {
                let prop = prop.clone();
                let val_fn = val_fn.clone();
                let st = self.state.clone();
                let id = node.0;
                let _ = Effect::new_in(scope, move || {
                    let v = val_fn();
                    let mut guard = st.borrow_mut();
                    let styles = &mut guard.nodes[id].styles;
                    styles.retain(|(p, _)| p != &prop);
                    if !v.is_empty() {
                        styles.push((prop.clone(), v));
                    }
                });
            }
            if let Some(nr) = &e.node_ref {
                nr.set_raw(Rc::new(node.0));
                let nr_drop = nr.clone();
                scope.on_cleanup(move || nr_drop.clear());
            }
            if let Some(cb) = &e.on_mount {
                self.queue_mount(cb.clone());
            }
            if let Some(h) = &e.on_click {
                self.state.borrow_mut().nodes[node.0].on_click = Some(h.clone());
                let st = self.state.clone();
                let id = node.0;
                scope.on_cleanup(move || {
                    st.borrow_mut().nodes[id].on_click = None;
                });
            }
        }

        fn click(&self, node: &MockNode) {
            let cb = {
                let mut st = self.state.borrow_mut();
                st.nodes[node.0].clicks += 1;
                st.nodes[node.0].on_click.clone()
            };
            if let Some(f) = cb {
                f();
            }
        }

        fn render_mock(&self, node: &MockNode) -> String {
            let st = self.state.borrow();
            let data = &st.nodes[node.0];
            if data.is_text {
                return data.tag_or_text.clone();
            }
            let mut out = String::new();
            if node.0 != 0 {
                out.push('<');
                out.push_str(&data.tag_or_text);
                if !data.classes.is_empty() {
                    out.push_str(" class=\"");
                    out.push_str(&data.classes.join(" "));
                    out.push('"');
                }
                if !data.styles.is_empty() {
                    out.push_str(" style=\"");
                    for (i, (k, v)) in data.styles.iter().enumerate() {
                        if i > 0 {
                            out.push(';');
                        }
                        out.push_str(k);
                        out.push(':');
                        out.push_str(v);
                    }
                    out.push('"');
                }
                out.push('>');
            }
            for &ch in &data.children {
                out.push_str(&self.render_mock(&MockNode(ch)));
            }
            if node.0 != 0 {
                out.push_str("</");
                out.push_str(&data.tag_or_text);
                out.push('>');
            }
            out
        }
    }

    impl DomBackend for MockDom {
        type Node = MockNode;
        type BatchFrag = ();

        fn create_text(&self, text: &str) -> Self::Node {
            self.alloc_text(text.to_string())
        }

        fn has_parent(&self, node: &Self::Node) -> bool {
            self.state.borrow().nodes[node.0].parent.is_some()
        }

        fn next_sibling_is(&self, node: &Self::Node, expected: &Self::Node) -> bool {
            let st = self.state.borrow();
            let Some(p) = st.nodes[node.0].parent else {
                return false;
            };
            let ch = &st.nodes[p].children;
            ch.iter()
                .position(|&id| id == node.0)
                .and_then(|idx| ch.get(idx + 1))
                == Some(&expected.0)
        }

        fn insert_before_anchor(
            &self,
            anchor: &Self::Node,
            node: &Self::Node,
            ref_node: &Self::Node,
        ) {
            let parent = self.state.borrow().nodes[anchor.0].parent;
            let Some(p) = parent else { return };
            self.detach(node.0);
            let mut st = self.state.borrow_mut();
            st.insert_moves += 1;
            st.nodes[node.0].parent = Some(p);
            let pos = st.nodes[p]
                .children
                .iter()
                .position(|&id| id == ref_node.0)
                .unwrap_or(st.nodes[p].children.len());
            st.nodes[p].children.insert(pos, node.0);
        }

        fn remove_node(&self, node: &Self::Node) {
            let mut st = self.state.borrow_mut();
            if let Some(p) = st.nodes[node.0].parent.take() {
                st.nodes[p].children.retain(|&id| id != node.0);
                st.removals += 1;
            }
        }

        fn clear_list_nodes(&self, rows: &[RowEntry<Self::Node>], _anchor: &Self::Node) {
            for r in rows {
                for n in &r.nodes {
                    self.remove_node(n);
                }
            }
        }

        fn begin_batch_fragment(&self, _mounted: bool) -> Option<Self::BatchFrag> {
            None
        }

        fn build_row_for_batch(
            &self,
            view: &View,
            scope: Scope,
            _frag: Option<&Self::BatchFrag>,
        ) -> Vec<Self::Node> {
            self.build_view(view, scope)
        }

        fn append_to_batch_fragment(&self, _frag: &Self::BatchFrag, _node: &Self::Node) {}

        fn commit_batch_fragment(
            &self,
            _frag: Option<Self::BatchFrag>,
            anchor: &Self::Node,
            ref_node: &Self::Node,
            rows: &[RowEntry<Self::Node>],
        ) {
            for r in rows {
                for n in &r.nodes {
                    self.insert_before_anchor(anchor, n, ref_node);
                }
            }
        }

        fn mount_portal(&self, target: &str, child: &View, scope: Scope) {
            let Some(&target_id) = self.state.borrow().portals.get(target) else {
                return;
            };
            let portal_scope = scope.child();
            let nodes = {
                let _ns = NsGuard::enter(self, false);
                portal_scope.run(|| self.build_view(child, portal_scope))
            };
            self.append_to_root(&MockNode(target_id), nodes.clone());
            let me = self.clone();
            scope.on_cleanup(move || {
                portal_scope.dispose();
                for n in nodes {
                    me.remove_node(&n);
                }
            });
        }

        fn queue_mount(&self, cb: Rc<dyn Fn()>) {
            self.post_mounts.borrow_mut().push(cb);
        }

        fn flush_mounts(&self) {
            let cbs = std::mem::take(&mut *self.post_mounts.borrow_mut());
            for cb in cbs {
                cb();
            }
        }

        fn svg_ns(&self) -> bool {
            self.svg.get()
        }

        fn set_svg_ns(&self, svg: bool) -> bool {
            self.svg.replace(svg)
        }

        fn first_child(&self, node: &Self::Node) -> Option<Self::Node> {
            self.state.borrow().nodes[node.0]
                .children
                .first()
                .copied()
                .map(MockNode)
        }

        fn next_sibling(&self, node: &Self::Node) -> Option<Self::Node> {
            let st = self.state.borrow();
            let p = st.nodes[node.0].parent?;
            let ch = &st.nodes[p].children;
            let idx = ch.iter().position(|&id| id == node.0)?;
            ch.get(idx + 1).copied().map(MockNode)
        }

        fn is_element_tag(&self, node: &Self::Node, tag: &str) -> bool {
            let st = self.state.borrow();
            let d = &st.nodes[node.0];
            !d.is_text && d.tag_or_text.eq_ignore_ascii_case(tag)
        }

        fn is_text_node(&self, node: &Self::Node) -> bool {
            self.state.borrow().nodes[node.0].is_text
        }

        fn split_text_if_prefix(&self, node: &Self::Node, prefix: &str) -> bool {
            let rest_opt = {
                let mut st = self.state.borrow_mut();
                let d = &mut st.nodes[node.0];
                if d.is_text
                    && d.tag_or_text.len() > prefix.len()
                    && d.tag_or_text.starts_with(prefix)
                {
                    let rest = d.tag_or_text[prefix.len()..].to_string();
                    d.tag_or_text = prefix.to_string();
                    d.parent.map(|p| (p, rest))
                } else {
                    None
                }
            };
            if let Some((parent_id, rest)) = rest_opt {
                let next_node = self.alloc_text(rest);
                let mut st = self.state.borrow_mut();
                st.nodes[next_node.0].parent = Some(parent_id);
                let ch = &mut st.nodes[parent_id].children;
                let pos = ch.iter().position(|&id| id == node.0).unwrap_or(ch.len());
                ch.insert(pos + 1, next_node.0);
                return true;
            }
            false
        }

        fn split_text_after_prefix(
            &self,
            node: &Self::Node,
            prefix: &str,
        ) -> Option<Option<Self::Node>> {
            let (parent_id, consumed, data_len) = {
                let st = self.state.borrow();
                let d = &st.nodes[node.0];
                if !d.is_text {
                    return None;
                }
                let consumed = text_prefix_len(&d.tag_or_text, prefix)?;
                (d.parent, consumed, d.tag_or_text.len())
            };
            if consumed >= data_len {
                return Some(self.next_sibling(node));
            }
            // No parent: nowhere to insert the remainder; leave the
            // node untouched rather than truncating its text away.
            let Some(parent_id) = parent_id else {
                return Some(self.next_sibling(node));
            };
            let rest = {
                let mut st = self.state.borrow_mut();
                let d = &mut st.nodes[node.0];
                let rest = d.tag_or_text[consumed..].to_string();
                d.tag_or_text.truncate(consumed);
                rest
            };
            let next_node = self.alloc_text(rest);
            let mut st = self.state.borrow_mut();
            st.nodes[next_node.0].parent = Some(parent_id);
            let ch = &mut st.nodes[parent_id].children;
            let pos = ch.iter().position(|&id| id == node.0).unwrap_or(ch.len());
            ch.insert(pos + 1, next_node.0);
            Some(Some(next_node))
        }

        fn insert_before_in_parent(
            &self,
            parent: &Self::Node,
            new_node: &Self::Node,
            ref_node: Option<&Self::Node>,
        ) {
            self.detach(new_node.0);
            let mut st = self.state.borrow_mut();
            st.nodes[new_node.0].parent = Some(parent.0);
            let ch = &mut st.nodes[parent.0].children;
            if let Some(r) = ref_node {
                let pos = ch.iter().position(|&id| id == r.0).unwrap_or(ch.len());
                ch.insert(pos, new_node.0);
            } else {
                ch.push(new_node.0);
            }
        }

        fn bind_existing_text_dyn(&self, node: &Self::Node, sig: Signal<String>, scope: Scope) {
            let st = self.state.clone();
            let id = node.0;
            let _ = Effect::new_in(scope, move || {
                sig.with(|txt| st.borrow_mut().nodes[id].tag_or_text = txt.clone());
            });
        }

        fn bind_existing_text_dt(&self, node: &Self::Node, dt: &DynamicText, scope: Scope) {
            let dt = dt.clone();
            let st = self.state.clone();
            let id = node.0;
            let mut buf = String::new();
            let _ = Effect::new_in(scope, move || {
                buf.clear();
                dt.fmt_tracked(&mut buf);
                st.borrow_mut().nodes[id].tag_or_text = buf.clone();
            });
        }

        fn hydrate_existing_element(&self, node: &Self::Node, e: &Element, scope: Scope) {
            self.wire_mock_element(node, e, scope);
        }

        fn build_view(&self, view: &View, scope: Scope) -> Vec<Self::Node> {
            match view {
                View::Empty => vec![],
                View::Text(s) => vec![self.alloc_text(s.clone())],
                View::StaticText(s) => vec![self.alloc_text((*s).to_string())],
                View::Dynamic(sig) => {
                    let sig = *sig;
                    let n = self.alloc_text(String::new());
                    self.bind_existing_text_dyn(&n, sig, scope);
                    vec![n]
                }
                View::DynamicText(dt) => {
                    let n = self.alloc_text(String::new());
                    self.bind_existing_text_dt(&n, dt, scope);
                    vec![n]
                }
                View::DynamicView(dv) => mount_dynamic_view(self, dv, scope),
                View::Show(sv) => mount_show(self, sv, scope),
                View::KeyedList(kl) => mount_keyed_list(self, kl, scope),
                View::Portal { target, child } => {
                    self.mount_portal(target, child, scope);
                    vec![]
                }
                View::Fragment(cs) => cs.iter().flat_map(|c| self.build_view(c, scope)).collect(),
                View::Element(e) => {
                    let node = self.alloc_el(e.tag.clone());
                    let (is_svg, child_svg) = svg_ns_for(&e.tag, self.svg.get());
                    if is_svg {
                        self.state.borrow_mut().svg_elements.push(node.0);
                    }
                    self.wire_mock_element(&node, e, scope);
                    let _ns = NsGuard::enter(self, child_svg);
                    for c in &e.children {
                        for ch in self.build_view(c, scope) {
                            let mut st = self.state.borrow_mut();
                            st.nodes[ch.0].parent = Some(node.0);
                            st.nodes[node.0].children.push(ch.0);
                        }
                    }
                    vec![node]
                }
            }
        }
    }

    #[test]
    fn native_mount_and_hydrate_are_harmless() {
        let v = el("p").child("hi").build();
        let _m = mount(&v, "#app");
        let _h = hydrate(&v, "#app");
    }

    #[test]
    fn show_reconciler_disposes_old_branch_and_memoizes() {
        let flag = signal(false);
        let a_sig = signal("A0".to_string());
        let b_sig = signal("B0".to_string());
        let a_builds = Rc::new(Cell::new(0usize));
        let b_builds = Rc::new(Cell::new(0usize));

        let view = show_or(
            move || flag.get(),
            {
                let ab = a_builds.clone();
                move || {
                    ab.set(ab.get() + 1);
                    view! { <span>{a_sig}</span> }
                }
            },
            {
                let bb = b_builds.clone();
                move || {
                    bb.set(bb.get() + 1);
                    view! { <p>{b_sig}</p> }
                }
            },
        );

        let (dom, root) = MockDom::new();
        let scope = Scope::new();
        let mounted = scope.run(|| dom.build_view(&view, scope));
        dom.append_to_root(&root, mounted);

        assert_eq!(dom.render_mock(&root), "<p>B0</p>");
        assert_eq!(b_builds.get(), 1);
        b_sig.set("B1".into());
        assert_eq!(dom.render_mock(&root), "<p>B1</p>");
        assert_eq!(b_builds.get(), 1);

        flag.set(true);
        assert_eq!(dom.render_mock(&root), "<span>A0</span>");
        assert_eq!(a_builds.get(), 1);
        b_sig.set("B2".into());
        assert_eq!(dom.render_mock(&root), "<span>A0</span>");
        assert_eq!(b_builds.get(), 1);

        let vis = signal(true);
        let v2 = show(move || vis.get(), || view! { <b>"hi"</b> });
        let (dom2, root2) = MockDom::new();
        let m2 = scope.run(|| dom2.build_view(&v2, scope));
        dom2.append_to_root(&root2, m2);
        assert_eq!(dom2.render_mock(&root2), "<b>hi</b>");
        vis.set(false);
        assert_eq!(dom2.render_mock(&root2), "");

        scope.dispose();
    }

    #[test]
    fn keyed_list_preserves_node_identity_on_insert_remove_reorder_and_rename() {
        struct Row {
            id: u64,
            title: lumivy_core::Signal<String>,
        }
        let r1 = signal(Row {
            id: 1,
            title: signal("Alpha".into()),
        });
        let r2 = signal(Row {
            id: 2,
            title: signal("Beta".into()),
        });
        let r3 = signal(Row {
            id: 3,
            title: signal("Gamma".into()),
        });
        let rows = signal(vec![r1, r2, r3]);

        let list_builds = Rc::new(Cell::new(0usize));
        let lb = list_builds.clone();
        let v = keyed_list(
            rows,
            |r| r.id,
            move |row_sig| {
                lb.set(lb.get() + 1);
                let title = row_sig.with_untracked(|r| r.title);
                view! { <li>{title}</li> }
            },
        );

        let (dom, root) = MockDom::new();
        let scope = Scope::new();
        let mounted = scope.run(|| dom.build_view(&v, scope));
        dom.append_to_root(&root, mounted);

        assert_eq!(
            dom.render_mock(&root),
            "<li>Alpha</li><li>Beta</li><li>Gamma</li>"
        );
        assert_eq!(list_builds.get(), 3);
        let ids_initial = dom.child_ids(&root);
        assert_eq!(ids_initial.len(), 3);

        let moves_before = dom.state.borrow().insert_moves;
        r2.with_untracked(|r| r.title.set("Beta v2".into()));
        assert_eq!(list_builds.get(), 3);
        assert_eq!(dom.state.borrow().insert_moves, moves_before);
        assert_eq!(dom.child_ids(&root), ids_initial);
        assert_eq!(
            dom.render_mock(&root),
            "<li>Alpha</li><li>Beta v2</li><li>Gamma</li>"
        );

        rows.update(|vec| vec.reverse());
        assert_eq!(list_builds.get(), 3);
        assert_eq!(dom.state.borrow().removals, 0);
        assert_eq!(
            dom.child_ids(&root),
            vec![ids_initial[2], ids_initial[1], ids_initial[0]]
        );
        assert_eq!(
            dom.render_mock(&root),
            "<li>Gamma</li><li>Beta v2</li><li>Alpha</li>"
        );

        let r4 = signal(Row {
            id: 4,
            title: signal("Zero".into()),
        });
        rows.update(|vec| vec.insert(0, r4));
        assert_eq!(list_builds.get(), 4);
        assert_eq!(
            dom.render_mock(&root),
            "<li>Zero</li><li>Gamma</li><li>Beta v2</li><li>Alpha</li>"
        );

        rows.update(|vec| {
            vec.remove(2);
        });
        assert_eq!(
            dom.render_mock(&root),
            "<li>Zero</li><li>Gamma</li><li>Alpha</li>"
        );
        let r2_node_id = ids_initial[1];
        r2.with_untracked(|r| r.title.set("SHOULD NOT UPDATE".into()));
        let child_text = dom.state.borrow().nodes[r2_node_id].children[0];
        assert_eq!(dom.state.borrow().nodes[child_text].tag_or_text, "Beta v2");

        scope.dispose();
    }

    #[test]
    fn for_each_supports_multi_root_and_empty() {
        let items = signal(vec![1u64, 2]);
        let v = for_each(
            items,
            |&x| x,
            |x| view! { <span>{x.to_string()}</span><b>"!"</b> },
        );

        let (dom, root) = MockDom::new();
        let scope = Scope::new();
        let mounted = scope.run(|| dom.build_view(&v, scope));
        dom.append_to_root(&root, mounted);
        assert_eq!(
            dom.render_mock(&root),
            "<span>1</span><b>!</b><span>2</span><b>!</b>"
        );

        items.update(|vec| vec.clear());
        assert_eq!(dom.render_mock(&root), "");

        items.update(|vec| vec.push(9));
        assert_eq!(dom.render_mock(&root), "<span>9</span><b>!</b>");

        scope.dispose();
    }

    #[test]
    fn dynamic_view_portal_node_ref_and_on_mount_work() {
        let page = signal(1u32);
        let nr = NodeRef::new();
        let (dom, root) = MockDom::new();
        let modal_target = dom.add_portal_target("#modal-root");
        let events = dom.state.borrow().mount_events.clone();

        let scope = Scope::new();
        let nr_c = nr.clone();
        let ev_c = events.clone();
        let tree = dyn_view(move || {
            let p = page.get();
            if p == 1 {
                let ev = ev_c.clone();
                view! {
                    <div ref={nr_c.clone()} on:mount={move || ev.borrow_mut().push("mounted-1")}>
                        "Page 1"
                        {portal("#modal-root", view! { <span>"Dialog"</span> })}
                    </div>
                }
            } else {
                view! { <p>"Page 2"</p> }
            }
        });

        let nodes = scope.run(|| dom.build_view(&tree, scope));
        dom.append_to_root(&root, nodes);

        assert_eq!(dom.render_mock(&root), "<div>Page 1</div>");
        assert_eq!(
            dom.render_mock(&modal_target),
            "<div><span>Dialog</span></div>"
        );
        assert!(nr.is_loaded());
        assert_eq!(*events.borrow(), vec!["mounted-1"]);

        // Switching DynamicView disposes old child scope: portal removed, NodeRef cleared!
        page.set(2);
        assert_eq!(dom.render_mock(&root), "<p>Page 2</p>");
        assert_eq!(dom.render_mock(&modal_target), "<div></div>");
        assert!(!nr.is_loaded());

        scope.dispose();
    }

    #[test]
    fn hydrate_reuses_existing_ssr_dom_without_recreating_elements() {
        let count = signal(5i32);
        let active = signal(false);
        let shown = signal(true);
        let clicks = signal(0u32);
        let nr = NodeRef::new();

        let (dom, root) = MockDom::new();
        // Pre-populate MockDom simulating parsed SSR HTML:
        // <div>prefix: 5<button>Go</button><p>visible</p></div>
        let ssr_div = dom.alloc_el("div".into());
        let ssr_merged_text = dom.alloc_text("prefix: 5".into());
        let ssr_btn = dom.alloc_el("button".into());
        let ssr_btn_text = dom.alloc_text("Go".into());
        let ssr_p = dom.alloc_el("p".into());
        let ssr_p_text = dom.alloc_text("visible".into());

        dom.append_to_root(&ssr_btn, vec![ssr_btn_text]);
        dom.append_to_root(&ssr_p, vec![ssr_p_text]);
        dom.append_to_root(
            &ssr_div,
            vec![ssr_merged_text, ssr_btn.clone(), ssr_p.clone()],
        );
        dom.append_to_root(&root, vec![ssr_div.clone()]);

        let elements_before = dom.state.borrow().elements_created;

        let tree = view! {
            <div ref={nr.clone()} class:active={active} style:opacity="1">
                "prefix: " {count}
                <button on:click={move || clicks.update(|n| *n += 1)}>"Go"</button>
                {show(move || shown.get(), || view! { <p>"visible"</p> })}
            </div>
        };

        let scope = Scope::new();
        let mut cursor = dom.first_child(&root);
        scope.run(|| {
            let _ = hydrate_view(&dom, &tree, &root, &mut cursor, scope);
        });
        dom.flush_mounts();

        // Zero new element nodes created during hydration!
        assert_eq!(dom.state.borrow().elements_created, elements_before);
        assert!(nr.is_loaded());
        assert_eq!(
            dom.render_mock(&root),
            r#"<div style="opacity:1">prefix: 5<button>Go</button><p>visible</p></div>"#
        );

        // Existing nodes react to signals and clicks!
        count.set(99);
        active.set(true);
        dom.click(&ssr_btn);
        assert_eq!(clicks.get_untracked(), 1);
        assert_eq!(
            dom.render_mock(&root),
            r#"<div class="active" style="opacity:1">prefix: 99<button>Go</button><p>visible</p></div>"#
        );

        // Existing <p> inside Show is removed when toggled false.
        shown.set(false);
        assert_eq!(
            dom.render_mock(&root),
            r#"<div class="active" style="opacity:1">prefix: 99<button>Go</button></div>"#
        );

        scope.dispose();
        assert!(!nr.is_loaded());
    }

    #[test]
    fn hydrate_textarea_value_text_node_not_duplicated() {
        // SSR for a bound textarea value is "<textarea>\nAda</textarea>";
        // a browser parser strips the leading newline, leaving a single
        // text node "Ada". The view has no children, so hydration must
        // leave that node in place and keep the cursor aligned for the
        // following sibling.
        let draft = signal("Ada".to_string());
        let (dom, root) = MockDom::new();
        let ssr_area = dom.alloc_el("textarea".into());
        let ssr_text = dom.alloc_text("Ada".into());
        let ssr_p = dom.alloc_el("p".into());
        let ssr_p_text = dom.alloc_text("after".into());
        dom.append_to_root(&ssr_area, vec![ssr_text]);
        dom.append_to_root(&ssr_p, vec![ssr_p_text]);
        dom.append_to_root(&root, vec![ssr_area.clone(), ssr_p.clone()]);

        let nodes_before = dom.state.borrow().nodes.len();
        let elements_before = dom.state.borrow().elements_created;

        let tree = View::Fragment(vec![
            el("textarea").bind_value(draft).build(),
            el("p").child("after").build(),
        ]);
        let scope = Scope::new();
        let mut cursor = dom.first_child(&root);
        scope.run(|| {
            let _ = hydrate_view(&dom, &tree, &root, &mut cursor, scope);
        });
        dom.flush_mounts();

        assert_eq!(dom.state.borrow().nodes.len(), nodes_before);
        assert_eq!(dom.state.borrow().elements_created, elements_before);
        assert_eq!(
            dom.render_mock(&root),
            "<textarea>Ada</textarea><p>after</p>"
        );
        scope.dispose();

        // Value attribute plus one static child: SSR "<textarea>\nab</textarea>"
        // parses to a single "ab" text node, adopted whole by the child.
        let (dom, root) = MockDom::new();
        let ssr_area = dom.alloc_el("textarea".into());
        let ssr_text = dom.alloc_text("ab".into());
        dom.append_to_root(&ssr_area, vec![ssr_text]);
        dom.append_to_root(&root, vec![ssr_area.clone()]);
        let nodes_before = dom.state.borrow().nodes.len();

        let tree = el("textarea").attr("value", "a").child("b").build();
        let scope = Scope::new();
        let mut cursor = dom.first_child(&root);
        scope.run(|| {
            let _ = hydrate_view(&dom, &tree, &root, &mut cursor, scope);
        });
        dom.flush_mounts();

        // One extra node: the split-off remainder adopted by the child.
        assert_eq!(dom.state.borrow().nodes.len(), nodes_before + 1);
        assert_eq!(dom.render_mock(&root), "<textarea>ab</textarea>");
        scope.dispose();

        // Value plus two static children: SSR "<textarea>\nabc</textarea>"
        // parses to one "abc" node; hydration splits off the value prefix
        // and each child adopts only its own text (no duplication).
        let (dom, root) = MockDom::new();
        let ssr_area = dom.alloc_el("textarea".into());
        let ssr_text = dom.alloc_text("abc".into());
        dom.append_to_root(&ssr_area, vec![ssr_text]);
        dom.append_to_root(&root, vec![ssr_area.clone()]);
        let nodes_before = dom.state.borrow().nodes.len();

        let tree = el("textarea")
            .attr("value", "a")
            .child("b")
            .child("c")
            .build();
        let scope = Scope::new();
        let mut cursor = dom.first_child(&root);
        scope.run(|| {
            let _ = hydrate_view(&dom, &tree, &root, &mut cursor, scope);
        });
        dom.flush_mounts();

        // Two extra nodes: value-prefix split + child text split.
        assert_eq!(dom.state.borrow().nodes.len(), nodes_before + 2);
        assert_eq!(dom.render_mock(&root), "<textarea>abc</textarea>");
        scope.dispose();

        // Value followed by a non-text child: SSR
        // "<textarea>\na<em>x</em></textarea>" parses to text "a" + <em>.
        // The value prefix consumes the whole text node, so hydration
        // must advance past it (untouched) and adopt the <em> in place.
        let (dom, root) = MockDom::new();
        let ssr_area = dom.alloc_el("textarea".into());
        let ssr_text = dom.alloc_text("a".into());
        let ssr_em = dom.alloc_el("em".into());
        let ssr_em_text = dom.alloc_text("x".into());
        dom.append_to_root(&ssr_em, vec![ssr_em_text]);
        dom.append_to_root(&ssr_area, vec![ssr_text, ssr_em.clone()]);
        dom.append_to_root(&root, vec![ssr_area.clone()]);
        let nodes_before = dom.state.borrow().nodes.len();
        let elements_before = dom.state.borrow().elements_created;

        let tree = el("textarea")
            .attr("value", "a")
            .child(el("em").child("x"))
            .build();
        let scope = Scope::new();
        let mut cursor = dom.first_child(&root);
        scope.run(|| {
            let _ = hydrate_view(&dom, &tree, &root, &mut cursor, scope);
        });
        dom.flush_mounts();

        assert_eq!(dom.state.borrow().nodes.len(), nodes_before);
        assert_eq!(dom.state.borrow().elements_created, elements_before);
        assert_eq!(dom.render_mock(&root), "<textarea>a<em>x</em></textarea>");
        scope.dispose();
    }

    #[test]
    fn keyed_list_swap_uses_minimal_dom_moves() {
        let items = signal((0u64..1000).collect::<Vec<_>>());
        let v = for_each(items, |&id| id, |id| view! { <li>{id.to_string()}</li> });

        let (dom, root) = MockDom::new();
        let scope = Scope::new();
        let mounted = scope.run(|| dom.build_view(&v, scope));
        dom.append_to_root(&root, mounted);

        let before_ids = dom.child_ids(&root);
        assert_eq!(before_ids.len(), 1000);

        dom.state.borrow_mut().insert_moves = 0;
        items.update(|vec| vec.swap(1, 998));

        assert_eq!(dom.state.borrow().insert_moves, 2);
        let mut expected_ids = before_ids;
        expected_ids.swap(1, 998);
        assert_eq!(dom.child_ids(&root), expected_ids);

        scope.dispose();
    }

    #[test]
    fn keyed_list_lis_handles_reverse_interleaved_insert_delete() {
        let items = signal(vec![1u64, 2, 3, 4, 5, 6]);
        let v = for_each(
            items,
            |&id| id,
            |id| view! { <span>{id.to_string()}</span> },
        );

        let (dom, root) = MockDom::new();
        let scope = Scope::new();
        let mounted = scope.run(|| dom.build_view(&v, scope));
        dom.append_to_root(&root, mounted);

        // Interleave reorder + insert + delete
        items.set(vec![6, 10, 2, 4, 1, 20, 5]);
        assert_eq!(
            dom.render_mock(&root),
            "<span>6</span><span>10</span><span>2</span><span>4</span><span>1</span><span>20</span><span>5</span>"
        );

        // Full reverse
        items.set(vec![5, 20, 1, 4, 2, 10, 6]);
        assert_eq!(
            dom.render_mock(&root),
            "<span>5</span><span>20</span><span>1</span><span>4</span><span>2</span><span>10</span><span>6</span>"
        );

        scope.dispose();
    }

    #[test]
    fn keyed_list_prefix_suffix_append_delete_clear_noop_and_dupes() {
        let items = signal(vec![1u64, 2, 3]);
        let builds = Rc::new(Cell::new(0usize));
        let b = builds.clone();
        let v = for_each(
            items,
            |&id| id,
            move |id| {
                b.set(b.get() + 1);
                view! { <li>{id.to_string()}</li> }
            },
        );

        let (dom, root) = MockDom::new();
        let scope = Scope::new();
        let mounted = scope.run(|| dom.build_view(&v, scope));
        dom.append_to_root(&root, mounted);
        assert_eq!(dom.render_mock(&root), "<li>1</li><li>2</li><li>3</li>");
        assert_eq!(builds.get(), 3);

        // Identical list: zero rebuilds, zero moves.
        let moves0 = dom.state.borrow().insert_moves;
        items.set_always(vec![1, 2, 3]);
        assert_eq!(builds.get(), 3);
        assert_eq!(dom.state.borrow().insert_moves, moves0);

        // Pure append: only new items built.
        items.set(vec![1, 2, 3, 4, 5]);
        assert_eq!(builds.get(), 5);
        assert_eq!(
            dom.render_mock(&root),
            "<li>1</li><li>2</li><li>3</li><li>4</li><li>5</li>"
        );

        // Pure middle insert between matching prefix & suffix.
        items.set(vec![1, 2, 99, 3, 4, 5]);
        assert_eq!(builds.get(), 6);
        assert_eq!(
            dom.render_mock(&root),
            "<li>1</li><li>2</li><li>99</li><li>3</li><li>4</li><li>5</li>"
        );

        // Pure middle delete: prefix/suffix preserved, zero rebuilds.
        items.set(vec![1, 2, 4, 5]);
        assert_eq!(builds.get(), 6);
        assert_eq!(
            dom.render_mock(&root),
            "<li>1</li><li>2</li><li>4</li><li>5</li>"
        );

        // Clear all.
        items.set(Vec::new());
        assert_eq!(dom.render_mock(&root), "");

        scope.dispose();
    }

    impl MockDom {
        // Tags of the elements created in the SVG namespace, in creation order.
        fn svg_tags(&self) -> Vec<String> {
            let st = self.state.borrow();
            st.svg_elements
                .iter()
                .map(|&id| st.nodes[id].tag_or_text.clone())
                .collect()
        }
    }

    #[test]
    fn svg_namespace_rule() {
        assert_eq!(svg_ns_for("svg", false), (true, true));
        assert_eq!(svg_ns_for("circle", true), (true, true));
        assert_eq!(svg_ns_for("foreignObject", true), (true, false));
        assert_eq!(svg_ns_for("div", false), (false, false));
        // `<circle>` outside `<svg>` stays HTML, as in a browser.
        assert_eq!(svg_ns_for("circle", false), (false, false));
    }

    #[test]
    fn mount_creates_svg_subtree_in_svg_namespace() {
        let view = view! {
            <div>
                <svg viewBox="0 0 10 10">
                    <g><circle r="1"></circle></g>
                    <foreignObject><p>"html"</p></foreignObject>
                </svg>
                <span>"after"</span>
            </div>
        };
        let (dom, root) = MockDom::new();
        let scope = Scope::new();
        let mounted = scope.run(|| dom.build_view(&view, scope));
        dom.append_to_root(&root, mounted);
        assert_eq!(dom.svg_tags(), ["svg", "g", "circle", "foreignObject"]);
        assert!(!dom.svg_ns(), "context restored after the build");
        scope.dispose();
    }

    #[test]
    fn regions_inside_svg_rebuild_in_svg_namespace() {
        let flag = signal(false);
        let items = signal(vec![1u32]);
        let outside = signal(0u32);
        let view = view! {
            <div>
                <svg>
                    {dyn_view(move || if flag.get() {
                        view! { <rect></rect> }
                    } else {
                        view! { <circle></circle> }
                    })}
                    {show(move || flag.get(), || view! { <line></line> })}
                    {for_each(items, |n| *n, |_| view! { <path></path> })}
                </svg>
                {dyn_view(move || { let _ = outside.get(); view! { <p></p> } })}
            </div>
        };
        let (dom, root) = MockDom::new();
        let scope = Scope::new();
        let mounted = scope.run(|| dom.build_view(&view, scope));
        dom.append_to_root(&root, mounted);
        assert_eq!(dom.svg_tags(), ["svg", "circle", "path"]);

        // Later rebuilds run outside the parent's build: they must
        // re-enter the SVG context they were created in ...
        flag.set(true);
        items.set(vec![1, 2]);
        assert_eq!(
            dom.svg_tags(),
            ["svg", "circle", "path", "rect", "line", "path"]
        );

        // ... while a region created in HTML stays HTML.
        outside.set(1);
        assert_eq!(dom.svg_tags().len(), 6);
        assert!(!dom.svg_ns());
        scope.dispose();
    }

    #[test]
    fn hydrated_svg_regions_rebuild_in_svg_namespace() {
        let flag = signal(false);
        let (dom, root) = MockDom::new();
        let ssr_svg = dom.alloc_el("svg".into());
        let ssr_circle = dom.alloc_el("circle".into());
        dom.append_to_root(&ssr_svg, vec![ssr_circle]);
        dom.append_to_root(&root, vec![ssr_svg]);

        let tree = view! {
            <svg>
                {dyn_view(move || if flag.get() {
                    view! { <rect></rect> }
                } else {
                    view! { <circle></circle> }
                })}
            </svg>
        };
        let scope = Scope::new();
        let mut cursor = dom.first_child(&root);
        scope.run(|| {
            let _ = hydrate_view(&dom, &tree, &root, &mut cursor, scope);
        });
        assert!(
            dom.svg_tags().is_empty(),
            "hydration adopts, creates nothing"
        );
        flag.set(true);
        assert_eq!(dom.svg_tags(), ["rect"]);
        assert!(!dom.svg_ns());
        scope.dispose();
    }
}
