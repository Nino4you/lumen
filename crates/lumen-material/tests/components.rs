use std::collections::BTreeSet;

use lumen_material::{app_bar, body, button, card, chip, headline, ButtonVariant, MATERIAL_CSS};
use lumen_view::{render_to_string, text};

// Class names defined as selectors in MATERIAL_CSS (e.g. `.md-btn{...}`).
fn css_classes() -> BTreeSet<String> {
    let mut classes = BTreeSet::new();
    let bytes = MATERIAL_CSS.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i] != b'.' {
            continue;
        }
        let start = i + 1;
        let mut end = start;
        while end < bytes.len()
            && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'-' || bytes[end] == b'_')
        {
            end += 1;
        }
        let name = &MATERIAL_CSS[start..end];
        if name.starts_with("md-") {
            classes.insert(name.to_string());
        }
    }
    classes
}

// Whitespace-separated tokens of every class="..." attribute in `html`.
fn class_tokens(html: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let mut rest = html;
    while let Some(start) = rest.find("class=\"") {
        rest = &rest[start + "class=\"".len()..];
        let Some(end) = rest.find('"') else { break };
        tokens.extend(rest[..end].split_whitespace());
        rest = &rest[end + 1..];
    }
    tokens
}

// Every expected class is emitted and defined in MATERIAL_CSS, and every
// class emitted in `html` is defined there too.
fn assert_classes(html: &str, expected: &[&str]) {
    let defined = css_classes();
    let emitted = class_tokens(html);
    for class in expected {
        assert!(
            emitted.contains(class),
            "expected class {class:?} in rendered HTML: {html}"
        );
        assert!(
            defined.contains(*class),
            "expected class {class:?} defined in MATERIAL_CSS"
        );
    }
    for class in &emitted {
        assert!(
            defined.contains(*class),
            "rendered class {class:?} not defined in MATERIAL_CSS: {html}"
        );
    }
}

fn button_variants() -> Vec<(ButtonVariant, &'static str)> {
    vec![
        (ButtonVariant::Filled, "md-btn-filled"),
        (ButtonVariant::Tonal, "md-btn-tonal"),
        (ButtonVariant::Outlined, "md-btn-outlined"),
        (ButtonVariant::Text, "md-btn-text"),
    ]
}

#[test]
fn button_filled() {
    let html = render_to_string(&button("Save", ButtonVariant::Filled, || {}));
    assert_eq!(
        html,
        r#"<button type="button" class="md-btn md-btn-filled">Save</button>"#
    );
    assert_classes(&html, &["md-btn", "md-btn-filled"]);
}

#[test]
fn button_tonal() {
    let html = render_to_string(&button("Save", ButtonVariant::Tonal, || {}));
    assert_eq!(
        html,
        r#"<button type="button" class="md-btn md-btn-tonal">Save</button>"#
    );
    assert_classes(&html, &["md-btn", "md-btn-tonal"]);
}

#[test]
fn button_outlined() {
    let html = render_to_string(&button("Save", ButtonVariant::Outlined, || {}));
    assert_eq!(
        html,
        r#"<button type="button" class="md-btn md-btn-outlined">Save</button>"#
    );
    assert_classes(&html, &["md-btn", "md-btn-outlined"]);
}

#[test]
fn button_text() {
    let html = render_to_string(&button("Save", ButtonVariant::Text, || {}));
    assert_eq!(
        html,
        r#"<button type="button" class="md-btn md-btn-text">Save</button>"#
    );
    assert_classes(&html, &["md-btn", "md-btn-text"]);
}

#[test]
fn button_all_variants_share_base_class() {
    for (variant, variant_class) in button_variants() {
        let html = render_to_string(&button("Save", variant, || {}));
        assert_classes(&html, &["md-btn", variant_class]);
        assert!(html.starts_with(r#"<button type="button""#), "html: {html}");
        assert!(html.ends_with(">Save</button>"), "html: {html}");
    }
}

#[test]
fn card_markup() {
    let html = render_to_string(&card(text("Inhalt")));
    assert_eq!(html, r#"<div class="md-card">Inhalt</div>"#);
    assert_classes(&html, &["md-card"]);
}

#[test]
fn chip_selected() {
    let html = render_to_string(&chip("Mathe", true));
    assert_eq!(
        html,
        r#"<span class="md-chip md-chip-selected" data-selected="true">Mathe</span>"#
    );
    assert!(html.contains(r#"data-selected="true""#), "html: {html}");
    assert!(!html.contains("aria-selected"), "html: {html}");
    assert_classes(&html, &["md-chip", "md-chip-selected"]);
}

#[test]
fn chip_unselected() {
    let html = render_to_string(&chip("Mathe", false));
    assert_eq!(
        html,
        r#"<span class="md-chip" data-selected="false">Mathe</span>"#
    );
    assert!(html.contains(r#"data-selected="false""#), "html: {html}");
    assert!(!class_tokens(&html).contains(&"md-chip-selected"));
    assert_classes(&html, &["md-chip"]);
}

#[test]
fn app_bar_markup() {
    let html = render_to_string(&app_bar("Titel"));
    assert_eq!(
        html,
        r#"<header class="md-app-bar"><span class="md-app-bar-title">Titel</span></header>"#
    );
    assert_classes(&html, &["md-app-bar", "md-app-bar-title"]);
}

#[test]
fn headline_markup() {
    let html = render_to_string(&headline("Titel"));
    assert_eq!(html, r#"<h1 class="md-headline">Titel</h1>"#);
    assert_classes(&html, &["md-headline"]);
}

#[test]
fn body_markup() {
    let html = render_to_string(&body("Text"));
    assert_eq!(html, r#"<p class="md-body">Text</p>"#);
    assert_classes(&html, &["md-body"]);
}

#[test]
fn rendered_classes_are_defined_in_material_css() {
    let mut rendered: Vec<String> = button_variants()
        .iter()
        .map(|&(variant, _)| render_to_string(&button("Save", variant, || {})))
        .collect();
    rendered.push(render_to_string(&card(text("Inhalt"))));
    rendered.push(render_to_string(&chip("Mathe", true)));
    rendered.push(render_to_string(&chip("Mathe", false)));
    rendered.push(render_to_string(&app_bar("Titel")));
    rendered.push(render_to_string(&headline("Titel")));
    rendered.push(render_to_string(&body("Text")));

    let defined = css_classes();
    let expected: BTreeSet<&str> = [
        "md-btn",
        "md-btn-filled",
        "md-btn-tonal",
        "md-btn-outlined",
        "md-btn-text",
        "md-card",
        "md-chip",
        "md-chip-selected",
        "md-app-bar",
        "md-app-bar-title",
        "md-headline",
        "md-body",
    ]
    .into_iter()
    .collect();

    for class in &expected {
        assert!(
            defined.contains(*class),
            "expected class {class:?} defined in MATERIAL_CSS"
        );
    }

    let emitted: BTreeSet<&str> = rendered
        .iter()
        .flat_map(|html| class_tokens(html))
        .collect();
    assert_eq!(emitted, expected);
    for class in &emitted {
        assert!(
            defined.contains(*class),
            "rendered class {class:?} not defined in MATERIAL_CSS"
        );
    }
}
