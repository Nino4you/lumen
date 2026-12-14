//! Store-Skizze — unverdrahtet, integration pending.
//! Nicht ins Workspace verdrahtet (kein Cargo-Eintrag, wird von Cargo
//! nicht gebaut); Verdrahtung folgt in einem Integrations-Ticket.
//! Muster: ein State-Signal ist die einzige Quelle, Aktionen mutieren
//! nur dieses Signal, `Computed` leitet Werte daraus ab. Der Renderer
//! bindet nur `Signal<String>` (Dynamic), daher spiegelt ein Effekt
//! das abgeleitete Label wie im Demo.

use std::rc::Rc;

use lumen::material::{
    app_bar, button, card, headline, ButtonVariant, Palette, Scheme, MATERIAL_CSS,
};
use lumen::{el, fragment, render_to_string, signal, Computed, Effect, Signal, View};

/// Gesamter App-Zustand in einem Signal: eine Mutation, keine
/// verstreuten Einzel-Signale pro Feld.
#[derive(Clone, PartialEq)]
pub struct AppState {
    pub clicks: i64,
    pub dark: bool,
}

/// Kleiner Store: State-Signal plus abgeleitete Werte. Handles sind
/// billig zu klonen (`Rc`/`Signal`), alle Klone teilen denselben Zustand.
#[derive(Clone)]
pub struct Store {
    state: Signal<AppState>,
    clicks: Rc<Computed<i64>>,
    label: Rc<Computed<String>>,
}

impl Store {
    pub fn new() -> Self {
        let state = signal(AppState {
            clicks: 0,
            dark: false,
        });
        let clicks = Rc::new(Computed::new({
            let state = state.clone();
            move || state.get().clicks
        }));
        // Abgeleitet aus einem anderen Computed plus dem State selbst.
        let label = Rc::new(Computed::new({
            let (state, clicks) = (state.clone(), clicks.clone());
            move || {
                let modus = if state.get().dark { "dunkel" } else { "hell" };
                format!("Klicks: {} · {modus}", clicks.get())
            }
        }));
        Self {
            state,
            clicks,
            label,
        }
    }

    /// Aktueller (abgeleiteter) Zählerstand, für künftige Bindungen.
    #[allow(dead_code)]
    pub fn clicks(&self) -> i64 {
        self.clicks.get()
    }

    pub fn label(&self) -> String {
        self.label.get()
    }

    // Aktionen: die einzige Stelle, die den State verändert.
    pub fn increment(&self) {
        self.state.update(|s| s.clicks += 1);
    }

    pub fn decrement(&self) {
        self.state.update(|s| s.clicks -= 1);
    }

    pub fn reset(&self) {
        self.state.update(|s| s.clicks = 0);
    }

    pub fn toggle_dark(&self) {
        self.state.update(|s| s.dark = !s.dark);
    }
}

pub fn app() -> (View, Store) {
    let store = Store::new();

    // Label für die View spiegeln (Renderer bindet Signal<String>).
    let label = signal(store.label());
    let _label_effect = Effect::new({
        let (store, label) = (store.clone(), label.clone());
        move || label.set(store.label())
    });
    // Effekt am Leben halten (Gerüst, wie im Demo).
    std::mem::forget(_label_effect);

    let view = fragment([
        app_bar("Lumen Store"),
        el("main")
            .attr("class", "page")
            .child(headline("Store-Skizze"))
            .child(card(el("p").child(label).build()))
            .child(button("Erhöhen", ButtonVariant::Filled, {
                let store = store.clone();
                move || store.increment()
            }))
            .child(button("Verringern", ButtonVariant::Outlined, {
                let store = store.clone();
                move || store.decrement()
            }))
            .child(button("Zurücksetzen", ButtonVariant::Text, {
                let store = store.clone();
                move || store.reset()
            }))
            .child(button("Hell/Dunkel umschalten", ButtonVariant::Tonal, {
                let store = store.clone();
                move || store.toggle_dark()
            }))
            .build(),
    ]);
    (view, store)
}

fn main() {
    let (view, _store) = app();
    let css = format!(
        "{}{}",
        Palette::for_scheme(Scheme::Light).to_css_vars(":root"),
        MATERIAL_CSS
    );
    println!(
        "<!DOCTYPE html><html lang=\"de\"><head><meta charset=\"utf-8\"><style>{css}</style></head><body><div id=\"app\">{}</div></body></html>",
        render_to_string(&view)
    );
}
