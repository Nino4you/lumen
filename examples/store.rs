//! Run with `cargo run --example store` or scaffold with `lumivy new my-app --template store`.
// The CLI ships this same app in its package.
include!("../crates/lumivy-cli/templates/store.rs");

fn main() {
    println!("{}", lumivy::render_app(app));
}
