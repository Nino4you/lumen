//! Browser integration (WASM only): pushState navigation + popstate.
//! Uses a tiny inline JS shim instead of `web-sys`, so routed apps do not
//! link `js-sys`.

use crate::guard::NavOutcome;
use crate::router::Router;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(inline_js = "
export function lr_path() { return location.pathname; }
export function lr_go(replace, url) { replace ? history.replaceState(null, '', url) : history.pushState(null, '', url); }
export function lr_listen(on, cb) { on ? addEventListener('popstate', cb) : removeEventListener('popstate', cb); }
")]
extern "C" {
    fn lr_path() -> String;
    fn lr_go(replace: bool, url: &str);
    fn lr_listen(on: bool, cb: &JsValue);
}

pub(crate) fn current_path() -> String {
    lr_path()
}

pub(crate) fn listen(on: bool, cb: &JsValue) {
    lr_listen(on, cb);
}

pub fn navigate_browser(router: &Router, path: &str) {
    if let NavOutcome::Allowed(final_path) = router.plan_navigate(path) {
        lr_go(false, &final_path);
        router.current.set(final_path);
    }
}

pub fn on_popstate(router: Router) -> Closure<dyn FnMut()> {
    let cb = Closure::wrap(Box::new(move || {
        let p = lr_path();
        let from = router.current.get_untracked();
        match router.plan_navigate(&p) {
            NavOutcome::Allowed(final_path) => {
                if final_path != p {
                    lr_go(true, &final_path);
                }
                router.current.set(final_path);
            }
            _ => lr_go(true, &from),
        }
    }) as Box<dyn FnMut()>);
    lr_listen(true, cb.as_ref());
    cb // keep alive at the call site
}
