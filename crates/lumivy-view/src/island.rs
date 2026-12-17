//! Islands: interactive parts of an otherwise static server-rendered page.
//!
//! [`island`] renders a component inside a `<lumivy-island>` marker that
//! carries its name, its props as [`Transfer`] JSON and when to hydrate it.
//! In the browser `Islands` (in `lumivy-web` and the `lumivy` facade)
//! hydrates each marker on its own; the HTML around it never runs as code.
//!
//! ```rust
//! use lumivy_view::{island, render_to_string, view, HydrateOn, View};
//!
//! fn counter(start: i32) -> View {
//!     view! { <button>{start}</button> }
//! }
//!
//! let page = view! {
//!     <article>
//!         <p>"Static text, no WASM."</p>
//!         {island("counter", 3, counter)}
//!     </article>
//! };
//! assert_eq!(
//!     render_to_string(&page),
//!     "<article><p>Static text, no WASM.</p><lumivy-island data-island=\"counter\" \
//!      data-props=\"3\" style=\"display:contents\"><button>3</button></lumivy-island></article>"
//! );
//! # let _ = HydrateOn::Visible;
//! ```

use crate::builder::el;
use crate::view::View;
use lumivy_core::Transfer;

/// Tag name of the island marker.
pub const ISLAND_TAG: &str = "lumivy-island";

/// When the browser hydrates an island.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum HydrateOn {
    /// As soon as the islands start (default).
    #[default]
    Load,
    /// When the browser is idle (`requestIdleCallback`).
    Idle,
    /// When the island comes near the viewport (`IntersectionObserver`).
    Visible,
    /// On the first pointer, focus or key event inside the island. The
    /// event that triggers hydration reaches the new handlers.
    Interaction,
}

impl HydrateOn {
    /// The `data-hydrate` value, `None` for [`HydrateOn::Load`].
    pub const fn attr(self) -> Option<&'static str> {
        match self {
            HydrateOn::Load => None,
            HydrateOn::Idle => Some("idle"),
            HydrateOn::Visible => Some("visible"),
            HydrateOn::Interaction => Some("interaction"),
        }
    }

    /// Parse a `data-hydrate` value. Missing or unknown values mean `Load`.
    pub fn from_attr(value: Option<&str>) -> Self {
        match value {
            Some("idle") => HydrateOn::Idle,
            Some("visible") => HydrateOn::Visible,
            Some("interaction") => HydrateOn::Interaction,
            _ => HydrateOn::Load,
        }
    }
}

/// Render `component(props)` as an island hydrated on load. The browser
/// registers the same `name` with `Islands::add` and gets `props` back.
pub fn island<P: Transfer>(
    name: &'static str,
    props: P,
    component: impl FnOnce(P) -> View,
) -> View {
    island_with(name, props, HydrateOn::Load, component)
}

/// [`island`] with a hydration strategy.
pub fn island_with<P: Transfer>(
    name: &'static str,
    props: P,
    when: HydrateOn,
    component: impl FnOnce(P) -> View,
) -> View {
    debug_assert!(!name.is_empty(), "island name must not be empty");
    let json = props.to_transfer();
    let (child, state) = lumivy_core::__with_resume_capture(|| component(props));
    let mut b = el(ISLAND_TAG).attr("data-island", name);
    // `()` props add nothing to the page.
    if json != "null" {
        b = b.attr("data-props", json);
    }
    if let Some(state) = state {
        b = b.attr("data-state", state);
    }
    if let Some(mode) = when.attr() {
        b = b.attr("data-hydrate", mode);
    }
    b.attr("style", "display:contents").child(child).build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render_to_string;

    fn label(text: String) -> View {
        el("span").child(text).build()
    }

    #[test]
    fn marker_carries_name_props_and_mode() {
        let v = island_with("label", "a<b".to_string(), HydrateOn::Visible, label);
        let html = render_to_string(&v);
        assert!(
            html.starts_with(
                "<lumivy-island data-island=\"label\" data-props=\"&quot;a\\u003cb&quot;\" \
             data-hydrate=\"visible\" style=\"display:contents\"><span>"
            ),
            "{html}"
        );
        assert!(html.ends_with("</span></lumivy-island>"), "{html}");
    }

    #[test]
    fn unit_props_and_load_add_no_attributes() {
        let v = island("empty", (), |()| View::Empty);
        assert_eq!(
            render_to_string(&v),
            "<lumivy-island data-island=\"empty\" style=\"display:contents\"></lumivy-island>"
        );
    }

    #[test]
    fn modes_round_trip() {
        for m in [
            HydrateOn::Load,
            HydrateOn::Idle,
            HydrateOn::Visible,
            HydrateOn::Interaction,
        ] {
            assert_eq!(HydrateOn::from_attr(m.attr()), m);
        }
        assert_eq!(HydrateOn::from_attr(Some("later")), HydrateOn::Load);
    }
}
