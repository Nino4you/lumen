use lumen_material::palette::{surfaces, Scheme, DARK, LIGHT};
use lumen_material::{BRAND_SEED, MARKER_SEED, SUBJECT_COLORS, SUCCESS_SEED};

#[test]
fn brand_seed_exact() {
    assert_eq!(BRAND_SEED, "#4F5BD5");
}

#[test]
fn success_seed_exact() {
    // Mitschrift `src/ui/constants.ts`: SUCCESS_SEED.
    assert_eq!(SUCCESS_SEED, "#2E7D4F");
}

#[test]
fn marker_seed_exact() {
    // Mitschrift `src/ui/theme/buildTheme.ts`: MARKER_SEED.
    assert_eq!(MARKER_SEED, "#E8A317");
}

#[test]
fn subject_colors_exact() {
    // Mitschrift `src/ui/constants.ts`: SUBJECT_COLORS, in order.
    let expected: [&str; 10] = [
        "#2563EB", "#DC2626", "#059669", "#D97706", "#7C3AED", "#0891B2", "#DB2777", "#EA580C",
        "#4F46E5", "#65A30D",
    ];
    assert_eq!(SUBJECT_COLORS, expected);
    assert_eq!(SUBJECT_COLORS.len(), 10);
}

#[test]
fn surfaces_light_mapping() {
    // Mitschrift `buildTheme.ts` light: screen/item/raised =
    // surfaceContainerLow / surfaceContainerLowest / surfaceContainer.
    let (screen, item, raised) = surfaces(&LIGHT, Scheme::Light);
    assert_eq!(screen, LIGHT.surface_container_low);
    assert_eq!(item, LIGHT.surface_container_lowest);
    assert_eq!(raised, LIGHT.surface_container);
    assert_eq!((screen, item, raised), ("#F5F2FA", "#FFFFFF", "#EFEDF4"));
}

#[test]
fn surfaces_dark_mapping() {
    // Mitschrift `buildTheme.ts` dark: screen/item/raised =
    // surface / surfaceContainer / surfaceContainerHigh.
    let (screen, item, raised) = surfaces(&DARK, Scheme::Dark);
    assert_eq!(screen, DARK.surface);
    assert_eq!(item, DARK.surface_container);
    assert_eq!(raised, DARK.surface_container_high);
    assert_eq!((screen, item, raised), ("#131318", "#1F1F25", "#2A292F"));
}
