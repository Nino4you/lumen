use proc_macro::{Ident, Literal, TokenStream};

pub(crate) struct AttrItem {
    pub(crate) name: String,
    pub(crate) value: AttrKind,
}

pub(crate) enum AttrKind {
    StaticLit(Literal),
    StaticEmpty,
    Expr(TokenStream),
    ClassExpr(TokenStream),
    BindValue,
    BindChecked,
}

pub(crate) struct ElementNode {
    pub(crate) tag: String,
    pub(crate) attrs: Vec<AttrItem>,
    pub(crate) dyn_classes: Vec<(String, TokenStream)>,
    pub(crate) dyn_styles: Vec<(String, TokenStream)>,
    pub(crate) class_lits: Vec<Literal>,
    pub(crate) node_ref: Option<TokenStream>,
    pub(crate) on_mount: Option<TokenStream>,
    pub(crate) on_click: Option<TokenStream>,
    pub(crate) on_input: Option<TokenStream>,
    pub(crate) on_submit: Option<TokenStream>,
    pub(crate) on_change: Option<TokenStream>,
    pub(crate) on_keydown: Option<TokenStream>,
    pub(crate) on_blur: Option<TokenStream>,
    pub(crate) on_focus: Option<TokenStream>,
    pub(crate) events: Vec<(String, TokenStream)>,
    pub(crate) bind_value: Option<TokenStream>,
    pub(crate) bind_checked: Option<TokenStream>,
    pub(crate) children: Vec<Node>,
}

pub(crate) enum Node {
    Element(ElementNode),
    Component {
        path: Vec<Ident>,
        args: Vec<TokenStream>,
        children: Option<Vec<Node>>,
    },
    Fragment(Vec<Node>),
    TextLit(Literal),
    Expr(TokenStream),
}
