use crate::backend::{svg_ns_for, DomBackend, MountQueue, NsGuard, RowEntry};
use crate::hydrate::text_prefix_len;
use crate::reconcile::{mount_dynamic_view, mount_keyed_list, mount_show};
use lumivy_core::{Effect, Scope, Signal};
use lumivy_view::{is_aria_bool_attr, AttrValue, DynamicText, Element, View};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) struct MockNode(pub(super) usize);

pub(super) struct MockNodeData {
    pub(super) is_text: bool,
    pub(super) tag_or_text: String,
    pub(super) attrs: Vec<(String, String)>,
    pub(super) classes: Vec<String>,
    pub(super) styles: Vec<(String, String)>,
    pub(super) parent: Option<usize>,
    pub(super) children: Vec<usize>,
    pub(super) clicks: usize,
    pub(super) on_click: Option<Rc<dyn Fn()>>,
}

#[derive(Default)]
pub(super) struct MockDomState {
    pub(super) nodes: Vec<MockNodeData>,
    pub(super) elements_created: usize,
    pub(super) insert_moves: usize,
    pub(super) removals: usize,
    pub(super) portals: HashMap<String, usize>,
    pub(super) mount_events: Rc<RefCell<Vec<&'static str>>>,
    pub(super) svg_elements: Vec<usize>,
    pub(super) chunk_values: HashMap<String, String>,
    pub(super) chunk_waiters: HashMap<String, Vec<Box<dyn FnOnce()>>>,
}

#[derive(Clone)]
pub(super) struct MockDom {
    pub(super) state: Rc<RefCell<MockDomState>>,
    post_mounts: MountQueue,
    svg: Rc<Cell<bool>>,
}

impl MockDom {
    pub(super) fn new() -> (Self, MockNode) {
        let mut st = MockDomState::default();
        st.nodes.push(MockNodeData {
            is_text: false,
            tag_or_text: "root".into(),
            attrs: Vec::new(),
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

    pub(super) fn add_portal_target(&self, selector: &str) -> MockNode {
        let mut st = self.state.borrow_mut();
        let id = st.nodes.len();
        st.nodes.push(MockNodeData {
            is_text: false,
            tag_or_text: "div".into(),
            attrs: Vec::new(),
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

    pub(super) fn alloc_el(&self, tag: String) -> MockNode {
        let mut st = self.state.borrow_mut();
        let id = st.nodes.len();
        st.elements_created += 1;
        st.nodes.push(MockNodeData {
            is_text: false,
            tag_or_text: tag,
            attrs: Vec::new(),
            classes: Vec::new(),
            styles: Vec::new(),
            parent: None,
            children: Vec::new(),
            clicks: 0,
            on_click: None,
        });
        MockNode(id)
    }

    pub(super) fn alloc_text(&self, text: String) -> MockNode {
        let mut st = self.state.borrow_mut();
        let id = st.nodes.len();
        st.nodes.push(MockNodeData {
            is_text: true,
            tag_or_text: text,
            attrs: Vec::new(),
            classes: Vec::new(),
            styles: Vec::new(),
            parent: None,
            children: Vec::new(),
            clicks: 0,
            on_click: None,
        });
        MockNode(id)
    }

    pub(super) fn alloc_comment(&self, data: &str) -> MockNode {
        let n = self.alloc_text(String::new());
        let mut st = self.state.borrow_mut();
        st.nodes[n.0].is_text = false;
        st.nodes[n.0].tag_or_text = format!("#comment:{data}");
        n
    }

    /// Mimic `$lumivySwap`: replace the nodes between the markers of `label`
    /// under `parent` with `content`, store `value`, notify waiters.
    pub(super) fn swap_chunk(
        &self,
        parent: &MockNode,
        label: &str,
        content: Vec<MockNode>,
        value: Option<&str>,
    ) {
        if let Some(v) = value {
            self.state
                .borrow_mut()
                .chunk_values
                .insert(label.to_string(), v.to_string());
        }
        let start = format!("#comment:lumivy:b:{label}");
        let end = format!("#comment:/lumivy:b:{label}");
        let ids = self.child_ids(parent);
        let (Some(a), Some(b)) = (
            ids.iter()
                .position(|&i| self.state.borrow().nodes[i].tag_or_text == start),
            ids.iter()
                .position(|&i| self.state.borrow().nodes[i].tag_or_text == end),
        ) else {
            return;
        };
        for &id in &ids[a + 1..b] {
            self.remove_node(&MockNode(id));
        }
        for c in content {
            self.insert_before_in_parent(parent, &c, Some(&MockNode(ids[b])));
        }
        let waiters = self
            .state
            .borrow_mut()
            .chunk_waiters
            .remove(label)
            .unwrap_or_default();
        for w in waiters {
            w();
        }
    }

    pub(super) fn append_to_root(&self, root: &MockNode, children: Vec<MockNode>) {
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

    pub(super) fn child_ids(&self, parent: &MockNode) -> Vec<usize> {
        self.state.borrow().nodes[parent.0]
            .children
            .iter()
            .copied()
            .filter(|&id| !self.state.borrow().nodes[id].tag_or_text.is_empty())
            .collect()
    }

    pub(super) fn attr(&self, node: &MockNode, name: &str) -> Option<String> {
        self.state.borrow().nodes[node.0]
            .attrs
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.clone())
    }

    fn set_mock_attr(st: &mut MockDomState, id: usize, name: &str, val: Option<String>) {
        let attrs = &mut st.nodes[id].attrs;
        attrs.retain(|(n, _)| n != name);
        if let Some(v) = val {
            attrs.push((name.to_string(), v));
        }
    }

    fn set_mock_bool_attr(st: &mut MockDomState, id: usize, name: &str, on: bool) {
        if is_aria_bool_attr(name) {
            Self::set_mock_attr(st, id, name, Some(if on { "true" } else { "false" }.into()));
        } else if on {
            Self::set_mock_attr(st, id, name, Some(String::new()));
        } else {
            Self::set_mock_attr(st, id, name, None);
        }
    }

    fn wire_mock_element(&self, node: &MockNode, e: &Element, scope: Scope) {
        for (name, value) in &e.attrs {
            let id = node.0;
            match value {
                AttrValue::Static(s) => {
                    Self::set_mock_attr(&mut self.state.borrow_mut(), id, name, Some(s.clone()));
                }
                AttrValue::StaticStr(s) => {
                    Self::set_mock_attr(
                        &mut self.state.borrow_mut(),
                        id,
                        name,
                        Some((*s).to_string()),
                    );
                }
                AttrValue::StaticBool(on) => {
                    Self::set_mock_bool_attr(&mut self.state.borrow_mut(), id, name, *on);
                }
                AttrValue::Omitted => {}
                AttrValue::Bound(sig) => {
                    let sig = *sig;
                    let name = name.clone();
                    let st = self.state.clone();
                    let _ = Effect::new_in(scope, move || {
                        sig.with(|v| {
                            Self::set_mock_attr(&mut st.borrow_mut(), id, &name, Some(v.clone()))
                        });
                    });
                }
                AttrValue::BoundBool(sig) => {
                    let sig = *sig;
                    let name = name.clone();
                    let st = self.state.clone();
                    let _ = Effect::new_in(scope, move || {
                        Self::set_mock_bool_attr(&mut st.borrow_mut(), id, &name, sig.get());
                    });
                }
                AttrValue::Dynamic(dt) => {
                    let dt = dt.clone();
                    let name = name.clone();
                    let st = self.state.clone();
                    let _ = Effect::new_in(scope, move || {
                        let mut buf = String::new();
                        dt.fmt_tracked(&mut buf);
                        Self::set_mock_attr(&mut st.borrow_mut(), id, &name, Some(buf));
                    });
                }
                AttrValue::DynamicBool(f) => {
                    let f = f.clone();
                    let name = name.clone();
                    let st = self.state.clone();
                    let _ = Effect::new_in(scope, move || {
                        Self::set_mock_bool_attr(&mut st.borrow_mut(), id, &name, f());
                    });
                }
                AttrValue::DynamicOption(f) => {
                    let f = f.clone();
                    let name = name.clone();
                    let st = self.state.clone();
                    let _ = Effect::new_in(scope, move || {
                        Self::set_mock_attr(&mut st.borrow_mut(), id, &name, f());
                    });
                }
                _ => unreachable!("mock DOM: unhandled AttrValue variant"),
            }
        }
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

    pub(super) fn click(&self, node: &MockNode) {
        let cb = {
            let mut st = self.state.borrow_mut();
            st.nodes[node.0].clicks += 1;
            st.nodes[node.0].on_click.clone()
        };
        if let Some(f) = cb {
            f();
        }
    }

    pub(super) fn render_mock(&self, node: &MockNode) -> String {
        let st = self.state.borrow();
        let data = &st.nodes[node.0];
        if data.is_text {
            return data.tag_or_text.clone();
        }
        if let Some(c) = data.tag_or_text.strip_prefix("#comment:") {
            return format!("<!--{c}-->");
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

    // Tags of the elements created in the SVG namespace, in creation order.
    pub(super) fn svg_tags(&self) -> Vec<String> {
        let st = self.state.borrow();
        st.svg_elements
            .iter()
            .map(|&id| st.nodes[id].tag_or_text.clone())
            .collect()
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

    fn insert_before_anchor(&self, anchor: &Self::Node, node: &Self::Node, ref_node: &Self::Node) {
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
            if d.is_text && d.tag_or_text.len() > prefix.len() && d.tag_or_text.starts_with(prefix)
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

    fn split_text_utf16(&self, node: &Self::Node, utf16_offset: u32) -> Option<Self::Node> {
        let (parent_id, byte_off, data_len) = {
            let st = self.state.borrow();
            let d = &st.nodes[node.0];
            if !d.is_text {
                return None;
            }
            let mut u16_seen = 0u32;
            let mut byte_off = d.tag_or_text.len();
            for (idx, ch) in d.tag_or_text.char_indices() {
                if u16_seen >= utf16_offset {
                    byte_off = idx;
                    break;
                }
                u16_seen += ch.len_utf16() as u32;
            }
            (d.parent, byte_off, d.tag_or_text.len())
        };
        if byte_off >= data_len {
            return self.next_sibling(node);
        }
        let parent_id = parent_id?;
        let rest = {
            let mut st = self.state.borrow_mut();
            let d = &mut st.nodes[node.0];
            let rest = d.tag_or_text[byte_off..].to_string();
            d.tag_or_text.truncate(byte_off);
            rest
        };
        let next_node = self.alloc_text(rest);
        let mut st = self.state.borrow_mut();
        st.nodes[next_node.0].parent = Some(parent_id);
        let ch = &mut st.nodes[parent_id].children;
        let pos = ch.iter().position(|&id| id == node.0).unwrap_or(ch.len());
        ch.insert(pos + 1, next_node.0);
        Some(next_node)
    }

    fn bind_template_click(
        &self,
        node: &Self::Node,
        _is_spa_link: bool,
        handler: Rc<dyn Fn()>,
        scope: Scope,
    ) {
        self.state.borrow_mut().nodes[node.0].on_click = Some(handler);
        let st = self.state.clone();
        let id = node.0;
        scope.on_cleanup(move || {
            st.borrow_mut().nodes[id].on_click = None;
        });
    }

    fn bind_template_class(
        &self,
        node: &Self::Node,
        cls: &'static str,
        cond: Rc<dyn Fn() -> bool>,
        scope: Scope,
    ) {
        let st = self.state.clone();
        let id = node.0;
        let _ = Effect::new_in(scope, move || {
            let active = cond();
            let mut guard = st.borrow_mut();
            let list = &mut guard.nodes[id].classes;
            if active {
                if !list.iter().any(|c| c == cls) {
                    list.push(cls.to_string());
                }
            } else {
                list.retain(|c| c != cls);
            }
        });
    }

    fn comment_data(&self, node: &Self::Node) -> Option<String> {
        self.state.borrow().nodes[node.0]
            .tag_or_text
            .strip_prefix("#comment:")
            .map(str::to_string)
    }

    fn chunk_value(&self, label: &str) -> Option<String> {
        self.state.borrow().chunk_values.get(label).cloned()
    }

    fn on_chunk(&self, label: &str, cb: Box<dyn FnOnce()>) {
        self.state
            .borrow_mut()
            .chunk_waiters
            .entry(label.to_string())
            .or_default()
            .push(cb);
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
            View::Template(_) => vec![],
            View::AsyncSuspense(s) => crate::async_region::mount_async(self, s, scope),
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
            _ => unreachable!("mock DOM: unhandled View variant"),
        }
    }
}
