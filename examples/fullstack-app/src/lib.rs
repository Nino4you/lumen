//! WASM browser entry: hydrates the SSR-rendered DOM inside `#app` and
//! attaches browser history (`popstate`) to the `Scope`.

pub mod app;

#[cfg(target_arch = "wasm32")]
use lumen::Scope;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen(start)]
pub fn start() {
    let Some(window) = web_sys::window() else {
        return;
    };
    let Some(doc) = window.document() else {
        return;
    };
    let Some(container) = doc.get_element_by_id("app") else {
        return;
    };
    let initial_path = window.location().pathname().unwrap_or_else(|_| "/".into());

    let scope = Scope::new();
    let ssr = lumen::read_ssr_data();
    let (view, router, _ctx) = scope.run(|| {
        lumen::provide_ssr_data(ssr);
        app::build_app(&initial_path, true)
    });
    router.attach_popstate(scope);

    let mount = scope.run(|| {
        if container.first_element_child().is_some() {
            lumen::hydrate(&view, &container)
        } else {
            lumen::mount(&view, &container)
        }
    });
    std::mem::forget(mount);
}
