//! Material 3 layout pieces: `layout`, `page`, `sidebar`, `sidebar_item`.
//!
//! Styling: `md-page` / `md-sidebar*` rules in `MATERIAL_CSS`.
//! Required CSS not yet in `MATERIAL_CSS` (integrator adds it):
//! `md-skip-link` (visually hidden until focused) and `md-layout-body`
//! (row holding the sidebar slot plus `page()`).

use lumen_view::{el, fragment, text, View};

/// Slots for [`layout`]. Named fields: `sidebar` and `header` are both
/// `Option<View>` and would swap silently as positionals.
pub struct LayoutParts {
    pub skip_label: String,
    pub sidebar: Option<View>,
    pub header: Option<View>,
    pub content: View,
}

/// App shell: skip link, header slot (if any), then a `md-layout-body`
/// row holding the sidebar slot (if any) plus `page(content)`.
/// Owns exactly one `<main id="md-main">` via `page()`; use one
/// `layout()` (or standalone `page()`) per tree.
pub fn layout(parts: LayoutParts) -> View {
    let mut top = Vec::with_capacity(3);
    top.push(
        el("a")
            .class("md-skip-link")
            .attr("href", "#md-main")
            .child(text(parts.skip_label))
            .build(),
    );
    if let Some(header) = parts.header {
        top.push(header);
    }
    top.push(
        el("div")
            .class("md-layout-body")
            .child_opt(parts.sidebar)
            .child(page(parts.content))
            .build(),
    );
    fragment(top)
}

/// The single `<main>` of a tree: skip-link target and content column.
/// Exactly one `page()` per tree (caller contract, as in docs/layout.md).
pub fn page(content: View) -> View {
    el("main")
        .attr("id", "md-main")
        .class("md-page")
        .attr("tabindex", "-1")
        .child(content)
        .build()
}

/// Navigation pane: `<aside><nav aria-label><ul>…items…</ul></nav></aside>`.
/// Items are expected to be `sidebar_item()` views (an `<li>` each).
pub fn sidebar(label: &str, items: Vec<View>) -> View {
    el("aside")
        .class("md-sidebar")
        .child(
            el("nav")
                .class("md-sidebar-nav")
                .attr("aria-label", label)
                .child(el("ul").class("md-sidebar-list").children(items).build())
                .build(),
        )
        .build()
}

/// One navigation entry: `<li><a href>label</a></li>`. Active entries
/// get `md-sidebar-item-active` and `aria-current="page"`; inactive
/// entries get neither (no `aria-current` attribute at all).
pub fn sidebar_item(label: &str, href: &str, active: bool) -> View {
    let cls = if active {
        "md-sidebar-item md-sidebar-item-active"
    } else {
        "md-sidebar-item"
    };
    let mut link = el("a").class(cls).attr("href", href);
    if active {
        link = link.attr("aria-current", "page");
    }
    el("li")
        .child(
            link.child(
                el("span")
                    .class("md-sidebar-label")
                    .child(text(label))
                    .build(),
            )
            .build(),
        )
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_view::render_to_string;

    #[test]
    fn page_markup() {
        let v = page(text("Hello"));
        assert_eq!(
            render_to_string(&v),
            r#"<main id="md-main" class="md-page" tabindex="-1">Hello</main>"#
        );
    }

    #[test]
    fn sidebar_markup() {
        let v = sidebar(
            "Primary",
            vec![
                sidebar_item("Home", "/", true),
                sidebar_item("Notes", "/notes", false),
            ],
        );
        assert_eq!(
            render_to_string(&v),
            r#"<aside class="md-sidebar"><nav class="md-sidebar-nav" aria-label="Primary"><ul class="md-sidebar-list"><li><a class="md-sidebar-item md-sidebar-item-active" href="/" aria-current="page"><span class="md-sidebar-label">Home</span></a></li><li><a class="md-sidebar-item" href="/notes"><span class="md-sidebar-label">Notes</span></a></li></ul></nav></aside>"#
        );
    }

    #[test]
    fn sidebar_empty_items_markup() {
        let v = sidebar("Primary", Vec::new());
        assert_eq!(
            render_to_string(&v),
            r#"<aside class="md-sidebar"><nav class="md-sidebar-nav" aria-label="Primary"><ul class="md-sidebar-list"></ul></nav></aside>"#
        );
    }

    #[test]
    fn sidebar_item_active_markup() {
        let v = sidebar_item("Home", "/", true);
        assert_eq!(
            render_to_string(&v),
            r#"<li><a class="md-sidebar-item md-sidebar-item-active" href="/" aria-current="page"><span class="md-sidebar-label">Home</span></a></li>"#
        );
    }

    #[test]
    fn sidebar_item_inactive_markup() {
        let v = sidebar_item("Notes", "/notes", false);
        let out = render_to_string(&v);
        assert_eq!(
            out,
            r#"<li><a class="md-sidebar-item" href="/notes"><span class="md-sidebar-label">Notes</span></a></li>"#
        );
        assert!(!out.contains("aria-current"));
        assert!(!out.contains("md-sidebar-item-active"));
    }

    #[test]
    fn sidebar_item_escapes_label_and_href() {
        let v = sidebar_item("<Home>", "/a\"b", false);
        assert_eq!(
            render_to_string(&v),
            r#"<li><a class="md-sidebar-item" href="/a&quot;b"><span class="md-sidebar-label">&lt;Home&gt;</span></a></li>"#
        );
    }

    #[test]
    fn layout_full_markup() {
        let v = layout(LayoutParts {
            skip_label: "Skip to content".to_string(),
            sidebar: Some(sidebar("Primary", vec![sidebar_item("Home", "/", true)])),
            header: Some(crate::components::app_bar("App")),
            content: text("Hello"),
        });
        let out = render_to_string(&v);
        assert_eq!(
            out,
            r##"<a class="md-skip-link" href="#md-main">Skip to content</a><header class="md-app-bar"><span class="md-app-bar-title">App</span></header><div class="md-layout-body"><aside class="md-sidebar"><nav class="md-sidebar-nav" aria-label="Primary"><ul class="md-sidebar-list"><li><a class="md-sidebar-item md-sidebar-item-active" href="/" aria-current="page"><span class="md-sidebar-label">Home</span></a></li></ul></nav></aside><main id="md-main" class="md-page" tabindex="-1">Hello</main></div>"##
        );
        assert_eq!(out.matches("<main").count(), 1);
        assert_eq!(out.matches("id=\"md-main\"").count(), 1);
    }

    #[test]
    fn layout_without_sidebar_or_header_markup() {
        let v = layout(LayoutParts {
            skip_label: "Skip to content".to_string(),
            sidebar: None,
            header: None,
            content: text("Hello"),
        });
        let out = render_to_string(&v);
        assert_eq!(
            out,
            r##"<a class="md-skip-link" href="#md-main">Skip to content</a><div class="md-layout-body"><main id="md-main" class="md-page" tabindex="-1">Hello</main></div>"##
        );
        assert!(!out.contains("<aside"));
        assert!(!out.contains("<header"));
        assert_eq!(out.matches("<main").count(), 1);
    }

    #[test]
    fn layout_skip_label_escaped() {
        let v = layout(LayoutParts {
            skip_label: "<Skip>".to_string(),
            sidebar: None,
            header: None,
            content: text("Hello"),
        });
        assert_eq!(
            render_to_string(&v),
            r##"<a class="md-skip-link" href="#md-main">&lt;Skip&gt;</a><div class="md-layout-body"><main id="md-main" class="md-page" tabindex="-1">Hello</main></div>"##
        );
    }
}
