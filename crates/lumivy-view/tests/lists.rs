//! Rendering `Vec<View>` lists via `fragment()`.

use lumivy_view::{el, fragment, render_to_string, text, View};

fn li(label: &str) -> View {
    el("li").child(label).build()
}

#[test]
fn vec_view_via_fragment_into_ul() {
    let items: Vec<View> = ["Alpha", "Beta", "Gamma"].into_iter().map(li).collect();
    let v = el("ul").child(fragment(items)).build();
    assert_eq!(
        render_to_string(&v),
        "<ul><li>Alpha</li><li>Beta</li><li>Gamma</li></ul>"
    );
}

#[test]
fn single_item_list() {
    let items = vec![li("Only")];
    let v = el("ul").child(fragment(items)).build();
    assert_eq!(render_to_string(&v), "<ul><li>Only</li></ul>");
}

#[test]
fn empty_list_renders_empty_ul() {
    let items: Vec<View> = Vec::new();
    let v = el("ul").child(fragment(items)).build();
    assert_eq!(render_to_string(&v), "<ul></ul>");
}

#[test]
fn empty_fragment_renders_nothing() {
    let v = fragment(Vec::<View>::new());
    assert_eq!(render_to_string(&v), "");
}

#[test]
fn nested_fragments_flatten_in_order() {
    let v = el("ul")
        .child(fragment([
            li("Alpha"),
            fragment([li("Beta"), fragment([li("Gamma")])]),
            li("Delta"),
        ]))
        .build();
    assert_eq!(
        render_to_string(&v),
        "<ul><li>Alpha</li><li>Beta</li><li>Gamma</li><li>Delta</li></ul>"
    );
}

#[test]
fn nested_fragment_as_top_level_view() {
    let v = fragment([
        fragment([text("Alpha")]),
        fragment([fragment([text("Beta")]), text("Gamma")]),
    ]);
    assert_eq!(render_to_string(&v), "AlphaBetaGamma");
}

#[test]
fn nested_empty_fragment_inside_list() {
    let v = el("ul")
        .child(fragment([
            li("Alpha"),
            fragment(Vec::<View>::new()),
            li("Beta"),
        ]))
        .build();
    assert_eq!(render_to_string(&v), "<ul><li>Alpha</li><li>Beta</li></ul>");
}
