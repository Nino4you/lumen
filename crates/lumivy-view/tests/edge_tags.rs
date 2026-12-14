//! Tag-name edge cases. `render_to_string` does no validation or
//! normalisation: the tag is emitted verbatim in `<...>` and `</...>`.

use lumivy_view::{el, render_to_string};

// --- Empty tag: el("") ---

#[test]
fn empty_tag_renders_empty_angle_brackets_on_both_sides() {
    assert_eq!(render_to_string(&el("").build()), "<></>");
}

#[test]
fn empty_tag_renders_children_between_the_angle_brackets() {
    let v = el("")
        .child("hi")
        .child(el("span").child("inner").build())
        .build();
    assert_eq!(render_to_string(&v), "<>hi<span>inner</span></>");
}

#[test]
fn empty_tag_renders_attributes_after_the_open_angle_bracket() {
    let v = el("").class("ghost").attr("id", "e1").child("hi").build();
    assert_eq!(render_to_string(&v), r#"< class="ghost" id="e1">hi</>"#);
}

#[test]
fn empty_tag_nests_inside_a_normal_element() {
    let v = el("div").child(el("").child("x").build()).build();
    assert_eq!(render_to_string(&v), "<div><>x</></div>");
}

// --- Uppercase / mixed-case tags ---

#[test]
fn uppercase_tags_are_preserved_verbatim_on_both_sides() {
    assert_eq!(
        render_to_string(&el("DIV").child("hi").build()),
        "<DIV>hi</DIV>"
    );
    assert_eq!(
        render_to_string(&el("SPAN").child("hi").build()),
        "<SPAN>hi</SPAN>"
    );
}

#[test]
fn mixed_case_tags_are_preserved_verbatim() {
    assert_eq!(
        render_to_string(&el("Div").child("hi").build()),
        "<Div>hi</Div>"
    );
    assert_eq!(render_to_string(&el("sPaN").build()), "<sPaN></sPaN>");
}

#[test]
fn uppercase_tag_keeps_attrs_and_closing_tag_case() {
    let v = el("DIV").class("Box").attr("ID", "A1").child("hi").build();
    assert_eq!(render_to_string(&v), r#"<DIV class="Box" ID="A1">hi</DIV>"#);
}

#[test]
fn uppercase_void_names_are_not_void_so_children_and_close_tag_render() {
    // VOID matching is case-sensitive: "Br"/"BR"/"INPUT" miss the list.
    assert_eq!(
        render_to_string(&el("BR").child("text").build()),
        "<BR>text</BR>"
    );
    assert_eq!(render_to_string(&el("Br").build()), "<Br></Br>");
    let v = el("INPUT").attr("type", "text").child("x").build();
    assert_eq!(render_to_string(&v), r#"<INPUT type="text">x</INPUT>"#);
    let v = el("IMG").attr("src", "a.png").build();
    assert_eq!(render_to_string(&v), r#"<IMG src="a.png"></IMG>"#);
}

// --- Custom elements (dashed names) ---

#[test]
fn dashed_custom_element_renders_verbatim_without_children() {
    assert_eq!(
        render_to_string(&el("my-element").build()),
        "<my-element></my-element>"
    );
}

#[test]
fn dashed_custom_element_renders_attrs_and_children() {
    let v = el("my-element")
        .class("card")
        .attr("data-id", "7")
        .child("hi")
        .build();
    assert_eq!(
        render_to_string(&v),
        r#"<my-element class="card" data-id="7">hi</my-element>"#
    );
}

#[test]
fn dashed_custom_element_is_not_void_and_nests() {
    let v = el("div")
        .child(
            el("my-element")
                .child(el("span").child("inner").build())
                .build(),
        )
        .child(el("custom-card").child("body").build())
        .build();
    assert_eq!(
        render_to_string(&v),
        "<div><my-element><span>inner</span></my-element><custom-card>body</custom-card></div>"
    );
}

#[test]
fn dashed_custom_element_name_with_digits_is_preserved() {
    assert_eq!(
        render_to_string(&el("my-element-2").child("x").build()),
        "<my-element-2>x</my-element-2>"
    );
}

// --- SVG tags ---

#[test]
fn svg_container_preserves_attr_case_including_viewbox() {
    let v = el("svg")
        .attr("viewBox", "0 0 10 10")
        .attr("xmlns", "http://www.w3.org/2000/svg")
        .build();
    assert_eq!(
        render_to_string(&v),
        r#"<svg viewBox="0 0 10 10" xmlns="http://www.w3.org/2000/svg"></svg>"#
    );
}

#[test]
fn svg_leaf_tags_render_explicit_closing_tag_not_self_closing() {
    let v = el("circle")
        .attr("cx", "5")
        .attr("cy", "6")
        .attr("r", "2")
        .build();
    assert_eq!(
        render_to_string(&v),
        r#"<circle cx="5" cy="6" r="2"></circle>"#
    );
    let v = el("path").attr("d", "M0 0L10 10").build();
    assert_eq!(render_to_string(&v), r#"<path d="M0 0L10 10"></path>"#);
    let v = el("rect").attr("x", "1").attr("y", "2").build();
    assert_eq!(render_to_string(&v), r#"<rect x="1" y="2"></rect>"#);
    let v = el("line").attr("x1", "0").attr("y1", "0").build();
    assert_eq!(render_to_string(&v), r#"<line x1="0" y1="0"></line>"#);
}

#[test]
fn svg_group_and_children_render_nested() {
    let v = el("svg")
        .attr("viewBox", "0 0 24 24")
        .child(
            el("g")
                .attr("fill", "red")
                .child(el("path").attr("d", "M0 0").build())
                .child(el("circle").attr("r", "3").build())
                .build(),
        )
        .child(el("title").child("Icon").build())
        .build();
    assert_eq!(
        render_to_string(&v),
        r#"<svg viewBox="0 0 24 24"><g fill="red"><path d="M0 0"></path><circle r="3"></circle></g><title>Icon</title></svg>"#
    );
}

#[test]
fn camel_case_svg_tags_are_preserved_verbatim() {
    let v = el("svg")
        .child(
            el("clipPath")
                .child(el("rect").attr("width", "10").build())
                .build(),
        )
        .child(el("foreignObject").child("hi").build())
        .child(el("linearGradient").build())
        .build();
    assert_eq!(
        render_to_string(&v),
        r#"<svg><clipPath><rect width="10"></rect></clipPath><foreignObject>hi</foreignObject><linearGradient></linearGradient></svg>"#
    );
}

#[test]
fn uppercase_svg_tag_is_preserved_verbatim() {
    assert_eq!(render_to_string(&el("SVG").build()), "<SVG></SVG>");
    let v = el("SVG").child(el("CIRCLE").build()).build();
    assert_eq!(render_to_string(&v), "<SVG><CIRCLE></CIRCLE></SVG>");
}
