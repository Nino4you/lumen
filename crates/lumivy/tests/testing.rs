#![cfg(not(target_arch = "wasm32"))]

use lumivy::{
    current_event, dyn_view, for_each, portal, render_to_string, show, signal, testing, view,
    with_ssr_scope, Event, EventSource,
};

#[test]
fn exercises_bound_fields_and_actions() {
    with_ssr_scope(|| {
        let name = signal(String::new());
        let subscribed = signal(false);
        let stage = signal(0);
        let form = view! {
            <form id="signup" on:submit={move || stage.set(3)}>
                <input id="name" bind:value={name} on:input={move |s| {
                    assert_eq!(current_event().unwrap().value(), Some(s));
                }} on:keydown={move |k| {
                    assert_eq!(k, "Enter");
                    stage.set(1);
                }}/>
                <input id="opt" type="checkbox" bind:checked={subscribed}/>
                <select id="lang" on:change={move |v| if v == "de" { stage.set(2) }}></select>
                <p>{name}</p>
            </form>
        };
        testing::input(&form, "name", "a & b").unwrap();
        assert!(render_to_string(&form).contains("<p>a &amp; b</p>"));
        testing::keydown(&form, "name", "Enter").unwrap();
        assert_eq!(stage.get(), 1);
        for checked in [true, true, false, false] {
            testing::set_checked(&form, "opt", checked).unwrap();
            assert_eq!(subscribed.get(), checked);
        }
        testing::change(&form, "lang", "de").unwrap();
        assert_eq!(stage.get(), 2);
        testing::submit(&form, "signup").unwrap();
        assert_eq!(stage.get(), 3);
        assert!(current_event().is_none());
    });
}

#[test]
fn resolves_live_branches_and_releases_list_borrows_before_dispatch() {
    with_ssr_scope(|| {
        let open = signal(false);
        let rows = signal(vec![1u64, 2]);
        let ui = view! {
            <button id="open" on:click={move || open.set(true)}>"Open"</button>
            {show(move || open.get(), move || portal("#overlay", dyn_view(move || {
                for_each(rows, |n| *n, move |n| view! {
                    <button id={format!("del-{n}")} on:click={move || rows.update(|r| r.retain(|v| *v != n))}>"Delete"</button>
                })
            })))}
        };
        assert!(testing::click(&ui, "del-2")
            .unwrap_err()
            .contains("found 0"));
        testing::click(&ui, "open").unwrap();
        testing::click(&ui, "del-2").unwrap();
        assert_eq!(rows.get(), vec![1]);
        assert!(testing::click(&ui, "del-2").is_err());
    });
}

#[test]
fn rejects_ambiguous_ids_without_running_handlers() {
    let v = view! {
        <button id="x" on:click={|| panic!()}></button>
        <button id="x" on:click={|| panic!()}></button>
        <button id="y"></button>
    };
    assert!(testing::click(&v, "x").unwrap_err().contains("found 2"));
    assert!(testing::click(&v, "y").unwrap_err().contains("on:click"));
}

#[test]
fn custom_events_and_nested_dispatch_restore_the_previous_event() {
    struct Custom;
    impl EventSource for Custom {
        fn event_type(&self) -> String {
            "item-added".into()
        }
    }
    let inner = view! { <button id="inner" on:click={|| assert_eq!(current_event().unwrap().event_type(), "click")}/> };
    let outer = view! { <div id="outer" on:item-added={move |ev| {
        testing::click(&inner, "inner").unwrap();
        assert_eq!(current_event().unwrap().event_type(), ev.event_type());
    }}/> };
    testing::dispatch(&outer, "outer", Event::new(Custom)).unwrap();
    assert!(current_event().is_none());
}

#[test]
fn unwind_restores_event_and_checked_state() {
    with_ssr_scope(|| {
        let v = view! { <input type="checkbox" id="a" on:change={|_| panic!("handler")} /> };
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            testing::set_checked(&v, "a", false).unwrap();
        }));
        assert!(result.is_err());
        assert!(current_event().is_none());

        // With no explicit checked state the handler should toggle again.
        let checked = signal(false);
        let b = view! { <input type="checkbox" id="b" bind:checked={checked} /> };
        let lumivy::View::Element(el) = b else {
            panic!("expected input")
        };
        el.on_change.unwrap()("on".into());
        assert!(checked.get());
    });
}

#[test]
fn builder_events_dispatch_every_matching_listener_in_order() {
    with_ssr_scope(|| {
        let calls = signal(Vec::new());
        let field = lumivy::el("input")
            .attr("id", "field")
            .on("input", move |ev| {
                assert_eq!(ev.value().as_deref(), Some("ok"));
                calls.update(|log| log.push(2));
            })
            .on_input(move |_| calls.update(|log| log.push(1)))
            .on("input", move |_| calls.update(|log| log.push(3)))
            .on_click(move || calls.update(|log| log.push(5)))
            .on("click", move |_| calls.update(|log| log.push(4)))
            .on("change", move |_| calls.update(|log| log.push(6)))
            .build();
        testing::input(&field, "field", "ok").unwrap();
        testing::click(&field, "field").unwrap();
        testing::change(&field, "field", "ok").unwrap();
        assert_eq!(calls.get(), vec![1, 2, 3, 4, 5, 6]);
    });
}

#[test]
fn text_is_scoped_unescaped_and_tracks_live_children() {
    with_ssr_scope(|| {
        let rows = signal(vec![1u64, 2]);
        let name = signal(String::from("<Ada> & Lin"));
        let ui = view! {
            <p>"Unrelated"</p>
            <div id="output">
                <strong>{name}</strong>
                {show(move || !rows.get().is_empty(), || view! { <span>" items "</span> })}
                {for_each(rows, |n| *n, |n| view! { <b>{n}</b> })}
                {portal("#target", view! { <p id="notice">"Outside"</p> })}
            </div>
            <p id="dup"/><p id="dup"/>
        };
        assert_eq!(
            testing::text(&ui, "output").unwrap(),
            "<Ada> & Lin items 12"
        );
        name.set("Sam".into());
        rows.set(vec![]);
        assert_eq!(testing::text(&ui, "output").unwrap(), "Sam");
        assert_eq!(testing::text(&ui, "notice").unwrap(), "Outside");
        assert!(testing::text(&ui, "dup").unwrap_err().contains("found 2"));
        assert!(testing::text(&ui, "absent")
            .unwrap_err()
            .contains("found 0"));
    });
}
