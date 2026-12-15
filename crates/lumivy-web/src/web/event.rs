use super::bridge;
#[cfg(feature = "web-sys")]
use std::cell::OnceCell;
#[cfg(feature = "web-sys")]
use wasm_bindgen::JsCast;

// Browser event behind `lumivy_view::Event`; reads from JS's active event.
pub(super) struct WebEvent {
    #[cfg(feature = "web-sys")]
    raw: OnceCell<Option<web_sys::Event>>,
}

impl WebEvent {
    pub(super) fn new() -> Self {
        Self {
            #[cfg(feature = "web-sys")]
            raw: OnceCell::new(),
        }
    }
}

impl lumivy_view::EventSource for WebEvent {
    fn event_type(&self) -> String {
        bridge::ev_type()
    }
    fn key(&self) -> Option<String> {
        bridge::ev_key()
    }
    fn code(&self) -> Option<String> {
        bridge::ev_code()
    }
    fn ctrl_key(&self) -> bool {
        bridge::ev_modifier(0)
    }
    fn shift_key(&self) -> bool {
        bridge::ev_modifier(1)
    }
    fn alt_key(&self) -> bool {
        bridge::ev_modifier(2)
    }
    fn meta_key(&self) -> bool {
        bridge::ev_modifier(3)
    }
    fn client_x(&self) -> f64 {
        bridge::ev_client_x()
    }
    fn client_y(&self) -> f64 {
        bridge::ev_client_y()
    }
    fn button(&self) -> i16 {
        bridge::ev_button()
    }
    fn value(&self) -> Option<String> {
        bridge::ev_target_value()
    }
    fn checked(&self) -> Option<bool> {
        bridge::ev_target_checked()
    }
    fn data(&self, format: &str) -> Option<String> {
        bridge::ev_data(format)
    }
    fn set_data(&self, format: &str, data: &str) {
        bridge::ev_set_data(format, data);
    }
    fn prevent_default(&self) {
        bridge::ev_prevent_default();
    }
    fn stop_propagation(&self) {
        bridge::ev_stop_propagation();
    }
    #[cfg(not(feature = "web-sys"))]
    fn raw(&self) -> Option<&dyn std::any::Any> {
        None
    }
    #[cfg(feature = "web-sys")]
    fn raw(&self) -> Option<&dyn std::any::Any> {
        self.raw
            .get_or_init(|| bridge::ev_raw().and_then(|v| v.dyn_into().ok()))
            .as_ref()
            .map(|e| e as &dyn std::any::Any)
    }
}

// Run a handler with the active JS event exposed via `lumivy_view::current_event()`.
pub(super) fn with_dom_event<R>(f: impl FnOnce() -> R) -> R {
    let lev = lumivy_view::Event::new(WebEvent::new());
    lumivy_view::event::with_current_event(&lev, f)
}
