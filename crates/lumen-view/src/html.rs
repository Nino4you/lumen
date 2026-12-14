//! Concise HTML tag builder helpers: `div().class("x").child("hi")`.

use crate::{el, ElementBuilder};

macro_rules! html_tags {
    ($($name:ident => $tag:expr),* $(,)?) => {
        $(
            #[inline]
            pub fn $name() -> ElementBuilder {
                el($tag)
            }
        )*
    };
}

html_tags!(
    div => "div",
    span => "span",
    p => "p",
    h1 => "h1",
    h2 => "h2",
    h3 => "h3",
    main => "main",
    header => "header",
    footer => "footer",
    nav => "nav",
    section => "section",
    article => "article",
    ul => "ul",
    ol => "ol",
    li => "li",
    a => "a",
    button => "button",
    form => "form",
    input => "input",
    label => "label",
    textarea => "textarea",
    img => "img",
    br => "br",
    hr => "hr",
);
