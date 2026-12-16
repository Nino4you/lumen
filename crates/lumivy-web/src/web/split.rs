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
const ENTRIES = new Map();
const STATE = [];
const ERROR = [];
const BASE = new URL('../../', import.meta.url);
function imports(exports, table) {
    return { main: Object.assign({ __lumivy_table: table }, exports) };
}
function instantiate(chunk, exports, table) {
    let p = CHUNKS.get(chunk);
    if (!p) {
        const res = fetch(new URL('chunks/' + chunk + '.wasm', BASE)).then((r) => {
            if (!r.ok) throw new Error('HTTP ' + r.status);
            return r;
        });
        const imp = imports(exports, table);
        p = (WebAssembly.instantiateStreaming
            ? WebAssembly.instantiateStreaming(res, imp)
            : res.then((r) => r.arrayBuffer()).then((b) => WebAssembly.instantiate(b, imp))
        ).then((r) => r.instance.exports, (e) => ({ error: String(e) }));
        CHUNKS.set(chunk, p);
    }
    return p;
}
export function ls_load(chunk, entry, exports, table) {
    const id = STATE.length;
    const known = ENTRIES.get(entry);
    STATE.push(known || 0);
    if (known) return id;
    const own = exports[entry];
    (own ? Promise.resolve({ [entry]: own }) : instantiate(chunk, exports, table)).then((ex) => {
        const f = ex[entry];
        try {
            if (!f) throw new Error(ex.error || 'no export ' + entry);
            const index = ENTRIES.get(entry) || table.grow(1, f);
            ENTRIES.set(entry, index);
            STATE[id] = index;
        } catch (e) {
            STATE[id] = -1;
            ERROR[id] = 'chunk `' + chunk + '`: ' + e;
        }
        exports.__lumivy_chunk_ready();
    });
    return id;
}
export function ls_state(id) { return STATE[id]; }
export function ls_error(id) { return ERROR[id] || ''; }
export function ls_preload(chunk, exports, table) { instantiate(chunk, exports, table); }
")]
extern "C" {
    fn ls_load(chunk: &str, entry: &str, exports: JsValue, table: JsValue) -> u32;
    fn ls_state(id: u32) -> i32;
    fn ls_error(id: u32) -> String;
    fn ls_preload(chunk: &str, exports: JsValue, table: JsValue);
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

/// Loads `entry` from `chunk` and returns its function table index. An
/// entry loaded before is ready on the first poll.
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
/// chunk, since the lazy function has no error in its signature.
pub async fn load_or_throw(chunk: &'static str, entry: &'static str) -> u32 {
    match load_entry(chunk, entry).await {
        Ok(index) => index,
        Err(e) => wasm_bindgen::throw_str(&e),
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
