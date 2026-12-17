//! Chunk loader for split builds (`lumivy build --split`). A chunk is a
//! WebAssembly module that shares the app's memory, table and globals. The
//! loader instantiates it once and puts the requested entry function into
//! the function table, so Rust can call it through a function pointer.
//!
//! Loads are rare, so the state lives in JS: Rust asks for a load id, polls
//! its state, and JS calls the exported `__lumivy_chunk_ready` to wake every
//! waiting load when any of them finishes.

use lumivy_core::{__Buf, __FastCell};
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll, Waker};
use wasm_bindgen::prelude::*;

#[wasm_bindgen(inline_js = "
const CHUNKS = new Map();
const READY = new Map();
const LOADS = new Map();
const STATE = [];
const ERROR = [];
const REF = [];
const FREE = [];
const BASE = new URL('../../', import.meta.url);
const DEC = new TextDecoder();
let BUILD = '';
export function ls_set_build(id) { BUILD = id; }
function chunk_build(buf, chunk) {
    const u8 = new Uint8Array(buf);
    if (u8.length < 8 || u8[0] !== 0 || u8[1] !== 0x61 || u8[2] !== 0x73 || u8[3] !== 0x6d) {
        throw new Error('chunk `' + chunk + '` is not a wasm module');
    }
    let off = 8;
    const leb = () => {
        let value = 0, shift = 0, b;
        do {
            if (off >= u8.length) throw new Error('truncated wasm section');
            b = u8[off++];
            value |= (b & 0x7f) << shift;
            shift += 7;
        } while (b & 0x80);
        return value >>> 0;
    };
    while (off < u8.length) {
        const id = u8[off++];
        const size = leb();
        const end = off + size;
        if (end > u8.length) throw new Error('truncated wasm section');
        if (id === 0) {
            const nameLen = leb();
            const nameEnd = off + nameLen;
            if (nameEnd <= end && DEC.decode(u8.subarray(off, nameEnd)) === 'lumivy-build') {
                return DEC.decode(u8.subarray(nameEnd, end));
            }
        }
        off = end;
    }
    return '';
}
function imports(exports, table) {
    return { main: Object.assign({ __lumivy_table: table }, exports) };
}
function alloc_state() {
    const id = FREE.length ? FREE.pop() : STATE.length;
    STATE[id] = 0;
    ERROR[id] = '';
    REF[id] = 0;
    return id;
}
function reclaim(id) {
    if (REF[id] === 0 && STATE[id] === -1) {
        STATE[id] = 0;
        ERROR[id] = '';
        FREE.push(id);
    }
}
function instantiate(chunk, exports, table) {
    let p = CHUNKS.get(chunk);
    if (!p) {
        const imp = imports(exports, table);
        const expected = BUILD;
        const promise = fetch(new URL('chunks/' + chunk + '.wasm', BASE))
            .then((r) => {
                if (!r.ok) throw new Error('HTTP ' + r.status);
                return r.arrayBuffer();
            })
            .then((buf) => {
                const tag = chunk_build(buf, chunk);
                if (!expected || tag !== expected) {
                    throw new Error('chunk `' + chunk + '` is from a different build');
                }
                return WebAssembly.instantiate(buf, imp);
            })
            .then((r) => r.instance.exports, (e) => {
                if (CHUNKS.get(chunk) === promise) CHUNKS.delete(chunk);
                return { error: String(e) };
            });
        p = promise;
        CHUNKS.set(chunk, p);
        p.then((ex) => { if (!ex.error) READY.set(chunk, ex); });
    }
    return p;
}
export function ls_load(chunk, entry, exports, table) {
    const key = chunk + '\\0' + entry;
    const known = LOADS.get(key);
    if (known !== undefined) {
        REF[known]++;
        return known;
    }
    const id = alloc_state();
    REF[id] = 1;
    LOADS.set(key, id);
    const settle = (ex) => {
        const f = ex[entry];
        try {
            if (!f) throw new Error(ex.error || 'no export ' + entry);
            STATE[id] = table.grow(1, f);
        } catch (e) {
            STATE[id] = -1;
            ERROR[id] = 'chunk `' + chunk + '`: ' + e;
            LOADS.delete(key);
            reclaim(id);
        }
    };
    const ready = READY.get(chunk);
    if (ready && ready[entry]) {
        settle(ready);
        return id;
    }
    const own = exports[entry];
    (own ? Promise.resolve({ [entry]: own }) : instantiate(chunk, exports, table)).then((ex) => {
        settle(ex);
        exports.__lumivy_chunk_ready();
    });
    return id;
}
export function ls_drop(id) {
    if (!(REF[id] > 0)) return;
    REF[id]--;
    reclaim(id);
}
export function ls_state(id) { return STATE[id]; }
export function ls_error(id) { return ERROR[id] || ''; }
export function ls_preload(chunk, exports, table) { instantiate(chunk, exports, table); }
let WATCHING = false;
export function ls_watch_preload(exports, table) {
    if (WATCHING) return;
    WATCHING = true;
    const seen = new WeakSet();
    const preload = (el) => {
        if (!el || el.isConnected === false) return;
        const chunk = el.getAttribute && el.getAttribute('data-lumivy-preload');
        if (!chunk) return;
        if (io) io.unobserve(el);
        ls_preload(chunk, exports, table);
    };
    const io = typeof IntersectionObserver === 'function' ? new IntersectionObserver((entries) => {
        for (const e of entries) if (e.isIntersecting) preload(e.target);
    }) : null;
    const watch = (el) => {
        if (seen.has(el)) return;
        seen.add(el);
        if (io) io.observe(el);
    };
    const scan = (root) => {
        if (!root || root.nodeType !== 1) return;
        if (root.matches && root.matches('[data-lumivy-preload]')) watch(root);
        if (root.querySelectorAll) for (const el of root.querySelectorAll('[data-lumivy-preload]')) watch(el);
    };
    const unwatch = (root) => {
        if (!root || root.nodeType !== 1) return;
        const drop = (el) => {
            seen.delete(el);
            if (io) io.unobserve(el);
        };
        if (root.matches && root.matches('[data-lumivy-preload]')) drop(root);
        if (root.querySelectorAll) for (const el of root.querySelectorAll('[data-lumivy-preload]')) drop(el);
    };
    const onHover = (ev) => {
        const t = ev.target;
        const el = t && t.closest ? t.closest('[data-lumivy-preload]') : null;
        if (el) preload(el);
    };
    document.addEventListener('mouseover', onHover, { passive: true });
    document.addEventListener('focusin', onHover, true);
    scan(document.documentElement);
    if (typeof MutationObserver === 'function') {
        new MutationObserver((mutations) => {
            for (const m of mutations) {
                for (const n of m.removedNodes) unwatch(n);
                for (const n of m.addedNodes) scan(n);
            }
        }).observe(document.documentElement, { childList: true, subtree: true });
    }
}
export function ls_chunk_wait(chunk, exports, table) {
    const key = chunk + '\\0';
    const known = LOADS.get(key);
    if (known !== undefined) { REF[known]++; return known; }
    const id = alloc_state();
    REF[id] = 1;
    LOADS.set(key, id);
    if (READY.has(chunk)) { STATE[id] = 1; return id; }
    instantiate(chunk, exports, table).then((ex) => {
        if (ex.error) {
            STATE[id] = -1;
            ERROR[id] = 'chunk `' + chunk + '`: ' + ex.error;
            LOADS.delete(key);
            reclaim(id);
        } else {
            STATE[id] = 1;
        }
        exports.__lumivy_chunk_ready();
    });
    return id;
}
export function ls_route_chunks(rootId) {
    const root = document.getElementById(rootId);
    if (!root) return '';
    const out = [];
    const seen = new Set();
    for (const el of root.querySelectorAll('lumivy-route[data-lumivy-preload]')) {
        const c = el.getAttribute('data-lumivy-preload');
        if (c && !seen.has(c)) { seen.add(c); out.push(c); }
    }
    return out.join('\\n');
}
export function ls_throw_later(msg) {
    queueMicrotask(() => { throw new Error(msg); });
}
")]
extern "C" {
    fn ls_load(chunk: &str, entry: &str, exports: JsValue, table: JsValue) -> u32;
    fn ls_state(id: u32) -> i32;
    fn ls_drop(id: u32);
    fn ls_error(id: u32) -> String;
    fn ls_preload(chunk: &str, exports: JsValue, table: JsValue);
    fn ls_watch_preload(exports: JsValue, table: JsValue);
    fn ls_chunk_wait(chunk: &str, exports: JsValue, table: JsValue) -> u32;
    fn ls_route_chunks(root_id: &str) -> String;
    fn ls_throw_later(msg: &str);
}

lumivy_core::__local_storage! {
    static WAITING: __FastCell<__Buf<Waker>> = const { __FastCell::new(__Buf::new()) };
}

/// Called by the JS loader after a load finished.
#[no_mangle]
pub extern "C" fn __lumivy_chunk_ready() {
    let wakers = WAITING.with(|w| std::mem::take(&mut *w.borrow_mut()));
    for w in wakers {
        w.wake();
    }
}

/// Loads `entry` from `chunk` and returns its function table index.
/// The chunk is fetched once from `chunks/<chunk>.wasm` next to the app's
/// JS. If the main module still exports `entry` (a build without the
/// splitter), that export is used and nothing is fetched.
pub fn load_entry(chunk: &str, entry: &str) -> impl Future<Output = Result<u32, String>> {
    let id = ls_load(
        chunk,
        entry,
        wasm_bindgen::exports(),
        wasm_bindgen::function_table(),
    );
    EntryLoad { id }
}

/// [`load_entry`] for `#[lazy]`: a failed load throws a JS error naming the
/// chunk, since the lazy function has no error in its signature. The throw
/// runs after the poll returns so scope guards on the stack still restore.
pub async fn load_or_throw(chunk: &'static str, entry: &'static str) -> u32 {
    match load_entry(chunk, entry).await {
        Ok(index) => index,
        Err(e) => {
            ls_throw_later(&e);
            lumivy_core::task::abort_current();
            std::future::pending().await
        }
    }
}

/// Starts fetching `chunk` without waiting, for example when a link to a
/// lazy route becomes visible.
pub fn preload_chunk(chunk: &str) {
    ls_preload(
        chunk,
        wasm_bindgen::exports(),
        wasm_bindgen::function_table(),
    );
}

/// Watch `data-lumivy-preload` links in the document: load their chunk on
/// hover/focus or when the link enters the viewport.
pub fn watch_preload() {
    ls_watch_preload(wasm_bindgen::exports(), wasm_bindgen::function_table());
}

fn start_chunk_wait(chunk: &str) -> ChunkWait {
    let id = ls_chunk_wait(
        chunk,
        wasm_bindgen::exports(),
        wasm_bindgen::function_table(),
    );
    ChunkWait { id }
}

pub fn wait_chunk(chunk: &str) -> impl Future<Output = Result<(), String>> {
    start_chunk_wait(chunk)
}

/// Start all chunk loads at once and wait until every one is ready.
pub(crate) async fn wait_chunks(chunks: &[String]) -> Result<(), String> {
    let waits: Vec<ChunkWait> = chunks.iter().map(|chunk| start_chunk_wait(chunk)).collect();
    for wait in waits {
        wait.await?;
    }
    Ok(())
}

pub(crate) fn route_chunks(root_id: &str) -> Vec<String> {
    ls_route_chunks(root_id)
        .split('\n')
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

pub(crate) fn throw_later(msg: &str) {
    ls_throw_later(msg);
}

struct ChunkWait {
    id: u32,
}

impl Future for ChunkWait {
    type Output = Result<(), String>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        match ls_state(self.id) {
            0 => {
                WAITING.with(|w| w.borrow_mut().push(cx.waker().clone()));
                Poll::Pending
            }
            -1 => Poll::Ready(Err(ls_error(self.id))),
            _ => Poll::Ready(Ok(())),
        }
    }
}

impl Drop for ChunkWait {
    fn drop(&mut self) {
        ls_drop(self.id);
    }
}

struct EntryLoad {
    id: u32,
}

impl Future for EntryLoad {
    type Output = Result<u32, String>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        match ls_state(self.id) {
            0 => {
                WAITING.with(|w| w.borrow_mut().push(cx.waker().clone()));
                Poll::Pending
            }
            -1 => Poll::Ready(Err(ls_error(self.id))),
            index => Poll::Ready(Ok(index as u32)),
        }
    }
}

impl Drop for EntryLoad {
    fn drop(&mut self) {
        ls_drop(self.id);
    }
}
