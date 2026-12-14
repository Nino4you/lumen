//! Run with `cargo run --example todo` or scaffold with `lumivy new my-app --template todo`.
// The CLI ships this same app in its package.
include!("../crates/lumivy-cli/templates/todo.rs");

fn main() {
    println!("{}", lumivy::render_app(app));
}
