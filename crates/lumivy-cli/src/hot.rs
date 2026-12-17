//! Template hot reload: tells template-only `view!` edits from code edits
//! and compiles the edited templates without cargo.
//!
//! After every good build [`Snapshot::take`] lexes the app's Rust files and
//! keeps, per `view!` invocation, its debug-build key (`file:line:column`),
//! a skeleton of its expansion and its compiled templates. When only those
//! files change and every change is inside template markup,
//! [`Snapshot::patch`] returns the new HTML and walk per key; the page gets
//! them as `window.$lumivyTpl` (see `lumivy_view::template::__hot`).

use lumivy_template::tok::{Group, TokenStream, TokenTree};
use lumivy_template::{expand_skeleton, lex, CompiledTemplate};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Prefix the `lumivy` facade passes to `__view_impl!` on `wasm32`; the
/// paths only have to be the same on both sides of a comparison.
const PREFIX: &str = "@crate (::c) @hooks (::h)";

/// One `view!` invocation as of the last build.
#[derive(Debug)]
struct Invocation {
    /// `file:line:column` of the `view` token, as `file!()`, `line!()` and
    /// `column!()` report it in the build.
    key: String,
    /// Expansion without template contents, or the raw body when it cannot
    /// be expanded here (inside `macro_rules!`).
    skeleton: String,
    templates: Vec<CompiledTemplate>,
}

/// A Rust file as of the last build.
#[derive(Debug)]
struct FileState {
    /// The file's tokens with every `view!` body left out.
    outside: String,
    invocations: Vec<Invocation>,
}

/// Rust files of the app as of the last good build.
#[derive(Debug, Default)]
pub(crate) struct Snapshot {
    files: BTreeMap<PathBuf, FileState>,
}

/// Template overrides by key (`file:line:column:index`): `(html, walk, first_tag)`.
pub(crate) type Overrides = BTreeMap<String, (String, Vec<u8>, String)>;

impl Snapshot {
    /// Reads every `.rs` file under `src_dirs`. `key_root` is the directory
    /// cargo runs rustc from (the workspace root): `file!()` is relative to it.
    pub(crate) fn take(src_dirs: &[PathBuf], key_root: &Path) -> Self {
        let mut files = BTreeMap::new();
        let mut stack: Vec<PathBuf> = src_dirs.to_vec();
        while let Some(dir) = stack.pop() {
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_symlink() {
                    continue;
                }
                if p.is_dir() {
                    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    if !matches!(name, "target" | ".git" | "node_modules") && !name.starts_with('.')
                    {
                        stack.push(p);
                    }
                } else if p.extension().and_then(|e| e.to_str()) == Some("rs") {
                    let Ok(src) = fs::read_to_string(&p) else {
                        continue;
                    };
                    if let Some(state) = scan_file(&src, &key_for(&p, key_root)) {
                        files.insert(p, state);
                    }
                }
            }
        }
        Self { files }
    }

    /// The overrides for the current contents of `changed`, or `None` when a
    /// change needs a real build: a file the snapshot does not know, code
    /// outside or inside a `view!` body, or a change in a template's root
    /// count or holes. Templates equal to the build are left out.
    pub(crate) fn patch(&self, changed: &[PathBuf], overrides: &mut Overrides) -> Option<()> {
        let mut next = overrides.clone();
        for path in changed {
            let old = self.files.get(path)?;
            let src = fs::read_to_string(path).ok()?;
            // The key is the build's; only its line and column may differ now.
            let new = scan_file(&src, "")?;
            if new.outside != old.outside || new.invocations.len() != old.invocations.len() {
                return None;
            }
            for (o, n) in old.invocations.iter().zip(&new.invocations) {
                if o.skeleton != n.skeleton || o.templates.len() != n.templates.len() {
                    return None;
                }
                for (ot, nt) in o.templates.iter().zip(&n.templates) {
                    if ot.root_count != nt.root_count || ot.holes != nt.holes {
                        return None;
                    }
                    let key = format!("{}:{}", o.key, ot.index);
                    if ot.html == nt.html && ot.walk == nt.walk && ot.first_tag == nt.first_tag {
                        next.remove(&key);
                    } else {
                        next.insert(
                            key,
                            (nt.html.clone(), nt.walk.clone(), nt.first_tag.clone()),
                        );
                    }
                }
            }
        }
        *overrides = next;
        Some(())
    }
}

/// The workspace root of the package at `manifest` (where cargo runs rustc).
pub(crate) fn workspace_root(manifest: &Path) -> Option<PathBuf> {
    let out = std::process::Command::new("cargo")
        .args([
            "metadata",
            "--manifest-path",
            &manifest.to_string_lossy(),
            "--no-deps",
            "--format-version",
            "1",
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let json = String::from_utf8_lossy(&out.stdout);
    let root = PathBuf::from(crate::bundle::extract_json_str(&json, "workspace_root")?);
    Some(root.canonicalize().unwrap_or(root))
}

/// Every changed path between two scans, removed files included.
pub(crate) fn changed_paths<T: PartialEq>(
    prev: &BTreeMap<PathBuf, T>,
    cur: &BTreeMap<PathBuf, T>,
) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = cur
        .iter()
        .filter(|(p, t)| prev.get(*p) != Some(*t))
        .map(|(p, _)| p.clone())
        .collect();
    out.extend(prev.keys().filter(|p| !cur.contains_key(*p)).cloned());
    out
}

/// Puts `script` before `</body>` (or at the end) of an HTML page.
pub(crate) fn insert_script(html: &[u8], script: &str) -> Vec<u8> {
    let text = String::from_utf8_lossy(html);
    let pos = text.rfind("</body>").unwrap_or(text.len());
    let mut out = String::with_capacity(text.len() + script.len());
    out.push_str(&text[..pos]);
    out.push_str(script);
    out.push_str(&text[pos..]);
    out.into_bytes()
}

/// `path` relative to `root` when inside it, as cargo passes it to rustc.
fn key_for(path: &Path, root: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned()
}

fn scan_file(src: &str, file_key: &str) -> Option<FileState> {
    let tokens = lex::lex(src).ok()?;
    let mut invocations = Vec::new();
    let outside = strip_views(&tokens, src, file_key, &mut invocations).to_string();
    Some(FileState {
        outside,
        invocations,
    })
}

/// `tokens` with every `view!` body emptied. Each invocation, nested ones
/// included (inner before outer), goes to `out`; an outer skeleton sees its
/// inner invocations as `view! {}`.
fn strip_views(
    tokens: &TokenStream,
    src: &str,
    file_key: &str,
    out: &mut Vec<Invocation>,
) -> TokenStream {
    let tts: Vec<TokenTree> = tokens.clone().into_iter().collect();
    let mut kept = Vec::with_capacity(tts.len());
    let mut i = 0;
    while i < tts.len() {
        if let (TokenTree::Ident(id), Some(TokenTree::Punct(bang)), Some(TokenTree::Group(body))) =
            (&tts[i], tts.get(i + 1), tts.get(i + 2))
        {
            if id.to_string() == "view" && bang.as_char() == '!' {
                let (line, col) = line_col(src, lex::offset(id.span()).unwrap_or(0));
                let inner = strip_views(&body.stream(), src, file_key, out);
                out.push(invocation(format!("{file_key}:{line}:{col}"), &inner));
                kept.push(tts[i].clone());
                kept.push(tts[i + 1].clone());
                kept.push(TokenTree::Group(Group::new(
                    body.delimiter(),
                    TokenStream::new(),
                )));
                i += 3;
                continue;
            }
        }
        kept.push(match &tts[i] {
            TokenTree::Group(g) => TokenTree::Group(Group::new(
                g.delimiter(),
                strip_views(&g.stream(), src, file_key, out),
            )),
            other => other.clone(),
        });
        i += 1;
    }
    kept.into_iter().collect()
}

fn invocation(key: String, body: &TokenStream) -> Invocation {
    if has_dollar(body) {
        return Invocation {
            key,
            skeleton: body.to_string(),
            templates: Vec::new(),
        };
    }
    let mut input: Vec<TokenTree> = lex::lex(PREFIX)
        .map(|t| t.into_iter().collect())
        .unwrap_or_default();
    input.extend(body.clone());
    let (skeleton, templates) = expand_skeleton(input.into_iter().collect());
    Invocation {
        key,
        skeleton,
        templates,
    }
}

fn has_dollar(ts: &TokenStream) -> bool {
    ts.clone().into_iter().any(|t| match t {
        TokenTree::Punct(p) => p.as_char() == '$',
        TokenTree::Group(g) => has_dollar(&g.stream()),
        _ => false,
    })
}

/// 1-based line and column (in characters) of byte `offset`, like `line!()`
/// and `column!()`.
fn line_col(src: &str, offset: usize) -> (usize, usize) {
    let before = &src[..offset.min(src.len())];
    let line = before.bytes().filter(|&b| b == b'\n').count() + 1;
    let start = before.rfind('\n').map_or(0, |i| i + 1);
    (line, before[start..].chars().count() + 1)
}

/// `<script>window.$lumivyTpl = {...};</script>`, or nothing without overrides.
pub(crate) fn overrides_script(overrides: &Overrides) -> String {
    if overrides.is_empty() {
        return String::new();
    }
    let mut out = String::from("<script>window.$lumivyTpl = {");
    for (i, (key, (html, walk, tag))) in overrides.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        js_str(&mut out, key);
        out.push_str(":[");
        js_str(&mut out, html);
        out.push_str(",[");
        for (j, b) in walk.iter().enumerate() {
            if j > 0 {
                out.push(',');
            }
            out.push_str(&b.to_string());
        }
        out.push_str("],");
        js_str(&mut out, tag);
        out.push(']');
    }
    out.push_str("};</script>");
    out
}

/// A JS string literal that is also safe inside `<script>`.
fn js_str(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '<' => out.push_str("\\u003c"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP: &str = r#"use lumivy::prelude::*;

pub fn app(items: Signal<Vec<String>>) -> View {
    view! {
        <main class="page">
            <h1>"Todos"</h1>
            <p class="count">{move || items.with(Vec::len)}</p>
            {for_each(items, |t| t.clone(), move |item| view! {
                <div class="row"><span>{item}</span></div>
            })}
        </main>
    }
}
"#;

    /// A temp app dir with `src/lib.rs`, its snapshot, and the file path.
    fn setup(name: &str, src: &str) -> (PathBuf, Snapshot, PathBuf) {
        let root = std::env::temp_dir().join(format!("lumivy-hot-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("src")).unwrap();
        fs::create_dir_all(root.join("target")).unwrap();
        fs::write(
            root.join("target/skip.rs"),
            "fn x() { view! { <p>\"a\"</p> } }",
        )
        .unwrap();
        let file = root.join("src/lib.rs");
        fs::write(&file, src).unwrap();
        let snap = Snapshot::take(std::slice::from_ref(&root), &root);
        (root, snap, file)
    }

    fn patch(snap: &Snapshot, file: &Path, src: &str) -> Option<Overrides> {
        fs::write(file, src).unwrap();
        let mut o = Overrides::new();
        snap.patch(&[file.to_path_buf()], &mut o).map(|()| o)
    }

    #[test]
    fn snapshot_keys_follow_file_line_column_and_skip_target() {
        let (root, snap, file) = setup("keys", APP);
        assert_eq!(snap.files.len(), 1);
        let keys: Vec<String> = snap.files[&file]
            .invocations
            .iter()
            .map(|i| i.key.clone())
            .collect();
        // Inner invocations come first.
        let file_key = format!("src{}lib.rs", std::path::MAIN_SEPARATOR);
        assert_eq!(
            keys,
            vec![format!("{file_key}:8:57"), format!("{file_key}:4:5")]
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn markup_edit_becomes_override_under_the_built_key() {
        let (root, snap, file) = setup("markup", APP);
        // A new line above shifts the inner view!, its key stays the built one.
        let edited = APP.replace("pub fn app", "\n\npub fn app").replace(
            "<div class=\"row\">",
            "<div class=\"row\" data-x=\"1\"><b>\"new\"</b>",
        );
        let o = patch(&snap, &file, &edited).expect("template-only edit");
        assert_eq!(o.len(), 1, "{o:?}");
        let key = format!("src{}lib.rs:8:57:0", std::path::MAIN_SEPARATOR);
        let (html, _, tag) = &o[&key];
        assert!(html.contains("data-x=\"1\""), "{html}");
        assert!(html.contains("<b>new</b>"), "{html}");
        assert_eq!(tag, "div");
        // Back to the built text: nothing to override.
        assert_eq!(patch(&snap, &file, APP).map(|o| o.len()), Some(0));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn code_edits_need_a_build() {
        let (root, snap, file) = setup("code", APP);
        // Expression inside a hole.
        assert!(patch(&snap, &file, &APP.replace("Vec::len", "|v| v.len() * 2")).is_none());
        // Code outside view!.
        assert!(patch(&snap, &file, &APP.replace("pub fn app", "pub fn app2")).is_none());
        // A new hole changes the template's holes.
        assert!(patch(
            &snap,
            &file,
            &APP.replace("<h1>\"Todos\"</h1>", "<h1>{1}</h1>")
        )
        .is_none());
        // Unparsable source.
        assert!(patch(
            &snap,
            &file,
            &APP.replace("view! {\n        <main", "view! {\n        <main\"")
        )
        .is_none());
        // Unknown file.
        let other = root.join("src/other.rs");
        fs::write(&other, "").unwrap();
        assert!(snap.patch(&[other], &mut Overrides::new()).is_none());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn comments_and_whitespace_are_no_change() {
        let (root, snap, file) = setup("ws", APP);
        let edited = APP.replace("<h1>", "// note\n            <h1  >");
        assert_eq!(patch(&snap, &file, &edited).map(|o| o.len()), Some(0));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn script_is_a_safe_js_object() {
        let mut o = Overrides::new();
        o.insert(
            "src/a.rs:1:1:0".into(),
            (
                "<p>\"x\"</script>\u{2028}</p>".into(),
                vec![3, 0],
                "p".into(),
            ),
        );
        let s = overrides_script(&o);
        assert_eq!(
            s,
            "<script>window.$lumivyTpl = {\"src/a.rs:1:1:0\":[\"\\u003cp>\\\"x\\\"\\u003c/script>\\u2028\\u003c/p>\",[3,0],\"p\"]};</script>"
        );
        assert!(overrides_script(&Overrides::new()).is_empty());
        assert_eq!(
            insert_script(b"<body><div></div></body>", "<s>"),
            b"<body><div></div><s></body>"
        );
    }
}
