//! Experimental handler-level resumability markup.
//!
//! [`handler`] marks a DOM region whose interaction loads a handler from its
//! own chunk and replaces the region with the returned view. Only the
//! explicit [`Transfer`] state travels in the page; no component is resumed.

use crate::builder::el;
use crate::view::View;
use lumivy_core::Transfer;

/// Tag name of a handler region.
pub const HANDLER_TAG: &str = "lumivy-handler";

/// Mark a region handled on `click` by the named browser handler.
pub fn handler<P: Transfer>(name: &'static str, state: P, child: View) -> View {
    handler_on(name, "click", state, child)
}

/// Like [`handler`], for another DOM event name such as `submit` or `input`.
pub fn handler_on<P: Transfer>(
    name: &'static str,
    event: &'static str,
    state: P,
    child: View,
) -> View {
    debug_assert!(!name.is_empty(), "handler name must not be empty");
    debug_assert!(!event.is_empty(), "handler event must not be empty");
    el(HANDLER_TAG)
        .attr("data-lumivy-handler", name)
        .attr("data-lumivy-event", event)
        .attr("data-state", state.to_transfer())
        .attr("style", "display:contents")
        .child(child)
        .build()
}
