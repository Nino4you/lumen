//! Counting-allocator verification that `Router::resolve` allocates 0 bytes on misses.

use lumivy_router::Router;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

thread_local! {
    static IN_MEASURE: Cell<bool> = const { Cell::new(false) };
}

struct CountingAlloc;
static ALLOC_COUNT: AtomicUsize = AtomicUsize::new(0);
static TEST_LOCK: Mutex<()> = Mutex::new(());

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
fn miss_50_routes_allocates_zero() {
    let _g = TEST_LOCK.lock().unwrap();
    let patterns: Vec<String> = (0..50)
        .map(|i| format!("/section-{i}/item/:id/detail"))
        .collect();
    let refs: Vec<&str> = patterns.iter().map(String::as_str).collect();
    let router = Router::with_path(&refs, "/");

    ALLOC_COUNT.store(0, Ordering::Relaxed);
    IN_MEASURE.with(|c| c.set(true));
    let res = router.resolve("/no/such/page/here?a=1&b=2");
    IN_MEASURE.with(|c| c.set(false));
    let allocs = ALLOC_COUNT.load(Ordering::Relaxed);
    assert!(res.is_none());
    assert_eq!(allocs, 0, "expected 0 allocations on 50-route miss");
}

#[test]
fn partial_param_miss_10_routes_allocates_zero() {
    let _g = TEST_LOCK.lock().unwrap();
    let patterns: Vec<String> = (0..10)
        .map(|i| format!("/users/:id/posts/:post/comments-{i}"))
        .collect();
    let refs: Vec<&str> = patterns.iter().map(String::as_str).collect();
    let router = Router::with_path(&refs, "/");

    ALLOC_COUNT.store(0, Ordering::Relaxed);
    IN_MEASURE.with(|c| c.set(true));
    let res = router.resolve("/users/1/posts/2/likes");
    IN_MEASURE.with(|c| c.set(false));
    let allocs = ALLOC_COUNT.load(Ordering::Relaxed);
    assert!(res.is_none());
    assert_eq!(allocs, 0, "expected 0 allocations on partial-param miss");
}

#[test]
fn match_pattern_and_resolve_with_hit_allocate_zero() {
    let _g = TEST_LOCK.lock().unwrap();
    let patterns: Vec<String> = (0..50)
        .map(|i| format!("/section-{i}/item/:id/detail"))
        .collect();
    let refs: Vec<&str> = patterns.iter().map(String::as_str).collect();
    let router = Router::with_path(&refs, "/");
    let path = "/section-47/item/42/detail?tab=info";

    ALLOC_COUNT.store(0, Ordering::Relaxed);
    IN_MEASURE.with(|c| c.set(true));
    let pat = router.match_pattern(path);
    let matched = router.resolve_with(path, |p, params| {
        p == "/section-47/item/:id/detail"
            && params.len() == 1
            && params[0].0 == "id"
            && params[0].1.as_ref() == "42"
    });
    IN_MEASURE.with(|c| c.set(false));
    let allocs = ALLOC_COUNT.load(Ordering::Relaxed);
    assert_eq!(pat, Some("/section-47/item/:id/detail"));
    assert_eq!(matched, Some(true));
    assert_eq!(
        allocs, 0,
        "expected 0 allocations on match_pattern and resolve_with hit"
    );
}
