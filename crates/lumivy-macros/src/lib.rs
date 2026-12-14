//! Zero-dependency declarative `view!` macro implementation for Lumivy.
//! Expands directly to `lumivy_view::View` data structures with zero
//! builder shuffling and zero external macro crates (`syn`/`quote`).

extern crate proc_macro;

use proc_macro::{Delimiter, Group, Ident, Literal, Punct, Spacing, Span, TokenStream, TokenTree};

struct Cursor {
    tokens: Vec<TokenTree>,
    pos: usize,
}

impl Cursor {
    fn new(ts: TokenStream) -> Self {
        Self {
            tokens: ts.into_iter().collect(),
            pos: 0,
        }
    }

    fn peek(&self) -> Option<&TokenTree> {
        self.tokens.get(self.pos)
    }

    fn peek_at(&self, offset: usize) -> Option<&TokenTree> {
        self.tokens.get(self.pos + offset)
    }

    fn next(&mut self) -> Option<TokenTree> {
        let tok = self.tokens.get(self.pos).cloned();
        if tok.is_some() {
            self.pos += 1;
        }
        tok
    }

    fn is_eof(&self) -> bool {
        self.pos >= self.tokens.len()
    }

    fn peek_punct(&self, ch: char) -> bool {
        matches!(self.peek(), Some(TokenTree::Punct(p)) if p.as_char() == ch)
    }

    fn peek_punct_at(&self, offset: usize, ch: char) -> bool {
        matches!(self.peek_at(offset), Some(TokenTree::Punct(p)) if p.as_char() == ch)
    }

    fn last_span(&self) -> Span {
        self.tokens
            .last()
            .map_or_else(Span::call_site, |t| t.span())
    }

    fn cur_span(&self) -> Span {
        self.peek().map_or_else(|| self.last_span(), |t| t.span())
    }
}

fn punct(ch: char, spacing: Spacing, span: Span) -> TokenTree {
    let mut p = Punct::new(ch, spacing);
    p.set_span(span);
    TokenTree::Punct(p)
}

fn compile_error(span: Span, msg: &str) -> TokenStream {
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

const BAD_NUMERIC_MSG: &str = "numeric attribute literals must be plain decimal \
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
fn numeric_literal_text(lit: &Literal) -> Option<String> {
    match classify_numeric(lit) {
        NumericLit::Plain(text) => Some(text),
        _ => None,
    }
}

fn is_nondecimal_numeric(lit: &Literal) -> bool {
    matches!(classify_numeric(lit), NumericLit::NonDecimal)
}

fn string_literal_with_span(text: &str, span: Span) -> Literal {
    let mut lit = Literal::string(text);
    lit.set_span(span);
    lit
}

fn parse_krate_prefix(c: &mut Cursor) -> Result<Vec<TokenTree>, TokenStream> {
    if !c.peek_punct('@') {
        return Err(compile_error(
            c.cur_span(),
            "internal view! error: expected @crate",
        ));
    }
    c.next();
    match c.next() {
        Some(TokenTree::Ident(id)) if id.to_string() == "crate" => {}
        other => {
            let span = other.map_or_else(Span::call_site, |t| t.span());
            return Err(compile_error(span, "internal view! error: expected crate"));
        }
    }
    match c.next() {
        Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis => {
            Ok(g.stream().into_iter().collect())
        }
        other => {
            let span = other.map_or_else(Span::call_site, |t| t.span());
            Err(compile_error(
                span,
                "internal view! error: expected (@crate path)",
            ))
        }
    }
}

/// Parse an identifier or hyphenated name like `my-tag`, `aria-label`, `type`, `for`.
fn parse_name(c: &mut Cursor) -> Result<(String, Span), TokenStream> {
    let first = match c.next() {
        Some(TokenTree::Ident(id)) => id,
        other => {
            let span = other.map_or_else(|| c.last_span(), |t| t.span());
            return Err(compile_error(span, "expected tag or attribute name"));
        }
    };
    let span = first.span();
    let mut name = first.to_string();
    // Handle `r#type` style raw idents cleanly.
    if let Some(stripped) = name.strip_prefix("r#") {
        name = stripped.to_string();
    }
    while c.peek_punct('-') && matches!(c.peek_at(1), Some(TokenTree::Ident(_))) {
        c.next(); // '-'
        if let Some(TokenTree::Ident(part)) = c.next() {
            name.push('-');
            let s = part.to_string();
            name.push_str(s.strip_prefix("r#").unwrap_or(&s));
        }
    }
    Ok((name, span))
}

// DOM events `on:<name>` accepts besides the typed ones (`click`, `input`,
// ...). Names containing `-` pass as custom events; anything else stays a
// compile error so a typo like `on:clik` is caught.
fn is_dom_event(name: &str) -> bool {
    matches!(
        name,
        "dblclick"
            | "auxclick"
            | "contextmenu"
            | "mousedown"
            | "mouseup"
            | "mousemove"
            | "mouseenter"
            | "mouseleave"
            | "mouseover"
            | "mouseout"
            | "pointerdown"
            | "pointerup"
            | "pointermove"
            | "pointerenter"
            | "pointerleave"
            | "pointerover"
            | "pointerout"
            | "pointercancel"
            | "gotpointercapture"
            | "lostpointercapture"
            | "wheel"
            | "scroll"
            | "scrollend"
            | "keyup"
            | "keypress"
            | "beforeinput"
            | "focusin"
            | "focusout"
            | "select"
            | "invalid"
            | "reset"
            | "drag"
            | "dragstart"
            | "dragend"
            | "dragenter"
            | "dragleave"
            | "dragover"
            | "drop"
            | "touchstart"
            | "touchend"
            | "touchmove"
            | "touchcancel"
            | "copy"
            | "cut"
            | "paste"
            | "compositionstart"
            | "compositionupdate"
            | "compositionend"
            | "load"
            | "error"
            | "abort"
            | "play"
            | "pause"
            | "playing"
            | "ended"
            | "seeking"
            | "seeked"
            | "timeupdate"
            | "durationchange"
            | "volumechange"
            | "ratechange"
            | "loadedmetadata"
            | "loadeddata"
            | "canplay"
            | "waiting"
            | "progress"
            | "animationstart"
            | "animationend"
            | "animationiteration"
            | "animationcancel"
            | "transitionrun"
            | "transitionstart"
            | "transitionend"
            | "transitioncancel"
            | "toggle"
            | "beforetoggle"
            | "close"
            | "cancel"
    )
}

// Common spelling mistakes should point at the replacement on the first try.
// Keep edit distance work on the error path.
fn event_suggestion(name: &str) -> String {
    const COMMON: &[&str] = &[
        "click",
        "input",
        "submit",
        "change",
        "keydown",
        "blur",
        "focus",
        "mount",
        "keyup",
        "dblclick",
        "dragstart",
        "dragover",
        "drop",
        "contextmenu",
        "pointerdown",
        "pointerup",
        "mouseenter",
        "mouseleave",
    ];
    let name = name.to_ascii_lowercase();
    let mut candidates = COMMON.iter().filter(|candidate| {
        let a = name.as_bytes();
        let b = candidate.as_bytes();
        if a.len().abs_diff(b.len()) > 1 {
            return false;
        }
        let i = a.iter().zip(b).take_while(|(x, y)| x == y).count();
        let (a, b) = (&a[i..], &b[i..]);
        match a.len().cmp(&b.len()) {
            std::cmp::Ordering::Less => a == &b[1..],
            std::cmp::Ordering::Greater => &a[1..] == b,
            std::cmp::Ordering::Equal => {
                a.is_empty()
                    || a[1..] == b[1..]
                    || (a.len() >= 2 && a[0] == b[1] && a[1] == b[0] && a[2..] == b[2..])
            }
        }
    });
    match (candidates.next(), candidates.next()) {
        (Some(ev), None) => format!("; did you mean `on:{ev}`?"),
        _ => String::new(),
    }
}

// Check only explicit closures. Leave function paths, macros and arbitrary
// expressions to rustc.
fn check_handler(name: &str, expr: &TokenStream) -> Result<(), TokenStream> {
    let mut tokens = expr.clone().into_iter().peekable();
    if matches!(tokens.peek(), Some(TokenTree::Ident(id)) if id.to_string() == "move") {
        tokens.next();
    }
    let Some(TokenTree::Punct(pipe)) = tokens.next() else {
        return Ok(());
    };
    if pipe.as_char() != '|' {
        return Ok(());
    }
    let empty = matches!(tokens.next(), Some(TokenTree::Punct(p)) if p.as_char() == '|');
    let needs_arg = !matches!(name, "mount" | "click" | "submit" | "blur" | "focus");
    if empty != needs_arg {
        return Ok(());
    }
    let (arity, example) = match name {
        "mount" | "click" | "submit" | "blur" | "focus" => ("0 arguments", "move || { ... }"),
        "input" | "change" => ("1 argument (String)", "move |value| { ... }"),
        "keydown" => ("1 argument (String)", "move |key| { ... }"),
        _ => ("1 argument (&Event)", "move |ev| { ... }"),
    };
    Err(compile_error(
        pipe.span(),
        &format!("`on:{name}` closure is expected to take {arity}. Use `on:{name}={{{example}}}`"),
    ))
}

// Same list as lumivy_view::is_void_tag.
fn is_void_tag(tag: &str) -> bool {
    matches!(
        tag,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "source"
            | "track"
            | "wbr"
    )
}

fn check_seen(
    seen: &mut Vec<String>,
    key: String,
    span: Span,
    msg: String,
) -> Result<(), TokenStream> {
    if seen.contains(&key) {
        Err(compile_error(span, &msg))
    } else {
        seen.push(key);
        Ok(())
    }
}

fn is_string_literal(lit: &Literal) -> bool {
    let s = lit.to_string();
    s.starts_with('"') || s.starts_with("r\"") || s.starts_with("r#")
}

/// Unquoted value of a string-literal token's text, for the `bind:checked`
/// `type` comparison. Handles plain (`"..."`, also `b"..."`/`c"..."`) and
/// raw (`r"..."`, `r#"..."#`, ...) literals. Escape sequences in plain
/// literals are decoded for the common ASCII escapes (`\"`, `\\`, `\'`,
/// `\n`, `\r`, `\t`, `\0`, `\xHH`, `\u{...}`); anything more exotic is kept
/// verbatim, so it simply will not match `"checkbox"`.
fn literal_string_value(text: &str) -> String {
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

struct AttrItem {
    name: String,
    value: AttrKind,
}

enum AttrKind {
    StaticLit(Literal),
    StaticEmpty,
    Expr(TokenStream),
    ClassExpr(TokenStream),
    BindValue,
    BindChecked,
}

enum Node {
    Element {
        tag: String,
        attrs: Vec<AttrItem>,
        dyn_classes: Vec<(String, TokenStream)>,
        dyn_styles: Vec<(String, TokenStream)>,
        class_lits: Vec<Literal>,
        node_ref: Option<TokenStream>,
        on_mount: Option<TokenStream>,
        on_click: Option<TokenStream>,
        on_input: Option<TokenStream>,
        on_submit: Option<TokenStream>,
        on_change: Option<TokenStream>,
        on_keydown: Option<TokenStream>,
        on_blur: Option<TokenStream>,
        on_focus: Option<TokenStream>,
        events: Vec<(String, TokenStream)>,
        bind_value: Option<TokenStream>,
        bind_checked: Option<TokenStream>,
        children: Vec<Node>,
    },
    Component {
        path: Vec<Ident>,
        args: Vec<TokenStream>,
        children: Option<Vec<Node>>,
    },
    Fragment(Vec<Node>),
    TextLit(Literal),
    Expr(TokenStream),
}

fn parse_nodes(c: &mut Cursor, until_close: bool) -> Result<Vec<Node>, TokenStream> {
    let mut nodes = Vec::new();
    while !c.is_eof() {
        if c.peek_punct('<') {
            if c.peek_punct_at(1, '/') {
                if until_close {
                    break;
                }
                return Err(compile_error(c.cur_span(), "unexpected closing tag `</`"));
            }
            nodes.push(parse_element_or_fragment(c)?);
        } else if let Some(TokenTree::Group(g)) = c.peek() {
            if g.delimiter() == Delimiter::Brace {
                let inner = g.stream();
                let span = g.span();
                c.next();
                if inner.is_empty() {
                    return Err(compile_error(span, "empty `{}` expression in view!"));
                }
                nodes.push(Node::Expr(inner));
            } else {
                return Err(compile_error(
                    g.span(),
                    "unexpected group in view!; wrap dynamic expressions in `{ ... }`",
                ));
            }
        } else if let Some(TokenTree::Literal(lit)) = c.peek() {
            let lit = lit.clone();
            c.next();
            if !is_string_literal(&lit) {
                return Err(compile_error(
                    lit.span(),
                    "bare non-string literal in view!; wrap expressions in `{ ... }`",
                ));
            }
            nodes.push(Node::TextLit(lit));
        } else {
            let span = c.cur_span();
            return Err(compile_error(
                span,
                "unexpected token in view!; wrap text in `\"...\"` or expressions in `{ ... }`",
            ));
        }
    }
    Ok(nodes)
}

fn parse_element_or_fragment(c: &mut Cursor) -> Result<Node, TokenStream> {
    let open_span = c.cur_span();
    c.next(); // consume '<'

    // Fragment: <> ... </>
    if c.peek_punct('>') {
        c.next(); // '>'
        let children = parse_nodes(c, true)?;
        if !c.peek_punct('<') || !c.peek_punct_at(1, '/') {
            return Err(compile_error(open_span, "unclosed fragment `<>`"));
        }
        c.next(); // '<'
        c.next(); // '/'
        if !c.peek_punct('>') {
            return Err(compile_error(c.cur_span(), "expected `>` to close `</>`"));
        }
        c.next(); // '>'
        return Ok(Node::Fragment(children));
    }

    let first = match c.next() {
        Some(TokenTree::Ident(id)) => id,
        other => {
            let span = other.map_or(open_span, |t| t.span());
            return Err(compile_error(span, "expected tag or component name"));
        }
    };
    let tag_span = first.span();

    // Check for `::`-separated component path vs HTML/custom tag name.
    let mut path_segs: Vec<Ident> = vec![first];
    while c.peek_punct(':')
        && c.peek_punct_at(1, ':')
        && matches!(c.peek_at(2), Some(TokenTree::Ident(_)))
    {
        c.next();
        c.next();
        if let Some(TokenTree::Ident(id)) = c.next() {
            path_segs.push(id);
        }
    }

    let is_component = path_segs.len() > 1
        || path_segs[0]
            .to_string()
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_uppercase());

    if is_component {
        let mut args: Vec<TokenStream> = Vec::new();
        let self_closing = loop {
            if c.is_eof() {
                return Err(compile_error(
                    tag_span,
                    "unclosed component opening tag `<`",
                ));
            }
            if c.peek_punct('/') && c.peek_punct_at(1, '>') {
                c.next();
                c.next();
                break true;
            }
            if c.peek_punct('>') {
                c.next();
                break false;
            }
            let (_prop_name, prop_span) = parse_name(c)?;
            if c.peek_punct('=') {
                c.next();
                // Negative numeric prop: `-1` arrives as punct + literal.
                if c.peek_punct('-')
                    && matches!(c.peek_at(1), Some(TokenTree::Literal(l)) if numeric_literal_text(l).is_some() || is_nondecimal_numeric(l))
                {
                    let minus = c.next().unwrap();
                    let lit = c.next().unwrap();
                    if let TokenTree::Literal(l) = &lit {
                        if is_nondecimal_numeric(l) {
                            return Err(compile_error(l.span(), BAD_NUMERIC_MSG));
                        }
                    }
                    args.push(TokenStream::from_iter([minus, lit]));
                    continue;
                }
                match c.next() {
                    Some(TokenTree::Literal(lit))
                        if is_string_literal(&lit) || numeric_literal_text(&lit).is_some() =>
                    {
                        args.push(TokenStream::from(TokenTree::Literal(lit)));
                    }
                    Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace => {
                        if g.stream().is_empty() {
                            return Err(compile_error(g.span(), "empty `{}` prop expression"));
                        }
                        args.push(g.stream());
                    }
                    Some(TokenTree::Literal(lit)) if is_nondecimal_numeric(&lit) => {
                        return Err(compile_error(lit.span(), BAD_NUMERIC_MSG));
                    }
                    other => {
                        let span = other.map_or(prop_span, |t| t.span());
                        return Err(compile_error(
                            span,
                            "expected `\"string\"`, number, or `{expr}` after `=`",
                        ));
                    }
                }
            } else {
                args.push(TokenStream::from(TokenTree::Ident(Ident::new(
                    "true", prop_span,
                ))));
            }
        };

        let children = if self_closing {
            None
        } else {
            let children = parse_nodes(c, true)?;
            if !c.peek_punct('<') || !c.peek_punct_at(1, '/') {
                return Err(compile_error(tag_span, "unclosed component tag"));
            }
            c.next();
            c.next();
            let mut close_segs = Vec::new();
            match c.next() {
                Some(TokenTree::Ident(id)) => close_segs.push(id),
                other => {
                    let span = other.map_or(tag_span, |t| t.span());
                    return Err(compile_error(span, "expected component closing tag name"));
                }
            }
            while c.peek_punct(':')
                && c.peek_punct_at(1, ':')
                && matches!(c.peek_at(2), Some(TokenTree::Ident(_)))
            {
                c.next();
                c.next();
                if let Some(TokenTree::Ident(id)) = c.next() {
                    close_segs.push(id);
                }
            }
            let close_matches = close_segs.len() == path_segs.len()
                && close_segs
                    .iter()
                    .zip(path_segs.iter())
                    .all(|(a, b)| a.to_string() == b.to_string());
            if !close_matches {
                let err_span = close_segs.last().map_or(tag_span, |id| id.span());
                return Err(compile_error(err_span, "mismatched component closing tag"));
            }
            if !c.peek_punct('>') {
                return Err(compile_error(
                    c.cur_span(),
                    "expected `>` after closing tag",
                ));
            }
            c.next();
            Some(children)
        };

        return Ok(Node::Component {
            path: path_segs,
            args,
            children,
        });
    }

    let first_ident = path_segs.into_iter().next().unwrap();
    let mut tag = first_ident.to_string();
    if let Some(stripped) = tag.strip_prefix("r#") {
        tag = stripped.to_string();
    }
    while c.peek_punct('-') && matches!(c.peek_at(1), Some(TokenTree::Ident(_))) {
        c.next();
        if let Some(TokenTree::Ident(part)) = c.next() {
            tag.push('-');
            let s = part.to_string();
            tag.push_str(s.strip_prefix("r#").unwrap_or(&s));
        }
    }

    let mut attrs: Vec<AttrItem> = Vec::new();
    let mut dyn_classes: Vec<(String, TokenStream)> = Vec::new();
    let mut dyn_styles: Vec<(String, TokenStream)> = Vec::new();
    let mut class_lits: Vec<Literal> = Vec::new();
    let mut node_ref: Option<TokenStream> = None;
    let mut on_mount: Option<TokenStream> = None;
    let mut on_click: Option<TokenStream> = None;
    let mut on_input: Option<TokenStream> = None;
    let mut on_submit: Option<TokenStream> = None;
    let mut on_change: Option<TokenStream> = None;
    let mut on_keydown: Option<TokenStream> = None;
    let mut on_blur: Option<TokenStream> = None;
    let mut on_focus: Option<TokenStream> = None;
    let mut events: Vec<(String, TokenStream)> = Vec::new();
    let mut bind_value: Option<TokenStream> = None;
    let mut bind_checked: Option<TokenStream> = None;
    let mut literal_type: Option<String> = None;
    let mut seen: Vec<String> = Vec::new();
    // A bare `class` is neither a mergeable literal nor the one `{expr}`:
    // it stands alone, so any other `class` value next to it is a duplicate.
    let mut seen_bare_class = false;

    // Parse attributes until '>' or '/>'
    let self_closing = loop {
        if c.is_eof() {
            return Err(compile_error(tag_span, "unclosed opening tag `<`"));
        }
        if c.peek_punct('/') && c.peek_punct_at(1, '>') {
            c.next();
            c.next();
            break true;
        }
        if c.peek_punct('>') {
            c.next();
            break false;
        }

        let (attr_name, attr_span) = parse_name(c)?;
        // Reactive class toggle `class:active={cond}`
        if attr_name == "class" && c.peek_punct(':') {
            c.next(); // ':'
            let (cls_name, cls_span) = parse_name(c)?;
            if !c.peek_punct('=') {
                return Err(compile_error(
                    c.cur_span(),
                    "expected `={cond}` after `class:` name",
                ));
            }
            c.next(); // '='
            let expr = match c.next() {
                Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace => {
                    if g.stream().is_empty() {
                        return Err(compile_error(g.span(), "empty `{}` expression in `class:`"));
                    }
                    g.stream()
                }
                other => {
                    let span = other.map_or(cls_span, |t| t.span());
                    return Err(compile_error(span, "expected `{cond}` after `=`"));
                }
            };
            check_seen(
                &mut seen,
                format!("class:{cls_name}"),
                cls_span,
                format!("duplicate `class:{cls_name}` on `<{tag}>`"),
            )?;
            dyn_classes.push((cls_name, expr));
            continue;
        }

        // Reactive inline style `style:opacity={val}` or `style:color="red"`
        if attr_name == "style" && c.peek_punct(':') {
            c.next(); // ':'
            let (prop_name, prop_span) = parse_name(c)?;
            if !c.peek_punct('=') {
                return Err(compile_error(
                    c.cur_span(),
                    "expected `={val}` after `style:` property",
                ));
            }
            c.next(); // '='
                      // Negative numeric style value: `-1` arrives as punct + literal.
            let expr = if c.peek_punct('-')
                && matches!(c.peek_at(1), Some(TokenTree::Literal(l)) if numeric_literal_text(l).is_some() || is_nondecimal_numeric(l))
            {
                let minus_span = c.next().unwrap().span();
                let lit = match c.next() {
                    Some(TokenTree::Literal(l)) => l,
                    _ => unreachable!(),
                };
                if is_nondecimal_numeric(&lit) {
                    return Err(compile_error(lit.span(), BAD_NUMERIC_MSG));
                }
                let text = format!("-{}", numeric_literal_text(&lit).unwrap());
                TokenStream::from(TokenTree::Literal(string_literal_with_span(
                    &text, minus_span,
                )))
            } else {
                match c.next() {
                    Some(TokenTree::Literal(lit)) if is_string_literal(&lit) => {
                        TokenStream::from(TokenTree::Literal(lit))
                    }
                    Some(TokenTree::Literal(lit)) if numeric_literal_text(&lit).is_some() => {
                        let text = numeric_literal_text(&lit).unwrap();
                        TokenStream::from(TokenTree::Literal(string_literal_with_span(
                            &text,
                            lit.span(),
                        )))
                    }
                    Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace => {
                        if g.stream().is_empty() {
                            return Err(compile_error(
                                g.span(),
                                "empty `{}` expression in `style:`",
                            ));
                        }
                        g.stream()
                    }
                    Some(TokenTree::Literal(lit)) if is_nondecimal_numeric(&lit) => {
                        return Err(compile_error(lit.span(), BAD_NUMERIC_MSG));
                    }
                    other => {
                        let span = other.map_or(prop_span, |t| t.span());
                        return Err(compile_error(
                            span,
                            "expected `\"string\"`, number, or `{expr}` after `=`",
                        ));
                    }
                }
            };
            check_seen(
                &mut seen,
                format!("style:{prop_name}"),
                prop_span,
                format!("duplicate `style:{prop_name}` on `<{tag}>`"),
            )?;
            dyn_styles.push((prop_name, expr));
            continue;
        }

        // Two-way binding `bind:value={sig}` / `bind:checked={sig}`
        if attr_name == "bind" && c.peek_punct(':') {
            c.next(); // ':'
            let (bind_name, bind_span) = parse_name(c)?;
            if !c.peek_punct('=') {
                return Err(compile_error(
                    c.cur_span(),
                    "expected `={signal}` after `bind:` name",
                ));
            }
            c.next(); // '='
            let expr = match c.next() {
                Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace => {
                    if g.stream().is_empty() {
                        return Err(compile_error(g.span(), "empty `{}` expression in `bind:`"));
                    }
                    g.stream()
                }
                other => {
                    let span = other.map_or(bind_span, |t| t.span());
                    return Err(compile_error(span, "expected `{signal}` after `=`"));
                }
            };
            match bind_name.as_str() {
                "value" => {
                    if tag != "input" && tag != "textarea" && tag != "select" {
                        return Err(compile_error(
                            bind_span,
                            &format!(
                                "`bind:value` is only supported on `<input>`, `<textarea>` and `<select>`, not `<{tag}>`"
                            ),
                        ));
                    }
                    check_seen(
                        &mut seen,
                        "value".to_string(),
                        bind_span,
                        format!("duplicate attribute `value` on `<{tag}>`"),
                    )?;
                    bind_value = Some(expr);
                    attrs.push(AttrItem {
                        name: "value".to_string(),
                        value: AttrKind::BindValue,
                    });
                }
                "checked" => {
                    if tag != "input" {
                        return Err(compile_error(
                            bind_span,
                            &format!(
                                "`bind:checked` is only supported on `<input type=\"checkbox\">`, not `<{tag}>`"
                            ),
                        ));
                    }
                    check_seen(
                        &mut seen,
                        "checked".to_string(),
                        bind_span,
                        format!("duplicate attribute `checked` on `<{tag}>`"),
                    )?;
                    bind_checked = Some(expr);
                    attrs.push(AttrItem {
                        name: "checked".to_string(),
                        value: AttrKind::BindChecked,
                    });
                }
                other => {
                    return Err(compile_error(
                        bind_span,
                        &format!(
                            "unknown binding `bind:{other}`; supported bindings are `bind:value` and `bind:checked`"
                        ),
                    ));
                }
            }
            continue;
        }

        // Event handler `on:click={...}`
        if attr_name == "on" && c.peek_punct(':') {
            c.next(); // ':'
            if !matches!(c.peek_at(0), Some(TokenTree::Ident(_))) {
                let span = c.peek_at(0).map_or(attr_span, |t| t.span());
                return Err(compile_error(span, "expected event name after `on:`"));
            }
            let (ev_name, ev_span) = parse_name(c)?;
            if !c.peek_punct('=') {
                return Err(compile_error(
                    c.cur_span(),
                    "expected `={handler}` after event name",
                ));
            }
            c.next(); // '='
            let handler = match c.next() {
                Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace => g.stream(),
                other => {
                    let span = other.map_or(ev_span, |t| t.span());
                    return Err(compile_error(span, "expected `{handler}` after `=`"));
                }
            };
            if handler.is_empty() {
                return Err(compile_error(ev_span, "empty event handler in `on:`"));
            }
            let slot = match ev_name.as_str() {
                "mount" => &mut on_mount,
                "click" => &mut on_click,
                "input" => &mut on_input,
                "submit" => &mut on_submit,
                "change" => &mut on_change,
                "keydown" => &mut on_keydown,
                "blur" => &mut on_blur,
                "focus" => &mut on_focus,
                name if is_dom_event(name) || name.contains('-') => {
                    if events.iter().any(|(n, _)| n == name) {
                        return Err(compile_error(ev_span, "duplicate event handler on element"));
                    }
                    check_handler(&ev_name, &handler)?;
                    events.push((ev_name, handler));
                    continue;
                }
                _ => {
                    return Err(compile_error(
                        ev_span,
                        &format!(
                            "unknown event `{ev_name}`: use a DOM event name such as `on:dragstart`, `on:contextmenu` or `on:keyup`, or a custom event name containing `-`{}", event_suggestion(&ev_name)
                        ),
                    ));
                }
            };
            if slot.is_some() {
                return Err(compile_error(ev_span, "duplicate event handler on element"));
            }
            check_handler(&ev_name, &handler)?;
            *slot = Some(handler);
            continue;
        }

        if (attr_name == "node_ref" || attr_name == "ref") && c.peek_punct('=') {
            c.next(); // '='
            let expr = match c.next() {
                Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace => {
                    if g.stream().is_empty() {
                        return Err(compile_error(
                            g.span(),
                            "empty `{}` expression in `node_ref`",
                        ));
                    }
                    g.stream()
                }
                other => {
                    let span = other.map_or(attr_span, |t| t.span());
                    return Err(compile_error(span, "expected `{node_ref}` after `=`"));
                }
            };
            if node_ref.is_some() {
                return Err(compile_error(
                    attr_span,
                    "duplicate `node_ref`/`ref` on element",
                ));
            }
            node_ref = Some(expr);
            continue;
        }

        if c.peek_punct('=') {
            c.next(); // '='
                      // Negative numeric attribute: `-1` arrives as punct + literal.
            if c.peek_punct('-')
                && matches!(c.peek_at(1), Some(TokenTree::Literal(l)) if numeric_literal_text(l).is_some() || is_nondecimal_numeric(l))
            {
                let minus_span = c.next().unwrap().span();
                let lit = match c.next() {
                    Some(TokenTree::Literal(l)) => l,
                    _ => unreachable!(),
                };
                if is_nondecimal_numeric(&lit) {
                    return Err(compile_error(lit.span(), BAD_NUMERIC_MSG));
                }
                let text = format!("-{}", numeric_literal_text(&lit).unwrap());
                let lit = string_literal_with_span(&text, minus_span);
                if attr_name == "class" {
                    if seen_bare_class {
                        return Err(compile_error(
                            attr_span,
                            &format!(
                                "duplicate `class={{..}}` on `<{tag}>`: use one expression, or `class:name={{cond}}` per toggled class"
                            ),
                        ));
                    }
                    class_lits.push(lit);
                } else {
                    check_seen(
                        &mut seen,
                        attr_name.clone(),
                        attr_span,
                        format!("duplicate attribute `{attr_name}` on `<{tag}>`"),
                    )?;
                    attrs.push(AttrItem {
                        name: attr_name,
                        value: AttrKind::StaticLit(lit),
                    });
                }
                continue;
            }
            match c.next() {
                Some(TokenTree::Literal(raw_lit))
                    if is_string_literal(&raw_lit) || numeric_literal_text(&raw_lit).is_some() =>
                {
                    let lit = if is_string_literal(&raw_lit) {
                        raw_lit.clone()
                    } else {
                        let text = numeric_literal_text(&raw_lit).unwrap();
                        string_literal_with_span(&text, raw_lit.span())
                    };
                    if attr_name == "type" {
                        literal_type = Some(lit.to_string());
                    }
                    if attr_name == "class" {
                        if seen_bare_class {
                            return Err(compile_error(
                                attr_span,
                                &format!(
                                    "duplicate `class={{..}}` on `<{tag}>`: use one expression, or `class:name={{cond}}` per toggled class"
                                ),
                            ));
                        }
                        class_lits.push(lit);
                    } else {
                        check_seen(
                            &mut seen,
                            attr_name.clone(),
                            attr_span,
                            format!("duplicate attribute `{attr_name}` on `<{tag}>`"),
                        )?;
                        attrs.push(AttrItem {
                            name: attr_name,
                            value: AttrKind::StaticLit(lit),
                        });
                    }
                }
                Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace => {
                    if g.stream().is_empty() {
                        return Err(compile_error(g.span(), "empty `{}` attribute expression"));
                    }
                    if attr_name == "class" {
                        if seen_bare_class
                            || attrs
                                .iter()
                                .any(|a| matches!(a.value, AttrKind::ClassExpr(_)))
                        {
                            return Err(compile_error(
                                attr_span,
                                &format!(
                                    "duplicate `class={{..}}` on `<{tag}>`: use one expression, or `class:name={{cond}}` per toggled class"
                                ),
                            ));
                        }
                        attrs.push(AttrItem {
                            name: attr_name,
                            value: AttrKind::ClassExpr(g.stream()),
                        });
                    } else {
                        check_seen(
                            &mut seen,
                            attr_name.clone(),
                            attr_span,
                            format!("duplicate attribute `{attr_name}` on `<{tag}>`"),
                        )?;
                        attrs.push(AttrItem {
                            name: attr_name,
                            value: AttrKind::Expr(g.stream()),
                        });
                    }
                }
                Some(TokenTree::Literal(lit)) if is_nondecimal_numeric(&lit) => {
                    return Err(compile_error(lit.span(), BAD_NUMERIC_MSG));
                }
                other => {
                    let span = other.map_or(attr_span, |t| t.span());
                    return Err(compile_error(
                        span,
                        "expected `\"string\"`, number, or `{expr}` after `=`",
                    ));
                }
            }
        } else {
            // Bare boolean attribute (e.g. `disabled`, `open`, `hidden`).
            if attr_name == "class" {
                if seen_bare_class
                    || !class_lits.is_empty()
                    || attrs
                        .iter()
                        .any(|a| matches!(a.value, AttrKind::ClassExpr(_)))
                {
                    return Err(compile_error(
                        attr_span,
                        &format!(
                            "duplicate `class={{..}}` on `<{tag}>`: use one expression, or `class:name={{cond}}` per toggled class"
                        ),
                    ));
                }
                seen_bare_class = true;
            } else {
                check_seen(
                    &mut seen,
                    attr_name.clone(),
                    attr_span,
                    format!("duplicate attribute `{attr_name}` on `<{tag}>`"),
                )?;
            }
            attrs.push(AttrItem {
                name: attr_name,
                value: AttrKind::StaticEmpty,
            });
        }
    };

    if bind_checked.is_some() {
        if let Some(ty) = &literal_type {
            if literal_string_value(ty) != "checkbox" {
                return Err(compile_error(
                    tag_span,
                    "`bind:checked` is only supported on `<input type=\"checkbox\">`",
                ));
            }
        }
    }

    if !self_closing && is_void_tag(&tag) {
        let empty_close = c.peek_punct('<')
            && c.peek_punct_at(1, '/')
            && matches!(c.peek_at(2), Some(TokenTree::Ident(id)) if id.to_string() == tag)
            && c.peek_punct_at(3, '>');
        if !empty_close {
            let has_children = match parse_nodes(c, true) {
                Ok(_) => {
                    c.peek_punct('<')
                        && c.peek_punct_at(1, '/')
                        && matches!(c.peek_at(2), Some(TokenTree::Ident(id)) if id.to_string() == tag)
                }
                Err(_) => false,
            };
            if has_children {
                return Err(compile_error(
                    tag_span,
                    &format!(
                        "void element `<{tag}>` cannot have children: write `<{tag} />` and move the content outside"
                    ),
                ));
            }
            return Err(compile_error(
                tag_span,
                &format!("void element `<{tag}>` must be self-closed: end the tag with `/>`"),
            ));
        }
    }

    let children = if self_closing {
        Vec::new()
    } else {
        let children = parse_nodes(c, true)?;
        if !c.peek_punct('<') || !c.peek_punct_at(1, '/') {
            return Err(compile_error(
                tag_span,
                &format!("unclosed `<{tag}>` element"),
            ));
        }
        c.next(); // '<'
        c.next(); // '/'
        let (close_tag, close_span) = parse_name(c)?;
        if close_tag != tag {
            return Err(compile_error(
                close_span,
                &format!("mismatched closing tag `</{close_tag}>`, expected `</{tag}>`"),
            ));
        }
        if !c.peek_punct('>') {
            return Err(compile_error(
                c.cur_span(),
                &format!("expected `>` after `</{close_tag}`"),
            ));
        }
        c.next(); // '>'
        children
    };

    if tag == "textarea" && bind_value.is_some() && !children.is_empty() {
        return Err(compile_error(
            tag_span,
            "`<textarea bind:value>` takes its content from the signal: remove the children",
        ));
    }

    Ok(Node::Element {
        tag,
        attrs,
        dyn_classes,
        dyn_styles,
        class_lits,
        node_ref,
        on_mount,
        on_click,
        on_input,
        on_submit,
        on_change,
        on_keydown,
        on_blur,
        on_focus,
        events,
        bind_value,
        bind_checked,
        children,
    })
}

fn push_path(out: &mut Vec<TokenTree>, krate: &[TokenTree], item: &str) {
    out.extend(krate.iter().cloned());
    out.push(TokenTree::Punct(Punct::new(':', Spacing::Joint)));
    out.push(TokenTree::Punct(Punct::new(':', Spacing::Alone)));
    out.push(TokenTree::Ident(Ident::new(item, Span::call_site())));
}

fn push_std_path(out: &mut Vec<TokenTree>, parts: &[&str]) {
    let s = Span::call_site();
    for p in parts {
        out.push(TokenTree::Punct(Punct::new(':', Spacing::Joint)));
        out.push(TokenTree::Punct(Punct::new(':', Spacing::Alone)));
        out.push(TokenTree::Ident(Ident::new(p, s)));
    }
}

fn paren(ts: TokenStream) -> TokenTree {
    TokenTree::Group(Group::new(Delimiter::Parenthesis, ts))
}

fn brace(ts: TokenStream) -> TokenTree {
    TokenTree::Group(Group::new(Delimiter::Brace, ts))
}

fn bracket(ts: TokenStream) -> TokenTree {
    TokenTree::Group(Group::new(Delimiter::Bracket, ts))
}

fn emit_vec(krate_empty_opt: bool, items: Vec<TokenStream>) -> TokenStream {
    let _ = krate_empty_opt;
    if items.is_empty() {
        let mut out = Vec::new();
        push_std_path(&mut out, &["std", "vec", "Vec", "new"]);
        out.push(paren(TokenStream::new()));
        return out.into_iter().collect();
    }
    let s = Span::call_site();
    let mut inner = Vec::new();
    for (i, item) in items.into_iter().enumerate() {
        if i > 0 {
            inner.push(TokenTree::Punct(Punct::new(',', Spacing::Alone)));
        }
        inner.extend(item);
    }
    let mut out = Vec::new();
    push_std_path(&mut out, &["std", "vec"]);
    out.push(TokenTree::Punct(Punct::new('!', Spacing::Alone)));
    let _ = s;
    out.push(bracket(inner.into_iter().collect()));
    out.into_iter().collect()
}

fn emit_string_from_lit(lit: Literal) -> TokenStream {
    let mut out = Vec::new();
    push_std_path(&mut out, &["std", "string", "String", "from"]);
    out.push(paren(TokenStream::from(TokenTree::Literal(lit))));
    out.into_iter().collect()
}

fn emit_string_from_str(s: &str) -> TokenStream {
    emit_string_from_lit(Literal::string(s))
}

fn emit_merged_class_static_str(lits: Vec<Literal>) -> TokenStream {
    if lits.len() == 1 {
        return TokenStream::from(TokenTree::Literal(lits.into_iter().next().unwrap()));
    }
    let mut concat_args = Vec::new();
    for (i, lit) in lits.into_iter().enumerate() {
        if i > 0 {
            concat_args.push(TokenTree::Punct(Punct::new(',', Spacing::Alone)));
            concat_args.push(TokenTree::Literal(Literal::string(" ")));
            concat_args.push(TokenTree::Punct(Punct::new(',', Spacing::Alone)));
        }
        concat_args.push(TokenTree::Literal(lit));
    }
    let mut concat_call = Vec::new();
    push_std_path(&mut concat_call, &["std", "concat"]);
    concat_call.push(TokenTree::Punct(Punct::new('!', Spacing::Alone)));
    concat_call.push(paren(concat_args.into_iter().collect()));
    concat_call.into_iter().collect()
}

fn emit_autoref_wrap(
    krate: &[TokenTree],
    wrap_name: &str,
    method_name: &str,
    ref_count: usize,
    expr: TokenStream,
) -> TokenStream {
    let s = expr
        .clone()
        .into_iter()
        .next()
        .map_or_else(Span::call_site, |t| t.span());
    let mut block = Vec::new();
    block.push(TokenTree::Ident(Ident::new("use", s)));
    push_path(&mut block, krate, "__view_convert");
    block.push(TokenTree::Punct(Punct::new(':', Spacing::Joint)));
    block.push(TokenTree::Punct(Punct::new(':', Spacing::Alone)));
    block.push(TokenTree::Punct(Punct::new('*', Spacing::Alone)));
    block.push(TokenTree::Punct(Punct::new(';', Spacing::Alone)));

    let mut some = Vec::new();
    push_std_path(&mut some, &["std", "option", "Option", "Some"]);
    some.push(paren(expr));

    let mut cell = Vec::new();
    push_std_path(&mut cell, &["std", "cell", "Cell", "new"]);
    cell.push(paren(some.into_iter().collect()));

    let mut wrap = Vec::new();
    push_path(&mut wrap, krate, wrap_name);
    wrap.push(paren(cell.into_iter().collect()));

    let mut refs = Vec::new();
    for _ in 0..ref_count {
        refs.push(TokenTree::Punct(Punct::new('&', Spacing::Alone)));
    }
    refs.extend(wrap);

    block.push(paren(refs.into_iter().collect()));
    block.push(TokenTree::Punct(Punct::new('.', Spacing::Alone)));
    block.push(TokenTree::Ident(Ident::new(method_name, s)));
    block.push(paren(TokenStream::new()));

    TokenStream::from(brace(block.into_iter().collect()))
}

fn emit_option_direct(opt: Option<TokenStream>) -> TokenStream {
    match opt {
        None => {
            let mut out = Vec::new();
            push_std_path(&mut out, &["std", "option", "Option", "None"]);
            out.into_iter().collect()
        }
        Some(expr) => {
            let mut some = Vec::new();
            push_std_path(&mut some, &["std", "option", "Option", "Some"]);
            some.push(paren(expr));
            some.into_iter().collect()
        }
    }
}

fn emit_option_rc(opt: Option<TokenStream>) -> TokenStream {
    match opt {
        None => {
            let mut out = Vec::new();
            push_std_path(&mut out, &["std", "option", "Option", "None"]);
            out.into_iter().collect()
        }
        Some(expr) => {
            let mut rc_new = Vec::new();
            push_std_path(&mut rc_new, &["std", "rc", "Rc", "new"]);
            rc_new.push(paren(expr));
            let mut some = Vec::new();
            push_std_path(&mut some, &["std", "option", "Option", "Some"]);
            some.push(paren(rc_new.into_iter().collect()));
            some.into_iter().collect()
        }
    }
}

fn emit_view_convert_call(
    krate: &[TokenTree],
    fn_name: &str,
    args: Vec<TokenStream>,
) -> TokenStream {
    let mut out = Vec::new();
    push_path(&mut out, krate, "__view_convert");
    out.push(TokenTree::Punct(Punct::new(':', Spacing::Joint)));
    out.push(TokenTree::Punct(Punct::new(':', Spacing::Alone)));
    out.push(TokenTree::Ident(Ident::new(fn_name, Span::call_site())));
    let mut joined = Vec::new();
    for (i, a) in args.into_iter().enumerate() {
        if i > 0 {
            joined.push(TokenTree::Punct(Punct::new(',', Spacing::Alone)));
        }
        joined.extend(a);
    }
    out.push(paren(joined.into_iter().collect()));
    out.into_iter().collect()
}

fn emit_node(krate: &[TokenTree], node: Node) -> TokenStream {
    let s = Span::call_site();
    match node {
        Node::TextLit(lit) => {
            let mut out = Vec::new();
            push_path(&mut out, krate, "View");
            out.push(TokenTree::Punct(Punct::new(':', Spacing::Joint)));
            out.push(TokenTree::Punct(Punct::new(':', Spacing::Alone)));
            out.push(TokenTree::Ident(Ident::new("StaticText", s)));
            out.push(paren(TokenStream::from(TokenTree::Literal(lit))));
            out.into_iter().collect()
        }
        Node::Expr(expr) => emit_autoref_wrap(krate, "__ViewWrap", "__lumivy_into_view", 4, expr),
        Node::Fragment(children) => emit_nodes(krate, children),
        Node::Component {
            path,
            mut args,
            children,
        } => {
            if let Some(ch) = children {
                args.push(emit_nodes(krate, ch));
            }
            let mut call_args = Vec::new();
            for (i, a) in args.into_iter().enumerate() {
                if i > 0 {
                    call_args.push(TokenTree::Punct(Punct::new(',', Spacing::Alone)));
                }
                call_args.extend(a);
            }
            let mut call = Vec::new();
            for (i, seg) in path.into_iter().enumerate() {
                if i > 0 {
                    call.push(TokenTree::Punct(Punct::new(':', Spacing::Joint)));
                    call.push(TokenTree::Punct(Punct::new(':', Spacing::Alone)));
                }
                call.push(TokenTree::Ident(seg));
            }
            call.push(paren(call_args.into_iter().collect()));

            let mut into_call = Vec::new();
            push_std_path(&mut into_call, &["core", "convert", "Into"]);
            into_call.push(TokenTree::Punct(Punct::new(':', Spacing::Joint)));
            into_call.push(TokenTree::Punct(Punct::new(':', Spacing::Alone)));
            into_call.push(TokenTree::Punct(Punct::new('<', Spacing::Alone)));
            push_path(&mut into_call, krate, "View");
            into_call.push(TokenTree::Punct(Punct::new('>', Spacing::Alone)));
            into_call.push(TokenTree::Punct(Punct::new(':', Spacing::Joint)));
            into_call.push(TokenTree::Punct(Punct::new(':', Spacing::Alone)));
            into_call.push(TokenTree::Ident(Ident::new("into", s)));
            into_call.push(paren(call.into_iter().collect()));
            into_call.into_iter().collect()
        }
        Node::Element {
            tag,
            attrs,
            dyn_classes,
            dyn_styles,
            mut class_lits,
            node_ref,
            on_mount,
            on_click,
            on_input,
            on_submit,
            on_change,
            on_keydown,
            on_blur,
            on_focus,
            events,
            bind_value,
            bind_checked,
            children,
        } => {
            let mixed = Span::mixed_site();
            let bind_value_local = Ident::new("__lumivy_bind_value", mixed);
            let bind_checked_local = Ident::new("__lumivy_bind_checked", mixed);
            let has_class_expr = attrs
                .iter()
                .any(|a| matches!(a.value, AttrKind::ClassExpr(_)));
            let merge_with_lits = has_class_expr && !class_lits.is_empty();
            let mut merged_lits = if merge_with_lits {
                Some(std::mem::take(&mut class_lits))
            } else {
                None
            };
            let mut attr_exprs =
                Vec::with_capacity(attrs.len() + usize::from(!class_lits.is_empty()));
            if !class_lits.is_empty() && !merge_with_lits {
                let mut pair = Vec::new();
                pair.extend(emit_string_from_str("class"));
                pair.push(TokenTree::Punct(Punct::new(',', Spacing::Alone)));
                let mut static_v = Vec::new();
                push_path(&mut static_v, krate, "AttrValue");
                static_v.push(TokenTree::Punct(Punct::new(':', Spacing::Joint)));
                static_v.push(TokenTree::Punct(Punct::new(':', Spacing::Alone)));
                static_v.push(TokenTree::Ident(Ident::new("StaticStr", s)));
                static_v.push(paren(emit_merged_class_static_str(class_lits)));
                pair.extend(static_v);
                attr_exprs.push(TokenStream::from(paren(pair.into_iter().collect())));
            }
            for attr in attrs {
                let mut pair = Vec::new();
                pair.extend(emit_string_from_str(&attr.name));
                pair.push(TokenTree::Punct(Punct::new(',', Spacing::Alone)));
                match attr.value {
                    AttrKind::StaticLit(lit) => {
                        push_path(&mut pair, krate, "AttrValue");
                        pair.push(TokenTree::Punct(Punct::new(':', Spacing::Joint)));
                        pair.push(TokenTree::Punct(Punct::new(':', Spacing::Alone)));
                        pair.push(TokenTree::Ident(Ident::new("StaticStr", s)));
                        pair.push(paren(TokenStream::from(TokenTree::Literal(lit))));
                    }
                    AttrKind::StaticEmpty => {
                        push_path(&mut pair, krate, "AttrValue");
                        pair.push(TokenTree::Punct(Punct::new(':', Spacing::Joint)));
                        pair.push(TokenTree::Punct(Punct::new(':', Spacing::Alone)));
                        pair.push(TokenTree::Ident(Ident::new("StaticStr", s)));
                        pair.push(paren(TokenStream::from(TokenTree::Literal(
                            Literal::string(""),
                        ))));
                    }
                    AttrKind::Expr(expr) => {
                        pair.extend(emit_autoref_wrap(
                            krate,
                            "__AttrWrap",
                            "__lumivy_into_attr",
                            4,
                            expr,
                        ));
                    }
                    AttrKind::BindValue => {
                        push_path(&mut pair, krate, "AttrValue");
                        pair.push(TokenTree::Punct(Punct::new(':', Spacing::Joint)));
                        pair.push(TokenTree::Punct(Punct::new(':', Spacing::Alone)));
                        pair.push(TokenTree::Ident(Ident::new("Bound", s)));
                        pair.push(paren(TokenStream::from(TokenTree::Ident(
                            bind_value_local.clone(),
                        ))));
                    }
                    AttrKind::BindChecked => {
                        push_path(&mut pair, krate, "AttrValue");
                        pair.push(TokenTree::Punct(Punct::new(':', Spacing::Joint)));
                        pair.push(TokenTree::Punct(Punct::new(':', Spacing::Alone)));
                        pair.push(TokenTree::Ident(Ident::new("BoundBool", s)));
                        pair.push(paren(TokenStream::from(TokenTree::Ident(
                            bind_checked_local.clone(),
                        ))));
                    }
                    AttrKind::ClassExpr(expr) => {
                        // 5 refs: the extra slot is the bool catcher tier
                        // (a bool `class={..}` is a compile error).
                        let wrap = emit_autoref_wrap(
                            krate,
                            "__AttrWrap",
                            "__lumivy_into_class_attr",
                            5,
                            expr,
                        );
                        if merge_with_lits {
                            let mut mc = Vec::new();
                            push_path(&mut mc, krate, "__view_convert");
                            mc.push(TokenTree::Punct(Punct::new(':', Spacing::Joint)));
                            mc.push(TokenTree::Punct(Punct::new(':', Spacing::Alone)));
                            mc.push(TokenTree::Ident(Ident::new("merge_class", s)));
                            let mut args = Vec::new();
                            args.extend(emit_merged_class_static_str(
                                merged_lits.take().expect("merged class literals"),
                            ));
                            args.push(TokenTree::Punct(Punct::new(',', Spacing::Alone)));
                            args.extend(wrap);
                            mc.push(paren(args.into_iter().collect()));
                            pair.extend(mc);
                        } else {
                            pair.extend(wrap);
                        }
                    }
                }
                attr_exprs.push(TokenStream::from(paren(pair.into_iter().collect())));
            }

            let dyn_class_exprs: Vec<TokenStream> = dyn_classes
                .into_iter()
                .map(|(cls, expr)| {
                    let mut pair = Vec::new();
                    pair.extend(emit_string_from_str(&cls));
                    pair.push(TokenTree::Punct(Punct::new(',', Spacing::Alone)));
                    pair.extend(emit_autoref_wrap(
                        krate,
                        "__CondWrap",
                        "__lumivy_into_cond",
                        4,
                        expr,
                    ));
                    TokenStream::from(paren(pair.into_iter().collect()))
                })
                .collect();

            let dyn_style_exprs: Vec<TokenStream> = dyn_styles
                .into_iter()
                .map(|(prop, expr)| {
                    let mut pair = Vec::new();
                    pair.extend(emit_string_from_str(&prop));
                    pair.push(TokenTree::Punct(Punct::new(',', Spacing::Alone)));
                    pair.extend(emit_autoref_wrap(
                        krate,
                        "__StyleWrap",
                        "__lumivy_into_style",
                        5,
                        expr,
                    ));
                    TokenStream::from(paren(pair.into_iter().collect()))
                })
                .collect();

            let child_exprs: Vec<TokenStream> = children
                .into_iter()
                .map(|ch| emit_node(krate, ch))
                .collect();

            let on_input = match (bind_value.is_some(), on_input) {
                (true, Some(user)) => Some(emit_view_convert_call(
                    krate,
                    "bind_value_with",
                    vec![
                        TokenStream::from(TokenTree::Ident(bind_value_local.clone())),
                        user,
                    ],
                )),
                (true, None) => Some(emit_view_convert_call(
                    krate,
                    "bind_value",
                    vec![TokenStream::from(TokenTree::Ident(
                        bind_value_local.clone(),
                    ))],
                )),
                (false, user) => user,
            };
            let on_change = match (bind_checked.is_some(), on_change) {
                (true, Some(user)) => Some(emit_view_convert_call(
                    krate,
                    "bind_checked_with",
                    vec![
                        TokenStream::from(TokenTree::Ident(bind_checked_local.clone())),
                        user,
                    ],
                )),
                (true, None) => Some(emit_view_convert_call(
                    krate,
                    "bind_checked",
                    vec![TokenStream::from(TokenTree::Ident(
                        bind_checked_local.clone(),
                    ))],
                )),
                (false, user) => user,
            };

            let mut fields = Vec::new();
            let push_field = |fields: &mut Vec<TokenTree>, name: &str, val: TokenStream| {
                fields.push(TokenTree::Ident(Ident::new(name, s)));
                fields.push(TokenTree::Punct(Punct::new(':', Spacing::Alone)));
                fields.extend(val);
                fields.push(TokenTree::Punct(Punct::new(',', Spacing::Alone)));
            };

            push_field(&mut fields, "tag", emit_string_from_str(&tag));
            push_field(&mut fields, "attrs", emit_vec(true, attr_exprs));
            push_field(&mut fields, "dyn_classes", emit_vec(true, dyn_class_exprs));
            push_field(&mut fields, "dyn_styles", emit_vec(true, dyn_style_exprs));
            push_field(&mut fields, "children", emit_vec(true, child_exprs));
            push_field(&mut fields, "node_ref", emit_option_direct(node_ref));
            push_field(&mut fields, "on_mount", emit_option_rc(on_mount));
            push_field(&mut fields, "on_click", emit_option_rc(on_click));
            // Bind helpers already return `Rc<dyn Fn(String)>`: no extra wrap.
            let on_input_field = if bind_value.is_some() {
                emit_option_direct(on_input)
            } else {
                emit_option_rc(on_input)
            };
            let on_change_field = if bind_checked.is_some() {
                emit_option_direct(on_change)
            } else {
                emit_option_rc(on_change)
            };
            push_field(&mut fields, "on_input", on_input_field);
            push_field(&mut fields, "on_submit", emit_option_rc(on_submit));
            push_field(&mut fields, "on_change", on_change_field);
            push_field(&mut fields, "on_keydown", emit_option_rc(on_keydown));
            push_field(&mut fields, "on_blur", emit_option_rc(on_blur));
            push_field(&mut fields, "on_focus", emit_option_rc(on_focus));
            let event_items = events
                .into_iter()
                .map(|(name, handler)| {
                    let mut item = vec![
                        TokenTree::Literal(Literal::string(&name)),
                        TokenTree::Punct(Punct::new(',', Spacing::Alone)),
                    ];
                    item.extend(emit_view_convert_call(
                        krate,
                        "event_handler",
                        vec![handler],
                    ));
                    TokenStream::from(paren(item.into_iter().collect()))
                })
                .collect();
            push_field(&mut fields, "events", emit_vec(true, event_items));

            let mut el_struct = Vec::new();
            push_path(&mut el_struct, krate, "Element");
            el_struct.push(brace(fields.into_iter().collect()));

            let mut out = Vec::new();
            push_path(&mut out, krate, "View");
            out.push(TokenTree::Punct(Punct::new(':', Spacing::Joint)));
            out.push(TokenTree::Punct(Punct::new(':', Spacing::Alone)));
            out.push(TokenTree::Ident(Ident::new("Element", s)));
            out.push(paren(el_struct.into_iter().collect()));
            let element_ts: TokenStream = out.into_iter().collect();
            if bind_value.is_some() || bind_checked.is_some() {
                let mut block = Vec::new();
                if let Some(expr) = bind_value {
                    block.push(TokenTree::Ident(Ident::new("let", s)));
                    block.push(TokenTree::Ident(bind_value_local));
                    block.push(TokenTree::Punct(Punct::new('=', Spacing::Alone)));
                    block.extend(emit_view_convert_call(
                        krate,
                        "bind_value_signal",
                        vec![expr],
                    ));
                    block.push(TokenTree::Punct(Punct::new(';', Spacing::Alone)));
                }
                if let Some(expr) = bind_checked {
                    block.push(TokenTree::Ident(Ident::new("let", s)));
                    block.push(TokenTree::Ident(bind_checked_local));
                    block.push(TokenTree::Punct(Punct::new('=', Spacing::Alone)));
                    block.extend(emit_view_convert_call(
                        krate,
                        "bind_checked_signal",
                        vec![expr],
                    ));
                    block.push(TokenTree::Punct(Punct::new(';', Spacing::Alone)));
                }
                block.extend(element_ts);
                TokenStream::from(brace(block.into_iter().collect()))
            } else {
                element_ts
            }
        }
    }
}

fn emit_nodes(krate: &[TokenTree], mut nodes: Vec<Node>) -> TokenStream {
    let s = Span::call_site();
    match nodes.len() {
        0 => {
            let mut out = Vec::new();
            push_path(&mut out, krate, "View");
            out.push(TokenTree::Punct(Punct::new(':', Spacing::Joint)));
            out.push(TokenTree::Punct(Punct::new(':', Spacing::Alone)));
            out.push(TokenTree::Ident(Ident::new("Empty", s)));
            out.into_iter().collect()
        }
        1 => emit_node(krate, nodes.pop().unwrap()),
        _ => {
            let items = nodes.into_iter().map(|n| emit_node(krate, n)).collect();
            let mut out = Vec::new();
            push_path(&mut out, krate, "View");
            out.push(TokenTree::Punct(Punct::new(':', Spacing::Joint)));
            out.push(TokenTree::Punct(Punct::new(':', Spacing::Alone)));
            out.push(TokenTree::Ident(Ident::new("Fragment", s)));
            out.push(paren(emit_vec(true, items)));
            out.into_iter().collect()
        }
    }
}

/// Internal proc-macro backing `lumivy_view::view!` and `lumivy::view!`.
#[proc_macro]
pub fn __view_impl(input: TokenStream) -> TokenStream {
    let mut cursor = Cursor::new(input);
    let krate = match parse_krate_prefix(&mut cursor) {
        Ok(k) => k,
        Err(e) => return e,
    };
    let nodes = match parse_nodes(&mut cursor, false) {
        Ok(n) => n,
        Err(e) => return e,
    };
    emit_nodes(&krate, nodes)
}
