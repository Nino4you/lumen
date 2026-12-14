//! M3 dialog: markup only — no `open` state/binding is emitted. The
//! `showModal()`/`close()` sync, scrim dismissal, and focus
//! trap/entry/return are renderer/follow-up work (tickets D1-D7 in
//! `docs/dialog.md`); styling: `md-dialog*` in `MATERIAL_CSS`.
//!
//! `title_id` is caller-supplied and must be unique and stable on
//! the page; it pairs the `<h2>` headline with `aria-labelledby`.

use lumen_view::{el, text, View};

/// M3 basic dialog:
///
/// `<dialog class="md-dialog" aria-labelledby="{title_id}">`
/// `<h2 id="{title_id}">{title}</h2>{content}`
/// `<div class="md-dialog-actions">{actions}</div></dialog>`
///
/// `content` is passed through as-is, `actions` render in caller
/// order (normally `button(...)` views, dismissive first).
pub fn dialog(title: &str, title_id: &str, content: View, actions: Vec<View>) -> View {
    el("dialog")
        .class("md-dialog")
        .attr("aria-labelledby", title_id)
        .child(el("h2").attr("id", title_id).child(text(title)).build())
        .child(content)
        .child(
            el("div")
                .class("md-dialog-actions")
                .children(actions)
                .build(),
        )
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_view::render_to_string;

    #[test]
    fn dialog_markup() {
        let v = dialog(
            "Delete this note?",
            "delete-note-title",
            text("This cannot be undone."),
            vec![
                el("button")
                    .attr("type", "button")
                    .class("md-btn md-btn-text")
                    .child(text("Cancel"))
                    .build(),
                el("button")
                    .attr("type", "button")
                    .class("md-btn md-btn-filled")
                    .child(text("Delete"))
                    .build(),
            ],
        );
        assert_eq!(
            render_to_string(&v),
            r#"<dialog class="md-dialog" aria-labelledby="delete-note-title"><h2 id="delete-note-title">Delete this note?</h2>This cannot be undone.<div class="md-dialog-actions"><button type="button" class="md-btn md-btn-text">Cancel</button><button type="button" class="md-btn md-btn-filled">Delete</button></div></dialog>"#
        );
    }

    #[test]
    fn title_pairing_is_h2_not_h1() {
        let v = dialog("Title", "t1", text("Body"), vec![]);
        let html = render_to_string(&v);
        assert!(html.contains(r#"aria-labelledby="t1""#));
        assert!(html.contains(r#"<h2 id="t1">Title</h2>"#));
        assert!(!html.contains("<h1"));
    }

    #[test]
    fn empty_actions_still_render_named_dialog() {
        let v = dialog("Title", "t1", text("Body"), vec![]);
        assert_eq!(
            render_to_string(&v),
            r#"<dialog class="md-dialog" aria-labelledby="t1"><h2 id="t1">Title</h2>Body<div class="md-dialog-actions"></div></dialog>"#
        );
    }

    #[test]
    fn content_passes_through_and_title_is_escaped() {
        let v = dialog(
            "<Title>",
            "t1",
            el("p").child(text("Body")).build(),
            vec![text("OK")],
        );
        assert_eq!(
            render_to_string(&v),
            r#"<dialog class="md-dialog" aria-labelledby="t1"><h2 id="t1">&lt;Title&gt;</h2><p>Body</p><div class="md-dialog-actions">OK</div></dialog>"#
        );
    }
}
