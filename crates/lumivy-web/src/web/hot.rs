//! Session storage for `lumivy dev` state that survives reloads.

use wasm_bindgen::prelude::*;

#[wasm_bindgen(inline_js = "
export function lh_on() { return window.$lumivyHot === true; }
export function lh_get(k) {
    try { const v = sessionStorage.getItem('lumivy:hot:' + k); return v === null ? undefined : v; }
    catch (e) { return undefined; }
}
export function lh_set(k, v) { try { sessionStorage.setItem('lumivy:hot:' + k, v); } catch (e) {} }
")]
extern "C" {
    fn lh_on() -> bool;
    fn lh_get(k: &str) -> Option<String>;
    fn lh_set(k: &str, v: &str);
}

/// `true` when the page is served by `lumivy dev`.
pub fn enabled() -> bool {
    lh_on()
}

pub fn get(key: &str) -> Option<String> {
    lh_get(key)
}

pub fn set(key: &str, value: &str) {
    lh_set(key, value);
}
