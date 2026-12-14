//! Browser calls used by islands. On native targets (prerendering) they
//! do nothing, so islands stay plain Lumivy code.

#[cfg(target_arch = "wasm32")]
mod web {
    use wasm_bindgen::prelude::*;
    use wasm_bindgen::JsCast;

    pub fn window() -> Option<web_sys::Window> {
        web_sys::window()
    }

    pub fn root() -> Option<web_sys::Element> {
        window()?.document()?.document_element()
    }

    pub fn after_ms(ms: i32, f: impl FnOnce() + 'static) {
        if let Some(w) = window() {
            let cb = Closure::once_into_js(f);
            let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(cb.unchecked_ref(), ms);
        }
    }

    pub fn next_frame(f: impl FnOnce() + 'static) {
        if let Some(w) = window() {
            let cb = Closure::once_into_js(f);
            let _ = w.request_animation_frame(cb.unchecked_ref());
        }
    }

    pub fn now_ms() -> f64 {
        window()
            .and_then(|w| w.performance())
            .map_or(0.0, |p| p.now())
    }

    pub fn navigate(url: &str) {
        if let Some(w) = window() {
            let _ = w.location().assign(url);
        }
    }

    pub fn root_class(name: &str, on: bool) {
        if let Some(r) = root() {
            let _ = r.class_list().toggle_with_force(name, on);
        }
    }

    pub fn toggle_theme() {
        let Some(r) = root() else { return };
        let next = if r.get_attribute("data-theme").as_deref() == Some("dark") {
            "light"
        } else {
            "dark"
        };
        let _ = r.set_attribute("data-theme", next);
        if let Some(s) = window().and_then(|w| w.local_storage().ok().flatten()) {
            let _ = s.set_item("lumivy-theme", next);
        }
    }

    pub fn focus(nr: &lumivy::NodeRef) {
        let _ = lumivy::node_ref_focus(nr);
    }

    pub fn focus_id(id: &str) {
        let el = window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id(id))
            .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok());
        if let Some(el) = el {
            let _ = el.focus();
        }
    }

    pub fn scroll_into_view(id: &str) {
        let el = window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id(id));
        if let Some(el) = el {
            let opts = web_sys::ScrollIntoViewOptions::new();
            opts.set_block(web_sys::ScrollLogicalPosition::Nearest);
            el.scroll_into_view_with_scroll_into_view_options(&opts);
        }
    }

    pub fn reduced_motion() -> bool {
        window()
            .and_then(|w| {
                w.match_media("(prefers-reduced-motion: reduce)")
                    .ok()
                    .flatten()
            })
            .is_some_and(|m| m.matches())
    }
}

#[cfg(target_arch = "wasm32")]
pub use web::*;

#[cfg(not(target_arch = "wasm32"))]
mod native {
    pub fn after_ms(_ms: i32, _f: impl FnOnce() + 'static) {}
    pub fn next_frame(_f: impl FnOnce() + 'static) {}
    pub fn now_ms() -> f64 {
        0.0
    }
    pub fn navigate(_url: &str) {}
    pub fn root_class(_name: &str, _on: bool) {}
    pub fn toggle_theme() {}
    pub fn focus(_nr: &lumivy::NodeRef) {}
    pub fn focus_id(_id: &str) {}
    pub fn scroll_into_view(_id: &str) {}
    pub fn reduced_motion() -> bool {
        false
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use native::*;
