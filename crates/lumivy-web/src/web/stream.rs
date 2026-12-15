//! Browser glue for async boundaries: streamed chunk values, swap
//! notifications and the microtask scheduler for spawned futures.

use lumivy_core::TaskHandle;
use std::cell::{Cell, RefCell};
use std::future::Future;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(inline_js = "
let ON = null, RUN = null;
export function ls_value(k) {
    const d = window.$lumivyData;
    return (d && Object.prototype.hasOwnProperty.call(d, k)) ? d[k] : undefined;
}
export function ls_listen(cb) {
    ON = cb;
    window.$lumivyOn = (k) => ON(String(k));
}
export function ls_init_run(cb) { RUN = cb; }
export function ls_schedule() { queueMicrotask(RUN); }
")]
extern "C" {
    fn ls_value(k: &str) -> Option<String>;
    fn ls_listen(cb: &JsValue);
    fn ls_init_run(cb: &JsValue);
    fn ls_schedule();
}

type Waiter = (String, Box<dyn FnOnce()>);

thread_local! {
    static WAITERS: RefCell<Vec<Waiter>> = const { RefCell::new(Vec::new()) };
    static LISTENING: Cell<bool> = const { Cell::new(false) };
    static SCHEDULER: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn chunk_value(label: &str) -> Option<String> {
    ls_value(label)
}

fn fire(label: String) {
    let ready: Vec<Box<dyn FnOnce()>> = WAITERS.with(|w| {
        let mut w = w.borrow_mut();
        let mut out = Vec::new();
        let mut i = 0;
        while i < w.len() {
            if w[i].0 == label {
                out.push(w.swap_remove(i).1);
            } else {
                i += 1;
            }
        }
        out
    });
    for cb in ready {
        cb();
    }
}

pub(super) fn on_chunk(label: &str, cb: Box<dyn FnOnce()>) {
    if !LISTENING.with(|l| l.replace(true)) {
        let listener = Closure::wrap(Box::new(fire) as Box<dyn FnMut(String)>);
        ls_listen(listener.as_ref());
        listener.forget();
    }
    WAITERS.with(|w| w.borrow_mut().push((label.to_string(), cb)));
}

fn schedule() {
    ls_schedule();
}

/// Spawn a future on the browser microtask queue.
pub fn spawn_local(fut: impl Future<Output = ()> + 'static) -> TaskHandle {
    if !SCHEDULER.with(|s| s.replace(true)) {
        let run = Closure::wrap(Box::new(|| {
            lumivy_core::task::run_until_stalled();
        }) as Box<dyn FnMut()>);
        ls_init_run(run.as_ref());
        run.forget();
        lumivy_core::task::set_scheduler(schedule);
    }
    lumivy_core::spawn_local(fut)
}
