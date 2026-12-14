//! Compile the exact app and behavior test embedded in each CLI starter.
#![cfg(not(target_arch = "wasm32"))]

macro_rules! starter {
    ($module:ident, $name:literal) => {
        mod $module {
            use lumivy::{render_to_string, testing, with_ssr_scope};

            mod app {
                include!(concat!(
                    "../../../crates/lumivy-cli/templates/",
                    $name,
                    ".rs"
                ));
            }

            use app as __APP__;
            include!(concat!(
                "../../../crates/lumivy-cli/templates/",
                $name,
                ".test.rs"
            ));
        }
    };
}

starter!(counter, "counter");
starter!(form, "form");
starter!(store, "store");
starter!(theme_toggle, "theme-toggle");
starter!(todo, "todo");
