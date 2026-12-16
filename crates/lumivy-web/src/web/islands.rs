//! Browser side of islands: find `<lumivy-island>` markers, wait for their
//! strategy and hydrate each one under its own root scope.

use super::bridge;
use crate::Mount;
use lumivy_core::Transfer;
use lumivy_view::View;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(inline_js = "
let CB = null;
const PENDING = [];
function schedule(el, i) {
    const run = () => {
        if (!PENDING[i]) return;
        CB(i);
        el.setAttribute('data-hydrated', '');
    };
    const mode = el.getAttribute('data-hydrate');
    if (mode === 'idle') {
        (self.requestIdleCallback || ((f) => setTimeout(f, 1)))(run);
    } else if (mode === 'visible' && self.IntersectionObserver && el.children.length) {
        const io = new IntersectionObserver((es) => {
            if (es.some((e) => e.isIntersecting)) { io.disconnect(); run(); }
        }, { rootMargin: '200px' });
        for (const c of el.children) io.observe(c);
    } else if (mode === 'interaction') {
        const evs = ['pointerdown', 'focusin', 'keydown', 'input', 'click', 'touchstart'];
        const h = () => {
            for (const t of evs) el.removeEventListener(t, h, true);
            run();
        };
        for (const t of evs) el.addEventListener(t, h, { capture: true, passive: true });
    } else {
        run();
    }
}
export function li_init(cb) { CB = cb; }
export function li_scan() {
    let n = 0;
    for (const el of document.querySelectorAll('lumivy-island')) {
        if (el.__lumivyIsland !== undefined) continue;
        const p = el.parentElement;
        if (p && p.closest('lumivy-island')) continue;
        const i = PENDING.length;
        PENDING.push(el);
        el.__lumivyIsland = i;
        n++;
        schedule(el, i);
    }
    return n;
}
export function li_take(i) { const el = PENDING[i]; PENDING[i] = null; return el; }
export function li_attr(el, name) { const v = el.getAttribute(name); return v === null ? undefined : v; }
export function li_warn(msg) { console.warn(msg); }
")]
extern "C" {
    fn li_init(cb: &JsValue);
    fn li_scan() -> u32;
    fn li_take(i: u32) -> JsValue;
    fn li_attr(el: &JsValue, name: &str) -> Option<String>;
    fn li_warn(msg: &str);
}

type IslandFn = Rc<dyn Fn(&str) -> Option<View>>;

thread_local! {
    static REGISTRY: RefCell<Vec<(&'static str, IslandFn)>> = const { RefCell::new(Vec::new()) };
    static STARTED: Cell<bool> = const { Cell::new(false) };
}

/// The islands a page can hydrate, by name. Register every component the
/// server renders with `island`, then call [`Islands::start`].
///
/// Only registered components end up in the bundle: the static page
/// around the islands never runs in the browser.
#[must_use = "call .start() to hydrate the islands"]
pub struct Islands {
    entries: Vec<(&'static str, IslandFn)>,
    install: bool,
}

impl Default for Islands {
    fn default() -> Self {
        Self::new()
    }
}

impl Islands {
    /// A registry with the full renderer, like [`crate::hydrate`].
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            install: true,
        }
    }

    /// A registry that enables only the renderer parts the islands' views
    /// use (what the `lumivy` facade hands out).
    #[doc(hidden)]
    pub fn __lazy() -> Self {
        Self {
            entries: Vec::new(),
            install: false,
        }
    }

    /// Register `component` under `name`. Props arrive as the `Transfer`
    /// value the server passed to `island`.
    pub fn add<P: Transfer + 'static>(
        mut self,
        name: &'static str,
        component: impl Fn(P) -> View + 'static,
    ) -> Self {
        self.entries.push((
            name,
            Rc::new(move |json: &str| P::from_transfer(json).map(&component)),
        ));
        self
    }

    /// Hydrate every island on the page by its strategy. Returns how many
    /// markers were found. Calling it again (or [`rescan_islands`]) picks
    /// up markers added later, for example by streamed chunks.
    pub fn start(self) -> usize {
        if self.install {
            super::hooks::install_all();
        } else {
            super::hooks::enable_element();
        }
        REGISTRY.with(|r| r.borrow_mut().extend(self.entries));
        if !STARTED.with(|s| s.replace(true)) {
            let cb = Closure::wrap(Box::new(hydrate_one) as Box<dyn FnMut(u32)>);
            li_init(cb.as_ref());
            cb.forget();
        }
        li_scan() as usize
    }
}

/// Hydrate island markers added since the last scan. Does nothing before
/// [`Islands::start`].
pub fn rescan_islands() -> usize {
    if STARTED.with(Cell::get) {
        li_scan() as usize
    } else {
        0
    }
}

fn hydrate_one(i: u32) {
    let el = li_take(i);
    let Some(name) = li_attr(&el, "data-island") else {
        return;
    };
    let props = li_attr(&el, "data-props");
    let props = props.as_deref().unwrap_or("null");
    let build = REGISTRY.with(|r| {
        r.borrow()
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, f)| f.clone())
    });
    let Some(build) = build else {
        li_warn(&lumivy_core::__concat_string(&[
            "Lumivy: no island registered as '",
            &name,
            "', it stays static HTML",
        ]));
        return;
    };
    let root = Mount::root();
    let Some(view) = root.scope.run(|| build(props)) else {
        li_warn(&lumivy_core::__concat_string(&[
            "Lumivy: island '",
            &name,
            "' could not read its props: ",
            props,
        ]));
        return;
    };
    let container = bridge::intern_node(&el);
    super::attach_arena::<true>(&view, &container, root.scope);
    #[cfg(feature = "lens")]
    super::lens_overlay::install();
    root.forget();
}
