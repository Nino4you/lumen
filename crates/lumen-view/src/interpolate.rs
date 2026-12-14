//! Text interpolation: several static/bound parts -> one `View`.
//!
//! [`interpolate`] coalesces consecutive static parts and keeps each
//! bound part as its own `View::Dynamic` node (see its docs for the
//! honest limits of that shape).

use crate::View;
use lumen_core::Signal;

/// One piece of interpolated text: fixed, or bound to a signal.
/// Mirrors [`AttrValue`](crate::AttrValue) (`Static`/`Bound`).
#[derive(Clone)]
pub enum TextPart {
    Static(String),
    Bound(Signal<String>),
}

impl From<&str> for TextPart {
    fn from(s: &str) -> Self {
        Self::Static(s.to_string())
    }
}

impl From<String> for TextPart {
    fn from(s: String) -> Self {
        Self::Static(s)
    }
}

impl From<Signal<String>> for TextPart {
    fn from(s: Signal<String>) -> Self {
        Self::Bound(s)
    }
}

/// Build a view that renders `parts` in order, e.g. a greeting with a
/// live name in the middle.
///
/// ```rust
/// use lumen_core::signal;
/// use lumen_view::interpolate::{interpolate, TextPart};
/// use lumen_view::{el, render_to_string};
///
/// let name = signal("Welt".to_string());
/// let v = el("p")
///     .child(interpolate([
///         TextPart::Static("Hallo ".into()),
///         TextPart::Bound(name.clone()),
///         TextPart::Static("!".into()),
///     ]))
///     .build();
/// assert_eq!(render_to_string(&v), "<p>Hallo Welt!</p>");
/// name.set("Lumen".into());
/// assert_eq!(render_to_string(&v), "<p>Hallo Lumen!</p>");
/// ```
///
/// # Shape of the result
///
/// - Mixed parts return `View::Fragment` of alternating `View::Text`
///   and `View::Dynamic` nodes. Consecutive static parts are coalesced
///   into one `Text` node; empty static parts are dropped.
///   SSR output is the concatenation of all parts, in order.
/// - Degenerate cases collapse: no (non-empty) parts -> `View::Empty`,
///   one part -> that single `Text`/`Dynamic` node, all-static ->
///   one coalesced `Text` node.
/// - The part list is fixed at call time. Values stay live through
///   their signals; adding/removing parts requires rebuilding the view.
///
/// # Honest limits
///
/// This does **not** produce one combined `View::Dynamic` for several
/// signals, and with the current API it cannot do so cleanly:
///
/// - `View::Dynamic` holds a single `Signal<String>`. Combining inputs
///   would need a derived string signal kept alive by an effect.
///   `Computed<String>` in `lumen-core` has no public accessor for its
///   inner signal, and a hand-rolled `Effect` writing a backing signal
///   has nowhere to live: `View` stores no effect handle, dropping an
///   `Effect` disposes it, and `mem::forget`-ing it would leak the
///   computation (and its registry entry) forever with no disposal
///   path. A future single-node version needs a core-API change
///   (e.g. `Computed -> Signal`), not a workaround here.
/// - So each `Bound` part stays its own `Dynamic` node: the WASM
///   renderer makes one DOM text node and one effect per `Dynamic`.
///   That matches AGENTS.md ("one effect per text node") and is the
///   same shape as hand-writing `fragment([text(..), sig.into(), ..])`.
///   Cost: several adjacent DOM text nodes instead of one.
///   Benefit: changing one signal rewrites only its own node; no
///   combined string is rebuilt when any part changes.
/// - Only `Signal<String>` can be bound. Non-string signals are not
///   formatted/mapped here: deriving a `Signal<String>` from e.g. a
///   `Signal<u32>` hits the same missing-accessor problem above.
///   Format/map such values in the signal you pass in.
///
/// # Performance
///
/// One pass over `parts`, one `Vec` pre-sized from the iterator's
/// lower-bound `size_hint`, consecutive statics merged into a single
/// allocation (the first chunk is moved, not copied).
pub fn interpolate(parts: impl IntoIterator<Item = TextPart>) -> View {
    let iter = parts.into_iter();
    let mut children = Vec::with_capacity(iter.size_hint().0);
    let mut pending = String::new();

    for part in iter {
        match part {
            TextPart::Static(s) => {
                if pending.is_empty() {
                    pending = s;
                } else {
                    pending.push_str(&s);
                }
            }
            TextPart::Bound(sig) => {
                if !pending.is_empty() {
                    children.push(View::Text(std::mem::take(&mut pending)));
                }
                children.push(View::Dynamic(sig));
            }
        }
    }
    if !pending.is_empty() {
        children.push(View::Text(pending));
    }

    match children.len() {
        0 => View::Empty,
        1 => children.into_iter().next().unwrap_or(View::Empty),
        _ => View::Fragment(children),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{el, render_to_string};
    use lumen_core::signal;

    #[test]
    fn mixed_parts_render_in_order_and_update() {
        let name = signal("Welt".to_string());
        let v = el("p")
            .child(interpolate([
                TextPart::Static("Hallo ".into()),
                TextPart::Bound(name.clone()),
                TextPart::Static("!".into()),
            ]))
            .build();
        assert_eq!(render_to_string(&v), "<p>Hallo Welt!</p>");
        name.set("Lumen".into());
        assert_eq!(render_to_string(&v), "<p>Hallo Lumen!</p>");
    }

    #[test]
    fn mixed_parts_are_fragment_of_text_and_dynamic() {
        let s = signal("x".to_string());
        let v = interpolate([
            TextPart::Static("a".into()),
            TextPart::Bound(s),
            TextPart::Static("b".into()),
        ]);
        match &v {
            View::Fragment(children) => {
                assert_eq!(children.len(), 3);
                assert!(matches!(&children[0], View::Text(t) if t == "a"));
                assert!(matches!(&children[1], View::Dynamic(_)));
                assert!(matches!(&children[2], View::Text(t) if t == "b"));
            }
            _ => panic!("expected Fragment"),
        }
    }

    #[test]
    fn single_bound_part_is_one_dynamic() {
        let s = signal("x".to_string());
        let v = interpolate([TextPart::Bound(s.clone())]);
        assert!(matches!(v, View::Dynamic(_)));
        s.set("y".into());
        assert_eq!(render_to_string(&v), "y");
    }

    #[test]
    fn multiple_bounds_stay_separate_dynamic_nodes() {
        let a = signal("A".to_string());
        let b = signal("B".to_string());
        let v = interpolate([
            TextPart::Bound(a.clone()),
            TextPart::Static("-".into()),
            TextPart::Bound(b.clone()),
        ]);
        match &v {
            View::Fragment(children) => {
                assert_eq!(children.len(), 3);
                assert!(matches!(&children[0], View::Dynamic(_)));
                assert!(matches!(&children[2], View::Dynamic(_)));
            }
            _ => panic!("expected Fragment"),
        }
        assert_eq!(render_to_string(&v), "A-B");
        // Each bound part updates independently via its own signal.
        a.set("a2".into());
        assert_eq!(render_to_string(&v), "a2-B");
        b.set("b2".into());
        assert_eq!(render_to_string(&v), "a2-b2");
    }

    #[test]
    fn all_static_parts_coalesce_into_one_text() {
        let v = interpolate([
            TextPart::Static("Hel".into()),
            TextPart::Static(String::new()),
            TextPart::Static("lo".into()),
        ]);
        match &v {
            View::Text(t) => assert_eq!(t, "Hello"),
            _ => panic!("expected single Text"),
        }
        assert_eq!(render_to_string(&v), "Hello");
    }

    #[test]
    fn empty_parts_render_empty() {
        let v = interpolate([]);
        assert!(matches!(v, View::Empty));
        assert_eq!(render_to_string(&v), "");

        // Empty statics alone also collapse to Empty (no empty Text).
        let v = interpolate([TextPart::Static(String::new())]);
        assert!(matches!(v, View::Empty));
    }

    #[test]
    fn from_conversions_match_attr_value_style() {
        let s = signal("dyn".to_string());
        let parts: Vec<TextPart> = vec!["a".into(), String::from("b").into(), s.clone().into()];
        let v = interpolate(parts);
        assert_eq!(render_to_string(&v), "abdyn");
        s.set("z".into());
        assert_eq!(render_to_string(&v), "abz");
    }

    #[test]
    fn values_are_escaped_like_dynamic_text() {
        let s = signal("<script>".to_string());
        let v = interpolate([TextPart::Static("<b>".into()), TextPart::Bound(s)]);
        assert_eq!(render_to_string(&v), "&lt;b&gt;&lt;script&gt;");
    }
}
