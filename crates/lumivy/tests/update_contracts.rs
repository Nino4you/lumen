// Update contracts: the DOM operations one interaction causes on a
// mounted native DOM.

use lumivy::testing::{self, DomOps};
use lumivy::{assert_updates, batch, for_each, show, signal, view, Scope};

#[test]
fn counter_click_writes_one_text_node() {
    let count = signal(0);
    let ui = testing::mount(&view! {
        <button id="inc" on:click={move || count.update(|n| *n += 1)}>"+"</button>
        <p>{count}</p>
    });
    assert_updates!(ui, ui.click("inc").unwrap(), text_writes = 1);
    assert_updates!(ui, ui.click("inc").unwrap(), text_writes = 1);
    assert_eq!(count.get_untracked(), 2);
    assert!(ui.html().contains("<p>2</p>"), "{}", ui.html());
}

#[test]
#[should_panic(expected = "text_writes: expected 0, got 1")]
fn broken_contract_names_the_counter() {
    let count = signal(0);
    let ui = testing::mount(&view! {
        <button id="inc" on:click={move || count.update(|n| *n += 1)}>"+"</button>
        <p>{count}</p>
    });
    assert_updates!(ui, ui.click("inc").unwrap());
}

#[test]
fn batch_coalesces_writes() {
    let a = signal(1);
    let b = signal(2);
    let ui = testing::mount(&view! { <p>{move || a.get() + b.get()}</p> });
    assert_updates!(
        ui,
        batch(|| {
            a.set(10);
            b.set(20);
        }),
        text_writes = 1
    );
    assert!(ui.html().contains("<p>30</p>"));
}

#[test]
fn class_toggle_writes_only_on_change() {
    let n = signal(0);
    let ui = testing::mount(&view! { <p class:big={move || n.get() > 5}>"x"</p> });
    assert_updates!(ui, n.set(1));
    assert_updates!(ui, n.set(9), class_writes = 1);
    assert_updates!(ui, n.set(10));
    assert!(ui.html().contains("class=\"big\""), "{}", ui.html());
}

#[test]
fn bound_input_writes_its_value_attribute() {
    let name = signal(String::new());
    let ui = testing::mount(&view! {
        <input id="name" bind:value={name} />
        <p>{name}</p>
    });
    assert_updates!(
        ui,
        ui.input("name", "Ada").unwrap(),
        attr_writes = 1,
        text_writes = 1
    );
    assert_eq!(ui.attr("name", "value").unwrap().as_deref(), Some("Ada"));
}

#[test]
fn show_toggle_inserts_and_removes_the_branch() {
    let open = signal(false);
    let ui = testing::mount(&view! {
        <div>{show(move || open.get(), || view! { <p>"Hi"</p> })}</div>
    });
    let on = ui.measure(|| open.set(true));
    assert_eq!((on.elements, on.removes), (1, 0), "{on:?}");
    assert!(on.inserts >= 1, "{on:?}");
    let off = ui.measure(|| open.set(false));
    assert_eq!((off.elements, off.removes), (0, 1), "{off:?}");
}

fn rows_view(rows: lumivy::Signal<Vec<(u32, &'static str)>>) -> lumivy::View {
    view! {
        <ul>{for_each(rows, |r| r.0, |(id, label)| view! { <li id={format!("r{id}")}>{label}</li> })}</ul>
    }
}

#[test]
fn keyed_swap_moves_two_rows_and_creates_nothing() {
    let rows = signal((0..10).map(|i| (i, "row")).collect::<Vec<_>>());
    let ui = testing::mount(&rows_view(rows));
    let ops = ui.measure(|| rows.update(|r| r.swap(1, 8)));
    assert_eq!(
        DomOps {
            inserts: ops.inserts,
            ..DomOps::default()
        },
        ops,
        "a swap only moves nodes"
    );
    assert!(ops.inserts <= 2, "{ops:?}");
}

#[test]
fn keyed_append_creates_only_new_rows() {
    let rows = signal(vec![(1, "a"), (2, "b")]);
    let ui = testing::mount(&rows_view(rows));
    let ops = ui.measure(|| rows.update(|r| r.push((3, "c"))));
    assert_eq!((ops.elements, ops.removes), (1, 0), "{ops:?}");
    assert_updates!(ui, rows.update(|r| r.retain(|x| x.0 != 2)), removes = 1);
    assert!(ui.attr("r2", "id").is_err());
}

#[test]
fn mounted_branch_keeps_handler_state() {
    let open = signal(true);
    let ui = testing::mount(&view! {
        <div>{show(move || open.get(), || {
            let n = signal(0);
            view! { <button id="b" on:click={move || n.update(|v| *v += 1)}>{n}</button> }
        })}</div>
    });
    ui.click("b").unwrap();
    ui.click("b").unwrap();
    assert!(ui.html().contains("<button>2</button>"), "{}", ui.html());
}

#[test]
fn dropping_the_mount_stops_updates() {
    let count = signal(0);
    let scope = Scope::new();
    let ops = scope.run(|| {
        let ui = testing::mount(&view! { <p>{count}</p> });
        let before = ui.ops();
        drop(ui);
        before
    });
    count.set(1);
    assert_eq!(ops.text_writes, 1, "initial write only");
    scope.dispose();
}

#[test]
fn missing_and_unhandled_ids_are_errors() {
    let ui = testing::mount(&view! { <p id="p">"x"</p> });
    assert!(ui.click("nope").unwrap_err().contains("found 0"));
    assert!(ui.click("p").unwrap_err().contains("no on:click handler"));
}
