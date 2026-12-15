//! Optional headless accessibility state machines for Lumivy.
//!
//! The primitives are framework-agnostic: they track focus, selection and
//! keyboard intent and return actions, while the application renders ARIA
//! attributes and applies DOM focus.

mod combobox;
mod dialog;
mod key;
mod menu;
mod tabs;
mod typeahead;

pub use combobox::{ComboboxAction, ComboboxState};
pub use dialog::{DialogAction, DialogFocus};
pub use key::{Key, KeyPress};
pub use menu::{MenuAction, MenuState};
pub use tabs::{Activation, Orientation, TabsAction, TabsState};
pub use typeahead::Typeahead;
