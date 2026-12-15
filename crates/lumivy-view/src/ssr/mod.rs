mod buf;
mod escape;
mod writer;

pub use writer::render_to_writer;

use crate::attr::{is_aria_bool_attr, AttrValue};
use crate::text::DynamicText;
use crate::view::{Element, View};
use buf::{estimate_capacity, HtmlSink, SsrBuf, SSR_STACK_CAP};
use escape::is_void_tag;
use lumivy_core::untrack;
use std::cell::RefCell;
use std::future::Future;
use std::mem::MaybeUninit;
use std::pin::Pin;

pub(crate) type PendingFuture = (usize, Pin<Box<dyn Future<Output = View>>>);

#[derive(Default)]
pub(crate) struct StreamCtx {
    pub(crate) pending: Vec<PendingFuture>,
}

fn push_usize_sink<S: HtmlSink>(out: &mut S, mut n: usize) {
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    loop {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    out.push_str(unsafe { std::str::from_utf8_unchecked(&buf[i..]) });
}

#[inline]
fn render_bool_attr<S: HtmlSink>(name: &str, on: bool, out: &mut S) {
    if is_aria_bool_attr(name) {
        out.push_byte(b' ');
        out.push_str(name);
        out.push_str(if on { "=\"true\"" } else { "=\"false\"" });
    } else if on {
        out.push_byte(b' ');
        out.push_str(name);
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
        AttrValue::DynamicBool(f) => {
            render_bool_attr(name, untrack(|| f()), out);
        }
        AttrValue::StaticBool(on) => {
            render_bool_attr(name, *on, out);
        }
        AttrValue::DynamicOption(f) => {
            if let Some(s) = untrack(|| f()) {
                out.push_byte(b' ');
                out.push_str(name);
                out.push_str("=\"");
                out.escape_str(&s);
                out.push_byte(b'"');
            }
        }
        AttrValue::Omitted => {}
        _ => {}
    }
}

#[cold]
#[inline(never)]
pub(super) fn dyn_attr_string(dt: &DynamicText) -> String {
    dt.to_string_untracked()
}

lumivy_core::__local_storage! {
    // `value` of the `<select>` being rendered. HTML ignores a `value`
    // attribute on `<select>`, so SSR marks the first matching `<option>`.
    static SSR_SELECT_VALUE: RefCell<Option<String>> = const { RefCell::new(None) };
}

// Sets the wanted option value for a `<select>` subtree; restores on drop.
pub(super) struct SelectScope(Option<String>);

impl SelectScope {
    #[cold]
    pub(super) fn enter(e: &Element) -> Self {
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
pub(super) fn ssr_option_selected(e: &Element) -> bool {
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

#[inline]
fn render_element_with_attrs<S: HtmlSink>(e: &Element, out: &mut S, ctx: &mut Option<StreamCtx>) {
    out.push_open_tag_start(&e.tag);
    let tag_len = e.tag.len();
    let is_textarea = tag_len == 8 && e.tag == "textarea";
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
            if matches!(value, AttrValue::Omitted) {
                continue;
            }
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
                AttrValue::DynamicOption(f) => {
                    if let Some(s) = untrack(|| f()) {
                        if !s.is_empty() {
                            out.escape_str(&s);
                            has_any = true;
                        }
                    }
                }
                AttrValue::BoundBool(_)
                | AttrValue::DynamicBool(_)
                | AttrValue::StaticBool(_)
                | AttrValue::Omitted => {}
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
            if matches!(value, AttrValue::Omitted) {
                continue;
            }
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
                AttrValue::DynamicOption(f) => {
                    if let Some(s) = untrack(|| f()) {
                        if !s.is_empty() {
                            out.escape_str(&s);
                            has_any = true;
                            ends_semi = s.trim_end().ends_with(';');
                        }
                    }
                }
                AttrValue::BoundBool(_)
                | AttrValue::DynamicBool(_)
                | AttrValue::StaticBool(_)
                | AttrValue::Omitted => {}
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
                render_bool_attr(name, sig.get_untracked(), out);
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
            AttrValue::Omitted => {}
            AttrValue::Dynamic(_)
            | AttrValue::DynamicBool(_)
            | AttrValue::StaticBool(_)
            | AttrValue::DynamicOption(_) => {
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

    if tag_len == 6 && e.tag == "option" && ssr_option_selected(e) {
        out.push_str(" selected");
    }
    out.push_byte(b'>');
    if !is_void_tag(&e.tag) {
        let _select = (tag_len == 6 && e.tag == "select").then(|| SelectScope::enter(e));
        if let Some(value) = textarea_value {
            if let Some(s) = value.text_untracked() {
                out.push_byte(b'\n');
                out.escape_str(&s);
            }
        }
        for c in &e.children {
            match c {
                View::StaticText(s) => out.escape_str(s),
                View::Text(s) => out.escape_str(s),
                View::Dynamic(sig) => sig.with_untracked(|s| out.escape_str(s)),
                View::Empty => {}
                _ => render_into_sink_with(c, out, ctx),
            }
            if out.has_error() {
                return;
            }
        }
        out.push_close_tag(&e.tag);
    }
}

fn render_into_sink_with<S: HtmlSink>(view: &View, out: &mut S, ctx: &mut Option<StreamCtx>) {
    match view {
        View::Empty => {}
        View::Text(s) => out.escape_str(s),
        View::StaticText(s) => out.escape_str(s),
        View::Dynamic(sig) => sig.with_untracked(|s| out.escape_str(s)),
        View::DynamicText(dt) => out.write_dt(dt),
        View::DynamicView(dv) => {
            let sub = dv.build_untracked();
            render_into_sink_with(&sub, out, ctx);
        }
        View::Show(sv) => {
            let branch = sv.eval_cond_untracked();
            let sub = untrack(|| sv.build_branch(branch));
            render_into_sink_with(&sub, out, ctx);
        }
        View::KeyedList(kl) => {
            kl.for_each_ssr(&mut |row_view| {
                if !out.has_error() {
                    render_into_sink_with(&row_view, out, ctx);
                }
            });
        }
        View::Portal { child, .. } => {
            render_into_sink_with(child, out, ctx);
        }
        View::Fragment(children) => {
            for c in children {
                render_into_sink_with(c, out, ctx);
                if out.has_error() {
                    return;
                }
            }
        }
        View::Template(t) => {
            out.push_str(t.html);
        }
        View::AsyncSuspense(s) => {
            let streaming = ctx.is_some();
            if streaming {
                out.push_str("<!--lumivy:b:");
                push_usize_sink(out, s.id());
                out.push_str("-->");
            }
            let fallback = s.fallback();
            render_into_sink_with(&fallback, out, ctx);
            if streaming {
                out.push_str("<!--/lumivy:b:");
                push_usize_sink(out, s.id());
                out.push_str("-->");
                if let Some((id, future)) = s.take_future() {
                    if let Some(ctx) = ctx.as_mut() {
                        ctx.pending.push((id, future));
                    }
                }
            }
        }
        View::Element(e) => {
            if e.attrs.is_empty() && e.dyn_classes.is_empty() && e.dyn_styles.is_empty() {
                let tag = e.tag.as_str();
                if tag.len() == 6 && (tag == "option" || tag == "select") {
                    render_element_with_attrs(e, out, ctx);
                    return;
                }
                out.push_open_tag_simple(tag);
                if !is_void_tag(tag) {
                    for c in &e.children {
                        match c {
                            View::StaticText(s) => out.escape_str(s),
                            View::Text(s) => out.escape_str(s),
                            View::Dynamic(sig) => sig.with_untracked(|s| out.escape_str(s)),
                            View::Empty => {}
                            _ => render_into_sink_with(c, out, ctx),
                        }
                        if out.has_error() {
                            return;
                        }
                    }
                    out.push_close_tag(tag);
                }
                return;
            }
            render_element_with_attrs(e, out, ctx);
        }
    }
}

fn render_into_sink<S: HtmlSink>(view: &View, out: &mut S) {
    render_into_sink_with(view, out, &mut None);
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

/// Render the streaming shell with boundary markers and take its pending
/// futures for the async writer.
pub(crate) fn render_streaming_shell(view: &View) -> (String, Vec<PendingFuture>) {
    let mut stack: [MaybeUninit<u8>; SSR_STACK_CAP] =
        [const { MaybeUninit::uninit() }; SSR_STACK_CAP];
    let mut buf = SsrBuf::new(stack.as_mut_ptr() as *mut u8);
    let mut ctx = Some(StreamCtx::default());
    render_into_sink_with(view, &mut buf, &mut ctx);
    let pending = ctx.map(|c| c.pending).unwrap_or_default();
    (buf.into_string(), pending)
}
