//! M3 Snackbar (pure `View`). Styling: `md-snackbar*` rules in
//! `MATERIAL_CSS` using the inverse tokens (`--md-inverse-surface`,
//! `--md-inverse-on-surface`, `--md-inverse-primary`; see
//! `docs/snackbar.md` §3/§6). Timer and queue are follow-up tickets
//! per `docs/snackbar.md` (§4–§5, §8); until then the caller mounts
//! [`snackbar`] when a message should show and [`snackbar_host`] is
//! the always-mounted empty placeholder for the future queue host.
//! Visibility here is presence/absence at build time — never
//! `display:none` on the live region (`docs/snackbar.md` §5.2).

use lumen_view::{el, text, View};

/// M3 snackbar. `message` is the supporting text; `action_label`
/// (e.g. "Rückgängig") renders a text button wired to `on_action`,
/// `None` renders no button. The action carries `md-snackbar-action`
/// (inverse-primary colour via the CSS ticket) on the `md-btn`
/// metric base — not a text-variant button, whose primary colour
/// fails contrast on the inverse container (`docs/snackbar.md` §3).
pub fn snackbar(message: &str, action_label: Option<&str>, on_action: impl Fn() + 'static) -> View {
    let mut b = el("div").attr("role", "status").class("md-snackbar").child(
        el("span")
            .class("md-snackbar-text")
            .child(text(message.to_string()))
            .build(),
    );
    if let Some(label) = action_label {
        b = b.child(
            el("button")
                .attr("type", "button")
                .class("md-btn md-snackbar-action")
                .onclick(on_action)
                .child(text(label.to_string()))
                .build(),
        );
    }
    b.build()
}

/// Always-mounted empty host for the future queue-driven snackbar:
/// a persistent polite live region that stays in the tree (and in
/// the accessibility tree) before any message exists, so the queue
/// ticket can later bind text/classes into it (`docs/snackbar.md`
/// §5.1–§5.2). Empty on purpose in this stub.
pub fn snackbar_host() -> View {
    el("div")
        .attr("aria-live", "polite")
        .class("md-snackbar-host")
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_view::{render_to_string, View};
    use std::cell::Cell;
    use std::rc::Rc;

    fn find_onclick(view: &View) -> Option<Rc<dyn Fn()>> {
        match view {
            View::Element(e) => {
                if let Some(f) = &e.on_click {
                    return Some(f.clone());
                }
                e.children.iter().find_map(find_onclick)
            }
            View::Fragment(children) => children.iter().find_map(find_onclick),
            _ => None,
        }
    }

    #[test]
    fn snackbar_with_action_markup() {
        let v = snackbar("Gespeichert", Some("Rückgängig"), || {});
        assert_eq!(
            render_to_string(&v),
            r#"<div role="status" class="md-snackbar"><span class="md-snackbar-text">Gespeichert</span><button type="button" class="md-btn md-snackbar-action">Rückgängig</button></div>"#
        );
    }

    #[test]
    fn snackbar_without_action_markup() {
        let v = snackbar("Gespeichert", None, || {});
        let html = render_to_string(&v);
        assert_eq!(
            html,
            r#"<div role="status" class="md-snackbar"><span class="md-snackbar-text">Gespeichert</span></div>"#
        );
        assert!(!html.contains("md-snackbar-action"));
        assert!(!html.contains("<button"));
    }

    #[test]
    fn snackbar_host_markup_is_empty_live_region() {
        let v = snackbar_host();
        assert_eq!(
            render_to_string(&v),
            r#"<div aria-live="polite" class="md-snackbar-host"></div>"#
        );
    }

    #[test]
    fn no_display_none_anywhere() {
        for html in [
            render_to_string(&snackbar("Gespeichert", Some("Rückgängig"), || {})),
            render_to_string(&snackbar("Gespeichert", None, || {})),
            render_to_string(&snackbar_host()),
        ] {
            assert!(!html.contains("display:none"), "{html}");
            assert!(!html.contains("display: none"), "{html}");
            assert!(!html.contains("style="), "{html}");
        }
    }

    #[test]
    fn snackbar_action_invokes_callback() {
        let calls = Rc::new(Cell::new(0u32));
        let c = calls.clone();
        let v = snackbar("Gelöscht", Some("Rückgängig"), move || {
            c.set(c.get() + 1);
        });
        let on_click = find_onclick(&v).expect("action button has onclick");
        on_click();
        on_click();
        assert_eq!(calls.get(), 2);
    }

    #[test]
    fn snackbar_escapes_message_and_label() {
        let v = snackbar("<script>", Some("<b>Undo</b>"), || {});
        let html = render_to_string(&v);
        assert!(html.contains("&lt;script&gt;"), "{html}");
        assert!(html.contains("&lt;b&gt;Undo&lt;/b&gt;"), "{html}");
        assert!(!html.contains("<script>"), "{html}");
    }
}
