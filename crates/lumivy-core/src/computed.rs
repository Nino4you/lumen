use crate::runtime::{unpack_key, CompKey, ScopeKey, NONE_KEY, RT};
use crate::scope::{untrack, Scope};
use crate::signal::{signal, Signal};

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
    pub fn new(f: impl FnMut() -> T + 'static) -> Self {
        Self::create_with_owner(None, f)
    }

    /// Create a computed explicitly owned by `scope`.
    pub fn new_in(scope: Scope, f: impl FnMut() -> T + 'static) -> Self {
        Self::create_with_owner(Some(scope.key), f)
    }

    fn create_with_owner(
        explicit_owner: Option<ScopeKey>,
        mut f: impl FnMut() -> T + 'static,
    ) -> Self {
        #[cfg(target_arch = "wasm32")]
        {
            crate::runtime::enable_run_scope_dispose_hook();
            crate::runtime::enable_comp_disposed_hook();
        }
        let inner = signal(untrack(&mut f));
        let comp = RT.with(|rt| {
            let owner = explicit_owner.or_else(|| rt.resolve_owner_scope());
            if let Some(sc_key) = owner {
                if !rt.is_scope_alive(sc_key) {
                    return NONE_KEY;
                }
                let key = rt.alloc_comp(move || inner.set(f()), true, true, sc_key);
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
            let key = rt.alloc_comp(move || inner.set(f()), true, false, NONE_KEY);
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
pub fn computed<T: Clone + PartialEq + 'static>(f: impl FnMut() -> T + 'static) -> Computed<T> {
    Computed::new(f)
}
