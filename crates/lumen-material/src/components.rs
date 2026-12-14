//! Material 3 components as plain functions returning `View`.
//! Styling lives in [`super::MATERIAL_CSS`] (CSS variables from
//! [`super::Palette`]); components emit semantic classes only —
//! readable markup, themeable without re-rendering.

use lumen_core::Signal;
use lumen_view::{el, text, View};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonVariant {
    Filled,
    Tonal,
    Outlined,
    Text,
}

/// M3 button. `label` may be a signal for dynamic captions.
pub fn button(
    label: impl Into<View>,
    variant: ButtonVariant,
    on_click: impl Fn() + 'static,
) -> View {
    let cls = match variant {
        ButtonVariant::Filled => "md-btn md-btn-filled",
        ButtonVariant::Tonal => "md-btn md-btn-tonal",
        ButtonVariant::Outlined => "md-btn md-btn-outlined",
        ButtonVariant::Text => "md-btn md-btn-text",
    };
    el("button")
        .attr("type", "button")
        .class(cls)
        .onclick(on_click)
        .child(label.into())
        .build()
}

/// Form submit button: `type="submit"` instead of `button()`'s
/// `type="button"`; click handler wired the same way.
pub fn submit_button(
    label: impl Into<View>,
    variant: ButtonVariant,
    on_click: impl Fn() + 'static,
) -> View {
    let cls = match variant {
        ButtonVariant::Filled => "md-btn md-btn-filled",
        ButtonVariant::Tonal => "md-btn md-btn-tonal",
        ButtonVariant::Outlined => "md-btn md-btn-outlined",
        ButtonVariant::Text => "md-btn md-btn-text",
    };
    el("button")
        .attr("type", "submit")
        .class(cls)
        .onclick(on_click)
        .child(label.into())
        .build()
}

pub fn card(child: View) -> View {
    el("div").class("md-card").child(child).build()
}

pub fn app_bar(title: impl Into<String>) -> View {
    el("header")
        .class("md-app-bar")
        .child(
            el("span")
                .class("md-app-bar-title")
                .child(text(title.into()))
                .build(),
        )
        .build()
}

/// Static (non-interactive) chip. Selected state is the
/// `md-chip-selected` class plus `data-selected` only: `aria-selected`
/// is invalid on a role-less `<span>`. Use [`chip_button`] when the
/// chip must be operable.
pub fn chip(label: impl Into<String>, selected: bool) -> View {
    let cls = if selected {
        "md-chip md-chip-selected"
    } else {
        "md-chip"
    };
    el("span")
        .class(cls)
        .attr("data-selected", if selected { "true" } else { "false" })
        .child(text(label.into()))
        .build()
}

/// Interactive M3 filter chip: native `<button type="button">` with
/// `aria-pressed` for the selected state (pressed = selected).
pub fn chip_button(
    label: impl Into<String>,
    selected: bool,
    on_click: impl Fn() + 'static,
) -> View {
    let cls = if selected {
        "md-chip md-chip-selected"
    } else {
        "md-chip"
    };
    el("button")
        .attr("type", "button")
        .attr("aria-pressed", if selected { "true" } else { "false" })
        .class(cls)
        .onclick(on_click)
        .child(text(label.into()))
        .build()
}

/// Stable error-span id for a field label: every non-alphanumeric
/// character becomes `-`, then `-error` is appended
/// (e.g. `Full Name` -> `Full-Name-error`).
fn field_error_id(label: &str) -> String {
    let slug: String = label
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect();
    format!("{slug}-error")
}

/// Text field: value bound from the signal, typing writes back
/// via `on_input`.
pub fn text_field(label: &str, value: Signal<String>, on_input: impl Fn(String) + 'static) -> View {
    text_field_with_error(label, value, on_input, None)
}

/// Like [`text_field`], plus validation error wiring when `error`
/// is `Some`: the input gets `aria-invalid="true"` and
/// `aria-describedby` pointing at an error span (`md-field-error`,
/// `role="alert"`) rendered after the input inside the label.
pub fn text_field_with_error(
    label: &str,
    value: Signal<String>,
    on_input: impl Fn(String) + 'static,
    error: Option<String>,
) -> View {
    let error_id = field_error_id(label);
    let mut input = el("input")
        .class("md-field-input")
        .attr("type", "text")
        .bound_attr("value", value);
    if error.is_some() {
        input = input
            .attr("aria-invalid", "true")
            .attr("aria-describedby", error_id.as_str());
    }
    let mut field = el("label")
        .class("md-field")
        .child(
            el("span")
                .class("md-field-label")
                .child(text(label.to_string()))
                .build(),
        )
        .child(input.oninput(on_input).build());
    if let Some(error) = error {
        field = field.child(
            el("span")
                .class("md-field-error")
                .attr("id", error_id.as_str())
                .attr("role", "alert")
                .child(text(error))
                .build(),
        );
    }
    field.build()
}

/// Two-way text field: the signal drives `value`, and typing writes
/// back into the signal.
pub fn bound_text_field(label: &str, value: Signal<String>) -> View {
    let writer = value.clone();
    text_field(label, value, move |s| writer.set(s))
}

pub fn headline(s: impl Into<String>) -> View {
    el("h1").class("md-headline").child(text(s.into())).build()
}

pub fn body(s: impl Into<String>) -> View {
    el("p").class("md-body").child(text(s.into())).build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_view::{render_to_string, Element};

    fn find_input(view: &View) -> &Element {
        find_input_opt(view).expect("input element")
    }

    fn find_input_opt(view: &View) -> Option<&Element> {
        match view {
            View::Element(e) if e.tag == "input" => Some(e),
            View::Element(e) => e.children.iter().find_map(find_input_opt),
            View::Fragment(cs) => cs.iter().find_map(find_input_opt),
            _ => None,
        }
    }

    #[test]
    fn filled_button_markup() {
        let v = button("Speichern", ButtonVariant::Filled, || {});
        assert_eq!(
            render_to_string(&v),
            r#"<button type="button" class="md-btn md-btn-filled">Speichern</button>"#
        );
    }

    #[test]
    fn submit_button_markup() {
        let v = submit_button("Speichern", ButtonVariant::Filled, || {});
        assert_eq!(
            render_to_string(&v),
            r#"<button type="submit" class="md-btn md-btn-filled">Speichern</button>"#
        );
    }

    #[test]
    fn text_field_shows_signal_value() {
        let value = lumen_core::signal("Ada".to_string());
        let v = text_field("Name", value.clone(), |_| {});
        let html = render_to_string(&v);
        assert!(html.contains(r#"value="Ada""#), "got: {html}");
        value.set("Bob".into());
        assert!(render_to_string(&v).contains(r#"value="Bob""#));
    }

    #[test]
    fn bound_text_field_shows_signal_value() {
        let value = lumen_core::signal("Ada".to_string());
        let v = bound_text_field("Name", value.clone());
        let html = render_to_string(&v);
        assert!(html.contains(r#"value="Ada""#), "got: {html}");
        value.set("Bob".into());
        assert!(render_to_string(&v).contains(r#"value="Bob""#));
    }

    #[test]
    fn bound_text_field_oninput_updates_signal() {
        let value = lumen_core::signal("Ada".to_string());
        let v = bound_text_field("Name", value.clone());
        let handler = find_input(&v).on_input.as_ref().expect("on_input wired");
        handler("Bob".to_string());
        assert_eq!(value.get_untracked(), "Bob");
        assert!(render_to_string(&v).contains(r#"value="Bob""#));
    }

    #[test]
    fn text_field_oninput_invokes_handler() {
        let value = lumen_core::signal(String::new());
        let writer = value.clone();
        let v = text_field("Name", value.clone(), move |s| writer.set(s.to_uppercase()));
        let handler = find_input(&v).on_input.as_ref().expect("on_input wired");
        handler("ada".to_string());
        assert_eq!(value.get_untracked(), "ADA");
    }

    #[test]
    fn chip_selected_state_is_accessible() {
        // Static span: no (invalid) aria-selected; state via class + data.
        let v = chip("Mathe", true);
        let html = render_to_string(&v);
        assert_eq!(
            html,
            r#"<span class="md-chip md-chip-selected" data-selected="true">Mathe</span>"#
        );
        assert!(!html.contains("aria-selected"), "got: {html}");
        let html = render_to_string(&chip("Mathe", false));
        assert_eq!(
            html,
            r#"<span class="md-chip" data-selected="false">Mathe</span>"#
        );
    }

    #[test]
    fn chip_button_markup_and_click() {
        use std::cell::Cell;
        use std::rc::Rc;

        let clicked = Rc::new(Cell::new(false));
        let on_click = Rc::clone(&clicked);
        let v = chip_button("Mathe", true, move || on_click.set(true));
        assert_eq!(
            render_to_string(&v),
            r#"<button type="button" aria-pressed="true" class="md-chip md-chip-selected">Mathe</button>"#
        );
        assert_eq!(
            render_to_string(&chip_button("Mathe", false, || {})),
            r#"<button type="button" aria-pressed="false" class="md-chip">Mathe</button>"#
        );
        match &v {
            View::Element(e) => e.on_click.as_ref().expect("on_click wired")(),
            _ => panic!("chip_button is a <button> element"),
        }
        assert!(clicked.get());
    }

    #[test]
    fn text_field_with_error_wires_aria() {
        let value = lumen_core::signal(String::new());
        let v = text_field_with_error(
            "Name",
            value.clone(),
            |_| {},
            Some("Name ist erforderlich".to_string()),
        );
        let html = render_to_string(&v);
        assert!(html.contains(r#"aria-invalid="true""#), "got: {html}");
        assert!(
            html.contains(r#"aria-describedby="Name-error""#),
            "got: {html}"
        );
        assert!(
            html.contains(
                r#"<span class="md-field-error" id="Name-error" role="alert">Name ist erforderlich</span>"#
            ),
            "got: {html}"
        );
    }

    #[test]
    fn text_field_with_error_slug_sanitizes_label() {
        let value = lumen_core::signal(String::new());
        let v = text_field_with_error("Full Name!", value, |_| {}, Some("Fehler".to_string()));
        let html = render_to_string(&v);
        // Non-alphanumeric -> '-': "Full Name!" -> "Full-Name-".
        assert!(
            html.contains(r#"aria-describedby="Full-Name--error""#),
            "got: {html}"
        );
        assert!(html.contains(r#"id="Full-Name--error""#), "got: {html}");
    }

    #[test]
    fn text_field_with_error_none_matches_text_field() {
        let value = lumen_core::signal("Ada".to_string());
        let with_none = text_field_with_error("Name", value.clone(), |_| {}, None);
        let plain = text_field("Name", value, |_| {});
        let html = render_to_string(&with_none);
        assert_eq!(html, render_to_string(&plain));
        assert!(!html.contains("aria-invalid"), "got: {html}");
        assert!(!html.contains("aria-describedby"), "got: {html}");
        assert!(!html.contains("md-field-error"), "got: {html}");
        assert!(!html.contains(r#"role="alert""#), "got: {html}");
    }
}
