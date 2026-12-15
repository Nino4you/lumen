//! Regression tests for Workstream 1 DX fixes:
//! - `aria-*` boolean attributes serialize to `"true"` / `"false"`.
//! - Reactive `Option<T>` attributes set on `Some` and omit on `None`.
//! - Snapshot `.get()` warning does not false-positive on valid reactive code.

#![deny(deprecated)]

use lumivy_core::{computed, signal};
use lumivy_view::{el, render_into_buf, render_to_string, render_to_writer, view};
use std::collections::HashMap;
use std::fmt;

#[derive(Clone, PartialEq)]
struct Label(&'static str);

impl fmt::Display for Label {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

#[test]
fn aria_booleans_render_true_and_false_while_html_booleans_stay_presence_based() {
    let open = signal(true);
    let pressed = computed(move || !open.get());
    let disabled = signal(false);

    let v = view! {
        <button
            aria-expanded={open}
            aria-pressed={pressed}
            aria-hidden={false}
            aria-modal={true}
            aria-busy={move || open.get()}
            aria-label={None::<&str>}
            aria-selected={Some(false)}
            aria-checked={None::<bool>}
            ARIA-DISABLED={true}
            disabled={disabled}
            hidden={false}
            inert={true}>
            "Toggle"
        </button>
    };

    let expected = r#"<button aria-expanded="true" aria-pressed="false" aria-hidden="false" aria-modal="true" aria-busy="true" aria-selected="false" ARIA-DISABLED="true" inert>Toggle</button>"#;
    assert_eq!(render_to_string(&v), expected);

    let mut w = Vec::new();
    render_to_writer(&v, &mut w).unwrap();
    assert_eq!(w, expected.as_bytes());

    let mut buf = String::new();
    render_into_buf(&v, &mut buf);
    assert_eq!(buf, expected);

    open.set(false);
    disabled.set(true);
    assert_eq!(
        render_to_string(&v),
        r#"<button aria-expanded="false" aria-pressed="true" aria-hidden="false" aria-modal="true" aria-busy="false" aria-selected="false" ARIA-DISABLED="true" disabled inert>Toggle</button>"#
    );
}

#[test]
fn reactive_option_attributes_in_view_and_builder() {
    let title = signal(None::<String>);
    let desc = signal(Some("help-1"));
    let tab = computed(move || title.with(|t| t.as_ref().map(|_| 0i32)));
    let custom = signal(Some(Label("custom-tip")));
    let extra_cls = signal(None::<&'static str>);
    let active = signal(true);

    let v = view! {
        <div
            class="card"
            class={move || extra_cls.get()}
            class:active={active}
            title={title}
            aria-describedby={desc}
            tabindex={tab}
            data-custom={custom}
            data-fn={move || title.get().map(|s| format!("<{s}>"))}>
            "Body"
        </div>
    };

    let expected =
        r#"<div class="card active" aria-describedby="help-1" data-custom="custom-tip">Body</div>"#;
    assert_eq!(render_to_string(&v), expected);

    let mut w = Vec::new();
    render_to_writer(&v, &mut w).unwrap();
    assert_eq!(w, expected.as_bytes());

    let mut buf = String::new();
    render_into_buf(&v, &mut buf);
    assert_eq!(buf, expected);

    title.set(Some("Hello \"world\"".into()));
    desc.set(None);
    custom.set(None);
    extra_cls.set(Some("highlighted"));
    assert_eq!(
        render_to_string(&v),
        r#"<div class="card highlighted active" title="Hello &quot;world&quot;" tabindex="0" data-fn="&lt;Hello &quot;world&quot;&gt;">Body</div>"#
    );

    // Builder API: `attr` accepts Signal/Computed<Option<...>> and `attr_opt` accepts closures.
    let b = el("p")
        .attr("title", title)
        .attr_opt("data-opt", move || desc.get())
        .attr("aria-expanded", signal(false))
        .build();
    assert_eq!(
        render_to_string(&b),
        r#"<p title="Hello &quot;world&quot;" aria-expanded="false"></p>"#
    );
    title.set(None);
    desc.set(Some("d2"));
    assert_eq!(
        render_to_string(&b),
        r#"<p data-opt="d2" aria-expanded="false"></p>"#
    );
}

#[test]
fn valid_reactive_expressions_trigger_no_snapshot_deprecation() {
    let a = signal(true);
    let b = signal(false);
    let n = signal(5i32);
    let mut map = HashMap::new();
    map.insert("k", "val");
    let nums = [10, 20];

    let v = view! {
        <div
            data-map={map.get("k").copied()}
            data-idx={nums.first().copied()}
            data-untracked={n.get_untracked()}
            class:on={move || a.get() || b.get()}
            style:opacity={move || if a.get() { "1" } else { "0" }}>
            <span>{n}</span>
            <span>{move || n.get() + 1}</span>
            <span>{move || { let x = n.get(); x * 2 }}</span>
            <span>{|| { let c = std::cell::Cell::new(5); c.get() }}</span>
        </div>
    };
    assert_eq!(
        render_to_string(&v),
        r#"<div data-map="val" data-idx="10" data-untracked="5" class="on" style="opacity:1"><span>5</span><span>6</span><span>10</span><span>5</span></div>"#
    );
}
