//! Run with `cargo run --example form` or scaffold with `lumivy new my-app --template form`.
// The CLI ships this same app in its package.
include!("../crates/lumivy-cli/templates/form.rs");

fn main() {
    println!("{}", lumivy::render_app(app));
}
