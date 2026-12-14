//! Generates the search index (pages plus every `##`/`###` heading of the
//! docs) so the command palette works without fetching anything.

#[allow(dead_code)]
#[path = "src/docs_list.rs"]
mod docs_list;
#[path = "src/slug.rs"]
mod slug;

use std::fmt::Write as _;
use std::path::Path;

fn esc(s: &str) -> String {
    format!("{s:?}")
}

fn headings(md: &str) -> Vec<(u8, String, String)> {
    let mut out = Vec::new();
    let mut fence = false;
    let mut slugger = slug::Slugger::default();
    for line in md.lines() {
        let t = line.trim_start();
        if t.starts_with("```") {
            fence = !fence;
            continue;
        }
        if fence {
            continue;
        }
        let level = t.bytes().take_while(|b| *b == b'#').count();
        if (1..=6).contains(&level) && t.as_bytes().get(level) == Some(&b' ') {
            let text = slug::heading_text(&t[level + 1..]);
            let id = slugger.slug(&text);
            out.push((level as u8, text, id));
        }
    }
    out
}

fn main() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let docs = repo.join("docs");
    println!("cargo:rerun-if-changed=src/docs_list.rs");
    println!("cargo:rerun-if-changed=src/slug.rs");
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));

    let mut code = String::from("pub static INDEX: &[Entry] = &[\n");
    let pages: &[(&str, &str, &str)] = &[
        ("Home", "Lumivy", "/"),
        ("Playground", "Live demos", "/playground/"),
        ("Performance", "Benchmarks", "/performance/"),
        ("Changelog", "Release notes", "/changelog/"),
    ];
    for (title, section, path) in pages {
        let _ = writeln!(
            code,
            "    Entry {{ title: {}, section: {}, path: {}, depth: 0 }},",
            esc(title),
            esc(section),
            esc(path)
        );
    }
    for d in docs_list::DOCS {
        let file = match docs_list::english_source(d.slug) {
            Some(en) => crate_dir.join(en),
            None => docs.join(d.file),
        };
        println!("cargo:rerun-if-changed={}", file.display());
        let md = std::fs::read_to_string(&file).unwrap_or_default();
        let base = docs_list::doc_path(d.slug);
        let _ = writeln!(
            code,
            "    Entry {{ title: {}, section: {}, path: {}, depth: 0 }},",
            esc(d.title),
            esc("Docs"),
            esc(&base)
        );
        for (level, text, id) in headings(&md) {
            if level == 2 || level == 3 {
                let _ = writeln!(
                    code,
                    "    Entry {{ title: {}, section: {}, path: {}, depth: {} }},",
                    esc(&text),
                    esc(d.title),
                    esc(&format!("{base}#{id}")),
                    level - 1
                );
            }
        }
    }
    code.push_str("];\n");
    let out = Path::new(&std::env::var("OUT_DIR").unwrap()).join("search_index.rs");
    std::fs::write(out, code).unwrap();
}
