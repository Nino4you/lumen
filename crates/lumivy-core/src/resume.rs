//! Resumable signals: server-side state serialization for islands and
//! restoration in the browser.
//!
//! `island` captures every signal created with [`resumable_signal`] while
//! building its component and writes the current values into `data-state`.
//! On the client the island's component runs inside that state, so the
//! signals start with the server values instead of the props-derived
//! defaults. State is consumed in creation order. Create resumable signals
//! directly in the component body, not inside deferred view closures, and
//! finish mutating them before the component returns.

use crate::signal::{signal, Signal};
use crate::transfer::{write_json_str, Transfer};
use std::cell::RefCell;
use std::rc::Rc;

type Serializer = Box<dyn Fn(&mut String)>;

struct HeldSignal<T: 'static>(Signal<T>);

impl<T: Transfer + 'static> HeldSignal<T> {
    fn serialize(&self, out: &mut String) {
        self.0.with_untracked(|value| value.write_json(out));
    }
}

impl<T: 'static> Drop for HeldSignal<T> {
    fn drop(&mut self) {
        self.0.unpin();
    }
}

crate::__local_storage! {
    static CAPTURE: RefCell<Vec<Vec<Serializer>>> = const { RefCell::new(Vec::new()) };
}
crate::__local_storage! {
    static RESTORE: RefCell<Option<__ResumeState>> = const { RefCell::new(None) };
}

/// Create a [`Signal`] whose value is saved into the island's `data-state`
/// during server rendering and restored when the island hydrates.
#[cfg_attr(feature = "lens", track_caller)]
pub fn resumable_signal<T: Transfer + 'static>(initial: T) -> Signal<T> {
    #[cfg(feature = "lens")]
    let location = std::panic::Location::caller();
    let value = match take_resumed::<T>() {
        Some(value) => value,
        None => {
            #[cfg(feature = "lens")]
            if RESTORE.with(|slot| slot.borrow().is_some()) {
                crate::lens::record_hydration_signal_mismatch(crate::lens::Origin::from(location));
            }
            initial
        }
    };
    let sig = signal(value);
    let capturing = CAPTURE.with(|frames| !frames.borrow().is_empty());
    if capturing {
        sig.pin();
        let held = HeldSignal(sig);
        CAPTURE.with(|frames| {
            let mut frames = frames.borrow_mut();
            if let Some(frame) = frames.last_mut() {
                frame.push(Box::new(move |out| held.serialize(out)));
            } else {
                drop(held);
            }
        });
    }
    sig
}

fn take_resumed<T: Transfer>() -> Option<T> {
    RESTORE.with(|slot| {
        let state = slot.borrow().clone()?;
        let inner_rc = state.inner.as_ref()?;
        let raw = {
            let mut inner = inner_rc.borrow_mut();
            if inner.next >= inner.values.len() {
                return None;
            }
            let next = inner.next;
            let raw = std::mem::take(&mut inner.values[next]);
            inner.next = next + 1;
            raw
        };
        T::from_transfer(&raw)
    })
}

struct CaptureGuard {
    armed: bool,
}

impl Drop for CaptureGuard {
    fn drop(&mut self) {
        if self.armed {
            // Drop serializer closures after releasing the CAPTURE borrow so a
            // signal's destructor may call back into the runtime.
            let entries = CAPTURE.with(|frames| frames.borrow_mut().pop());
            drop(entries);
        }
    }
}

/// Run `f` with a fresh capture frame and serialize the signals it created.
/// Returns `None` when no [`resumable_signal`] was called, or when called
/// inside an outer capture (nested islands share the outer state sequence).
#[doc(hidden)]
pub fn __with_resume_capture<R>(f: impl FnOnce() -> R) -> (R, Option<String>) {
    if CAPTURE.with(|frames| !frames.borrow().is_empty()) {
        return (f(), None);
    }
    CAPTURE.with(|frames| frames.borrow_mut().push(Vec::new()));
    let mut guard = CaptureGuard { armed: true };
    let out = f();
    guard.armed = false;
    let entries = CAPTURE.with(|frames| frames.borrow_mut().pop().unwrap_or_default());
    if entries.is_empty() {
        return (out, None);
    }
    let mut state = String::from("[");
    for (i, serialize) in entries.iter().enumerate() {
        if i > 0 {
            state.push(',');
        }
        let mut raw = String::new();
        serialize(&mut raw);
        write_json_str(&mut state, &raw);
    }
    state.push(']');
    (out, Some(state))
}

#[derive(Clone)]
struct ResumeInner {
    values: Vec<String>,
    next: usize,
}

/// Parsed `data-state` of one island, with a cursor shared across polls of a
/// lazy island's future.
#[doc(hidden)]
#[derive(Clone)]
pub struct __ResumeState {
    inner: Option<Rc<RefCell<ResumeInner>>>,
}

impl __ResumeState {
    /// A state that restores nothing; blocks an outer restore context.
    #[doc(hidden)]
    pub fn empty() -> Self {
        Self { inner: None }
    }

    /// Parse a `data-state` array. Returns `None` for malformed state.
    #[doc(hidden)]
    pub fn from_json(json: &str) -> Option<Self> {
        let values = Vec::<String>::from_transfer(json)?;
        Some(Self {
            inner: Some(Rc::new(RefCell::new(ResumeInner { values, next: 0 }))),
        })
    }

    /// Run `f` with this state active; signals restore in creation order.
    #[doc(hidden)]
    pub fn run<R>(&self, f: impl FnOnce() -> R) -> R {
        let _guard = self.enter();
        f()
    }

    fn enter(&self) -> RestoreGuard {
        let previous = RESTORE.with(|slot| slot.replace(Some(self.clone())));
        RestoreGuard { previous }
    }
}

struct RestoreGuard {
    previous: Option<__ResumeState>,
}

impl Drop for RestoreGuard {
    fn drop(&mut self) {
        RESTORE.with(|slot| {
            slot.replace(self.previous.take());
        });
    }
}

/// Parse `json` and run `f` with the restored values active. Malformed state
/// still installs an empty context so no outer island's cursor is consumed.
#[doc(hidden)]
pub fn __with_resume_state<R>(json: &str, f: impl FnOnce() -> R) -> R {
    match __ResumeState::from_json(json) {
        Some(state) => state.run(f),
        None => __ResumeState::empty().run(f),
    }
}
