//! Dialog focus trap state machine.

use crate::key::{Key, KeyPress};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DialogAction {
    /// Move DOM focus to this focusable index.
    Focus(usize),
    /// The user requested to close the dialog (Escape).
    Dismiss,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DialogFocus {
    open: bool,
    focusable: usize,
    active: Option<usize>,
    restore: usize,
}

impl DialogFocus {
    pub const fn new() -> Self {
        Self {
            open: false,
            focusable: 0,
            active: None,
            restore: 0,
        }
    }

    pub const fn is_open(&self) -> bool {
        self.open
    }

    pub const fn active(&self) -> Option<usize> {
        self.active
    }

    pub const fn restore_target(&self) -> usize {
        self.restore
    }

    /// Open the trap and return the focusable index that should receive focus.
    /// `initial` is clamped to the available focusables; an empty trap yields `None`.
    pub fn open(
        &mut self,
        focusable: usize,
        initial: Option<usize>,
        restore: usize,
    ) -> Option<usize> {
        self.open = true;
        self.focusable = focusable;
        self.restore = restore;
        self.active = if focusable == 0 {
            None
        } else {
            Some(initial.unwrap_or(0).min(focusable - 1))
        };
        self.active
    }

    /// Close the trap and return the restore target when it was open.
    pub fn close(&mut self) -> Option<usize> {
        if !self.open {
            return None;
        }
        self.open = false;
        self.active = None;
        Some(self.restore)
    }

    /// Update the number of focusable elements, keeping the active index valid.
    pub fn set_focusable(&mut self, count: usize) {
        self.focusable = count;
        self.active = if count == 0 {
            None
        } else {
            Some(self.active.unwrap_or(0).min(count - 1))
        };
    }

    pub fn handle_key(&mut self, press: KeyPress) -> Option<DialogAction> {
        if !self.open || press.has_command_modifier() {
            return None;
        }
        match press.key {
            Key::Escape => Some(DialogAction::Dismiss),
            Key::Tab => {
                if self.focusable == 0 {
                    return None;
                }
                let n = self.focusable;
                let next = match self.active {
                    None if press.shift => n - 1,
                    None => 0,
                    Some(i) if press.shift => (i + n - 1) % n,
                    Some(i) => (i + 1) % n,
                };
                self.active = Some(next);
                Some(DialogAction::Focus(next))
            }
            _ => None,
        }
    }
}
