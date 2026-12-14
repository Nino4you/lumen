//! Counting-allocator verification that `render_to_string` on 100 dynamic
//! nodes performs at most 1 heap allocation.

use lumivy_core::signal;
use lumivy_view::{el, fragment, render_to_string, view};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};

thread_local! {
    static IN_MEASURE: Cell<bool> = const { Cell::new(false) };
}

struct CountingAlloc;
static ALLOC_COUNT: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if IN_MEASURE.try_with(|c| c.get()).unwrap_or(false) {
            ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout);
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if IN_MEASURE.try_with(|c| c.get()).unwrap_or(false) {
            ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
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

    ALLOC_COUNT.store(0, Ordering::Relaxed);
    IN_MEASURE.with(|c| c.set(true));
    let out = render_to_string(&tree);
    IN_MEASURE.with(|c| c.set(false));
    let allocs = ALLOC_COUNT.load(Ordering::Relaxed);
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

    ALLOC_COUNT.store(0, Ordering::Relaxed);
    IN_MEASURE.with(|c| c.set(true));
    let out = render_to_string(&tree);
    IN_MEASURE.with(|c| c.set(false));
    let allocs = ALLOC_COUNT.load(Ordering::Relaxed);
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
