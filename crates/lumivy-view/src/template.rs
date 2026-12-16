//! Precompiled static HTML template representation emitted by `view!` on `wasm32`.

use crate::view::View;
use lumivy_core::__Buf;
use std::rc::Rc;

/// Walk opcodes shared between `lumivy-macros` (compile-time emission) and
/// `lumivy-web`'s JS template interpreter (`bridge.rs`).
pub mod walk_op {
    pub const FIRST_CHILD: u8 = 0;
    pub const NEXT_SIBLING: u8 = 1;
    pub const PARENT: u8 = 2;
    pub const STORE_ID: u8 = 3;
    pub const SET_TEXT: u8 = 4;
    pub const STORE_AND_TEXT: u8 = 5;
    pub const SET_CLICK: u8 = 6;
    pub const SET_ATTR: u8 = 7;
    pub const FIRST_SET_TEXT: u8 = 8;
    pub const FIRST_STORE_TEXT: u8 = 9;
    pub const FIRST_SET_CLICK: u8 = 10;
    pub const PARENT_NEXT: u8 = 11;
    /// Dynamic child slot (`.`) at `cur`:
    /// - tag 0 + len: static/owned text (`cur.data = str`)
    /// - tag 1 + id + len: reactive text (`NODES[id] = cur; cur.data = str`)
    /// - tag 2: empty (`cur.data = ''`)
    /// - tag 3 + id: general sub-view (`NODES[id] = cur`, mounted before `cur` and `cur` removed)
    pub const SLOT: u8 = 12;
    /// Skip static-text/slot separator:
    /// Followed by 2-byte little-endian UTF-16 length of the preceding static text.
    /// - Fresh template clone: `cur = cur.nextSibling.nextSibling` (skips `<!---->`)
    /// - Hydration: splits merged SSR text node at `u16_len` and advances to remainder.
    pub const SKIP_SEP: u8 = 13;
    /// Dynamic child slot at `cur.firstChild` (fused `FIRST_CHILD` + `SLOT` without moving `cur`).
    pub const FIRST_SLOT: u8 = 14;
}

/// One dynamic binding inside a compile-time [`TemplateView`].
#[non_exhaustive]
pub enum TemplateHole {
    /// Child expression slot (text, reactive text, element, fragment, show, keyed list, etc.).
    Slot(Box<View>),
    /// Delegated `on:click` handler (`is_spa_link`, handler).
    Click(bool, Rc<dyn Fn()>),
    /// Reactive `class:name={cond}` toggle on the element stored by the preceding `STORE_ID`.
    ClassToggle(&'static str, Rc<dyn Fn() -> bool>),
}

/// Precompiled HTML template emitted by `view!` on `wasm32`.
pub struct TemplateView {
    pub html: &'static str,
    pub walk: &'static [u8],
    pub first_tag: &'static str,
    pub root_count: u8,
    pub holes: __Buf<TemplateHole>,
}
