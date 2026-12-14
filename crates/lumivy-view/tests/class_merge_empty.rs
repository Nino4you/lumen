//! Empty pieces in merged class attributes render without separator spaces.

use lumivy_view::{el, render_to_string, view, AttrValue};

#[test]
fn empty_static_prefix_emits_no_leading_space() {
    let v = view! { <p class="" class={"dyn"}></p> };
    assert_eq!(render_to_string(&v), r#"<p class="dyn"></p>"#);

    let v = view! { <p class="" class={Some("dyn")}></p> };
    assert_eq!(render_to_string(&v), r#"<p class="dyn"></p>"#);

    let v = el("p")
        .attr(
            "class",
            lumivy_view::__view_convert::merge_class("", AttrValue::StaticStr("dyn")),
        )
        .build();
    assert_eq!(render_to_string(&v), r#"<p class="dyn"></p>"#);
}

#[test]
fn empty_static_value_emits_no_trailing_space() {
    let v = view! { <p class="a" class={Some("")}></p> };
    assert_eq!(render_to_string(&v), r#"<p class="a"></p>"#);

    let v = view! { <p class="a" class={""}></p> };
    assert_eq!(render_to_string(&v), r#"<p class="a"></p>"#);

    let v = el("p")
        .attr(
            "class",
            lumivy_view::__view_convert::merge_class("a", AttrValue::StaticStr("")),
        )
        .build();
    assert_eq!(render_to_string(&v), r#"<p class="a"></p>"#);

    let v = el("p")
        .attr(
            "class",
            lumivy_view::__view_convert::merge_class("a", AttrValue::Static(String::new())),
        )
        .build();
    assert_eq!(render_to_string(&v), r#"<p class="a"></p>"#);
}

#[test]
fn nonempty_pieces_still_join_with_one_space() {
    let v = view! { <p class="a" class={"b"}></p> };
    assert_eq!(render_to_string(&v), r#"<p class="a b"></p>"#);
}
