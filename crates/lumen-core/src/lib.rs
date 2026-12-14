//! Fine-grained reactivity — the performance core of Lumen.
//!
//! Why not a virtual DOM? A VDOM re-renders and diffs the whole tree on
//! every change. Here, an effect reads a [`Signal`] while it runs; the
//! signal remembers that effect. When the value changes, *only* those
//! effects re-run — e.g. one text node or one attribute. Cost per update
//! is O(affected), not O(page).
//!
//! ```rust
//! use lumen_core::{signal, Effect};
//! let count = signal(0);
//! let seen = signal(String::new());
//! let _e = Effect::new({ let c = count.clone(); let s = seen.clone(); move || s.set(c.get().to_string()) });
//! count.set(41);
//! assert_eq!(seen.get(), "41");
//! ```

use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// One reactive computation (an effect body). `active=false` after disposal.
/// `is_computed` distinguishes `Computed` bodies from leaf `Effect`s:
/// computeds settle immediately during propagation, effects are queued.
pub(crate) struct Computation {
    body: RefCell<Box<dyn FnMut()>>,
    active: Cell<bool>,
    running: Cell<bool>,
    is_computed: bool,
}

// Effects are `'static` (owned `Rc`s), which is what a long-lived UI
// tree wants; the registry is keyed by pointer-as-usize for tracking.
thread_local! {
    static REGISTRY: RefCell<std::collections::HashMap<usize, Rc<Computation>>> = RefCell::new(Default::default());
    static TRACKER: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
    static BATCH_DEPTH: Cell<usize> = const { Cell::new(0) };
    static PENDING: RefCell<Vec<Rc<Computation>>> = const { RefCell::new(Vec::new()) };
    // Depth of nested Signal set/update notification loops.
    static PROPAGATION_DEPTH: Cell<usize> = const { Cell::new(0) };
    // True while a batch flush or effect flush owns settlement; nested
    // flush attempts are deferred to the outermost loop.
    static FLUSHING: Cell<bool> = const { Cell::new(false) };
    // Leaf effects queued until propagation settles (deduped).
    static EFFECT_QUEUE: RefCell<Vec<Rc<Computation>>> = const { RefCell::new(Vec::new()) };
}

fn current() -> Option<Rc<Computation>> {
    TRACKER.with(|t| {
        t.borrow()
            .last()
            .and_then(|id| REGISTRY.with(|r| r.borrow().get(id).cloned()))
    })
}

fn run_registered(comp: &Rc<Computation>) {
    if !comp.active.get() || comp.running.get() {
        return;
    }
    comp.running.set(true);
    TRACKER.with(|t| t.borrow_mut().push(Rc::as_ptr(comp) as usize));
    comp.body.borrow_mut()();
    TRACKER.with(|t| t.borrow_mut().pop());
    comp.running.set(false);
}

fn enqueue(queue: &RefCell<Vec<Rc<Computation>>>, comp: &Rc<Computation>) {
    let mut q = queue.borrow_mut();
    if !q.iter().any(|c| Rc::ptr_eq(c, comp)) {
        q.push(comp.clone());
    }
}

fn remove_pending(comp: &Rc<Computation>) {
    PENDING.with(|p| {
        p.borrow_mut().retain(|c| !Rc::ptr_eq(c, comp));
    });
}

fn notify(comp: &Rc<Computation>) {
    if comp.is_computed {
        if BATCH_DEPTH.with(|d| d.get() > 0) {
            PENDING.with(|p| enqueue(p, comp));
        } else {
            // Running now satisfies any batched entry for this computed.
            remove_pending(comp);
            run_registered(comp);
        }
        return;
    }
    // Preserve the running guard: a self-notification is dropped.
    if comp.running.get() {
        return;
    }
    if BATCH_DEPTH.with(|d| d.get() > 0) {
        PENDING.with(|p| enqueue(p, comp));
    } else if PROPAGATION_DEPTH.with(|d| d.get() > 0) || FLUSHING.with(|f| f.get()) {
        EFFECT_QUEUE.with(|q| enqueue(q, comp));
    } else {
        run_registered(comp);
    }
}

/// Drain queued leaf effects once. Effects run in queue order; sets
/// made by an effect queue further effects for this same loop.
fn flush_effects() {
    if FLUSHING.with(|f| f.get()) {
        return;
    }
    FLUSHING.with(|f| f.set(true));
    loop {
        let next = EFFECT_QUEUE.with(|q| {
            let mut q = q.borrow_mut();
            if q.is_empty() {
                None
            } else {
                Some(q.remove(0))
            }
        });
        let Some(comp) = next else { break };
        run_registered(&comp);
    }
    FLUSHING.with(|f| f.set(false));
}

/// Flush a batch: computeds first (cascading immediately), then effects.
fn flush_batch() {
    let was_flushing = FLUSHING.with(|f| f.get());
    FLUSHING.with(|f| f.set(true));
    // Run queued computeds in notification order. A computed run may
    // cascade-run a later queued computed, which removes its entry.
    loop {
        let next = PENDING.with(|p| {
            let mut p = p.borrow_mut();
            let pos = p.iter().position(|c| c.is_computed);
            pos.map(|i| p.remove(i))
        });
        let Some(comp) = next else { break };
        run_registered(&comp);
    }
    // Remaining pending entries are leaf effects; queue them after
    // every computed has settled (deduped against cascading effects).
    let pending: Vec<_> = PENDING.with(|p| std::mem::take(&mut *p.borrow_mut()));
    for comp in &pending {
        EFFECT_QUEUE.with(|q| enqueue(q, comp));
    }
    FLUSHING.with(|f| f.set(was_flushing));
    if !was_flushing && PROPAGATION_DEPTH.with(|d| d.get() == 0) {
        flush_effects();
    }
}

/// Run `f`, deferring all notifications until it returns.
/// Coalesces bursts (e.g. a store update touching many signals) into
/// one effect run per effect. At flush, computeds settle before effects.
pub fn batch(f: impl FnOnce()) {
    BATCH_DEPTH.with(|d| d.set(d.get() + 1));
    f();
    let depth = BATCH_DEPTH.with(|d| {
        let v = d.get();
        d.set(v.saturating_sub(1));
        v - 1
    });
    if depth == 0 {
        flush_batch();
    }
}

/// A reactive value. Clone is cheap (an `Rc`); clones share the value.
pub struct Signal<T> {
    value: Rc<RefCell<T>>,
    subs: Rc<RefCell<Vec<Rc<Computation>>>>,
}

impl<T> Clone for Signal<T> {
    fn clone(&self) -> Self {
        Self {
            value: self.value.clone(),
            subs: self.subs.clone(),
        }
    }
}

impl<T> Signal<T> {
    fn subscribe_current(&self) {
        if let Some(comp) = current() {
            let mut subs = self.subs.borrow_mut();
            if !subs.iter().any(|c| Rc::ptr_eq(c, &comp)) {
                subs.push(comp);
            }
        }
    }

    /// Borrowed tracked read: subscribes like [`Signal::get`], but `f`
    /// receives `&T` instead of a clone. The closure runs under the
    /// borrow — do not `set`/`update` this signal inside it.
    pub fn with<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        self.subscribe_current();
        f(&self.value.borrow())
    }

    /// Borrowed read without subscribing — like [`Signal::with`], but
    /// untracked (use in event handlers).
    pub fn with_untracked<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        f(&self.value.borrow())
    }
}

impl<T: Clone> Signal<T> {
    /// Current value. Inside an [`Effect`] this subscribes the effect.
    pub fn get(&self) -> T {
        self.subscribe_current();
        self.value.borrow().clone()
    }

    /// Read without subscribing (use in event handlers).
    pub fn get_untracked(&self) -> T {
        self.value.borrow().clone()
    }

    /// Assign and notify unconditionally. Escape hatch for
    /// `T: PartialEq` when a refresh must be forced, and the only
    /// named write (besides [`Signal::update`]) for `T` without
    /// `PartialEq`.
    pub fn set_always(&self, v: T) {
        self.assign_and_notify(v);
    }

    /// Mutate in place; always notifies, even if nothing changed.
    pub fn update(&self, f: impl FnOnce(&mut T)) {
        f(&mut self.value.borrow_mut());
        self.notify_all();
    }

    fn assign_and_notify(&self, v: T) {
        *self.value.borrow_mut() = v;
        self.notify_all();
    }

    fn notify_all(&self) {
        PROPAGATION_DEPTH.with(|d| d.set(d.get() + 1));
        let subs: Vec<_> = self.subs.borrow().clone();
        for c in subs {
            notify(&c);
        }
        let depth = PROPAGATION_DEPTH.with(|d| {
            let v = d.get();
            d.set(v.saturating_sub(1));
            v - 1
        });
        // Outermost unbatched propagation has settled: flush effects once.
        if depth == 0 && BATCH_DEPTH.with(|d| d.get() == 0) && !FLUSHING.with(|f| f.get()) {
            flush_effects();
        }
    }
}

impl<T: Clone + PartialEq> Signal<T> {
    /// Assign and notify only if `v` differs from the current value;
    /// an equal write is a no-op (compares by borrow, no clone).
    /// `NaN != NaN`, so NaN writes always notify. Force a refresh
    /// with [`Signal::set_always`]. `PartialEq` runs under a borrow:
    /// a custom `eq` must not touch this same signal.
    pub fn set(&self, v: T) {
        let equal = *self.value.borrow() == v;
        if !equal {
            self.assign_and_notify(v);
        }
    }
}

/// Create a signal: `let count = signal(0);`
pub fn signal<T>(initial: T) -> Signal<T> {
    Signal {
        value: Rc::new(RefCell::new(initial)),
        subs: Rc::new(RefCell::new(Vec::new())),
    }
}

/// A lazily-recomputed derived value. Recomputes when a dependency
/// changes, then notifies its own readers only if the value changed.
pub struct Computed<T> {
    inner: Signal<T>,
    _keep_alive: Rc<Computation>,
}

impl<T: Clone + PartialEq + 'static> Computed<T> {
    pub fn new(mut f: impl FnMut() -> T + 'static) -> Self {
        let inner = signal(f());
        // The initial run above is untracked; install a tracking effect
        // that refreshes `inner` whenever dependencies change.
        let comp = register(
            {
                let inner = inner.clone();
                let mut f = f;
                // Guarded `set`: borrowed compare, notify only on change.
                move || inner.set(f())
            },
            true,
        );
        run_registered(&comp); // subscribe to dependencies now
        Self {
            inner,
            _keep_alive: comp,
        }
    }

    pub fn get(&self) -> T {
        self.inner.get()
    }

    /// Read without subscribing (use in event handlers).
    pub fn get_untracked(&self) -> T {
        self.inner.get_untracked()
    }

    /// Borrowed tracked read, like [`Signal::with`].
    pub fn with<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        self.inner.with(f)
    }

    /// Borrowed read without subscribing, like [`Signal::with_untracked`].
    pub fn with_untracked<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        self.inner.with_untracked(f)
    }

    /// The inner signal (clone): bind a `Computed` wherever a
    /// `Signal<T>` is expected. Writing through it bypasses the
    /// computed until its next recomputation.
    pub fn as_signal(&self) -> Signal<T> {
        self.inner.clone()
    }
}

fn register(body: impl FnMut() + 'static, is_computed: bool) -> Rc<Computation> {
    let comp = Rc::new(Computation {
        body: RefCell::new(Box::new(body)),
        active: Cell::new(true),
        running: Cell::new(false),
        is_computed,
    });
    REGISTRY.with(|r| {
        r.borrow_mut()
            .insert(Rc::as_ptr(&comp) as usize, comp.clone())
    });
    comp
}

/// A running side-effect. Keeps the computation alive; dropping it
/// stops future runs (the UI renderer stores these per binding).
pub struct Effect {
    comp: Rc<Computation>,
}

impl Effect {
    pub fn new(f: impl FnMut() + 'static) -> Self {
        let comp = register(f, false);
        run_registered(&comp);
        Self { comp }
    }

    /// Stop this effect from ever running again.
    pub fn dispose(&self) {
        self.comp.active.set(false);
    }
}

impl Drop for Effect {
    fn drop(&mut self) {
        self.comp.active.set(false);
        REGISTRY.with(|r| {
            r.borrow_mut().remove(&(Rc::as_ptr(&self.comp) as usize));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effect_reruns_on_change_only_for_its_deps() {
        let a = signal(1);
        let b = signal(10);
        let seen = signal(0);
        let runs = signal(0);
        let _e = Effect::new({
            let (a, b, seen, runs) = (a.clone(), b.clone(), seen.clone(), runs.clone());
            move || {
                seen.set(a.get());
                runs.update(|n| *n += 1);
                let _ = b.get_untracked();
            }
        });
        assert_eq!(seen.get_untracked(), 1);
        b.set(99); // not a dependency
        assert_eq!(runs.get_untracked(), 1);
        a.set(2);
        assert_eq!(seen.get_untracked(), 2);
        assert_eq!(runs.get_untracked(), 2);
    }

    #[test]
    fn batch_coalesces() {
        let a = signal(0);
        let b = signal(0);
        let runs = signal(0);
        let _e = Effect::new({
            let (a, b, runs) = (a.clone(), b.clone(), runs.clone());
            move || {
                let _ = a.get() + b.get();
                runs.update(|n| *n += 1);
            }
        });
        batch(|| {
            a.set(1);
            b.set(2);
        });
        assert_eq!(runs.get_untracked(), 2); // initial + one coalesced
    }

    #[test]
    fn computed_caches_and_propagates() {
        let n = signal(2);
        let doubled = Computed::new({
            let n = n.clone();
            move || n.get() * 2
        });
        assert_eq!(doubled.get(), 4);
        n.set(5);
        assert_eq!(doubled.get(), 10);
    }

    #[test]
    fn disposed_effect_stops() {
        let s = signal(0);
        let runs = signal(0);
        let e = Effect::new({
            let (s, runs) = (s.clone(), runs.clone());
            move || {
                let _ = s.get();
                runs.update(|n| *n += 1);
            }
        });
        s.set(1);
        e.dispose();
        s.set(2);
        assert_eq!(runs.get_untracked(), 2);
    }
}
