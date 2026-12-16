//! Template overrides from `lumivy dev` (debug builds only).
//!
//! `lumivy dev` recompiles edited `view!` templates without cargo and puts
//! them into `window.$lumivyTpl` before the app starts:
//! `{ "file:line:column:index": [html, [walk bytes], first_tag] }`.
//! This module installs the [`lumivy_view::template::__hot`] lookup that
//! hands those to `view!`.

use lumivy_view::template::__hot::{self, Override};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(inline_js = "
function tpl(k) { const t = window.$lumivyTpl; return t ? t[k] : undefined; }
export function lt_on() {
    const t = window.$lumivyTpl;
    return window.$lumivyHot === true && !!t && Object.keys(t).length > 0;
}
export function lt_html(k) { const e = tpl(k); return e ? e[0] : undefined; }
export function lt_walk(k) { const e = tpl(k); return e ? new Uint8Array(e[1]) : undefined; }
export function lt_tag(k) { const e = tpl(k); return e ? e[2] : undefined; }
")]
extern "C" {
    fn lt_on() -> bool;
    fn lt_html(k: &str) -> Option<String>;
    fn lt_walk(k: &str) -> Option<Vec<u8>>;
    fn lt_tag(k: &str) -> Option<String>;
}

/// 0: not checked yet, 1: no overrides, 2: lookup installed.
const UNCHECKED: u8 = 0;
const OFF: u8 = 1;
const ON: u8 = 2;

type Key = (&'static str, u32, u32, u32);

lumivy_core::__local_storage! {
    static STATE: Cell<u8> = const { Cell::new(UNCHECKED) };
}
thread_local! {
    static CACHE: RefCell<HashMap<Key, Option<Override>>> = RefCell::new(HashMap::new());
}

/// Called by every `view!` with compiled templates; checks the page once.
#[inline]
pub(crate) fn enable() {
    if STATE.with(|s| s.get()) != UNCHECKED {
        return;
    }
    let on = lt_on();
    STATE.with(|s| s.set(if on { ON } else { OFF }));
    if on {
        __hot::set_lookup(Some(lookup));
    }
}

fn lookup(file: &'static str, line: u32, col: u32, idx: u32) -> Option<Override> {
    let key = (file, line, col, idx);
    if let Some(hit) = CACHE.with(|c| c.borrow().get(&key).copied()) {
        return hit;
    }
    let found = fetch(&format!("{file}:{line}:{col}:{idx}"));
    CACHE.with(|c| c.borrow_mut().insert(key, found));
    found
}

fn fetch(key: &str) -> Option<Override> {
    let html = lt_html(key)?;
    let walk = lt_walk(key)?;
    let tag = lt_tag(key)?;
    Some((
        Box::leak(html.into_boxed_str()),
        Box::leak(walk.into_boxed_slice()),
        Box::leak(tag.into_boxed_str()),
    ))
}
