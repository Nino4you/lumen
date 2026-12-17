//! Server-rendered island state markers.

use lumivy_core::{resumable_signal, signal, Signal};
use lumivy_view::{island, render_to_string, show, view, View};
use std::cell::RefCell;
use std::rc::Rc;

fn counter(start: i64) -> View {
    let n = resumable_signal(start);
    view! { <button on:click={move || n.update(|v| *v += 1)}>{n}</button> }
}

fn plain(start: i64) -> View {
    let n = signal(start);
    view! { <span>{n}</span> }
}

fn inner(start: i64) -> View {
    let n = resumable_signal(start);
    view! { <span>{n}</span> }
}

fn outer(_: ()) -> View {
    let before = resumable_signal(1i64);
    let nested = island("inner", 2i64, inner);
    let after = resumable_signal(3i64);
    view! { <div>{before}{nested}{after}</div> }
}

#[test]
fn resumable_island_emits_data_state() {
    let page = view! { <main>{island("counter", 5i64, counter)}</main> };
    let html = render_to_string(&page);
    assert!(
        html.contains(r#"data-island="counter" data-props="5" data-state="[&quot;5&quot;]""#),
        "{html}"
    );
    assert!(html.contains("<lumivy-island"), "{html}");
}

#[test]
fn plain_island_keeps_marker_without_state() {
    let page = view! { <main>{island("plain", 5i64, plain)}</main> };
    let html = render_to_string(&page);
    assert!(!html.contains("data-state"), "{html}");
}

#[test]
fn nested_islands_share_the_outer_state_sequence() {
    let page = view! { <main>{island("outer", (), outer)}</main> };
    let html = render_to_string(&page);
    assert!(
        html.contains(
            r#"data-island="outer" data-state="[&quot;1&quot;,&quot;2&quot;,&quot;3&quot;]""#
        ),
        "{html}"
    );
    let inner_start = html.find(r#"data-island="inner""#).expect("inner marker");
    let inner_end = html[inner_start..]
        .find('>')
        .map(|n| inner_start + n)
        .expect("inner tag end");
    assert!(
        !html[inner_start..inner_end].contains("data-state"),
        "{html}"
    );
    assert!(
        html.contains(
            "<div>1<lumivy-island data-island=\"inner\" data-props=\"2\" \
             style=\"display:contents\"><span>2</span></lumivy-island>3</div>"
        ),
        "{html}"
    );
}

fn deferred_only(_: ()) -> View {
    let open = signal(true);
    show(
        move || open.get(),
        || {
            let n = resumable_signal(9i64);
            n.set(10);
            view! { <span>{n}</span> }
        },
    )
}

#[test]
fn state_is_captured_when_the_component_returns() {
    // Signals created in deferred view closures are not captured.
    let page = view! { <main>{island("deferred", (), deferred_only)}</main> };
    let html = render_to_string(&page);
    assert!(html.contains("<span>10</span>"), "{html}");
    assert!(!html.contains("data-state"), "{html}");

    // State snapshots when the component returns; mutate before returning,
    // not after the marker was built (see docs/islands.md).
    let slot: Rc<RefCell<Option<Signal<i64>>>> = Rc::new(RefCell::new(None));
    let write = Rc::clone(&slot);
    let page = view! {
        <main>
            {island("mutated", (), move |()| {
                let n = resumable_signal(1i64);
                *write.borrow_mut() = Some(n);
                view! { <span>{n}</span> }
            })}
        </main>
    };
    slot.borrow().unwrap().set(7);
    let html = render_to_string(&page);
    assert!(html.contains(r#"data-state="[&quot;1&quot;]""#), "{html}");
    assert!(html.contains("<span>7</span>"), "{html}");
}
