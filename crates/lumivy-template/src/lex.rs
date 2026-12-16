//! Rust source text to [`tok`] tokens, the way `proc_macro` would see them,
//! for running the `view!` front end outside the compiler.
//!
//! Spans are byte offsets into the source (see [`offset`]). Comments,
//! including doc comments, are skipped.
//!
//! [`tok`]: crate::tok

use crate::tok::{Delimiter, Group, Ident, Literal, Punct, Spacing, Span, TokenStream, TokenTree};

/// Lexing failed at byte `offset`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LexError {
    pub offset: usize,
    pub message: &'static str,
}

/// Span of the token that starts at byte `offset`.
pub fn span_at(offset: usize) -> Span {
    Span(
        u32::try_from(offset)
            .unwrap_or(u32::MAX - 2)
            .saturating_add(2),
    )
}

/// Byte offset of a span made by this lexer; `None` for call/mixed site.
pub fn offset(span: Span) -> Option<usize> {
    span.0.checked_sub(2).map(|o| o as usize)
}

/// Lexes `src` into token trees.
pub fn lex(src: &str) -> Result<TokenStream, LexError> {
    let mut lx = Lexer {
        s: src.as_bytes(),
        src,
        i: 0,
    };
    let (ts, close) = lx.stream(None)?;
    match close {
        None => Ok(ts),
        Some(at) => Err(LexError {
            offset: at,
            message: "unmatched closing delimiter",
        }),
    }
}

struct Lexer<'a> {
    s: &'a [u8],
    src: &'a str,
    i: usize,
}

const PUNCT: &[u8] = b"=<>!~+-*/%^&|@.,;:#$?";

fn is_ident_start(c: char) -> bool {
    c == '_' || c.is_alphabetic()
}

fn is_ident_continue(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

impl Lexer<'_> {
    fn err<T>(&self, offset: usize, message: &'static str) -> Result<T, LexError> {
        Err(LexError { offset, message })
    }

    fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }

    fn at(&self, j: usize) -> Option<u8> {
        self.s.get(self.i + j).copied()
    }

    fn char_at(&self, i: usize) -> Option<char> {
        self.src.get(i..)?.chars().next()
    }

    /// Reads tokens until `close` (or EOF when `None`). Returns the stream
    /// and, at top level, the offset of a stray closing delimiter.
    fn stream(&mut self, close: Option<u8>) -> Result<(TokenStream, Option<usize>), LexError> {
        let mut out = Vec::new();
        loop {
            self.skip_trivia()?;
            let Some(c) = self.peek() else {
                return match close {
                    None => Ok((out.into_iter().collect(), None)),
                    Some(_) => self.err(self.i, "unclosed delimiter"),
                };
            };
            let start = self.i;
            match c {
                b'(' | b'[' | b'{' => {
                    self.i += 1;
                    let (want, delim) = match c {
                        b'(' => (b')', Delimiter::Parenthesis),
                        b'[' => (b']', Delimiter::Bracket),
                        _ => (b'}', Delimiter::Brace),
                    };
                    let (inner, _) = self.stream(Some(want))?;
                    let mut g = Group::new(delim, inner);
                    g.set_span(span_at(start));
                    out.push(TokenTree::Group(g));
                }
                b')' | b']' | b'}' => {
                    if close == Some(c) {
                        self.i += 1;
                        return Ok((out.into_iter().collect(), None));
                    }
                    if close.is_none() {
                        return Ok((out.into_iter().collect(), Some(start)));
                    }
                    return self.err(start, "mismatched closing delimiter");
                }
                b'"' => out.push(self.string(start, start)?),
                b'\'' => self.quote(start, &mut out)?,
                b'0'..=b'9' => out.push(self.number(start)),
                _ if PUNCT.contains(&c) => {
                    self.i += 1;
                    let joint = self
                        .peek()
                        .is_some_and(|n| PUNCT.contains(&n) || n == b'\'');
                    let mut p = Punct::new(
                        c as char,
                        if joint {
                            Spacing::Joint
                        } else {
                            Spacing::Alone
                        },
                    );
                    p.set_span(span_at(start));
                    out.push(TokenTree::Punct(p));
                }
                _ => {
                    if let Some(tt) = self.prefixed_literal(start)? {
                        out.push(tt);
                        continue;
                    }
                    let ch = self.char_at(start).unwrap_or('\0');
                    if !is_ident_start(ch) {
                        return self.err(start, "unexpected character");
                    }
                    if self.src[start..].starts_with("r#") {
                        self.i += 2;
                    }
                    self.ident_tail();
                    out.push(TokenTree::Ident(Ident::new(
                        &self.src[start..self.i],
                        span_at(start),
                    )));
                }
            }
        }
    }

    fn ident_tail(&mut self) {
        while let Some(ch) = self.char_at(self.i) {
            if !is_ident_continue(ch) {
                break;
            }
            self.i += ch.len_utf8();
        }
    }

    fn skip_trivia(&mut self) -> Result<(), LexError> {
        loop {
            match (self.peek(), self.at(1)) {
                (Some(c), _) if c.is_ascii_whitespace() => self.i += 1,
                (Some(b'/'), Some(b'/')) => {
                    while self.peek().is_some_and(|c| c != b'\n') {
                        self.i += 1;
                    }
                }
                (Some(b'/'), Some(b'*')) => {
                    let start = self.i;
                    self.i += 2;
                    let mut depth = 1;
                    while depth > 0 {
                        match (self.peek(), self.at(1)) {
                            (None, _) => return self.err(start, "unterminated block comment"),
                            (Some(b'/'), Some(b'*')) => {
                                depth += 1;
                                self.i += 2;
                            }
                            (Some(b'*'), Some(b'/')) => {
                                depth -= 1;
                                self.i += 2;
                            }
                            _ => self.i += 1,
                        }
                    }
                }
                (Some(_), _) => {
                    let ch = self.char_at(self.i).unwrap_or('\0');
                    if ch.is_whitespace() {
                        self.i += ch.len_utf8();
                    } else {
                        return Ok(());
                    }
                }
                (None, _) => return Ok(()),
            }
        }
    }

    fn literal(&self, start: usize) -> TokenTree {
        TokenTree::Literal(Literal::from_source(
            &self.src[start..self.i],
            span_at(start),
        ))
    }

    /// `"..."` starting at `self.i`; the literal text starts at `start`
    /// (earlier for `b"`/`c"`). Takes a suffix.
    fn string(&mut self, start: usize, quote: usize) -> Result<TokenTree, LexError> {
        self.i = quote + 1;
        loop {
            match self.peek() {
                None => return self.err(start, "unterminated string literal"),
                Some(b'\\') => self.i += 2,
                Some(b'"') => {
                    self.i += 1;
                    break;
                }
                Some(_) => self.i += 1,
            }
        }
        self.ident_tail();
        Ok(self.literal(start))
    }

    /// `r"..."`/`r#"..."#` with `self.i` on the `r`.
    fn raw_string(&mut self, start: usize) -> Result<TokenTree, LexError> {
        self.i += 1;
        let hashes = self.s[self.i..].iter().take_while(|&&c| c == b'#').count();
        self.i += hashes;
        if self.peek() != Some(b'"') {
            return self.err(start, "malformed raw string");
        }
        self.i += 1;
        let mut end = Vec::with_capacity(hashes + 1);
        end.push(b'"');
        end.extend(std::iter::repeat(b'#').take(hashes));
        loop {
            if self.i >= self.s.len() {
                return self.err(start, "unterminated raw string");
            }
            if self.s[self.i..].starts_with(&end) {
                self.i += end.len();
                break;
            }
            self.i += 1;
        }
        self.ident_tail();
        Ok(self.literal(start))
    }

    /// `b"`, `br"`, `c"`, `cr"`, `r"`, `r#"`, `b'`.
    fn prefixed_literal(&mut self, start: usize) -> Result<Option<TokenTree>, LexError> {
        let rest = &self.s[start..];
        let raw_after = |n: usize| {
            rest.get(n) == Some(&b'r')
                && rest[n + 1..]
                    .iter()
                    .find(|&&c| c != b'#')
                    .is_some_and(|&c| c == b'"')
        };
        if raw_after(0) {
            return self.raw_string(start).map(Some);
        }
        if matches!(rest.first(), Some(b'b' | b'c')) {
            if rest.get(1) == Some(&b'"') {
                return self.string(start, start + 1).map(Some);
            }
            if raw_after(1) {
                self.i = start + 1;
                return self.raw_string(start).map(Some);
            }
            if rest[0] == b'b' && rest.get(1) == Some(&b'\'') {
                self.i = start + 1;
                return self.char_lit(start).map(Some);
            }
        }
        Ok(None)
    }

    /// `'x'` char literal with `self.i` on the quote.
    fn char_lit(&mut self, start: usize) -> Result<TokenTree, LexError> {
        self.i += 1;
        loop {
            match self.peek() {
                None | Some(b'\n') => return self.err(start, "unterminated char literal"),
                Some(b'\\') => self.i += 2,
                Some(b'\'') => {
                    self.i += 1;
                    break;
                }
                Some(_) => self.i += 1,
            }
        }
        self.ident_tail();
        Ok(self.literal(start))
    }

    /// A char literal, or a lifetime (`'a` becomes `'` joint + ident).
    fn quote(&mut self, start: usize, out: &mut Vec<TokenTree>) -> Result<(), LexError> {
        let next = self.char_at(start + 1);
        let is_lifetime = next.is_some_and(is_ident_start) && {
            let after = start + 1 + next.map_or(1, char::len_utf8);
            self.s.get(after) != Some(&b'\'')
        };
        if !is_lifetime {
            out.push(self.char_lit(start)?);
            return Ok(());
        }
        let mut p = Punct::new('\'', Spacing::Joint);
        p.set_span(span_at(start));
        out.push(TokenTree::Punct(p));
        self.i = start + 1;
        let id_start = self.i;
        self.ident_tail();
        out.push(TokenTree::Ident(Ident::new(
            &self.src[id_start..self.i],
            span_at(id_start),
        )));
        Ok(())
    }

    fn number(&mut self, start: usize) -> TokenTree {
        let radix_prefix =
            self.peek() == Some(b'0') && matches!(self.at(1), Some(b'x' | b'o' | b'b'));
        if radix_prefix {
            self.i += 2;
            while self
                .peek()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_')
            {
                self.i += 1;
            }
            return self.literal(start);
        }
        let digits = |lx: &mut Self| {
            while lx.peek().is_some_and(|c| c.is_ascii_digit() || c == b'_') {
                lx.i += 1;
            }
        };
        digits(self);
        // `1.5`, but not `1..2`, `x.0.1` method calls or `1.foo()`.
        if self.peek() == Some(b'.')
            && self.at(1) != Some(b'.')
            && !self
                .at(1)
                .is_some_and(|c| c == b'_' || c.is_ascii_alphabetic())
        {
            self.i += 1;
            digits(self);
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            let save = self.i;
            self.i += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.i += 1;
            }
            if self.peek().is_some_and(|c| c.is_ascii_digit()) {
                digits(self);
            } else {
                self.i = save;
            }
        }
        // Type suffix such as `u8`, `f32`.
        self.ident_tail();
        self.literal(start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Token texts, groups flattened with their delimiters.
    fn show(src: &str) -> Vec<String> {
        fn walk(ts: TokenStream, out: &mut Vec<String>) {
            for tt in ts {
                match tt {
                    TokenTree::Group(g) => {
                        let (o, c) = match g.delimiter() {
                            Delimiter::Parenthesis => ("(", ")"),
                            Delimiter::Bracket => ("[", "]"),
                            Delimiter::Brace => ("{", "}"),
                            Delimiter::None => ("", ""),
                        };
                        out.push(o.into());
                        walk(g.stream(), out);
                        out.push(c.into());
                    }
                    other => out.push(other.to_string()),
                }
            }
        }
        let mut out = Vec::new();
        walk(lex(src).unwrap(), &mut out);
        out
    }

    #[test]
    fn lexes_like_rustc() {
        assert_eq!(
            show("a::b(1, 2.5e3)"),
            ["a", ":", ":", "b", "(", "1", ",", "2.5e3", ")"]
        );
        assert_eq!(
            show("x.0.1 + 1..2"),
            ["x", ".", "0.1", "+", "1", ".", ".", "2"]
        );
        assert_eq!(
            show("<p class=\"a\\\"b\">r#\"q\"#</p>"),
            [
                "<",
                "p",
                "class",
                "=",
                "\"a\\\"b\"",
                ">",
                "r#\"q\"#",
                "<",
                "/",
                "p",
                ">"
            ]
        );
        assert_eq!(
            show("'a' 'b' b'c' '\\n' &'static str"),
            ["'a'", "'b'", "b'c'", "'\\n'", "&", "'", "static", "str"]
        );
        assert_eq!(show("/* a /* nested */ */ x // tail\n y"), ["x", "y"]);
        assert_eq!(
            show("r#type 0x1F 7u8 br\"z\" c\"w\" 1.0f32"),
            ["r#type", "0x1F", "7u8", "br\"z\"", "c\"w\"", "1.0f32"]
        );
        let ts = lex("a::b").unwrap();
        let spacing: Vec<_> = ts
            .into_iter()
            .filter_map(|t| match t {
                TokenTree::Punct(p) => Some(p.spacing()),
                _ => None,
            })
            .collect();
        assert_eq!(spacing, [Spacing::Joint, Spacing::Alone]);
        assert!(lex("(]").is_err());
        assert!(lex("\"open").is_err());
        assert_eq!(lex("a )").unwrap_err().offset, 2);
    }

    #[test]
    fn spans_are_byte_offsets() {
        let ts = lex("ab  \"x\"").unwrap();
        let spans: Vec<_> = ts.into_iter().map(|t| offset(t.span())).collect();
        assert_eq!(spans, [Some(0), Some(4)]);
        assert_eq!(offset(Span::call_site()), None);
    }

    #[test]
    fn front_end_runs_on_lexed_source() {
        let src = "@crate (::lumivy_view) <div class=\"a\"><p>\"Hi \" {name}</p></div>";
        let out = crate::expand(lex(src).unwrap()).to_string();
        assert!(!out.contains("compile_error"), "{out}");
        assert!(out.contains("lumivy_view"), "{out}");
        let bad = crate::expand(lex("@crate (::lumivy_view) <div><p></div>").unwrap()).to_string();
        assert!(bad.contains("compile_error"), "{bad}");
    }
}
