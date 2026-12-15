//! DOM events for `on:<name>` handlers and [`current_event`].
//!
//! [`Event`] is target-agnostic: the WASM renderer backs it with the
//! browser event and reads data lazily; tests can back it with their own
//! [`EventSource`].

use std::any::Any;
use std::cell::RefCell;
use std::ops::Deref;
use std::rc::Rc;

/// What an [`Event`] can report. Every method has a neutral default, so
/// a backend (or a test double) implements only what it has.
pub trait EventSource {
    /// DOM event type, e.g. `"dragstart"`.
    fn event_type(&self) -> String {
        String::new()
    }
    /// `KeyboardEvent.key`, e.g. `"Enter"` or `"s"`.
    fn key(&self) -> Option<String> {
        None
    }
    /// `KeyboardEvent.code`, e.g. `"KeyS"`.
    fn code(&self) -> Option<String> {
        None
    }
    fn ctrl_key(&self) -> bool {
        false
    }
    fn shift_key(&self) -> bool {
        false
    }
    fn alt_key(&self) -> bool {
        false
    }
    fn meta_key(&self) -> bool {
        false
    }
    /// Pointer position in the viewport (mouse, pointer, drag, wheel).
    fn client_x(&self) -> f64 {
        0.0
    }
    fn client_y(&self) -> f64 {
        0.0
    }
    /// `MouseEvent.button` (0 main, 1 middle, 2 secondary).
    fn button(&self) -> i16 {
        0
    }
    /// `value` of an input, textarea or select target.
    fn value(&self) -> Option<String> {
        None
    }
    /// `checked` of a checkbox or radio target.
    fn checked(&self) -> Option<bool> {
        None
    }
    /// `DataTransfer.getData(format)` of a drag or clipboard event.
    fn data(&self, _format: &str) -> Option<String> {
        None
    }
    /// `DataTransfer.setData(format, data)`, e.g. in `dragstart`.
    fn set_data(&self, _format: &str, _data: &str) {}
    fn prevent_default(&self) {}
    fn stop_propagation(&self) {}
    /// The backend's own event, e.g. `web_sys::Event` in the browser:
    /// `ev.raw().and_then(|r| r.downcast_ref::<web_sys::Event>())`.
    fn raw(&self) -> Option<&dyn Any> {
        None
    }
}

/// Handler of an `on:<name>` event, as stored in `Element::events`.
pub type EventHandler = Rc<dyn Fn(&Event)>;

/// A DOM event. Cheap to clone; derefs to [`EventSource`] for its data:
/// `ev.key()`, `ev.ctrl_key()`, `ev.prevent_default()`, ...
#[derive(Clone)]
pub struct Event(Rc<dyn EventSource>);

impl Event {
    pub fn new(src: impl EventSource + 'static) -> Self {
        Self(Rc::new(src))
    }
}

impl Deref for Event {
    type Target = dyn EventSource;

    #[inline]
    fn deref(&self) -> &Self::Target {
        &*self.0
    }
}

lumivy_core::__local_storage! {
    static CURRENT: RefCell<Option<Event>> = const { RefCell::new(None) };
}

/// The event whose handler is running, if any. Gives the fixed-signature
/// handlers (`on:click`, `on:keydown`, `on:submit`, ...) access to
/// modifiers, `prevent_default()` and the rest of the event.
pub fn current_event() -> Option<Event> {
    CURRENT.with(|c| c.borrow().clone())
}

/// Run `f` with `ev` as [`current_event`]; restores the previous one.
#[doc(hidden)]
pub fn with_current_event<R>(ev: &Event, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<Event>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let prev = self.0.take();
            let _ = CURRENT.try_with(|c| *c.borrow_mut() = prev);
        }
    }
    let _restore = Restore(CURRENT.with(|c| c.borrow_mut().replace(ev.clone())));
    f()
}
