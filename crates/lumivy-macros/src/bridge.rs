//! Conversion between `proc_macro` tokens and the front end's own [`tok`]
//! model. Spans are kept in a per-expansion table, so every token converts
//! back with its original span (and hygiene).
//!
//! [`tok`]: crate::tok

use crate::tok;
use proc_macro as pm;
use std::cell::RefCell;

thread_local! {
    static SPANS: RefCell<Vec<pm::Span>> = const { RefCell::new(Vec::new()) };
    /// Input identifiers by span slot. Some, such as `$crate`, cannot be
    /// rebuilt with `Ident::new` on older compilers, so they go back as is.
    static IDENTS: RefCell<Vec<(u32, pm::Ident)>> = const { RefCell::new(Vec::new()) };
}

/// Clears the span table; call once per expansion before [`to_tok`].
pub(crate) fn reset() {
    SPANS.with(|s| s.borrow_mut().clear());
    IDENTS.with(|s| s.borrow_mut().clear());
}

fn span_in(span: pm::Span) -> tok::Span {
    SPANS.with(|s| {
        let mut s = s.borrow_mut();
        s.push(span);
        tok::Span(s.len() as u32 + 1)
    })
}

fn span_out(span: tok::Span) -> pm::Span {
    match span.0 {
        0 => pm::Span::call_site(),
        1 => pm::Span::mixed_site(),
        n => SPANS.with(|s| {
            s.borrow()
                .get(n as usize - 2)
                .copied()
                .unwrap_or_else(pm::Span::call_site)
        }),
    }
}

pub(crate) fn to_tok(ts: pm::TokenStream) -> tok::TokenStream {
    ts.into_iter().map(tt_in).collect()
}

fn tt_in(tt: pm::TokenTree) -> tok::TokenTree {
    match tt {
        pm::TokenTree::Group(g) => {
            let delim = match g.delimiter() {
                pm::Delimiter::Parenthesis => tok::Delimiter::Parenthesis,
                pm::Delimiter::Brace => tok::Delimiter::Brace,
                pm::Delimiter::Bracket => tok::Delimiter::Bracket,
                pm::Delimiter::None => tok::Delimiter::None,
            };
            let mut out = tok::Group::new(delim, to_tok(g.stream()));
            out.set_span(span_in(g.span()));
            tok::TokenTree::Group(out)
        }
        pm::TokenTree::Ident(i) => {
            let span = span_in(i.span());
            let text = i.to_string();
            IDENTS.with(|s| s.borrow_mut().push((span.0, i)));
            tok::TokenTree::Ident(tok::Ident::new(&text, span))
        }
        pm::TokenTree::Punct(p) => {
            let spacing = match p.spacing() {
                pm::Spacing::Alone => tok::Spacing::Alone,
                pm::Spacing::Joint => tok::Spacing::Joint,
            };
            let mut out = tok::Punct::new(p.as_char(), spacing);
            out.set_span(span_in(p.span()));
            tok::TokenTree::Punct(out)
        }
        pm::TokenTree::Literal(l) => {
            tok::TokenTree::Literal(tok::Literal::from_source(&l.to_string(), span_in(l.span())))
        }
    }
}

/// The input identifier with this span slot and text, if there is one.
fn original_ident(slot: u32, text: &str) -> Option<pm::Ident> {
    if slot < 2 {
        return None;
    }
    IDENTS.with(|s| {
        let s = s.borrow();
        // Slots grow with input order, so the list is sorted by slot.
        let i = s.binary_search_by_key(&slot, |(n, _)| *n).ok()?;
        let ident = &s[i].1;
        (ident.to_string() == text).then(|| ident.clone())
    })
}

pub(crate) fn to_pm(ts: tok::TokenStream) -> pm::TokenStream {
    ts.into_iter().map(tt_out).collect()
}

fn tt_out(tt: tok::TokenTree) -> pm::TokenTree {
    match tt {
        tok::TokenTree::Group(g) => {
            let delim = match g.delimiter() {
                tok::Delimiter::Parenthesis => pm::Delimiter::Parenthesis,
                tok::Delimiter::Brace => pm::Delimiter::Brace,
                tok::Delimiter::Bracket => pm::Delimiter::Bracket,
                tok::Delimiter::None => pm::Delimiter::None,
            };
            let mut out = pm::Group::new(delim, to_pm(g.stream()));
            out.set_span(span_out(g.span()));
            pm::TokenTree::Group(out)
        }
        tok::TokenTree::Ident(i) => {
            let text = i.to_string();
            let span = span_out(i.span());
            if let Some(orig) = original_ident(i.span().0, &text) {
                let mut orig = orig;
                orig.set_span(span);
                return pm::TokenTree::Ident(orig);
            }
            pm::TokenTree::Ident(match text.strip_prefix("r#") {
                Some(raw) => pm::Ident::new_raw(raw, span),
                None => pm::Ident::new(&text, span),
            })
        }
        tok::TokenTree::Punct(p) => {
            let spacing = match p.spacing() {
                tok::Spacing::Alone => pm::Spacing::Alone,
                tok::Spacing::Joint => pm::Spacing::Joint,
            };
            let mut out = pm::Punct::new(p.as_char(), spacing);
            out.set_span(span_out(p.span()));
            pm::TokenTree::Punct(out)
        }
        tok::TokenTree::Literal(l) => {
            let mut out = match l.repr() {
                tok::LitRepr::Str(value) => pm::Literal::string(value),
                tok::LitRepr::U8(n) => pm::Literal::u8_unsuffixed(*n),
                tok::LitRepr::Source(text) => text
                    .parse::<pm::Literal>()
                    .unwrap_or_else(|_| pm::Literal::string(text)),
            };
            out.set_span(span_out(l.span()));
            pm::TokenTree::Literal(out)
        }
    }
}
