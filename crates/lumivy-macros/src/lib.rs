//! Zero-dependency declarative `view!` macro implementation for Lumivy.
//! Expands directly to `lumivy_view::View` data structures with zero
//! builder shuffling and zero external macro crates (`syn`/`quote`).

extern crate proc_macro;

mod bridge;
mod lazy;

use lumivy_template::tok;
use proc_macro::TokenStream;

/// Internal proc-macro backing `lumivy_view::view!` and `lumivy::view!`.
#[proc_macro]
pub fn __view_impl(input: TokenStream) -> TokenStream {
    bridge::reset();
    bridge::to_pm(lumivy_template::expand(bridge::to_tok(input)))
}

/// Loads a function's code on first call. `#[lazy] fn f(a: A) -> T` becomes
/// `async fn f(a: A) -> T`.
///
/// With `lumivy build --release --split` the body and the code only it
/// uses move into a WebAssembly chunk (`chunks/<name>.wasm`) that is
/// fetched the first time the function is awaited. Every other build,
/// native and SSR included, calls the body directly and the future is
/// ready on its first poll. `#[lazy(name)]` puts several functions into
/// one chunk; the default chunk name is the function name.
///
/// Lazy functions are free functions without generics, `self` or
/// `where` clauses, and their parameters are plain `name: Type`.
#[proc_macro_attribute]
pub fn lazy(attr: TokenStream, item: TokenStream) -> TokenStream {
    lazy::expand(attr, item)
}
