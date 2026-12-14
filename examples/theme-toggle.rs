//! Run with `cargo run --example theme-toggle` or scaffold with `lumivy new my-app --template theme-toggle`.
// The CLI ships this same app in its package.
include!("../crates/lumivy-cli/templates/theme-toggle.rs");

fn main() {
    println!("{}", lumivy::render_app(app));
}
