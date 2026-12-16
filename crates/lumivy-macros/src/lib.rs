//! Zero-dependency declarative `view!` macro implementation for Lumivy.
//! Expands directly to `lumivy_view::View` data structures with zero
//! builder shuffling and zero external macro crates (`syn`/`quote`).

extern crate proc_macro;

mod bridge;

use lumivy_template::tok;
use proc_macro::TokenStream;

/// Internal proc-macro backing `lumivy_view::view!` and `lumivy::view!`.
#[proc_macro]
pub fn __view_impl(input: TokenStream) -> TokenStream {
    bridge::reset();
    bridge::to_pm(lumivy_template::expand(bridge::to_tok(input)))
}
