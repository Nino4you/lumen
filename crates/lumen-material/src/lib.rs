//! Material Design 3 for Lumen — tokens + components.
//! Design source: Mitschrift (`src/ui/theme/*`), seed `#4F5BD5`,
//! `SchemeTonalSpot`. Priority order (per project brief): performance,
//! readability, then design fidelity.

pub mod checkbox;
pub mod components;
pub mod dialog;
pub mod layout;
pub mod list;
pub mod palette;
pub mod snackbar;
pub mod snackbar_queue;
pub mod switch;

pub use checkbox::checkbox;
pub use components::{
    app_bar, body, bound_text_field, button, card, chip, chip_button, headline, submit_button,
    text_field, text_field_with_error, ButtonVariant,
};
pub use dialog::dialog;
pub use layout::{layout, page, sidebar, sidebar_item, LayoutParts};
pub use list::{list, list_item};
pub use palette::{
    surfaces, Palette, Scheme, BRAND_SEED, DARK, LIGHT, MARKER_SEED, SUBJECT_COLORS, SUCCESS_SEED,
};
pub use snackbar::{snackbar, snackbar_host};
pub use switch::switches;
/// Alias with the singular component name (see docs/api-naming.md F1).
pub use switch::switches as switch;

/// Component stylesheet. Uses only `var(--md-*)`, so switching the
/// palette (light/dark/seed) never touches component code.
pub const MATERIAL_CSS: &str = r#"
.md-btn{font:inherit;font-weight:500;font-size:.875rem;letter-spacing:.1px;height:2.5rem;padding:0 1.5rem;border-radius:2.5rem;border:1px solid transparent;cursor:pointer;display:inline-flex;align-items:center;gap:.5rem}
.md-btn-filled{background:var(--md-primary);color:var(--md-on-primary)}
.md-btn-tonal{background:var(--md-secondary-container);color:var(--md-on-secondary-container)}
.md-btn-outlined{background:transparent;color:var(--md-primary);border-color:var(--md-outline)}
.md-btn-text{background:transparent;color:var(--md-primary)}
.md-btn:active{opacity:.8}
.md-btn:focus-visible{outline:2px solid var(--md-primary);outline-offset:2px}
.md-card{background:var(--md-surface-container-lowest);color:var(--md-on-surface);border-radius:.75rem;padding:1rem;box-shadow:0 1px 3px var(--md-scrim)}
.md-app-bar{background:var(--md-surface);color:var(--md-on-surface);padding:.75rem 1rem;display:flex;align-items:center;min-height:4rem}
.md-app-bar-title{font-size:1.375rem;font-weight:400}
.md-chip{display:inline-flex;align-items:center;height:2rem;padding:0 .75rem;border:1px solid var(--md-outline-variant);border-radius:.5rem;color:var(--md-on-surface-variant);font-size:.875rem}
.md-chip-selected{background:var(--md-secondary-container);color:var(--md-on-secondary-container);border-color:transparent}
.md-chip:focus-visible{outline:2px solid var(--md-primary);outline-offset:2px}
.md-field{display:flex;flex-direction:column;gap:.25rem}
.md-field-label{font-size:.75rem;color:var(--md-on-surface-variant)}
.md-field-input{background:var(--md-surface-container-highest);color:var(--md-on-surface);border:none;border-radius:.25rem .25rem 0 0;padding:.75rem 1rem;font:inherit;outline:2px solid transparent}
.md-field-input:focus{outline-color:var(--md-primary)}
.md-switch{width:3.25rem;height:2rem;border-radius:1rem;border:2px solid var(--md-outline);background:var(--md-surface-container-highest);cursor:pointer;padding:0}
.md-switch-on{background:var(--md-primary);border-color:var(--md-primary)}
.md-switch:focus-visible{outline:2px solid var(--md-primary);outline-offset:2px}
.md-checkbox{width:1.125rem;height:1.125rem;border-radius:.125rem;border:2px solid var(--md-on-surface-variant);background:transparent;cursor:pointer;display:inline-flex;align-items:center;justify-content:center;padding:0}
.md-checkbox-checked{background:var(--md-primary);border-color:var(--md-primary);color:var(--md-on-primary)}
.md-checkbox-check{font-size:.75rem;line-height:1}
.md-checkbox:focus-visible{outline:2px solid var(--md-primary);outline-offset:2px}
.md-snackbar{position:fixed;left:1rem;bottom:1rem;z-index:50;background:var(--md-inverse-surface);color:var(--md-inverse-on-surface);border-radius:.25rem;padding:.875rem 1rem;display:flex;gap:1rem;align-items:center;box-shadow:0 1px 3px var(--md-scrim)}
.md-snackbar-action{color:var(--md-inverse-primary)}
.md-dialog{border:none;border-radius:1.75rem;background:var(--md-surface-container-high);color:var(--md-on-surface);padding:1.5rem;min-width:min(17.5rem,calc(100vw - 3rem));max-width:35rem}
.md-dialog::backdrop{background:var(--md-scrim);opacity:.32}
.md-dialog-actions{display:flex;justify-content:flex-end;gap:.5rem;margin-top:1rem}
.md-page{padding:1rem;max-width:75rem;margin:0 auto}
.md-sidebar{background:var(--md-surface-item);border-radius:0 1rem 1rem 0;padding:.75rem}
.md-sidebar-list{list-style:none;margin:0;padding:0;display:flex;flex-direction:column;gap:.25rem}
.md-sidebar-item{display:flex;align-items:center;min-height:3.5rem;padding:0 1.5rem 0 1rem;border-radius:2rem;color:var(--md-on-surface-variant);text-decoration:none}
.md-sidebar-item-active{background:var(--md-secondary-container);color:var(--md-on-secondary-container)}
.md-field-error{font-size:.75rem;color:var(--md-error)}
.md-field-input[aria-invalid="true"]{outline-color:var(--md-error)}
.md-snackbar-text{flex:1}
.md-snackbar-host{min-height:0}
.md-sidebar-nav{display:block}
.md-sidebar-label{flex:1}
.md-skip-link{position:absolute;left:1rem;top:-4rem;background:var(--md-primary);color:var(--md-on-primary);padding:.5rem 1rem;border-radius:.5rem;z-index:60}
.md-skip-link:focus{top:1rem}
.md-layout-body{display:flex;gap:1rem;align-items:flex-start}
.md-headline{font-size:2rem;line-height:2.5rem;font-weight:400;color:var(--md-on-surface)}
.md-body{font-size:1rem;line-height:1.5rem;color:var(--md-on-surface)}
.md-list{list-style:none;margin:0;padding:.5rem 0;background:var(--md-surface);color:var(--md-on-surface)}
.md-list-item{display:flex;align-items:center;gap:1rem;min-height:3.5rem;padding:.5rem 1rem}
.md-list-leading{display:inline-flex;align-items:center;justify-content:center;color:var(--md-on-surface-variant)}
.md-list-text{display:flex;flex-direction:column;gap:.125rem;min-width:0}
.md-list-title{font-size:1rem;line-height:1.5rem;color:var(--md-on-surface)}
.md-list-subtitle{font-size:.875rem;line-height:1.25rem;color:var(--md-on-surface-variant)}
body{background:var(--md-surface-screen);color:var(--md-on-surface);font-family:Roboto,system-ui,sans-serif;margin:0}
"#;
