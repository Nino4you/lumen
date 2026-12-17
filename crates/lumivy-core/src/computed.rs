use crate::runtime::{unpack_key, CompKey, ScopeKey, NONE_KEY, RT};
use crate::scope::{untrack, Scope};
use crate::signal::{signal_with_owner, Signal};

struct EvalPin<T>(Signal<T>);

impl<T> EvalPin<T> {
    #[inline]
    fn new(signal: Signal<T>) -> Self {
        signal.pin();
        Self(signal)
    }
}

impl<T> Drop for EvalPin<T> {
    #[inline]
    fn drop(&mut self) {
        self.0.unpin();
    }
}

/// A lazily-recomputed derived value. `Copy` handle; recomputes when a
/// dependency changes, then notifies its own readers only if the value changed.
pub struct Computed<T> {
    inner: Signal<T>,
    _comp: CompKey,
}

impl<T> Copy for Computed<T> {}

impl<T> Clone for Computed<T> {
    #[inline]
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: Clone + PartialEq + 'static> Computed<T> {
    #[cfg_attr(feature = "lens", track_caller)]
    pub fn new(f: impl FnMut() -> T + 'static) -> Self {
        Self::create_with_owner(None, f)
    }

    /// Create a computed explicitly owned by `scope`.
    #[cfg_attr(feature = "lens", track_caller)]
    pub fn new_in(scope: Scope, f: impl FnMut() -> T + 'static) -> Self {
        Self::create_with_owner(Some(scope.key), f)
    }

    #[cfg_attr(feature = "lens", track_caller)]
    fn create_with_owner(
        explicit_owner: Option<ScopeKey>,
        mut f: impl FnMut() -> T + 'static,
    ) -> Self {
        #[cfg(target_arch = "wasm32")]
        {
            crate::runtime::enable_run_scope_dispose_hook();
            crate::runtime::enable_comp_disposed_hook();
        }
        let owner = RT.with(|rt| explicit_owner.or_else(|| rt.resolve_owner_scope()));
        let initial = untrack(&mut f);
        let signal_owner = match owner {
            Some(sc) if RT.with(|rt| rt.is_scope_alive(sc)) => sc,
            _ => NONE_KEY,
        };
        let inner = signal_with_owner(initial, Some(signal_owner));
        #[cfg(feature = "lens")]
        let at = std::panic::Location::caller();
        // One body per branch: each branch moves `f` into its own closure.
        #[cfg(feature = "lens")]
        macro_rules! body {
            () => {
                crate::lens::wrap_run(crate::lens::RunKind::Computed, at, move || {
                    let _pin = EvalPin::new(inner);
                    let value = f();
                    if !inner.is_detached() {
                        inner.set(value);
                    }
                })
            };
        }
        #[cfg(not(feature = "lens"))]
        macro_rules! body {
            () => {
                move || {
                    let _pin = EvalPin::new(inner);
                    let value = f();
                    if !inner.is_detached() {
                        inner.set(value);
                    }
                }
            };
        }
        let comp = RT.with(|rt| {
            if let Some(sc_key) = owner {
                if !rt.is_scope_alive(sc_key) {
                    return NONE_KEY;
                }
                let key = rt.alloc_comp(body!(), true, true, sc_key);
                let (idx, gen) = unpack_key(sc_key);
                let mut scopes = rt.scopes.borrow_mut();
                if let Some(slot) = scopes.get_mut(idx) {
                    if slot.gen == gen {
                        slot.push_comp(key);
                        drop(scopes);
                        rt.run_comp(key);
                        return key;
                    }
                }
                drop(scopes);
                rt.dispose_comp(key);
                return NONE_KEY;
            }
            let key = rt.alloc_comp(body!(), true, false, NONE_KEY);
            rt.run_comp(key);
            key
        });
        Self { inner, _comp: comp }
    }

    #[inline]
    pub fn get(&self) -> T {
        self.inner.get()
    }

    /// Read without subscribing (use in event handlers).
    #[inline]
    pub fn get_untracked(&self) -> T {
        self.inner.get_untracked()
    }

    /// Borrowed tracked read, like [`Signal::with`].
    #[inline]
    pub fn with<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        self.inner.with(f)
    }

    /// Borrowed read without subscribing, like [`Signal::with_untracked`].
    #[inline]
    pub fn with_untracked<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        self.inner.with_untracked(f)
    }

    /// The inner signal: bind a `Computed` wherever a `Signal<T>` is
    /// expected. Writing through it bypasses the computed until its
    /// next recomputation.
    #[inline]
    pub fn as_signal(&self) -> Signal<T> {
        self.inner
    }
}

/// Create a derived computed signal: `let doubled = computed(move || count.get() * 2);`
#[inline]
#[cfg_attr(feature = "lens", track_caller)]
pub fn computed<T: Clone + PartialEq + 'static>(f: impl FnMut() -> T + 'static) -> Computed<T> {
    Computed::new(f)
}
