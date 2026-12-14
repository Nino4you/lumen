use std::collections::BTreeSet;

use lumen_material::{
    button, dialog, page, sidebar, sidebar_item, snackbar, snackbar_host, ButtonVariant,
    MATERIAL_CSS,
};
// `layout`/`LayoutParts` are not re-exported at the crate root yet
// (lib.rs only re-exports page/sidebar/sidebar_item); reach them via
// the public `layout` module.
use lumen_material::layout::{layout, LayoutParts};
use lumen_view::{el, render_to_string, text};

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

// The emitted class set equals `expected`, and every emitted class is
// defined in MATERIAL_CSS. Missing classes are reported all at once.
fn assert_classes_defined(html: &str, expected: &[&str]) {
    let emitted: BTreeSet<&str> = class_tokens(html).into_iter().collect();
    let expected: BTreeSet<&str> = expected.iter().copied().collect();
    assert_eq!(emitted, expected, "emitted classes differ for html: {html}");
    let defined = css_classes();
    let missing: Vec<&str> = emitted
        .iter()
        .copied()
        .filter(|class| !defined.contains(*class))
        .collect();
    assert!(
        missing.is_empty(),
        "classes emitted in {html:?} but not defined in MATERIAL_CSS: {missing:?}"
    );
}

#[test]
fn dialog_markup() {
    let html = render_to_string(&dialog(
        "Delete this note?",
        "delete-note-title",
        text("This cannot be undone."),
        vec![
            button("Cancel", ButtonVariant::Text, || {}),
            button("Delete", ButtonVariant::Filled, || {}),
        ],
    ));
    assert_eq!(
        html,
        r#"<dialog class="md-dialog" aria-labelledby="delete-note-title"><h2 id="delete-note-title">Delete this note?</h2>This cannot be undone.<div class="md-dialog-actions"><button type="button" class="md-btn md-btn-text">Cancel</button><button type="button" class="md-btn md-btn-filled">Delete</button></div></dialog>"#
    );
}

#[test]
fn dialog_empty_actions_markup() {
    let html = render_to_string(&dialog("Title", "t1", text("Body"), vec![]));
    assert_eq!(
        html,
        r#"<dialog class="md-dialog" aria-labelledby="t1"><h2 id="t1">Title</h2>Body<div class="md-dialog-actions"></div></dialog>"#
    );
}

#[test]
fn snackbar_with_action_markup() {
    let html = render_to_string(&snackbar("Gespeichert", Some("Rückgängig"), || {}));
    assert_eq!(
        html,
        r#"<div role="status" class="md-snackbar"><span class="md-snackbar-text">Gespeichert</span><button type="button" class="md-btn md-snackbar-action">Rückgängig</button></div>"#
    );
}

#[test]
fn snackbar_without_action_markup() {
    let html = render_to_string(&snackbar("Gespeichert", None, || {}));
    assert_eq!(
        html,
        r#"<div role="status" class="md-snackbar"><span class="md-snackbar-text">Gespeichert</span></div>"#
    );
    assert!(!html.contains("md-snackbar-action"), "html: {html}");
    assert!(!html.contains("<button"), "html: {html}");
}

#[test]
fn snackbar_host_markup() {
    let html = render_to_string(&snackbar_host());
    assert_eq!(
        html,
        r#"<div aria-live="polite" class="md-snackbar-host"></div>"#
    );
}

#[test]
fn page_markup() {
    let html = render_to_string(&page(text("Hello")));
    assert_eq!(
        html,
        r#"<main id="md-main" class="md-page" tabindex="-1">Hello</main>"#
    );
}

#[test]
fn sidebar_markup() {
    let html = render_to_string(&sidebar(
        "Primary",
        vec![
            sidebar_item("Home", "/", true),
            sidebar_item("Notes", "/notes", false),
        ],
    ));
    assert_eq!(
        html,
        r#"<aside class="md-sidebar"><nav class="md-sidebar-nav" aria-label="Primary"><ul class="md-sidebar-list"><li><a class="md-sidebar-item md-sidebar-item-active" href="/" aria-current="page"><span class="md-sidebar-label">Home</span></a></li><li><a class="md-sidebar-item" href="/notes"><span class="md-sidebar-label">Notes</span></a></li></ul></nav></aside>"#
    );
}

#[test]
fn sidebar_empty_items_markup() {
    let html = render_to_string(&sidebar("Primary", Vec::new()));
    assert_eq!(
        html,
        r#"<aside class="md-sidebar"><nav class="md-sidebar-nav" aria-label="Primary"><ul class="md-sidebar-list"></ul></nav></aside>"#
    );
}

#[test]
fn sidebar_item_active_markup() {
    let html = render_to_string(&sidebar_item("Home", "/", true));
    assert_eq!(
        html,
        r#"<li><a class="md-sidebar-item md-sidebar-item-active" href="/" aria-current="page"><span class="md-sidebar-label">Home</span></a></li>"#
    );
}

#[test]
fn sidebar_item_inactive_markup() {
    let html = render_to_string(&sidebar_item("Notes", "/notes", false));
    assert_eq!(
        html,
        r#"<li><a class="md-sidebar-item" href="/notes"><span class="md-sidebar-label">Notes</span></a></li>"#
    );
    assert!(!html.contains("aria-current"), "html: {html}");
    assert!(!html.contains("md-sidebar-item-active"), "html: {html}");
}

#[test]
fn layout_with_all_slots_markup() {
    let html = render_to_string(&layout(LayoutParts {
        skip_label: "Skip to content".to_string(),
        sidebar: Some(sidebar("Primary", vec![sidebar_item("Home", "/", true)])),
        header: Some(el("header").child(text("Header")).build()),
        content: text("Content"),
    }));
    assert_eq!(
        html,
        r##"<a class="md-skip-link" href="#md-main">Skip to content</a><header>Header</header><div class="md-layout-body"><aside class="md-sidebar"><nav class="md-sidebar-nav" aria-label="Primary"><ul class="md-sidebar-list"><li><a class="md-sidebar-item md-sidebar-item-active" href="/" aria-current="page"><span class="md-sidebar-label">Home</span></a></li></ul></nav></aside><main id="md-main" class="md-page" tabindex="-1">Content</main></div>"##
    );
}

#[test]
fn layout_without_optional_slots_markup() {
    let html = render_to_string(&layout(LayoutParts {
        skip_label: "Skip".to_string(),
        sidebar: None,
        header: None,
        content: text("Content"),
    }));
    assert_eq!(
        html,
        r##"<a class="md-skip-link" href="#md-main">Skip</a><div class="md-layout-body"><main id="md-main" class="md-page" tabindex="-1">Content</main></div>"##
    );
}

#[test]
fn dialog_classes_defined_in_material_css() {
    let html = render_to_string(&dialog(
        "Delete this note?",
        "delete-note-title",
        text("This cannot be undone."),
        vec![
            button("Cancel", ButtonVariant::Text, || {}),
            button("Delete", ButtonVariant::Filled, || {}),
        ],
    ));
    assert_classes_defined(
        &html,
        &[
            "md-dialog",
            "md-dialog-actions",
            "md-btn",
            "md-btn-text",
            "md-btn-filled",
        ],
    );
}

#[test]
fn snackbar_with_action_classes_defined_in_material_css() {
    let html = render_to_string(&snackbar("Gespeichert", Some("Rückgängig"), || {}));
    assert_classes_defined(
        &html,
        &[
            "md-snackbar",
            "md-snackbar-text",
            "md-btn",
            "md-snackbar-action",
        ],
    );
}

#[test]
fn snackbar_without_action_classes_defined_in_material_css() {
    let html = render_to_string(&snackbar("Gespeichert", None, || {}));
    assert_classes_defined(&html, &["md-snackbar", "md-snackbar-text"]);
}

#[test]
fn snackbar_host_class_defined_in_material_css() {
    let html = render_to_string(&snackbar_host());
    assert_classes_defined(&html, &["md-snackbar-host"]);
}

#[test]
fn page_class_defined_in_material_css() {
    let html = render_to_string(&page(text("Hello")));
    assert_classes_defined(&html, &["md-page"]);
}

#[test]
fn sidebar_classes_defined_in_material_css() {
    let html = render_to_string(&sidebar("Primary", vec![sidebar_item("Home", "/", true)]));
    assert_classes_defined(
        &html,
        &[
            "md-sidebar",
            "md-sidebar-nav",
            "md-sidebar-list",
            "md-sidebar-item",
            "md-sidebar-item-active",
            "md-sidebar-label",
        ],
    );
}

#[test]
fn sidebar_item_active_classes_defined_in_material_css() {
    let html = render_to_string(&sidebar_item("Home", "/", true));
    assert_classes_defined(
        &html,
        &[
            "md-sidebar-item",
            "md-sidebar-item-active",
            "md-sidebar-label",
        ],
    );
}

#[test]
fn sidebar_item_inactive_classes_defined_in_material_css() {
    let html = render_to_string(&sidebar_item("Notes", "/notes", false));
    assert_classes_defined(&html, &["md-sidebar-item", "md-sidebar-label"]);
}

#[test]
fn layout_classes_defined_in_material_css() {
    let html = render_to_string(&layout(LayoutParts {
        skip_label: "Skip".to_string(),
        sidebar: None,
        header: None,
        content: text("Content"),
    }));
    assert_classes_defined(&html, &["md-skip-link", "md-layout-body", "md-page"]);
}

#[test]
fn all_emitted_classes_defined_in_material_css() {
    let rendered = [
        render_to_string(&dialog(
            "Title",
            "t1",
            text("Body"),
            vec![button("OK", ButtonVariant::Text, || {})],
        )),
        render_to_string(&snackbar("Gespeichert", Some("Rückgängig"), || {})),
        render_to_string(&snackbar("Gespeichert", None, || {})),
        render_to_string(&snackbar_host()),
        render_to_string(&page(text("Hello"))),
        render_to_string(&sidebar(
            "Primary",
            vec![
                sidebar_item("Home", "/", true),
                sidebar_item("Notes", "/notes", false),
            ],
        )),
        render_to_string(&sidebar_item("Home", "/", true)),
        render_to_string(&sidebar_item("Notes", "/notes", false)),
        render_to_string(&layout(LayoutParts {
            skip_label: "Skip".to_string(),
            sidebar: None,
            header: None,
            content: text("Content"),
        })),
    ];
    let defined = css_classes();
    let emitted: BTreeSet<&str> = rendered
        .iter()
        .flat_map(|html| class_tokens(html))
        .collect();
    let missing: Vec<&str> = emitted
        .iter()
        .copied()
        .filter(|class| !defined.contains(*class))
        .collect();
    assert!(
        missing.is_empty(),
        "classes emitted by new components but not defined in MATERIAL_CSS: {missing:?}"
    );
}
