//! M3 checkbox. Styling: the `md-checkbox*` rules in `MATERIAL_CSS`,
//! using only `var(--md-*)` tokens.

use lumen_view::{el, text, View};

/// M3 checkbox. `checked` is caller-owned state; `on_click` toggles it
/// (same `Fn() + 'static` shape as `button` in `components.rs`).
///
/// Semantics choice: a `<button type="button">` carrying
/// `role="checkbox"` and `aria-checked`, instead of
/// `<input type="checkbox">`. Rationale: the stub stays consistent
/// with the existing `onclick`-only builder and the M3 checkmark is
/// drawn by our own markup/CSS, while assistive tech still announces
/// checkbox state via the role. Trade-off: no native form
/// submission/`:checked` — state lives in the caller's `bool`.
/// (`type="checkbox"` on a `<button>` would be invalid HTML.)
pub fn checkbox(checked: bool, on_click: impl Fn() + 'static) -> View {
    let cls = if checked {
        "md-checkbox md-checkbox-checked"
    } else {
        "md-checkbox"
    };
    let mut b = el("button")
        .attr("type", "button")
        .attr("role", "checkbox")
        .attr("aria-checked", if checked { "true" } else { "false" })
        .class(cls)
        .onclick(on_click);
    if checked {
        b = b.child(
            el("span")
                .class("md-checkbox-check")
                .attr("aria-hidden", "true")
                .child(text("✓"))
                .build(),
        );
    }
    b.build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_view::render_to_string;

    #[test]
    fn unchecked_checkbox_markup() {
        let v = checkbox(false, || {});
        assert_eq!(
            render_to_string(&v),
            r#"<button type="button" role="checkbox" aria-checked="false" class="md-checkbox"></button>"#
        );
    }

    #[test]
    fn checked_checkbox_markup() {
        let v = checkbox(true, || {});
        assert_eq!(
            render_to_string(&v),
            r#"<button type="button" role="checkbox" aria-checked="true" class="md-checkbox md-checkbox-checked"><span class="md-checkbox-check" aria-hidden="true">✓</span></button>"#
        );
    }
}
