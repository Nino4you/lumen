#[cfg(target_arch = "wasm32")]
use crate::browser;
use crate::encoding::{parse_query, percent_decode_cow};
use crate::guard::{GuardDecision, Guards, NavOutcome, NavRequest, NavReset, MAX_REDIRECTS};
use crate::route::{specificity_cmp, Route, StackSegs};
use crate::trie::{RouteTrie, StreamOutcome, MAX_STREAM_PARAMS};
use crate::Params;
use lumivy_core::{signal, Scope, Signal};
use lumivy_view::{dyn_view, el, View};
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::mem::MaybeUninit;
use std::rc::Rc;

/// A route table. `resolve` returns the most specific matching pattern
/// (see `specificity_cmp`) + params.
///
/// Guards live behind `Rc<RefCell<_>>` so registration takes `&self` and
/// cloned `Router` handles (e.g. inside `link`/`nav_link`) share them.
#[derive(Clone)]
pub struct Router {
    routes: Rc<Vec<Route>>,
    trie: Rc<RouteTrie>,
    pub current: Signal<String>,
    guards: Rc<RefCell<Guards>>,
    navigating: Rc<Cell<bool>>,
}

impl Router {
    pub fn new(patterns: &[&str]) -> Self {
        Self::with_path(patterns, &current_browser_path())
    }

    /// Router starting at `initial` instead of the browser path (tests/SSR).
    pub fn with_path(patterns: &[&str], initial: &str) -> Self {
        let mut routes: Vec<Route> = patterns.iter().map(|p| Route::new(p)).collect();
        // Most specific first; stable sort keeps registration order on ties.
        routes.sort_by(|a, b| specificity_cmp(b, a));
        let trie = Rc::new(RouteTrie::build(&routes));
        Self {
            routes: Rc::new(routes),
            trie,
            current: signal(initial.to_string()),
            guards: Rc::new(RefCell::new(Guards::default())),
            navigating: Rc::new(Cell::new(false)),
        }
    }

    pub fn resolve(&self, path: &str) -> Option<(String, Params)> {
        let mut captured = [("", false); MAX_STREAM_PARAMS];
        match self.trie.resolve_stream(path, &mut captured) {
            StreamOutcome::Miss => None,
            StreamOutcome::Hit {
                route_idx,
                param_count,
            } => {
                let r = &self.routes[route_idx as usize];
                let params = if param_count == 0 {
                    Params::new()
                } else {
                    r.extract_params_captured(&captured[..param_count])
                };
                Some((r.pattern.clone(), params))
            }
            StreamOutcome::Fallback => {
                let segs = StackSegs::parse(path);
                let have = segs.as_slice();
                let route_idx = self.trie.resolve_segs(0, have, 0)?;
                let r = &self.routes[route_idx as usize];
                Some((r.pattern.clone(), r.extract_params(have)))
            }
        }
    }

    /// Zero-allocation pattern match: returns the winning route pattern without
    /// cloning the pattern string or allocating a `Params` map.
    #[inline]
    pub fn match_pattern(&self, path: &str) -> Option<&str> {
        let mut captured = [("", false); MAX_STREAM_PARAMS];
        match self.trie.resolve_stream(path, &mut captured) {
            StreamOutcome::Miss => None,
            StreamOutcome::Hit { route_idx, .. } => {
                Some(self.routes[route_idx as usize].pattern.as_str())
            }
            StreamOutcome::Fallback => {
                let segs = StackSegs::parse(path);
                let have = segs.as_slice();
                let route_idx = self.trie.resolve_segs(0, have, 0)?;
                Some(self.routes[route_idx as usize].pattern.as_str())
            }
        }
    }

    /// Zero-allocation parameterized route dispatch: invokes `f(pattern, params)`
    /// with borrowed parameter slices (percent-decoding only when `%` appears).
    #[inline]
    pub fn resolve_with<'a, R>(
        &'a self,
        path: &'a str,
        f: impl FnOnce(&'a str, &[(&'a str, Cow<'a, str>)]) -> R,
    ) -> Option<R> {
        let mut captured = [("", false); MAX_STREAM_PARAMS];
        match self.trie.resolve_stream(path, &mut captured) {
            StreamOutcome::Miss => None,
            StreamOutcome::Hit {
                route_idx,
                param_count,
            } => {
                let r = &self.routes[route_idx as usize];
                if param_count == 0 {
                    return Some(f(r.pattern.as_str(), &[]));
                }
                let mut stack_params: [MaybeUninit<(&'a str, Cow<'a, str>)>; MAX_STREAM_PARAMS] =
                    [const { MaybeUninit::uninit() }; MAX_STREAM_PARAMS];
                for i in 0..param_count {
                    let (raw, has_pct) = captured[i];
                    let val = if has_pct {
                        percent_decode_cow(raw)
                    } else {
                        Cow::Borrowed(raw)
                    };
                    stack_params[i].write((r.param_names[i].as_ref(), val));
                }
                struct DropParams<'a> {
                    buf: [MaybeUninit<(&'a str, Cow<'a, str>)>; MAX_STREAM_PARAMS],
                    len: usize,
                }
                impl Drop for DropParams<'_> {
                    fn drop(&mut self) {
                        for item in &mut self.buf[..self.len] {
                            unsafe { item.assume_init_drop() };
                        }
                    }
                }
                let guard = DropParams {
                    buf: stack_params,
                    len: param_count,
                };
                let slice = unsafe {
                    std::slice::from_raw_parts(
                        guard.buf.as_ptr() as *const (&'a str, Cow<'a, str>),
                        param_count,
                    )
                };
                Some(f(r.pattern.as_str(), slice))
            }
            StreamOutcome::Fallback => {
                let segs = StackSegs::parse(path);
                let have = segs.as_slice();
                let route_idx = self.trie.resolve_segs(0, have, 0)?;
                let r = &self.routes[route_idx as usize];
                Some(r.with_params(have, f))
            }
        }
    }

    /// Resolve `self.current` without cloning the path string first.
    /// Subscribes if called inside an `Effect` or `Computed`.
    pub fn resolve_current(&self) -> Option<(String, Params)> {
        self.current.with(|p| self.resolve(p))
    }

    /// Register a global guard: runs for every hop of every attempt, in
    /// registration order, before any per-pattern guards. Takes `&self`.
    pub fn add_guard(&self, guard: impl Fn(&NavRequest<'_>) -> GuardDecision + 'static) {
        self.guards.borrow_mut().global.push(Rc::new(guard));
    }

    /// Register a guard for one resolved pattern (matched by equality
    /// with the pattern `resolve` returns, so it follows specificity
    /// priority). Runs after all global guards, in registration order.
    /// A pattern not in the route table is inert.
    pub fn add_route_guard(
        &self,
        pattern: &str,
        guard: impl Fn(&NavRequest<'_>) -> GuardDecision + 'static,
    ) {
        self.guards
            .borrow_mut()
            .by_pattern
            .entry(pattern.to_string())
            .or_default()
            .push(Rc::new(guard));
    }

    pub(crate) fn plan_navigate(&self, to: &str) -> NavOutcome {
        if self.navigating.get() {
            return NavOutcome::Blocked;
        }
        self.navigating.set(true);
        let _reset = NavReset(&self.navigating);
        let from = self.current.get_untracked();
        let mut chain: Vec<String> = vec![to.to_string()];
        let mut target = to.to_string();
        loop {
            let (pattern, params) = match self.resolve(&target) {
                Some((p, params)) => (Some(p), params),
                None => (None, Params::new()),
            };
            let (global, routed) = {
                let guards = self.guards.borrow();
                let routed = pattern
                    .as_deref()
                    .and_then(|p| guards.by_pattern.get(p))
                    .cloned()
                    .unwrap_or_default();
                (guards.global.clone(), routed)
            };
            let query = parse_query(target.split_once('?').map(|(_, q)| q).unwrap_or(""));
            let req = NavRequest {
                from: &from,
                to: &target,
                pattern,
                params,
                query,
            };
            let mut redirect: Option<String> = None;
            for guard in global.iter().chain(routed.iter()) {
                match guard(&req) {
                    GuardDecision::Allow => {}
                    GuardDecision::Block => return NavOutcome::Blocked,
                    GuardDecision::Redirect(next) => {
                        redirect = Some(next);
                        break;
                    }
                }
            }
            match redirect {
                None => return NavOutcome::Allowed(target),
                Some(next) => {
                    if chain.contains(&next) || chain.len() > MAX_REDIRECTS {
                        return NavOutcome::RedirectLoop;
                    }
                    chain.push(next.clone());
                    target = next;
                }
            }
        }
    }

    /// Guarded navigation (memory mode): plan, then exactly one
    /// `current.set(final)` on `Allowed`.
    pub fn try_navigate(&self, to: &str) -> NavOutcome {
        match self.plan_navigate(to) {
            NavOutcome::Allowed(final_path) => {
                self.current.set(final_path.clone());
                NavOutcome::Allowed(final_path)
            }
            other => other,
        }
    }

    /// Navigate (memory mode), guarded: delegates to [`Router::try_navigate`].
    pub fn navigate(&self, path: &str) {
        let _ = self.try_navigate(path);
    }

    /// Navigate and synchronize browser `history.pushState` on `wasm32`
    /// (on native behaves identically to [`Router::navigate`]).
    pub fn navigate_browser(&self, path: &str) {
        #[cfg(target_arch = "wasm32")]
        browser::navigate_browser(self, path);
        #[cfg(not(target_arch = "wasm32"))]
        self.navigate(path);
    }

    /// Register the `popstate` browser history listener inside `scope`,
    /// automatically removing the listener when `scope` is disposed.
    /// No-op on non-`wasm32` targets.
    pub fn attach_popstate(&self, scope: Scope) {
        #[cfg(target_arch = "wasm32")]
        {
            let cb = browser::on_popstate(self.clone());
            scope.on_cleanup(move || {
                browser::listen(false, cb.as_ref());
                drop(cb);
            });
        }
        #[cfg(not(target_arch = "wasm32"))]
        let _ = scope;
    }

    pub fn path(&self) -> String {
        self.current.get()
    }
}

/// SPA anchor link: renders `<a href="{to}" data-lumivy-link="">{label}</a>` and
/// navigates via `router.navigate_browser(to)` on click (preventing full page reload in `lumivy-web`).
pub fn link(router: &Router, to: &str, label: impl Into<View>) -> View {
    let r = router.clone();
    let dest = to.to_string();
    el("a")
        .attr("href", to)
        .attr("data-lumivy-link", "")
        .on_click(move || r.navigate_browser(&dest))
        .child(label.into())
        .build()
}

/// Like [`link`], toggling `active_class` (and `aria-current="page"`) reactively
/// whenever `router.current` matches `to`.
pub fn nav_link(router: &Router, to: &str, active_class: &str, label: impl Into<View>) -> View {
    let r = router.clone();
    let dest = to.to_string();
    let dest_match = dest.clone();
    let dest_aria = dest.clone();
    let cur = router.current;
    let is_active = lumivy_core::computed(move || {
        if cur.with(|p| p == &dest_aria) {
            "page".to_string()
        } else {
            String::new()
        }
    });
    el("a")
        .attr("href", to)
        .attr("data-lumivy-link", "")
        .attr("aria-current", is_active)
        .class_toggle(active_class, move || cur.with(|p| p == &dest_match))
        .on_click(move || r.navigate_browser(&dest))
        .child(label.into())
        .build()
}

/// Reactive route outlet: re-evaluates `render(router.resolve_current())` and
/// disposes the previous route's child [`Scope`] whenever `router.current` changes.
pub fn router_view(
    router: &Router,
    render: impl Fn(Option<(String, Params)>) -> View + 'static,
) -> View {
    let r = router.clone();
    dyn_view(move || render(r.resolve_current()))
}

/// In-memory history: perfect for tests, SSR, and embeddable apps.
#[derive(Clone, Copy)]
pub struct MemoryHistory {
    pub current: Signal<String>,
}

impl MemoryHistory {
    pub fn new(initial: &str) -> Self {
        Self {
            current: signal(initial.to_string()),
        }
    }
    pub fn push(&self, path: &str) {
        self.current.set(path.to_string());
    }
    pub fn back(&self) {
        // Real back stacks live in the browser; memory history keeps
        // only the current entry in this scaffold.
    }
}

#[cfg(target_arch = "wasm32")]
fn current_browser_path() -> String {
    browser::current_path()
}

#[cfg(not(target_arch = "wasm32"))]
fn current_browser_path() -> String {
    "/".to_string()
}
