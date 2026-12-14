//! Material 3 List.
//! Styles: the `md-list*` rules in `MATERIAL_CSS`, using only
//! `var(--md-*)` tokens — `.md-list`, `.md-list-item`, `.md-list-leading`,
//! `.md-list-text`, `.md-list-title` and `.md-list-subtitle`.

use lumen_view::{el, text, View};

/// M3 list container: a `<ul class="md-list">` of `list_item`s.
pub fn list(items: impl IntoIterator<Item = View>) -> View {
    el("ul").class("md-list").children(items).build()
}

/// M3 list item (tile): optional `leading` slot, then `title` and
/// optional supporting `subtitle`. `None` omits the slot entirely.
pub fn list_item(
    title: impl Into<String>,
    subtitle: Option<impl Into<String>>,
    leading: Option<View>,
) -> View {
    let mut item = el("li").class("md-list-item");
    if let Some(leading) = leading {
        item = item.child(el("span").class("md-list-leading").child(leading).build());
    }
    let mut text_col = el("span").class("md-list-text").child(
        el("span")
            .class("md-list-title")
            .child(text(title.into()))
            .build(),
    );
    if let Some(subtitle) = subtitle {
        text_col = text_col.child(
            el("span")
                .class("md-list-subtitle")
                .child(text(subtitle.into()))
                .build(),
        );
    }
    item.child(text_col.build()).build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_view::render_to_string;

    #[test]
    fn list_item_title_subtitle_leading_markup() {
        let v = list_item("Mathe", Some("Kapitel 4"), Some(text("M")));
        assert_eq!(
            render_to_string(&v),
            r#"<li class="md-list-item"><span class="md-list-leading">M</span><span class="md-list-text"><span class="md-list-title">Mathe</span><span class="md-list-subtitle">Kapitel 4</span></span></li>"#
        );
    }

    #[test]
    fn list_item_title_only_markup() {
        let v = list_item("Mathe", None::<&str>, None);
        assert_eq!(
            render_to_string(&v),
            r#"<li class="md-list-item"><span class="md-list-text"><span class="md-list-title">Mathe</span></span></li>"#
        );
    }

    #[test]
    fn list_item_subtitle_without_leading_markup() {
        let v = list_item("Mathe", Some("Kapitel 4"), None);
        assert_eq!(
            render_to_string(&v),
            r#"<li class="md-list-item"><span class="md-list-text"><span class="md-list-title">Mathe</span><span class="md-list-subtitle">Kapitel 4</span></span></li>"#
        );
    }

    #[test]
    fn list_container_markup() {
        let v = list([
            list_item("Mathe", Some("Kapitel 4"), Some(text("M"))),
            list_item("Sport", None::<&str>, None),
        ]);
        assert_eq!(
            render_to_string(&v),
            r#"<ul class="md-list"><li class="md-list-item"><span class="md-list-leading">M</span><span class="md-list-text"><span class="md-list-title">Mathe</span><span class="md-list-subtitle">Kapitel 4</span></span></li><li class="md-list-item"><span class="md-list-text"><span class="md-list-title">Sport</span></span></li></ul>"#
        );
    }
}
