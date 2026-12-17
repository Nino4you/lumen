//! Headless virtualized lists with fixed-height rows.
//!
//! [`virtual_range`] is the pure calculation: it maps item count, row height,
//! viewport height and a scroll offset to the visible range and the spacer
//! sizes above and below it. [`virtual_list`] renders only that window and
//! recomputes it whenever `scroll_offset` changes. Styling stays in the app;
//! the generated spacers only carry their height.

use crate::builder::el;
use crate::control::dyn_view;
use crate::fragment;
use crate::view::View;
use lumivy_core::Signal;
use std::rc::Rc;

/// Visible item window and spacer heights for a fixed-height virtual list.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct VirtualRange {
    /// First rendered item index.
    pub start: usize,
    /// Exclusive end index.
    pub end: usize,
    /// Height of the spacer above the window, in pixels.
    pub before_px: f64,
    /// Height of the spacer below the window, in pixels.
    pub after_px: f64,
}

impl VirtualRange {
    /// Number of rendered rows (`end - start`).
    #[inline]
    pub fn len(&self) -> usize {
        self.end.saturating_sub(self.start)
    }

    /// True when no row is in the window.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Compute the visible window for fixed-height rows.
///
/// `overscan` adds that many extra rows above and below the visible window.
/// Non-positive or non-finite sizes, offsets and counts produce an empty
/// range instead of panicking or returning `NaN` spacers.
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
    let visible = (viewport_height / row_height).ceil() as usize;
    let start = first.saturating_sub(overscan);
    let end = first
        .saturating_add(visible)
        .saturating_add(overscan)
        .min(item_count);
    VirtualRange {
        start,
        end,
        before_px: start as f64 * row_height,
        after_px: (item_count - end) as f64 * row_height,
    }
}

/// Render only the visible rows of a fixed-height virtual list.
///
/// `scroll_offset` is read reactively: when it changes the visible rows and
/// spacers are replaced with the new window. `row(i, item)` builds each row;
/// apps provide their own element and styles, including any scroll container.
/// A spacer is emitted only when its height is positive and carries
/// `data-lumivy-virtual-spacer="before"` or `"after"` plus its `height`.
pub fn virtual_list<T: 'static>(
    items: impl IntoIterator<Item = T>,
    scroll_offset: Signal<f64>,
    row_height: f64,
    viewport_height: f64,
    overscan: usize,
    row: impl Fn(usize, &T) -> View + 'static,
) -> View {
    let items: Rc<Vec<T>> = Rc::new(items.into_iter().collect());
    let row = Rc::new(row);
    dyn_view(move || {
        let range = virtual_range(
            items.len(),
            row_height,
            viewport_height,
            scroll_offset.get(),
            overscan,
        );
        let mut children = Vec::with_capacity(range.len() + 2);
        if range.before_px > 0.0 {
            children.push(spacer("before", range.before_px));
        }
        for i in range.start..range.end {
            children.push(row(i, &items[i]));
        }
        if range.after_px > 0.0 {
            children.push(spacer("after", range.after_px));
        }
        fragment(children)
    })
}

fn spacer(which: &'static str, height: f64) -> View {
    el("div")
        .attr("data-lumivy-virtual-spacer", which)
        .attr("style", format!("height:{height}px"))
        .build()
}
