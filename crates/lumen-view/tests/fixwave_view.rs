//! Fix-wave: dynamic class merging (both orders), numeric children, style closures.

use lumen_core::signal;
use lumen_view::{el, html, render_to_string, view, AttrValue, View};

fn class_count(v: &View) -> usize {
    let View::Element(e) = v else {
        panic!("element")
    };
    e.attrs.iter().filter(|(n, _)| n == "class").count()
}

fn kind(v: &View, name: &str) -> &'static str {
    let View::Element(e) = v else {
        panic!("element")
    };
    match e.attrs.iter().find(|(n, _)| n == name).map(|(_, v)| v) {
        Some(AttrValue::Static(_)) => "Static",
        Some(AttrValue::StaticStr(_)) => "StaticStr",
        Some(AttrValue::Bound(_)) => "Bound",
        Some(AttrValue::BoundBool(_)) => "BoundBool",
        Some(AttrValue::Dynamic(_)) => "Dynamic",
        Some(AttrValue::DynamicBool(_)) => "DynamicBool",
        Some(AttrValue::StaticBool(_)) => "StaticBool",
        None => panic!("no attr {name}"),
    }
}

#[test]
fn class_method_after_bound_class_merges() {
    let cls = signal("a".to_string());
    let v = el("div").attr("class", cls).class("b").build();
    assert_eq!(class_count(&v), 1);
    assert_eq!(kind(&v, "class"), "Dynamic");
    assert_eq!(render_to_string(&v), r#"<div class="a b"></div>"#);
    cls.set("x".to_string());
    assert_eq!(render_to_string(&v), r#"<div class="x b"></div>"#);
}

#[test]
fn class_method_after_dynamic_class_chains() {
    let n = signal(2i32);
    let v = el("div")
        .attr("class", move || format!("n{}", n.get()))
        .class("b")
        .class("c")
        .build();
    assert_eq!(class_count(&v), 1);
    assert_eq!(render_to_string(&v), r#"<div class="n2 b c"></div>"#);
    n.set(3);
    assert_eq!(render_to_string(&v), r#"<div class="n3 b c"></div>"#);
}

#[test]
fn attr_class_after_static_class_merges() {
    let extra = signal("dyn".to_string());
    let v = el("p")
        .class("lit")
        .attr("class", move || extra.get())
        .build();
    assert_eq!(class_count(&v), 1);
    assert_eq!(kind(&v, "class"), "Dynamic");
    assert_eq!(render_to_string(&v), r#"<p class="lit dyn"></p>"#);
    extra.set("next".to_string());
    assert_eq!(render_to_string(&v), r#"<p class="lit next"></p>"#);
}

#[test]
fn attr_class_after_bound_and_dynamic_merges() {
    let a = signal("a".to_string());
    let b = signal(1i32);
    let v = el("p")
        .attr("class", a)
        .attr("class", move || format!("n{}", b.get()))
        .build();
    assert_eq!(class_count(&v), 1);
    assert_eq!(render_to_string(&v), r#"<p class="a n1"></p>"#);
    a.set("x".to_string());
    b.set(2);
    assert_eq!(render_to_string(&v), r#"<p class="x n2"></p>"#);

    // Bound after Bound (static fast path on both sides).
    let c = signal("c".to_string());
    let d = signal("d".to_string());
    let v = el("p").attr("class", c).attr("class", d).build();
    assert_eq!(class_count(&v), 1);
    assert_eq!(render_to_string(&v), r#"<p class="c d"></p>"#);
    c.set("y".to_string());
    assert_eq!(render_to_string(&v), r#"<p class="y d"></p>"#);
}

#[test]
fn merged_class_keeps_toggles_last() {
    let cls = signal("a".to_string());
    let on = signal(true);
    let v = el("p")
        .attr("class", cls)
        .class("b")
        .class_toggle("on", move || on.get())
        .build();
    assert_eq!(class_count(&v), 1);
    assert_eq!(render_to_string(&v), r#"<p class="a b on"></p>"#);

    let v = el("p")
        .class("lit")
        .attr("class", signal("dyn".to_string()))
        .class_toggle("on", || true)
        .build();
    assert_eq!(class_count(&v), 1);
    assert_eq!(render_to_string(&v), r#"<p class="lit dyn on"></p>"#);
}

#[test]
fn plain_numbers_render_as_children_builder() {
    let items = ["a", "b", "c"];
    let age: i32 = 30;
    let v = html::li()
        .child(items.len())
        .child(age)
        .child(7u8)
        .child(-2i8)
        .child(1.5f64)
        .child('x')
        .build();
    assert_eq!(render_to_string(&v), "<li>3307-21.5x</li>");
    let v = el("p")
        .child(300i128)
        .child(9u128)
        .child(4isize)
        .child(2.5f32)
        .build();
    assert_eq!(render_to_string(&v), "<p>300942.5</p>");
}

#[test]
fn plain_numbers_render_as_children_view_macro() {
    let age: i32 = 30;
    let items = [1, 2];
    let sig = signal(5i32);
    let v = view! { <p>{age} {items.len()} {sig} {1.5f64} {'y'}</p> };
    assert_eq!(render_to_string(&v), "<p>30251.5y</p>");
    sig.set(6);
    assert_eq!(render_to_string(&v), "<p>30261.5y</p>");
}

#[test]
fn style_closure_str_and_number_view_macro() {
    let open = signal(true);
    let opacity = signal(0.5f64);
    let n = signal(3i32);
    let v = view! {
        <div style:display={move || if open.get() { "block" } else { "none" }}
             style:opacity={opacity}
             style:z-index={move || n.get()}
             style:flex-grow={1.5}></div>
    };
    assert_eq!(
        render_to_string(&v),
        r#"<div style="display:block;opacity:0.5;z-index:3;flex-grow:1.5"></div>"#
    );
    open.set(false);
    n.set(4);
    opacity.set(0.25);
    assert_eq!(
        render_to_string(&v),
        r#"<div style="display:none;opacity:0.25;z-index:4;flex-grow:1.5"></div>"#
    );
}

#[test]
fn style_prop_builder_accepts_str_and_number_closures() {
    let open = signal(true);
    let n = signal(2i32);
    let v = el("div")
        .style_prop("display", move || if open.get() { "block" } else { "none" })
        .style_prop("z-index", move || n.get())
        .style_prop("opacity", || "1".to_string())
        .build();
    assert_eq!(
        render_to_string(&v),
        r#"<div style="display:block;z-index:2;opacity:1"></div>"#
    );
    open.set(false);
    n.set(5);
    assert_eq!(
        render_to_string(&v),
        r#"<div style="display:none;z-index:5;opacity:1"></div>"#
    );
}
