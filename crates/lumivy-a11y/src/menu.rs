//! ARIA menu state machine.

use crate::key::{Key, KeyPress};
use crate::typeahead::Typeahead;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum MenuAction {
    /// Move DOM focus to this item index.
    Focus(usize),
    /// Activate the item at this index.
    Activate(usize),
    /// Close the menu.
    Close,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuState {
    count: usize,
    active: Option<usize>,
    open: bool,
    loop_focus: bool,
    typeahead: Typeahead,
}

impl MenuState {
    pub fn new(count: usize) -> Self {
        Self {
            count,
            active: None,
            open: false,
            loop_focus: true,
            typeahead: Typeahead::new(),
        }
    }

    pub const fn with_loop(mut self, loop_focus: bool) -> Self {
        self.loop_focus = loop_focus;
        self
    }

    pub const fn is_open(&self) -> bool {
        self.open
    }

    pub const fn active(&self) -> Option<usize> {
        self.active
    }

    pub fn set_count(&mut self, count: usize) {
        self.count = count;
        if count == 0 {
            self.active = None;
        } else if let Some(i) = self.active {
            self.active = Some(i.min(count - 1));
        }
    }

    /// Open the menu and return the item that should receive focus.
    pub fn open(&mut self, initial: Option<usize>) -> Option<usize> {
        self.open = true;
        self.active = if self.count == 0 {
            None
        } else {
            Some(initial.unwrap_or(0).min(self.count - 1))
        };
        self.active
    }

    pub fn close(&mut self) {
        self.open = false;
        self.active = None;
        self.typeahead.reset();
    }

    /// Type-to-select: handle a printable character typed at `now_ms`
    /// (e.g. `event.timeStamp`) and focus the next item whose label starts
    /// with the typed text. `labels` holds the item labels in order.
    pub fn handle_char<S: AsRef<str>>(
        &mut self,
        ch: char,
        now_ms: u64,
        labels: &[S],
    ) -> Option<MenuAction> {
        if !self.open || ch.is_control() {
            return None;
        }
        let n = labels.len().min(self.count);
        let next = self
            .typeahead
            .search(ch, now_ms, self.active, &labels[..n])?;
        self.active = Some(next);
        Some(MenuAction::Focus(next))
    }

    pub fn handle_key(&mut self, press: KeyPress) -> Option<MenuAction> {
        if !self.open || press.has_command_modifier() {
            return None;
        }
        match press.key {
            Key::Escape | Key::Tab => {
                self.close();
                Some(MenuAction::Close)
            }
            _ if self.count == 0 => None,
            Key::ArrowDown => {
                let next = self.step(1);
                Some(MenuAction::Focus(next))
            }
            Key::ArrowUp => {
                let next = self.step(-1);
                Some(MenuAction::Focus(next))
            }
            Key::Home => {
                self.active = Some(0);
                Some(MenuAction::Focus(0))
            }
            Key::End => {
                let last = self.count - 1;
                self.active = Some(last);
                Some(MenuAction::Focus(last))
            }
            Key::Enter | Key::Space => self.active.map(MenuAction::Activate),
            _ => None,
        }
    }

    fn step(&mut self, delta: isize) -> usize {
        let n = self.count as isize;
        let current: isize = self
            .active
            .map_or(if delta > 0 { -1 } else { 0 }, |i| i as isize);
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
