use std::collections::BTreeSet;

use lumen_material::palette::{surfaces, Scheme, DARK, LIGHT};

fn var_names(css: &str) -> BTreeSet<String> {
    css.lines()
        .filter_map(|line| line.trim().strip_prefix("--md-"))
        .filter_map(|rest| rest.split(':').next())
        .map(str::to_owned)
        .collect()
}

#[test]
fn dark_css_contains_dark_primary() {
    let css = DARK.to_css_vars(".dark");
    assert!(css.starts_with(".dark{"));
    assert!(css.contains("--md-primary:#BDC2FF"), "css was:\n{css}");
    // Dark primary differs from the light primary.
    assert!(!css.contains("--md-primary:#545A92"));
}

#[test]
fn dark_and_light_css_expose_same_var_names() {
    let dark = DARK.to_css_vars(".dark");
    let light = LIGHT.to_css_vars(":root");

    let dark_names = var_names(&dark);
    let light_names = var_names(&light);

    assert!(!light_names.is_empty());
    assert_eq!(dark_names, light_names);

    // Spot-check core M3 roles plus the layered surface vars in both.
    for name in [
        "primary",
        "on-primary",
        "background",
        "surface",
        "surface-container",
        "surface-container-highest",
        "outline",
        "scrim",
        "surface-screen",
        "surface-item",
        "surface-raised",
    ] {
        assert!(dark_names.contains(name), "dark css missing --md-{name}");
        assert!(light_names.contains(name), "light css missing --md-{name}");
    }
}

#[test]
fn dark_surfaces_mapping() {
    let (screen, item, raised) = surfaces(&DARK, Scheme::Dark);

    // Dark: (surface, surface_container, surface_container_high).
    assert_eq!(screen, DARK.surface);
    assert_eq!(item, DARK.surface_container);
    assert_eq!(raised, DARK.surface_container_high);
    assert_eq!((screen, item, raised), ("#131318", "#1F1F25", "#2A292F"));

    // to_css_vars emits the same dark layered surfaces.
    let css = DARK.to_css_vars(".dark");
    assert!(
        css.contains("--md-surface-screen:#131318"),
        "css was:\n{css}"
    );
    assert!(css.contains("--md-surface-item:#1F1F25"), "css was:\n{css}");
    assert!(
        css.contains("--md-surface-raised:#2A292F"),
        "css was:\n{css}"
    );

    // Light mapping is distinct, so a class swap must change these vars.
    let (light_screen, light_item, light_raised) = surfaces(&LIGHT, Scheme::Light);
    assert_ne!(
        (screen, item, raised),
        (light_screen, light_item, light_raised)
    );
    let light_css = LIGHT.to_css_vars(":root");
    assert!(light_css.contains(&format!("--md-surface-screen:{light_screen};")));
    assert!(light_css.contains(&format!("--md-surface-item:{light_item};")));
    assert!(light_css.contains(&format!("--md-surface-raised:{light_raised};")));
}

#[test]
fn dark_css_surface_roles_use_dark_values() {
    let css = DARK.to_css_vars(".dark");
    for (var, value) in [
        ("--md-surface", DARK.surface),
        ("--md-on-surface", DARK.on_surface),
        (
            "--md-surface-container-lowest",
            DARK.surface_container_lowest,
        ),
        ("--md-surface-container", DARK.surface_container),
        ("--md-background", DARK.background),
    ] {
        assert!(
            css.contains(&format!("{var}:{value};")),
            "missing {var}:{value}; in:\n{css}"
        );
    }
    // Guard against accidentally emitting the light surface.
    assert!(!css.contains("--md-surface:#FBF8FF"));
}
