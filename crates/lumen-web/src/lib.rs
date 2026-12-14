//! DOM renderer. Mounts a `View` once; afterwards only signal-bound
//! text nodes and attributes are touched (one effect per binding).
//! On native targets `mount` falls back to [`lumen_view::render_to_string`]
//! so the same code path is testable without a browser.

use lumen_core::Effect;
#[cfg(not(target_arch = "wasm32"))]
use lumen_view::render_to_string;
#[cfg(target_arch = "wasm32")]
use lumen_view::AttrValue;
use lumen_view::View;
#[cfg(target_arch = "wasm32")]
use std::rc::Rc;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsCast;

/// Handles kept alive for the mounted tree's lifetime. Dropping the
/// returned `Mount` disposes all bindings (effects stop) and, on
/// wasm32, all listeners: each registration is removed before its
/// closure is released, so no handler of this mount fires after drop
/// (docs/wasm-events.md B+C). Page-lifetime listeners are expressed
/// by forgetting/owning the `Mount` itself, never an individual
/// closure.
pub struct Mount {
    _effects: Vec<Effect>,
    #[cfg(target_arch = "wasm32")]
    _listeners: Vec<ListenerGuard>,
}

/// One DOM registration, owned by `Mount`. `Drop` removes the
/// registration while `cb` is still alive; the closure field is
/// released only after that, so a dropped closure can never be
/// invoked by a surviving registration.
#[cfg(target_arch = "wasm32")]
struct ListenerGuard {
    target: web_sys::Element,
    event: &'static str,
    // Unified `FnMut(Event)` signature: `click` ignores the event,
    // `input`/`submit` need it (target value / `prevent_default`).
    cb: wasm_bindgen::closure::Closure<dyn FnMut(web_sys::Event)>,
}

#[cfg(target_arch = "wasm32")]
impl Drop for ListenerGuard {
    fn drop(&mut self) {
        // Best-effort, never panics during teardown/unwinding.
        // Known edge (wasm-events §5): a handler dropping its own
        // Mount mid-dispatch drops this closure on-stack; verify on
        // wasm32 before relying on self-disposal.
        let _ = self
            .target
            .remove_event_listener_with_callback(self.event, self.cb.as_ref().unchecked_ref());
    }
}

#[cfg(target_arch = "wasm32")]
fn add_listener(
    el: &web_sys::Element,
    event: &'static str,
    cb: wasm_bindgen::closure::Closure<dyn FnMut(web_sys::Event)>,
    listeners: &mut Vec<ListenerGuard>,
) {
    let _ = el.add_event_listener_with_callback(event, cb.as_ref().unchecked_ref());
    listeners.push(ListenerGuard {
        target: el.clone(),
        event,
        cb,
    });
}

#[cfg(target_arch = "wasm32")]
pub fn mount(view: &View, container: &web_sys::Element) -> Mount {
    let doc = web_sys::window().unwrap().document().unwrap();
    let mut effects = Vec::new();
    let mut listeners = Vec::new();
    let nodes = build(view, &doc, &mut effects, &mut listeners);
    for n in nodes {
        let _ = container.append_child(&n);
    }
    Mount {
        _effects: effects,
        _listeners: listeners,
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn mount(view: &View, _container: &str) -> Mount {
    // Native fallback: render to string (SSR/tests). The string is
    // discarded here; callers needing it use `render_to_string`.
    let _ = render_to_string(view);
    Mount {
        _effects: Vec::new(),
    }
}

#[cfg(target_arch = "wasm32")]
fn build(
    view: &View,
    doc: &web_sys::Document,
    effects: &mut Vec<Effect>,
    listeners: &mut Vec<ListenerGuard>,
) -> Vec<web_sys::Node> {
    match view {
        View::Empty => vec![],
        View::Text(s) => vec![doc.create_text_node(s).into()],
        View::Dynamic(sig) => {
            let node = doc.create_text_node(&sig.get_untracked());
            let text = node.clone();
            effects.push(Effect::new({
                let sig = sig.clone();
                move || {
                    text.set_data(&sig.get());
                }
            }));
            vec![node.into()]
        }
        View::Fragment(children) => {
            let mut nodes = Vec::new();
            for c in children {
                nodes.extend(build(c, doc, effects, listeners));
            }
            nodes
        }
        View::Element(e) => {
            let el = doc.create_element(&e.tag).unwrap();
            for (name, value) in &e.attrs {
                match value {
                    AttrValue::Static(s) => {
                        let _ = el.set_attribute(name, s);
                    }
                    AttrValue::BoundBool(sig) => {
                        if e.tag == "dialog" && name == "open" {
                            // Modal sync only: never set/remove the
                            // `open` attribute — that would show a
                            // non-modal dialog (docs/dialog.md §5.1).
                            // Effect runs immediately at mount.
                            let el2 = el.clone();
                            effects.push(Effect::new({
                                let sig = sig.clone();
                                move || {
                                    let is_open = sig.get();
                                    if let Some(dlg) = el2.dyn_ref::<web_sys::HtmlDialogElement>() {
                                        if is_open {
                                            if !dlg.open() {
                                                let _ = dlg.show_modal();
                                            }
                                        } else if dlg.open() {
                                            dlg.close();
                                        }
                                    }
                                }
                            }));
                        } else {
                            if sig.get_untracked() {
                                let _ = el.set_attribute(name, "");
                            } else {
                                let _ = el.remove_attribute(name);
                            }
                            let el2 = el.clone();
                            let name = name.clone();
                            effects.push(Effect::new({
                                let sig = sig.clone();
                                move || {
                                    if sig.get() {
                                        let _ = el2.set_attribute(&name, "");
                                    } else {
                                        let _ = el2.remove_attribute(&name);
                                    }
                                }
                            }));
                        }
                    }
                    AttrValue::Bound(sig) => {
                        let _ = el.set_attribute(name, &sig.get_untracked());
                        let el2 = el.clone();
                        let name = name.clone();
                        effects.push(Effect::new({
                            let sig = sig.clone();
                            move || {
                                let v = sig.get();
                                let _ = el2.set_attribute(&name, &v);
                                // Also sync the value *property* (the
                                // attribute alone is only the default
                                // once dirty), guarded so an identical
                                // echo never moves the caret.
                                if name.as_str() == "value" {
                                    if let Some(input) = el2.dyn_ref::<web_sys::HtmlInputElement>()
                                    {
                                        if input.value() != v {
                                            input.set_value(&v);
                                        }
                                    } else if let Some(area) =
                                        el2.dyn_ref::<web_sys::HtmlTextAreaElement>()
                                    {
                                        if area.value() != v {
                                            area.set_value(&v);
                                        }
                                    }
                                }
                            }
                        }));
                    }
                }
            }
            if let Some(handler) = &e.on_click {
                let h: Rc<dyn Fn()> = handler.clone();
                let cb = wasm_bindgen::closure::Closure::wrap(Box::new(
                    move |_ev: web_sys::Event| h(),
                )
                    as Box<dyn FnMut(web_sys::Event)>);
                add_listener(&el, "click", cb, listeners);
            }
            if let Some(handler) = &e.on_input {
                let h: Rc<dyn Fn(String)> = handler.clone();
                let cb = wasm_bindgen::closure::Closure::wrap(Box::new(move |ev: web_sys::Event| {
                    // Read the target's value property (not
                    // InputEvent.data: misses deletions/paste).
                    if let Some(target) = ev.target() {
                        if let Some(input) = target.dyn_ref::<web_sys::HtmlInputElement>() {
                            h(input.value());
                        } else if let Some(area) = target.dyn_ref::<web_sys::HtmlTextAreaElement>()
                        {
                            h(area.value());
                        }
                    }
                })
                    as Box<dyn FnMut(web_sys::Event)>);
                add_listener(&el, "input", cb, listeners);
            }
            if let Some(handler) = &e.on_submit {
                let h: Rc<dyn Fn()> = handler.clone();
                let cb = wasm_bindgen::closure::Closure::wrap(Box::new(move |ev: web_sys::Event| {
                    ev.prevent_default();
                    h();
                })
                    as Box<dyn FnMut(web_sys::Event)>);
                add_listener(&el, "submit", cb, listeners);
            }
            for child in &e.children {
                for n in build(child, doc, effects, listeners) {
                    let _ = el.append_child(&n);
                }
            }
            vec![el.into()]
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[cfg(test)]
mod tests {
    use super::*;
    use lumen_view::el;

    #[test]
    fn native_mount_is_harmless() {
        let v = el("p").child("hi").build();
        let _m = mount(&v, "#app");
    }
}
