use lumivy_core::signal;
use lumivy_view::{render_to_string, view, virtual_list, virtual_range};

#[test]
fn range_covers_visible_rows_and_overscan() {
    let top = virtual_range(100, 20.0, 60.0, 0.0, 1);
    assert_eq!(
        (top.start, top.end, top.before_px, top.after_px),
        (0, 4, 0.0, 1920.0)
    );
    let middle = virtual_range(100, 20.0, 60.0, 200.0, 1);
    assert_eq!(
        (middle.start, middle.end, middle.before_px, middle.after_px),
        (9, 14, 180.0, 1720.0)
    );
    assert_eq!(middle.len(), 5);
    assert!(!middle.is_empty());
    let end = virtual_range(100, 20.0, 60.0, 5000.0, 0);
    assert_eq!(
        (end.start, end.end, end.before_px, end.after_px),
        (100, 100, 2000.0, 0.0)
    );
    assert!(end.is_empty());
}

#[test]
fn fractional_scroll_includes_partially_visible_row() {
    let partial = virtual_range(100, 20.0, 60.0, 1.0, 0);
    assert_eq!(
        (
            partial.start,
            partial.end,
            partial.before_px,
            partial.after_px
        ),
        (0, 4, 0.0, 1920.0)
    );
    let bottom = virtual_range(100, 20.0, 60.0, 21.0, 0);
    assert_eq!((bottom.start, bottom.end), (1, 5));
}

#[test]
fn invalid_sizes_entries_and_offsets_produce_an_empty_range() {
    assert!(virtual_range(0, 20.0, 60.0, 0.0, 1).is_empty());
    assert!(virtual_range(100, 0.0, 60.0, 0.0, 1).is_empty());
    assert!(virtual_range(100, f64::NAN, 60.0, 0.0, 1).is_empty());
    assert!(virtual_range(100, 20.0, 0.0, 0.0, 1).is_empty());
    assert!(virtual_range(100, 20.0, 60.0, f64::INFINITY, 1).is_empty());
    let negative = virtual_range(100, 20.0, 60.0, -10.0, 0);
    assert_eq!(
        (negative.start, negative.end, negative.before_px),
        (0, 3, 0.0)
    );
}

#[test]
fn renders_only_the_window_with_stable_spacers_and_updates_on_scroll() {
    let offset = signal(0.0);
    let page = view! {
        <ul>
            {virtual_list(0..50, offset, 20.0, 60.0, 1, |i, _| view! { <li>{format!("#{i}")}</li> })}
        </ul>
    };
    let html = render_to_string(&page);
    assert!(html.contains("<li>#0</li>"), "{html}");
    assert!(html.contains("<li>#3</li>"), "{html}");
    assert!(!html.contains("<li>#4</li>"), "{html}");
    assert!(
        html.contains(r#"data-lumivy-virtual-spacer="before" style="height:0px""#),
        "{html}"
    );
    assert!(
        html.contains(r#"data-lumivy-virtual-spacer="after" style="height:920px""#),
        "{html}"
    );

    offset.set(200.0);
    let html = render_to_string(&page);
    assert!(
        html.contains(r#"data-lumivy-virtual-spacer="before" style="height:180px""#),
        "{html}"
    );
    assert!(!html.contains("<li>#8</li>"), "{html}");
    assert!(html.contains("<li>#9</li>"), "{html}");
    assert!(html.contains("<li>#13</li>"), "{html}");
    assert!(!html.contains("<li>#14</li>"), "{html}");
    assert!(
        html.contains(r#"data-lumivy-virtual-spacer="after" style="height:720px""#),
        "{html}"
    );
}
