//! SVG built with the generic `el()` builder: `render_to_string` emits
//! tag and attribute names verbatim (no case normalisation) and gives
//! non-void SVG elements an explicit closing tag, never `/>`.

use lumivy_view::{el, render_to_string};

#[test]
fn svg_element_renders_open_and_close_tags() {
    assert_eq!(render_to_string(&el("svg").build()), "<svg></svg>");
}

#[test]
fn svg_element_renders_attributes_in_order() {
    let v = el("svg")
        .attr("xmlns", "http://www.w3.org/2000/svg")
        .attr("width", "24")
        .attr("height", "24")
        .class("icon")
        .build();
    assert_eq!(
        render_to_string(&v),
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" class="icon"></svg>"#
    );
}

#[test]
fn viewbox_attribute_case_is_preserved_verbatim() {
    // SVG attribute names are case-sensitive: only `viewBox` is valid.
    let v = el("svg").attr("viewBox", "0 0 24 24").build();
    let html = render_to_string(&v);
    assert_eq!(html, r#"<svg viewBox="0 0 24 24"></svg>"#);
    assert!(html.contains(r#"viewBox="0 0 24 24""#));
    assert!(!html.contains("viewbox="));

    // No normalisation either way: a lower-case name stays lower-case.
    let v = el("svg").attr("viewbox", "0 0 24 24").build();
    assert_eq!(render_to_string(&v), r#"<svg viewbox="0 0 24 24"></svg>"#);
}

#[test]
fn camel_case_svg_attributes_are_preserved_verbatim() {
    let v = el("svg")
        .attr("viewBox", "0 0 24 24")
        .attr("preserveAspectRatio", "xMidYMid meet")
        .build();
    assert_eq!(
        render_to_string(&v),
        r#"<svg viewBox="0 0 24 24" preserveAspectRatio="xMidYMid meet"></svg>"#
    );
}

#[test]
fn path_renders_explicit_closing_tag_not_self_closing() {
    let v = el("path").attr("d", "M0 0L24 24").build();
    let html = render_to_string(&v);
    assert_eq!(html, r#"<path d="M0 0L24 24"></path>"#);
    assert!(!html.contains("/>"));
}

#[test]
fn circle_renders_explicit_closing_tag_not_self_closing() {
    let v = el("circle")
        .attr("cx", "12")
        .attr("cy", "12")
        .attr("r", "10")
        .build();
    let html = render_to_string(&v);
    assert_eq!(html, r#"<circle cx="12" cy="12" r="10"></circle>"#);
    assert!(!html.contains("/>"));
}

#[test]
fn path_and_circle_are_not_void_so_children_render() {
    // Neither tag is in the HTML void list, so children are kept
    // between the explicit open and close tags.
    let v = el("path")
        .attr("d", "M0 0")
        .child(el("title").child("Draw").build())
        .build();
    assert_eq!(
        render_to_string(&v),
        r#"<path d="M0 0"><title>Draw</title></path>"#
    );
    let v = el("circle").attr("r", "3").child("x").build();
    assert_eq!(render_to_string(&v), r#"<circle r="3">x</circle>"#);
}

#[test]
fn nested_g_and_title_render_inside_svg() {
    let v = el("svg")
        .attr("viewBox", "0 0 24 24")
        .child(el("title").child("Icon").build())
        .child(
            el("g")
                .attr("fill", "none")
                .attr("stroke", "currentColor")
                .child(el("path").attr("d", "M4 4L20 20").build())
                .child(el("circle").attr("cx", "12").attr("r", "3").build())
                .build(),
        )
        .build();
    assert_eq!(
        render_to_string(&v),
        concat!(
            r#"<svg viewBox="0 0 24 24"><title>Icon</title>"#,
            r#"<g fill="none" stroke="currentColor">"#,
            r#"<path d="M4 4L20 20"></path>"#,
            r#"<circle cx="12" r="3"></circle></g></svg>"#,
        )
    );
}

#[test]
fn nested_g_inside_g_renders_in_order() {
    let v = el("svg")
        .child(
            el("g")
                .attr("id", "outer")
                .child(
                    el("g")
                        .attr("id", "inner")
                        .child(el("circle").attr("r", "1").build())
                        .build(),
                )
                .child(el("path").attr("d", "M0 0").build())
                .build(),
        )
        .build();
    assert_eq!(
        render_to_string(&v),
        concat!(
            r#"<svg><g id="outer"><g id="inner">"#,
            r#"<circle r="1"></circle></g>"#,
            r#"<path d="M0 0"></path></g></svg>"#,
        )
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
        .build();
    assert_eq!(
        render_to_string(&v),
        r#"<svg><clipPath><rect width="10"></rect></clipPath></svg>"#
    );
}
