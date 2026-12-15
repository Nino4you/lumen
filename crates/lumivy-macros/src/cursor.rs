use proc_macro::{Delimiter, Group, Ident, Literal, Punct, Spacing, Span, TokenStream, TokenTree};

pub(crate) struct Cursor {
    tokens: Vec<TokenTree>,
    pos: usize,
}

impl Cursor {
    pub(crate) fn new(ts: TokenStream) -> Self {
        Self {
            tokens: ts.into_iter().collect(),
            pos: 0,
        }
    }

    pub(crate) fn peek(&self) -> Option<&TokenTree> {
        self.tokens.get(self.pos)
    }

    pub(crate) fn peek_at(&self, offset: usize) -> Option<&TokenTree> {
        self.tokens.get(self.pos + offset)
    }

    pub(crate) fn next(&mut self) -> Option<TokenTree> {
        let tok = self.tokens.get(self.pos).cloned();
        if tok.is_some() {
            self.pos += 1;
        }
        tok
    }

    pub(crate) fn is_eof(&self) -> bool {
        self.pos >= self.tokens.len()
    }

    pub(crate) fn peek_punct(&self, ch: char) -> bool {
        matches!(self.peek(), Some(TokenTree::Punct(p)) if p.as_char() == ch)
    }

    pub(crate) fn peek_punct_at(&self, offset: usize, ch: char) -> bool {
        matches!(self.peek_at(offset), Some(TokenTree::Punct(p)) if p.as_char() == ch)
    }

    pub(crate) fn last_span(&self) -> Span {
        self.tokens
            .last()
            .map_or_else(Span::call_site, |t| t.span())
    }

    pub(crate) fn cur_span(&self) -> Span {
        self.peek().map_or_else(|| self.last_span(), |t| t.span())
    }
}

pub(crate) fn punct(ch: char, spacing: Spacing, span: Span) -> TokenTree {
    let mut p = Punct::new(ch, spacing);
    p.set_span(span);
    TokenTree::Punct(p)
}

pub(crate) fn compile_error(span: Span, msg: &str) -> TokenStream {
    let mut lit = Literal::string(msg);
    lit.set_span(span);
    let inner = TokenStream::from(TokenTree::Literal(lit));
    let mut grp = Group::new(Delimiter::Parenthesis, inner);
    grp.set_span(span);
    // Every token (including the `::` and `!` punctuation) carries the target
    // span: rustc anchors `compile_error!` at the macro invocation, so tokens
    // left at call-site would underline the whole `view! { ... }`.
    vec![
        punct(':', Spacing::Joint, span),
        punct(':', Spacing::Alone, span),
        TokenTree::Ident(Ident::new("core", span)),
        punct(':', Spacing::Joint, span),
        punct(':', Spacing::Alone, span),
        TokenTree::Ident(Ident::new("compile_error", span)),
        punct('!', Spacing::Alone, span),
        TokenTree::Group(grp),
    ]
    .into_iter()
    .collect()
}

pub(crate) const BAD_NUMERIC_MSG: &str = "numeric attribute literals must be plain decimal \
    (e.g. `0`, `1.5`); use \"...\" or {expr} for other forms";

/// Classification of a literal token in attribute-value position.
enum NumericLit {
    /// Plain unsuffixed decimal integer/float (`0`, `1.5`, `1e-3`), as text
    /// with `_` separators removed.
    Plain(String),
    /// Numeric-looking but not plain decimal: a type suffix (`1u8`, `1.5f32`)
    /// or a non-decimal prefix (`0x10`, `0o17`, `0b101`).
    NonDecimal,
    /// Not a numeric literal at all.
    NotNumeric,
}

fn classify_numeric(lit: &Literal) -> NumericLit {
    let s = lit.to_string();
    let bytes = s.as_bytes();
    if !matches!(bytes.first(), Some(b) if b.is_ascii_digit()) {
        return NumericLit::NotNumeric;
    }
    if s.len() > 2
        && bytes[0] == b'0'
        && matches!(bytes[1], b'x' | b'X' | b'o' | b'O' | b'b' | b'B')
    {
        return NumericLit::NonDecimal;
    }
    let mut end = 0;
    let chars: Vec<char> = s.chars().collect();
    while end < chars.len()
        && (chars[end].is_ascii_digit() || chars[end] == '.' || chars[end] == '_')
    {
        end += 1;
    }
    // Optional exponent, e.g. `1e-3`.
    if end < chars.len() && (chars[end] == 'e' || chars[end] == 'E') {
        let mut exp_end = end + 1;
        if exp_end < chars.len() && (chars[exp_end] == '+' || chars[exp_end] == '-') {
            exp_end += 1;
        }
        let digits_start = exp_end;
        while exp_end < chars.len() && chars[exp_end].is_ascii_digit() {
            exp_end += 1;
        }
        if exp_end > digits_start {
            end = exp_end;
        }
    }
    if end != chars.len() {
        // Leftover characters: a type suffix (`u8`, `f32`, …).
        return NumericLit::NonDecimal;
    }
    NumericLit::Plain(chars[..end].iter().filter(|ch| **ch != '_').collect())
}

/// Text of a plain decimal numeric literal, or `None` for anything else.
pub(crate) fn numeric_literal_text(lit: &Literal) -> Option<String> {
    match classify_numeric(lit) {
        NumericLit::Plain(text) => Some(text),
        _ => None,
    }
}

pub(crate) fn is_nondecimal_numeric(lit: &Literal) -> bool {
    matches!(classify_numeric(lit), NumericLit::NonDecimal)
}

pub(crate) fn string_literal_with_span(text: &str, span: Span) -> Literal {
    let mut lit = Literal::string(text);
    lit.set_span(span);
    lit
}

pub(crate) fn is_string_literal(lit: &Literal) -> bool {
    let s = lit.to_string();
    s.starts_with('"') || s.starts_with("r\"") || s.starts_with("r#")
}

/// Unquoted value of a string-literal token's text, for the `bind:checked`
/// `type` comparison. Handles plain (`"..."`, also `b"..."`/`c"..."`) and
/// raw (`r"..."`, `r#"..."#`, ...) literals. Escape sequences in plain
/// literals are decoded for the common ASCII escapes (`\"`, `\\`, `\'`,
/// `\n`, `\r`, `\t`, `\0`, `\xHH`, `\u{...}`); anything more exotic is kept
/// verbatim, so it simply will not match `"checkbox"`.
pub(crate) fn literal_string_value(text: &str) -> String {
    let text = text
        .strip_prefix('b')
        .or_else(|| text.strip_prefix('c'))
        .unwrap_or(text);
    if let Some(rest) = text.strip_prefix('r') {
        let hashes = rest.bytes().take_while(|b| *b == b'#').count();
        if let Some(content) = rest[hashes..].strip_prefix('"') {
            let suffix = format!("\"{}", "#".repeat(hashes));
            return content.strip_suffix(&suffix).unwrap_or(content).to_string();
        }
        return text.to_string();
    }
    let Some(content) = text.strip_prefix('"').and_then(|c| c.strip_suffix('"')) else {
        return text.to_string();
    };
    let mut out = String::with_capacity(content.len());
    let mut chars = content.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('0') => out.push('\0'),
            Some(c @ ('\\' | '"' | '\'')) => out.push(c),
            Some('x') => {
                let hex: String = chars.by_ref().take(2).collect();
                match u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                    Some(c) => out.push(c),
                    None => {
                        out.push_str("\\x");
                        out.push_str(&hex);
                    }
                }
            }
            Some('u') if chars.peek() == Some(&'{') => {
                let _ = chars.next();
                let hex: String = chars.by_ref().take_while(|c| *c != '}').collect();
                match u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                    Some(c) => out.push(c),
                    None => {
                        out.push_str("\\u{");
                        out.push_str(&hex);
                        out.push('}');
                    }
                }
            }
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// Exact decoded value of a Rust `&'static str` literal (plain or raw);
/// returns `None` if the token is not a plain/raw UTF-8 string literal or
/// contains an unrecognized escape.
pub(crate) fn literal_string_exact(lit: &Literal) -> Option<String> {
    let text = lit.to_string();
    if text.starts_with('b') || text.starts_with('c') {
        return None;
    }
    if let Some(rest) = text.strip_prefix('r') {
        let hashes = rest.bytes().take_while(|b| *b == b'#').count();
        let content = rest[hashes..].strip_prefix('"')?;
        let suffix = format!("\"{}", "#".repeat(hashes));
        return content.strip_suffix(&suffix).map(str::to_string);
    }
    let content = text.strip_prefix('"')?.strip_suffix('"')?;
    let mut out = String::with_capacity(content.len());
    let mut chars = content.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next()? {
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            '0' => out.push('\0'),
            c @ ('\\' | '"' | '\'') => out.push(c),
            '\n' => {
                while matches!(chars.peek(), Some(' ' | '\t' | '\n' | '\r')) {
                    let _ = chars.next();
                }
            }
            '\r' if chars.peek() == Some(&'\n') => {
                let _ = chars.next();
                while matches!(chars.peek(), Some(' ' | '\t' | '\n' | '\r')) {
                    let _ = chars.next();
                }
            }
            'x' => {
                let hex: String = chars.by_ref().take(2).collect();
                if hex.len() != 2 {
                    return None;
                }
                let code = u32::from_str_radix(&hex, 16).ok()?;
                if code > 0x7F {
                    return None;
                }
                out.push(char::from_u32(code)?);
            }
            'u' if chars.peek() == Some(&'{') => {
                let _ = chars.next();
                let mut hex = String::new();
                loop {
                    match chars.next()? {
                        '}' => break,
                        '_' => {}
                        c => hex.push(c),
                    }
                }
                let code = u32::from_str_radix(&hex, 16).ok()?;
                out.push(char::from_u32(code)?);
            }
            _ => return None,
        }
    }
    Some(out)
}
