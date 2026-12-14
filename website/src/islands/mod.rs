//! Islands: the interactive parts of a page. The site generator renders
//! each one to HTML inside `<div data-island="name">`, and the browser
//! hydrates it with the same function and the same props.

pub mod bench;
pub mod chrome;
pub mod hero;
pub mod tour;

use crate::content::Lang;
use crate::demos;
use lumivy::{signal, use_context, Signal, View};

/// What an island gets from its page; written as `data-*` attributes.
#[derive(Clone, Debug)]
pub struct Props {
    /// Site path of the page, e.g. `/docs/syntax/`.
    pub path: String,
    pub lang: Lang,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Toast {
    pub id: u32,
    pub text: String,
}

/// State shared by all islands of a page.
#[derive(Clone, Copy)]
pub struct App {
    pub palette_open: Signal<bool>,
    pub toasts: Signal<Vec<Toast>>,
    next_toast: Signal<u32>,
}

impl App {
    pub fn new() -> Self {
        Self {
            palette_open: signal(false),
            toasts: signal(Vec::new()),
            next_toast: signal(1),
        }
    }

    /// Shows a short status message; it disappears after a few seconds.
    pub fn toast(&self, text: impl Into<String>) {
        let id = self.next_toast.get_untracked();
        self.next_toast.set(id + 1);
        let text = text.into();
        self.toasts.update(|t| {
            t.push(Toast { id, text });
            if t.len() > 3 {
                t.remove(0);
            }
        });
        let toasts = self.toasts;
        crate::platform::after_ms(2800, move || toasts.update(|t| t.retain(|x| x.id != id)));
    }
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

/// The page's shared state; falls back to a fresh one outside a page.
pub fn app() -> App {
    use_context::<App>().unwrap_or_default()
}

/// Builds the island called `name`, or `None` if there is no such island.
pub fn render(name: &str, props: &Props) -> Option<View> {
    Some(match name {
        "chrome" => chrome::chrome(props),
        "hero" => hero::hero(props),
        "tour" => tour::tour(props),
        "bench" => bench::bench(),
        "sortable" => demos::sortable::demo(),
        "settings" => demos::settings::demo(),
        "wave" => demos::wave::demo(),
        _ => return None,
    })
}
