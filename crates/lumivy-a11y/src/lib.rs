//! Optional headless accessibility state machines for Lumivy.
//!
//! The primitives are framework-agnostic: they track focus, selection and
//! keyboard intent and return actions, while the application renders ARIA
//! attributes and applies DOM focus.

mod dialog;
mod key;
mod menu;
mod tabs;

pub use dialog::{DialogAction, DialogFocus};
pub use key::{Key, KeyPress};
pub use menu::{MenuAction, MenuState};
pub use tabs::{Activation, Orientation, TabsAction, TabsState};
