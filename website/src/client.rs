//! Browser entry: hydrates every `[data-island]` and wires the page-wide
//! behaviour (shortcuts, copy buttons, table of contents, prefetching).

use crate::content::{self, Lang};
use crate::islands::{self, App, Props};
use lumen::{provide_context, Scope};
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Document, Element, Event, KeyboardEvent, Window};

#[wasm_bindgen(inline_js = r#"
function fallback(t) {
  return new Promise(function (ok, fail) {
    var a = document.createElement("textarea");
    a.value = t;
    a.setAttribute("readonly", "");
    a.style.cssText = "position:fixed;top:0;left:0;opacity:0";
    document.body.appendChild(a);
    a.select();
    var done = false;
    try { done = document.execCommand("copy"); } catch (e) {}
    a.remove();
    done ? ok() : fail();
  });
}
export function copy_text(t) {
  if (navigator.clipboard && window.isSecureContext) {
    return navigator.clipboard.writeText(t).catch(function () { return fallback(t); });
  }
  return fallback(t);
}
"#)]
extern "C" {
    #[wasm_bindgen(catch)]
    fn copy_text(text: &str) -> Result<js_sys::Promise, JsValue>;
}

fn listen(target: &web_sys::EventTarget, name: &str, f: impl FnMut(Event) + 'static) {
    let cb = Closure::<dyn FnMut(Event)>::new(f);
    let _ = target.add_event_listener_with_callback(name, cb.as_ref().unchecked_ref());
    cb.forget();
}

fn closest(ev: &Event, selector: &str) -> Option<Element> {
    ev.target()?
        .dyn_into::<Element>()
        .ok()?
        .closest(selector)
        .ok()?
}

#[wasm_bindgen(start)]
pub fn start() {
    let Some(window) = web_sys::window() else {
        return;
    };
    let Some(doc) = window.document() else {
        return;
    };
    if let Some(base) = doc
        .query_selector("meta[name=lumen-base]")
        .ok()
        .flatten()
        .and_then(|m| m.get_attribute("content"))
    {
        content::set_base(&base);
    }
    let lang = doc
        .document_element()
        .map(|r| Lang::parse(&r.get_attribute("lang").unwrap_or_default()))
        .unwrap_or(Lang::En);

    let root = Scope::new();
    let app = root.run(|| {
        let app = App::new();
        provide_context(app);
        app
    });

    if let Ok(list) = doc.query_selector_all("[data-island]") {
        for i in 0..list.length() {
            let Some(el) = list.item(i).and_then(|n| n.dyn_into::<Element>().ok()) else {
                continue;
            };
            let name = el.get_attribute("data-island").unwrap_or_default();
            let props = Props {
                path: el.get_attribute("data-path").unwrap_or_else(|| "/".into()),
                lang: Lang::parse(&el.get_attribute("data-lang").unwrap_or_default()),
            };
            root.run(|| {
                if let Some(view) = islands::render(&name, &props) {
                    std::mem::forget(lumen::hydrate(&view, &el));
                }
            });
        }
    }

    shortcuts(&doc, app);
    copy_buttons(&doc, app, lang);
    toc(&window, &doc);
    prefetch(&window, &doc);
    if let Some(r) = doc.document_element() {
        let _ = r.class_list().add_1("hydrated");
    }
}

fn typing_in(ev: &Event) -> bool {
    ev.target()
        .and_then(|t| t.dyn_into::<Element>().ok())
        .is_some_and(|el| {
            matches!(el.tag_name().as_str(), "INPUT" | "TEXTAREA" | "SELECT")
                || el.has_attribute("contenteditable")
        })
}

/// Ctrl/Cmd+K and `/` open the search; `[data-open-search]` buttons too.
fn shortcuts(doc: &Document, app: App) {
    listen(doc, "keydown", move |ev| {
        let Some(k) = ev.dyn_ref::<KeyboardEvent>() else {
            return;
        };
        let combo = (k.ctrl_key() || k.meta_key()) && k.key().eq_ignore_ascii_case("k");
        let slash = k.key() == "/" && !typing_in(&ev);
        if combo || slash {
            ev.prevent_default();
            app.palette_open
                .set(!(combo && app.palette_open.get_untracked()));
        }
    });
    listen(doc, "click", move |ev| {
        if closest(&ev, "[data-open-search]").is_some() {
            app.palette_open.set(true);
        }
    });
}

/// Copies the code next to a `[data-copy]` button.
fn copy_buttons(doc: &Document, app: App, lang: Lang) {
    listen(doc, "click", move |ev| {
        let Some(button) = closest(&ev, "[data-copy]") else {
            return;
        };
        let text = button
            .closest(".code")
            .ok()
            .flatten()
            .and_then(|c| c.query_selector("code").ok().flatten())
            .and_then(|c| c.text_content())
            .unwrap_or_default();
        let t = lang.text();
        wasm_bindgen_futures::spawn_local(async move {
            let ok = match copy_text(&text) {
                Ok(p) => wasm_bindgen_futures::JsFuture::from(p).await.is_ok(),
                Err(_) => false,
            };
            app.toast(if ok { t.copied } else { t.copy_failed });
        });
    });
}

/// Marks the table-of-contents link of the section being read.
fn toc(window: &Window, doc: &Document) {
    let Ok(links) = doc.query_selector_all(".toc a[href^='#']") else {
        return;
    };
    if links.length() == 0 {
        return;
    }
    let links: Vec<Element> = (0..links.length())
        .filter_map(|i| links.item(i)?.dyn_into::<Element>().ok())
        .collect();
    let heads: Vec<Element> = links
        .iter()
        .filter_map(|a| {
            let id = a.get_attribute("href")?;
            doc.get_element_by_id(id.trim_start_matches('#'))
        })
        .collect();
    let pending = Rc::new(RefCell::new(false));
    let update = Rc::new(move || {
        let mut current = 0;
        for (i, h) in heads.iter().enumerate() {
            if h.get_bounding_client_rect().top() < 120.0 {
                current = i;
            }
        }
        for (i, a) in links.iter().enumerate() {
            if i == current {
                let _ = a.set_attribute("aria-current", "location");
            } else {
                let _ = a.remove_attribute("aria-current");
            }
        }
    });
    update();
    let win = window.clone();
    listen(window, "scroll", move |_| {
        if pending.replace(true) {
            return;
        }
        let pending = pending.clone();
        let update = update.clone();
        let cb = Closure::once_into_js(move || {
            *pending.borrow_mut() = false;
            update();
        });
        let _ = win.request_animation_frame(cb.unchecked_ref());
    });
}

/// Prefetches same-site pages when a link is hovered or focused.
fn prefetch(window: &Window, doc: &Document) {
    let origin = window.location().origin().unwrap_or_default();
    let here = window.location().pathname().unwrap_or_default();
    let done = Rc::new(RefCell::new(HashSet::<String>::new()));
    let doc2 = doc.clone();
    let on = move |ev: Event| {
        let Some(a) = closest(&ev, "a[href]") else {
            return;
        };
        let Some(url) = a.dyn_ref::<web_sys::HtmlAnchorElement>().map(|a| a.href()) else {
            return;
        };
        let Some(path) = url.strip_prefix(&origin) else {
            return;
        };
        let path = path.split('#').next().unwrap_or_default().to_string();
        if path.is_empty() || path == here || !done.borrow_mut().insert(path.clone()) {
            return;
        }
        if let (Ok(link), Some(head)) = (doc2.create_element("link"), doc2.head()) {
            let _ = link.set_attribute("rel", "prefetch");
            let _ = link.set_attribute("href", &path);
            let _ = head.append_child(&link);
        }
    };
    let on = Rc::new(RefCell::new(on));
    for name in ["mouseover", "focusin", "touchstart"] {
        let on = on.clone();
        listen(doc, name, move |ev| (on.borrow_mut())(ev));
    }
}
