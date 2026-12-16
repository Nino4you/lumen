//! Token model of the `view!` front end, independent of `proc_macro`.
//!
//! It mirrors the small part of the `proc_macro` API the parser, template
//! compiler and code generator use, so the same code can later run outside a
//! macro expansion (for `lumivy dev` template hot reload). `lib.rs` converts
//! from and to `proc_macro` at the macro boundary.

use std::fmt;
use std::rc::Rc;

/// Opaque source location. `0` is call site, `1` mixed site; other values
/// are assigned by whoever produced the tokens (the macro bridge keeps a
/// table of `proc_macro` spans).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span(pub u32);

impl Span {
    pub fn call_site() -> Self {
        Span(0)
    }

    pub fn mixed_site() -> Self {
        Span(1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delimiter {
    Parenthesis,
    Brace,
    Bracket,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spacing {
    Alone,
    Joint,
}

#[derive(Clone)]
pub struct Group {
    delim: Delimiter,
    stream: TokenStream,
    span: Span,
}

impl Group {
    pub fn new(delim: Delimiter, stream: TokenStream) -> Self {
        Self {
            delim,
            stream,
            span: Span::call_site(),
        }
    }

    pub fn delimiter(&self) -> Delimiter {
        self.delim
    }

    pub fn stream(&self) -> TokenStream {
        self.stream.clone()
    }

    pub fn span(&self) -> Span {
        self.span
    }

    pub fn set_span(&mut self, span: Span) {
        self.span = span;
    }
}

#[derive(Clone)]
pub struct Ident {
    text: Rc<str>,
    span: Span,
}

impl Ident {
    /// `text` may carry an `r#` prefix for raw identifiers.
    pub fn new(text: &str, span: Span) -> Self {
        Self {
            text: Rc::from(text),
            span,
        }
    }

    pub fn span(&self) -> Span {
        self.span
    }
}

#[derive(Clone)]
pub struct Punct {
    ch: char,
    spacing: Spacing,
    span: Span,
}

impl Punct {
    pub fn new(ch: char, spacing: Spacing) -> Self {
        Self {
            ch,
            spacing,
            span: Span::call_site(),
        }
    }

    pub fn as_char(&self) -> char {
        self.ch
    }

    pub fn spacing(&self) -> Spacing {
        self.spacing
    }

    pub fn span(&self) -> Span {
        self.span
    }

    pub fn set_span(&mut self, span: Span) {
        self.span = span;
    }
}

/// How a literal was made; decides how it converts back.
#[derive(Clone)]
pub enum LitRepr {
    /// Source text as written, e.g. `"a\n"`, `r#"x"#`, `1.5`.
    Source(Rc<str>),
    /// Built with [`Literal::string`]: the unescaped value.
    Str(Rc<str>),
    /// Built with [`Literal::u8_unsuffixed`].
    U8(u8),
}

#[derive(Clone)]
pub struct Literal {
    repr: LitRepr,
    span: Span,
}

impl Literal {
    /// A literal as written in source.
    pub fn from_source(text: &str, span: Span) -> Self {
        Self {
            repr: LitRepr::Source(Rc::from(text)),
            span,
        }
    }

    pub fn string(value: &str) -> Self {
        Self {
            repr: LitRepr::Str(Rc::from(value)),
            span: Span::call_site(),
        }
    }

    pub fn u8_unsuffixed(n: u8) -> Self {
        Self {
            repr: LitRepr::U8(n),
            span: Span::call_site(),
        }
    }

    pub fn repr(&self) -> &LitRepr {
        &self.repr
    }

    pub fn span(&self) -> Span {
        self.span
    }

    pub fn set_span(&mut self, span: Span) {
        self.span = span;
    }
}

#[derive(Clone)]
pub enum TokenTree {
    Group(Group),
    Ident(Ident),
    Punct(Punct),
    Literal(Literal),
}

impl TokenTree {
    pub fn span(&self) -> Span {
        match self {
            TokenTree::Group(g) => g.span(),
            TokenTree::Ident(i) => i.span(),
            TokenTree::Punct(p) => p.span(),
            TokenTree::Literal(l) => l.span(),
        }
    }
}

/// Cheap to clone: the tokens are shared until changed.
#[derive(Clone, Default)]
pub struct TokenStream(Rc<Vec<TokenTree>>);

impl TokenStream {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl From<TokenTree> for TokenStream {
    fn from(tt: TokenTree) -> Self {
        TokenStream(Rc::new(vec![tt]))
    }
}

impl FromIterator<TokenTree> for TokenStream {
    fn from_iter<I: IntoIterator<Item = TokenTree>>(iter: I) -> Self {
        TokenStream(Rc::new(iter.into_iter().collect()))
    }
}

impl FromIterator<TokenStream> for TokenStream {
    fn from_iter<I: IntoIterator<Item = TokenStream>>(iter: I) -> Self {
        let mut out = Vec::new();
        for ts in iter {
            out.extend(ts.0.iter().cloned());
        }
        TokenStream(Rc::new(out))
    }
}

impl Extend<TokenTree> for TokenStream {
    fn extend<I: IntoIterator<Item = TokenTree>>(&mut self, iter: I) {
        Rc::make_mut(&mut self.0).extend(iter);
    }
}

impl Extend<TokenStream> for TokenStream {
    fn extend<I: IntoIterator<Item = TokenStream>>(&mut self, iter: I) {
        let v = Rc::make_mut(&mut self.0);
        for ts in iter {
            v.extend(ts.0.iter().cloned());
        }
    }
}

impl IntoIterator for TokenStream {
    type Item = TokenTree;
    type IntoIter = std::vec::IntoIter<TokenTree>;

    fn into_iter(self) -> Self::IntoIter {
        Rc::try_unwrap(self.0)
            .unwrap_or_else(|rc| (*rc).clone())
            .into_iter()
    }
}

impl fmt::Display for Ident {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

impl fmt::Display for Punct {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.ch)
    }
}

impl fmt::Display for Literal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.repr {
            LitRepr::Source(text) => f.write_str(text),
            LitRepr::Str(value) => {
                f.write_str("\"")?;
                for ch in value.chars() {
                    match ch {
                        '"' => f.write_str("\\\"")?,
                        '\\' => f.write_str("\\\\")?,
                        '\n' => f.write_str("\\n")?,
                        '\r' => f.write_str("\\r")?,
                        '\t' => f.write_str("\\t")?,
                        '\0' => f.write_str("\\0")?,
                        c if c.is_control() => write!(f, "\\u{{{:x}}}", c as u32)?,
                        c => write!(f, "{c}")?,
                    }
                }
                f.write_str("\"")
            }
            LitRepr::U8(n) => write!(f, "{n}"),
        }
    }
}

impl fmt::Display for Group {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (open, close) = match self.delim {
            Delimiter::Parenthesis => ("(", ")"),
            Delimiter::Brace => ("{ ", " }"),
            Delimiter::Bracket => ("[", "]"),
            Delimiter::None => ("", ""),
        };
        write!(f, "{open}{}{close}", self.stream)
    }
}

impl fmt::Display for TokenTree {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TokenTree::Group(g) => g.fmt(f),
            TokenTree::Ident(i) => i.fmt(f),
            TokenTree::Punct(p) => p.fmt(f),
            TokenTree::Literal(l) => l.fmt(f),
        }
    }
}

impl fmt::Debug for TokenStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "TokenStream({self})")
    }
}

impl fmt::Display for TokenStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut joint = false;
        for (i, tt) in self.0.iter().enumerate() {
            if i > 0 && !joint {
                f.write_str(" ")?;
            }
            tt.fmt(f)?;
            joint = matches!(tt, TokenTree::Punct(p) if p.spacing() == Spacing::Joint);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn string_literals_print_as_rust_source() {
        assert_eq!(Literal::string("a\"b\\\n").to_string(), r#""a\"b\\\n""#);
        assert_eq!(Literal::u8_unsuffixed(7).to_string(), "7");
        let ts: TokenStream = [
            TokenTree::Punct(Punct::new(':', Spacing::Joint)),
            TokenTree::Punct(Punct::new(':', Spacing::Alone)),
            TokenTree::Ident(Ident::new("a", Span::call_site())),
        ]
        .into_iter()
        .collect();
        assert_eq!(ts.to_string(), ":: a");
    }
}
