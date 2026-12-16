//! Zero-dependency declarative `view!` macro implementation for Lumivy.
//! Expands directly to `lumivy_view::View` data structures with zero
//! builder shuffling and zero external macro crates (`syn`/`quote`).

extern crate proc_macro;

mod ast;
mod bridge;
mod codegen;
mod cursor;
mod parse;
mod template;
mod tok;
mod validate;

use cursor::Cursor;
use proc_macro::TokenStream;

/// Internal proc-macro backing `lumivy_view::view!` and `lumivy::view!`.
#[proc_macro]
pub fn __view_impl(input: TokenStream) -> TokenStream {
    bridge::reset();
    bridge::to_pm(expand(bridge::to_tok(input)))
}

fn expand(input: tok::TokenStream) -> tok::TokenStream {
    let mut cursor = Cursor::new(input);
    let krate = match parse::parse_krate_prefix(&mut cursor) {
        Ok(k) => k,
        Err(e) => return e,
    };
    let hooks = match parse::parse_optional_hooks_prefix(&mut cursor) {
        Ok(h) => h,
        Err(e) => return e,
    };
    let nodes = match parse::parse_nodes(&mut cursor, false) {
        Ok(n) => n,
        Err(e) => return e,
    };
    codegen::emit_root(&krate, hooks.as_deref(), nodes)
}
