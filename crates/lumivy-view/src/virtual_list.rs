//! Headless virtualized lists: compute the visible window and render only
//! those rows, leaving layout styling to the application.

use crate::builder::el;
use crate::control::keyed_list;
use crate::fragment;
use crate::view::View;
use lumivy_core::{effect, signal, Signal};
use std::cell::Cell;
use std::rc::Rc;

/// Visible slice of a fixed-row-height list and the spacer heights around it.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct VirtualRange {
    /// First rendered row index.
    pub start: usize,
    /// Exclusive end row index.
    pub end: usize,
    /// Height in pixels of the rows before [`VirtualRange::start`].
    pub before_px: f64,
    /// Height in pixels of the rows after [`VirtualRange::end`].
    pub after_px: f64,
}

impl VirtualRange {
    /// Number of rows in the visible window.
    #[inline]
    pub fn len(&self) -> usize {
        self.end.saturating_sub(self.start)
    }

    /// Whether the visible window contains no rows.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Calculate the visible window for fixed-height rows.
///
/// Negative scroll offsets are clamped to zero. Zero items, non-positive or
/// non-finite row/viewport sizes, or non-finite offsets return an empty range.
pub fn virtual_range(
    item_count: usize,
    row_height: f64,
    viewport_height: f64,
    scroll_offset: f64,
    overscan: usize,
) -> VirtualRange {
    let empty = VirtualRange {
        start: 0,
        end: 0,
        before_px: 0.0,
        after_px: 0.0,
    };
    if item_count == 0
        || !row_height.is_finite()
        || row_height <= 0.0
        || !viewport_height.is_finite()
        || viewport_height <= 0.0
        || !scroll_offset.is_finite()
    {
        return empty;
    }
    let scroll = scroll_offset.max(0.0);
    let first = ((scroll / row_height).floor() as usize).min(item_count);
    let last = (((scroll + viewport_height) / row_height).ceil() as usize).min(item_count);
    let start = first.saturating_sub(overscan);
    let end = last.saturating_add(overscan).min(item_count);
    VirtualRange {
        start,
        end,
        before_px: start as f64 * row_height,
        after_px: (item_count - end) as f64 * row_height,
    }
}

/// Render only the visible rows of a fixed-height list.
///
/// `scroll_offset` is the list's scroll position in pixels. Rows keep their
/// identity while scrolling, so row-local state and focus survive updates.
/// Top and bottom spacer `div`s with `data-lumivy-virtual-spacer="before|after"`
/// reserve the off-screen height; they always render and have `height:0px`
/// when no space is needed. Style and viewport wiring stay in the app.
pub fn virtual_list<T: 'static>(
    items: impl IntoIterator<Item = T>,
    scroll_offset: Signal<f64>,
    row_height: f64,
    viewport_height: f64,
    overscan: usize,
    row: impl Fn(usize, &T) -> View + 'static,
) -> View {
    let items: Rc<Vec<T>> = Rc::new(items.into_iter().collect());
    let items_len = items.len();
    let indices: Rc<Vec<Signal<usize>>> = Rc::new((0..items_len).map(signal).collect());
    let visible: Signal<Vec<Signal<usize>>> = signal(Vec::new());
    let before_style = signal(String::from("height:0px"));
    let after_style = signal(String::from("height:0px"));
    let last_range = Cell::new(None);
    let sync = {
        let indices = Rc::clone(&indices);
        move || {
            let range = virtual_range(
                items_len,
                row_height,
                viewport_height,
                scroll_offset.get(),
                overscan,
            );
            if last_range.get() == Some(range) {
                return;
            }
            last_range.set(Some(range));
            before_style.set(format!("height:{}px", range.before_px));
            after_style.set(format!("height:{}px", range.after_px));
            visible.set_always(indices[range.start..range.end].to_vec());
        }
    };
    std::mem::forget(effect(sync));
    let row = Rc::new(row);
    let rows = keyed_list(
        visible,
        |index: &usize| *index,
        move |index: Signal<usize>| {
            let i = index.get_untracked();
            (row)(i, &items[i])
        },
    );
    fragment(vec![
        el("div")
            .attr("data-lumivy-virtual-spacer", "before")
            .attr("style", before_style)
            .build(),
        rows,
        el("div")
            .attr("data-lumivy-virtual-spacer", "after")
            .attr("style", after_style)
            .build(),
    ])
}
