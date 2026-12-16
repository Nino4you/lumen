use lumivy_core::{Scope, Signal, TaskHandle};
use lumivy_view::{AsyncSuspenseView, DynamicText, Element, Key, View};
use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;

const FX_K: u64 = 0x517c_c1b7_2722_0a95;
const EMPTY_SLOT: u32 = u32::MAX;

#[inline]
fn hash_key(k: &Key) -> u64 {
    match k {
        Key::U64(v) => v.wrapping_mul(FX_K),
        Key::Str(s) => {
            let mut h: u64 = s.len() as u64;
            for &b in s.as_bytes() {
                h = (h.rotate_left(5) ^ (b as u64)).wrapping_mul(FX_K);
            }
            h
        }
        _ => {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            k.hash(&mut h);
            h.finish()
        }
    }
}

/// Compact open-addressing map keyed by [`Key`] — avoids pulling `hashbrown`
/// into `wasm32` bundles while keeping O(1) lookup for list reconciliation.
pub(crate) struct KeyMap {
    entries: Vec<(Key, u64, usize)>,
    slots: Vec<u32>,
    mask: usize,
}

impl KeyMap {
    pub(crate) fn with_capacity(cap: usize) -> Self {
        let slot_cap = cap.saturating_mul(2).max(8).next_power_of_two();
        Self {
            entries: Vec::with_capacity(cap),
            slots: vec![EMPTY_SLOT; slot_cap],
            mask: slot_cap - 1,
        }
    }

    fn grow(&mut self) {
        let next_cap = (self.slots.len() * 2).max(8);
        let mask = next_cap - 1;
        let mut slots = vec![EMPTY_SLOT; next_cap];
        for (idx, (_, h, _)) in self.entries.iter().enumerate() {
            let mut pos = (*h as usize) & mask;
            while slots[pos] != EMPTY_SLOT {
                pos = (pos + 1) & mask;
            }
            slots[pos] = idx as u32;
        }
        self.slots = slots;
        self.mask = mask;
    }

    /// Insert `(key, val)` if absent. Returns `true` if inserted, `false` if duplicate.
    pub(crate) fn insert_if_absent(&mut self, key: Key, val: usize) -> bool {
        if (self.entries.len() + 1) * 4 > self.slots.len() * 3 {
            self.grow();
        }
        let h = hash_key(&key);
        let mut pos = (h as usize) & self.mask;
        loop {
            let idx = self.slots[pos];
            if idx == EMPTY_SLOT {
                let new_idx = self.entries.len() as u32;
                self.entries.push((key, h, val));
                self.slots[pos] = new_idx;
                return true;
            }
            let (ref ek, eh, _) = self.entries[idx as usize];
            if eh == h && *ek == key {
                return false;
            }
            pos = (pos + 1) & self.mask;
        }
    }

    #[inline]
    pub(crate) fn get(&self, key: &Key) -> Option<usize> {
        let h = hash_key(key);
        let mut pos = (h as usize) & self.mask;
        loop {
            let idx = self.slots[pos];
            if idx == EMPTY_SLOT {
                return None;
            }
            let (ref ek, eh, val) = self.entries[idx as usize];
            if eh == h && ek == key {
                return Some(val);
            }
            pos = (pos + 1) & self.mask;
        }
    }
}

pub(crate) type HydrateCursor<N> = Rc<RefCell<Option<(N, Option<N>)>>>;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) type MountQueue = Rc<RefCell<Vec<Rc<dyn Fn()>>>>;

pub(crate) struct RowEntry<N> {
    pub(crate) key: Key,
    pub(crate) scope: Scope,
    pub(crate) nodes: Vec<N>,
}

/// SVG namespace of a new `tag` element inside the current context, and
/// the context for its children (`foreignObject` switches back to HTML).
#[inline]
pub(crate) fn svg_ns_for(tag: &str, in_svg: bool) -> (bool, bool) {
    let is_svg = in_svg || tag == "svg";
    (is_svg, is_svg && !tag.eq_ignore_ascii_case("foreignObject"))
}

// Enters a namespace context and restores the previous one on drop.
// Regions rebuild later, outside their parent's build, so each region
// re-enters the context it was created in.
pub(crate) struct NsGuard<'a, B: DomBackend> {
    backend: &'a B,
    prev: bool,
}

impl<'a, B: DomBackend> NsGuard<'a, B> {
    #[inline]
    pub(crate) fn enter(backend: &'a B, svg: bool) -> Self {
        let prev = backend.set_svg_ns(svg);
        Self { backend, prev }
    }
}

impl<B: DomBackend> Drop for NsGuard<'_, B> {
    #[inline]
    fn drop(&mut self) {
        self.backend.set_svg_ns(self.prev);
    }
}

#[inline]
pub(crate) fn finish_region_update<B: DomBackend>(backend: &B, anchor: &B::Node) {
    backend.region_updated(anchor);
    backend.flush_mounts();
}

pub(crate) trait DomBackend: Clone + 'static {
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
    fn split_text_utf16(&self, node: &Self::Node, utf16_offset: u32) -> Option<Self::Node>;
    fn bind_template_click(
        &self,
        node: &Self::Node,
        is_spa_link: bool,
        handler: Rc<dyn Fn()>,
        scope: Scope,
    );
    fn bind_template_class(
        &self,
        node: &Self::Node,
        cls: &'static str,
        cond: Rc<dyn Fn() -> bool>,
        scope: Scope,
    );

    // Async boundaries and streamed chunks
    /// `true` if both handles point at the same DOM node.
    fn same_node(&self, a: &Self::Node, b: &Self::Node) -> bool {
        a == b
    }
    /// Data of a comment node; `None` for other nodes.
    fn comment_data(&self, node: &Self::Node) -> Option<String>;
    /// Value sent with streamed chunk `label`, once it was swapped in.
    fn chunk_value(&self, label: &str) -> Option<String>;
    /// Call `cb` once after streamed chunk `label` is swapped in.
    fn on_chunk(&self, label: &str, cb: Box<dyn FnOnce()>);
    fn spawn(&self, fut: Pin<Box<dyn Future<Output = ()>>>) -> TaskHandle {
        lumivy_core::spawn_local(fut)
    }
    fn hydrate_async(
        &self,
        s: &AsyncSuspenseView,
        parent: &Self::Node,
        cursor: &mut Option<Self::Node>,
        scope: Scope,
    ) -> Vec<Self::Node> {
        crate::async_region::hydrate_async(self, s, parent, cursor, scope)
    }
}
