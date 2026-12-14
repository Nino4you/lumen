//! The view tree: plain data describing UI, built with readable builders.
//!
//! A `View` is just data. The WASM renderer (`lumen-web`) turns it into
//! DOM nodes once and then updates only signal-bound text/attributes;
//! [`render_to_string`] turns it into HTML for SSR/tests — both walk the
//! same tree, so what you test is what you ship.
//!
//! ```rust
//! use lumen_core::signal;
//! use lumen_view::{el, text, render_to_string};
//! let name = signal("Welt".to_string());
//! let v = el("p").class("greeting").child(text("Hallo ")).child(name.clone()).build();
//! assert_eq!(render_to_string(&v), "<p class=\"greeting\">Hallo Welt</p>");
//! ```

pub mod each;
pub mod interpolate;

use lumen_core::Signal;
use std::rc::Rc;

pub use each::each;
pub use interpolate::{interpolate, TextPart};

/// An attribute value: fixed, or bound to a signal (renderer updates
/// just this attribute when the signal changes).
#[derive(Clone)]
pub enum AttrValue {
    Static(String),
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
    /// - DOM renderer (`lumen-web`, the later consumer): mirror this —
    ///   `true` means `set_attribute(name, "")`, `false` means
    ///   `remove_attribute(name)`, as one effect per binding. Never
    ///   `set_attribute(name, "false")`.
    BoundBool(Signal<bool>),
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

/// A DOM element description, before rendering.
pub struct Element {
    pub tag: String,
    pub attrs: Vec<(String, AttrValue)>,
    pub children: Vec<View>,
    pub on_click: Option<Rc<dyn Fn()>>,
    pub on_input: Option<Rc<dyn Fn(String)>>,
    pub on_submit: Option<Rc<dyn Fn()>>,
}

/// The whole view tree.
pub enum View {
    Element(Element),
    /// Fixed text.
    Text(String),
    /// Text bound to a signal — the renderer creates ONE text node and
    /// an effect that rewrites its value. No re-render of siblings.
    Dynamic(Signal<String>),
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

/// Readable builder: `el("button").class("filled").onclick(|| ..).child("OK")`.
pub struct ElementBuilder {
    tag: String,
    attrs: Vec<(String, AttrValue)>,
    children: Vec<View>,
    on_click: Option<Rc<dyn Fn()>>,
    on_input: Option<Rc<dyn Fn(String)>>,
    on_submit: Option<Rc<dyn Fn()>>,
}

pub fn el(tag: &str) -> ElementBuilder {
    ElementBuilder {
        tag: tag.to_string(),
        attrs: Vec::new(),
        children: Vec::new(),
        on_click: None,
        on_input: None,
        on_submit: None,
    }
}

pub fn text(s: impl Into<String>) -> View {
    View::Text(s.into())
}

pub fn fragment(children: impl IntoIterator<Item = View>) -> View {
    View::Fragment(children.into_iter().collect())
}

impl ElementBuilder {
    pub fn attr(mut self, name: &str, value: impl Into<AttrValue>) -> Self {
        self.attrs.push((name.to_string(), value.into()));
        self
    }

    pub fn class(mut self, cls: &str) -> Self {
        // Merge into a single class attribute: readable at call sites,
        // one DOM write at render time.
        if let Some((_, AttrValue::Static(existing))) =
            self.attrs.iter_mut().find(|(n, _)| n == "class")
        {
            existing.push(' ');
            existing.push_str(cls);
        } else {
            self.attrs
                .push(("class".into(), AttrValue::Static(cls.to_string())));
        }
        self
    }

    /// `value` bound to a signal: `el("input").attr("value", sig.clone())`
    pub fn bound_attr(self, name: &str, sig: Signal<String>) -> Self {
        self.attr(name, AttrValue::Bound(sig))
    }

    /// Boolean attribute bound to a signal, e.g.
    /// `el("button").bound_bool_attr("disabled", sig)` — renders bare
    /// ` disabled` when true, omitted when false (see [`AttrValue::BoundBool`]).
    pub fn bound_bool_attr(self, name: &str, sig: Signal<bool>) -> Self {
        self.attr(name, AttrValue::BoundBool(sig))
    }

    /// Snake-case alias for [`onclick`](Self::onclick) (docs/api-naming.md F3).
    pub fn on_click(self, f: impl Fn() + 'static) -> Self {
        self.onclick(f)
    }

    pub fn onclick(mut self, f: impl Fn() + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }

    pub fn oninput(mut self, f: impl Fn(String) + 'static) -> Self {
        self.on_input = Some(Rc::new(f));
        self
    }

    pub fn onsubmit(mut self, f: impl Fn() + 'static) -> Self {
        self.on_submit = Some(Rc::new(f));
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

    /// Conditional child: `when(show.clone(), || el("p").child("hi").build())`
    pub fn child_opt(mut self, v: Option<View>) -> Self {
        if let Some(v) = v {
            self.children.push(v);
        }
        self
    }

    pub fn build(self) -> View {
        View::Element(Element {
            tag: self.tag,
            attrs: self.attrs,
            children: self.children,
            on_click: self.on_click,
            on_input: self.on_input,
            on_submit: self.on_submit,
        })
    }
}

/// `when(cond, || view)` — readability helper for conditional UI.
pub fn when(cond: bool, f: impl FnOnce() -> View) -> Option<View> {
    cond.then(f)
}

/// Escape into a sink of `&str` pieces: clean runs are pushed whole,
/// each special becomes one entity piece (never torn by the writer).
fn escape_html_to<F: FnMut(&str) -> std::io::Result<()>>(
    s: &str,
    push: &mut F,
) -> std::io::Result<()> {
    let mut start = 0;
    for (i, &b) in s.as_bytes().iter().enumerate() {
        let entity = match b {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            b'"' => "&quot;",
            b'\'' => "&#39;",
            _ => continue,
        };
        if start < i {
            push(&s[start..i])?;
        }
        push(entity)?;
        start = i + 1;
    }
    if start < s.len() {
        push(&s[start..])?;
    }
    Ok(())
}

/// Length of `s` after [`escape_html_to`], without allocating.
/// Byte scan is UTF-8-safe: all specials are ASCII, continuation
/// bytes are >= 0x80 and never match.
fn escaped_len(s: &str) -> usize {
    let mut len = s.len();
    for &b in s.as_bytes() {
        len += match b {
            b'&' => 4,        // &amp;  (5 - 1)
            b'<' | b'>' => 3, // &lt; / &gt; (4 - 1)
            b'"' => 5,        // &quot; (6 - 1)
            b'\'' => 4,       // &#39;  (5 - 1)
            _ => 0,
        };
    }
    len
}

/// Void elements render without a closing tag.
const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track",
    "wbr",
];

/// Cheap capacity estimate for [`render_to_string`] (SSR presize, P1):
/// exact for static parts, current lengths for dynamic values.
/// Saturating so a huge tree can never overflow into a panic.
/// One extra walk, no allocation; underestimates only cost a rare grow.
fn estimate_capacity(view: &View) -> usize {
    match view {
        View::Empty => 0,
        View::Text(s) => escaped_len(s),
        View::Dynamic(sig) => escaped_len(&sig.get_untracked()),
        View::Fragment(children) => children
            .iter()
            .fold(0usize, |n, c| n.saturating_add(estimate_capacity(c))),
        View::Element(e) => {
            // "<" tag ">"
            let mut n = e.tag.len().saturating_add(2);
            for (name, value) in &e.attrs {
                n = n.saturating_add(match value {
                    // " name=\"value\""
                    AttrValue::Static(s) => 1usize
                        .saturating_add(name.len())
                        .saturating_add(2)
                        .saturating_add(escaped_len(s))
                        .saturating_add(1),
                    AttrValue::Bound(sig) => 1usize
                        .saturating_add(name.len())
                        .saturating_add(2)
                        .saturating_add(escaped_len(&sig.get_untracked()))
                        .saturating_add(1),
                    // Bare " name" when true, omitted when false.
                    AttrValue::BoundBool(sig) => {
                        if sig.get_untracked() {
                            1usize.saturating_add(name.len())
                        } else {
                            0
                        }
                    }
                });
            }
            if !VOID.contains(&e.tag.as_str()) {
                for c in &e.children {
                    n = n.saturating_add(estimate_capacity(c));
                }
                // "</" tag ">"
                n = n.saturating_add(e.tag.len()).saturating_add(3);
            }
            n
        }
    }
}

/// Server rendering: walk the tree once, current signal values included.
/// This is also the native-test path for every component.
/// Output is byte-identical to [`render_to_writer`] on the same tree.
pub fn render_to_string(view: &View) -> String {
    let mut out = String::with_capacity(estimate_capacity(view));
    let mut push = |s: &str| {
        out.push_str(s);
        Ok::<(), std::io::Error>(())
    };
    // Infallible sink: push_str to a String cannot fail.
    let _ = render_into(view, &mut push);
    out
}

/// Streaming SSR (Phase 1): walk once, writing pieces straight to `w`
/// in document order with the same escaping and current-value reads as
/// [`render_to_string`] — concatenated output is byte-identical.
/// Wrap `w` in a `BufWriter` if per-piece writes would be syscalls.
/// Signal values are read when the walk reaches them; treat signals in
/// the tree as read-only for the duration of one render.
///
/// Errors abort the walk: the first error is returned and nothing
/// further is written (bytes already written cannot be retracted).
/// On success `w` is flushed once.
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
        View::Dynamic(sig) => escape_html_to(&sig.get_untracked(), push),
        View::Fragment(children) => {
            for c in children {
                render_into(c, push)?;
            }
            Ok(())
        }
        View::Element(e) => {
            push("<")?;
            push(&e.tag)?;
            for (name, value) in &e.attrs {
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
                    AttrValue::Bound(sig) => {
                        push(" ")?;
                        push(name)?;
                        push("=\"")?;
                        escape_html_to(&sig.get_untracked(), push)?;
                        push("\"")?;
                    }
                }
            }
            push(">")?;
            if !VOID.contains(&e.tag.as_str()) {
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
    use lumen_core::signal;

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
        let v = fragment([text("v="), s.clone().into()]);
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
