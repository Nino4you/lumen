use crate::attr::{merge_class_attr, AttrValue, NodeRef};
use crate::convert::__view_convert;
use crate::event::{Event, EventHandler};
use crate::view::{Element, View};
use lumivy_core::Signal;
use std::fmt;
use std::rc::Rc;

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
    #[cfg(feature = "lens")]
    origin: lumivy_core::lens::Origin,
}

#[cfg_attr(feature = "lens", track_caller)]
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
        #[cfg(feature = "lens")]
        origin: lumivy_core::lens::Origin::caller(),
    }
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
                let old = std::mem::replace(&mut self.attrs[idx].1, AttrValue::Omitted);
                self.attrs[idx].1 = merge_class_attr(old, value);
                return self;
            }
        }
        self.attrs.push((name.to_string(), value));
        self
    }

    /// Set a reactive optional attribute from a closure returning `Option<R>`.
    /// `Some(v)` sets `name="v"`; `None` omits or removes the attribute.
    pub fn attr_opt<F, R>(self, name: &str, f: F) -> Self
    where
        F: Fn() -> Option<R> + 'static,
        R: fmt::Display,
    {
        self.attr(name, AttrValue::dynamic_option(f))
    }

    pub fn class(mut self, cls: &str) -> Self {
        // Merge into a single class attribute: readable at call sites,
        // one DOM write at render time.
        if let Some(idx) = self.attrs.iter().position(|(n, _)| n == "class") {
            let old = std::mem::replace(&mut self.attrs[idx].1, AttrValue::Omitted);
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
            #[cfg(feature = "lens")]
            origin: Some(self.origin),
        })
    }
}
