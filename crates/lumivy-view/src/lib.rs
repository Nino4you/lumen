#![cfg_attr(doctest, doc = include_str!("../README.md"))]

//! The view tree: plain data describing UI, built with `view!` or builders.
//!
//! A `View` is just data. The WASM renderer (`lumivy-web`) turns it into
//! DOM nodes once and then updates only signal-bound text/attributes,
//! conditional [`show`] regions, and keyed [`for_each`]/[`keyed_list`]
//! sequences; [`render_to_string`] turns it into HTML for SSR/tests — both
//! walk the same tree, so what you test is what you ship.
//!
//! ```rust
//! use lumivy_core::signal;
//! use lumivy_view::{render_to_string, view};
//! let name = signal("Welt".to_string());
//! let v = view! { <p class="greeting">"Hallo " {name}</p> };
//! assert_eq!(render_to_string(&v), "<p class=\"greeting\">Hallo Welt</p>");
//! ```

pub mod each;
pub mod event;
pub mod html;
pub mod interpolate;

use lumivy_core::{current_scope, untrack, Computed, Resource, ResourceState, Scope, Signal};
use std::any::Any;
use std::cell::RefCell;
use std::fmt::{self, Write as _};
use std::mem::MaybeUninit;
use std::rc::Rc;

pub use each::each;
pub use event::{current_event, Event, EventHandler, EventSource};
pub use interpolate::{interpolate, TextPart};

#[doc(hidden)]
pub use lumivy_macros::__view_impl;

/// Declarative HTML-like syntax expanding directly to [`View`] trees.
#[macro_export]
macro_rules! view {
    ($($tt:tt)*) => {
        $crate::__view_impl! { @crate ($crate) $($tt)* }
    };
}

trait DynTextSource {
    fn fmt_untracked(&self, w: &mut dyn fmt::Write) -> fmt::Result;
    fn fmt_tracked(&self, buf: &mut String) -> fmt::Result;
    fn est_len(&self) -> usize;
}

/// Type-erased reactive text source used by [`View::DynamicText`].
#[derive(Clone)]
pub struct DynamicText(Rc<dyn DynTextSource>);

impl DynamicText {
    /// Format with tracked signal reads into `buf` (for WASM DOM effects).
    #[inline]
    pub fn fmt_tracked(&self, buf: &mut String) {
        let _ = self.0.fmt_tracked(buf);
    }

    /// Format with untracked signal reads into `w` (for SSR).
    #[inline]
    pub fn fmt_untracked(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        self.0.fmt_untracked(w)
    }

    #[inline]
    fn est_len(&self) -> usize {
        self.0.est_len()
    }

    /// Untracked string form (SSR/hydration bridge; bool kinds excluded by callers).
    #[doc(hidden)]
    #[inline]
    pub fn to_string_untracked(&self) -> String {
        let mut s = String::new();
        let _ = self.fmt_untracked(&mut s);
        s
    }
}

struct SignalDisplaySource<T>(Signal<T>);

impl<T: fmt::Display> DynTextSource for SignalDisplaySource<T> {
    fn fmt_untracked(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        self.0.with_untracked(|v| write!(w, "{v}"))
    }

    fn fmt_tracked(&self, buf: &mut String) -> fmt::Result {
        self.0.with(|v| write!(buf, "{v}"))
    }

    fn est_len(&self) -> usize {
        8
    }
}

struct ReactiveFnSource<F>(F);

impl<F, R> DynTextSource for ReactiveFnSource<F>
where
    F: Fn() -> R,
    R: fmt::Display,
{
    fn fmt_untracked(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        let v = untrack(&self.0);
        write!(w, "{v}")
    }

    fn fmt_tracked(&self, buf: &mut String) -> fmt::Result {
        let v = (self.0)();
        write!(buf, "{v}")
    }

    fn est_len(&self) -> usize {
        16
    }
}

// Separator is written only when both merged pieces are non-empty.
struct CountingWriter<'a> {
    inner: &'a mut dyn fmt::Write,
    count: usize,
}

impl fmt::Write for CountingWriter<'_> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.count += s.len();
        self.inner.write_str(s)
    }
}

struct BufferedWriter {
    stack: [u8; 256],
    len: usize,
    heap: Option<Vec<u8>>,
}

impl BufferedWriter {
    fn new() -> Self {
        Self {
            stack: [0; 256],
            len: 0,
            heap: None,
        }
    }

    fn flush(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        match &self.heap {
            Some(v) => w.write_str(unsafe { std::str::from_utf8_unchecked(v) }),
            None => w.write_str(unsafe { std::str::from_utf8_unchecked(&self.stack[..self.len]) }),
        }
    }
}

impl fmt::Write for BufferedWriter {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let bytes = s.as_bytes();
        if let Some(v) = &mut self.heap {
            v.extend_from_slice(bytes);
        } else if self.len + bytes.len() <= self.stack.len() {
            self.stack[self.len..self.len + bytes.len()].copy_from_slice(bytes);
        } else {
            let mut v = Vec::with_capacity((self.len + bytes.len()).max(512));
            v.extend_from_slice(&self.stack[..self.len]);
            v.extend_from_slice(bytes);
            self.heap = Some(v);
        }
        self.len += bytes.len();
        Ok(())
    }
}

fn fmt_prefixed_untracked(
    prefix: &str,
    inner: &DynamicText,
    w: &mut dyn fmt::Write,
) -> fmt::Result {
    if prefix.is_empty() {
        return inner.fmt_untracked(w);
    }
    let mut bw = BufferedWriter::new();
    inner.fmt_untracked(&mut bw)?;
    if bw.len == 0 {
        w.write_str(prefix)
    } else {
        write!(w, "{} ", prefix)?;
        bw.flush(w)
    }
}

fn fmt_prefixed_tracked(prefix: &str, inner: &DynamicText, buf: &mut String) {
    if prefix.is_empty() {
        inner.fmt_tracked(buf);
        return;
    }
    buf.push_str(prefix);
    let start = buf.len();
    inner.fmt_tracked(buf);
    if buf.len() > start {
        buf.insert(start, ' ');
    }
}

// PrefixedSource ('static, macro) vs PrefixedOwnedSource (owned, builder):
// separate types so the macro path needs no allocation for its prefix.
struct PrefixedSource(&'static str, DynamicText);

impl DynTextSource for PrefixedSource {
    fn fmt_untracked(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        fmt_prefixed_untracked(self.0, &self.1, w)
    }

    fn fmt_tracked(&self, buf: &mut String) -> fmt::Result {
        fmt_prefixed_tracked(self.0, &self.1, buf);
        Ok(())
    }

    fn est_len(&self) -> usize {
        self.0.len() + 1 + self.1.est_len()
    }
}

// Builder class merge source: owned prefix, written into the caller's buffer.
struct PrefixedOwnedSource(String, DynamicText);

impl DynTextSource for PrefixedOwnedSource {
    fn fmt_untracked(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        fmt_prefixed_untracked(&self.0, &self.1, w)
    }

    fn fmt_tracked(&self, buf: &mut String) -> fmt::Result {
        fmt_prefixed_tracked(&self.0, &self.1, buf);
        Ok(())
    }

    fn est_len(&self) -> usize {
        self.0.len() + 1 + self.1.est_len()
    }
}

struct SuffixedSource(DynamicText, String);

impl DynTextSource for SuffixedSource {
    fn fmt_untracked(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        let count = {
            let mut cw = CountingWriter { inner: w, count: 0 };
            self.0.fmt_untracked(&mut cw)?;
            cw.count
        };
        if self.1.is_empty() {
            Ok(())
        } else if count > 0 {
            write!(w, " {}", self.1)
        } else {
            w.write_str(&self.1)
        }
    }

    fn fmt_tracked(&self, buf: &mut String) -> fmt::Result {
        let start = buf.len();
        self.0.fmt_tracked(buf);
        if !self.1.is_empty() {
            if buf.len() > start {
                buf.push(' ');
            }
            buf.push_str(&self.1);
        }
        Ok(())
    }

    fn est_len(&self) -> usize {
        self.0.est_len() + 1 + self.1.len()
    }
}

struct ConcatSource(DynamicText, DynamicText);

impl DynTextSource for ConcatSource {
    fn fmt_untracked(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        let count = {
            let mut cw = CountingWriter { inner: w, count: 0 };
            self.0.fmt_untracked(&mut cw)?;
            cw.count
        };
        if count == 0 {
            return self.1.fmt_untracked(w);
        }
        let mut bw = BufferedWriter::new();
        self.1.fmt_untracked(&mut bw)?;
        if bw.len > 0 {
            w.write_char(' ')?;
            bw.flush(w)
        } else {
            Ok(())
        }
    }

    fn fmt_tracked(&self, buf: &mut String) -> fmt::Result {
        let start = buf.len();
        self.0.fmt_tracked(buf);
        let mid = buf.len();
        self.1.fmt_tracked(buf);
        if mid > start && buf.len() > mid {
            buf.insert(mid, ' ');
        }
        Ok(())
    }

    fn est_len(&self) -> usize {
        self.0.est_len() + 1 + self.1.est_len()
    }
}

/// Bind a `Signal<String>` as a reactive text node (alias for [`View::Dynamic`]).
#[inline]
pub fn bound_text(signal: Signal<String>) -> View {
    View::Dynamic(signal)
}

/// Bind any `Signal<T: Display + 'static>` as a reactive text node without intermediate `String` mirrors.
#[inline]
pub fn dyn_text<T: fmt::Display + 'static>(signal: Signal<T>) -> View {
    View::DynamicText(DynamicText(Rc::new(SignalDisplaySource(signal))))
}

/// Bind a `Computed<T: Display>` directly as a reactive text node.
#[inline]
pub fn dyn_computed<T: fmt::Display + Clone + PartialEq + 'static>(computed: Computed<T>) -> View {
    dyn_text(computed.as_signal())
}

/// Bind a reactive closure returning any `Display` value as a single text node.
#[inline]
pub fn reactive<F, R>(f: F) -> View
where
    F: Fn() -> R + 'static,
    R: fmt::Display,
{
    View::DynamicText(DynamicText(Rc::new(ReactiveFnSource(f))))
}

/// Stable identity key for [`for_each`] and [`keyed_list`].
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Key {
    U64(u64),
    Str(String),
}

impl From<u64> for Key {
    #[inline]
    fn from(v: u64) -> Self {
        Self::U64(v)
    }
}
impl From<usize> for Key {
    #[inline]
    fn from(v: usize) -> Self {
        Self::U64(v as u64)
    }
}
impl From<i64> for Key {
    #[inline]
    fn from(v: i64) -> Self {
        Self::U64(v as u64)
    }
}
impl From<u32> for Key {
    #[inline]
    fn from(v: u32) -> Self {
        Self::U64(v as u64)
    }
}
impl From<String> for Key {
    #[inline]
    fn from(s: String) -> Self {
        Self::Str(s)
    }
}
impl From<&str> for Key {
    #[inline]
    fn from(s: &str) -> Self {
        Self::Str(s.to_string())
    }
}

#[inline]
fn with_owner<R>(owner: Option<Scope>, f: impl FnOnce() -> R) -> R {
    if current_scope().is_none() {
        if let Some(sc) = owner.filter(|s| !s.is_disposed()) {
            return sc.run(f);
        }
    }
    f()
}

struct ShowInner {
    owner: Option<Scope>,
    cond: Box<dyn Fn() -> bool>,
    when_true: Box<dyn Fn() -> View>,
    when_false: Option<Box<dyn Fn() -> View>>,
}

/// Reactive conditional view created by [`show`] or [`show_or`].
#[derive(Clone)]
pub struct ShowView {
    inner: Rc<ShowInner>,
}

impl ShowView {
    /// Evaluate condition with tracking (for live DOM updates).
    #[inline]
    pub fn eval_cond_tracked(&self) -> bool {
        (self.inner.cond)()
    }

    /// Evaluate condition without subscribing (for SSR).
    #[inline]
    pub fn eval_cond_untracked(&self) -> bool {
        untrack(&self.inner.cond)
    }

    /// Build the selected branch's `View`.
    #[inline]
    pub fn build_branch(&self, branch: bool) -> View {
        with_owner(self.inner.owner, || {
            if branch {
                (self.inner.when_true)()
            } else if let Some(ref f) = self.inner.when_false {
                f()
            } else {
                View::Empty
            }
        })
    }
}

/// Reactive conditional: mounts `render()` when `cond()` becomes true and
/// disposes its subtree scope when `cond()` becomes false.
pub fn show(cond: impl Fn() -> bool + 'static, render: impl Fn() -> View + 'static) -> View {
    View::Show(ShowView {
        inner: Rc::new(ShowInner {
            owner: current_scope(),
            cond: Box::new(cond),
            when_true: Box::new(render),
            when_false: None,
        }),
    })
}

/// Like [`show`], with an `else` branch.
pub fn show_or(
    cond: impl Fn() -> bool + 'static,
    when_true: impl Fn() -> View + 'static,
    when_false: impl Fn() -> View + 'static,
) -> View {
    View::Show(ShowView {
        inner: Rc::new(ShowInner {
            owner: current_scope(),
            cond: Box::new(cond),
            when_true: Box::new(when_true),
            when_false: Some(Box::new(when_false)),
        }),
    })
}

pub type KeyedRowBuilder = Box<dyn FnOnce() -> View>;

trait KeyedListSource {
    fn snapshot_tracked(&self) -> Vec<(Key, KeyedRowBuilder)>;
    fn keys_tracked(&self, out: &mut Vec<Key>);
    fn build_row_at(&self, index: usize) -> View;
    fn for_each_ssr(&self, f: &mut dyn FnMut(View));
    fn len_untracked(&self) -> usize;
}

/// Type-erased reactive keyed list created by [`for_each`] or [`keyed_list`].
#[derive(Clone)]
pub struct KeyedListView(Rc<dyn KeyedListSource>);

impl KeyedListView {
    /// Tracked snapshot of `(key, lazy_row_builder)` pairs for DOM reconciliation.
    pub fn snapshot_tracked(&self) -> Vec<(Key, KeyedRowBuilder)> {
        self.0.snapshot_tracked()
    }

    /// Tracked scan filling `out` with the list's keys in order without
    /// cloning items or boxing row builders.
    pub fn keys_tracked(&self, out: &mut Vec<Key>) {
        self.0.keys_tracked(out);
    }

    /// Build the row `View` at `index` (read untracked from backing list).
    pub fn build_row_at(&self, index: usize) -> View {
        self.0.build_row_at(index)
    }

    /// Untracked iteration of rendered row views for SSR.
    pub fn for_each_ssr(&self, f: &mut dyn FnMut(View)) {
        self.0.for_each_ssr(f);
    }

    #[inline]
    fn len_untracked(&self) -> usize {
        self.0.len_untracked()
    }
}

struct ForEachSource<T, K, KF, RF> {
    owner: Option<Scope>,
    items: Signal<Vec<T>>,
    key: KF,
    render: Rc<RF>,
    _phantom: std::marker::PhantomData<K>,
}

impl<T, K, KF, RF> KeyedListSource for ForEachSource<T, K, KF, RF>
where
    T: Clone + 'static,
    K: Into<Key> + 'static,
    KF: Fn(&T) -> K + 'static,
    RF: Fn(T) -> View + 'static,
{
    fn snapshot_tracked(&self) -> Vec<(Key, KeyedRowBuilder)> {
        self.items.with(|vec| {
            vec.iter()
                .map(|item| {
                    let k = untrack(|| (self.key)(item).into());
                    let item = item.clone();
                    let r = self.render.clone();
                    (k, Box::new(move || r(item)) as KeyedRowBuilder)
                })
                .collect()
        })
    }

    fn keys_tracked(&self, out: &mut Vec<Key>) {
        out.clear();
        self.items.with(|vec| {
            out.reserve(vec.len());
            untrack(|| {
                for item in vec {
                    out.push((self.key)(item).into());
                }
            });
        });
    }

    fn build_row_at(&self, index: usize) -> View {
        let item = self.items.with_untracked(|vec| vec[index].clone());
        (self.render)(item)
    }

    fn for_each_ssr(&self, f: &mut dyn FnMut(View)) {
        with_owner(self.owner, || {
            self.items.with_untracked(|vec| {
                for item in vec {
                    f(untrack(|| (self.render)(item.clone())));
                }
            });
        });
    }

    fn len_untracked(&self) -> usize {
        self.items.with_untracked(Vec::len)
    }
}

/// Reactive keyed list over `Signal<Vec<T>>`. Only newly added keys invoke
/// `render`; removed keys dispose their subtree scope; reorders move DOM nodes.
pub fn for_each<T: Clone + 'static, K: Into<Key> + 'static>(
    items: Signal<Vec<T>>,
    key: impl Fn(&T) -> K + 'static,
    render: impl Fn(T) -> View + 'static,
) -> View {
    View::KeyedList(KeyedListView(Rc::new(ForEachSource {
        owner: current_scope(),
        items,
        key,
        render: Rc::new(render),
        _phantom: std::marker::PhantomData,
    })))
}

struct KeyedSignalListSource<T, K, KF, RF> {
    owner: Option<Scope>,
    source: Signal<Vec<Signal<T>>>,
    key: KF,
    row: Rc<RF>,
    _phantom: std::marker::PhantomData<K>,
}

impl<T, K, KF, RF> KeyedListSource for KeyedSignalListSource<T, K, KF, RF>
where
    T: 'static,
    K: Into<Key> + 'static,
    KF: Fn(&T) -> K + 'static,
    RF: Fn(Signal<T>) -> View + 'static,
{
    fn snapshot_tracked(&self) -> Vec<(Key, KeyedRowBuilder)> {
        self.source.with(|vec| {
            vec.iter()
                .map(|&row_sig| {
                    let k = row_sig.with_untracked(|t| untrack(|| (self.key)(t).into()));
                    let r = self.row.clone();
                    (k, Box::new(move || r(row_sig)) as KeyedRowBuilder)
                })
                .collect()
        })
    }

    fn keys_tracked(&self, out: &mut Vec<Key>) {
        out.clear();
        self.source.with(|vec| {
            out.reserve(vec.len());
            untrack(|| {
                for &row_sig in vec {
                    out.push(row_sig.with_untracked(|t| (self.key)(t).into()));
                }
            });
        });
    }

    fn build_row_at(&self, index: usize) -> View {
        let row_sig = self.source.with_untracked(|vec| vec[index]);
        (self.row)(row_sig)
    }

    fn for_each_ssr(&self, f: &mut dyn FnMut(View)) {
        with_owner(self.owner, || {
            self.source.with_untracked(|vec| {
                for &row_sig in vec {
                    f(untrack(|| (self.row)(row_sig)));
                }
            });
        });
    }

    fn len_untracked(&self) -> usize {
        self.source.with_untracked(Vec::len)
    }
}

/// Reactive keyed list over `Signal<Vec<Signal<T>>>` (signal-per-row pattern):
/// mutating a row's inner fields updates only that row's bindings without
/// re-running the list reconciler.
pub fn keyed_list<T: 'static, K: Into<Key> + 'static>(
    source: Signal<Vec<Signal<T>>>,
    key: impl Fn(&T) -> K + 'static,
    row: impl Fn(Signal<T>) -> View + 'static,
) -> View {
    View::KeyedList(KeyedListView(Rc::new(KeyedSignalListSource {
        owner: current_scope(),
        source,
        key,
        row: Rc::new(row),
        _phantom: std::marker::PhantomData,
    })))
}

/// Reactive arbitrary view switcher created by [`dyn_view`] or used by
/// [`router_view`](https://docs.rs/lumivy-router) / [`error_boundary_reactive`].
#[derive(Clone)]
pub struct DynamicView {
    owner: Option<Scope>,
    f: Rc<dyn Fn() -> View>,
}

impl DynamicView {
    /// Evaluate view closure with tracking (for live DOM updates).
    #[inline]
    pub fn build(&self) -> View {
        with_owner(self.owner, &*self.f)
    }

    /// Evaluate view closure without subscribing (for SSR).
    #[inline]
    pub fn build_untracked(&self) -> View {
        with_owner(self.owner, || untrack(&*self.f))
    }
}

/// Mount a dynamically computed [`View`] whose subtree is replaced and whose
/// [`Scope`] is disposed whenever read signals change.
pub fn dyn_view(f: impl Fn() -> View + 'static) -> View {
    View::DynamicView(DynamicView {
        owner: current_scope(),
        f: Rc::new(f),
    })
}

/// Mount `child` into an external DOM target matching CSS selector `target`
/// (e.g. `"#modal-root"` or `"body"`). On SSR renders `child` inline.
pub fn portal(target: impl Into<String>, child: View) -> View {
    View::Portal {
        target: target.into(),
        child: Box::new(child),
    }
}

/// Suspense boundary over a loading flag: renders `fallback` while `is_loading()`
/// is true, and `content` otherwise.
pub fn suspense(
    is_loading: impl Fn() -> bool + 'static,
    fallback: impl Fn() -> View + 'static,
    content: impl Fn() -> View + 'static,
) -> View {
    show_or(is_loading, fallback, content)
}

/// Suspense boundary driven directly by a [`Resource`].
pub fn suspense_resource<T: Clone + 'static, E: Clone + 'static>(
    res: Resource<T, E>,
    fallback: impl Fn() -> View + 'static,
    on_error: impl Fn(E) -> View + 'static,
    content: impl Fn(T) -> View + 'static,
) -> View {
    dyn_view(move || match res.state() {
        ResourceState::Loading => fallback(),
        ResourceState::Error(e) => on_error(e),
        ResourceState::Ready(v) => content(v),
    })
}

/// Render `res` or pass the formatted error string to `fallback`.
pub fn try_view<E: fmt::Display>(
    res: Result<View, E>,
    fallback: impl FnOnce(String) -> View,
) -> View {
    match res {
        Ok(v) => v,
        Err(e) => fallback(e.to_string()),
    }
}

/// Error boundary catching panics inside `render` on unwinding targets (native/SSR).
/// On `wasm32` (often compiled with `panic = "abort"`), consider [`try_view`] or
/// [`error_boundary_reactive`] for recoverable `Result`-based error handling.
pub fn error_boundary(
    render: impl FnOnce() -> View,
    fallback: impl FnOnce(String) -> View,
) -> View {
    #[cfg(not(target_arch = "wasm32"))]
    {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(render)) {
            Ok(v) => v,
            Err(payload) => {
                let msg = if let Some(s) = payload.downcast_ref::<&str>() {
                    (*s).to_string()
                } else if let Some(s) = payload.downcast_ref::<String>() {
                    s.clone()
                } else {
                    "unexpected error in error_boundary".to_string()
                };
                fallback(msg)
            }
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = fallback;
        render()
    }
}

/// Reactive error boundary over a `Result`-returning view closure (works on both SSR and WASM).
pub fn error_boundary_reactive(
    render: impl Fn() -> Result<View, String> + 'static,
    fallback: impl Fn(String) -> View + 'static,
) -> View {
    dyn_view(move || match render() {
        Ok(v) => v,
        Err(e) => fallback(e),
    })
}

/// Reference handle attached to a rendered DOM element via `node_ref` / `view! { <input ref={r} /> }`.
#[derive(Clone, Default)]
pub struct NodeRef(Rc<RefCell<Option<Rc<dyn Any>>>>);

impl NodeRef {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_loaded(&self) -> bool {
        self.0.borrow().is_some()
    }

    #[doc(hidden)]
    pub fn set_raw(&self, val: Rc<dyn Any>) {
        *self.0.borrow_mut() = Some(val);
    }

    #[doc(hidden)]
    pub fn get_raw(&self) -> Option<Rc<dyn Any>> {
        self.0.borrow().as_ref().map(Rc::clone)
    }

    pub fn clear(&self) {
        *self.0.borrow_mut() = None;
    }
}

/// An attribute value: fixed, or bound to a signal (renderer updates
/// just this attribute when the signal changes).
#[derive(Clone)]
pub enum AttrValue {
    Static(String),
    /// Static string literal without heap allocation at view construction.
    StaticStr(&'static str),
    Bound(Signal<String>),
    /// Boolean attribute (e.g. `disabled`, `checked`, `hidden`, `open`)
    /// bound to a signal.
    ///
    /// Semantics — HTML boolean attributes are presence-based, so the
    /// value is never rendered as `"true"`/`"false"` (`disabled="false"`
    /// still disables):
    ///
    /// - SSR ([`render_to_string`]/[`render_to_writer`]): `true` renders
    ///   the bare attribute name with a leading space and no value
    ///   (` disabled`); `false` omits the attribute entirely.
    /// - DOM renderer (`lumivy-web`, the later consumer): mirror this —
    ///   `true` means `set_attribute(name, "")`, `false` means
    ///   `remove_attribute(name)`, as one effect per binding. Never
    ///   `set_attribute(name, "false")`.
    BoundBool(Signal<bool>),
    /// Reactive text value: closure, `Signal<T: Display>`, `Computed<T: Display>`.
    Dynamic(DynamicText),
    /// Reactive presence from a closure; renders like `BoundBool`.
    DynamicBool(Rc<dyn Fn() -> bool>),
    /// Static presence: `true` renders the bare name, `false` omits the attribute.
    StaticBool(bool),
}

impl AttrValue {
    /// Untracked text form shared by SSR and hydration; `None` for bool kinds.
    #[doc(hidden)]
    #[inline]
    pub fn text_untracked(&self) -> Option<String> {
        match self {
            AttrValue::Static(s) => Some(s.clone()),
            AttrValue::StaticStr(s) => Some((*s).to_string()),
            AttrValue::Bound(sig) => Some(sig.with_untracked(|s| s.clone())),
            AttrValue::Dynamic(dt) => Some(dt.to_string_untracked()),
            AttrValue::BoundBool(_) | AttrValue::DynamicBool(_) | AttrValue::StaticBool(_) => None,
        }
    }
}

impl From<&str> for AttrValue {
    fn from(s: &str) -> Self {
        Self::Static(s.to_string())
    }
}
impl From<String> for AttrValue {
    fn from(s: String) -> Self {
        Self::Static(s)
    }
}
impl From<&String> for AttrValue {
    fn from(s: &String) -> Self {
        Self::Static(s.clone())
    }
}
impl From<Signal<String>> for AttrValue {
    fn from(s: Signal<String>) -> Self {
        Self::Bound(s)
    }
}
impl From<Signal<bool>> for AttrValue {
    fn from(s: Signal<bool>) -> Self {
        Self::BoundBool(s)
    }
}
impl From<Computed<String>> for AttrValue {
    fn from(c: Computed<String>) -> Self {
        Self::Bound(c.as_signal())
    }
}
impl From<Computed<bool>> for AttrValue {
    fn from(c: Computed<bool>) -> Self {
        Self::BoundBool(c.as_signal())
    }
}
impl From<bool> for AttrValue {
    fn from(v: bool) -> Self {
        Self::StaticBool(v)
    }
}
impl<A: Into<AttrValue>> From<Option<A>> for AttrValue {
    fn from(opt: Option<A>) -> Self {
        match opt {
            Some(v) => v.into(),
            None => Self::StaticBool(false),
        }
    }
}

/// Return types a reactive attribute closure may have.
/// Implemented for `String`, `&'static str`, `char`, all integer and float
/// primitives (text value) and `bool` (presence).
/// Opt a `Display` type in with `impl AttrOutput for MyType {}`.
pub trait AttrOutput: fmt::Display + Sized + 'static {
    #[doc(hidden)]
    fn __lumivy_attr<F: Fn() -> Self + 'static>(f: F) -> AttrValue {
        AttrValue::Dynamic(DynamicText(Rc::new(ReactiveFnSource(f))))
    }
}

impl AttrOutput for String {}
impl AttrOutput for &'static str {}

impl AttrOutput for bool {
    fn __lumivy_attr<F: Fn() -> Self + 'static>(f: F) -> AttrValue {
        AttrValue::DynamicBool(Rc::new(f))
    }
}

impl<F, R> From<F> for AttrValue
where
    F: Fn() -> R + 'static,
    R: AttrOutput,
{
    fn from(f: F) -> Self {
        R::__lumivy_attr(f)
    }
}

/// A DOM element description, before rendering.
pub struct Element {
    pub tag: String,
    pub attrs: Vec<(String, AttrValue)>,
    pub dyn_classes: Vec<(String, Rc<dyn Fn() -> bool>)>,
    pub dyn_styles: Vec<(String, Rc<dyn Fn() -> String>)>,
    pub children: Vec<View>,
    pub node_ref: Option<NodeRef>,
    pub on_mount: Option<Rc<dyn Fn()>>,
    pub on_click: Option<Rc<dyn Fn()>>,
    pub on_input: Option<Rc<dyn Fn(String)>>,
    pub on_submit: Option<Rc<dyn Fn()>>,
    pub on_change: Option<Rc<dyn Fn(String)>>,
    pub on_keydown: Option<Rc<dyn Fn(String)>>,
    pub on_blur: Option<Rc<dyn Fn()>>,
    pub on_focus: Option<Rc<dyn Fn()>>,
    /// Other DOM events (`on:<name>`): event type and handler.
    pub events: Vec<(&'static str, EventHandler)>,
}

/// The whole view tree.
#[allow(clippy::large_enum_variant)]
pub enum View {
    Element(Element),
    /// Fixed text.
    Text(String),
    /// Fixed static string literal without heap allocation at view construction.
    StaticText(&'static str),
    /// Text bound to a `Signal<String>` — the renderer creates ONE text node
    /// and an effect that rewrites its value. No re-render of siblings.
    Dynamic(Signal<String>),
    /// Type-erased reactive text (`Signal<T: Display>`, `Computed<T>`, or closure).
    DynamicText(DynamicText),
    /// Reactive subtree replacement (`dyn_view`).
    DynamicView(DynamicView),
    /// Reactive conditional subtree (`show` / `show_or`).
    Show(ShowView),
    /// Reactive keyed list (`for_each` / `keyed_list`).
    KeyedList(KeyedListView),
    /// Portal mounting its child subtree into an external CSS-selector target.
    Portal {
        target: String,
        child: Box<View>,
    },
    Fragment(Vec<View>),
    Empty,
}

impl From<&str> for View {
    fn from(s: &str) -> Self {
        View::Text(s.to_string())
    }
}
impl From<String> for View {
    fn from(s: String) -> Self {
        View::Text(s)
    }
}
impl From<Signal<String>> for View {
    fn from(s: Signal<String>) -> Self {
        View::Dynamic(s)
    }
}
impl From<Computed<String>> for View {
    fn from(c: Computed<String>) -> Self {
        View::Dynamic(c.as_signal())
    }
}
impl From<ElementBuilder> for View {
    fn from(b: ElementBuilder) -> Self {
        b.build()
    }
}
impl From<Option<View>> for View {
    fn from(opt: Option<View>) -> Self {
        opt.unwrap_or(View::Empty)
    }
}
impl From<Vec<View>> for View {
    fn from(children: Vec<View>) -> Self {
        View::Fragment(children)
    }
}

macro_rules! impl_primitive_signal_views {
    ($($t:ty),* $(,)?) => {
        $(
            impl From<Signal<$t>> for View {
                #[inline]
                fn from(s: Signal<$t>) -> Self {
                    dyn_text(s)
                }
            }
            impl From<Computed<$t>> for View {
                #[inline]
                fn from(c: Computed<$t>) -> Self {
                    dyn_computed(c)
                }
            }
        )*
    };
}

impl_primitive_signal_views!(i32, i64, u32, u64, usize, isize, f32, f64, bool);

macro_rules! impl_static_numeric_views {
    ($($t:ty),* $(,)?) => {
        $(
            impl From<$t> for View {
                #[inline]
                fn from(v: $t) -> Self {
                    View::Text(v.to_string())
                }
            }
        )*
    };
}

impl_static_numeric_views!(
    char, i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize, f32, f64
);

macro_rules! impl_primitive_attr_values {
    ($($t:ty),* $(,)?) => {
        $(
            impl AttrOutput for $t {}
            impl From<$t> for AttrValue {
                #[inline]
                fn from(v: $t) -> Self {
                    Self::Static(v.to_string())
                }
            }
            impl From<Signal<$t>> for AttrValue {
                #[inline]
                fn from(s: Signal<$t>) -> Self {
                    Self::Dynamic(DynamicText(Rc::new(SignalDisplaySource(s))))
                }
            }
            impl From<Computed<$t>> for AttrValue {
                #[inline]
                fn from(c: Computed<$t>) -> Self {
                    Self::Dynamic(DynamicText(Rc::new(SignalDisplaySource(c.as_signal()))))
                }
            }
        )*
    };
}

impl_primitive_attr_values!(
    char, i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize, f32, f64
);

impl From<Signal<&'static str>> for AttrValue {
    #[inline]
    fn from(s: Signal<&'static str>) -> Self {
        Self::Dynamic(DynamicText(Rc::new(SignalDisplaySource(s))))
    }
}
impl From<Computed<&'static str>> for AttrValue {
    #[inline]
    fn from(c: Computed<&'static str>) -> Self {
        Self::Dynamic(DynamicText(Rc::new(SignalDisplaySource(c.as_signal()))))
    }
}

// Merge two class values into one attribute (builder only, at build time).
fn class_static_piece(v: &AttrValue) -> Option<&str> {
    match v {
        AttrValue::Static(s) => Some(s),
        AttrValue::StaticStr(s) => Some(s),
        _ => None,
    }
}

fn is_bool_class(v: &AttrValue) -> bool {
    matches!(
        v,
        AttrValue::BoundBool(_) | AttrValue::DynamicBool(_) | AttrValue::StaticBool(_)
    )
}

fn class_as_dynamic(v: AttrValue) -> Option<DynamicText> {
    match v {
        AttrValue::Bound(sig) => Some(DynamicText(Rc::new(SignalDisplaySource(sig)))),
        AttrValue::Dynamic(dt) => Some(dt),
        _ => None,
    }
}

fn merge_class_attr(old: AttrValue, new: AttrValue) -> AttrValue {
    // Bool class values contribute no class text (as in merge_class).
    if is_bool_class(&old) && is_bool_class(&new) {
        return AttrValue::StaticBool(false);
    }
    if is_bool_class(&old) {
        return new;
    }
    if is_bool_class(&new) {
        return old;
    }
    if let (Some(o), Some(n)) = (class_static_piece(&old), class_static_piece(&new)) {
        if o.is_empty() {
            return new;
        }
        if n.is_empty() {
            return old;
        }
        return AttrValue::Static(format!("{o} {n}"));
    }
    if let Some(o) = class_static_piece(&old) {
        if o.is_empty() {
            return new;
        }
        let o = o.to_string();
        return match class_as_dynamic(new) {
            Some(dt) => AttrValue::Dynamic(DynamicText(Rc::new(PrefixedOwnedSource(o, dt)))),
            None => AttrValue::Static(o),
        };
    }
    if let Some(n) = class_static_piece(&new) {
        if n.is_empty() {
            return old;
        }
        let n = n.to_string();
        return match class_as_dynamic(old) {
            Some(dt) => AttrValue::Dynamic(DynamicText(Rc::new(SuffixedSource(dt, n)))),
            None => AttrValue::Static(n),
        };
    }
    match (class_as_dynamic(old), class_as_dynamic(new)) {
        (Some(o), Some(n)) => AttrValue::Dynamic(DynamicText(Rc::new(ConcatSource(o, n)))),
        (Some(dt), None) | (None, Some(dt)) => AttrValue::Dynamic(dt),
        (None, None) => AttrValue::StaticBool(false),
    }
}

#[doc(hidden)]
pub struct __AttrWrap<T>(pub std::cell::Cell<Option<T>>);

#[doc(hidden)]
pub struct __ViewWrap<T>(pub std::cell::Cell<Option<T>>);

#[doc(hidden)]
pub struct __CondWrap<T>(pub std::cell::Cell<Option<T>>);

#[doc(hidden)]
pub struct __StyleWrap<T>(pub std::cell::Cell<Option<T>>);

#[doc(hidden)]
pub mod __view_convert {
    use super::{
        __AttrWrap, __CondWrap, __StyleWrap, __ViewWrap, dyn_computed, dyn_text, reactive,
        AttrValue, Computed, DynamicText, PrefixedSource, ReactiveFnSource, Signal,
        SignalDisplaySource, View,
    };
    use std::fmt;
    use std::rc::Rc;

    pub trait IntoViewKind {
        fn __lumivy_into_view(&self) -> View;
    }
    impl<T: Into<View>> IntoViewKind for &&&__ViewWrap<T> {
        #[inline]
        fn __lumivy_into_view(&self) -> View {
            self.0.take().expect("view! expr taken once").into()
        }
    }

    pub trait SignalDisplayKind {
        fn __lumivy_into_view(&self) -> View;
    }
    impl<T: fmt::Display + 'static> SignalDisplayKind for &&__ViewWrap<Signal<T>> {
        #[inline]
        fn __lumivy_into_view(&self) -> View {
            dyn_text(self.0.take().expect("view! expr taken once"))
        }
    }

    pub trait ComputedDisplayKind {
        fn __lumivy_into_view(&self) -> View;
    }
    impl<T: fmt::Display + Clone + PartialEq + 'static> ComputedDisplayKind
        for &__ViewWrap<Computed<T>>
    {
        #[inline]
        fn __lumivy_into_view(&self) -> View {
            dyn_computed(self.0.take().expect("view! expr taken once"))
        }
    }

    pub trait FnDisplayKind {
        fn __lumivy_into_view(&self) -> View;
    }
    impl<F, R> FnDisplayKind for __ViewWrap<F>
    where
        F: Fn() -> R + 'static,
        R: fmt::Display,
    {
        #[inline]
        fn __lumivy_into_view(&self) -> View {
            reactive(self.0.take().expect("view! expr taken once"))
        }
    }

    pub trait IntoAttrKind {
        fn __lumivy_into_attr(&self) -> AttrValue;
    }
    impl<T: Into<AttrValue>> IntoAttrKind for &&&__AttrWrap<T> {
        #[inline]
        fn __lumivy_into_attr(&self) -> AttrValue {
            self.0.take().expect("view! expr taken once").into()
        }
    }

    pub trait SignalDisplayAttrKind {
        fn __lumivy_into_attr(&self) -> AttrValue;
    }
    impl<T: fmt::Display + 'static> SignalDisplayAttrKind for &&__AttrWrap<Signal<T>> {
        #[inline]
        fn __lumivy_into_attr(&self) -> AttrValue {
            let s = self.0.take().expect("view! expr taken once");
            AttrValue::Dynamic(DynamicText(Rc::new(SignalDisplaySource(s))))
        }
    }

    pub trait ComputedDisplayAttrKind {
        fn __lumivy_into_attr(&self) -> AttrValue;
    }
    impl<T: fmt::Display + Clone + PartialEq + 'static> ComputedDisplayAttrKind
        for &__AttrWrap<Computed<T>>
    {
        #[inline]
        fn __lumivy_into_attr(&self) -> AttrValue {
            let c = self.0.take().expect("view! expr taken once");
            AttrValue::Dynamic(DynamicText(Rc::new(SignalDisplaySource(c.as_signal()))))
        }
    }

    pub trait FnDisplayAttrKind {
        fn __lumivy_into_attr(&self) -> AttrValue;
    }
    impl<F, R> FnDisplayAttrKind for __AttrWrap<F>
    where
        F: Fn() -> R + 'static,
        R: fmt::Display,
    {
        #[inline]
        fn __lumivy_into_attr(&self) -> AttrValue {
            let f = self.0.take().expect("view! expr taken once");
            AttrValue::Dynamic(DynamicText(Rc::new(ReactiveFnSource(f))))
        }
    }

    // `class={..}` tiers. The macro emits one extra `&` for class
    // expressions, freeing the closest autoref slot for the bool catcher:
    // a bool carries no class text, so `class={..}` with a bool value is a
    // compile error (toggle one class with `class:name={cond}` instead).
    // The catcher's method requires this hint trait, which is implemented
    // for nothing, so the failure names it at the user expression and does
    // not fall through to the text tiers below.
    #[doc(hidden)]
    pub trait __ClassExprMustProduceTextUseClassNameCondToToggle {}

    #[doc(hidden)]
    pub trait __BoolClassValue {}
    impl __BoolClassValue for bool {}
    impl __BoolClassValue for Signal<bool> {}
    impl __BoolClassValue for Computed<bool> {}
    impl<F> __BoolClassValue for F where F: Fn() -> bool + 'static {}
    impl<A: __BoolClassValue> __BoolClassValue for Option<A> {}

    pub trait BoolClassExprKind {
        fn __lumivy_into_class_attr(&self) -> AttrValue
        where
            Self: __ClassExprMustProduceTextUseClassNameCondToToggle;
    }
    impl<T: __BoolClassValue> BoolClassExprKind for &&&&__AttrWrap<T> {
        fn __lumivy_into_class_attr(&self) -> AttrValue
        where
            Self: __ClassExprMustProduceTextUseClassNameCondToToggle,
        {
            unreachable!("bool-valued `class={{..}}` is rejected at compile time")
        }
    }

    pub trait IntoClassAttrKind {
        fn __lumivy_into_class_attr(&self) -> AttrValue;
    }
    impl<T: Into<AttrValue>> IntoClassAttrKind for &&&__AttrWrap<T> {
        #[inline]
        fn __lumivy_into_class_attr(&self) -> AttrValue {
            self.0.take().expect("view! expr taken once").into()
        }
    }

    pub trait SignalDisplayClassAttrKind {
        fn __lumivy_into_class_attr(&self) -> AttrValue;
    }
    impl<T: fmt::Display + 'static> SignalDisplayClassAttrKind for &&__AttrWrap<Signal<T>> {
        #[inline]
        fn __lumivy_into_class_attr(&self) -> AttrValue {
            let s = self.0.take().expect("view! expr taken once");
            AttrValue::Dynamic(DynamicText(Rc::new(SignalDisplaySource(s))))
        }
    }

    pub trait ComputedDisplayClassAttrKind {
        fn __lumivy_into_class_attr(&self) -> AttrValue;
    }
    impl<T: fmt::Display + Clone + PartialEq + 'static> ComputedDisplayClassAttrKind
        for &__AttrWrap<Computed<T>>
    {
        #[inline]
        fn __lumivy_into_class_attr(&self) -> AttrValue {
            let c = self.0.take().expect("view! expr taken once");
            AttrValue::Dynamic(DynamicText(Rc::new(SignalDisplaySource(c.as_signal()))))
        }
    }

    pub trait FnDisplayClassAttrKind {
        fn __lumivy_into_class_attr(&self) -> AttrValue;
    }
    impl<F, R> FnDisplayClassAttrKind for __AttrWrap<F>
    where
        F: Fn() -> R + 'static,
        R: fmt::Display,
    {
        #[inline]
        fn __lumivy_into_class_attr(&self) -> AttrValue {
            let f = self.0.take().expect("view! expr taken once");
            AttrValue::Dynamic(DynamicText(Rc::new(ReactiveFnSource(f))))
        }
    }

    pub fn merge_class(prefix: &'static str, v: AttrValue) -> AttrValue {
        match v {
            AttrValue::Static(s) if prefix.is_empty() => AttrValue::Static(s),
            AttrValue::Static(s) if s.is_empty() => AttrValue::StaticStr(prefix),
            AttrValue::Static(s) => AttrValue::Static(format!("{prefix} {s}")),
            AttrValue::StaticStr(s) if prefix.is_empty() => AttrValue::StaticStr(s),
            AttrValue::StaticStr("") => AttrValue::StaticStr(prefix),
            AttrValue::StaticStr(s) => AttrValue::Static(format!("{prefix} {s}")),
            AttrValue::Bound(sig) => AttrValue::Dynamic(DynamicText(Rc::new(PrefixedSource(
                prefix,
                DynamicText(Rc::new(SignalDisplaySource(sig))),
            )))),
            AttrValue::Dynamic(dt) => {
                AttrValue::Dynamic(DynamicText(Rc::new(PrefixedSource(prefix, dt))))
            }
            AttrValue::BoundBool(_) | AttrValue::DynamicBool(_) | AttrValue::StaticBool(_) => {
                AttrValue::StaticStr(prefix)
            }
        }
    }

    pub trait BoolCondKind {
        fn __lumivy_into_cond(&self) -> Rc<dyn Fn() -> bool>;
    }
    impl BoolCondKind for &&&__CondWrap<bool> {
        #[inline]
        fn __lumivy_into_cond(&self) -> Rc<dyn Fn() -> bool> {
            let v = self.0.take().expect("class cond taken once");
            Rc::new(move || v)
        }
    }

    pub trait SignalBoolCondKind {
        fn __lumivy_into_cond(&self) -> Rc<dyn Fn() -> bool>;
    }
    impl SignalBoolCondKind for &&__CondWrap<Signal<bool>> {
        #[inline]
        fn __lumivy_into_cond(&self) -> Rc<dyn Fn() -> bool> {
            let s = self.0.take().expect("class cond taken once");
            Rc::new(move || s.get())
        }
    }

    pub trait ComputedBoolCondKind {
        fn __lumivy_into_cond(&self) -> Rc<dyn Fn() -> bool>;
    }
    impl ComputedBoolCondKind for &__CondWrap<Computed<bool>> {
        #[inline]
        fn __lumivy_into_cond(&self) -> Rc<dyn Fn() -> bool> {
            let c = self.0.take().expect("class cond taken once");
            Rc::new(move || c.get())
        }
    }

    pub trait FnBoolCondKind {
        fn __lumivy_into_cond(&self) -> Rc<dyn Fn() -> bool>;
    }
    impl<F: Fn() -> bool + 'static> FnBoolCondKind for __CondWrap<F> {
        #[inline]
        fn __lumivy_into_cond(&self) -> Rc<dyn Fn() -> bool> {
            Rc::new(self.0.take().expect("class cond taken once"))
        }
    }

    pub trait StrStyleKind {
        fn __lumivy_into_style(&self) -> Rc<dyn Fn() -> String>;
    }
    impl StrStyleKind for &&&&__StyleWrap<&'static str> {
        #[inline]
        fn __lumivy_into_style(&self) -> Rc<dyn Fn() -> String> {
            let s = self.0.take().expect("style expr taken once");
            Rc::new(move || s.to_string())
        }
    }

    pub trait StringStyleKind {
        fn __lumivy_into_style(&self) -> Rc<dyn Fn() -> String>;
    }
    impl<T: fmt::Display + 'static> StringStyleKind for &&&__StyleWrap<T> {
        #[inline]
        fn __lumivy_into_style(&self) -> Rc<dyn Fn() -> String> {
            let s = self.0.take().expect("style expr taken once");
            Rc::new(move || s.to_string())
        }
    }

    pub trait SignalStyleKind {
        fn __lumivy_into_style(&self) -> Rc<dyn Fn() -> String>;
    }
    impl<T: fmt::Display + Clone + 'static> SignalStyleKind for &&__StyleWrap<Signal<T>> {
        #[inline]
        fn __lumivy_into_style(&self) -> Rc<dyn Fn() -> String> {
            let s = self.0.take().expect("style expr taken once");
            // Borrowed read: one allocation per update, as before.
            Rc::new(move || s.with(|v| v.to_string()))
        }
    }

    pub trait ComputedStyleKind {
        fn __lumivy_into_style(&self) -> Rc<dyn Fn() -> String>;
    }
    impl<T: fmt::Display + Clone + PartialEq + 'static> ComputedStyleKind
        for &__StyleWrap<Computed<T>>
    {
        #[inline]
        fn __lumivy_into_style(&self) -> Rc<dyn Fn() -> String> {
            let c = self.0.take().expect("style expr taken once");
            Rc::new(move || c.with(|v| v.to_string()))
        }
    }

    // Move a `String` result through unchanged instead of copying it; the
    // type check is resolved at compile time.
    #[inline]
    fn into_style_string<R: fmt::Display + 'static>(v: R) -> String {
        let mut slot = Some(v);
        if let Some(s) = (&mut slot as &mut dyn std::any::Any).downcast_mut::<Option<String>>() {
            return s.take().unwrap_or_default();
        }
        slot.map_or_else(String::new, |v| v.to_string())
    }

    pub trait FnStyleKind {
        fn __lumivy_into_style(&self) -> Rc<dyn Fn() -> String>;
    }
    impl<F, R> FnStyleKind for __StyleWrap<F>
    where
        F: Fn() -> R + 'static,
        R: fmt::Display + 'static,
    {
        #[inline]
        fn __lumivy_into_style(&self) -> Rc<dyn Fn() -> String> {
            let f = self.0.take().expect("style expr taken once");
            Rc::new(move || into_style_string(f()))
        }
    }

    pub fn event_handler(f: impl Fn(&super::Event) + 'static) -> super::EventHandler {
        Rc::new(f)
    }

    pub fn bind_value_signal(s: Signal<String>) -> Signal<String> {
        s
    }

    pub fn bind_checked_signal(s: Signal<bool>) -> Signal<bool> {
        s
    }

    pub fn bind_value(sig: Signal<String>) -> Rc<dyn Fn(String)> {
        Rc::new(move |v: String| sig.set(v))
    }

    pub fn bind_value_with(
        sig: Signal<String>,
        user: impl Fn(String) + 'static,
    ) -> Rc<dyn Fn(String)> {
        Rc::new(move |v: String| {
            sig.set(v.clone());
            user(v);
        })
    }

    thread_local! {
        // `checked` of the change event's target while its handler runs.
        static EVENT_CHECKED: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    }

    /// Run a change handler with the target's real `checked` state visible
    /// to `bind:checked` (set by the DOM renderer for checkbox targets).
    pub fn with_event_checked<R>(checked: Option<bool>, f: impl FnOnce() -> R) -> R {
        struct Restore(Option<bool>);
        impl Drop for Restore {
            fn drop(&mut self) {
                let _ = EVENT_CHECKED.try_with(|c| c.set(self.0));
            }
        }
        let _restore = Restore(EVENT_CHECKED.with(|c| c.replace(checked)));
        f()
    }

    // Prefer the DOM's state, so a `form.reset()` or other silent change
    // cannot invert the binding; toggle only when no state is known.
    #[inline]
    fn sync_checked(sig: Signal<bool>) {
        match EVENT_CHECKED.with(std::cell::Cell::get) {
            Some(on) => sig.set(on),
            None => sig.update(|b| *b = !*b),
        }
    }

    pub fn bind_checked(sig: Signal<bool>) -> Rc<dyn Fn(String)> {
        Rc::new(move |_: String| sync_checked(sig))
    }

    pub fn bind_checked_with(
        sig: Signal<bool>,
        user: impl Fn(String) + 'static,
    ) -> Rc<dyn Fn(String)> {
        Rc::new(move |v: String| {
            sync_checked(sig);
            user(v);
        })
    }
}

/// Readable builder: `el("button").class("filled").onclick(|| ..).child("OK")`.
pub struct ElementBuilder {
    tag: String,
    attrs: Vec<(String, AttrValue)>,
    dyn_classes: Vec<(String, Rc<dyn Fn() -> bool>)>,
    dyn_styles: Vec<(String, Rc<dyn Fn() -> String>)>,
    children: Vec<View>,
    node_ref: Option<NodeRef>,
    on_mount: Option<Rc<dyn Fn()>>,
    on_click: Option<Rc<dyn Fn()>>,
    on_input: Option<Rc<dyn Fn(String)>>,
    on_submit: Option<Rc<dyn Fn()>>,
    on_change: Option<Rc<dyn Fn(String)>>,
    on_keydown: Option<Rc<dyn Fn(String)>>,
    on_blur: Option<Rc<dyn Fn()>>,
    on_focus: Option<Rc<dyn Fn()>>,
    events: Vec<(&'static str, EventHandler)>,
    bound_value: Option<Signal<String>>,
    bound_checked: Option<Signal<bool>>,
}

pub fn el(tag: &str) -> ElementBuilder {
    ElementBuilder {
        tag: tag.to_string(),
        attrs: Vec::new(),
        dyn_classes: Vec::new(),
        dyn_styles: Vec::new(),
        children: Vec::new(),
        node_ref: None,
        on_mount: None,
        on_click: None,
        on_input: None,
        on_submit: None,
        on_change: None,
        on_keydown: None,
        on_blur: None,
        on_focus: None,
        events: Vec::new(),
        bound_value: None,
        bound_checked: None,
    }
}

pub fn text(s: impl Into<String>) -> View {
    View::Text(s.into())
}

/// Zero-allocation static text node.
#[inline]
pub fn static_text(s: &'static str) -> View {
    View::StaticText(s)
}

pub fn fragment(children: impl IntoIterator<Item = View>) -> View {
    View::Fragment(children.into_iter().collect())
}

impl ElementBuilder {
    /// Set attribute `name` to `value` (merged into a single attribute
    /// when `name` is `"class"` and called twice).
    ///
    /// Note for `"class"`: a bool-valued `value` (`bool`, `Signal<bool>`,
    /// `Computed<bool>`, or a closure returning `bool`) contributes no
    /// class text when merged — the text class already set wins and the
    /// condition is not consulted. This differs from `view!`, where a
    /// bool-valued `class={..}` is a compile error; toggle a single class
    /// here with [`class_toggle`](Self::class_toggle).
    pub fn attr(mut self, name: &str, value: impl Into<AttrValue>) -> Self {
        let value = value.into();
        // Keep a single class attribute whatever the call order.
        if name == "class" {
            if let Some(idx) = self.attrs.iter().position(|(n, _)| n == "class") {
                let old = std::mem::replace(&mut self.attrs[idx].1, AttrValue::StaticBool(false));
                self.attrs[idx].1 = merge_class_attr(old, value);
                return self;
            }
        }
        self.attrs.push((name.to_string(), value));
        self
    }

    pub fn class(mut self, cls: &str) -> Self {
        // Merge into a single class attribute: readable at call sites,
        // one DOM write at render time.
        if let Some(idx) = self.attrs.iter().position(|(n, _)| n == "class") {
            let old = std::mem::replace(&mut self.attrs[idx].1, AttrValue::StaticBool(false));
            self.attrs[idx].1 = merge_class_attr(old, AttrValue::Static(cls.to_string()));
        } else {
            self.attrs
                .push(("class".into(), AttrValue::Static(cls.to_string())));
        }
        self
    }

    /// Conditionally toggle a single CSS class.
    pub fn class_toggle(mut self, cls: &str, cond: impl Fn() -> bool + 'static) -> Self {
        self.dyn_classes.push((cls.to_string(), Rc::new(cond)));
        self
    }

    /// Bind an inline CSS property (e.g. `"opacity"`, `"background-color"`).
    pub fn style_prop(mut self, prop: &str, val: impl Fn() -> String + 'static) -> Self {
        self.dyn_styles.push((prop.to_string(), Rc::new(val)));
        self
    }

    /// Attach a [`NodeRef`] to receive the mounted DOM element.
    pub fn node_ref(mut self, r: NodeRef) -> Self {
        self.node_ref = Some(r);
        self
    }

    /// Run a callback once after this element is attached to the DOM.
    pub fn on_mount(mut self, f: impl Fn() + 'static) -> Self {
        self.on_mount = Some(Rc::new(f));
        self
    }

    /// `value` bound to a signal: `el("input").attr("value", sig)`
    pub fn bound_attr(self, name: &str, sig: Signal<String>) -> Self {
        self.attr(name, AttrValue::Bound(sig))
    }

    /// Boolean attribute bound to a signal, e.g.
    /// `el("button").bound_bool_attr("disabled", sig)` — renders bare
    /// ` disabled` when true, omitted when false (see [`AttrValue::BoundBool`]).
    pub fn bound_bool_attr(self, name: &str, sig: Signal<bool>) -> Self {
        self.attr(name, AttrValue::BoundBool(sig))
    }

    /// Two-way-bind the `value` attribute to a signal: renders the
    /// signal's current value and writes input events back into it.
    /// Supported on `<input>`, `<textarea>` (the value renders as text
    /// content) and `<select>` (the matching `<option>` is selected). Composes with `oninput` /
    /// `on_input` regardless of call order: the signal is written
    /// before the user handler runs.
    pub fn bind_value(mut self, sig: Signal<String>) -> Self {
        self.set_single_attr("value", AttrValue::Bound(sig));
        self.bound_value = Some(sig);
        self
    }

    // Replace an existing `name` attribute instead of adding a second one
    // (SSR would emit both and the browser would keep the first).
    fn set_single_attr(&mut self, name: &str, value: AttrValue) {
        self.attrs.retain(|(n, _)| n != name);
        self.attrs.push((name.to_string(), value));
    }

    /// Two-way-bind the `checked` attribute of a checkbox to a signal:
    /// renders presence from the signal and sets it from the box's
    /// real `checked` state on change events. Supported on
    /// `<input type="checkbox">` only. Composes with `on_change`
    /// regardless of call order: the signal is updated before the user
    /// handler runs.
    pub fn bind_checked(mut self, sig: Signal<bool>) -> Self {
        self.set_single_attr("checked", AttrValue::BoundBool(sig));
        self.bound_checked = Some(sig);
        self
    }

    /// Snake-case alias for [`onclick`](Self::onclick) (docs/api-naming.md F3).
    pub fn on_click(self, f: impl Fn() + 'static) -> Self {
        self.onclick(f)
    }

    pub fn onclick(mut self, f: impl Fn() + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }

    /// Snake-case alias for [`oninput`](Self::oninput).
    pub fn on_input(self, f: impl Fn(String) + 'static) -> Self {
        self.oninput(f)
    }

    pub fn oninput(mut self, f: impl Fn(String) + 'static) -> Self {
        self.on_input = Some(Rc::new(f));
        self
    }

    /// Snake-case alias for [`onsubmit`](Self::onsubmit).
    pub fn on_submit(self, f: impl Fn() + 'static) -> Self {
        self.onsubmit(f)
    }

    pub fn onsubmit(mut self, f: impl Fn() + 'static) -> Self {
        self.on_submit = Some(Rc::new(f));
        self
    }

    pub fn on_change(mut self, f: impl Fn(String) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }

    pub fn on_keydown(mut self, f: impl Fn(String) + 'static) -> Self {
        self.on_keydown = Some(Rc::new(f));
        self
    }

    pub fn on_blur(mut self, f: impl Fn() + 'static) -> Self {
        self.on_blur = Some(Rc::new(f));
        self
    }

    pub fn on_focus(mut self, f: impl Fn() + 'static) -> Self {
        self.on_focus = Some(Rc::new(f));
        self
    }

    /// Handle any other DOM event by type, e.g. `"dragstart"`,
    /// `"contextmenu"` or `"keyup"`; the handler gets the [`Event`].
    pub fn on(mut self, event: &'static str, f: impl Fn(&Event) + 'static) -> Self {
        self.events.push((event, Rc::new(f)));
        self
    }

    pub fn child(mut self, v: impl Into<View>) -> Self {
        self.children.push(v.into());
        self
    }

    pub fn children(mut self, vs: impl IntoIterator<Item = View>) -> Self {
        self.children.extend(vs);
        self
    }

    /// Conditional child: `when(show, || el("p").child("hi").build())`
    pub fn child_opt(mut self, v: Option<View>) -> Self {
        if let Some(v) = v {
            self.children.push(v);
        }
        self
    }

    pub fn build(self) -> View {
        let on_input = match (self.bound_value, self.on_input) {
            (Some(sig), Some(user)) => {
                Some(__view_convert::bind_value_with(sig, move |v: String| {
                    user(v)
                }))
            }
            (Some(sig), None) => Some(__view_convert::bind_value(sig)),
            (None, user) => user,
        };
        let on_change = match (self.bound_checked, self.on_change) {
            (Some(sig), Some(user)) => {
                Some(__view_convert::bind_checked_with(sig, move |v: String| {
                    user(v)
                }))
            }
            (Some(sig), None) => Some(__view_convert::bind_checked(sig)),
            (None, user) => user,
        };
        View::Element(Element {
            tag: self.tag,
            attrs: self.attrs,
            dyn_classes: self.dyn_classes,
            dyn_styles: self.dyn_styles,
            children: self.children,
            node_ref: self.node_ref,
            on_mount: self.on_mount,
            on_click: self.on_click,
            on_input,
            on_submit: self.on_submit,
            on_change,
            on_keydown: self.on_keydown,
            on_blur: self.on_blur,
            on_focus: self.on_focus,
            events: self.events,
        })
    }
}

/// `when(cond, || view)` — readability helper for conditional UI.
pub fn when(cond: bool, f: impl FnOnce() -> View) -> Option<View> {
    cond.then(f)
}

#[inline(always)]
fn swar_has_special(word: u64) -> u64 {
    #[inline(always)]
    fn has_byte(w: u64, b: u8) -> u64 {
        let x = w ^ (0x0101_0101_0101_0101u64 * (b as u64));
        x.wrapping_sub(0x0101_0101_0101_0101) & !x & 0x8080_8080_8080_8080
    }
    has_byte(word, b'&')
        | has_byte(word, b'<')
        | has_byte(word, b'>')
        | has_byte(word, b'"')
        | has_byte(word, b'\'')
}

#[inline]
fn find_html_special(bytes: &[u8]) -> Option<usize> {
    let len = bytes.len();
    let mut i = 0usize;

    #[cfg(all(target_arch = "x86_64", target_feature = "sse2"))]
    unsafe {
        use std::arch::x86_64::{
            __m128i, _mm_cmpeq_epi8, _mm_loadu_si128, _mm_movemask_epi8, _mm_or_si128,
            _mm_set1_epi8,
        };
        let v_amp = _mm_set1_epi8(b'&' as i8);
        let v_lt = _mm_set1_epi8(b'<' as i8);
        let v_gt = _mm_set1_epi8(b'>' as i8);
        let v_quot = _mm_set1_epi8(b'"' as i8);
        let v_apos = _mm_set1_epi8(b'\'' as i8);
        let ptr = bytes.as_ptr();
        while i + 16 <= len {
            let chunk = _mm_loadu_si128(ptr.add(i) as *const __m128i);
            let m = _mm_or_si128(
                _mm_or_si128(_mm_cmpeq_epi8(chunk, v_amp), _mm_cmpeq_epi8(chunk, v_lt)),
                _mm_or_si128(
                    _mm_or_si128(_mm_cmpeq_epi8(chunk, v_gt), _mm_cmpeq_epi8(chunk, v_quot)),
                    _mm_cmpeq_epi8(chunk, v_apos),
                ),
            );
            let mask = _mm_movemask_epi8(m);
            if mask != 0 {
                return Some(i + mask.trailing_zeros() as usize);
            }
            i += 16;
        }
    }

    #[cfg(target_endian = "little")]
    while i + 8 <= len {
        let word = u64::from_ne_bytes(unsafe { *(bytes.as_ptr().add(i) as *const [u8; 8]) });
        let hit = swar_has_special(word);
        if hit != 0 {
            return Some(i + (hit.trailing_zeros() as usize >> 3));
        }
        i += 8;
    }

    while i < len {
        match bytes[i] {
            b'&' | b'<' | b'>' | b'"' | b'\'' => return Some(i),
            _ => i += 1,
        }
    }
    None
}

#[inline]
fn escape_html_str(s: &str, out: &mut String) {
    let bytes = s.as_bytes();
    let mut start = 0usize;
    while let Some(rel) = find_html_special(&bytes[start..]) {
        let i = start + rel;
        if start < i {
            out.push_str(&s[start..i]);
        }
        let entity = match bytes[i] {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            b'"' => "&quot;",
            _ => "&#39;",
        };
        out.push_str(entity);
        start = i + 1;
    }
    if start < s.len() {
        out.push_str(&s[start..]);
    }
}

/// Escape into a sink of `&str` pieces: clean runs are pushed whole,
/// each special becomes one entity piece (never torn by the writer).
fn escape_html_to<F: FnMut(&str) -> std::io::Result<()>>(
    s: &str,
    push: &mut F,
) -> std::io::Result<()> {
    let bytes = s.as_bytes();
    let mut start = 0usize;
    while let Some(rel) = find_html_special(&bytes[start..]) {
        let i = start + rel;
        if start < i {
            push(&s[start..i])?;
        }
        let entity = match bytes[i] {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            b'"' => "&quot;",
            _ => "&#39;",
        };
        push(entity)?;
        start = i + 1;
    }
    if start < s.len() {
        push(&s[start..])?;
    }
    Ok(())
}

/// Void elements render without a closing tag.
#[inline(always)]
fn is_void_tag(tag: &str) -> bool {
    let b = tag.as_bytes();
    match b.len() {
        2 => b == b"br" || b == b"hr",
        3 => b == b"col" || b == b"img" || b == b"wbr",
        4 => b == b"area" || b == b"base" || b == b"link" || b == b"meta",
        5 => b == b"embed" || b == b"input" || b == b"track",
        6 => b == b"source",
        _ => false,
    }
}

/// Cheap capacity estimate for [`render_into_buf`].
fn estimate_capacity(view: &View) -> usize {
    match view {
        View::Empty => 0,
        View::Text(s) => escaped_len(s),
        View::StaticText(s) => escaped_len(s),
        View::Dynamic(sig) => sig.with_untracked(|s| escaped_len(s)),
        View::DynamicText(dt) => dt.est_len(),
        View::DynamicView(_) | View::Show(_) => 64,
        View::KeyedList(kl) => kl.len_untracked().saturating_mul(48),
        View::Portal { child, .. } => estimate_capacity(child),
        View::Fragment(children) => children
            .iter()
            .fold(0usize, |n, c| n.saturating_add(estimate_capacity(c))),
        View::Element(e) => {
            let mut n = e.tag.len().saturating_add(2);
            for (name, value) in &e.attrs {
                n = n.saturating_add(match value {
                    AttrValue::Static(s) => 1usize
                        .saturating_add(name.len())
                        .saturating_add(3)
                        .saturating_add(escaped_len(s)),
                    AttrValue::StaticStr(s) => 1usize
                        .saturating_add(name.len())
                        .saturating_add(3)
                        .saturating_add(escaped_len(s)),
                    AttrValue::Bound(sig) => 1usize
                        .saturating_add(name.len())
                        .saturating_add(3)
                        .saturating_add(sig.with_untracked(|s| escaped_len(s))),
                    AttrValue::BoundBool(sig) => {
                        if sig.get_untracked() {
                            1usize.saturating_add(name.len())
                        } else {
                            0
                        }
                    }
                    AttrValue::Dynamic(dt) => 1usize
                        .saturating_add(name.len())
                        .saturating_add(3)
                        .saturating_add(dt.est_len()),
                    AttrValue::DynamicBool(_) => 1usize.saturating_add(name.len()),
                    AttrValue::StaticBool(true) => 1usize.saturating_add(name.len()),
                    AttrValue::StaticBool(false) => 0,
                });
            }
            if !e.dyn_classes.is_empty() {
                n = n.saturating_add(e.dyn_classes.len().saturating_mul(12));
            }
            if !e.dyn_styles.is_empty() {
                n = n.saturating_add(e.dyn_styles.len().saturating_mul(20));
            }
            if !is_void_tag(&e.tag) {
                for c in &e.children {
                    n = n.saturating_add(estimate_capacity(c));
                }
                n = n.saturating_add(e.tag.len()).saturating_add(3);
            }
            n
        }
    }
}

#[inline]
fn escaped_len(s: &str) -> usize {
    let bytes = s.as_bytes();
    let Some(first) = find_html_special(bytes) else {
        return s.len();
    };
    let mut len = s.len();
    let mut pos = first;
    while let Some(rel) = find_html_special(&bytes[pos..]) {
        let i = pos + rel;
        len += match bytes[i] {
            b'&' | b'\'' => 4,
            b'<' | b'>' => 3,
            b'"' => 5,
            _ => 0,
        };
        pos = i + 1;
    }
    len
}

#[cfg(not(target_arch = "wasm32"))]
const SSR_STACK_CAP: usize = 8192;
#[cfg(target_arch = "wasm32")]
const SSR_STACK_CAP: usize = 4096;

struct SsrBuf {
    stack_ptr: *mut u8,
    len: usize,
    heap: Option<String>,
}

impl SsrBuf {
    #[inline(always)]
    fn new(stack_ptr: *mut u8) -> Self {
        Self {
            stack_ptr,
            len: 0,
            heap: None,
        }
    }

    #[cold]
    fn spill_and_push(&mut self, s: &str) {
        let need = self.len.saturating_add(s.len());
        let cap = need.next_power_of_two().max(SSR_STACK_CAP * 2);
        let mut vec = Vec::with_capacity(cap);
        unsafe {
            std::ptr::copy_nonoverlapping(self.stack_ptr, vec.as_mut_ptr(), self.len);
            vec.set_len(self.len);
        }
        let mut h = unsafe { String::from_utf8_unchecked(vec) };
        h.push_str(s);
        self.heap = Some(h);
    }

    #[inline(always)]
    fn push_str_fast(&mut self, s: &str) {
        if let Some(ref mut h) = self.heap {
            h.push_str(s);
            return;
        }
        let bytes = s.as_bytes();
        let add = bytes.len();
        if let Some(nl) = self.len.checked_add(add) {
            if nl <= SSR_STACK_CAP {
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        bytes.as_ptr(),
                        self.stack_ptr.add(self.len),
                        add,
                    );
                }
                self.len = nl;
                return;
            }
        }
        self.spill_and_push(s);
    }

    #[inline(always)]
    fn push_byte_fast(&mut self, b: u8) {
        if let Some(ref mut h) = self.heap {
            h.push(b as char);
            return;
        }
        if self.len < SSR_STACK_CAP {
            unsafe {
                *self.stack_ptr.add(self.len) = b;
            }
            self.len += 1;
            return;
        }
        let arr = [b];
        let s = unsafe { std::str::from_utf8_unchecked(&arr) };
        self.spill_and_push(s);
    }

    #[inline]
    fn escape_str_fast(&mut self, s: &str) {
        let bytes = s.as_bytes();
        let Some(first) = find_html_special(bytes) else {
            self.push_str_fast(s);
            return;
        };
        if first > 0 {
            self.push_str_fast(&s[..first]);
        }
        let mut start = first;
        while let Some(rel) = find_html_special(&bytes[start..]) {
            let i = start + rel;
            if start < i {
                self.push_str_fast(&s[start..i]);
            }
            let entity = match bytes[i] {
                b'&' => "&amp;",
                b'<' => "&lt;",
                b'>' => "&gt;",
                b'"' => "&quot;",
                _ => "&#39;",
            };
            self.push_str_fast(entity);
            start = i + 1;
        }
        if start < s.len() {
            self.push_str_fast(&s[start..]);
        }
    }

    #[inline]
    fn into_string(self) -> String {
        if let Some(h) = self.heap {
            return h;
        }
        if self.len == 0 {
            return String::new();
        }
        let mut vec = Vec::with_capacity(self.len);
        unsafe {
            std::ptr::copy_nonoverlapping(self.stack_ptr, vec.as_mut_ptr(), self.len);
            vec.set_len(self.len);
            String::from_utf8_unchecked(vec)
        }
    }
}

impl fmt::Write for SsrBuf {
    #[inline]
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.escape_str_fast(s);
        Ok(())
    }
}

trait HtmlSink {
    fn push_str(&mut self, s: &str);
    fn push_byte(&mut self, b: u8);
    fn escape_str(&mut self, s: &str);
    fn write_dt(&mut self, dt: &DynamicText);
}

impl HtmlSink for String {
    #[inline(always)]
    fn push_str(&mut self, s: &str) {
        String::push_str(self, s);
    }

    #[inline(always)]
    fn push_byte(&mut self, b: u8) {
        String::push(self, b as char);
    }

    #[inline]
    fn escape_str(&mut self, s: &str) {
        escape_html_str(s, self);
    }

    #[inline]
    fn write_dt(&mut self, dt: &DynamicText) {
        let _ = dt.fmt_untracked(&mut EscapingStrWriter(self));
    }
}

impl HtmlSink for SsrBuf {
    #[inline(always)]
    fn push_str(&mut self, s: &str) {
        self.push_str_fast(s);
    }

    #[inline(always)]
    fn push_byte(&mut self, b: u8) {
        self.push_byte_fast(b);
    }

    #[inline]
    fn escape_str(&mut self, s: &str) {
        self.escape_str_fast(s);
    }

    #[inline]
    fn write_dt(&mut self, dt: &DynamicText) {
        let _ = dt.fmt_untracked(self);
    }
}

struct EscapingStrWriter<'a>(&'a mut String);

impl fmt::Write for EscapingStrWriter<'_> {
    #[inline]
    fn write_str(&mut self, s: &str) -> fmt::Result {
        escape_html_str(s, self.0);
        Ok(())
    }
}

struct EscapingIoWriter<'a, F>(&'a mut F, std::io::Result<()>);

impl<F: FnMut(&str) -> std::io::Result<()>> fmt::Write for EscapingIoWriter<'_, F> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        if self.1.is_err() {
            return Err(fmt::Error);
        }
        if let Err(e) = escape_html_to(s, self.0) {
            self.1 = Err(e);
            return Err(fmt::Error);
        }
        Ok(())
    }
}

#[cold]
#[inline(never)]
fn render_extra_attr<S: HtmlSink>(name: &str, value: &AttrValue, out: &mut S) {
    match value {
        AttrValue::Dynamic(dt) => {
            out.push_byte(b' ');
            out.push_str(name);
            out.push_str("=\"");
            out.write_dt(dt);
            out.push_byte(b'"');
        }
        AttrValue::DynamicBool(f) if untrack(|| f()) => {
            out.push_byte(b' ');
            out.push_str(name);
        }
        AttrValue::StaticBool(true) => {
            out.push_byte(b' ');
            out.push_str(name);
        }
        _ => {}
    }
}

#[cold]
#[inline(never)]
fn render_extra_attr_writer<F: FnMut(&str) -> std::io::Result<()>>(
    name: &str,
    value: &AttrValue,
    push: &mut F,
) -> std::io::Result<()> {
    match value {
        AttrValue::Dynamic(dt) => {
            push(" ")?;
            push(name)?;
            push("=\"")?;
            let res = {
                let mut writer = EscapingIoWriter(push, Ok(()));
                let _ = dt.fmt_untracked(&mut writer);
                writer.1
            };
            res?;
            push("\"")
        }
        AttrValue::DynamicBool(f) => {
            if untrack(|| f()) {
                push(" ")?;
                push(name)?;
            }
            Ok(())
        }
        AttrValue::StaticBool(true) => {
            push(" ")?;
            push(name)
        }
        _ => Ok(()),
    }
}

#[cold]
#[inline(never)]
fn dyn_attr_string(dt: &DynamicText) -> String {
    dt.to_string_untracked()
}

thread_local! {
    // `value` of the `<select>` being rendered. HTML ignores a `value`
    // attribute on `<select>`, so SSR marks the first matching `<option>`.
    static SSR_SELECT_VALUE: RefCell<Option<String>> = const { RefCell::new(None) };
}

// Sets the wanted option value for a `<select>` subtree; restores on drop.
struct SelectScope(Option<String>);

impl SelectScope {
    #[cold]
    fn enter(e: &Element) -> Self {
        let want = e
            .attrs
            .iter()
            .rev()
            .find(|(n, _)| n == "value")
            .and_then(|(_, v)| v.text_untracked());
        Self(SSR_SELECT_VALUE.with(|c| c.replace(want)))
    }
}

impl Drop for SelectScope {
    fn drop(&mut self) {
        let prev = self.0.take();
        SSR_SELECT_VALUE.with(|c| *c.borrow_mut() = prev);
    }
}

// Whether this `<option>` is the first one matching its select's value
// (like `select.value = v`). An explicit `selected` attribute is kept.
#[cold]
#[inline(never)]
fn ssr_option_selected(e: &Element) -> bool {
    SSR_SELECT_VALUE.with(|c| {
        let mut want = c.borrow_mut();
        let Some(w) = want.as_deref() else {
            return false;
        };
        if e.attrs.iter().any(|(n, _)| n == "selected") {
            return false;
        }
        let hit = match e.attrs.iter().rev().find(|(n, _)| n == "value") {
            Some((_, v)) => v.text_untracked().as_deref() == Some(w),
            None => option_label(e) == w,
        };
        if hit {
            *want = None;
        }
        hit
    })
}

// Text an `<option>` without `value` submits: its text, whitespace collapsed.
fn option_label(e: &Element) -> String {
    let mut text = String::new();
    for c in &e.children {
        match c {
            View::Text(s) => text.push_str(s),
            View::StaticText(s) => text.push_str(s),
            View::Dynamic(sig) => sig.with_untracked(|s| text.push_str(s)),
            View::DynamicText(dt) => text.push_str(&dt.to_string_untracked()),
            _ => {}
        }
    }
    text.split_ascii_whitespace().collect::<Vec<_>>().join(" ")
}

fn render_into_sink<S: HtmlSink>(view: &View, out: &mut S) {
    match view {
        View::Empty => {}
        View::Text(s) => out.escape_str(s),
        View::StaticText(s) => out.escape_str(s),
        View::Dynamic(sig) => sig.with_untracked(|s| out.escape_str(s)),
        View::DynamicText(dt) => out.write_dt(dt),
        View::DynamicView(dv) => {
            let sub = dv.build_untracked();
            render_into_sink(&sub, out);
        }
        View::Show(sv) => {
            let branch = sv.eval_cond_untracked();
            let sub = untrack(|| sv.build_branch(branch));
            render_into_sink(&sub, out);
        }
        View::KeyedList(kl) => {
            kl.for_each_ssr(&mut |row_view| {
                render_into_sink(&row_view, out);
            });
        }
        View::Portal { child, .. } => {
            render_into_sink(child, out);
        }
        View::Fragment(children) => {
            for c in children {
                render_into_sink(c, out);
            }
        }
        View::Element(e) => {
            out.push_byte(b'<');
            out.push_str(&e.tag);
            let is_textarea = e.tag == "textarea";
            let mut textarea_value: Option<&AttrValue> = None;
            let has_dyn_class = !e.dyn_classes.is_empty();
            let has_dyn_style = !e.dyn_styles.is_empty();
            let mut dyn_class_done = false;
            let mut dyn_style_done = false;

            for (name, value) in &e.attrs {
                if is_textarea && name == "value" {
                    textarea_value = Some(value);
                    continue;
                }
                if has_dyn_class && !dyn_class_done && name == "class" {
                    dyn_class_done = true;
                    let mut has_any = false;
                    out.push_str(" class=\"");
                    match value {
                        AttrValue::Static(s) => {
                            if !s.is_empty() {
                                out.escape_str(s);
                                has_any = true;
                            }
                        }
                        AttrValue::StaticStr(s) => {
                            if !s.is_empty() {
                                out.escape_str(s);
                                has_any = true;
                            }
                        }
                        AttrValue::Bound(sig) => {
                            sig.with_untracked(|s| {
                                if !s.is_empty() {
                                    out.escape_str(s);
                                    has_any = true;
                                }
                            });
                        }
                        AttrValue::Dynamic(dt) => {
                            let s = dyn_attr_string(dt);
                            if !s.is_empty() {
                                out.escape_str(&s);
                                has_any = true;
                            }
                        }
                        AttrValue::BoundBool(_)
                        | AttrValue::DynamicBool(_)
                        | AttrValue::StaticBool(_) => {}
                    }
                    for (cls, cond) in &e.dyn_classes {
                        if untrack(|| cond()) {
                            if has_any {
                                out.push_byte(b' ');
                            }
                            out.escape_str(cls);
                            has_any = true;
                        }
                    }
                    out.push_byte(b'"');
                    continue;
                }
                if has_dyn_style && !dyn_style_done && name == "style" {
                    dyn_style_done = true;
                    let mut has_any = false;
                    let mut ends_semi = true;
                    out.push_str(" style=\"");
                    match value {
                        AttrValue::Static(s) => {
                            if !s.is_empty() {
                                out.escape_str(s);
                                has_any = true;
                                ends_semi = s.trim_end().ends_with(';');
                            }
                        }
                        AttrValue::StaticStr(s) => {
                            if !s.is_empty() {
                                out.escape_str(s);
                                has_any = true;
                                ends_semi = s.trim_end().ends_with(';');
                            }
                        }
                        AttrValue::Bound(sig) => {
                            sig.with_untracked(|s| {
                                if !s.is_empty() {
                                    out.escape_str(s);
                                    has_any = true;
                                    ends_semi = s.trim_end().ends_with(';');
                                }
                            });
                        }
                        AttrValue::Dynamic(dt) => {
                            let s = dyn_attr_string(dt);
                            if !s.is_empty() {
                                out.escape_str(&s);
                                has_any = true;
                                ends_semi = s.trim_end().ends_with(';');
                            }
                        }
                        AttrValue::BoundBool(_)
                        | AttrValue::DynamicBool(_)
                        | AttrValue::StaticBool(_) => {}
                    }
                    for (prop, val_fn) in &e.dyn_styles {
                        let v = untrack(|| val_fn());
                        if !v.is_empty() {
                            if has_any && !ends_semi {
                                out.push_byte(b';');
                            }
                            out.escape_str(prop);
                            out.push_byte(b':');
                            out.escape_str(&v);
                            has_any = true;
                            ends_semi = false;
                        }
                    }
                    out.push_byte(b'"');
                    continue;
                }
                match value {
                    AttrValue::BoundBool(sig) => {
                        if sig.get_untracked() {
                            out.push_byte(b' ');
                            out.push_str(name);
                        }
                    }
                    AttrValue::Static(s) => {
                        out.push_byte(b' ');
                        out.push_str(name);
                        out.push_str("=\"");
                        out.escape_str(s);
                        out.push_byte(b'"');
                    }
                    AttrValue::StaticStr(s) => {
                        out.push_byte(b' ');
                        out.push_str(name);
                        out.push_str("=\"");
                        out.escape_str(s);
                        out.push_byte(b'"');
                    }
                    AttrValue::Bound(sig) => {
                        out.push_byte(b' ');
                        out.push_str(name);
                        out.push_str("=\"");
                        sig.with_untracked(|s| out.escape_str(s));
                        out.push_byte(b'"');
                    }
                    AttrValue::Dynamic(_)
                    | AttrValue::DynamicBool(_)
                    | AttrValue::StaticBool(_) => {
                        render_extra_attr(name, value, out);
                    }
                }
            }

            if has_dyn_class && !dyn_class_done {
                let mut opened = false;
                for (cls, cond) in &e.dyn_classes {
                    if untrack(|| cond()) {
                        if !opened {
                            out.push_str(" class=\"");
                            opened = true;
                        } else {
                            out.push_byte(b' ');
                        }
                        out.escape_str(cls);
                    }
                }
                if opened {
                    out.push_byte(b'"');
                }
            }
            if has_dyn_style && !dyn_style_done {
                let mut opened = false;
                for (prop, val_fn) in &e.dyn_styles {
                    let v = untrack(|| val_fn());
                    if !v.is_empty() {
                        if !opened {
                            out.push_str(" style=\"");
                            opened = true;
                        } else {
                            out.push_byte(b';');
                        }
                        out.escape_str(prop);
                        out.push_byte(b':');
                        out.escape_str(&v);
                    }
                }
                if opened {
                    out.push_byte(b'"');
                }
            }

            if e.tag == "option" && ssr_option_selected(e) {
                out.push_str(" selected");
            }
            out.push_byte(b'>');
            if !is_void_tag(&e.tag) {
                let _select = (e.tag == "select").then(|| SelectScope::enter(e));
                if let Some(value) = textarea_value {
                    if let Some(s) = value.text_untracked() {
                        out.push_byte(b'\n');
                        out.escape_str(&s);
                    }
                }
                for c in &e.children {
                    render_into_sink(c, out);
                }
                out.push_str("</");
                out.push_str(&e.tag);
                out.push_byte(b'>');
            }
        }
    }
}

/// Append rendered HTML into a caller-owned reusable `String` buffer.
pub fn render_into_buf(view: &View, out: &mut String) {
    out.reserve(estimate_capacity(view));
    render_into_sink(view, out);
}

/// Server rendering: walk the tree once, current signal values included.
/// This is also the native-test path for every component.
/// Output is byte-identical to [`render_to_writer`] on the same tree.
pub fn render_to_string(view: &View) -> String {
    let mut stack: [MaybeUninit<u8>; SSR_STACK_CAP] =
        [const { MaybeUninit::uninit() }; SSR_STACK_CAP];
    let mut buf = SsrBuf::new(stack.as_mut_ptr() as *mut u8);
    render_into_sink(view, &mut buf);
    buf.into_string()
}

/// Streaming SSR: walk once, writing pieces straight to `w`
/// in document order with the same escaping and current-value reads as
/// [`render_to_string`] — concatenated output is byte-identical.
/// Wrap `w` in a `BufWriter` if per-piece writes would be syscalls.
pub fn render_to_writer<W: std::io::Write>(view: &View, w: &mut W) -> std::io::Result<()> {
    let mut push = |s: &str| w.write_all(s.as_bytes());
    render_into(view, &mut push)?;
    w.flush()
}

fn render_into<F: FnMut(&str) -> std::io::Result<()>>(
    view: &View,
    push: &mut F,
) -> std::io::Result<()> {
    match view {
        View::Empty => Ok(()),
        View::Text(s) => escape_html_to(s, push),
        View::StaticText(s) => escape_html_to(s, push),
        View::Dynamic(sig) => sig.with_untracked(|s| escape_html_to(s, push)),
        View::DynamicText(dt) => {
            let mut writer = EscapingIoWriter(push, Ok(()));
            let _ = dt.fmt_untracked(&mut writer);
            writer.1
        }
        View::DynamicView(dv) => {
            let sub = dv.build_untracked();
            render_into(&sub, push)
        }
        View::Show(sv) => {
            let branch = sv.eval_cond_untracked();
            let sub = untrack(|| sv.build_branch(branch));
            render_into(&sub, push)
        }
        View::KeyedList(kl) => {
            let mut err: std::io::Result<()> = Ok(());
            kl.for_each_ssr(&mut |row_view| {
                if err.is_ok() {
                    err = render_into(&row_view, push);
                }
            });
            err
        }
        View::Portal { child, .. } => render_into(child, push),
        View::Fragment(children) => {
            for c in children {
                render_into(c, push)?;
            }
            Ok(())
        }
        View::Element(e) => {
            push("<")?;
            push(&e.tag)?;
            let is_textarea = e.tag == "textarea";
            let mut textarea_value: Option<&AttrValue> = None;
            let has_dyn_class = !e.dyn_classes.is_empty();
            let has_dyn_style = !e.dyn_styles.is_empty();
            let mut dyn_class_done = false;
            let mut dyn_style_done = false;

            for (name, value) in &e.attrs {
                if is_textarea && name == "value" {
                    textarea_value = Some(value);
                    continue;
                }
                if has_dyn_class && !dyn_class_done && name == "class" {
                    dyn_class_done = true;
                    let mut has_any = false;
                    push(" class=\"")?;
                    match value {
                        AttrValue::Static(s) => {
                            if !s.is_empty() {
                                escape_html_to(s, push)?;
                                has_any = true;
                            }
                        }
                        AttrValue::StaticStr(s) => {
                            if !s.is_empty() {
                                escape_html_to(s, push)?;
                                has_any = true;
                            }
                        }
                        AttrValue::Bound(sig) => {
                            sig.with_untracked(|s| {
                                if !s.is_empty() {
                                    has_any = true;
                                    escape_html_to(s, push)
                                } else {
                                    Ok(())
                                }
                            })?;
                        }
                        AttrValue::Dynamic(dt) => {
                            let s = dyn_attr_string(dt);
                            if !s.is_empty() {
                                escape_html_to(&s, push)?;
                                has_any = true;
                            }
                        }
                        AttrValue::BoundBool(_)
                        | AttrValue::DynamicBool(_)
                        | AttrValue::StaticBool(_) => {}
                    }
                    for (cls, cond) in &e.dyn_classes {
                        if untrack(|| cond()) {
                            if has_any {
                                push(" ")?;
                            }
                            escape_html_to(cls, push)?;
                            has_any = true;
                        }
                    }
                    push("\"")?;
                    continue;
                }
                if has_dyn_style && !dyn_style_done && name == "style" {
                    dyn_style_done = true;
                    let mut has_any = false;
                    let mut ends_semi = true;
                    push(" style=\"")?;
                    match value {
                        AttrValue::Static(s) => {
                            if !s.is_empty() {
                                escape_html_to(s, push)?;
                                has_any = true;
                                ends_semi = s.trim_end().ends_with(';');
                            }
                        }
                        AttrValue::StaticStr(s) => {
                            if !s.is_empty() {
                                escape_html_to(s, push)?;
                                has_any = true;
                                ends_semi = s.trim_end().ends_with(';');
                            }
                        }
                        AttrValue::Bound(sig) => {
                            sig.with_untracked(|s| {
                                if !s.is_empty() {
                                    has_any = true;
                                    ends_semi = s.trim_end().ends_with(';');
                                    escape_html_to(s, push)
                                } else {
                                    Ok(())
                                }
                            })?;
                        }
                        AttrValue::Dynamic(dt) => {
                            let s = dyn_attr_string(dt);
                            if !s.is_empty() {
                                has_any = true;
                                ends_semi = s.trim_end().ends_with(';');
                                escape_html_to(&s, push)?;
                            }
                        }
                        AttrValue::BoundBool(_)
                        | AttrValue::DynamicBool(_)
                        | AttrValue::StaticBool(_) => {}
                    }
                    for (prop, val_fn) in &e.dyn_styles {
                        let v = untrack(|| val_fn());
                        if !v.is_empty() {
                            if has_any && !ends_semi {
                                push(";")?;
                            }
                            escape_html_to(prop, push)?;
                            push(":")?;
                            escape_html_to(&v, push)?;
                            has_any = true;
                            ends_semi = false;
                        }
                    }
                    push("\"")?;
                    continue;
                }
                match value {
                    AttrValue::BoundBool(sig) => {
                        if sig.get_untracked() {
                            push(" ")?;
                            push(name)?;
                        }
                    }
                    AttrValue::Static(s) => {
                        push(" ")?;
                        push(name)?;
                        push("=\"")?;
                        escape_html_to(s, push)?;
                        push("\"")?;
                    }
                    AttrValue::StaticStr(s) => {
                        push(" ")?;
                        push(name)?;
                        push("=\"")?;
                        escape_html_to(s, push)?;
                        push("\"")?;
                    }
                    AttrValue::Bound(sig) => {
                        push(" ")?;
                        push(name)?;
                        push("=\"")?;
                        sig.with_untracked(|s| escape_html_to(s, push))?;
                        push("\"")?;
                    }
                    AttrValue::Dynamic(_)
                    | AttrValue::DynamicBool(_)
                    | AttrValue::StaticBool(_) => {
                        render_extra_attr_writer(name, value, push)?;
                    }
                }
            }

            if has_dyn_class && !dyn_class_done {
                let mut opened = false;
                for (cls, cond) in &e.dyn_classes {
                    if untrack(|| cond()) {
                        if !opened {
                            push(" class=\"")?;
                            opened = true;
                        } else {
                            push(" ")?;
                        }
                        escape_html_to(cls, push)?;
                    }
                }
                if opened {
                    push("\"")?;
                }
            }
            if has_dyn_style && !dyn_style_done {
                let mut opened = false;
                for (prop, val_fn) in &e.dyn_styles {
                    let v = untrack(|| val_fn());
                    if !v.is_empty() {
                        if !opened {
                            push(" style=\"")?;
                            opened = true;
                        } else {
                            push(";")?;
                        }
                        escape_html_to(prop, push)?;
                        push(":")?;
                        escape_html_to(&v, push)?;
                    }
                }
                if opened {
                    push("\"")?;
                }
            }

            if e.tag == "option" && ssr_option_selected(e) {
                push(" selected")?;
            }
            push(">")?;
            if !is_void_tag(&e.tag) {
                let _select = (e.tag == "select").then(|| SelectScope::enter(e));
                if let Some(value) = textarea_value {
                    if let Some(s) = value.text_untracked() {
                        push("\n")?;
                        escape_html_to(&s, push)?;
                    }
                }
                for c in &e.children {
                    render_into(c, push)?;
                }
                push("</")?;
                push(&e.tag)?;
                push(">")?;
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumivy_core::signal;

    #[test]
    fn builder_and_classes_merge() {
        let v = el("button")
            .class("md-btn")
            .class("filled")
            .attr("type", "button")
            .child("OK")
            .build();
        assert_eq!(
            render_to_string(&v),
            r#"<button class="md-btn filled" type="button">OK</button>"#
        );
    }

    #[test]
    fn escapes_text_and_attrs() {
        let v = el("p").attr("title", "\"x\"").child("<script>").build();
        assert_eq!(
            render_to_string(&v),
            r#"<p title="&quot;x&quot;">&lt;script&gt;</p>"#
        );
    }

    #[test]
    fn dynamic_text_uses_current_value() {
        let s = signal("a".to_string());
        let v = fragment([text("v="), s.into()]);
        assert_eq!(render_to_string(&v), "v=a");
        s.set("b".into());
        assert_eq!(render_to_string(&v), "v=b");
    }

    #[test]
    fn void_elements_have_no_close_tag() {
        let v = el("input").attr("type", "text").build();
        assert_eq!(render_to_string(&v), r#"<input type="text">"#);
    }
}
