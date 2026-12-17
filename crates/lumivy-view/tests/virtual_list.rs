use lumivy_core::signal;
use lumivy_view::{render_to_string, view, virtual_list, virtual_range};

#[test]
fn range_covers_visible_rows_and_overscan() {
    let top = virtual_range(100, 20.0, 60.0, 0.0, 1);
    assert_eq!(
        (top.start, top.end, top.before_px, top.after_px),
        (0, 4, 0.0, 1920.0)
    );
    assert_eq!(top.len(), 4);

    let middle = virtual_range(100, 20.0, 60.0, 200.0, 1);
    assert_eq!(
        (middle.start, middle.end, middle.before_px, middle.after_px),
        (9, 14, 180.0, 1720.0)
    );

    let end = virtual_range(100, 20.0, 60.0, 5000.0, 0);
    assert_eq!(
        (end.start, end.end, end.before_px, end.after_px),
        (100, 100, 2000.0, 0.0)
    );
    assert!(end.is_empty());
}

#[test]
fn invalid_sizes_produce_an_empty_range() {
    let empty = virtual_range(0, 20.0, 60.0, 0.0, 1);
    assert_eq!(empty.len(), 0);
    assert_eq!(virtual_range(10, 0.0, 60.0, 0.0, 1), empty);
    assert_eq!(virtual_range(10, f64::NAN, 60.0, 0.0, 1), empty);
    assert_eq!(virtual_range(10, 20.0, 60.0, f64::INFINITY, 1), empty);
}

#[test]
fn renders_only_the_window_and_updates_on_scroll() {
    let offset = signal(0.0);
    let list = virtual_list(0..50, offset, 20.0, 60.0, 1, |i, value| {
        let text = format!("#{i}={value}");
        view! { <li>{text}</li> }
    });

    let top = render_to_string(&list);
    assert!(top.contains("<li>#0=0</li>"), "{top}");
    assert!(top.contains("<li>#3=3</li>"), "{top}");
    assert!(!top.contains("#4=4"), "{top}");
    assert!(
        !top.contains("data-lumivy-virtual-spacer=\"before\""),
        "{top}"
    );
    assert!(
        top.contains("<div data-lumivy-virtual-spacer=\"after\" style=\"height:920px\"></div>"),
        "{top}"
    );

    offset.set(200.0);
    let middle = render_to_string(&list);
    assert!(
        middle.contains("<div data-lumivy-virtual-spacer=\"before\" style=\"height:180px\"></div>"),
        "{middle}"
    );
    assert!(!middle.contains("#8=8"), "{middle}");
    assert!(middle.contains("<li>#9=9</li>"), "{middle}");
    assert!(middle.contains("<li>#13=13</li>"), "{middle}");
    assert!(!middle.contains("#14=14"), "{middle}");
    assert!(
        middle.contains("<div data-lumivy-virtual-spacer=\"after\" style=\"height:720px\"></div>"),
        "{middle}"
    );
}
