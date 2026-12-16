use super::parse_name;
use crate::ast::{AttrItem, AttrKind, ElementNode, Node};
use crate::cursor::{
    compile_error, is_nondecimal_numeric, is_string_literal, literal_string_value,
    numeric_literal_text, string_literal_with_span, Cursor, BAD_NUMERIC_MSG,
};
use crate::validate::{check_handler, check_seen, event_suggestion, is_dom_event};
use proc_macro::{Delimiter, Literal, Span, TokenStream, TokenTree};

#[derive(Default)]
pub(super) struct ElementAttrs {
    pub(super) attrs: Vec<AttrItem>,
    pub(super) dyn_classes: Vec<(String, TokenStream)>,
    pub(super) dyn_styles: Vec<(String, TokenStream)>,
    pub(super) class_lits: Vec<Literal>,
    pub(super) node_ref: Option<TokenStream>,
    pub(super) on_mount: Option<TokenStream>,
    pub(super) on_click: Option<TokenStream>,
    pub(super) on_input: Option<TokenStream>,
    pub(super) on_submit: Option<TokenStream>,
    pub(super) on_change: Option<TokenStream>,
    pub(super) on_keydown: Option<TokenStream>,
    pub(super) on_blur: Option<TokenStream>,
    pub(super) on_focus: Option<TokenStream>,
    pub(super) events: Vec<(String, TokenStream)>,
    pub(super) bind_value: Option<TokenStream>,
    pub(super) bind_checked: Option<TokenStream>,
    literal_type: Option<String>,
    seen: Vec<String>,
    // A bare `class` is neither a mergeable literal nor the one `{expr}`:
    // it stands alone, so any other `class` value next to it is a duplicate.
    seen_bare_class: bool,
}

impl ElementAttrs {
    pub(super) fn into_element(
        self,
        tag: String,
        tag_span: Span,
        children: Vec<Node>,
    ) -> ElementNode {
        ElementNode {
            tag,
            tag_span,
            attrs: self.attrs,
            dyn_classes: self.dyn_classes,
            dyn_styles: self.dyn_styles,
            class_lits: self.class_lits,
            node_ref: self.node_ref,
            on_mount: self.on_mount,
            on_click: self.on_click,
            on_input: self.on_input,
            on_submit: self.on_submit,
            on_change: self.on_change,
            on_keydown: self.on_keydown,
            on_blur: self.on_blur,
            on_focus: self.on_focus,
            events: self.events,
            bind_value: self.bind_value,
            bind_checked: self.bind_checked,
            children,
        }
    }

    pub(super) fn validate_bind_checked(&self, tag_span: Span) -> Result<(), TokenStream> {
        if self.bind_checked.is_some() {
            if let Some(ty) = &self.literal_type {
                if literal_string_value(ty) != "checkbox" {
                    return Err(compile_error(
                        tag_span,
                        "`bind:checked` is only supported on `<input type=\"checkbox\">`",
                    ));
                }
            }
        }
        Ok(())
    }

    fn parse_class_directive(&mut self, c: &mut Cursor, tag: &str) -> Result<(), TokenStream> {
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
            &mut self.seen,
            format!("class:{cls_name}"),
            cls_span,
            format!("duplicate `class:{cls_name}` on `<{tag}>`"),
        )?;
        self.dyn_classes.push((cls_name, expr));
        Ok(())
    }

    fn parse_style_directive(&mut self, c: &mut Cursor, tag: &str) -> Result<(), TokenStream> {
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
                        return Err(compile_error(g.span(), "empty `{}` expression in `style:`"));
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
            &mut self.seen,
            format!("style:{prop_name}"),
            prop_span,
            format!("duplicate `style:{prop_name}` on `<{tag}>`"),
        )?;
        self.dyn_styles.push((prop_name, expr));
        Ok(())
    }

    fn parse_bind_directive(&mut self, c: &mut Cursor, tag: &str) -> Result<(), TokenStream> {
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
                    &mut self.seen,
                    "value".to_string(),
                    bind_span,
                    format!("duplicate attribute `value` on `<{tag}>`"),
                )?;
                self.bind_value = Some(expr);
                self.attrs.push(AttrItem {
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
                    &mut self.seen,
                    "checked".to_string(),
                    bind_span,
                    format!("duplicate attribute `checked` on `<{tag}>`"),
                )?;
                self.bind_checked = Some(expr);
                self.attrs.push(AttrItem {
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
        Ok(())
    }

    fn parse_event_directive(
        &mut self,
        c: &mut Cursor,
        attr_span: Span,
    ) -> Result<(), TokenStream> {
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
            "mount" => &mut self.on_mount,
            "click" => &mut self.on_click,
            "input" => &mut self.on_input,
            "submit" => &mut self.on_submit,
            "change" => &mut self.on_change,
            "keydown" => &mut self.on_keydown,
            "blur" => &mut self.on_blur,
            "focus" => &mut self.on_focus,
            name if is_dom_event(name) || name.contains('-') => {
                if self.events.iter().any(|(n, _)| n == name) {
                    return Err(compile_error(ev_span, "duplicate event handler on element"));
                }
                check_handler(&ev_name, &handler)?;
                self.events.push((ev_name, handler));
                return Ok(());
            }
            _ => {
                return Err(compile_error(
                    ev_span,
                    &format!(
                        "unknown event `{ev_name}`: use a DOM event name such as `on:dragstart`, `on:contextmenu` or `on:keyup`, or a custom event name containing `-`{}",
                        event_suggestion(&ev_name)
                    ),
                ));
            }
        };
        if slot.is_some() {
            return Err(compile_error(ev_span, "duplicate event handler on element"));
        }
        check_handler(&ev_name, &handler)?;
        *slot = Some(handler);
        Ok(())
    }

    fn parse_node_ref(&mut self, c: &mut Cursor, attr_span: Span) -> Result<(), TokenStream> {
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
        if self.node_ref.is_some() {
            return Err(compile_error(
                attr_span,
                "duplicate `node_ref`/`ref` on element",
            ));
        }
        self.node_ref = Some(expr);
        Ok(())
    }

    fn push_static_attr(
        &mut self,
        tag: &str,
        attr_name: String,
        attr_span: Span,
        lit: Literal,
    ) -> Result<(), TokenStream> {
        if attr_name == "class" {
            if self.seen_bare_class {
                return Err(compile_error(
                    attr_span,
                    &format!(
                        "duplicate `class={{..}}` on `<{tag}>`: use one expression, or `class:name={{cond}}` per toggled class"
                    ),
                ));
            }
            self.class_lits.push(lit);
        } else {
            check_seen(
                &mut self.seen,
                attr_name.clone(),
                attr_span,
                format!("duplicate attribute `{attr_name}` on `<{tag}>`"),
            )?;
            self.attrs.push(AttrItem {
                name: attr_name,
                value: AttrKind::StaticLit(lit),
            });
        }
        Ok(())
    }

    fn parse_attr_with_value(
        &mut self,
        c: &mut Cursor,
        tag: &str,
        attr_name: String,
        attr_span: Span,
    ) -> Result<(), TokenStream> {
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
            return self.push_static_attr(tag, attr_name, attr_span, lit);
        }

        match c.next() {
            Some(TokenTree::Literal(raw_lit))
                if is_string_literal(&raw_lit) || numeric_literal_text(&raw_lit).is_some() =>
            {
                let lit = if is_string_literal(&raw_lit) {
                    raw_lit
                } else {
                    let text = numeric_literal_text(&raw_lit).unwrap();
                    string_literal_with_span(&text, raw_lit.span())
                };
                if attr_name == "type" {
                    self.literal_type = Some(lit.to_string());
                }
                self.push_static_attr(tag, attr_name, attr_span, lit)
            }
            Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace => {
                if g.stream().is_empty() {
                    return Err(compile_error(g.span(), "empty `{}` attribute expression"));
                }
                if attr_name == "class" {
                    if self.seen_bare_class
                        || self
                            .attrs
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
                    self.attrs.push(AttrItem {
                        name: attr_name,
                        value: AttrKind::ClassExpr(g.stream()),
                    });
                } else {
                    check_seen(
                        &mut self.seen,
                        attr_name.clone(),
                        attr_span,
                        format!("duplicate attribute `{attr_name}` on `<{tag}>`"),
                    )?;
                    self.attrs.push(AttrItem {
                        name: attr_name,
                        value: AttrKind::Expr(g.stream()),
                    });
                }
                Ok(())
            }
            Some(TokenTree::Literal(lit)) if is_nondecimal_numeric(&lit) => {
                Err(compile_error(lit.span(), BAD_NUMERIC_MSG))
            }
            other => {
                let span = other.map_or(attr_span, |t| t.span());
                Err(compile_error(
                    span,
                    "expected `\"string\"`, number, or `{expr}` after `=`",
                ))
            }
        }
    }

    fn parse_bare_attr(
        &mut self,
        tag: &str,
        attr_name: String,
        attr_span: Span,
    ) -> Result<(), TokenStream> {
        if attr_name == "class" {
            if self.seen_bare_class
                || !self.class_lits.is_empty()
                || self
                    .attrs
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
            self.seen_bare_class = true;
        } else {
            check_seen(
                &mut self.seen,
                attr_name.clone(),
                attr_span,
                format!("duplicate attribute `{attr_name}` on `<{tag}>`"),
            )?;
        }
        self.attrs.push(AttrItem {
            name: attr_name,
            value: AttrKind::StaticEmpty,
        });
        Ok(())
    }
}

/// Parse all attributes/directives of an HTML element until `>` or `/>`.
/// Returns `(attrs, self_closing)`.
pub(super) fn parse_element_attrs(
    c: &mut Cursor,
    tag: &str,
    tag_span: Span,
) -> Result<(ElementAttrs, bool), TokenStream> {
    let mut out = ElementAttrs::default();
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
        if attr_name == "class" && c.peek_punct(':') {
            out.parse_class_directive(c, tag)?;
        } else if attr_name == "style" && c.peek_punct(':') {
            out.parse_style_directive(c, tag)?;
        } else if attr_name == "bind" && c.peek_punct(':') {
            out.parse_bind_directive(c, tag)?;
        } else if attr_name == "on" && c.peek_punct(':') {
            out.parse_event_directive(c, attr_span)?;
        } else if (attr_name == "node_ref" || attr_name == "ref") && c.peek_punct('=') {
            out.parse_node_ref(c, attr_span)?;
        } else if c.peek_punct('=') {
            out.parse_attr_with_value(c, tag, attr_name, attr_span)?;
        } else {
            out.parse_bare_attr(tag, attr_name, attr_span)?;
        }
    };
    Ok((out, self_closing))
}
