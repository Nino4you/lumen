//! Small syntax highlighter for the code on the site (Rust, shell, TOML,
//! HTML). Output is a Lumivy `View`, so the same code renders on the server
//! and hydrates in the browser.

use lumivy::{el, View};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tok {
    Plain,
    Comment,
    Str,
    Num,
    Kw,
    Macro,
    Type,
    Tag,
    Attr,
    Func,
}

impl Tok {
    fn class(self) -> Option<&'static str> {
        Some(match self {
            Tok::Plain => return None,
            Tok::Comment => "c",
            Tok::Str => "s",
            Tok::Num => "n",
            Tok::Kw => "k",
            Tok::Macro => "m",
            Tok::Type => "t",
            Tok::Tag => "g",
            Tok::Attr => "a",
            Tok::Func => "f",
        })
    }
}

const RUST_KW: &[&str] = &[
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern",
    "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub",
    "ref", "return", "self", "Self", "static", "struct", "super", "trait", "true", "type",
    "unsafe", "use", "where", "while",
];

struct Out<'a> {
    src: &'a str,
    toks: Vec<(Tok, &'a str)>,
}

impl<'a> Out<'a> {
    fn push(&mut self, tok: Tok, from: usize, to: usize) {
        if from >= to {
            return;
        }
        let text = &self.src[from..to];
        if let Some(last) = self.toks.last_mut() {
            // Merge runs of the same kind so hydration sees one text node.
            if last.0 == tok {
                let start = last.1.as_ptr() as usize - self.src.as_ptr() as usize;
                if start + last.1.len() == from {
                    last.1 = &self.src[start..to];
                    return;
                }
            }
        }
        self.toks.push((tok, text));
    }
}

fn is_ident_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_'
}

fn is_ident(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// Splits `code` into highlighted tokens. Unknown languages are plain.
pub fn tokenize<'a>(lang: &str, code: &'a str) -> Vec<(Tok, &'a str)> {
    let mut out = Out {
        src: code,
        toks: Vec::new(),
    };
    match lang {
        "rust" | "rs" => rust(code, &mut out),
        "sh" | "bash" | "shell" | "console" | "powershell" | "ps1" => shell(code, &mut out),
        "toml" => toml(code, &mut out),
        "html" | "xml" | "svg" => html(code, &mut out),
        _ => out.push(Tok::Plain, 0, code.len()),
    }
    out.toks
}

fn skip_str(b: &[u8], mut i: usize, quote: u8) -> usize {
    i += 1;
    while i < b.len() {
        if b[i] == b'\\' {
            i += 2;
            continue;
        }
        if b[i] == quote {
            return i + 1;
        }
        i += 1;
    }
    b.len()
}

fn rust(src: &str, out: &mut Out) {
    let b = src.as_bytes();
    let mut i = 0;
    let mut plain = 0;
    // Inside a `view!` tag: `<div class="x" on:click={..}>`.
    let mut in_tag = false;
    let mut tag_braces = 0i32;
    macro_rules! emit {
        ($tok:expr, $to:expr) => {{
            out.push(Tok::Plain, plain, i);
            out.push($tok, i, $to);
            i = $to;
            plain = i;
        }};
    }
    while i < b.len() {
        let c = b[i];
        if c == b'/' && b.get(i + 1) == Some(&b'/') {
            let end = src[i..].find('\n').map_or(b.len(), |n| i + n);
            emit!(Tok::Comment, end);
        } else if c == b'/' && b.get(i + 1) == Some(&b'*') {
            let end = src[i + 2..].find("*/").map_or(b.len(), |n| i + n + 4);
            emit!(Tok::Comment, end);
        } else if c == b'"' {
            let end = skip_str(b, i, b'"');
            emit!(Tok::Str, end);
        } else if c == b'r'
            && (b.get(i + 1) == Some(&b'#') || b.get(i + 1) == Some(&b'"'))
            && (i == 0 || !is_ident(b[i - 1]))
        {
            let hashes = b[i + 1..].iter().take_while(|x| **x == b'#').count();
            if b.get(i + 1 + hashes) == Some(&b'"') {
                let close = format!("\"{}", "#".repeat(hashes));
                let body = i + 2 + hashes;
                let end = src[body..]
                    .find(&close)
                    .map_or(b.len(), |n| body + n + close.len());
                emit!(Tok::Str, end);
            } else {
                i += 1;
            }
        } else if c == b'\'' {
            // Char literal or lifetime.
            if b.get(i + 1) == Some(&b'\\') {
                let end = skip_str(b, i, b'\'');
                emit!(Tok::Str, end);
            } else if b.get(i + 2) == Some(&b'\'') {
                emit!(Tok::Str, i + 3);
            } else if src[i + 1..].chars().nth(1) == Some('\'') {
                let w = src[i + 1..].chars().next().map_or(1, char::len_utf8);
                emit!(Tok::Str, i + 2 + w);
            } else {
                let mut j = i + 1;
                while j < b.len() && is_ident(b[j]) {
                    j += 1;
                }
                emit!(Tok::Type, j);
            }
        } else if c.is_ascii_digit() && (i == 0 || !is_ident(b[i - 1])) {
            let mut j = i;
            while j < b.len()
                && (is_ident(b[j])
                    || (b[j] == b'.' && b.get(j + 1).is_some_and(u8::is_ascii_digit)))
            {
                j += 1;
            }
            emit!(Tok::Num, j);
        } else if is_ident_start(c) && (i == 0 || !is_ident(b[i - 1])) {
            let mut j = i;
            while j < b.len() && is_ident(b[j]) {
                j += 1;
            }
            let word = &src[i..j];
            let next = b.get(j).copied();
            if next == Some(b'!') && b.get(j + 1) != Some(&b'=') {
                emit!(Tok::Macro, j + 1);
            } else if in_tag && tag_braces == 0 {
                // Attribute names, including `on:click` and `class:active`.
                let mut k = j;
                while k < b.len()
                    && (b[k] == b':' || b[k] == b'-')
                    && b.get(k + 1).is_some_and(|x| is_ident(*x))
                {
                    k += 1;
                    while k < b.len() && is_ident(b[k]) {
                        k += 1;
                    }
                }
                emit!(Tok::Attr, k);
            } else if RUST_KW.contains(&word) {
                emit!(Tok::Kw, j);
            } else if word.as_bytes()[0].is_ascii_uppercase() {
                emit!(Tok::Type, j);
            } else if next == Some(b'(') {
                emit!(Tok::Func, j);
            } else {
                i = j;
            }
        } else if c == b'<' && !in_tag {
            let prev = if i == 0 { b'\n' } else { b[i - 1] };
            let close = b.get(i + 1) == Some(&b'/');
            let name_at = i + 1 + usize::from(close);
            let starts_name = b.get(name_at).is_some_and(|x| x.is_ascii_alphabetic());
            let tag_context = prev.is_ascii_whitespace()
                || matches!(prev, b'{' | b'(' | b'>' | b'}' | b',' | b'"');
            if starts_name && tag_context {
                let mut j = name_at;
                while j < b.len() && (is_ident(b[j]) || b[j] == b':' || b[j] == b'-') {
                    j += 1;
                }
                emit!(Tok::Tag, j);
                in_tag = true;
                tag_braces = 0;
            } else {
                i += 1;
            }
        } else if in_tag && c == b'{' {
            tag_braces += 1;
            i += 1;
        } else if in_tag && c == b'}' {
            tag_braces -= 1;
            i += 1;
        } else if in_tag
            && tag_braces == 0
            && (c == b'>' || (c == b'/' && b.get(i + 1) == Some(&b'>')))
        {
            let end = if c == b'/' { i + 2 } else { i + 1 };
            emit!(Tok::Tag, end);
            in_tag = false;
        } else {
            i += src[i..].chars().next().map_or(1, char::len_utf8);
        }
    }
    out.push(Tok::Plain, plain, b.len());
}

fn shell(src: &str, out: &mut Out) {
    let mut line_start = 0;
    for line in src.split_inclusive('\n') {
        let b = line.as_bytes();
        let base = line_start;
        let mut i = 0;
        let mut plain = 0;
        let mut expect_cmd = true;
        macro_rules! emit {
            ($tok:expr, $to:expr) => {{
                out.push(Tok::Plain, base + plain, base + i);
                out.push($tok, base + i, base + $to);
                i = $to;
                plain = i;
            }};
        }
        while i < b.len() {
            let c = b[i];
            let at_word = i == 0 || b[i - 1].is_ascii_whitespace();
            if c == b'#' && at_word {
                let end = line.trim_end_matches(['\n', '\r']).len();
                emit!(Tok::Comment, end.max(i + 1));
            } else if c == b'"' || c == b'\'' {
                let end = skip_str(b, i, c);
                emit!(Tok::Str, end);
            } else if c == b'-' && at_word {
                let mut j = i;
                while j < b.len() && !b[j].is_ascii_whitespace() {
                    j += 1;
                }
                emit!(Tok::Attr, j);
            } else if c.is_ascii_whitespace() {
                i += 1;
            } else if matches!(c, b'|' | b'&' | b';') {
                expect_cmd = true;
                i += 1;
            } else if expect_cmd {
                let mut j = i;
                while j < b.len() && !b[j].is_ascii_whitespace() {
                    j += 1;
                }
                emit!(Tok::Func, j);
                expect_cmd = false;
            } else {
                i += line[i..].chars().next().map_or(1, char::len_utf8);
            }
        }
        out.push(Tok::Plain, base + plain, base + b.len());
        line_start += line.len();
    }
}

fn toml(src: &str, out: &mut Out) {
    let mut line_start = 0;
    for line in src.split_inclusive('\n') {
        let b = line.as_bytes();
        let base = line_start;
        let mut i = 0;
        let mut plain = 0;
        let mut seen_eq = false;
        macro_rules! emit {
            ($tok:expr, $to:expr) => {{
                out.push(Tok::Plain, base + plain, base + i);
                out.push($tok, base + i, base + $to);
                i = $to;
                plain = i;
            }};
        }
        let trimmed = line.trim_start();
        if trimmed.starts_with('[') {
            let lead = line.len() - trimmed.len();
            i = lead;
            let end = line.trim_end_matches(['\n', '\r']).len();
            emit!(Tok::Type, end);
        }
        while i < b.len() {
            let c = b[i];
            if c == b'#' {
                let end = line.trim_end_matches(['\n', '\r']).len();
                emit!(Tok::Comment, end.max(i + 1));
            } else if c == b'"' || c == b'\'' {
                let end = skip_str(b, i, c);
                emit!(Tok::Str, end);
            } else if c == b'=' {
                seen_eq = true;
                i += 1;
            } else if !seen_eq && (is_ident_start(c) || c == b'-') {
                let mut j = i;
                while j < b.len() && (is_ident(b[j]) || b[j] == b'-' || b[j] == b'.') {
                    j += 1;
                }
                emit!(Tok::Attr, j);
            } else if is_ident_start(c) || c == b'{' || c == b',' {
                // Keys of inline tables: `{ version = "0.3" }`.
                if c == b'{' || c == b',' {
                    seen_eq = false;
                    i += 1;
                } else {
                    let mut j = i;
                    while j < b.len() && is_ident(b[j]) {
                        j += 1;
                    }
                    let word = &line[i..j];
                    if word == "true" || word == "false" {
                        emit!(Tok::Num, j);
                    } else {
                        i = j;
                    }
                }
            } else if c.is_ascii_digit() {
                let mut j = i;
                while j < b.len() && (b[j].is_ascii_digit() || b[j] == b'.') {
                    j += 1;
                }
                emit!(Tok::Num, j);
            } else {
                i += line[i..].chars().next().map_or(1, char::len_utf8);
            }
        }
        out.push(Tok::Plain, base + plain, base + b.len());
        line_start += line.len();
    }
}

fn html(src: &str, out: &mut Out) {
    let b = src.as_bytes();
    let mut i = 0;
    let mut plain = 0;
    let mut in_tag = false;
    macro_rules! emit {
        ($tok:expr, $to:expr) => {{
            out.push(Tok::Plain, plain, i);
            out.push($tok, i, $to);
            i = $to;
            plain = i;
        }};
    }
    while i < b.len() {
        let c = b[i];
        if src[i..].starts_with("<!--") {
            let end = src[i..].find("-->").map_or(b.len(), |n| i + n + 3);
            emit!(Tok::Comment, end);
        } else if c == b'<'
            && b.get(i + 1)
                .is_some_and(|x| x.is_ascii_alphabetic() || *x == b'/' || *x == b'!')
        {
            let mut j = i + 1;
            while j < b.len() && !b[j].is_ascii_whitespace() && b[j] != b'>' {
                j += 1;
            }
            emit!(Tok::Tag, j);
            in_tag = true;
        } else if in_tag && (c == b'>' || (c == b'/' && b.get(i + 1) == Some(&b'>'))) {
            let end = if c == b'/' { i + 2 } else { i + 1 };
            emit!(Tok::Tag, end);
            in_tag = false;
        } else if in_tag && (c == b'"' || c == b'\'') {
            let end = skip_str(b, i, c);
            emit!(Tok::Str, end);
        } else if in_tag && is_ident_start(c) {
            let mut j = i;
            while j < b.len() && (is_ident(b[j]) || b[j] == b'-' || b[j] == b':') {
                j += 1;
            }
            emit!(Tok::Attr, j);
        } else {
            i += src[i..].chars().next().map_or(1, char::len_utf8);
        }
    }
    out.push(Tok::Plain, plain, b.len());
}

/// `<code class="hl">` with one `<span>` per highlighted token.
pub fn code_view(lang: &str, code: &str) -> View {
    let mut c = el("code").class("hl");
    for (tok, text) in tokenize(lang, code) {
        c = match tok.class() {
            None => c.child(text.to_string()),
            Some(cls) => c.child(el("span").class(cls).child(text.to_string()).build()),
        };
    }
    c.build()
}

/// A code block: `<pre>` with highlighted code and a copy button.
pub fn code_block(lang: &str, code: &str, copy_label: &str) -> View {
    el("div")
        .class("code")
        .attr("data-lang", lang.to_string())
        .child(el("pre").child(code_view(lang, code)).build())
        .child(
            el("button")
                .attr("type", "button")
                .class("copy")
                .attr("data-copy", "")
                .child(copy_label.to_string())
                .build(),
        )
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(lang: &str, code: &str) -> Vec<(Tok, String)> {
        tokenize(lang, code)
            .into_iter()
            .filter(|(t, _)| *t != Tok::Plain)
            .map(|(t, s)| (t, s.to_string()))
            .collect()
    }

    #[test]
    fn tokens_cover_the_whole_input() {
        for (lang, code) in [
            (
                "rust",
                "let x = r#\"a\"# + 'b' + \"c\\\"\"; // é\nfn f<'a>() {}",
            ),
            ("sh", "cargo run --release # build\necho 'hi' | grep h"),
            (
                "toml",
                "[dependencies]\nlumivy = { git = \"x\", default = true }",
            ),
            ("html", "<a href=\"/\">x</a><!-- c -->"),
            ("text", "plain"),
        ] {
            let joined: String = tokenize(lang, code).iter().map(|(_, s)| *s).collect();
            assert_eq!(joined, code, "{lang}");
        }
    }

    #[test]
    fn rust_view_markup() {
        let k = kinds(
            "rust",
            r#"view! { <button class:on={x} on:click={move || n.set(1)}>"Go"</button> }"#,
        );
        assert!(k.contains(&(Tok::Macro, "view!".into())));
        assert!(k.contains(&(Tok::Tag, "<button".into())));
        assert!(k.contains(&(Tok::Attr, "class:on".into())));
        assert!(k.contains(&(Tok::Attr, "on:click".into())));
        assert!(k.contains(&(Tok::Kw, "move".into())));
        assert!(k.contains(&(Tok::Func, "set".into())));
        assert!(k.contains(&(Tok::Str, "\"Go\"".into())));
        assert!(k.contains(&(Tok::Tag, "</button>".into())), "{k:?}");
    }

    #[test]
    fn generics_and_comparisons_are_not_tags() {
        let k = kinds("rust", "let v: Vec<u8> = a < b; fn f<T>() {}");
        assert!(!k.iter().any(|(t, _)| *t == Tok::Tag), "{k:?}");
        assert!(k.contains(&(Tok::Type, "Vec".into())));
    }

    #[test]
    fn lifetimes_and_chars() {
        let k = kinds("rust", "fn f<'a>(x: &'a str) -> char { 'x' }");
        assert!(k.contains(&(Tok::Type, "'a".into())));
        assert!(k.contains(&(Tok::Str, "'x'".into())));
    }

    #[test]
    fn shell_and_toml() {
        let k = kinds("sh", "cargo test --workspace # all\nlumivy dev");
        assert!(k.contains(&(Tok::Func, "cargo".into())));
        assert!(k.contains(&(Tok::Attr, "--workspace".into())));
        assert!(k.contains(&(Tok::Comment, "# all".into())));
        assert!(k.contains(&(Tok::Func, "lumivy".into())));
        let k = kinds("toml", "[dependencies]\nlumivy = { git = \"x\" }");
        assert!(k.contains(&(Tok::Type, "[dependencies]".into())));
        assert!(k.contains(&(Tok::Attr, "lumivy".into())));
        assert!(k.contains(&(Tok::Attr, "git".into())));
        assert!(k.contains(&(Tok::Str, "\"x\"".into())));
    }
}
