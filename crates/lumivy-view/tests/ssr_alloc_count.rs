//! Counting-allocator verification that `render_to_string` on 100 dynamic
//! nodes performs at most 1 heap allocation.

use lumivy_core::signal;
use lumivy_view::{el, fragment, render_to_string, view};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static IN_MEASURE: Cell<bool> = const { Cell::new(false) };
    static ALLOC_COUNT: Cell<usize> = const { Cell::new(0) };
}

struct CountingAlloc;

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if IN_MEASURE.try_with(|c| c.get()).unwrap_or(false) {
            let _ = ALLOC_COUNT.try_with(|c| c.set(c.get() + 1));
        }
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout);
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if IN_MEASURE.try_with(|c| c.get()).unwrap_or(false) {
            let _ = ALLOC_COUNT.try_with(|c| c.set(c.get() + 1));
        }
        System.realloc(ptr, layout, new_size)
    }
}

#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

#[test]
fn render_to_string_100_dynamic_nodes_uses_single_allocation() {
    let sigs: Vec<_> = (0..100)
        .map(|i| signal(format!("dynamic-value-{i}-payload")))
        .collect();
    let tree = fragment(sigs.iter().map(|&s| view! { <p>"prefix: " {s}</p> }));

    // Warmup so allocator / thread state is initialized.
    let _ = render_to_string(&tree);

    ALLOC_COUNT.with(|c| c.set(0));
    IN_MEASURE.with(|c| c.set(true));
    let out = render_to_string(&tree);
    IN_MEASURE.with(|c| c.set(false));
    let allocs = ALLOC_COUNT.with(|c| c.get());
    assert!(!out.is_empty());
    assert!(
        allocs <= 1,
        "expected <= 1 allocation for 100 dynamic nodes, got {allocs}"
    );
}

#[test]
fn render_to_string_dynamic_attrs_uses_single_allocation() {
    let rows: Vec<_> = (0..100)
        .map(|i| {
            let n = signal(i);
            let b = signal(i % 2 == 0);
            el("p")
                .attr("data-n", n)
                .attr("data-d", move || n.get() * 2)
                .attr("hidden", move || b.get())
                .attr("inert", true)
                .build()
        })
        .collect();
    let tree = fragment(rows);

    let _ = render_to_string(&tree);

    ALLOC_COUNT.with(|c| c.set(0));
    IN_MEASURE.with(|c| c.set(true));
    let out = render_to_string(&tree);
    IN_MEASURE.with(|c| c.set(false));
    let allocs = ALLOC_COUNT.with(|c| c.get());
    assert!(
        out.starts_with(
            r#"<p data-n="0" data-d="0" hidden inert></p><p data-n="1" data-d="2" inert></p>"#
        ),
        "unexpected prefix: {}",
        &out[..out.len().min(120)]
    );
    assert!(
        allocs <= 1,
        "expected <= 1 allocation for 100 dynamic attrs, got {allocs}"
    );
}
