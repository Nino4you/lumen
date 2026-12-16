//! Internal `view!` front end of Lumivy: parser, template compiler and code
//! generator on its own token model ([`tok`]), so it runs both inside the
//! `lumivy-macros` proc macro and in `lumivy dev`. No stable API.

mod ast;
mod codegen;
mod cursor;
pub mod lex;
mod parse;
mod template;
pub mod tok;
mod validate;

use cursor::Cursor;
pub use template::{CompiledTemplate, HoleKind};

/// Expands the input of `__view_impl!` (`@crate (...) [@hooks (...)] nodes`)
/// into the generated code, or into a `compile_error!` call.
pub fn expand(input: tok::TokenStream) -> tok::TokenStream {
    expand_with_templates(input).0
}

/// [`expand`], plus the templates it compiled for `wasm32`, in the order of
/// their keys' index (see `lumivy_view::template::__hot`). Templates in code
/// that only native builds compile get no key and are not listed.
pub fn expand_with_templates(input: tok::TokenStream) -> (tok::TokenStream, Vec<CompiledTemplate>) {
    template::reset_emitted();
    let out = expand_inner(input);
    (out, template::take_emitted())
}

/// What `lumivy dev` compares to tell a template-only edit from a code edit:
/// the expansion for `wasm32` with template contents left out (as text), and
/// the templates in key order. Two bodies with equal skeletons and the same
/// root counts and holes per template differ only in template markup.
pub fn expand_skeleton(input: tok::TokenStream) -> (String, Vec<CompiledTemplate>) {
    template::set_skeleton(true);
    let (out, templates) = expand_with_templates(input);
    template::set_skeleton(false);
    (out.to_string(), templates)
}

fn expand_inner(input: tok::TokenStream) -> tok::TokenStream {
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
