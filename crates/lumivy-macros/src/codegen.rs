use crate::ast::{AttrKind, ElementNode, Node};
use proc_macro::{Delimiter, Group, Ident, Literal, Punct, Spacing, Span, TokenStream, TokenTree};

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

fn emit_vec(items: Vec<TokenStream>) -> TokenStream {
    if items.is_empty() {
        let mut out = Vec::new();
        push_std_path(&mut out, &["std", "vec", "Vec", "new"]);
        out.push(paren(TokenStream::new()));
        return out.into_iter().collect();
    }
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
    out.push(bracket(inner.into_iter().collect()));
    out.into_iter().collect()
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

fn emit_some(expr: TokenStream) -> TokenStream {
    let mut some = Vec::new();
    push_std_path(&mut some, &["std", "option", "Option", "Some"]);
    some.push(paren(expr));
    some.into_iter().collect()
}

fn emit_some_rc(expr: TokenStream) -> TokenStream {
    let mut rc_new = Vec::new();
    push_std_path(&mut rc_new, &["std", "rc", "Rc", "new"]);
    rc_new.push(paren(expr));
    emit_some(rc_new.into_iter().collect())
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

fn emit_mut_ref_ident(ident: &Ident) -> TokenStream {
    let s = Span::call_site();
    let tokens = vec![
        TokenTree::Punct(Punct::new('&', Spacing::Alone)),
        TokenTree::Ident(Ident::new("mut", s)),
        TokenTree::Ident(ident.clone()),
    ];
    tokens.into_iter().collect()
}

fn push_field_assign(out: &mut Vec<TokenTree>, target: &Ident, field: &str, val: TokenStream) {
    let s = Span::call_site();
    out.push(TokenTree::Ident(target.clone()));
    out.push(TokenTree::Punct(Punct::new('.', Spacing::Alone)));
    out.push(TokenTree::Ident(Ident::new(field, s)));
    out.push(TokenTree::Punct(Punct::new('=', Spacing::Alone)));
    out.extend(val);
    out.push(TokenTree::Punct(Punct::new(';', Spacing::Alone)));
}

fn emit_component(
    krate: &[TokenTree],
    path: Vec<Ident>,
    mut args: Vec<TokenStream>,
    children: Option<Vec<Node>>,
) -> TokenStream {
    let s = Span::call_site();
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

fn has_no_extras(el: &ElementNode) -> bool {
    el.dyn_classes.is_empty()
        && el.dyn_styles.is_empty()
        && el.node_ref.is_none()
        && el.on_mount.is_none()
        && el.on_click.is_none()
        && el.on_input.is_none()
        && el.on_submit.is_none()
        && el.on_change.is_none()
        && el.on_keydown.is_none()
        && el.on_blur.is_none()
        && el.on_focus.is_none()
        && el.events.is_empty()
        && el.bind_value.is_none()
        && el.bind_checked.is_none()
}

fn emit_element(krate: &[TokenTree], mut el: ElementNode) -> TokenStream {
    // Compact helpers for the three most common HTML tag shapes.
    if has_no_extras(&el) && el.children.len() == 1 {
        if el.attrs.is_empty() && el.class_lits.is_empty() {
            let child = el.children.pop().unwrap();
            if let Node::TextLit(lit) = child {
                return emit_view_convert_call(
                    krate,
                    "el_text",
                    vec![
                        TokenStream::from(TokenTree::Literal(Literal::string(&el.tag))),
                        TokenStream::from(TokenTree::Literal(lit)),
                    ],
                );
            }
            return emit_view_convert_call(
                krate,
                "el_child",
                vec![
                    TokenStream::from(TokenTree::Literal(Literal::string(&el.tag))),
                    emit_node(krate, child),
                ],
            );
        }
        if el.attrs.is_empty() && !el.class_lits.is_empty() {
            let child = el.children.pop().unwrap();
            return emit_view_convert_call(
                krate,
                "el_attr1_child",
                vec![
                    TokenStream::from(TokenTree::Literal(Literal::string(&el.tag))),
                    TokenStream::from(TokenTree::Literal(Literal::string("class"))),
                    emit_merged_class_static_str(el.class_lits),
                    emit_node(krate, child),
                ],
            );
        }
        if el.class_lits.is_empty()
            && el.attrs.len() == 1
            && matches!(
                el.attrs[0].value,
                AttrKind::StaticLit(_) | AttrKind::StaticEmpty
            )
        {
            let attr = el.attrs.pop().unwrap();
            let child = el.children.pop().unwrap();
            let val_ts = match attr.value {
                AttrKind::StaticLit(lit) => TokenStream::from(TokenTree::Literal(lit)),
                _ => TokenStream::from(TokenTree::Literal(Literal::string(""))),
            };
            return emit_view_convert_call(
                krate,
                "el_attr1_child",
                vec![
                    TokenStream::from(TokenTree::Literal(Literal::string(&el.tag))),
                    TokenStream::from(TokenTree::Literal(Literal::string(&attr.name))),
                    val_ts,
                    emit_node(krate, child),
                ],
            );
        }
    }

    let s = Span::call_site();
    let ElementNode {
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
    } = el;

    let mixed = Span::mixed_site();
    let el_local = Ident::new("__lumivy_el", mixed);
    let bind_value_local = Ident::new("__lumivy_bind_value", mixed);
    let bind_checked_local = Ident::new("__lumivy_bind_checked", mixed);

    let mut block = Vec::new();
    if let Some(expr) = bind_value.as_ref() {
        block.push(TokenTree::Ident(Ident::new("let", s)));
        block.push(TokenTree::Ident(bind_value_local.clone()));
        block.push(TokenTree::Punct(Punct::new('=', Spacing::Alone)));
        block.extend(emit_view_convert_call(
            krate,
            "bind_value_signal",
            vec![expr.clone()],
        ));
        block.push(TokenTree::Punct(Punct::new(';', Spacing::Alone)));
    }
    if let Some(expr) = bind_checked.as_ref() {
        block.push(TokenTree::Ident(Ident::new("let", s)));
        block.push(TokenTree::Ident(bind_checked_local.clone()));
        block.push(TokenTree::Punct(Punct::new('=', Spacing::Alone)));
        block.extend(emit_view_convert_call(
            krate,
            "bind_checked_signal",
            vec![expr.clone()],
        ));
        block.push(TokenTree::Punct(Punct::new(';', Spacing::Alone)));
    }

    // let mut __lumivy_el = <krate>::__view_convert::el_new(tag);
    block.push(TokenTree::Ident(Ident::new("let", s)));
    block.push(TokenTree::Ident(Ident::new("mut", s)));
    block.push(TokenTree::Ident(el_local.clone()));
    block.push(TokenTree::Punct(Punct::new('=', Spacing::Alone)));
    block.extend(emit_view_convert_call(
        krate,
        "el_new",
        vec![TokenStream::from(TokenTree::Literal(Literal::string(&tag)))],
    ));
    block.push(TokenTree::Punct(Punct::new(';', Spacing::Alone)));

    let has_class_expr = attrs
        .iter()
        .any(|a| matches!(a.value, AttrKind::ClassExpr(_)));
    let merge_with_lits = has_class_expr && !class_lits.is_empty();
    let mut merged_lits = if merge_with_lits {
        Some(std::mem::take(&mut class_lits))
    } else {
        None
    };

    if !class_lits.is_empty() && !merge_with_lits {
        block.extend(emit_view_convert_call(
            krate,
            "el_attr_str",
            vec![
                emit_mut_ref_ident(&el_local),
                TokenStream::from(TokenTree::Literal(Literal::string("class"))),
                emit_merged_class_static_str(class_lits),
            ],
        ));
        block.push(TokenTree::Punct(Punct::new(';', Spacing::Alone)));
    }

    for attr in attrs {
        match attr.value {
            AttrKind::StaticLit(lit) => {
                block.extend(emit_view_convert_call(
                    krate,
                    "el_attr_str",
                    vec![
                        emit_mut_ref_ident(&el_local),
                        TokenStream::from(TokenTree::Literal(Literal::string(&attr.name))),
                        TokenStream::from(TokenTree::Literal(lit)),
                    ],
                ));
            }
            AttrKind::StaticEmpty => {
                block.extend(emit_view_convert_call(
                    krate,
                    "el_attr_str",
                    vec![
                        emit_mut_ref_ident(&el_local),
                        TokenStream::from(TokenTree::Literal(Literal::string(&attr.name))),
                        TokenStream::from(TokenTree::Literal(Literal::string(""))),
                    ],
                ));
            }
            AttrKind::Expr(expr) => {
                let val = emit_autoref_wrap(krate, "__AttrWrap", "__lumivy_into_attr", 4, expr);
                block.extend(emit_view_convert_call(
                    krate,
                    "el_attr",
                    vec![
                        emit_mut_ref_ident(&el_local),
                        TokenStream::from(TokenTree::Literal(Literal::string(&attr.name))),
                        val,
                    ],
                ));
            }
            AttrKind::BindValue => {
                let mut val = Vec::new();
                push_path(&mut val, krate, "AttrValue");
                val.push(TokenTree::Punct(Punct::new(':', Spacing::Joint)));
                val.push(TokenTree::Punct(Punct::new(':', Spacing::Alone)));
                val.push(TokenTree::Ident(Ident::new("Bound", s)));
                val.push(paren(TokenStream::from(TokenTree::Ident(
                    bind_value_local.clone(),
                ))));
                block.extend(emit_view_convert_call(
                    krate,
                    "el_attr",
                    vec![
                        emit_mut_ref_ident(&el_local),
                        TokenStream::from(TokenTree::Literal(Literal::string(&attr.name))),
                        val.into_iter().collect(),
                    ],
                ));
            }
            AttrKind::BindChecked => {
                let mut val = Vec::new();
                push_path(&mut val, krate, "AttrValue");
                val.push(TokenTree::Punct(Punct::new(':', Spacing::Joint)));
                val.push(TokenTree::Punct(Punct::new(':', Spacing::Alone)));
                val.push(TokenTree::Ident(Ident::new("BoundBool", s)));
                val.push(paren(TokenStream::from(TokenTree::Ident(
                    bind_checked_local.clone(),
                ))));
                block.extend(emit_view_convert_call(
                    krate,
                    "el_attr",
                    vec![
                        emit_mut_ref_ident(&el_local),
                        TokenStream::from(TokenTree::Literal(Literal::string(&attr.name))),
                        val.into_iter().collect(),
                    ],
                ));
            }
            AttrKind::ClassExpr(expr) => {
                let wrap =
                    emit_autoref_wrap(krate, "__AttrWrap", "__lumivy_into_class_attr", 5, expr);
                let val = if merge_with_lits {
                    emit_view_convert_call(
                        krate,
                        "merge_class",
                        vec![
                            emit_merged_class_static_str(
                                merged_lits.take().expect("merged class literals"),
                            ),
                            wrap,
                        ],
                    )
                } else {
                    wrap
                };
                block.extend(emit_view_convert_call(
                    krate,
                    "el_attr",
                    vec![
                        emit_mut_ref_ident(&el_local),
                        TokenStream::from(TokenTree::Literal(Literal::string(&attr.name))),
                        val,
                    ],
                ));
            }
        }
        block.push(TokenTree::Punct(Punct::new(';', Spacing::Alone)));
    }

    for (cls, expr) in dyn_classes {
        let cond = emit_autoref_wrap(krate, "__CondWrap", "__lumivy_into_cond", 4, expr);
        block.extend(emit_view_convert_call(
            krate,
            "el_dyn_class",
            vec![
                emit_mut_ref_ident(&el_local),
                TokenStream::from(TokenTree::Literal(Literal::string(&cls))),
                cond,
            ],
        ));
        block.push(TokenTree::Punct(Punct::new(';', Spacing::Alone)));
    }

    for (prop, expr) in dyn_styles {
        let style = emit_autoref_wrap(krate, "__StyleWrap", "__lumivy_into_style", 5, expr);
        block.extend(emit_view_convert_call(
            krate,
            "el_dyn_style",
            vec![
                emit_mut_ref_ident(&el_local),
                TokenStream::from(TokenTree::Literal(Literal::string(&prop))),
                style,
            ],
        ));
        block.push(TokenTree::Punct(Punct::new(';', Spacing::Alone)));
    }

    if !children.is_empty() {
        let child_exprs: Vec<TokenStream> = children
            .into_iter()
            .map(|ch| emit_node(krate, ch))
            .collect();
        push_field_assign(&mut block, &el_local, "children", emit_vec(child_exprs));
    }

    if let Some(nr) = node_ref {
        push_field_assign(&mut block, &el_local, "node_ref", emit_some(nr));
    }
    if let Some(cb) = on_mount {
        push_field_assign(&mut block, &el_local, "on_mount", emit_some_rc(cb));
    }
    if let Some(cb) = on_click {
        push_field_assign(&mut block, &el_local, "on_click", emit_some_rc(cb));
    }

    let on_input = match (bind_value.is_some(), on_input) {
        (true, Some(user)) => Some(emit_some(emit_view_convert_call(
            krate,
            "bind_value_with",
            vec![
                TokenStream::from(TokenTree::Ident(bind_value_local.clone())),
                user,
            ],
        ))),
        (true, None) => Some(emit_some(emit_view_convert_call(
            krate,
            "bind_value",
            vec![TokenStream::from(TokenTree::Ident(
                bind_value_local.clone(),
            ))],
        ))),
        (false, Some(user)) => Some(emit_some_rc(user)),
        (false, None) => None,
    };
    if let Some(val) = on_input {
        push_field_assign(&mut block, &el_local, "on_input", val);
    }

    if let Some(cb) = on_submit {
        push_field_assign(&mut block, &el_local, "on_submit", emit_some_rc(cb));
    }

    let on_change = match (bind_checked.is_some(), on_change) {
        (true, Some(user)) => Some(emit_some(emit_view_convert_call(
            krate,
            "bind_checked_with",
            vec![
                TokenStream::from(TokenTree::Ident(bind_checked_local.clone())),
                user,
            ],
        ))),
        (true, None) => Some(emit_some(emit_view_convert_call(
            krate,
            "bind_checked",
            vec![TokenStream::from(TokenTree::Ident(
                bind_checked_local.clone(),
            ))],
        ))),
        (false, Some(user)) => Some(emit_some_rc(user)),
        (false, None) => None,
    };
    if let Some(val) = on_change {
        push_field_assign(&mut block, &el_local, "on_change", val);
    }

    if let Some(cb) = on_keydown {
        push_field_assign(&mut block, &el_local, "on_keydown", emit_some_rc(cb));
    }
    if let Some(cb) = on_blur {
        push_field_assign(&mut block, &el_local, "on_blur", emit_some_rc(cb));
    }
    if let Some(cb) = on_focus {
        push_field_assign(&mut block, &el_local, "on_focus", emit_some_rc(cb));
    }

    if !events.is_empty() {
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
        push_field_assign(&mut block, &el_local, "events", emit_vec(event_items));
    }

    // View::Element(__lumivy_el)
    push_path(&mut block, krate, "View");
    block.push(TokenTree::Punct(Punct::new(':', Spacing::Joint)));
    block.push(TokenTree::Punct(Punct::new(':', Spacing::Alone)));
    block.push(TokenTree::Ident(Ident::new("Element", s)));
    block.push(paren(TokenStream::from(TokenTree::Ident(el_local))));
    TokenStream::from(brace(block.into_iter().collect()))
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
        Node::Expr(expr) => emit_autoref_wrap(krate, "__ViewWrap", "__lumivy_into_view", 5, expr),
        Node::Fragment(children) => emit_nodes(krate, children),
        Node::Component {
            path,
            args,
            children,
        } => emit_component(krate, path, args, children),
        Node::Element(el) => emit_element(krate, el),
    }
}

pub(crate) fn emit_nodes(krate: &[TokenTree], mut nodes: Vec<Node>) -> TokenStream {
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
            out.push(paren(emit_vec(items)));
            out.into_iter().collect()
        }
    }
}

#[derive(Default)]
struct UsedHooks {
    rich_bindings: bool,
    direct_events: bool,
}

fn scan_hooks(nodes: &[Node], out: &mut UsedHooks) {
    for node in nodes {
        match node {
            Node::Fragment(ch) => scan_hooks(ch, out),
            Node::Component {
                children: Some(ch), ..
            } => scan_hooks(ch, out),
            Node::Element(el) => {
                if !el.dyn_classes.is_empty()
                    || !el.dyn_styles.is_empty()
                    || el.node_ref.is_some()
                    || el.on_mount.is_some()
                    || el.bind_value.is_some()
                    || el.bind_checked.is_some()
                    || el
                        .attrs
                        .iter()
                        .any(|a| matches!(a.value, AttrKind::Expr(_) | AttrKind::ClassExpr(_)))
                {
                    out.rich_bindings = true;
                }
                if el.on_input.is_some()
                    || el.on_submit.is_some()
                    || el.on_change.is_some()
                    || el.on_keydown.is_some()
                    || el.on_blur.is_some()
                    || el.on_focus.is_some()
                    || !el.events.is_empty()
                    || el.bind_value.is_some()
                    || el.bind_checked.is_some()
                {
                    out.direct_events = true;
                }
                scan_hooks(&el.children, out);
            }
            _ => {}
        }
    }
}

pub(crate) fn emit_root(
    krate: &[TokenTree],
    hooks: Option<&[TokenTree]>,
    nodes: Vec<Node>,
) -> TokenStream {
    let mut used = UsedHooks::default();
    if hooks.is_some() {
        scan_hooks(&nodes, &mut used);
    }
    let body = emit_nodes(krate, nodes);
    let Some(hooks) = hooks else {
        return body;
    };
    if !used.rich_bindings && !used.direct_events {
        return body;
    }
    let mut block = Vec::new();
    if used.rich_bindings {
        push_path(&mut block, hooks, "enable_rich_bindings");
        block.push(paren(TokenStream::new()));
        block.push(TokenTree::Punct(Punct::new(';', Spacing::Alone)));
    }
    if used.direct_events {
        push_path(&mut block, hooks, "enable_direct_events");
        block.push(paren(TokenStream::new()));
        block.push(TokenTree::Punct(Punct::new(';', Spacing::Alone)));
    }
    block.extend(body);
    TokenStream::from(brace(block.into_iter().collect()))
}
