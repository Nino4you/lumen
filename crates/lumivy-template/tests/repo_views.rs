//! Every `view!` in the repository's sources lexes and expands without the
//! compiler, as `lumivy dev` will do it.

use lumivy_template::expand;
use lumivy_template::lex::lex;
use lumivy_template::tok::{TokenStream, TokenTree};
use std::fs;
use std::path::{Path, PathBuf};

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if p.is_dir() {
            if !matches!(name, "target" | ".git" | "node_modules") {
                rust_files(&p, out);
            }
        } else if name.ends_with(".rs") {
            out.push(p);
        }
    }
}

/// Bodies of `view! { ... }` / `view!(...)` invocations, nested ones included.
fn view_bodies(ts: TokenStream, out: &mut Vec<TokenStream>) {
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    for (i, tt) in tokens.iter().enumerate() {
        if let TokenTree::Group(g) = tt {
            let is_view = i >= 2
                && matches!(&tokens[i - 2], TokenTree::Ident(id) if id.to_string() == "view")
                && matches!(&tokens[i - 1], TokenTree::Punct(p) if p.as_char() == '!');
            if is_view {
                out.push(g.stream());
            }
            view_bodies(g.stream(), out);
        }
    }
}

#[test]
fn repository_views_expand_outside_the_compiler() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for dir in ["crates", "examples", "website"] {
        rust_files(&root.join(dir), &mut files);
    }
    let prefix = lex("@crate (::lumivy_view)").unwrap();
    let (mut views, mut failed) = (0, Vec::new());
    for file in &files {
        let src = fs::read_to_string(file).unwrap();
        let ts = lex(&src).unwrap_or_else(|e| panic!("{}: {e:?}", file.display()));
        let mut bodies = Vec::new();
        view_bodies(ts, &mut bodies);
        for body in bodies {
            // Skip macro_rules forwarding (`$($tt)*`).
            let text = body.to_string();
            if text.contains('$') {
                continue;
            }
            views += 1;
            let input: TokenStream = [prefix.clone(), body].into_iter().collect();
            let out = expand(input).to_string();
            if out.contains("compile_error") {
                failed.push(format!("{}: {text}", file.display()));
            }
        }
    }
    eprintln!("{views} view! invocations expanded");
    assert!(views > 100, "found only {views} view! invocations");
    assert!(
        failed.is_empty(),
        "{} of {views} failed:\n{failed:#?}",
        failed.len()
    );
}
