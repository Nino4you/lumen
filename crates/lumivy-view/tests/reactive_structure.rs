//! Tests for reactive structure (`show`, `show_or`, `for_each`, `keyed_list`),
//! SSR parity, zero phantom subscriptions during SSR, and extra form/keyboard events.

use lumivy_core::{effect, signal, Signal};
use lumivy_view::{
    for_each, keyed_list, render_into_buf, render_to_string, render_to_writer, show, show_or, view,
    View,
};
use std::cell::Cell;
use std::rc::Rc;

fn assert_ssr_parity(v: &View) -> String {
    let s = render_to_string(v);
    let mut writer_out = Vec::new();
    render_to_writer(v, &mut writer_out).unwrap();
    let mut buf_out = String::new();
    render_into_buf(v, &mut buf_out);
    assert_eq!(s.as_bytes(), writer_out.as_slice());
    assert_eq!(s, buf_out);
    s
}

#[test]
fn show_and_show_or_render_and_react_in_ssr() {
    let logged_in = signal(false);
    let v = view! {
        <div>
            {show(move || logged_in.get(), || view! { <span>"Welcome"</span> })}
            {show_or(
                move || logged_in.get(),
                || view! { <button>"Logout"</button> },
                || view! { <button>"Login"</button> },
            )}
        </div>
    };

    assert_eq!(assert_ssr_parity(&v), "<div><button>Login</button></div>");
    logged_in.set(true);
    assert_eq!(
        assert_ssr_parity(&v),
        "<div><span>Welcome</span><button>Logout</button></div>"
    );
}

#[test]
fn for_each_renders_lists_multi_root_and_empty_with_escaping() {
    #[derive(Clone)]
    struct Item {
        id: u64,
        label: String,
    }
    let items = signal(vec![
        Item {
            id: 1,
            label: "<Alpha>".to_string(),
        },
        Item {
            id: 2,
            label: "Beta".to_string(),
        },
    ]);
    let v = view! {
        <ul>
            {for_each(items, |i| i.id, |i| view! {
                <li data-id={i.id.to_string()}>{i.label}</li>
                <span>","</span>
            })}
        </ul>
    };
    assert_eq!(
        assert_ssr_parity(&v),
        r#"<ul><li data-id="1">&lt;Alpha&gt;</li><span>,</span><li data-id="2">Beta</li><span>,</span></ul>"#
    );

    items.update(|v| v.clear());
    assert_eq!(assert_ssr_parity(&v), "<ul></ul>");
}

#[test]
fn keyed_list_signal_per_row_renders_and_updates() {
    struct Row {
        id: u64,
        title: Signal<String>,
    }
    let rows = signal(vec![
        signal(Row {
            id: 1,
            title: signal("First".to_string()),
        }),
        signal(Row {
            id: 2,
            title: signal("Second".to_string()),
        }),
    ]);

    let v = view! {
        <ul>
            {keyed_list(rows, |r| r.id, |row_sig| {
                let title = row_sig.with_untracked(|r| r.title);
                view! { <li>{title}</li> }
            })}
        </ul>
    };

    assert_eq!(
        assert_ssr_parity(&v),
        "<ul><li>First</li><li>Second</li></ul>"
    );

    rows.with_untracked(|list| list[0].with_untracked(|r| r.title.set("Renamed".to_string())));
    assert_eq!(
        assert_ssr_parity(&v),
        "<ul><li>Renamed</li><li>Second</li></ul>"
    );
}

#[test]
fn ssr_of_show_and_for_each_creates_no_phantom_subscriptions() {
    let flag = signal(true);
    let items = signal(vec![1u64, 2]);
    let tree = view! {
        <div>
            {show(move || flag.get(), || view! { <p>"on"</p> })}
            {for_each(items, |&x| x, |x| view! { <span>{x.to_string()}</span> })}
        </div>
    };

    let effect_runs = Rc::new(Cell::new(0usize));
    let er = effect_runs.clone();
    let _e = effect(move || {
        er.set(er.get() + 1);
        let _ = render_to_string(&tree);
    });
    assert_eq!(effect_runs.get(), 1);

    // Changing signals read inside SSR must NOT re-run the outer effect!
    flag.set(false);
    items.update(|v| v.push(3));
    assert_eq!(effect_runs.get(), 1);
}

#[test]
fn extra_events_in_view_macro_are_wired() {
    let changed = signal(String::new());
    let key_seen = signal(String::new());
    let blurred = signal(false);
    let focused = signal(false);

    let v = view! {
        <input
            on:change={move |s| changed.set(s)}
            on:keydown={move |k| key_seen.set(k)}
            on:blur={move || blurred.set(true)}
            on:focus={move || focused.set(true)}
        />
    };
    let View::Element(el) = &v else {
        panic!("expected input element");
    };
    el.on_change.as_ref().unwrap()("val".to_string());
    el.on_keydown.as_ref().unwrap()("Enter".to_string());
    el.on_blur.as_ref().unwrap()();
    el.on_focus.as_ref().unwrap()();

    assert_eq!(changed.get_untracked(), "val");
    assert_eq!(key_seen.get_untracked(), "Enter");
    assert!(blurred.get_untracked());
    assert!(focused.get_untracked());
}
