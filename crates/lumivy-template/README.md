# lumivy-template

Internal crate of [Lumivy](../../README.md): the `view!` front end (parser,
template compiler and code generator) on its own token model, independent of
`proc_macro`. `lumivy-macros` runs it inside the macro; `lumivy-cli` runs it
on source files for template hot reload in `lumivy dev`.

Its API has no stability guarantees. Use `lumivy::view!` instead.

Licensed under the MIT License.
