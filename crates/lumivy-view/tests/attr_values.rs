//! New attribute value kinds: closures, `Signal<T: Display>`,
//! `Computed<T: Display>`, `Option<A>`, static `bool` and numbers.

use lumivy_core::{computed, signal, Effect};
use lumivy_view::{el, render_into_buf, render_to_string, render_to_writer, view, AttrValue, View};
use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;

fn kind(v: &View, name: &str) -> &'static str {
    let View::Element(e) = v else {
        panic!("expected element view");
    };
    let (_, value) = e
        .attrs
        .iter()
        .find(|(n, _)| n == name)
        .unwrap_or_else(|| panic!("no attribute {name}"));
    match value {
        AttrValue::Static(_) => "Static",
        AttrValue::StaticStr(_) => "StaticStr",
        AttrValue::Bound(_) => "Bound",
        AttrValue::BoundBool(_) => "BoundBool",
        AttrValue::Dynamic(_) => "Dynamic",
        AttrValue::DynamicBool(_) => "DynamicBool",
        AttrValue::StaticBool(_) => "StaticBool",
        AttrValue::Omitted => "Omitted",
        AttrValue::DynamicOption(_) => "DynamicOption",
        _ => "unknown",
    }
}

#[test]
fn closure_text_attr_renders_current_value() {
    let count = signal(3i32);
    let v = el("p")
        .attr("title", move || format!("n={}", count.get()))
        .build();
    assert_eq!(render_to_string(&v), r#"<p title="n=3"></p>"#);
    assert_eq!(kind(&v, "title"), "Dynamic");
    count.set(9);
    assert_eq!(render_to_string(&v), r#"<p title="n=9"></p>"#);
}

#[test]
fn closure_bool_attr_is_presence_based() {
    let count = signal(3i32);
    let v = el("button")
        .attr("disabled", move || count.get() > 2)
        .build();
    assert_eq!(render_to_string(&v), "<button disabled></button>");
    assert_eq!(kind(&v, "disabled"), "DynamicBool");
    count.set(0);
    assert_eq!(render_to_string(&v), "<button></button>");
}

#[test]
fn numeric_signal_and_computed_attrs() {
    let count = signal(3i32);
    let v = el("p")
        .attr("tabindex", count)
        .attr("data-c", computed(move || count.get() + 1))
        .attr("data-s", signal("x"))
        .build();
    assert_eq!(
        render_to_string(&v),
        r#"<p tabindex="3" data-c="4" data-s="x"></p>"#
    );
    assert_eq!(kind(&v, "tabindex"), "Dynamic");
    assert_eq!(kind(&v, "data-c"), "Dynamic");
    assert_eq!(kind(&v, "data-s"), "Dynamic");
}

#[test]
fn option_static_bool_and_number_attrs() {
    let v = el("p")
        .attr("lang", None::<&str>)
        .attr("dir", Some("ltr"))
        .attr("inert", true)
        .attr("open", false)
        .attr("width", 10)
        .attr("data-f", 1.5)
        .attr("data-ch", 'x')
        .build();
    assert_eq!(
        render_to_string(&v),
        r#"<p dir="ltr" inert width="10" data-f="1.5" data-ch="x"></p>"#
    );
}

#[test]
fn fast_paths_keep_their_variants() {
    let name = signal("ada".to_string());
    let flag = signal(true);
    let cs = computed(move || name.get());
    let cb = computed(move || flag.get());
    let v = el("p")
        .attr("a", name)
        .attr("b", flag)
        .attr("c", cs)
        .attr("d", cb)
        .attr("e", Some(name))
        .attr("f", "lit")
        .build();
    assert_eq!(
        (
            kind(&v, "a"),
            kind(&v, "b"),
            kind(&v, "c"),
            kind(&v, "d"),
            kind(&v, "e"),
            kind(&v, "f"),
        ),
        (
            "Bound",
            "BoundBool",
            "Bound",
            "BoundBool",
            "Bound",
            "Static"
        )
    );
}

#[test]
fn dynamic_attr_value_is_escaped() {
    let v = el("p").attr("title", || "a\"<b>&").build();
    assert_eq!(
        render_to_string(&v),
        r#"<p title="a&quot;&lt;b&gt;&amp;"></p>"#
    );
}

#[test]
fn dynamic_class_and_style_merge_with_toggles() {
    let count = signal(3i32);
    let on = signal(false);
    on.set(true);
    let v = el("p")
        .attr("class", move || format!("n{}", count.get()))
        .class_toggle("on", move || on.get())
        .build();
    assert_eq!(render_to_string(&v), r#"<p class="n3 on"></p>"#);

    let v = el("p")
        .attr("style", || "color:red")
        .style_prop("opacity", || "1".to_string())
        .build();
    assert_eq!(
        render_to_string(&v),
        r#"<p style="color:red;opacity:1"></p>"#
    );
}

#[test]
fn all_three_renderers_agree_on_new_kinds() {
    let count = signal(3i32);
    let on = signal(false);
    on.set(true);
    let v = el("p")
        .attr("title", move || format!("n={}", count.get()))
        .attr("hidden", move || on.get())
        .attr("x", true)
        .attr("y", false)
        .attr("z", signal(7u8))
        .build();
    let expected = render_to_string(&v);
    assert_eq!(expected, r#"<p title="n=3" hidden x z="7"></p>"#);

    let mut buf = Vec::new();
    render_to_writer(&v, &mut buf).unwrap();
    assert_eq!(buf, expected.as_bytes());

    let mut out = String::new();
    render_into_buf(&v, &mut out);
    assert_eq!(out, expected);
}

#[test]
fn dynamic_attr_tracks_inside_an_effect() {
    let count = signal(1);
    let v = el("p")
        .attr("title", move || format!("n={}", count.get()))
        .build();
    let View::Element(e) = &v else {
        panic!("expected element view");
    };
    let dt = match &e.attrs[0].1 {
        AttrValue::Dynamic(dt) => dt.clone(),
        _ => panic!("expected Dynamic attribute"),
    };
    let buf = Rc::new(RefCell::new(String::new()));
    let log = Rc::new(RefCell::new(Vec::<String>::new()));
    let buf2 = buf.clone();
    let log2 = log.clone();
    let _e = Effect::new(move || {
        let mut b = buf2.borrow_mut();
        b.clear();
        dt.fmt_tracked(&mut b);
        log2.borrow_mut().push(b.clone());
    });
    count.set(2);
    count.set(2);
    count.set(3);
    assert_eq!(
        *log.borrow(),
        vec!["n=1".to_string(), "n=2".to_string(), "n=3".to_string()]
    );
}

struct Px(u32);

impl fmt::Display for Px {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}px", self.0)
    }
}

impl lumivy_view::AttrOutput for Px {}

#[test]
fn user_display_closure_after_opt_in() {
    let count = signal(3i32);
    let v = el("p").attr("w", move || Px(count.get() as u32)).build();
    assert_eq!(render_to_string(&v), r#"<p w="3px"></p>"#);
}

#[test]
fn view_macro_accepts_new_kinds_through_from() {
    let count = signal(3i32);
    let v = view! { <p title={move || format!("n={}", count.get())} tabindex={count} lang={None::<&str>} hidden={false} inert={true}></p> };
    assert_eq!(
        render_to_string(&v),
        r#"<p title="n=3" tabindex="3" inert></p>"#
    );
}
