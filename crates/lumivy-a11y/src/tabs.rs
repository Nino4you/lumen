//! ARIA tabs state machine with roving tabindex.

use crate::key::{Key, KeyPress};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Orientation {
    Horizontal,
    Vertical,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Activation {
    /// Moving focus also selects the tab.
    Automatic,
    /// Moving focus only moves focus; Enter or Space selects.
    Manual,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TabsAction {
    /// New roving-tabindex target that should receive DOM focus.
    pub focus: Option<usize>,
    /// Newly selected tab, if the selection changed.
    pub selected: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabsState {
    count: usize,
    selected: usize,
    active: usize,
    orientation: Orientation,
    activation: Activation,
}

impl TabsState {
    pub fn new(count: usize, selected: usize) -> Self {
        let selected = if count == 0 {
            0
        } else {
            selected.min(count - 1)
        };
        Self {
            count,
            selected,
            active: selected,
            orientation: Orientation::Horizontal,
            activation: Activation::Automatic,
        }
    }

    pub const fn with_orientation(mut self, orientation: Orientation) -> Self {
        self.orientation = orientation;
        self
    }

    pub const fn with_activation(mut self, activation: Activation) -> Self {
        self.activation = activation;
        self
    }

    pub const fn orientation(&self) -> Orientation {
        self.orientation
    }

    pub const fn activation(&self) -> Activation {
        self.activation
    }

    pub const fn selected(&self) -> usize {
        self.selected
    }

    /// Index currently holding the roving tabindex (`tabindex="0"`).
    pub const fn active(&self) -> usize {
        self.active
    }

    pub const fn is_selected(&self, index: usize) -> bool {
        index == self.selected
    }

    /// `0` for the active tab, `-1` for all others.
    pub const fn tab_index(&self, index: usize) -> i32 {
        if index == self.active {
            0
        } else {
            -1
        }
    }

    pub fn set_count(&mut self, count: usize) {
        self.count = count;
        if count == 0 {
            self.selected = 0;
            self.active = 0;
        } else {
            self.selected = self.selected.min(count - 1);
            self.active = self.active.min(count - 1);
        }
    }

    /// Programmatically select a tab.
    pub fn select(&mut self, index: usize) -> bool {
        if index >= self.count {
            return false;
        }
        self.selected = index;
        self.active = index;
        true
    }

    pub fn handle_key(&mut self, press: KeyPress) -> TabsAction {
        if self.count == 0 || press.has_command_modifier() {
            return TabsAction::default();
        }
        let horizontal = self.orientation == Orientation::Horizontal;
        match press.key {
            Key::ArrowRight if horizontal => self.move_to((self.active + 1) % self.count),
            Key::ArrowLeft if horizontal => {
                self.move_to((self.active + self.count - 1) % self.count)
            }
            Key::ArrowDown if !horizontal => self.move_to((self.active + 1) % self.count),
            Key::ArrowUp if !horizontal => {
                self.move_to((self.active + self.count - 1) % self.count)
            }
            Key::Home => self.move_to(0),
            Key::End => self.move_to(self.count - 1),
            Key::Enter | Key::Space if self.activation == Activation::Manual => {
                if self.selected == self.active {
                    TabsAction::default()
                } else {
                    self.selected = self.active;
                    TabsAction {
                        focus: None,
                        selected: Some(self.selected),
                    }
                }
            }
            Key::Enter | Key::Space => TabsAction::default(),
            _ => TabsAction::default(),
        }
    }

    fn move_to(&mut self, index: usize) -> TabsAction {
        self.active = index;
        match self.activation {
            Activation::Automatic => {
                self.selected = index;
                TabsAction {
                    focus: Some(index),
                    selected: Some(index),
                }
            }
            Activation::Manual => TabsAction {
                focus: Some(index),
                selected: None,
            },
        }
    }
}
