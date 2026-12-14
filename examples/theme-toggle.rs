//! Theme-Toggle-Skizze — unverdrahtet, integration pending.
//! Nicht ins Workspace verdrahtet (kein Cargo-Eintrag, wird von Cargo
//! nicht gebaut); Verdrahtung folgt in einem Integrations-Ticket.
//! Umschalten per Klassentausch: `:root` = Light, `.dark` = Dark
//! (s. Palette::to_css_vars) — Komponenten nutzen nur var(--md-*),
//! kein Re-Render nötig.

use lumen::material::{
    app_bar, button, card, headline, ButtonVariant, Palette, Scheme, MATERIAL_CSS,
};
use lumen::{el, fragment, render_to_string, signal, Effect, Signal, View};

fn toggled(scheme: Scheme) -> Scheme {
    match scheme {
        Scheme::Light => Scheme::Dark,
        Scheme::Dark => Scheme::Light,
    }
}

fn class_for(scheme: Scheme) -> &'static str {
    match scheme {
        Scheme::Light => "page",
        Scheme::Dark => "page dark",
    }
}

fn toggle_label(scheme: Scheme) -> &'static str {
    match scheme {
        Scheme::Light => "Zum Dunkelmodus wechseln",
        Scheme::Dark => "Zum Hellmodus wechseln",
    }
}

pub fn app() -> (View, Signal<Scheme>) {
    let scheme = signal(Scheme::Light);
    // Spiegel-Signale wie im Demo: Renderer bindet Attribut bzw.
    // Textknoten an je ein Signal<String> (kein Re-Render).
    let root_class = signal(class_for(Scheme::Light).to_string());
    let label = signal(toggle_label(Scheme::Light).to_string());
    let _theme_effect = Effect::new({
        let (s, c, l) = (scheme.clone(), root_class.clone(), label.clone());
        move || {
            let now = s.get();
            c.set(class_for(now).to_string());
            l.set(toggle_label(now).to_string());
        }
    });
    std::mem::forget(_theme_effect);

    let view = fragment([
        app_bar("Lumen Theme-Toggle"),
        el("main")
            .bound_attr("class", root_class)
            .child(headline("Hell / Dunkel"))
            .child(card(
                el("p")
                    .child("Motivwechsel über eine Signal-Klasse.")
                    .build(),
            ))
            .child(button(label, ButtonVariant::Filled, {
                let s = scheme.clone();
                move || s.update(|cur| *cur = toggled(*cur))
            }))
            .build(),
    ]);
    (view, scheme)
}

fn main() {
    let (view, _scheme) = app();
    // Beide Token-Bloecke ausgeben; `.dark` greift erst nach dem
    // Klick (WASM-Mount, gebundenes class-Attribut). SSR zeigt Light.
    let css = format!(
        "{}{}{}",
        Palette::for_scheme(Scheme::Light).to_css_vars(":root"),
        Palette::for_scheme(Scheme::Dark).to_css_vars(".dark"),
        MATERIAL_CSS
    );
    println!(
        "<!DOCTYPE html><html lang=\"de\"><head><meta charset=\"utf-8\"><style>{css}</style></head><body><div id=\"app\">{}</div></body></html>",
        render_to_string(&view)
    );
}
