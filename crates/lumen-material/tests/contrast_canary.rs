//! WCAG contrast canary for the LIGHT/DARK palettes.
//!
//! Pairs are the foreground/background combinations actually wired in
//! `MATERIAL_CSS` (`lib.rs`), plus the standard M3 `on-*`/`*` pairs the
//! palette defines for future text use. See `docs/a11y.md` (contrast
//! table) for the hand-checked source values.
//!
//! Thresholds (WCAG 2.2 AA): normal text >= 4.5:1, large text and
//! non-text/UI indicators >= 3.0:1. Known failures are isolated in the
//! single `#[ignore]`d test at the bottom with their actual computed
//! ratios — thresholds are never lowered to make a pair pass.

use lumen_material::palette::{surfaces, Palette, Scheme, DARK, LIGHT};

/// A palette role getter: scheme-aware so layered surfaces
/// (`surfaces(...)`) can be used alongside plain fields.
type Role = fn(&Palette, Scheme) -> &'static str;

fn relative_luminance(hex: &str) -> f64 {
    let hex = hex.strip_prefix('#').unwrap_or(hex);
    assert_eq!(hex.len(), 6, "expected #RRGGBB, got {hex:?}");
    let channel = |i: usize| -> f64 {
        let v = u8::from_str_radix(&hex[i..i + 2], 16)
            .unwrap_or_else(|_| panic!("bad hex channel in {hex:?}")) as f64
            / 255.0;
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(0) + 0.7152 * channel(2) + 0.0722 * channel(4)
}

fn contrast_ratio(fg: &str, bg: &str) -> f64 {
    let (hi, lo) = {
        let (a, b) = (relative_luminance(fg), relative_luminance(bg));
        (a.max(b), a.min(b))
    };
    (hi + 0.05) / (lo + 0.05)
}

const SCHEMES: [(Scheme, &Palette); 2] = [(Scheme::Light, &LIGHT), (Scheme::Dark, &DARK)];

fn scheme_name(scheme: Scheme) -> &'static str {
    match scheme {
        Scheme::Light => "light",
        Scheme::Dark => "dark",
    }
}

/// Assert every pair meets `min` in both schemes; report all failures.
fn assert_min_ratio(pairs: &[(&str, Role, Role)], min: f64) {
    let mut failures = Vec::new();
    for (scheme, palette) in SCHEMES {
        for &(name, fg, bg) in pairs {
            let (fg_hex, bg_hex) = (fg(palette, scheme), bg(palette, scheme));
            let ratio = contrast_ratio(fg_hex, bg_hex);
            if ratio < min {
                failures.push(format!(
                    "{} [{}]: {fg_hex} on {bg_hex} = {ratio:.2}:1 < {min:.1}:1",
                    name,
                    scheme_name(scheme)
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "contrast failures:\n{}",
        failures.join("\n")
    );
}

#[test]
fn luminance_formula_anchors() {
    assert_eq!(relative_luminance("#000000"), 0.0);
    assert!((relative_luminance("#FFFFFF") - 1.0).abs() < 1e-9);
    assert!((contrast_ratio("#000000", "#FFFFFF") - 21.0).abs() < 1e-9);
    assert!((contrast_ratio("#FFFFFF", "#000000") - 21.0).abs() < 1e-9);
    assert!((contrast_ratio("#545A92", "#545A92") - 1.0).abs() < 1e-9);
    // Pin against docs/a11y.md so formula drift fails loudly.
    let light = contrast_ratio(LIGHT.on_primary, LIGHT.primary);
    let dark = contrast_ratio(DARK.on_primary, DARK.primary);
    assert!(
        (light - 6.45).abs() < 0.02,
        "light on-primary/primary = {light:.2}"
    );
    assert!(
        (dark - 7.70).abs() < 0.02,
        "dark on-primary/primary = {dark:.2}"
    );
}

/// Normal-size text actually rendered by `MATERIAL_CSS`. Headline text
/// (2rem, large) uses on-surface/surface too, so it is covered here at
/// the stricter normal-text threshold.
#[test]
fn normal_text_core_pairs_meet_aa() {
    let pairs: &[(&str, Role, Role)] = &[
        (
            "filled button / checked checkbox: on-primary on primary",
            |p, _| p.on_primary,
            |p, _| p.primary,
        ),
        (
            "outlined/text button: primary on surface",
            |p, _| p.primary,
            |p, _| p.surface,
        ),
        (
            "app-bar/headline/body/list: on-surface on surface",
            |p, _| p.on_surface,
            |p, _| p.surface,
        ),
        (
            "chip/field label: on-surface-variant on surface",
            |p, _| p.on_surface_variant,
            |p, _| p.surface,
        ),
        (
            "snackbar: inverse-on-surface on inverse-surface",
            |p, _| p.inverse_on_surface,
            |p, _| p.inverse_surface,
        ),
    ];
    assert_min_ratio(pairs, 4.5);
}

#[test]
fn normal_text_component_pairs_meet_aa() {
    let pairs: &[(&str, Role, Role)] = &[
        (
            "tonal button/selected chip/sidebar-active: on-secondary-container on secondary-container",
            |p, _| p.on_secondary_container,
            |p, _| p.secondary_container,
        ),
        (
            "card: on-surface on surface-container-lowest",
            |p, _| p.on_surface,
            |p, _| p.surface_container_lowest,
        ),
        (
            "field input: on-surface on surface-container-highest",
            |p, _| p.on_surface,
            |p, _| p.surface_container_highest,
        ),
        (
            "dialog: on-surface on surface-container-high",
            |p, _| p.on_surface,
            |p, _| p.surface_container_high,
        ),
        (
            "body on screen surface: on-surface on surface-screen",
            |p, _| p.on_surface,
            |p, s| surfaces(p, s).0,
        ),
        (
            "outlined/text button on screen: primary on surface-screen",
            |p, _| p.primary,
            |p, s| surfaces(p, s).0,
        ),
        (
            "field/chip label on screen: on-surface-variant on surface-screen",
            |p, _| p.on_surface_variant,
            |p, s| surfaces(p, s).0,
        ),
        (
            "sidebar item: on-surface-variant on surface-item",
            |p, _| p.on_surface_variant,
            |p, s| surfaces(p, s).1,
        ),
        (
            "snackbar action: inverse-primary on inverse-surface",
            |p, _| p.inverse_primary,
            |p, _| p.inverse_surface,
        ),
    ];
    assert_min_ratio(pairs, 4.5);
}

/// Standard M3 `on-*` pairs defined by the palette. Some are not wired
/// in `MATERIAL_CSS` yet (docs/a11y.md: error pair); they must still
/// hold AA before a component starts using them for text.
#[test]
fn normal_text_standard_m3_pairs_meet_aa() {
    let pairs: &[(&str, Role, Role)] = &[
        (
            "on-primary-container on primary-container",
            |p, _| p.on_primary_container,
            |p, _| p.primary_container,
        ),
        (
            "on-secondary on secondary",
            |p, _| p.on_secondary,
            |p, _| p.secondary,
        ),
        (
            "on-tertiary on tertiary",
            |p, _| p.on_tertiary,
            |p, _| p.tertiary,
        ),
        (
            "on-tertiary-container on tertiary-container",
            |p, _| p.on_tertiary_container,
            |p, _| p.tertiary_container,
        ),
        ("on-error on error", |p, _| p.on_error, |p, _| p.error),
        (
            "on-error-container on error-container",
            |p, _| p.on_error_container,
            |p, _| p.error_container,
        ),
        (
            "on-background on background",
            |p, _| p.on_background,
            |p, _| p.background,
        ),
        (
            "on-surface-variant on surface-variant",
            |p, _| p.on_surface_variant,
            |p, _| p.surface_variant,
        ),
    ];
    assert_min_ratio(pairs, 4.5);
}

/// Large-text / non-text pairs: focus rings and component borders that
/// must reach 3:1 (WCAG 1.4.11), listed separately from normal text.
/// `primary on surface` also appears as a text pair above; here it is
/// the `:focus-visible` ring colour.
#[test]
fn large_and_nontext_pairs_meet_3_to_1() {
    let pairs: &[(&str, Role, Role)] = &[
        (
            "outlined-button/switch border: outline on surface",
            |p, _| p.outline,
            |p, _| p.surface,
        ),
        (
            "focus ring: primary on surface",
            |p, _| p.primary,
            |p, _| p.surface,
        ),
        (
            "focus ring on screen: primary on surface-screen",
            |p, _| p.primary,
            |p, s| surfaces(p, s).0,
        ),
        (
            "field focus ring on field fill: primary on surface-container-highest",
            |p, _| p.primary,
            |p, _| p.surface_container_highest,
        ),
        (
            "checkbox border: on-surface-variant on surface",
            |p, _| p.on_surface_variant,
            |p, _| p.surface,
        ),
    ];
    assert_min_ratio(pairs, 3.0);
}

/// Known failures, documented in docs/a11y.md. These boundaries are not
/// the sole indicator of anything (labels/fills/shadows carry meaning),
/// so they are not held to 3:1 today — but the exact computed ratios
/// are pinned here so any change is a deliberate, visible edit.
/// Run with `cargo test -p lumen-material --test contrast_canary -- --ignored`.
#[test]
#[ignore = "known non-text boundaries below 3:1 (docs/a11y.md); ratios pinned, not required to pass"]
fn known_nontext_boundaries_below_3_to_1() {
    // (name, fg, bg, expected light ratio, expected dark ratio)
    let pairs: &[(&str, Role, Role, f64, f64)] = &[
        (
            "chip border: outline-variant on surface",
            |p, _| p.outline_variant,
            |p, _| p.surface,
            1.62,
            1.98,
        ),
        (
            "selected-chip fill vs surface: secondary-container on surface",
            |p, _| p.secondary_container,
            |p, _| p.surface,
            1.23,
            1.98,
        ),
        (
            "field boundary vs screen: surface-container-highest on surface-screen",
            |p, _| p.surface_container_highest,
            |p, s| surfaces(p, s).0,
            1.17,
            1.50,
        ),
        (
            "card edge vs screen: surface-container-lowest on surface-screen",
            |p, _| p.surface_container_lowest,
            |p, s| surfaces(p, s).0,
            1.11,
            1.04,
        ),
    ];
    let mut failures = Vec::new();
    for (scheme, palette) in SCHEMES {
        let expected_at = |light: f64, dark: f64| match scheme {
            Scheme::Light => light,
            Scheme::Dark => dark,
        };
        for &(name, fg, bg, light_expected, dark_expected) in pairs {
            let (fg_hex, bg_hex) = (fg(palette, scheme), bg(palette, scheme));
            let ratio = contrast_ratio(fg_hex, bg_hex);
            let expected = expected_at(light_expected, dark_expected);
            if ratio >= 3.0 {
                failures.push(format!(
                    "{name} [{}]: {ratio:.2}:1 now passes 3:1 — remove from this ignored test",
                    scheme_name(scheme)
                ));
            } else if (ratio - expected).abs() > 0.02 {
                failures.push(format!(
                    "{name} [{}]: {fg_hex} on {bg_hex} = {ratio:.2}:1, documented {expected:.2}:1",
                    scheme_name(scheme)
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "documented ratios drifted:\n{}",
        failures.join("\n")
    );
}
