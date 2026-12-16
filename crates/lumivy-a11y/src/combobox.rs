//! ARIA combobox with a listbox popup (editable input, `aria-activedescendant`).

use crate::key::{Key, KeyPress};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ComboboxAction {
    /// Show the popup (`aria-expanded="true"`).
    Open,
    /// Hide the popup (`aria-expanded="false"`).
    Close,
    /// Point `aria-activedescendant` at this option, or clear it.
    Highlight(Option<usize>),
    /// Commit this option: write its label to the input and close the popup.
    Select(usize),
    /// Escape on a closed popup: clear the input text.
    Clear,
}

/// Headless state for an editable combobox whose input keeps DOM focus.
///
/// The application filters options when the text changes, reports the new
/// option count with [`input_changed`](Self::input_changed), and renders
/// `aria-expanded`, `aria-activedescendant` and `aria-selected` from the state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComboboxState {
    count: usize,
    open: bool,
    active: Option<usize>,
    selected: Option<usize>,
    loop_focus: bool,
    auto_highlight: bool,
}

impl ComboboxState {
    pub fn new(count: usize) -> Self {
        Self {
            count,
            open: false,
            active: None,
            selected: None,
            loop_focus: true,
            auto_highlight: false,
        }
    }

    /// Wrap from the last option to the first and back (default `true`).
    pub const fn with_loop(mut self, loop_focus: bool) -> Self {
        self.loop_focus = loop_focus;
        self
    }

    /// Highlight the first option whenever typing reopens or refilters the
    /// list, so Enter accepts it (list autocomplete with automatic selection).
    pub const fn with_auto_highlight(mut self, auto_highlight: bool) -> Self {
        self.auto_highlight = auto_highlight;
        self
    }

    pub const fn is_open(&self) -> bool {
        self.open
    }

    /// Option referenced by `aria-activedescendant`.
    pub const fn active(&self) -> Option<usize> {
        self.active
    }

    /// Last committed option (`aria-selected="true"`).
    pub const fn selected(&self) -> Option<usize> {
        self.selected
    }

    pub const fn count(&self) -> usize {
        self.count
    }

    /// The input text changed and the filtered list now has `count` options.
    /// Opens the popup when options exist and closes it otherwise.
    pub fn input_changed(&mut self, count: usize) -> ComboboxAction {
        self.count = count;
        self.selected = None;
        if count == 0 {
            self.close();
            return ComboboxAction::Close;
        }
        self.open = true;
        self.active = self.auto_highlight.then_some(0);
        ComboboxAction::Open
    }

    /// The option list changed without user typing (e.g. async results).
    pub fn set_count(&mut self, count: usize) {
        self.count = count;
        let clamp = |i: Option<usize>| i.filter(|&i| i < count);
        self.active = clamp(self.active);
        self.selected = clamp(self.selected);
        if count == 0 {
            self.open = false;
        }
    }

    /// Open the popup, e.g. on a click on the toggle button.
    pub fn open(&mut self) -> Option<ComboboxAction> {
        if self.count == 0 {
            return None;
        }
        self.open = true;
        self.active = self.selected;
        Some(ComboboxAction::Open)
    }

    pub fn close(&mut self) {
        self.open = false;
        self.active = None;
    }

    /// Commit `index`, e.g. on a click on an option.
    pub fn select(&mut self, index: usize) -> Option<ComboboxAction> {
        if index >= self.count {
            return None;
        }
        self.selected = Some(index);
        self.close();
        Some(ComboboxAction::Select(index))
    }

    /// Handle a key pressed in the input. Unhandled keys (letters, Home/End
    /// for caret movement) return `None` and keep their default behavior.
    pub fn handle_key(&mut self, press: KeyPress) -> Option<ComboboxAction> {
        if press.ctrl || press.meta {
            return None;
        }
        match press.key {
            Key::ArrowDown if press.alt => {
                if self.open || self.count == 0 {
                    return None;
                }
                self.open = true;
                Some(ComboboxAction::Open)
            }
            Key::ArrowUp if press.alt => {
                if !self.open {
                    return None;
                }
                self.close();
                Some(ComboboxAction::Close)
            }
            _ if press.alt => None,
            Key::ArrowDown | Key::ArrowUp if self.count == 0 => None,
            Key::ArrowDown => {
                if !self.open {
                    self.open = true;
                    self.active = Some(self.selected.unwrap_or(0));
                    return Some(ComboboxAction::Open);
                }
                Some(ComboboxAction::Highlight(Some(self.step(1))))
            }
            Key::ArrowUp => {
                if !self.open {
                    self.open = true;
                    self.active = Some(self.selected.unwrap_or(self.count - 1));
                    return Some(ComboboxAction::Open);
                }
                Some(ComboboxAction::Highlight(Some(self.step(-1))))
            }
            Key::Enter => {
                let index = self.active.filter(|_| self.open)?;
                self.select(index)
            }
            Key::Escape => {
                if self.open {
                    self.close();
                    Some(ComboboxAction::Close)
                } else {
                    self.selected = None;
                    Some(ComboboxAction::Clear)
                }
            }
            Key::Tab => {
                if !self.open {
                    return None;
                }
                self.close();
                Some(ComboboxAction::Close)
            }
            _ => None,
        }
    }

    fn step(&mut self, delta: isize) -> usize {
        let n = self.count as isize;
        let current = self
            .active
            .map_or(if delta > 0 { -1 } else { n }, |i| i as isize);
        let next = if self.loop_focus {
            (current + delta).rem_euclid(n)
        } else {
            (current + delta).clamp(0, n - 1)
        };
        let next = next as usize;
        self.active = Some(next);
        next
    }
}
