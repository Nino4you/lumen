//! `fetch` as a Rust future, through a small inline JS shim.

use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll, Waker};
use wasm_bindgen::prelude::*;

#[wasm_bindgen(inline_js = "
let CB = null;
const ABORT = new Map();
export function lf_init(cb) { CB = cb; }
export function lf_fetch(id, method, url, body, ctype) {
    const init = { method, credentials: 'same-origin', headers: {} };
    if (body !== undefined) { init.body = body; init.headers['content-type'] = ctype; }
    const ac = typeof AbortController !== 'undefined' ? new AbortController() : null;
    if (ac) { if (typeof ac.signal !== 'undefined') init.signal = ac.signal; ABORT.set(id, ac); }
    const done = (status, text) => { ABORT.delete(id); CB(id, status, text); };
    fetch(url, init).then(
        (r) => r.text().then((t) => done(r.status, t), (e) => done(0, String(e))),
        (e) => done(0, String(e)),
    );
}
export function lf_abort(id) {
    const ac = ABORT.get(id);
    if (ac) { ABORT.delete(id); ac.abort(); }
}
")]
extern "C" {
    fn lf_init(cb: &JsValue);
    fn lf_fetch(id: u32, method: &str, url: &str, body: Option<String>, ctype: &str);
    fn lf_abort(id: u32);
}

#[derive(Default)]
struct Slot {
    result: Option<(u16, String)>,
    waker: Option<Waker>,
    live: bool,
    gen: u32,
}

// Request ids pack the slot index (low 20 bits) and a generation, so a late
// response for an abandoned request never lands in a reused slot.
const IDX_BITS: u32 = 20;
const IDX_MASK: u32 = (1 << IDX_BITS) - 1;

fn slot_of(s: &mut [Slot], id: u32) -> Option<&mut Slot> {
    s.get_mut((id & IDX_MASK) as usize)
        .filter(|slot| slot.gen == id >> IDX_BITS)
}

thread_local! {
    static SLOTS: RefCell<Vec<Slot>> = const { RefCell::new(Vec::new()) };
    static INIT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn complete(id: u32, status: u16, text: String) {
    let waker = SLOTS.with(|s| {
        let mut s = s.borrow_mut();
        let slot = slot_of(&mut s, id)?;
        if !slot.live {
            return None;
        }
        slot.result = Some((status, text));
        slot.waker.take()
    });
    if let Some(w) = waker {
        w.wake();
    }
}

fn alloc() -> u32 {
    SLOTS.with(|s| {
        let mut s = s.borrow_mut();
        let i = match s.iter().position(|x| !x.live) {
            Some(i) => i,
            None => {
                s.push(Slot::default());
                s.len() - 1
            }
        };
        let slot = &mut s[i];
        slot.gen = (slot.gen + 1) & (u32::MAX >> IDX_BITS);
        slot.live = true;
        slot.result = None;
        slot.waker = None;
        ((slot.gen) << IDX_BITS) | i as u32
    })
}

/// A finished HTTP response.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FetchResponse {
    /// HTTP status, `0` never appears here (network errors are `Err`).
    pub status: u16,
    pub body: String,
}

struct FetchFuture {
    id: u32,
    done: bool,
}

impl Future for FetchFuture {
    type Output = Result<FetchResponse, String>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        if self.done {
            return Poll::Ready(Err("polled after completion".into()));
        }
        let out = SLOTS.with(|s| {
            let mut s = s.borrow_mut();
            let Some(slot) = slot_of(&mut s, self.id) else {
                return Poll::Ready(Err("request slot lost".into()));
            };
            match slot.result.take() {
                Some((status, body)) => {
                    slot.live = false;
                    Poll::Ready(if status == 0 {
                        Err(body)
                    } else {
                        Ok(FetchResponse { status, body })
                    })
                }
                None => {
                    slot.waker = Some(cx.waker().clone());
                    Poll::Pending
                }
            }
        });
        if out.is_ready() {
            self.done = true;
        }
        out
    }
}

impl Drop for FetchFuture {
    fn drop(&mut self) {
        if self.done {
            return;
        }
        SLOTS.with(|s| {
            if let Some(slot) = slot_of(&mut s.borrow_mut(), self.id) {
                slot.live = false;
                slot.waker = None;
                slot.result = None;
            }
        });
        lf_abort(self.id);
    }
}

/// Send an HTTP request with the browser `fetch` API and read the body as text.
pub fn fetch_text(
    method: &str,
    url: &str,
    body: Option<String>,
    content_type: &str,
) -> impl Future<Output = Result<FetchResponse, String>> {
    if !INIT.with(|i| i.replace(true)) {
        let cb = Closure::wrap(Box::new(complete) as Box<dyn FnMut(u32, u16, String)>);
        lf_init(cb.as_ref());
        cb.forget();
    }
    let id = alloc();
    lf_fetch(id, method, url, body, content_type);
    FetchFuture { id, done: false }
}
