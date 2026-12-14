//! Lumen — a performance-first Rust web frontend framework.
//!
//! Priorities: (1) performance — fine-grained signals, no VDOM diffing;
//! (2) usability/readability — builder API, components as functions;
//! (3) design — Material 3 tokens from the Mitschrift app (seed `#4F5BD5`).
//!
//! ```rust
//! use lumen_core::signal;
//! use lumen_view::{el, render_to_string};
//! let n = signal("0".to_string());
//! let v = el("button").child(n.clone()).build();
//! assert!(render_to_string(&v).contains("0"));
//! ```

pub use lumen_core::{batch, signal, Computed, Effect, Signal};
pub use lumen_material as material;
pub use lumen_router as router;
pub use lumen_view::Element;
pub use lumen_view::{
    each, el, fragment, render_to_string, render_to_writer, text, when, AttrValue, ElementBuilder,
    View,
};
pub use lumen_web::{mount, Mount};
