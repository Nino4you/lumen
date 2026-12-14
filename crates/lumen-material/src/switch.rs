//! Material 3 Switch. Styling: `.md-switch`/`.md-switch-on` in
//! `MATERIAL_CSS`.

use lumen_view::{el, View};

/// M3 switch. `checked` sets `md-switch-on` + `aria-checked`; the caller
/// owns the state and toggles it in `on_click`, as with `button`.
pub fn switches(checked: bool, on_click: impl Fn() + 'static) -> View {
    let cls = if checked {
        "md-switch md-switch-on"
    } else {
        "md-switch"
    };
    el("button")
        .attr("type", "button")
        .attr("role", "switch")
        .attr("aria-checked", if checked { "true" } else { "false" })
        .class(cls)
        .onclick(on_click)
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_view::render_to_string;

    #[test]
    fn switch_on_markup() {
        let v = switches(true, || {});
        assert_eq!(
            render_to_string(&v),
            r#"<button type="button" role="switch" aria-checked="true" class="md-switch md-switch-on"></button>"#
        );
    }

    #[test]
    fn switch_off_markup() {
        let v = switches(false, || {});
        assert_eq!(
            render_to_string(&v),
            r#"<button type="button" role="switch" aria-checked="false" class="md-switch"></button>"#
        );
    }
}
