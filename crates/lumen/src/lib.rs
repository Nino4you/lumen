//! Lumen — a performance-first Rust web frontend framework.
//!
//! Priorities: (1) performance — fine-grained signals, no VDOM diffing;
//! (2) usability/readability — declarative `view!` macro + `Copy` signals, components as functions;
//! (3) shared tree — SSR string rendering and WASM DOM over one design-agnostic `View` tree.
//!
//! ```rust
//! use lumen::{render_to_string, signal, view};
//! let count = signal(0);
//! let v = view! { <button>"Count: " {count}</button> };
//! assert_eq!(render_to_string(&v), "<button>Count: 0</button>");
//! ```

pub use lumen_core::{
    batch, computed, create_resource, current_scope, effect, provide_context, signal, untrack,
    use_context, with_ssr_scope, Computed, Effect, Resource, ResourceSetter, ResourceState, Scope,
    Signal,
};
pub use lumen_i18n as i18n;
pub use lumen_router as router;
pub use lumen_view::{
    bound_text, dyn_computed, dyn_text, dyn_view, each, el, error_boundary,
    error_boundary_reactive, for_each, fragment, html, keyed_list, portal, reactive,
    render_into_buf, render_to_string, render_to_writer, show, show_or, static_text, suspense,
    suspense_resource, text, try_view, view, when, AttrValue, DynamicText, DynamicView, Element,
    ElementBuilder, Key, KeyedListView, NodeRef, ShowView, View,
};
pub use lumen_web::{hydrate, mount, Mount};
#[cfg(target_arch = "wasm32")]
pub use lumen_web::{node_ref_element, node_ref_focus};
