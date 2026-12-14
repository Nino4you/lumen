use lumivy_view::{el, render_to_string, text};

#[test]
fn input_renders_without_closing_tag_and_ignores_children() {
    let v = el("input")
        .attr("type", "text")
        .attr("value", "hi")
        .child("ignored")
        .child(el("span").child("nested").build())
        .build();
    assert_eq!(render_to_string(&v), r#"<input type="text" value="hi">"#);
}

#[test]
fn br_renders_without_closing_tag_and_ignores_children() {
    let v = el("br").child("ignored").build();
    assert_eq!(render_to_string(&v), "<br>");
}

#[test]
fn img_renders_without_closing_tag_and_ignores_children() {
    let v = el("img")
        .attr("src", "a.png")
        .attr("alt", "A")
        .child(text("ignored"))
        .build();
    assert_eq!(render_to_string(&v), r#"<img src="a.png" alt="A">"#);
}

#[test]
fn hr_renders_without_closing_tag_and_ignores_children() {
    let v = el("hr").class("sep").child("ignored").build();
    assert_eq!(render_to_string(&v), r#"<hr class="sep">"#);
}

#[test]
fn non_void_elements_render_closing_tag() {
    assert_eq!(render_to_string(&el("div").build()), "<div></div>");
    assert_eq!(
        render_to_string(&el("span").child("hello").build()),
        "<span>hello</span>"
    );
    assert_eq!(
        render_to_string(&el("p").child("body").build()),
        "<p>body</p>"
    );
}

#[test]
fn void_elements_nest_inside_non_void_without_closing_tag() {
    let v = el("div")
        .child(el("br").child("ignored").build())
        .child(el("hr").child("ignored").build())
        .child(el("input").attr("type", "hidden").build())
        .build();
    assert_eq!(
        render_to_string(&v),
        r#"<div><br><hr><input type="hidden"></div>"#
    );
}
