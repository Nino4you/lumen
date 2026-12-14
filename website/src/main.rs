//! `site`: builds and serves the Lumivy website. See `src/site/mod.rs`.

#[cfg(not(target_arch = "wasm32"))]
mod site;

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    site::main();
}

#[cfg(target_arch = "wasm32")]
fn main() {}
