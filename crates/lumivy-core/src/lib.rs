#![cfg_attr(doctest, doc = include_str!("../README.md"))]

//! Fine-grained reactivity — the performance core of Lumivy.
//!
//! Why not a virtual DOM? A VDOM re-renders and diffs the whole tree on
//! every change. Here, an effect reads a [`Signal`] while it runs; the
//! signal remembers that effect. When the value changes, *only* those
//! effects re-run — e.g. one text node or one attribute. Cost per update
//! is O(affected), not O(page).
//!
//! [`Signal`] and [`Computed`] are cheap `Copy` handles backed by a
//! thread-local arena, so closures never need `.clone()` boilerplate.
//! [`Scope`] provides automatic hierarchical disposal of effects,
//! computeds, and cleanup hooks.
//!
//! ```rust
//! use lumivy_core::{signal, Effect};
//! let count = signal(0);
//! let seen = signal(String::new());
//! let _e = Effect::new(move || seen.set(count.get().to_string()));
//! count.set(41);
//! assert_eq!(seen.get(), "41");
//! ```

mod computed;
mod effect;
pub mod resource;
mod runtime;
mod scope;
mod signal;
pub mod ssr_data;

pub use computed::{computed, Computed};
pub use effect::{effect, Effect};
pub use resource::{
    create_hydrated_resource, create_resource, create_resource_with_initial, Resource,
    ResourceSetter, ResourceState,
};
pub use scope::{
    batch, current_scope, provide_context, untrack, use_context, with_ssr_scope, Scope,
};
pub use signal::{signal, Signal};
pub use ssr_data::{provide_ssr_data, use_ssr_data, SsrData, SSR_DATA_SCRIPT_ID};

pub(crate) use effect::{dispose_comp_key, spawn_computation_key};
pub(crate) use runtime::CompKey;

/// Zero-overhead single-threaded static storage on non-atomic `wasm32`.
/// Eliminates `std::thread::local` machinery and TLS destructor strings.
#[cfg(all(target_arch = "wasm32", not(target_feature = "atomics")))]
#[doc(hidden)]
pub struct __WasmLocal<T>(std::cell::UnsafeCell<T>);

#[cfg(all(target_arch = "wasm32", not(target_feature = "atomics")))]
unsafe impl<T> Sync for __WasmLocal<T> {}

#[cfg(all(target_arch = "wasm32", not(target_feature = "atomics")))]
impl<T> __WasmLocal<T> {
    #[inline]
    pub const fn new(val: T) -> Self {
        Self(std::cell::UnsafeCell::new(val))
    }

    #[inline]
    pub fn with<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        f(unsafe { &*self.0.get() })
    }

    #[inline]
    pub fn try_with<R>(&self, f: impl FnOnce(&T) -> R) -> Result<R, ()> {
        Ok(f(unsafe { &*self.0.get() }))
    }
}

#[cfg(all(target_arch = "wasm32", not(target_feature = "atomics")))]
#[doc(hidden)]
#[macro_export]
macro_rules! __local_storage {
    ($vis:vis static $name:ident: $ty:ty = const { $init:expr };) => {
        $vis static $name: $crate::__WasmLocal<$ty> = $crate::__WasmLocal::new($init);
    };
}

#[cfg(not(all(target_arch = "wasm32", not(target_feature = "atomics"))))]
#[doc(hidden)]
#[macro_export]
macro_rules! __local_storage {
    ($vis:vis static $name:ident: $ty:ty = const { $init:expr };) => {
        thread_local! {
            $vis static $name: $ty = const { $init };
        }
    };
}

/// Interior-mutability cell: `RefCell` on native and debug builds; zero-panic
/// `UnsafeCell` on release single-threaded `wasm32` where borrows are strictly
/// non-reentrant and never cross user callbacks.
#[doc(hidden)]
pub struct __FastCell<T> {
    #[cfg(all(
        target_arch = "wasm32",
        not(target_feature = "atomics"),
        not(debug_assertions)
    ))]
    inner: std::cell::UnsafeCell<T>,
    #[cfg(not(all(
        target_arch = "wasm32",
        not(target_feature = "atomics"),
        not(debug_assertions)
    )))]
    inner: std::cell::RefCell<T>,
}

impl<T> __FastCell<T> {
    #[inline]
    pub const fn new(val: T) -> Self {
        Self {
            #[cfg(all(
                target_arch = "wasm32",
                not(target_feature = "atomics"),
                not(debug_assertions)
            ))]
            inner: std::cell::UnsafeCell::new(val),
            #[cfg(not(all(
                target_arch = "wasm32",
                not(target_feature = "atomics"),
                not(debug_assertions)
            )))]
            inner: std::cell::RefCell::new(val),
        }
    }

    #[inline]
    pub fn with<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        #[cfg(all(
            target_arch = "wasm32",
            not(target_feature = "atomics"),
            not(debug_assertions)
        ))]
        {
            f(unsafe { &*self.inner.get() })
        }
        #[cfg(not(all(
            target_arch = "wasm32",
            not(target_feature = "atomics"),
            not(debug_assertions)
        )))]
        {
            f(&self.inner.borrow())
        }
    }

    #[inline]
    pub fn with_mut<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        #[cfg(all(
            target_arch = "wasm32",
            not(target_feature = "atomics"),
            not(debug_assertions)
        ))]
        {
            f(unsafe { &mut *self.inner.get() })
        }
        #[cfg(not(all(
            target_arch = "wasm32",
            not(target_feature = "atomics"),
            not(debug_assertions)
        )))]
        {
            f(&mut self.inner.borrow_mut())
        }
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
        let _e = Effect::new(move || {
            seen.set(a.get());
            runs.update(|n| *n += 1);
            let _ = b.get_untracked();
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
        let _e = Effect::new(move || {
            let _ = a.get() + b.get();
            runs.update(|n| *n += 1);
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
        let doubled = Computed::new(move || n.get() * 2);
        assert_eq!(doubled.get(), 4);
        n.set(5);
        assert_eq!(doubled.get(), 10);
    }

    #[test]
    fn disposed_effect_stops() {
        let s = signal(0);
        let runs = signal(0);
        let e = Effect::new(move || {
            let _ = s.get();
            runs.update(|n| *n += 1);
        });
        s.set(1);
        e.dispose();
        s.set(2);
        assert_eq!(runs.get_untracked(), 2);
    }
}
