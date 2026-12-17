use crate::effect::Effect;
#[cfg(not(target_arch = "wasm32"))]
use crate::runtime::subscribe_slow;
#[cfg(all(target_arch = "wasm32", not(debug_assertions)))]
use crate::runtime::trap_wasm;
use crate::runtime::{
    drop_signal_box, SignalBox, SignalHeader, BORROW_COUNT_MASK, BORROW_MUT_BIT, BORROW_PLAIN_BIT,
    NONE_KEY, RT,
};
use crate::runtime::{ScopeKey, SIGNAL_DETACHED, SIGNAL_PIN_MASK};
use crate::scope::Scope;
use std::any::TypeId;
use std::cell::{Cell, UnsafeCell};
use std::marker::PhantomData;

/// Returns `true` only for built-in Rust primitives whose `Clone`, `PartialEq`,
/// and `Drop` cannot execute user code or re-enter the signal runtime.
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
fn is_plain_scalar<T: 'static>() -> bool {
    let tid = TypeId::of::<T>();
    tid == TypeId::of::<bool>()
        || tid == TypeId::of::<char>()
        || tid == TypeId::of::<u8>()
        || tid == TypeId::of::<u16>()
        || tid == TypeId::of::<u32>()
        || tid == TypeId::of::<u64>()
        || tid == TypeId::of::<u128>()
        || tid == TypeId::of::<usize>()
        || tid == TypeId::of::<i8>()
        || tid == TypeId::of::<i16>()
        || tid == TypeId::of::<i32>()
        || tid == TypeId::of::<i64>()
        || tid == TypeId::of::<i128>()
        || tid == TypeId::of::<isize>()
        || tid == TypeId::of::<f32>()
        || tid == TypeId::of::<f64>()
        || tid == TypeId::of::<()>()
}

#[cold]
#[inline(never)]
fn panic_already_borrowed() -> ! {
    #[cfg(all(target_arch = "wasm32", not(debug_assertions)))]
    trap_wasm();
    #[cfg(not(all(target_arch = "wasm32", not(debug_assertions))))]
    panic!("signal already borrowed")
}

#[cold]
#[inline(never)]
fn panic_already_mut_borrowed() -> ! {
    #[cfg(all(target_arch = "wasm32", not(debug_assertions)))]
    trap_wasm();
    #[cfg(not(all(target_arch = "wasm32", not(debug_assertions))))]
    panic!("signal already mutably borrowed")
}

#[cold]
#[inline(never)]
fn panic_borrow_overflow() -> ! {
    #[cfg(all(target_arch = "wasm32", not(debug_assertions)))]
    trap_wasm();
    #[cfg(not(all(target_arch = "wasm32", not(debug_assertions))))]
    panic!("signal borrow count overflow")
}

struct BorrowGuard<'a>(&'a Cell<u32>);

impl<'a> BorrowGuard<'a> {
    #[cfg_attr(not(target_arch = "wasm32"), inline(always))]
    fn new(cell: &'a Cell<u32>) -> Self {
        let b = cell.get();
        if (b & BORROW_MUT_BIT) != 0 {
            panic_already_mut_borrowed();
        }
        if (b & BORROW_COUNT_MASK) == BORROW_COUNT_MASK {
            panic_borrow_overflow();
        }
        cell.set(b + 1);
        Self(cell)
    }
}

impl Drop for BorrowGuard<'_> {
    #[cfg_attr(not(target_arch = "wasm32"), inline(always))]
    fn drop(&mut self) {
        self.0.set(self.0.get() - 1);
    }
}

struct BorrowMutGuard<'a>(&'a Cell<u32>);

impl<'a> BorrowMutGuard<'a> {
    #[cfg_attr(not(target_arch = "wasm32"), inline(always))]
    fn new(cell: &'a Cell<u32>) -> Self {
        let b = cell.get();
        if (b & !BORROW_PLAIN_BIT) != 0 {
            panic_already_borrowed();
        }
        cell.set(b | BORROW_MUT_BIT);
        Self(cell)
    }
}

impl Drop for BorrowMutGuard<'_> {
    #[cfg_attr(not(target_arch = "wasm32"), inline(always))]
    fn drop(&mut self) {
        self.0.set(self.0.get() & !BORROW_MUT_BIT);
    }
}

/// A reactive value. `Copy` handle backed by a thread-local arena;
/// copies share the same underlying value and subscribers.
pub struct Signal<T> {
    ptr: *const SignalBox<T>,
    _marker: PhantomData<*const T>,
}

impl<T> Copy for Signal<T> {}

impl<T> Clone for Signal<T> {
    #[inline]
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Signal<T> {
    pub(crate) fn __identity(&self) -> usize {
        self.ptr as usize
    }

    /// Keep the allocation alive if its owner scope is disposed before `unpin`.
    #[inline]
    pub(crate) fn pin(&self) {
        let header = unsafe { &(*self.ptr).header };
        let pins = header.pins.get();
        assert!(
            pins & SIGNAL_DETACHED == 0 && pins < SIGNAL_PIN_MASK,
            "signal pin overflow or use after scope disposal"
        );
        header.pins.set(pins + 1);
    }

    /// Whether the owner scope was disposed while this allocation stayed pinned.
    #[inline]
    pub(crate) fn is_detached(&self) -> bool {
        let header = unsafe { &(*self.ptr).header };
        header.pins.get() & SIGNAL_DETACHED != 0
    }

    /// Release a [`Signal::pin`]; frees the allocation if its scope already went away.
    #[inline]
    pub(crate) fn unpin(&self) {
        let header = unsafe { &(*self.ptr).header };
        let pins = header.pins.get();
        assert!(pins & SIGNAL_PIN_MASK > 0, "signal unpin without pin");
        let next = pins - 1;
        header.pins.set(next);
        if next == SIGNAL_DETACHED {
            unsafe { drop_signal_box::<T>(self.ptr as *mut SignalHeader) };
        }
    }

    #[cfg_attr(not(target_arch = "wasm32"), inline(always))]
    fn subscribe_current(&self) {
        let sb = unsafe { &*self.ptr };
        let rt = unsafe { &*sb.header.rt };
        #[cfg(target_arch = "wasm32")]
        {
            rt.subscribe_header(&sb.header);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let cur = rt.current_comp.get();
            if cur != NONE_KEY
                && sb.header.sub0.get() != cur
                && sb.header.sub1.get() != cur
                && !(rt.notifying_comp.get() == cur && rt.notifying_sig.get() == sb.header.sig_id)
            {
                subscribe_slow(&sb.header, rt, cur);
            }
        }
    }

    #[cfg_attr(not(target_arch = "wasm32"), inline(always))]
    fn notify_all(&self) {
        #[cfg(feature = "lens")]
        crate::lens::signal_set(self.ptr as usize);
        let sb = unsafe { &*self.ptr };
        #[cfg(target_arch = "wasm32")]
        {
            let rt = unsafe { &*sb.header.rt };
            rt.notify_header(&sb.header);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let sub0 = sb.header.sub0.get();
            if sub0 != NONE_KEY {
                let rt = unsafe { &*sb.header.rt };
                rt.notify_signal(&sb.header, sub0);
            }
        }
    }

    /// Borrowed tracked read: subscribes like [`Signal::get`], but `f`
    /// receives `&T` instead of a clone. The closure runs under the
    /// borrow — do not `set`/`update` this signal inside it.
    #[inline]
    pub fn with<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        self.subscribe_current();
        let sb = unsafe { &*self.ptr };
        let _guard = BorrowGuard::new(&sb.header.borrow);
        f(unsafe { &*sb.value.get() })
    }

    /// Borrowed read without subscribing — like [`Signal::with`], but
    /// untracked (use in event handlers).
    #[inline]
    pub fn with_untracked<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        let sb = unsafe { &*self.ptr };
        let _guard = BorrowGuard::new(&sb.header.borrow);
        f(unsafe { &*sb.value.get() })
    }

    /// Assign and notify unconditionally. Escape hatch for
    /// `T: PartialEq` when a refresh must be forced, and the only
    /// named write (besides [`Signal::update`]) for `T` without
    /// `PartialEq`.
    #[inline]
    pub fn set_always(&self, v: T) {
        let sb = unsafe { &*self.ptr };
        if sb.header.borrow.get() == BORROW_PLAIN_BIT {
            unsafe { *sb.value.get() = v };
        } else {
            let _guard = BorrowMutGuard::new(&sb.header.borrow);
            unsafe { *sb.value.get() = v };
        }
        self.notify_all();
    }

    /// Mutate in place; always notifies, even if nothing changed.
    #[inline]
    pub fn update(&self, f: impl FnOnce(&mut T)) {
        let sb = unsafe { &*self.ptr };
        {
            let _guard = BorrowMutGuard::new(&sb.header.borrow);
            f(unsafe { &mut *sb.value.get() });
        }
        self.notify_all();
    }

    /// Subscribe an effect owned by `scope` directly to `self` without running
    /// `f` initially. Useful when the initial value has already been rendered.
    #[inline]
    #[cfg_attr(feature = "lens", track_caller)]
    pub fn on_change_in(&self, scope: Scope, f: impl FnMut() + 'static) -> Effect {
        #[cfg(feature = "lens")]
        let f = crate::lens::wrap_run(
            crate::lens::RunKind::Effect,
            std::panic::Location::caller(),
            f,
        );
        let sb = unsafe { &*self.ptr };
        let rt = unsafe { &*sb.header.rt };
        Effect::from_raw_key(rt.on_change_in_comp(&sb.header, scope.key, f))
    }

    /// Subscribe an effect owned by `scope` directly to `self` without returning
    /// a droppable [`Effect`] handle.
    #[doc(hidden)]
    #[inline]
    #[cfg_attr(feature = "lens", track_caller)]
    pub fn __spawn_on_change_in(&self, scope: Scope, f: impl FnMut() + 'static) {
        #[cfg(feature = "lens")]
        let f = crate::lens::wrap_run(
            crate::lens::RunKind::Effect,
            std::panic::Location::caller(),
            f,
        );
        let sb = unsafe { &*self.ptr };
        let rt = unsafe { &*sb.header.rt };
        let _ = rt.on_change_in_comp(&sb.header, scope.key, f);
    }
}

impl<T: Clone> Signal<T> {
    /// Current value. Inside an [`Effect`](crate::Effect) this subscribes the effect.
    #[inline]
    pub fn get(&self) -> T {
        self.subscribe_current();
        let sb = unsafe { &*self.ptr };
        let b = sb.header.borrow.get();
        if (b & (BORROW_PLAIN_BIT | BORROW_MUT_BIT)) == BORROW_PLAIN_BIT {
            return unsafe { (&*sb.value.get()).clone() };
        }
        let _guard = BorrowGuard::new(&sb.header.borrow);
        unsafe { (&*sb.value.get()).clone() }
    }

    /// Read without subscribing (use in event handlers).
    #[inline]
    pub fn get_untracked(&self) -> T {
        let sb = unsafe { &*self.ptr };
        let b = sb.header.borrow.get();
        if (b & (BORROW_PLAIN_BIT | BORROW_MUT_BIT)) == BORROW_PLAIN_BIT {
            return unsafe { (&*sb.value.get()).clone() };
        }
        let _guard = BorrowGuard::new(&sb.header.borrow);
        unsafe { (&*sb.value.get()).clone() }
    }
}

impl<T: PartialEq> Signal<T> {
    /// Assign and notify only if `v` differs from the current value;
    /// an equal write is a no-op (compares by borrow, no clone).
    /// `NaN != NaN`, so NaN writes always notify. Force a refresh
    /// with [`Signal::set_always`]. `PartialEq` runs under a borrow:
    /// a custom `eq` must not touch this same signal.
    #[inline]
    pub fn set(&self, v: T) {
        let sb = unsafe { &*self.ptr };
        if sb.header.borrow.get() == BORROW_PLAIN_BIT {
            let val = unsafe { &mut *sb.value.get() };
            if *val == v {
                return;
            }
            *val = v;
        } else {
            let _guard = BorrowMutGuard::new(&sb.header.borrow);
            let val = unsafe { &mut *sb.value.get() };
            if *val == v {
                return;
            }
            *val = v;
        }
        self.notify_all();
    }
}

/// Create a signal: `let count = signal(0);`
#[cfg_attr(feature = "lens", track_caller)]
pub fn signal<T: 'static>(initial: T) -> Signal<T> {
    signal_with_owner(initial, None)
}

#[cfg_attr(feature = "lens", track_caller)]
pub(crate) fn signal_with_owner<T: 'static>(initial: T, owner: Option<ScopeKey>) -> Signal<T> {
    let borrow_init = if is_plain_scalar::<T>() {
        BORROW_PLAIN_BIT
    } else {
        0
    };
    let ptr = Box::into_raw(Box::new(SignalBox {
        header: SignalHeader {
            rt: std::ptr::null(),
            sig_id: 0,
            sub0: Cell::new(NONE_KEY),
            #[cfg(not(target_arch = "wasm32"))]
            sub1: Cell::new(NONE_KEY),
            many_subs: UnsafeCell::new(None),
            borrow: Cell::new(borrow_init),
            pins: Cell::new(0),
        },
        value: UnsafeCell::new(initial),
    }));
    RT.with(|rt| rt.register_signal_header(ptr as *mut SignalHeader, drop_signal_box::<T>, owner));
    #[cfg(feature = "lens")]
    crate::lens::signal_created(ptr as usize, std::panic::Location::caller());
    Signal {
        ptr,
        _marker: PhantomData,
    }
}
