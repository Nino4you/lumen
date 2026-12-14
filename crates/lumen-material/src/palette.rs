//! Material 3 tokens, generated from the Mitschrift brand seed
//! `#4F5BD5` with `SchemeTonalSpot` (standard contrast) — the exact
//! same generation as `/root/projects/mitschrift/src/ui/theme/palette.ts`.
//! Static tables instead of runtime HCT math: zero cost at startup,
//! readable as data. Regenerate with the TS source if the seed changes.

/// Brand seed (Mitschrift `BRAND_SEED`).
pub const BRAND_SEED: &str = "#4F5BD5";
/// Green "done" seed (Mitschrift `SUCCESS_SEED`).
pub const SUCCESS_SEED: &str = "#2E7D4F";
/// Amber highlighter seed for bookmarks (Mitschrift `MARKER_SEED`).
pub const MARKER_SEED: &str = "#E8A317";
/// Mitschrift subject colours — reuse for chips/tiles keyed by category.
pub const SUBJECT_COLORS: [&str; 10] = [
    "#2563EB", "#DC2626", "#059669", "#D97706", "#7C3AED", "#0891B2", "#DB2777", "#EA580C",
    "#4F46E5", "#65A30D",
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scheme {
    Light,
    Dark,
}

/// All 33 M3 colour roles.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub primary: &'static str,
    pub on_primary: &'static str,
    pub primary_container: &'static str,
    pub on_primary_container: &'static str,
    pub secondary: &'static str,
    pub on_secondary: &'static str,
    pub secondary_container: &'static str,
    pub on_secondary_container: &'static str,
    pub tertiary: &'static str,
    pub on_tertiary: &'static str,
    pub tertiary_container: &'static str,
    pub on_tertiary_container: &'static str,
    pub error: &'static str,
    pub on_error: &'static str,
    pub error_container: &'static str,
    pub on_error_container: &'static str,
    pub background: &'static str,
    pub on_background: &'static str,
    pub surface: &'static str,
    pub on_surface: &'static str,
    pub surface_variant: &'static str,
    pub on_surface_variant: &'static str,
    pub surface_container_lowest: &'static str,
    pub surface_container_low: &'static str,
    pub surface_container: &'static str,
    pub surface_container_high: &'static str,
    pub surface_container_highest: &'static str,
    pub inverse_surface: &'static str,
    pub inverse_on_surface: &'static str,
    pub inverse_primary: &'static str,
    pub outline: &'static str,
    pub outline_variant: &'static str,
    pub scrim: &'static str,
}

pub const LIGHT: Palette = Palette {
    primary: "#545A92",
    on_primary: "#FFFFFF",
    primary_container: "#E0E0FF",
    on_primary_container: "#3D4279",
    secondary: "#5C5D72",
    on_secondary: "#FFFFFF",
    secondary_container: "#E1E0F9",
    on_secondary_container: "#444559",
    tertiary: "#78536B",
    on_tertiary: "#FFFFFF",
    tertiary_container: "#FFD7EF",
    on_tertiary_container: "#5E3C53",
    error: "#BA1A1A",
    on_error: "#FFFFFF",
    error_container: "#FFDAD6",
    on_error_container: "#93000A",
    background: "#FBF8FF",
    on_background: "#1B1B21",
    surface: "#FBF8FF",
    on_surface: "#1B1B21",
    surface_variant: "#E3E1EC",
    on_surface_variant: "#46464F",
    surface_container_lowest: "#FFFFFF",
    surface_container_low: "#F5F2FA",
    surface_container: "#EFEDF4",
    surface_container_high: "#EAE7EF",
    surface_container_highest: "#E4E1E9",
    inverse_surface: "#303036",
    inverse_on_surface: "#F2EFF7",
    inverse_primary: "#BDC2FF",
    outline: "#777680",
    outline_variant: "#C7C5D0",
    scrim: "#000000",
};

pub const DARK: Palette = Palette {
    primary: "#BDC2FF",
    on_primary: "#262B61",
    primary_container: "#3D4279",
    on_primary_container: "#E0E0FF",
    secondary: "#C4C4DD",
    on_secondary: "#2D2F42",
    secondary_container: "#444559",
    on_secondary_container: "#E1E0F9",
    tertiary: "#E7B9D5",
    on_tertiary: "#45263C",
    tertiary_container: "#5E3C53",
    on_tertiary_container: "#FFD7EF",
    error: "#FFB4AB",
    on_error: "#690005",
    error_container: "#93000A",
    on_error_container: "#FFDAD6",
    background: "#131318",
    on_background: "#E4E1E9",
    surface: "#131318",
    on_surface: "#E4E1E9",
    surface_variant: "#46464F",
    on_surface_variant: "#C7C5D0",
    surface_container_lowest: "#0D0E13",
    surface_container_low: "#1B1B21",
    surface_container: "#1F1F25",
    surface_container_high: "#2A292F",
    surface_container_highest: "#34343A",
    inverse_surface: "#E4E1E9",
    inverse_on_surface: "#303036",
    inverse_primary: "#545A92",
    outline: "#91909A",
    outline_variant: "#46464F",
    scrim: "#000000",
};

impl Palette {
    pub fn for_scheme(scheme: Scheme) -> Self {
        match scheme {
            Scheme::Light => LIGHT,
            Scheme::Dark => DARK,
        }
    }

    /// CSS custom properties under `selector`, e.g. `.to_css_vars(":root")`.
    /// Components style themselves with `var(--md-primary)` etc., so
    /// light/dark switching is a class swap, not a re-render.
    pub fn to_css_vars(&self, selector: &str) -> String {
        let mut s = String::with_capacity(1024);
        s.push_str(selector);
        s.push_str("{\n");
        macro_rules! v {
            ($name:literal, $field:ident) => {
                s.push_str(concat!("--md-", $name, ":"));
                s.push_str(self.$field);
                s.push_str(";\n");
            };
        }
        v!("primary", primary);
        v!("on-primary", on_primary);
        v!("primary-container", primary_container);
        v!("on-primary-container", on_primary_container);
        v!("secondary", secondary);
        v!("on-secondary", on_secondary);
        v!("secondary-container", secondary_container);
        v!("on-secondary-container", on_secondary_container);
        v!("tertiary", tertiary);
        v!("on-tertiary", on_tertiary);
        v!("tertiary-container", tertiary_container);
        v!("on-tertiary-container", on_tertiary_container);
        v!("error", error);
        v!("on-error", on_error);
        v!("error-container", error_container);
        v!("on-error-container", on_error_container);
        v!("background", background);
        v!("on-background", on_background);
        v!("surface", surface);
        v!("on-surface", on_surface);
        v!("surface-variant", surface_variant);
        v!("on-surface-variant", on_surface_variant);
        v!("surface-container-lowest", surface_container_lowest);
        v!("surface-container-low", surface_container_low);
        v!("surface-container", surface_container);
        v!("surface-container-high", surface_container_high);
        v!("surface-container-highest", surface_container_highest);
        v!("inverse-surface", inverse_surface);
        v!("inverse-on-surface", inverse_on_surface);
        v!("inverse-primary", inverse_primary);
        v!("outline", outline);
        v!("outline-variant", outline_variant);
        v!("scrim", scrim);
        // Mitschrift layered surfaces + record colours
        let (screen, item, raised) = if self.primary == LIGHT.primary {
            (
                self.surface_container_low,
                self.surface_container_lowest,
                self.surface_container,
            )
        } else {
            (
                self.surface,
                self.surface_container,
                self.surface_container_high,
            )
        };
        s.push_str(&format!("--md-surface-screen:{screen};\n--md-surface-item:{item};\n--md-surface-raised:{raised};\n"));
        s.push_str("}\n");
        s
    }
}

/// Mitschrift `buildTheme` layered surfaces.
pub fn surfaces(p: &Palette, scheme: Scheme) -> (&'static str, &'static str, &'static str) {
    match scheme {
        Scheme::Light => (
            p.surface_container_low,
            p.surface_container_lowest,
            p.surface_container,
        ),
        Scheme::Dark => (p.surface, p.surface_container, p.surface_container_high),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn css_vars_cover_roles() {
        let css = LIGHT.to_css_vars(":root");
        assert!(css.contains("--md-primary:#545A92"));
        assert!(css.contains("--md-surface-container-low:#F5F2FA"));
        assert!(css.starts_with(":root{"));
        assert!(DARK.to_css_vars(".dark").contains("--md-primary:#BDC2FF"));
    }
    #[test]
    fn seed_constants_match_mitschrift() {
        assert_eq!(BRAND_SEED, "#4F5BD5");
        assert_eq!(SUBJECT_COLORS.len(), 10);
    }
}
