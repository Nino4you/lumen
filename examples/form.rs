//! Form sketch — unwired, integration pending (docs/forms.md F7).
//! Not wired into the workspace (no Cargo entry, not built by Cargo);
//! wiring follows in a later integration ticket, like `examples/todo.rs`.
//!
//! on_input gap: `text_field` currently discards its `on_input` closure
//! (`let _ = on_input;` in lumen-material) and `Element` has no
//! `on_input`/`on_submit` slot yet, so typing changes only the DOM
//! node — the signals, validation and status below do not react in
//! the browser, and the bound `value` syncs the attribute, not the
//! property. `render_to_string` still shows the signal values, which
//! masks the gap natively. Once F1/F3/F4 land (docs/forms.md section
//! 3), the same closures become live without call-site changes.
//! Submit likewise: there is no `onsubmit`/`submit_button` yet, so
//! the section 4 handler rides on a plain `button` (type="button",
//! onclick) inside a handler-less `<form>`; Enter does not submit.
//! `.md-field-error` styling is Phase 2 (not in MATERIAL_CSS yet).

use lumen::material::{
    app_bar, button, headline, text_field, ButtonVariant, Palette, Scheme, MATERIAL_CSS,
};
use lumen::{batch, el, fragment, render_to_string, signal, Computed, Effect, Signal, View};

// Pure validators: reused by the Computed and by the submit handler
// (docs/forms.md section 5; Computed has no Clone to share otherwise).
fn validate_name(v: &str) -> Option<String> {
    if v.trim().is_empty() {
        return Some("Name ist erforderlich".into());
    }
    if v.trim().chars().count() < 2 {
        return Some("Mindestens 2 Zeichen".into());
    }
    None
}

fn validate_email(v: &str) -> Option<String> {
    let v = v.trim();
    if v.is_empty() {
        return Some("E-Mail ist erforderlich".into());
    }
    // Sketch check only.
    match v.rsplit_once('@') {
        Some((local, domain)) if !local.is_empty() && domain.contains('.') => None,
        _ => Some("Ungültige E-Mail-Adresse".into()),
    }
}

/// One field plus its error text: raw validity (`Computed`) is kept
/// separate from visibility (`submitted`); the mirror `Effect` writes
/// the plain `Signal<String>` that `Dynamic` can bind today.
fn validated_field(
    label: &str,
    submitted: Signal<bool>,
    validate: fn(&str) -> Option<String>,
) -> (View, Signal<String>) {
    let value = signal(String::new());
    let raw_error = Computed::new({
        let v = value.clone();
        move || validate(&v.get())
    });
    let error_text = signal(String::new());
    let _keep_alive = Effect::new({
        let (submitted, error_text) = (submitted, error_text.clone());
        move || {
            let show = submitted.get();
            error_text.set(match (show, raw_error.get()) {
                (true, Some(e)) => e,
                _ => String::new(),
            });
        }
    });
    std::mem::forget(_keep_alive); // scaffold keep-alive, as in demo/todo

    let view = fragment([
        // The closure is dropped by text_field today (see header).
        text_field(label, value.clone(), {
            let v = value.clone();
            move |s: String| v.set(s)
        }),
        el("span")
            .class("md-field-error")
            .attr("role", "alert")
            .child(error_text)
            .build(),
    ]);
    (view, value)
}

pub fn app() -> (View, Signal<String>) {
    let submitted = signal(false);
    let (name_view, name) = validated_field("Name", submitted.clone(), validate_name);
    let (email_view, email) = validated_field("E-Mail", submitted.clone(), validate_email);
    let status = signal(String::new());

    // Section 4 submit flow on the current onclick API: reveal
    // errors, bail if invalid, else report and reset (batched).
    let submit = {
        let (name, email, submitted, status) = (
            name.clone(),
            email.clone(),
            submitted.clone(),
            status.clone(),
        );
        move || {
            submitted.set(true);
            let (name_value, email_value) = (name.get_untracked(), email.get_untracked());
            if validate_name(&name_value).is_some() || validate_email(&email_value).is_some() {
                return; // invalid: errors now visible
            }
            status.set(format!(
                "Gespeichert: {} <{}>",
                name_value.trim(),
                email_value.trim()
            ));
            batch(|| {
                name.set(String::new());
                email.set(String::new());
                submitted.set(false);
            });
        }
    };

    let view = fragment([
        app_bar("Lumen Formular"),
        el("main")
            .attr("class", "page")
            .child(headline("Formular"))
            .child(
                el("form")
                    .child(name_view)
                    .child(email_view)
                    .child(button("Speichern", ButtonVariant::Filled, submit))
                    .build(),
            )
            .child(el("p").attr("role", "status").child(status.clone()).build())
            .build(),
    ]);
    (view, status)
}

fn main() {
    let (view, _status) = app();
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
