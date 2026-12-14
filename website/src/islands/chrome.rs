//! Site header, mobile menu, command palette and toasts.

use super::{app, App, Props};
use crate::content::{alternate, href, nav, Text, GITHUB};
use crate::{platform, search};
use lumivy::{
    dyn_view, effect, for_each, fragment, show, signal, untrack, view, NodeRef, Signal, View,
};

pub fn logo() -> View {
    view! {
        <svg class="mark" viewBox="0 0 24 24" width="24" height="24" aria-hidden="true">
            <path d="M12 7.5v3M12 10.5 6.5 16M12 10.5l5.5 5.5" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"></path>
            <circle cx="12" cy="5" r="2.5" fill="currentColor"></circle>
            <circle cx="6" cy="18" r="2.5" fill="currentColor"></circle>
            <circle class="mark-lit" cx="18" cy="18" r="3.3"></circle>
        </svg>
    }
}

fn icon_search() -> View {
    view! {
        <svg class="icon" viewBox="0 0 20 20" width="18" height="18" aria-hidden="true">
            <circle cx="8.5" cy="8.5" r="5.5" fill="none" stroke="currentColor" stroke-width="1.7"></circle>
            <path d="m13 13 4 4" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"></path>
        </svg>
    }
}

fn icon_theme() -> View {
    view! {
        <svg class="icon" viewBox="0 0 20 20" width="18" height="18" aria-hidden="true">
            <circle cx="10" cy="10" r="6.5" fill="none" stroke="currentColor" stroke-width="1.7"></circle>
            <path d="M10 3.5a6.5 6.5 0 0 1 0 13z" fill="currentColor"></path>
        </svg>
    }
}

fn icon_github() -> View {
    view! {
        <svg class="icon" viewBox="0 0 16 16" width="18" height="18" aria-hidden="true">
            <path fill="currentColor" d="M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27.68 0 1.36.09 2 .27 1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.013 8.013 0 0 0 16 8c0-4.42-3.58-8-8-8z"></path>
        </svg>
    }
}

fn icon_menu() -> View {
    view! {
        <svg class="icon" viewBox="0 0 20 20" width="20" height="20" aria-hidden="true">
            <path class="menu-top" d="M3 6h14" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"></path>
            <path class="menu-bottom" d="M3 14h14" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"></path>
        </svg>
    }
}

fn is_active(page: &str, link: &str) -> bool {
    page.starts_with(link)
}

pub fn chrome(props: &Props) -> View {
    let t = props.lang.text();
    let app = app();
    let menu_open = signal(false);
    let page = props.path.clone();

    let links = fragment(nav(t).into_iter().map(|(label, path)| {
        let current = is_active(&page, path).then_some("page");
        view! { <a href={href(path)} aria-current={current}>{label}</a> }
    }));

    let lang_switch = match alternate(&page, props.lang) {
        Some((other, path)) => view! {
            <a class="lang" href={href(&path)} hreflang={other.code()} lang={other.code()}>{t.other_lang}</a>
        },
        None => View::Empty,
    };
    effect(move || platform::root_class("palette-open", app.palette_open.get()));

    view! {
        <header class="site-header" class:menu-open={move || menu_open.get()}>
            <div class="bar">
                <a class="brand" href={href(props.lang.home())}>
                    {logo()}
                    <span>"Lumivy"</span>
                </a>
                <nav id="site-nav" class="site-nav" aria-label="Main">{links}</nav>
                <div class="tools">
                    <button type="button" class="search-btn" aria-haspopup="dialog" on:click={move || app.palette_open.set(true)}>
                        {icon_search()}
                        <span class="search-label">{t.search}</span>
                        <kbd class="kbd"><span class="kbd-mod"></span>"K"</kbd>
                    </button>
                    {lang_switch}
                    <button type="button" class="icon-btn" aria-label={t.theme} title={t.theme} on:click={platform::toggle_theme}>
                        {icon_theme()}
                    </button>
                    <a class="icon-btn" href={GITHUB} aria-label={t.github} title={t.github}>{icon_github()}</a>
                    <button type="button" class="icon-btn menu-btn" aria-controls="site-nav" aria-label={t.menu}
                        aria-expanded={move || if menu_open.get() { "true" } else { "false" }}
                        on:click={move || menu_open.update(|o| *o = !*o)}>
                        {icon_menu()}
                    </button>
                </div>
            </div>
        </header>
        {palette(t, app)}
        <div class="toasts" aria-live="polite">
            {for_each(app.toasts, |x| x.id, |x| view! { <p class="toast" role="status">{x.text}</p> })}
        </div>
    }
}

fn move_selection(sel: Signal<usize>, count: usize, by: isize) {
    if count == 0 {
        return;
    }
    let cur = sel.get_untracked() as isize;
    let next = (cur + by).rem_euclid(count as isize) as usize;
    sel.set(next);
    platform::scroll_into_view(&format!("hit-{next}"));
}

fn palette(t: &'static Text, app: App) -> View {
    let query = signal(String::new());
    let sel = signal(0usize);
    let close = move || {
        app.palette_open.set(false);
        query.set(String::new());
        sel.set(0);
    };

    show(
        move || app.palette_open.get(),
        move || {
            let input = NodeRef::new();
            let focus_ref = input.clone();
            let on_key = move |key: String| {
                let hits = search::search(&query.get_untracked());
                let mut handled = true;
                match key.as_str() {
                    "ArrowDown" => move_selection(sel, hits.len(), 1),
                    "ArrowUp" => move_selection(sel, hits.len(), -1),
                    "Enter" => {
                        if let Some(hit) = hits.get(sel.get_untracked()) {
                            close();
                            platform::navigate(&href(hit.path));
                        }
                    }
                    "Escape" => close(),
                    _ => handled = false,
                }
                if handled {
                    if let Some(ev) = lumivy::current_event() {
                        ev.prevent_default();
                    }
                }
            };
            view! {
                <div class="palette-layer">
                    <div class="palette-backdrop" on:click={close}></div>
                    <div class="palette" role="dialog" aria-modal="true" aria-label={t.search}>
                        <div class="palette-field">
                            {icon_search()}
                            <input ref={input} type="text" role="combobox" autocomplete="off" spellcheck="false"
                                aria-expanded="true" aria-controls="palette-list" aria-autocomplete="list"
                                aria-activedescendant={move || format!("hit-{}", sel.get())}
                                placeholder={t.search_placeholder} aria-label={t.search_placeholder}
                                bind:value={query}
                                on:input={move |_| sel.set(0)}
                                on:keydown={on_key}
                                on:mount={move || platform::focus(&focus_ref)} />
                            <kbd class="kbd">"Esc"</kbd>
                        </div>
                        {dyn_view(move || {
                            let q = query.get();
                            untrack(|| results(t, &q, sel, app))
                        })}
                        <p class="palette-hint">{t.search_hint}</p>
                    </div>
                </div>
            }
        },
    )
}

fn results(t: &'static Text, q: &str, sel: Signal<usize>, app: App) -> View {
    let hits = search::search(q);
    if hits.is_empty() {
        return view! { <p id="palette-list" class="palette-empty" role="status">{t.search_empty}</p> };
    }
    let items = fragment(hits.into_iter().enumerate().map(|(i, hit)| {
        let depth = match hit.depth {
            0 => "hit d0",
            1 => "hit d1",
            _ => "hit d2",
        };
        view! {
            <a id={format!("hit-{i}")} class={depth} role="option" href={href(hit.path)}
                class:active={move || sel.get() == i}
                aria-selected={move || if sel.get() == i { "true" } else { "false" }}
                on:mousemove={move |_| if sel.get_untracked() != i { sel.set(i) }}
                on:click={move || app.palette_open.set(false)}>
                <span class="hit-title">{hit.title}</span>
                <span class="hit-section">{hit.section}</span>
            </a>
        }
    }));
    view! { <div id="palette-list" class="hits" role="listbox" aria-label={t.search}>{items}</div> }
}
